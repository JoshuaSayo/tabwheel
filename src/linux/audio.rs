//! Click sounds on Linux: a small ALSA output stream (PipeWire and PulseAudio both provide ALSA)
//! with a tiny mixer. The stream is opened on first use and paused when idle, so the app doesn't
//! keep the sound device busy.

use crate::sounds::{samples, Sound, RATE};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

static TX: OnceLock<Mutex<Sender<Sound>>> = OnceLock::new();

pub fn play(s: Sound) {
    let tx = TX.get_or_init(|| {
        let (tx, rx) = mpsc::channel();
        let _ = std::thread::Builder::new().name("tabwheel audio".into()).spawn(move || audio_thread(rx));
        Mutex::new(tx)
    });
    if let Ok(tx) = tx.lock() {
        let _ = tx.send(s);
    }
}

struct Voice {
    data: Arc<Vec<f32>>,
    pos: usize,
}

type Mixer = Arc<Mutex<Vec<Voice>>>;

fn resample(src: &[f32], rate: u32) -> Vec<f32> {
    if rate == RATE {
        return src.to_vec();
    }
    let n = (src.len() as u64 * rate as u64 / RATE as u64) as usize;
    (0..n)
        .map(|i| {
            let p = i as f64 * RATE as f64 / rate as f64;
            let i0 = p.floor() as usize;
            let f = (p - i0 as f64) as f32;
            let a = src.get(i0).copied().unwrap_or(0.0);
            let b = src.get(i0 + 1).copied().unwrap_or(0.0);
            a + (b - a) * f
        })
        .collect()
}

fn fill<T: cpal::SizedSample + cpal::FromSample<f32>>(out: &mut [T], channels: usize, mixer: &Mixer) {
    let mut voices = mixer.lock().unwrap_or_else(|e| e.into_inner());
    let gain = crate::sounds::volume();
    for frame in out.chunks_mut(channels.max(1)) {
        let mut v = 0.0f32;
        for voice in voices.iter_mut() {
            if let Some(s) = voice.data.get(voice.pos) {
                v += s;
                voice.pos += 1;
            }
        }
        let s = T::from_sample((v * gain).clamp(-1.0, 1.0));
        for o in frame.iter_mut() {
            *o = s;
        }
    }
    voices.retain(|v| v.pos < v.data.len());
}

fn audio_thread(rx: Receiver<Sound>) {
    let host = cpal::default_host();
    let Some(device) = host.default_output_device() else { return drain(rx) };
    let Ok(supported) = device.default_output_config() else { return drain(rx) };
    let rate = supported.sample_rate();
    let channels = supported.channels() as usize;
    let config: cpal::StreamConfig = supported.config();
    let mixer: Mixer = Arc::new(Mutex::new(Vec::new()));
    let bank: Vec<Arc<Vec<f32>>> = [Sound::Tick, Sound::Equip, Sound::Open].iter().map(|&s| Arc::new(resample(&samples(s), rate))).collect();

    let err = |e| crate::settings::log_error(&format!("audio: {e}"));
    let m = mixer.clone();
    let stream = match supported.sample_format() {
        cpal::SampleFormat::F32 => device.build_output_stream(config, move |d: &mut [f32], _: &_| fill(d, channels, &m), err, None),
        cpal::SampleFormat::I16 => device.build_output_stream(config, move |d: &mut [i16], _: &_| fill(d, channels, &m), err, None),
        cpal::SampleFormat::I32 => device.build_output_stream(config, move |d: &mut [i32], _: &_| fill(d, channels, &m), err, None),
        cpal::SampleFormat::U16 => device.build_output_stream(config, move |d: &mut [u16], _: &_| fill(d, channels, &m), err, None),
        _ => return drain(rx),
    };
    let Ok(stream) = stream else { return drain(rx) };
    let _ = stream.pause();
    let mut playing = false;

    loop {
        match rx.recv_timeout(Duration::from_secs(2)) {
            Ok(s) => {
                let idx = match s {
                    Sound::Tick => 0,
                    Sound::Equip => 1,
                    Sound::Open => 2,
                };
                if let Ok(mut v) = mixer.lock() {
                    v.push(Voice { data: bank[idx].clone(), pos: 0 });
                }
                if !playing {
                    playing = stream.play().is_ok();
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                let idle = mixer.lock().map(|v| v.is_empty()).unwrap_or(true);
                if playing && idle {
                    let _ = stream.pause();
                    playing = false;
                }
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// No sound device: swallow requests so senders never block or error.
fn drain(rx: Receiver<Sound>) {
    while rx.recv().is_ok() {}
}
