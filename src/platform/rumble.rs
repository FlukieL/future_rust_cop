//! Gamepad vibration as the PlayStation version has it (issue #62). The PC version has none: it
//! creates three DirectInput effects (0x4128a0) but never plays them. The PS1 EXE (SLUS_007.39)
//! has a vibration manager with two motors per player (0x8001e87c ...: records at 0x800a6ff8,
//! 0x18 bytes each) and only three places that turn a motor on:
//! - transforming (0x80055988, call at 0x80055cdc): small motor on while the robot's transform
//!   direction (data +0xc0) is not 0, off in the frame it ends. Only while a transform runs.
//! - damage taken (0x80058210): an intensity h (data +0xa2, signed 16 bits) gets
//!   amount * 5120 / max health, at most 450, at least 0. The PC's damage 0x446720 does the same
//!   and keeps +0xa2, but nothing ever lowers it again (it stays at 450).
//! - the camera (0x800569ec, its tail at 0x800572b8): each frame h goes down by 2 * dt and the
//!   large motor gets h + 90 (only while playing, game state 4); h at 0 or below: large off.
//!   The special cameras (transform views, data +0x311 > 0 and no alternate camera) return
//!   before that tail: no decay, no motor call. The PC's robot_camera 0x4456a0 is the same
//!   function without the tail (its special return at 0x445877).
//! - the Vibration option, switched on: the small motor for a moment (0x8007c9fc).
//!
//! The manager (0x8001e9ac small, 0x8001ea5c large): nothing while a player's vibration is off;
//! small is on/off, large 0...255 (requests clamped); every request that is not 0 sets a
//! deadline 300 clock units ahead (the clock goes 5 a VBlank: about 1 s), and the controller
//! poll (0x8001ec94) turns a motor off whose deadline has passed. Pause stops both motors of
//! every player (0x8001eb6c at 0x800274cc / 0x80027cd8), as does the mission's end (0x80025b98).
//! Gunfire, explosions near by, collisions, death: nothing of its own.
//!
//! `dt` is the game's ticks (1/300 s) in both versions (the transform moves 160 * dt in both),
//! so h runs down as fast. Our h is our own (the game's +0xa2 is left as the PC keeps it); a
//! +0xa2 of 0 means the robot's data was set up anew (0x441ab0: a new mission or life), so h
//! starts at 0 again. The deadline is real time.
//!
//! Advanced Rumble (ours, not the PS1's; REG_DWORD `AdvancedRumble` / `AdvancedRumble2`,
//! default off, boxes below Vibration; `FCOP_ADVANCED_RUMBLE=0/1`; only with Vibration on):
//! short pulses on top, each motor the stronger of the PS1's and the pulses'.
//! - explosions: area_damage 0x42f170(&position, damage, radius, source) (the PS1's
//!   0x800411xx: every actor within the radius by the game's XZ distance dx + dz - min / 2
//!   gets message 9). A player feels it within the radius fully, fading to nothing at
//!   `EXPLOSION_REACH` radii; stronger and longer with more damage.
//! - firing: player_weapon_fire 0x458ed0(actor, slot 0 gun, 1 heavy, 2 special) fired when the
//!   slot's reload timer (data +0x78 + 4 slot) went up or its ammo (+0x84 / +0x8a + 2 slot)
//!   changed (the Mini-Gun fires every frame without a reload time); the weapon is the byte at data +0x90 +
//!   slot (its record in the table at 0x4c9678, 0x54 bytes). The kick goes by the slot and by
//!   the time to the next shot (fast guns a light buzz, slow launchers a heavy thump).
//!
//! Output: `dinput` sends each pad the motors of the players that read it (small: weak / high
//! frequency motor at full, large: strong / low frequency motor at large / 255): gilrs'
//! force feedback, the DualSense by its output report (`dualsense.rs`).
//! Settings: REG_DWORD `Vibration` (player 1) and `Vibration2` (player 2), default on, boxes
//! in the Gamepad dialog; `FCOP_VIBRATION=0/1` both. `FCOP_RUMBLE_LOG=1` logs the requests
//! and what each pad is sent.

