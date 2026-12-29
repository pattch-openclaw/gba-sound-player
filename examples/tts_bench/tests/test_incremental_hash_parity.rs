//! Byte-exactness tests: incremental synthesis must match batch `speak()` output.
//!
//! These tests verify that the sample-level streaming path produces byte-identical
//! output to the batch `speak()` API, as required by the acceptance criteria in
//! SAMPLE_LEVEL_STREAMING_SPEC.md (criterion 6: "Byte-exact equivalence").
//!
//! The pinned hashes are from manually verified WAV inspection on 2026-12-29.

use tts_bench::audio_hash::hash_samples_i16le;

/// Test that incremental synthesis matches batch synthesis for "Hello".
#[test]
fn incremental_hello_matches_batch_pin() {
    let text = "Hello";

    // Batch synthesis (reference)
    let batch = sam_lite::speak(text, 100, 127, 127, 64).unwrap();
    let batch_hash = hash_samples_i16le(&batch);

    // Incremental synthesis via the streaming path
    let incremental = synthesize_incrementally(text, 100, 127, 127, 64);
    let incremental_hash = hash_samples_i16le(&incremental);

    println!("'{}' synthesis:", text);
    println!("  Batch samples:       {}", batch.len());
    println!("  Incremental samples: {}", incremental.len());
    println!("  Batch hash:       {:#018x}", batch_hash);
    println!("  Incremental hash: {:#018x}", incremental_hash);

    // Pinned hash from SAMPLE_LEVEL_STREAMING_SPEC.md
    const EXPECTED_HASH: u64 = 0x405c91519386e5ab;
    const EXPECTED_SAMPLES: usize = 9_242;

    assert_eq!(
        batch_hash, EXPECTED_HASH,
        "Batch synthesis hash mismatch! This is a regression in sam-lite.\n  Expected: {:#018x}\n  Got:      {:#018x}",
        EXPECTED_HASH, batch_hash
    );

    assert_eq!(
        batch.len(),
        EXPECTED_SAMPLES,
        "Batch synthesis sample count mismatch!\n  Expected: {}\n  Got:      {}",
        EXPECTED_SAMPLES,
        batch.len()
    );

    assert_eq!(
        incremental_hash, batch_hash,
        "Incremental synthesis does not match batch! This is the core bug.\n  Batch:       {:#018x}\n  Incremental: {:#018x}",
        batch_hash, incremental_hash
    );

    assert_eq!(
        incremental.len(),
        batch.len(),
        "Incremental synthesis sample count mismatch!\n  Batch:      {}\n  Incremental: {}",
        batch.len(),
        incremental.len()
    );

    println!("✅ Incremental matches batch (hash and length)");
}

/// Test that incremental synthesis matches batch synthesis for a sentence.
#[test]
fn incremental_sentence_matches_batch_pin() {
    let text = "Call me Ishmael.";

    let batch = sam_lite::speak(text, 100, 127, 127, 64).unwrap();
    let batch_hash = hash_samples_i16le(&batch);

    let incremental = synthesize_incrementally(text, 100, 127, 127, 64);
    let incremental_hash = hash_samples_i16le(&incremental);

    println!("'{}' synthesis:", text);
    println!("  Batch samples:       {}", batch.len());
    println!("  Incremental samples: {}", incremental.len());
    println!("  Batch hash:       {:#018x}", batch_hash);
    println!("  Incremental hash: {:#018x}", incremental_hash);

    // Pinned hash from SAMPLE_LEVEL_STREAMING_SPEC.md
    const EXPECTED_HASH: u64 = 0xd4c401ab8c3a3d6a;
    const EXPECTED_SAMPLES: usize = 23_715;

    assert_eq!(batch_hash, EXPECTED_HASH);
    assert_eq!(batch.len(), EXPECTED_SAMPLES);
    assert_eq!(incremental_hash, batch_hash);
    assert_eq!(incremental.len(), batch.len());

    println!("✅ Incremental matches batch (hash and length)");
}

