//! Our own settings inside the game's dialogs. For each dialog (by template id):
//! - `adjust` changes the template before the dialog is built: add our controls (ids from
//!   `FIRST_OURS`), move the game's, make the dialog larger;
//! - `init` runs after the game's WM_INITDIALOG: fill our controls, hide game controls;
//! - `command` handles clicks on our controls (the game's procedure never sees them), and
//!   may name a dialog to open on top;
//! - `ok` runs when the dialog's OK button is pressed: save our settings.
//!
//! Settings are REG_DWORD/REG_SZ values under the game's own key (`advapi32::FCOP_KEY`).

use crate::ver::Us;
use super::template::{Class, Item, Template};
use super::{Dialog, FIRST_OURS, Kind};
use crate::platform::{advapi32, mem};

/// The Preferences dialog and the game's procedure for it.
const PREFERENCES: u32 = 101;
const PREFERENCES_PROC: Us = Us(0x402030);
/// Its "Processor Select" label and combo box (the game hides them): our renderer choice goes there.
const PROCESSOR_LABEL: u32 = 1111;
const PROCESSOR_COMBO: u32 = 1023;

/// Its Display Mode list (the game's resolutions up to 1280x960): with Glide, our list of the
/// display's modes takes its place (`display.rs`).
const DISPLAY_MODE: u32 = 1021;
/// Its FullScreen box (the game hides it with Glide): ours goes there.
const GAME_FULLSCREEN: u32 = 1012;
/// Its "Filtering" box in the 3DFX Options group: our "Widescreen" box goes next to it.
const FILTERING: u32 = 1013;
/// Its 3DFX Options group: our frame rate, texture filtering and anti-aliasing go below it.
const OPTIONS_GROUP: u32 = 1125;
/// Its OK and Cancel buttons: they move down a row for ours.
const OK: u32 = 1001;
const CANCEL: u32 = 1002;
/// Its "Display Mode" label, "* Only supported in a window" note, Controller Configuration and
/// Audio buttons: hidden when it is opened from the pause bar (which has Audio and Controls).
const DISPLAY_MODE_LABEL: u32 = 1155;
const WINDOW_NOTE: u32 = 1110;
const CONTROLLER_BUTTON: u32 = 1099;
const AUDIO_BUTTON: u32 = 1100;
/// Audio Controls and its OK/Cancel buttons.
const AUDIO: u32 = 152;
const AUDIO_OK: u32 = 1104;
const AUDIO_CANCEL: u32 = 1105;
/// Controller dialog: each player's Transform binding (`transform.rs`), boxes as the game's.
pub const TRANSFORM_BOXES: [u32; 2] = [FIRST_OURS + 46, FIRST_OURS + 47];
/// The game's Camera Key boxes, label and the y of the row below them.
const CAMERA_BOXES: [u32; 2] = [1065, 1067];
const CAMERA_LABEL: u32 = 1063;
const TRANSFORM_Y: i32 = 224;
/// Track checkbox IDs fit within the dialog's reserved range for our controls.
const MENU_MUSIC_FIRST: u32 = FIRST_OURS + 48;
const MENU_MUSIC_LIMIT: usize = (FIRST_OURS + 0x100 - MENU_MUSIC_FIRST) as usize;
/// Its gamma slider (shown with Glide); the game reads it only when Glide starts.
const GAMMA: u32 = 1118;
/// The game's gamma: slider position * [GAMMA_SCALE] - [GAMMA_BASE] (doubles, as 0x43a540).
const GAMMA_SCALE: Us = Us(0x484678);
const GAMMA_BASE: Us = Us(0x484680);
/// Where the game keeps the Filtering box (byte, 1 at start) and the gamma slider's position
/// (dword, 0 at start). It never saves them: we do, as REG_DWORD `Filtering` / `Gamma`.
const FILTERING_ON: Us = Us(0x48c154);
const GAMMA_POS: Us = Us(0x511fc8);

/// At start, before the game runs: the saved Filtering and gamma back into the game's memory.
pub fn restore() {
    let dword = |name| advapi32::value("", name).and_then(|(_, d)| Some(u32::from_le_bytes(d.get(..4)?.try_into().ok()?)));
    if let Some(on) = dword("Filtering") {
        mem().wr8(FILTERING_ON.at(), (on != 0) as u8);
    }
    if let Some(pos) = dword("Gamma") {
        mem().wr32(GAMMA_POS.at(), pos);
    }
}

const RENDERER_LABEL: u32 = FIRST_OURS;
const RENDERER: u32 = FIRST_OURS + 1;
const WIDESCREEN: u32 = FIRST_OURS + 2;
const RESOLUTION: u32 = FIRST_OURS + 3;
const FULLSCREEN: u32 = FIRST_OURS + 4;
const FRAME_RATE_LABEL: u32 = FIRST_OURS + 5;
const FRAME_RATE: u32 = FIRST_OURS + 6;
const TEXTURES_LABEL: u32 = FIRST_OURS + 7;
const TEXTURES: u32 = FIRST_OURS + 8;
const MSAA_LABEL: u32 = FIRST_OURS + 9;
const MSAA: u32 = FIRST_OURS + 10;

/// The Join Network Game dialog: our host address goes below its Connection Status group,
/// its JOIN and CANCEL buttons move down.
const JOIN: u32 = 167;
const JOIN_STATUS: u32 = 1144;
const JOIN_BUTTON: u32 = 1139;
const JOIN_CANCEL: u32 = 1140;
const ADDRESS_GROUP: u32 = FIRST_OURS + 11;
const ADDRESS: u32 = FIRST_OURS + 12;

/// The pause bar (Abort, Resume, Audio, Controls in a row): our Display button opens
/// Preferences from it, the buttons get narrower to make room.
const PAUSE: u32 = 166;
const PAUSE_BUTTONS: [u32; 4] = [1138, 1137, 1139, 1140];
const DISPLAY: u32 = FIRST_OURS + 13;

/// The Choose Controller Profile dialog: our "Xbox Controller" button below its Gravis
/// Gamepad button (`dinput::xbox_profile`).
const PROFILE: u32 = 165;
const GRAVIS: u32 = 1132;
const XBOX: u32 = FIRST_OURS + 14;
/// Below it: "DualSense (PS1)", the PlayStation version's layout (`dinput::ps1_profile`).
const PS1_PROFILE: u32 = FIRST_OURS + 35;
/// Its Keyboard button (hidden while the Controller dialog binds the gamepad).
const KEYBOARD_PROFILE: u32 = 1130;
/// Its Sidewinder and Gravis buttons (hidden while the Controller dialog binds keys).
const PAD_PROFILES: [u32; 2] = [1131, GRAVIS];

