//! The Album Player's audio-chain geometry — **derived per backend**, never transcribed.
//!
//! ALBUM-PLAYER.md §4.2b: "the app derives and owns its own geometry per backend". A second
//! backend (ULI2 at 32,768 Hz) or a second rate is therefore the *same* code with different
//! declared facts, not a second module of numbers. Everything here is a `const fn` over
//! [`ChainGeometry::derive`], and the asserts at the bottom are what keep the derivation from
//! silently disagreeing with the hardware or with the shipped FLAC track's figures.
//!
//! ## The two kinds of input
//!
//! Only two of the inputs are hardware facts and they never vary by backend:
//!
//! | fact | why it is fixed |
//! |---|---|
//! | [`MIXER_TICK_HZ`] = 16,777,216 | the GBA timer clock: 16.78 MHz / 16 exactly, i.e. `1 << 24` |
//! | [`REARM_GRACE_SAMPLES`] = 16 | the sound FIFO refills at half of 32 bytes = 16 samples; a DMA re-arm inside that window swaps the source before the latched reload |
//!
//! The rest are *declared*, and Q22 (`SAMPLE-RATE.md`) split the declaration in two: a
//! [`crate::clock_profiles::ClockProfile`] is a sample rate and nothing else, and a [`ChainShape`]
//! is one backend's chain — its DMA period, its decoder frame, and the two product choices
//! expressed as durations (§4.2b: "ring depth is a lead-time decision expressed in seconds and
//! then divided up") — which states no rate at all. What a build compiles is the *pair*, and a
//! pairing nothing has measured is refused here. Everything downstream — ticks per sample, the
//! period in cycles, the DMA word count, the ring and prefill depths — is arithmetic on the two.
//!
//! ## Why the FLAC arm's figures must equal `examples/flac_integration/src/geometry.rs`'s
//!
//! The shipped product path's constants are measured, not chosen: the ring depth carries the
//! transient-tolerance numbers in `tests/product_play_witness.rs`, and the prefill depth sits at
//! the floor those numbers imply. This app may not `#[path]` the shipped module (§2.2 forbids
//! includes from an example's sources, and §4.2b puts the geometry in the app's hands), so the
//! host gate (`tests/album_seam_host.rs`) pins every derived FLAC figure to the shipped value with
//! a line citation. A transcription rot is then a red test rather than a silent geometry change.
//!
//! The derivation is deliberately *not* a restatement of those figures: `RING_CHUNKS` is
//! `ceil(lead × rate / chunk)`, and the fact that it lands on 36 is a consequence of the declared
//! 1,230 ms lead and 560-sample chunk, not of a literal 36 sitting in this file.

use crate::clock_profiles::{self, ClockProfile};

/// The GBA timer clock: 16.78 MHz divided by 16 exactly, i.e. `2^24` Hz.
///
/// `agb` 0.25.0 drives its mixer from this value (`sound/mixer/hw.rs:100` sets the reload as
/// `16777216 / frequency`) without naming it, and `scripts/gafp_pack.py::GBA_CYCLES_PER_SECOND`
/// budgets frames with the same exact number. The shipped product geometry
/// (`examples/flac_integration/src/geometry.rs:59`) states it for the same reason: the clock the
/// ROM actually measures is `2^24`, so a cost measured against it is measured against the thing
/// that paced the audio.
pub const MIXER_TICK_HZ: u32 = 16_777_216;

/// Sound-DMA re-arm slack, in samples. **Hardware, rate-independent.**
///
/// The 32-byte FIFO requests a refill when it falls to half — 16 samples — and the DMA in repeat
/// mode reloads its latched source at that moment. A feeder that re-arms inside this window swaps
/// the source before the reload; one that re-arms later has already replayed part of the old buffer
/// (inserted samples) and splices mid-waveform. Measured, not theorised: the audit lives in
/// `examples/flac_spike/src/rate_play_main.rs`, and the shipped geometry states the same fact at
/// `examples/flac_integration/src/geometry.rs:219`. It is *not* a duration and does not scale with
/// the sample rate, which is why it lives beside [`MIXER_TICK_HZ`] rather than inside a backend arm.
pub const REARM_GRACE_SAMPLES: u32 = 16;

