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
// `pool.rs` is a `GlobalAlloc` over a static region: it needs `unsafe impl Sync`, an `unsafe fn`
// trait impl and pointer arithmetic, and there is no safe way to express a bump allocator. The
// crate keeps `forbid(unsafe_code)` everywhere else; this is the one named exception, in the same
// shape flac-lite's `.iwram` pin attributes are (a ratified, documented exception rather than a
// widened gate). `deny` rather than `forbid` so the module-level `allow` below can name it.
#![cfg_attr(not(test), deny(unsafe_code))]
#![allow(
    unsafe_code,
    reason = "pool.rs: the front-end bump allocator is the crate's one ratified unsafe surface"
)]

#[cfg(test)]
extern crate std;

// Unconditional (opus_spike's precedent): `cfg(any(test, target_arch = "arm"))`
// here — the shape this line used to carry — does not fire when the lib is
// built as a dependency of a host *bin* (no `cfg(test)`, not ARM), which is
// exactly how `tts-fifo-witness` links it. The 2026-12-30 host-build fix names
// this trap; the lib's alloc users (`probe.rs`, `fifo_witness.rs`) assume it.
extern crate alloc;

/// FNV-1a 64-bit output pins — `crates/gba-playback`'s implementation.
///
/// Re-exported rather than duplicated, so there is one hash of a given byte
/// sequence. The module's own docs carry the rationale and the i16 fold rules;
/// `fold_i16le_stereo` there also *checks* that each sample fits 16 bits before
/// folding it, which a local copy did not.
pub use gba_playback::checksum;

/// The audio-chain geometry: **`ticks_per_sample` is declared, the rate is derived**
/// (issue #304). Every figure below is arithmetic on the declaration.
///
/// ## Why tps-first
///
/// The hardware's primitive is timer0's overflow amount — a plain 16-bit register:
/// `rate = MIXER_TICK_HZ / reload`. An earlier draft of this module went the other
/// way (declare `RATE_HZ`, derive `tps`) and pinned the rate to a power-of-two
/// divisor of 2²⁴, which made "declare `tps = 761`, get ≈22,046 Hz" a **compile
/// error** — exactly the per-engine rate the crate's fairness rule asks for. The
/// declaration is now the reload itself; the rate is what it means.
///
/// ## The clock belongs to the backend being measured (#304)
///
/// Nothing here synthesizes or decodes a fixed format, so no stream dictates the
/// chain's rate — it is a free variable, and one of the knobs available for fitting
/// an engine's compute budget. Each backend declares its own clock through the
/// [`Clock`] trait (see `backend_stub` / `backend_glottis`); the crate-level
/// [`TICKS_PER_SAMPLE`] etc. are re-exports of the **selected** backend's clock, so
/// the ROM and any harness code read one set of figures regardless of which engine
/// is linked.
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
/// **A non-power-of-two rate is expressible here.** At `tps = 761` every sample
/// period is *exactly* 761 CPU cycles: the rate quantizes and holds for the whole
/// track, with no accumulating drift. What it costs instead is the UI clock —
/// `gba-playback`'s `nodiv::seconds_at` is a shift, exact only for power-of-two
/// rates, so such a rate needs a reciprocal multiply (the `bar_recip` pattern) and
/// carries a bounded ~1 s timing error unless its bake-time constant is rounded.
/// [`RATE_LOG2`] is `None` for those clocks: there is no shift to take, and the
/// consumer must bring its own reciprocal rather than silently truncating.
pub mod rate {
    /// The GBA mixer clock: 16.78 MHz / 16 exactly, i.e. `2^24` Hz.
    ///
    /// `agb` 0.25.0 drives its mixer from this value (`sound/mixer/hw.rs:100`
    /// sets the reload as `16777216 / frequency`) without naming it.
    pub const MIXER_TICK_HZ: u32 = 16_777_216;

