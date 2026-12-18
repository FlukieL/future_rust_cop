//! Alternative menu shell.
//!
//! The game still owns the central menu and its input. This independent layer is a place
//! for future native panels without modifying the game's menu or shipping its artwork.
//! Coordinates below describe a 16:9 canvas; the central 4:3 game frame covers its middle.

use super::dialog::font::{FIRST, GLYPHS};
#[path = "alternative_menu_theme.rs"]
pub(super) mod theme;
use crate::ver::Us;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

pub const WIDTH: u32 = 960;
pub const HEIGHT: u32 = 540;

/// The alternative menu's views. The classic view remains available as a fallback.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Section {
    Mission = 0,
    Loadout = 1,
    Multiplayer = 2,
    Settings = 3,
    Stats = 4,
    Classic = 5,
}

impl Section {
    pub const ALL: [Self; 6] = [Self::Mission, Self::Loadout, Self::Multiplayer, Self::Settings, Self::Stats, Self::Classic];

    pub fn label(self) -> &'static str {
        match self {
            Self::Mission => "MISSION",
            Self::Loadout => "LOADOUT",
            Self::Multiplayer => "MULTIPLAYER",
            Self::Settings => "SETTINGS",
            Self::Classic => "CLASSIC",
            Self::Stats => "STATS",
        }
    }
}

static SECTION: AtomicU8 = AtomicU8::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatsPage {
    CrimeWar,
    PrecinctAssault,
    Achievements,
    General,
}

static STATS_PAGE: AtomicU8 = AtomicU8::new(0);

pub fn stats_page() -> StatsPage {
    match STATS_PAGE.load(Ordering::Relaxed) {
        1 => StatsPage::PrecinctAssault,
        2 => StatsPage::Achievements,
        3 => StatsPage::General,
        _ => StatsPage::CrimeWar,
    }
}

pub fn select_stats_page(page: StatsPage) {
    STATS_PAGE.store(match page {
        StatsPage::CrimeWar => 0,
        StatsPage::PrecinctAssault => 1,
        StatsPage::Achievements => 2,
        StatsPage::General => 3,
    }, Ordering::Relaxed);
}

pub const STATS_GENERAL: (i32, i32, i32, i32) = (72, 58, 110, 26);
pub const STATS_CRIME: (i32, i32, i32, i32) = (182, 58, 110, 26);
pub const STATS_PRECINCT: (i32, i32, i32, i32) = (292, 58, 145, 26);
pub const STATS_ACHIEVEMENTS: (i32, i32, i32, i32) = (437, 58, 131, 26);
pub const STATS_PREV: (i32, i32, i32, i32) = (400, 155, 70, 24);
pub const STATS_NEXT: (i32, i32, i32, i32) = (488, 155, 70, 24);

pub fn stats_nav_at(x: i32, y: i32) -> Option<bool> {
    if in_rect(STATS_PREV, x, y) { Some(false) }
    else if in_rect(STATS_NEXT, x, y) { Some(true) }
    else { None }
}

/// Subtab bounds in the original 640x480 frame.
pub fn stats_page_at(x: i32, y: i32) -> Option<StatsPage> {
    [(STATS_GENERAL, StatsPage::General), (STATS_CRIME, StatsPage::CrimeWar), (STATS_PRECINCT, StatsPage::PrecinctAssault),
     (STATS_ACHIEVEMENTS, StatsPage::Achievements)]
        .into_iter().find_map(|(rect, page)| in_rect(rect, x, y).then_some(page))
}

/// 0 hidden, 1 Xbox, 2 PlayStation.
static HINT: AtomicU8 = AtomicU8::new(0);

pub fn hint() -> u8 {
    HINT.load(Ordering::Relaxed)
}

pub fn set_hint(sony: Option<bool>) {
    let value = match sony {
        None => 0,
        Some(sony) => match super::dialog::controller_glyphs::style() {
            1 => 1,
            2 => 2,
            _ => if sony { 2 } else { 1 },
        },
    };
    HINT.store(value, Ordering::Relaxed);
}

pub fn section() -> Section {
    Section::ALL.get(SECTION.load(Ordering::Relaxed) as usize).copied().unwrap_or(Section::Mission)
}

pub fn select(section: Section) {
    SECTION.store(section as u8, Ordering::Relaxed);
}

pub fn cycle(forward: bool) {
    let index = section() as usize;
    select(Section::ALL[(index + if forward { 1 } else { Section::ALL.len() - 1 }) % Section::ALL.len()]);
}

/// The navigation bar occupies the unused top edge of the original 640x480 menu.
pub fn tab_at(x: i32, y: i32) -> Option<Section> {
    if !(0..640).contains(&x) || !(0..26).contains(&y) {
        return None;
    }
    Section::ALL.iter().enumerate().find_map(|(i, &s)| {
        let left = (i * 640 / Section::ALL.len()) as i32;
        let right = ((i + 1) * 640 / Section::ALL.len()) as i32;
        (x >= left && x < right).then_some(s)
    })
}

const DIFFICULTY_SOURCE: (i32, i32, i32, i32) = (2, 451, 98, 26);
const DIFFICULTY_MASK: (i32, i32, i32, i32) = (0, 448, 100, 32);
const DIFFICULTY_DEST: (i32, i32, i32, i32) = (56, 278, 98, 26);
const DIFFICULTY_2_SOURCE: (i32, i32, i32, i32) = (328, 451, 98, 26);
const DIFFICULTY_2_MASK: (i32, i32, i32, i32) = (320, 448, 106, 32);
const DIFFICULTY_2_DEST: (i32, i32, i32, i32) = (56, 350, 98, 26);

/// Navigation identity in game-frame coordinates; the pill itself lives in the shell.
pub const QUIT: (i32, i32, i32, i32) = (652, 452, 80, 24);
pub const QUIT_SHELL: (i32, i32, i32, i32) = (850, 500, 100, 26);
pub const HELP: (i32, i32, i32, i32) = (652, 419, 80, 24);
pub const HELP_SHELL: (i32, i32, i32, i32) = (850, 466, 100, 26);
static QUIT_FOCUS: AtomicBool = AtomicBool::new(false);
static HELP_FOCUS: AtomicBool = AtomicBool::new(false);

pub fn set_help_focus(focused: bool) {
    HELP_FOCUS.store(focused, Ordering::Relaxed);
}

pub fn help_focus() -> bool {
    HELP_FOCUS.load(Ordering::Relaxed) || super::dialog::help_open()
}

pub fn set_quit_focus(focused: bool) {
    QUIT_FOCUS.store(focused, Ordering::Relaxed);
}

fn quit_selected(pad_focus: bool, confirmation_open: bool) -> bool {
    pad_focus || confirmation_open
}

pub fn quit_focus() -> bool {
    quit_selected(QUIT_FOCUS.load(Ordering::Relaxed), super::dialog::quit_confirmation_open())
}

pub fn quit_at(section: Section, x: i32, y: i32) -> bool {
    section != Section::Classic && in_rect(QUIT_SHELL, x, y)
}

pub fn help_at(section: Section, x: i32, y: i32) -> bool {
    section != Section::Classic && in_rect(HELP_SHELL, x, y)
}

/// Stable controller identities for the virtual buttons.
pub const MAP_PREV: (i32, i32, i32, i32) = (30, 410, 76, 24);
pub const MAP_NEXT: (i32, i32, i32, i32) = (148, 410, 76, 24);
pub const TUTORIAL: (i32, i32, i32, i32) = (30, 410, 194, 24);

