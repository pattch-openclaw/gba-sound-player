//! tts_bench host witness suite — correctness-before-speed pins.
//!
//! This suite proves the scaffold's seam, checksum, and stats modules work
//! correctly on the **host** before any ROM measurement is trusted. It follows
//! the opus_spike / flac_spike pattern: no perf number is ever trusted from an
//! image whose decode is not proven on its own embedded bytes.
//!
//! **Scaffold status**: these tests exercise the stub source and the shared
//! modules. Once a real TTS engine is integrated, additional tests will pin
//! the engine's output against a host-side reference (the correctness-before-speed
//! rule).

use gba_playback::checksum::{Fnv1a64, fnv1a64};
use tts_bench::probe::{StubSource, TtsSource, synthesize_to_buffer};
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

// --- Probe seam tests -------------------------------------------------------

#[test]
fn stub_source_deterministic_output() {
    let mut source = StubSource::new();
    let text = "hello world";
    let mut buf1 = [0i16; 2000];
    let mut buf2 = [0i16; 2000];

    let n1 = synthesize_to_buffer(&mut source, text, &mut buf1).unwrap();
    let n2 = synthesize_to_buffer(&mut source, text, &mut buf2).unwrap();

    assert_eq!(n1, n2);
    assert_eq!(&buf1[..n1], &buf2[..n2]);
}

#[test]
fn stub_source_sample_count_matches_text_length() {
    let mut source = StubSource::new();
    let text = "abc"; // 3 chars → 300 samples (100 per char in stub)
    let mut buf = [0i16; 1000];

    let n = synthesize_to_buffer(&mut source, text, &mut buf).unwrap();
    assert_eq!(n, 300);
}

#[test]
fn stub_source_reset_clears_state() {
    let mut source = StubSource::new();
    let mut buf = [0i16; 1000];

    synthesize_to_buffer(&mut source, "test", &mut buf).unwrap();
    source.reset();

    // After reset, pull_frame should return 0 (eos).
    let n = source.pull_frame(&mut buf).unwrap();
    assert_eq!(n, 0);
}

#[test]
fn synthesize_to_buffer_respects_buffer_limit() {
    let mut source = StubSource::new();
    let text = "hello world"; // 11 chars → 1100 samples
    let mut buf = [0i16; 500]; // Only room for 500

    let n = synthesize_to_buffer(&mut source, text, &mut buf).unwrap();
    assert_eq!(n, 500); // Filled the buffer, didn't overflow
}

#[test]
fn stub_source_output_is_not_silent() {
    let mut source = StubSource::new();
    let text = "test";
    let mut buf = [0i16; 1000];

    let n = synthesize_to_buffer(&mut source, text, &mut buf).unwrap();
    assert!(n > 0);

    // The stub produces a triangle wave, so not all samples should be zero.
    let all_zero = buf[..n].iter().all(|&s| s == 0);
    assert!(!all_zero, "stub source should produce non-zero samples");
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

// --- Integration: seam + checksum + stats together --------------------------

#[test]
fn full_scaffold_walk_produces_deterministic_hash() {
    // This test exercises the full scaffold pipeline: synthesize → fold → hash.
    // Once a real engine is integrated, this becomes the correctness pin.
    let mut source = StubSource::new();
    let text = "The quick brown fox jumps over the lazy dog";
    let mut buffer = [0i16; 10_000];

    let n = synthesize_to_buffer(&mut source, text, &mut buffer).unwrap();
    assert!(n > 0);

    let mut hash = Fnv1a64::new();
    fold_mono_i16le(&mut hash, &buffer[..n]);
    let h1 = hash.finish();

    // Run again: same input → same hash.
    let n2 = synthesize_to_buffer(&mut source, text, &mut buffer).unwrap();
    let mut hash2 = Fnv1a64::new();
    fold_mono_i16le(&mut hash2, &buffer[..n2]);
    let h2 = hash2.finish();

    assert_eq!(h1, h2, "same input must produce same output hash");
}

#[test]
fn different_text_produces_different_hash() {
    let mut source = StubSource::new();
    let mut buf1 = [0i16; 1000];
    let mut buf2 = [0i16; 1000];

    let n1 = synthesize_to_buffer(&mut source, "hello", &mut buf1).unwrap();
    let n2 = synthesize_to_buffer(&mut source, "world", &mut buf2).unwrap();

    let mut h1 = Fnv1a64::new();
    fold_mono_i16le(&mut h1, &buf1[..n1]);

    let mut h2 = Fnv1a64::new();
    fold_mono_i16le(&mut h2, &buf2[..n2]);

    // Equal length on purpose: the stub's sample count is 100 per character, so
    // unequal-length inputs would differ by length alone and this would pass even
    // if the waveform ignored the text entirely — which is exactly the defect it
    // exists to catch.
    assert_eq!(n1, n2, "both texts must synthesize the same sample count");
    assert_ne!(h1.finish(), h2.finish(), "different text → different hash");
}
