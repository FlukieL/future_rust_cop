//! Touch controls for missions (Android, PLAN.md "Android" stage 3). While a mission is played
//! (game state [0x511fb8] = 4) and no dialog is open, fingers on the screen are a gamepad: a
//! stick on the left (floating: it starts where the finger comes down), a drag anywhere else on
//! the right side as the right stick, and buttons. `dinput` merges this pad into player 1's
//! (or lists it as "Touch" when there is none), so its buttons are our DirectInput numbers and
//! go through gamepad.txt as a real pad's: the default (Xbox) profile walks on the left stick's
//! Y, jinks on its X and turns on the right stick's X. Elsewhere (menus, dialogs, the pause
//! bar) a finger is the mouse, as before.
//!
//! The controls are drawn over the picture (`gl::Gl::draw`) from a picture at half the
//! window's size, made again only when something changes. A real pad's input hides them
//! (`hide`), the next touch shows them again. REG_DWORD `TouchControls` (default on on
//! Android), `FCOP_TOUCH=0/1`.

use super::dinput::Pad;
use crate::ver::Us;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const GAME_STATE: Us = Us(0x511fb8);

static SETTING: super::light::Setting =
    super::light::Setting::with_default("TouchControls", "FCOP_TOUCH", cfg!(target_os = "android"));

/// What a finger does.
#[derive(Clone, Copy)]
enum Role {
    /// the left stick, from where the finger came down
    Move(f32, f32),
    /// the right stick, from where the finger came down
    Look(f32, f32),
    Button(usize),
}

struct Finger {
    id: u64,
    role: Role,
    at: (f32, f32),
    down: Instant,
}

#[derive(Clone, Copy)]
enum Act {
    /// our DirectInput button
    Bit(u32),
    /// Start (the game's Escape: pause)
    Start,
}

struct Button {
    x: f32,
    y: f32,
    r: f32,
    label: &'static str,
    act: Act,
}

struct State {
    fingers: Vec<Finger>,
    /// buttons whose finger left before they were held `MIN_HOLD`: when to let them go
    releases: Vec<(Act, Instant)>,
    /// window size in pixels
    size: (u32, u32),
    /// hidden by a real pad until the next touch
    hidden: bool,
    /// the picture needs making again
    dirty: bool,
    /// shown at the last draw
    was_shown: bool,
    /// `active` at the last pump (the window and the drawing take it from here: the dialogs'
    /// lock is not theirs to take)
    active: bool,
}

static STATE: Mutex<State> = Mutex::new(State {
    fingers: Vec::new(),
    releases: Vec::new(),
    size: (0, 0),
    hidden: false,
    dirty: true,
    was_shown: false,
    active: false,
});

/// A tap shorter than this still holds its button so long (the game reads its pads once a
/// frame, 27 ms).
const MIN_HOLD: Duration = Duration::from_millis(80);

/// The stick's radius, in the window's shorter side.
const STICK: f32 = 0.13;

/// Whether touches are the controls now (main thread: reads the game's state).
fn active() -> bool {
    SETTING.get() && super::mem().rd32(GAME_STATE.at()) == 4 && !super::dialog::any_open()
}

/// The buttons for a window of w x h pixels.
fn buttons(w: u32, h: u32) -> Vec<Button> {
    let (w, h) = (w as f32, h as f32);
    let u = w.min(h);
    // Fire large, near the right edge above the HUD's weapon picture in the bottom right
    // corner; the other buttons of a fight in an arc around it, within the thumb's reach,
    // from the bottom left up to above it (angles in degrees, counter-clockwise from the right)
    let (fx, fy) = (w - 0.17 * u, h - 0.33 * u);
    let mut v = vec![Button { x: fx, y: fy, r: 0.105 * u, label: "Fire", act: Act::Bit(0) }];
    let arc = [("Heavy", 1, 205.0f32), ("Special", 2, 177.0), ("Jump", 3, 149.0), ("Target", 5, 121.0), ("Action", 4, 93.0)];
    for (label, bit, deg) in arc {
        let a = deg.to_radians();
        v.push(Button { x: fx + 0.30 * u * a.cos(), y: fy - 0.30 * u * a.sin(), r: 0.065 * u, label, act: Act::Bit(bit) });
    }
    // the rest small, in a row along the top right
    let row = [("Pause", Act::Start), ("Map", Act::Bit(8)), ("View", Act::Bit(9)), ("Morph", Act::Bit(10))];
    for (k, (label, act)) in row.into_iter().enumerate() {
        v.push(Button { x: w - (0.075 + 0.135 * k as f32) * u, y: 0.075 * u, r: 0.062 * u, label, act });
    }
    v
}

