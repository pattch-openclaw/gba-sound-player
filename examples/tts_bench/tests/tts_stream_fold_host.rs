//! F4 — the streaming canon pins (`TTS_PLAN.md` → "F4 — Byte-exact FIFO
//! parity leg, against a *concurrent* witness").
//!
//! These are the pins F4 promised: the streaming fold (whole-text drive of
//! the real `GenericTtsBackend<SamIncrementalRenderer>` through
//! `pull_frame_fifo`, one fold site — `tts_bench::stream_witness`) recorded
//! from the FIXED tree (post `drain_ready` freeze fix, PR #395), in the same
//! PR that lands the witness. No silent re-baseline: a change here is a
//! change to the concurrent canon and must be named in its PR.
//!
//! **What these pins are NOT.** They are not the sync canon
//! (`tts_fifo_fold_host`): the sync fold pads every word to whole DMA periods
//! and refuses over-ring words; the streaming canon has no padding and no
//! refusal, and the two must therefore differ on any multi-word fixture — a
//! leg below pins that difference so a build can never witness the streaming
//! arm with the sync expectation (and vice versa). And the smoke fixture
//! deliberately diverges from a single whole-text batch `speak()` at the
//! chunk seams (the named prosody fact in "F4 fix as landed" — the canon of
//! the CONCURRENT regime is the per-chunk engine-direct stream, which
//! `tts_wrapper_canon_host` holds byte-for-byte); these pins are that stream,
//! folded.
//!
//! The ROM gate is the far end of the same identity: `make tts-bench-rom`
//! runs `tts-fifo-witness --stream` for the ROM's fixture and injects
//! `TTS_EXPECT_STREAM_FOLD`; the streaming ROM folds the bytes its ring
//! accepted and folds MISMATCH into its verdict. These host pins are what
//! make THAT comparison mean something across builds: the witness itself is
//! pinned here, so a witness drift (a factory change, a cadence that stops
//! being content-preserving, a conversion change) reddens this suite before
//! it can silently re-pin a ROM.
//!
//! Recorded 2027-01-02 on the post-#395 tree at voice speed 64 / pitch 100.
//! Cross-witnesses at recording time (all exact):
//! * hello `0xff3e513d998587cf` and smoke `0xdae50b83c04cb055` equal the
//!   driven folds recorded in "F4 fix as landed" — the witness and the fixed
//!   drive are the same byte stream by fold, not by argument;
//! * hello drives 9,245 bytes = the batch pin's 9,242 samples + the named
//!   3-byte F5 untrimmed lead, in 38 pulls — the fresh post-fix ROM's own
//!   `9245 samples in 38 pulls`;
//! * smoke drives 49,475 bytes — the fresh post-fix ROM's `ring_pushed`.

#![cfg(feature = "backend-sam")]

use gba_playback::checksum::FNV_OFFSET;
use tts_bench::stream_witness::{stream_fold, stream_fold_at};

const HELLO: &str = "Hello";
const SENTENCE: &str = "Call me Ishmael.";
/// The bench smoke fixture (`main.rs` `SMOKE_TEXT`, the wrapper-canon suite's
/// second fixture).
const SMOKE: &str = "Hello, world! This is a test.";

const HELLO_FOLD: u64 = 0xff3e513d998587cf;
const SENTENCE_FOLD: u64 = 0x3c6982d533053dc6;
const SMOKE_FOLD: u64 = 0xdae50b83c04cb055;
const CORPUS_FOLD: u64 = 0x0a8c4f9497f904f6;

/// Hello's canonical batch sample count (`0x405c91519386e5ab` in
/// `test_synthesis_hashes`) — the streaming canon must carry it plus the
/// named 3-byte F5 lead and nothing else. If F5 lands (trim parity), THIS is
/// the pin that moves, together with the fold, in that PR.
const HELLO_CANON_SAMPLES: usize = 9_242;
/// The fresh post-fix ROM's smoke `ring_pushed` ("ROM re-measurement —
/// Milestone A close").
const SMOKE_DRIVEN_BYTES: usize = 49_475;

