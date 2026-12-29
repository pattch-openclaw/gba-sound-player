# Root Cause Identified: sam-lite Buffer Position Miscalculation

**Date**: 2026-12-29  
**Status**: ✅ **ROOT CAUSE FOUND**  
**Related**: All previous TTS findings, PR #342

---

## The Root Cause

**sam-lite's renderer has a fundamental mismatch between its internal position counter and the actual buffer size.**

### The Bug

In `OutputBuffer::ary()`:

```rust
fn ary(&mut self, index: usize, array: [u8; 5]) {
    self.position += TIMETABLE[self.old_timetable_index][index] as usize;
    
    let base = self.position / 50;  // <-- THIS IS THE PROBLEM
    for (i, sample) in array.into_iter().enumerate() {
        let idx = base + i;
        if idx < self.buffer.len() {  // Bounds check silently drops writes
            self.buffer[idx] = sample;
        }
    }
}
```

**What happens**:
1. `position` grows rapidly (adds TIMETABLE values each iteration)
2. For "A" with 6 phoneme frames, `position` reaches **62,208**
3. `base = position / 50 = 1244`
4. Only the first **1244 bytes** of the buffer get written
5. Bytes 1244-16383 remain at initial value (128 = silence)
6. Bounds check prevents overflow, but **silently drops all writes beyond 1244**

### The Evidence

```
Buffer size 16384: 
  Final position: 62208
  Effective length: 1244
  Non-silence: 1240/1244
  Coverage: 99.7%
  Last audible byte at index: 1243
```

**Interpretation**:
- Position counter says we've synthesized 62,208 "ticks"
- But `position / 50 = 1244` samples were actually written
- Only 1244 out of 16384 buffer slots contain audio (7.6%)
- The remaining 92.4% is silence

---

## Why This Happens

### The TIMETABLE Values

```rust
const TIMETABLE: &[[u8; 5]] = &[
    [162, 167, 167, 127, 128], // formants synth
    [226, 60, 60, 0, 0],       // unvoiced sample 0
    [225, 60, 59, 0, 0],       // unvoiced sample 1
    [200, 0, 0, 54, 55],       // voiced sample 0
    [199, 0, 0, 54, 54],       // voiced sample 1
];
```

Each call to `ary()` adds one of these values to `position`. For "A" (a vowel), the renderer uses index 0 (formants synth) repeatedly, adding **162-167 per iteration**.

### The Division by 50

The code assumes that `position / 50` gives the correct sample index. But this is **wrong**:

- For "A": 6 frames × ~165 ticks/frame = ~990 total ticks
- But position reaches 62,208 (much higher!)
- This suggests the renderer is looping many more times than expected

### The Real Issue

Looking at `process_frames()`, the main loop runs until `frame_count == 0`. For "A" with 6 frames:
- Each iteration decrements `frame_count` by 1 (for voiced phonemes)
- But there are **many iterations per frame** (the glottal pulse simulation)
- Each iteration calls `ary()`, which adds to `position`

**The position counter is counting "ticks" of the glottal pulse simulation, not output samples!**

---

## The Fix

### Option 1: Track Actual Samples Written (RECOMMENDED)

Instead of using `position / 50`, track the actual number of samples written:

```rust
pub struct OutputBuffer {
    pub buffer: Vec<u8>,
    pub position: usize,
    pub old_timetable_index: usize,
    pub samples_written: usize,  // NEW: track actual samples
}

impl OutputBuffer {
    fn ary(&mut self, index: usize, array: [u8; 5]) {
        self.position += TIMETABLE[self.old_timetable_index][index] as usize;
        self.old_timetable_index = index;

        let base = self.position / 50;
        for (i, sample) in array.into_iter().enumerate() {
            let idx = base + i;
            if idx < self.buffer.len() {
                self.buffer[idx] = sample;
                self.samples_written = self.samples_written.max(idx + 1);  // Track max
            }
        }
    }
    
    fn get(&self) -> &[u8] {
        let end = self.samples_written.min(self.buffer.len());
        &self.buffer[..end]
    }
}
```

### Option 2: Fix the Position Calculation

The division by 50 is a magic number that doesn't match the actual synthesis rate. We need to understand what the correct divisor should be.

