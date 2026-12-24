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
//! - [`assets`]: embedded corpus + pins (generated, not yet present)
//!
//! ## What is reused rather than re-implemented
//!
//! The checksum is `crates/gba-playback`'s, not a local copy. That crate's FNV-1a
//! 64 offset basis (`0xCBF4_3CE9_5DE6_84B7`) is the one the FLAC/ULI reference
//! blobs are pinned against; an earlier draft of this crate carried its own copy
//! with a *different* basis, which meant its pins could never meet any other pin
//! in the repository. One implementation is the whole point.
//!
//! ## Sample rate is a per-engine decision
//!
//! This crate benchmarks TTS engines, so the fair comparison measures each one at
//! a rate that **minimizes its resampling cost** — a cycle spent converting samples
//! is a cycle the engine did not spend synthesizing, and charging one engine for a
//! conversion another never needs makes their numbers incomparable.
//!
//! The clock is therefore a property of the backend, chosen when that backend is
//! wired up. [`rate`] holds the scaffold's default arm (16,384 Hz, the product
//! clock every existing cost figure is priced at) and derives its geometry from it;
//! an engine declares its own rate alongside its measured numbers.
//!
//! The worked example is glottis-tts: it synthesizes at 22,050 Hz natively, and
//! `ticks_per_sample = 761` plays that with **no resampling**, within −0.3 cents of
//! native pitch. Resampling to the canonical 16 kHz instead costs ~0.8–2% of an
//! audio period — worth paying only if the engine has the headroom for it. See
//! [`rate`] for both sides, and the README's "Sample rate" section for the full
//! reasoning.
//!
//! **Benchmark procedure** (once an engine is integrated):
//! 1. Host witness: synthesize corpus on host, pin output hash
//! 2. ROM decode proof: same synthesis on-target, verify hash matches
//! 3. Cycle harness: time synthesis inside IRQ-off windows
//! 4. Verdict: RTF = cycles / (samples × ticks_per_sample), target ≤ 1.0 — with any
//!    resampling reported separately from synthesis cost

#![cfg_attr(not(test), no_std)]
#![cfg_attr(not(test), forbid(unsafe_code))]

#[cfg(test)]
extern crate std;

#[cfg(target_arch = "arm")]
extern crate alloc;

/// FNV-1a 64-bit output pins — `crates/gba-playback`'s implementation.
///
/// Re-exported rather than duplicated, so a TTS output pin and a FLAC/ULI
/// reference pin are the same hash of the same bytes. The module's own docs
/// carry the anti-corruption rationale and the i16 fold rules; `fold_i16le_stereo`
/// there also *checks* that each sample fits 16 bits before folding it, which a
/// local copy did not.
pub use gba_playback::checksum;

/// The audio-chain geometry this crate plays at — **derived, never transcribed**.
///
/// The arithmetic is `examples/album_player/src/geometry.rs`'s, restated here only
/// because that module lives inside the album app and §2.2 forbids reaching into
/// another example's sources. What is *not* restated is the shape of it:
/// `ticks_per_sample` is a consequence of the declared rate rather than an
/// independent constant, and every figure downstream is arithmetic on those two.
///
/// ## The rate is a per-engine choice
///
/// This crate benchmarks TTS engines, and the fair comparison measures each one at
/// a rate that minimizes *its* resampling cost — a cycle spent converting is a
/// cycle the engine did not spend synthesizing. So the clock belongs to the
/// backend, not to this module.
///
/// The worked example is glottis-tts, which synthesizes at 22,050 Hz natively:
/// `ticks_per_sample = 761` plays that with **no resampling at all**, landing
/// within −0.3 cents of native pitch (~20× below the pitch JND). Resampling it to
/// the 16 kHz product clock instead costs ~0.8–2% of an audio period on a linear
/// interpolator — affordable, but not free, and not something to charge to one
/// engine while another needs no conversion.
///
/// **A non-power-of-two rate is expressible here.** Timer0's overflow amount is a
/// plain 16-bit register, so at `tps = 761` every sample period is *exactly* 761
/// CPU cycles: the rate quantizes to 22,046.276 Hz and holds there for the whole
/// track, with no accumulating error. What it costs instead is the UI clock —
/// `gba-playback`'s `nodiv::seconds_at` is a shift, exact only for power-of-two
/// rates, so such a rate needs a reciprocal multiply (the `bar_recip` pattern) and
/// carries a bounded ~1 s timing error unless its bake-time constant is rounded.
///
/// The asserts below therefore pin the *arithmetic* — that the declared rate is
/// consistent with its derived geometry, and that the shift-based clock stays exact
/// for the power-of-two clocks this module ships. They deliberately do **not**
/// forbid a non-power-of-two rate; supplying one means declaring it here together
/// with its reciprocal constant.
pub mod rate {
    /// The GBA mixer clock: 16.78 MHz / 16 exactly, i.e. `2^24` Hz.
    ///
    /// `agb` 0.25.0 drives its mixer from this value (`sound/mixer/hw.rs:100`
    /// sets the reload as `16777216 / frequency`) without naming it; the shipped
    /// product geometry states it at `examples/flac_integration/src/geometry.rs:59`
    /// for the same reason.
    pub const MIXER_TICK_HZ: u32 = 16_777_216;

    /// The declared playback rate, Hz: the FLAC product clock.
    ///
    /// This is the scaffold's **default arm**, not a ruling that every engine plays
    /// here. `AUDIOBOOK-PLAYER.md` §9.3 recommends starting TTS at 16 kHz ("proven
    /// feasible"), and it is the clock every existing cost figure in this repository
    /// is priced at — so it is the right default while no engine is integrated, and
    /// the one a backend with spare compute should move to.
    ///
    /// A backend whose native rate differs pays for a resample to get here; see the
    /// module docs for glottis's 22,050 Hz case and why `ticks_per_sample = 761`
    /// avoids that cost entirely.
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

// assets module will be generated once the corpus is embedded.
// #[path = "assets.rs"] pub mod assets;