use super::{light::Setting, mem};
use crate::rt::{call_original, Cpu, ESP};
use crate::ver::Us;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// robot_damage(actor, amount): health down, +0xa2 up, the hit's shake.
pub const DAMAGE: Us = Us(0x446720);
const GAME_STATE: Us = Us(0x511fb8);
const PLAYING: u32 = 4;
const PAUSED: u32 = 8;
/// another camera than the robot's (scripted views): the special cameras are not taken then
const ALT_CAMERA: Us = Us(0x511c08);
const PLAYERS: Us = Us(0x511fd0);
const NET: Us = Us(0x511fa0);

const ROBOT_DATA: u32 = 0xac;
const HEALTH: u32 = 0x1c;
const MAX_HEALTH: u32 = 0x1e;
const H: u32 = 0xa2;
const DIRECTION: u32 = 0xc0;
const PLAYER: u32 = 0xc1;
const SPECIAL_CAMERA: u32 = 0x311;

const H_MAX: i32 = 450;
/// The manager's deadline: 300 clock units at 5 a VBlank (59.94 Hz).
const WATCHDOG: Duration = Duration::from_millis(1001);

static ENABLED: [Setting; 2] =
    [Setting::with_default("Vibration", "FCOP_VIBRATION", true), Setting::with_default("Vibration2", "FCOP_VIBRATION", true)];
static ADVANCED: [Setting; 2] = [
    Setting::with_default("AdvancedRumble", "FCOP_ADVANCED_RUMBLE", false),
    Setting::with_default("AdvancedRumble2", "FCOP_ADVANCED_RUMBLE", false),
];

/// area_damage(&position, damage, radius, source actor).
pub const AREA_DAMAGE: Us = Us(0x42f170);
/// player_weapon_fire(actor, slot).
pub const WEAPON_FIRE: Us = Us(0x458ed0);
const RELOAD: u32 = 0x78;
const AMMO: u32 = 0x84;
const AMMO_UP: u32 = 0x8a;
const WEAPON: u32 = 0x90;
const POSITION: u32 = 0x50;
/// how far an explosion is felt, in its radii (4 made enemy shells hitting a wall 6 cells
/// away, out of sight, rumble: the user felt the enemies' shots long before they came)
const EXPLOSION_REACH: i64 = 2;

#[derive(Clone, Copy, Default)]
struct Motor {
    value: u8,
    until: Option<Instant>,
}

/// One of Advanced Rumble's pulses: both motors' strength at its start, fading to 0 at its end.
#[derive(Clone, Copy)]
struct Pulse {
    weak: u8,
    strong: u8,
    start: Instant,
    len: Duration,
}

impl Pulse {
    /// (weak, strong) now; None when over
    fn at(&self, now: Instant) -> Option<(u8, u8)> {
        let t = now.checked_duration_since(self.start)?.as_secs_f32() / self.len.as_secs_f32();
        if t >= 1.0 {
            return None;
        }
        let f = 1.0 - t;
        Some(((self.weak as f32 * f) as u8, (self.strong as f32 * f) as u8))
    }
}

const PULSES: usize = 8;

#[derive(Clone, Copy, Default)]
struct Player {
    /// the damage intensity, as the PS1's +0xa2 (signed 16 bits)
    h: i16,
    small: Motor,
    large: Motor,
    pulses: [Option<Pulse>; PULSES],
}

struct State {
    players: [Player; 2],
    /// the game state seen last (pause stops the motors)
    game_state: u32,
}

const STILL: Player = Player { h: 0, small: Motor { value: 0, until: None }, large: Motor { value: 0, until: None }, pulses: [None; PULSES] };
static STATE: Mutex<State> = Mutex::new(State { players: [STILL; 2], game_state: 0 });

pub fn log_on() -> bool {
    static L: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *L.get_or_init(|| std::env::var("FCOP_RUMBLE_LOG").is_ok_and(|v| v != "0"))
}

pub fn enabled(p: usize) -> bool {
    ENABLED[p.min(1)].get()
}

pub fn advanced(p: usize) -> bool {
    ADVANCED[p.min(1)].get()
}

pub fn set_advanced(p: usize, on: bool) {
    if !on {
        STATE.lock().unwrap().players[p.min(1)].pulses = [None; PULSES];
    }
    ADVANCED[p.min(1)].set(on);
}

/// The Gamepad dialog's OK. Switched off: that player's motors stop (as the PS1's 0x8001ec04).
pub fn set_enabled(p: usize, on: bool) {
    if !on {
        stop_player(p);
    }
    ENABLED[p.min(1)].set(on);
}