/// Where the left stick rests when no finger holds it.
fn stick_home(w: u32, h: u32) -> (f32, f32) {
    let u = w.min(h) as f32;
    (0.26 * u, h as f32 - 0.3 * u)
}

/// A touch (window pixels). True when it is taken as the controls (not the mouse).
pub fn touch(id: u64, phase: winit::event::TouchPhase, x: f32, y: f32, w: u32, h: u32) -> bool {
    use winit::event::TouchPhase;
    let mut s = STATE.lock().unwrap();
    let known = s.fingers.iter().position(|f| f.id == id);
    if known.is_none() && (phase != TouchPhase::Started || !s.active) {
        return false;
    }
    s.size = (w, h);
    s.dirty = true;
    s.hidden = false;
    match (phase, known) {
        (TouchPhase::Started, _) => {
            let u = w.min(h) as f32;
            // the nearest button within 1.2 of its radius (small ones in a row touch there)
            let dist = |b: &Button| (x - b.x).hypot(y - b.y) / b.r;
            let all = buttons(w, h);
            let hit = (0..all.len()).filter(|&k| dist(&all[k]) <= 1.2).min_by(|&a, &b| dist(&all[a]).total_cmp(&dist(&all[b])));
            let role = match hit {
                Some(k) => Role::Button(k),
                // the left part below the top row moves
                None if x < 0.4 * w as f32 && y > 0.15 * u => Role::Move(x, y),
                None => Role::Look(x, y),
            };
            s.fingers.push(Finger { id, role, at: (x, y), down: Instant::now() });
        }
        (TouchPhase::Moved, Some(k)) => s.fingers[k].at = (x, y),
        (_, Some(k)) => {
            let f = s.fingers.remove(k);
            if let Role::Button(b) = f.role {
                let until = f.down + MIN_HOLD;
                if until > Instant::now() {
                    let act = buttons(w, h)[b].act;
                    s.releases.push((act, until));
                }
            }
        }
        _ => {}
    }
    true
}

/// A real pad was used: the touch controls hide until the next touch.
pub fn hide() {
    let mut s = STATE.lock().unwrap();
    if !s.hidden {
        s.hidden = true;
        s.dirty = true;
    }
}

/// The touch pad now (None when touch controls are off), with the buttons pressed since the
/// last call (main thread, at every pump).
pub fn pad() -> Option<Pad> {
    if !SETTING.get() {
        return None;
    }
    let active = active();
    let mut s = STATE.lock().unwrap();
    s.active = active;
    if !active {
        // a dialog opened (pause) or the mission ended: let everything go
        if !s.fingers.is_empty() || !s.releases.is_empty() {
            s.fingers.clear();
            s.releases.clear();
            s.dirty = true;
        }
        return Some(Pad::default());
    }
    let now = Instant::now();
    let before = s.releases.len();
    s.releases.retain(|r| r.1 > now);
    if s.releases.len() != before {
        s.dirty = true;
    }
    let (w, h) = s.size;
    let all = buttons(w, h);
    let r = STICK * w.min(h) as f32;
    let mut pad = Pad::default();
    let press = |act: Act, pad: &mut Pad| match act {
        Act::Bit(b) => pad.buttons |= 1 << b,
        Act::Start => pad.start = true,
    };
    for f in &s.fingers {
        let stick = |ox: f32, oy: f32| {
            let (dx, dy) = ((f.at.0 - ox) / r, (f.at.1 - oy) / r);
            let l = dx.hypot(dy).max(1.0);
            (dx / l, dy / l)
        };
        match f.role {
            Role::Move(ox, oy) => (pad.stick[0], pad.stick[1]) = stick(ox, oy),
            Role::Look(ox, oy) => (pad.stick[2], pad.stick[3]) = stick(ox, oy),
            Role::Button(k) => press(all[k].act, &mut pad),
        }
    }
    for &(act, _) in &s.releases {
        press(act, &mut pad);
    }
    Some(pad)
}

