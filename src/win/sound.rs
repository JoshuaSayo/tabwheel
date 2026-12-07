//! Click sounds on Windows: WAVs played from memory with `PlaySound`, which is asynchronous and
//! very low latency.

use crate::sounds::{samples, volume, wav, Sound};
use std::collections::HashMap;
use std::sync::Mutex;
use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};

type Bank = [Vec<u8>; 3];

/// One bank of WAVs per volume step (5%). Banks are leaked on purpose: `SND_ASYNC | SND_MEMORY`
/// reads the buffer while it plays, so a buffer must never be freed. At most 21 small banks exist.
static BANKS: Mutex<Option<HashMap<u32, &'static Bank>>> = Mutex::new(None);

fn bank(step: u32) -> &'static Bank {
    let mut guard = BANKS.lock().unwrap_or_else(|e| e.into_inner());
    let map = guard.get_or_insert_with(HashMap::new);
    map.entry(step).or_insert_with(|| {
        let gain = step as f32 / 20.0;
        let make = |s: Sound| wav(&samples(s).iter().map(|v| v * gain).collect::<Vec<f32>>());
        Box::leak(Box::new([make(Sound::Tick), make(Sound::Equip), make(Sound::Open)]))
    })
}

/// Build the bank for the current volume up front so the first click isn't late.
pub fn init() {
    bank((volume() * 20.0).round() as u32);
}

pub fn play(s: Sound) {
    let w = bank((volume() * 20.0).round() as u32);
    let data = match s {
        Sound::Tick => &w[0],
        Sound::Equip => &w[1],
        Sound::Open => &w[2],
    };
    unsafe { PlaySoundW(data.as_ptr() as *const u16, std::ptr::null_mut(), SND_MEMORY | SND_ASYNC | SND_NODEFAULT) };
}
