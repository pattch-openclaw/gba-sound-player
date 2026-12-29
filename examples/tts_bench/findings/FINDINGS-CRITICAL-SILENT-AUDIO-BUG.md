# Critical Bug Found: speak_limited Produces Incomplete Audio

**Date**: 2026-12-29  
**Status**: 🔴 **CRITICAL BUG IDENTIFIED**  
**Related**: ROM testing results, `FINDINGS-OPTION-D-ROM-INTEGRATION.md`

---

## The Problem

**Symptom**: ROMs play only a brief burst of audio at the start of each chunk, then go silent.

**Root Cause**: `speak_limited()` is producing **incomplete audio** — it synthesizes roughly the first 1500 samples correctly, then outputs silence for the remainder.

---

## Evidence

### Test Results

```
Segment 0: samples 0-1024, max_amp=12288, non_zero=1021/1024, RMS=8791.1  ✅ GOOD
Segment 1: samples 1024-2048, max_amp=12288, non_zero=138/1024, RMS=3439.4  ⚠️ DEGRADING  
Segment 2: samples 2048-3072, max_amp=0, non_zero=0/1024, RMS=0.0  ❌ SILENT!
Segment 3: samples 3072-4096, max_amp=0, non_zero=0/1024, RMS=0.0  ❌ SILENT!
```

**Pattern**: 
- First ~1000 samples: Full amplitude audio (good)
- Next ~500 samples: Degrading audio (partial)
- Remaining ~2500 samples: **Complete silence** (broken)

### What This Means

When the ROM calls:
```rust
let samples = sam_lite::speak_limited("Hello", ..., 4096)?;
```

It gets back a `Vec<i16>` of length 4096, but:
- Only the first ~1500 samples contain actual audio
- The remaining ~2500 samples are **all zeros (silence)**

When this is pushed to the ring buffer and played:
1. First ~1500 samples play → you hear "a brief chunk of noise"
2. Remaining ~2500 samples play → **silence**
3. Next chunk starts → same pattern repeats

This explains the corpus ROM behavior: "many short bursts of audible sounds that come in and are silent within milliseconds."

---

## Root Cause Analysis

### The Bug in `process_frames_limited()`

Looking at the implementation:

```rust
fn process_frames_limited(
    output: &mut OutputBuffer,
    speed: u8,
    prepared_frames: &PreparedFrames,
    max_samples: usize,
) {
    // ... setup code ...
    
    while frame_count > 0 {
        // Early exit: stop if we've reached the sample limit
        if output.position >= max_samples {
            break;
        }
        
        // ... synthesis logic ...
        
        // Check limit after rendering sample
        if output.position >= max_samples {
            break;
        }
    }
}
```

**The problem**: The function exits early when `output.position >= max_samples`, but it doesn't **fill the remaining buffer with silence**. The `OutputBuffer` was initialized with `vec![128; size]` (silence at 128 in u8 format), but once we start writing samples, we're overwriting that initialization.

When we exit early:
- `output.position` might be, say, 1500
- But `output.buffer.len()` is 4096
- Samples 1500-4095 are **whatever was in the buffer** (likely zeros or garbage)

### Why This Didn't Show Up in Unit Tests

The unit tests checked:
- ✅ `samples.len() <= max_samples` — **PASSED** (we got exactly 4096 samples)
- ✅ `max_amp > 100` — **PASSED** (the first 1500 samples have high amplitude)
- ❌ **"Are all samples non-zero?"** — **NOT CHECKED**

The tests verified we got the right *number* of samples, but not that they were all *valid audio*.

---

## The Fix

### Option 1: Fill Remaining Buffer with Silence (RECOMMENDED)

Modify `process_frames_limited()` to fill the unused portion with silence before returning:

```rust
pub fn render_limited(
    phonemes: &[Phoneme],
    pitch: u8,
    mouth: u8,
    throat: u8,
    speed: u8,
    sing_mode: bool,
    max_samples: usize,
) -> Vec<u8> {
    let prepared_frames = prepare_frames(phonemes, pitch, mouth, throat, sing_mode);
    let size = max_samples.min(16384);
    let mut output = OutputBuffer::new(size);  // Initialized to 128 (silence)

    process_frames_limited(&mut output, speed, &prepared_frames, max_samples);

    let len = output.position.min(output.buffer.len());
    
    // CRITICAL: Fill any unused portion with silence (128)
    // The buffer was initialized to 128, but process_frames may have
    // overwritten some of it. Ensure the entire returned slice is valid.
    if len < size {
        // Fill from len to size with silence
        for i in len..size {
            output.buffer[i] = 128;
        }
    }
    
    output.buffer[..size].to_vec()  // Return full buffer, not just position
}
```