/// Whether the controls are drawn now.
pub fn shown() -> bool {
    let s = STATE.lock().unwrap();
    s.active && !s.hidden
}

/// The controls' picture for a window of w x h when it changed (ARGB, half the window's size),
/// for `gl` to draw over the whole window.
pub fn pixels(w: u32, h: u32) -> Option<(Vec<u32>, u32, u32)> {
    let mut s = STATE.lock().unwrap();
    if !s.dirty && s.was_shown && s.size == (w, h) {
        return None;
    }
    s.size = (w, h);
    s.dirty = false;
    s.was_shown = true;
    Some((render(&s, w, h), (w / 2).max(1), (h / 2).max(1)))
}

/// The picture is out of date (not drawn for a while, so drawn anew when it is shown again).
pub fn not_shown() {
    STATE.lock().unwrap().was_shown = false;
}

/// What the phone's vibration was last asked: strength and when.
static VIBRATION: Mutex<(u32, Option<Instant>)> = Mutex::new((0, None));

/// The touch pad's motors (`rumble.rs`, weak and strong 0...255) as the phone's vibration
/// (main thread, at every pump): asked again when the strength changes, and before the last
/// request (0.5 s) runs out.
pub fn rumble(small: u8, large: u8) {
    let strength = (large as u32).max(small as u32 * 3 / 5);
    let mut v = VIBRATION.lock().unwrap();
    let now = Instant::now();
    let due = v.1.is_none_or(|t| now >= t + Duration::from_millis(400));
    if strength == v.0 && (strength == 0 || !due) {
        return;
    }
    *v = (strength, Some(now));
    #[cfg(target_os = "android")]
    crate::android::vibrate(500, strength as i32);
}

const FILL: u32 = 0x38;
const FILL_HELD: u32 = 0x90;
const RING: u32 = 0xa0;
const TEXT: u32 = 0xe0;

fn render(s: &State, w: u32, h: u32) -> Vec<u32> {
    let (tw, th) = ((w / 2).max(1), (h / 2).max(1));
    let mut px = vec![0u32; (tw * th) as usize];
    let mut c = Canvas { px: &mut px, w: tw as i32, h: th as i32 };
    let held = |k: usize| s.fingers.iter().any(|f| matches!(f.role, Role::Button(b) if b == k));
    let all = buttons(w, h);
    for (k, b) in all.iter().enumerate() {
        let released = s.releases.iter().any(|r| matches!((r.0, b.act), (Act::Bit(x), Act::Bit(y)) if x == y)
            || matches!((r.0, b.act), (Act::Start, Act::Start)));
        let fill = if held(k) || released { FILL_HELD } else { FILL };
        c.disc(b.x / 2.0, b.y / 2.0, b.r / 2.0, fill, RING);
        c.label(b.x / 2.0, b.y / 2.0, b.r / 2.0, b.label);
    }
    let r = STICK * w.min(h) as f32 / 2.0;
    let moving = s.fingers.iter().find_map(|f| match f.role {
        Role::Move(ox, oy) => Some(((ox, oy), f.at)),
        _ => None,
    });
    let ((ox, oy), (kx, ky)) = moving.unwrap_or_else(|| {
        let home = stick_home(w, h);
        (home, home)
    });
    let knob = |ox: f32, oy: f32, kx: f32, ky: f32| {
        let (dx, dy) = (kx - ox, ky - oy);
        let l = dx.hypot(dy);
        let m = if l > 2.0 * r { 2.0 * r / l } else { 1.0 };
        (ox / 2.0 + dx / 2.0 * m, oy / 2.0 + dy / 2.0 * m)
    };
    c.disc(ox / 2.0, oy / 2.0, r, FILL / 2, RING);
    let (nx, ny) = knob(ox, oy, kx, ky);
    c.disc(nx, ny, r * 0.42, if moving.is_some() { FILL_HELD } else { FILL }, RING);
    for f in &s.fingers {
        if let Role::Look(ox, oy) = f.role {
            c.disc(ox / 2.0, oy / 2.0, r, FILL / 2, RING / 2);
            let (nx, ny) = knob(ox, oy, f.at.0, f.at.1);
            c.disc(nx, ny, r * 0.42, FILL_HELD, RING);
        }
    }
    px
}

