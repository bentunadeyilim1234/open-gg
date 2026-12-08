//! Voice chain (mono, 48 kHz), Sonar's mic/chat presets: impact suppression -> classic noise reduction ->
//! AI noise cancelling -> gate (on the cleaned signal) -> stabilizer -> EQ -> gain.
//! Runs in 10 ms frames because RNNoise needs exactly 480 samples.
use crate::biquad::{Biquad, Coeffs};
use crate::chain::ChainParams;
use crate::dynamics::{Agc, Gate, ImpactSuppressor};
use crate::db_to_lin;
use nnnoiseless::DenoiseState;
use ogg_core::PresetData;

pub const FRAME: usize = DenoiseState::FRAME_SIZE; // 480

/// Something that removes noise from one 480-sample frame in place (samples in -1..1).
pub trait Denoiser: Send {
    fn process(&mut self, frame: &mut [f32; FRAME]);
    /// Applies a 0..1 strength natively; false = the caller wet-mixes instead.
    fn set_strength(&mut self, _s: f32) -> bool { false }
}

/// DeepFilterNet3 (embedded model, ~2.5% of a core, 30 ms extra delay). Build it off the audio thread: loading
/// the model takes a moment.
pub struct DeepFilter { df: deep_filter_rt::tract::DfTract, inp: ndarray::Array2<f32>, out: ndarray::Array2<f32>, strength: f32 }
impl DeepFilter {
    pub fn new() -> Self {
        let df = deep_filter_rt::tract::DfTract::default();
        assert_eq!(df.hop_size, FRAME);
        Self { inp: ndarray::Array2::zeros((1, FRAME)), out: ndarray::Array2::zeros((1, FRAME)), df, strength: 1.0 }
    }
}
impl Default for DeepFilter { fn default() -> Self { Self::new() } }
impl Denoiser for DeepFilter {
    fn process(&mut self, frame: &mut [f32; FRAME]) {
        self.inp.as_slice_mut().unwrap().copy_from_slice(frame);
        // A failed frame passes the input through rather than going silent.
        if self.df.process(self.inp.view(), self.out.view_mut()).is_ok() { frame.copy_from_slice(self.out.as_slice().unwrap()); }
    }
    /// Wet-mixing would comb-filter (the model delays by 30 ms), so strength limits the attenuation instead.
    fn set_strength(&mut self, s: f32) -> bool {
        if s != self.strength { self.strength = s; self.df.set_atten_lim(if s >= 1.0 { 100.0 } else { 6.0 + 30.0 * s }); }
        true
    }
}

