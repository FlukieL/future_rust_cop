//! Drawing dialogs into an ARGB overlay, in the style of the game's menu: dark blue panels,
//! light blue outlines, pale text.

use super::font::{FIRST, GLYPHS};
use super::{Control, Dialog, Kind, OV_H, OV_W, ROW};

const PANEL: u32 = 0xf40a_1440;
const CAPTION: u32 = 0xf01c_3c9c;
const EDGE: u32 = 0xff3c_64d2;
const EDGE_HI: u32 = 0xff6a_9cff;
const FACE: u32 = 0xff0c_1e5a;
const FACE_HOT: u32 = 0xff1a_3a9a;
const FACE_DOWN: u32 = 0xff2e_58c8;
const WELL: u32 = 0xff05_0a28;
const TEXT: u32 = 0xffe8_f0ff;
const TEXT_OFF: u32 = 0xff5a_6a9a;
const MARK: u32 = 0xff7f_d0ff;
const SELECT: u32 = 0xff2e_58c8;
/// the gamepad's focus frame
const PAD: u32 = 0xffff_d040;
const PAD_SOFT: u32 = 0x60ff_d040;

struct Canvas {
    px: Vec<u32>,
    /// x0 y0 x1 y1: drawing stays inside
    clip: [i32; 4],
    modern: bool,
}

impl Canvas {
    fn put(&mut self, x: i32, y: i32, c: u32) {
        let k = self.clip;
        if x >= k[0] && x < k[2] && y >= k[1] && y < k[3] {
            let p = &mut self.px[(y * OV_W + x) as usize];
            *p = over(*p, c);
        }
    }

    fn fill(&mut self, r: [i32; 4], c: u32) {
        for y in r[1]..r[3] {
            for x in r[0]..r[2] {
                self.put(x, y, c);
            }
        }
    }

    fn controller_icon(&mut self, cell: usize, playstation: bool, x: i32, y: i32, size: i32) {
        let Some(atlas) = super::controller_glyphs::atlas(playstation) else { return };
        if size <= 0 || cell >= 20 { return; }
        let (sx, sy) = ((cell % 4) * 128, (cell / 4) * 128);
        for dy in 0..size {
            for dx in 0..size {
                let px = sx + (dx as usize * 128 / size as usize);
                let py = sy + (dy as usize * 128 / size as usize);
                let i = (py * 512 + px) * 4;
                let [r, g, b, a] = [atlas[i], atlas[i + 1], atlas[i + 2], atlas[i + 3]];
                if a != 0 {
                    self.put(x + dx, y + dy, (a as u32) << 24 | (r as u32) << 16 | (g as u32) << 8 | b as u32);
                }
            }
        }
    }

    /// A subtle vertical gradient used by the opt-in dialog preview.
    fn gradient(&mut self, r: [i32; 4], top: u32, bottom: u32) {
        let height = (r[3] - r[1]).max(1) as u32;
        for y in r[1]..r[3] {
            let t = (y - r[1]) as u32;
            let channel = |shift: u32| -> u32 {
                let a = (top >> shift) & 255u32;
                let b = (bottom >> shift) & 255u32;
                ((a * (height - t) + b * t) / height) << shift
            };
            let color = channel(24) | channel(16) | channel(8) | channel(0);
            self.fill([r[0], y, r[2], y + 1], color);
        }
    }

    fn frame(&mut self, r: [i32; 4], c: u32) {
        self.fill([r[0], r[1], r[2], r[1] + 1], c);
        self.fill([r[0], r[3] - 1, r[2], r[3]], c);
        self.fill([r[0], r[1] + 1, r[0] + 1, r[3] - 1], c);
        self.fill([r[2] - 1, r[1] + 1, r[2], r[3] - 1], c);
    }

    /// Text with its top left at (x, y), clipped to `r`.
    fn text(&mut self, x: i32, y: i32, s: &str, c: u32, r: [i32; 4]) {
        let keep = self.clip;
        self.clip = [r[0].max(keep[0]), r[1].max(keep[1]), r[2].min(keep[2]), r[3].min(keep[3])];
        let mut x = x;
        for ch in s.chars() {
            let Some((g, l, w)) = glyph(ch) else {
                x += 3;
                continue;
            };
            for (row, bits) in g.iter().enumerate() {
                for col in l..l + w {
                    if bits >> col & 1 != 0 {
                        self.put(x + col - l, y + row as i32, c);
                    }
                }
            }
            x += w + 1;
        }
        self.clip = keep;
    }

