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

use tts_bench::checksum::{Fnv1a64, fnv1a64, fold_i16_slice};
use tts_bench::probe::{StubSource, TtsSource, synthesize_to_buffer};
use tts_bench::stats::{SynthCost, WORST_WRAPPED, cycles_between};

// --- Checksum tests ---------------------------------------------------------

#[test]
fn fnv1a64_empty_is_offset_basis() {
    assert_eq!(fnv1a64(&[]), tts_bench::checksum::FNV_OFFSET);
}

#[test]
fn fnv1a64_canonical_vectors() {
    // FNV-1a 64-bit test vectors from the reference implementation.
    assert_eq!(fnv1a64(b"a"), 0xaf63_dc4c_8601_ec8c);
    assert_eq!(fnv1a64(b"foobar"), 0x8594_4171_f739_67e8);
}

#[test]
fn fold_i16_slice_deterministic() {
    let samples = [1i16, -1, 0, i16::MAX, i16::MIN, 42, -100];
    let mut h1 = Fnv1a64::new();
    fold_i16_slice(&mut h1, &samples);

    let mut h2 = Fnv1a64::new();
    fold_i16_slice(&mut h2, &samples);

    assert_eq!(h1.finish(), h2.finish());
}

#[test]
fn fold_i16_slice_matches_manual_bytes() {
    let samples = [0x0102i16, -1i16, i16::MAX];
    let mut folded = Fnv1a64::new();
    fold_i16_slice(&mut folded, &samples);

    let mut manual = Fnv1a64::new();
    for &s in &samples {
        manual.write_bytes(&s.to_le_bytes());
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
    fold_i16_slice(&mut hash, &buffer[..n]);
    let h1 = hash.finish();

    // Run again: same input → same hash.
    let n2 = synthesize_to_buffer(&mut source, text, &mut buffer).unwrap();
    let mut hash2 = Fnv1a64::new();
    fold_i16_slice(&mut hash2, &buffer[..n2]);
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
    fold_i16_slice(&mut h1, &buf1[..n1]);

    let mut h2 = Fnv1a64::new();
    fold_i16_slice(&mut h2, &buf2[..n2]);

    assert_ne!(h1.finish(), h2.finish(), "different text → different hash");
}