//! The game's menus by gamepad (issue #8). The main menu only knows the mouse: the window
//! procedure passes WM_MOUSEMOVE to 0x40bb40 (hover) and the buttons to 0x40bbe0, which test
//! the items of the menu shown. Here the D-pad or the left stick moves the mouse from item to
//! item (the nearest in that direction, its centre), A is the left button there; a gold frame
//! in the overlay shows the item (the game draws no hover look) and the window system's cursor
//! is hidden until the real mouse moves. While a video plays, A is Space (skips it). Input goes in as the window's own (`window::Input`),
//! so the game cannot tell it from the mouse.
//!
//! The menu shown: [0x511e44], four panels (null when unused). A panel: items +0xc, their
//! count +0x10. An item (0x2c bytes): kind +4, x +8, y +0xc, its pictures +0x10 (three image
//! ids per state: normal, ...), state count +0x14 (i16), state +0x16 (i16), flags +0x18
//! (4 | 8: not there, 1 pressed, 2 under the mouse), action +0x20. Its size is its picture's
//! (0x40b990: the first of the three found by 0x414450 in the image table [0x499aa4]).

use crate::ver::Us;
use super::dialog::{OV_H, OV_W};
use super::window::Input;
use super::{dialog, log, mem};
use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Nonzero while the menu is up (the window procedure passes the mouse to it only then).
const MENU_UP: Us = Us(0x499a9c);
const MENU: Us = Us(0x511e44);
/// The mouse as the menu last saw it (frame pixels).
const MOUSE: Us = Us(0x499a90);
/// The image table and whether images are loaded (0x414450).
const IMAGES: Us = Us(0x499aa4);
const IMAGES_LOADED: Us = Us(0x4a0038);
/// The video playing (0x408af0): graph, flags (bit 0: playing).
const VIDEO: Us = Us(0x499740);
const VIDEO_FLAGS: Us = Us(0x499750);

const ITEM_SIZE: u32 = 0x2c;

/// our pad buttons (`dinput`)
const A: u32 = 1 << 3;
const B: u32 = 1 << 2;
const UP: u32 = 1 << 11;
const DOWN: u32 = 1 << 12;
const LEFT: u32 = 1 << 13;
const RIGHT: u32 = 1 << 14;

/// A held direction moves again after this, then every `REPEAT`.
const FIRST_REPEAT: Duration = Duration::from_millis(300);
const REPEAT: Duration = Duration::from_millis(120);
/// Separate engage and release thresholds prevent jitter around the stick threshold.
const STICK: f32 = 0.5;
const STICK_RELEASE: f32 = 0.35;

fn trace() -> bool {
    static T: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *T.get_or_init(|| std::env::var_os("FCOP_PAD_LOG").is_some_and(|v| v != "0"))
}

struct State {
    buttons: u32,
    /// the direction held (dx, dy) and when it moves next
    dir: Option<((i32, i32), Instant)>,
    /// A went down as the left button (released as one too)
    clicked: bool,
    /// A went down as Space (a video)
    space: bool,
    /// the item chosen by pad (None once the real mouse moves)
    focus: Option<Rect>,
    /// the item the overlay's frame is around
    drawn: Option<Rect>,
    /// the pad was used after the mouse
    pad_last: bool,
    /// the item the pad came from to `focus`, and the direction
    came: Option<(Rect, (i32, i32))>,
}

static STATE: Mutex<State> = Mutex::new(State {
    buttons: 0,
    dir: None,
    clicked: false,
    space: false,
    focus: None,
    drawn: None,
    pad_last: false,
    came: None,
});

/// An item's rectangle (x, y, w, h).
pub type Rect = (i32, i32, i32, i32);

fn video_playing() -> bool {
    let m = mem();
    m.rd32(VIDEO.at()) != 0 && m.rd8(VIDEO_FLAGS.at()) & 1 != 0
}

/// The image with id `id` (0x414450), 0 if none.
fn image(id: u32) -> u32 {
    let m = mem();
    let table = m.rd32(IMAGES.at());
    if m.rd8(IMAGES_LOADED.at()) == 0 || table == 0 || id < 1 || id > m.rd32(table) {
        return 0;
    }
    m.rd32(m.rd32(table + 4) + (id - 1) * 4)
}