    /// Text placed in a rectangle: `align` 0 left, 1 centred, 2 right; vertically centred.
    fn label(&mut self, r: [i32; 4], s: &str, c: u32, align: u8) {
        if self.modern && align != 2 {
            let r = [r[0].max(self.clip[0]), r[1].max(self.clip[1]), r[2].min(self.clip[2]), r[3].min(self.clip[3])];
            crate::platform::alternative_menu::theme::text(&mut self.px, OV_W as usize, OV_H as usize,
                (r[0], r[1], r[2] - r[0], r[3] - r[1]), s, c, 10, align == 1);
            return;
        }
        let w = text_width(s);
        let x = match align {
            1 => (r[0] + r[2] - w) / 2,
            2 => r[2] - w,
            _ => r[0],
        };
        self.text(x, (r[1] + r[3] - 8) / 2 + 1, s, c, r);
    }
}

/// `c` (ARGB) over `p` (ARGB): the result keeps the larger coverage.
fn over(p: u32, c: u32) -> u32 {
    let a = c >> 24;
    if a == 255 || p >> 24 == 0 {
        return c;
    }
    let mix = |sh: u32| (((c >> sh) & 0xff) * a + ((p >> sh) & 0xff) * (255 - a)) / 255 << sh;
    (a.max(p >> 24) << 24) | mix(16) | mix(8) | mix(0)
}

/// A character's glyph, its first column and width (None: blank, e.g. a space).
pub fn glyph(ch: char) -> Option<(&'static [u8; 8], i32, i32)> {
    let ch = if ch.is_ascii() { ch } else { '?' };
    let g = GLYPHS.get((ch as u8).checked_sub(FIRST)? as usize)?;
    let cols = g.iter().fold(0u8, |a, &b| a | b);
    if cols == 0 {
        return None;
    }
    let l = cols.trailing_zeros() as i32;
    let r = 7 - cols.leading_zeros() as i32;
    Some((g, l, r - l + 1))
}

/// Width of a text in pixels.
pub fn text_width(s: &str) -> i32 {
    let w: i32 = s.chars().map(|ch| glyph(ch).map_or(3, |g| g.2 + 1)).sum();
    (w - 1).max(0)
}

static CARET: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

/// The text caret blinks as Windows' does: shown and hidden for 530 ms each.
pub fn caret_phase() -> u64 {
    let mut c = CARET.lock().unwrap();
    c.get_or_insert_with(std::time::Instant::now).elapsed().as_millis() as u64 / 530
}

/// After a key or a click into the text the caret shows at once and blinks from there.
pub fn caret_reset() {
    *CARET.lock().unwrap() = Some(std::time::Instant::now());
}

/// Text that can be typed, in `r` (its well): when it has the focus, selected as a whole
/// (highlighted) or not, and the blinking caret after it.
fn typed_text(cv: &mut Canvas, r: [i32; 4], text: &str, focus: bool, whole: bool, fg: u32) {
    let t = [r[0] + 2, r[1], r[2] - 2, r[3]];
    let w = text_width(text);
    let y = (r[1] + r[3] - 8) / 2;
    if focus && whole && !text.is_empty() {
        cv.fill([t[0] - 1, y - 1, t[0] + w + 1, y + 10], SELECT);
    }
    cv.label(t, text, fg, 0);
    if focus && caret_phase() % 2 == 0 {
        let x = (t[0] + w + if text.is_empty() { 0 } else { 2 }).min(t[2] - 1);
        cv.fill([x, y - 1, x + 1, y + 10], TEXT);
    }
}

fn inset(r: [i32; 4], d: i32) -> [i32; 4] {
    [r[0] + d, r[1] + d, r[2] - d, r[3] - d]
}

/// Text drawn for `&`-marked mnemonics: without the `&`.
fn plain(s: &str) -> String {
    s.replace("&&", "\u{1}").replace('&', "").replace('\u{1}', "&")
}

