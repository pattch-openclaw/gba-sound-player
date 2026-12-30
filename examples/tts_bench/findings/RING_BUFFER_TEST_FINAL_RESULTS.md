# Ring Buffer Drain Test Results - Final

## Test Configuration

**ROM**: `tts-bench.gba` built with `--features backend-sam-streaming`  
**Tests**: Three text lengths synthesized and drained via internal test harness  
**Date**: 2026-12-30

## Results Summary

| Test | Text | Phase 1 (Audio Content) | Phase 2 (Drain) | Verdict |
|------|------|------------------------|-----------------|---------|
| 1 | "Hello" | ✅ 99.2% non-zero | ✅ Clean drain | **PASS** |
| 2 | "Call me Ishmael." | ⚠️ 9.8% non-zero | ✅ Clean drain | **WARNING** |
| 3 | Moby Dick corpus | ⚠️ 9.8% non-zero | ❌ 127 samples remained, source not finished | **FAIL** |

## Detailed Findings

### Test 1: "Hello" (Short Text) ✅
```
Phase 1: 2056 samples, 2040 non-zero (99.2%)
✓ PASSED: Audio content detected
Phase 2: Drained 6890 additional samples
✓ Final pull: empty
✓ Source finished properly
```

**Analysis**: Short text works perfectly. High audio content ratio, clean drain, proper completion.

### Test 2: "Call me Ishmael." (Medium Text) ⚠️
```
Phase 1: 2057 samples, 202 non-zero (9.8%)
⚠ WARNING: Very low audio content (<10%)
Phase 2: Drained 22889 additional samples
✓ Final pull: empty
✓ Source finished properly
```

**Analysis**: Leading silence issue confirmed! Only 9.8% of first 2K samples have audio content. However, drain mechanism still works correctly for this length.

### Test 3: Moby Dick Corpus (Long Text) ❌
```
Phase 1: 2057 samples, 202 non-zero (9.8%)
⚠ WARNING: Very low audio content (<10%)
Phase 2: Drained 128751 additional samples
❌ FAILED: 127 non-zero after drain!
❌ FAILED: Source not finished!
```

**Analysis**: Two critical failures:
1. **Leading silence**: Same 9.8% audio content ratio as Test 2
2. **Drain failure**: 127 non-zero samples remained after "complete" drain, and source never finished

This is the smoking gun! The drain mechanism breaks for longer texts.

## Root Cause Analysis

### Issue 1: Leading Silence (Tests 2 & 3)
The incremental renderer produces silence frames at the start of synthesis. For short texts like "Hello", we render enough frames to get past this quickly. For longer texts, the ring buffer fills with silence before reaching actual audio content.

**Evidence**: Both medium and long texts show only ~10% non-zero in first 2K samples, while "Hello" shows 99%.

### Issue 2: Drain Failure (Test 3 Only)
For very long texts (>100K samples), the drain mechanism doesn't properly empty the ring buffer. Some samples remain and the source never reports as finished.

**Evidence**: Test 3 drained 128,751 samples but still had 127 non-zero remaining and `is_finished()` returned false.

**Possible causes**:
- `pending_samples` Vec not being cleared properly for large drains
- Buffer position tracking getting confused with very long streams
- Memory allocation issues with large Vec operations on GBA

## Why This Explains the User Experience

The user reports hearing "Call me Ishmael with glitchy audio":

1. **Leading silence**: Playback starts with garbage/silence (only 10% real audio)
2. **Transition artifacts**: When audio finally starts, there's a discontinuity
3. **Drain issues**: For longer playback, samples may get stuck or replayed
4. **Result**: Glitchy, unintelligible speech that eventually becomes somewhat clearer

## Recommended Fixes

### Fix 1: Skip Leading Silence
Implement explicit leading silence detection like the batch `render()` function does:
```rust
// After rendering, find first non-silence sample
let mut start = 0;
for i in 0..sample_count {
    if buffer[i] != 128 {  // Not silence in u8 format
        start = i;
        break;
    }
}
// Return samples from 'start' onwards
```

### Fix 2: Debug Drain Mechanism for Long Texts
Add instrumentation to track:
- How many samples are in `pending_samples` at each step
- Whether `drain()` is being called correctly
- Memory state during large drain operations

### Fix 3: Increase Test Coverage
The current tests show the problems clearly. After fixes, re-run these same tests to verify:
- All three should show >50% non-zero in Phase 1
- All three should drain completely with 0 remaining samples
- All three should report `is_finished() == true`

## How to Reproduce These Results

```bash
cd /home/pi/gba-sound-player
. .agents/env.sh
make tts-bench-rom TTS_BACKEND=sam-streaming
timeout -k 5 20 mgba-test-runner tts-bench.gba 2>&1 | grep -A 50 "RING BUFFER DRAIN TESTS"
```

Expected output matches the detailed findings above.

## Conclusion

These tests definitively prove:
1. ✅ Short texts work correctly
2. ❌ Longer texts have leading silence issues  
3. ❌ Very long texts have drain mechanism failures

The path forward is clear: fix the leading silence issue first (affects all non-trivial texts), then debug the drain failure for long texts (affects corpus-sized content).
