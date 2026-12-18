//! The game's dialog boxes (Preferences, controller and audio settings, the pause bar, load and
//! save, the quit box): its own RT_DIALOG resources, driven by its own dialog procedures, drawn
//! by us in the game's style as an overlay over its frames.
//!
//! `extend` can change a dialog before it is built and add our own controls (ids from
//! `FIRST_OURS`), which we handle ourselves: the game's procedure never sees them.

pub mod controller_glyphs;
pub mod draw;
pub mod extend;
pub mod font;
pub mod template;

use super::menupad::PadEvent;
use super::user32::{self, Msg};
use super::{Import, ResId, arg, cstr, guest_call, log, mem, put_cstr, resource};
use crate::rt::{call_original, Cpu, ESP};
use crate::ver::Us;
use std::sync::{Mutex, MutexGuard};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use template::{Class, Item, Template};

fn trace() -> bool {
    static T: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *T.get_or_init(|| std::env::var_os("FCOP_DLG_LOG").is_some())
}

/// Our own controls' ids start here.
pub const FIRST_OURS: u32 = 0x7e00;
/// The overlay dialogs are drawn into (stretched over the frame like the game's 640x480 menus).
pub const OV_W: i32 = 640;
pub const OV_H: i32 = 480;

const WM_SETTEXT: u32 = 0x0c;
const WM_GETTEXT: u32 = 0x0d;
const WM_GETTEXTLENGTH: u32 = 0x0e;
const WM_INITDIALOG: u32 = 0x110;
const WM_COMMAND: u32 = 0x111;
const WM_HSCROLL: u32 = 0x114;
const WM_VSCROLL: u32 = 0x115;
const WS_VISIBLE: u32 = 0x1000_0000;
const WS_DISABLED: u32 = 0x0800_0000;
const WS_GROUP: u32 = 0x0002_0000;
const WS_CAPTION: u32 = 0x00c0_0000;
const SS_NOTIFY: u32 = 0x100;
const ERR: u32 = 0xffff_ffff;
/// Internal marker for the modern presentation of the game's quit message box.
const MODERN_QUIT: u32 = 0xffff_fffe;
const MODERN_HELP: u32 = 0xffff_fffd;
const PREFERENCES: u32 = 101;
const PREFERENCES_OK: u32 = 1001;
const PREFERENCES_CANCEL: u32 = 1002;
static SETTINGS_OPENING: AtomicBool = AtomicBool::new(false);
static SETTINGS_QUIT: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Debug)]
pub enum Kind {
    Push { default: bool },
    Check { auto: bool },
    Radio { auto: bool },
    Group,
    Static,
    Edit { limit: u32 },
    List { items: Vec<(String, u32)>, sel: i32, top: i32 },
    /// a drop-down list; `drop` is the height of the open list. With `edit` (CBS_DROPDOWN) its
    /// text (the control's) can be typed; `whole`: the text is selected, a key replaces it.
    Combo { items: Vec<(String, u32)>, sel: i32, open: bool, top: i32, drop: i32, edit: bool, whole: bool },
    Track { lo: i32, hi: i32, pos: i32 },
    Other,
}

#[derive(Clone, Debug)]
pub struct Control {
    pub hwnd: u32,
    pub id: u32,
    pub kind: Kind,
    pub text: String,
    pub style: u32,
    /// x0 y0 x1 y1 in overlay pixels
    pub rect: [i32; 4],
    pub enabled: bool,
    pub visible: bool,
    pub check: u32,
    /// one of our own controls (see `extend`)
    pub ours: bool,
    /// shown inverted (the game's InvertRect)
    pub inverted: bool,
}

#[derive(Clone, Debug)]
pub struct Dialog {
    pub hwnd: u32,
    /// the template's resource id (0 for a message box)
    pub template: u32,
    proc_: u32,
    pub title: String,
    pub caption: bool,
    pub rect: [i32; 4],
    /// dialog units to pixels
    pub scale: (f32, f32),
    pub controls: Vec<Control>,
    pub result: Option<u32>,
    pub focus: Option<usize>,
    pub pressed: Option<usize>,
    pub hot: Option<usize>,
    /// True only for Preferences opened by the modern Settings tab.
    settings_tab: bool,
    switch_to: Option<super::alternative_menu::Section>,
    /// A menu sound requested while handling input; played after releasing the stack lock.
    sound_pending: bool,
    /// when the dialog opened (the pause bar's intro animation)
    opened: std::time::Instant,
    /// the control chosen by gamepad (`pad_input`), framed; None once the mouse moves
    pub pad: Option<usize>,
    /// A went down on `pad` (it acts when A goes up)
    pad_down: bool,
    /// The control clicked last (mouse or A): when it is a box of the Controller dialog that
    /// now waits for a key (shown inverted), the next pad button is its binding (`pad_capture`)
    pad_binds: Option<usize>,
    /// the control the pad came from to `pad`, and the direction (back the opposite way)
    pad_came: Option<(usize, (i32, i32))>,
    drag: Option<usize>,
    /// what one of our controls asked for, done by the modal loop (outside the lock)
    then: Option<extend::After>,
}

/// The open dialogs, the topmost last.
struct Stack {
    dialogs: Vec<Dialog>,
    serial: u32,
    dirty: bool,
}

static STACK: Mutex<Stack> = Mutex::new(Stack { dialogs: Vec::new(), serial: 0, dirty: false });

fn stack() -> MutexGuard<'static, Stack> {
    STACK.lock().unwrap_or_else(|e| e.into_inner())
}

/// A message for the dialog procedure, sent once the state is unlocked.
#[derive(Clone, Copy)]
struct Notify {
    dialog: u32,
    msg: u32,
    wp: u32,
    lp: u32,
}

impl Control {
    pub fn interactive(&self) -> bool {
        self.visible
            && self.enabled
            && match self.kind {
                Kind::Group | Kind::Other => false,
                Kind::Static => self.style & SS_NOTIFY != 0,
                _ => true,
            }
    }

    /// The closed part of a combo box.
    pub fn face(&self) -> [i32; 4] {
        match self.kind {
            Kind::Combo { drop, .. } => [self.rect[0], self.rect[1], self.rect[2], self.rect[3] - drop],
            _ => self.rect,
        }
    }

    /// The open list of a combo box.
    pub fn drop_rect(&self) -> Option<[i32; 4]> {
        match self.kind {
            Kind::Combo { open: true, drop, .. } => Some([self.rect[0], self.rect[3] - drop, self.rect[2], self.rect[3]]),
            _ => None,
        }
    }

    /// A combo box shows its selected item (selected as a whole when it can be typed).
    fn sync_combo(&mut self) {
        if let Kind::Combo { items, sel, whole, .. } = &mut self.kind {
            if let Some(t) = items.get(*sel as usize) {
                self.text = t.0.clone();
                *whole = true;
            }
        }
    }

    /// A combo box whose text can be typed.
    fn typed_combo(&self) -> bool {
        matches!(self.kind, Kind::Combo { edit: true, .. })
    }

    fn items(&mut self) -> Option<(&mut Vec<(String, u32)>, &mut i32)> {
        match &mut self.kind {
            Kind::List { items, sel, .. } | Kind::Combo { items, sel, .. } => Some((items, sel)),
            _ => None,
        }
    }
}

pub const ROW: i32 = 11;

fn inside(r: [i32; 4], x: i32, y: i32) -> bool {
    x >= r[0] && x < r[2] && y >= r[1] && y < r[3]
}

fn kind_of(i: &Item, h: i32) -> (Kind, i32) {
    let k = match &i.class {
        Class::Button => match i.style & 0xf {
            1 => Kind::Push { default: true },
            2 | 5 | 6 => Kind::Check { auto: false },
            3 => Kind::Check { auto: true },
            4 => Kind::Radio { auto: false },
            9 => Kind::Radio { auto: true },
            7 => Kind::Group,
            _ => Kind::Push { default: false },
        },
        Class::Static => Kind::Static,
        Class::Edit => Kind::Edit { limit: 0x7fff },
        Class::ListBox => Kind::List { items: Vec::new(), sel: -1, top: 0 },
        // the template's height includes the open list
        Class::ComboBox => Kind::Combo {
            items: Vec::new(),
            sel: -1,
            open: false,
            top: 0,
            drop: (h - 14).max(4 * ROW),
            edit: i.style & 3 == 2,
            whole: false,
        },
        Class::Other(n) if n.eq_ignore_ascii_case("msctls_trackbar32") => Kind::Track { lo: 0, hi: 100, pos: 0 },
        _ => Kind::Other,
    };
    (k, h)
}