fn control(cv: &mut Canvas, d: &Dialog, k: usize, modern: bool) {
    let c: &Control = &d.controls[k];
    if !c.visible {
        return;
    }
    let r = c.rect;
    let fg = if c.enabled { TEXT } else { TEXT_OFF };
    let text = plain(&c.text);
    let hot = d.hot == Some(k) && c.interactive();
    match &c.kind {
        Kind::Push { default } => {
            let face = if d.pressed == Some(k) && hot {
                FACE_DOWN
            } else if hot {
                FACE_HOT
            } else {
                FACE
            };
            if modern {
                crate::platform::alternative_menu::theme::pill(&mut cv.px, OV_W as usize, OV_H as usize,
                    (r[0], r[1], r[2] - r[0], r[3] - r[1]), &text,
                    hot || d.pad == Some(k));
                return;
            } else {
                cv.fill(inset(r, 1), face);
                cv.frame(r, if *default || hot { EDGE_HI } else { EDGE });
                if *default {
                    cv.frame(inset(r, 1), EDGE);
                }
            }
            cv.label(inset(r, 2), &text, fg, 1);
        }
        Kind::Check { .. } | Kind::Radio { .. } => {
            let s = 9;
            let y = (r[1] + r[3] - s) / 2;
            let b = [r[0], y, r[0] + s, y + s];
            cv.fill(b, WELL);
            cv.frame(b, if hot { EDGE_HI } else { EDGE });
            if c.check != 0 {
                if matches!(c.kind, Kind::Radio { .. }) {
                    cv.fill([b[0] + 3, b[1] + 2, b[2] - 3, b[3] - 2], MARK);
                    cv.fill([b[0] + 2, b[1] + 3, b[2] - 2, b[3] - 3], MARK);
                } else {
                    cv.fill(inset(b, 2), MARK);
                }
            }
            cv.label([r[0] + s + 4, r[1], r[2], r[3]], &text, fg, 0);
        }
        Kind::Group => {
            let y = r[1] + 4;
            cv.frame([r[0], y, r[2], r[3]], EDGE);
            if !text.is_empty() {
                let w = text_width(&text);
                cv.fill([r[0] + 6, r[1], r[0] + 10 + w, r[1] + 9], 0xff0a_1440);
                if modern {
                    cv.label([r[0] + 8, r[1], r[2] - 4, r[1] + 9], &text, fg, 0);
                } else {
                    cv.text(r[0] + 8, r[1], &text, fg, r);
                }
            }
        }
        Kind::Static => {
            let boxed = c.style & 0x0080_0000 != 0 || c.style & 0x1000 != 0;
            let mut t = r;
            if boxed {
                cv.fill(r, if c.inverted { MARK } else if hot { FACE_HOT } else { WELL });
                cv.frame(r, if hot { EDGE_HI } else { EDGE });
                t = [r[0] + 3, r[1], r[2] - 3, r[3]];
            }
            let align = match c.style & 0x1f {
                1 => 1,
                2 => 2,
                _ => 0,
            };
            let fg = if c.inverted { WELL } else { fg };
            if boxed && d.template == crate::platform::gamepad::CONTROLLER && crate::platform::gamepad::editing() {
                if let Some(cell) = super::controller_glyphs::cell(&text) {
                    let player = ((r[0] + r[2]) / 2 >= (d.rect[0] + d.rect[2]) / 2) as usize;
                    let playstation = match super::controller_glyphs::style() {
                        1 => false,
                        2 => true,
                        _ => crate::platform::dinput::player_is_sony(player),
                    };
                    let size = (r[3] - r[1] - 2).clamp(1, 22);
                    cv.controller_icon(cell, playstation, t[0], (r[1] + r[3] - size) / 2, size);
                    t[0] += size + 3;
                }
            }
            if c.style & 0x200 != 0 || boxed {
                cv.label(t, &text, fg, align);
            } else {
                // top-aligned, one line per line of text
                for (n, line) in text.lines().enumerate() {
                    let y = t[1] + n as i32 * 9;
                    cv.label([t[0], y, t[2], y + 9], line, fg, align);
                }
            }
        }
        Kind::Edit { .. } => {
            cv.fill(r, WELL);
            cv.frame(r, if d.focus == Some(k) { EDGE_HI } else { EDGE });
            typed_text(cv, [r[0] + 1, r[1], r[2] - 1, r[3]], &c.text, d.focus == Some(k), false, fg);
        }
        Kind::List { items, sel, top } => {
            cv.fill(r, WELL);
            cv.frame(r, EDGE);
            rows(cv, inset(r, 1), items, *sel, *top, fg);
        }
        Kind::Combo { items, sel, edit, whole, .. } => {
            let f = c.face();
            cv.fill(inset(f, 1), if hot { FACE_HOT } else { FACE });
            cv.frame(f, if hot || d.focus == Some(k) { EDGE_HI } else { EDGE });
            if *edit {
                // the text that can be typed: in a well, selected as a whole or with a caret
                let w = [f[0] + 2, f[1] + 2, f[2] - 14, f[3] - 2];
                cv.fill(w, WELL);
                typed_text(cv, w, &c.text, d.focus == Some(k), *whole, fg);
            } else {
                let t = items.get(*sel as usize).map_or("", |t| t.0.as_str());
                cv.label([f[0] + 4, f[1], f[2] - 14, f[3]], t, fg, 0);
            }
            // the arrow
            let (ax, ay) = (f[2] - 10, (f[1] + f[3]) / 2 - 2);
            for i in 0..4 {
                cv.fill([ax + i, ay + i, ax + 7 - i, ay + i + 1], fg);
            }
        }
        Kind::Track { lo, hi, pos } => {
            let y = (r[1] + r[3]) / 2;
            cv.fill([r[0] + 5, y - 1, r[2] - 5, y + 1], EDGE);
            let w = (r[2] - r[0] - 10).max(1);
            let x = r[0] + 5 + (pos - lo) * w / (hi - lo).max(1);
            let t = [x - 3, r[1] + 2, x + 4, r[3] - 2];
            cv.fill(t, if hot { FACE_DOWN } else { FACE_HOT });
            cv.frame(t, EDGE_HI);
        }
        Kind::Other => {}
    }
}