/// The FLAC arm's declared inputs, and the consequences of declaring them.
///
/// One value of this type per backend; [`FLAC`] is the shipped one. Holding the inputs and the
/// derived quantities together is what makes "derive from facts" checkable: a field can always be
/// re-derived from the fields above it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChainGeometry {
    /// The stream clock this geometry was derived at. **Supplied by a
    /// [`crate::clock_profiles::ClockProfile`]** — a shape cannot state it, and this field is the
    /// record of which profile a given configuration was derived from (Q22).
    pub rate_hz: u32,
    /// Samples per DMA buffer — one period of the consumer. Declared fact; must be a whole number
    /// of 4-sample FIFO words.
    pub chunk_samples: u32,
    /// Samples per decoder frame. Declared fact (the backend's own block size).
    pub frame_samples: u32,
    /// Ticks of [`MIXER_TICK_HZ`] per output sample: `MIXER_TICK_HZ / rate_hz`, exact.
    pub ticks_per_sample: u32,
    /// Cycles one period of audio costs the consumer: `chunk_samples × ticks_per_sample`.
    pub period_cycles: u32,
    /// 32-bit words per DMA transfer: `chunk_samples / 4`.
    pub dma_words: u32,
    /// Lead-buffer depth in chunks, from the declared lead duration.
    pub ring_chunks: u32,
    /// Lead-buffer depth in samples per channel.
    pub ring_samples: u32,
    /// Prefill depth in chunks, from the declared prefill duration.
    pub prefill_chunks: u32,
    /// Prefill depth in samples per channel.
    pub prefill_samples: u32,
}

impl ChainGeometry {
    /// Derive every quantity from the declared facts: `(rate_hz, chunk_samples, frame_samples,
    /// lead_ms, prefill_ms)`.
    ///
    /// Durations are milliseconds because a lead "expressed in seconds and then divided up"
    /// (§4.2b) needs sub-second resolution to name the shipped depths, and integer seconds would
    /// quantise 1.23 s to 1 s. The ceilings are the two knobs §4.2b calls one decision: prefill
    /// plus one frame must fit the ring, and the flow control will not start a frame unless a whole
    /// frame's worth of ring is free — which is why the asserts below are on *both*.
    ///
    /// `const` so a backend's arm is a compile-time value and the asserts are compile-time pins.
    /// Callers pass facts that keep `lead_ms * rate_hz` inside a `u32` and a rate that divides
    /// [`MIXER_TICK_HZ`] exactly (Q14's exactness rule); every in-tree arm does, and a duration that
    /// would not is a 4,000-second lead.
    pub const fn derive(
        rate_hz: u32,
        chunk_samples: u32,
        frame_samples: u32,
        lead_ms: u32,
        prefill_ms: u32,
    ) -> Self {
        let ticks_per_sample = MIXER_TICK_HZ / rate_hz;
        // ceil(duration × rate / samples-per-chunk), with the duration in ms: the depth is a
        // lead-time decision, and a partial chunk still has to be held in whole chunks.
        let ring_chunks = ceil_div(lead_ms * rate_hz, chunk_samples * 1000);
        let prefill_chunks = ceil_div(prefill_ms * rate_hz, chunk_samples * 1000);
        Self {
            rate_hz,
            chunk_samples,
            frame_samples,
            ticks_per_sample,
            period_cycles: chunk_samples * ticks_per_sample,
            dma_words: chunk_samples / 4,
            ring_chunks,
            ring_samples: ring_chunks * chunk_samples,
            prefill_chunks,
            prefill_samples: prefill_chunks * chunk_samples,
        }
    }

    /// Cycles for a frame of `n` samples: `n × ticks_per_sample`. Not the same as
    /// [`period_cycles`](Self::period_cycles) unless `n == chunk_samples` — a 2,048-sample frame is
    /// 3.657 periods at this clock, and that fraction is why the ring buys transient time rather
    /// than sustained throughput.
    pub const fn frame_cycles(&self, n: u32) -> u32 {
        n * self.ticks_per_sample
    }
}

/// `ceil(n / d)` for positive `d`; `n == 0` yields 0.
const fn ceil_div(n: u32, d: u32) -> u32 {
    if n == 0 { 0 } else { (n + d - 1) / d }
}