struct Canvas<'a> {
    px: &'a mut [u32],
    w: i32,
    h: i32,
}

impl Canvas<'_> {
    /// Blend white at alpha `a` (0...255) into pixel (x, y).
    fn put(&mut self, x: i32, y: i32, a: f32) {
        if x < 0 || y < 0 || x >= self.w || y >= self.h || a <= 0.0 {
            return;
        }
        let p = &mut self.px[(y * self.w + x) as usize];
        let old = (*p >> 24) as f32 / 255.0;
        let new = (a / 255.0).min(1.0);
        let out = new + old * (1.0 - new);
        *p = ((out * 255.0).round() as u32) << 24 | 0x00ff_ffff;
    }

    /// A disc filled at alpha `fill` with a ring at alpha `ring`, edges smoothed.
    fn disc(&mut self, cx: f32, cy: f32, r: f32, fill: u32, ring: u32) {
        let width = (r * 0.08).max(1.5);
        let (x0, x1) = ((cx - r - 1.0).floor() as i32, (cx + r + 1.0).ceil() as i32);
        let (y0, y1) = ((cy - r - 1.0).floor() as i32, (cy + r + 1.0).ceil() as i32);
        for y in y0..=y1 {
            for x in x0..=x1 {
                let d = (x as f32 + 0.5 - cx).hypot(y as f32 + 0.5 - cy);
                let inside = (r - d + 0.5).clamp(0.0, 1.0);
                let on_ring = inside * (d - (r - width) + 0.5).clamp(0.0, 1.0);
                let a = fill as f32 * (inside - on_ring) + ring as f32 * on_ring;
                self.put(x, y, a);
            }
        }
    }

    /// A label centred in a disc of radius r, as large as fits.
    fn label(&mut self, cx: f32, cy: f32, r: f32, text: &str) {
        use super::dialog::draw::glyph;
        let width: i32 = text.chars().map(|ch| glyph(ch).map_or(3, |(_, _, w)| w + 1)).sum::<i32>() - 1;
        let scale = ((1.85 * r / width as f32).floor() as i32).clamp(1, (r / 8.0).max(1.0) as i32);
        let mut x = (cx - (width * scale) as f32 / 2.0).round() as i32;
        let y = (cy - (8 * scale) as f32 / 2.0).round() as i32;
        for ch in text.chars() {
            let Some((g, l, w)) = glyph(ch) else {
                x += 3 * scale;
                continue;
            };
            for (row, bits) in g.iter().enumerate() {
                for col in l..l + w {
                    if bits >> col & 1 != 0 {
                        for sy in 0..scale {
                            for sx in 0..scale {
                                self.put(x + (col - l) * scale + sx, y + row as i32 * scale + sy, TEXT as f32);
                            }
                        }
                    }
                }
            }
            x += (w + 1) * scale;
        }
    }
}