/// Rows of a list from `top`, the selected one highlighted.
fn rows(cv: &mut Canvas, r: [i32; 4], items: &[(String, u32)], sel: i32, top: i32, fg: u32) {
    for (n, (t, _)) in items.iter().enumerate().skip(top.max(0) as usize) {
        let y = r[1] + 1 + (n as i32 - top) * ROW;
        if y + ROW > r[3] {
            break;
        }
        let row = [r[0], y, r[2], y + ROW];
        if n as i32 == sel {
            cv.fill(row, SELECT);
        }
        cv.label([r[0] + 3, y, r[2] - 2, y + ROW], t, fg, 0);
    }
}

fn dialog(cv: &mut Canvas, d: &Dialog, above: bool, modern: bool, with_dropdowns: bool) {
    let r = d.rect;
    // Keep the original geometry and hit-testing; only the opt-in presentation changes.
    if modern {
        cv.fill([r[0] + 4, r[1] + 5, r[2] + 4, r[3] + 5], 0x9000_0000);
        cv.gradient(r, 0xff0a_192f, 0xff09_1427);
        cv.frame(r, 0xff14_2d4a);
        cv.fill([r[0] + 1, r[1] + 1, r[2] - 1, r[1] + 3], 0xff0b_9bd0);
    } else {
        // a dialog over another one hides it completely
        cv.fill(r, if above { PANEL | 0xff00_0000 } else { PANEL });
        cv.frame(r, EDGE_HI);
        cv.frame(inset(r, 1), EDGE);
    }
    if d.caption {
        let bar = [r[0] + 2, r[1] + 2, r[2] - 2, r[1] + 14];
        cv.fill(bar, if modern { 0xff09_1427 } else { CAPTION });
        cv.label([bar[0] + 4, bar[1], bar[2], bar[3]], &d.title, TEXT, 0);
    }
    for k in 0..d.controls.len() {
        control(cv, d, k, modern);
    }
    // In the preview, also show keyboard focus when the gamepad is not selecting a control.
    if modern && d.pad.is_none() {
        if let Some(c) = d.focus.and_then(|k| d.controls.get(k)).filter(|c| c.interactive()) {
            cv.frame(inset(c.face(), -2), 0xff47_d9ed);
        }
    }
    // the control chosen by gamepad: a gold frame, as in the menu (`menupad`)
    if let Some(c) = d.pad.and_then(|k| d.controls.get(k)) {
        let f = c.face();
        if modern {
            cv.frame(inset(f, -3), 0x6047_d9ed);
            cv.frame(inset(f, -2), 0xff47_d9ed);
            cv.frame(inset(f, -1), 0xffa4_f5ff);
        } else {
            cv.frame(inset(f, -3), PAD_SOFT);
            cv.frame(inset(f, -2), PAD);
            cv.frame(inset(f, -1), PAD);
        }
    }
    if with_dropdowns {
        dropdowns(cv, d);
    }
}

