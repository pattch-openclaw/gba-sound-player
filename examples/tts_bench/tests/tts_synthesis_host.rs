//! TTS synthesis verification — host-side tests for sam-lite correctness.
//!
//! These tests verify that sam-lite produces correct, deterministic audio **before**
//! building a ROM. They catch synthesis bugs, buffer overflow risks, and parameter
//! issues without needing mGBA or manual audio verification.
//!
//! Run with: `make tts-test-host` or
//!   cd /tmp && cargo test --manifest-path /home/pi/gba-sound-player/examples/tts_bench/Cargo.toml \
//!     --target x86_64-unknown-linux-gnu --features backend-sam --test tts_synthesis_host

// Standalone test: no dependency on tts_bench library (which has GBA-specific code)
use sam_lite;

/// Calculate RMS (root mean square) of a signal — measures average power.
fn calculate_rms(samples: &[i16]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum_sq: f64 = samples.iter().map(|&s| (s as f64) * (s as f64)).sum();
    (sum_sq / samples.len() as f64).sqrt() as f32
}

/// Count zero crossings — a rough measure of frequency content.
fn count_zero_crossings(samples: &[i16]) -> usize {
    let mut crossings = 0;
    for i in 1..samples.len() {
        if (samples[i - 1] < 0 && samples[i] >= 0) || (samples[i - 1] >= 0 && samples[i] < 0) {
            crossings += 1;
        }
    }
    crossings
}

// --- Chunk size vs ring buffer capacity --------------------------------------

#[test]
fn chunk_size_within_ring_capacity() {
    // Verify that synthesized chunks fit within ring buffer capacity with headroom
    // Each word/chunk must fit in the 16 KiB ring buffer (8192 i16 samples)
    // We use 50% headroom for streaming safety, so max chunk size = 4096 samples

    const RING_CAPACITY_SAMPLES: usize = 8192; // 16 KiB / 2 bytes per i16
    const MAX_CHUNK_SAMPLES: usize = RING_CAPACITY_SAMPLES / 2; // 50% headroom

    let test_texts = vec!["Hello", "world", "Ishmael", "precisely", "Call", "me"];

    for text in test_texts {
        let samples = sam_lite::speak(text, 100, 127, 127, 64).unwrap();
        let size_bytes = samples.len() * 2; // i16 = 2 bytes

        eprintln!(
            "Chunk size: '{}' → {} samples ({} bytes), limit={}",
            text,
            samples.len(),
            size_bytes,
            MAX_CHUNK_SAMPLES
        );

        assert!(
            samples.len() <= MAX_CHUNK_SAMPLES,
            "chunk too large: '{}' produces {} samples (max {})",
            text,
            samples.len(),
            MAX_CHUNK_SAMPLES
        );
    }
}

#[test]
fn corpus_chunks_fit_in_ring_buffer() {
    // Test that corpus text chunks fit within ring buffer capacity
    let text = "Call me Ishmael. Some years ago—never mind how long precisely";
    let chunks: Vec<&str> = text.split_whitespace().collect();

    const MAX_CHUNK_SAMPLES: usize = 4096; // 50% of ring capacity

    for (i, chunk) in chunks.iter().enumerate() {
        let samples = sam_lite::speak(chunk, 100, 127, 127, 64).unwrap();

        eprintln!(
            "Corpus chunk {}: '{}' → {} samples",
            i,
            chunk,
            samples.len()
        );

        assert!(
            samples.len() <= MAX_CHUNK_SAMPLES,
            "corpus chunk {} ('{}') too large: {} samples (max {})",
            i,
            chunk,
            samples.len(),
            MAX_CHUNK_SAMPLES
        );
    }
}

// --- Audio quality tests -----------------------------------------------------

#[test]
fn no_silent_chunks_in_normal_text() {
    // A chunk should never be all zeros (silence) unless it's a pause marker
    let text = "The quick brown fox jumps over the lazy dog";
    let chunks: Vec<&str> = text.split_whitespace().collect();

    for (i, chunk) in chunks.iter().enumerate() {
        let samples = sam_lite::speak(chunk, 100, 127, 127, 64).unwrap();
        let rms = calculate_rms(&samples);

        eprintln!(
            "Chunk {}: '{}' → {} samples, RMS={:.1}",
            i,
            chunk,
            samples.len(),
            rms
        );

        assert!(
            rms > 50.0,
            "chunk {} ('{}') is too quiet (RMS={:.1})",
            i,
            chunk,
            rms
        );
    }
}

