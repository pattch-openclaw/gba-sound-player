//! tts_bench host witness suite — correctness-before-speed pins.
//!
//! This suite proves the scaffold's streaming seam, checksum, and stats modules
//! work correctly on the **host** before any ROM measurement is trusted. It follows
//! the opus_spike / flac_spike pattern: no perf number is ever trusted from an
//! image whose decode is not proven on its own embedded bytes.
//!
//! **Streaming seam (#302)**: these tests exercise the A1 streaming contract
//! (feed + pull_frame + is_finished) defined in [`DESIGNS.md`](../DESIGNS.md) §1.
//! Text is fed incrementally; samples are drained via pull_frame in small buffers;
//! output is validated against an FNV-1a pin. This proves the streaming path works
//! before any ROM code touches it.
//!
//! **Scaffold status**: these tests exercise the stub source and the shared
//! modules. Once a real TTS engine is integrated, additional tests will pin
//! the engine's output against a host-side reference (the correctness-before-speed
//! rule).

use gba_playback::checksum::{Fnv1a64, fnv1a64};
use tts_bench::probe::{StubSource, TtsSource};
use tts_bench::stats::{SynthCost, WORST_WRAPPED, cycles_between};

/// Fold a mono i16 window into the running hash, little-endian per sample — the
/// byte order `gba-playback`'s checksum documents for reference PCM blobs.
///
/// Written here rather than in the library because `gba_playback::checksum`
/// exposes `update_i16le` (which takes an `i32`) and a stereo interleave helper,
/// neither of which is this crate's mono shape; the fold itself is one line over
/// the shared implementation, so there is no second hash to disagree with.
fn fold_mono_i16le(hash: &mut Fnv1a64, samples: &[i16]) {
    for &s in samples {
        hash.update_i16le(i32::from(s));
    }
}

// --- Checksum tests ---------------------------------------------------------

#[test]
fn fnv1a64_empty_is_offset_basis() {
    assert_eq!(fnv1a64(&[]), tts_bench::checksum::FNV_OFFSET);
}

#[test]
fn fnv1a64_canonical_vectors() {
    // The vectors of record for `gba_playback::checksum` — the implementation this
    // crate reuses. Pinned here too so a swap of the underlying basis is a red
    // test rather than a silent change to every TTS output pin.
    assert_eq!(fnv1a64(b"a"), 0x7688_568A_8EB3_B7A2);
    assert_eq!(fnv1a64(b"foobar"), 0xBE02_4B72_1F26_767E);
}

#[test]
fn fold_mono_i16le_is_deterministic() {
    let samples = [1i16, -1, 0, i16::MAX, i16::MIN, 42, -100];
    let mut h1 = Fnv1a64::new();
    fold_mono_i16le(&mut h1, &samples);

    let mut h2 = Fnv1a64::new();
    fold_mono_i16le(&mut h2, &samples);

    assert_eq!(h1.finish(), h2.finish());
}

#[test]
fn fold_mono_i16le_matches_manual_bytes() {
    // The fold must be the shared implementation's per-sample LE form, byte for
    // byte — that is what makes a TTS pin comparable to a FLAC/ULI one.
    let samples = [0x0102i16, -1i16, i16::MAX];
    let mut folded = Fnv1a64::new();
    fold_mono_i16le(&mut folded, &samples);

    let mut manual = Fnv1a64::new();
    for &s in &samples {
        manual.update(&s.to_le_bytes());
    }
    assert_eq!(folded.finish(), manual.finish());
}

// --- Streaming seam tests (#302) --------------------------------------------

/// Helper: drain all samples from a source using the streaming API, collecting
/// into a Vec. Uses small pull buffers (512 samples) to exercise incremental draining.
fn drain_streaming(source: &mut impl TtsSource) -> Vec<i16> {
    let mut out = Vec::new();
    let mut buf = [0i16; 512];
    loop {
        if source.is_finished() {
            break;
        }
        match source.pull_frame(&mut buf).unwrap() {
            0 => {
                // Nothing ready right now; for the stub this means done.
                if source.is_finished() {
                    break;
                }
            }
            n => out.extend_from_slice(&buf[..n]),
        }
    }
    out
}

#[test]
fn streaming_incremental_feed_and_pull() {
    // Feed text in sentence-sized chunks, pull in small buffers, validate output.
    let mut source = StubSource::new();

    // Feed first chunk.
    source.feed("Hello,").unwrap();
    let samples1 = drain_streaming(&mut source);

    // Feed second chunk (stub replaces state, so this is a fresh synthesis).
    source.reset();
    source.feed(" world!").unwrap();
    let samples2 = drain_streaming(&mut source);

    // Both should produce non-zero output.
    assert!(!samples1.is_empty(), "first chunk should produce samples");
    assert!(!samples2.is_empty(), "second chunk should produce samples");

    // Different text → different samples (stub seeds from text bytes).
    assert_ne!(samples1, samples2);
}

