//! ULI2/ULA2 format constants from `gba-audio/src/uli/uli_format.h`.
//!
//! **The rate is not a constant of this module.** One [`FormatProfile`] declares the stream
//! configuration — rate, hop, seek spacing — and the constants below are *projections* of it, so
//! there is exactly one place in this crate where a sample rate is written. That is Q22's rule
//! ([`SAMPLE-RATE.md`](../../../SAMPLE-RATE.md)): a codec may state the rates it can build and
//! refuse the rest, but it may not *supply* the rate to whoever is configuring a stream. What
//! lives here is the first alternative, and it is deliberately a set with one member — see
//! [`PROFILES`] for what it takes to grow.

/// ULA2 album magic: `"ULA2"` little-endian.
pub const MAGIC: u32 = 0x3241_4C55;
/// ULA2 container version.
pub const VERSION: u16 = 1;

/// One ULI2 stream configuration: the sample rate, the hop and the seek spacing that go
/// together, as the `ULA2` header carries them.
///
/// These three do not vary independently, which is why the declared object is a whole profile
/// rather than a rate. `hop` fixes the transform (`M = NBANDS × BANDW`), and `seek_interval`
/// is a *time* expressed in frames — at [`FormatProfile::sample_rate_hz`] the shipped value is
/// 4 seconds of audio; the seconds are the derived quantity, never the declared one. The cost
/// model (`crates/uli-enc`'s cycle model, `RECORD.md`'s percentages) is stated at a profile too,
/// so a second configuration inherits none of those measurements.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FormatProfile {
    /// Names the configuration in a refusal. Not carried on the wire: the header carries the
    /// numbers, and this is the human-facing key for them.
    pub name: &'static str,
    /// The stream's sample rate, in Hz: what the header's `sample_rate` field must declare.
    pub sample_rate_hz: u32,
    /// Output samples per frame, i.e. the hop: what the header's `hop` field must declare.
    pub hop: u32,
    /// Frames between seek entries, at this profile.
    pub seek_interval_frames: u32,
}

impl FormatProfile {
    /// Whether this profile is the configuration of a stream declaring `sample_rate_hz` and
    /// `hop`.
    ///
    /// A **test against a declared profile**, not a comparison against a constant: the two are
    /// the same value today, and the difference is what makes the header's rate field a fact
    /// rather than a decoration (Q22, and the `album.rs` refusal this feeds).
    pub const fn describes(&self, sample_rate_hz: u32, hop: u32) -> bool {
        self.sample_rate_hz == sample_rate_hz && self.hop == hop
    }
}

/// The configuration this build of the codec encodes and decodes, and the one every measured
/// figure in `RECORD.md` was taken at.
pub const DEFAULT_PROFILE: FormatProfile = FormatProfile {
    name: "uli2-32768x512",
    sample_rate_hz: 32_768,
    hop: 512,
    seek_interval_frames: 256,
};

/// Every stream configuration this crate knows.
///
/// **One member, and the scope is meant to be able to grow** (Q22 ruling, 2026-12-02). Growing
/// it is a codec-track decision, not an app one: a second entry needs the transform geometry
/// checked (`M`, `NCODED`, the band partition), the tables re-examined for a spectrum that is
/// not the one they were trained on, `crates/uli-enc`'s cost model and default budget restated
/// at the new clock, and every `RECORD.md` figure re-taken — a different profile does not
/// inherit a single one of them. Nothing outside this list may assume a rate exists.
pub const PROFILES: &[&FormatProfile] = &[&DEFAULT_PROFILE];

/// Whether any profile in `profiles` describes the pair `(sample_rate_hz, hop)`.
///
/// The `const` stand-in for `profiles.iter().any(|p| p.describes(sample_rate_hz, hop))`, which cannot
/// be written that way: [`admits_stream`] is called from a build's `const _: () = assert!(…)`
/// (`examples/album_player/src/backend/mod.rs`), and on this toolchain a `const fn` may not call
/// `slice::iter`/`Iterator::any` or use `for`-loop sugar (`E0015: cannot call non-const method`), so
/// the walk is written out as an index loop — the same shape as every other compile-time quantifier
/// here (`EncodeProfile::names_rate`, `ChainShape::admits`, `is_declared_clock`), with the iterator
/// form reserved for questions asked at run time.
///
/// It takes the set as an argument rather than reading [`PROFILES`] itself so the quantifier can be
/// asked of a list that is not the shipped one; the day a second profile is declared, this function is
/// unchanged and [`admits_stream`] still means exactly one thing.
const fn any_profile_describes(profiles: &[&FormatProfile], sample_rate_hz: u32, hop: u32) -> bool {
    let mut i = 0;
    while i < profiles.len() {
        if profiles[i].describes(sample_rate_hz, hop) {
            return true;
        }
        i += 1;
    }
    false
}

