//! Software-rendered styling for the alternative menu.
//! Orbitron is shared with the launcher (SIL OFL 1.1, launcher/assets/OFL.txt).

use ab_glyph::{point, Font, FontArc, PxScale, ScaleFont};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

struct GlyphMask {
    left: i32,
    top: i32,
    width: usize,
    height: usize,
    alpha: Vec<u8>,
    advance: f32,
}

pub const RENDER_SCALE: usize = 3;

enum DrawCommand {
    Text((i32, i32, i32, i32), String, u32, u16, bool),
    Pill((i32, i32, i32, i32), String, bool),
}

thread_local! {
    static CAPTURE: RefCell<Option<Vec<DrawCommand>>> = const { RefCell::new(None) };
}

/// Compose the logical frame at its original resolution, scale its pixels without filtering,
/// and rasterize themed controls at the higher resolution.
pub fn render_scaled(width: usize, height: usize, draw: impl FnOnce() -> Vec<u32>) -> Vec<u32> {
    CAPTURE.with(|capture| {
        assert!(capture.borrow().is_none(), "nested theme capture");
        *capture.borrow_mut() = Some(Vec::new());
    });
    let base = draw();
    let commands = CAPTURE.with(|capture| capture.borrow_mut().take().unwrap());
    assert_eq!(base.len(), width * height);
    let scale = RENDER_SCALE;
    let out_width = width * scale;
    let out_height = height * scale;
    let mut output = vec![0; out_width * out_height];
    for y in 0..out_height {
        for x in 0..out_width {
            output[y * out_width + x] = base[(y / scale) * width + x / scale];
        }
    }
    let scaled = |r: (i32, i32, i32, i32)| (r.0 * scale as i32, r.1 * scale as i32, r.2 * scale as i32, r.3 * scale as i32);
    for command in commands {
        match command {
            DrawCommand::Text(rect, value, colour, size, centered) =>
                text(&mut output, out_width, out_height, scaled(rect), &value, colour, size * scale as u16, centered),
            DrawCommand::Pill(rect, label, selected) =>
                pill(&mut output, out_width, out_height, scaled(rect), &label, selected),
        }
    }
    output
}

static FONT: OnceLock<FontArc> = OnceLock::new();
static GLYPHS: OnceLock<Mutex<HashMap<(char, u16), GlyphMask>>> = OnceLock::new();

fn font() -> &'static FontArc {
    FONT.get_or_init(|| FontArc::try_from_slice(include_bytes!("../../launcher/assets/Orbitron.ttf"))
        .expect("bundled Orbitron font"))
}

fn blend(dst: u32, src: u32, alpha: u8) -> u32 {
    let a = alpha as u32;
    let mix = |shift: u32| -> u32 {
        (((src >> shift) & 255u32) * a + ((dst >> shift) & 255u32) * (255 - a) + 127) / 255
    };
    (dst & 0xff00_0000) | (mix(16) << 16) | (mix(8) << 8) | mix(0)
}

fn make_glyph(ch: char, size: u16) -> GlyphMask {
    let scaled = font().as_scaled(PxScale::from(size as f32));
    let id = scaled.glyph_id(ch);
    let advance = scaled.h_advance(id);
    let glyph = id.with_scale_and_position(PxScale::from(size as f32), point(0.0, scaled.ascent()));
    if let Some(outline) = font().outline_glyph(glyph) {
        let bounds = outline.px_bounds();
        let width = bounds.width() as usize;
        let height = bounds.height() as usize;
        let mut alpha = vec![0; width * height];
        outline.draw(|x, y, coverage| alpha[y as usize * width + x as usize] = (coverage * 255.0).round() as u8);
        GlyphMask { left: bounds.min.x as i32, top: bounds.min.y as i32, width, height, alpha, advance }
    } else {
        GlyphMask { left: 0, top: 0, width: 0, height: 0, alpha: Vec::new(), advance }
    }
}