/// The controller keeps stable button identities; their display positions depend on the mode.
pub fn map_button_display(mode: Mode, forward: bool) -> (i32, i32, i32, i32) {
    if mode == Mode::PrecinctAssault {
        if forward { (350, 295, 64, 24) } else { (260, 295, 64, 24) }
    } else if forward {
        (502, 335, 76, 24)
    } else {
        (354, 335, 76, 24)
    }
}

pub fn map_button_at_mode(mode: Mode, x: i32, y: i32) -> Option<bool> {
    if in_rect(map_button_display(mode, false), x, y) { Some(false) }
    else if in_rect(map_button_display(mode, true), x, y) { Some(true) }
    else { None }
}

pub fn map_button_at(x: i32, y: i32) -> Option<bool> {
    if in_rect(MAP_PREV, x, y) { Some(false) }
    else if in_rect(MAP_NEXT, x, y) { Some(true) }
    else { None }
}

fn in_rect(rect: (i32, i32, i32, i32), x: i32, y: i32) -> bool {
    x >= rect.0 && y >= rect.1 && x < rect.0 + rect.2 && y < rect.1 + rect.3
}

/// Whether a point in the original menu belongs to the selected view.
/// The original menu remains authoritative for the actual hit test and actions.
pub fn visible(section: Section, sky_captain: bool, x: i32, y: i32) -> bool {
    if !(0..640).contains(&x) || !(26..480).contains(&y) {
        return false;
    }
    match section {
        Section::Classic => true,
        Section::Stats => false,
        Section::Loadout => y >= 326 && !in_rect(DIFFICULTY_MASK, x, y)
            && (sky_captain || !in_rect(DIFFICULTY_2_MASK, x, y))
            && (!sky_captain || x < 320),
        Section::Mission => in_rect(DIFFICULTY_SOURCE, x, y)
            || (y < 326 && (x >= 260 || y < 145))
            || (sky_captain && y >= 326 && x >= 320),
        Section::Multiplayer => y < 326 && (x >= 260 || (145..220).contains(&y)),
        Section::Settings => y < 326 && x < 260 && y >= 220,
    }
}

/// Filter an existing game's menu item using its centre.
pub fn item_visible(section: Section, sky_captain: bool, rect: (i32, i32, i32, i32)) -> bool {
    visible(section, sky_captain, rect.0 + rect.2 / 2, rect.1 + rect.3 / 2)
}

/// A source panel and its destination in the 640x480 alternative menu.
#[derive(Clone, Copy, Debug)]
struct Panel {
    src: (i32, i32, i32, i32),
    dst: (i32, i32, i32, i32),
}

fn panel(section: Section, _sky_captain: bool, single_player: bool) -> Option<Panel> {
    match section {
        Section::Loadout if single_player => Some(Panel {
            src: (0, 326, 320, 154),
            dst: (32, 110, 576, 277),
        }),
        Section::Loadout => Some(Panel {
            src: (0, 326, 640, 154),
            dst: (0, 170, 640, 154),
        }),
        Section::Settings => Some(Panel {
            src: (50, 220, 210, 106),
            dst: (120, 100, 400, 202),
        }),
        _ => None,
    }
}

/// Map a displayed position back to the original game coordinates.
pub fn source_point(section: Section, sky_captain: bool, single_player: bool, x: i32, y: i32) -> Option<(i32, i32)> {
    if section == Section::Mission && !single_player && !sky_captain && in_rect(DIFFICULTY_2_DEST, x, y) {
        return Some((DIFFICULTY_2_SOURCE.0 + x - DIFFICULTY_2_DEST.0, DIFFICULTY_2_SOURCE.1 + y - DIFFICULTY_2_DEST.1));
    }
    if section == Section::Mission && !single_player && !sky_captain && in_rect(DIFFICULTY_2_SOURCE, x, y) {
        return None;
    }
    if section == Section::Mission && in_rect(DIFFICULTY_DEST, x, y) {
        return Some((DIFFICULTY_SOURCE.0 + x - DIFFICULTY_DEST.0, DIFFICULTY_SOURCE.1 + y - DIFFICULTY_DEST.1));
    }
    if section == Section::Mission && in_rect(DIFFICULTY_SOURCE, x, y) {
        return None;
    }
    if let Some(p) = panel(section, sky_captain, single_player) {
        let (dx, dy, dw, dh) = p.dst;
        if x < dx || y < dy || x >= dx + dw || y >= dy + dh {
            return None;
        }
        let (sx, sy, sw, sh) = p.src;
        let point = (sx + (x - dx) * sw / dw, sy + (y - dy) * sh / dh);
        return visible(section, sky_captain, point.0, point.1).then_some(point);
    }
    visible(section, sky_captain, x, y).then_some((x, y))
}

/// Map an original game item to its displayed rectangle.
pub fn display_rect(section: Section, sky_captain: bool, single_player: bool, rect: (i32, i32, i32, i32)) -> Option<(i32, i32, i32, i32)> {
    if section == Section::Mission && !single_player && !sky_captain
        && in_rect(DIFFICULTY_2_SOURCE, rect.0 + rect.2 / 2, rect.1 + rect.3 / 2) {
        return Some((rect.0 + DIFFICULTY_2_DEST.0 - DIFFICULTY_2_SOURCE.0, rect.1 + DIFFICULTY_2_DEST.1 - DIFFICULTY_2_SOURCE.1, rect.2, rect.3));
    }
    if !item_visible(section, sky_captain, rect) {
        return None;
    }
    if section == Section::Mission && in_rect(DIFFICULTY_SOURCE, rect.0 + rect.2 / 2, rect.1 + rect.3 / 2) {
        return Some((rect.0 + DIFFICULTY_DEST.0 - DIFFICULTY_SOURCE.0, rect.1 + DIFFICULTY_DEST.1 - DIFFICULTY_SOURCE.1, rect.2, rect.3));
    }
    let Some(p) = panel(section, sky_captain, single_player) else { return Some(rect) };
    let (sx, sy, sw, sh) = p.src;
    let (cx, cy) = (rect.0 + rect.2 / 2, rect.1 + rect.3 / 2);
    if cx < sx || cx >= sx + sw || cy < sy || cy >= sy + sh {
        return None;
    }
    let (dx, dy, dw, dh) = p.dst;
    let x0 = dx + (rect.0 - sx) * dw / sw;
    let y0 = dy + (rect.1 - sy) * dh / sh;
    let x1 = dx + (rect.0 + rect.2 - sx) * dw / sw;
    let y1 = dy + (rect.1 + rect.3 - sy) * dh / sh;
    Some((x0, y0, x1 - x0, y1 - y0))
}

/// Scale of the themed texture; logical input coordinates remain unchanged.
pub const RENDER_SCALE: u32 = theme::RENDER_SCALE as u32;

/// Compose the game frame and its themed controls at display resolution.
pub fn compose_scaled(source: &[u32], section: Section, sky_captain: bool, single_player: bool, progress: Option<&Progress>, page: StatsPage) -> Option<Vec<u32>> {
    if source.len() != 640 * 480 {
        return None;
    }
    Some(theme::render_scaled(640, 480, || {
        let mut frame = compose(source, section, sky_captain, single_player).unwrap();
        if let Some(progress) = progress {
            match section {
                Section::Mission => draw_map_selection(&mut frame, progress),
                Section::Stats if matches!(page, StatsPage::CrimeWar | StatsPage::PrecinctAssault) => draw_stats(&mut frame, progress, page),
                _ => {}
            }
        }
        if section == Section::Stats {
            match page {
                StatsPage::Achievements => draw_achievements(&mut frame),
                StatsPage::General => draw_general(&mut frame),
                _ => {}
            }
        }
        frame
    }))
}