/// Whether **any** declared profile is the configuration of a stream at `sample_rate_hz` whose
/// frames carry `frame_samples` output samples.
///
/// A **query, not a supplier** (Q22, `SAMPLE-RATE.md` §10): it answers a question about a
/// configuration someone else declared, and it is deliberately not a function that *returns* a
/// rate for a caller to play at. That inversion is the whole ruling — a codec that names the one
/// rate it supports hands every caller a reason to stop asking, which is how a codec ends up
/// owning a clock it never measured. The set it searches is [`PROFILES`], so the answer and the
/// container refusal in `album.rs` cannot drift: [`Album::parse`](crate::Album::parse) rejects a
/// stream no profile describes, and this says the same thing *before* anyone reads a header.
///
/// `frame_samples` is the hop, not a caller's buffer size: a decoder that emits 512 samples per
/// frame has no configuration in which a 2,048-sample frame exists, so asking about the pair is
/// what makes a chain shape and a codec a checkable combination rather than a hope.
///
/// One pair in, one answer out — and the answer is about a **whole configuration**, which is where it
/// differs from `flac_lite::format::EncodeProfile::admits_stream` of the same name: that one is the
/// product of two independent sets, this one searches a set of pairs.
pub const fn admits_stream(sample_rate_hz: u32, frame_samples: u32) -> bool {
    any_profile_describes(PROFILES, sample_rate_hz, frame_samples)
}

/// The sample rate of [`DEFAULT_PROFILE`], as a projection of the profile.
///
/// Kept as a name because the whole tree uses it; it is not an independent statement of a rate,
/// and a second profile would not change it — callers that must handle more than one
/// configuration take a `&FormatProfile`.
pub const RATE: u32 = DEFAULT_PROFILE.sample_rate_hz;
/// Hop = coefficients per channel per frame; also the output samples per frame.
pub const M: usize = DEFAULT_PROFILE.hop as usize;
/// M / 2: the overlap length and the complex-FFT size.
pub const H: usize = 256;
/// Coefficients per band.
pub const BANDW: usize = 16;
/// Bands per channel.
pub const NBANDS: usize = 32;

/// The band partition *is* the hop: `NBANDS × BANDW == M`, so the transform's shape and the
/// samples-per-frame in the header are one fact and cannot be declared apart. This is the
/// reason [`FormatProfile`] carries a whole configuration rather than a sample rate.
const _: () = assert!(BANDW * NBANDS == M);
/// Coefficients 0..NCODED-1 may be nonzero; the rest must be zero by format rule.
pub const NCODED: usize = 500;
/// Maximum number of band classes (including class 0 = zero band).
pub const MAXK: usize = 16;
/// Maximum Huffman code length.
pub const MAXLEN: usize = 16;
/// First-level Huffman LUT width. This is an implementation detail, not bitstream.
pub const LUTB: usize = 10;
/// Number of quantizer steps in `tables_data::STEP`.
pub const NSTEP: usize = 192;
/// Encoder guarantee: |X| < 2^28 per coded channel (< 2^29 after M/S).
pub const XLIM: i64 = 1 << 28;
/// Frames between seek entries ([`DEFAULT_PROFILE`]'s `seek_interval_frames`: 4 seconds at that
/// clock, because `256 × 512 / 32_768 == 4`). The frames are the declared quantity and the
/// seconds are derived from it — `SAMPLE-RATE.md` §8's rule about numbers named for a derived
/// quantity.
pub const SEEK_INTERVAL: u32 = DEFAULT_PROFILE.seek_interval_frames;
/// Format limit on the number of tracks.
pub const MAX_TRACKS: usize = 32;
/// `sizeof(UliAlbumHeader)` in the C reference.
pub const ALBUM_HEADER_BYTES: usize = 88;
/// `sizeof(UliTrackEntry)` in the C reference.
pub const TRACK_ENTRY_BYTES: usize = 24;
/// `sizeof(UliSeekEntry)` in the C reference.
pub const SEEK_ENTRY_BYTES: usize = 8;

/// Band class 0: the band is zero.
pub const CT_ZERO: u8 = 0;
/// Band class QUAD: four coefficients per Huffman symbol.
pub const CT_QUAD: u8 = 1;
/// Band class PAIR: two coefficients per Huffman symbol.
pub const CT_PAIR: u8 = 2;

/// **E-R4**, the encoder's raw-field bound: `rbits` on every PAIR class.
///
/// A raw pair digit costs `rbits + 1` bits after the group's refill, so the
/// product reader's 16-bit window itself only breaks above 15 and the table
/// parser accepts 16. 5 is what every committed corpus measures and what the
/// encoder is required to hold — the tighter bound is a choice, and this is its
/// one home (`PLAN-OF-RECORD.md` → "The encoder", E-R4).
pub const ENC_PAIR_RBITS_MAX: u8 = 5;

/// **E-R4**, the encoder's escape bound: `esck` on every class.
///
/// The escape field is `t = 2z + 1 + esck` with `z <= 5`, so the window would
/// allow 5; 2 is the measured maximum and the required bound.
pub const ENC_ESCK_MAX: u8 = 2;
