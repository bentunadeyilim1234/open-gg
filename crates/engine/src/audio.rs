//! Render path: loopback-capture each active Sonar VAD render endpoint, run its chain, mix, play on the headset.
//! One thread, event-driven by the output device. All buffers are allocated before the loop starts.
use crate::devices;
use ogg_core::Channel;
use ogg_dsp::chain::{ChainParams, RenderChain};
use ogg_dsp::mic::{Denoiser, MicChain, MicParams, Rnnoise, VoiceChain};
use ogg_dsp::dynamics::Limiter;
use ogg_dsp::surround::Surround;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use wasapi::*;

pub const RATE: usize = 48_000;
const TARGET: usize = 480; // frames kept queued per channel (10 ms)
const MAX_QUEUE: usize = TARGET + 1440; // above this the source clock ran ahead: drop back to TARGET
pub const MONITOR_CAP: usize = RATE / 5;

/// Settings the audio thread copies in without blocking.
#[derive(Clone, Copy, PartialEq)]
pub struct MixParams {
    pub chains: [ChainParams; 4],
    /// Linear gain per render channel (volume, mute and ChatMix folded in), Channel::RENDER order.
    pub gains: [f32; 4],
    pub master: f32,
    /// Voice processing for the Chat channel, when its preset uses any voice feature.
    pub chat_voice: Option<MicParams>,
}

impl Default for MixParams {
    fn default() -> Self { Self { chains: [ChainParams::default(); 4], gains: [1.0; 4], master: 1.0, chat_voice: None } }
}

pub struct Shared {
    pub params: Mutex<(u64, MixParams)>,
    /// Peak since last read, as f32 bits (positive floats order like u32): master, game, chat, media, aux, mic.
    pub meters: [AtomicU32; 6],
    /// Audible gaps: samples dropped, or silence inserted inside a playing stream (clock drift, overload).
    pub xruns: AtomicU32,
    /// Loopback gain correction per VAD endpoint id, measured once per engine run.
    pub calibration: Mutex<std::collections::HashMap<String, f32>>,
    /// Processed mic samples for the headset (mic monitor); capacity fixed so the audio threads never allocate.
    pub monitor: Mutex<VecDeque<f32>>,
    pub monitor_on: AtomicBool,
    /// Someone uses the processed mic (an app records it, the monitor or the window's meter): otherwise the mic worker pauses.
    pub mic_wanted: AtomicBool,
    /// AI denoiser hand-off (built off the audio thread): `Some(x)` = install `x` on the next block.
    pub chat_ai: Mutex<Option<Option<Box<dyn Denoiser>>>>,
    pub mic_ai: Mutex<Option<Option<Box<dyn Denoiser>>>>,
}

impl Shared {
    pub fn new() -> Self { Self { params: Mutex::new((0, MixParams::default())), meters: Default::default(), xruns: AtomicU32::new(0), calibration: Default::default(), monitor: Mutex::new(VecDeque::with_capacity(MONITOR_CAP)), monitor_on: AtomicBool::new(false), mic_wanted: AtomicBool::new(true), chat_ai: Mutex::new(None), mic_ai: Mutex::new(None) } }
    pub fn take_meters(&self) -> [f32; 6] { std::array::from_fn(|i| f32::from_bits(self.meters[i].swap(0, Ordering::Relaxed))) }
    pub fn meter(&self, i: usize, buf: &[f32]) {
        let p = buf.iter().fold(0.0f32, |m, x| m.max(x.abs()));
        self.meters[i].fetch_max(p.to_bits(), Ordering::Relaxed);
    }
}

pub fn index(ch: Channel) -> usize { Channel::RENDER.iter().position(|c| *c == ch).unwrap_or(0) }

fn fmt(ch: usize) -> WaveFormat {
    let mask = if ch == 8 { Some(0x63F) } else { None }; // KSAUDIO_SPEAKER_7POINT1_SURROUND
    WaveFormat::new(32, 32, SampleType::Float, RATE, ch, mask)
}

pub fn bytes(s: &[f32]) -> &[u8] {
    // SAFETY: f32 has no padding or invalid bit patterns; u8 has alignment 1.
    unsafe { std::slice::from_raw_parts(s.as_ptr().cast(), std::mem::size_of_val(s)) }
}

pub fn floats(b: &[u8], out: &mut VecDeque<f32>) {
    out.extend(b.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])));
}

struct Source { gain: f32, idx: usize, nch: usize, cap: AudioCaptureClient, _client: AudioClient, queue: VecDeque<f32>, primed: bool, starved: Option<Instant>, surround: Option<([(f32, f32); 8], Surround)> }

