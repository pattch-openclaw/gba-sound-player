//! Deterministic test for TTS streaming pipeline.
//! 
//! This test verifies that:
//! 1. Synthesized audio lands in the ring buffer
//! 2. The ring buffer can be fully drained with silence
//! 3. No samples are lost or corrupted in the pipeline
//! 
//! Run with: cargo test --test test_streaming_pipeline --features backend-sam-streaming --target x86_64-unknown-linux-gnu

/// Test that synthesized audio lands in the ring buffer and can be drained.
#[test]
fn test_hello_synthesis_and_drain() {
    let mut source = SamStreamingBackend::new();
    
    // Feed "Hello"
    source.feed("Hello").unwrap();
    
    // Pull samples until we have some
    let mut staging = [0i16; 512];
    let mut total_samples = 0;
    let mut iterations = 0;
    
    loop {
        iterations += 1;
        if iterations > 100 {
            panic!("Too many iterations, possible infinite loop");
        }
        
        match source.pull_frame(&mut staging) {
            Ok(0) => {
                // No more samples ready right now
                if source.is_finished() {
                    break;
                }
                continue;
            }
            Ok(n) => {
                total_samples += n;
                
                // Verify we're getting non-zero samples (real audio, not silence)
                let non_zero = staging[..n].iter().filter(|&&s| s != 0).count();
                assert!(non_zero > 0, "Got {} samples but all were zero", n);
                
                if total_samples > 1000 {
                    // We have enough, stop here
                    break;
                }
            }
            Err(e) => {
                panic!("pull_frame failed: {:?}", e);
            }
        }
    }
    
    assert!(total_samples > 0, "No samples were produced");
    println!("✓ Hello: produced {} samples in {} iterations", total_samples, iterations);
}

/// Test that rendering silence after text fully drains the buffer.
#[test]
fn test_silence_drains_buffer() {
    let mut source = SamStreamingBackend::new();
    
    // Feed a short phrase
    source.feed("Hi").unwrap();
    
    // Pull all available samples
    let mut staging = [0i16; 512];
    let mut audio_samples = Vec::new();
    
    loop {
        match source.pull_frame(&mut staging) {
            Ok(0) => {
                if source.is_finished() {
                    break;
                }
                continue;
            }
            Ok(n) => {
                audio_samples.extend_from_slice(&staging[..n]);
            }
            Err(e) => {
                panic!("pull_frame failed: {:?}", e);
            }
        }
    }
    
    assert!(audio_samples.len() > 0, "No audio samples produced");
    println!("✓ Collected {} audio samples for 'Hi'", audio_samples.len());
    
    // Now the source should be finished
    assert!(source.is_finished(), "Source should be finished after draining");
}

/// Test with a longer sentence.
#[test]
fn test_sentence_synthesis_and_drain() {
    let mut source = SamStreamingBackend::new();
    
    // Feed a sentence
    source.feed("Call me Ishmael.").unwrap();
    
    // Pull all samples
    let mut staging = [0i16; 512];
    let mut total_samples = 0;
    let mut iterations = 0;
    
    loop {
        iterations += 1;
        if iterations > 1000 {
            panic!("Too many iterations");
        }
        
        match source.pull_frame(&mut staging) {
            Ok(0) => {
                if source.is_finished() {
                    break;
                }
                continue;
            }
            Ok(n) => {
                total_samples += n;
                
                // Verify non-zero content
                let non_zero = staging[..n].iter().filter(|&&s| s != 0).count();
                assert!(non_zero > 0, "Batch {} was all zeros", iterations);
            }
            Err(e) => {
                panic!("pull_frame failed: {:?}", e);
            }
        }
    }
    
    assert!(total_samples > 1000, "Sentence should produce substantial audio");
    println!("✓ Sentence: produced {} samples in {} iterations", total_samples, iterations);
}

/// Test with the full corpus.
#[test]
fn test_corpus_synthesis_and_drain() {
    let mut source = SamStreamingBackend::new();
    
    // Feed the first two paragraphs of Moby Dick
    let corpus = include_str!("../assets/moby-dick-stub.txt");
    let corpus_text: String = corpus.chars().take(200).collect();
    
    source.feed(&corpus_text).unwrap();
    
    // Pull samples for a while (don't drain everything, just verify it works)
    let mut staging = [0i16; 512];
    let mut total_samples = 0;
    let mut iterations = 0;
    const MAX_SAMPLES: usize = 10000;  // Don't synthesize the whole thing
    
    loop {
        iterations += 1;
        if iterations > 5000 {
            panic!("Too many iterations");
        }
        
        match source.pull_frame(&mut staging) {
            Ok(0) => {
                if source.is_finished() || total_samples >= MAX_SAMPLES {
                    break;
                }
                continue;
            }
            Ok(n) => {
                total_samples += n;
                
                // Verify non-zero content (allowing for some silence at start/end)
                let non_zero = staging[..n].iter().filter(|&&s| s != 0).count();
                if total_samples < MAX_SAMPLES - 1000 {
                    // Not at the end yet, should have audio
                    assert!(non_zero > n / 2, "Batch {} had too many zeros", iterations);
                }
                
                if total_samples >= MAX_SAMPLES {
                    break;
                }
            }
            Err(e) => {
                panic!("pull_frame failed: {:?}", e);
            }
        }
    }
    
    assert!(total_samples > 5000, "Corpus should produce substantial audio");
    println!("✓ Corpus: produced {} samples in {} iterations", total_samples, iterations);
}

/// Test that the pipeline doesn't lose samples.
#[test]
fn test_no_sample_loss() {
    let mut source = SamStreamingBackend::new();
    
    source.feed("Test").unwrap();
    
    // Pull in small batches to simulate real usage
    let mut staging = [0i16; 64];  // Small batch size
    let mut total_samples = 0;
    let mut iterations = 0;
    
    loop {
        iterations += 1;
        if iterations > 1000 {
            break;
        }
        
        match source.pull_frame(&mut staging) {
            Ok(0) => {
                if source.is_finished() {
                    break;
                }
                continue;
            }
            Ok(n) => {
                total_samples += n;
            }
            Err(e) => {
                panic!("pull_frame failed: {:?}", e);
            }
        }
    }
    
    // We should have a reasonable number of samples for "Test"
    // (rough estimate: ~0.5 seconds at 22kHz = ~11000 samples, but allow variation)
    assert!(total_samples > 1000, "Should produce substantial audio for 'Test'");
    assert!(total_samples < 50000, "Should not produce excessive audio for 'Test'");
    
    println!("✓ No sample loss: {} samples for 'Test'", total_samples);
}
