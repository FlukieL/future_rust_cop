//! The game window (winit) and what is shown in it (OpenGL, `gl.rs`). Everything here lives
//! on the game's main thread: the game creates its window, pumps its messages and presents its
//! frames there.

use std::cell::RefCell;
use std::collections::VecDeque;
use super::gl::Gl;
use super::log;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::thread::ThreadId;
use std::time::Duration;
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::platform::pump_events::EventLoopExtPumpEvents;
use winit::window::{CursorGrabMode, Window, WindowId};

/// Input for the game, in game terms: Windows virtual-key codes and frame pixels.
#[derive(Clone, Copy, Debug)]
pub enum Input {
    Key { vk: u8, scan: u8, down: bool, repeat: bool },
    Char(u8),
    Move(i32, i32),
    /// 0 left, 1 right, 2 middle, 3 back/X1, 4 forward/X2
    Button(u8, bool),
    /// mouse wheel: lines, positive away from the user
    Wheel(i32),
    Tutorial,
    MenuSound,
    StatsMode(bool),
    /// The game's own main-menu Quit button (asks for confirmation).
    QuitMenu,
    HelpMenu,
    Preferences,
    SettingsTab(super::alternative_menu::Section),
    Close,
    Focus(bool),
    /// scripted only: a dword written to guest memory (address, value)
    Poke(u32, u32),
    /// scripted only: a debug cheat (`cheats::CHEATS`)
    Cheat(usize),
    /// scripted only: a control of the scripted pad (`dinput::CONTROLS`) and its value
    Pad(usize, f32),
}

struct App {
    want: Option<String>,
    window: Option<Window>,
    gl: Option<Gl>,
    input: VecDeque<Input>,
    /// a frame shown before the window exists
    early: Option<(Vec<u32>, u32, u32)>,
    /// the overlay changed since the last screenshot
    overlay_changed: bool,
    cursor: PhysicalPosition<f64>,
    /// an Alt key is held (Alt+Enter toggles fullscreen)
    alt: bool,
    shift: bool,
    focused: bool,
    /// the cursor as last set on the window: hidden and kept inside it
    cursor_caught: bool,
    /// the cursor as last set on the window: hidden
    cursor_hidden: bool,
    /// a gamepad chooses in the menu (its frame shows the item; the cursor is hidden)
    pad_focus: bool,
    /// Latest player-one Start state and the state currently sent as Escape.
    player_start: bool,
    pad_escape: bool,
    /// Mouse presses consumed by alternative-menu tabs or hidden areas.
    menu_consumed: [bool; 5],
    /// where the next picture goes (a mark of FCOP_RECORD, F11)
    mark_shot: Option<String>,
    /// the window system said the app may draw (Android: only then is there a surface)
    resumed: bool,
    /// the finger that is the mouse (touch screens: it moves the cursor and holds the left
    /// button)
    touch: Option<u64>,
}

struct Host {
    event_loop: EventLoop<()>,
    app: App,
}

thread_local! {
    static HOST: RefCell<Option<Host>> = const { RefCell::new(None) };
}

/// The thread that owns the window (the game's main thread), and a frame another thread
/// presented, shown at the main thread's next pump.
static MAIN: OnceLock<ThreadId> = OnceLock::new();
static PENDING: Mutex<Option<(Vec<u32>, u32, u32)>> = Mutex::new(None);

/// A video frame to show (0RGB pixels, w x h) or None, shown at the main thread's next pump.
type VideoFrame = Option<(Vec<u32>, u32, u32)>;
static VIDEO: Mutex<Option<VideoFrame>> = Mutex::new(None);

/// The game hides the cursor (ShowCursor); applied at the next pump.
static CURSOR_HIDDEN: AtomicBool = AtomicBool::new(false);

/// Hide the cursor and keep it inside the window while the window has the focus (missions: the
/// mouse's buttons can be bound, and a cursor outside the window would lose them), or show it
/// again. Any thread.
pub fn hide_cursor(hidden: bool) {
    CURSOR_HIDDEN.store(hidden, Ordering::Relaxed);
}

/// The Android app (`android.rs`), set before the window opens.
#[cfg(target_os = "android")]
pub static ANDROID_APP: OnceLock<winit::platform::android::activity::AndroidApp> = OnceLock::new();

fn on_main() -> bool {
    *MAIN.get_or_init(|| std::thread::current().id()) == std::thread::current().id()
}

fn with_host<R>(f: impl FnOnce(&mut Host) -> R) -> R {
    HOST.with(|h| {
        let mut h = h.borrow_mut();
        let host = h.get_or_insert_with(|| {
            #[allow(unused_mut)]
            let mut b = EventLoop::builder();
            #[cfg(windows)]
            winit::platform::windows::EventLoopBuilderExtWindows::with_any_thread(&mut b, true);
            #[cfg(all(unix, not(target_os = "android"), not(target_vendor = "apple")))]
            winit::platform::x11::EventLoopBuilderExtX11::with_any_thread(&mut b, true);
            #[cfg(target_os = "android")]
            winit::platform::android::EventLoopBuilderExtAndroid::with_android_app(&mut b, ANDROID_APP.get().expect("no Android app").clone());
            Host {
                event_loop: b.build().expect("cannot open the window system"),
                app: App {
                    want: None,
                    window: None,
                    gl: None,
                    input: VecDeque::new(),
                    early: None,
                    overlay_changed: false,
                    cursor: PhysicalPosition::new(0.0, 0.0),
                    alt: false,
                    shift: false,
                    focused: true,
                    cursor_caught: false,
                    cursor_hidden: false,
                    pad_focus: false,
                    player_start: false,
                    pad_escape: false,
                    menu_consumed: [false; 5],
                    mark_shot: None,
                    resumed: false,
                    touch: None,
                },
            }
        });
        f(host)
    })
}

/// Open the window (shown at the next pump).
pub fn open(title: &str) {
    if !on_main() {
        return;
    }
    with_host(|h| {
        if h.app.window.is_none() {
            h.app.want = Some(title.to_string());
        }
    });
    pump(Duration::ZERO);
    // Android: the window comes only once the activity is resumed; the game draws (Glide opens)
    // right after this, so wait for it
    let start = std::time::Instant::now();
    while cfg!(target_os = "android") && with_host(|h| h.app.window.is_none()) && start.elapsed() < Duration::from_secs(10) {
        pump(Duration::from_millis(10));
    }
}

