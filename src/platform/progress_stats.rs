//! Persistent statistics recorded independently of the game's save slots.
//!
//! Old saves contain no record of the difficulty of prior victories. Only wins observed
//! by this version of the program are recorded; unknown is not the same as a loss.
use crate::ver::Us;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::sync::atomic::{AtomicBool, Ordering};

pub const FILE: &str = "progress_stats.json";
pub const TEMP: &str = "progress_stats.tmp";
const VERSION: u32 = 1;
const MISSIONS: usize = 8;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Stats {
    version: u32,
    /// Each bit denotes a difficulty on which the corresponding mission was won.
    crime_war_difficulties: [u8; MISSIONS],
    pub recorded_wins: u64,
    /// Per-mission counters start when this field was introduced.
    #[serde(default)]
    pub mission_wins: [u64; MISSIONS],
    #[serde(default)]
    pub mission_losses: [u64; MISSIONS],
}

impl Default for Stats {
    fn default() -> Self {
        Self { version: VERSION, crime_war_difficulties: [0; MISSIONS], recorded_wins: 0, mission_wins: [0; MISSIONS], mission_losses: [0; MISSIONS] }
    }
}

impl Stats {
    pub fn difficulty_mask(&self, mission: usize) -> Option<u8> {
        self.crime_war_difficulties.get(mission).copied().filter(|&mask| mask != 0)
    }

    fn record(&mut self, outcome: Outcome) -> bool {
        if !outcome.confirmed_solo_crime_war_result() {
            return false;
        }
        let mission = outcome.mission as usize;
        if outcome.result == 0 {
            self.crime_war_difficulties[mission] |= 1 << outcome.difficulty;
            self.recorded_wins = self.recorded_wins.saturating_add(1);
            self.mission_wins[mission] = self.mission_wins[mission].saturating_add(1);
        } else {
            self.mission_losses[mission] = self.mission_losses[mission].saturating_add(1);
        }
        true
    }
}

#[derive(Clone, Copy, Debug)]
struct Outcome {
    mode: u8,
    mission: u8,
    difficulty: u32,
    result: u32,
    state: u32,
    players: u32,
    network: bool,
    first_part: bool,
}

impl Outcome {
    fn confirmed_solo_crime_war_result(self) -> bool {
        self.mode == 1 && self.mission < MISSIONS as u8 && self.difficulty < 4
            && self.result <= 1 && matches!(self.state, 0xb | 0xc)
            && self.players == 1 && !self.network && !self.first_part
    }
}

struct Tracker {
    stats: Stats,
    writable: bool,
}