#[test]
fn hello_stream_fold_is_the_pinned_canon() {
    let f = stream_fold(HELLO);
    assert_eq!(f.fold, HELLO_FOLD, "hello streaming fold drifted");
    assert_eq!(
        f.bytes,
        HELLO_CANON_SAMPLES + 3,
        "hello streaming canon is the batch pin + the 3-byte F5 lead"
    );
}

#[test]
fn sentence_stream_fold_is_the_pinned_canon() {
    assert_eq!(stream_fold(SENTENCE).fold, SENTENCE_FOLD);
}

#[test]
fn smoke_stream_fold_is_the_pinned_canon() {
    let f = stream_fold(SMOKE);
    assert_eq!(f.fold, SMOKE_FOLD);
    assert_eq!(
        f.bytes, SMOKE_DRIVEN_BYTES,
        "smoke streaming canon is the post-fix ROM's ring_pushed"
    );
}

#[test]
fn corpus_stream_fold_is_the_pinned_canon() {
    // The two-paragraph Moby Dick fixture at full concurrent scale: 2,173,842
    // bytes ≈ 98.6 s of speech, over-ring words included — every one of the
    // 19 tokens the sync shape refuses by name is IN this canon (that is the
    // F6 requirement, witnessed as content here). ~30 ms host-side, so it
    // belongs in the per-push fold gate.
    let f = stream_fold(tts_bench::corpus::TEXT);
    assert_eq!(f.fold, CORPUS_FOLD, "corpus streaming fold drifted");
    assert_eq!(f.bytes, 2_173_842, "corpus streaming canon length");
}

#[test]
fn fold_is_invariant_to_pull_cadence() {
    // The property that lets the HOST witness fold equal the ROM's: the ROM's
    // pulls interleave with a live DMA consumer and the paced push, so batch
    // boundaries differ run to run — the byte CONTENT must not. 64 is
    // `DEFAULT_FRAME_SIZE` (the backend's internal render step), 512 the
    // ROM's PULL_BATCH; the wrapper-canon suite holds the same pair at the
    // layer below.
    for text in [HELLO, SENTENCE, SMOKE] {
        let slow = stream_fold_at(text, 64);
        let rom = stream_fold_at(text, 512);
        assert_eq!(
            slow.fold, rom.fold,
            "fold moved with pull size for {text:?}"
        );
        assert_eq!(
            slow.bytes, rom.bytes,
            "length moved with pull size for {text:?}"
        );
    }
    // And the default cadence is the ROM's.
    assert_eq!(stream_fold(SMOKE).fold, stream_fold_at(SMOKE, 512).fold);
}

#[test]
fn streaming_canon_is_not_the_sync_canon() {
    // F4's canon-confusion catcher (the anti-pin family from R0.4): the sync
    // fold is per-word + whole-period padding + over-ring refusal, the
    // streaming fold is one continuous stream. They MUST differ on multi-word
    // fixtures, and the pins below name which is which — so a Makefile wiring
    // that hands the sync expectation to a streaming build (or the reverse)
    // cannot read MATCH anywhere.
    let sync_pins = [0x6be2d6f4ff1cb451u64, 0x0d6917939d329afau64]; // hello, sentence
    for (text, sync) in [(HELLO, sync_pins[0]), (SENTENCE, sync_pins[1])] {
        let stream = stream_fold(text).fold;
        assert_ne!(
            stream, sync,
            "streaming canon equals the sync fold pin for {text:?} — one of the two \
             canons drifted, or a build crossed the witnesses"
        );
        assert_eq!(
            tts_bench::fifo_witness::fifo_fold(text),
            sync,
            "the sync pin drifted (that suite is the owner; this is the tripwire)"
        );
    }
}

#[test]
fn empty_text_streams_to_the_offset_basis() {
    // The degenerate case folds to nothing on both canons — and, with it, a
    // fixture that synthesizes no bytes cannot accidentally read MATCH
    // against a real expectation.
    let f = stream_fold("");
    assert_eq!(f.fold, FNV_OFFSET);
    assert_eq!(f.bytes, 0);
}