// -------------------------------------------------------------------------------------------------
// The two declared inputs: a clock profile, and a chain shape
// -------------------------------------------------------------------------------------------------
//
// Q22 (`SAMPLE-RATE.md`) split these apart, and the split is the point of this section. A
// **clock** is a sample rate and nothing else (`src/clock_profiles.rs`); a **shape** is one
// backend's chain — its DMA period, its decoder frame, its two lead-time depths — and states no
// rate at all. What a build compiles is the *pair*, and a pairing nobody has measured is refused
// here, at compile time.
//
// Before that ruling the two were one thing: `feature = "geometry-uli2"` selected an arm, i.e. a
// Cargo flag named after a codec chose the clock, and the same flag carried both the 32,768 Hz
// rate and the 512-sample shape. The two feature names now say which is which, and W3.3's
// `backend-uli2` (the decoder) will be a third, also independent.

/// One backend's chain shape, stated **without a sample rate**.
///
/// The four numbers below are the shape's own facts: what its decoder emits, what the DMA hands
/// over, and how much transient time the product wants (§4.2b: "ring depth is a lead-time decision
/// expressed in seconds and then divided up" — which is why they are durations, and why a shape
/// survives a clock change as a declaration even when its measurements do not).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChainShape {
    /// Names the shape, for the compile-time refusal's message and for the host suites.
    pub name: &'static str,
    /// Samples per DMA buffer — one period of the consumer. Must be a whole number of 4-sample
    /// FIFO words.
    pub chunk_samples: u32,
    /// Samples per decoder frame (the backend's own block size).
    pub frame_samples: u32,
    /// Lead-buffer depth, in milliseconds. A **product** choice, not a hardware fact.
    pub lead_ms: u32,
    /// Prefill depth, in milliseconds. A **product** choice.
    pub prefill_ms: u32,
    /// The clock profiles this shape has actually been measured at.
    ///
    /// A refusal set, not a supplier: it is the compile-time twin of the bake's
    /// `clock-not-admissible` refusal, and it is the *only* place a shape mentions a rate. A
    /// one-element set is the honest answer today — every ring, prefill, skip and slice figure in
    /// `ALBUM-PLAYER.md` §7 and §10.2 is priced per period, so pairing a shape with a new clock
    /// is a re-measurement, not a configuration. It is a set rather than a constant so that
    /// widening it is an addition.
    pub admissible_clocks: &'static [&'static ClockProfile],
}

impl ChainShape {
    /// Whether this shape has been measured at `clock`.
    pub const fn admits(&self, clock: &ClockProfile) -> bool {
        let mut i = 0;
        while i < self.admissible_clocks.len() {
            if self.admissible_clocks[i].rate_hz == clock.rate_hz {
                return true;
            }
            i += 1;
        }
        false
    }

    /// This shape, at `clock`: the derivation, with the clock supplied from outside.
    pub const fn at(&self, clock: &ClockProfile) -> ChainGeometry {
        ChainGeometry::derive(
            clock.rate_hz,
            self.chunk_samples,
            self.frame_samples,
            self.lead_ms,
            self.prefill_ms,
        )
    }
}

/// The shipped FLAC chain: a 2,048-sample decoder frame (the packer's block), a 560-sample DMA
/// period, and the 1,230 ms / 546 ms depths that are the shipped ring and prefill expressed as
/// time (36 and 16 chunks of 560 at the clock they were taken at).
///
/// **`chunk_samples = 560` is the one number here without a stated reason, and that is a defect.**
/// It is `agb` 0.25.0's `Frequency::buffer_size` for **32,768 Hz** (`examples/
/// flac_integration/src/geometry.rs:102`), borrowed while playing at 16,384 — not a consequence of
/// this clock, of the FIFO contract, or of the transient tolerance it happens to encode. Issue
/// **#218** is the goal of deriving the period from the declared clock instead; until it lands,
/// this shape is measured at exactly one clock, and that is what the set below records.
pub const FLAC_SHAPE: ChainShape = ChainShape {
    name: "flac-chain",
    chunk_samples: 560,
    frame_samples: 2_048,
    lead_ms: 1_230,
    prefill_ms: 546,
    admissible_clocks: &[&clock_profiles::C16384],
};

