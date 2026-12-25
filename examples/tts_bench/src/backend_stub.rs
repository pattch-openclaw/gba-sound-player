//! The stub backend's chain clock (#304).
//!
//! The scaffold's declared geometry: `tps = 1024` → 16,384 Hz, a power-of-two
//! divisor of the mixer clock, so `nodiv::seconds_at`'s shift arithmetic is exact
//! and no reciprocal is needed. This is a starting point, not a recommendation —
//! each engine declares the rate its own measurements point to (see `rate`'s docs).

use crate::rate;

/// The stub backend's chain clock: timer0 reload 1024 → 16,384 Hz exactly.
pub struct StubClock;

impl rate::Clock for StubClock {
    const TICKS_PER_SAMPLE: u16 = 1_024;
    const CHUNK_SAMPLES: u32 = 512;
}

// The per-declaration contract, checked here rather than trusted (#304): the
// derived rate lands in range and the chunk is whole DMA words.
const _: () = rate::check::<StubClock>();

/// The stub clock's rate is a power of two — exact for `nodiv::seconds_at`'s
/// shift arithmetic. Pinned here so a change to [`StubClock::TICKS_PER_SAMPLE`]
/// that breaks the shift-based UI clock is a compile error, not a silent
/// truncation. (`Option`'s equality is not yet const-stable, so the pin reads
/// through the bool form.)
const _: () = assert!(rate::rate_is_pow2::<StubClock>());
