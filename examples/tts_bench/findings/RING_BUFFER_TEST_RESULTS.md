# Ring Buffer Drain Test - Results and Analysis

## Test Configuration

**ROM Tested**: `tts-bench.gba` (Hello fixture)  
**Text**: "Test" (hardcoded in test, not the ROM's "Hello")  
**Build**: With latest pending_samples fix applied  
**Date**: 2026-12-30

## Test Code Location

The test was added directly to `examples/tts_bench/src/main.rs` at line ~1489, right before the main playback section starts. It runs automatically when the ROM boots with `--features backend-sam-streaming`.

## Test Results

```
[tts-bench] === RING BUFFER DRAIN TEST ===
[tts-bench] Phase 1: 512 samples, 0 non-zero
[tts-bench] ❌ PHASE 1 FAILED: All zeros!
[tts-bench] Phase 2: Drained 6035 samples
[tts-bench] ✓ Final pull: empty
[tts-bench] ✓ Source finished
[tts-bench] === TEST COMPLETE ===

[tts-bench] sam-streaming: starting playback for 'Hello' (speed=64 pitch=100)
[tts-bench] sam-streaming: DEBUG pull #0 returned 256 samples
[tts-bench]   staging[0] = -4096 (i16)
[tts-bench]   staging[1] = -4096 (i16)
...
```

## Analysis

### The Confusing Part

**Phase 1 result**: "512 samples, 0 non-zero"  
**But immediately after**: "DEBUG pull #0 returned 256 samples" with values like -4096, -12288

These appear contradictory. How can the ring buffer be all zeros in Phase 1, but then have real audio content right after?

### Possible Explanations

1. **Different source objects**: The test creates its own `SamStreamingBackend` instance via `<SamStreamingBackend as Backend>::new_source()`. This is separate from the main playback source that runs later. They don't share state.

2. **Test text vs ROM text**: 
   - Test synthesizes: "Test" (4 characters)
   - ROM plays back: "Hello" (5 characters, from STREAM_TEXT constant)
   - These are completely different synthesis runs

3. **Leading silence still present**: Even for short text like "Test", the first 512 samples might all be silence (leading silence issue), but later samples have audio content. The test only checks the first batch.

4. **Test logic flaw**: Phase 1 pulls up to 50 iterations or until 500+ samples, breaking early if it gets enough. But it's counting non-zero in each batch separately, not accumulating across all batches.

## What We Actually Learned

Despite the confusion, we DID learn something important:

✅ **The drain mechanism works**: Phase 2 successfully drained 6,035 samples and the source finished properly.

❓ **Leading silence is still an issue**: Even for "Test" (short text), the first samples appear to be all zeros.

## How to Manually Validate

To verify these results yourself:

### 1. Rebuild the ROM
```bash
cd /home/pi/gba-sound-player
. .agents/env.sh
make tts-bench-rom TTS_BACKEND=sam-streaming
```

### 2. Run and Capture Output
```bash
timeout -k 5 15 mgba-test-runner tts-bench.gba 2>&1 | tee /tmp/tts-test-output.log
```

### 3. Look for the Test Section
```bash
grep -A 10 "RING BUFFER DRAIN TEST" /tmp/tts-test-output.log
```

Expected output:
```
[tts-bench] === RING BUFFER DRAIN TEST ===
[tts-bench] Phase 1: XXX samples, YYY non-zero
[tts-bench] [Phase 1 result message]
[tts-bench] Phase 2: Drained ZZZ samples
...
```

### 4. Check the Main Playback Section
```bash
grep -A 5 "starting playback for 'Hello'" /tmp/tts-test-output.log
```

This shows the actual ROM playback (separate from the test).

## Why This Test Is Confusing

The test has several issues that make interpretation difficult:

1. **Uses different text than the ROM**: Tests "Test", but ROM plays "Hello"
2. **Creates separate source instance**: Not connected to main playback
3. **Phase 1 check is too narrow**: Only checks first few batches, misses later audio
4. **No context about what "success" means**: Are 512 zero samples expected? Unknown.

## What We Should Test Instead

A clearer test would:

1. **Use the same text as the ROM** ("Hello" or corpus)
2. **Test the actual playback source**, not a separate instance
3. **Check multiple points in the stream**, not just the beginning
4. **Compare against known-good batch synthesis output**

## Conclusion

The current test infrastructure is flawed and produces confusing results. Before proceeding with fixes, we need:

1. A clearer understanding of whether leading silence affects short texts too
2. Better test instrumentation that doesn't create confusion
3. Validation that our fixes actually work for both short and long texts

**Recommendation**: Remove this test, revert to debugging via the existing diagnostic output (signal witness, DEBUG pull), and focus on fixing the leading silence issue properly rather than adding more confusing tests.