/// The ULI2 chain: one 512-sample decoder frame is also the DMA period (`M` in
/// `crates/uli-lite/src/format.rs`; `examples/uli_player/src/main.rs`'s `PERIOD = M`), with the
/// depths that player carries — 16 chunks and 8 frames — expressed as 250 ms and 125 ms. Not a
/// copy of FLAC's 1,230/546: the depths are per-shape product choices, and W3.3/W3.4 re-measure
/// the UI and skip margins before any product default moves.
pub const ULI2_SHAPE: ChainShape = ChainShape {
    name: "uli2-chain",
    chunk_samples: 512,
    frame_samples: 512,
    lead_ms: 250,
    prefill_ms: 125,
    admissible_clocks: &[&clock_profiles::C32768],
};

/// The FLAC chain at the clock it is shipped and measured at. Kept as a name because the host
/// gate pins every derived figure in it against the shipped product path (`tests/
/// album_seam_host.rs`); it is **not** what a build plays — [`ACTIVE`] is, and it is a pairing.
pub const FLAC: ChainGeometry = FLAC_SHAPE.at(&clock_profiles::C16384);

/// The ULI2 chain at the clock it has been measured at. Same caveat as [`FLAC`].
pub const ULI2: ChainGeometry = ULI2_SHAPE.at(&clock_profiles::C32768);

/// The chain shape this build was compiled for. `shape-uli2` selects the ULI2 chain; the default
/// is the shipped FLAC chain. **Independent of the clock feature** — which is exactly the point:
/// the two are separate flags, and [`FLAC_SHAPE`]`::admissible_clocks` / [`ULI2_SHAPE`]`::…` are
/// what decide whether a pairing is one anyone has measured.
#[cfg(feature = "shape-uli2")]
pub const ACTIVE_SHAPE: ChainShape = ULI2_SHAPE;
#[cfg(not(feature = "shape-uli2"))]
pub const ACTIVE_SHAPE: ChainShape = FLAC_SHAPE;

/// What this build plays: the selected shape at the selected clock ([`clock_profiles::ACTIVE`],
/// which the clock feature selects — this file does not name a clock).
pub const ACTIVE: ChainGeometry = ACTIVE_SHAPE.at(clock_profiles::ACTIVE);

/// Playback rate for this build — always the selected profile's, never a second copy.
pub const RATE_HZ: u32 = clock_profiles::ACTIVE.rate_hz;
/// log2 of [`RATE_HZ`], the §6 arithmetic shift, **computed** from the profile rather than
/// declared per arm (the hand-written `15`/`14` this replaces were the same fact stated twice).
pub const RATE_LOG2: u32 = match clock_profiles::ACTIVE.log2() {
    Some(log) => log,
    None => 0,
};

/// Samples per hardware buffer for this build.
pub const CHUNK_SAMPLES: u32 = ACTIVE.chunk_samples;
/// Samples per decoder frame for this build.
pub const FRAME_SAMPLES: u32 = ACTIVE.frame_samples;
/// Lead duration for this build, in milliseconds.
#[cfg(feature = "shape-uli2")]
pub const LEAD_MS: u32 = ULI2_SHAPE.lead_ms;
#[cfg(not(feature = "shape-uli2"))]
pub const LEAD_MS: u32 = FLAC_SHAPE.lead_ms;
/// Prefill duration for this build, in milliseconds.
#[cfg(feature = "shape-uli2")]
pub const PREFILL_MS: u32 = ULI2_SHAPE.prefill_ms;
#[cfg(not(feature = "shape-uli2"))]
pub const PREFILL_MS: u32 = FLAC_SHAPE.prefill_ms;

/// Ticks per sample for this build: 1,024 at 16,384 Hz, 512 at 32,768 Hz.
pub const TICKS_PER_SAMPLE: u32 = ACTIVE.ticks_per_sample;
/// Cycles per period for this build.
pub const PERIOD_CYCLES: u32 = ACTIVE.period_cycles;
/// 32-bit words per DMA transfer for this build.
pub const DMA_WORDS: u32 = ACTIVE.dma_words;
/// Lead depth in chunks for this build.
pub const RING_CHUNKS: u32 = ACTIVE.ring_chunks;
/// Lead depth in samples per channel for this build.
pub const RING_SAMPLES: u32 = ACTIVE.ring_samples;
/// Prefill depth in chunks for this build.
pub const PREFILL_CHUNKS: u32 = ACTIVE.prefill_chunks;
/// Prefill depth in samples per channel for this build.
pub const PREFILL_SAMPLES: u32 = ACTIVE.prefill_samples;
/// Producer frames needed to fill the prefill depth for this build.
pub const PREFILL_FRAMES: u32 = (PREFILL_SAMPLES + FRAME_SAMPLES - 1) / FRAME_SAMPLES;

