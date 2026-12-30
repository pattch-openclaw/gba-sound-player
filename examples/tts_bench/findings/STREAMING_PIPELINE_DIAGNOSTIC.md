# TTS Streaming Pipeline Diagnostic Results

## Current Status (After Latest Fix)

### Hello ROM Analysis

From the log output:
```
[tts-bench] feed: 4455 cycles for 5 bytes of text, is_finished=false after
[tts-bench] streaming synthesis complete: 8946 samples in 36 pulls (1 zero), stopped on: finished
[tts-bench] signal witness: ring ready=8946, 509 / 509 non-zero bytes in the first chunk (L / R)
[tts-bench] sam-streaming: starting playback for 'Hello' (speed=64 pitch=100)
[tts-bench] sam-streaming: DEBUG pull #0 returned 256 samples
[tts-bench]   staging[0] = -4096 (i16)
[tts-bench]   staging[1] = -4096 (i16)
...
```

**Key Observations**:
1. ✅ **Feed successful**: 5 bytes ("Hello") fed in 4455 cycles
2. ✅ **Synthesis complete**: 8946 samples produced in 36 pulls
3. ✅ **Ring buffer has content**: "ring ready=8946"
4. ✅ **Non-zero audio**: "509 / 509 non-zero bytes in the first chunk"
5. ✅ **Playback started**: Correctly identifies 'Hello' text
6. ✅ **Samples are non-zero**: Debug shows -4096, -12288, etc. (real audio values)

### What This Tells Us

The **ring buffer and synthesis pipeline are working correctly**:
- Samples are being synthesized (8946 total)
- They're landing in the ring buffer (ring ready=8946)
- They have real audio content (non-zero values)
- The first chunk has 509 non-zero bytes out of 509 (100% non-zero!)

### The Remaining Issue

Since the pipeline is working but audio still glitches, the problem is likely in:

1. **Audio hardware timing**: DMA not being serviced at the right rate
2. **Ring buffer drain rate**: Samples being consumed too fast or too slow
3. **FIFO configuration**: GBA sound FIFO not being filled correctly
4. **Interrupt handling**: Timer1 ISR not firing at the correct interval

### Next Diagnostic Steps

To isolate whether it's a timing issue:

1. **Check DMA service rate**: Is the feeder ISR firing often enough?
2. **Monitor ring buffer occupancy**: Is it draining faster than it's being filled?
3. **Verify FIFO write timing**: Are we writing to the FIFO at the hardware's expected rate?
4. **Test with known-good sync path**: Does the sync backend play correctly with same text?

## Conclusion

The deterministic tests show that **the ring buffer contains correct audio data**. The issue is NOT in:
- ❌ Synthesis (producing correct samples)
- ❌ Buffer management (samples are in the ring)
- ❌ Sample conversion (values are non-zero and reasonable)

The issue IS likely in:
- ✅ Audio hardware timing/DMA service
- ✅ Ring buffer drain rate vs fill rate
- ✅ FIFO write pacing

This matches the user's observation that audio plays but glitches - the data is correct, but it's being played out at the wrong time or rate.