    /// A backend's declared chain clock: timer0's overflow amount, in CPU ticks per
    /// output sample.
    ///
    /// This is the *declaration*; [`rate_of`] derives what it means. Each backend
    /// declares one (issue #304); the selected backend's clock is re-exported at
    /// crate level as [`TICKS_PER_SAMPLE`], [`RATE_HZ_X1000`] and friends.
    pub trait Clock {
        /// Timer0 overflow amount: CPU ticks per output sample. The hardware takes
        /// a plain `u16`, so any value in range is expressible — 761 included.
        const TICKS_PER_SAMPLE: u16;

        /// Samples per DMA period (one feeder chunk). Must be a whole number of
        /// 4-sample FIFO words, because the sound DMA transfers words.
        const CHUNK_SAMPLES: u32;
    }

    /// The playback rate in **milli-Hz** for a declared clock: `MIXER_TICK_HZ ×
    /// 1000 / tps`, truncated. A rational, not an approximation of one — the exact
    /// rate is `MIXER_TICK_HZ / tps` Hz; this is its integer millihertz form for
    /// printing and comparison without floats.
    #[must_use]
    pub const fn rate_of_x1000<C: Clock>() -> u32 {
        (MIXER_TICK_HZ as u64 * 1_000 / C::TICKS_PER_SAMPLE as u64) as u32
    }

    /// The playback rate in Hz for a declared clock, truncated (`MIXER_TICK_HZ /
    /// tps`). Exact only when `tps` divides the mixer clock; [`rate_of_x1000`] and
    /// [`rate_error_ppm_of`] carry the rest.
    #[must_use]
    pub const fn rate_of<C: Clock>() -> u32 {
        MIXER_TICK_HZ / C::TICKS_PER_SAMPLE as u32
    }

    /// The signed error of a declared clock against an engine's native rate, in
    /// parts per million: `(rate_of − native_hz) × 10⁶ / native_hz`. This is the
    /// figure that decides whether "move the chain toward the engine" is acceptable
    /// (glottis at `tps = 761`: −17 ppm, i.e. −0.3 cents — inaudible).
    #[must_use]
    pub const fn rate_error_ppm_of<C: Clock>(native_hz: u32) -> i64 {
        ((rate_of::<C>() as i64 - native_hz as i64) * 1_000_000) / native_hz as i64
    }

    /// Whether the derived rate is a power of two — i.e. whether
    /// `gba-playback::nodiv`'s shift arithmetic (`seconds_at`) is exact for this
    /// clock. `false` for every other declaration: the consumer must bring a
    /// reciprocal (`bar_recip`) rather than silently truncating through a wrong
    /// shift.
    #[must_use]
    pub const fn rate_is_pow2<C: Clock>() -> bool {
        rate_of::<C>().is_power_of_two()
    }

    /// log2 of the derived rate, **only when the rate is a power of two** — the
    /// shift arithmetic in `gba-playback::nodiv` needs it, and only such clocks have
    /// one. `None` for every other declaration: the consumer must bring a reciprocal
    /// (`bar_recip`) rather than silently truncating through a wrong shift.
    #[must_use]
    pub const fn rate_log2_of<C: Clock>() -> Option<u32> {
        let r = rate_of::<C>();
        if r.is_power_of_two() {
            Some(r.ilog2())
        } else {
            None
        }
    }

    /// Cycles one period of audio costs for a declared clock:
    /// `CHUNK_SAMPLES × TICKS_PER_SAMPLE`.
    #[must_use]
    pub const fn period_cycles_of<C: Clock>() -> u32 {
        C::CHUNK_SAMPLES * C::TICKS_PER_SAMPLE as u32
    }

    /// 32-bit words per DMA transfer for a declared clock: `CHUNK_SAMPLES / 4`.
    #[must_use]
    pub const fn dma_words_of<C: Clock>() -> u32 {
        C::CHUNK_SAMPLES / 4
    }

    // The contract, checked here rather than trusted — scoped to each declaration's
    // own arithmetic, not to one global power-of-two rate (#304).
    const _: () = assert!(MIXER_TICK_HZ == 1 << 24);

