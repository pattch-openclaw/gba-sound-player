//! F0 leg 4 PR A content witness (TTS_PLAN.md → "F0 leg 4 — refined plan").
//!
//! The reciter is a pure text→phoneme function: it is the one F0 lever whose
//! refactor must be **invisible** to every byte downstream. These pins record
//! `text_to_phonemes` output exactly as the pre-refactor code produced it
//! (recorded 2027-01-01 at `40fa17b`, before any edit to
//! `crates/sam-lite/src/reciter/`), so the churn elimination — gating the
//! rule scan on the raw pattern string, hoisting `character_rules()` out of
//! the per-character loop, and removing the trailing `to_owned()` copy — is
//! falsified by these folds reddening, not by a listener noticing later.
//!
//! Why folds of the phoneme *string*, not of audio: the fold/hash pins
//! downstream (`tts_fifo_fold_host.rs`, `test_synthesis_hashes.rs`) already
//! guard the full pipeline, but a reciter semantic drift would first show up
//! there as an audio difference with no name. This suite names it: a busted
//! first-character gate or a lost rule changes a fold here, in the leg whose
//! subject is the reciter. Both suites are expected to redden together for a
//! real drift (the mutation runs in the PR record show exactly that pairing).
//!
//! The hashes are FNV-1a 64 (`gba_playback::checksum::Fnv1a64`, the repo's
//! one fold) over the returned `String`'s UTF-8 bytes; the lengths pin the
//! stream size beside it, so a truncation cannot hide behind a second-order
//! hash coincidence on a differently-sized input.
//!
//! Recorded fixtures: the three canonical pins plus one `mixed` fixture chosen
//! to exercise the arms the corpus barely touches — the multi-character rule
//! sources (`CHILDREN`→`CHAY5LDREHN`, `100TH`), the `RULESET_2` per-character
//! path that the hoisted `character_rules()` serves (digits and punctuation),
//! flag-0 characters (the em dash, the parentheses → spaces), and the
//! apostrophe inside a word — plus the PR A′ ingest fixture below, whose
//! accented letters, dashes, curly quotes and non-BMP char pin the byte-level
//! ingest mapping introduced by that PR.
//!
//! Where this runs: `make tts-fold-test` — the per-push ci-fast leg —
//! collects this file beside `tts_fifo_fold_host` (widened with the PR that
//! added it), so a reciter drift names the reciter on the push rather than
//! only surfacing through an audio fold. On `make tts-test` with the default
//! stub arm nothing here collects — `#![cfg]`-gated like every other sam-arm
//! suite, which is precisely the "a suite that runs nothing goes green"
//! caveat: the per-push answer is the fold-test leg, not silence here.

#![cfg(feature = "backend-sam")]

use gba_playback::checksum::Fnv1a64;

fn phoneme_fold(text: &str) -> (usize, u64) {
    let phonemes = sam_lite::reciter::text_to_phonemes(text)
        .unwrap_or_else(|_| panic!("fixture must be recitable: {text:?}"));
    let mut fold = Fnv1a64::new();
    fold.update(phonemes.as_bytes());
    (phonemes.len(), fold.finish())
}

/// The R0 baseline fixture. 5 letters, one rule application, and the whole
/// downstream pipeline's smallest witness.
#[test]
fn hello_phonemes_are_pinned() {
    assert_eq!(phoneme_fold("Hello"), (8, 0xb247db71dc81b077));
}

/// Three words — the multi-rule, word-boundary shape (`.` punctuation and
/// the leading-space padding the prefix rules read).
#[test]
fn sentence_phonemes_are_pinned() {
    assert_eq!(phoneme_fold("Call me Ishmael."), (21, 0xc662e2e89314352b));
}

/// The corpus fixture, 1,856 phoneme bytes over the 1,507-byte text. This is
/// the leg the plan demands ("pins `text_to_phonemes(corpus)` byte-for-byte,
/// recorded from the current code before the refactor"); at 2 M output samples
/// downstream it is also the exact input whose probe front-end row (recite =
/// 349,472,049 c on the corpus arm) the PR's A/B reads.
#[test]
fn corpus_phonemes_are_pinned() {
    assert_eq!(
        phoneme_fold(tts_bench::corpus::TEXT),
        (1856, 0xbb448993dc4439df)
    );
}

/// The arm-picker: multi-char rule sources, the `RULESET_2` digit/punctuation
/// path (per-character `character_rules()` matching — the hoist's own target),
/// flag-0 → space substitution, and an in-word apostrophe. A first-character
/// gate that rejects a multi-char rule, or a `character_rules()` build that
/// changed per-call, reddens this leg while the hello leg stays green.
#[test]
fn mixed_fixture_phonemes_are_pinned() {
    assert_eq!(
        phoneme_fold("The CHILDREN sang 3 songs; people's (fine!) — 100TH time?"),
        (93, 0x140566c3b6de8f97)
    );
}

/// The PR A′ ingest fixture (recorded at `ee0f4c8`, the PR-A merge, through
/// the frozen pre-migration engine — `sam_lite::reciter::oracle`, which *is*
/// that revision's engine). Every non-ASCII char here must contribute
/// **exactly one** flag-0 space: the em dash, both curly quotes, both
/// accented letters, and the non-BMP smiley — which under a byte-level
/// build of the padded input (`text.bytes()`) would each become *multiple*
/// spaces, one per UTF-8 byte. That is the one mapping a char→byte rewrite
/// can get wrong without touching a single rule, and the corpus's own
/// em-dashes already pin part of it; this leg covers what the corpus does
/// not. Expected string:
/// `" NAH VIY KAEF S  KWOW5TIXD     THRIY4 AYTEHMZ."`
#[test]
fn non_ascii_ingest_phonemes_are_pinned() {
    assert_eq!(
        phoneme_fold("Naïve—café's \u{201c}quoted\u{201d} \u{1f642} 3 items."),
        (46, 0x9613c0df3ee10f28)
    );
}

/// Placeholder catcher: the suite is a witness only if the constants are the
/// recorded ones. A fold equal to the bare FNV-1a offset basis would mean an
/// empty input was pinned; equal folds across fixtures would mean a copy-paste.
#[test]
fn pins_are_distinct_and_not_the_offset_basis() {
    use gba_playback::checksum::FNV_OFFSET;
    let folds = [
        phoneme_fold("Hello").1,
        phoneme_fold("Call me Ishmael.").1,
        phoneme_fold(tts_bench::corpus::TEXT).1,
        phoneme_fold("The CHILDREN sang 3 songs; people's (fine!) — 100TH time?").1,
        phoneme_fold("Naïve—café's \u{201c}quoted\u{201d} \u{1f642} 3 items.").1,
    ];
    for (i, a) in folds.iter().enumerate() {
        assert_ne!(*a, FNV_OFFSET, "pin {i} reads the empty-input basis");
        for (j, b) in folds.iter().enumerate() {
            if i != j {
                assert_ne!(*a, *b, "pins {i} and {j} are equal — copy-paste");
            }
        }
    }
}
