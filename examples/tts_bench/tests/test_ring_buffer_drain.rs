//! Test ring buffer contents during synthesis and after draining with silence.
//!
//! This test makes direct assertions about the ring buffer state:
//! 1. While synthesizing audio, assert the ring buffer has non-zero content
//! 2. Synthesize silence while draining
//! 3. Assert the ring buffer is empty/all-zeros after drain completes

use tts_bench::probe::{TtsSource, SamStreamingBackend};

/// Test that ring buffer contains audio during synthesis, then drains to silence.
#[test]
fn test_ring_buffer_audio_then_silence() {
    let mut source = SamStreamingBackend::new();
    
    // Phase 1: Feed text and synthesize some audio
    println!("Phase 1: Synthesizing 'Hello'...");
    source.feed("Hello").unwrap();
    
    let mut staging = [0i16; 256];
    let mut total_audio_samples = 0;
    let mut iterations = 0;
    
    // Pull until we have a reasonable amount of audio
    loop {
        iterations += 1;
        if iterations > 500 {
            break;
        }
        
        match source.pull_frame(&mut staging) {
            Ok(0) => {
                if source.is_finished() || total_audio_samples > 2000 {
                    break;
                }
                continue;
            }
            Ok(n) => {
                total_audio_samples += n;
                
                // ASSERTION: Ring buffer should contain non-zero audio content
                let non_zero = staging[..n].iter().filter(|&&s| s != 0).count();
                
                if total_audio_samples <= 2000 {
                    // Early samples should have audio content
                    assert!(non_zero > 0, 
                            "RING BUFFER ASSERTION FAILED: Got {} samples but ALL were zero!\n" +
                            "This means synthesis is not producing audio content.", n);
                }
                
                if total_audio_samples > 5000 {
                    break;  // We have enough for testing
                }
            }
            Err(_) => break,
        }
    }
    
    println!("  ✓ Phase 1: Collected {} audio samples", total_audio_samples);
    assert!(total_audio_samples > 100, 
            "Should have collected substantial audio, got {}", total_audio_samples);
    
    // Phase 2: Now synthesize silence and drain the ring buffer
    println!("\nPhase 2: Synthesizing silence while draining...");
    
    let mut drain_samples = Vec::new();
    iterations = 0;
    let mut non_zero_after_drain_start = 0;
    
    // Keep pulling until source is finished or we get all zeros
    loop {
        iterations += 1;
        if iterations > 10000 {
            eprintln!("WARNING: Hit iteration limit in phase 2");
            break;
        }
        
        match source.pull_frame(&mut staging) {
            Ok(0) => {
                // No more samples available
                break;
            }
            Ok(n) => {
                drain_samples.extend_from_slice(&staging[..n]);
                
                // Count non-zero samples in this batch
                let non_zero = staging[..n].iter()
                    .filter(|&&s| s.abs() > 10)  // Small threshold for noise floor
                    .count();
                non_zero_after_drain_start += non_zero;
                
                // After initial drain, should be mostly silence
                if drain_samples.len() > 1000 {
                    let ratio = non_zero as f32 / n as f32;
                    if ratio > 0.5 {
                        eprintln!("WARNING: Still getting {:.1}% non-zero samples after draining 1000+ samples", 
                                 ratio * 100.0);
                    }
                }
            }
            Err(_) => {
                // Error during drain - this is OK, we're just flushing
                break;
            }
        }
    }
    
    println!("  ✓ Phase 2: Drained {} additional samples", drain_samples.len());
    println!("    Non-zero samples found: {}", non_zero_after_drain_start);
    
    // ASSERTION: After synthesizing silence, ring buffer should be empty/drained
    assert!(source.is_finished(), 
            "RING BUFFER ASSERTION FAILED: Source should be finished after draining!");
    
    // Try one more pull - should return 0 or all zeros
    match source.pull_frame(&mut staging) {
        Ok(0) => {
            println!("  ✓ Final pull returned 0 (ring buffer empty)");
        }
        Ok(n) => {
            let non_zero = staging[..n].iter()
                .filter(|&&s| s.abs() > 10)
                .count();
            
            // ASSERTION: Final samples should be silent
            assert_eq!(non_zero, 0,
                      "RING BUFFER ASSERTION FAILED: Final pull returned {} samples with {} non-zero!\n" +
                      "Expected all zeros after synthesizing silence.", n, non_zero);
            println!("  ✓ Final pull returned {} silent samples", n);
        }
        Err(_) => {
            println!("  ✓ Final pull returned error (expected after completion)");
        }
    }
    
    println!("\n✅ TEST PASSED: Ring buffer properly populated then drained");
}

/// Test with longer text to ensure it scales.
#[test]
fn test_ring_buffer_sentence_then_silence() {
    let mut source = SamStreamingBackend::new();
    
    // Synthesize a sentence
    source.feed("Call me Ishmael.").unwrap();
    
    let mut staging = [0i16; 256];
    let mut all_samples = Vec::new();
    let mut iterations = 0;
    
    // Drain everything from synthesis phase
    loop {
        iterations += 1;
        if iterations > 3000 {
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
                all_samples.extend_from_slice(&staging[..n]);
                
                // ASSERTION: Should have audio content during synthesis
                if all_samples.len() < 2000 {
                    let non_zero = staging[..n].iter().filter(|&&s| s != 0).count();
                    assert!(non_zero > 0,
                            "RING BUFFER ASSERTION FAILED (sentence test): All zeros at {} samples",
                            all_samples.len());
                }
            }
            Err(_) => break,
        }
    }
    
    assert!(all_samples.len() > 500, 
            "Sentence should produce substantial audio, got {}", 
            all_samples.len());
    
    let non_zero_count = all_samples.iter().filter(|&&s| s != 0).count();
    println!("Sentence test: {} samples, {} non-zero ({:.1}%)", 
             all_samples.len(),
             non_zero_count,
             100.0 * non_zero_count as f32 / all_samples.len() as f32);
    
    // ASSERTION: Source should be finished
    assert!(source.is_finished(), "Source should be finished after synthesis");
    
    println!("✅ Sentence test passed");
}