/// The app is in the background (Android, `App::suspended`): the game stops here, on its own
/// thread, until it is back. Sound stops where it is and the game's clocks stand still (no
/// frame sees the time away).
fn background(h: &mut Host) {
    log!("in the background: paused");
    let time = super::kernel32::guest_us();
    super::dsound::halt(true);
    while !h.app.resumed {
        if let winit::platform::pump_events::PumpStatus::Exit(_) = h.event_loop.pump_app_events(Some(Duration::from_millis(250)), &mut h.app) {
            break;
        }
    }
    super::kernel32::set_guest_us(time);
    super::dsound::halt(false);
    log!("back from the background");
}

/// Android: the start's error screen (`splash.rs`) on the game's event loop (only one may be
/// made in a process), its own handler taking the events. Returns false off the main thread.
#[cfg(target_os = "android")]
pub fn pump_with<A: ApplicationHandler>(handler: &mut A, wait: Duration) -> bool {
    if !on_main() {
        return false;
    }
    with_host(|h| {
        let _ = h.event_loop.pump_app_events(Some(wait), handler);
    });
    true
}

/// Android: whether the activity is resumed, as a handler of `pump_with` saw it last (the
/// window's App would wait for a resume that came before).
#[cfg(target_os = "android")]
pub fn set_resumed(on: bool) {
    with_host(|h| h.app.resumed = on);
}

/// Handle the window system's events, waiting up to `wait` for one.
pub fn pump(wait: Duration) {
    if !on_main() {
        return;
    }
    with_host(|h| {
        if let Some((px, w, hh)) = PENDING.lock().unwrap().take() {
            h.app.frame(&px, w, hh);
        }
        if let Some(v) = VIDEO.lock().unwrap().take() {
            if let Some(gl) = &mut h.app.gl {
                gl.video(v.as_ref().map(|(px, w, hh)| (&px[..], *w, *hh)));
                h.app.draw();
            }
        }
        let _ = h.event_loop.pump_app_events(Some(wait), &mut h.app);
        if cfg!(target_os = "android") && !h.app.resumed && h.app.window.is_some() {
            background(h);
        }
        h.app.catch_cursor();
        scripted(&mut h.app.input);
        if let Some(down) = super::dinput::poll() {
            h.app.player_start = down;
        }
        super::menumusic::poll();
        let step = super::menupad::step(&mut h.app.input);
        let progress = if super::alternative_menu::enabled() && step.main_menu {
            super::alternative_menu::progress()
        } else {
            None
        };
        if h.app.gl.as_mut().is_some_and(|gl| gl.set_menu_shell(progress)) {
            h.app.overlay_changed = true;
            h.app.draw();
        }
        // In the main menu, Start must come from the same controller as navigation.
        // During gameplay, keep the existing player-one pause behavior.
        let start = if step.main_menu { step.start } else { h.app.player_start };
        if start != h.app.pad_escape {
            h.app.pad_escape = start;
            let (vk, scan) = vk_of(KeyCode::Escape).unwrap();
            h.app.input.push_back(Input::Key { vk, scan, down: start, repeat: false });
        }
        h.app.pad_focus = step.focus;
        if let (Some(o), Some(gl)) = (step.overlay, &mut h.app.gl) {
            let (w, hh) = (super::dialog::OV_W as u32, super::dialog::OV_H as u32);
            gl.overlay(o.as_ref().map(|px| (&px[..], w, hh)));
            h.app.overlay_changed = true;
            h.app.draw();
        }
        h.app.catch_cursor();
    });
}

/// FCOP_INPUT="9000:click@484,303 12000:Enter 15000:Up*3000": input at fixed times (ms
/// after start) for tests. `click@x,y` / `rclick@x,y` / `mclick` / `x1click` / `x2click` (frame
/// pixels, after a move there; held 100 ms or `*ms`), `move@x,y`, `wheel@n` (lines), a key held
/// 100 ms or `*ms` (Enter, Escape, Space, Tab, Up, Down, Left, Right, Ctrl, Alt, Shift,
/// Backspace, Delete, A-Z, 0-9, Numpad0-9, F1-F12, or winit's name: Minus, ShiftRight...),
/// `close` (the window's close button), `blur` / `focus` (the window loses or gets the focus),
/// `poke@511fc0=1` (a dword written to guest memory, hex address and value), a cheat by name
/// (`win`, see `cheats::CHEATS`), `text@Name` (typed characters, `_` a space), `char@0d` (one,
/// hex), `pad@A*500` (a control of the scripted pad held, `dinput::CONTROLS`), `pad@LX=-1*1000`
/// (its stick at a value, -1...1, y up). `FCOP_INPUT=@file.txt` reads the items from a file (as
/// `FCOP_RECORD` writes them, `record.rs`); `#` starts a comment to the end of the line.
fn scripted(input: &mut VecDeque<Input>) {
    static SCRIPT: Mutex<Option<VecDeque<(u64, Input)>>> = Mutex::new(None);
    let mut s = SCRIPT.lock().unwrap();
    let script = s.get_or_insert_with(|| parse_script(script_text()));
    let now = super::kernel32::start_time().elapsed().as_millis() as u64;
    while script.front().is_some_and(|e| e.0 <= now) {
        match script.pop_front().unwrap().1 {
            Input::Poke(a, v) => super::mem().wr32(a, v),
            Input::Cheat(k) => super::cheats::request(k),
            Input::Pad(k, v) => super::dinput::script(k, v),
            i => input.push_back(i),
        }
    }
}

/// The scripted input's items (FCOP_INPUT, or the file it names with `@`), comments removed.
pub fn script_text() -> &'static str {
    static TEXT: OnceLock<String> = OnceLock::new();
    TEXT.get_or_init(|| {
        let Ok(v) = std::env::var("FCOP_INPUT") else { return String::new() };
        let text = match v.strip_prefix('@') {
            Some(path) => std::fs::read_to_string(path).unwrap_or_else(|e| {
                log!("FCOP_INPUT: cannot read {path}: {e}");
                String::new()
            }),
            None => v,
        };
        text.lines().map(|l| l.split('#').next().unwrap_or("")).collect::<Vec<_>>().join("\n")
    })
}

