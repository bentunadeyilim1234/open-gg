//! Per-channel render chain built from a Sonar preset.
use crate::biquad::{Biquad, Coeffs};
use crate::dynamics::Agc;
use crate::{db_to_lin, SAMPLE_RATE};
use ogg_core::{FilterType, PresetData};

pub const MAX_FILTERS: usize = 13; // 10 parametric + bass, voice, treble

/// Plain-data chain settings. Built off the audio thread, copied in without allocation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChainParams {
    pub coeffs: [Coeffs; MAX_FILTERS],
    pub gain_db: f32,
    /// (target dB, strength) when smart volume / stabilizer is on.
    pub agc: Option<(f32, f32)>,
    pub surround: bool,
    /// Virtual speaker (azimuth deg, gain dB) in 7.1 order FL FR C LFE BL BR SL SR.
    pub speakers: [(f32, f32); 8],
}

impl Default for ChainParams {
    fn default() -> Self { Self { coeffs: [Coeffs::IDENTITY; MAX_FILTERS], gain_db: 0.0, agc: None, surround: false, speakers: crate::surround::DEFAULT_SPEAKERS } }
}

// shortcut: Sonar's bass/voice/treble corner frequencies live inside Sonar.APO.dll and are not recovered yet;
// these are typical values. Measure Sonar's response and replace (docs/re-notes.md).
const BASS: (FilterType, f64, f64) = (FilterType::LowShelving, 100.0, 0.7071);
const VOICE: (FilterType, f64, f64) = (FilterType::PeakingEq, 2500.0, 1.0);
const TREBLE: (FilterType, f64, f64) = (FilterType::HighShelving, 8000.0, 0.7071);

impl ChainParams {
    pub fn from_preset(d: &PresetData) -> Self {
        let mut p = Self::default();
        if !d.enabled() { return p; }
        let fs = SAMPLE_RATE as f64;
        let mut n = 0;
        if let Some(eq) = d.parametric_eq.as_ref().filter(|e| e.enabled) {
            for (_, f) in eq.ordered().into_iter().filter(|(_, f)| f.enabled).take(10) {
                p.coeffs[n] = Coeffs::design(f.kind, f.frequency, f.q_factor, f.gain, fs);
                n += 1;
            }
        }
        for (t, (kind, freq, q)) in [(d.bass_boost_state, BASS), (d.voice_clarity_state, VOICE), (d.treble_boost_state, TREBLE)] {
            if let Some(t) = t.filter(|t| t.enabled && t.value != 0.0) {
                p.coeffs[n] = Coeffs::design(kind, freq, q, t.value, fs);
                n += 1;
            }
        }
        p.gain_db = d.general_gain.unwrap_or(0.0) as f32;
        if let Some(sv) = d.smart_volume.as_ref().filter(|s| s.enabled) {
            let target = match sv.loudness.as_str() { "quiet" => -26.0, "loud" => -14.0, _ => -20.0 };
            p.agc = Some((target, (sv.volume_level as f32).clamp(0.2, 1.0)));
        }
        p.surround = d.virtual_surround_state.unwrap_or(false);
        if let Some(ch) = &d.virtual_surround_channels {
            for (i, key) in ["frontLeft", "frontRight", "center", "subWoofer", "rearLeft", "rearRight", "sideLeft", "sideRight"].iter().enumerate() {
                if let Some(c) = ch.get(*key) { p.speakers[i] = (c.position as f32, c.gain as f32); }
            }
        }
        p
    }

    /// Total EQ response in dB at `freq` (UI curve).
    pub fn response_db(&self, freq: f64) -> f64 {
        self.coeffs.iter().map(|c| c.magnitude_db(freq, SAMPLE_RATE as f64)).sum::<f64>() + self.gain_db as f64
    }
}

/// Stereo render chain. Owns all state; `set` and `process` never allocate.
pub struct RenderChain { params: ChainParams, filters: [Biquad; MAX_FILTERS], gain: f32, agc: Option<Agc> }

impl RenderChain {
    pub fn new(p: ChainParams) -> Self {
        let mut s = Self { params: p, filters: [Biquad::new(Coeffs::IDENTITY); MAX_FILTERS], gain: db_to_lin(p.gain_db), agc: None };
        for (f, c) in s.filters.iter_mut().zip(p.coeffs) { *f = Biquad::new(c); }
        s.agc = p.agc.map(|(t, st)| Agc::new(t, st));
        s
    }
    pub fn params(&self) -> &ChainParams { &self.params }
    pub fn set(&mut self, p: ChainParams) {
        for (f, c) in self.filters.iter_mut().zip(p.coeffs) { f.set(c); }
        if p.agc != self.params.agc { self.agc = p.agc.map(|(t, s)| Agc::new(t, s)); }
        self.params = p;
    }
    pub fn process(&mut self, buf: &mut [f32]) {
        // 13 stereo biquads cost well under 0.1% of a core; not worth skipping identity ones.
        for f in &mut self.filters { f.process(buf, 2); }
        let target = db_to_lin(self.params.gain_db);
        let frames = (buf.len() / 2).max(1) as f32;
        let step = (target - self.gain) / frames;
        for fr in buf.chunks_exact_mut(2) { self.gain += step; fr[0] *= self.gain; fr[1] *= self.gain; }
        self.gain = target;
        if let Some(a) = &mut self.agc { a.process(buf, 2); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn flat_and_disabled_presets_are_identity() {
        let p = ChainParams::from_preset(&PresetData::flat());
        assert!(p.coeffs.iter().all(|c| (c.magnitude_db(1000.0, 48_000.0)).abs() < 1e-6));
        let mut d = PresetData::flat();
        d.parametric_eq.as_mut().unwrap().set(1, ogg_core::Filter { gain: 6.0, ..Default::default() });
        assert!((ChainParams::from_preset(&d).response_db(1000.0) - 6.0).abs() < 0.01);
        d.global_enable_state = Some(false);
        assert_eq!(ChainParams::from_preset(&d), ChainParams::default());
    }

    /// The processed signal must follow the computed curve (what the UI draws).
    #[test]
    fn processing_matches_response() {
        let mut d = PresetData::flat();
        let eq = d.parametric_eq.as_mut().unwrap();
        eq.set(1, ogg_core::Filter { frequency: 140.0, gain: 4.0, q_factor: 0.6, ..Default::default() });
        eq.set(2, ogg_core::Filter { frequency: 5060.0, gain: -3.0, q_factor: 3.6, ..Default::default() });
        let p = ChainParams::from_preset(&d);
        for f in [60.0, 140.0, 1000.0, 5060.0] {
            let mut c = RenderChain::new(p);
            let mut buf: Vec<f32> = (0..48_000).flat_map(|i| { let v = (i as f64 * 2.0 * std::f64::consts::PI * f / 48_000.0).sin() as f32 * 0.1; [v, v] }).collect();
            c.process(&mut buf);
            let tail = &buf[48_000..];
            let peak = tail.iter().fold(0f32, |m, x| m.max(x.abs()));
            let got = 20.0 * (peak as f64 / 0.1).log10();
            assert!((got - p.response_db(f)).abs() < 0.1, "{f} Hz: {got:.2} vs {:.2}", p.response_db(f));
        }
    }
}
