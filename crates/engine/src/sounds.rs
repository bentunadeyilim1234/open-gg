//! Short activation sounds for hotkey and tray actions. Synthesized here, so there are no audio
//! files to ship or license.
use std::collections::HashMap;
use std::sync::Mutex;
use windows::core::PCWSTR;
use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};

use ogg_core::hotkey::SOUNDS as NAMES;
const RATE: u32 = 48_000;

/// (Hz, ms) notes of each sound, as played for "on". "Off" plays them reversed and lower.
fn notes(sound: u8) -> &'static [(f32, f32)] {
    match sound {
        0 => &[(880.0, 90.0), (1320.0, 150.0)],
        1 => &[(660.0, 55.0), (990.0, 70.0)],
        2 => &[(520.0, 60.0)],
        3 => &[(1046.5, 320.0)],
        _ => &[(2200.0, 18.0)],
    }
}

/// 16-bit mono WAV of `sound` at `gain` (0..1).
fn render(sound: u8, on: bool, gain: f32) -> Vec<u8> {
    let mut ns: Vec<(f32, f32)> = notes(sound).to_vec();
    if !on { ns.reverse(); ns.iter_mut().for_each(|n| n.0 *= 0.8); }
    let mut pcm: Vec<i16> = Vec::new();
    for (hz, ms) in ns {
        let n = (RATE as f32 * ms / 1000.0) as usize;
        for i in 0..n {
            let t = i as f32 / RATE as f32;
            // Fast attack, exponential decay; a quiet octave makes it ring a little.
            let env = (i as f32 / 96.0).min(1.0) * (-5.0 * i as f32 / n as f32).exp();
            let w = (std::f32::consts::TAU * hz * t).sin() + 0.25 * (std::f32::consts::TAU * hz * 2.0 * t).sin();
            pcm.push((w * env * gain * 0.8 * i16::MAX as f32) as i16);
        }
    }
    let data = pcm.len() as u32 * 2;
    let mut w = Vec::with_capacity(44 + data as usize);
    for part in [&b"RIFF"[..], &(36 + data).to_le_bytes(), b"WAVEfmt ", &16u32.to_le_bytes(), &1u16.to_le_bytes(), &1u16.to_le_bytes(),
                 &RATE.to_le_bytes(), &(RATE * 2).to_le_bytes(), &2u16.to_le_bytes(), &16u16.to_le_bytes(), b"data", &data.to_le_bytes()] {
        w.extend_from_slice(part);
    }
    pcm.iter().for_each(|s| w.extend_from_slice(&s.to_le_bytes()));
    w
}

/// Plays `sound` asynchronously. `volume` is 0 (quiet), 1 or 2 (loud).
pub fn play(sound: u8, on: bool, volume: u8) {
    // SND_ASYNC|SND_MEMORY reads the buffer while playing, so each variant lives for the process (≤30 small clips).
    static CACHE: Mutex<Option<HashMap<(u8, bool, u8), &'static [u8]>>> = Mutex::new(None);
    let key = (sound.min(NAMES.len() as u8 - 1), on, volume.min(2));
    let wav = *CACHE.lock().unwrap().get_or_insert_with(HashMap::new).entry(key)
        .or_insert_with(|| Box::leak(render(key.0, on, [0.25, 0.5, 0.9][key.2 as usize]).into_boxed_slice()));
    // SAFETY: `wav` is a complete WAV image that is never freed.
    unsafe { let _ = PlaySoundW(PCWSTR(wav.as_ptr() as _), None, SND_MEMORY | SND_ASYNC | SND_NODEFAULT); }
}

#[cfg(test)]
mod tests {
    #[test]
    fn renders_a_valid_wav() {
        let w = super::render(0, false, 0.5);
        assert_eq!(&w[..4], b"RIFF");
        assert_eq!(u32::from_le_bytes(w[4..8].try_into().unwrap()) as usize, w.len() - 8);
        assert_eq!(u32::from_le_bytes(w[40..44].try_into().unwrap()) as usize, w.len() - 44);
    }
}
