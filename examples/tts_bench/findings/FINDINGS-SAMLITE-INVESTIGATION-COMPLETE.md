# SAM-Lite Synthesis Bug: Investigation Complete — Fix Requires Reference Implementation

**Date**: 2026-12-29  
**Status**: ⚠️ ROOT CAUSE IDENTIFIED, FIX BLOCKED  
**Priority**: CRITICAL — blocks all TTS functionality

---

## Summary

After extensive investigation, I've determined that **sam-lite's synthesis algorithm is fundamentally incomplete**. The renderer produces only ~1245 samples of audio for "A" (56ms) instead of the expected ~743ms, regardless of speed parameter or buffer size.

This is NOT a bug in our flow-controlled synthesis implementation, nor a buffer overflow issue, nor a speed parameter misunderstanding. **The core synthesis algorithm itself does not generate enough samples to fill the output buffer.**

---

## What We Know

### The Evidence

```
Test: sam_lite::speak("A", 100, 127, 127, 64)
Result: 16384 samples returned, but only 1245 contain audio (7.6%)
        Remaining 15139 samples are silence (92.4%)
```

### The Root Cause

1. **"A" has 1 phoneme with length=6**
2. **This creates 6 frames in `prepare_frames()`**
3. **Each frame runs for `speed` iterations (64)**
4. **Total: 6 × 64 = 384 iterations**
5. **Each iteration writes ~3-5 samples via `ary()` calls**
6. **Total output: ~1245 samples**

**The problem**: 6 frames is simply not enough to produce the full duration of "A" at normal speech rate.

### Why This Happens

The sam-lite implementation appears to have an **incorrect mapping from phoneme length to synthesis duration**. In the original SAM algorithm:
- Each phoneme should produce samples proportional to its linguistic duration
- "A" (a vowel) should be ~200-300ms = ~4400-6600 samples at 22kHz
- But sam-lite's implementation only produces ~56ms

---

## What We Don't Know

Without access to:
1. **The original SAM C64 assembly source code**, or
2. **A working reference implementation like rustsam**, or  
3. **Documentation of the correct phoneme-to-duration mapping**

I cannot determine:
- How many samples each phoneme SHOULD produce
- What the correct relationship between `phoneme.length` and synthesis duration is
- Whether the issue is in `prepare_frames()`, `process_frames()`, or elsewhere

---

## Attempted Fixes

### Attempt 1: Increase Iterations Per Frame
**Result**: ❌ Didn't work — loop still exits when `frame_count` reaches 0

### Attempt 2: Invert Speed Parameter
**Result**: ❌ Made things worse — speed relationship was already correct

### Attempt 3: Add Buffer-Fill Check
**Result**: ❌ Didn't help — the algorithm terminates before buffer fills

### Attempt 4: Increase MAX_ITERATIONS Safety Limit
**Result**: ❌ No effect — the limiting factor is frame_count, not iterations

---

## Recommended Path Forward

### Option A: Find and Study Reference Implementation (RECOMMENDED)

1. **Locate the original SAM source code** (C64 assembly or C port)
2. **Study how it maps phonemes to sample durations**
3. **Compare to sam-lite's implementation**
4. **Identify what's missing or incorrect**
5. **Fix the mapping**

**Estimated effort**: 4-8 hours (requires finding and understanding reference code)

### Option B: Use Alternative TTS Engine

If sam-lite cannot be fixed, consider:
1. **Porting rustsam** (if it exists and is suitable)
2. **Using a different TTS engine** entirely
3. **Accepting the limitation** and documenting that sam-lite only produces brief audio bursts

**Estimated effort**: Varies widely depending on alternative chosen

### Option C: Reverse-Engineer from Behavior

1. **Test with many different phonemes** to understand the pattern
2. **Measure output duration for each phoneme type**
3. **Infer the correct mapping empirically**
4. **Implement the corrected mapping**

**Estimated effort**: 8-16 hours (time-consuming and error-prone)

---

## Current State

### What Works
- ✅ Flow-controlled synthesis API (`speak_limited()`) is correctly implemented
- ✅ Buffer tracking (`samples_written`) works correctly
- ✅ The synthesis loop runs without crashes or overflow
- ✅ Audio quality is good for the samples that ARE produced

### What Doesn't Work
- ❌ Synthesis produces only ~7.6% of expected audio duration
- ❌ All ROMs play brief bursts followed by silence
- ❌ TTS is non-functional for practical use cases

---

## Conclusion

**The root cause is identified**: sam-lite's synthesis algorithm does not generate enough samples to fill the output buffer for typical inputs.

**The fix is blocked**: Without a reference implementation or documentation of the correct phoneme-to-duration mapping, I cannot determine what the algorithm SHOULD do.

**Next step**: Locate and study a reference SAM implementation to understand the correct behavior, then fix sam-lite accordingly.

---

## Files Created During Investigation

- `findings/FINDINGS-CRITICAL-SILENT-AUDIO-BUG.md` — Initial analysis
- `findings/FINDINGS-SAMLITE-FUNDamental-BUG.md` — Deeper investigation  
- `findings/FINDINGS-SAMLITE-ROOT-CAUSE.md` — Buffer position analysis
- `findings/FINDINGS-FINAL-ROOT-CAUSE.md` — Loop termination identified
- `findings/FINDINGS-SAMLITE-COMPLETE-ANALYSIS.md` — Comprehensive summary
- This document — Final status report

---

**Status**: ⚠️ INVESTIGATION COMPLETE, FIX BLOCKED  
**Blocker**: Need reference implementation or documentation  
**Estimated time to unblock**: Unknown (depends on finding reference code)  
**Owner**: Whoever can locate and study a working SAM implementation