/// Our "Gamepad" buttons (Preferences, beside Controller Configuration; the pause bar, beside
/// Controls): the Controller dialog on the gamepad's own bindings (`gamepad.rs`).
const GAMEPAD: u32 = FIRST_OURS + 15;
/// Below the gamma slider in the 3DFX Options group, a row each (`light.rs`).
const COLORING: u32 = FIRST_OURS + 16;
const PS_COLORS: u32 = FIRST_OURS + 17;
const PS_SHADING: u32 = FIRST_OURS + 18;
const LIGHT_ROW: i32 = 12;
const LIGHT_ROWS: i32 = 3 * LIGHT_ROW;
/// The Advanced Graphics dialog (ours, no game procedure: `template`) for the new effects
/// (PLAN.md 2a), opened by the button below the lighting boxes in the 3DFX Options group.
pub const ADVANCED: u32 = FIRST_OURS;
const ADVANCED_BUTTON: u32 = FIRST_OURS + 19;
/// how much taller the 3DFX Options group gets for the button
const ADVANCED_ROWS: i32 = 16;
const AMBIENT_OCCLUSION: u32 = FIRST_OURS + 20;
const DYNAMIC_LIGHTS: u32 = FIRST_OURS + 21;
const SHADOWS: u32 = FIRST_OURS + 22;
const LIT_SMOKE: u32 = FIRST_OURS + 23;
const HEAT: u32 = FIRST_OURS + 24;
const BLOOM: u32 = FIRST_OURS + 25;
const PERSPECTIVE: u32 = FIRST_OURS + 26;
const TONEMAP_LABEL: u32 = FIRST_OURS + 27;
const TONEMAP: u32 = FIRST_OURS + 28;
/// the sun's shadow: Off / Screen-Space / Shadow Map (`SHADOWS`), the map's quality
const SHADOWS_LABEL: u32 = FIRST_OURS + 29;
const SHADOW_QUALITY_LABEL: u32 = FIRST_OURS + 30;
const SHADOW_QUALITY: u32 = FIRST_OURS + 31;
/// Right of the Frame Rate combo (`fps::vsync`).
const VSYNC: u32 = FIRST_OURS + 32;
/// Right of Fullscreen: the frame rate display (`stats.rs`).
const SHOW_FPS: u32 = FIRST_OURS + 33;
/// Advanced Graphics: the 3D picture's depth test (`zbuffer.rs`).
const DEPTH_BUFFER: u32 = FIRST_OURS + 34;
/// Advanced Graphics: models' animations blended between their frames (`anim.rs`).
const SMOOTH_ANIMATIONS: u32 = FIRST_OURS + 45;
/// The Gamepad dialog: each player's vibration (`rumble.rs`), below that player's column.
const VIBRATION: [u32; 2] = [FIRST_OURS + 36, FIRST_OURS + 37];
/// Below them: Advanced Rumble (ours: explosions, firing).
const ADVANCED_RUMBLE: [u32; 2] = [FIRST_OURS + 38, FIRST_OURS + 39];
/// The Controller dialog's OK and Cancel (moved down with the dialog for the second row).
const CONTROLLER_OK_CANCEL: [u32; 2] = [1027, 1028];
/// The Gamepad dialog's top rows: which pad each player uses, the button pictures' style, the
/// switch to the second set of bindings.
const PLAYER_DEVICES: [u32; 2] = [FIRST_OURS + 40, FIRST_OURS + 41];
const GLYPH_STYLE: u32 = FIRST_OURS + 42;
pub const GAMEPAD_SECONDARY: u32 = FIRST_OURS + 44;
/// Preferences: skip the logo and intro videos at the start (`dshow::skip_intro`).
const SKIP_INTRO: u32 = FIRST_OURS + 43;
/// Shared launcher preference; takes effect when the game restarts.
pub(super) const MODERN_UI: u32 = FIRST_OURS + 48; // Audio track IDs are used in a different dialog.
/// The Controller dialog's "Player1" / "Player2 " titles.
const PLAYER_TITLES: [u32; 2] = [1025, 1154];

/// The Load / Save Game dialog: its combo box holds the slots, its text the save's name.
const LOAD_SAVE: u32 = 163;
/// the name of an unused slot (the game refuses it as a save's name): US, German, French version
const EMPTY_SLOT: [&str; 3] = ["-EMPTY-", "-LEER-", "-VIDE-"];
/// the title's word when saving ("Save Game", "SAUVEGARDER PARTIE", German "Speichern")
const SAVE_WORDS: [&str; 3] = ["save", "speicher", "sauve"];

/// A gamepad clicks control k (before the click): saving to an unused slot, which needs a
/// name the pad cannot type, gets "Save <slot>".
pub fn pad_click(d: &mut Dialog, k: usize) {
    let ok = matches!(d.controls[k].kind, Kind::Push { .. }) && d.controls[k].text.trim().eq_ignore_ascii_case("ok");
    // the game writes "Save Game" or "Load Game" into a static text at the top
    let saving = d.controls.iter().any(|c| {
        let t = c.text.to_ascii_lowercase();
        matches!(c.kind, Kind::Static) && SAVE_WORDS.iter().any(|w| t.contains(w))
    });
    if d.template != LOAD_SAVE || !ok || !saving {
        return;
    }
    for c in &mut d.controls {
        if let Kind::Combo { edit: true, sel, whole, .. } = &mut c.kind {
            let name = c.text.trim();
            if name.is_empty() || EMPTY_SLOT.contains(&name) {
                c.text = format!("Save {}", *sel + 1);
                *whole = false;
            }
        }
    }
}

/// What one of our controls asks the modal loop to do once the dialogs are unlocked.
#[derive(Clone, Debug)]
pub enum After {
    /// open a dialog on top (template, procedure)
    Open(u32, u32),
    /// call a game function (address, arguments)
    Call(u32, Vec<u32>),
    /// open the Controller dialog on the gamepad's bindings
    Gamepad,
    /// open one of our own dialogs (`template`)
    Ours(u32),
}

const VISIBLE: u32 = 0x1000_0000;
const TABSTOP: u32 = 0x0001_0000;

/// The renderers a player can choose (the registry's `Group` value of the game's key).
const RENDERERS: &[&str] = &["Software", "3Dfx"];

