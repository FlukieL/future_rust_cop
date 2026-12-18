//! Persistent global statistics and achievement notifications.
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;
use crate::rt::{call_original, Cpu, ESP};
use crate::ver::Us;

pub const FILE: &str = "achievements.json";
pub const TEMP: &str = "achievements.tmp";
const VERSION: u32 = 1;
pub const ROBOT_DEATH: Us = Us(0x447610);
pub const UNIT_REMOVED: Us = Us(0x44f120);
pub const SKY_CAPTAIN_UPDATE: Us = Us(0x420700);
const PLAYERS: Us = Us(0x511fd0);
const GAME_STATE: Us = Us(0x511fb8);
const GAME_RECORD: Us = Us(0x511f80);
const DESTROYED: u32 = 0x0100_0000;

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stats {
    version: u32,
    pub deaths: u64,
    pub precinct_deaths: u64,
    pub transforms: u64,
    #[serde(default)]
    pub precinct_robot_kills: u64,
    /// Historical combined total recorded before kill types were separated.
    #[serde(default)]
    pub enemy_kills: u64,
    #[serde(default)]
    pub enemy_unit_kills: u64,
    #[serde(default)]
    pub sky_captain_kills: u64,
    /// Horizontal distance in 1/4096 game-world units.
    #[serde(default)]
    pub distance_fixed: u64,
    pub live_again: bool,
    #[serde(default)]
    pub first_assignment: bool,
    #[serde(default)]
    pub campaign_veteran: bool,
    #[serde(default)]
    pub precinct_challenger: bool,
    #[serde(default)]
    pub precinct_commander: bool,
    #[serde(default)]
    pub one_for_each_year: bool,
}

impl Stats {
    fn new() -> Self {
        Self { version: VERSION, ..Self::default() }
    }

    /// Credited kills counted toward One For Each Year.
    pub fn achievement_kills(&self) -> u64 {
        self.enemy_kills.saturating_add(self.enemy_unit_kills)
            .saturating_add(self.sky_captain_kills).saturating_add(self.precinct_robot_kills)
    }

    fn record_death(&mut self, precinct: bool) -> bool {
        self.deaths = self.deaths.saturating_add(1);
        if precinct {
            self.precinct_deaths = self.precinct_deaths.saturating_add(1);
        }
        if !self.live_again && self.precinct_deaths >= 5 {
            self.live_again = true;
            return true;
        }
        false
    }
}