fn parse_script(text: &str) -> VecDeque<(u64, Input)> {
    let mut ev = Vec::new();
    for item in text.split_whitespace() {
        let Some((t, what)) = item.split_once(':') else { continue };
        let Ok(t) = t.parse::<u64>() else { continue };
        let at = |s: &str| -> Option<(i32, i32)> {
            let (x, y) = s.split_once(',')?;
            Some((x.parse().ok()?, y.parse().ok()?))
        };
        if let Some(text) = what.strip_prefix("text@") {
            // typed characters (WM_CHAR), 50 ms apart; `_` is a space
            for (n, ch) in text.chars().filter(|&c| (c as u32) < 256).enumerate() {
                ev.push((t + 50 * n as u64, Input::Char(if ch == '_' { b' ' } else { ch as u8 })));
            }
        } else if let Some(ch) = what.strip_prefix("char@").and_then(|h| u8::from_str_radix(h, 16).ok()) {
            ev.push((t, Input::Char(ch)));
        } else if let Some(n) = what.strip_prefix("wheel@").and_then(|n| n.parse().ok()) {
            ev.push((t, Input::Wheel(n)));
        } else if let Some(p) = what.strip_prefix("pad@") {
            let (name, hold) = p.split_once('*').map_or((p, 100), |(n, h)| (n, h.parse().unwrap_or(100)));
            let (name, v) = name.split_once('=').map_or((name, 1.0), |(n, v)| (n, v.parse().unwrap_or(0.0)));
            let Some(k) = super::dinput::CONTROLS.iter().position(|&c| c == name) else {
                eprintln!("FCOP_INPUT: unknown pad control {name} ({})", super::dinput::CONTROLS.join(", "));
                continue;
            };
            ev.push((t, Input::Pad(k, v)));
            ev.push((t + hold, Input::Pad(k, 0.0)));
        } else if let Some(p) = what.strip_prefix("poke@") {
            let hex = |s: &str| u32::from_str_radix(s, 16).ok();
            if let Some((a, v)) = p.split_once('=').and_then(|(a, v)| Some((hex(a)?, hex(v)?))) {
                ev.push((t, Input::Poke(a, v)));
            }
        } else if let Some((b, xy)) = what.split_once('@') {
            let (xy, hold) = xy.split_once('*').map_or((xy, 100), |(p, h)| (p, h.parse().unwrap_or(100)));
            let Some((x, y)) = at(xy) else { continue };
            ev.push((t, Input::Move(x, y)));
            let b = match b {
                "click" => 0,
                "rclick" => 1,
                "mclick" => 2,
                "x1click" => 3,
                "x2click" => 4,
                _ => continue,
            };
            ev.push((t + 30, Input::Button(b, true)));
            ev.push((t + 30 + hold, Input::Button(b, false)));
        } else if what == "close" {
            ev.push((t, Input::Close));
        } else if what == "blur" || what == "focus" {
            ev.push((t, Input::Focus(what == "focus")));
        } else if let Some(k) = super::cheats::find(what) {
            ev.push((t, Input::Cheat(k)));
        } else {
            let (name, hold) = what.split_once('*').map_or((what, 100), |(n, h)| (n, h.parse().unwrap_or(100)));
            let Some((vk, scan)) = key_by_name(name).and_then(vk_of) else {
                eprintln!("FCOP_INPUT: unknown key {name} (cheats: {})", super::cheats::names());
                continue;
            };
            ev.push((t, Input::Key { vk, scan, down: true, repeat: false }));
            ev.push((t + hold, Input::Key { vk, scan, down: false, repeat: false }));
        }
    }
    ev.sort_by_key(|e| e.0);
    ev.into()
}

const FN: [KeyCode; 12] = [
    KeyCode::F1, KeyCode::F2, KeyCode::F3, KeyCode::F4, KeyCode::F5, KeyCode::F6, KeyCode::F7, KeyCode::F8, KeyCode::F9, KeyCode::F10,
    KeyCode::F11, KeyCode::F12,
];

fn key_by_name(n: &str) -> Option<KeyCode> {
    use KeyCode::*;
    const LETTERS: [KeyCode; 26] = [
        KeyA, KeyB, KeyC, KeyD, KeyE, KeyF, KeyG, KeyH, KeyI, KeyJ, KeyK, KeyL, KeyM, KeyN, KeyO, KeyP, KeyQ, KeyR, KeyS, KeyT, KeyU,
        KeyV, KeyW, KeyX, KeyY, KeyZ,
    ];
    const DIGITS: [KeyCode; 10] = [Digit0, Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9];
    const PAD: [KeyCode; 10] = [Numpad0, Numpad1, Numpad2, Numpad3, Numpad4, Numpad5, Numpad6, Numpad7, Numpad8, Numpad9];
    let b = n.as_bytes();
    if b.len() == 1 && b[0].is_ascii_alphabetic() {
        return Some(LETTERS[(b[0].to_ascii_uppercase() - b'A') as usize]);
    }
    if b.len() == 1 && b[0].is_ascii_digit() {
        return Some(DIGITS[(b[0] - b'0') as usize]);
    }
    if let Some(d) = n.strip_prefix("Numpad").and_then(|d| d.parse::<usize>().ok()) {
        return PAD.get(d).copied();
    }
    if let Some(d) = n.strip_prefix('F').and_then(|d| d.parse::<usize>().ok()) {
        return FN.get(d.wrapping_sub(1)).copied();
    }
    match n {
        "Return" => return Some(Enter),
        "Esc" => return Some(Escape),
        _ => {}
    }
    SHORT.iter().find(|s| s.0 == n).map(|s| s.1).or_else(|| OTHER.into_iter().find(|k| format!("{k:?}") == n))
}

/// Keys with a short name in FCOP_INPUT besides letters, digits, Numpad<n> and F<n>.
const SHORT: [(&str, KeyCode); 13] = [
    ("Enter", KeyCode::Enter),
    ("Escape", KeyCode::Escape),
    ("Space", KeyCode::Space),
    ("Tab", KeyCode::Tab),
    ("Up", KeyCode::ArrowUp),
    ("Down", KeyCode::ArrowDown),
    ("Left", KeyCode::ArrowLeft),
    ("Right", KeyCode::ArrowRight),
    ("Ctrl", KeyCode::ControlLeft),
    ("Alt", KeyCode::AltLeft),
    ("Shift", KeyCode::ShiftLeft),
    ("Backspace", KeyCode::Backspace),
    ("Delete", KeyCode::Delete),
];

/// The other keys the game gets (`vk_of`), by winit's name.
const OTHER: [KeyCode; 26] = {
    use KeyCode::*;
    [
        NumpadEnter, ShiftRight, ControlRight, AltRight, Insert, Home, End, PageUp, PageDown, NumpadAdd, NumpadSubtract,
        NumpadMultiply, NumpadDivide, NumpadDecimal, Minus, Equal, Comma, Period, Slash, Semicolon, Quote, BracketLeft,
        BracketRight, Backslash, Backquote, Pause,
    ]
};

