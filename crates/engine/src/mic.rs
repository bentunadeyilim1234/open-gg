//! Microphone path: headset mic -> MicChain -> render side of the Sonar VAD "Microphone" cable,
//! which apps then see as the "SteelSeries Sonar - Microphone" input.
use crate::audio::{boost_thread, bytes, Shared, RATE};
use crate::devices;
use ogg_core::Channel;
use ogg_dsp::mic::{Denoiser, MicChain, MicParams};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use wasapi::*;

const MAX_QUEUE: usize = 1440; // 30 ms: beyond this the VAD clock is behind the mic, drop

pub fn run(shared: Arc<Shared>, params: Arc<Mutex<(u64, MicParams)>>, mic: String, classic: Box<dyn Denoiser>, stop: Arc<AtomicBool>) -> Result<(), String> {
    let e = |x: WasapiError| x.to_string();
    initialize_mta().ok().map_err(|x| x.to_string())?;
    boost_thread();
    let en = DeviceEnumerator::new().map_err(e)?;
    // Without a mask wasapi labels a single channel "front left": Windows then takes only a stereo mic's left side.
    let mono = WaveFormat::new(32, 32, SampleType::Float, RATE, 1, Some(0x4)); // SPEAKER_FRONT_CENTER
    let stereo = WaveFormat::new(32, 32, SampleType::Float, RATE, 2, None);

    let (mut rev, p0) = *params.lock().unwrap();
    let mut chain = MicChain::new(p0, Some(classic), None);
    let mut raw = vec![0u8; RATE * 4];
    let mut q: VecDeque<f32> = VecDeque::with_capacity(RATE);
    let mut buf = vec![0f32; RATE];
    let mut out = vec![0f32; RATE * 2];

    while !stop.load(Ordering::Relaxed) {
        // Nobody listens: hold no streams at all (no wake-ups, no model runs, and Windows unloads the device's
        // own effects), but keep the chain and its AI model so listening resumes without reloading it.
        if !shared.mic_wanted.load(Ordering::Relaxed) { std::thread::sleep(std::time::Duration::from_millis(50)); continue; }

        // The virtual cable first: without it, opening the headset mic would only load its effects for nothing.
        let vad = devices::vad_render(&en, Channel::Mic).ok_or_else(|| ogg_core::i18n::t("Virtual microphone not found (with VB-Cable it needs the A+B pack)").into_owned())?;
        let mut cap_client = en.get_device(&mic).map_err(e)?.get_iaudioclient().map_err(e)?;
        cap_client.initialize_client(&mono, Direction::Capture, StreamMode::EventsShared { autoconvert: true, buffer_duration_hns: 200_000 }, None).map_err(e)?;
        let ev = cap_client.set_get_eventhandle().map_err(e)?;
        let cap = cap_client.get_audiocaptureclient().map_err(e)?;
        let mut out_client = vad.get_iaudioclient().map_err(e)?;
        out_client.initialize_client(&stereo, Direction::Render, StreamMode::PollingShared { autoconvert: true, buffer_duration_hns: 500_000 }, None).map_err(e)?;
        let render = out_client.get_audiorenderclient().map_err(e)?;
        q.clear();
        // 10 ms of silence first, so the cable never starves while the first frame fills.
        render.write_to_device(&[0u8; 480 * 2 * 4], None).map_err(e)?;
        cap_client.start_stream().map_err(e)?;
        out_client.start_stream().map_err(e)?;

        while !stop.load(Ordering::Relaxed) && shared.mic_wanted.load(Ordering::Relaxed) {
            if ev.wait_for_event(500).is_err() { return Err("microphone stopped responding".into()); }
            if let Ok(g) = params.try_lock() { if g.0 != rev { rev = g.0; chain.set(g.1); } }
            if let Ok(mut slot) = shared.mic_ai.try_lock() { if let Some(ai) = slot.take() { chain.set_ai(ai); } }
            let mut new = 0;
            while let Some(n) = cap.get_next_packet_size().map_err(e)? {
                if n == 0 || new + n as usize > buf.len() { break; }
                let (got, _) = cap.read_from_device(&mut raw[..n as usize * 4]).map_err(e)?;
                for (d, c) in buf[new..].iter_mut().zip(raw[..got as usize * 4].chunks_exact(4)) { *d = f32::from_le_bytes([c[0], c[1], c[2], c[3]]); }
                new += got as usize;
            }
            let fresh = &mut buf[..new];
            chain.process(fresh);
            shared.meter(5, fresh);
            if shared.monitor_on.load(Ordering::Relaxed) {
                if let Ok(mut m) = shared.monitor.try_lock() {
                    // Keep the monitor short (it is a latency, not a buffer): drop the oldest beyond 20 ms.
                    let over = (m.len() + fresh.len()).saturating_sub(crate::audio::MONITOR_CAP.min(960 + fresh.len()));
                    let k = over.min(m.len());
                    m.drain(..k);
                    m.extend(fresh.iter().take(crate::audio::MONITOR_CAP));
                }
            }
            q.extend(fresh.iter());

            let space = out_client.get_available_space_in_frames().map_err(e)? as usize;
            let n = space.min(q.len());
            if n > 0 {
                let out = &mut out[..n * 2];
                for (fr, s) in out.chunks_exact_mut(2).zip(q.drain(..n)) { fr.fill(s); }
                render.write_to_device(bytes(out), None).map_err(e)?;
            }
            if q.len() > MAX_QUEUE { q.clear(); shared.xruns.fetch_add(1, Ordering::Relaxed); }
        }
    }
    Ok(())
}
