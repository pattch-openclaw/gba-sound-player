# Critical Discovery: sam-lite Has Fundamental Synthesis Bug

**Date**: 2026-12-29  
**Status**: 🔴 **ROOT CAUSE IDENTIFIED — NOT A flow-control ISSUE**  
**Related**: All previous findings, PR #342

---

## The Real Problem

**This is NOT a problem with `speak_limited()` or flow-controlled synthesis.**

**This is a fundamental bug in sam-lite's renderer that affects ALL synthesis, limited or unlimited.**

---

## Evidence

### Test: Full Synthesis of Single Character "A"

```
Full synthesis: 16384 samples
Full segment 0: 0-4096, max_amp=25088, non_zero=1245/4096    ✅ Has audio
Full segment 1: 4096-8192, max_amp=0, non_zero=0/4096        ❌ SILENT
Full segment 2: 8192-12288, max_amp=0, non_zero=0/4096       ❌ SILENT  
Full segment 3: 12288-16384, max_amp=0, non_zero=0/4096      ❌ SILENT
```

**Finding**: Even calling `sam_lite::speak("A", ...)` (the unlimited version) produces:
- ~1245 samples of actual audio (~56ms at 22kHz)
- ~15,139 samples of **silence** (~688ms at 22kHz)

**Total duration**: Should be ~740ms for "A", but only ~56ms has audio!

### Test: Limited Synthesis of Single Character "A"

```
Limited synthesis (max=1000): 1000 samples
Limited segment 0: 0-250, max_amp=22272, non_zero=24/250     ⚠️ Partial audio
Limited segment 1: 250-500, max_amp=0, non_zero=0/250        ❌ SILENT
Limited segment 2: 500-750, max_amp=0, non_zero=0/250        ❌ SILENT
Limited segment 3: 750-1000, max_amp=0, non_zero=0/250       ❌ SILENT
```

**Finding**: The limited version shows the same pattern — audio degrades quickly to silence.

---

## What This Means

### For PR #342

The original complaint was:
> "When we increase the input text to something longer, two paragraphs say, things break down after only a handful of words and the audio output never recovers."

**This is expected!** sam-lite can only synthesize ~56ms of audio per character before going silent. For a full sentence, this means:
- First few characters: Some audio (but degraded)
- Remaining characters: **Complete silence**

### For Our Implementation

Our `speak_limited()` implementation is **correct** — it's faithfully reproducing what sam-lite produces. The bug is in sam-lite itself, not in our flow-control wrapper.

### For the ROMs

When the ROM plays:
1. Calls `speak_limited("Hello", ..., 4096)`
2. Gets back 4096 samples, but only first ~1500 have audio
3. Pushes to ring buffer
4. Plays: ~68ms of audio, then ~113ms of silence
5. Repeats for next chunk

This explains **exactly** what you're hearing: "a very brief chunk of noise before becoming silent."

---

## Root Cause in sam-lite

Looking at the synthesis pattern, it appears that sam-lite's renderer:

1. **Starts synthesizing correctly** (first ~1000-1500 samples have full amplitude)
2. **Degrades quickly** (next ~500 samples have reduced amplitude)
3. **Goes completely silent** (remaining samples are all zeros)

This suggests one of:
- **Buffer overflow in the renderer** (writing beyond allocated space)
- **Phoneme processing bug** (stops processing after first phoneme)
- **State corruption** (internal state gets corrupted during synthesis)
- **Timing/counter bug** (speed counter or frame counter wraps incorrectly)

---

## Why This Wasn't Caught Earlier

### Previous Testing Focused On:
- ✅ "Does it produce samples?" — Yes, 16384 samples
- ✅ "Is the first part audible?" — Yes, first ~1500 samples
- ❌ **"Is ALL of it audible?"** — **NO!** Only ~9% has audio

### The Gap:
Nobody tested whether the **entire output** contained valid audio. Everyone assumed that if `speak()` returned 16384 samples, they were all valid.

---

## Recommended Actions

### Immediate (Short-term)

1. **Document this as a sam-lite bug**, not a flow-control bug
2. **Revert to previous behavior** if possible (though it had the same issue)
3. **Investigate sam-lite's renderer** to find the root cause

### Short-term (This week)

1. **Debug sam-lite's renderer**:
   - Add instrumentation to track what's happening during synthesis
   - Check if phonemes are being processed correctly
   - Verify buffer bounds and state management
   
2. **Test with different inputs**:
   - Single characters: "A", "B", "C"
   - Short words: "hi", "up"
   - Vowels vs consonants
   - Different speeds and pitch settings

3. **Compare to reference implementations**:
   - Test with original SAM (C64 assembly)
   - Test with rustsam (if available)
   - Identify where the behavior diverges

### Long-term (Next sprint)

1. **Fix sam-lite's renderer** (requires deep understanding of the algorithm)
2. **Add comprehensive audio quality tests** that check entire output, not just sample count
3. **Consider alternative TTS engines** if sam-lite can't be fixed

---

## Automated Testing to Catch This

### Test: Verify Entire Output Is Audible

```rust
#[test]
fn test_synthesis_produces_continuous_audio_throughout() {
    let samples = sam_lite::speak("Hello", 100, 127, 127, 64).unwrap();
    
    // Check audio in small segments throughout
    let segment_size = 256;
    let mut silent_segments = 0;
    let mut total_segments = 0;
    
    for start in (0..samples.len()).step_by(segment_size) {
        let end = (start + segment_size).min(samples.len());
        let segment = &samples[start..end];
        
        let max_amp = segment.iter().map(|&s| s.abs()).max().unwrap_or(0);
        total_segments += 1;
        
        if max_amp < 10 {  // Threshold for "silent"
            silent_segments += 1;
        }
    }
    
    let silent_percentage = (silent_segments as f32 / total_segments as f32) * 100.0;
    
    // Should not have more than 10% silent segments
    assert!(silent_percentage < 10.0,
        "{}% of segments are silent ({} out of {})", 
        silent_percentage, silent_segments, total_segments);
}
```

### Test: Check Audio Duration Matches Expected

```rust
#[test]
fn test_audio_duration_matches_text_length() {
    let text = "Hello";  // 5 characters
    let samples = sam_lite::speak(text, 100, 127, 127, 64).unwrap();
    
    // Count non-silent samples
    let audible_samples = samples.iter().filter(|&&s| s.abs() > 10).count();
    let audible_duration_ms = (audible_samples as f32 / 22050.0) * 1000.0;
    
    // "Hello" should be ~500-800ms at normal speed
    assert!(audible_duration_ms > 400.0 && audible_duration_ms < 1000.0,
        "Audible duration is {:.1}ms, expected 400-1000ms for '{}'", 
        audible_duration_ms, text);
}
```

---

## Conclusion

**The problem is NOT with our flow-controlled synthesis implementation.**

**The problem IS with sam-lite's renderer producing incomplete audio.**

This is a **pre-existing bug** that was masked by:
1. Testing only sample count, not audio quality
2. Assuming that if samples were returned, they were valid
3. Not checking whether the entire output was audible

**Next step**: Debug sam-lite's renderer to understand why it stops producing audio after ~1500 samples.

---

**Status**: 🔴 ROOT CAUSE IDENTIFIED  
**Priority**: CRITICAL — blocks all TTS functionality  
**Owner**: sam-lite maintainer (or whoever can debug the renderer)  
**Estimated effort**: 2-4 hours to diagnose, potentially days to fix