/// The FCOP_INPUT name of the key with this virtual-key and scan code (`record.rs`).
pub fn key_name(vk: u8, scan: u8) -> Option<String> {
    let mut names: Vec<String> = SHORT.iter().map(|s| s.0.to_string()).collect();
    names.extend((b'A'..=b'Z').chain(b'0'..=b'9').map(|c| (c as char).to_string()));
    names.extend((0..10).map(|d| format!("Numpad{d}")));
    names.extend((1..=12).map(|d| format!("F{d}")));
    names.extend(OTHER.iter().map(|k| format!("{k:?}")));
    names.into_iter().find(|n| key_by_name(n).and_then(vk_of) == Some((vk, scan)))
}

/// The next input event, if any (call `pump` first).
pub fn next_input() -> Option<Input> {
    if !on_main() {
        return None;
    }
    with_host(|h| h.app.input.pop_front())
}

/// Show a frame of 0RGB pixels, scaled to the window with its aspect kept.
pub fn present(pixels: &[u32], w: u32, h: u32) {
    if !on_main() {
        *PENDING.lock().unwrap() = Some((pixels.to_vec(), w, h));
        return;
    }
    with_host(|host| host.app.frame(pixels, w, h));
}

/// Run `f` with the OpenGL context (None before the window exists or off the main thread).
pub fn with_gl<R>(f: impl FnOnce(&mut Gl) -> R) -> Option<R> {
    if !on_main() {
        return None;
    }
    with_host(|h| h.app.gl.as_mut().map(f))
}

/// Show a texture something rendered (first row at the bottom), w x h, with a gamma.
pub fn show_texture(tex: glow::Texture, w: u32, h: u32, gamma: f32) {
    if !on_main() {
        return;
    }
    with_host(|host| {
        if let Some(gl) = &mut host.app.gl {
            super::stats::picture();
            gl.shown = (tex, w, h, false, gamma);
            let begin = std::time::Instant::now();
            host.app.draw();
            super::framelog::shown(begin);
        }
    });
}

/// FCOP_SHOT=file.png: the picture shown is written there (as the window shows it), at most
/// every half second, and at every change of the overlay (for checks without looking). A
/// `{t}` in the name is replaced by the time since start in ms (as in FCOP_INPUT), so every
/// picture is kept.
fn shot_path() -> Option<&'static String> {
    static PATH: OnceLock<Option<String>> = OnceLock::new();
    PATH.get_or_init(|| std::env::var("FCOP_SHOT").ok()).as_ref()
}

/// `FCOP_SHOT_MS`: the time between pictures (default 500 ms).
fn shot_ms() -> u64 {
    static MS: OnceLock<u64> = OnceLock::new();
    *MS.get_or_init(|| std::env::var("FCOP_SHOT_MS").ok().and_then(|v| v.parse().ok()).unwrap_or(500))
}

static LAST_SHOT: Mutex<Option<std::time::Instant>> = Mutex::new(None);

fn shot_due(force: bool) -> bool {
    shot_path().is_some() && (force || LAST_SHOT.lock().unwrap().is_none_or(|t| t.elapsed() >= Duration::from_millis(shot_ms())))
}

fn write_shot(px: &[u32], w: u32, h: u32) {
    *LAST_SHOT.lock().unwrap() = Some(std::time::Instant::now());
    if let Some(path) = shot_path() {
        let t = super::kernel32::start_time().elapsed().as_millis();
        let _ = std::fs::write(path.replace("{t}", &format!("{t:06}")), png(px, w, h));
    }
}

