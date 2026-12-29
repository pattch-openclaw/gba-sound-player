//! PR 1 Investigation: State divergence between render() and render_limited()
//! 
//! This test identifies exactly where and why the two synthesis paths diverge.
//! It's part of the resumable synthesis ladder (see TTS_PLAN.md).

use sam_lite;

/// Analyze the mismatch pattern for "Test" to understand the divergence mechanism
#[test]
fn investigate_test_mismatch_pattern() {
    let text = "Test";
    
    println!("\n=== Investigating 'Test' divergence ===\n");
    
    let full = sam_lite::speak(text, 100, 127, 127, 64).unwrap();
    let limited = sam_lite::speak_limited(text, 100, 127, 127, 64, full.len()).unwrap();
    
    println!("Full synthesis: {} samples", full.len());
    println!("Limited synthesis: {} samples\n", limited.len());
    
    // Find all mismatch regions
    let mut mismatch_regions: Vec<(usize, usize)> = Vec::new();
    let mut in_mismatch = false;
    let mut region_start = 0;
    
    for i in 0..full.len().min(limited.len()) {
        if full[i] != limited[i] {
            if !in_mismatch {
                region_start = i;
                in_mismatch = true;
            }
        } else {
            if in_mismatch {
                mismatch_regions.push((region_start, i - 1));
                in_mismatch = false;
            }
        }
    }
    if in_mismatch {
        mismatch_regions.push((region_start, full.len().min(limited.len()) - 1));
    }
    
    println!("Found {} mismatch regions:\n", mismatch_regions.len());
    
    for (idx, (start, end)) in mismatch_regions.iter().enumerate() {
        let count = end - start + 1;
        println!("Region {}: [{}..{}] ({} samples)", idx + 1, start, end, count);
        
        // Show first few mismatches in this region
        let show_end = (*end).min(start + 3);
        for i in *start..=show_end {
            println!("  [{}] full={:>6} limited={:>6}", i, full[i], limited[i]);
        }
        if show_end < *end {
            println!("  ... ({} more)", end - show_end);
        }
        println!();
    }
    
    // Analyze the pattern
    println!("=== Pattern Analysis ===\n");
    
    let first_mismatch = mismatch_regions.first().map(|(s, _)| *s).unwrap_or(0);
    let last_mismatch = mismatch_regions.last().map(|(_, e)| *e).unwrap_or(0);
    
    println!("First mismatch at sample: {}", first_mismatch);
    println!("Last mismatch at sample: {}", last_mismatch);
    println!("Total samples affected: {}", mismatch_regions.iter().map(|(s, e)| e - s + 1).sum::<usize>());
    
    // Check if mismatches are contiguous or scattered
    let mut gaps = Vec::new();
    for i in 1..mismatch_regions.len() {
        let gap = mismatch_regions[i].0 - mismatch_regions[i-1].1;
        if gap > 1 {
            gaps.push((mismatch_regions[i-1].1, mismatch_regions[i].0, gap));
        }
    }
    
    println!("\nGaps between mismatch regions: {}", gaps.len());
    for (end_prev, start_next, gap_size) in &gaps {
        println!("  Gap [{}..{}] ({} samples of matching audio)", 
                 end_prev + 1, start_next - 1, gap_size);
    }
    
    // Key insight: are the mismatches all zeros in limited?
    let mut all_zeros_in_limited = true;
    for i in 0..full.len().min(limited.len()) {
        if full[i] != limited[i] && limited[i] != 0 {
            all_zeros_in_limited = false;
            break;
        }
    }
    
    println!("\nAll mismatches have limited=0? {}", all_zeros_in_limited);
    
    if all_zeros_in_limited {
        println!("\n✓ This confirms: render_limited() is producing SILENCE where render() has audio.");
        println!("  This is consistent with a buffer sizing or position tracking issue,");
        println!("  not a fundamental algorithmic difference.");
    } else {
        println!("\n⚠ Some mismatches have non-zero values in limited.");
        println!("  This suggests the audio content itself differs, not just truncation.");
    }
}

/// Test with multiple texts to see if the pattern is universal or text-specific
#[test]
fn compare_divergence_across_texts() {
    let test_cases = vec!["Hi", "Hello", "World", "Test"];
    
    println!("\n=== Comparing divergence across different texts ===\n");
    
    for text in test_cases {
        let full = sam_lite::speak(text, 100, 127, 127, 64).unwrap();
        let limited = sam_lite::speak_limited(text, 100, 127, 127, 64, full.len()).unwrap();
        
        let mut mismatches = 0;
        let mut first_mismatch = None;
        
        for i in 0..full.len().min(limited.len()) {
            if full[i] != limited[i] {
                if first_mismatch.is_none() {
                    first_mismatch = Some(i);
                }
                mismatches += 1;
            }
        }
        
        println!("'{}':", text);
        println!("  Length: {} samples", full.len());
        println!("  Mismatches: {}", mismatches);
        
        if let Some(idx) = first_mismatch {
            println!("  First mismatch at: {} ({:.1}% through)", 
                     idx, (idx as f32 / full.len() as f32) * 100.0);
            
            // Check if it's just trailing truncation
            let is_trailing = mismatches == full.len() - idx;
            println!("  Is trailing truncation? {}", is_trailing);
        } else {
            println!("  ✓ Perfect match");
        }
        println!();
    }
    
    println!("=== Conclusion ===\n");
    println!("If 'Test' shows mid-stream mismatches while others show only trailing:");
    println!("  → The issue is text-specific, possibly related to phoneme patterns");
    println!("  → Need to investigate what's special about 'Test's phoneme sequence");
    println!();
    println!("If all texts show mid-stream mismatches:");
    println!("  → The issue is systemic in render_limited()");
    println!("  → State extraction (PR 2) is the right approach");
}
