//! The refusal register, tested apart from any particular album.
//!
//! Two facts, both of which belong to the *register* rather than to a baked blob:
//!
//! 1. every `meta::Refusal` variant says which rule fired, in words a person can act
//!    on (§9.0: a refusal that only names a byte offset sends someone to read the
//!    parser);
//! 2. the backend selector ↔ stream-clock table is exactly one table, and it agrees
//!    with what `src/geometry.rs` declares for each arm — the pair `meta::parse`
//!    refuses on.
//!
//! This file is deliberately **not arm-gated**. `Refusal`'s `Display` and
//! `meta::stream_clock` do not depend on which geometry arm is compiled, while the two
//! pack suites do (`album_pack_host.rs` restates the `flac` fixture,
//! `album_uli2_pack_host.rs` the `uli2` one). A variant added to the enum with no
//! message, or a selector with no clock, is a defect whichever arm someone happened to
//! build — so it is checked in a file that has no opinion about the arm.
//! `make album-refusal-test` runs it, and both pack gates depend on that target.

use album_player::meta::{self, Refusal};

/// The clock of the named geometry arm, from the app's own declared facts rather than
/// a number copied into this file.
fn arm_rate(uli2: bool) -> u32 {
    if uli2 {
        album_player::geometry::ULI2_RATE_HZ
    } else {
        album_player::geometry::FLAC_RATE_HZ
    }
}

#[test]
fn each_backend_selector_declares_one_stream_clock() {
    // The rate field is not independent of the backend byte (§4.3 rule 1: the
    // manifest is authoritative, and the pair it declares has to be one the audio
    // chain can honour). These are the two arms' declared clocks, restated from
    // `geometry.rs` and checked against the mapping `parse` uses.
    assert_eq!(
        meta::stream_clock(meta::BACKEND_STUB),
        Some(arm_rate(false))
    );
    assert_eq!(
        meta::stream_clock(meta::BACKEND_FLAC),
        Some(arm_rate(false))
    );
    assert_eq!(meta::stream_clock(meta::BACKEND_ULI2), Some(arm_rate(true)));
    assert_eq!(meta::stream_clock(7), None, "byte 7 is not a backend");
}

#[test]
fn the_clock_table_declares_no_third_arm() {
    // A selector byte that is not one of the three known ones has no clock, and the
    // two arms' clocks are the two `geometry.rs` declares — nothing else may appear
    // in the table, because every entry in it is a rate some ROM will insist on.
    assert_eq!(meta::BACKEND_STUB, 0);
    assert_eq!(meta::BACKEND_FLAC, 1);
    assert_eq!(meta::BACKEND_ULI2, 2);
    assert_ne!(
        album_player::geometry::FLAC_RATE_HZ,
        album_player::geometry::ULI2_RATE_HZ,
        "two arms, two clocks; a table with one entry is a table with a bug"
    );
    for backend in 3u8..=255 {
        assert_eq!(
            meta::stream_clock(backend),
            None,
            "byte {backend} is a backend"
        );
    }
}

#[test]
fn every_refusal_names_its_rule() {
    let refusals = [
        Refusal::BadMagic,
        Refusal::UnsupportedVersion { version: 3 },
        Refusal::TrackCount { n_tracks: 0 },
        Refusal::RateNotProductClock { rate_hz: 32_768 },
        Refusal::RateNotThisBuildClock {
            rate_hz: 32_768,
            build_rate_hz: 16_384,
        },
        Refusal::BarCellsMismatch { bar_cells: 64 },
        Refusal::BackendUnknown { backend: 7 },
        Refusal::TrackBackendMismatch {
            track: 0,
            entry_backend: meta::BACKEND_ULI2,
            album_backend: meta::BACKEND_FLAC,
        },
        Refusal::SectionOrder {
            what: "string pool",
            offset: 4,
            expected: 0,
        },
        Refusal::LengthInconsistent {
            have: 1,
            expected: 64,
        },
        Refusal::PoolTooLarge {
            pool_len: 0x1_0000,
            limit: 0x1_0000,
        },
        Refusal::AssetRegionOverflow {
            offset: 0xffff_fff0,
            len: 0x20,
        },
        Refusal::PaddingNotZero {
            offset: 0,
            value: 0x41,
        },
        Refusal::NonZeroReserved {
            offset: 7,
            value: 1,
        },
        Refusal::PoolOffsetOutOfRange {
            offset: 0xFFFF,
            pool_len: 64,
        },
        Refusal::TitleNotAscii {
            offset: 0,
            byte: 0xC4,
        },
        Refusal::MissingTerminator { offset: 3 },
        Refusal::TrackSampleRange {
            track: 1,
            start_sample: 0,
            n_samples: 0,
            album_samples: 1,
        },
        Refusal::AssetOutOfBounds {
            track: 0,
            offset: 0,
            len: 0,
            asset_len: 0,
        },
        Refusal::ReciprocalInconsistent {
            track: 0,
            n_samples: 1,
            recip: 0,
        },
        Refusal::ChecksumMismatch {
            stored: 0,
            computed: 1,
        },
        Refusal::AssetsMismatch {
            stored: 0,
            computed: 1,
        },
    ];
    for refusal in refusals {
        let text = refusal.to_string();
        assert!(!text.is_empty(), "{refusal:?} has no message");
        assert_ne!(
            text,
            format!("{refusal:?}"),
            "{refusal:?} fell back to Debug"
        );
    }
}

#[test]
fn the_two_arm_refusals_point_at_different_repairs() {
    // `RateNotProductClock` and `RateNotThisBuildClock` are one pair and the repairs
    // are opposite: the first says the manifest disagrees with itself (re-bake), the
    // second says the manifest is fine and the *build* is the other arm (build that
    // arm). A message that lost the second's "other arm" wording would send someone
    // to the wrong file, so the wording is part of the rule.
    let contradicts_itself = Refusal::RateNotProductClock { rate_hz: 8_000 }.to_string();
    let wrong_build = Refusal::RateNotThisBuildClock {
        rate_hz: album_player::geometry::FLAC_RATE_HZ,
        build_rate_hz: album_player::geometry::ULI2_RATE_HZ,
    }
    .to_string();
    assert!(
        contradicts_itself.contains("backend"),
        "a rate refusal that does not name the selector cannot be acted on: {contradicts_itself}"
    );
    assert!(
        wrong_build.contains("arm"),
        "an arm mismatch must say it is an arm mismatch: {wrong_build}"
    );
}