/// Draw text within a clipped rectangle; shrink long labels to fit rather than overflow.
pub fn text(pixels: &mut [u32], width: usize, height: usize, rect: (i32, i32, i32, i32), value: &str, colour: u32, requested_size: u16, centered: bool) {
    if pixels.len() < width.saturating_mul(height) || rect.2 <= 0 || rect.3 <= 0 || requested_size == 0 {
        return;
    }
    let recorded = CAPTURE.with(|capture| {
        if let Some(commands) = capture.borrow_mut().as_mut() {
            commands.push(DrawCommand::Text(rect, value.to_owned(), colour, requested_size, centered));
            true
        } else {
            false
        }
    });
    if recorded { return; }
    let mut cache = GLYPHS.get_or_init(|| Mutex::new(HashMap::new())).lock().unwrap_or_else(|e| e.into_inner());
    let mut size = requested_size.min(rect.3 as u16).max(1);
    let text_width = |cache: &mut HashMap<(char, u16), GlyphMask>, size| -> f32 {
        value.chars().map(|ch| cache.entry((ch, size)).or_insert_with(|| make_glyph(ch, size)).advance).sum()
    };
    let mut length = text_width(&mut cache, size);
    while length > rect.2 as f32 && size > 5 {
        size -= 1;
        length = text_width(&mut cache, size);
    }
    let mut pen = rect.0 as f32 + if centered { ((rect.2 as f32 - length) / 2.0).max(0.0) } else { 0.0 };
    let y_origin = rect.1 + (rect.3 - size as i32) / 2;
    let (clip_left, clip_top) = (rect.0.max(0), rect.1.max(0));
    let (clip_right, clip_bottom) = ((rect.0 + rect.2).min(width as i32), (rect.1 + rect.3).min(height as i32));
    for ch in value.chars() {
        let mask = cache.entry((ch, size)).or_insert_with(|| make_glyph(ch, size));
        let gx = pen.round() as i32 + mask.left;
        let gy = y_origin + mask.top;
        for y in 0..mask.height {
            let py = gy + y as i32;
            if py < clip_top || py >= clip_bottom { continue; }
            for x in 0..mask.width {
                let px = gx + x as i32;
                if px < clip_left || px >= clip_right { continue; }
                let alpha = mask.alpha[y * mask.width + x];
                if alpha != 0 {
                    let idx = py as usize * width + px as usize;
                    pixels[idx] = blend(pixels[idx], colour, alpha);
                }
            }
        }
        pen += mask.advance;
    }
}

fn inside_pill(x: i32, y: i32, w: i32, h: i32) -> bool {
    if x < 0 || y < 0 || x >= w || y >= h || w <= 0 || h <= 0 { return false; }
    let radius = (h.min(w) - 1) as f32 / 2.0;
    let cx = (x as f32).clamp(radius, w as f32 - 1.0 - radius);
    let dx = x as f32 - cx;
    let dy = y as f32 - (h - 1) as f32 / 2.0;
    dx * dx + dy * dy <= radius * radius + 0.5
}

/// Paint a rounded navy/blue button inside its existing input bounds.
pub fn pill(pixels: &mut [u32], width: usize, height: usize, rect: (i32, i32, i32, i32), label: &str, selected: bool) {
    if pixels.len() < width.saturating_mul(height) || rect.2 < 4 || rect.3 < 4 { return; }
    let recorded = CAPTURE.with(|capture| {
        if let Some(commands) = capture.borrow_mut().as_mut() {
            commands.push(DrawCommand::Pill(rect, label.to_owned(), selected));
            true
        } else {
            false
        }
    });
    if recorded { return; }
    let (x, y, w, h) = rect;
    for yy in 0..h {
        for xx in 0..w {
            let (px, py) = (x + xx, y + yy);
            if px < 0 || py < 0 || px >= width as i32 || py >= height as i32 || !inside_pill(xx, yy, w, h) { continue; }
            let edge = !inside_pill(xx - 1, yy - 1, w - 2, h - 2);
            let colour = if edge {
                if selected { 0x0060a8ff } else { 0x00285cd6 }
            } else if yy < h / 2 {
                if selected { 0x00285cd6 } else { 0x00122c82 }
            } else if selected {
                0x000e2880
            } else {
                0x00061240
            };
            let pixel = &mut pixels[py as usize * width + px as usize];
            *pixel = (*pixel & 0xff00_0000) | colour;
        }
    }
    text(pixels, width, height, (x + 4, y + 2, w - 8, h - 4), label, 0x00e8f1ff, (h as u16 / 2).max(8), true);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scaled_pass_preserves_game_pixels_and_renders_theme_at_full_resolution() {
        let pixels = render_scaled(40, 24, || {
            let mut pixels = vec![0x123456; 40 * 24];
            pill(&mut pixels, 40, 24, (2, 2, 30, 18), "GO", true);
            pixels
        });
        assert_eq!(pixels.len(), 40 * 24 * RENDER_SCALE * RENDER_SCALE);
        assert_eq!(pixels[0], 0x123456);
        assert!(pixels.iter().any(|&p| p != 0x123456));
    }

    #[test]
    fn orbitron_text_and_pills_are_clipped() {
        let mut pixels = vec![0; 40 * 24];
        pill(&mut pixels, 40, 24, (-5, 2, 42, 20), "MULTIPLAYER", true);
        assert!(pixels.iter().any(|&p| p != 0));
        assert_eq!(pixels[0], 0);
        let before = pixels.clone();
        text(&mut pixels, 40, 24, (0, 0, 0, 10), "NO", 0xffffff, 10, false);
        assert_eq!(pixels, before);
    }
}