/// The box switched on: the small motor for a moment, as the PS1's options menu does
/// (0x8007c9c0). Only while the saved setting is on: the PS1 enables the player, requests,
/// then puts the enable back, and a player still off is stopped at once (nothing reaches the
/// pad: the reference's C06, a box switched off and on again before OK: C10).
pub fn feedback(p: usize) {
    if !enabled(p) {
        return;
    }
    if log_on() {
        super::log!("rumble: player {} small 1 (the Vibration box)", p.min(1) + 1);
    }
    let mut s = STATE.lock().unwrap();
    request(&mut s.players[p.min(1)].small, 1);
}

fn request(m: &mut Motor, value: u8) {
    m.value = value;
    m.until = (value != 0).then(|| Instant::now() + WATCHDOG);
}

/// The PS1's small motor setter (0x8001e9ac): on or off.
fn set_small(s: &mut State, p: usize, on: bool) {
    if !enabled(p) {
        return;
    }
    if log_on() {
        super::log!("rumble: player {} small {}", p + 1, on as u8);
    }
    request(&mut s.players[p].small, on as u8);
}

/// The PS1's large motor setter (0x8001ea5c): the request clamped to 0...255.
fn set_large(s: &mut State, p: usize, value: i32) {
    if !enabled(p) {
        return;
    }
    if log_on() {
        super::log!("rumble: player {} large {value}", p + 1);
    }
    request(&mut s.players[p].large, value.clamp(0, 255) as u8);
}

fn stop_player(p: usize) {
    let mut s = STATE.lock().unwrap();
    let pl = &mut s.players[p.min(1)];
    pl.small = Motor::default();
    pl.large = Motor::default();
    pl.pulses = [None; PULSES];
}

/// Both motors of every player off (pause, a savestate loaded). h stays.
pub fn stop_all() {
    for p in 0..2 {
        stop_player(p);
    }
}

/// A savestate loaded: motors off, h from nothing.
pub fn reset() {
    let mut s = STATE.lock().unwrap();
    s.players = [Player::default(); 2];
}

/// The player whose robot this is: its data's player number, when that player's actor is it
/// (not an opponent's robot in Precinct Assault).
fn player_of(actor: u32) -> Option<usize> {
    let m = mem();
    let data = m.rd32(actor + ROBOT_DATA);
    let p = m.rd8(data + PLAYER) as i8;
    let p = (p == 1) as usize;
    (m.rd32(PLAYERS.at() + 4 * p as u32) == actor).then_some(p)
}

/// The hook of robot_damage 0x446720: a hit the game took (health went down) adds to h as the
/// PS1's 0x80058210 does.
pub fn robot_damage(c: &mut Cpu) {
    let m = mem();
    let actor = m.rd32(c.r[ESP] + 4);
    let amount = m.rd32(c.r[ESP] + 8) as i32;
    let before = m.rd16(actor + HEALTH);
    call_original(c, DAMAGE.at());
    if amount <= 0 || m.rd16(actor + HEALTH) == before {
        return;
    }
    let Some(p) = player_of(actor) else { return };
    let max = m.rd16(actor + MAX_HEALTH) as i16 as i32;
    if max == 0 {
        return;
    }
    let scaled = amount.wrapping_mul(5120) / max;
    let mut s = STATE.lock().unwrap();
    let h = &mut s.players[p].h;
    let sum = *h as i32 + scaled;
    *h = sum.clamp(0, H_MAX) as i16;
    if log_on() {
        super::log!("rumble: player {} hit {amount} of {max}: h {sum} -> {}", p + 1, *h);
    }
}

/// After robot_physics 0x442120 (the transform runs there): the small motor while a transform
/// runs, off when it ends (`before`: the direction before the call).
pub fn transform(actor: u32, before: i8) {
    let m = mem();
    let Some(p) = player_of(actor) else { return };
    let after = m.rd8(m.rd32(actor + ROBOT_DATA) + DIRECTION) as i8;
    if before == 0 && after == 0 {
        return;
    }
    set_small(&mut STATE.lock().unwrap(), p, after != 0);
}

