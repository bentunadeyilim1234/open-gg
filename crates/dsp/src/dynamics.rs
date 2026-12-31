//! Level-dependent processors. All take interleaved buffers; detection uses the loudest channel.
use crate::{db_to_lin, lin_to_db, tc};

#[inline]
fn frame_peak(fr: &[f32]) -> f32 { fr.iter().fold(0.0f32, |m, x| m.max(x.abs())) }

/// Noise gate with hold. `auto` tracks the noise floor and sets the threshold above it
/// (Sonar's "automatic noise gate").
#[derive(Clone, Debug)]
pub struct Gate {
    pub threshold_db: f32,
    pub auto: bool,
    env: f32, gain: f32, hold: u32, floor_db: f32,
    a_env: f32, r_env: f32, a_gain: f32, r_gain: f32, hold_len: u32, range: f32,
}

impl Gate {
    pub fn new(threshold_db: f32, auto: bool) -> Self {
        Self { threshold_db, auto, env: 0.0, gain: 1.0, hold: 0, floor_db: -70.0,
            a_env: tc(1.0), r_env: tc(50.0), a_gain: tc(2.0), r_gain: tc(120.0), hold_len: (0.08 * crate::SAMPLE_RATE) as u32, range: db_to_lin(-80.0) }
    }
    pub fn process(&mut self, buf: &mut [f32], ch: usize) {
        for fr in buf.chunks_exact_mut(ch) {
            let p = frame_peak(fr);
            self.env = if p > self.env { p + self.a_env * (self.env - p) } else { p + self.r_env * (self.env - p) };
            let env_db = lin_to_db(self.env);
            let thr = if self.auto {
                // Floor follows quiet parts quickly, rises slowly (~3 dB/s), so speech never becomes the floor.
                // Digital silence (a muted mic) is no noise floor: following it down would hold the gate open for a minute.
                self.floor_db = if env_db < self.floor_db { env_db.max(-70.0) } else { self.floor_db + 3.0 / crate::SAMPLE_RATE };
                self.floor_db + 12.0
            } else { self.threshold_db };
            let open = env_db > thr;
            if open { self.hold = self.hold_len; } else if self.hold > 0 { self.hold -= 1; }
            let target = if open || self.hold > 0 { 1.0 } else { self.range };
            let k = if target > self.gain { self.a_gain } else { self.r_gain };
            self.gain = target + k * (self.gain - target);
            for x in fr.iter_mut() { *x *= self.gain; }
        }
    }
}

/// Slow automatic gain control towards a target loudness: Sonar's volume stabilizer and smart volume.
#[derive(Clone, Debug)]
pub struct Agc { pub target_db: f32, pub max_boost_db: f32, pub max_cut_db: f32, ms: f32, gain_db: f32, a_ms: f32, a_up: f32, a_down: f32 }

impl Agc {
    /// `strength` 0..1 scales how far the gain may move.
    pub fn new(target_db: f32, strength: f32) -> Self {
        let s = strength.clamp(0.0, 1.0);
        Self { target_db, max_boost_db: 15.0 * s, max_cut_db: 20.0 * s, ms: 0.0, gain_db: 0.0, a_ms: tc(400.0), a_up: tc(1500.0), a_down: tc(150.0) }
    }
    pub fn process(&mut self, buf: &mut [f32], ch: usize) {
        for fr in buf.chunks_exact_mut(ch) {
            let p = fr.iter().map(|x| x * x).sum::<f32>() / ch as f32;
            self.ms = p + self.a_ms * (self.ms - p);
            let lvl = 10.0 * self.ms.max(1e-12).log10();
            // Don't pump silence up.
            let want = if lvl < -60.0 { 0.0 } else { (self.target_db - lvl).clamp(-self.max_cut_db, self.max_boost_db) };
            let k = if want > self.gain_db { self.a_up } else { self.a_down };
            self.gain_db = want + k * (self.gain_db - want);
            let g = db_to_lin(self.gain_db);
            for x in fr.iter_mut() { *x *= g; }
        }
    }
}