/// One of our own dialogs, built here instead of from the EXE's resources.
pub fn template(id: u32) -> Template {
    debug_assert_eq!(id, ADVANCED);
    let w = 190;
    let mut items = Vec::new();
    let mut add = |class, id, text: &str, style, rect| items.push(Item { class, id, text: text.into(), style: VISIBLE | style, ex_style: 0, rect });
    // the new effects, a box each (PLAN.md 2a)
    add(Class::Button, AMBIENT_OCCLUSION, "Ambient Occlusion", TABSTOP | 3, [7, 10, w - 14, 9]);
    add(Class::Button, DYNAMIC_LIGHTS, "Dynamic Lights", TABSTOP | 3, [7, 22, w - 14, 9]);
    add(Class::Button, LIT_SMOKE, "Lit Smoke (with Dynamic Lights)", TABSTOP | 3, [7, 34, w - 14, 9]);
    add(Class::Button, HEAT, "Heat Distortion", TABSTOP | 3, [7, 46, w - 14, 9]);
    add(Class::Button, BLOOM, "Bloom", TABSTOP | 3, [7, 58, w - 14, 9]);
    add(Class::Button, PERSPECTIVE, "Perspective-Correct Textures", TABSTOP | 3, [7, 70, w - 14, 9]);
    add(Class::Button, DEPTH_BUFFER, "Depth Buffer", TABSTOP | 3, [7, 82, w - 14, 9]);
    add(Class::Button, SMOOTH_ANIMATIONS, "Smooth Animations", TABSTOP | 3, [7, 94, w - 14, 9]);
    // the shadows (`shadows`) and the tone mapping curve (`tonemap`; a list's height is part
    // of its combo's)
    add(Class::Static, SHADOWS_LABEL, "Shadows", 0, [7, 112, 66, 8]);
    add(Class::ComboBox, SHADOWS, "", TABSTOP | 3, [76, 110, w - 83, 60]);
    // the map's quality only while the map is offered; the rows below move up without it
    let up = if crate::platform::shadows::MAP_OFFERED {
        add(Class::Static, SHADOW_QUALITY_LABEL, "Shadow Quality", 0, [7, 126, 66, 8]);
        add(Class::ComboBox, SHADOW_QUALITY, "", TABSTOP | 3, [76, 124, w - 83, 70]);
        0
    } else {
        14
    };
    add(Class::Static, TONEMAP_LABEL, "Tonemapping", 0, [7, 140 - up, 66, 8]);
    add(Class::ComboBox, TONEMAP, "", TABSTOP | 3, [76, 138 - up, w - 83, 70]);
    // OK (1, the default) and Cancel (2), bottom right
    add(Class::Button, 1, "OK", TABSTOP | 1, [w - 116, 158 - up, 50, 14]);
    add(Class::Button, 2, "Cancel", TABSTOP, [w - 57, 158 - up, 50, 14]);
    Template { style: 0x00c0_0000, title: "Advanced Graphics".into(), rect: [0, 0, w, 178 - up], font: None, items }
}

fn renderer() -> String {
    advapi32::value("", "Group")
        .map(|(_, d)| d.iter().take_while(|&&b| b != 0).map(|&b| b as char).collect())
        .unwrap_or_else(|| "3Dfx".into())
}