    /// Period length in milliseconds for a declared clock, derived from
    /// [`period_cycles_of`].
    ///
    /// Integer arithmetic on a compile-time constant: the ROM prints this once at
    /// boot, so the divide is not on any measured path.
    #[must_use]
    pub const fn period_ms<C: Clock>() -> u32 {
        period_cycles_of::<C>() * 1_000 / MIXER_TICK_HZ
    }

    /// Period length in milliseconds scaled by 100, for a two-decimal print without
    /// a float: `period_ms_x100()` of 3125 means 31.25 ms.
    ///
    /// Widened to `u64` because `period_cycles × 100_000` overflows `u32` at the
    /// largest legal clocks (65,535 × 512 × 100,000); the result fits easily.
    #[must_use]
    pub const fn period_ms_x100<C: Clock>() -> u32 {
        ((period_cycles_of::<C>() as u64) * 100_000 / (MIXER_TICK_HZ as u64)) as u32
    }

    /// The per-declaration contract, as a const fn so every backend's clock gets
    /// checked by calling it from its own module:
    ///
    /// - `tps` fits the hardware's `u16` reload (it does by type) and lands the
    ///   derived rate in the range this crate's chain supports (8,192–65,536 Hz);
    /// - the chunk is a whole number of DMA words.
    #[must_use]
    pub const fn check<C: Clock>() {
        assert!(
            rate_of::<C>() >= 8_192 && rate_of::<C>() <= 65_536,
            "declared tps lands the rate outside 8,192–65,536 Hz"
        );
        assert!(
            C::CHUNK_SAMPLES % 4 == 0,
            "the sound DMA transfers whole words"
        );
        assert!(dma_words_of::<C>() * 4 == C::CHUNK_SAMPLES);
    }
}

// --- The selected backend's clock (#304) ------------------------------------
//
// Exactly one `backend-*` feature is on per build (probe.rs refuses otherwise),
// so exactly one of these re-exports is live. ROM and harness code read these
// names regardless of which engine is linked — the same discipline as #303's
// backend selection, applied to the clock.

// The re-export is keyed on the engine features alone, and `backend-stub` is
// defined as *not* an engine feature (it names no engine dependency). That keeps
// the two guards orthogonal: probe.rs refuses a build with no backend at all,
// main.rs refuses two *engine* features together, and this line picks the engine
// when one is on — so `--features backend-stub,backend-glottis` resolves to
// glottis here and trips main.rs's mutual-exclusion error by name, rather than
// silently selecting stub or failing to resolve at all.
#[cfg(feature = "backend-glottis")]
pub use crate::backend_glottis::GlottisClock as SelectedClock;
#[cfg(feature = "backend-sam")]
pub use crate::backend_sam::SamClock as SelectedClock;
#[cfg(not(any(feature = "backend-glottis", feature = "backend-sam")))]
pub use crate::backend_stub::StubClock as SelectedClock;

/// The selected backend's declared timer0 overflow amount (ticks per sample).
pub const fn ticks_per_sample() -> u16 {
    <SelectedClock as rate::Clock>::TICKS_PER_SAMPLE
}

/// The selected backend's playback rate in Hz (truncated).
#[must_use]
pub const fn rate_hz() -> u32 {
    rate::rate_of::<SelectedClock>()
}

/// The selected backend's playback rate in milli-Hz.
#[must_use]
pub const fn rate_hz_x1000() -> u32 {
    rate::rate_of_x1000::<SelectedClock>()
}

/// Whether the selected backend's rate is a power of two (the shift-exact case).
#[must_use]
pub const fn rate_is_pow2() -> bool {
    rate::rate_is_pow2::<SelectedClock>()
}

/// log2 of the selected backend's rate, `None` when it is not a power of two.
#[must_use]
pub const fn rate_log2() -> Option<u32> {
    rate::rate_log2_of::<SelectedClock>()
}

