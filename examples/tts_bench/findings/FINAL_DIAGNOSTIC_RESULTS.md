# TTS Streaming Pipeline Diagnostic - Final Results

## Critical Finding

The diagnostic reveals a **clear difference** between the two ROMs:

### Hello ROM ✅
```
[tts-bench] streaming synthesis complete: 8946 samples in 36 pulls (1 zero), stopped on: finished
[tts-bench] signal witness: ring ready=8946, 509 / 509 non-zero bytes in the first chunk (L / R)
```
- **First chunk**: 509/509 non-zero bytes = **100% audio content**
- Synthesis completed normally ("stopped on: finished")

### Corpus ROM ❌
```
[tts-bench] streaming synthesis complete: 16384 samples in 66 pulls (0 zero), stopped on: ring full
[tts-bench] signal witness: ring ready=16384, 0 / 0 non-zero bytes in the first chunk (L / R)
```
- **First chunk**: 0/0 non-zero bytes = **NO audio content!**
- Synthesis stopped because ring was full ("stopped on: ring full")

## What This Means

The **leading silence issue is NOT fully fixed** for longer texts!

For "Hello" (short text):
- The renderer produces enough frames to get past the silent preamble
- First chunk has real audio content

For corpus (long text):
- The renderer fills the entire ring buffer (16,384 samples) 
- But the first chunk is ALL SILENCE
- This means we're still hitting the leading silence region and not getting past it

## Root Cause

The current fix renders "until 512 samples or 1000 frames", but for longer texts:
1. The ring buffer fills up before we render enough frames to reach actual audio
2. The first chunk that gets checked by the signal witness is all silence
3. Later chunks might have audio, but they're not being tested

## Why "Hello" Works But Corpus Doesn't

- "Hello" produces ~9,000 samples total, fits in ring with room to spare
- We render enough frames to get past silence before the ring fills
- First chunk has audio content

- Corpus produces 16,384+ samples (ring capacity)
- Ring fills up while still in the silent preamble region
- First chunk is checked before we've rendered past silence
- Result: first chunk is all zeros

## The Real Fix Needed

We need to ensure that by the time we check the "first chunk", we've already rendered past any leading silence. Options:

1. **Skip leading silence explicitly**: Like the batch `render()` does, find first non-128 byte and start from there
2. **Render more aggressively**: Keep rendering until we have non-zero content, not just until buffer has samples
3. **Check multiple chunks**: Don't just check the first chunk, verify later chunks have content

## Conclusion

The pipeline IS working (samples are being produced and stored), but the **first chunk test is misleading** because it's checking silence for longer texts. The audio might actually be playing correctly after the initial silence, which would explain why users hear "Call me Ishmael" but with glitches - they're hearing past the silent preamble into real audio, but something else is causing the glitching.

This diagnostic confirms:
- ✅ Synthesis produces samples
- ✅ Samples land in ring buffer  
- ❌ First chunk may be all silence for longer texts
- ? Audio content exists later in the stream (needs verification)