pub fn adjust(template: u32, t: &mut Template) {
    let pad = crate::platform::gamepad::editing();
    if template == AUDIO {
        let choices = crate::platform::menumusic::choices();
        let count = choices.len().min(MENU_MUSIC_LIMIT);
        let rows = ((count + 1) / 2).max(1) as i32;
        let height = 20 + rows * 12;
        let y = t.items.iter().find(|i| i.id == AUDIO_OK).map_or(137, |i| i.rect[1]);
        for i in t.items.iter_mut().filter(|i| i.id == AUDIO_OK || i.id == AUDIO_CANCEL) {
            i.rect[1] += height;
        }
        t.rect[3] += height;
        t.items.push(Item { class: Class::Button, id: u32::MAX, text: "Menu music (random)".into(), style: VISIBLE | 7, ex_style: 0, rect: [7, y, t.rect[2] - 14, height - 4] });
        for (index, (name, _)) in choices.iter().take(count).enumerate() {
            let x = 14 + (index % 2) as i32 * ((t.rect[2] - 28) / 2);
            let row = (index / 2) as i32;
            t.items.push(Item { class: Class::Button, id: MENU_MUSIC_FIRST + index as u32, text: name.clone(), style: VISIBLE | TABSTOP | 3, ex_style: 0, rect: [x, y + 12 + row * 12, (t.rect[2] - 28) / 2, 9] });
        }
        if count == 0 {
            t.items.push(Item { class: Class::Static, id: u32::MAX, text: "No tracks found".into(), style: VISIBLE, ex_style: 0, rect: [14, y + 12, t.rect[2] - 28, 9] });
        }
    }
    if template == crate::platform::gamepad::CONTROLLER {
        // Transform below Camera Key (y 210...223), as its row: between OK and Cancel, which
        // stay where they are
        let like = |t: &Template, id: u32| t.items.iter().find(|i| i.id == id).cloned();
        if let Some(mut label) = like(t, CAMERA_LABEL) {
            label.id = u32::MAX;
            label.text = "Transform".into();
            label.rect[1] += TRANSFORM_Y - 210;
            t.items.push(label);
        }
        for (camera, id) in CAMERA_BOXES.into_iter().zip(TRANSFORM_BOXES) {
            if let Some(mut b) = like(t, camera) {
                b.id = id;
                b.rect[1] = TRANSFORM_Y;
                t.items.push(b);
            }
        }
        // its bottom 237 met the dialog's (238): a little room below
        t.rect[3] += 3;
    }
    if template == crate::platform::gamepad::CONTROLLER && pad {
        // below the Transform row (y 224...237), auto check boxes, a row each; the dialog two
        // rows taller (and the 3 for the Transform row), OK and Cancel down with its bottom
        // (all moved down below by the rows on top)
        for ((v, a), x) in VIBRATION.into_iter().zip(ADVANCED_RUMBLE).zip([51, 235]) {
            t.items.push(Item { class: Class::Button, id: v, text: "Vibration".into(), style: VISIBLE | TABSTOP | 3, ex_style: 0, rect: [x, 239, 110, 10] });
            t.items.push(Item { class: Class::Button, id: a, text: "Advanced Rumble".into(), style: VISIBLE | TABSTOP | 3, ex_style: 0, rect: [x, 251, 110, 10] });
        }
        for i in t.items.iter_mut().filter(|i| CONTROLLER_OK_CANCEL.contains(&i.id)) {
            i.rect[1] += 26;
        }
        t.rect[3] += 26;
        // on top: each player's pad, the button pictures, the second set of bindings
        let y = 43;
        for i in &mut t.items {
            if !PLAYER_TITLES.contains(&i.id) {
                i.rect[1] += y;
            }
            if crate::platform::gamepad::secondary_editing() && [1135, 1136].contains(&i.id) {
                i.style &= !VISIBLE;
            }
        }
        t.rect[3] += y;
        let text = if crate::platform::gamepad::secondary_editing() { "Primary bindings..." } else { "Secondary bindings..." };
        t.items.push(Item { class: Class::Button, id: GAMEPAD_SECONDARY, text: text.into(), style: VISIBLE | TABSTOP, ex_style: 0, rect: [t.rect[2] / 2 - 60, 30, 120, 14] });
        t.items.push(Item { class: Class::Static, id: u32::MAX, text: "Save changes with OK before switching".into(), style: VISIBLE | 1, ex_style: 0, rect: [t.rect[2] / 2 - 80, 45, 160, 8] });
        let width = t.rect[2] * 28 / 100;
        for (index, id) in PLAYER_DEVICES.into_iter().enumerate() {
            let x = if index == 0 { t.rect[2] * 135 / 1000 } else { t.rect[2] * 600 / 1000 };
            t.items.push(Item { class: Class::ComboBox, id, text: String::new(), style: VISIBLE | TABSTOP | 3, ex_style: 0, rect: [x, 14, width, 80] });
        }
        let width = t.rect[2] * 16 / 100;
        t.items.push(Item { class: Class::ComboBox, id: GLYPH_STYLE, text: String::new(), style: VISIBLE | TABSTOP | 3, ex_style: 0, rect: [(t.rect[2] - width) / 2, 14, width, 65] });
    }
    if template == PROFILE {
        // the keyboard's profile for the keyboard's bindings, the pads' for the pad's
        let hidden = if pad { [KEYBOARD_PROFILE].as_slice() } else { PAD_PROFILES.as_slice() };
        for i in t.items.iter_mut().filter(|i| hidden.contains(&i.id)) {
            i.style &= !VISIBLE;
        }
    }
    if template == PROFILE && pad {
        // as far below Gravis as Gravis is below Sidewinder (30 units), same size and style
        let Some((style, r)) = t.items.iter().find(|i| i.id == GRAVIS).map(|i| (i.style, i.rect)) else { return };
        let item = Item { class: Class::Button, id: XBOX, text: "Xbox Controller".into(), style, ex_style: 0, rect: [r[0], r[1] + 30, r[2], r[3]] };
        t.items.push(item);
        let item = Item { class: Class::Button, id: PS1_PROFILE, text: "DualSense (PS1)".into(), style, ex_style: 0, rect: [r[0], r[1] + 60, r[2], r[3]] };
        t.items.push(item);
    }
    if template == JOIN {
        let Some(g) = t.items.iter().find(|i| i.id == JOIN_STATUS).map(|i| i.rect) else { return };
        let y = g[1] + g[3] + 4;
        t.items.push(Item { class: Class::Button, id: ADDRESS_GROUP, text: "Host Address (empty: local network)".into(), style: VISIBLE | 7, ex_style: 0, rect: [g[0], y, g[2], g[3]] });
        // like the game's edit boxes: a border, scrolling sideways
        t.items.push(Item { class: Class::Edit, id: ADDRESS, text: String::new(), style: VISIBLE | TABSTOP | 0x0080_0080, ex_style: 0, rect: [g[0] + 7, y + 12, g[2] - 14, 14] });
        let down = g[3] + 4;
        for i in t.items.iter_mut().filter(|i| i.id == JOIN_BUTTON || i.id == JOIN_CANCEL) {
            i.rect[1] += down;
        }
        t.rect[3] += down;
    }
    if template == PAUSE {
        // Resume, Abort, Audio, Controls, Gamepad, Display: 56 units wide, 2 apart, about as
        // wide as before
        let Some(r) = t.items.iter().find(|i| i.id == PAUSE_BUTTONS[0]).map(|i| i.rect) else { return };
        let x = |k: i32| r[0] + k * 58;
        for (k, id) in PAUSE_BUTTONS.iter().enumerate() {
            if let Some(i) = t.items.iter_mut().find(|i| i.id == *id) {
                i.rect = [x(k as i32), r[1], 56, r[3]];
            }
        }
        // default push buttons like the game's four (they are drawn so)
        for (k, id, text) in [(4, GAMEPAD, "Gamepad"), (5, DISPLAY, "Display")] {
            t.items.push(Item { class: Class::Button, id, text: text.into(), style: VISIBLE | TABSTOP | 1, ex_style: 0, rect: [x(k), r[1], 56, r[3]] });
        }
    }
    if template == PREFERENCES {
        // from the pause bar: only what can change while a mission runs
        let paused = super::is_open(PAUSE);
        if paused {
            for i in t.items.iter_mut().filter(|i| [DISPLAY_MODE, DISPLAY_MODE_LABEL, WINDOW_NOTE, GAME_FULLSCREEN, CONTROLLER_BUTTON, AUDIO_BUTTON].contains(&i.id)) {
                i.style &= !VISIBLE;
            }
        }
        if !paused {
            // Keyboard (Controller Configuration) and Gamepad share its row
            if let Some(i) = t.items.iter_mut().find(|i| i.id == CONTROLLER_BUTTON) {
                let r = i.rect;
                let w = (r[2] - 3) / 2;
                i.rect = [r[0], r[1], w, r[3]];
                let item = Item { class: Class::Button, id: GAMEPAD, text: "Gamepad".into(), style: i.style, ex_style: 0, rect: [r[0] + r[2] - w, r[1], w, r[3]] };
                t.items.push(item);
            }
        }
        // the 3DFX Options group taller for our lighting boxes and the Advanced Graphics
        // button, OK and Cancel down
        if t.items.iter().any(|i| i.id == GAMMA) {
            for i in t.items.iter_mut() {
                if i.id == OPTIONS_GROUP {
                    i.rect[3] += LIGHT_ROWS + ADVANCED_ROWS;
                } else if i.id == OK || i.id == CANCEL {
                    i.rect[1] += LIGHT_ROWS + ADVANCED_ROWS;
                }
            }
            t.rect[3] += LIGHT_ROWS + ADVANCED_ROWS;
        }
        let place = |id: u32| t.items.iter().find(|i| i.id == id).map(|i| i.rect);
        let (Some(label), Some(combo)) = (place(PROCESSOR_LABEL), place(PROCESSOR_COMBO)) else { return };
        let filtering = place(FILTERING);
        let display_mode = place(DISPLAY_MODE);
        let game_fullscreen = place(GAME_FULLSCREEN);
        let group = place(OPTIONS_GROUP);
        let gamma = place(GAMMA);
        // wider than the game's label: up to the 3DFX Options group (x 132)
        if !paused {
            t.items.push(Item { class: Class::Static, id: RENDERER_LABEL, text: "Renderer (needs restart)".into(), style: VISIBLE, ex_style: 0, rect: [label[0], label[1], 122, label[3]] });
            t.items.push(Item { class: Class::ComboBox, id: RENDERER, text: String::new(), style: VISIBLE | TABSTOP | 3, ex_style: 0, rect: combo });
        }
        if let Some(r) = display_mode {
            t.items.push(Item { class: Class::ComboBox, id: RESOLUTION, text: String::new(), style: VISIBLE | TABSTOP | 3, ex_style: 0, rect: r });
        }
        if let Some(r) = game_fullscreen {
            // centred on the Display Mode list's row (one unit lower than the game's box: its
            // square sits centred in it), left-aligned with Filtering below it
            let x = filtering.map_or(r[0], |f| f[0]);
            let y = display_mode.map_or(r[1], |m| m[1]);
            t.items.push(Item { class: Class::Button, id: FULLSCREEN, text: "Fullscreen".into(), style: VISIBLE | TABSTOP | 3, ex_style: 0, rect: [x, y, 56, r[3] - 1] });
            // on the same row, where Widescreen is below Filtering
            let x = filtering.map_or(x + 58, |f| f[0] + 58);
            t.items.push(Item { class: Class::Button, id: SHOW_FPS, text: "Show FPS".into(), style: VISIBLE | TABSTOP | 3, ex_style: 0, rect: [x, y, 70, r[3] - 1] });
        }
        if let Some(f) = filtering {
            // an auto check box (BS_AUTOCHECKBOX) right of Filtering
            let rect = [f[0] + 58, f[1], 70, f[3]];
            t.items.push(Item { class: Class::Button, id: WIDESCREEN, text: "Widescreen".into(), style: VISIBLE | TABSTOP | 3, ex_style: 0, rect });
        }
        if let Some(g) = gamma {
            // below the gamma slider and its Min/Max, in the group's new rows
            for (k, (id, text)) in [(COLORING, "Texture Coloring"), (PS_COLORS, "PlayStation Colors"), (PS_SHADING, "PlayStation Shading")].into_iter().enumerate() {
                let rect = [g[0], g[1] + g[3] + LIGHT_ROW - 1 + LIGHT_ROW * k as i32, 128, 9];
                t.items.push(Item { class: Class::Button, id, text: text.into(), style: VISIBLE | TABSTOP | 3, ex_style: 0, rect });
            }
            // below them, as wide as the group
            if let Some(o) = group {
                let rect = [g[0], g[1] + g[3] + LIGHT_ROW - 1 + LIGHT_ROWS, o[0] + o[2] - 7 - g[0], 13];
                t.items.push(Item { class: Class::Button, id: ADVANCED_BUTTON, text: "Advanced Graphics...".into(), style: VISIBLE | TABSTOP, ex_style: 0, rect });
            }
        }
        if let Some(g) = group {
            // between the group and the OK button's row, the combos up to the group's right
            // edge, each row moving OK and Cancel down; from the pause bar in the left column,
            // emptied there, from the Processor Select label on, each label above its combo
            let rows = [(FRAME_RATE_LABEL, FRAME_RATE, "Frame Rate"), (TEXTURES_LABEL, TEXTURES, "Textures"), (MSAA_LABEL, MSAA, "Anti-alias")];
            for (k, (label_id, id, text)) in rows.into_iter().enumerate() {
                let k = k as i32;
                let (mut l, mut c) = if paused {
                    let w = display_mode.map_or(115, |m| m[2]);
                    let y = label[1] + 24 * k;
                    ([combo[0], y, w, 8], [combo[0], y + 10, w, 100])
                } else {
                    if k > 0 {
                        for i in t.items.iter_mut().filter(|i| i.id == OK || i.id == CANCEL) {
                            i.rect[1] += 15;
                        }
                        t.rect[3] += 15;
                    }
                    let y = g[1] + g[3] + 5 + 15 * k;
                    ([g[0], y + 2, 52, 8], [g[0] + 54, y, g[2] - 54, 100])
                };
                if id == FRAME_RATE {
                    // V-Sync: on the label's line in the pause bar's column, else right of the combo
                    let rect = if paused {
                        l[2] -= 44;
                        [l[0] + l[2] + 4, l[1] - 1, 40, 9]
                    } else {
                        c[2] -= 46;
                        [c[0] + c[2] + 4, c[1] + 2, 42, 9]
                    };
                    t.items.push(Item { class: Class::Button, id: VSYNC, text: "V-Sync".into(), style: VISIBLE | TABSTOP | 3, ex_style: 0, rect });
                }
                t.items.push(Item { class: Class::Static, id: label_id, text: text.into(), style: VISIBLE, ex_style: 0, rect: l });
                t.items.push(Item { class: Class::ComboBox, id, text: String::new(), style: VISIBLE | TABSTOP | 3, ex_style: 0, rect: c });
            }
        }
        if let Some(y) = t.items.iter().find(|i| i.id == OK).map(|i| i.rect[1]) {
            for item in t.items.iter_mut().filter(|i| i.id == OK || i.id == CANCEL) {
                item.rect[1] += 30;
            }
            t.rect[3] += 30;
            t.items.push(Item { class: Class::Button, id: SKIP_INTRO, text: "Skip Intro Videos".into(), style: VISIBLE | TABSTOP | 3, ex_style: 0, rect: [7, y + 2, 120, 9] });
            t.items.push(Item { class: Class::Button, id: MODERN_UI, text: "Modern UI (restart required)".into(), style: VISIBLE | TABSTOP | 3, ex_style: 0, rect: [7, y + 17, t.rect[2] - 14, 9] });
        }
    }
}

