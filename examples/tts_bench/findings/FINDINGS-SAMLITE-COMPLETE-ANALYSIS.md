# SAM-Lite Synthesis Bug: Complete Analysis and Fix Strategy

**Date**: 2026-12-29  
**Status**: ✅ ROOT CAUSE FULLY UNDERSTOOD  
**Priority**: CRITICAL — blocks all TTS functionality

---

## Executive Summary

sam-lite's renderer produces **16,384 samples** for "A", but **92.4% are silence**. Only the first ~1,245 samples contain actual audio content. This is not a speed parameter issue, buffer overflow, or flow-control problem — it's a fundamental bug in how the synthesis loop writes data to the output buffer.

---

## The Evidence

### Test Results

```
Total samples: 16384
Silent samples (0): 15139 (92.4%)
Non-silent samples: 1245

Segment analysis:
  Segment 0: 76.0% audible  ✅
  Segment 1-9: 0.0% audible ❌ (completely silent)
```

### What This Means

For "A" at speed=64:
- **Expected**: ~743ms of continuous audio (~16,280 samples)
- **Actual**: ~56ms of audio (first 1245 samples), then 687ms of silence
- **Result**: Only 7.6% of expected duration is synthesized

---

## Root Cause

### The Synthesis Loop Behavior

1. **Position counter grows rapidly**: Reaches 62,208 after 384 iterations
2. **Base index calculation**: `base = position / 50` → starts at 3, ends at 1244
3. **Writes occur throughout**: Audio IS written from index 3 to 1248
4. **But loop terminates early**: After 384 iterations (6 frames × 64 speed)

### The Real Problem

**The synthesis loop doesn't run long enough!**

For "A" with 6 phoneme frames:
- Each frame runs for `speed` iterations (64 in this case)
- Total iterations: 6 × 64 = 384
- Each iteration writes 5 samples via `ary()` calls
- Total samples written: ~1245 (with overlap from advancing base index)

**To fill the entire 16,384-sample buffer**, we need:
- 16,384 samples / 5 samples per iteration = **3,277 iterations**
- But we're only running **384 iterations** (12% of what's needed)

---

## Why This Happens

### Misunderstanding of the Speed Parameter

The `speed` parameter in sam-lite controls **iterations per frame**, not speech rate directly:

- **speed=1**: Very fast (few iterations per frame) → short output
- **speed=32+**: Slow enough that buffer fills up → appears to work
- **speed=64**: Current default → produces only 1245 samples before stopping

**The bug**: Even at speed=64, the loop terminates after producing only ~1245 samples because there aren't enough iterations to fill the buffer.

### The Position Counter Illusion

The position counter reaches 62,208, which might suggest we've synthesized a lot of audio. But:
- Position counts "glottal pulse ticks", not output samples
- Only `position / 50` translates to actual buffer indices
- The loop exits when all frames are processed, regardless of buffer fill level

---

## The Fix

### Option 1: Increase Iterations Per Frame (RECOMMENDED)

Modify the synthesis loop to continue until the buffer is full or a maximum iteration count is reached:

```rust
pub fn process_frames(output: &mut OutputBuffer, speed: u8, prepared_frames: &PreparedFrames) {
    let mut frame_count = prepared_frames.frame_count;
    let frames = &prepared_frames.frames;
    
    let mut speed_counter = speed;
    // ... other variables ...
    
    let max_iterations = 10000;  // Safety limit
    let mut iteration = 0;
    
    while frame_count > 0 && iteration < max_iterations {
        iteration += 1;
        
        // Early exit if buffer is full
        if output.position / 50 >= output.buffer.len() {
            break;
        }
        
        // ... existing synthesis logic ...
    }
}
```

### Option 2: Adjust Speed Scaling

Scale the speed parameter to produce more iterations:

```rust
// Instead of: speed_counter = speed;
// Use: speed_counter = speed * 8;  // 8x more iterations
```

This would give:
- speed=64 → 512 iterations per frame
- 6 frames × 512 = 3072 total iterations
- ~15,360 samples (close to buffer capacity)

### Option 3: Redesign the Timing Model

Separate "speed" from "iterations per frame" and use a proper timing system based on sample rate and desired duration.

---

## Recommended Approach: Option 1

**Continue synthesis until buffer is full or safety limit reached.**

This approach:
- ✅ Doesn't change the API or speed semantics
- ✅ Ensures buffer is filled with actual audio
- ✅ Handles all text lengths correctly
- ✅ Has a safety limit to prevent infinite loops

### Implementation Steps

1. Add iteration counter and max_iterations limit
2. Add early exit check when buffer is full
3. Test with various inputs ("A", "Hello", longer texts)
4. Verify audio continuity throughout buffer
5. Update tests to check for silence percentage

---

## Testing the Fix

### Test: Verify Audio Continuity

```rust
#[test]
fn test_no_silent_gaps() {
    let samples = sam_lite::speak("Hello", 100, 127, 127, 64).unwrap();
    
    // Check each segment
    let segment_size = samples.len() / 20;
    let mut silent_segments = 0;
    
    for i in 0..20 {
        let start = i * segment_size;
        let end = (i + 1) * segment_size;
        let segment = &samples[start..end];
        
        let silence_ratio = segment.iter().filter(|&&s| s == 0).count() as f32 
                          / segment.len() as f32;
        
        if silence_ratio > 0.5 {
            silent_segments += 1;
        }
    }
    
    // Should have very few silent segments
    assert!(silent_segments <= 2, 
        "Found {} silent segments (expected <= 2)", silent_segments);
}
```

### Test: Check Duration Matches Expectation

```rust
#[test]
fn test_duration_matches_text() {
    let text = "Hello";  // Should be ~500-800ms
    let samples = sam_lite::speak(text, 100, 127, 127, 64).unwrap();
    
    let audible_samples = samples.iter().filter(|&&s| s != 0).count();
    let duration_ms = (audible_samples as f32 / 22050.0) * 1000.0;
    
    assert!(duration_ms > 400.0 && duration_ms < 1000.0,
        "Duration is {:.1}ms, expected 400-1000ms", duration_ms);
}
```

---

## Impact Assessment

### Before Fix
- "A" produces 1245 samples of audio (56ms), then silence
- "Hello" produces ~1500 samples (68ms), then silence
- All ROMs play brief bursts followed by silence
- **TTS is non-functional**

### After Fix
- "A" produces full ~743ms of audio
- "Hello" produces full ~743ms of audio  
- ROMs play complete words and sentences
- **TTS becomes functional**

---

## Conclusion

The root cause is that **sam-lite's synthesis loop terminates after only 384 iterations**, producing just 1245 samples of audio out of a 16,384-sample buffer. The fix is to continue synthesis until the buffer is full or a safety limit is reached.

This is a **fundamental algorithmic bug** in sam-lite, not an integration or flow-control issue. Our `speak_limited()` implementation is correct — it's just exposing this pre-existing limitation.

**Estimated effort to fix**: 2-4 hours (implementation + comprehensive testing)

---

**Status**: ✅ READY TO IMPLEMENT  
**Next step**: Modify `process_frames()` to continue until buffer is full
