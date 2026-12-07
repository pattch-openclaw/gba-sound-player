//! Clock profiles — the one place this app writes a sample rate.
//!
//! **Q22** (`SAMPLE-RATE.md`, ruled 2026-12-01/02). Until it was ruled, a *backend selector*
//! named a clock: `meta::stream_clock` mapped a byte to a number, and the geometry arm a build
//! compiled was selected by `feature = "geometry-uli2"` — a Cargo flag named after a codec. The
//! ruling is the opposite arrangement, and this module is its only authority:
//!
//! 1. **A rate is declared, never derived.** A profile is a name and the rate that name means.
//!    A backend names a codec; nothing in this app turns a codec into a clock.
//! 2. **Everything derived from a rate is computed.** [`ClockProfile::log2`] and
//!    [`ClockProfile::ticks_per_sample`] are functions of the declared number, so a profile
//!    cannot be half-updated; the `1 << log2 == rate` and `2^24 % rate == 0` pins run over
//!    [`ALL`], not only over the selected one.
//! 3. **A second configuration is a widening, not an edit elsewhere.** The list is growable;
//!    what gates it is measurement, and the caller's ruling was that a one-element set is fine
//!    *provided the scope is documented as able to grow*.
//!
//! ## Why a name, and why that name
//!
//! A free number in `album.toml` would make the compile-time pins decorative: the build cannot
//! pin a value it does not know. A named profile keeps them meaningful — `c16384` *is* 16,384 Hz,
//! so the name cannot drift away from the thing it names, and a refusal can quote a name a person
//! can type into the other file. `ALBUM-PLAYER.md` §9.0a's rule for variant geometry ("albums
//! select names, never numbers") is the precedent; a clock is the same kind of decision.
//!
//! ## What is *not* here
//!
//! No chain geometry, no period, no ring depth. Those are a [`crate::geometry::ChainShape`]'s
//! facts, and a shape carries no rate — it declares the clock profiles it has been measured at,
//! and the pairing is refused at compile time. The sample rate itself is a property of the timer
//! the ROM programs, not of any codec.

use crate::geometry::MIXER_TICK_HZ;

/// One stream clock: a name, and the rate that name means.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClockProfile {
    /// The name a build and an `album.toml` both use. Deliberately contains the Hz it declares:
    /// "16k" could be 16,000, and the difference is 41 cents of pitch that no digest in this
    /// repository can hear (Q14).
    pub name: &'static str,
    /// The sample rate, Hz. The only such literal in this crate — everything downstream is
    /// arithmetic on it.
    pub rate_hz: u32,
}

impl ClockProfile {
    /// log2 of [`rate_hz`](Self::rate_hz), **computed** from it, or `None` when the rate is not
    /// a power of two.
    ///
    /// "Not a power of two" and "does not divide [`MIXER_TICK_HZ`] exactly" are the same set,
    /// because `MIXER_TICK_HZ == 2^24`: `crates/gba-playback/src/nodiv.rs`'s shift arithmetic and
    /// the timer reload both need the division to be exact. That is a property of a clock, not a
    /// ruling about a stream — `examples/flac_integration/src/geometry.rs:268-275` states the
    /// same distinction, and it is why an inadmissible rate is a *refusal with a reason* rather
    /// than a silent filter.
    pub const fn log2(&self) -> Option<u32> {
        let mut bits = self.rate_hz;
        let mut log = 0;
        loop {
            if bits == 1 {
                return Some(log);
            }
            if bits & 1 != 0 {
                return None;
            }
            bits >>= 1;
            log += 1;
        }
    }

    /// Timer ticks of [`MIXER_TICK_HZ`] per output sample, or `None` when the clock does not
    /// divide the timer exactly.
    pub const fn ticks_per_sample(&self) -> Option<u32> {
        match self.log2() {
            Some(_) if MIXER_TICK_HZ % self.rate_hz == 0 => Some(MIXER_TICK_HZ / self.rate_hz),
            _ => None,
        }
    }
}

/// 16,384 Hz — `2^24 / 1024`, the shipped FLAC product clock.
pub const C16384: ClockProfile = ClockProfile {
    name: "c16384",
    rate_hz: 16_384,
};

/// 32,768 Hz — `2^24 / 512`, the clock the ULI2 arm has been measured at.
pub const C32768: ClockProfile = ClockProfile {
    name: "c32768",
    rate_hz: 32_768,
};