pub fn init(d: &mut Dialog) {
    if d.template == crate::platform::gamepad::CONTROLLER {
        crate::platform::transform::dialog_open();
    }
    if d.template == AUDIO {
        for (i, (_, on)) in crate::platform::menumusic::choices().into_iter().take(MENU_MUSIC_LIMIT).enumerate() {
            if let Some(c) = d.control(MENU_MUSIC_FIRST + i as u32) {
                c.check = on as u32;
            }
        }
    }
    // the Controller dialog binds the keyboard now, Gamepad the pad
    if d.template == PAUSE {
        if let Some(c) = d.control(PAUSE_BUTTONS[3]) {
            c.text = "Keyboard".into();
        }
    }
    // the game names the columns at WM_INITDIALOG
    if d.template == crate::platform::gamepad::CONTROLLER && crate::platform::gamepad::editing() {
        let titles = if crate::platform::gamepad::secondary_editing() {
            ["Pad 1 Alt", "Pad 2 Alt"]
        } else {
            ["Gamepad 1", "Gamepad 2"]
        };
        for (id, text) in PLAYER_TITLES.into_iter().zip(titles) {
            if let Some(c) = d.control(id) {
                c.text = text.into();
            }
        }
        for (p, id) in VIBRATION.into_iter().enumerate() {
            if let Some(c) = d.control(id) {
                c.check = crate::platform::rumble::enabled(p) as u32;
            }
        }
        for (p, id) in ADVANCED_RUMBLE.into_iter().enumerate() {
            if let Some(c) = d.control(id) {
                c.check = crate::platform::rumble::advanced(p) as u32;
            }
        }
        if let Some(c) = d.control(GLYPH_STYLE) {
            if let Kind::Combo { items, sel, .. } = &mut c.kind {
                *items = vec![("Glyphs: Auto".into(), 0), ("Glyphs: Xbox".into(), 1), ("Glyphs: PS".into(), 2)];
                *sel = super::controller_glyphs::style() as i32;
            }
        }
        let (choices, selected) = crate::platform::dinput::controller_choices();
        for (player, id) in PLAYER_DEVICES.into_iter().enumerate() {
            if let Some(c) = d.control(id) {
                if let Kind::Combo { items, sel, .. } = &mut c.kind {
                    items.push(("Automatic".into(), 0));
                    items.push(("Disabled".into(), u32::MAX));
                    items.extend(choices.iter().cloned());
                    if let Some(device) = selected[player] {
                        let value = u32::try_from(device).ok().and_then(|id| id.checked_add(1));
                        if let Some(value) = value {
                            if !items.iter().any(|item| item.1 == value) {
                                items.push(("Disconnected".into(), value));
                            }
                            *sel = items.iter().position(|item| item.1 == value).unwrap_or(0) as i32;
                        }
                    } else {
                        *sel = 0;
                    }
                    c.text = items[*sel as usize].0.clone();
                }
            }
        }
    }
    if d.template == ADVANCED {
        if let Some(c) = d.control(AMBIENT_OCCLUSION) {
            c.check = crate::platform::ao::enabled() as u32;
        }
        if let Some(c) = d.control(DYNAMIC_LIGHTS) {
            c.check = crate::platform::lights::enabled() as u32;
        }
        if let Some(c) = d.control(SHADOWS) {
            if let Kind::Combo { items, sel, .. } = &mut c.kind {
                *items = crate::platform::shadows::MODES.iter().map(|&(k, name)| (name.into(), k as u32)).collect();
                *sel = crate::platform::shadows::mode() as i32;
            }
        }
        if let Some(c) = d.control(SHADOW_QUALITY) {
            if let Kind::Combo { items, sel, .. } = &mut c.kind {
                *items = crate::platform::shadows::QUALITIES.iter().map(|&(k, name)| (name.into(), k as u32)).collect();
                *sel = crate::platform::shadows::quality() as i32;
            }
        }
        if let Some(c) = d.control(LIT_SMOKE) {
            c.check = crate::platform::lights::smoke_chosen() as u32;
        }
        if let Some(c) = d.control(HEAT) {
            c.check = crate::platform::heat::enabled() as u32;
        }
        if let Some(c) = d.control(BLOOM) {
            c.check = crate::platform::bloom::enabled() as u32;
        }
        if let Some(c) = d.control(DEPTH_BUFFER) {
            c.check = crate::platform::zbuffer::enabled() as u32;
        }
        if let Some(c) = d.control(SMOOTH_ANIMATIONS) {
            c.check = crate::platform::anim::enabled() as u32;
        }
        if let Some(c) = d.control(PERSPECTIVE) {
            c.check = crate::platform::glide::perspective() as u32;
        }
        if let Some(c) = d.control(TONEMAP) {
            if let Kind::Combo { items, sel, .. } = &mut c.kind {
                *items = crate::platform::tonemap::CHOICES.iter().map(|&(k, name)| (name.into(), k as u32)).collect();
                *sel = crate::platform::tonemap::curve() as i32;
            }
        }
    }
    if d.template == JOIN {
        if let Some(c) = d.control(ADDRESS) {
            c.text = saved_address();
        }
    }
    if d.template == PREFERENCES {
        // the game names it at WM_INITDIALOG; it shares its row with Gamepad now
        if d.control(GAMEPAD).is_some() {
            if let Some(c) = d.control(CONTROLLER_BUTTON) {
                c.text = "Keyboard".into();
            }
        }
        for id in [PROCESSOR_LABEL, PROCESSOR_COMBO] {
            if let Some(c) = d.control(id) {
                c.visible = false;
            }
        }
        let current = renderer();
        if let Some(c) = d.control(RENDERER) {
            if let Kind::Combo { items, sel, .. } = &mut c.kind {
                *items = RENDERERS.iter().map(|r| (r.to_string(), 0)).collect();
                *sel = RENDERERS.iter().position(|r| r.eq_ignore_ascii_case(&current)).map_or(0, |k| k as i32);
            }
        }
        // only the Glide renderer draws wide; the box sits in its options group
        let glide = d.control(FILTERING).is_some_and(|c| c.visible);
        if let Some(c) = d.control(WIDESCREEN) {
            c.check = crate::platform::wide::enabled() as u32;
            c.visible = glide;
        }
        for (id, on) in [(COLORING, crate::platform::light::coloring()), (PS_COLORS, crate::platform::light::ps_colors()), (PS_SHADING, crate::platform::light::ps_shading())] {
            if let Some(c) = d.control(id) {
                c.check = on as u32;
                c.visible = glide;
            }
        }
        if let Some(c) = d.control(ADVANCED_BUTTON) {
            c.visible = glide;
        }
        // with Glide the game's resolution does not matter (we draw at ours): its list makes way
        if let Some(c) = d.control(DISPLAY_MODE) {
            c.visible &= !glide;
        }
        let full = crate::platform::window::is_fullscreen();
        if let Some(c) = d.control(FULLSCREEN) {
            c.check = full as u32;
            c.visible = glide;
        }
        if let Some(c) = d.control(VSYNC) {
            c.check = crate::platform::fps::vsync() as u32;
        }
        if let Some(c) = d.control(SHOW_FPS) {
            c.check = crate::platform::stats::enabled() as u32;
        }
        if let Some(c) = d.control(SKIP_INTRO) {
            c.check = crate::platform::dshow::skip_intro() as u32;
        }
        if let Some(c) = d.control(MODERN_UI) {
            c.check = crate::platform::alternative_menu::saved_preference() as u32;
        }
        let fps = crate::platform::fps::chosen();
        if let Some(c) = d.control(FRAME_RATE) {
            if let Kind::Combo { items, sel, .. } = &mut c.kind {
                *items = crate::platform::fps::CHOICES
                    .iter()
                    .map(|&f| {
                        let name = match f {
                            0 => "Original (37.5)".into(),
                            crate::platform::fps::UNLIMITED => "Unlimited".into(),
                            _ => format!("{f} fps"),
                        };
                        (name, f)
                    })
                    .collect();
                *sel = items.iter().position(|i| i.1 == fps).unwrap_or(0) as i32;
            }
        }
        // texture filtering: only Glide filters
        let filter = crate::platform::glide::filtering();
        for id in [TEXTURES_LABEL, TEXTURES] {
            if let Some(c) = d.control(id) {
                c.visible = glide;
            }
        }
        if let Some(c) = d.control(TEXTURES) {
            if let Kind::Combo { items, sel, .. } = &mut c.kind {
                *items = crate::platform::glide::FILTER_CHOICES
                    .iter()
                    .map(|&f| {
                        let name = match f {
                            0 => "Original".into(),
                            1 => "Trilinear".into(),
                            _ => format!("Anisotropic {f}x"),
                        };
                        (name, f)
                    })
                    .collect();
                *sel = items.iter().position(|i| i.1 == filter).unwrap_or(0) as i32;
            }
        }
        // anti-aliasing: Glide only, too
        let samples = crate::platform::glide::msaa();
        for id in [MSAA_LABEL, MSAA] {
            if let Some(c) = d.control(id) {
                c.visible = glide;
            }
        }
        if let Some(c) = d.control(MSAA) {
            if let Kind::Combo { items, sel, .. } = &mut c.kind {
                *items = crate::platform::glide::MSAA_CHOICES
                    .iter()
                    .map(|&n| (if n == 0 { "Off".into() } else { format!("MSAA {n}x") }, n))
                    .collect();
                *sel = items.iter().position(|i| i.1 == samples).unwrap_or(0) as i32;
            }
        }
        let (desktop, modes) = crate::platform::window::display_modes();
        let current = crate::platform::display::chosen().map_or(0, |(w, h)| w << 16 | h);
        if let Some(c) = d.control(RESOLUTION) {
            c.visible = glide;
            if let Kind::Combo { items, sel, .. } = &mut c.kind {
                items.push((format!("Desktop ({}x{})", desktop.0, desktop.1), 0));
                items.extend(modes.iter().map(|&(w, h)| (format!("{w}x{h}"), w << 16 | h)));
                if current != 0 && !items.iter().any(|i| i.1 == current) {
                    items.push((format!("{}x{}", current >> 16, current & 0xffff), current));
                }
                *sel = items.iter().position(|i| i.1 == current).unwrap_or(0) as i32;
            }
        }
    }
}

