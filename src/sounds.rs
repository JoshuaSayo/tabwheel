//! Click sounds, synthesised at startup (no audio files to ship).
//!
//! Windows plays them from memory with winmm's `PlaySound`; Linux mixes them into a small
//! ALSA output stream (see `linux::audio`).

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

pub const RATE: u32 = 44_100;

static ENABLED: AtomicBool = AtomicBool::new(true);
/// 0-100.
static VOLUME: AtomicU32 = AtomicU32::new(100);

/// Volume as a percentage (0-100).
pub fn set_volume(percent: u32) {
    VOLUME.store(percent.min(100), Ordering::Relaxed);
}

/// Volume as a gain, 0..=1.
pub fn volume() -> f32 {
    VOLUME.load(Ordering::Relaxed) as f32 / 100.0
}

pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
}

pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sound {
    Tick,
    Equip,
    Open,
}

pub fn play(s: Sound) {
    if !enabled() || VOLUME.load(Ordering::Relaxed) == 0 {
        return;
    }
    #[cfg(windows)]
    crate::win::sound::play(s);
    #[cfg(target_os = "linux")]
    crate::linux::audio::play(s);
}

/// Tiny deterministic noise source (xorshift), so the sounds are the same every run.
struct Noise(u32);

impl Noise {
    fn next(&mut self) -> f64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        (x as f64 / u32::MAX as f64) * 2.0 - 1.0
    }
}

pub fn samples(s: Sound) -> Vec<f32> {
    match s {
        Sound::Tick => make_tick(),
        Sound::Equip => make_equip(),
        Sound::Open => make_open(),
    }
}

/// Short, bright, mechanical tick for moving between slices.
fn make_tick() -> Vec<f32> {
    let mut rng = Noise(0x9E37_79B9);
    let n = (RATE as f64 * 0.035) as usize;
    let mut lp = 0.0;
    (0..n)
        .map(|i| {
            let t = i as f64 / RATE as f64;
            lp += (rng.next() - lp) * 0.55; // take the harsh edge off the noise
            let click = lp * (-t / 0.0018).exp() * 0.55;
            let ping = (std::f64::consts::TAU * 3900.0 * t).sin() * (-t / 0.0035).exp() * 0.30;
            let body = (std::f64::consts::TAU * 1250.0 * t).sin() * (-t / 0.007).exp() * 0.22;
            (click + ping + body) as f32
        })
        .collect()
}

/// Heavier double-click with a low thump, for "equip".
fn make_equip() -> Vec<f32> {
    let mut rng = Noise(0x85EB_CA6B);
    let n = (RATE as f64 * 0.12) as usize;
    let (mut phase, mut lp) = (0.0f64, 0.0f64);
    (0..n)
        .map(|i| {
            let t = i as f64 / RATE as f64;
            let f = 110.0 + 260.0 * (-t / 0.012).exp();
            phase += std::f64::consts::TAU * f / RATE as f64;
            let thump = phase.sin() * (-t / 0.035).exp() * 0.55;
            lp += (rng.next() - lp) * 0.5;
            let c1 = lp * (-t / 0.0022).exp() * 0.5;
            let t2 = t - 0.028;
            let c2 = if t2 >= 0.0 {
                lp * (-t2 / 0.003).exp() * 0.4 + (std::f64::consts::TAU * 2600.0 * t2).sin() * (-t2 / 0.004).exp() * 0.25
            } else {
                0.0
            };
            (thump + c1 + c2) as f32
        })
        .collect()
}

/// Soft airy whoosh when the wheel opens.
fn make_open() -> Vec<f32> {
    let mut rng = Noise(0xC2B2_AE35);
    let dur = 0.16;
    let n = (RATE as f64 * dur) as usize;
    let (mut lp1, mut lp2, mut phase) = (0.0f64, 0.0f64, 0.0f64);
    (0..n)
        .map(|i| {
            let t = i as f64 / RATE as f64;
            let x = t / dur;
            let env = (std::f64::consts::PI * (x * 1.15).min(1.0)).sin().powi(2);
            let k = 0.04 + 0.25 * x; // filter opens up over time
            lp1 += (rng.next() - lp1) * k;
            lp2 += (lp1 - lp2) * k;
            phase += std::f64::consts::TAU * (260.0 + 520.0 * x) / RATE as f64;
            ((lp2 * 0.9 + phase.sin() * 0.05) * env * 0.35) as f32
        })
        .collect()
}

/// 16-bit mono PCM WAV in memory.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn wav(samples: &[f32]) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut w = Vec::with_capacity(44 + data_len as usize);
    w.extend_from_slice(b"RIFF");
    w.extend_from_slice(&(36 + data_len).to_le_bytes());
    w.extend_from_slice(b"WAVEfmt ");
    w.extend_from_slice(&16u32.to_le_bytes());
    w.extend_from_slice(&1u16.to_le_bytes()); // PCM
    w.extend_from_slice(&1u16.to_le_bytes()); // mono
    w.extend_from_slice(&RATE.to_le_bytes());
    w.extend_from_slice(&(RATE * 2).to_le_bytes()); // byte rate
    w.extend_from_slice(&2u16.to_le_bytes()); // block align
    w.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    w.extend_from_slice(b"data");
    w.extend_from_slice(&data_len.to_le_bytes());
    for &f in samples {
        w.extend_from_slice(&((f * 32767.0).clamp(-32768.0, 32767.0) as i16).to_le_bytes());
    }
    w
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sounds_are_short_and_in_range() {
        for s in [Sound::Tick, Sound::Equip, Sound::Open] {
            let v = samples(s);
            assert!(!v.is_empty() && v.len() < RATE as usize);
            assert!(v.iter().all(|x| x.is_finite() && x.abs() <= 1.5));
            let w = wav(&v);
            assert_eq!(&w[0..4], b"RIFF");
            assert_eq!(w.len(), 44 + v.len() * 2);
        }
    }
}
