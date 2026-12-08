//! Headset thread: polls battery/connection and applies setting changes.
use ogg_core::ipc::{Headset as Info, HeadsetCmd};
use ogg_hid::Headset;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

pub fn run(info: Arc<Mutex<Option<Info>>>, rev: Arc<AtomicU64>, rx: mpsc::Receiver<HeadsetCmd>) {
    let mut dev: Option<Headset> = None;
    let mut next_poll = Instant::now();
    let mut save_at: Option<Instant> = None;
    let publish = |v: Option<Info>| {
        let mut g = info.lock().unwrap();
        if *g != v { *g = v; rev.fetch_add(1, Ordering::Relaxed); }
    };
    loop {
        let wait = save_at.map_or(next_poll, |s| s.min(next_poll)).saturating_duration_since(Instant::now());
        let cmd = match rx.recv_timeout(wait) {
            Ok(c) => Some(c),
            Err(mpsc::RecvTimeoutError::Timeout) => None,
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        };
        if dev.is_none() { dev = Headset::open(); }
        let Some(h) = &dev else { publish(None); next_poll = Instant::now() + Duration::from_secs(10); continue };
        // Slider drags queue many values: write only the latest per setting.
        let mut cmds: Vec<HeadsetCmd> = cmd.into_iter().chain(rx.try_iter()).collect();
        if cmds.is_empty() && save_at.is_some_and(|s| s <= Instant::now()) {
            // Settings apply at once; storing them is deferred until a slider drag has settled.
            save_at = None;
            if h.save().is_err() { dev = None; }
            continue;
        }
        if !cmds.is_empty() { save_at = Some(Instant::now() + Duration::from_millis(800)); }
        let mut seen = Vec::new();
        cmds.reverse();
        cmds.retain(|c| { let k = std::mem::discriminant(c); let new = !seen.contains(&k); seen.push(k); new });
        for c in cmds {
            let r = match c {
                HeadsetCmd::Sidetone(v) => h.set_sidetone(v),
                HeadsetCmd::MicVolume(v) => h.set_mic_volume(v),
                HeadsetCmd::MicLed(v) => h.set_mic_led(v),
                HeadsetCmd::VolumeLimiter(v) => h.set_volume_limiter(v),
                HeadsetCmd::InactiveMinutes(v) => h.set_inactive_minutes(v),
            };
            if r.is_err() { break; }
        }
        match (h.status(), h.settings()) {
            (Ok(status), Ok(settings)) => publish(Some(Info { product: h.product.clone(), status, settings, mic_led: None, inactive_minutes: None })),
            _ => { dev = None; publish(None); }
        }
        // Poll every 30 s; a setting change refreshes at once through the command path above.
        next_poll = Instant::now() + Duration::from_secs(30);
    }
}
