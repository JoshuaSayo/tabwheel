//! Click sounds on Windows: WAVs built at startup and played from memory with `PlaySound`,
//! which is asynchronous and very low latency.

use crate::sounds::{samples, wav, Sound};
use std::sync::OnceLock;
use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};

static WAVS: OnceLock<[Vec<u8>; 3]> = OnceLock::new();

pub fn init() {
    WAVS.get_or_init(|| [wav(&samples(Sound::Tick)), wav(&samples(Sound::Equip)), wav(&samples(Sound::Open))]);
}

pub fn play(s: Sound) {
    let Some(w) = WAVS.get() else { return };
    let data = match s {
        Sound::Tick => &w[0],
        Sound::Equip => &w[1],
        Sound::Open => &w[2],
    };
    // The buffers live for the whole program, as SND_ASYNC | SND_MEMORY requires.
    unsafe { PlaySoundW(data.as_ptr() as *const u16, std::ptr::null_mut(), SND_MEMORY | SND_ASYNC | SND_NODEFAULT) };
}