/// The Sonar VAD hands some endpoints back to loopback attenuated (measured -13.5 dB on Game/Media/Aux,
/// 0 dB on Chat; Sonar's APO hid this). Plays a quiet 997 Hz tone into `dev` for ~150 ms before our
/// output starts (so nobody hears it), reads it back, and returns the factor that restores unity.
/// Measured in the layout the source is captured in: Windows' downmix of a 7.1 loopback to stereo is what
/// attenuates it, so a stereo reading would over-boost the 7.1 Game capture.
/// Other sound on the endpoint spoils the reading: after three tries this picks the nearer known loss.
/// The flag says whether the factor was measured cleanly and may be kept.
fn loopback_gain(dev: &Device, nch: usize) -> (f32, bool) {
    const F: f64 = 997.0;
    const AMP: f64 = 0.01; // -40 dBFS
    let run = || -> Result<(f64, f64), WasapiError> {
        let mut cap = dev.get_iaudioclient()?;
        cap.initialize_client(&fmt(nch), Direction::Capture, StreamMode::PollingShared { autoconvert: true, buffer_duration_hns: 1_000_000 }, None)?;
        let cc = cap.get_audiocaptureclient()?;
        let mut out = dev.get_iaudioclient()?;
        out.initialize_client(&fmt(2), Direction::Render, StreamMode::PollingShared { autoconvert: true, buffer_duration_hns: 1_000_000 }, None)?;
        let rc = out.get_audiorenderclient()?;
        cap.start_stream()?;
        out.start_stream()?;
        let (mut n, mut q, t0) = (0usize, VecDeque::new(), Instant::now());
        while t0.elapsed() < Duration::from_millis(160) {
            let free = out.get_available_space_in_frames()? as usize;
            let tone: Vec<f32> = (0..free).flat_map(|i| { let v = ((n + i) as f64 * 2.0 * std::f64::consts::PI * F / RATE as f64).sin() * AMP; [v as f32; 2] }).collect();
            n += free;
            if free > 0 { rc.write_to_device(bytes(&tone), None)?; }
            cc.read_from_device_to_deque(&mut q)?;
            std::thread::sleep(Duration::from_millis(5));
        }
        out.stop_stream()?;
        cap.stop_stream()?;
        let mut f = VecDeque::new();
        floats(&q.into_iter().collect::<Vec<u8>>(), &mut f);
        let left: Vec<f64> = f.iter().step_by(nch).map(|x| *x as f64).collect();
        let tail = &left[left.len() / 3..]; // skip the start-up ramp
        // The bins next to the tone hold only other sound.
        let other = [-100.0, -50.0, 50.0, 100.0].map(|d| goertzel(tail, (F + d) / RATE as f64)).into_iter().fold(0.0, f64::max);
        Ok((goertzel(tail, F / RATE as f64) / AMP, other / AMP))
    };
    let mut readings = Vec::new();
    for _ in 0..3 {
        let Ok(r) = run() else { return (1.0, false) };
        readings.push(r);
        let g = gain_from(&readings);
        if g.1 { return g; }
    }
    gain_from(&readings)
}

/// The correction for `(tone level, other sound)` readings, both relative to the tone played, and whether the
/// last one was clean.
fn gain_from(readings: &[(f64, f64)]) -> (f32, bool) {
    const VAD_LOSS: f64 = 0.212; // -13.48 dB, docs/re-notes.md
    let real = |l: f64| (0.063..=2.0).contains(&l); // outside -24..+6 dB it is not our tone
    if let Some(&(l, other)) = readings.last() { if real(l) && other < l * 0.05 { return ((1.0 / l) as f32, true); } }
    let best = readings.iter().filter(|r| real(r.0)).min_by(|a, b| (a.1 / a.0).total_cmp(&(b.1 / b.0)));
    (if best.is_some_and(|r| r.0 < VAD_LOSS.sqrt()) { (1.0 / VAD_LOSS) as f32 } else { 1.0 }, false)
}

/// Amplitude of the component at `f_norm` cycles/sample (Hann window, so the tone does not leak into its neighbors).
fn goertzel(x: &[f64], f_norm: f64) -> f64 {
    if x.is_empty() { return 0.0; }
    let c = 2.0 * (2.0 * std::f64::consts::PI * f_norm).cos();
    let (mut s1, mut s2) = (0.0, 0.0);
    let w = 2.0 * std::f64::consts::PI / x.len() as f64;
    for (i, v) in x.iter().enumerate() { let s0 = v * (1.0 - (w * i as f64).cos()) + c * s1 - s2; s2 = s1; s1 = s0; }
    (s1 * s1 + s2 * s2 - c * s1 * s2).max(0.0).sqrt() * 2.0 / x.len() as f64
}