impl Dialog {
    fn new(hwnd: u32, template: u32, proc_: u32, t: &Template) -> Dialog {
        let caption = t.style & WS_CAPTION == WS_CAPTION && !t.title.is_empty();
        let cap_h = if caption { 14 } else { 0 };
        // MS Sans Serif 8: 6 x 13 pixel dialog base units; shrink to fit the overlay
        let (mut sx, mut sy) = (1.5f32, 13.0 / 8.0);
        let (w, h) = (t.rect[2] as f32 * sx, t.rect[3] as f32 * sy + cap_h as f32);
        let fit = ((OV_W - 16) as f32 / w).min((OV_H - 16) as f32 / h).min(1.0);
        sx *= fit;
        sy *= fit;
        let (w, h) = ((t.rect[2] as f32 * sx) as i32, (t.rect[3] as f32 * sy) as i32 + cap_h);
        let (x0, y0) = ((OV_W - w) / 2, (OV_H - h) / 2);
        let controls = t
            .items
            .iter()
            .enumerate()
            .map(|(k, i)| {
                let px = |v: i32, s: f32| (v as f32 * s).round() as i32;
                let (cx, cy) = (x0 + px(i.rect[0], sx), y0 + cap_h + px(i.rect[1], sy));
                let (kind, h) = kind_of(i, px(i.rect[3], sy));
                Control {
                    hwnd: hwnd + 1 + k as u32,
                    id: i.id,
                    kind,
                    text: i.text.clone(),
                    style: i.style,
                    rect: [cx, cy, cx + px(i.rect[2], sx), cy + h],
                    enabled: i.style & WS_DISABLED == 0,
                    visible: i.style & WS_VISIBLE != 0,
                    check: 0,
                    ours: i.id >= FIRST_OURS && i.id < FIRST_OURS + 0x100,
                    inverted: false,
                }
            })
            .collect();
        Dialog {
            hwnd,
            template,
            proc_,
            title: t.title.clone(),
            caption,
            rect: [x0, y0, x0 + w, y0 + h],
            scale: (sx, sy),
            controls,
            result: None,
            focus: None,
            pad: None,
            pad_down: false,
            pad_binds: None,
            pad_came: None,
            pressed: None,
            hot: None,
            settings_tab: false,
            switch_to: None,
            sound_pending: false,
            opened: std::time::Instant::now(),
            drag: None,
            then: None,
        }
    }

    pub fn find(&self, id: u32) -> Option<usize> {
        self.controls.iter().position(|c| c.id == id)
    }

    pub fn control(&mut self, id: u32) -> Option<&mut Control> {
        self.controls.iter_mut().find(|c| c.id == id)
    }

    /// Dialog units (relative to the client area) to overlay pixels.
    pub fn du(&self, r: [i32; 4]) -> [i32; 4] {
        let cap = if self.caption { 14 } else { 0 };
        let x = self.rect[0] + (r[0] as f32 * self.scale.0).round() as i32;
        let y = self.rect[1] + cap + (r[1] as f32 * self.scale.1).round() as i32;
        [x, y, x + (r[2] as f32 * self.scale.0).round() as i32, y + (r[3] as f32 * self.scale.1).round() as i32]
    }

    /// The control under a point: an open combo list first.
    fn hit(&self, x: i32, y: i32) -> Option<usize> {
        if let Some(k) = self.controls.iter().position(|c| c.drop_rect().is_some_and(|r| inside(r, x, y))) {
            return Some(k);
        }
        // later controls are drawn on top
        self.controls.iter().rposition(|c| c.interactive() && inside(c.face(), x, y))
    }

    fn command(&self, k: usize, code: u32) -> Notify {
        let c = &self.controls[k];
        Notify { dialog: self.hwnd, msg: WM_COMMAND, wp: c.id & 0xffff | code << 16, lp: c.hwnd }
    }

    fn configure_settings_tab(&mut self) {
        if self.settings_tab {
            if let Some(cancel) = self.control(PREFERENCES_CANCEL) {
                cancel.visible = false;
            }
        }
    }

    /// Request a tab change through the game's normal Preferences OK action.
    fn switch_settings_tab(&mut self, section: super::alternative_menu::Section, out: &mut Vec<Notify>) {
        if !self.settings_tab || section == super::alternative_menu::Section::Settings || self.result.is_some() {
            return;
        }
        if let Some(k) = self.find(PREFERENCES_OK).filter(|&k| self.controls[k].interactive()) {
            self.switch_to = Some(section);
            self.click(k, out);
        }
    }

    /// Apply Settings before requesting the main-menu Quit confirmation.
    fn quit_from_settings(&mut self, out: &mut Vec<Notify>) {
        if !self.settings_tab || self.result.is_some() {
            return;
        }
        if let Some(k) = self.find(PREFERENCES_OK).filter(|&k| self.controls[k].interactive()) {
            self.click(k, out);
        }
    }

    fn themed_menu(&self) -> bool {
        matches!(self.template, MODERN_QUIT | MODERN_HELP)
    }

    /// The pause bar of the modern UI sounds like the main menu.
    fn pause_menu(&self) -> bool {
        self.template == 166 && super::alternative_menu::enabled()
    }

    fn menu_sound(&mut self) {
        if self.themed_menu() || self.pause_menu() {
            self.sound_pending = true;
        }
    }

    /// How far the pause bar's intro animation is, 0.0 to 1.0 (1.0: done or none).
    pub fn intro(&self) -> f32 {
        const MS: f32 = 320.0;
        if !self.pause_menu() {
            return 1.0;
        }
        (self.opened.elapsed().as_secs_f32() * 1000.0 / MS).min(1.0)
    }

    /// Activate a control as a click does.
    fn click(&mut self, k: usize, out: &mut Vec<Notify>) {
        let style = self.controls[k].style;
        match self.controls[k].kind {
            Kind::Check { auto: true } => self.controls[k].check ^= 1,
            Kind::Radio { auto: true } => {
                // the group: from the control with WS_GROUP at or before it to the next one
                let start = (0..=k).rev().find(|&i| self.controls[i].style & WS_GROUP != 0).unwrap_or(0);
                let end = (k + 1..self.controls.len()).find(|&i| self.controls[i].style & WS_GROUP != 0).unwrap_or(self.controls.len());
                for i in start..end {
                    if matches!(self.controls[i].kind, Kind::Radio { .. }) {
                        self.controls[i].check = (i == k) as u32;
                    }
                }
            }
            Kind::Static if style & SS_NOTIFY == 0 => return,
            Kind::Push { .. } | Kind::Check { .. } | Kind::Radio { .. } | Kind::Static => {}
            _ => return,
        }
        self.menu_sound();
        let c = &self.controls[k];
        if self.proc_ == 0 {
            // a message box or one of our own dialogs: a push button ends it (OK saves ours
            // first), check boxes only toggle
            if matches!(c.kind, Kind::Push { .. }) {
                let id = c.id;
                if id == 1 {
                    extend::ok(self);
                }
                self.result = Some(id);
            }
        } else if c.ours {
            let id = c.id;
            self.then = extend::command(self, id);
        } else {
            if matches!(c.kind, Kind::Push { .. }) && (c.text.trim().eq_ignore_ascii_case("ok")
                || (self.template == PREFERENCES && c.id == PREFERENCES_OK)) {
                extend::ok(self);
            }
            out.push(self.command(k, 0));
        }
    }

    /// A push button by what it does: the default one, or one that cancels.
    fn button(&self, default: bool) -> Option<usize> {
        self.controls.iter().position(|c| {
            c.visible
                && c.enabled
                && match c.kind {
                    Kind::Push { default: d } if default => d,
                    Kind::Push { .. } => {
                        let t = c.text.trim().to_ascii_lowercase();
                        // Esc: the pause bar's "Resume Game" too (the original's
                        // buttons ignored Esc)
                        c.id == 2 || t == "cancel" || t.starts_with("resume") || t == "no"
                    }
                    _ => false,
                }
        })
    }

    fn set_track(&mut self, k: usize, x: i32) {
        let r = self.controls[k].rect;
        if let Kind::Track { lo, hi, pos } = &mut self.controls[k].kind {
            let w = (r[2] - r[0] - 10).max(1);
            *pos = *lo + ((x - r[0] - 5).clamp(0, w) * (*hi - *lo) + w / 2) / w;
        }
    }