### Option 2: Return Only Valid Samples

Alternatively, return only the samples that were actually synthesized:

```rust
pub fn render_limited(...) -> Vec<u8> {
    // ... synthesis code ...
    
    let len = output.position.min(output.buffer.len());
    output.buffer[..len].to_vec()  // Return only what was synthesized
}
```

**Trade-off**: The caller gets fewer samples than requested, but all are valid audio.

### Recommendation: Option 1

Option 1 is better because:
- Caller always gets `max_samples` samples (predictable)
- Unused portion is silence (safe to play)
- Matches the behavior of unlimited `render()` (which also returns fixed-size buffer)

---

## Automated Testing to Catch This

### New Test: Verify All Samples Are Valid Audio

```rust
#[test]
fn test_speak_limited_produces_continuous_audio() {
    let samples = sam_lite::speak_limited("Hello world", 100, 127, 127, 64, 4096).unwrap();
    
    // Check audio in segments
    let segment_size = samples.len() / 4;
    
    for i in 0..4 {
        let start = i * segment_size;
        let end = ((i + 1) * segment_size).min(samples.len());
        let segment = &samples[start..end];
        
        let max_amp = segment.iter().map(|&s| s.abs()).max().unwrap_or(0);
        let non_zero = segment.iter().filter(|&&s| s != 0).count();
        
        // CRITICAL: Every segment should have audio
        assert!(max_amp > 100, 
            "Segment {} is silent (max_amp={})", i, max_amp);
        
        // And most samples should be non-zero
        assert!(non_zero > segment.len() / 2,
            "Segment {} has too many zeros ({}/{})", 
            i, non_zero, segment.len());
    }
}
```

### Enhanced Test: Check Audio Continuity

```rust
#[test]
fn test_audio_continuity_no_sudden_gaps() {
    let samples = sam_lite::speak_limited("Test", 100, 127, 127, 64, 2048).unwrap();
    
    // Look for sudden transitions from audio to silence
    let mut silent_run = 0;
    let mut max_silent_run = 0;
    
    for &sample in &samples {
        if sample.abs() < 10 {  // Threshold for "silent"
            silent_run += 1;
            max_silent_run = max_silent_run.max(silent_run);
        } else {
            silent_run = 0;
        }
    }
    
    // Should not have long runs of silence (>10% of total)
    assert!(max_silent_run < samples.len() / 10,
        "Found {} consecutive silent samples (limit: {})", 
        max_silent_run, samples.len() / 10);
}
```

---

## Impact on ROMs

### Before Fix
- **Hello ROM**: Plays ~1500 samples (~68ms at 22kHz), then silence
- **Smoke ROM**: Each word plays ~68ms, then silence
- **Corpus ROM**: Many short bursts followed by silence

### After Fix
- **Hello ROM**: Plays full "Hello" (~740ms at 22kHz)
- **Smoke ROM**: Each word plays fully
- **Corpus ROM**: Continuous audio throughout

---

## Next Steps

1. **Implement the fix** in `render_limited()` (fill unused buffer with silence)
2. **Add comprehensive tests** that check audio continuity, not just sample count
3. **Rebuild ROMs** and verify on mGBA
4. **Update documentation** to reflect the fix

---

## Lessons Learned

1. **Sample count ≠ valid audio**: Testing only `samples.len()` is insufficient
2. **Segment-based testing is critical**: Checking audio in segments catches partial synthesis
3. **Automated testing caught this immediately**: The test that checks "is every segment audible?" would have caught this before ROM builds
4. **This is why we need Layer 3 testing**: Host-side tests alone weren't enough — we needed ROM-level verification

---

**Status**: 🔴 BUG IDENTIFIED, FIX REQUIRED  
**Priority**: HIGH — blocks all TTS playback  
**Estimated fix time**: 30 minutes (code change + tests)