/// The items of the menu shown that the mouse can hit.
fn items() -> Vec<Rect> {
    let m = mem();
    let menu = m.rd32(MENU.at());
    if menu == 0 {
        return Vec::new();
    }
    let mut v = Vec::new();
    for p in 0..4 {
        let panel = m.rd32(menu + 4 * p);
        if panel == 0 {
            continue;
        }
        let (first, count) = (m.rd32(panel + 0xc), m.rd32(panel + 0x10) as i32);
        for k in 0..count.clamp(0, 256) as u32 {
            let it = first + k * ITEM_SIZE;
            if m.rd32(it + 0x18) & 0xc != 0 {
                continue;
            }
            let state = m.rd16(it + 0x16) as i16 as i32 as u32;
            let pics = m.rd32(it + 0x10) + state.wrapping_mul(12);
            let Some(img) = (0..3)
                .map(|n| image(m.rd32(pics + 4 * n)))
                .find(|&i| i != 0)
            else {
                continue;
            };
            let (w, h) = (m.rd32(img + 0x18) as i32, m.rd32(img + 0x1c) as i32);
            if w > 0 && h > 0 {
                v.push((m.rd32(it + 8) as i32, m.rd32(it + 0xc) as i32, w, h));
            }
        }
    }
    v
}

fn next_map(current: u8, count: u8, forward: bool) -> Option<u8> {
    if count == 0 || current >= count {
        return None;
    }
    Some(if forward { (current + 1) % count } else { (current + count - 1) % count })
}

/// Queue a normal click on the game's map item, leaving its selection handler in charge.
pub fn select_adjacent_map(input: &mut VecDeque<Input>, forward: bool) {
    use super::alternative_menu::{self, Mode};
    let Some(progress) = alternative_menu::progress() else { return };
    let (current, count) = match progress.mode {
        Mode::CrimeWar => (progress.crime_selected, progress.crime_war.min(7) + 1),
        Mode::PrecinctAssault => (progress.precinct_map, 6),
        Mode::Unknown => return,
    };
    let Some(target) = current.and_then(|n| next_map(n, count, forward)) else { return };
    let m = mem();
    let menu = m.rd32(MENU.at());
    if menu == 0 { return; }
    for p in 0..4 {
        let panel = m.rd32(menu + 4 * p);
        if panel == 0 { continue; }
        let (first, count) = (m.rd32(panel + 0xc), m.rd32(panel + 0x10).min(256));
        for k in 0..count {
            let it = first + k * ITEM_SIZE;
            if m.rd32(it + 0x20) != Us(0x40a7f0).at()
                || m.rd32(it) != target as u32 || m.rd32(it + 0x18) & 0xc != 0 {
                continue;
            }
            let state = m.rd16(it + 0x16) as i16 as i32 as u32;
            let pics = m.rd32(it + 0x10) + state.wrapping_mul(12);
            let Some(img) = (0..3).map(|n| image(m.rd32(pics + 4 * n))).find(|&i| i != 0) else { continue };
            let (w, h) = (m.rd32(img + 0x18) as i32, m.rd32(img + 0x1c) as i32);
            if w <= 0 || h <= 0 { continue; }
            let x = m.rd32(it + 8) as i32 + w / 2;
            let y = m.rd32(it + 0xc) as i32 + h / 2;
            input.push_back(Input::Move(x, y));
            input.push_back(Input::Button(0, true));
            input.push_back(Input::Button(0, false));
            return;
        }
    }
}

fn centre(r: &Rect) -> (i32, i32) {
    (r.0 + r.2 / 2, r.1 + r.3 / 2)
}

/// The way the pad came to the item it is on: from which one, in which direction (going the
/// opposite way leads back there).
pub type Came = Option<(usize, (i32, i32))>;