/// Attenuates sudden loud transients (keyboard clicks, desk hits): Sonar's "impact noise reduction".
#[derive(Clone, Debug)]
pub struct ImpactSuppressor { strength: f32, fast: f32, slow: f32, gain: f32, a_fast: f32, a_slow: f32, rel: f32 }

impl ImpactSuppressor {
    pub fn new(strength: f32) -> Self {
        Self { strength: strength.clamp(0.0, 1.0), fast: 0.0, slow: 0.0, gain: 1.0, a_fast: tc(0.5), a_slow: tc(80.0), rel: tc(60.0) }
    }
    pub fn process(&mut self, buf: &mut [f32], ch: usize) {
        let ratio = 4.0 - 2.5 * self.strength; // trigger when fast envelope exceeds slow by this factor
        for fr in buf.chunks_exact_mut(ch) {
            let p = frame_peak(fr);
            self.fast = p + self.a_fast * (self.fast - p);
            self.slow = p + self.a_slow * (self.slow - p);
            let target = if self.fast > ratio * self.slow.max(1e-4) { ((ratio * self.slow) / self.fast).max(1.0 - self.strength) } else { 1.0 };
            self.gain = if target < self.gain { target } else { target + self.rel * (self.gain - target) };
            for x in fr.iter_mut() { *x *= self.gain; }
        }
    }
}

/// Peak limiter at `ceiling_db`, instant attack, hard clip as the last guard.
#[derive(Clone, Debug)]
pub struct Limiter { ceiling: f32, gain: f32, rel: f32 }

impl Limiter {
    pub fn new(ceiling_db: f32) -> Self { Self { ceiling: db_to_lin(ceiling_db), gain: 1.0, rel: tc(80.0) } }
    pub fn process(&mut self, buf: &mut [f32], ch: usize) {
        for fr in buf.chunks_exact_mut(ch) {
            let p = frame_peak(fr);
            self.gain = 1.0 + self.rel * (self.gain - 1.0);
            if p * self.gain > self.ceiling { self.gain = self.ceiling / p; }
            for x in fr.iter_mut() { *x = (*x * self.gain).clamp(-1.0, 1.0); }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sine(amp: f32, n: usize) -> Vec<f32> { (0..n).map(|i| amp * (i as f32 * 0.05).sin()).collect() }
    fn peak(b: &[f32]) -> f32 { b.iter().fold(0.0f32, |m, x| m.max(x.abs())) }

    #[test]
    fn gate_closes_below_threshold_and_opens_above() {
        let mut g = Gate::new(-40.0, false);
        let mut quiet = sine(0.001, 48_000); g.process(&mut quiet, 1);
        assert!(peak(&quiet[40_000..]) < 1e-5);
        let mut loud = sine(0.5, 48_000); g.process(&mut loud, 1);
        assert!(peak(&loud[24_000..]) > 0.49);
    }
    #[test]
    fn auto_gate_closes_again_soon_after_digital_silence() {
        let mut g = Gate::new(-60.0, true);
        let mut seed = 1u32;
        let mut noise = || -> Vec<f32> { (0..48_000).map(|_| { seed = seed.wrapping_mul(1664525).wrapping_add(1013904223); ((seed >> 8) as f32 / 16_777_216.0 - 0.5) * 0.01 }).collect() };
        g.process(&mut vec![0.0; 96_000], 1);
        for _ in 0..8 { g.process(&mut noise(), 1); }
        let mut b = noise(); g.process(&mut b, 1);
        assert!(peak(&b) < 1e-4, "{}", peak(&b));
    }
    #[test]
    fn limiter_caps_peaks() {
        let mut l = Limiter::new(-1.0);
        let mut b = sine(2.0, 48_000); l.process(&mut b, 2);
        assert!(peak(&b) <= db_to_lin(-1.0) + 1e-4);
    }
    #[test]
    fn agc_moves_quiet_signal_towards_target() {
        let mut a = Agc::new(-20.0, 1.0);
        let mut b = sine(0.01, 480_000); a.process(&mut b, 1);
        let t = &b[400_000..];
        let rms = (t.iter().map(|x| x * x).sum::<f32>() / t.len() as f32).sqrt();
        assert!(lin_to_db(rms) > -30.0, "{}", lin_to_db(rms));
    }
}