/// Compose the game's live 640x480 picture into the selected section.
pub fn compose(source: &[u32], section: Section, sky_captain: bool, single_player: bool) -> Option<Vec<u32>> {
    compose_with_hint(source, section, sky_captain, single_player, hint())
}

fn compose_with_hint(source: &[u32], section: Section, sky_captain: bool, single_player: bool, hint_style: u8) -> Option<Vec<u32>> {
    if source.len() != 640 * 480 {
        return None;
    }
    let mut pixels = vec![0x00060e20; 640 * 480];
    if section == Section::Mission {
        // This card occupies only the masked left-hand area. Compositing the live
        // frame afterwards keeps every visible game control above the decoration.
        for y in 158..390usize {
            for x in 18..246usize {
                pixels[y * 640 + x] = if y == 158 || y == 389 || x == 18 || x == 245 {
                    0x00142d4a
                } else if y == 159 {
                    0x000b9bd0
                } else {
                    0x00091427
                };
            }
        }
        for (y, value, colour) in [
            (174, "MISSION", 0x009bdfff),
            (200, "CHOOSE A MAP AND MODE", 0x00b4cfe2),
            (220, "VIEW THE BRIEFING", 0x00b4cfe2),
            (258, if single_player { "DIFFICULTY" } else { "PLAYER 1 DIFFICULTY" }, 0x009bdfff),
            (330, if single_player || sky_captain { "" } else { "PLAYER 2 DIFFICULTY" }, 0x009bdfff),
        ] {
            theme::text(&mut pixels, 640, 480, (30, y, 200, 14), value, colour, 12, false);
        }
    }
    for y in 26..480 {
        for x in 0..640 {
            if let Some((sx, sy)) = source_point(section, sky_captain, single_player, x, y) {
                pixels[y as usize * 640 + x as usize] = source[sy as usize * 640 + sx as usize];
            }
        }
    }
    for (index, item) in Section::ALL.iter().enumerate() {
        let left = index * 640 / Section::ALL.len();
        let right = (index + 1) * 640 / Section::ALL.len();
        theme::pill(&mut pixels, 640, 480, (left as i32 + 2, 2, (right - left) as i32 - 4, 22), item.label(), *item == section);
    }
    if let Some(playstation) = match hint_style { 1 => Some(false), 2 => Some(true), _ => None } {
        for (ox, label) in [
            (2usize, if playstation { "L1" } else { "LB" }),
            (596usize, if playstation { "R1" } else { "RB" }),
        ] {
            // The atlas artwork has too much padding at this size. Use a large, high-contrast
            // text badge so the shoulder labels remain legible at the game's native resolution.
            for y in 28..50usize {
                for x in ox..ox + 42 {
                    pixels[y * 640 + x] = if y == 28 || y == 49 || x == ox || x == ox + 41 {
                        0x00ffffff
                    } else {
                        0x00bcecff
                    };
                }
            }
            for (i, byte) in label.bytes().enumerate() {
                let glyph = &GLYPHS[(byte - FIRST) as usize];
                for (dy, row) in glyph.iter().enumerate() {
                    for dx in 0..8usize {
                        if row & (1 << dx) != 0 {
                            for py in 0..2 {
                                for px in 0..2 {
                                    pixels[(31 + dy * 2 + py) * 640 + ox + 5 + i * 16 + dx * 2 + px] = 0x0007182d;
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    Some(pixels)
}

/// Draw the currently selected map or mission between the navigation buttons.
pub fn draw_map_selection(pixels: &mut [u32], progress: &Progress) {
    if pixels.len() != 640 * 480 {
        return;
    }
    let mut buttons = vec![
        (map_button_display(progress.mode, false), "< PREV"),
        (map_button_display(progress.mode, true), "NEXT >"),
    ];
    if progress.mode == Mode::PrecinctAssault {
        buttons.push((TUTORIAL, "TUTORIAL"));
    }
    for (rect, label) in buttons {
        theme::pill(pixels, 640, 480, rect, label, false);
    }
    let selected = match progress.mode {
        Mode::CrimeWar => progress.crime_selected,
        Mode::PrecinctAssault => progress.precinct_map,
        Mode::Unknown => None,
    };
    let label = selected.map_or_else(|| "?".to_string(), |n| (n + 1).to_string());
    let prev = map_button_display(progress.mode, false);
    let next = map_button_display(progress.mode, true);
    let left = (prev.0 + prev.2) as usize;
    let right = next.0 as usize;
    let top = prev.1 as usize;
    for y in top..top + 24 {
        for x in left..right {
            pixels[y * 640 + x] = 0x000b1b31;
        }
    }
    theme::text(pixels, 640, 480, (left as i32, top as i32, (right - left) as i32, 24), &label, 0x00e8f1ff, 13, true);
}

/// A framed panel in the central game-frame coordinate system.
fn info_card(pixels: &mut [u32], rect: (usize, usize, usize, usize)) {
    let (x, y, w, h) = rect;
    for yy in y..y + h {
        for xx in x..x + w {
            pixels[yy * 640 + xx] = if yy == y || yy == y + h - 1 || xx == x || xx == x + w - 1 {
                0x001b4766
            } else {
                0x00091427
            };
        }
    }
}

fn achievement_status(index: usize, stats: Option<&super::achievements::Stats>, progress: Option<&super::progress_stats::Stats>) -> String {
    let Some(s) = stats else { return "UNAVAILABLE".into() };
    let unlocked = match index {
        0 => s.live_again,
        1 => s.first_assignment,
        2 => s.campaign_veteran,
        3 => s.precinct_challenger,
        4 => s.precinct_commander,
        5 => s.one_for_each_year,
        _ => return "UNAVAILABLE".into(),
    };
    if unlocked { return "UNLOCKED".into(); }
    match index {
        0 => format!("{}/5", s.precinct_deaths.min(5)),
        2 => progress.map_or_else(|| "UNAVAILABLE".into(), |p| {
            format!("{}/8", (0..8).filter(|&i| p.difficulty_mask(i).is_some()).count())
        }),
        5 => format!("{}/2098", s.achievement_kills().min(2098)),
        _ => "LOCKED".into(),
    }
}

/// Draw achievement status from persistent, recorded progress.
fn draw_achievements(pixels: &mut [u32]) {
    if pixels.len() != 640 * 480 { return; }
    info_card(pixels, (48, 54, 544, 366));
    draw_stats_tabs(pixels, StatsPage::Achievements);
    theme::text(pixels, 640, 480, (70, 95, 500, 24), "ACHIEVEMENTS", 0x00b4e8ff, 18, false);
    let stats = super::achievements::snapshot();
    let progress = stats.as_ref().map(|_| super::progress_stats::snapshot());
    let rows = [
        ("I LIVE AGAIN", "Die 5 times in Precinct Assault"),
        ("FIRST ASSIGNMENT", "Complete a solo Crime War mission"),
        ("CAMPAIGN VETERAN", "Record a win on each Crime War mission"),
        ("PRECINCT CHALLENGER", "Win a solo Precinct Assault level"),
        ("PRECINCT COMMANDER", "Win the final Precinct Assault level on a map"),
        ("ONE FOR EACH YEAR", "Record 2098 credited kills"),
    ];
    for (index, (title, detail)) in rows.iter().enumerate() {
        let y = 128 + index * 47;
        info_card(pixels, (70, y, 500, 44));
        theme::text(pixels, 640, 480, (82, y as i32 + 3, 350, 17), title, 0x00b4e8ff, 11, false);
        theme::text(pixels, 640, 480, (82, y as i32 + 22, 465, 16), detail, 0x0092b4cc, 10, false);
        let status = achievement_status(index, stats.as_ref(), progress.as_ref());
        theme::text(pixels, 640, 480, (470, y as i32 + 3, 88, 17), &status, 0x009bdfff, 9, true);
    }
}

fn draw_stats_tabs(pixels: &mut [u32], page: StatsPage) {
    for (rect, label, selected) in [
        (STATS_GENERAL, "GENERAL", page == StatsPage::General),
        (STATS_CRIME, "CRIME WAR", page == StatsPage::CrimeWar),
        (STATS_PRECINCT, "PRECINCT ASSAULT", page == StatsPage::PrecinctAssault),
        (STATS_ACHIEVEMENTS, "ACHIEVEMENTS", page == StatsPage::Achievements),
    ] {
        theme::pill(pixels, 640, 480, (rect.0 + 2, rect.1 + 2, rect.2 - 4, rect.3 - 4), label, selected);
    }
}

fn draw_general(pixels: &mut [u32]) {
    info_card(pixels, (48, 54, 544, 366));
    draw_stats_tabs(pixels, StatsPage::General);
    theme::text(pixels, 640, 480, (70, 100, 500, 24), "GENERAL STATISTICS", 0x00b4e8ff, 18, false);
    let stats = super::achievements::snapshot();
    let value = |f: fn(&super::achievements::Stats) -> u64| {
        stats.as_ref().map_or_else(|| "UNAVAILABLE".to_string(), |s| f(s).to_string())
    };
    let rows = [
        ("PLAYER DEATHS", value(|s| s.deaths)),
        ("PRECINCT ASSAULT DEATHS", value(|s| s.precinct_deaths)),
        ("TRANSFORMATIONS", value(|s| s.transforms)),
        ("ENEMY UNIT KILLS", value(|s| s.enemy_unit_kills)),
        ("SKY CAPTAIN KILLS", value(|s| s.sky_captain_kills)),
        ("DISTANCE (GAME UNITS)", value(|s| s.distance_fixed / 4096)),
    ];
    for (index, (label, value)) in rows.iter().enumerate() {
        let y = 145 + index as i32 * 38;
        theme::text(pixels, 640, 480, (75, y, 260, 20), label, 0x009bdfff, 11, false);
        theme::text(pixels, 640, 480, (340, y, 210, 20), value, 0x00d7eaff, 12, false);
    }
}

/// Draw the read-only recorded statistics into the central 640x480 frame.
pub fn draw_stats(pixels: &mut [u32], progress: &Progress, page: StatsPage) {
    if pixels.len() != 640 * 480 {
        return;
    }
    fn text(pixels: &mut [u32], x: usize, y: usize, value: &str, colour: u32, scale: usize) {
        theme::text(pixels, 640, 480, (x as i32, y as i32, 568 - x as i32, (scale * 11) as i32), value, colour, (scale * 10) as u16, false);
    }
    for y in 54..420 {
        for x in 48..592 {
            pixels[y * 640 + x] = if y == 54 || y == 419 || x == 48 || x == 591 {
                0x001577a8
            } else {
                0x000a192f
            };
        }
    }
    info_card(pixels, (68, 138, 504, 54));
    info_card(pixels, (68, 204, 244, 74));
    info_card(pixels, (324, 204, 248, 74));
    info_card(pixels, (68, 290, 504, 72));
    theme::pill(pixels, 640, 480, STATS_PREV, "< PREV", false);
    theme::pill(pixels, 640, 480, STATS_NEXT, "NEXT >", false);
    let heading = 0x00b4e8ff;
    let detail = 0x00d7eaff;
    draw_stats_tabs(pixels, page);
    if page == StatsPage::PrecinctAssault {
        text(pixels, 72, 105, "PRECINCT ASSAULT", heading, 2);
        let map = progress.precinct_map.map_or_else(|| "UNKNOWN".to_string(), |m| (m + 1).to_string());
        let selected = progress.precinct_selected.map_or_else(|| "UNKNOWN".to_string(), |n| (n + 1).to_string());
        let unlocked = match progress.precinct_level {
            Some(n @ 0..=9) => (n + 1).to_string(),
            Some(10) => "COMPLETE".to_string(),
            _ => "UNKNOWN".to_string(),
        };
        for (x, width, label, value) in [
            (80, 78, "MAP", map.as_str()),
            (165, 72, "LEVEL", selected.as_str()),
            (245, 142, "HIGHEST UNLOCKED", unlocked.as_str()),
        ] {
            theme::text(pixels, 640, 480, (x, 143, width, 11), label, heading, 10, false);
            theme::text(pixels, 640, 480, (x, 162, width, 22), value, detail, 18, false);
        }
        text(pixels, 80, 213, "RECORDED WINS", heading, 1);
        text(pixels, 80, 238, &progress.precinct_wins.to_string(), detail, 2);
        text(pixels, 336, 213, "RECORDED LOSSES", heading, 1);
        text(pixels, 336, 238, &progress.precinct_losses.to_string(), detail, 2);
        let labels = [(0, "PROFI"), (1, "NORMAL"), (2, "CODE 2"), (3, "CODE 3")];
        let names: Vec<&str> = labels.iter().filter_map(|&(bit, name)| (progress.precinct_difficulties & (1 << bit) != 0).then_some(name)).collect();
        let difficulties = if names.is_empty() { "UNKNOWN".to_string() } else { names.join(", ") };
        text(pixels, 80, 300, "RECORDED WIN DIFFICULTIES", heading, 1);
        text(pixels, 80, 325, &difficulties, detail, 1);
        text(pixels, 72, 379, "SOLO RESULTS FOR THE SELECTED MAP", heading, 1);
        return;
    }
    text(pixels, 72, 105, "CRIME WAR STATISTICS", heading, 2);
    let mission = progress.crime_selected.map_or_else(|| "UNKNOWN".to_string(), |m| (m + 1).to_string());
    text(pixels, 80, 143, "SELECTED MISSION", heading, 1);
    text(pixels, 80, 162, &mission, detail, 2);
    text(pixels, 80, 213, "MISSION WINS", heading, 1);
    text(pixels, 80, 238, &progress.mission_wins.to_string(), detail, 2);
    text(pixels, 336, 213, "MISSION LOSSES", heading, 1);
    text(pixels, 336, 238, &progress.mission_losses.to_string(), detail, 2);
    text(pixels, 80, 300, "RECORDED WIN DIFFICULTIES", heading, 1);
    let mask = progress.recorded_difficulties.unwrap_or(0);
    let labels = [(0, "PROFI"), (1, "NORMAL"), (2, "CODE 2"), (3, "CODE 3")];
    let names: Vec<&str> = labels.iter().filter_map(|&(bit, name)| (mask & (1 << bit) != 0).then_some(name)).collect();
    let difficulties = if names.is_empty() { "UNKNOWN".to_string() } else { names.join(", ") };
    text(pixels, 80, 325, &difficulties, detail, 1);
    text(pixels, 72, 379, &format!("TOTAL RECORDED SOLO WINS: {}", progress.recorded_wins), heading, 1);
}

fn preference_dir() -> std::io::Result<std::path::PathBuf> {
    if let Some(dir) = crate::setup::app_folder() {
        return Ok(dir);
    }
    let path = std::env::current_exe()?;
    path.parent().map(std::path::Path::to_path_buf)
        .ok_or_else(|| std::io::Error::other("executable directory unavailable"))
}

/// The saved preference for the next launch, shared with the launcher on desktop.
pub fn saved_preference() -> bool {
    preference_dir().ok()
        .map(|dir| crate::launcher::Settings::load(&dir).alternative_menu)
        .unwrap_or(true)
}

/// Save the preference for the next launch; the current interface does not change.
pub fn save_preference(enabled: bool) -> std::io::Result<()> {
    crate::launcher::set_alternative_menu(&preference_dir()?, enabled)
}

/// Whether the modern menu was enabled at startup.
pub fn enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| match std::env::var("FCOP_ALT_MENU") {
        Ok(value) => value == "1",
        Err(_) => saved_preference(),
    })
}

/// Read-only view of the game's menu progress. It is deliberately independent of the
/// renderer so future panels can consume the same state without owning the save data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Progress {
    pub mode: Mode,
    /// The original menu's one-player Precinct Assault layout shows Sky Captain.
    pub sky_captain: bool,
    pub single_player: bool,
    /// Recorded wins are installation-wide and exclude historical completions.
    pub recorded_wins: u64,
    /// Difficulties observed for the currently selected Crime War mission.
    pub recorded_difficulties: Option<u8>,
    /// Results observed since per-mission tracking was introduced.
    pub mission_wins: u64,
    pub mission_losses: u64,
    /// Highest unlocked Crime War mission index; 8 means the campaign is complete.
    pub crime_war: u8,
    /// Selected Crime War mission index.
    pub crime_selected: Option<u8>,
    /// Selected Precinct Assault map, or None if the game's value is invalid.
    pub precinct_map: Option<u8>,
    /// Highest unlocked level of the selected map; 10 means it is complete.
    pub precinct_level: Option<u8>,
    /// Selected level of the selected Precinct Assault map.
    pub precinct_selected: Option<u8>,
    pub precinct_wins: u64,
    pub precinct_losses: u64,
    pub precinct_difficulties: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    CrimeWar,
    PrecinctAssault,
    Unknown,
}

impl Progress {
    /// Decode only the documented fields from the game's shared progress block.
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < 19 {
            return None;
        }
        let map = (bytes[0] < 6).then_some(bytes[0]);
        let level = map.and_then(|m| {
            let value = bytes[7 + m as usize];
            (value <= 10).then_some(value)
        });
        Some(Self {
            mode: match bytes[3] {
                1 => Mode::CrimeWar,
                0 => Mode::PrecinctAssault,
                _ => Mode::Unknown,
            },
            sky_captain: false,
            single_player: false,
            recorded_wins: 0,
            recorded_difficulties: None,
            mission_wins: 0,
            mission_losses: 0,
            crime_war: bytes[2],
            crime_selected: (bytes[1] < 8).then_some(bytes[1]),
            precinct_map: map,
            precinct_level: level,
            precinct_selected: map.and_then(|m| {
                let value = bytes[13 + m as usize];
                (value < 10).then_some(value)
            }),
            precinct_wins: 0,
            precinct_losses: 0,
            precinct_difficulties: 0,
        })
    }
}

/// Snapshot the live game's progress only while its initialized main menu is active.
pub fn progress() -> Option<Progress> {
    let mut progress = Progress::decode(super::mem().slice(Us(0x511e00).at(), 19))?;
    let layout = super::mem().rd32(Us(0x511e44).at());
    progress.sky_captain = layout == Us(0x4888f8).at();
    // Network layouts can report one local player while still showing two loadouts.
    progress.single_player = layout == Us(0x4888c8).at() || progress.sky_captain;
    let stats = super::progress_stats::snapshot();
    progress.recorded_wins = stats.recorded_wins;
    progress.recorded_difficulties = progress.crime_selected.and_then(|m| stats.difficulty_mask(m as usize));
    if let Some(mission) = progress.crime_selected {
        progress.mission_wins = stats.mission_wins[mission as usize];
        progress.mission_losses = stats.mission_losses[mission as usize];
    }
    if let Some(map) = progress.precinct_map {
        progress.precinct_wins = stats.precinct_wins[map as usize];
        progress.precinct_losses = stats.precinct_losses[map as usize];
        progress.precinct_difficulties = stats.precinct_difficulties[map as usize];
    }
    Some(progress)
}

struct Canvas {
    pixels: Vec<u32>,
}

impl Canvas {
    fn new() -> Self {
        Self { pixels: vec![0; (WIDTH * HEIGHT) as usize] }
    }

    fn rect(&mut self, x: u32, y: u32, w: u32, h: u32, colour: u32) {
        for yy in y.min(HEIGHT)..y.saturating_add(h).min(HEIGHT) {
            for xx in x.min(WIDTH)..x.saturating_add(w).min(WIDTH) {
                self.pixels[(yy * WIDTH + xx) as usize] = colour;
            }
        }
    }

    fn text(&mut self, x: u32, y: u32, text: &str, colour: u32) {
        let clip_width = if x < 112 { 112 - x } else { WIDTH.saturating_sub(x + 8) };
        theme::text(&mut self.pixels, WIDTH as usize, HEIGHT as usize, (x as i32, y as i32, clip_width as i32, 12), text, colour, 10, false);
    }

    fn panel(&mut self, x: u32, y: u32, w: u32, h: u32, title: &str, detail: &str) {
        self.rect(x, y, w, h, 0x00142d4a);
        self.rect(x + 1, y + 1, w.saturating_sub(2), h.saturating_sub(2), 0x00091427);
        self.rect(x + 1, y + 1, w.saturating_sub(2), 2, 0x000b9bd0);
        self.text(x + 10, y + 12, title, 0x009bdfff);
        self.text(x + 10, y + 32, detail, 0x00537c9e);
    }
}

/// Background artwork rendered at the same scale as the themed controls.
pub fn background_scaled(progress: &Progress) -> Vec<u32> {
    theme::render_scaled(WIDTH as usize, HEIGHT as usize, || background(progress))
}

/// Background artwork and live progress panels; the game frame is drawn on top.
pub fn background(progress: &Progress) -> Vec<u32> {
    background_for_section(progress, section())
}

fn background_for_section(progress: &Progress, current_section: Section) -> Vec<u32> {
    let mode = match progress.mode {
        Mode::CrimeWar => "CRIME WAR",
        Mode::PrecinctAssault => "PRECINCT",
        Mode::Unknown => "UNKNOWN",
    };
    let crime = match progress.crime_war {
        0..=7 => format!("{}/8", progress.crime_war + 1),
        8 => "COMPLETE".to_string(),
        _ => "UNKNOWN".to_string(),
    };
    let precinct = match progress.precinct_level {
        Some(level @ 0..=9) => format!("{}/10", level + 1),
        Some(10) => "COMPLETE".to_string(),
        _ => "UNKNOWN".to_string(),
    };
    let map = progress.precinct_map.map_or_else(|| "MAP ?".to_string(), |m| format!("MAP {}", m + 1));
    let mut canvas = Canvas::new();
    for y in 0..HEIGHT {
        let blue = 18 + y * 12 / HEIGHT;
        canvas.rect(0, y, WIDTH, 1, 0x00050b00 | blue);
    }
    canvas.panel(8, 24, 104, 92, "FUTURE COP", "L.A.P.D.");
    if current_section != Section::Mission {
        canvas.panel(8, 130, 104, 82, "MODE", mode);
    }
    if current_section != Section::Mission || progress.mode == Mode::CrimeWar {
        canvas.panel(848, 24, 104, 92, "CRIME WAR", "UNLOCKED");
        canvas.text(858, 72, &crime, 0x009bdfff);
        let selected = progress.crime_selected.map_or_else(|| "SELECT ?".to_string(), |n| format!("SELECT {}", n + 1));
        canvas.text(858, 88, &selected, 0x00537c9e);
    }
    if current_section != Section::Mission || progress.mode == Mode::PrecinctAssault {
        let top = if current_section == Section::Mission { 24 } else { 130 };
        canvas.panel(848, top, 104, 92, "PRECINCT", "UNLOCKED");
        canvas.text(858, top + 48, &precinct, 0x009bdfff);
        let selected = progress.precinct_selected.map_or_else(|| "LV ?".to_string(), |n| format!("LV {}", n + 1));
        canvas.text(858, top + 64, &format!("{} {}", map, selected), 0x00537c9e);
    }
    if current_section != Section::Classic {
        theme::pill(&mut canvas.pixels, WIDTH as usize, HEIGHT as usize, HELP_SHELL, "HELP", help_focus());
        theme::pill(&mut canvas.pixels, WIDTH as usize, HEIGHT as usize, QUIT_SHELL, "QUIT", quit_focus());
    }
    canvas.pixels
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shoulder_badges_are_visible_only_after_controller_input() {
        let source = vec![0; 640 * 480];
        let hidden = compose_with_hint(&source, Section::Mission, false, false, 0).unwrap();
        let xbox = compose_with_hint(&source, Section::Mission, false, false, 1).unwrap();
        let playstation = compose_with_hint(&source, Section::Mission, false, false, 2).unwrap();
        for x in [2, 596] {
            assert_ne!(hidden[28 * 640 + x], xbox[28 * 640 + x]);
            assert_eq!(xbox[28 * 640 + x], 0x00ffffff);
        }
        assert_ne!(xbox, playstation);
    }

    #[test]
    fn tabs_and_sections_expose_expected_controls() {
        assert_eq!(tab_at(0, 0), Some(Section::Mission));
        assert_eq!(tab_at(110, 25), Some(Section::Loadout));
        assert_eq!(tab_at(450, 25), Some(Section::Stats));
        assert_eq!(tab_at(639, 25), Some(Section::Classic));
        assert_eq!(tab_at(640, 0), None);
        assert_eq!(tab_at(0, 26), None);

        assert!(visible(Section::Mission, false, 484, 303));
        assert!(!visible(Section::Mission, false, 160, 162));
        assert!(visible(Section::Multiplayer, false, 160, 162));
        assert!(!visible(Section::Multiplayer, false, 160, 245));
        assert!(visible(Section::Settings, false, 160, 245));
        assert!(visible(Section::Loadout, false, 100, 400));
        assert!(!visible(Section::Loadout, false, 484, 303));
        assert!(visible(Section::Classic, false, 100, 400));
        assert!(visible(Section::Classic, false, 484, 303));
    }

    #[test]
    fn achievements_is_a_read_only_tab_and_renders_without_progress() {
        let source = vec![0x00123456; 640 * 480];
        for (index, section) in Section::ALL.into_iter().enumerate() {
            let left = index * 640 / Section::ALL.len();
            let right = (index + 1) * 640 / Section::ALL.len();
            assert_eq!(tab_at(left as i32, 0), Some(section));
            assert_eq!(tab_at(right as i32 - 1, 25), Some(section));
        }
        assert_eq!(source_point(Section::Stats, false, false, 320, 240), None);
        assert_eq!(stats_page_at(STATS_ACHIEVEMENTS.0, STATS_ACHIEVEMENTS.1), Some(StatsPage::Achievements));
        let frame = compose_scaled(&source, Section::Stats, false, false, None, StatsPage::Achievements).unwrap();
        let scale = RENDER_SCALE as usize;
        assert_eq!(frame.len(), 640 * 480 * scale * scale);
        assert_ne!(frame[(55 * scale) * 640 * scale + 49 * scale], 0x00123456);
    }

    #[test]
    fn achievement_status_shows_recorded_progress() {
        let mut stats = super::super::achievements::Stats::default();
        stats.precinct_deaths = 3;
        stats.enemy_kills = 50;
        stats.enemy_unit_kills = 7;
        let progress: super::super::progress_stats::Stats = serde_json::from_str(
            r#"{"version":1,"crime_war_difficulties":[1,2,0,0,0,0,0,0],"recorded_wins":2}"#
        ).unwrap();
        assert_eq!(achievement_status(0, Some(&stats), Some(&progress)), "3/5");
        assert_eq!(achievement_status(2, Some(&stats), Some(&progress)), "2/8");
        assert_eq!(achievement_status(5, Some(&stats), Some(&progress)), "57/2098");
        stats.live_again = true;
        assert_eq!(achievement_status(0, Some(&stats), Some(&progress)), "UNLOCKED");
        assert_eq!(achievement_status(0, None, None), "UNAVAILABLE");
    }

    #[test]
    fn composition_hides_other_sections_and_keeps_classic_frame() {
        let source = vec![0x00123456; 640 * 480];
        assert!(compose(&source[..10], Section::Mission, false, false).is_none());
        let mission = compose(&source, Section::Mission, false, false).unwrap();
        let loadout = compose(&source, Section::Loadout, false, false).unwrap();
        let classic = compose(&source, Section::Classic, false, false).unwrap();
        assert_eq!(mission[303 * 640 + 484], source[303 * 640 + 484]);
        assert_ne!(mission[400 * 640 + 100], source[400 * 640 + 100]);
        assert_eq!(loadout[244 * 640 + 100], source[400 * 640 + 100]);
        assert_ne!(loadout[400 * 640 + 100], source[400 * 640 + 100]);
        assert_eq!(classic[400 * 640 + 100], source[400 * 640 + 100]);
    }

    #[test]
    fn mission_guide_preserves_visible_game_pixels_and_input() {
        let source = vec![0x00123456; 640 * 480];
        for sky in [false, true] {
            let frame = compose_with_hint(&source, Section::Mission, sky, true, 0).unwrap();
            for y in 26..480 {
                for x in 0..640 {
                    if visible(Section::Mission, sky, x, y)
                        && !in_rect(DIFFICULTY_SOURCE, x, y)
                        && !in_rect(DIFFICULTY_DEST, x, y)
                        && map_button_at(x, y).is_none()
                    {
                        assert_eq!(frame[(y * 640 + x) as usize], source[(y * 640 + x) as usize]);
                        assert_eq!(source_point(Section::Mission, sky, true, x, y), Some((x, y)));
                    }
                }
            }
            assert_ne!(frame[160 * 640 + 20], 0x00060e20);
            assert_eq!(source_point(Section::Mission, sky, true, 20, 160), None);
        }
    }

    #[test]
    fn precinct_map_buttons_keep_their_width_and_clear_start() {
        let prev = map_button_display(Mode::PrecinctAssault, false);
        let next = map_button_display(Mode::PrecinctAssault, true);
        assert_eq!(prev, (260, 295, 64, 24));
        assert_eq!(next, (350, 295, 64, 24));
        assert!(next.0 + next.2 <= 420);
        for (rect, forward) in [(prev, false), (next, true)] {
            assert_eq!(map_button_at_mode(Mode::PrecinctAssault, rect.0, rect.1), Some(forward));
            assert_eq!(map_button_at_mode(Mode::PrecinctAssault, rect.0 + rect.2 - 1, rect.1 + rect.3 - 1), Some(forward));
        }
        assert_eq!(map_button_at_mode(Mode::PrecinctAssault, 420, 300), None);
    }

    #[test]
    fn map_navigation_hit_areas_do_not_overlap_difficulty() {
        for (rect, forward) in [(MAP_PREV, false), (MAP_NEXT, true)] {
            assert_eq!(map_button_at(rect.0, rect.1), Some(forward));
            assert_eq!(map_button_at(rect.0 + rect.2 - 1, rect.1 + rect.3 - 1), Some(forward));
            assert!(!in_rect(DIFFICULTY_DEST, rect.0, rect.1));
        }
        assert_eq!(map_button_at(MAP_PREV.0 + MAP_PREV.2, MAP_PREV.1), None);
    }

    #[test]
    fn selected_map_number_tracks_the_active_mode() {
        let mut progress = Progress::decode(&[0; 19]).unwrap();
        let mut first = vec![0; 640 * 480];
        draw_map_selection(&mut first, &progress);
        progress.precinct_map = Some(3);
        let mut fourth = vec![0; 640 * 480];
        draw_map_selection(&mut fourth, &progress);
        assert_ne!(first, fourth);
        progress.mode = Mode::CrimeWar;
        progress.crime_selected = Some(3);
        let mut crime = vec![0; 640 * 480];
        draw_map_selection(&mut crime, &progress);
        assert_ne!(fourth, crime); // The two modes use different button positions.
    }

    #[test]
    fn difficulty_moves_with_its_input_and_focus() {
        for sky in [false, true] {
            for rect in [(3, 453, 12, 20), (83, 453, 12, 20)] {
                let shown = display_rect(Section::Mission, sky, true, rect).unwrap();
                let x = shown.0 + shown.2 / 2;
                let y = shown.1 + shown.3 / 2;
                assert_eq!(source_point(Section::Mission, sky, true, x, y), Some((rect.0 + rect.2 / 2, rect.1 + rect.3 / 2)));
                assert!(display_rect(Section::Loadout, sky, true, rect).is_none());
            }
        }
    }

    #[test]
    fn loadout_masks_cover_both_selectors_symmetrically() {
        for y in 448..480 {
            for x in 0..100 {
                assert!(!visible(Section::Loadout, false, x, y));
                assert!(!visible(Section::Loadout, false, x + 320, y));
            }
            // the masks stop at the selectors' right edges (x = 100 and x = 426)
            assert!(visible(Section::Loadout, false, 100, y));
            assert!(visible(Section::Loadout, false, 426, y));
        }
        for y in DIFFICULTY_2_SOURCE.1..DIFFICULTY_2_SOURCE.1 + DIFFICULTY_2_SOURCE.3 {
            for x in DIFFICULTY_2_SOURCE.0..DIFFICULTY_2_SOURCE.0 + DIFFICULTY_2_SOURCE.2 {
                assert!(!visible(Section::Loadout, false, x, y));
                assert!(visible(Section::Mission, true, x, y));
            }
        }
    }

    #[test]
    fn second_player_difficulty_moves_without_hiding_sky_captain() {
        for x in [329, 409] {
            let rect = (x, 453, 12, 20);
            let shown = display_rect(Section::Mission, false, false, rect).unwrap();
            let point = (shown.0 + shown.2 / 2, shown.1 + shown.3 / 2);
            assert_eq!(source_point(Section::Mission, false, false, point.0, point.1), Some((x + 6, 463)));
            assert!(display_rect(Section::Loadout, false, false, rect).is_none());
        }
        assert_eq!(source_point(Section::Mission, true, true, 330, 463), Some((330, 463)));
        assert!(MAP_PREV.0 + MAP_PREV.2 <= 320 && MAP_NEXT.0 + MAP_NEXT.2 <= 320);
        let source = vec![0x00123456; 640 * 480];
        let frame = compose_with_hint(&source, Section::Mission, true, true, 0).unwrap();
        assert_eq!(frame[335 * 640 + 400], source[335 * 640 + 400]);
    }

    #[test]
    fn mission_sidebar_only_shows_current_mode() {
        let mut progress = Progress::decode(&[0; 19]).unwrap();
        let precinct = background_for_section(&progress, Section::Mission);
        progress.mode = Mode::CrimeWar;
        let crime = background_for_section(&progress, Section::Mission);
        let classic = background_for_section(&progress, Section::Classic);
        assert_ne!(precinct, crime);
        assert_eq!(crime[(130 * WIDTH + 848) as usize], precinct[(130 * WIDTH + 848) as usize]);
        assert_ne!(classic[(130 * WIDTH + 848) as usize], crime[(130 * WIDTH + 848) as usize]);
    }

    #[test]
    fn centered_panels_map_input_and_focus_back_to_game_coordinates() {
        for (section, sky, rect) in [
            (Section::Settings, false, (74, 236, 160, 18)),
            (Section::Loadout, true, (100, 350, 20, 20)),
            (Section::Loadout, false, (450, 350, 20, 20)),
        ] {
            let (x, y, w, h) = display_rect(section, sky, sky, rect).unwrap();
            let (sx, sy) = source_point(section, sky, sky, x + w / 2, y + h / 2).unwrap();
            assert!(sx >= rect.0 && sx < rect.0 + rect.2);
            assert!(sy >= rect.1 && sy < rect.1 + rect.3);
            assert_eq!(source_point(section, sky, sky, 10, 40), None);
        }
    }

    #[test]
    fn single_player_loadout_excludes_cropped_right_panel() {
        let right = (450, 350, 20, 20);
        assert!(display_rect(Section::Loadout, false, true, right).is_none());
        assert!(display_rect(Section::Loadout, false, false, right).is_some());
        assert_eq!(source_point(Section::Loadout, false, true, 31, 200), None);
    }

    #[test]
    fn sky_captain_moves_to_mission_without_hiding_player_two_loadout() {
        for x in [320, 335, 420, 639] {
            assert!(visible(Section::Mission, true, x, 470));
            assert!(!visible(Section::Loadout, true, x, 470));
            assert!(!visible(Section::Mission, false, x, 470));
            assert_eq!(visible(Section::Loadout, false, x, 470), !in_rect(DIFFICULTY_2_MASK, x, 470));
            assert!(visible(Section::Classic, true, x, 470));
        }
        let arrow = (328, 455, 12, 20);
        assert!(item_visible(Section::Mission, true, arrow));
        assert!(!item_visible(Section::Loadout, true, arrow));
        assert!(!item_visible(Section::Loadout, false, arrow));
        assert!(display_rect(Section::Mission, false, false, arrow).is_some());
        let source = vec![0x00123456; 640 * 480];
        let mission = compose(&source, Section::Mission, true, true).unwrap();
        let loadout = compose(&source, Section::Loadout, true, true).unwrap();
        assert_eq!(mission[400 * 640 + 400], source[400 * 640 + 400]);
        assert_ne!(loadout[400 * 640 + 400], source[400 * 640 + 400]);
    }

    #[test]
    fn stats_screen_is_read_only_and_displays_recorded_values() {
        assert!(!visible(Section::Stats, false, 484, 303));
        assert!(display_rect(Section::Stats, false, false, (100, 100, 20, 20)).is_none());
        let source = vec![0; 640 * 480];
        let mut progress = Progress::decode(&[0; 19]).unwrap();
        let mut unknown = compose_with_hint(&source, Section::Stats, false, false, 0).unwrap();
        draw_stats(&mut unknown, &progress, StatsPage::CrimeWar);
        progress.mission_wins = 3;
        progress.recorded_difficulties = Some(2);
        let mut recorded = compose_with_hint(&source, Section::Stats, false, false, 0).unwrap();
        draw_stats(&mut recorded, &progress, StatsPage::CrimeWar);
        assert_ne!(unknown, recorded);
        let mut precinct = compose_with_hint(&source, Section::Stats, false, false, 0).unwrap();
        draw_stats(&mut precinct, &progress, StatsPage::PrecinctAssault);
        assert_ne!(unknown, precinct);
        assert_eq!(stats_page_at(72, 58), Some(StatsPage::General));
        assert_eq!(stats_page_at(240, 83), Some(StatsPage::CrimeWar));
        assert_eq!(stats_page_at(432, 83), Some(StatsPage::PrecinctAssault));
        assert_eq!(stats_page_at(437, 83), Some(StatsPage::Achievements));
        assert_eq!(stats_page_at(568, 83), None);
        assert_eq!(stats_page_at(240, 84), None);
    }

    #[test]
    fn stats_controls_share_geometry_for_drawing_and_input() {
        for (rect, forward) in [(STATS_PREV, false), (STATS_NEXT, true)] {
            assert_eq!(stats_nav_at(rect.0, rect.1), Some(forward));
            assert_eq!(stats_nav_at(rect.0 + rect.2 - 1, rect.1 + rect.3 - 1), Some(forward));
            assert!(rect.0 + rect.2 <= 592 && rect.1 + rect.3 <= 419);
        }
        assert_eq!(stats_nav_at(STATS_PREV.0 + STATS_PREV.2, STATS_PREV.1), None);
        assert_eq!(stats_page_at(STATS_CRIME.0, STATS_CRIME.1), Some(StatsPage::CrimeWar));
        assert_eq!(stats_page_at(STATS_PRECINCT.0, STATS_PRECINCT.1), Some(StatsPage::PrecinctAssault));
        let source = vec![0; 640 * 480];
        let progress = Progress::decode(&[0; 19]).unwrap();
        let mut with_nav = compose_with_hint(&source, Section::Stats, false, false, 0).unwrap();
        draw_stats(&mut with_nav, &progress, StatsPage::CrimeWar);
        assert_ne!(with_nav[(STATS_PREV.1 + 12) as usize * 640 + STATS_PREV.0 as usize + 2], 0x000a192f);
    }

    #[test]
    fn help_button_is_above_quit_and_uses_shell_hit_bounds() {
        assert!(HELP_SHELL.1 + HELP_SHELL.3 <= QUIT_SHELL.1);
        assert!(HELP_SHELL.0 >= 840 && HELP_SHELL.0 + HELP_SHELL.2 <= WIDTH as i32);
        for section in Section::ALL {
            assert_eq!(help_at(section, HELP_SHELL.0, HELP_SHELL.1), section != Section::Classic);
            assert_eq!(help_at(section, HELP_SHELL.0 + HELP_SHELL.2 - 1, HELP_SHELL.1 + HELP_SHELL.3 - 1), section != Section::Classic);
            assert!(!help_at(section, HELP_SHELL.0, HELP_SHELL.1 + HELP_SHELL.3));
        }
    }

    #[test]
    fn quit_pill_stays_selected_for_focus_or_confirmation() {
        assert!(!quit_selected(false, false));
        assert!(quit_selected(true, false));
        assert!(quit_selected(false, true));
        assert!(quit_selected(true, true));
    }

    #[test]
    fn quit_pill_is_in_the_bottom_right_of_every_view_but_classic() {
        assert!(QUIT_SHELL.0 >= 840 && QUIT_SHELL.0 + QUIT_SHELL.2 <= WIDTH as i32);
        assert!(QUIT_SHELL.1 + QUIT_SHELL.3 <= HEIGHT as i32);
        for section in Section::ALL {
            let hit = quit_at(section, QUIT_SHELL.0, QUIT_SHELL.1)
                && quit_at(section, QUIT_SHELL.0 + QUIT_SHELL.2 - 1, QUIT_SHELL.1 + QUIT_SHELL.3 - 1);
            assert_eq!(hit, section != Section::Classic);
            assert!(!quit_at(section, QUIT_SHELL.0 - 1, QUIT_SHELL.1));
        }
        let progress = Progress::decode(&[0; 19]).unwrap();
        let with = background_for_section(&progress, Section::Loadout);
        let classic = background_for_section(&progress, Section::Classic);
        let at = (QUIT_SHELL.1 as usize + 13) * WIDTH as usize + QUIT_SHELL.0 as usize + 4;
        assert_ne!(with[at], classic[at]);
    }

    #[test]
    fn background_has_expected_size_and_panels() {
        let pixels = background(&Progress::decode(&[0; 19]).unwrap());
        assert_eq!(pixels.len(), (WIDTH * HEIGHT) as usize);
        assert_ne!(pixels[(24 * WIDTH + 8) as usize], pixels[0]);
    }

    #[test]
    fn decodes_progress_and_rejects_invalid_indices() {
        assert_eq!(Progress::decode(&[0; 18]), None);
        let mut bytes = [0; 19];
        bytes[0] = 3;
        bytes[1] = 4;
        bytes[2] = 8;
        bytes[3] = 1;
        bytes[10] = 10;
        bytes[16] = 5;
        assert_eq!(Progress::decode(&bytes), Some(Progress {
            mode: Mode::CrimeWar,
            sky_captain: false,
            single_player: false,
            recorded_wins: 0,
            recorded_difficulties: None,
            mission_wins: 0,
            mission_losses: 0,
            crime_war: 8,
            crime_selected: Some(4),
            precinct_map: Some(3),
            precinct_level: Some(10),
            precinct_selected: Some(5),
            precinct_wins: 0,
            precinct_losses: 0,
            precinct_difficulties: 0,
        }));
        bytes[0] = 6;
        bytes[3] = 2;
        let state = Progress::decode(&bytes).unwrap();
        assert_eq!(state.mode, Mode::Unknown);
        assert_eq!(state.precinct_map, None);
        assert_eq!(state.precinct_level, None);
        assert_eq!(state.precinct_selected, None);
        bytes[0] = 3;
        bytes[1] = 8;
        bytes[10] = 11;
        bytes[16] = 10;
        let state = Progress::decode(&bytes).unwrap();
        assert_eq!(state.crime_selected, None);
        assert_eq!(state.precinct_level, None);
        assert_eq!(state.precinct_selected, None);
    }

    #[test]
    fn progress_changes_are_visible_in_rendered_panels() {
        let mut bytes = [0; 19];
        let first = background(&Progress::decode(&bytes).unwrap());
        bytes[2] = 8;
        bytes[3] = 1;
        bytes[7] = 10;
        let complete = background(&Progress::decode(&bytes).unwrap());
        assert_ne!(first, complete);
    }

    #[test]
    fn drawing_clips_to_canvas() {
        let mut canvas = Canvas::new();
        canvas.rect(WIDTH - 1, HEIGHT - 1, 10, 10, 123);
        assert_eq!(canvas.pixels.last(), Some(&123));
        assert_eq!(canvas.pixels.iter().filter(|&&p| p == 123).count(), 1);
    }
}