/// A click on one of our controls; returns what the modal loop is to do then.
pub fn command(d: &mut Dialog, id: u32) -> Option<After> {
    use crate::platform::dinput;
    match id {
        DISPLAY => Some(After::Open(PREFERENCES, PREFERENCES_PROC.at())),
        ADVANCED_BUTTON => Some(After::Ours(ADVANCED)),
        GAMEPAD => {
            crate::platform::gamepad::select_secondary(false);
            Some(After::Gamepad)
        }
        GAMEPAD_SECONDARY if d.template == crate::platform::gamepad::CONTROLLER && crate::platform::gamepad::editing() => {
            d.result = Some(GAMEPAD_SECONDARY);
            None
        }
        // a Transform box: the one the game's key hook and pad capture write into, as the
        // game's boxes do on a click (0x4030f7: the old one shown plain, this one inverted)
        id if TRANSFORM_BOXES.contains(&id) && d.template == crate::platform::gamepad::CONTROLLER => {
            let field = crate::platform::user32::CONTROLLER_FIELD.at();
            if let Some(c) = d.control(mem().rd32(field)) {
                c.inverted = false;
            }
            if let Some(c) = d.control(id) {
                c.inverted = true;
            }
            mem().wr32(field, id);
            None
        }
        XBOX => {
            // as the game's profile buttons: show its bindings, remember the choice
            mem().wr32(dinput::PROFILE_CHOICE.at(), dinput::XBOX_CHOICE);
            Some(After::Call(dinput::PROFILE_SHOW.at(), vec![d.hwnd, dinput::xbox_profile(), 14]))
        }
        // switched on: the small motor for a moment, as the PS1's options menu does
        id if VIBRATION.contains(&id) => {
            let p = (id == VIBRATION[1]) as usize;
            if d.control(id).is_some_and(|c| c.check != 0) {
                crate::platform::rumble::feedback(p);
            }
            None
        }
        PS1_PROFILE => {
            mem().wr32(dinput::PROFILE_CHOICE.at(), dinput::PS1_CHOICE);
            Some(After::Call(dinput::PROFILE_SHOW.at(), vec![d.hwnd, dinput::ps1_profile(), 14]))
        }
        _ => None,
    }
}