/// Open combo lists go over all other controls.
fn dropdowns(cv: &mut Canvas, d: &Dialog) {
    for c in &d.controls {
        if !c.visible {
            continue;
        }
        if let (Some(lr), Kind::Combo { items, sel, top, .. }) = (c.drop_rect(), &c.kind) {
            cv.fill(lr, 0xff05_0a28);
            cv.frame(lr, EDGE_HI);
            rows(cv, inset(lr, 1), items, *sel, *top, TEXT);
        }
    }
}

pub(super) fn modern_preview() -> bool {
    static MODERN: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *MODERN.get_or_init(|| std::env::var("FCOP_MODERN_UI").is_ok_and(|value| value == "1"))
        || (crate::platform::alternative_menu::enabled()
            && crate::platform::alternative_menu::section() != crate::platform::alternative_menu::Section::Classic)
}

/// Draw the game's quit confirmation with the same typeface and pills as the menu.
/// Hit targets remain in the original overlay coordinate system.
pub fn render_quit_scaled(d: &Dialog) -> Vec<u32> {
    use crate::platform::alternative_menu::theme;
    let scale = theme::RENDER_SCALE;
    let pixels = theme::render_scaled(OV_W as usize, OV_H as usize, || {
        let mut cv = Canvas { px: vec![0; (OV_W * OV_H) as usize], clip: [0, 0, OV_W, OV_H], modern: false };
        let r = d.rect;
        cv.fill([r[0] + 4, r[1] + 5, r[2] + 4, r[3] + 5], 0x9000_0000);
        cv.fill(r, 0xff09_1427);
        cv.frame(r, 0xff14_2d4a);
        cv.fill([r[0] + 1, r[1] + 1, r[2] - 1, r[1] + 3], 0xff0b_9bd0);
        if d.caption {
            theme::text(&mut cv.px, OV_W as usize, OV_H as usize,
                (r[0] + 8, r[1] + 3, r[2] - r[0] - 16, 11), &d.title, 0x009b_dfff, 10, false);
        }
        for (k, c) in d.controls.iter().enumerate().filter(|(_, c)| c.visible) {
            let r = c.rect;
            let rect = (r[0], r[1], r[2] - r[0], r[3] - r[1]);
            match c.kind {
                Kind::Push { .. } => theme::pill(&mut cv.px, OV_W as usize, OV_H as usize, rect,
                    &plain(&c.text), d.hot == Some(k) || d.pad == Some(k)),
                Kind::Static => theme::text(&mut cv.px, OV_W as usize, OV_H as usize, rect,
                    &plain(&c.text), 0x00e8_f1ff, 12, true),
                _ => {}
            }
        }
        cv.px
    });
    // The theme draws 0RGB pixels; the panel is opaque in the ARGB overlay.
    let mut pixels = pixels;
    let r = d.rect;
    for y in (r[1].max(0) as usize * scale)..(r[3].min(OV_H) as usize * scale) {
        for x in (r[0].max(0) as usize * scale)..(r[2].min(OV_W) as usize * scale) {
            pixels[y * OV_W as usize * scale + x] |= 0xff00_0000;
        }
    }
    pixels
}

pub(super) fn modern_dialogs(dialogs: &[Dialog]) -> bool {
    modern_preview() || (crate::platform::alternative_menu::enabled()
        && dialogs.iter().any(|d| d.template == 166))
}

/// All open dialogs, the topmost last, as ARGB pixels of OV_W x OV_H.
pub fn render(dialogs: &[Dialog]) -> Vec<u32> {
    let modern = modern_dialogs(dialogs);
    let mut cv = Canvas { px: vec![0; (OV_W * OV_H) as usize], clip: [0, 0, OV_W, OV_H], modern };
    for (k, d) in dialogs.iter().enumerate() {
        dialog(&mut cv, d, k > 0, modern, true);
    }
    cv.px
}

