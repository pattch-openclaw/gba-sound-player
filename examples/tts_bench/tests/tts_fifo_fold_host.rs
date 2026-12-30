//! R0.4 witness pins (TTS_PLAN.md → "R0.4 — Make the baseline unloseable").
//!
//! Two-sided gate, one pair of constants:
//!
//! * the ROM side (sync arm in `main.rs`) folds the FIFO bytes it pushes and
//!   folds `FAIL` into its verdict unless they equal the `TTS_EXPECT_FIFO_FOLD`
//!   the Makefile injects — computed by `src/bin/tts-fifo-witness.rs`;
//! * this file pins the *witness* itself. The witness is a pure function of
//!   the renderer, the pinned `fifo_byte` conversion, the period-padding rule
//!   and the baked voice; if any of those drift, the folds below change and
//!   this suite reddens before a ROM with different bytes can be green.
//!
//! Together they close the exact R0 failure: `c52f6ba`'s `((s >> 8) + 128)`
//! and `810a8a2`'s `speak_limited` truncation both change the pushed byte
//! stream without changing a single control-flow assertion — every log said
//! `PASS` for three days. A fold cannot be silently re-satisfied: the other
//! side of each constant lives in the other artifact.
//!
//! Recorded 2026-12-30 from the post-R0.2 tree (renderer at `751b6a4` parity,
//! voice speed 64, chunk 512). A deliberate renderer change re-records these
//! pins exactly like the i16 `speak()` pins — same discipline, one level
//! further down the pipeline.

#![cfg(feature = "backend-sam")]

use tts_bench::fifo_witness::fifo_fold;

/// The fixture the R0.3 baseline row listened to. Matches the hello ROM's
/// `fold pushed=… expected=0x6be2d6f4ff1cb451 MATCH` headless log.
#[test]
fn hello_fold_is_pinned() {
    assert_eq!(fifo_fold("Hello"), 0x6be2d6f4ff1cb451);
}

/// Three gap-separated word sessions — the multi-word shape of the restored
/// loop (per-word fold absorbed in order, padding included).
#[test]
fn sentence_fold_is_pinned() {
    assert_eq!(fifo_fold("Call me Ishmael."), 0x0d6917939d329afa);
}

/// The witness and the ROM must disagree with a *changed* byte stream, not
/// merely agree with the current one. This is the falsification leg that the
/// `+128` class could not pass: flipping the FIFO mapping is a different
/// fold, deterministically. (The padding leg lives beside the definition in
/// `fifo_witness.rs`'s own unit tests.)
#[test]
fn a_shifted_conversion_is_a_different_fold() {
    use gba_playback::checksum::Fnv1a64;
    let samples = sam_lite::speak("Hello", 100, 127, 127, 64).expect("synthesizable");
    let chunk = tts_bench::chunk_samples() as usize;
    let mut wrong = Fnv1a64::new();
    let mut bytes: Vec<u8> = samples
        .iter()
        // The exact `c52f6ba` expression, folded through the same padding
        // rule — what the ROM would report if that regression returned.
        .map(|&s| ((i32::from(s) >> 8) + 128) as u8)
        .collect();
    bytes.resize(samples.len().div_ceil(chunk) * chunk, 0);
    wrong.update(&bytes);
    assert_ne!(
        fifo_fold("Hello"),
        wrong.finish(),
        "the +128 conversion MUST produce a different fold than fifo_byte"
    );
}