/// Samples per DMA period for the selected backend's clock.
pub const fn chunk_samples() -> u32 {
    <SelectedClock as rate::Clock>::CHUNK_SAMPLES
}

/// Ring capacity for the bench's `RingFeed`, **samples per channel == bytes
/// per channel** at the FIFO's 1 byte/sample.
///
/// History: glottis opened its first utterance with a lead-in silence (~9,500
/// samples at 22,050 Hz for the smoke text — measured, see the engine-output
/// witness), so a 4,096-sample ring filled entirely with that silence and the
/// walk stopped before any speech reached the FIFO: the chain was armed and DMA
/// ran, but what played was silence. 16,384 holds the lead-in plus ~0.3 s of
/// audible speech; it costs 2 × 16,384 = 32 KiB of `.bss`, well within the
/// EWRAM budget a measurement scaffold has (the product image's 129 KiB is not
/// this image's constraint).
///
/// It is defined here, not in the ROM's main, because the offer rule below is
/// **one rule both sides of the fold must apply**: the sync loop pre-arms
/// nothing while it offers, so a word whose padded stream exceeds the ring can
/// never be fully pushed and the offer loop spins forever (the 2026-12-31
/// corpus hang: `ago—never`, 17,408 padded bytes into a 16,384-byte ring —
/// `Ishmael.` had fitted by 1.2 KiB; 19 of 266 corpus tokens exceed the ring,
/// TTS_PLAN.md → "over-ring"). Playing over-ring words is the streaming seam's
/// job (C2.5/F); until then both the ROM and the host witness refuse them
/// identically, by [`word_offered`].
pub const RING_SAMPLES: usize = 16_384;

/// The one offer rule shared by the sync ROM's guard and the host witness's
/// fold definition: a word whose padded FIFO stream (`n.div_ceil(chunk) *
/// chunk` bytes) fits the ring is offered; a larger word is refused **by
/// name** by the ROM and skipped by the witness — identically, so the fold
/// stays exactly "the bytes the ring could accept" on both sides.
#[must_use]
pub const fn word_offered(padded_bytes: usize) -> bool {
    padded_bytes <= RING_SAMPLES
}

/// Cycles one period of audio costs, for the selected backend's clock.
#[must_use]
pub const fn period_cycles() -> u32 {
    rate::period_cycles_of::<SelectedClock>()
}

/// 32-bit words per DMA transfer, for the selected backend's clock.
#[must_use]
pub const fn dma_words() -> u32 {
    rate::dma_words_of::<SelectedClock>()
}

// The selection contract: the chosen backend's clock must satisfy the same
// per-declaration checks every backend's does (#304).
const _: () = rate::check::<SelectedClock>();

pub mod generic_backend;
pub mod incremental;
pub mod pool;
pub mod probe;
pub mod ring_buffer;
/// The streaming seam (feeder decision + paced push), extracted from the ROM
/// verbatim so the F2 host contract legs can falsify production behaviour —
/// module docs carry the F2/F3a story and the fidelity notes.
pub mod seam;
pub mod split;
pub mod stats;

/// Voice configuration for TTS synthesis parameters.
///
/// Provides bake-time defaults and a structure for dynamic updates via a settings UI.
#[cfg(feature = "backend-sam")]
pub mod voice_config;

// The R0.4 FIFO fold witness (module docs explain why it is host-only: the
// witness must be computed outside the artifact under test; the ROM folds its
// raw push buffers inline at the `fifo_byte`-converted samples).
#[cfg(all(feature = "backend-sam", not(target_arch = "arm")))]
pub mod fifo_witness;

// The F4 streaming fold witness (TTS_PLAN.md): the concurrent canon — drive
// the real GenericTtsBackend byte path and fold the bytes it hands over. The
// same host-only rule as fifo_witness: the ROM folds its accepted push bytes
// inline and compares against the injected value; nothing inside the artifact
// under test computes the expectation. Built under plain `backend-sam` (the
// drive needs generic_backend + the SAM incremental bridge, not the ROM-side
// streaming plumbing), which is what lets the per-push fold gate collect it.
#[cfg(all(feature = "backend-sam", not(target_arch = "arm")))]
pub mod stream_witness;