/// Cycles for a frame of `n` samples at the selected rate.
pub const fn frame_cycles(n: u32) -> u32 {
    ACTIVE.frame_cycles(n)
}

// -------------------------------------------------------------------------------------------------
// The rate contract
// -------------------------------------------------------------------------------------------------

/// The playback rate for a declared stream rate: **identity, or refusal** (Q14).
///
/// A stream is encoded at the rate it is played at, so an asset that declares another rate is not
/// playable on this clock by reinterpretation — that mistake costs `rate/declared` in pitch and
/// tempo and is invisible to every sample-level pin, which is what Q14 was ruled on (see
/// `examples/flac_integration/src/geometry.rs:233-297` and plan item 7-0). The shipped product path
/// carries no bridge; this function is the same contract for this app, derived from [`RATE_HZ`]
/// rather than from a second constant.
///
/// `const` so the boot gate's identity case can be pinned at compile time; the negative half (that
/// nothing else resolves) is a host-suite sweep, because the declarable rate set cannot be
/// enumerated in a `const` block.
pub const fn playback_rate_for_stream(stream_rate_hz: u32) -> Option<u32> {
    if stream_rate_hz == RATE_HZ {
        Some(RATE_HZ)
    } else {
        None
    }
}

// -------------------------------------------------------------------------------------------------
// Compile-time pins: every declared profile and every declared shape is checkable here, not only
// the pairing this build happens to have selected
// -------------------------------------------------------------------------------------------------

const _: () = assert!(MIXER_TICK_HZ == 1 << 24);

// Q22: the *pairing* is what a build chooses, so the pairing is what gets refused. This one line
// is the compile-time form of the bake's `clock-not-admissible` refusal, and it is what lets
// `clock-c32768` and `shape-uli2` be independent flags: `--features shape-uli2` on its own (the
// ULI2 chain at the default 16,384 Hz clock) does not link. Widening a shape's
// `admissible_clocks` without re-measuring it is the mistake this catches.
const _: () = assert!(
    ACTIVE_SHAPE.admits(clock_profiles::ACTIVE),
    "this build pairs a chain shape with a clock that shape has never been measured at; the shape \
     names the clocks it is admissible at, and clock_profiles::ALL names the clocks that exist"
);

// `ACTIVE` is a pairing, and `RATE_HZ`/`RATE_LOG2` are read from the clock half of it — never
// re-derived from the shape, and never a second copy of the number.
const _: () = assert!(ACTIVE.rate_hz == RATE_HZ);
const _: () = assert!(ACTIVE.rate_hz == clock_profiles::ACTIVE.rate_hz);
const _: () = assert!(
    ACTIVE.ticks_per_sample
        == match clock_profiles::ACTIVE.ticks_per_sample() {
            Some(t) => t,
            None => 0,
        }
);
const _: () = assert!(RATE_HZ == 1 << RATE_LOG2);
const _: () = assert!(MIXER_TICK_HZ % RATE_HZ == 0);
const _: () = assert!(ACTIVE_SHAPE.chunk_samples == CHUNK_SAMPLES);
const _: () = assert!(ACTIVE_SHAPE.frame_samples == FRAME_SAMPLES);
const _: () = assert!(CHUNK_SAMPLES % 4 == 0);
const _: () = assert!(DMA_WORDS * 4 == CHUNK_SAMPLES);
const _: () = assert!(RING_SAMPLES > PREFILL_SAMPLES + FRAME_SAMPLES);
const _: () = assert!(RING_SAMPLES >= FRAME_SAMPLES + CHUNK_SAMPLES);
const _: () = assert!(PREFILL_FRAMES * FRAME_SAMPLES <= RING_SAMPLES);
const _: () = assert!(
    (PREFILL_SAMPLES + FRAME_SAMPLES - 1) / FRAME_SAMPLES == PREFILL_FRAMES
        && (PREFILL_SAMPLES - (CHUNK_SAMPLES - 1) + FRAME_SAMPLES - 1) / FRAME_SAMPLES
            == PREFILL_FRAMES
);