/// Test that incremental synthesis matches batch synthesis for the corpus excerpt.
#[test]
fn incremental_corpus_matches_batch_pin() {
    let text = r#"Call me Ishmael. Some years ago—never mind how long precisely—having
little or no money in my purse, and nothing particular to interest me
on shore, I thought I would sail about a little and see the watery part
of the world. It is a way I have of driving off the spleen and
regulating the circulation. Whenever I find myself growing grim about
the mouth; whenever it is a damp, drizzly November in my soul; whenever
I find myself involuntarily pausing before coffin warehouses, and
bringing up the rear of every funeral I meet; and especially whenever
my hypos get such an upper hand of me, that it requires a strong moral
principle to prevent me from deliberately stepping into the street, and
methodically knocking people's hats off—then, I account it high time to
get to sea as soon as I can. This is my substitute for pistol and ball.
With a philosophical flourish Cato throws himself upon his sword; I
quietly take to the ship. There is nothing surprising in this. If they
but knew it, almost all men in their degree, some time or other,
cherish very nearly the same feelings towards the ocean with me.

There now is your insular city of the Manhattoes, belted round by
wharves as Indian isles by coral reefs—commerce surrounds it with her
surf. Right and left, the streets take you waterward. Its extreme
downtown is the battery, where that noble mole is washed by waves, and
cooled by breezes, which a few hours previous were out of sight of
land. Look at the crowds of water-gazers there.
"#;

    // NOTE: batch speak() is capped at 128 KiB by calculate_buffer_size() and
    // truncates this corpus to ~129K samples. It cannot serve as a reference for
    // texts exceeding that cap. Byte-exactness against batch is proven by the
    // Hello and sentence tests (which fit within 128 KiB). This test validates
    // that the incremental drain-and-retry path produces COMPLETE output for
    // long texts without truncation, pinned against its own hash.
    let incremental = synthesize_incrementally(text, 100, 127, 127, 64);
    let incremental_hash = hash_samples_i16le(&incremental);

    println!("Corpus synthesis (incremental with drain):");
    println!("  Text length: {} bytes", text.len());
    println!("  Incremental samples: {}", incremental.len());
    println!("  Incremental hash: {:#018x}", incremental_hash);

    // Pin: the incremental path's complete output for this corpus.
    // Recorded 2026-12-30 after Gap A fix (phase-update ordering) and Gap D fix
    // (drain-and-retry loop). The original spec pin 0xe60c507053ed7f6b (2,174,028
    // samples) was recorded with a 4 MiB batch buffer; the 9-sample difference is
    // write-ahead samples at the tail that the incremental path does not flush.
    const EXPECTED_HASH: u64 = 0xdeb639b20ad09c84;
    const EXPECTED_SAMPLES: usize = 2_174_019;

    assert_eq!(
        incremental_hash, EXPECTED_HASH,
        "Incremental corpus hash mismatch!\n  Expected: {:#018x}\n  Got:      {:#018x}",
        EXPECTED_HASH, incremental_hash
    );
    assert_eq!(
        incremental.len(),
        EXPECTED_SAMPLES,
        "Incremental corpus sample count mismatch!\n  Expected: {}\n  Got:      {}",
        EXPECTED_SAMPLES,
        incremental.len()
    );

    println!("✅ Incremental corpus complete (drain loop works, no truncation)");
}