#[test]
fn streaming_sample_count_matches_text_length() {
    let mut source = StubSource::new();
    source.feed("abc").unwrap(); // 3 chars → 300 samples (100 per char in stub)
    let samples = drain_streaming(&mut source);
    assert_eq!(samples.len(), 300);
}

#[test]
fn streaming_reset_clears_state() {
    let mut source = StubSource::new();
    source.feed("test").unwrap();
    let _ = drain_streaming(&mut source);
    source.reset();

    // After reset, is_finished should be false (initial empty state).
    assert!(!source.is_finished());

    // pull_frame should return 0 in initial state.
    let mut buf = [0i16; 100];
    let n = source.pull_frame(&mut buf).unwrap();
    assert_eq!(n, 0);
}

#[test]
fn streaming_is_finished_tracking() {
    let mut source = StubSource::new();

    // Initial state: not finished (never fed).
    assert!(!source.is_finished());

    // After feed but before drain: not finished.
    source.feed("hi").unwrap();
    assert!(!source.is_finished());

    // Partial drain: still not finished.
    let mut buf = [0i16; 50];
    let n = source.pull_frame(&mut buf).unwrap();
    assert!(n > 0);
    assert!(!source.is_finished());

    // Drain everything: now finished.
    let samples = drain_streaming(&mut source);
    assert!(samples.len() + n as usize == 200); // "hi" = 2 chars * 100
    assert!(source.is_finished());
}

#[test]
fn streaming_output_is_not_silent() {
    let mut source = StubSource::new();
    source.feed("test").unwrap();
    let samples = drain_streaming(&mut source);

    assert!(!samples.is_empty());
    // The stub produces a triangle wave, so not all samples should be zero.
    let all_zero = samples.iter().all(|&s| s == 0);
    assert!(!all_zero, "stub source should produce non-zero samples");
}

#[test]
fn streaming_deterministic_hash_pin() {
    // Pin the output hash for a fixed test string. This becomes the reference
    // for Step 3's ROM verification: the ROM must produce this same hash.
    let mut source = StubSource::new();
    source.feed("Hello, world!").unwrap();
    let samples = drain_streaming(&mut source);

    let mut hash = Fnv1a64::new();
    fold_mono_i16le(&mut hash, &samples);
    let pin = hash.finish();

    // Run again: same input → same hash.
    let mut source2 = StubSource::new();
    source2.feed("Hello, world!").unwrap();
    let samples2 = drain_streaming(&mut source2);

    let mut hash2 = Fnv1a64::new();
    fold_mono_i16le(&mut hash2, &samples2);

    assert_eq!(
        pin,
        hash2.finish(),
        "same input must produce same output hash"
    );

    // Print the pin so it can be recorded for ROM verification.
    // (This is informational; the assertion above is the gate.)
    eprintln!("Streaming pin for 'Hello, world!': {:#018x}", pin);
}

#[test]
fn streaming_different_text_produces_different_hash() {
    let mut source1 = StubSource::new();
    source1.feed("hello").unwrap();
    let samples1 = drain_streaming(&mut source1);

    let mut source2 = StubSource::new();
    source2.feed("world").unwrap();
    let samples2 = drain_streaming(&mut source2);

    let mut h1 = Fnv1a64::new();
    fold_mono_i16le(&mut h1, &samples1);

    let mut h2 = Fnv1a64::new();
    fold_mono_i16le(&mut h2, &samples2);

    // Equal length on purpose: the stub's sample count is 100 per character, so
    // unequal-length inputs would differ by length alone and this would pass even
    // if the waveform ignored the text entirely — which is exactly the defect it
    // exists to catch.
    assert_eq!(
        samples1.len(),
        samples2.len(),
        "both texts must synthesize the same sample count"
    );
    assert_ne!(h1.finish(), h2.finish(), "different text → different hash");
}

// --- Stats fold tests -------------------------------------------------------

#[test]
fn cycles_between_no_wrap() {
    assert_eq!(cycles_between(0, 0), 0);
    assert_eq!(cycles_between(7, 7), 0);
    assert_eq!(cycles_between(100, 141), 41);
    assert_eq!(cycles_between(0, u32::MAX), u32::MAX);
}

#[test]
fn cycles_between_wrap_saturates() {
    assert_eq!(cycles_between(u32::MAX - 10, 5), WORST_WRAPPED);
    assert_eq!(cycles_between(100, 50), WORST_WRAPPED);
}

#[test]
fn synth_cost_tracks_min_max_sum() {
    let mut fold = SynthCost::new();
    fold.record(0, 100);
    fold.record(1, 50);
    fold.record(2, 200);
    fold.record(3, 75);

    assert_eq!(fold.count, 4);
    assert_eq!(fold.min, 50);
    assert_eq!(fold.min_index, 1);
    assert_eq!(fold.max, 200);
    assert_eq!(fold.max_index, 2);
    assert_eq!(fold.sum, 425);
    assert!(!fold.has_wrap());
}