/// The rectangle to go to from `cur` (or, with none, from the point `from`) in direction `d`.
/// First the ones in the same row (column) ahead, the nearest; else the nearest wholly ahead,
/// sideways distance counting double. The opposite of the
/// way the pad came leads back. From outside every rectangle: the one nearest the point.
/// (Dialogs use it too.)
pub fn nearest(rects: &[Rect], cur: Option<usize>, came: Came, from: (i32, i32), d: (i32, i32)) -> Option<usize> {
    let inside = |r: &Rect| from.0 >= r.0 && from.0 < r.0 + r.2 && from.1 >= r.1 && from.1 < r.1 + r.3;
    let Some(cur) = cur.or_else(|| rects.iter().position(inside)) else {
        return (0..rects.len()).min_by_key(|&k| {
            let c = centre(&rects[k]);
            (c.0 - from.0).pow(2) + (c.1 - from.1).pow(2)
        });
    };
    if let Some((back, way)) = came {
        if way == (-d.0, -d.1) && back != cur && back < rects.len() {
            return Some(back);
        }
    }
    let r = rects[cur];
    let rc = centre(&r);
    // a rectangle's extent along an axis (0 x, 1 y)
    let span = |q: &Rect, axis: usize| if axis == 0 { (q.0, q.0 + q.2) } else { (q.1, q.1 + q.3) };
    let (along, across) = if d.0 != 0 { (0, 1) } else { (1, 0) };
    let sign = d.0 + d.1;
    (0..rects.len())
        .filter(|&k| k != cur)
        .filter_map(|k| {
            let q = rects[k];
            let c = centre(&q);
            let (dx, dy) = (c.0 - rc.0, c.1 - rc.1);
            let ahead = dx * d.0 + dy * d.1;
            if ahead <= 0 {
                return None;
            }
            let side = (dx * d.1 - dy * d.0).abs();
            // the gap between them in the direction (< 0: they overlap), and sideways
            let (a, b) = (span(&r, along), span(&q, along));
            let gap = if sign > 0 { b.0 - a.1 } else { a.0 - b.1 };
            let (a, b) = (span(&r, across), span(&q, across));
            let apart = (b.0 - a.1).max(a.0 - b.1).max(0);
            // one in another row (column) must lie wholly ahead
            if apart > 0 && gap < 0 {
                return None;
            }
            Some(((apart > 0, gap.max(0) + 2 * apart, side), k))
        })
        .min_by_key(|e| e.0)
        .map(|e| e.1)
}

fn direction(buttons: u32, stick: [f32; 2], previous: Option<(i32, i32)>) -> Option<(i32, i32)> {
    let d = if buttons & UP != 0 {
        (0, -1)
    } else if buttons & DOWN != 0 {
        (0, 1)
    } else if buttons & LEFT != 0 {
        (-1, 0)
    } else if buttons & RIGHT != 0 {
        (1, 0)
    } else if let Some((x, y)) = previous.filter(|&(x, y)| {
        let along = stick[0] * x as f32 + stick[1] * y as f32;
        let across = (stick[0] * y as f32 - stick[1] * x as f32).abs();
        along >= STICK_RELEASE && across < along + 0.15
    }) {
        (x, y)
    } else if stick[0].abs().max(stick[1].abs()) < STICK {
        return None;
    } else if stick[0].abs() > stick[1].abs() {
        (stick[0].signum() as i32, 0)
    } else {
        (0, stick[1].signum() as i32)
    };
    Some(d)
}

/// The real mouse moved: the cursor shows where it is, the focus frame goes.
pub fn mouse_moved() {
    let mut s = STATE.lock().unwrap();
    s.focus = None;
    s.came = None;
    s.pad_last = false;
    super::alternative_menu::set_hint(None);
    super::alternative_menu::set_quit_focus(false);
    super::alternative_menu::set_help_focus(false);
}

/// Whether the pad was used after the mouse (a dialog opened then starts with the pad's frame).
pub fn pad_last() -> bool {
    STATE.lock().unwrap().pad_last
}

/// What the window shows after a `step`.
pub struct Step {
    /// Start state from the same controller used for menu navigation.
    pub start: bool,
    /// Whether the main menu owns controller input, rather than gameplay.
    pub main_menu: bool,
    /// the focus frame is shown (the window system's cursor is hidden then: it would stay
    /// elsewhere)
    pub focus: bool,
    /// a new overlay (ARGB, OV_W x OV_H; None: none), if it changed
    pub overlay: Option<Option<Vec<u32>>>,
}