// F0 leg 0, the slower-clock fallback experiment (TTS_PLAN.md): host-only for
// the same reason as fifo_witness — it renders listening artifacts beside the
// engine, never inside the artifact under test.
#[cfg(all(feature = "clock-fallback-experiment", not(target_arch = "arm")))]
pub mod clock_fallback;

// F4-scout (TTS_PLAN.md): pure helpers that classify the canon-vs-driven gap
// and reconstruct the ROM's dip count as evenly spaced zero periods. Host-only
// like the preview bin it exists for; it witnesses nothing and pins nothing.
#[cfg(all(feature = "delivered-preview", not(target_arch = "arm")))]
pub mod stream_preview;

// F0 leg 1, the on-target synthesis phase probes (TTS_PLAN.md). Feature-gated
// diagnostics only — no shipped or gated artifact enables `synth-probe`, the
// same discipline as the album player's `stack-probe`. Compiles on host so the
// accumulator legs are unit-testable; the timer instrument inside is ARM-only
// and host reads return 0 (unmeasured, never fake).
#[cfg(feature = "synth-probe")]
pub mod synth_probe;

// F0 leg 5 (TTS_PLAN.md): the producer's internal ring carries FIFO bytes
// after the round-trip died. Plain module — both ROM and host build it.
pub mod byte_ring;

// The generated corpus module (ladder step 4): written by
// scripts/tts_corpus_bake.py from the tracked assets/moby-dick-stub.txt, carrying
// the text plus its FNV-1a 64 pin. Gitignored — a function of a tracked input —
// so a fresh clone has none; `make tts-test`/`tts-bench-rom` bake it first, and
// scripts/fmt_with_generated_stub.sh's GENERATED override covers `make check`.
// The ROM links it and verifies the pin *before* synthesizing, so "host and ROM
// synthesized the same bytes" is a checked fact rather than a hope.
#[path = "corpus.rs"]
pub mod corpus;

pub mod audio_hash;

// The step-5 sentence-length sweep corpus, baked the same way and for the same reason: the
// random word sets have to be identical on host and target or the two halves measure different
// texts. Generated by `scripts/tts_sweep_bake.py`; gitignored like `corpus.rs`.
#[cfg(feature = "dsp-counters")]
#[path = "sweep.rs"]
pub mod sweep;

// Backend modules are gated behind Cargo features. Only one backend is linked
// into any given ROM build, and each declares the chain clock it wants (#304):
// its `Clock` impl carries `TICKS_PER_SAMPLE` / `CHUNK_SAMPLES`, and lib.rs
// re-exports the selected backend's figures under stable names.
//
//   #[cfg(feature = "backend-stub")]    pub mod backend_stub;
//   #[cfg(feature = "backend-glottis")] pub mod backend_glottis;
//   #[cfg(feature = "backend-mbrola")]  pub mod backend_mbrola;
//
// Each backend module implements `TtsSource` and `rate::Clock`, and is selected
// at build time via --features. The measurement harness drives every backend
// identically through the streaming seam.

#[cfg(feature = "backend-glottis")]
pub mod backend_glottis;
#[cfg(feature = "backend-sam")]
pub mod backend_sam;
#[cfg(feature = "backend-sam")]
pub mod backend_sam_incremental;
#[cfg(feature = "backend-stub")]
pub mod backend_stub;

// The corpus module will be generated by a bake step (see assets/README.md):
// it carries `assets/moby-dick-stub.txt` normalized to the engine's encoding, plus
// the FNV-1a pin the ROM checks before synthesizing. Until then `main.rs` links the
// text directly with `include_str!`, which proves the bytes reach the image but not
// that host and target synthesized the same thing.
// #[path = "corpus.rs"] pub mod corpus;
