//! RBJ Audio-EQ-Cookbook biquads: the same filter set Sonar names (see docs/re-notes.md).
use ogg_core::FilterType;
use std::f64::consts::PI;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Coeffs { pub b0: f32, pub b1: f32, pub b2: f32, pub a1: f32, pub a2: f32 }

impl Coeffs {
    pub const IDENTITY: Self = Self { b0: 1.0, b1: 0.0, b2: 0.0, a1: 0.0, a2: 0.0 };

    pub fn design(kind: FilterType, freq: f64, q: f64, gain_db: f64, fs: f64) -> Self {
        let f = freq.clamp(10.0, fs * 0.49);
        let q = q.max(0.05);
        let a = 10f64.powf(gain_db / 40.0);
        let w = 2.0 * PI * f / fs;
        let (sw, cw) = w.sin_cos();
        let al = sw / (2.0 * q);
        let sa = 2.0 * a.sqrt() * al;
        let (b0, b1, b2, a0, a1, a2) = match kind {
            FilterType::LowPass => ((1.0 - cw) / 2.0, 1.0 - cw, (1.0 - cw) / 2.0, 1.0 + al, -2.0 * cw, 1.0 - al),
            FilterType::HighPass => ((1.0 + cw) / 2.0, -(1.0 + cw), (1.0 + cw) / 2.0, 1.0 + al, -2.0 * cw, 1.0 - al),
            FilterType::BandPassPeakQ => (q * al, 0.0, -q * al, 1.0 + al, -2.0 * cw, 1.0 - al),
            FilterType::BandPassPeak0Db => (al, 0.0, -al, 1.0 + al, -2.0 * cw, 1.0 - al),
            FilterType::NotchFilter => (1.0, -2.0 * cw, 1.0, 1.0 + al, -2.0 * cw, 1.0 - al),
            FilterType::PeakingEq => (1.0 + al * a, -2.0 * cw, 1.0 - al * a, 1.0 + al / a, -2.0 * cw, 1.0 - al / a),
            FilterType::LowShelving => (
                a * ((a + 1.0) - (a - 1.0) * cw + sa), 2.0 * a * ((a - 1.0) - (a + 1.0) * cw), a * ((a + 1.0) - (a - 1.0) * cw - sa),
                (a + 1.0) + (a - 1.0) * cw + sa, -2.0 * ((a - 1.0) + (a + 1.0) * cw), (a + 1.0) + (a - 1.0) * cw - sa),
            FilterType::HighShelving => (
                a * ((a + 1.0) + (a - 1.0) * cw + sa), -2.0 * a * ((a - 1.0) + (a + 1.0) * cw), a * ((a + 1.0) + (a - 1.0) * cw - sa),
                (a + 1.0) - (a - 1.0) * cw + sa, 2.0 * ((a - 1.0) - (a + 1.0) * cw), (a + 1.0) - (a - 1.0) * cw - sa),
        };
        Self { b0: (b0 / a0) as f32, b1: (b1 / a0) as f32, b2: (b2 / a0) as f32, a1: (a1 / a0) as f32, a2: (a2 / a0) as f32 }
    }

    /// Magnitude response in dB at `freq` (for drawing the EQ curve).
    pub fn magnitude_db(&self, freq: f64, fs: f64) -> f64 {
        let w = 2.0 * PI * freq / fs;
        let (c1, s1, c2, s2) = (w.cos(), w.sin(), (2.0 * w).cos(), (2.0 * w).sin());
        let (b0, b1, b2, a1, a2) = (self.b0 as f64, self.b1 as f64, self.b2 as f64, self.a1 as f64, self.a2 as f64);
        let nr = b0 + b1 * c1 + b2 * c2; let ni = -(b1 * s1 + b2 * s2);
        let dr = 1.0 + a1 * c1 + a2 * c2; let di = -(a1 * s1 + a2 * s2);
        10.0 * ((nr * nr + ni * ni) / (dr * dr + di * di)).max(1e-30).log10()
    }
}

