//! Probe: plays a 440 Hz tone into render endpoint <play> for 3 s and reports the RMS seen on <capture>.
//! usage: vadprobe [play-substring] [capture-substring] [cap|loop]   (loop = loopback of a render endpoint)
//! Add `sweep` as 4th arg: plays a multi-tone instead and prints each tone's level (EQ response check).
//! Showed that the Sonar VAD loops "Microphone" render -> "Microphone" capture.
use std::{thread, time::{Duration, Instant}};
use wasapi::*;

fn find(dir: Direction, needle: &str) -> Device {
    let col = DeviceEnumerator::new().unwrap().get_device_collection(dir).unwrap();
    for i in 0..col.get_nbr_devices().unwrap() {
        let d = col.get_device_at_index(i).unwrap();
        let n = d.get_friendlyname().unwrap();
        if n.contains(needle) { println!("{dir:?}: {n}"); return d; }
    }
    panic!("no {dir:?} device containing {needle}");
}

const TONES: [f64; 13] = [30.0, 60.0, 140.0, 250.0, 500.0, 1000.0, 2000.0, 3600.0, 5000.0, 8000.0, 10000.0, 14000.0, 18000.0];

/// Amplitude of the `f` Hz component of `x` at 48 kHz.
fn goertzel(x: &[f64], f: f64) -> f64 {
    let w = 2.0 * std::f64::consts::PI * f / 48000.0;
    let (mut s1, mut s2) = (0.0, 0.0);
    for v in x { let s0 = v + 2.0 * w.cos() * s1 - s2; s2 = s1; s1 = s0; }
    (s1 * s1 + s2 * s2 - 2.0 * w.cos() * s1 * s2).sqrt() * 2.0 / x.len() as f64
}

fn fmt() -> WaveFormat { WaveFormat::new(32, 32, SampleType::Float, 48000, 2, None) }

fn main() {
    initialize_mta().ok().unwrap();
    let a: Vec<String> = std::env::args().collect();
    let needle = a.get(1).cloned().unwrap_or("Sonar - Microphone".into());
    let cap_needle = a.get(2).cloned().unwrap_or(needle.clone());
    let cap_dir = if a.get(3).map(|s| s == "loop").unwrap_or(false) { Direction::Render } else { Direction::Capture };
    let sweep = a.get(4).is_some_and(|s| s == "sweep");
    let play = thread::spawn({ let needle = needle.clone(); move || {
        let _ = sweep;
        initialize_mta().ok().unwrap();
        let mut c = find(Direction::Render, &needle).get_iaudioclient().unwrap();
        c.initialize_client(&fmt(), Direction::Render, StreamMode::EventsShared { autoconvert: true, buffer_duration_hns: 200_000 }, None).unwrap();
        let ev = c.set_get_eventhandle().unwrap();
        let rc = c.get_audiorenderclient().unwrap();
        c.start_stream().unwrap();
        let (mut ph, t0) = (0f64, Instant::now());
        while t0.elapsed() < Duration::from_secs(3) {
            let n = c.get_available_space_in_frames().unwrap() as usize;
            let mut buf = Vec::with_capacity(n * 8);
            for _ in 0..n {
                let t = ph / 48000.0;
                let x = if sweep { TONES.iter().map(|f| (2.0 * std::f64::consts::PI * f * t).sin() * 0.03).sum::<f64>() as f32 } else { (2.0 * std::f64::consts::PI * 440.0 * t).sin() as f32 * 0.5 };
                ph += 1.0;
                let s = x.to_le_bytes(); buf.extend_from_slice(&s); buf.extend_from_slice(&s);
            }
            rc.write_to_device(&buf, None).unwrap();
            ev.wait_for_event(1000).unwrap();
        }
    }});
    let mut c = find(cap_dir, &cap_needle).get_iaudioclient().unwrap();
    c.initialize_client(&fmt(), Direction::Capture, StreamMode::EventsShared { autoconvert: true, buffer_duration_hns: 200_000 }, None).unwrap();
    let ev = c.set_get_eventhandle().unwrap();
    let cc = c.get_audiocaptureclient().unwrap();
    c.start_stream().unwrap();
    let mut q = std::collections::VecDeque::new();
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_millis(2800) {
        if ev.wait_for_event(1000).is_err() { println!("capture: no events (device not clocking)"); break; }
        cc.read_from_device_to_deque(&mut q).unwrap();
    }
    let v: Vec<u8> = q.into_iter().collect();
    let s: Vec<f32> = v.chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect();
    let tail = &s[s.len() / 2..];
    let rms = (tail.iter().map(|x| x * x).sum::<f32>() / tail.len().max(1) as f32).sqrt();
    println!("captured {} frames, rms(2nd half) = {rms:.4} (tone in = 0.354)", s.len() / 2);
    if sweep {
        let left: Vec<f64> = tail.chunks_exact(2).map(|c| c[0] as f64).collect();
        for f in TONES { println!("{f:>7} Hz {:+6.2} dB (re input)", 20.0 * (goertzel(&left, f) / 0.03).log10()); }
    }
    play.join().unwrap();
}
