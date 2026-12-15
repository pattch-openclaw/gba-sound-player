//! The stream configuration is declared once, by a profile (Q22, `SAMPLE-RATE.md`).
//!
//! Four rules, none of which needs a corpus:
//!
//! 1. every rate-shaped constant in `format` is a **projection** of
//!    [`format::DEFAULT_PROFILE`], so there is one place a sample rate is written;
//! 2. the container's `sample_rate`/`hop` fields are **read as data** and tested against
//!    the profile, so an off-profile stream is refused *by name* with its own numbers
//!    echoed back — which is the difference between "malformed" and "not configured";
//! 3. the admissible set has exactly one member **today**, and the test says so without
//!    forbidding it from growing, so a second configuration is a codec decision rather
//!    than a change to a test.
//!
//! 4. added with Q22 §10 and W3.3: the set is **queryable without a stream**, so a caller that is
//!    deciding whether a chain shape and this codec are a buildable combination can ask before it has
//!    bytes. That is `format::admits_stream`, and the shape of it is the rule — a predicate over the
//!    declared set, with nothing to hand back.
//!
//! `make uli-test` runs this with the rest of the uli-lite suite.

use uli_lite::format::{self, FormatProfile};
use uli_lite::{Album, Error};

static TINY_STORAGE: uli_lite::Aligned<{ include_bytes!("fixtures/uli2_tiny.uli").len() }> =
    uli_lite::Aligned(*include_bytes!("fixtures/uli2_tiny.uli"));
const TINY: &[u8] = &TINY_STORAGE.0;

/// `sample_rate` and `hop`, at the offsets the parser reads them.
const SAMPLE_RATE_AT: usize = 8;
const HOP_AT: usize = 12;

#[test]
fn every_rate_shaped_constant_is_a_projection_of_the_profile() {
    // The numbers themselves are pinned elsewhere (the corpus, `uli-probe`, `uli-frame-diff`);
    // what this pins is that they are *not independent statements*. A second copy of 32,768 is
    // how a decorative header field got written in the first place.
    assert_eq!(format::RATE, format::DEFAULT_PROFILE.sample_rate_hz);
    assert_eq!(format::M, format::DEFAULT_PROFILE.hop as usize);
    assert_eq!(
        format::SEEK_INTERVAL,
        format::DEFAULT_PROFILE.seek_interval_frames
    );
    // And the profile is in the declared set: an entry that is not reachable from `PROFILES`
    // is a configuration nothing is allowed to assume. Compared by value, because a `const`
    // has no single address to compare.
    assert!(
        format::PROFILES
            .iter()
            .any(|p| **p == format::DEFAULT_PROFILE)
    );
}

#[test]
fn the_admissible_set_has_one_member_today_and_is_free_to_grow() {
    assert!(
        !format::PROFILES.is_empty(),
        "an empty set means no stream this crate can read"
    );
    assert_eq!(
        format::PROFILES.len(),
        1,
        "one configuration is the current ruling (Q22, 2026-12-02); widening it is a \
         codec-track decision with its own measurements, not an edit to this assertion"
    );
    for profile in format::PROFILES {
        assert!(
            !profile.name.is_empty(),
            "a profile with no name cannot be refused"
        );
        assert!(profile.sample_rate_hz > 0 && profile.hop > 0);
        assert!(profile.seek_interval_frames > 0);
        assert!(
            profile.describes(profile.sample_rate_hz, profile.hop),
            "{} does not describe itself",
            profile.name
        );
    }
    // Distinct: two profiles claiming the same (rate, hop) would make the reader's refusal
    // ambiguous about which one the caller asked for.
    for (i, a) in format::PROFILES.iter().enumerate() {
        for b in &format::PROFILES[i + 1..] {
            assert_ne!(
                (a.sample_rate_hz, a.hop),
                (b.sample_rate_hz, b.hop),
                "{} and {} declare the same stream",
                a.name,
                b.name
            );
        }
    }
}