pub fn boost_thread() {
    use windows::Win32::System::Threading::AvSetMmThreadCharacteristicsW;
    let mut task = 0u32;
    // SAFETY: plain Win32 call with a static string; failure only means normal priority.
    unsafe { let _ = AvSetMmThreadCharacteristicsW(windows::core::w!("Pro Audio"), &mut task); }
}

/// Runs until `stop` is set or a device fails (the caller restarts it).
pub fn run(shared: Arc<Shared>, output: String, channels: Vec<Channel>, stop: Arc<AtomicBool>) -> Result<(), String> {
    let e = |x: WasapiError| x.to_string();
    initialize_mta().ok().map_err(|x| x.to_string())?;
    boost_thread();
    let en = DeviceEnumerator::new().map_err(e)?;

    let mut out_client = en.get_device(&output).map_err(e)?.get_iaudioclient().map_err(e)?;
    out_client.initialize_client(&fmt(2), Direction::Render, StreamMode::EventsShared { autoconvert: true, buffer_duration_hns: 200_000 }, None).map_err(e)?;
    let ev = out_client.set_get_eventhandle().map_err(e)?;
    let render = out_client.get_audiorenderclient().map_err(e)?;
    let out_frames = out_client.get_buffer_size().map_err(e)? as usize;

    let mut sources = Vec::new();
    for ch in channels {
        let Some(dev) = devices::vad_render(&en, ch) else { continue };
        let id = dev.get_id().unwrap_or_default();
        let cached = shared.calibration.lock().unwrap().get(&id).copied();
        // Only the Sonar VAD attenuates its loopback. VB-Cable returns unity, and its longer latency made the
        // short test tone read low, which turned into a ~+11 dB boost.
        let sonar = dev.get_friendlyname().is_ok_and(|n| n.contains("Sonar"));
        // Game is always captured as 7.1 so switching virtual surround never reopens the stream.
        let nch = if ch == Channel::Game { 8 } else { 2 };
        let gain = if !sonar { 1.0 } else { cached.unwrap_or_else(|| { let (g, clean) = loopback_gain(&dev, nch); if clean { shared.calibration.lock().unwrap().insert(id, g); } g }) };
        let mut c = dev.get_iaudioclient().map_err(e)?;
        c.initialize_client(&fmt(nch), Direction::Capture, StreamMode::PollingShared { autoconvert: true, buffer_duration_hns: 1_000_000 }, None).map_err(e)?;
        let cap = c.get_audiocaptureclient().map_err(e)?;
        c.start_stream().map_err(e)?;
        let p0 = shared.params.lock().unwrap().1;
        let surround = (nch == 8).then(|| (p0.chains[index(ch)].speakers, Surround::new(p0.chains[index(ch)].speakers)));
        sources.push(Source { gain, idx: index(ch), nch, cap, _client: c, queue: VecDeque::with_capacity(RATE * nch), primed: false, starved: None, surround });
    }

    let mut chains: [RenderChain; 4] = std::array::from_fn(|_| RenderChain::new(ChainParams::default()));
    let mut voice = VoiceChain::new(MicChain::new(MicParams::default(), Some(Box::new(Rnnoise::new())), None), out_frames.max(RATE / 10));
    let (mut rev, mut p) = (u64::MAX, MixParams::default());
    let mut limiter = Limiter::new(-0.3);
    let mut raw = vec![0u8; RATE * 8 * 4];
    let mut mix = vec![0f32; out_frames * 2];
    let mut tmp = vec![0f32; out_frames * 8];
    let mut tmp2 = vec![0f32; out_frames * 2];

    out_client.start_stream().map_err(e)?;
    while !stop.load(Ordering::Relaxed) {
        if ev.wait_for_event(200).is_err() { return Err("output device stopped responding".into()); }
        if let Ok(g) = shared.params.try_lock() {
            if g.0 != rev {
                rev = g.0; p = g.1;
                for (c, cp) in chains.iter_mut().zip(p.chains) { c.set(cp); }
                if let Some(v) = p.chat_voice { voice.mic.set(v); }
                for s in &mut sources {
                    // A new speaker layout rebuilds the (stack-only) surround filter; the stream stays open.
                    if let Some((sp, sur)) = &mut s.surround { if *sp != p.chains[s.idx].speakers { *sp = p.chains[s.idx].speakers; *sur = Surround::new(*sp); } }
                }
            }
        }
        if let Ok(mut slot) = shared.chat_ai.try_lock() { if let Some(ai) = slot.take() { voice.mic.set_ai(ai); } }
        // Drain every loopback source.
        for s in &mut sources {
            while let Some(n) = s.cap.get_next_packet_size().map_err(e)? {
                if n == 0 { break; }
                let need = (n as usize * s.nch * 4).min(raw.len());
                let (got, _) = s.cap.read_from_device(&mut raw[..need]).map_err(e)?;
                floats(&raw[..got as usize * s.nch * 4], &mut s.queue);
            }
            let frames = s.queue.len() / s.nch;
            if frames > MAX_QUEUE { s.queue.drain(..(frames - TARGET) * s.nch); shared.xruns.fetch_add(1, Ordering::Relaxed); }
            if !s.primed && frames >= TARGET {
                s.primed = true;
                // Back within 100 ms: a gap inside a playing stream. Longer: the app had simply stopped.
                if s.starved.take().is_some_and(|t| t.elapsed() < Duration::from_millis(100)) { shared.xruns.fetch_add(1, Ordering::Relaxed); }
            }
        }

        let n = out_client.get_available_space_in_frames().map_err(e)? as usize;
        if n == 0 { continue; }
        let mix = &mut mix[..n * 2];
        mix.fill(0.0);
        for s in &mut sources {
            let have = if s.primed { (s.queue.len() / s.nch).min(n) } else { 0 };
            if s.primed && have < n { s.primed = false; s.starved = Some(Instant::now()); }
            let buf = &mut tmp2[..n * 2];
            if s.nch == 8 {
                let t = &mut tmp[..n * 8];
                for (d, v) in t.iter_mut().zip(s.queue.drain(..have * 8).chain(std::iter::repeat(0.0))) { *d = v; }
                match (&mut s.surround, p.chains[s.idx].surround) {
                    (Some((_, sur)), true) => sur.process(t, buf),
                    _ => for (o, f) in buf.chunks_exact_mut(2).zip(t.chunks_exact(8)) {
                        // Plain ITU downmix when surround was switched off without a restart yet.
                        o[0] = f[0] + 0.707 * (f[2] + f[4] + f[6]); o[1] = f[1] + 0.707 * (f[2] + f[5] + f[7]);
                    },
                }
            } else {
                for (d, v) in buf.iter_mut().zip(s.queue.drain(..have * 2).chain(std::iter::repeat(0.0))) { *d = v; }
            }
            if s.gain != 1.0 { for x in buf.iter_mut() { *x *= s.gain; } }
            match p.chat_voice { Some(_) if s.idx == index(Channel::Chat) => voice.process(buf), _ => chains[s.idx].process(buf) }
            let g = p.gains[s.idx];
            for x in buf.iter_mut() { *x *= g; }
            shared.meter(1 + s.idx, buf);
            for (m, x) in mix.iter_mut().zip(buf.iter()) { *m += x; }
        }
        for x in mix.iter_mut() { *x *= p.master; }
        if shared.monitor_on.load(Ordering::Relaxed) {
            if let Ok(mut m) = shared.monitor.try_lock() {
                let k = m.len().min(n);
                for (fr, v) in mix.chunks_exact_mut(2).zip(m.drain(..k)) { fr[0] += v; fr[1] += v; }
            }
        }
        limiter.process(mix, 2);
        shared.meter(0, mix);
        render.write_to_device(bytes(mix), None).map_err(e)?;
    }
    out_client.stop_stream().map_err(e)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    /// What `loopback_gain` reads when the tone returns at `loss` next to white noise of peak `noise`.
    fn reading(loss: f64, noise: f64, seed: &mut u32) -> (f64, f64) {
        let x: Vec<f64> = (0..5120).map(|i| {
            *seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            loss * 0.01 * (i as f64 * 2.0 * std::f64::consts::PI * 997.0 / RATE as f64).sin() + ((*seed >> 8) as f64 / 8_388_608.0 - 1.0) * noise
        }).collect();
        let at = |f: f64| goertzel(&x, f / RATE as f64) / 0.01;
        (at(997.0), [897.0, 947.0, 1047.0, 1097.0].map(at).into_iter().fold(0.0, f64::max))
    }

    #[test]
    fn calibration_measures_when_quiet_and_never_keeps_a_spoiled_reading() {
        let mut seed = 1;
        for loss in [1.0, 0.5, 0.212] {
            let (g, clean) = gain_from(&[reading(loss, 0.0, &mut seed)]);
            assert!(clean && (g as f64 * loss - 1.0).abs() < 0.01, "{loss}: {g} {clean}");
        }
        for _ in 0..50 {
            let r: Vec<_> = (0..3).map(|_| reading(0.212, 0.05, &mut seed)).collect();
            let (g, clean) = gain_from(&r);
            // Loud sound around the tone: either a reading that is right anyway, or a known value that is not kept.
            assert!(if clean { (g * 0.212 - 1.0).abs() < 0.12 } else { g == 1.0 || (g * 0.212 - 1.0).abs() < 1e-3 }, "{g} {clean}");
        }
        assert_eq!(gain_from(&[(0.0, 0.0); 3]), (1.0, false)); // silence
    }
}