impl Tracker {
    fn load(dir: &Path) -> Self {
        match std::fs::read(dir.join(FILE)) {
            Ok(bytes) => match serde_json::from_slice::<Stats>(&bytes) {
                Ok(stats) if stats.version == VERSION => Self { stats, writable: true },
                _ => {
                    super::log!("statistics: invalid or unsupported {FILE}; leaving it untouched");
                    Self { stats: Stats::default(), writable: false }
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Self { stats: Stats::default(), writable: true },
            Err(e) => {
                super::log!("statistics: cannot read {FILE}: {e}; leaving it untouched");
                Self { stats: Stats::default(), writable: false }
            }
        }
    }

    fn save(&self, dir: &Path) -> std::io::Result<()> {
        let bytes = serde_json::to_vec_pretty(&self.stats).map_err(std::io::Error::other)?;
        let temporary = dir.join(TEMP);
        std::fs::write(&temporary, bytes)?;
        std::fs::rename(&temporary, dir.join(FILE))
    }
}

static TRACKER: OnceLock<Mutex<Tracker>> = OnceLock::new();
static RAN_MISSION: AtomicBool = AtomicBool::new(false);

/// Mark a mission that actually entered its gameplay loop.
pub fn mission_started() {
    RAN_MISSION.store(true, Ordering::Relaxed);
}

fn tracker() -> &'static Mutex<Tracker> {
    TRACKER.get_or_init(|| Mutex::new(Tracker::load(super::game_dir())))
}

/// Snapshot for the menu. Previously completed missions remain unknown until recorded.
pub fn snapshot() -> Stats {
    tracker().lock().unwrap_or_else(|e| e.into_inner()).stats.clone()
}

/// Called once at the existing menu progress hook, before the original mutates the result.
pub fn record_result() {
    if !RAN_MISSION.swap(false, Ordering::Relaxed) {
        return;
    }
    let m = super::mem();
    let game = m.rd32(Us(0x511f80).at());
    if game == 0 {
        return;
    }
    let mission = m.rd8(Us(0x511e00).at() + 1);
    let outcome = Outcome {
        mode: m.rd8(Us(0x511e00).at() + 3),
        mission,
        difficulty: m.rd32(game + 0x8),
        result: m.rd32(game + 0x10),
        state: m.rd32(Us(0x511fb8).at()),
        players: m.rd32(Us(0x511f50).at()),
        network: m.rd32(Us(0x511fa0).at()) as i32 >= 0,
        // Crime War mission 7 has two parts. Its first win starts the second part.
        first_part: mission == 6 && m.rd8(Us(0x499abc).at()) == 0,
    };
    let mut tracker = tracker().lock().unwrap_or_else(|e| e.into_inner());
    if tracker.writable {
        let before = tracker.stats.clone();
        if tracker.stats.record(outcome) {
            if let Err(e) = tracker.save(super::game_dir()) {
                tracker.stats = before;
                super::log!("statistics: could not save {FILE}: {e}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn win() -> Outcome {
        Outcome { mode: 1, mission: 0, difficulty: 1, result: 0, state: 0xb, players: 1, network: false, first_part: false }
    }

    #[test]
    fn records_only_confirmed_solo_wins_and_keeps_unknown_distinct() {
        let mut stats = Stats::default();
        assert_eq!(stats.difficulty_mask(0), None);
        for outcome in [
            Outcome { result: 2, ..win() },
            Outcome { state: 5, ..win() },
            Outcome { state: 10, ..win() },
            Outcome { mode: 0, ..win() },
            Outcome { players: 2, ..win() },
            Outcome { network: true, ..win() },
            Outcome { first_part: true, ..win() },
            Outcome { mission: 8, ..win() },
            Outcome { difficulty: 4, ..win() },
        ] {
            assert!(!stats.record(outcome));
        }
        assert!(stats.record(win()));
        assert!(stats.record(Outcome { difficulty: 0, ..win() }));
        assert_eq!(stats.difficulty_mask(0), Some(3));
        assert_eq!(stats.difficulty_mask(1), None);
        assert_eq!(stats.recorded_wins, 2);
        assert!(stats.record(Outcome { result: 1, ..win() }));
        assert_eq!(stats.mission_wins[0], 2);
        assert_eq!(stats.mission_losses[0], 1);
        assert_eq!(stats.recorded_wins, 2);
    }

    #[test]
    fn disk_persistence_and_invalid_file_protection() {
        let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("fcop-progress-{}-{nonce}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let mut tracker = Tracker::load(&dir);
        assert!(tracker.writable);
        assert!(tracker.stats.record(win()));
        tracker.save(&dir).unwrap();
        assert!(tracker.stats.record(win()));
        tracker.save(&dir).unwrap();
        assert_eq!(Tracker::load(&dir).stats.recorded_wins, 2);
        let unsupported = br#"{"version":999}"#;
        std::fs::write(dir.join(FILE), unsupported).unwrap();
        let invalid = Tracker::load(&dir);
        assert!(!invalid.writable);
        assert_eq!(std::fs::read(dir.join(FILE)).unwrap(), unsupported);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn legacy_records_keep_original_values() {
        let legacy = br#"{"version":1,"crime_war_difficulties":[2,0,0,0,0,0,0,0],"recorded_wins":7}"#;
        let stats: Stats = serde_json::from_slice(legacy).unwrap();
        assert_eq!(stats.recorded_wins, 7);
        assert_eq!(stats.difficulty_mask(0), Some(2));
        assert_eq!(stats.mission_wins, [0; MISSIONS]);
        assert_eq!(stats.mission_losses, [0; MISSIONS]);
    }

    #[test]
    fn serialized_data_round_trips_without_game_files() {
        let mut stats = Stats::default();
        stats.record(win());
        let bytes = serde_json::to_vec(&stats).unwrap();
        assert_eq!(serde_json::from_slice::<Stats>(&bytes).unwrap(), stats);
    }
}