/// After the pads were read (main thread, every pump): the menu's input from them, and the
/// focus frame drawn around the item chosen.
pub fn step(input: &mut VecDeque<Input>) -> Step {
    let main_menu = mem().rd8(MENU_UP.at()) != 0 && mem().rd32(Us(0x511fb8).at()) == 0;
    let sectioned = main_menu && !video_playing() && !dialog::any_open() && super::alternative_menu::enabled();
    let settings_tab = dialog::settings_preferences_active();
    let (pad, sony) = super::dinput::menu_state(if sectioned { 0x7fff } else if settings_tab { (1 << 6) | (1 << 7) } else { 0 });
    let (buttons, stick) = (pad.buttons, [pad.stick[0], pad.stick[1]]);
    let mut s = STATE.lock().unwrap();
    let pressed = buttons & !s.buttons;
    let released = s.buttons & !buttons;
    s.buttons = buttons;
    let d = direction(buttons, stick, s.dir.map(|(d, _)| d));
    if pressed != 0 || d.is_some() && d != s.dir.map(|(d, _)| d) {
        s.pad_last = true;
    }
    if sectioned && (pressed != 0 || d.is_some() || pad.start || pad.stick[2].abs().max(pad.stick[3].abs()) >= STICK) {
        super::alternative_menu::set_hint(sony);
    }
    // a release ends what its press began, wherever the game is now
    if released & A != 0 {
        if std::mem::take(&mut s.clicked) {
            input.push_back(Input::Button(0, false));
        }
        if std::mem::take(&mut s.space) {
            input.push_back(space(false));
        }
    }
    let m = mem();
    let video = video_playing();
    if video && pressed & A != 0 {
        s.space = true;
        input.push_back(space(true));
    }
    let now = Instant::now();
    if dialog::any_open() {
        if settings_tab {
            let direction = if pressed & (1 << 6) != 0 {
                Some(false)
            } else if pressed & (1 << 7) != 0 {
                Some(true)
            } else {
                None
            };
            if let Some(forward) = direction {
                let sections = super::alternative_menu::Section::ALL;
                let index = super::alternative_menu::Section::Settings as usize;
                input.push_back(Input::SettingsTab(sections[(index + if forward { 1 } else { sections.len() - 1 }) % sections.len()]));
            }
        }
        super::alternative_menu::set_quit_focus(false);
        super::alternative_menu::set_help_focus(false);
        // the overlay is the dialogs' now (cleared when the last one closes); they take the
        // pad's input in their modal loop
        s.drawn = None;
        s.focus = None;
        let mut ev = DIALOG.lock().unwrap();
        if let Some(d) = repeat(&mut s, d, now) {
            ev.push_back(PadEvent::Dir(d));
        }
        if pressed & A != 0 {
            ev.push_back(PadEvent::A(true));
        }
        if released & A != 0 {
            ev.push_back(PadEvent::A(false));
        }
        if pressed & B != 0 {
            ev.push_back(PadEvent::B);
        }
        return Step {
            start: pad.start,
            main_menu,
            focus: dialog::pad_shown(),
            overlay: None,
        };
    }
    if sectioned && !s.clicked {
        if pressed & (1 << 6) != 0 {
            super::alternative_menu::cycle(false);
            input.push_back(Input::MenuSound);
            if super::alternative_menu::section() == super::alternative_menu::Section::Settings {
                input.push_back(Input::Preferences);
            }
        } else if pressed & (1 << 7) != 0 {
            super::alternative_menu::cycle(true);
            input.push_back(Input::MenuSound);
            if super::alternative_menu::section() == super::alternative_menu::Section::Settings {
                input.push_back(Input::Preferences);
            }
        }
    }
    let mut items = if video || m.rd8(MENU_UP.at()) == 0 {
        Vec::new()
    } else {
        items()
    };
    if sectioned {
        let section = super::alternative_menu::section();
        let progress = super::alternative_menu::progress();
        let sky_captain = progress.as_ref().is_some_and(|p| p.sky_captain);
        let single_player = progress.as_ref().is_some_and(|p| p.single_player);
        items.retain(|&r| super::alternative_menu::display_rect(section, sky_captain, single_player, r).is_some());
        if section == super::alternative_menu::Section::Mission {
            items.extend([super::alternative_menu::MAP_PREV, super::alternative_menu::MAP_NEXT]);
            if progress.as_ref().is_some_and(|p| p.mode == super::alternative_menu::Mode::PrecinctAssault) {
                items.push(super::alternative_menu::TUTORIAL);
            }
        } else if section == super::alternative_menu::Section::Stats {
            items.extend([
                super::alternative_menu::STATS_GENERAL,
                super::alternative_menu::STATS_CRIME,
                super::alternative_menu::STATS_PRECINCT,
                super::alternative_menu::STATS_ACHIEVEMENTS,
            ]);
            if matches!(super::alternative_menu::stats_page(), super::alternative_menu::StatsPage::CrimeWar | super::alternative_menu::StatsPage::PrecinctAssault) {
                items.extend([super::alternative_menu::STATS_PREV, super::alternative_menu::STATS_NEXT]);
            }
        }
        if section != super::alternative_menu::Section::Classic {
            items.push(super::alternative_menu::HELP);
            items.push(super::alternative_menu::QUIT);
        }
    }
    let display = |r: Rect| {
        if sectioned {
            let section = super::alternative_menu::section();
            if (r == super::alternative_menu::QUIT || r == super::alternative_menu::HELP) && section != super::alternative_menu::Section::Classic {
                return r;
            }
            if section == super::alternative_menu::Section::Mission
                && (r == super::alternative_menu::MAP_PREV || r == super::alternative_menu::MAP_NEXT) {
                let mode = super::alternative_menu::progress().map_or(super::alternative_menu::Mode::Unknown, |p| p.mode);
                return super::alternative_menu::map_button_display(mode, r == super::alternative_menu::MAP_NEXT);
            }
            if section == super::alternative_menu::Section::Mission && r == super::alternative_menu::TUTORIAL {
                return r;
            }
            if section == super::alternative_menu::Section::Stats {
                return r;
            }
            let progress = super::alternative_menu::progress();
            super::alternative_menu::display_rect(section,
                progress.as_ref().is_some_and(|p| p.sky_captain),
                progress.as_ref().is_some_and(|p| p.single_player), r).unwrap_or(r)
        } else {
            r
        }
    };
    // the menu changed under the frame: no focus
    if s.focus.is_some_and(|f| !items.contains(&f)) {
        s.focus = None;
    }
    if !items.is_empty() {
        if let Some(d) = repeat(&mut s, d, now) {
            let shown: Vec<Rect> = items.iter().copied().map(display).collect();
            let from = s.focus.map_or((m.rd32(MOUSE.at()) as i32, m.rd32(MOUSE.at() + 4) as i32), |f| centre(&display(f)));
            let cur = s.focus.and_then(|f| items.iter().position(|&r| r == f));
            let came = s.came.and_then(|(r, way)| Some((items.iter().position(|&q| q == r)?, way)));
            if let Some(r) = nearest(&shown, cur, came, from, d).map(|k| items[k]) {
                if sectioned && s.focus != Some(r)
                    && ((super::alternative_menu::section() == super::alternative_menu::Section::Mission
                        && (r == super::alternative_menu::MAP_PREV || r == super::alternative_menu::MAP_NEXT || r == super::alternative_menu::TUTORIAL))
                        || super::alternative_menu::section() == super::alternative_menu::Section::Stats) {
                    input.push_back(Input::MenuSound);
                }
                if sectioned && s.focus != Some(r) && r == super::alternative_menu::QUIT
                    && super::alternative_menu::section() != super::alternative_menu::Section::Stats {
                    input.push_back(Input::MenuSound);
                }
                s.came = s.focus.map(|f| (f, d));
                let (x, y) = centre(&r);
                if trace() {
                    log!("menu pad: {d:?} from {from:?} to {x},{y} ({} items)", items.len());
                }
                if r != super::alternative_menu::QUIT && r != super::alternative_menu::HELP && (!sectioned || (super::alternative_menu::section() != super::alternative_menu::Section::Stats
                    && (super::alternative_menu::section() != super::alternative_menu::Section::Mission
                        || (r != super::alternative_menu::MAP_PREV && r != super::alternative_menu::MAP_NEXT && r != super::alternative_menu::TUTORIAL)))) {
                    input.push_back(Input::Move(x, y));
                }
                s.focus = Some(r);
            }
        }
        if pressed & A != 0 && !s.clicked {
            if s.focus.is_none() {
                let from = (m.rd32(MOUSE.at()) as i32, m.rd32(MOUSE.at() + 4) as i32);
                let r = items.iter().copied().find(|r| {
                    from.0 >= r.0 && from.0 < r.0 + r.2 && from.1 >= r.1 && from.1 < r.1 + r.3
                }).or_else(|| nearest(&items, None, None, from, (0, 1)).map(|k| items[k]));
                if let Some(r) = r {
                    let (x, y) = centre(&r);
                    input.push_back(Input::Move(x, y));
                    s.focus = Some(r);
                }
            }
            if sectioned && s.focus == Some(super::alternative_menu::HELP) {
                input.push_back(Input::MenuSound);
                input.push_back(Input::HelpMenu);
            } else if sectioned && s.focus == Some(super::alternative_menu::QUIT) {
                input.push_back(Input::MenuSound);
                input.push_back(Input::QuitMenu);
            } else if sectioned && super::alternative_menu::section() == super::alternative_menu::Section::Stats {
                match s.focus {
                    Some(r) if r == super::alternative_menu::STATS_GENERAL => {
                        super::alternative_menu::select_stats_page(super::alternative_menu::StatsPage::General);
                        input.push_back(Input::MenuSound);
                    }
                    Some(r) if r == super::alternative_menu::STATS_CRIME => input.push_back(Input::StatsMode(true)),
                    Some(r) if r == super::alternative_menu::STATS_PRECINCT => input.push_back(Input::StatsMode(false)),
                    Some(r) if r == super::alternative_menu::STATS_ACHIEVEMENTS => {
                        super::alternative_menu::select_stats_page(super::alternative_menu::StatsPage::Achievements);
                        input.push_back(Input::MenuSound);
                    }
                    Some(r) if r == super::alternative_menu::STATS_PREV => select_adjacent_map(input, false),
                    Some(r) if r == super::alternative_menu::STATS_NEXT => select_adjacent_map(input, true),
                    _ => {}
                }
            } else if sectioned && super::alternative_menu::section() == super::alternative_menu::Section::Mission
                && s.focus == Some(super::alternative_menu::TUTORIAL) {
                input.push_back(Input::MenuSound);
                input.push_back(Input::Tutorial);
            } else if sectioned && super::alternative_menu::section() == super::alternative_menu::Section::Mission
                && s.focus.is_some_and(|r| r == super::alternative_menu::MAP_PREV || r == super::alternative_menu::MAP_NEXT) {
                select_adjacent_map(input, s.focus == Some(super::alternative_menu::MAP_NEXT));
            } else {
                s.clicked = true;
                input.push_back(Input::Button(0, true));
            }
        }
    } else {
        s.dir = None;
        s.came = None;
    }
    super::alternative_menu::set_quit_focus(sectioned && s.focus == Some(super::alternative_menu::QUIT));
    super::alternative_menu::set_help_focus(sectioned && s.focus == Some(super::alternative_menu::HELP));
    let drawn = if sectioned {
        let progress = super::alternative_menu::progress();
        let sky_captain = progress.as_ref().is_some_and(|p| p.sky_captain);
        let single_player = progress.as_ref().is_some_and(|p| p.single_player);
        s.focus.and_then(|r| {
            if r == super::alternative_menu::QUIT || r == super::alternative_menu::HELP {
                None
            } else if super::alternative_menu::section() == super::alternative_menu::Section::Stats {
                Some(r)
            } else if super::alternative_menu::section() == super::alternative_menu::Section::Mission
                && (r == super::alternative_menu::MAP_PREV || r == super::alternative_menu::MAP_NEXT) {
                Some(super::alternative_menu::map_button_display(
                    progress.as_ref().map_or(super::alternative_menu::Mode::Unknown, |p| p.mode),
                    r == super::alternative_menu::MAP_NEXT,
                ))
            } else if super::alternative_menu::section() == super::alternative_menu::Section::Mission
                && r == super::alternative_menu::TUTORIAL {
                Some(r)
            } else {
                super::alternative_menu::display_rect(super::alternative_menu::section(), sky_captain, single_player, r)
            }
        })
    } else {
        s.focus
    };
    let overlay = (s.drawn != drawn).then(|| drawn.map(frame_around));
    s.drawn = drawn;
    Step {
        start: pad.start,
        main_menu,
        focus: s.focus.is_some(),
        overlay,
    }
}

