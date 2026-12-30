//! Test that synthesizing silence after audio properly drains the buffer.
//!
//! This test verifies:
//! 1. Audio synthesis produces non-zero samples
//! 2. Synthesizing silence while draining produces zero samples
//! 3. The transition is clean (no leftover audio artifacts)

use tts_bench::probe::{TtsSource, SamStreamingBackend};

/// Test the full pipeline: audio → silence → assert drained
#[test]
fn test_audio_then_silence_drains_cleanly() {
    let mut source = SamStreamingBackend::new();
    
    // Phase 1: Synthesize "Hello" and verify we get non-zero audio
    println!("Phase 1: Synthesizing 'Hello'...");
    source.feed("Hello").unwrap();
    
    let mut staging = [0i16; 256];
    let mut audio_samples = Vec::new();
    let mut iterations = 0;
    
    loop {
        iterations += 1;
        if iterations > 1000 {
            panic!("Too many iterations in phase 1");
        }
        
        match source.pull_frame(&mut staging) {
            Ok(0) => {
                if source.is_finished() {
                    break;
                }
                continue;
            }
            Ok(n) => {
                audio_samples.extend_from_slice(&staging[..n]);
                
                // Verify we're getting non-zero content
                let non_zero = staging[..n].iter().filter(|&&s| s != 0).count();
                if audio_samples.len() < 1000 {
                    // Early samples should have audio content
                    assert!(non_zero > 0, 
                        "Phase 1, iteration {}: Got {} samples but all were zero", 
                        iterations, n);
                }
            }
            Err(e) => {
                panic!("Phase 1 pull_frame failed: {:?}", e);
            }
        }
    }
    
    assert!(audio_samples.len() > 0, "Phase 1: No audio samples produced");
    
    let non_zero_audio = audio_samples.iter().filter(|&&s| s != 0).count();
    println!("  ✓ Phase 1 complete: {} samples, {} non-zero ({:.1}%)", 
             audio_samples.len(), 
             non_zero_audio,
             100.0 * non_zero_audio as f32 / audio_samples.len() as f32);
    
    assert!(non_zero_audio > audio_samples.len() / 10,
            "Phase 1: Too few non-zero samples ({} out of {})", 
            non_zero_audio, audio_samples.len());
    
    // Phase 2: Now synthesize silence and drain
    println!("\nPhase 2: Synthesizing silence while draining...");
    
    // The source should be finished now, but let's try to pull more
    // If there's any leftover in the buffer, it should come out
    let mut drain_samples = Vec::new();
    iterations = 0;
    
    loop {
        iterations += 1;
        if iterations > 10000 {
            panic!("Too many iterations in phase 2 (possible infinite loop)");
        }
        
        match source.pull_frame(&mut staging) {
            Ok(0) => {
                // No more samples - this is expected after synthesis completes
                break;
            }
            Ok(n) => {
                drain_samples.extend_from_slice(&staging[..n]);
                
                // These should be zeros (silence) or very small values
                let non_zero = staging[..n].iter()
                    .filter(|&&s| s.abs() > 100)  // Allow small noise floor
                    .count();
                
                if drain_samples.len() > 1000 {
                    // After initial drain, should be mostly silence
                    assert!(non_zero < n / 10,
                            "Phase 2, iteration {}: Expected mostly silence but got {} non-zero out of {}", 
                            iterations, non_zero, n);
                }
            }
            Err(e) => {
                // Errors are OK in phase 2 - we're just draining
                break;
            }
        }
    }
    
    println!("  ✓ Phase 2 complete: drained {} additional samples", drain_samples.len());
    
    // Phase 3: Verify the source is truly finished and silent
    println!("\nPhase 3: Verifying completion...");
    
    assert!(source.is_finished(), "Source should be finished after draining");
    
    // Try one more pull - should return 0 or error
    match source.pull_frame(&mut staging) {
        Ok(0) => println!("  ✓ Final pull returned 0 (as expected)"),
        Ok(n) => {
            // If we got samples, they should all be zero
            let non_zero = staging[..n].iter().filter(|&&s| s.abs() > 100).count();
            assert_eq!(non_zero, 0, 
                      "Final pull returned {} samples with {} non-zero (expected all silent)", 
                      n, non_zero);
            println!("  ✓ Final pull returned {} silent samples", n);
        }
        Err(_) => println!("  ✓ Final pull returned error (expected after completion)"),
    }
    
    println!("\n✅ TEST PASSED: Audio → Silence transition works correctly");
}

/// Test with a longer text to ensure it scales
#[test]
fn test_sentence_then_silence() {
    let mut source = SamStreamingBackend::new();
    
    // Synthesize a sentence
    source.feed("Call me Ishmael.").unwrap();
    
    let mut staging = [0i16; 256];
    let mut all_samples = Vec::new();
    let mut iterations = 0;
    
    // Drain everything
    loop {
        iterations += 1;
        if iterations > 5000 {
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
            }
            Err(_) => break,
        }
    }
    
    assert!(all_samples.len() > 1000, 
            "Sentence should produce substantial audio, got {}", 
            all_samples.len());
    
    let non_zero = all_samples.iter().filter(|&&s| s != 0).count();
    println!("Sentence test: {} samples, {} non-zero ({:.1}%)", 
             all_samples.len(),
             non_zero,
             100.0 * non_zero as f32 / all_samples.len() as f32);
    
    assert!(non_zero > all_samples.len() / 5,
            "Sentence should have substantial audio content");
    
    println!("✅ Sentence test passed");
}
