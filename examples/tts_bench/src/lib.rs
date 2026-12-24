//! tts_bench — the TTS feasibility measurement vehicle (AUDIOBOOK-PLAYER.md §0).
//!
//! This crate answers one question: can a TTS engine synthesize speech fast
//! enough to keep a playback buffer fed, in real time, on the GBA's 16.78 MHz
//! ARM7TDMI CPU?
//!
//! **Scaffold status**: no TTS engine is integrated yet. The structure follows
//! opus_spike / uli_bench patterns:
//!
//! - [`probe`]: the synthesis seam (stub until an engine is chosen)
//! - [`checksum`]: re-exported from `gba-playback` — FNV-1a 64 for output pins
//! - [`stats`]: division-free min/max/sum fold for cycle harness
//! - the benchmark corpus: `assets/moby-dick-stub.txt`, linked by `main.rs` and
//!   baked into a pinned module once that step exists
//!
//! ## What is reused rather than re-implemented
//!
//! The checksum is `crates/gba-playback`'s, not a local copy: an earlier draft of
//! this crate carried its own with a *different* offset basis, so its pins could
//! never meet any other pin in the repository. One implementation is the point.
//!
//! ## Sample rate
//!
//! This crate synthesizes audio in real time and decodes no codec, so no encoded
//! stream constrains the chain: the playback rate is a free variable and belongs to
//! whichever engine is being measured. [`rate::RATE_HZ`] declares a placeholder so
//! the scaffold builds and boots; it is not a claim about what TTS wants here.
//!
//! **Benchmark procedure** (once an engine is integrated):
//! 1. Host witness: synthesize corpus on host, pin output hash
//! 2. ROM decode proof: same synthesis on-target, verify hash matches
//! 3. Cycle harness: time synthesis inside IRQ-off windows
//! 4. Verdict: RTF = cycles / (samples × ticks_per_sample), target ≤ 1.0 — with any
//!    rate-conversion work reported separately from synthesis cost

#![cfg_attr(not(test), no_std)]
#![cfg_attr(not(test), forbid(unsafe_code))]

#[cfg(test)]
extern crate std;

#[cfg(target_arch = "arm")]
extern crate alloc;

/// FNV-1a 64-bit output pins — `crates/gba-playback`'s implementation.
///
/// Re-exported rather than duplicated, so there is one hash of a given byte
/// sequence. The module's own docs carry the rationale and the i16 fold rules;
/// `fold_i16le_stereo` there also *checks* that each sample fits 16 bits before
/// folding it, which a local copy did not.
pub use gba_playback::checksum;

/// The audio-chain geometry: `ticks_per_sample` is derived from [`RATE_HZ`] rather
/// than stated independently, and every figure below is arithmetic on the two.
///
/// ## The rate belongs to the engine being measured
///
/// Nothing here synthesizes or decodes a fixed format, so no stream dictates the
/// chain's rate — it is a free variable, and one of the knobs available for fitting
/// an engine's compute budget. [`RATE_HZ`] is a placeholder; configure it per engine.
///
/// An engine whose native rate differs from the chain's has three ways to bridge the
/// gap, in rough order of preference: **move the chain's rate** toward the engine's
/// (no conversion at all), **play at the mismatched rate** (free, but audio runs fast
/// or slow by the ratio — fine when the rates are close), or **resample** (costs
/// cycles per output sample, preserves pitch and tempo).
///
/// glottis-tts is an example of the first: it synthesizes at 22,050 Hz natively, and
/// `ticks_per_sample = 761` programs the chain to 22,046.276 Hz — within −0.3 cents,
/// inaudible, with no conversion anywhere.
///
/// **A non-power-of-two rate is expressible here.** Timer0's overflow amount is a
/// plain 16-bit register, so at `tps = 761` every sample period is *exactly* 761 CPU
/// cycles: the rate quantizes and holds for the whole track. What it costs instead is
/// the UI clock — `gba-playback`'s `nodiv::seconds_at` is a shift, exact only for
/// power-of-two rates, so such a rate needs a reciprocal multiply (the `bar_recip`
/// pattern) and carries a bounded ~1 s timing error unless its bake-time constant is
/// rounded.
pub mod rate {
    /// The GBA mixer clock: 16.78 MHz / 16 exactly, i.e. `2^24` Hz.
    ///
    /// `agb` 0.25.0 drives its mixer from this value (`sound/mixer/hw.rs:100`
    /// sets the reload as `16777216 / frequency`) without naming it.
    pub const MIXER_TICK_HZ: u32 = 16_777_216;

