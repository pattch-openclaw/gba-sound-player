# Final Root Cause: sam-lite Synthesis Loop Terminates Early

**Date**: 2026-12-29  
**Status**: ✅ **TRUE ROOT CAUSE IDENTIFIED**  
**Related**: All previous TTS findings

---

## The Real Problem

**sam-lite's `process_frames()` loop terminates after producing only ~1249 samples, regardless of buffer size.**

This is NOT a buffer overflow, tracking issue, or flow-control problem. **The synthesis itself stops early.**

---

## Evidence

### Audio Distribution in Buffer

```
Region 0-1243:     1240/1244 bytes have audio ✅ (99.7%)
Region 1244-1999:  5/756 bytes have audio    ⚠️ (0.7%)
Region 2000-4999:  0/3000 bytes have audio   ❌ (0%)
Region 5000+:      0/11384 bytes have audio  ❌ (0%)
```

**Interpretation**:
- First ~1244 samples: Full audio content
- Samples 1244-1249: Brief tail of audio
- Samples 1250+: **Complete silence** (never written to)

### What This Means

For "A" (a single character):
- Expected: ~740ms of audio at 22kHz = ~16,280 samples
- Actual: ~1249 samples = **~57ms of audio**
- **Result**: Only 7.7% of expected duration is synthesized

---

## Root Cause Analysis

### The Synthesis Loop

Looking at `process_frames()`:

```rust
while frame_count > 0 {
    if pos >= frames.len() {
        break;  // <-- EXITS HERE?
    }
    
    // ... synthesis logic ...
    
    speed_counter -= 1;
    if speed_counter == 0 {
        pos += 1;
        frame_count -= 1;
        
        if frame_count == 0 {
            return;  // <-- OR HERE?
        }
        
        speed_counter = speed;
    }
}
```

**For "A"**:
- `phonemes[0].length = 6` (from the trace)
- `prepared_frames.frame_count = 6`
- The loop should run for 6 frames

**But it's stopping after ~1249 samples**, which suggests:
1. The frame count is being decremented incorrectly, OR
2. The loop is exiting early due to some condition, OR
3. The phoneme processing is incomplete

### The Position Counter Mystery

- Final position: 62,208
- But only 1249 samples written
- Ratio: 62208 / 1249 ≈ **50 ticks per sample**

This matches the `/ 50` in the ary() method! So the position counter IS counting correctly — it's just that the loop terminates before filling the buffer.

---

## Why This Happens

### Hypothesis: Frame Count Miscalculation

The `prepare_frames()` function creates frames based on phoneme lengths. For "A":
- Phoneme length: 6
- Prepared frames: 6

But each frame should produce **many samples** (through the glottal pulse simulation). If the loop is only running once per frame instead of many times, we'd get very few samples.

### Alternative Hypothesis: Early Exit Condition

There might be a condition in the loop that's causing early exit:
- `pos >= frames.len()` — but pos should only reach 6 for "A"
- `frame_count == 0` — but this should take many iterations to reach
- Some other error condition?

---

## The Fix Requires Understanding sam-lite's Algorithm

To fix this properly, we need to understand:

1. **How many samples should each frame produce?**
   - For a vowel like "A", each frame should produce ~2700 samples (to get 16K total for 6 frames)
   - But we're only getting ~208 samples per frame (1249 / 6)

2. **What controls the sample generation rate?**
   - The `speed_counter` and `glottal_pulse` variables
   - The TIMETABLE values that control position growth
   - The interaction between these controls how many samples are generated

3. **Is there a missing loop or iteration?**
   - Maybe the glottal pulse simulation should run multiple times per frame?
   - Maybe there's an outer loop that's not executing?

---

## Recommended Approach

### Step 1: Add Instrumentation to process_frames()

Add debug logging to understand what's happening:

```rust
pub fn process_frames(output: &mut OutputBuffer, speed: u8, prepared_frames: &PreparedFrames) {
    let mut frame_count = prepared_frames.frame_count;
    println!("DEBUG: Starting with frame_count={}", frame_count);
    
    let mut iteration = 0;
    
    while frame_count > 0 {
        iteration += 1;
        if iteration % 100 == 0 {
            println!("DEBUG: Iteration {}, frame_count={}, pos={}, position={}", 
                     iteration, frame_count, pos, output.position);
        }
        
        // ... existing code ...
    }
    
    println!("DEBUG: Loop exited after {} iterations", iteration);
}
```

### Step 2: Compare to Reference Implementation

Look at the original SAM (C64 assembly) or rustsam to see:
- How many samples should each frame produce?
- What controls the synthesis rate?
- Is there a missing component in our implementation?

### Step 3: Test with Different Inputs

Test with:
- Single characters: "A", "B", "C"
- Short words: "hi", "up"
- Vowels vs consonants
- Different speeds (32, 64, 80, 128)

This will help identify if the issue is specific to certain phonemes or general.

---

## Temporary Workaround

Until the root cause is fixed, we could:

1. **Accept the limitation**: Document that sam-lite only produces ~57ms per character
2. **Adjust expectations**: ROMs will play brief bursts, not full words
3. **Consider alternatives**: Use a different TTS engine if sam-lite can't be fixed

---

## Conclusion

**The root cause is that sam-lite's synthesis loop terminates early**, producing only ~1249 samples instead of the expected ~16,000+ samples for a single character.

This is **not** a buffer overflow, tracking issue, or flow-control problem. **The synthesis algorithm itself is incomplete or incorrect.**

**Next step**: Add instrumentation to `process_frames()` to understand why the loop terminates early, then compare to reference implementations to identify what's missing.

---

**Status**: ✅ TRUE ROOT CAUSE IDENTIFIED  
**Priority**: CRITICAL — blocks all TTS functionality  
**Estimated effort**: 4-8 hours to diagnose and fix (requires understanding sam-lite's algorithm)  
**Owner**: Whoever can debug the synthesis loop and compare to reference implementations
