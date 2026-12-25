//! The glottis backend's chain clock (#304) — **clock only; the engine is not
//! yet vendored** (the source placeholder lives in `probe::GlottisSource`).
//!
//! glottis-tts synthesizes at 22,050 Hz natively. Rather than resample, this
//! backend declares timer0's reload at **761**, programming the chain to
//! 22,046.276 Hz — within −0.3 cents of native, inaudible, with no conversion
//! anywhere (README §"Worked example: glottis-tts at ticks_per_sample = 761").
//!
//! This is the declaration #304 exists to make expressible: under the old
//! rate-first module, `RATE_HZ` near 22 kHz tripped the power-of-two asserts and
//! was a **build failure, not a measurement**. It compiles now, and the two
//! figures that matter are pinned below rather than trusted.

use crate::rate;

/// The glottis backend's chain clock: timer0 reload 761 → 22,046.276 Hz.
pub struct GlottisClock;

impl rate::Clock for GlottisClock {
    const TICKS_PER_SAMPLE: u16 = 761;
    const CHUNK_SAMPLES: u32 = 512;
}

// The per-declaration contract, checked here rather than trusted (#304).
const _: () = rate::check::<GlottisClock>();

// The worked example's figures, pinned so a change to the reload is a compile
// error rather than a silent drift away from glottis's native rate.
//
// 16,777,216 / 761 = 22,046.2759… Hz → 22,046,275 milli-Hz (truncated).
const _: () = assert!(rate::rate_of_x1000::<GlottisClock>() == 22_046_275);
// Error against glottis's native 22,050 Hz, on the *truncated* rate the module
// derives: (22,046 − 22,050) × 10⁶ / 22,050 = −181 ppm ≈ −0.3 cents — the
// README's "within −0.3 cents", as a number. (The exact rate 22,046.276 Hz is
// −170 ppm; both round to the same inaudible third of a cent.)
const _: () = assert!(rate::rate_error_ppm_of::<GlottisClock>(22_050) == -181);
// 22,046 Hz is not a power of two: there is no shift for `nodiv::seconds_at`,
// and a consumer must bring its own reciprocal (`bar_recip`) — the bounded ~1 s
// UI-timing cost documented in `rate`'s docs. Pinned so nothing here ever grows
// a wrong shift.
const _: () = assert!(!rate::rate_is_pow2::<GlottisClock>());