/// A direction held: when it moves (at once, again after `FIRST_REPEAT`, then every `REPEAT`).
fn repeat(s: &mut State, d: Option<(i32, i32)>, now: Instant) -> Option<(i32, i32)> {
    let Some(d) = d else {
        s.dir = None;
        return None;
    };
    let wait = match s.dir {
        Some((was, at)) if was == d => (now >= at).then_some(REPEAT)?,
        _ => FIRST_REPEAT,
    };
    s.dir = Some((d, now + wait));
    Some(d)
}

/// The pad's input for the topmost dialog.
#[derive(Clone, Copy, Debug)]
pub enum PadEvent {
    Dir((i32, i32)),
    /// A down / up
    A(bool),
    B,
}

static DIALOG: Mutex<VecDeque<PadEvent>> = Mutex::new(VecDeque::new());

/// The pad's input for dialogs since the last call.
pub fn dialog_events() -> Vec<PadEvent> {
    DIALOG.lock().unwrap().drain(..).collect()
}

/// The focus frame around item r, as an overlay (ARGB, OV_W x OV_H).
fn frame_around(r: Rect) -> Vec<u32> {
    let mut px = vec![0u32; (OV_W * OV_H) as usize];
    // gold, 2 pixels wide, with a soft pixel either side
    let rings = [
        (4, 0x60ff_d040),
        (3, 0xffff_d040),
        (2, 0xffff_d040),
        (1, 0x60ff_d040),
    ];
    for (grow, colour) in rings {
        let (x0, y0, x1, y1) = (
            r.0 - grow,
            r.1 - grow,
            r.0 + r.2 - 1 + grow,
            r.1 + r.3 - 1 + grow,
        );
        for y in y0..=y1 {
            for x in x0..=x1 {
                let edge = x == x0 || x == x1 || y == y0 || y == y1;
                if edge && (0..OV_W).contains(&x) && (0..OV_H).contains(&y) {
                    px[(y * OV_W + x) as usize] = colour;
                }
            }
        }
    }
    px
}