/// Stereo transposed direct form II biquad with per-block coefficient ramping (click-free changes).
#[derive(Clone, Copy, Debug)]
pub struct Biquad { cur: Coeffs, target: Coeffs, s: [[f32; 2]; 2] }

impl Biquad {
    pub fn new(c: Coeffs) -> Self { Self { cur: c, target: c, s: [[0.0; 2]; 2] } }
    pub fn set(&mut self, c: Coeffs) { self.target = c; }

    /// `buf` is interleaved with `ch` channels (1 or 2).
    pub fn process(&mut self, buf: &mut [f32], ch: usize) {
        let frames = buf.len() / ch;
        if frames == 0 { return; }
        let ramp = self.cur != self.target;
        let (c0, c1) = (self.cur, self.target);
        let step = 1.0 / frames as f32;
        for (i, fr) in buf.chunks_exact_mut(ch).enumerate() {
            let c = if ramp {
                let t = (i + 1) as f32 * step;
                let l = |a: f32, b: f32| a + (b - a) * t;
                Coeffs { b0: l(c0.b0, c1.b0), b1: l(c0.b1, c1.b1), b2: l(c0.b2, c1.b2), a1: l(c0.a1, c1.a1), a2: l(c0.a2, c1.a2) }
            } else { c0 };
            for (x, s) in fr.iter_mut().zip(self.s.iter_mut()) {
                let y = c.b0 * *x + s[0];
                s[0] = c.b1 * *x - c.a1 * y + s[1];
                s[1] = c.b2 * *x - c.a2 * y;
                *x = y;
            }
        }
        self.cur = self.target;
        for s in &mut self.s { for v in s { if v.abs() < 1e-20 { *v = 0.0; } } } // flush denormals
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const FS: f64 = 48_000.0;
    #[test]
    fn rbj_reference_points() {
        let p = Coeffs::design(FilterType::PeakingEq, 1000.0, 1.0, 6.0, FS);
        assert!((p.magnitude_db(1000.0, FS) - 6.0).abs() < 0.01);
        assert!(p.magnitude_db(20.0, FS).abs() < 0.1);
        let ls = Coeffs::design(FilterType::LowShelving, 100.0, 0.7071, -4.0, FS);
        assert!((ls.magnitude_db(10.0, FS) + 4.0).abs() < 0.1);
        assert!(ls.magnitude_db(10_000.0, FS).abs() < 0.05);
        let hs = Coeffs::design(FilterType::HighShelving, 8000.0, 0.7071, 3.0, FS);
        assert!((hs.magnitude_db(20_000.0, FS) - 3.0).abs() < 0.2);
        let hp = Coeffs::design(FilterType::HighPass, 100.0, 0.7071, 0.0, FS);
        assert!((hp.magnitude_db(100.0, FS) + 3.01).abs() < 0.05);
        let n = Coeffs::design(FilterType::NotchFilter, 1000.0, 2.0, 0.0, FS);
        assert!(n.magnitude_db(1000.0, FS) < -60.0);
    }
    #[test]
    fn time_domain_matches_magnitude() {
        let c = Coeffs::design(FilterType::PeakingEq, 1000.0, 1.0, 6.0, FS);
        let mut bq = Biquad::new(c);
        let mut buf: Vec<f32> = (0..96_000).map(|i| (2.0 * std::f32::consts::PI * 1000.0 * (i / 2) as f32 / 48_000.0).sin()).collect();
        bq.process(&mut buf, 2);
        let tail = &buf[48_000..];
        let rms = (tail.iter().map(|x| x * x).sum::<f32>() / tail.len() as f32).sqrt();
        assert!((crate::lin_to_db(rms / std::f32::consts::FRAC_1_SQRT_2) - 6.0).abs() < 0.05);
    }
}
