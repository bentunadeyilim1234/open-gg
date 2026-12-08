//! "Studio voice": broadcast-style polish for a mono voice, no model and no extra memory.
//! High-pass 80 Hz -> de-esser -> compressor -> warmth / presence / air EQ. One strength 0..1 scales it all.
use crate::biquad::{Biquad, Coeffs};
use crate::{db_to_lin, lin_to_db, tc, SAMPLE_RATE};
use ogg_core::FilterType;

pub struct StudioVoice {
    strength: f32,
    hpf: Biquad,
    split: Biquad,       // low part of the de-esser band split (high = x - low)
    sib_env: f32, all_env: f32, deess_gain: f32,
    comp_env: f32, comp_gain_db: f32,
    eq: [Biquad; 3],
}

fn coeffs(kind: FilterType, f: f64, q: f64, g: f64) -> Coeffs { Coeffs::design(kind, f, q, g, SAMPLE_RATE as f64) }

impl StudioVoice {
    pub fn new(strength: f32) -> Self {
        let mut v = Self {
            strength: -1.0,
            hpf: Biquad::new(coeffs(FilterType::HighPass, 80.0, 0.707, 0.0)),
            split: Biquad::new(coeffs(FilterType::LowPass, 5500.0, 0.707, 0.0)),
            sib_env: 0.0, all_env: 0.0, deess_gain: 1.0, comp_env: 0.0, comp_gain_db: 0.0,
            eq: [Biquad::new(Coeffs::IDENTITY); 3],
        };
        v.set(strength);
        v
    }

    pub fn set(&mut self, s: f32) {
        let s = s.clamp(0.0, 1.0);
        if s == self.strength { return; }
        self.strength = s;
        let s = s as f64;
        self.eq[0].set(coeffs(FilterType::PeakingEq, 160.0, 0.9, 2.0 * s));      // warmth
        self.eq[1].set(coeffs(FilterType::PeakingEq, 4000.0, 0.8, 3.0 * s));     // presence
        self.eq[2].set(coeffs(FilterType::HighShelving, 10_000.0, 0.7, 3.0 * s)); // air
    }

    /// One mono buffer in place.
    pub fn process(&mut self, buf: &mut [f32]) {
        let s = self.strength;
        self.hpf.process(buf, 1);
        let (fast, slow, rel) = (tc(2.0), tc(10.0), tc(120.0));
        // Compressor: threshold -26 dBFS, ratio up to 4:1, makeup about half the reduction at the threshold.
        let ratio = 1.0 + 3.0 * s;
        let makeup = 4.0 * s;
        for x in buf.iter_mut() {
            // De-esser: duck the part above 5.5 kHz when it dominates (sibilance).
            let mut lo = [*x];
            self.split.process(&mut lo, 1);
            let hi = *x - lo[0];
            self.sib_env = (hi * hi).max(self.sib_env * fast);
            self.all_env = (*x * *x).max(self.all_env * slow);
            let excess = self.sib_env / (self.all_env + 1e-9);
            let want = if excess > 0.45 { (0.45 / excess).sqrt().max(db_to_lin(-10.0 * s)) } else { 1.0 };
            self.deess_gain = if want < self.deess_gain { want } else { want + (self.deess_gain - want) * rel };
            let y = lo[0] + hi * (1.0 - (1.0 - self.deess_gain) * s);
            // Compressor (RMS-ish envelope, smooth gain).
            self.comp_env = y * y + (self.comp_env - y * y) * tc(10.0);
            let lvl = lin_to_db(self.comp_env.sqrt());
            let target = if lvl > -26.0 { -(lvl + 26.0) * (1.0 - 1.0 / ratio) } else { 0.0 };
            let a = if target < self.comp_gain_db { tc(5.0) } else { rel };
            self.comp_gain_db = target + (self.comp_gain_db - target) * a;
            *x = y * db_to_lin(self.comp_gain_db + makeup);
        }
        for b in &mut self.eq { b.process(buf, 1); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn tone(f: f32, amp: f32, n: usize) -> Vec<f32> { (0..n).map(|i| amp * (2.0 * std::f32::consts::PI * f * i as f32 / SAMPLE_RATE).sin()).collect() }
    fn rms(x: &[f32]) -> f32 { (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt() }

    #[test]
    fn removes_rumble_and_evens_out_level() {
        let mut v = StudioVoice::new(1.0);
        let mut rumble = tone(30.0, 0.3, 48_000);
        v.process(&mut rumble);
        assert!(rms(&rumble[24_000..]) < 0.3 * 0.707 * 0.25, "30 Hz rumble should drop >12 dB");

        // Loud and quiet speech-band tones end up closer together than they started (12 dB apart).
        let (mut loud, mut quiet) = (tone(500.0, 0.5, 48_000), tone(500.0, 0.125, 48_000));
        StudioVoice::new(1.0).process(&mut loud);
        StudioVoice::new(1.0).process(&mut quiet);
        let spread = lin_to_db(rms(&loud[24_000..])) - lin_to_db(rms(&quiet[24_000..]));
        assert!(spread < 9.0, "spread {spread} dB");
    }

    #[test]
    fn zero_strength_is_only_the_high_pass() {
        let mut v = StudioVoice::new(0.0);
        let mut x = tone(1000.0, 0.3, 48_000);
        v.process(&mut x);
        assert!((rms(&x[24_000..]) / (0.3 * 0.707) - 1.0).abs() < 0.02);
    }
}