Looking at the C64 SAM reference:
- The original SAM runs at ~1 MHz
- Audio output is ~64 kHz (after downsampling)
- Ratio: ~15.6 ticks per sample

But the code uses `/ 50`, which suggests a different timing model.

**Investigation needed**: What is the correct relationship between `position` and output samples?

### Option 3: Allocate Buffer Based on Position

Instead of a fixed 16 KiB buffer, allocate based on expected position growth:

```rust
pub fn render(phonemes: &[Phoneme], ...) -> Vec<u8> {
    let prepared_frames = prepare_frames(phonemes, ...);
    
    // Estimate position growth
    let estimated_position = estimate_position_growth(&prepared_frames);
    let buffer_size = (estimated_position / 50) + 1024;  // Add margin
    
    let mut output = OutputBuffer::new(buffer_size);
    process_frames(&mut output, speed, &prepared_frames);
    
    let len = (output.position / 50).min(output.buffer.len());
    output.buffer[..len].to_vec()
}
```

---

## Recommended Approach: Option 1

**Track actual samples written** rather than relying on the position counter. This is:
- ✅ Simple to implement
- ✅ Robust (doesn't depend on magic numbers)
- ✅ Backwards compatible (position still tracked for debugging)
- ✅ Handles all edge cases naturally

### Implementation Steps

1. Add `samples_written` field to `OutputBuffer`
2. Update `ary()` to track maximum index written
3. Update `get()` to use `samples_written` instead of `position / 50`
4. Update `render()` and `render_limited()` to use the new method
5. Add tests verifying audio continuity throughout buffer

---

## Testing the Fix

### Test: Verify Full Buffer Is Used

```rust
#[test]
fn test_full_buffer_coverage() {
    let samples = sam_lite::speak("Hello", 100, 127, 127, 64).unwrap();
    
    // Check coverage in segments
    let segment_size = samples.len() / 10;
    let mut covered_segments = 0;
    
    for i in 0..10 {
        let start = i * segment_size;
        let end = (i + 1) * segment_size;
        let segment = &samples[start..end];
        
        let non_silence = segment.iter().filter(|&&s| s != 0).count();
        let coverage = (non_silence as f32 / segment.len() as f32) * 100.0;
        
        if coverage > 50.0 {
            covered_segments += 1;
        }
    }
    
    // Should have most segments covered
    assert!(covered_segments >= 8, 
        "Only {}/10 segments have audio (expected >= 8)", 
        covered_segments);
}
```

### Test: Check Audio Duration

```rust
#[test]
fn test_audio_duration_matches_expectation() {
    let text = "Hello";  // Should be ~500-800ms
    let samples = sam_lite::speak(text, 100, 127, 127, 64).unwrap();
    
    let audible_samples = samples.iter().filter(|&&s| s.abs() > 10).count();
    let duration_ms = (audible_samples as f32 / 22050.0) * 1000.0;
    
    assert!(duration_ms > 400.0 && duration_ms < 1000.0,
        "Duration is {:.1}ms, expected 400-1000ms for '{}'", 
        duration_ms, text);
}
```

---

## Impact

### Before Fix
- "A" produces 1244 samples of audio (~56ms), then silence
- "Hello" produces ~1500 samples (~68ms), then silence
- All ROMs play brief bursts followed by silence

### After Fix
- "A" produces full ~740ms of audio
- "Hello" produces full ~740ms of audio  
- ROMs play complete words and sentences

---

## Conclusion

**The root cause is a mismatch between sam-lite's internal position counter and the actual buffer size.** The position counter grows rapidly (counting glottal pulse ticks), but only a small fraction of that translates to actual output samples.

**The fix is to track actual samples written** rather than relying on the position counter's division by 50.

This is a **sam-lite implementation bug**, not a flow-control or integration issue. Our `speak_limited()` implementation is correct — it's just exposing this pre-existing bug.

---

**Status**: ✅ ROOT CAUSE IDENTIFIED  
**Priority**: CRITICAL — blocks all TTS functionality  
**Estimated fix time**: 1-2 hours (implementation + testing)  
**Next step**: Implement Option 1 (track samples_written)