/// After robot_camera 0x4456a0 (`dt`: its second argument): the PS1 camera's tail.
pub fn camera(actor: u32, dt: i32) {
    let m = mem();
    let Some(p) = player_of(actor) else { return };
    let data = m.rd32(actor + ROBOT_DATA);
    let mut s = STATE.lock().unwrap();
    if m.rd16(data + H) == 0 {
        // the robot's data set up anew
        s.players[p].h = 0;
    }
    let special = if m.rd32(ALT_CAMERA.at()) != 0 { 0 } else { m.rd8(data + SPECIAL_CAMERA) as i8 };
    if special > 0 {
        return;
    }
    let old = s.players[p].h;
    if old > 0 {
        let h = old.wrapping_sub((2 * dt) as i16);
        s.players[p].h = h;
        if m.rd32(GAME_STATE.at()) == PLAYING {
            set_large(&mut s, p, h as i32 + 90);
        }
    } else {
        set_large(&mut s, p, 0);
    }
}

/// Player p's motors now (weak, strong: 0...255; the PS1's small motor is the weak one at full,
/// its large one the strong one): the deadlines checked, Advanced Rumble's pulses added, and
/// stopped when the game is paused. Called by `dinput` at every pump.
pub fn motors(p: usize) -> (u8, u8) {
    let mut s = STATE.lock().unwrap();
    let state = mem().rd32(GAME_STATE.at());
    if state != s.game_state {
        if state == PAUSED {
            for pl in s.players.iter_mut() {
                pl.small = Motor::default();
                pl.large = Motor::default();
                pl.pulses = [None; PULSES];
            }
        }
        s.game_state = state;
    }
    let now = Instant::now();
    let pl = &mut s.players[p.min(1)];
    for m in [&mut pl.small, &mut pl.large] {
        if m.until.is_some_and(|t| t < now) {
            *m = Motor::default();
        }
    }
    let mut out = (if pl.small.value != 0 { 255 } else { 0 }, pl.large.value);
    for slot in pl.pulses.iter_mut() {
        match slot.and_then(|q| q.at(now)) {
            Some((w, st)) => out = (out.0.max(w), out.1.max(st)),
            None => *slot = None,
        }
    }
    out
}

// ---- Advanced Rumble (ours) ---------------------------------------------------------------

/// A pulse for player p (when both boxes are on): in a free place, else over the weakest.
fn pulse(p: usize, weak: u8, strong: u8, len: Duration) {
    if !enabled(p) || !advanced(p) {
        return;
    }
    let mut s = STATE.lock().unwrap();
    let new = Pulse { weak, strong, start: Instant::now(), len };
    let pulses = &mut s.players[p].pulses;
    let k = pulses.iter().position(|q| q.is_none()).unwrap_or_else(|| {
        let now = Instant::now();
        (0..PULSES).min_by_key(|&k| pulses[k].and_then(|q| q.at(now)).map_or(0, |(w, st)| w.max(st))).unwrap_or(0)
    });
    pulses[k] = Some(new);
}

/// The game's XZ distance (as the PS1's 0x8001a750): dx + dz - min(dx, dz) / 2, in 20.12.
fn xz_distance(a: [i32; 3], b: [i32; 3]) -> i64 {
    let dx = (a[0] as i64 - b[0] as i64).abs();
    let dz = (a[2] as i64 - b[2] as i64).abs();
    dx + dz - dx.min(dz) / 2
}

fn position(at: u32) -> [i32; 3] {
    let m = mem();
    [m.rd32(at) as i32, m.rd32(at + 4) as i32, m.rd32(at + 8) as i32]
}

/// How an explosion of this damage and radius feels at this distance: (weak, strong, length).
fn explosion(damage: i32, radius: i64, reach: i64, d: i64) -> Option<(u8, u8, Duration)> {
    if damage <= 0 || radius <= 0 || d >= radius * reach {
        return None;
    }
    // full within the radius, then fading
    let near = if d <= radius { 1.0 } else { 1.0 - (d - radius) as f32 / ((reach - 1) * radius) as f32 };
    // a light blast 0.5, the strongest 1.0 (damage as the game's: a robot has 6250 health)
    let power = (0.5 + damage as f32 / 2000.0).min(1.0);
    let s = power * near * near;
    if s < 0.05 {
        return None;
    }
    let len = Duration::from_millis((150.0 + 350.0 * power * near) as u64);
    Some(((140.0 * s) as u8, (255.0 * s) as u8, len))
}