/// Every clock this app may be built for.
///
/// **Both members are the same configuration family (powers of two), and the list is growable**
/// — Q22's ruling. Widening it is not adding an entry: a new clock has to be measured, because
/// the period in cycles, the ring and prefill depths, the per-period budgets in `ALBUM-PLAYER.md`
/// §7 and §10.2 and every cost figure in `crates/uli-lite/RECORD.md` are stated at a clock.
/// Nothing outside this list may be assumed to exist.
pub const ALL: &[&ClockProfile] = &[&C16384, &C32768];

/// The clock a build gets when it selects no clock feature.
///
/// A **default**, and allowed as one (Q22 rule 4). It is not a *derivation*: nothing here turns a
/// backend into a clock, and the album side has no default at all — `album.toml`'s `[out] clock`
/// is a required key, so the pairing is always stated somewhere and a mismatch is a named refusal
/// in both directions (`meta::Refusal::RateNotThisBuildProfile` at the ROM,
/// `clock-not-admissible` in the bake).
pub const DEFAULT: &ClockProfile = &C16384;

/// The clock **this build** plays at, selected by the feature named after its profile
/// (`clock-c16384`, `clock-c32768`); with no clock feature the build gets [`DEFAULT`]. One feature
/// per profile, named `clock-<profile name>`, is what lets a build script turn the album's declared
/// clock into a feature without a lookup table (the Makefile reads `[out] clock` through
/// `album_bake.py --print-clock`). This lives in the clock module rather than beside
/// [`crate::geometry`]`::ACTIVE_SHAPE` so that there is exactly one place a build names a clock.
///
/// It is never inferred from a backend: `album.toml`'s `[out] clock` is required, so the album
/// always states its clock by name, and the pair is checked on both sides — at the pairing
/// ([`crate::geometry`]`::ACTIVE_SHAPE.admits`), for pairings nothing has measured, and at the
/// manifest for one that disagrees with this binary
/// ([`crate::meta::Refusal::RateNotThisBuildProfile`]).
#[cfg(all(feature = "clock-c16384", feature = "clock-c32768"))]
compile_error!(
    "two clock features are selected; a build plays at one clock (SAMPLE-RATE.md §1b rule 5)"
);
#[cfg(feature = "clock-c32768")]
pub const ACTIVE: &ClockProfile = &C32768;
#[cfg(all(feature = "clock-c16384", not(feature = "clock-c32768")))]
pub const ACTIVE: &ClockProfile = &C16384;
#[cfg(not(any(feature = "clock-c16384", feature = "clock-c32768")))]
pub const ACTIVE: &ClockProfile = DEFAULT;

/// Look a profile up by name — the name `album.toml` and the generated `assets::CLOCK_PROFILE`
/// carry. `None` means the name is not a clock this app knows, which is a refusal, not a
/// fallback to the default.
pub fn by_name(name: &str) -> Option<&'static ClockProfile> {
    ALL.iter().copied().find(|p| p.name == name)
}

// The declared set is well-formed, and the check runs over every member rather than only over
// the selected one — which is a change from W3.1, where the equivalent pins existed only for
// whichever arm a build happened to compile.
const _: () = assert!(MIXER_TICK_HZ == 1 << 24);
const _: () = assert!(every_profile_is_an_exact_and_distinct_clock());

/// Every profile is exactly a power of two, divides [`MIXER_TICK_HZ`] exactly, sits inside the
/// range this app's timer and buffer arithmetic has ever been taken at, and is distinct from every
/// other member. A profile that failed the first two would let [`crate::geometry`] derive a lying
/// `ticks_per_sample`; a duplicate would make a refusal ambiguous about which clock it meant.
///
/// Names being non-empty and unique is checked as a host fact instead (`make album-refusal-test`):
/// string comparison is not a `const` operation, and the numbers are the part a build can break
/// silently.
const fn every_profile_is_an_exact_and_distinct_clock() -> bool {
    let mut i = 0;
    while i < ALL.len() {
        let p = ALL[i];
        let exact = match p.log2() {
            Some(log) => 1u32 << log == p.rate_hz,
            None => false,
        };
        let divides = match p.ticks_per_sample() {
            Some(t) => t * p.rate_hz == MIXER_TICK_HZ,
            None => false,
        };
        if !exact || !divides || p.rate_hz < 8_192 || p.rate_hz > 65_536 {
            return false;
        }
        let mut j = i + 1;
        while j < ALL.len() {
            if p.rate_hz == ALL[j].rate_hz {
                return false;
            }
            j += 1;
        }
        i += 1;
    }
    true
}