    fn track_notify(&self, k: usize, code: u32) -> Notify {
        let c = &self.controls[k];
        let pos = if let Kind::Track { pos, .. } = c.kind { pos } else { 0 };
        let msg = if c.style & 2 != 0 { WM_VSCROLL } else { WM_HSCROLL };
        Notify { dialog: self.hwnd, msg, wp: code | (pos as u32) << 16, lp: c.hwnd }
    }

    /// Move keyboard focus among visible, enabled tab stops.
    fn focus_next(&mut self, backwards: bool) {
        let stops: Vec<_> = self.controls.iter().enumerate()
            .filter(|(_, control)| control.interactive() && control.style & 0x0001_0000 != 0)
            .map(|(i, _)| i)
            .collect();
        if stops.is_empty() {
            return;
        }
        let next = match stops.iter().position(|i| Some(*i) == self.focus) {
            Some(current) if backwards => (current + stops.len() - 1) % stops.len(),
            Some(current) => (current + 1) % stops.len(),
            None if backwards => stops.len() - 1,
            None => 0,
        };
        if self.focus != Some(stops[next]) {
            self.menu_sound();
        }
        self.focus = Some(stops[next]);
        self.pad = None;
        self.hot = self.focus;
        self.pressed = None;
    }

    /// Mouse and keyboard input for the topmost dialog.
    fn input(&mut self, m: &Msg, out: &mut Vec<Notify>) {
        if matches!(m.msg, 0x100 | 0x102 | 0x201) {
            draw::caret_reset();
        }
        let (x, y) = input_point(m.lp);
        match m.msg {
            0x200 => {
                self.pad = None;
                self.pad_came = None;
                self.hot = self.hit(x, y);
                if let Some(k) = self.drag {
                    self.set_track(k, x);
                    out.push(self.track_notify(k, 5)); // TB_THUMBTRACK
                }
            }
            0x201 => {
                // an open combo list takes the click
                if let Some(k) = self.controls.iter().position(|c| c.drop_rect().is_some()) {
                    let r = self.controls[k].drop_rect().unwrap();
                    if let Kind::Combo { open, sel, top, items, .. } = &mut self.controls[k].kind {
                        *open = false;
                        let row = *top + (y - r[1] - 2) / ROW;
                        if inside(r, x, y) && row >= 0 && (row as usize) < items.len() {
                            *sel = row;
                            self.controls[k].sync_combo();
                            out.push(self.command(k, 1)); // CBN_SELCHANGE
                        }
                    }
                    out.push(self.command(k, 8)); // CBN_CLOSEUP
                    self.pressed = None;
                    return;
                }
                let Some(k) = self.hit(x, y) else { return };
                self.pressed = Some(k);
                let r = self.controls[k].rect;
                let face = self.controls[k].face();
                match &mut self.controls[k].kind {
                    // a combo box that can be typed: its text takes the focus, all selected
                    Kind::Combo { edit: true, whole, .. } if x < face[2] - 14 => {
                        *whole = true;
                        self.focus = Some(k);
                    }
                    Kind::Combo { open, top, sel, items, drop, .. } => {
                        *open = true;
                        // a little above the selection, but no empty rows at the end
                        let rows = (*drop - 4) / ROW;
                        *top = (*sel - 2).clamp(0, (items.len() as i32 - rows).max(0));
                        out.push(self.command(k, 7)); // CBN_DROPDOWN
                    }
                    Kind::Track { .. } => {
                        self.drag = Some(k);
                        self.set_track(k, x);
                        out.push(self.track_notify(k, 5));
                    }
                    Kind::List { items, sel, top } => {
                        let row = *top + (y - r[1] - 2) / ROW;
                        if row >= 0 && (row as usize) < items.len() {
                            *sel = row;
                            out.push(self.command(k, 1)); // LBN_SELCHANGE
                        }
                        self.focus = Some(k);
                    }
                    Kind::Edit { .. } => self.focus = Some(k),
                    _ => {}
                }
            }
            0x202 => {
                if let Some(k) = self.drag.take() {
                    out.push(self.track_notify(k, 4)); // TB_THUMBPOSITION
                    out.push(self.track_notify(k, 8)); // TB_ENDTRACK
                } else if let Some(k) = self.pressed.take() {
                    if self.hit(x, y) == Some(k) {
                        self.pad_binds = Some(k);
                        self.click(k, out);
                    }
                }
            }
            0x20a => {
                let lines = -((m.wp >> 16) as i16 as i32) / 120;
                let target = self.controls.iter().position(|c| c.drop_rect().is_some()).or_else(|| self.hit(x, y));
                if let Some(k) = target {
                    let rows = match self.controls[k].kind {
                        Kind::Combo { drop, .. } => (drop - 4) / ROW,
                        _ => (self.controls[k].rect[3] - self.controls[k].rect[1] - 4) / ROW,
                    };
                    if let Kind::List { items, top, .. } | Kind::Combo { items, top, .. } = &mut self.controls[k].kind {
                        *top = (*top + lines * 3).clamp(0, (items.len() as i32 - rows).max(0));
                    }
                }
            }
            0x100 => match m.wp {
                0x09 if draw::modern_preview() || self.themed_menu() => {
                    self.focus_next(user32::key_down(0x10));
                }
                0x20 if draw::modern_preview() || self.themed_menu() => {
                    if let Some(k) = self.focus.filter(|&k| self.controls[k].interactive() && matches!(self.controls[k].kind, Kind::Push { .. } | Kind::Check { .. } | Kind::Radio { .. })) {
                        self.click(k, out);
                    }
                }
                0x1b => {
                    if self.settings_tab {
                        if let Some(k) = self.find(PREFERENCES_OK).filter(|&k| self.controls[k].interactive()) {
                            self.click(k, out);
                        }
                    } else if let Some(k) = self.button(false) {
                        self.click(k, out);
                    } else if self.proc_ == 0 {
                        self.result = Some(2);
                    } else {
                        out.push(Notify { dialog: self.hwnd, msg: WM_COMMAND, wp: 2, lp: 0 });
                    }
                }
                0x0d => {
                    if self.themed_menu() && self.focus.is_some_and(|k| self.controls[k].interactive() && matches!(self.controls[k].kind, Kind::Push { .. })) {
                        self.click(self.focus.unwrap(), out);
                    } else if let Some(k) = self.button(true) {
                        self.click(k, out);
                    } else if self.proc_ == 0 {
                        self.result = self.controls.iter().find(|c| matches!(c.kind, Kind::Push { .. })).map(|c| c.id);
                    } else {
                        out.push(Notify { dialog: self.hwnd, msg: WM_COMMAND, wp: 1, lp: 0 });
                    }
                }
                0x08 => {
                    if let Some(k) = self.focus.filter(|&k| matches!(self.controls[k].kind, Kind::Edit { .. })) {
                        self.controls[k].text.pop();
                        out.push(self.command(k, 0x300)); // EN_CHANGE
                    } else if let Some(k) = self.focus.filter(|&k| self.controls[k].typed_combo()) {
                        let c = &mut self.controls[k];
                        if let Kind::Combo { whole, .. } = &mut c.kind {
                            if std::mem::take(whole) {
                                c.text.clear();
                            } else {
                                c.text.pop();
                            }
                        }
                        out.push(self.command(k, 5)); // CBN_EDITCHANGE
                    }
                }
                0x26 | 0x28 => {
                    let d = if m.wp == 0x26 { -1 } else { 1 };
                    // (an empty list has nothing to select)
                    if let Some(k) = self.focus.filter(|&k| matches!(&self.controls[k].kind, Kind::List { items, .. } if !items.is_empty())) {
                        if let Kind::List { items, sel, .. } = &mut self.controls[k].kind {
                            *sel = (*sel + d).clamp(0, items.len() as i32 - 1);
                        }
                        out.push(self.command(k, 1));
                    }
                }
                _ => {}
            },
            0x102 => {
                let ch = m.wp as u8;
                if let Some(k) = self.focus.filter(|&k| matches!(self.controls[k].kind, Kind::Edit { .. })) {
                    if let Kind::Edit { limit } = self.controls[k].kind {
                        if ch >= 32 && ch != 127 && (self.controls[k].text.len() as u32) < limit {
                            self.controls[k].text.push(ch as char);
                            out.push(self.command(k, 0x300));
                        }
                    }
                } else if let Some(k) = self.focus.filter(|&k| self.controls[k].typed_combo()) {
                    let c = &mut self.controls[k];
                    if let Kind::Combo { whole, .. } = &mut c.kind {
                        if ch >= 32 && ch != 127 {
                            if std::mem::take(whole) {
                                c.text.clear();
                            }
                            c.text.push(ch as char);
                            out.push(self.command(k, 5)); // CBN_EDITCHANGE
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

impl Dialog {
    /// The pad starts at the focus, else at the default button.
    fn pad_start(&mut self) {
        self.pad = self
            .focus
            .filter(|&k| self.controls[k].interactive())
            .or_else(|| self.button(true))
            .or_else(|| self.controls.iter().position(|c| c.interactive()));
        self.hot = self.pad;
    }

    /// A waits for the pad button to bind to the box it clicked.
    fn pad_binding(&self) -> bool {
        self.pad_binds.is_some_and(|k| self.controls.get(k).is_some_and(|c| c.inverted))
    }

    /// Gamepad input (issue #8): the D-pad or left stick goes from control to control (left
    /// and right move a slider or choose in a combo box, up and down in a list or an open
    /// combo list), A acts when it goes up (as a click; the Controller dialog would take a
    /// held A as the key to bind), B is Esc. While a box waits for a key to bind (shown
    /// inverted) the pad belongs to it.
    fn pad_input(&mut self, e: PadEvent, out: &mut Vec<Notify>) {
        if trace() {
            log!("dialog {:#x}: pad {e:?} at {:?} binding {:?}", self.hwnd, self.pad, self.pad_binds);
        }
        if self.pad_binding() {
            self.pad_down = false;
            return;
        }
        self.pad_binds = None;
        // an open combo list
        if let Some(k) = self.controls.iter().position(|c| c.drop_rect().is_some()) {
            match e {
                PadEvent::Dir((0, dy)) => {
                    if let Kind::Combo { items, sel, top, drop, .. } = &mut self.controls[k].kind {
                        let rows = ((*drop - 4) / ROW).max(1);
                        *sel = (*sel + dy).clamp(0, (items.len() as i32 - 1).max(0));
                        *top = (*top).clamp(*sel - rows + 1, *sel).max(0);
                    }
                }
                PadEvent::A(true) => self.pad_down = true,
                PadEvent::A(false) if self.pad_down => {
                    self.pad_down = false;
                    if let Kind::Combo { open, .. } = &mut self.controls[k].kind {
                        *open = false;
                    }
                    self.controls[k].sync_combo();
                    out.push(self.command(k, 1)); // CBN_SELCHANGE
                    out.push(self.command(k, 8)); // CBN_CLOSEUP
                }
                PadEvent::B => {
                    if let Kind::Combo { open, .. } = &mut self.controls[k].kind {
                        *open = false;
                    }
                    out.push(self.command(k, 8));
                }
                _ => {}
            }
            return;
        }
        let Some(k) = self.pad.filter(|&k| self.controls[k].interactive()) else {
            match e {
                // the first input only shows where the pad is: the focus, else the default button
                PadEvent::Dir(_) | PadEvent::A(true) => self.pad_start(),
                PadEvent::B => self.input(&Msg { hwnd: self.hwnd, msg: 0x100, wp: 0x1b, lp: 0 }, out),
                PadEvent::A(false) => {}
            }
            self.pad_down = false;
            return;
        };
        match e {
            PadEvent::Dir(d) => {
                let c = &mut self.controls[k];
                let rect = c.rect;
                match &mut c.kind {
                    Kind::Track { lo, hi, pos } if d.0 != 0 => {
                        let step = ((*hi - *lo) / 20).max(1);
                        *pos = (*pos + d.0 * step).clamp(*lo, *hi);
                        out.push(self.track_notify(k, 4)); // TB_THUMBPOSITION
                        out.push(self.track_notify(k, 8)); // TB_ENDTRACK
                        return;
                    }
                    Kind::List { items, sel, top } if d.1 != 0 && (0..items.len() as i32).contains(&(*sel + d.1)) => {
                        let rows = ((rect[3] - rect[1] - 4) / ROW).max(1);
                        *sel += d.1;
                        *top = (*top).clamp(*sel - rows + 1, *sel).max(0);
                        out.push(self.command(k, 1)); // LBN_SELCHANGE
                        return;
                    }
                    _ => {}
                }
                let usable: Vec<usize> = (0..self.controls.len()).filter(|&i| self.controls[i].interactive()).collect();
                let rects: Vec<_> = usable
                    .iter()
                    .map(|&i| {
                        let f = self.controls[i].face();
                        (f[0], f[1], f[2] - f[0], f[3] - f[1])
                    })
                    .collect();
                let cur = usable.iter().position(|&i| i == k);
                let came = self.pad_came.and_then(|(i, way)| Some((usable.iter().position(|&u| u == i)?, way)));
                if let Some(n) = super::menupad::nearest(&rects, cur, came, (0, 0), d) {
                    if usable[n] != k {
                        self.menu_sound();
                    }
                    self.pad_came = Some((k, d));
                    self.pad = Some(usable[n]);
                    self.hot = self.pad;
                }
                self.pad_down = false;
                self.pressed = None;
            }
            PadEvent::A(true) => {
                self.pad_down = true;
                self.pressed = Some(k);
            }
            PadEvent::A(false) => {
                if !std::mem::take(&mut self.pad_down) {
                    return;
                }
                self.pressed = None;
                // the presses the game has not read yet (A, the way here) are used up; a box
                // that waits for a key after this click takes the next pad button
                super::dinput::forget_presses();
                self.pad_binds = Some(k);
                match &mut self.controls[k].kind {
                    Kind::Combo { open, top, sel, items, drop, .. } => {
                        *open = true;
                        let rows = (*drop - 4) / ROW;
                        *top = (*sel - 2).clamp(0, (items.len() as i32 - rows).max(0));
                        out.push(self.command(k, 7)); // CBN_DROPDOWN
                    }
                    Kind::List { .. } | Kind::Edit { .. } => self.focus = Some(k),
                    Kind::Track { .. } => {}
                    _ => {
                        extend::pad_click(self, k);
                        self.click(k, out);
                    }
                }
            }
            PadEvent::B => {
                self.pad_down = false;
                self.pressed = None;
                self.input(&Msg { hwnd: self.hwnd, msg: 0x100, wp: 0x1b, lp: 0 }, out);
            }
        }
    }
}

fn input_point(lp: u32) -> (i32, i32) {
    let (fw, fh) = super::window::frame_size();
    let (sx, sw) = super::window::overlay_span(fw, fh);
    let x = ((lp & 0xffff) as i16 as i32 - sx as i32) * OV_W / sw.max(1) as i32;
    let y = (lp >> 16) as i16 as i32 * OV_H / fh.max(1) as i32;
    (x, y)
}

/// The interactive control under a mouse message, in the topmost dialog.
pub fn control_at(lp: u32) -> Option<u32> {
    let (x, y) = input_point(lp);
    let s = stack();
    let d = s.dialogs.last()?;
    d.hit(x, y).map(|k| d.controls[k].id)
}

/// What the game's messages do to a control; returns the result.
fn control_message(d: &mut Dialog, k: usize, msg: u32, wp: u32, lp: u32, out: &mut Vec<Notify>) -> u32 {
    let m = mem();
    let text_of = |p: u32| if p == 0 { String::new() } else { cstr(p) };
    // copy a string to a guest buffer of `n` bytes (n = 0: unknown size)
    let give = |p: u32, s: &str, n: u32| put_cstr(p, s, if n == 0 { s.len() as u32 + 1 } else { n });
    let c = &mut d.controls[k];
    match msg {
        WM_SETTEXT => {
            c.text = text_of(lp);
            // the control repaints: an InvertRect over it is gone
            c.inverted = false;
            1
        }
        WM_GETTEXT => give(lp, &c.text, wp),
        WM_GETTEXTLENGTH => c.text.len() as u32,
        0x30 | 0x31 => 0, // WM_SETFONT, WM_GETFONT
        // buttons
        0xf0 => c.check,
        0xf1 => {
            c.check = wp;
            0
        }
        0xf2 => c.check,
        0xf3 | 0xf4 => 0,
        0xf5 => {
            d.click(k, out);
            0
        }
        // trackbars
        0x400..=0x41f if matches!(c.kind, Kind::Track { .. }) => {
            let Kind::Track { lo, hi, pos } = &mut c.kind else { unreachable!() };
            match msg {
                0x400 => *pos as u32,
                0x401 => *lo as u32,
                0x402 => *hi as u32,
                0x405 => {
                    *pos = (lp as i32).clamp(*lo, *hi);
                    0
                }
                0x406 => {
                    *lo = (lp & 0xffff) as i16 as i32;
                    *hi = (lp >> 16) as i16 as i32;
                    *pos = (*pos).clamp(*lo, *hi);
                    0
                }
                0x407 => {
                    *lo = lp as i32;
                    0
                }
                0x408 => {
                    *hi = lp as i32;
                    0
                }
                _ => 0,
            }
        }
        // edit
        0xc5 => {
            if let Kind::Edit { limit } = &mut c.kind {
                *limit = if wp == 0 { 0x7fff } else { wp };
            }
            0
        }
        // list and combo boxes share their messages, at different numbers
        _ => {
            let combo = matches!(c.kind, Kind::Combo { .. });
            let op = match (combo, msg) {
                (true, 0x143) | (false, 0x180) => "add",
                (true, 0x144) | (false, 0x182) => "delete",
                (true, 0x146) | (false, 0x18b) => "count",
                (true, 0x147) | (false, 0x188) => "getsel",
                (true, 0x148) | (false, 0x189) => "gettext",
                (true, 0x149) | (false, 0x18a) => "textlen",
                (true, 0x14a) | (false, 0x181) => "insert",
                (true, 0x14b) | (false, 0x184) => "reset",
                (true, 0x14c) | (false, 0x18f) => "find",
                (true, 0x14d) | (false, 0x18c) => "select",
                (true, 0x14e) | (false, 0x186) => "setsel",
                (true, 0x150) | (false, 0x199) => "getdata",
                (true, 0x151) | (false, 0x19a) => "setdata",
                (true, 0x158) | (false, 0x1a2) => "findexact",
                (true, 0x14f) => "dropdown",
                (true, 0x157) => "dropped",
                (false, 0x197) => "settop",
                (false, 0x18e) => "gettop",
                _ => "",
            };
            if op.is_empty() {
                if super::trace_api() {
                    log!("dialog: message {msg:#x} to control {} not handled", c.id);
                }
                return 0;
            }
            if let Kind::Combo { open, .. } = &mut c.kind {
                match op {
                    "dropdown" => {
                        *open = wp != 0;
                        return 1;
                    }
                    "dropped" => return *open as u32,
                    _ => {}
                }
            }
            if let Kind::List { top, .. } = &mut c.kind {
                match op {
                    "settop" => {
                        *top = wp as i32;
                        return 0;
                    }
                    "gettop" => return *top as u32,
                    _ => {}
                }
            }
            let Some((items, sel)) = c.items() else { return 0 };
            let get = |i: u32| items.get(i as usize);
            let find = |items: &Vec<(String, u32)>, start: u32, s: &str, exact: bool| -> u32 {
                let n = items.len();
                let from = if start == ERR { 0 } else { start as usize + 1 };
                (0..n)
                    .map(|k| (from + k) % n.max(1))
                    .find(|&k| {
                        let t = items[k].0.to_ascii_lowercase();
                        let s = s.to_ascii_lowercase();
                        if exact { t == s } else { t.starts_with(&s) }
                    })
                    .map_or(ERR, |k| k as u32)
            };
            let r = match op {
                "add" => {
                    items.push((text_of(lp), 0));
                    items.len() as u32 - 1
                }
                "insert" => {
                    let at = if wp == ERR { items.len() } else { (wp as usize).min(items.len()) };
                    items.insert(at, (text_of(lp), 0));
                    at as u32
                }
                "delete" => {
                    if (wp as usize) < items.len() {
                        items.remove(wp as usize);
                        if *sel >= items.len() as i32 {
                            *sel = -1;
                        }
                        items.len() as u32
                    } else {
                        ERR
                    }
                }
                "count" => items.len() as u32,
                "getsel" => *sel as u32,
                "setsel" => {
                    if (wp as usize) < items.len() {
                        *sel = wp as i32;
                        wp
                    } else {
                        *sel = -1;
                        ERR
                    }
                }
                "gettext" => get(wp).map_or(ERR, |t| give(lp, &t.0.clone(), 0)),
                "textlen" => get(wp).map_or(ERR, |t| t.0.len() as u32),
                "reset" => {
                    items.clear();
                    *sel = -1;
                    0
                }
                "find" | "findexact" => find(items, wp, &text_of(lp), op == "findexact"),
                "select" => {
                    let k = find(items, wp, &text_of(lp), false);
                    if k != ERR {
                        *sel = k as i32;
                    }
                    k
                }
                "getdata" => get(wp).map_or(ERR, |t| t.1),
                "setdata" => match items.get_mut(wp as usize) {
                    Some(t) => {
                        t.1 = lp;
                        1
                    }
                    None => ERR,
                },
                _ => {
                    let _ = m;
                    0
                }
            };
            if matches!(op, "setsel" | "select") {
                c.sync_combo();
            }
            r
        }
    }
}

// ---- running dialogs ------------------------------------------------------------------------------

/// Send the collected messages to the dialog procedures (with the state unlocked).
fn deliver(c: &mut Cpu, out: Vec<Notify>) {
    for n in out {
        if trace() {
            log!("dialog {:#x}: message {:#x} {:#x} {:#x}", n.dialog, n.msg, n.wp, n.lp);
        }
        let proc_ = stack().dialogs.iter().find(|d| d.hwnd == n.dialog).map(|d| d.proc_);
        if let Some(p) = proc_.filter(|&p| p != 0) {
            guest_call(c, p, &[n.dialog, n.msg, n.wp, n.lp]);
        }
        stack().dirty = true;
    }
}

fn redraw() {
    let mut s = stack();
    s.dirty = false;
    let img = if s.dialogs.is_empty() {
        None
    } else if s.dialogs.len() == 1 && s.dialogs[0].themed_menu() {
        let scale = super::alternative_menu::RENDER_SCALE;
        Some((draw::render_quit_scaled(&s.dialogs[0]), OV_W as u32 * scale, OV_H as u32 * scale))
    } else if draw::modern_dialogs(&s.dialogs) {
        let scale = super::alternative_menu::RENDER_SCALE;
        Some((draw::render_scaled(&s.dialogs), OV_W as u32 * scale, OV_H as u32 * scale))
    } else {
        Some((draw::render(&s.dialogs), OV_W as u32, OV_H as u32))
    };
    drop(s);
    super::window::set_overlay(img);
}

fn is_input(msg: u32) -> bool {
    (0x100..=0x109).contains(&msg) || (0x200..=0x20e).contains(&msg)
}

/// Show a dialog and run it until it ends; returns its result.
fn run(c: &mut Cpu, mut d: Dialog, param: u32) -> u32 {
    let hwnd = d.hwnd;
    let first = d.controls.first().map_or(0, |c| c.hwnd);
    let proc_ = d.proc_;
    d.settings_tab = d.template == PREFERENCES && SETTINGS_OPENING.swap(false, Ordering::SeqCst);
    d.focus = d.controls.iter().position(|c| c.interactive());
    stack().dialogs.push(d);
    if proc_ != 0 {
        guest_call(c, proc_, &[hwnd, WM_INITDIALOG, first, param]);
    }
    // opened by gamepad: it chooses here at once (and the Controller dialog does not take its
    // first button as a binding)
    let by_pad = super::menupad::pad_last();
    if let Some(d) = stack().dialogs.iter_mut().find(|d| d.hwnd == hwnd) {
        extend::init(d);
        d.configure_settings_tab();
        if by_pad {
            d.pad_start();
        }
    }
    redraw();
    let mut phase = draw::caret_phase();
    loop {
        let done = stack().dialogs.iter().find(|d| d.hwnd == hwnd).and_then(|d| d.result.map(|r| (r, d.switch_to)));
        if let Some((r, destination)) = done {
            stack().dialogs.retain(|d| d.hwnd != hwnd);
            if let Some(destination) = destination {
                super::alternative_menu::select(destination);
            }
            redraw();
            return r;
        }
        let then = stack().dialogs.iter_mut().find(|d| d.hwnd == hwnd).and_then(|d| d.then.take());
        match then {
            Some(extend::After::Open(template, p)) => {
                open(c, ResId::Id(template), p, 0);
            }
            Some(extend::After::Call(f, args)) => {
                guest_call(c, f, &args);
                stack().dirty = true;
            }
            Some(extend::After::Ours(template)) => {
                show(c, template, extend::template(template), 0, 0);
            }
            Some(extend::After::Gamepad) => {
                use crate::platform::gamepad;
                let mut secondary = false;
                loop {
                    gamepad::select_secondary(secondary);
                    gamepad::begin(c);
                    let result = open(c, ResId::Id(gamepad::CONTROLLER), gamepad::CONTROLLER_PROC.at(), 0);
                    gamepad::end();
                    if result != extend::GAMEPAD_SECONDARY {
                        break;
                    }
                    secondary = !secondary;
                }
            }
            None => {}
        }
        // every message waiting is handled before the dialog is drawn again: with V-Sync a draw
        // waits for the screen's refresh, and one mouse move a draw left the highlight trailing
        // behind the mouse (issue #57)
        let mut wait = Duration::from_millis(10);
        while let Some(m) = user32::next_message(c, wait) {
            wait = Duration::ZERO;
            if m.msg == 0xBFC4 && settings_preferences_active() {
                let mut out = Vec::new();
                if let Some(top) = stack().dialogs.last_mut().filter(|d| d.hwnd == hwnd) {
                    top.quit_from_settings(&mut out);
                }
                deliver(c, out);
                // Only defer Quit if the Preferences OK handler actually closed the dialog.
                if stack().dialogs.iter().any(|d| d.hwnd == hwnd && d.settings_tab && d.result.is_some()) {
                    SETTINGS_QUIT.store(true, Ordering::SeqCst);
                }
            } else if m.msg == 0xBFC7 {
                let mut out = Vec::new();
                if let Some(section) = super::alternative_menu::Section::ALL.get(m.wp as usize).copied() {
                    if let Some(top) = stack().dialogs.last_mut() {
                        top.switch_settings_tab(section, &mut out);
                    }
                }
                deliver(c, out);
                // An OK handler can reject the changes and leave Preferences open.
                // Do not switch tabs later if that happens.
                if let Some(d) = stack().dialogs.iter_mut().find(|d| d.hwnd == hwnd) {
                    if d.result.is_none() {
                        d.switch_to = None;
                    }
                }
            } else if is_input(m.msg) {
                let mut out = Vec::new();
                let sound = if let Some(top) = stack().dialogs.last_mut() {
                    top.input(&m, &mut out);
                    std::mem::take(&mut top.sound_pending)
                } else {
                    false
                };
                if sound {
                    guest_call(c, Us(0x409cf0).at(), &[0]);
                }
                stack().dirty = true;
                deliver(c, out);
            } else if m.msg == user32::WM_CLOSE && m.hwnd == user32::main_window() {
                // the window's close button: like Esc in the dialog
                let mut out = Vec::new();
                let sound = if let Some(top) = stack().dialogs.last_mut() {
                    top.input(&Msg { hwnd: m.hwnd, msg: 0x100, wp: 0x1b, lp: 0 }, &mut out);
                    std::mem::take(&mut top.sound_pending)
                } else {
                    false
                };
                if sound {
                    guest_call(c, Us(0x409cf0).at(), &[0]);
                }
                deliver(c, out);
            } else {
                user32::dispatch(c, &m);
            }
            // the dialog ended or opens another: that goes first
            let s = stack();
            if s.dialogs.iter().find(|d| d.hwnd == hwnd).is_none_or(|d| d.result.is_some() || d.then.is_some()) {
                break;
            }
        }
        let pad = super::menupad::dialog_events();
        if !pad.is_empty() {
            let mut out = Vec::new();
            for e in pad {
                let sound = if let Some(top) = stack().dialogs.last_mut() {
                    top.pad_input(e, &mut out);
                    std::mem::take(&mut top.sound_pending)
                } else {
                    false
                };
                if sound {
                    guest_call(c, Us(0x409cf0).at(), &[0]);
                }
            }
            stack().dirty = true;
            deliver(c, out);
        }
        // the caret blinks in a focused text
        if draw::caret_phase() != phase {
            phase = draw::caret_phase();
            let mut s = stack();
            if let Some(top) = s.dialogs.last() {
                let typed = |c: &Control| matches!(c.kind, Kind::Edit { .. }) || c.typed_combo();
                if top.focus.is_some_and(|k| typed(&top.controls[k])) {
                    s.dirty = true;
                }
            }
        }
        // the pause bar's intro animation draws until it is done
        if stack().dialogs.iter().any(|d| d.intro() < 1.0) {
            stack().dirty = true;
        }
        if stack().dirty {
            redraw();
        }
    }
}

/// Whether `hwnd` is one of ours (a dialog or one of its controls).
pub fn owns(hwnd: u32) -> bool {
    hwnd & 0xffff_0000 == 0x00da_0000
}

/// Find the dialog and control (None: the dialog itself) of a window handle.
fn locate(s: &Stack, hwnd: u32) -> Option<(usize, Option<usize>)> {
    let di = s.dialogs.iter().position(|d| d.hwnd == hwnd & !0xff)?;
    let k = hwnd & 0xff;
    if k == 0 { Some((di, None)) } else { (k as usize <= s.dialogs[di].controls.len()).then_some((di, Some(k as usize - 1))) }
}

/// SendMessage to a dialog or control.
pub fn send(c: &mut Cpu, hwnd: u32, msg: u32, wp: u32, lp: u32) -> u32 {
    let mut s = stack();
    let Some((di, k)) = locate(&s, hwnd) else { return 0 };
    match k {
        None => {
            let p = s.dialogs[di].proc_;
            drop(s);
            if p != 0 { guest_call(c, p, &[hwnd, msg, wp, lp]) } else { 0 }
        }
        Some(k) => {
            let mut out = Vec::new();
            let r = control_message(&mut s.dialogs[di], k, msg, wp, lp, &mut out);
            s.dirty = true;
            drop(s);
            deliver(c, out);
            r
        }
    }
}

/// Run `f` on a control (or the dialog's own fields when `hwnd` is the dialog).
pub fn with<R>(hwnd: u32, f: impl FnOnce(&mut Dialog, Option<usize>) -> R) -> Option<R> {
    let mut s = stack();
    let (di, k) = locate(&s, hwnd)?;
    s.dirty = true;
    Some(f(&mut s.dialogs[di], k))
}

/// Whether the Controller dialog may take a pad button as a binding: only for the box the mouse
/// or A clicked last, once (else the box waiting when the dialog opens took the pad's first
/// move as its binding).
pub fn pad_capture() -> bool {
    stack().dialogs.last().is_none_or(|d| d.pad_binding())
}

/// A pad button was bound: the pad chooses again.
pub fn pad_captured() {
    if let Some(d) = stack().dialogs.last_mut() {
        d.pad_binds = None;
    }
}

/// Whether the topmost dialog shows a control chosen by gamepad.
pub fn pad_shown() -> bool {
    stack().dialogs.last().is_some_and(|d| d.pad.is_some())
}

/// Whether Settings-opened Preferences is the topmost dialog.
pub fn settings_preferences_active() -> bool {
    stack().dialogs.last().is_some_and(|d| d.settings_tab && d.result.is_none())
}

/// Run the game's menu Settings callback and mark only its Preferences dialog.
pub fn open_settings(c: &mut Cpu) {
    SETTINGS_QUIT.store(false, Ordering::SeqCst);
    SETTINGS_OPENING.store(true, Ordering::SeqCst);
    guest_call(c, Us(0x409bd0).at(), &[0, 0]);
    SETTINGS_OPENING.store(false, Ordering::SeqCst);
    if SETTINGS_QUIT.swap(false, Ordering::SeqCst) && !any_open() {
        guest_call(c, super::autosave::QUIT_MENU.at(), &[0, 0]);
    }
}

/// Whether the modern Help prompt is open.
pub fn help_open() -> bool {
    is_open(MODERN_HELP)
}

/// Whether the modern main-menu Quit confirmation is open.
pub fn quit_confirmation_open() -> bool {
    is_open(MODERN_QUIT)
}

/// Whether the pause bar is in a dialog stack, including beneath a submenu.
fn has_pause(dialogs: &[Dialog]) -> bool {
    dialogs.iter().any(|d| d.template == 166)
}

/// Whether the modern pause bar (including any open submenu) is visible.
pub fn modern_pause_open() -> bool {
    let s = stack();
    has_pause(&s.dialogs) && draw::modern_dialogs(&s.dialogs)
}

/// The blue pause backdrop is wanted: the modern pause bar is open, or the game has just
/// paused (state 8) and its own purple pause picture would show before the bar opens.
pub fn pause_backdrop() -> bool {
    if !super::alternative_menu::enabled() {
        return false;
    }
    let paused = mem().rd32(Us(0x511fb8).at()) == 8;
    (paused && (!any_open() || modern_pause_open())) || modern_pause_open()
}

/// Whether any dialog is open.
pub fn any_open() -> bool {
    !stack().dialogs.is_empty()
}

/// Whether a dialog made from template `template` is open.
pub fn is_open(template: u32) -> bool {
    stack().dialogs.iter().any(|d| d.template == template)
}

/// The text of control `id` in the open dialog made from template `template`.
pub fn text_in(template: u32, id: u32) -> Option<String> {
    let mut s = stack();
    let d = s.dialogs.iter_mut().rev().find(|d| d.template == template)?;
    d.control(id).map(|c| c.text.clone())
}

/// The window rectangle of a dialog or control, in overlay pixels.
pub fn rect(hwnd: u32) -> Option<[i32; 4]> {
    with(hwnd, |d, k| k.map_or(d.rect, |k| d.controls[k].rect))
}

// ---- imports --------------------------------------------------------------------------------------

fn dialog_box_param(c: &mut Cpu) -> u32 {
    let (tmpl, proc_, param) = (arg(c, 1), arg(c, 3), arg(c, 4));
    open(c, ResId::from_guest(tmpl), proc_, param)
}

/// Build dialog `id` and run it with procedure `proc_` until it ends.
fn open(c: &mut Cpu, id: ResId, proc_: u32, param: u32) -> u32 {
    let Some((at, size)) = resource(ResId::Id(5), id) else {
        log!("warn: DialogBoxParamA: dialog {id:?} not found");
        return ERR;
    };
    let Some(mut t) = Template::parse(mem().slice(at, size as usize)) else {
        log!("warn: DialogBoxParamA: dialog {id:?} cannot be read");
        return ERR;
    };
    let tid = if let ResId::Id(n) = id { n } else { 0 };
    if trace() {
        log!("dialog {id:?} opens");
    }
    extend::adjust(tid, &mut t);
    show(c, tid, t, proc_, param)
}

/// Ask which Help resource to open. Returned IDs 10-12 select a resource; 2 cancels.
pub fn help_choices(c: &mut Cpu) -> u32 {
    let button = |id, text: &str, y| Item {
        class: Class::Button,
        id,
        text: text.into(),
        style: WS_VISIBLE | 0x0001_0000,
        ex_style: 0,
        rect: [10, y, 160, 14],
    };
    let t = Template {
        style: WS_CAPTION,
        title: "Help".into(),
        rect: [0, 0, 180, 86],
        font: None,
        items: vec![
            button(10, "Help Video", 7),
            button(11, "Credits Video", 25),
            button(12, "PS1 Manual", 43),
            button(2, "Cancel", 61),
        ],
    };
    let modern = super::alternative_menu::enabled()
        && super::alternative_menu::section() != super::alternative_menu::Section::Classic;
    show(c, if modern { MODERN_HELP } else { 0 }, t, 0, 0)
}

/// The game's menu Help callback (plays the mode's rules video when its second argument is 0).
pub const HELP: Us = Us(0x409bf0);
const VIDEO_PLAY: Us = Us(0x408800);
const CREDITS_NAME: Us = Us(0x48c8ec);
const VIDEO_MODE: Us = Us(0x48c894);
const FULLSCREEN_FLAG: Us = Us(0x4a0060);
const MANUAL_URL: &str = "https://oldgamesdownload.com/wp-content/uploads/manuals/future-cop-lapd_ps1_manual_en_af1.pdf";

fn open_manual() {
    use std::process::Command;
    let r = if cfg!(windows) {
        Command::new("cmd").args(["/C", "start", "", MANUAL_URL]).spawn()
    } else {
        Command::new(if cfg!(target_os = "macos") { "open" } else { "xdg-open" }).arg(MANUAL_URL).spawn()
    };
    if let Err(e) = r {
        log!("warn: cannot open the manual: {e}");
    }
}

/// Hook of the Help callback: choose between the help video, the credits and the PS1 manual.
pub fn help(c: &mut Cpu) {
    if mem().rd32(c.r[ESP] + 8) != 0 || user32::main_window() == 0 {
        call_original(c, HELP.at());
        return;
    }
    match help_choices(c) {
        10 => call_original(c, HELP.at()),
        choice => {
            match choice {
                11 => {
                    // as the game's own help video call: same window arguments, credits.mpg
                    let m = mem();
                    m.wr32(VIDEO_MODE.at(), 0xffff_ffff);
                    let flag = if m.rd8(FULLSCREEN_FLAG.at()) != 0 { 0x3c } else { 0x40 };
                    guest_call(c, VIDEO_PLAY.at(), &[CREDITS_NAME.at(), 0, flag, 0x1e, 0x200, 0x120]);
                }
                12 => open_manual(),
                _ => {}
            }
            // the original is not called: emulate its ret
            c.r[ESP] += 4;
        }
    }
}

/// Build a dialog from template `t` (resource id or one of ours: `tid`) and run it.
fn show(c: &mut Cpu, tid: u32, t: Template, proc_: u32, param: u32) -> u32 {
    let hwnd = {
        let mut s = stack();
        s.serial = s.serial.wrapping_add(1);
        0x00da_0000 | (s.serial & 0xff) << 8
    };
    run(c, Dialog::new(hwnd, tid, proc_, &t), param)
}

fn end_dialog(c: &mut Cpu) -> u32 {
    let (h, r) = (arg(c, 0), arg(c, 1));
    with(h, |d, _| d.result = Some(r)).is_some() as u32
}

fn get_dlg_item(c: &mut Cpu) -> u32 {
    let (h, id) = (arg(c, 0), arg(c, 1));
    with(h, |d, _| d.find(id).map_or(0, |k| d.controls[k].hwnd)).unwrap_or(0)
}

fn item(h: u32, id: u32) -> u32 {
    with(h, |d, _| d.find(id).map_or(0, |k| d.controls[k].hwnd)).unwrap_or(0)
}

fn set_dlg_item_text(c: &mut Cpu) -> u32 {
    let (h, id, p) = (arg(c, 0), arg(c, 1), arg(c, 2));
    let i = item(h, id);
    if i == 0 {
        return 0;
    }
    send(c, i, WM_SETTEXT, 0, p);
    1
}

fn get_dlg_item_text(c: &mut Cpu) -> u32 {
    let (h, id, p, n) = (arg(c, 0), arg(c, 1), arg(c, 2), arg(c, 3));
    let i = item(h, id);
    if i == 0 {
        return 0;
    }
    send(c, i, WM_GETTEXT, n, p)
}

fn send_dlg_item_message(c: &mut Cpu) -> u32 {
    let (h, id, msg, wp, lp) = (arg(c, 0), arg(c, 1), arg(c, 2), arg(c, 3), arg(c, 4));
    let i = item(h, id);
    if i == 0 {
        return 0;
    }
    send(c, i, msg, wp, lp)
}

fn check_dlg_button(c: &mut Cpu) -> u32 {
    let (h, id, v) = (arg(c, 0), arg(c, 1), arg(c, 2));
    let i = item(h, id);
    if i != 0 {
        send(c, i, 0xf1, v, 0);
    }
    (i != 0) as u32
}

fn is_dlg_button_checked(c: &mut Cpu) -> u32 {
    let (h, id) = (arg(c, 0), arg(c, 1));
    let i = item(h, id);
    if i == 0 { 0 } else { send(c, i, 0xf0, 0, 0) }
}

/// MessageBoxA as one of our dialogs: the text and the buttons its type asks for.
fn message_box(c: &mut Cpu) -> u32 {
    let (text, title, kind) = (cstr(arg(c, 1)), if arg(c, 2) != 0 { cstr(arg(c, 2)) } else { String::new() }, arg(c, 3));
    log!("MessageBox [{title}] {text}");
    let buttons: &[(&str, u32)] = match kind & 0xf {
        1 => &[("OK", 1), ("Cancel", 2)],
        2 => &[("Abort", 3), ("Retry", 4), ("Ignore", 5)],
        3 => &[("Yes", 6), ("No", 7), ("Cancel", 2)],
        4 => &[("Yes", 6), ("No", 7)],
        5 => &[("Retry", 4), ("Cancel", 2)],
        _ => &[("OK", 1)],
    };
    if user32::main_window() == 0 {
        return buttons[0].1;
    }
    // lay it out in dialog units like a template: text lines, then a row of buttons
    let modern_quit = arg(c, 1) == Us(0x488c14).at()
        && super::alternative_menu::enabled()
        && super::alternative_menu::section() != super::alternative_menu::Section::Classic;
    let lines: Vec<&str> = text.lines().collect();
    let width = (lines.iter().map(|l| draw::text_width(l) * 2 / 3 + 1).max().unwrap_or(0).max(buttons.len() as i32 * 56) + 20)
        .max(if modern_quit { 240 } else { 0 });
    let th = lines.len() as i32 * 9;
    let mut items: Vec<Item> = lines
        .iter()
        .enumerate()
        .map(|(k, l)| Item { class: Class::Static, id: u32::MAX, text: l.to_string(), style: WS_VISIBLE | 1, ex_style: 0, rect: [10, 10 + 9 * k as i32, width - 20, 9] })
        .collect();
    let bx = (width - buttons.len() as i32 * 56 + 6) / 2;
    for (k, &(t, id)) in buttons.iter().enumerate() {
        items.push(Item { class: Class::Button, id, text: t.into(), style: WS_VISIBLE | (k == 0) as u32 | if modern_quit { 0x0001_0000 } else { 0 }, ex_style: 0, rect: [bx + 56 * k as i32, th + 18, 50, 14] });
    }
    let t = Template { style: if title.is_empty() { 0 } else { WS_CAPTION }, title, rect: [0, 0, width, th + 40], font: None, items };
    show(c, if modern_quit { MODERN_QUIT } else { 0 }, t, 0, 0)
}

#[cfg(test)]
mod keyboard_focus_tests {
    use super::*;

    #[test]
    fn pause_backdrop_tracks_pause_including_submenus() {
        let t = Template { style: 0, title: String::new(), rect: [0, 0, 100, 50], font: None, items: vec![] };
        let pause = Dialog::new(0x00da_0100, 166, 0, &t);
        let submenu = Dialog::new(0x00da_0200, 101, 0, &t);
        assert!(!has_pause(&[]));
        assert!(!has_pause(std::slice::from_ref(&submenu)));
        assert!(has_pause(std::slice::from_ref(&pause)));
        assert!(has_pause(&[pause, submenu]));
    }

    #[test]
    fn settings_tab_hides_cancel_and_queues_game_ok_for_tab_change() {
        use crate::platform::alternative_menu::Section;
        let button = |id, text: &str| Item {
            class: Class::Button, id, text: text.into(), style: WS_VISIBLE,
            ex_style: 0, rect: [0, 0, 30, 14],
        };
        let template = Template {
            style: 0, title: String::new(), rect: [0, 0, 100, 50], font: None,
            items: vec![button(PREFERENCES_OK, "OK"), button(PREFERENCES_CANCEL, "Cancel")],
        };
        let mut normal = Dialog::new(0x00da_0100, PREFERENCES, 0x1234, &template);
        normal.configure_settings_tab();
        let mut out = Vec::new();
        normal.switch_settings_tab(Section::Mission, &mut out);
        assert!(normal.controls[1].visible);
        assert!(out.is_empty());
        assert_eq!(normal.switch_to, None);

        let mut settings = Dialog::new(0x00da_0200, PREFERENCES, 0x1234, &template);
        settings.settings_tab = true;
        settings.configure_settings_tab();
        assert!(!settings.controls[1].visible);
        settings.switch_settings_tab(Section::Settings, &mut out);
        assert!(out.is_empty());
        // An empty text avoids invoking the real preferences persistence in this unit test.
        settings.controls[0].text.clear();
        // Use a dummy non-Preferences template to exercise the outgoing command without guest state.
        settings.template = 0;
        settings.switch_settings_tab(Section::Mission, &mut out);
        assert_eq!(settings.switch_to, Some(Section::Mission));
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].wp, PREFERENCES_OK);
        assert_eq!(out[0].msg, WM_COMMAND);
    }

    #[test]
    fn preferences_contains_restart_required_modern_ui_checkbox() {
        let item = |id, class, rect| Item {
            class, id, text: String::new(), style: WS_VISIBLE,
            ex_style: 0, rect,
        };
        let mut template = Template {
            style: 0, title: String::new(), rect: [0, 0, 280, 180], font: None,
            items: vec![
                item(1111, Class::Static, [8, 12, 80, 8]),
                item(1023, Class::ComboBox, [8, 22, 100, 60]),
                item(PREFERENCES_OK, Class::Button, [170, 160, 45, 14]),
                item(PREFERENCES_CANCEL, Class::Button, [220, 160, 45, 14]),
            ],
        };
        extend::adjust(PREFERENCES, &mut template);
        let checkbox = template.items.iter().find(|i| i.id == extend::MODERN_UI).unwrap();
        let ok = template.items.iter().find(|i| i.id == PREFERENCES_OK).unwrap();
        assert!(checkbox.text.contains("restart"));
        assert!(checkbox.rect[1] + checkbox.rect[3] <= ok.rect[1]);
        assert!(checkbox.rect[1] + checkbox.rect[3] <= template.rect[3]);
        let d = Dialog::new(0x00da_0100, PREFERENCES, 0x1234, &template);
        let control = &d.controls[d.find(extend::MODERN_UI).unwrap()];
        assert!(control.ours && control.interactive());
        assert!(matches!(control.kind, Kind::Check { auto: true }));
    }

    #[test]
    fn quit_from_settings_uses_preferences_ok_only_when_available() {
        let button = Item {
            class: Class::Button, id: PREFERENCES_OK, text: String::new(), style: WS_VISIBLE,
            ex_style: 0, rect: [0, 0, 30, 14],
        };
        let template = Template {
            style: 0, title: String::new(), rect: [0, 0, 100, 50], font: None,
            items: vec![button],
        };
        let mut d = Dialog::new(0x00da_0100, 0, 0x1234, &template);
        let mut out = Vec::new();
        d.quit_from_settings(&mut out);
        assert!(out.is_empty());
        d.settings_tab = true;
        d.quit_from_settings(&mut out);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].wp, PREFERENCES_OK);
        out.clear();
        d.result = Some(1);
        d.quit_from_settings(&mut out);
        assert!(out.is_empty());
        d.result = None;
        d.controls[0].enabled = false;
        d.quit_from_settings(&mut out);
        assert!(out.is_empty());
    }

    #[test]
    fn themed_prompts_request_sounds_for_navigation_and_activation() {
        let button = |id, x| Item {
            class: Class::Button, id, text: id.to_string(),
            style: WS_VISIBLE | 0x0001_0000, ex_style: 0, rect: [x, 10, 30, 14],
        };
        let t = Template {
            style: 0, title: String::new(), rect: [0, 0, 100, 50], font: None,
            items: vec![button(10, 10), button(11, 55)],
        };
        for template in [MODERN_QUIT, MODERN_HELP, 0] {
            let mut d = Dialog::new(0x00da_0100, template, 0, &t);
            let themed = template != 0;
            d.focus_next(false);
            assert_eq!(std::mem::take(&mut d.sound_pending), themed);
            d.pad_start();
            d.pad_input(PadEvent::Dir((1, 0)), &mut Vec::new());
            assert_eq!(d.pad, Some(1));
            assert_eq!(std::mem::take(&mut d.sound_pending), themed);
            d.click(1, &mut Vec::new());
            assert_eq!(d.result, Some(11));
            assert_eq!(std::mem::take(&mut d.sound_pending), themed);
        }
    }

    #[test]
    fn tab_focus_wraps_and_skips_hidden_disabled_and_non_tab_controls() {
        let button = |id, style| Item {
            class: Class::Button,
            id,
            text: id.to_string(),
            style,
            ex_style: 0,
            rect: [0, id as i32 * 12, 30, 10],
        };
        let t = Template {
            style: 0,
            title: String::new(),
            rect: [0, 0, 100, 100],
            font: None,
            items: vec![
                button(1, WS_VISIBLE | 0x0001_0000),
                button(2, WS_VISIBLE | WS_DISABLED | 0x0001_0000),
                button(3, 0x0001_0000),
                button(4, WS_VISIBLE),
                button(5, WS_VISIBLE | 0x0001_0000),
            ],
        };
        let mut d = Dialog::new(0x00da_0100, 0, 0, &t);
        d.focus_next(false);
        assert_eq!(d.focus, Some(0));
        d.focus_next(false);
        assert_eq!(d.focus, Some(4));
        d.focus_next(false);
        assert_eq!(d.focus, Some(0));
        d.focus_next(true);
        assert_eq!(d.focus, Some(4));
    }
}

pub const IMPORTS: &[Import] = &[
    ("DialogBoxParamA", 5, dialog_box_param),
    ("EndDialog", 2, end_dialog),
    ("GetDlgItem", 2, get_dlg_item),
    ("SetDlgItemTextA", 3, set_dlg_item_text),
    ("GetDlgItemTextA", 4, get_dlg_item_text),
    ("SendDlgItemMessageA", 5, send_dlg_item_message),
    ("CheckDlgButton", 3, check_dlg_button),
    ("IsDlgButtonChecked", 2, is_dlg_button_checked),
    ("MessageBoxA", 4, message_box),
];