fn space(down: bool) -> Input {
    Input::Key {
        vk: 0x20,
        scan: 0x39,
        down,
        repeat: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> State {
        State {
            buttons: 0, dir: None, clicked: false, space: false,
            focus: None, drawn: None, pad_last: false, came: None,
        }
    }

    #[test]
    fn map_sequence_wraps_and_rejects_invalid_values() {
        assert_eq!(next_map(0, 4, false), Some(3));
        assert_eq!(next_map(3, 4, true), Some(0));
        assert_eq!(next_map(1, 4, true), Some(2));
        assert_eq!(next_map(0, 1, false), Some(0));
        assert_eq!(next_map(4, 4, true), None);
        assert_eq!(next_map(0, 0, true), None);
    }

    #[test]
    fn stick_hysteresis_and_direction_changes() {
        let right = Some((1, 0));
        assert_eq!(direction(0, [0.49, 0.0], None), None);
        assert_eq!(direction(0, [0.6, 0.0], None), right);
        assert_eq!(direction(0, [0.4, 0.0], right), right);
        assert_eq!(direction(0, [0.3, 0.0], right), None);
        assert_eq!(direction(0, [0.5, 0.54], right), right);
        assert_eq!(direction(0, [0.2, 0.8], right), Some((0, 1)));
        assert_eq!(direction(LEFT, [0.8, 0.0], right), Some((-1, 0)));
    }

    #[test]
    fn repeat_is_immediate_then_delayed_and_resets() {
        let mut s = state();
        let now = Instant::now();
        let right = Some((1, 0));
        assert_eq!(repeat(&mut s, right, now), right);
        assert_eq!(repeat(&mut s, right, now + FIRST_REPEAT - Duration::from_millis(1)), None);
        assert_eq!(repeat(&mut s, right, now + FIRST_REPEAT), right);
        assert_eq!(repeat(&mut s, right, now + FIRST_REPEAT + REPEAT), right);
        assert_eq!(repeat(&mut s, None, now + FIRST_REPEAT + REPEAT), None);
        assert_eq!(repeat(&mut s, right, now + FIRST_REPEAT + REPEAT), right);
    }
}