#[test]
fn audio_has_audible_content() {
    // Check that the output actually has dynamic range
    let samples = sam_lite::speak("Hello world", 100, 127, 127, 64).unwrap();

    let max_amp = samples.iter().map(|&s| s.abs()).max().unwrap_or(0);
    let rms = calculate_rms(&samples);

    eprintln!("Audio content: max amplitude={}, RMS={:.1}", max_amp, rms);

    assert!(
        max_amp > 1000,
        "audio has no dynamic range (max amplitude={})",
        max_amp
    );
    assert!(rms > 100.0, "audio is too quiet (RMS={:.1})", rms);
}

#[test]
fn phoneme_patterns_are_distinct() {
    // Different phonemes should produce different zero-crossing rates
    let hello = sam_lite::speak("Hello", 100, 127, 127, 64).unwrap();
    let world = sam_lite::speak("World", 100, 127, 127, 64).unwrap();

    let hello_zcr = count_zero_crossings(&hello);
    let world_zcr = count_zero_crossings(&world);

    eprintln!(
        "Zero crossings: Hello={}, World={} (difference={})",
        hello_zcr,
        world_zcr,
        (hello_zcr as i32 - world_zcr as i32).abs()
    );

    // Should be noticeably different (>10% difference)
    let diff = (hello_zcr as f32 - world_zcr as f32).abs();
    let avg = (hello_zcr + world_zcr) as f32 / 2.0;

    assert!(
        diff / avg > 0.1,
        "phoneme patterns too similar (ZCR difference: {:.1}%)",
        (diff / avg) * 100.0
    );
}

// --- Speed parameter tests ---------------------------------------------------

#[test]
fn speed_parameter_affects_duration() {
    // Speed=64 should produce more samples than speed=80 (slower = longer)
    let slow = sam_lite::speak("Test", 100, 127, 127, 64).unwrap().len();
    let fast = sam_lite::speak("Test", 100, 127, 127, 80).unwrap().len();

    eprintln!(
        "Speed test: speed=64 → {} samples, speed=80 → {} samples",
        slow, fast
    );

    assert!(
        slow > fast,
        "slower speed (64) must produce more samples than faster speed (80)"
    );

    // The effect should be noticeable (>15% difference)
    let ratio = slow as f32 / fast as f32;
    assert!(
        ratio > 1.15,
        "speed effect too weak: {:.2}× (expected >1.15×)",
        ratio
    );
}

// --- Edge cases --------------------------------------------------------------

#[test]
fn empty_text_produces_empty_output() {
    let samples = sam_lite::speak("", 100, 127, 127, 64).unwrap();
    assert_eq!(samples.len(), 0, "empty text should produce no samples");
}

#[test]
fn whitespace_only_produces_empty_output() {
    let samples = sam_lite::speak("   \n\t  ", 100, 127, 127, 64).unwrap();
    assert_eq!(
        samples.len(),
        0,
        "whitespace-only text should produce no samples"
    );
}

#[test]
fn single_character_produces_audio() {
    let samples = sam_lite::speak("A", 100, 127, 127, 64).unwrap();
    assert!(!samples.is_empty(), "single character should produce audio");

    let rms = calculate_rms(&samples);
    assert!(
        rms > 50.0,
        "single character should be audible (RMS={:.1})",
        rms
    );
}

#[test]
fn very_long_text_does_not_overflow() {
    // Test with a long text to ensure no buffer overflows
    let long_text = "word ".repeat(100);
    let samples = sam_lite::speak(&long_text, 100, 127, 127, 64).unwrap();

    assert!(!samples.is_empty());

    // Should not crash or produce garbage
    let rms = calculate_rms(&samples);
    assert!(rms > 50.0, "long text should still be audible");
}