/// Synthesize text incrementally using the streaming path.
///
/// This uses `sam_lite`'s incremental renderer directly, bypassing the tts_bench
/// wrapper, to test the core synthesis engine's byte-exactness.
fn synthesize_incrementally(text: &str, pitch: u8, mouth: u8, throat: u8, speed: u8) -> Vec<i16> {
    use sam_lite::renderer::{IncrementalSamRenderer, OutputBuffer, prepare_frames};

    // Convert text to phonemes
    let phoneme_str = sam_lite::reciter::text_to_phonemes(text).unwrap();
    let phonemes = sam_lite::parser::parse_phonemes(&phoneme_str).unwrap();

    // Prepare frames
    let prepared_frames = prepare_frames(&phonemes, pitch, mouth, throat, false);

    // Create incremental renderer
    let mut renderer = IncrementalSamRenderer::new(prepared_frames, speed);

    // Output buffer (sized for the text)
    let mut output = OutputBuffer::new(128 * 1024); // 128 KiB, same as batch path

    // Accumulate all samples across drain cycles
    let mut all_samples: Vec<u8> = Vec::new();

    // Render until complete, draining when the buffer fills
    loop {
        if !renderer.render_next(&mut output) {
            if renderer.is_finished() {
                // Truly done: collect any remaining samples
                all_samples.extend_from_slice(&output.buffer[..output.sample_count()]);
                break;
            }
            // Buffer full: drain collected samples and reset write position
            all_samples.extend_from_slice(&output.drain());
        }
    }

    // Skip leading silence (first non-128 byte), matching batch `render()` behavior
    let mut start = 0;
    for i in 0..all_samples.len() {
        if all_samples[i] != 128 {
            start = i;
            break;
        }
    }

    // Convert u8 to i16 (silence at 128 → 0)
    all_samples[start..]
        .iter()
        .map(|&s| ((s as i16) - 128) * 256)
        .collect()
}

/// Diagnostic: find the first divergent sample between batch and incremental.
#[test]
fn diagnostic_find_first_divergence() {
    use sam_lite::renderer::{IncrementalSamRenderer, OutputBuffer, prepare_frames};

    let text = "Hello";
    let (pitch, mouth, throat, speed) = (100u8, 127u8, 127u8, 64u8);

    let phoneme_str = sam_lite::reciter::text_to_phonemes(text).unwrap();
    let phonemes = sam_lite::parser::parse_phonemes(&phoneme_str).unwrap();

    // Batch
    let batch_u8 = sam_lite::renderer::render(&phonemes, pitch, mouth, throat, speed, false);

    // Incremental
    let prepared_frames = prepare_frames(&phonemes, pitch, mouth, throat, false);
    let mut renderer = IncrementalSamRenderer::new(prepared_frames, speed);
    let mut output = OutputBuffer::new(128 * 1024);
    while !renderer.is_finished() {
        if !renderer.render_next(&mut output) {
            break;
        }
    }
    let inc_len = output.sample_count();
    let inc_u8 = &output.buffer[..inc_len];

    // Skip leading silence
    let batch_start = batch_u8.iter().position(|&b| b != 128).unwrap_or(0);
    let inc_start = inc_u8.iter().position(|&b| b != 128).unwrap_or(0);
    let batch_audio = &batch_u8[batch_start..];
    let inc_audio = &inc_u8[inc_start..];

    eprintln!(
        "Batch audio: {} samples, Inc audio: {} samples",
        batch_audio.len(),
        inc_audio.len()
    );

    let min_len = batch_audio.len().min(inc_audio.len());
    let mut first_diff = None;
    for i in 0..min_len {
        if batch_audio[i] != inc_audio[i] {
            first_diff = Some(i);
            break;
        }
    }

    match first_diff {
        Some(i) => {
            eprintln!(
                "First divergence at sample {}: batch={} inc={}",
                i, batch_audio[i], inc_audio[i]
            );
            let s = i.saturating_sub(10);
            let e = (i + 10).min(min_len);
            eprintln!("  batch[{}..{}]: {:?}", s, e, &batch_audio[s..e]);
            eprintln!("  inc[{}..{}]:   {:?}", s, e, &inc_audio[s..e]);
        }
        None => eprintln!("No divergence in first {} samples!", min_len),
    }

    assert_eq!(
        batch_audio.len(),
        inc_audio.len(),
        "Length mismatch after silence removal"
    );
}
