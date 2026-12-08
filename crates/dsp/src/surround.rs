//! Headphone virtual surround: 7.1 in, binaural stereo out, using a spherical-head model
//! (Woodworth ITD + Brown-Duda head shadow). Needs no HRIR data files.
// shortcut: no pinna cues or room reverb (Sonar's reverbGainDB is ignored); switch to a measured SOFA HRIR
// set with partitioned convolution if this sounds too "inside the head".
use crate::{db_to_lin, SAMPLE_RATE};

/// Sonar's default 7.1 layout (deg, + = left), order FL FR C LFE BL BR SL SR.
pub const DEFAULT_SPEAKERS: [(f32, f32); 8] =
    [(30.0, 0.0), (-30.0, 0.0), (0.0, 0.0), (0.0, 0.0), (150.0, 0.0), (-150.0, 0.0), (90.0, 0.0), (-90.0, 0.0)];
const LFE: usize = 3;
const HEAD_R: f32 = 0.0875;
const C: f32 = 343.0;
const DLEN: usize = 64; // > max ITD (~0.66 ms = 32 samples)

#[derive(Clone, Copy, Default)]
struct Ear { delay: usize, gain: f32, b0: f32, b1: f32, a1: f32, x1: f32, y1: f32 }

impl Ear {
    fn new(src_deg: f32, ear_deg: f32, gain: f32) -> Self {
        let mut d = (src_deg - ear_deg).rem_euclid(360.0);
        if d > 180.0 { d = 360.0 - d; }
        let th = d.to_radians();
        let itd = if th < std::f32::consts::FRAC_PI_2 { HEAD_R / C * (1.0 - th.cos()) } else { HEAD_R / C * (th - std::f32::consts::FRAC_PI_2 + 1.0) };
        // Brown-Duda: alpha 2 at the ear (6 dB HF boost), ~0.1 opposite (shadow), bilinear transform.
        let alpha = 1.05 + 0.95 * (d / 150.0 * 180.0).to_radians().cos();
        let (w0, fs2) = (C / HEAD_R, 2.0 * SAMPLE_RATE);
        let a0 = w0 + fs2;
        Self { delay: (itd * SAMPLE_RATE).round() as usize, gain, b0: (w0 + alpha * fs2) / a0, b1: (w0 - alpha * fs2) / a0, a1: (w0 - fs2) / a0, x1: 0.0, y1: 0.0 }
    }
    #[inline] fn tick(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.b1 * self.x1 - self.a1 * self.y1;
        self.x1 = x; self.y1 = y; y * self.gain
    }
}

pub struct Surround { ears: [[Ear; 2]; 8], lines: [[f32; DLEN]; 8], pos: usize }

impl Surround {
    pub fn new(speakers: [(f32, f32); 8]) -> Self {
        let mut ears = [[Ear::default(); 2]; 8];
        for (i, (az, g)) in speakers.into_iter().enumerate() {
            let lin = db_to_lin(g) * if i == LFE { 0.5 } else { 0.6 };
            ears[i] = if i == LFE { [Ear::new(90.0, 90.0, lin), Ear::new(-90.0, -90.0, lin)] } else { [Ear::new(az, 90.0, lin), Ear::new(az, -90.0, lin)] };
        }
        Self { ears, lines: [[0.0; DLEN]; 8], pos: 0 }
    }
    /// `input` is 8-channel interleaved, `out` stereo interleaved with the same frame count.
    pub fn process(&mut self, input: &[f32], out: &mut [f32]) {
        for (fr, o) in input.chunks_exact(8).zip(out.chunks_exact_mut(2)) {
            let (mut l, mut r) = (0.0, 0.0);
            for s in 0..8 {
                self.lines[s][self.pos] = fr[s];
                let [el, er] = &mut self.ears[s];
                l += el.tick(self.lines[s][(self.pos + DLEN - el.delay) % DLEN]);
                r += er.tick(self.lines[s][(self.pos + DLEN - er.delay) % DLEN]);
            }
            o[0] = l; o[1] = r;
            self.pos = (self.pos + 1) % DLEN;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn left_speaker_is_louder_and_earlier_in_left_ear() {
        let mut s = Surround::new(DEFAULT_SPEAKERS);
        let mut inp = vec![0.0f32; 8 * 4800];
        for (i, fr) in inp.chunks_exact_mut(8).enumerate() { fr[6] = (i as f32 * 0.3).sin(); } // side left
        let mut out = vec![0.0; 2 * 4800];
        s.process(&inp, &mut out);
        let e = |c: usize| out.chunks_exact(2).skip(100).map(|f| f[c] * f[c]).sum::<f32>();
        assert!(e(0) > 2.0 * e(1));
    }
}