fn saved_address() -> String {
    advapi32::value("", "JoinAddress").map(|(_, d)| d.iter().take_while(|&&b| b != 0).map(|&b| b as char).collect()).unwrap_or_default()
}

/// The host address typed into the Join dialog (`dplay.rs` looks for sessions there; empty:
/// on the local network), kept for the next time.
pub fn join_address() -> String {
    let Some(a) = super::text_in(JOIN, ADDRESS) else { return saved_address() };
    if a != saved_address() {
        let mut v = a.clone().into_bytes();
        v.push(0);
        advapi32::set_value("", "JoinAddress", 1, &v);
    }
    a
}

pub fn ok(d: &mut Dialog) {
    if d.template == crate::platform::gamepad::CONTROLLER {
        let text = |id| d.control(id).map(|c| c.text.clone());
        if let [Some(a), Some(b)] = TRANSFORM_BOXES.map(text) {
            crate::platform::transform::dialog_ok([a, b]);
        }
    }
    for (p, id) in VIBRATION.into_iter().enumerate() {
        if let Some(on) = d.control(id).map(|c| c.check != 0) {
            crate::platform::rumble::set_enabled(p, on);
        }
    }
    for (p, id) in ADVANCED_RUMBLE.into_iter().enumerate() {
        if let Some(on) = d.control(id).map(|c| c.check != 0) {
            crate::platform::rumble::set_advanced(p, on);
        }
    }
    if d.template == AUDIO {
        let choices = crate::platform::menumusic::choices();
        let enabled: Vec<_> = choices.iter().enumerate().map(|(i, (_, on))| {
            if i < MENU_MUSIC_LIMIT {
                d.control(MENU_MUSIC_FIRST + i as u32).map_or(*on, |c| c.check != 0)
            } else {
                *on
            }
        }).collect();
        crate::platform::menumusic::set_choices(&enabled);
    }
    if d.template == crate::platform::gamepad::CONTROLLER && crate::platform::gamepad::editing() {
        let mut devices = [None; 2];
        for (player, id) in PLAYER_DEVICES.into_iter().enumerate() {
            devices[player] = d.control(id).and_then(|c| match &c.kind {
                Kind::Combo { items, sel, .. } => items.get(*sel as usize).and_then(|item| item.1.checked_sub(1)).map(|id| id as usize),
                _ => None,
            });
        }
        crate::platform::dinput::set_player_devices(devices);
        if let Some(value) = d.control(GLYPH_STYLE).and_then(|c| match &c.kind {
            Kind::Combo { items, sel, .. } => items.get(*sel as usize).map(|item| item.1),
            _ => None,
        }) {
            super::controller_glyphs::set_style(value);
        }
    }
    if d.template == PREFERENCES {
        let chosen = d.control(RENDERER).and_then(|c| match &c.kind {
            Kind::Combo { items, sel, .. } => items.get(*sel as usize).map(|i| i.0.clone()),
            _ => None,
        });
        if let Some(r) = chosen {
            let mut v = r.into_bytes();
            v.push(0);
            advapi32::set_value("", "Group", 1, &v);
        }
        let size = d.control(RESOLUTION).filter(|c| c.visible).and_then(|c| match &c.kind {
            Kind::Combo { items, sel, .. } => items.get(*sel as usize).map(|i| i.1),
            _ => None,
        });
        if let Some(on) = d.control(FULLSCREEN).filter(|c| c.visible).map(|c| c.check != 0) {
            crate::platform::display::set_fullscreen(on);
        }
        if let Some(v) = size {
            crate::platform::display::set_chosen((v != 0).then_some((v >> 16, v & 0xffff)));
        }
        let fps = d.control(FRAME_RATE).and_then(|c| match &c.kind {
            Kind::Combo { items, sel, .. } => items.get(*sel as usize).map(|i| i.1),
            _ => None,
        });
        if let Some(f) = fps {
            crate::platform::fps::set_chosen(f);
        }
        if let Some(on) = d.control(SHOW_FPS).map(|c| c.check != 0) {
            crate::platform::stats::set_enabled(on);
        }
        if let Some(on) = d.control(SKIP_INTRO).map(|c| c.check != 0) {
            crate::platform::dshow::set_skip_intro(on);
        }
        if let Some(on) = d.control(MODERN_UI).map(|c| c.check != 0) {
            if on != crate::platform::alternative_menu::saved_preference() {
                if let Err(e) = crate::platform::alternative_menu::save_preference(on) {
                    super::log!("preferences: could not save modern UI setting: {e}");
                }
            }
        }
        if let Some(on) = d.control(VSYNC).map(|c| c.check != 0) {
            crate::platform::fps::set_vsync(on);
        }
        let filter = d.control(TEXTURES).filter(|c| c.visible).and_then(|c| match &c.kind {
            Kind::Combo { items, sel, .. } => items.get(*sel as usize).map(|i| i.1),
            _ => None,
        });
        if let Some(f) = filter {
            crate::platform::glide::set_filtering(f);
        }
        let samples = d.control(MSAA).filter(|c| c.visible).and_then(|c| match &c.kind {
            Kind::Combo { items, sel, .. } => items.get(*sel as usize).map(|i| i.1),
            _ => None,
        });
        if let Some(n) = samples {
            crate::platform::glide::set_msaa(n);
        }
        if let Some(on) = d.control(WIDESCREEN).map(|c| c.check != 0) {
            crate::platform::wide::set_enabled(on);
        }
        if let Some(on) = d.control(COLORING).filter(|c| c.visible).map(|c| c.check != 0) {
            crate::platform::light::set_coloring(on);
        }
        if let Some(on) = d.control(PS_COLORS).filter(|c| c.visible).map(|c| c.check != 0) {
            crate::platform::light::set_ps_colors(on);
        }
        if let Some(on) = d.control(PS_SHADING).filter(|c| c.visible).map(|c| c.check != 0) {
            crate::platform::light::set_ps_shading(on);
        }
        // the game's gamma takes effect at once (the game sets it only when Glide starts)
        let gamma = d.control(GAMMA).filter(|c| c.visible).and_then(|c| match c.kind {
            Kind::Track { pos, .. } => Some(pos),
            _ => None,
        });
        if let Some(on) = d.control(FILTERING).filter(|c| c.visible).map(|c| c.check != 0) {
            advapi32::set_value("", "Filtering", 4, &(on as u32).to_le_bytes());
        }
        if let Some(pos) = gamma {
            advapi32::set_value("", "Gamma", 4, &(pos as u32).to_le_bytes());
            let at = |a: u32| f64::from_bits(mem().rd32(a) as u64 | (mem().rd32(a + 4) as u64) << 32);
            crate::platform::glide::set_gamma((pos as f64 * at(GAMMA_SCALE.at()) - at(GAMMA_BASE.at())) as f32);
        }
    }
    if d.template == ADVANCED {
        if let Some(on) = d.control(AMBIENT_OCCLUSION).map(|c| c.check != 0) {
            crate::platform::ao::set_enabled(on);
        }
        if let Some(on) = d.control(DYNAMIC_LIGHTS).map(|c| c.check != 0) {
            crate::platform::lights::set_enabled(on);
        }
        let chosen = |id| {
            d.controls.iter().find(|c| c.id == id).and_then(|c| match &c.kind {
                Kind::Combo { items, sel, .. } => items.get(*sel as usize).map(|i| i.1),
                _ => None,
            })
        };
        if let Some(&(m, _)) = chosen(SHADOWS).and_then(|v| crate::platform::shadows::MODES.get(v as usize)) {
            crate::platform::shadows::set_mode(m);
        }
        if let Some(&(q, _)) = chosen(SHADOW_QUALITY).and_then(|v| crate::platform::shadows::QUALITIES.get(v as usize)) {
            crate::platform::shadows::set_quality(q);
        }
        if let Some(on) = d.control(LIT_SMOKE).map(|c| c.check != 0) {
            crate::platform::lights::set_smoke(on);
        }
        if let Some(on) = d.control(HEAT).map(|c| c.check != 0) {
            crate::platform::heat::set_enabled(on);
        }
        if let Some(on) = d.control(BLOOM).map(|c| c.check != 0) {
            crate::platform::bloom::set_enabled(on);
        }
        if let Some(on) = d.control(DEPTH_BUFFER).map(|c| c.check != 0) {
            crate::platform::zbuffer::set_enabled(on);
        }
        if let Some(on) = d.control(SMOOTH_ANIMATIONS).map(|c| c.check != 0) {
            crate::platform::anim::set_enabled(on);
        }
        if let Some(on) = d.control(PERSPECTIVE).map(|c| c.check != 0) {
            crate::platform::glide::set_perspective(on);
        }
        let curve = d.control(TONEMAP).and_then(|c| match &c.kind {
            Kind::Combo { items, sel, .. } => items.get(*sel as usize).map(|i| i.1),
            _ => None,
        });
        if let Some(v) = curve {
            crate::platform::tonemap::set_curve(crate::platform::tonemap::Curve::from_value(v));
        }
    }
}
