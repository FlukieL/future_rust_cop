//! The GPU's class, for the defaults of the settings that cost GPU time (PLAN.md, Android
//! stage 3, "Effects by GPU"). Only on Android: a desktop's GPU is never the limit, so it
//! counts as High there. The class comes from the GL context's renderer string; a player's
//! own choices (registry.txt) and the FCOP_ switches stay as they are.
//!
//! Measured on an Adreno 740 (Galaxy S23 Ultra, 1544x720, standing at M2C's start, V-Sync
//! off): no depth buffer 1.4 ms a picture, depth buffer 2.3 ms; each effect on top of it 3.6
//! (lights) ... 7.6 ms (screen-space shadows), all together 12.4 ms. High gets the desktop's
//! defaults (depth buffer, MSAA 4x, anisotropic 16x, the effects off); Mid and Low, without
//! a device to measure, less.

use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Tier {
    /// unknown GPUs too
    Low,
    Mid,
    High,
}

static TIER: AtomicU8 = AtomicU8::new(Tier::High as u8);

pub fn tier() -> Tier {
    match TIER.load(Ordering::Relaxed) {
        0 => Tier::Low,
        1 => Tier::Mid,
        _ => Tier::High,
    }
}

/// The GL context's renderer (GL_RENDERER), before any of these settings is read.
pub fn set_renderer(name: &str) {
    if cfg!(target_os = "android") {
        let t = classify(name);
        TIER.store(t as u8, Ordering::Relaxed);
        super::log!("gpu: {t:?} class");
    }
}

/// MSAA samples by default.
pub fn msaa() -> u32 {
    match tier() {
        Tier::High => 4,
        Tier::Mid => 2,
        Tier::Low => 0,
    }
}

/// Texture filtering by default (`glide::FILTER_CHOICES`: 1 trilinear, more anisotropic).
pub fn filter() -> u32 {
    match tier() {
        Tier::High => 16,
        Tier::Mid => 4,
        Tier::Low => 1,
    }
}

/// The number written after a word in the renderer ("Adreno (TM) 740", "Mali-G715").
fn number_after(name: &str, word: &str) -> Option<u32> {
    let rest = &name[name.find(word)? + word.len()..];
    let digits: String = rest.chars().skip_while(|c| !c.is_ascii_digit()).take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().ok()
}

fn classify(name: &str) -> Tier {
    let name = name.to_ascii_lowercase();
    if name.contains("adreno") {
        // 730 and up: Snapdragon 8 Gen 1 and later, 8xx the 8 Elite's; 640...725 the 855 ...
        // 888 and the 7 series
        return match number_after(&name, "adreno") {
            Some(n) if n >= 730 => Tier::High,
            Some(n) if n >= 640 => Tier::Mid,
            _ => Tier::Low,
        };
    }
    if name.contains("immortalis") {
        return Tier::High;
    }
    if name.contains("mali") {
        // G710 and up (Dimensity 9000 on), G925...; G77, G78 and the G6xx in between
        return match number_after(&name, "mali-g") {
            Some(n) if n >= 710 => Tier::High,
            Some(n) if n >= 600 || n == 77 || n == 78 => Tier::Mid,
            _ => Tier::Low,
        };
    }
    if name.contains("xclipse") {
        return Tier::Mid;
    }
    Tier::Low
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classes() {
        assert_eq!(classify("Adreno (TM) 740"), Tier::High);
        assert_eq!(classify("Adreno (TM) 830"), Tier::High);
        assert_eq!(classify("Adreno (TM) 660"), Tier::Mid);
        assert_eq!(classify("Adreno (TM) 710"), Tier::Mid);
        assert_eq!(classify("Adreno (TM) 619"), Tier::Low);
        assert_eq!(classify("Mali-G715-Immortalis MC11"), Tier::High);
        assert_eq!(classify("Mali-G710 MC10"), Tier::High);
        assert_eq!(classify("Mali-G78 MP14"), Tier::Mid);
        assert_eq!(classify("Mali-G615 MC6"), Tier::Mid);
        assert_eq!(classify("Mali-G57 MC2"), Tier::Low);
        assert_eq!(classify("Samsung Xclipse 940"), Tier::Mid);
        assert_eq!(classify("PowerVR Rogue GE8320"), Tier::Low);
        assert_eq!(classify(""), Tier::Low);
    }
}