#[test]
fn a_stream_the_profile_does_not_describe_is_refused_by_name() {
    // The point of this test is the *shape* of the answer, not the rejection: the old code
    // read the field and then returned `BadAlbum` for every value but one, which left the
    // caller with "malformed" and no way to ask "then which one?".
    for at in [SAMPLE_RATE_AT, HOP_AT] {
        let mut blob = TINY.to_vec();
        let declared = (u32_at(&blob, at) + 1_000).to_le_bytes();
        blob[at..at + 4].copy_from_slice(&declared);
        let err = Album::parse(&blob)
            .err()
            .expect("an off-profile stream is refused");
        match err {
            Error::UnsupportedStream {
                sample_rate_hz,
                hop,
                profile,
            } => {
                // The refusal reports what was declared — it does not substitute a rate of
                // its own. Q22 rule 3: a codec may refuse, it may not supply the clock.
                assert_eq!(sample_rate_hz, u32_at(&blob, SAMPLE_RATE_AT));
                assert_eq!(hop, u32_at(&blob, HOP_AT));
                assert_eq!(profile, &format::DEFAULT_PROFILE);
                assert!(!profile.name.is_empty());
                // …and it is distinguishable from a parse failure.
                assert_ne!(err, Error::BadAlbum);
            }
            other => panic!("expected UnsupportedStream, got {other:?}"),
        }
    }
}

#[test]
fn the_set_is_queryable_without_a_stream_and_supplies_nothing() {
    // `admits_stream` exists for one caller: a build deciding whether a backend, a chain shape and a
    // clock are a combination (W3.3's compile-time pairing refusal in `examples/album_player`). What
    // makes it Q22-compatible is its *type*: two numbers in, a bool out. It cannot name a clock, so
    // it cannot become the thing that owns one — which is exactly the failure `SAMPLE-RATE.md` §2b (git history)
    // describes, where "ULI2" was a name for 32,768 Hz in three places that could disagree.
    assert!(
        format::admits_stream(32_768, 512),
        "the one declared configuration"
    );
    for p in format::PROFILES {
        assert!(
            format::admits_stream(p.sample_rate_hz, p.hop),
            "{} must answer yes to its own configuration",
            p.name
        );
    }
    // The other arm's pair, in both of its halves: the FLAC product clock, and the FLAC frame size.
    // These are the two refusals the album player's guard depends on being about the *codec*.
    assert!(!format::admits_stream(16_384, 512), "the FLAC arm's clock");
    assert!(
        !format::admits_stream(32_768, 2_048),
        "the FLAC arm's frame"
    );
    assert!(
        !format::admits_stream(16_384, 2_048),
        "neither half of the other arm"
    );
    // And a rate that is not anyone's: not a rate the GBA divides exactly, not a rate in any table
    // in this crate. Refusing it is the whole job — the caller writes its own refusal, and echoes the
    // numbers it was asked about (`Error::UnsupportedStream` above), not ones this function chose.
    for rate in [0u32, 1, 8_000, 44_100, 48_000, 96_000] {
        assert!(
            !format::admits_stream(rate, 512),
            "{rate} Hz is in no declared profile"
        );
    }
    // A frame size that is a profile's *window* rather than its hop: `describes` is the whole
    // configuration, not a rate match.
    assert_eq!(format::BANDW * format::NBANDS, 512);
    assert!(!format::admits_stream(
        32_768,
        u32::try_from(format::BANDW).unwrap()
    ));
    assert!(!format::admits_stream(32_768, 0));
}

#[test]
fn the_seconds_are_derived_and_the_band_partition_is_the_hop() {
    // `SEEK_INTERVAL` is frames; "4 seconds" is what that means at this clock. The derived
    // quantity is computed here rather than stated, so a second profile cannot inherit it.
    let p: &FormatProfile = &format::DEFAULT_PROFILE;
    let seconds_x100 =
        (format::SEEK_INTERVAL as u64 * p.hop as u64 * 100) / p.sample_rate_hz as u64;
    assert_eq!(
        seconds_x100, 400,
        "the shipped spacing is 4 s at this clock"
    );
    // …and the reason a profile carries a whole configuration: the transform's shape *is* the
    // hop, so the rate and the band partition are not independently configurable.
    assert_eq!(format::BANDW * format::NBANDS, format::M);
    assert_eq!(format::H * 2, format::M);
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}