/// The hook of area_damage 0x42f170: every local player near it feels the blast.
pub fn area_damage(c: &mut Cpu) {
    let m = mem();
    let sp = c.r[ESP];
    let at = position(m.rd32(sp + 4));
    let damage = m.rd32(sp + 8) as i32;
    let radius = m.rd32(sp + 12) as i32 as i64;
    call_original(c, AREA_DAMAGE.at());
    for p in 0..2 {
        let actor = m.rd32(PLAYERS.at() + 4 * p as u32);
        if actor == 0 || !local(p) || !advanced(p) {
            continue;
        }
        let d = xz_distance(at, position(actor + POSITION));
        let felt = explosion(damage, radius.abs(), EXPLOSION_REACH, d);
        if log_on() {
            super::log!("rumble: player {} explosion damage {damage} radius {radius} distance {d}: {felt:?}", p + 1);
        }
        if let Some((w, st, len)) = felt {
            pulse(p, w, st, len);
        }
    }
}

/// actor_destroy 0x41a2c0(actor, show): marks an actor destroyed (+0x24 |= 0x1000000, nothing
/// when it already was) and, with `show`, has 0x42b910 make its death effect, number
/// +0x20 (0: none). Every destroyed thing passes here: enemies, buildings, towers, also those
/// blowing up on their own (no area_damage for them), and the projectiles at their impact.
pub const DESTROY: Us = Us(0x41a2c0);
const DEAD: u32 = 0x1000000;
const DEATH_EFFECT: u32 = 0x20;
const KIND: u32 = 0x16;
/// Actor kinds of projectiles (the player's 2, mortar shells 7, enemy shells 0xf): felt as
/// shots and through area_damage already.
const PROJECTILES: [u8; 3] = [2, 7, 0xf];
/// A destroyed thing's blast: full within 6 cells (4096 units each), nothing past 24.
const DESTROY_RADIUS: i64 = 6 * 4096;
const DESTROY_REACH: i64 = 4;

/// How a destroyed thing's explosion feels at distance d: its strength by its maximum health
/// (M2C: small things 2...10, enemies 30, buildings and towers 50...100).
fn destroyed(max_health: i32, d: i64) -> Option<(u8, u8, Duration)> {
    explosion(max_health.clamp(1, 100) * 10, DESTROY_RADIUS, DESTROY_REACH, d)
}

/// The hook of actor_destroy: every local player near a thing blowing up feels it.
pub fn actor_destroy(c: &mut Cpu) {
    let m = mem();
    let sp = c.r[ESP];
    let actor = m.rd32(sp + 4);
    let show = m.rd8(sp + 8) != 0;
    let was_dead = m.rd32(actor + 0x24) & DEAD != 0;
    let crime_war_kill = super::achievements::crime_war_kill_candidate(actor, was_dead);
    call_original(c, DESTROY.at());
    if crime_war_kill && c.r[crate::rt::EAX] != 0 {
        super::achievements::record_crime_war_unit_kill();
    }
    let kind = m.rd8(actor + KIND);
    if was_dead || !show || m.rd8(actor + DEATH_EFFECT) == 0 || PROJECTILES.contains(&kind) {
        return;
    }
    let at = position(actor + POSITION);
    let max = m.rd16(actor + MAX_HEALTH) as i16 as i32;
    for p in 0..2 {
        let me = m.rd32(PLAYERS.at() + 4 * p as u32);
        if me == 0 || me == actor || !local(p) || !advanced(p) {
            continue;
        }
        let d = xz_distance(at, position(me + POSITION));
        let felt = destroyed(max, d);
        if log_on() {
            super::log!("rumble: player {} destroyed kind {kind:x} max health {max} distance {d}: {felt:?}", p + 1);
        }
        if let Some((w, st, len)) = felt {
            pulse(p, w, st, len);
        }
    }
}