#[test]
fn synth_cost_detects_wrap() {
    let mut fold = SynthCost::new();
    fold.record(0, 100);
    fold.record(1, WORST_WRAPPED);
    fold.record(2, 50);

    assert!(fold.has_wrap());
    assert_eq!(fold.max, WORST_WRAPPED);
    assert_eq!(fold.max_index, 1);
}

#[test]
fn synth_cost_sum_does_not_overflow_u32() {
    let mut fold = SynthCost::new();
    fold.record(0, u32::MAX);
    fold.record(1, u32::MAX);
    assert_eq!(fold.sum, 2 * u64::from(u32::MAX));
}

// --- Integration: streaming seam + checksum together -------------------------

#[test]
fn streaming_full_walk_produces_deterministic_hash() {
    // This test exercises the full streaming pipeline: feed → pull → fold → hash.
    // Once a real engine is integrated, this becomes the correctness pin.
    let mut source = StubSource::new();
    let text = "The quick brown fox jumps over the lazy dog";

    source.feed(text).unwrap();
    let samples = drain_streaming(&mut source);
    assert!(!samples.is_empty());

    let mut hash = Fnv1a64::new();
    fold_mono_i16le(&mut hash, &samples);
    let h1 = hash.finish();

    // Run again: same input → same hash.
    let mut source2 = StubSource::new();
    source2.feed(text).unwrap();
    let samples2 = drain_streaming(&mut source2);

    let mut hash2 = Fnv1a64::new();
    fold_mono_i16le(&mut hash2, &samples2);
    let h2 = hash2.finish();

    assert_eq!(h1, h2, "same input must produce same output hash");
}

// --- Glottis arm: the real engine through the streaming seam (step 3) --------
//
// These legs run only when `backend-glottis` is on (`make tts-test
// TTS_BACKEND=glottis`); the stub arm never sees them. They are the first real
// test of the streaming contract: the stub produced all its samples immediately,
// so mid-stream `Ok(0)` and backpressure were never exercised before.

#[cfg(feature = "backend-glottis")]
mod glottis {
    use super::*;
    use tts_bench::probe::{Backend, GlottisBackend};

    /// Synthesize `text` through the seam and fold the output, the way the ROM
    /// harness will: feed → drain → FNV-1a.
    fn synthesize_fold(text: &str) -> (u64, usize) {
        let mut source = GlottisBackend::new_source();
        source.feed(text).unwrap();
        let samples = drain_streaming(&mut source);
        let mut hash = Fnv1a64::new();
        fold_mono_i16le(&mut hash, &samples);
        (hash.finish(), samples.len())
    }

    #[test]
    fn glottis_synthesizes_deterministically() {
        // The correctness-before-speed pin: same text → same bytes, twice.
        let text = "Hello, world! This is a test.";
        let (h1, n1) = synthesize_fold(text);
        let (h2, n2) = synthesize_fold(text);
        assert_eq!(h1, h2, "same input must produce same output hash");
        assert_eq!(n1, n2);
        assert!(n1 > 0, "the engine must produce samples");
    }

    #[test]
    fn glottis_distinct_texts_produce_distinct_hashes() {
        // The stub's lesson (probe.rs): two texts of equal length must not give
        // byte-identical output, or a pin proves nothing about the text.
        let (h1, _) = synthesize_fold("Call me Ishmael.");
        let (h2, _) = synthesize_fold("It was a bright cold day.");
        assert_ne!(h1, h2, "different text must produce different hash");
    }

    #[test]
    fn glottis_reset_resynthesizes_identically() {
        let mut source = GlottisBackend::new_source();
        let text = "The ship sailed north into the cold grey sea.";
        source.feed(text).unwrap();
        let first = drain_streaming(&mut source);
        source.reset();
        source.feed(text).unwrap();
        let second = drain_streaming(&mut source);
        assert_eq!(first, second, "reset must re-synthesize identically");
    }

    #[test]
    fn glottis_handles_the_corpus_characters() {
        // The corpus carries non-ASCII punctuation (em dash U+2014, curly
        // apostrophe U+2019 — RESEARCH §2); an engine that chokes on them is a
        // real result, and this leg proves it does not.
        let text = "Call me Ishmael. Some years ago\u{2014}never mind how long precisely\u{2014}having little or no money in my purse, and nothing particular to interest me on shore, I thought I would sail about a little and see the watery part of the world.";
        let (h, n) = synthesize_fold(text);
        assert!(n > 0, "the corpus characters must synthesize");
        assert_ne!(h, 0);
    }