/// An uncompressed PNG of 0RGB pixels.
fn png(pixels: &[u32], w: u32, h: u32) -> Vec<u8> {
    fn crc(data: &[u8]) -> u32 {
        let mut c = !0u32;
        for &b in data {
            c ^= b as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 };
            }
        }
        !c
    }
    fn chunk(out: &mut Vec<u8>, kind: &[u8], data: &[u8]) {
        out.extend((data.len() as u32).to_be_bytes());
        let start = out.len();
        out.extend(kind);
        out.extend(data);
        let c = crc(&out[start..]);
        out.extend(c.to_be_bytes());
    }
    let mut raw = Vec::with_capacity(((w * 3 + 1) * h) as usize);
    for row in pixels.chunks(w as usize).take(h as usize) {
        raw.push(0);
        for p in row {
            raw.extend([(p >> 16) as u8, (p >> 8) as u8, *p as u8]);
        }
    }
    // zlib stream of stored deflate blocks
    let mut z = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = raw.chunks(0xffff).collect();
    for (k, b) in blocks.iter().enumerate() {
        z.push((k + 1 == blocks.len()) as u8);
        z.extend((b.len() as u16).to_le_bytes());
        z.extend((!(b.len() as u16)).to_le_bytes());
        z.extend(*b);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &x in &raw {
        a = (a + x as u32) % 65521;
        b = (b + a) % 65521;
    }
    z.extend((b << 16 | a).to_be_bytes());
    let mut out = vec![0x89, b'P', b'N', b'G', 13, 10, 0x1a, 10];
    let mut ihdr = Vec::new();
    ihdr.extend(w.to_be_bytes());
    ihdr.extend(h.to_be_bytes());
    ihdr.extend([8, 2, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    out
}

/// Draw `pixels` (ARGB, w x h) over the game's frames, stretched to the frame's area; `None`
/// removes it.
pub fn set_overlay(overlay: Option<(Vec<u32>, u32, u32)>) {
    if !on_main() {
        return;
    }
    with_host(|h| {
        if let Some(gl) = &mut h.app.gl {
            gl.overlay(overlay.as_ref().map(|(px, w, hh)| (&px[..], *w, *hh)));
            h.app.overlay_changed = true;
            h.app.draw();
        }
    });
}

/// Show a video frame (0RGB, w x h) over the game's frames, as large as fits the window and
/// centred; `None` removes it. Any thread; shown at the next pump.
pub fn set_video(frame: VideoFrame) {
    *VIDEO.lock().unwrap() = Some(frame);
}

/// Size of the last frame shown (input positions are in its pixels).
pub fn frame_size() -> (u32, u32) {
    if !on_main() {
        return (640, 480);
    }
    with_host(|h| h.app.gl.as_ref().map_or((640, 480), |g| (g.shown.1, g.shown.2)))
}

/// The window's drawable size in pixels (1280x960 before it exists).
pub fn window_size() -> (u32, u32) {
    if !on_main() {
        return (1280, 960);
    }
    with_host(|h| h.app.window.as_ref().map(|w| w.inner_size()).filter(|s| s.width > 0 && s.height > 0).map_or((1280, 960), |s| (s.width, s.height)))
}

/// The display the window is on: its size and the sizes of its video modes (largest first,
/// at least 640x480).
pub fn display_modes() -> ((u32, u32), Vec<(u32, u32)>) {
    let none = ((1280, 960), Vec::new());
    if !on_main() {
        return none;
    }
    with_host(|h| {
        let Some(m) = h.app.window.as_ref().and_then(|w| w.current_monitor()) else { return none };
        let desktop = (m.size().width, m.size().height);
        let mut modes: Vec<(u32, u32)> = m.video_modes().map(|v| (v.size().width, v.size().height)).filter(|&(w, h)| w >= 640 && h >= 480).collect();
        modes.sort_unstable_by(|a, b| b.cmp(a));
        modes.dedup();
        (desktop, modes)
    })
}

/// The refresh rate of the display the window is on (Hz), looked up again every 2 s (it
/// changes when the window moves to another display). None when unknown.
pub fn refresh_hz() -> Option<f64> {
    static LAST: Mutex<Option<(std::time::Instant, Option<f64>)>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap();
    if let Some((at, hz)) = *last {
        if at.elapsed() < Duration::from_secs(2) || !on_main() {
            return hz;
        }
    } else if !on_main() {
        return None;
    }
    let hz = with_host(|h| h.app.window.as_ref().and_then(|w| w.current_monitor()).and_then(|m| m.refresh_rate_millihertz()))
        .filter(|&mhz| mhz >= 20_000)
        .map(|mhz| mhz as f64 / 1000.0);
    if last.is_none_or(|(_, old)| old != hz) {
        log!("display: refresh rate {}", hz.map_or("unknown".into(), |hz| format!("{hz:.3} Hz")));
    }
    *last = Some((std::time::Instant::now(), hz));
    hz
}

/// V-Sync on or off from the next picture on.
pub fn set_vsync(on: bool) {
    with_gl(|g| g.set_vsync(on));
}

/// Is the window fullscreen?
pub fn is_fullscreen() -> bool {
    on_main() && with_host(|h| h.app.window.as_ref().is_some_and(|w| w.fullscreen().is_some()))
}

/// Borderless fullscreen on the window's display, or a window again.
pub fn set_fullscreen(on: bool) {
    if !on_main() {
        return;
    }
    with_host(|h| {
        if let Some(w) = &h.app.window {
            if w.fullscreen().is_some() != on {
                w.set_fullscreen(on.then_some(winit::window::Fullscreen::Borderless(None)));
            }
        }
    });
}

/// Give the window this inner size (unless it is fullscreen).
pub fn set_window_size(w: u32, h: u32) {
    if !on_main() {
        return;
    }
    with_host(|host| {
        if let Some(win) = host.app.window.as_ref().filter(|w| w.fullscreen().is_none()) {
            let _ = win.request_inner_size(winit::dpi::PhysicalSize::new(w, h));
        }
    });
}

/// The 4:3 part in the middle of a frame of w x h, where dialogs are shown: x offset and width.
pub fn overlay_span(w: u32, h: u32) -> (u32, u32) {
    let ow = w.min(h * 4 / 3);
    ((w - ow) / 2, ow)
}

/// Where a frame of w x h lands in a window of ww x wh: offset and scale.
pub fn fit(w: u32, h: u32, ww: u32, wh: u32) -> (f64, f64, f64) {
    let s = (ww as f64 / w as f64).min(wh as f64 / h as f64);
    ((ww as f64 - w as f64 * s) / 2.0, (wh as f64 - h as f64 * s) / 2.0, s)
}

/// Fit the 4:3 game frame into the centre of the fitted 16:9 menu shell.
pub fn menu_frame_fit(ww: u32, wh: u32) -> (f64, f64, f64) {
    let (x, y, scale) = fit(super::alternative_menu::WIDTH, super::alternative_menu::HEIGHT, ww, wh);
    (x + 120.0 * scale, y, scale * 540.0 / 480.0)
}

impl App {
    fn frame(&mut self, px: &[u32], w: u32, h: u32) {
        match &mut self.gl {
            Some(gl) => {
                super::stats::picture();
                gl.frame(px, w, h);
                self.draw();
            }
            None => self.early = Some((px.to_vec(), w, h)),
        }
    }

    fn draw(&mut self) {
        let (Some(win), Some(gl)) = (&self.window, &mut self.gl) else { return };
        let size = win.inner_size();
        if size.width == 0 || size.height == 0 {
            return;
        }
        let want_shot = shot_due(self.overlay_changed);
        let mark = self.mark_shot.take();
        if let Some((px, w, h)) = gl.draw(size.width, size.height, want_shot || mark.is_some(), super::stats::on()) {
            if want_shot {
                write_shot(&px, w, h);
                self.overlay_changed = false;
            }
            if let Some(path) = mark {
                let _ = std::fs::write(path, png(&px, w, h));
            }
        }
    }

    /// Input from the window system for the game (recorded with FCOP_RECORD).
    fn push(&mut self, i: Input) {
        super::record::input(&i);
        self.input.push_back(i);
    }

    fn create(&mut self, el: &ActiveEventLoop) {
        // Android has a surface to draw into only once the activity is resumed
        if cfg!(target_os = "android") && !self.resumed {
            return;
        }
        let Some(title) = self.want.take() else { return };
        // FCOP_WINDOW=1920x1080: the window's starting size in pixels (tests); else the
        // resolution chosen in Preferences, else 1280x960
        let size = std::env::var("FCOP_WINDOW")
            .ok()
            .and_then(|v| v.split_once('x').and_then(|(w, h)| Some((w.parse::<u32>().ok()?, h.parse::<u32>().ok()?))))
            .or_else(super::display::chosen);
        let attrs = crate::icon::with_icon(Window::default_attributes().with_title(title));
        let attrs = attrs.with_fullscreen(super::display::fullscreen().then_some(winit::window::Fullscreen::Borderless(None)));
        let attrs = match size {
            Some((w, h)) => attrs.with_inner_size(winit::dpi::PhysicalSize::new(w, h)),
            None => attrs.with_inner_size(LogicalSize::new(1280.0, 960.0)),
        };
        let (win, gl) = Gl::new(el, attrs, super::fps::vsync());
        // to the front, while our start window still has the foreground (Windows lets only the
        // foreground's process bring a window forward)
        win.focus_window();
        self.window = Some(win);
        crate::splash::close();
        self.gl = Some(gl);
        if let Some((px, w, h)) = self.early.take() {
            self.frame(&px, w, h);
        }
    }

    /// Hide the cursor and confine it to the window while the game hides it and the window has
    /// the focus (Windows and X11 confine it; Wayland and macOS only lock it in place).
    fn catch_cursor(&mut self) {
        let Some(win) = &self.window else { return };
        let catch = self.focused && CURSOR_HIDDEN.load(Ordering::Relaxed) && !free_cursor();
        // hidden while a gamepad chooses in the menu too (`menupad`)
        let hide = catch || self.focused && self.pad_focus && !free_cursor();
        if hide != self.cursor_hidden {
            self.cursor_hidden = hide;
            win.set_cursor_visible(!hide);
        }
        if catch == self.cursor_caught {
            return;
        }
        self.cursor_caught = catch;
        let grab = if catch {
            win.set_cursor_grab(CursorGrabMode::Confined).or_else(|_| win.set_cursor_grab(CursorGrabMode::Locked))
        } else {
            win.set_cursor_grab(CursorGrabMode::None)
        };
        if let Err(e) = grab {
            log!("warn: cursor grab: {e}");
        }
    }

    /// Whether alternative-menu input is active rather than dialog or video input.
    fn menu_interactive(&self) -> bool {
        !super::dialog::any_open() && self.gl.as_ref().is_some_and(Gl::menu_interactive)
    }

    /// Whether the physical cursor is inside the displayed game frame.
    fn cursor_in_frame(&self) -> bool {
        let (Some(win), Some(gl)) = (&self.window, &self.gl) else { return false };
        let size = win.inner_size();
        let (w, h) = (gl.shown.1, gl.shown.2);
        let (x, y, scale) = if gl.menu_interactive() && (w, h) == (640, 480) {
            menu_frame_fit(size.width.max(1), size.height.max(1))
        } else {
            fit(w, h, size.width.max(1), size.height.max(1))
        };
        self.cursor.x >= x && self.cursor.x < x + w as f64 * scale
            && self.cursor.y >= y && self.cursor.y < y + h as f64 * scale
    }

    /// The cursor in shell pixels, if it is inside the fitted shell.
    fn shell_pos(&self) -> Option<(i32, i32)> {
        let size = self.window.as_ref()?.inner_size();
        let (x, y, scale) = fit(super::alternative_menu::WIDTH, super::alternative_menu::HEIGHT, size.width.max(1), size.height.max(1));
        let (x, y) = ((self.cursor.x - x) / scale, (self.cursor.y - y) / scale);
        (x >= 0.0 && x < super::alternative_menu::WIDTH as f64 && y >= 0.0 && y < super::alternative_menu::HEIGHT as f64)
            .then_some((x as i32, y as i32))
    }

    /// The cursor in frame pixels.
    fn frame_pos(&self) -> (i32, i32) {
        let Some(win) = &self.window else { return (0, 0) };
        let size = win.inner_size();
        let (w, h) = self.gl.as_ref().map_or((640, 480), |g| (g.shown.1, g.shown.2));
        let (ox, oy, s) = if self.gl.as_ref().is_some_and(Gl::menu_interactive) && (w, h) == (640, 480) {
            menu_frame_fit(size.width.max(1), size.height.max(1))
        } else {
            fit(w, h, size.width.max(1), size.height.max(1))
        };
        let x = ((self.cursor.x - ox) / s).clamp(0.0, w as f64 - 1.0);
        let y = ((self.cursor.y - oy) / s).clamp(0.0, h as f64 - 1.0);
        (x as i32, y as i32)
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        self.resumed = true;
        // back from the background (Android): a surface on the new window, the last picture
        if let (Some(win), Some(gl)) = (&self.window, &mut self.gl) {
            gl.resume(win);
            self.draw();
        }
        self.create(el);
    }

    /// Android: the app went into the background, its window's surface is going away.
    fn suspended(&mut self, _: &ActiveEventLoop) {
        self.resumed = false;
        if let Some(gl) = &mut self.gl {
            gl.suspend();
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        self.create(el);
    }

    fn window_event(&mut self, el: &ActiveEventLoop, wid: WindowId, e: WindowEvent) {
        match e {
            // a touch screen: the first finger is the mouse with its left button held
            WindowEvent::Touch(t) => {
                use winit::event::TouchPhase;
                let (device_id, position) = (t.device_id, t.location);
                let button = |state| WindowEvent::MouseInput { device_id, state, button: MouseButton::Left };
                // in a mission the fingers are a gamepad (`touchpad`), the mouse's finger stays it
                if self.touch != Some(t.id) {
                    let size = self.window.as_ref().map_or((1, 1), |w| (w.inner_size().width, w.inner_size().height));
                    if super::touchpad::touch(t.id, t.phase, position.x as f32, position.y as f32, size.0, size.1) {
                        return;
                    }
                }
                match t.phase {
                    TouchPhase::Started if self.touch.is_none() => {
                        self.touch = Some(t.id);
                        self.window_event(el, wid, WindowEvent::CursorMoved { device_id, position });
                        self.window_event(el, wid, button(ElementState::Pressed));
                    }
                    TouchPhase::Moved if self.touch == Some(t.id) => {
                        self.window_event(el, wid, WindowEvent::CursorMoved { device_id, position });
                    }
                    TouchPhase::Ended | TouchPhase::Cancelled if self.touch == Some(t.id) => {
                        self.touch = None;
                        self.window_event(el, wid, WindowEvent::CursorMoved { device_id, position });
                        self.window_event(el, wid, button(ElementState::Released));
                    }
                    _ => {}
                }
            }
            WindowEvent::CloseRequested => self.push(Input::Close),
            WindowEvent::Focused(f) => {
                self.focused = f;
                // Windows drops a confinement when the focus goes: set it anew when it comes back
                self.cursor_caught = false;
                self.cursor_hidden = false;
                if let Some(w) = self.window.as_ref().filter(|_| !f) {
                    w.set_cursor_visible(true);
                    let _ = w.set_cursor_grab(CursorGrabMode::None);
                }
                self.push(Input::Focus(f));
            }
            WindowEvent::Resized(size) => {
                if let Some(gl) = &self.gl {
                    gl.resize(size.width, size.height);
                }
                self.draw();
            }
            WindowEvent::RedrawRequested => self.draw(),
            WindowEvent::CursorMoved { position, .. } => {
                // only a real move (Windows repeats WM_MOUSEMOVE when the cursor is hidden...)
                if position != self.cursor {
                    super::menupad::mouse_moved();
                }
                self.cursor = position;
                let (mut x, mut y) = self.frame_pos();
                if self.menu_interactive() {
                    (x, y) = if self.cursor_in_frame() {
                        let progress = super::alternative_menu::progress();
                        let section = super::alternative_menu::section();
                        let mode = progress.as_ref().map_or(super::alternative_menu::Mode::Unknown, |p| p.mode);
                        let (tx, ty, tw, th) = super::alternative_menu::TUTORIAL;
                        let virtual_control = section == super::alternative_menu::Section::Mission
                            && (super::alternative_menu::map_button_at_mode(mode, x, y).is_some()
                                || (mode == super::alternative_menu::Mode::PrecinctAssault
                                    && x >= tx && x < tx + tw && y >= ty && y < ty + th));
                        if virtual_control {
                            (-1, -1)
                        } else {
                            super::alternative_menu::source_point(
                                section,
                                progress.as_ref().is_some_and(|p| p.sky_captain),
                                progress.as_ref().is_some_and(|p| p.single_player),
                                x, y,
                            ).unwrap_or((-1, -1))
                        }
                    } else {
                        (-1, -1)
                    };
                }
                self.push(Input::Move(x, y));
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let lines = match delta {
                    winit::event::MouseScrollDelta::LineDelta(_, y) => y.round() as i32,
                    winit::event::MouseScrollDelta::PixelDelta(p) => (p.y / 40.0).round() as i32,
                };
                if lines != 0 {
                    self.push(Input::Wheel(lines));
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let b = match button {
                    MouseButton::Left => 0,
                    MouseButton::Right => 1,
                    MouseButton::Middle => 2,
                    MouseButton::Back | MouseButton::Other(4) => 3,
                    MouseButton::Forward | MouseButton::Other(5) => 4,
                    _ => return,
                };
                let down = state == ElementState::Pressed;
                if down && self.gl.as_ref().is_some_and(Gl::menu_interactive)
                    && super::dialog::settings_preferences_active()
                    && self.shell_pos().is_some_and(|(sx, sy)| super::alternative_menu::quit_at(super::alternative_menu::section(), sx, sy))
                {
                    self.menu_consumed[b as usize] = true;
                    if b == 0 {
                        self.push(Input::QuitMenu);
                    }
                    return;
                }
                if down && self.gl.as_ref().is_some_and(Gl::menu_interactive)
                    && super::dialog::settings_preferences_active() && self.cursor_in_frame()
                {
                    let (x, y) = self.frame_pos();
                    if let Some(tab) = super::alternative_menu::tab_at(x, y) {
                        self.menu_consumed[b as usize] = true;
                        if b == 0 && tab != super::alternative_menu::Section::Settings {
                            self.push(Input::SettingsTab(tab));
                        }
                        return;
                    }
                }
                if down && self.menu_interactive() {
                    let (x, y) = self.frame_pos();
                    if self.shell_pos().is_some_and(|(sx, sy)| super::alternative_menu::help_at(super::alternative_menu::section(), sx, sy)) {
                        self.menu_consumed[b as usize] = true;
                        if b == 0 {
                            self.push(Input::MenuSound);
                            self.push(Input::HelpMenu);
                        }
                        return;
                    }
                    if self.shell_pos().is_some_and(|(sx, sy)| super::alternative_menu::quit_at(super::alternative_menu::section(), sx, sy)) {
                        self.menu_consumed[b as usize] = true;
                        if b == 0 {
                            self.push(Input::MenuSound);
                            self.push(Input::QuitMenu);
                        }
                        return;
                    }
                    if !self.cursor_in_frame() {
                        self.menu_consumed[b as usize] = true;
                        return;
                    }
                    if let Some(tab) = super::alternative_menu::tab_at(x, y) {
                        self.menu_consumed[b as usize] = true;
                        if b == 0 {
                            super::alternative_menu::select(tab);
                            self.push(Input::MenuSound);
                            if tab == super::alternative_menu::Section::Settings {
                                self.push(Input::Preferences);
                            }
                        }
                        return;
                    }
                    if super::alternative_menu::section() == super::alternative_menu::Section::Mission {
                        let mode = super::alternative_menu::progress().map_or(super::alternative_menu::Mode::Unknown, |p| p.mode);
                        if let Some(forward) = super::alternative_menu::map_button_at_mode(mode, x, y) {
                            self.menu_consumed[b as usize] = true;
                            if b == 0 {
                                super::menupad::select_adjacent_map(&mut self.input, forward);
                            }
                            return;
                        }
                        let (tx, ty, tw, th) = super::alternative_menu::TUTORIAL;
                        if mode == super::alternative_menu::Mode::PrecinctAssault
                            && x >= tx && x < tx + tw && y >= ty && y < ty + th {
                            self.menu_consumed[b as usize] = true;
                            if b == 0 {
                                self.push(Input::MenuSound);
                                self.push(Input::Tutorial);
                            }
                            return;
                        }
                    }
                    if super::alternative_menu::section() == super::alternative_menu::Section::Stats {
                        if let Some(page) = super::alternative_menu::stats_page_at(x, y) {
                            self.menu_consumed[b as usize] = true;
                            if b == 0 {
                                if matches!(page, super::alternative_menu::StatsPage::Achievements | super::alternative_menu::StatsPage::General) {
                                    super::alternative_menu::select_stats_page(page);
                                    self.push(Input::MenuSound);
                                } else {
                                    self.push(Input::StatsMode(page == super::alternative_menu::StatsPage::CrimeWar));
                                }
                            }
                            return;
                        }
                        if matches!(super::alternative_menu::stats_page(), super::alternative_menu::StatsPage::CrimeWar | super::alternative_menu::StatsPage::PrecinctAssault)
                            && let Some(forward) = super::alternative_menu::stats_nav_at(x, y) {
                            self.menu_consumed[b as usize] = true;
                            if b == 0 {
                                super::menupad::select_adjacent_map(&mut self.input, forward);
                            }
                            return;
                        }
                    }
                    let progress = super::alternative_menu::progress();
                    let Some((sx, sy)) = super::alternative_menu::source_point(
                        super::alternative_menu::section(),
                        progress.as_ref().is_some_and(|p| p.sky_captain),
                        progress.as_ref().is_some_and(|p| p.single_player),
                        x,
                        y,
                    ) else {
                        self.menu_consumed[b as usize] = true;
                        return;
                    };
                    self.push(Input::Move(sx, sy));
                } else if !down && std::mem::take(&mut self.menu_consumed[b as usize]) {
                    return;
                }
                self.push(Input::Button(b, down));
            }
            WindowEvent::ModifiersChanged(m) => {
                self.alt = m.state().alt_key();
                self.shift = m.state().shift_key();
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let down = event.state == ElementState::Pressed;
                if self.alt && matches!(event.physical_key, PhysicalKey::Code(KeyCode::Enter | KeyCode::NumpadEnter)) {
                    // Alt+Enter: borderless fullscreen on the window's display, or back
                    if down && !event.repeat {
                        if let Some(w) = &self.window {
                            let full = w.fullscreen().is_some();
                            w.set_fullscreen((!full).then_some(winit::window::Fullscreen::Borderless(None)));
                            super::display::remember_fullscreen(!full);
                        }
                    }
                    return;
                }
                // Android's Back key (no key code of its own) is Escape: the pause bar, a dialog's Cancel
                let physical = match event.logical_key {
                    winit::keyboard::Key::Named(winit::keyboard::NamedKey::BrowserBack) if cfg!(target_os = "android") => PhysicalKey::Code(KeyCode::Escape),
                    _ => event.physical_key,
                };
                if let PhysicalKey::Code(code) = physical {
                    // Shift+F<n>: a debug cheat in a `--features cheats` build (the game does not see the key)
                    let f = FN.iter().position(|&k| k == code).map(|i| i as u8 + 1);
                    if let Some(k) = f.filter(|_| self.shift).and_then(super::cheats::by_key) {
                        if down && !event.repeat {
                            super::cheats::request(k);
                        }
                        return;
                    }
                    // F11 while recording: a mark with a picture (the game does not see the key)
                    if code == KeyCode::F11 && super::record::on() {
                        if down && !event.repeat {
                            self.mark_shot = super::record::mark();
                            self.draw();
                        }
                        return;
                    }
                    if let Some((vk, scan)) = vk_of(code) {
                        self.push(Input::Key { vk, scan, down, repeat: event.repeat });
                    }
                }
                if down {
                    if let Some(t) = &event.text {
                        for ch in t.chars().filter(|&c| (c as u32) < 256) {
                            self.push(Input::Char(ch as u8));
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

/// Windows virtual-key code and set-1 scan code for a key.
fn vk_of(k: KeyCode) -> Option<(u8, u8)> {
    use KeyCode::*;
    let letters = [
        KeyA, KeyB, KeyC, KeyD, KeyE, KeyF, KeyG, KeyH, KeyI, KeyJ, KeyK, KeyL, KeyM, KeyN, KeyO, KeyP, KeyQ, KeyR, KeyS, KeyT, KeyU,
        KeyV, KeyW, KeyX, KeyY, KeyZ,
    ];
    const LETTER_SCAN: [u8; 26] =
        [0x1e, 0x30, 0x2e, 0x20, 0x12, 0x21, 0x22, 0x23, 0x17, 0x24, 0x25, 0x26, 0x32, 0x31, 0x18, 0x19, 0x10, 0x13, 0x1f, 0x14, 0x16, 0x2f, 0x11, 0x2d, 0x15, 0x2c];
    if let Some(i) = letters.iter().position(|&l| l == k) {
        return Some((b'A' + i as u8, LETTER_SCAN[i]));
    }
    let digits = [Digit0, Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9];
    if let Some(i) = digits.iter().position(|&d| d == k) {
        return Some((b'0' + i as u8, if i == 0 { 0x0b } else { 1 + i as u8 }));
    }
    let pad = [Numpad0, Numpad1, Numpad2, Numpad3, Numpad4, Numpad5, Numpad6, Numpad7, Numpad8, Numpad9];
    const PAD_SCAN: [u8; 10] = [0x52, 0x4f, 0x50, 0x51, 0x4b, 0x4c, 0x4d, 0x47, 0x48, 0x49];
    if let Some(i) = pad.iter().position(|&d| d == k) {
        return Some((0x60 + i as u8, PAD_SCAN[i]));
    }
    let f = [F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12];
    if let Some(i) = f.iter().position(|&d| d == k) {
        return Some((0x70 + i as u8, if i < 10 { 0x3b + i as u8 } else { 0x57 + (i as u8 - 10) }));
    }
    Some(match k {
        Escape => (0x1b, 0x01),
        Enter => (0x0d, 0x1c),
        NumpadEnter => (0x0d, 0x1c),
        Space => (0x20, 0x39),
        Tab => (0x09, 0x0f),
        Backspace => (0x08, 0x0e),
        ShiftLeft => (0x10, 0x2a),
        ShiftRight => (0x10, 0x36),
        ControlLeft | ControlRight => (0x11, 0x1d),
        AltLeft | AltRight => (0x12, 0x38),
        ArrowLeft => (0x25, 0x4b),
        ArrowUp => (0x26, 0x48),
        ArrowRight => (0x27, 0x4d),
        ArrowDown => (0x28, 0x50),
        Insert => (0x2d, 0x52),
        Delete => (0x2e, 0x53),
        Home => (0x24, 0x47),
        End => (0x23, 0x4f),
        PageUp => (0x21, 0x49),
        PageDown => (0x22, 0x51),
        NumpadAdd => (0x6b, 0x4e),
        NumpadSubtract => (0x6d, 0x4a),
        NumpadMultiply => (0x6a, 0x37),
        NumpadDivide => (0x6f, 0x35),
        NumpadDecimal => (0x6e, 0x53),
        Minus => (0xbd, 0x0c),
        Equal => (0xbb, 0x0d),
        Comma => (0xbc, 0x33),
        Period => (0xbe, 0x34),
        Slash => (0xbf, 0x35),
        Semicolon => (0xba, 0x27),
        Quote => (0xde, 0x28),
        BracketLeft => (0xdb, 0x1a),
        BracketRight => (0xdd, 0x1b),
        Backslash => (0xdc, 0x2b),
        Backquote => (0xc0, 0x29),
        Pause => (0x13, 0x45),
        _ => return None,
    })
}

/// The cursor is never caught nor hidden in scripted runs (`FCOP_INPUT`) or with
/// `FCOP_GRAB=0`: tests and debugging leave the mouse to the user.
fn free_cursor() -> bool {
    static FREE: OnceLock<bool> = OnceLock::new();
    *FREE.get_or_init(|| std::env::var_os("FCOP_INPUT").is_some() || std::env::var_os("FCOP_GRAB").is_some_and(|v| v == "0"))
}

#[cfg(test)]
mod menu_viewport_tests {
    use super::*;

    #[test]
    fn frame_fits_inside_shell_at_multiple_aspects() {
        for (w, h) in [(1920, 1080), (1280, 960), (900, 600)] {
            let (sx, sy, ss) = fit(super::super::alternative_menu::WIDTH, super::super::alternative_menu::HEIGHT, w, h);
            let (fx, fy, fs) = menu_frame_fit(w, h);
            assert!((fx - (sx + 120.0 * ss)).abs() < 0.001);
            assert!((fy - sy).abs() < 0.001);
            assert!((fx + 640.0 * fs - (sx + 840.0 * ss)).abs() < 0.001);
            assert!((fy + 480.0 * fs - (sy + 540.0 * ss)).abs() < 0.001);
        }
    }
}