pub struct Rnnoise { st: Box<DenoiseState<'static>>, buf: [f32; FRAME] }
impl Rnnoise { pub fn new() -> Self { Self { st: DenoiseState::new(), buf: [0.0; FRAME] } } }
impl Default for Rnnoise { fn default() -> Self { Self::new() } }
impl Denoiser for Rnnoise {
    fn process(&mut self, frame: &mut [f32; FRAME]) {
        for (b, x) in self.buf.iter_mut().zip(frame.iter()) { *b = x * 32768.0; } // RNNoise works in i16 scale
        let input = self.buf;
        self.st.process_frame(&mut self.buf, &input);
        for (x, b) in frame.iter_mut().zip(self.buf.iter()) { *x = b / 32768.0; }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct MicParams {
    pub gate: Option<f32>,          // manual threshold dB
    pub auto_gate: bool,
    pub impact: Option<f32>,        // strength 0..1
    /// Sonar "Noise reduction" (noiseReductionState): RNNoise, wet mix 0..1.
    pub classic_nr: Option<f32>,
    /// Sonar "ClearCast AI noise cancelling" (noiseCancelingState): the AI denoiser, strength 0..1.
    pub ai_nc: Option<f32>,
    pub stabilizer: Option<f32>,    // strength 0..1
    /// open-gg Studio voice chain (`voice::StudioVoice`), strength 0..1.
    pub studio: Option<f32>,
    pub eq: ChainParams,
}

impl MicParams {
    /// Any processing beyond EQ and gain (decides stereo EQ vs mono voice chain for Chat).
    pub fn is_voice(&self) -> bool {
        self.gate.is_some() || self.auto_gate || self.impact.is_some() || self.classic_nr.is_some() || self.ai_nc.is_some() || self.stabilizer.is_some() || self.studio.is_some()
    }
    pub fn from_preset(d: &PresetData) -> Self {
        if !d.enabled() { return Self::default(); }
        let on = |t: Option<ogg_core::Toggle>| t.filter(|t| t.enabled).map(|t| t.value as f32);
        let strength = |v: f32| if v <= 0.0 { 1.0 } else { v.min(1.0) }; // Sonar stores 0 for "on, default"
        Self {
            gate: on(d.noise_gate_state),
            auto_gate: on(d.automatic_noise_gate_state).is_some(),
            impact: on(d.impact_noise_reduction_state).map(|v| v.max(0.3)),
            classic_nr: on(d.noise_reduction_state).map(strength),
            ai_nc: on(d.noise_canceling_state).map(strength),
            stabilizer: on(d.volume_stabilizer_state).map(|v| v.max(0.2)),
            studio: on(d.open_gg_studio_voice).map(strength),
            eq: ChainParams::from_preset(d),
        }
    }
}

pub struct MicChain {
    p: MicParams,
    gate: Gate, impact: ImpactSuppressor, agc: Agc, studio: crate::voice::StudioVoice, eq: [Biquad; crate::chain::MAX_FILTERS],
    classic: Option<Box<dyn Denoiser>>,
    ai: Option<Box<dyn Denoiser>>,
    inbuf: [f32; FRAME], fill: usize,
    out: [f32; FRAME], out_pos: usize,
}

impl MicChain {
    /// Swaps the AI denoiser in place (hot swap: no stream restart, so audio keeps playing).
    pub fn set_ai(&mut self, ai: Option<Box<dyn Denoiser>>) { self.ai = ai; }
    /// Denoisers are created by the caller (`classic` RNNoise, `ai` DeepFilterNet or RNNoise) so loading never
    /// happens on the audio thread.
    pub fn new(p: MicParams, classic: Option<Box<dyn Denoiser>>, ai: Option<Box<dyn Denoiser>>) -> Self {
        let mut eq = [Biquad::new(Coeffs::IDENTITY); crate::chain::MAX_FILTERS];
        for (b, c) in eq.iter_mut().zip(p.eq.coeffs) { *b = Biquad::new(c); }
        Self {
            gate: Gate::new(p.gate.unwrap_or(-60.0), p.auto_gate),
            impact: ImpactSuppressor::new(p.impact.unwrap_or(0.0)),
            agc: Agc::new(-20.0, p.stabilizer.unwrap_or(0.0)),
            studio: crate::voice::StudioVoice::new(p.studio.unwrap_or(0.0)),
            eq, classic, ai, p, inbuf: [0.0; FRAME], fill: 0, out: [0.0; FRAME], out_pos: FRAME,
        }
    }

    /// New settings without allocating; filter state and the denoiser are kept.
    pub fn set(&mut self, p: MicParams) {
        if p == self.p { return; }
        self.gate.threshold_db = p.gate.unwrap_or(-60.0);
        self.gate.auto = p.auto_gate;
        if p.impact != self.p.impact { self.impact = ImpactSuppressor::new(p.impact.unwrap_or(0.0)); }
        if let Some(s) = p.studio { self.studio.set(s); }
        if p.stabilizer != self.p.stabilizer { self.agc = Agc::new(-20.0, p.stabilizer.unwrap_or(0.0)); }
        for (b, c) in self.eq.iter_mut().zip(p.eq.coeffs) { b.set(c); }
        self.p = p;
    }

    /// Processes `io` in place with one frame (10 ms) of latency.
    pub fn process(&mut self, io: &mut [f32]) {
        for x in io.iter_mut() {
            self.inbuf[self.fill] = *x;
            self.fill += 1;
            if self.fill == FRAME { self.run_frame(); self.fill = 0; self.out_pos = 0; }
            *x = if self.out_pos < FRAME { let y = self.out[self.out_pos]; self.out_pos += 1; y } else { 0.0 };
        }
    }

    fn run_frame(&mut self) {
        let mut f = self.inbuf;
        if self.p.impact.is_some() { self.impact.process(&mut f, 1); }
        for (mix, d) in [(self.p.classic_nr, self.classic.as_mut()), (self.p.ai_nc, self.ai.as_mut())] {
            let (Some(mix), Some(d)) = (mix, d) else { continue };
            let dry = f;
            let native = d.set_strength(mix);
            d.process(&mut f);
            if !native && mix < 1.0 { for (w, d) in f.iter_mut().zip(dry) { *w = *w * mix + d * (1.0 - mix); } }
        }
        if self.p.gate.is_some() || self.p.auto_gate { self.gate.process(&mut f, 1); }
        if self.p.studio.is_some() { self.studio.process(&mut f); }
        if self.p.stabilizer.is_some() { self.agc.process(&mut f, 1); }
        for b in &mut self.eq { b.process(&mut f, 1); }
        let g = db_to_lin(self.p.eq.gain_db);
        for x in &mut f { *x = (*x * g).clamp(-1.0, 1.0); }
        self.out = f;
    }
}

/// Stereo wrapper for incoming voice (Sonar's Chat presets): downmix, voice chain, same signal both sides.
pub struct VoiceChain { pub mic: MicChain, mono: Vec<f32> }

impl VoiceChain {
    pub fn new(mic: MicChain, max_frames: usize) -> Self { Self { mic, mono: vec![0.0; max_frames] } }
    /// `buf` is interleaved stereo with at most `max_frames` frames.
    pub fn process(&mut self, buf: &mut [f32]) {
        let n = (buf.len() / 2).min(self.mono.len());
        let m = &mut self.mono[..n];
        for (o, fr) in m.iter_mut().zip(buf.chunks_exact(2)) { *o = 0.5 * (fr[0] + fr[1]); }
        self.mic.process(m);
        for (fr, v) in buf.chunks_exact_mut(2).zip(m.iter()) { fr[0] = *v; fr[1] = *v; }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rnnoise_removes_white_noise() {
        let p = MicParams { classic_nr: Some(1.0), ..Default::default() };
        let mut m = MicChain::new(p, Some(Box::new(Rnnoise::new())), None);
        let mut seed = 1u32;
        let mut buf: Vec<f32> = (0..144_000).map(|_| { seed = seed.wrapping_mul(1664525).wrapping_add(1013904223); (seed >> 8) as f32 / 16_777_216.0 * 0.004 - 0.002 }).collect(); // background-level noise
        let before = buf[96_000..].iter().map(|x| x * x).sum::<f32>();
        m.process(&mut buf);
        let after = buf[96_000..].iter().map(|x| x * x).sum::<f32>();
        assert!(after < before * 0.1, "{after} vs {before}");
    }

    fn tone_with_noise(n: usize) -> Vec<f32> {
        let mut seed = 7u32;
        (0..n).map(|i| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let t = i as f32 / 48_000.0;
            // Speech-like bursts (on 0.3 s, off 0.2 s) over steady noise.
            let on = (t % 0.5) < 0.3;
            (if on { 0.2 * (2.0 * std::f32::consts::PI * 220.0 * t).sin() } else { 0.0 }) + ((seed >> 8) as f32 / 16_777_216.0 - 0.5) * 0.01
        }).collect()
    }
    fn run(p: MicParams) -> Vec<f32> {
        let mut m = MicChain::new(p, Some(Box::new(Rnnoise::new())), Some(Box::new(Rnnoise::new())));
        let mut b = tone_with_noise(96_000);
        m.process(&mut b);
        b.split_off(48_000)
    }

    #[test]
    fn every_voice_control_changes_output() {
        let base = run(MicParams::default());
        let energy = base.iter().map(|x| x * x).sum::<f32>();
        let cases = [
            ("gate", MicParams { gate: Some(-20.0), ..Default::default() }),
            ("classic_nr", MicParams { classic_nr: Some(1.0), ..Default::default() }),
            ("ai_nc", MicParams { ai_nc: Some(1.0), ..Default::default() }),
            ("stabilizer", MicParams { stabilizer: Some(1.0), ..Default::default() }),
            ("impact", MicParams { impact: Some(1.0), ..Default::default() }),
            ("studio", MicParams { studio: Some(1.0), ..Default::default() }),
        ];
        for (name, p) in cases {
            // Energy of the difference to the unprocessed path, relative to the signal.
            let diff = run(p).iter().zip(&base).map(|(a, b)| (a - b).powi(2)).sum::<f32>() / energy;
            assert!(diff > 1e-4, "{name}: {diff}");
        }
    }

    #[test]
    fn flat_voice_preset_is_transparent_and_not_voice() {
        let p = MicParams::from_preset(&ogg_core::PresetData::flat_voice());
        assert!(!p.is_voice());
        assert_eq!(p.gate, None);
        let mut v = VoiceChain::new(MicChain::new(p, None, None), 4800);
        let mut b: Vec<f32> = (0..9600).map(|i| (i as f32 * 0.01).sin() * 0.3).collect();
        let orig = b.clone();
        for c in b.chunks_mut(960) { v.process(c); }
        // Nothing enabled: the signal passes (after the frame latency) at the same level.
        let rms = |x: &[f32]| (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt();
        assert!((rms(&b[4800..]) / rms(&orig[4800..]) - 1.0).abs() < 0.05);
    }

    /// Runs against the real Sonar DB when present: every Mic/Chat preset turns on exactly what it stores.
    #[test]
    fn sonar_voice_presets_load() {
        let src = ogg_core::sonar_db::default_path();
        if !src.exists() { return; }
        let tmp = std::env::temp_dir().join("ogg-sonar-voice-test.db");
        std::fs::copy(&src, &tmp).unwrap();
        let imp = ogg_core::sonar_db::import(&tmp).unwrap();
        let _ = std::fs::remove_file(&tmp);
        let mut n = 0;
        for pr in imp.presets.iter().filter(|p| matches!(p.channel, ogg_core::Channel::Mic | ogg_core::Channel::Chat)) {
            let d = &pr.data;
            let m = MicParams::from_preset(d);
            if !d.enabled() { assert_eq!(m, MicParams::default(), "{}", pr.name); continue; }
            let on = |t: Option<ogg_core::Toggle>| t.is_some_and(|t| t.enabled);
            assert_eq!(m.gate.is_some(), on(d.noise_gate_state), "{} gate", pr.name);
            assert_eq!(m.classic_nr.is_some(), on(d.noise_reduction_state), "{} nr", pr.name);
            assert_eq!(m.ai_nc.is_some(), on(d.noise_canceling_state), "{} ai", pr.name);
            assert_eq!(m.stabilizer.is_some(), on(d.volume_stabilizer_state), "{} stab", pr.name);
            assert_eq!(m.impact.is_some(), on(d.impact_noise_reduction_state), "{} impact", pr.name);
            n += 1;
        }
        eprintln!("checked {n} Sonar voice presets");
    }

    #[test]
    fn deepfilter_removes_white_noise() {
        let p = MicParams { ai_nc: Some(1.0), ..Default::default() };
        let mut m = MicChain::new(p, None, Some(Box::new(DeepFilter::new())));
        let mut seed = 1u32;
        let mut buf: Vec<f32> = (0..144_000).map(|_| { seed = seed.wrapping_mul(1664525).wrapping_add(1013904223); (seed >> 8) as f32 / 16_777_216.0 * 0.004 - 0.002 }).collect();
        let before = buf[96_000..].iter().map(|x| x * x).sum::<f32>();
        let t = std::time::Instant::now();
        m.process(&mut buf);
        eprintln!("DeepFilterNet3: 3 s of audio in {:?}", t.elapsed());
        let after = buf[96_000..].iter().map(|x| x * x).sum::<f32>();
        assert!(after < before * 0.1, "{after} vs {before}");
    }
}