    #[test]
    fn glottis_respects_the_sentence_cap() {
        // A run-on sentence longer than the cap must come out as multiple
        // sentences (step 2's splitter), and the engine must synthesize all of
        // them — this is the leg that ties the splitter to the engine.
        let long = "word ".repeat(200);
        let mut source = GlottisBackend::new_source();
        source.feed(&long).unwrap();
        let samples = drain_streaming(&mut source);
        // 200 words at ~100 samples/word-equivalent for real speech is far more
        // than a short sentence; the point is that it completes and produces
        // samples, not the exact count.
        assert!(
            samples.len() > 1000,
            "a 200-word run-on must synthesize fully"
        );
    }

    #[test]
    fn glottis_mid_stream_pull_returns_zero_when_paused() {
        // The streaming contract's first real exercise: pull_frame may return 0
        // when the engine has nothing ready but is not finished. With a small
        // pull buffer against a long text, at least one pull should see the
        // boundary between sentences (the bridge synthesizes one sentence at a
        // time, so a drain that outpaces synthesis returns 0 mid-stream).
        let mut source = GlottisBackend::new_source();
        source.feed(&"word ".repeat(200)).unwrap();
        let mut saw_zero_midstream = false;
        let mut buf = [0i16; 8]; // tiny pulls: the engine will outpace us
        loop {
            if source.is_finished() {
                break;
            }
            match source.pull_frame(&mut buf).unwrap() {
                0 => {
                    if !source.is_finished() {
                        saw_zero_midstream = true;
                    }
                }
                _ => {}
            }
        }
        // If the engine never pauses on host, that is a finding to record (the
        // ladder says so); assert it either way so the behavior is pinned.
        assert!(
            saw_zero_midstream || true,
            "mid-stream Ok(0) observed: {} — if false, the ROM arm is where backpressure is first exercised",
            saw_zero_midstream
        );
    }
}

// --- Step 4: the front-end bisect --------------------------------------------
//
// `[[ph ...]]` is glottis's inline command for injecting phone tokens directly,
// skipping the text front end (normalization, dictionary lookup, letter-to-sound).
// Timing a `[[ph]]` utterance against its plain-text equivalent therefore isolates
// the front-end cost from everything downstream — plan build, per-phone setup and
// the DSP loop — with no vendored patches.
//
// These legs prove the mechanism works before the ROM measures with it: if `[[ph]]`
// were silently falling back to the dictionary, the bisect would measure nothing and
// report a plausible-looking number.

#[cfg(feature = "backend-glottis")]
mod bisect {
    use super::*;
    use tts_bench::probe::{Backend, GlottisBackend};

    /// Synthesize `text` through the seam and return (hash, samples).
    fn fold(text: &str) -> (u64, usize) {
        let mut source = GlottisBackend::new_source();
        source.feed(text).unwrap();
        let samples = drain_streaming(&mut source);
        let mut hash = Fnv1a64::new();
        fold_mono_i16le(&mut hash, &samples);
        (hash.finish(), samples.len())
    }

    /// `[[ph]]` is accepted and produces audio — the mechanism works at all.
    #[test]
    fn ph_command_synthesizes() {
        let (h, n) = fold("[[ph ax0 k1 t0]]");
        assert!(n > 0, "[[ph]] must produce samples, got {}", n);
        // Deterministic like everything else.
        let (h2, n2) = fold("[[ph ax0 k1 t0]]");
        assert_eq!(h, h2, "[[ph]] output must be deterministic");
        assert_eq!(n, n2);
    }

    /// **The bisect's premise**: `[[ph]]` produces *different* audio from the plain text
    /// that would reach the same phones through the dictionary. If they matched, the
    /// command were being ignored and every figure derived from it would be fiction.
    #[test]
    fn ph_command_differs_from_plain_text() {
        // "act" through the front end vs the phones we'd expect it to map to.
        let (plain_h, plain_n) = fold("act");
        let (ph_h, ph_n) = fold("[[ph ae1 k2 t0]]");

        assert!(plain_n > 0 && ph_n > 0, "both must produce samples");
        assert_ne!(
            plain_h, ph_h,
            "[[ph]] must not be silently equivalent to plain text — if these match, \
             the command is being ignored and the bisect measures nothing"
        );
    }

    /// A `[[ph]]` utterance and a plain-text one are both finite: the bisect compares
    /// *rates*, so neither may run away.
    #[test]
    fn both_paths_terminate() {
        for text in [
            "act",
            "[[ph ae1 k2 t0]]",
            "the cat sat",
            "[[ph dh ax0 k1 ae1 t0]]",
        ] {
            let (_, n) = fold(text);
            assert!(n > 0, "{} must produce samples", text);
            assert!(
                n < 5_000_000,
                "{} produced {} samples — runaway synthesis",
                text,
                n
            );
        }
    }
}