struct Tracker {
    stats: Stats,
    writable: bool,
    pending: VecDeque<&'static str>,
    current: Option<(&'static str, Instant)>,
    dirty: bool,
    last_save: Instant,
}

impl Tracker {
    fn load(dir: &Path) -> Self {
        let (stats, writable) = match std::fs::read(dir.join(FILE)) {
            Ok(bytes) => match serde_json::from_slice::<Stats>(&bytes) {
                Ok(stats) if stats.version == VERSION => (stats, true),
                _ => (Stats::new(), false),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (Stats::new(), true),
            Err(_) => (Stats::new(), false),
        };
        Self { stats, writable, pending: VecDeque::new(), current: None, dirty: false, last_save: Instant::now() }
    }

    fn save(&self, dir: &Path) -> std::io::Result<()> {
        let bytes = serde_json::to_vec_pretty(&self.stats).map_err(std::io::Error::other)?;
        std::fs::write(dir.join(TEMP), bytes)?;
        std::fs::rename(dir.join(TEMP), dir.join(FILE))
    }

    fn flush(&mut self, dir: &Path) {
        if self.writable && self.dirty {
            match self.save(dir) {
                Ok(()) => { self.dirty = false; self.last_save = Instant::now(); }
                Err(e) => super::log!("achievements: could not save {FILE}: {e}"),
            }
        }
    }

    fn death(&mut self, dir: &Path, precinct: bool) {
        if !self.writable { return; }
        let previous = self.stats.clone();
        let unlocked = self.stats.record_death(precinct);
        if let Err(e) = self.save(dir) {
            self.stats = previous;
            super::log!("achievements: could not save {FILE}: {e}");
        } else {
            self.dirty = false;
            self.last_save = Instant::now();
            if unlocked {
                self.pending.push_back("I LIVE AGAIN");
            }
        }
    }

    /// Advance the toast queue, reporting whether a notification just started.
    fn advance_toast(&mut self, now: Instant) -> (Option<(&'static str, f32)>, bool) {
        if self.current.is_some_and(|(_, start)| now.saturating_duration_since(start).as_secs_f32() >= 4.0) {
            self.current = None;
        }
        let mut started = false;
        if self.current.is_none() {
            if let Some(name) = self.pending.pop_front() {
                self.current = Some((name, now));
                started = true;
            }
        }
        (self.current.map(|(name, start)| (name, now.saturating_duration_since(start).as_secs_f32())), started)
    }

    fn transform(&mut self, dir: &Path) {
        if !self.writable { return; }
        let previous = self.stats.transforms;
        self.stats.transforms = previous.saturating_add(1);
        if let Err(e) = self.save(dir) {
            self.stats.transforms = previous;
            super::log!("achievements: could not save {FILE}: {e}");
        } else {
            self.dirty = false;
            self.last_save = Instant::now();
        }
    }
}

/// Evaluate verified records and persist newly unlocked achievements before displaying toasts.
fn unlock_progress(stats: &mut Stats, progress: &super::progress_stats::Stats) -> Vec<&'static str> {
    let mut unlocked = Vec::new();
    let kills = stats.achievement_kills();
    for (flag, eligible, name) in [
        (&mut stats.first_assignment, progress.recorded_wins > 0, "FIRST ASSIGNMENT"),
        (&mut stats.campaign_veteran, (0..8).all(|i| progress.difficulty_mask(i).is_some()), "CAMPAIGN VETERAN"),
        (&mut stats.precinct_challenger, progress.precinct_wins.iter().any(|&wins| wins > 0), "PRECINCT CHALLENGER"),
        (&mut stats.precinct_commander, progress.precinct_completed_maps != 0, "PRECINCT COMMANDER"),
        (&mut stats.one_for_each_year, kills >= 2098, "ONE FOR EACH YEAR"),
    ] {
        if eligible && !*flag {
            *flag = true;
            unlocked.push(name);
        }
    }
    unlocked
}

pub fn sync_progress() {
    let Some(dir) = super::game_dir_set() else { return };
    let progress = super::progress_stats::snapshot();
    let Some(t) = tracker() else { return };
    let mut t = t.lock().unwrap_or_else(|e| e.into_inner());
    if !t.writable { return; }
    let previous = t.stats.clone();
    let unlocked = unlock_progress(&mut t.stats, &progress);
    if unlocked.is_empty() { return; }
    if let Err(e) = t.save(dir) {
        t.stats = previous;
        super::log!("achievements: could not save {FILE}: {e}");
    } else {
        t.dirty = false;
        t.last_save = Instant::now();
        t.pending.extend(unlocked);
    }
}

static TRACKER: OnceLock<Mutex<Tracker>> = OnceLock::new();

fn tracker() -> Option<&'static Mutex<Tracker>> {
    let dir = super::game_dir_set()?;
    Some(TRACKER.get_or_init(|| Mutex::new(Tracker::load(dir))))
}

pub fn snapshot() -> Option<Stats> {
    let t = tracker()?.lock().unwrap_or_else(|e| e.into_inner());
    t.writable.then(|| t.stats.clone())
}

fn local_player(actor: u32) -> bool {
    actor != 0 && (0..2).any(|p| {
        super::mem().rd32(PLAYERS.at() + 4 * p as u32) == actor && super::rumble::local(p)
    })
}

/// One wrapping 16-bit increment, without interpreting a reset as thousands of kills.
fn credited_increment(before: u16, after: u16) -> u64 {
    u64::from(after == before.wrapping_add(1))
}

/// Snapshot local player counters together with their actor/data identity.
fn local_credits(offsets: &[u32]) -> Vec<(usize, u32, u32, Vec<u16>)> {
    let m = super::mem();
    (0..2).filter_map(|p| {
        let actor = m.rd32(PLAYERS.at() + 4 * p as u32);
        if actor == 0 || !super::rumble::local(p) { return None; }
        let data = m.rd32(actor + 0xac);
        if data == 0 { return None; }
        Some((p, actor, data, offsets.iter().map(|&offset| m.rd16(data + offset)).collect()))
    }).collect()
}

fn credited_kills(before: Vec<(usize, u32, u32, Vec<u16>)>, offsets: &[u32]) -> u64 {
    let m = super::mem();
    before.into_iter().map(|(p, actor, data, values)| {
        if m.rd32(PLAYERS.at() + 4 * p as u32) != actor || m.rd32(actor + 0xac) != data { return 0; }
        offsets.iter().zip(values).map(|(&offset, old)| credited_increment(old, m.rd16(data + offset))).sum::<u64>()
    }).sum()
}

fn precinct_active() -> bool {
    let m = super::mem();
    let game = m.rd32(GAME_RECORD.at());
    super::fps::own_frame() && game != 0 && m.rd32(GAME_STATE.at()) == 4 && m.rd32(game + 0x5c) == 1
}

#[derive(Clone, Copy)]
enum EnemyKillKind {
    Unit,
    SkyCaptain,
}

fn record_enemy_kills(kind: EnemyKillKind, kills: u64) {
    if kills == 0 { return; }
    if let (Some(dir), Some(t)) = (super::game_dir_set(), tracker()) {
        let mut t = t.lock().unwrap_or_else(|e| e.into_inner());
        if t.writable {
            let total = match kind {
                EnemyKillKind::Unit => &mut t.stats.enemy_unit_kills,
                EnemyKillKind::SkyCaptain => &mut t.stats.sky_captain_kills,
            };
            *total = total.saturating_add(kills);
            t.dirty = true;
            t.flush(dir);
        }
    }
}

/// The game credits opposing teams when one of its tracked units is removed.
pub fn unit_removed(c: &mut Cpu) {
    const OFFSETS: &[u32] = &[0, 4, 8, 12];
    let before = if precinct_active() { local_credits(OFFSETS) } else { Vec::new() };
    call_original(c, UNIT_REMOVED.at());
    record_enemy_kills(EnemyKillKind::Unit, credited_kills(before, OFFSETS));
}

/// Sky Captain's update credits the local player's robot-kill counter on defeat.
pub fn sky_captain_update(c: &mut Cpu) {
    const OFFSETS: &[u32] = &[0x14];
    let actor = super::mem().rd32(c.r[ESP] + 8);
    let before = if precinct_active() && actor != 0 && super::mem().rd8(actor + 0x16) == 0x25 {
        local_credits(OFFSETS)
    } else { Vec::new() };
    call_original(c, SKY_CAPTAIN_UPDATE.at());
    record_enemy_kills(EnemyKillKind::SkyCaptain, credited_kills(before, OFFSETS));
}

/// The game's robot-death routine calls actor_destroy once per life, including drowning.
pub fn robot_death(c: &mut Cpu) {
    let m = super::mem();
    let actor = m.rd32(c.r[ESP] + 4);
    let game = m.rd32(GAME_RECORD.at());
    let eligible = super::fps::own_frame() && actor != 0 && game != 0 && m.rd32(GAME_STATE.at()) == 4
        && local_player(actor) && m.rd32(actor + 0x24) & DESTROYED == 0;
    let precinct = eligible && m.rd32(game + 0x5c) == 1;
    // The game's robot-death routine credits +0x14 of the local killer's robot data.
    let credit = if game != 0 && m.rd32(game + 0x5c) == 1 && m.rd32(GAME_STATE.at()) == 4 && super::fps::own_frame() {
        (0..2).filter_map(|p| {
            let player = m.rd32(PLAYERS.at() + 4 * p as u32);
            if player == 0 || player == actor || !super::rumble::local(p) { return None; }
            let data = m.rd32(player + 0xac);
            (data != 0).then(|| (p, player, data, m.rd16(data + 0x14)))
        }).collect::<Vec<_>>()
    } else { Vec::new() };
    call_original(c, ROBOT_DEATH.at());
    let kills = credit.into_iter().filter(|&(p, player, data, before)| {
        m.rd32(PLAYERS.at() + 4 * p as u32) == player
            && m.rd32(player + 0xac) == data
            && m.rd16(data + 0x14) == before.wrapping_add(1)
    }).count() as u64;
    if kills != 0 {
        if let (Some(dir), Some(t)) = (super::game_dir_set(), tracker()) {
            let mut t = t.lock().unwrap_or_else(|e| e.into_inner());
            if t.writable {
                t.stats.precinct_robot_kills = t.stats.precinct_robot_kills.saturating_add(kills);
                t.dirty = true;
                t.flush(dir);
            }
        }
    }
    if eligible && m.rd32(actor + 0x24) & DESTROYED != 0 {
        if let (Some(dir), Some(t)) = (super::game_dir_set(), tracker()) {
            t.lock().unwrap_or_else(|e| e.into_inner()).death(dir, precinct);
        }
    }
}

/// Is this a new hostile combat-unit death credited to a local player?
fn crime_war_kill_matches(kind: u8, health: i16, dead: bool, victim_team: u8, player_team: u8, attacker_id: u16, player_id: u16) -> bool {
    kind == 26 && health < 0 && !dead && victim_team != player_team && attacker_id == player_id
}

/// Capture the lethal attacker before the game destroys a Crime War combat actor.
pub fn crime_war_kill_candidate(actor: u32, was_dead: bool) -> bool {
    let m = super::mem();
    let game = m.rd32(GAME_RECORD.at());
    if actor == 0 || was_dead || game == 0 || !super::fps::own_frame()
        || m.rd32(GAME_STATE.at()) != 4 || m.rd32(game + 0x5c) != 0
        || m.rd8(Us(0x511e00).at() + 3) != 1
        || m.rd8(actor + 0x16) != 26 || (m.rd16(actor + 0x1c) as i16) >= 0 {
        return false;
    }
    let handle = m.rd32(actor + 0x8c) & 0x3fff_ffff;
    if handle == 0 { return false; }
    let mut node = m.rd32(Us(0x50e400).at());
    for _ in 0..65536 {
        if node == 0 { return false; }
        if m.rd32(node + 8) == handle {
            let attacker = m.rd16(node + 0x14) & 0x3fff;
            return (0..2).any(|p| {
                let player = m.rd32(PLAYERS.at() + 4 * p as u32);
                player != 0 && player != actor && super::rumble::local(p)
                    && crime_war_kill_matches(m.rd8(actor + 0x16), m.rd16(actor + 0x1c) as i16,
                        was_dead, m.rd8(actor + 0x18), m.rd8(player + 0x18), attacker, m.rd16(player + 0x14))
            });
        }
        node = m.rd32(node);
    }
    false
}

/// Record a confirmed Crime War combat-unit destruction.
pub fn record_crime_war_unit_kill() {
    record_enemy_kills(EnemyKillKind::Unit, 1);
}

/// Horizontal movement in fixed-point world coordinates. Large jumps are excluded.
fn movement(before: [i32; 2], after: [i32; 2]) -> u64 {
    let dx = i64::from(after[0]) - i64::from(before[0]);
    let dz = i64::from(after[1]) - i64::from(before[1]);
    let distance = (dx as f64).hypot(dz as f64);
    if distance > 64.0 * 4096.0 { 0 } else { distance.round() as u64 }
}

/// Record displacement within a single real physics update, not between respawns.
pub fn travel(actor: u32, before: [i32; 2], after: [i32; 2]) {
    if !super::fps::own_frame() || super::mem().rd32(GAME_STATE.at()) != 4 || !local_player(actor) { return; }
    let distance = movement(before, after);
    if distance == 0 { return; }
    if let (Some(dir), Some(t)) = (super::game_dir_set(), tracker()) {
        let mut t = t.lock().unwrap_or_else(|e| e.into_inner());
        if t.writable {
            t.stats.distance_fixed = t.stats.distance_fixed.saturating_add(distance);
            t.dirty = true;
            if t.last_save.elapsed().as_secs() >= 5 { t.flush(dir); }
        }
    }
}

/// Save accumulated movement at the end of a mission.
pub fn flush() {
    if let (Some(dir), Some(t)) = (super::game_dir_set(), tracker()) {
        t.lock().unwrap_or_else(|e| e.into_inner()).flush(dir);
    }
}

/// Count a transformation beginning, not every frame of its animation.
pub fn transform(actor: u32, before: i8, after: i8) {
    if !super::fps::own_frame() || before != 0 || after == 0 || super::mem().rd32(GAME_STATE.at()) != 4 || !local_player(actor) {
        return;
    }
    if let (Some(dir), Some(t)) = (super::game_dir_set(), tracker()) {
        t.lock().unwrap_or_else(|e| e.into_inner()).transform(dir);
    }
}

/// Return a toast for four seconds, displaying queued unlocks in order.
pub fn toast() -> Option<(&'static str, f32)> {
    sync_progress();
    let mut t = tracker()?.lock().unwrap_or_else(|e| e.into_inner());
    let (current, started) = t.advance_toast(Instant::now());
    drop(t);
    if started {
        super::dsound::achievement_sound();
    }
    current
}

/// Draw an opaque notification independently of the dialog overlay.
pub fn toast_pixels(name: &str) -> Vec<u32> {
    const W: usize = 480;
    const H: usize = 108;
    let mut pixels = vec![0xff09_1427; W * H];
    for y in 0..H {
        for x in 0..W {
            if x < 3 || x >= W - 3 || y < 3 || y >= H - 3 {
                pixels[y * W + x] = 0xff1b_4766;
            } else if y < 8 {
                pixels[y * W + x] = 0xff0b_9bd0;
            }
        }
    }
    let theme = &super::alternative_menu::theme::text;
    theme(&mut pixels, W, H, (20, 15, 440, 32), "ACHIEVEMENT UNLOCKED", 0x009b_dfff, 19, false);
    theme(&mut pixels, W, H, (20, 51, 440, 40), name, 0x00e8_f1ff, 24, false);
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn precinct_deaths_unlock_once_and_ignore_other_modes() {
        let mut stats = Stats::new();
        for _ in 0..7 { assert!(!stats.record_death(false)); }
        for _ in 0..4 { assert!(!stats.record_death(true)); }
        assert!(stats.record_death(true));
        assert!(!stats.record_death(true));
        assert_eq!(stats.deaths, 13);
        assert_eq!(stats.precinct_deaths, 6);
        assert!(stats.live_again);
    }

    #[test]
    fn kill_milestone_uses_all_nonoverlapping_credited_counters_and_unlocks_once() {
        let mut stats = Stats::new();
        let progress = super::super::progress_stats::Stats::default();
        stats.enemy_kills = 2000;
        stats.enemy_unit_kills = 95;
        stats.sky_captain_kills = 1;
        stats.precinct_robot_kills = 1;
        assert!(unlock_progress(&mut stats, &progress).is_empty());
        stats.precinct_robot_kills += 1;
        assert_eq!(unlock_progress(&mut stats, &progress), vec!["ONE FOR EACH YEAR"]);
        assert!(stats.one_for_each_year);
        assert!(unlock_progress(&mut stats, &progress).is_empty());
    }

    #[test]
    fn result_achievements_require_verified_records_and_unlock_once() {
        let mut stats = Stats::new();
        let mut progress: super::super::progress_stats::Stats = serde_json::from_str(
            r#"{"version":1,"crime_war_difficulties":[1,1,1,1,1,1,1,0],"recorded_wins":7}"#
        ).unwrap();
        assert_eq!(unlock_progress(&mut stats, &progress), vec!["FIRST ASSIGNMENT"]);
        assert!(!stats.campaign_veteran);
        assert!(!stats.precinct_challenger);
        assert!(!stats.precinct_commander);

        progress = serde_json::from_str(
            r#"{"version":1,"crime_war_difficulties":[1,1,1,1,1,1,1,2],"recorded_wins":8,"precinct_wins":[1,0,0,0,0,0],"precinct_completed_maps":1}"#
        ).unwrap();
        assert_eq!(unlock_progress(&mut stats, &progress),
            vec!["CAMPAIGN VETERAN", "PRECINCT CHALLENGER", "PRECINCT COMMANDER"]);
        assert!(unlock_progress(&mut stats, &progress).is_empty());
        let restored: Stats = serde_json::from_slice(&serde_json::to_vec(&stats).unwrap()).unwrap();
        assert!(restored.first_assignment && restored.campaign_veteran);
        assert!(restored.precinct_challenger && restored.precinct_commander);
    }

    #[test]
    fn credit_counter_increment_handles_wraparound_and_resets() {
        assert_eq!(credited_increment(0, 1), 1);
        assert_eq!(credited_increment(u16::MAX, 0), 1);
        assert_eq!(credited_increment(4, 4), 0);
        assert_eq!(credited_increment(100, 0), 0);
    }

    #[test]
    fn crime_war_kills_require_a_hostile_credited_combat_unit() {
        assert!(crime_war_kill_matches(26, -1, false, 2, 1, 42, 42));
        assert!(!crime_war_kill_matches(25, -1, false, 2, 1, 42, 42));
        assert!(!crime_war_kill_matches(26, 0, false, 2, 1, 42, 42));
        assert!(!crime_war_kill_matches(26, -1, true, 2, 1, 42, 42));
        assert!(!crime_war_kill_matches(26, -1, false, 1, 1, 42, 42));
        assert!(!crime_war_kill_matches(26, -1, false, 2, 1, 41, 42));
    }

    #[test]
    fn movement_is_horizontal_and_rejects_large_jumps() {
        assert_eq!(movement([0, 0], [3 * 4096, 4 * 4096]), 5 * 4096);
        assert_eq!(movement([0, 0], [65 * 4096, 0]), 0);
        assert_eq!(movement([i32::MIN, 0], [i32::MAX, 0]), 0);
    }

    #[test]
    fn older_statistics_load_with_new_counters_defaulted() {
        let json = br#"{"version":1,"deaths":6,"precinct_deaths":5,"transforms":2,"live_again":true}"#;
        let stats: Stats = serde_json::from_slice(json).unwrap();
        assert!(stats.live_again);
        assert_eq!(stats.deaths, 6);
        assert_eq!(stats.precinct_robot_kills, 0);
        assert_eq!(stats.enemy_unit_kills, 0);
        assert_eq!(stats.sky_captain_kills, 0);
        assert_eq!(stats.distance_fixed, 0);
    }

    #[test]
    fn toast_queue_starts_each_notification_once() {
        let now = Instant::now();
        let mut t = Tracker {
            stats: Stats::new(), writable: true,
            pending: VecDeque::from(["FIRST", "SECOND"]), current: None,
            dirty: false, last_save: now,
        };
        assert_eq!(t.advance_toast(now), (Some(("FIRST", 0.0)), true));
        assert_eq!(t.advance_toast(now + std::time::Duration::from_secs(1)), (Some(("FIRST", 1.0)), false));
        assert_eq!(t.advance_toast(now + std::time::Duration::from_secs(4)), (Some(("SECOND", 0.0)), true));
        assert_eq!(t.advance_toast(now + std::time::Duration::from_secs(8)), (None, false));
    }

    #[test]
    fn toast_artwork_is_opaque_and_contains_text() {
        let pixels = toast_pixels("I LIVE AGAIN");
        assert_eq!(pixels.len(), 480 * 108);
        assert!(pixels.iter().all(|p| p >> 24 == 255));
        assert!(pixels.iter().any(|&p| p != 0xff09_1427 && p != 0xff1b_4766 && p != 0xff0b_9bd0));
    }

    #[test]
    fn persistence_and_unsupported_file_protection() {
        let dir = std::env::temp_dir().join(format!("fcop-achievements-{}-{}", std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir(&dir).unwrap();
        let mut t = Tracker::load(&dir);
        for _ in 0..5 { t.death(&dir, true); }
        assert!(t.stats.live_again);
        assert_eq!(t.pending.len(), 1);
        t.death(&dir, true);
        assert_eq!(t.pending.len(), 1);
        assert_eq!(Tracker::load(&dir).stats.precinct_deaths, 6);
        t.stats.precinct_robot_kills = 3;
        t.stats.enemy_kills = 52;
        t.stats.enemy_unit_kills = 4;
        t.stats.sky_captain_kills = 2;
        t.stats.distance_fixed = 5 * 4096;
        t.dirty = true;
        t.flush(&dir);
        assert!(!t.dirty);
        let loaded = Tracker::load(&dir);
        assert_eq!(loaded.stats.precinct_robot_kills, 3);
        assert_eq!(loaded.stats.enemy_kills, 52);
        assert_eq!(loaded.stats.enemy_unit_kills, 4);
        assert_eq!(loaded.stats.sky_captain_kills, 2);
        assert_eq!(loaded.stats.distance_fixed, 5 * 4096);
        assert_eq!(loaded.stats.precinct_deaths, 6);
        assert!(loaded.stats.live_again);
        std::fs::write(dir.join(FILE), br#"{"version":999}"#).unwrap();
        let mut t = Tracker::load(&dir);
        t.death(&dir, true);
        assert_eq!(std::fs::read(dir.join(FILE)).unwrap(), br#"{"version":999}"#);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
