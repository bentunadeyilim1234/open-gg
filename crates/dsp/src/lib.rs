//! Real-time DSP. Nothing here allocates in `process*`; build new chains off the audio thread and swap them in.
pub mod biquad;
pub mod chain;
pub mod dynamics;
pub mod mic;
pub mod surround;
pub mod voice;

pub const SAMPLE_RATE: f32 = 48_000.0;

#[inline] pub fn db_to_lin(db: f32) -> f32 { 10f32.powf(db / 20.0) }
#[inline] pub fn lin_to_db(x: f32) -> f32 { 20.0 * x.max(1e-9).log10() }
/// One-pole smoothing coefficient for a time constant in ms.
#[inline] pub fn tc(ms: f32) -> f32 { (-1.0 / (ms * 0.001 * SAMPLE_RATE)).exp() }