// The shipped figures. These are not the *inputs* — the inputs are the two declarations above —
// they are the witness that the derivation still lands where the product path was measured. A
// number moving here is a geometry change, and `tests/album_seam_host.rs` pins the same figures
// against `examples/flac_integration`'s.
const _: () = assert!(FLAC.rate_hz == 16_384);
const _: () = assert!(FLAC.ticks_per_sample == 1_024);
const _: () = assert!(FLAC.chunk_samples % 4 == 0);
const _: () = assert!(FLAC.dma_words * 4 == FLAC.chunk_samples);
const _: () = assert!(FLAC.period_cycles == 573_440);
const _: () = assert!(FLAC.ring_chunks == 36);
const _: () = assert!(FLAC.ring_samples == 20_160);
const _: () = assert!(FLAC.prefill_chunks == 16);
const _: () = assert!(FLAC.prefill_samples == 8_960);
const _: () = assert!(FLAC.ring_samples > FLAC.prefill_samples + FLAC.frame_samples);
const _: () = assert!(FLAC.ring_samples >= FLAC.frame_samples + FLAC.chunk_samples);
const _: () = assert!((FLAC.prefill_samples + FLAC.frame_samples - 1) / FLAC.frame_samples == 5);

const _: () = assert!(ULI2.rate_hz == 32_768);
const _: () = assert!(ULI2.ticks_per_sample == 512);
const _: () = assert!(ULI2.chunk_samples % 4 == 0);
const _: () = assert!(ULI2.dma_words * 4 == ULI2.chunk_samples);
const _: () = assert!(ULI2.period_cycles == 262_144);
const _: () = assert!(ULI2.ring_chunks == 16);
const _: () = assert!(ULI2.ring_samples == 8_192);
const _: () = assert!(ULI2.prefill_chunks == 8);
const _: () = assert!(ULI2.prefill_samples == 4_096);
const _: () = assert!(ULI2.ring_samples > ULI2.prefill_samples + ULI2.frame_samples);
const _: () = assert!(ULI2.ring_samples >= ULI2.frame_samples + ULI2.chunk_samples);
const _: () = assert!((ULI2.prefill_samples + ULI2.frame_samples - 1) / ULI2.frame_samples == 8);

// Every declared shape names at least one clock, that clock is one of the *declared profiles*, and
// the shape itself is arithmetically well-formed. A shape pointing at a rate that is not in
// `clock_profiles::ALL` would be inventing a clock in the wrong file — the defect Q22 was raised
// on — and a shape with no clocks is a shape nothing can build.
const _: () = assert!(every_shape_admits_a_declared_clock());

const fn every_shape_admits_a_declared_clock() -> bool {
    let shapes = [FLAC_SHAPE, ULI2_SHAPE];
    let mut i = 0;
    while i < shapes.len() {
        let s = &shapes[i];
        if s.admissible_clocks.is_empty()
            || s.chunk_samples == 0
            || s.frame_samples == 0
            || s.chunk_samples % 4 != 0
            || s.lead_ms == 0
            || s.prefill_ms == 0
        {
            return false;
        }
        let mut j = 0;
        while j < s.admissible_clocks.len() {
            // Compared by rate, because a `const` has no single address to compare and `ALL`
            // declares distinct rates, so the rate *is* the identity of a profile here.
            if !is_declared_clock(s.admissible_clocks[j])
                || s.admissible_clocks[j].ticks_per_sample().is_none()
            {
                return false;
            }
            j += 1;
        }
        i += 1;
    }
    true
}

const fn is_declared_clock(clock: &ClockProfile) -> bool {
    let mut i = 0;
    while i < clock_profiles::ALL.len() {
        if clock_profiles::ALL[i].rate_hz == clock.rate_hz {
            return true;
        }
        i += 1;
    }
    false
}

// The identity rate resolves to itself, and only to itself.
const _: () = assert!(matches!(
    playback_rate_for_stream(RATE_HZ),
    Some(rate) if rate == RATE_HZ
));
// Every other declared profile is refused, whichever one this build selected: walked over
// `clock_profiles::ALL` rather than naming the other rate, so a third profile is covered unedited.
const _: () = assert!(every_other_profile_is_refused());

const fn every_other_profile_is_refused() -> bool {
    let mut i = 0;
    while i < clock_profiles::ALL.len() {
        let rate = clock_profiles::ALL[i].rate_hz;
        if rate != RATE_HZ && playback_rate_for_stream(rate).is_some() {
            return false;
        }
        i += 1;
    }
    true
}