    /// The playback rate, Hz. **A starting point, not a recommendation.**
    ///
    /// This value exists so the scaffold has some working geometry to build and boot
    /// with; it is a fallback until an engine is integrated, and each TTS engine
    /// should be configured at whatever rate its own measurements point to.
    pub const RATE_HZ: u32 = 16_384;

    /// Timer ticks per output sample: `MIXER_TICK_HZ / RATE_HZ`, exact.
    ///
    /// Derived, not declared. This is timer0's overflow amount and the RTF
    /// denominator (`cycles / (samples × TICKS_PER_SAMPLE)`).
    pub const TICKS_PER_SAMPLE: u32 = MIXER_TICK_HZ / RATE_HZ;

    /// Samples per DMA period (one feeder chunk). Must be a whole number of
    /// 4-sample FIFO words, because the sound DMA transfers words.
    pub const CHUNK_SAMPLES: u32 = 512;

    /// Cycles one period of audio costs: `CHUNK_SAMPLES × TICKS_PER_SAMPLE`.
    pub const PERIOD_CYCLES: u32 = CHUNK_SAMPLES * TICKS_PER_SAMPLE;

    /// 32-bit words per DMA transfer: `CHUNK_SAMPLES / 4`.
    pub const DMA_WORDS: u32 = CHUNK_SAMPLES / 4;

    /// log2 of [`RATE_HZ`] — the shift arithmetic in `gba-playback::nodiv` needs
    /// the rate to be a power of two, which this clock is.
    pub const RATE_LOG2: u32 = 14;

    // The rate contract, checked here rather than trusted. These pin the
    // *arithmetic*: that the derived figures agree with the declared rate, and that
    // the shift-based UI clock is exact for a power-of-two clock.
    //
    // They are deliberately NOT a ban on non-power-of-two rates — `tps = 761` is a
    // legal timer reload and the point of the per-engine rule above. A rate that
    // does not divide [`MIXER_TICK_HZ`] exactly simply has to bring its own
    // reciprocal for `seconds_at`, which is why the exactness asserts below are
    // scoped to this module's declared clock rather than to every possible one.
    const _: () = assert!(MIXER_TICK_HZ == 1 << 24);
    const _: () = assert!(
        MIXER_TICK_HZ % RATE_HZ == 0,
        "this arm's rate must divide the mixer clock exactly"
    );
    const _: () = assert!(TICKS_PER_SAMPLE * RATE_HZ == MIXER_TICK_HZ);
    const _: () = assert!(1 << RATE_LOG2 == RATE_HZ);
    const _: () = assert!(RATE_HZ >= 8_192 && RATE_HZ <= 65_536);
    const _: () = assert!(
        CHUNK_SAMPLES % 4 == 0,
        "the sound DMA transfers whole words"
    );
    const _: () = assert!(DMA_WORDS * 4 == CHUNK_SAMPLES);

    /// Period length in milliseconds, derived from [`PERIOD_CYCLES`].
    ///
    /// Integer arithmetic on a compile-time constant: the ROM prints this once at
    /// boot, so the divide is not on any measured path.
    #[must_use]
    pub const fn period_ms() -> u32 {
        PERIOD_CYCLES * 1_000 / MIXER_TICK_HZ
    }

    /// Period length in milliseconds scaled by 100, for a two-decimal print without
    /// a float: `period_ms_x100()` of 3125 means 31.25 ms.
    ///
    /// Widened to `u64` because `PERIOD_CYCLES × 100_000` overflows `u32` at this
    /// clock (524,288 × 100,000); the result fits easily.
    #[must_use]
    pub const fn period_ms_x100() -> u32 {
        ((PERIOD_CYCLES as u64) * 100_000 / (MIXER_TICK_HZ as u64)) as u32
    }
}

pub mod probe;
pub mod stats;

// Backend modules are gated behind Cargo features. Only one backend is linked
// into any given ROM build. The default feature ("backend-stub") selects the
// stub source; future engines add their own features and modules here.
//
// Example for a future glottis backend:
//   #[cfg(feature = "backend-glottis")]
//   pub mod glottis_backend;
//
// Each backend module implements TtsSource and is selected at build time via
// --features. The measurement harness (synthesize_to_buffer, cycle windows)
// is generic over impl TtsSource, so it drives every backend identically.

// The corpus module will be generated by a bake step (see assets/README.md):
// it carries `assets/moby-dick-stub.txt` normalized to the engine's encoding, plus
// the FNV-1a pin the ROM checks before synthesizing. Until then `main.rs` links the
// text directly with `include_str!`, which proves the bytes reach the image but not
// that host and target synthesized the same thing.
// #[path = "corpus.rs"] pub mod corpus;
