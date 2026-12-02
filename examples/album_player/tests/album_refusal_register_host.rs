//! The refusal register, tested apart from any particular album.
//!
//! Two facts, both of which belong to the *register* rather than to a baked blob:
//!
//! 1. every `meta::Refusal` variant says which rule fired, in words a person can act
//!    on (§9.0: a refusal that only names a byte offset sends someone to read the
//!    parser);
//! 2. the clock vocabulary is exactly one table (`clock_profiles::ALL`), a backend selector
//!    supplies no clock at all, and every clock refusal names the profile it means — the Q22
//!    arrangement, checked in one file rather than inferred from the absence of a rule elsewhere.
//!
//! This file is deliberately **not arm-gated**. `Refusal`'s `Display` and `clock_profiles` do not
//! depend on which clock profile or chain shape is compiled, while the two pack suites do
//! (`album_pack_host.rs` restates the `flac` fixture,
//! `album_uli2_pack_host.rs` the `uli2` one). A variant added to the enum with no
//! message, or a shape pointing at a rate nobody declared, is a defect whichever build someone
//! happened to make — so it is checked in a file that has no opinion about the build.
//! `make album-refusal-test` runs it, and both pack gates depend on that target.

use album_player::clock_profiles;
use album_player::meta::{self, Refusal};

/// The rate a named clock profile declares, looked up from the app's own declared set rather than
/// copied into this file. A name that is not in the table is a failure of the test, not a `None`.
fn profile_rate(name: &str) -> u32 {
    clock_profiles::by_name(name)
        .unwrap_or_else(|| panic!("{name} is not a declared clock profile"))
        .rate_hz
}

#[test]
fn no_backend_selector_supplies_a_clock() {
    // Q22 rule 1, stated as an absence: the backend bytes are a closed vocabulary — an unknown one
    // is `Refusal::BackendUnknown` — and they name *codecs*. There is deliberately no function in
    // this crate from a backend byte to a sample rate any more, so this test asserts the shape of
    // the vocabulary and nothing about a clock. The clock side is the next two tests.
    assert_eq!(meta::BACKEND_STUB, 0);
    assert_eq!(meta::BACKEND_FLAC, 1);
    assert_eq!(meta::BACKEND_ULI2, 2);
}

#[test]
fn the_declared_clock_profiles_are_one_table() {
    // Every declared clock: named, named uniquely, at a distinct rate, exactly a power of two (the
    // same thing as dividing `2^24` exactly), and answering to its own name. This is the runtime
    // twin of the compile-time pins in `clock_profiles.rs`; the compile-time ones cannot say
    // anything about strings.
    assert!(!clock_profiles::ALL.is_empty(), "no clock is declared");
    for profile in clock_profiles::ALL {
        assert!(
            !profile.name.is_empty(),
            "a profile with no name cannot be refused"
        );
        assert_eq!(
            clock_profiles::by_name(profile.name).map(|p| p.rate_hz),
            Some(profile.rate_hz),
            "{} does not resolve to its own rate",
            profile.name
        );
        assert_eq!(
            1u32 << profile.log2().unwrap_or(u32::MAX),
            profile.rate_hz,
            "{} is not a power of two",
            profile.name
        );
        assert_eq!(
            profile.ticks_per_sample().map(|t| t * profile.rate_hz),
            Some(album_player::geometry::MIXER_TICK_HZ),
            "{} does not divide the mixer clock exactly",
            profile.name
        );
    }
    for (i, a) in clock_profiles::ALL.iter().enumerate() {
        for b in &clock_profiles::ALL[i + 1..] {
            assert_ne!(a.name, b.name, "two profiles named {}", a.name);
            assert_ne!(
                a.rate_hz, b.rate_hz,
                "{} and {} are the same clock",
                a.name, b.name
            );
        }
    }
    // The list is **not** pinned to a length. Q22's ruling is that a one-element admissible set is
    // acceptable today provided the scope is documented as able to grow, so the only cardinality
    // claim this file makes is "at least one". What gates a new member is measurement, and that is
    // the next test's job.
    assert!(
        clock_profiles::ALL.len() >= 1,
        "the set is declared to be growable, but it is empty"
    );
}

#[test]
fn every_chain_shape_admits_only_declared_clocks_and_at_least_one() {
    // The other half of the pair: a shape (which owns no rate) names the clocks it has been
    // measured at, and each of those must be a declared profile. Today both lists have one member,
    // which is the honest answer and not a permanent rule — widening one is a re-measurement plus
    // an entry, and this test keeps "plus an entry" from meaning "plus a new rate invented in the
    // wrong file".
    for shape in [
        album_player::geometry::FLAC_SHAPE,
        album_player::geometry::ULI2_SHAPE,
    ] {
        assert!(!shape.name.is_empty());
        assert!(
            !shape.admissible_clocks.is_empty(),
            "{} admits no clock, so no build can use it",
            shape.name
        );
        for clock in shape.admissible_clocks {
            assert!(
                clock_profiles::ALL.iter().any(|p| p.name == clock.name),
                "{} admits {}, which is not a declared clock profile",
                shape.name,
                clock.name
            );
            assert!(
                shape.admits(clock),
                "{} does not admit its own clock",
                shape.name
            );
        }
    }
}

#[test]
fn an_undeclared_profile_name_refuses_rather_than_defaulting() {
    // `by_name` is what `album.toml`'s `[out] clock` and the generated `assets::CLOCK_PROFILE` are
    // checked with. An unknown name must be a refusal: defaulting it would put a silent 16,384 Hz
    // under a manifest that asked for something else, which is the failure this whole change exists
    // to make impossible.
    assert!(clock_profiles::by_name("16k").is_none());
    assert!(clock_profiles::by_name("").is_none());
    assert_eq!(profile_rate("c16384"), 16_384);
    assert_eq!(profile_rate("c32768"), 32_768);
}

#[test]
fn every_refusal_names_its_rule() {
    let refusals = [
        Refusal::BadMagic,
        Refusal::UnsupportedVersion { version: 3 },
        Refusal::TrackCount { n_tracks: 0 },
        Refusal::RateNotThisBuildProfile {
            rate_hz: 32_768,
            build_rate_hz: 16_384,
            profile: "c16384",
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
fn the_clock_refusal_names_the_profile_and_both_repairs() {
    // There used to be two rate refusals with opposite repairs, because there were two ways for a
    // rate to disagree: with its own backend byte, or with the build. Q22 removed the first, so the
    // message carries the weight on its own — it has to name the profile (the string either file
    // carries) and say both ways out (bake for this profile, or build for that one). A message that
    // only printed two numbers would send someone to the wrong file.
    let wrong_build = Refusal::RateNotThisBuildProfile {
        rate_hz: profile_rate("c32768"),
        build_rate_hz: profile_rate("c16384"),
        profile: "c16384",
    }
    .to_string();
    assert!(
        wrong_build.contains("c16384"),
        "a clock refusal that does not name the profile cannot be acted on: {wrong_build}"
    );
    assert!(
        wrong_build.contains("bake") && wrong_build.contains("build"),
        "the refusal must say which two things can be changed: {wrong_build}"
    );
}