/// The pause bar's intro: the layer slides up and fades in as `t` goes from 0 to 1.
fn intro_layer(layer: Vec<u32>, t: f32, scale: usize) -> Vec<u32> {
    let e = 1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3);
    let stride = OV_W as usize * scale;
    let shift = ((1.0 - e) * 30.0 * scale as f32) as usize;
    let mut out = vec![0u32; layer.len()];
    for (i, &p) in layer.iter().enumerate() {
        let a = p >> 24;
        if a == 0 {
            continue;
        }
        let dst = i + shift * stride;
        if dst >= out.len() {
            continue;
        }
        out[dst] = (((a as f32 * e) as u32) << 24) | (p & 0x00ff_ffff);
    }
    out
}

/// Render each modern dialog at menu resolution, preserving nested dialog ordering.
pub fn render_scaled(dialogs: &[Dialog]) -> Vec<u32> {
    use crate::platform::alternative_menu::theme;
    let scale = theme::RENDER_SCALE;
    let mut output = vec![0; (OV_W * OV_H) as usize * scale * scale];
    for (k, d) in dialogs.iter().enumerate() {
        let layer = theme::render_scaled(OV_W as usize, OV_H as usize, || {
            let mut cv = Canvas {
                px: vec![0; (OV_W * OV_H) as usize],
                clip: [0, 0, OV_W, OV_H],
                modern: true,
            };
            dialog(&mut cv, d, k > 0, true, false);
            cv.px
        });
        let intro = d.intro();
        let layer = if intro < 1.0 { intro_layer(layer, intro, scale) } else { layer };
        for (dst, src) in output.iter_mut().zip(layer) {
            if src >> 24 != 0 {
                *dst = over(*dst, src);
            }
        }
        if d.controls.iter().any(|c| c.visible && c.drop_rect().is_some()) {
            let layer = theme::render_scaled(OV_W as usize, OV_H as usize, || {
                let mut cv = Canvas {
                    px: vec![0; (OV_W * OV_H) as usize],
                    clip: [0, 0, OV_W, OV_H],
                    modern: true,
                };
                dropdowns(&mut cv, d);
                cv.px
            });
            for (dst, src) in output.iter_mut().zip(layer) {
                if src >> 24 != 0 {
                    *dst = over(*dst, src);
                }
            }
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_changes_presentation_without_changing_hit_targets() {
        use super::super::template::{Class, Item, Template};

        let template = Template {
            style: 0,
            title: String::new(),
            rect: [0, 0, 100, 60],
            font: None,
            items: vec![Item {
                class: Class::Button,
                id: 1,
                text: "OK".into(),
                style: 0x1000_0001,
                ex_style: 0,
                rect: [10, 10, 60, 14],
            }],
        };
        let d = Dialog::new(0x00da_0100, 0, 0, &template);
        let target = d.controls[0].face();
        let centre = ((target[0] + target[2]) / 2, (target[1] + target[3]) / 2);
        let canvas = || Canvas { px: vec![0; (OV_W * OV_H) as usize], clip: [0, 0, OV_W, OV_H], modern: false };
        let mut classic = canvas();
        let mut modern = canvas();
        modern.modern = true;
        dialog(&mut classic, &d, false, false, true);
        dialog(&mut modern, &d, false, true, true);
        assert_ne!(classic.px, modern.px);
        assert_eq!(modern.px[(centre.1 * OV_W + centre.0) as usize] >> 24, 255);
        assert_eq!(d.hit(centre.0, centre.1), Some(0));
        assert_eq!(d.controls[0].face(), target);
        let scaled = render_scaled(std::slice::from_ref(&d));
        let scale = crate::platform::alternative_menu::RENDER_SCALE as usize;
        assert_eq!(scaled.len(), OV_W as usize * OV_H as usize * scale * scale);
        let stride = OV_W as usize * scale;
        let differs_from_enlarged = (target[1] as usize * scale..target[3] as usize * scale).any(|y| {
            (target[0] as usize * scale..target[2] as usize * scale).any(|x| {
                scaled[y * stride + x] != modern.px[(y / scale) * OV_W as usize + x / scale]
            })
        });
        assert!(differs_from_enlarged, "the scaled button should be rasterized at high resolution");
    }

    #[test]
    fn open_dropdown_covers_deferred_controls_and_remains_clickable() {
        use super::super::template::{Class, Item, Template};
        let template = Template {
            style: 0, title: String::new(), rect: [0, 0, 200, 120], font: None,
            items: vec![
                Item { class: Class::ComboBox, id: 1, text: String::new(), style: 0x1000_0003,
                    ex_style: 0, rect: [20, 10, 100, 60] },
                Item { class: Class::Button, id: 2, text: "UNDERNEATH".into(), style: 0x1000_0000,
                    ex_style: 0, rect: [20, 30, 100, 14] },
            ],
        };
        let mut d = Dialog::new(0x00da_0100, 101, 0, &template);
        if let Kind::Combo { open, items, .. } = &mut d.controls[0].kind {
            *open = true;
            items.push(("FIRST".into(), 0));
            items.push(("SECOND".into(), 0));
        } else {
            panic!("expected combo box");
        }
        let list = d.controls[0].drop_rect().unwrap();
        let covered = d.controls[1].rect;
        let point = ((covered[0] + covered[2]) / 2, (covered[1] + covered[3]) / 2);
        assert!(super::super::inside(list, point.0, point.1));
        assert_eq!(d.hit(point.0, point.1), Some(0));
        let with_button = render_scaled(std::slice::from_ref(&d));
        d.controls[1].visible = false;
        let without_button = render_scaled(std::slice::from_ref(&d));
        let scale = crate::platform::alternative_menu::RENDER_SCALE as usize;
        let stride = OV_W as usize * scale;
        for y in list[1].max(0) as usize * scale..list[3].min(OV_H) as usize * scale {
            for x in list[0].max(0) as usize * scale..list[2].min(OV_W) as usize * scale {
                assert_eq!(with_button[y * stride + x], without_button[y * stride + x]);
            }
        }
    }

    #[test]
    fn quit_confirmation_renders_scaled_without_changing_hits() {
        use super::super::template::{Class, Item, Template};
        let button = |id, text: &str, x| Item {
            class: Class::Button, id, text: text.into(), style: 0x1000_0000,
            ex_style: 0, rect: [x, 30, 50, 14],
        };
        let template = Template {
            style: 0, title: String::new(), rect: [0, 0, 200, 60], font: None,
            items: vec![
                Item { class: Class::Static, id: u32::MAX, text: "Do You Really Want To Quit?".into(),
                    style: 0x1000_0001, ex_style: 0, rect: [10, 8, 180, 12] },
                button(6, "Yes", 45), button(7, "No", 105),
            ],
        };
        let mut d = Dialog::new(0x00da_0100, super::super::MODERN_QUIT, 0, &template);
        let r = d.controls[1].rect;
        let point = ((r[0] + r[2]) / 2, (r[1] + r[3]) / 2);
        assert_eq!(d.hit(point.0, point.1), Some(1));
        let plain = render_quit_scaled(&d);
        d.hot = Some(1);
        let highlighted = render_quit_scaled(&d);
        let scale = crate::platform::alternative_menu::RENDER_SCALE as usize;
        assert_eq!(plain.len(), OV_W as usize * OV_H as usize * scale * scale);
        assert_ne!(plain, highlighted);
        assert_eq!(d.hit(point.0, point.1), Some(1));
        assert_eq!(plain[0], 0);
        let mut notifications = Vec::new();
        d.click(1, &mut notifications);
        assert_eq!(d.result, Some(6));
        d.result = None;
        d.click(2, &mut notifications);
        assert_eq!(d.result, Some(7));
    }

    #[test]
    fn preview_gradient_stays_inside_the_canvas() {
        let mut cv = Canvas {
            px: vec![0; (OV_W * OV_H) as usize],
            clip: [0, 0, OV_W, OV_H],
            modern: false,
        };
        cv.gradient([-1, -1, 2, 2], 0xff00_0000, 0xffff_ffff);
        assert_ne!(cv.px[0], 0);
        assert_ne!(cv.px[1], 0);
        assert_eq!(cv.px[2], 0);
        assert_eq!(cv.px[(OV_W * 2) as usize], 0);
    }
}