/// How a shot feels: (weak, strong, length). Most weapons by the slot and the ticks to the
/// next shot; a few of their own. The weapons (data +0x90 + slot, measured with the unlock
/// cheat; reload in ticks): guns 0 Mini-Gun 0, 1 Gatling Laser 0, 2 (unnamed) 0, 3 Electric
/// Gun 18; heavy 16 Hell Fire 150, 18 Concussion Beam 300, 19 Hyper Velocity Rocket (salvos,
/// each rocket counted, 450 after), 20 Fusion Torpedo 300; special 32 Mortar 601, 33 Plasma
/// Flare 601, 34 Pop-Up Mines 300, 35 Shockwave Generator 901. The Shockwave's ring and the
/// mines' blasts are felt as explosions (area_damage) besides.
fn shot(slot: u32, weapon: u8, delay: i32) -> (u8, u8, Duration) {
    let ms = Duration::from_millis;
    match weapon {
        // a beam: a longer, softer push
        18 => return (160, 140, ms(250)),
        // a flare launched
        33 => return (140, 170, ms(220)),
        // a mine put down: a light clunk (its blast comes later)
        34 => return (90, 60, ms(80)),
        // the shockwave sent out around the robot
        35 => return (200, 255, ms(450)),
        _ => {}
    }
    // 0 for the fastest (a few ticks), 1 for a second or more between shots
    let slow = ((delay as f32 - 8.0) / 292.0).clamp(0.0, 1.0);
    match slot {
        // the gun: a buzz on the weak motor, a little thump for slow guns
        0 => ((110.0 + 80.0 * slow) as u8, (120.0 * slow) as u8, ms((60.0 + 80.0 * slow) as u64)),
        // heavy weapons: a kick
        1 => ((120.0 + 60.0 * slow) as u8, (170.0 + 85.0 * slow) as u8, ms((110.0 + 140.0 * slow) as u64)),
        // special weapons: the heaviest
        _ => (150, (200.0 + 55.0 * slow) as u8, ms((160.0 + 160.0 * slow) as u64)),
    }
}

/// The hook of player_weapon_fire 0x458ed0: a shot fired (the slot's reload timer went up).
pub fn weapon_fire(c: &mut Cpu) {
    let m = mem();
    let actor = m.rd32(c.r[ESP] + 4);
    let slot = m.rd32(c.r[ESP] + 8);
    let data = m.rd32(actor + ROBOT_DATA);
    // the reload timer and both ammo counters (the weapon's, a power-up's)
    let look = |d: u32| (m.rd32(d + RELOAD + 4 * slot) as i32, m.rd16(d + AMMO + 2 * slot), m.rd16(d + AMMO_UP + 2 * slot));
    let before = (slot < 3).then(|| look(data));
    call_original(c, WEAPON_FIRE.at());
    let Some(before) = before else { return };
    let after = look(data);
    // fired: the timer went up (by the time to the next shot; 0 for guns firing every frame)
    // or a shot was counted
    let delay = after.0 - before.0;
    if delay <= 0 && after.1 == before.1 && after.2 == before.2 {
        return;
    }
    let Some(p) = player_of(actor) else { return };
    if !local(p) {
        return;
    }
    let weapon = m.rd8(data + WEAPON + slot);
    let felt = shot(slot, weapon, delay);
    if log_on() {
        super::log!("rumble: player {} fired slot {slot} weapon {weapon} reload {delay}: {felt:?}", p + 1);
    }
    pulse(p, felt.0, felt.1, felt.2);
}

/// Whether player p plays at this computer (a network game has one of them here).
pub fn local(p: usize) -> bool {
    let net = mem().rd32(NET.at()) as i32;
    net < 0 || (net & 0xf) as usize == p
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explosions_fade() {
        let r = 13104;
        assert!(explosion(500, r, 4, 0).is_some_and(|e| e.1 > 150));
        assert_eq!(explosion(500, r, 4, 0), explosion(500, r, 4, r));
        assert!(explosion(500, r, 4, 2 * r).unwrap().1 < explosion(500, r, 4, r).unwrap().1);
        assert!(explosion(500, r, 4, 4 * r).is_none());
        assert!(explosion(0, r, 4, 0).is_none());
    }

    #[test]
    fn destroyed_by_size_and_distance() {
        assert!(destroyed(100, 0).unwrap().1 > destroyed(10, 0).unwrap().1);
        assert!(destroyed(100, 60000).unwrap().1 < destroyed(100, 20000).unwrap().1);
        assert!(destroyed(100, DESTROY_REACH * DESTROY_RADIUS).is_none());
    }

    #[test]
    fn distance_as_the_game() {
        assert_eq!(xz_distance([0, 0, 0], [100, 5, 40]), 120);
    }

    #[test]
    fn scaled_as_the_ps1() {
        // 169 of 6250 health: 138 (the reference's PC hit)
        assert_eq!(169i32.wrapping_mul(5120) / 6250, 138);
    }
}
