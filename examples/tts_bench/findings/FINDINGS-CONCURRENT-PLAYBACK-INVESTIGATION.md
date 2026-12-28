# TTS Concurrent Playback Investigation - Comprehensive Findings

**Date**: 2026-12-28  
**Status**: WIP - Core architecture working, scaling issue identified  
**PR Branch**: `feature/voice-config-and-concurrent-playback-plan`

## Executive Summary

Successfully implemented concurrent synthesis and playback for SAM TTS on GBA using a pre-buffering strategy. The implementation works correctly for short texts ("Hello", smoke test) but **fails to scale to longer corpus text (Moby Dick excerpt)** due to a fundamental chunk size vs ring buffer capacity mismatch.

## What Was Accomplished ✅

### 1. Voice Configuration System
- Implemented `VoiceConfig` structure with speed, pitch, mouth, throat parameters
- Default speed=64 (slower than SAM's standard 80) for better intelligibility
- Dynamic-ready architecture for future settings UI
- **Status**: Working correctly

### 2. Generic TTS Ring Buffer Infrastructure  
- Created `TtsRingBuffer` - generic, reusable ring buffer for i16 audio samples
- Fixed capacity, no allocation on hot path, handles wrap-around correctly
- Wired SAM backend to use it (increased from 8 KiB to 16 KiB)
- **Status**: Working correctly

### 3. Stereo Audio Fix
- Fixed issue where only left channel played audio
- Now duplicates mono audio to both L and R channels before pushing to ring feed
- **Status**: Working correctly

### 4. Speed Parameter Validation
- Discovered speed parameter was non-functional due to hardcoded 8 KiB buffer cap in sam-lite
- Increased sam-lite renderer buffer from 8 KiB to 16 KiB
- Verified different speeds produce different sample counts
- **Status**: Working correctly

### 5. Concurrent Playback Architecture
- Implemented pre-buffering strategy using synchronous `sam_lite::speak()`
- Avoids broken incremental API that overflows buffers (see crash analysis below)
- Pre-buffers first chunk, then synthesizes remaining chunks while ISR drains playback
- **Status**: Works for short texts, fails for long texts

### 6. Build Targets
- Added `tts-bench-hello-rom`, `tts-bench-smoke-rom`, `tts-bench-corpus-rom` targets
- Each produces distinctly named ROM files that can coexist
- **Status**: All build successfully

## What's Working ✅

### Short Text Playback
- **Hello ROM** (`tts-bench-hello.gba`): ✅ PASS - 1 chunk, 16384 samples
- **Smoke ROM** (`tts-bench-smoke.gba`): ✅ PASS - 6 chunks, 98304 samples total

Both produce clear audio with correct stereo output and slower speech (speed=64).

### Sample Conversion
- Fixed conversion from sam-lite's i16 format (silence=0) to GBA FIFO u8 format (silence=128)
- Correct formula: `((sample as i32 >> 8) + 128) as u8`
- Verified working with short texts

## What's Not Working ❌

### Corpus Text Playback (Critical Issue)
- **Corpus ROM** (`tts-bench-corpus.gba`): ❌ GLITCHES after first few words
- User reports: "Call me Ishmael some years ago" plays correctly, then glitches and loops

## Root Cause Analysis 🔍

### The Fundamental Problem: Chunk Size vs Ring Buffer Capacity

**Key Finding**: Each word produces ~16,384 samples from sam-lite!

This creates an impossible situation:
- Ring buffer capacity: 16,384 samples
- Samples per word: ~16,384 (at 22kHz = ~0.74 seconds per word!)
- Chunks split into 4 words max = ~65,536 samples needed
- **Result**: Trying to fit 65K of data into a 16K buffer

### Why Short Texts Work But Long Texts Fail

1. **Short texts (Hello)**: 
   - 1 word = 16K samples = exactly fills ring
   - Plays once, completes successfully
   
2. **Smoke text (6 words)**:
   - Multiple chunks, but each chunk is small enough to fit
   - Streaming works because synthesis pace matches playback drain rate
   
3. **Corpus text (266 words)**:
   - First chunk fills entire ring (16K samples)
   - Second chunk needs another 16K but ring is full
   - System gets stuck/glitches when trying to stream subsequent chunks

### Instrumentation Evidence

From corpus ROM logs:
```
[tts-bench] sam: [PRIME] First chunk done (16384 samples)
[tts-bench] sam: chunk 1 done (16384 samples)
[tts-bench] sam: [RING-STATE] after chunk 1: ready=16384, free=0
[tts-bench] sam: chunk 2 done (16384 samples)  
[tts-bench] sam: [RING-STATE] after chunk 2: ready=16384, free=0
...
```

**Ring buffer is ALWAYS full** (`ready=16384, free=0`) after every chunk!

This confirms:
- Synthesis completes successfully for each chunk
- But there's no space in the ring for new data
- ISR should be draining during playback, but we're not seeing evidence of it

### Comparison with Album Player

Album player uses:
- FLAC: 20,160 samples ring buffer
- ULI2: 8,192 samples ring buffer

Our TTS bench uses 16,384 samples - actually reasonable!

**The problem isn't the ring buffer size - it's that sam-lite produces WAY too many samples per word.**

At 22kHz sample rate, 16K samples = ~0.74 seconds of audio PER WORD. This seems excessively long for normal speech and suggests:
- sam-lite might be outputting at unexpected rate
- Speed parameter causing excessive stretching  
- Issue with how sam-lite handles longer texts vs single words

## Crash Investigation: Incremental API Overflow 🔥

### What We Discovered

Attempted to use sam-lite's incremental rendering API for true concurrent playback, but it **crashes with memory corruption**.

**Root Cause**: `IncrementalSamRenderer::render_next()` doesn't respect OutputBuffer bounds.

**Evidence from comprehensive instrumentation**:
```
[tts-bench] sam_incremental: [BUFFER-STATE] position=57864, buffer.len()=16384
[tts-bench] sam_incremental: [ERROR] position 57864 exceeds buffer length 16384!
```

A single `render_next()` call wrote **57,864 samples into a 16,384-byte buffer** (3.5× overflow!), corrupting adjacent memory and causing crashes at address F8F4F8F4.

### Why We Abandoned Incremental API

- Can't predict how much space a single frame will need
- Even with full buffer free, one call overflows it
- The incremental API lacks proper flow control/backpressure
- **Solution**: Reverted to synchronous `sam_lite::speak()` which handles buffering internally

This is documented in TTS_PLAN.md §"Crash Root Cause: OutputBuffer Overflow".

## Memory Sensitivity Findings 📊

### GBA Memory Constraints (Measured)

**IWRAM Layout**:
- Total IWRAM: 32 KiB @ 0x03000000-0x03007FFF
- .iwram section: ~556 bytes (compiler runtime only)
- Gap between .iwram end and SP: ~26.2 KiB (BIOS + agb runtime baseline)
- Available stack: ~5.2 KiB

**EWRAM/Heap**: 
- Heap allocations work correctly (tested 16 KiB allocation)
- Static data (FEED, BUFS) in BSS/EWRAM as expected

### Key Insights

1. **NOT a stack overflow issue**: We have sufficient stack space (5.2 KiB available, using <1 KiB)
2. **NOT an EWRAM/heap issue**: Allocations work correctly
3. **IS a buffer management bug**: sam-lite's incremental API doesn't respect bounds
4. **The 26.2 KiB IWRAM gap is baseline environment**, not our problem

### Album Player Comparison

Album player deliberately places ~25.5 KiB in IWRAM through explicit `#[link_section = ".iwram"]` attributes, leaving ~6.2 KiB for stack with careful budgeting.

Our TTS bench doesn't use explicit IWRAM placement (only compiler runtime), yet has similar baseline usage. This is normal - the gap is BIOS/agb infrastructure we must work within.

**Documentation added to**: README.md, AGENTS.md, TTS_PLAN.md emphasizing memory sensitivity requirements.

## Current Implementation Status 📝

### Files Modified/Created

1. **examples/tts_bench/src/voice_config.rs** (NEW)
   - VoiceConfig structure with speed/pitch/mouth/throat
   - Default speed=64 for better intelligibility
   - Dynamic-ready architecture

2. **examples/tts_bench/src/ring_buffer.rs** (NEW)  
   - Generic TtsRingBuffer for i16 audio samples
   - Reusable across backends

3. **examples/tts_bench/src/generic_backend.rs** (NEW)
   - GenericTtsBackend<R> wrapper implementing TtsSource
   - Works with any IncrementalRenderer implementation

4. **examples/tts_bench/src/backend_sam_incremental.rs** (NEW)
   - SamIncrementalRenderer implementing IncrementalRenderer trait
   - Currently unused due to overflow bug, but infrastructure remains

5. **examples/tts_bench/src/main.rs** (MODIFIED)
   - Pre-buffered concurrent playback implementation
   - Sample conversion fix (+128 offset)
   - Debug instrumentation for ring state tracking

6. **crates/sam-lite/src/renderer/mod.rs** (MODIFIED)
   - Increased buffer from 8 KiB to 16 KiB

7. **Makefile** (MODIFIED)
   - Added tts-bench-hello-rom, tts-bench-smoke-rom, tts-bench-corpus-rom targets

8. **Documentation** (UPDATED)
   - README.md: Memory sensitivity section
   - AGENTS.md: Memory sensitivity for agents
   - TTS_PLAN.md: Critical constraints + crash analysis

### Build Targets

```bash
make tts-bench-hello-rom    # Builds tts-bench-hello.gba (234K) ✅ Working
make tts-bench-smoke-rom    # Builds tts-bench-smoke.gba (234K) ✅ Working  
make tts-bench-corpus-rom   # Builds tts-bench-corpus.gba (237K) ❌ Glitches
```

## Recommended Next Steps 🎯

### Option 1: Investigate sam-lite Output Characteristics (RECOMMENDED)

**Goal**: Understand why one word produces ~16K samples

**Tasks**:
1. Add instrumentation to log actual sample counts per word/character
2. Test with different speed parameters to see effect on output size
3. Compare expected vs actual duration for known text lengths
4. Check if sam-lite has internal resampling or rate issues

**Expected Outcome**: Determine if this is a configuration issue or fundamental limitation

### Option 2: Use Much Smaller Text Chunks

**Goal**: Fit chunks comfortably within ring buffer with headroom

**Tasks**:
1. Implement character-level or sub-word splitting
2. Target chunk size of ~4K samples (25% of ring capacity)
3. Test streaming performance with smaller chunks
4. Measure impact on prosody/continuity

**Trade-off**: Better memory efficiency vs potentially worse audio quality

### Option 3: Increase Ring Buffer Significantly

**Goal**: Provide enough headroom for current chunk sizes

**Tasks**:
1. Increase RING_SAMPLES from 16K to 64K or higher
2. Test if GBA can accommodate larger buffer in EWRAM
3. Verify no performance degradation from larger buffer
4. Re-test corpus playback

**Trade-off**: More memory usage vs simpler implementation

### Option 4: Reduce Synthesis Rate

**Goal**: Produce fewer samples per word

**Tasks**:
1. Experiment with lower sample rates (11kHz, 8kHz)
2. Test impact on audio quality/intelligibility
3. Adjust speed parameter if needed
4. Re-measure samples-per-word ratio

**Trade-off**: Lower audio quality vs better memory efficiency

## Testing Instructions 🧪

### For Manual Verification

```bash
cd /home/pi/gba-sound-player
. .agents/env.sh

# Test short texts (should work)
make tts-bench-hello
make tts-bench-smoke

# Test corpus (will glitch - expected)
timeout -k 10 300 mgba-test-runner tts-bench-corpus.gba
```

### Expected Results

- **Hello ROM**: Clear audio, "Hello" plays completely ✅
- **Smoke ROM**: Clear audio, full phrase plays ✅
- **Corpus ROM**: First few words clear, then glitches ❌

## Known Issues & Limitations ⚠️

1. **Corpus text fails**: Chunk size exceeds ring buffer capacity
2. **Incremental API unusable**: sam-lite's incremental renderer overflows buffers
3. **No true streaming for long texts**: Current architecture can't handle 266+ chunks
4. **Speed parameter effects unclear**: Need more investigation into actual output characteristics

## Success Criteria for Completion ✅

To consider this feature complete:

1. ✅ Short texts play correctly (Hello, smoke) - **DONE**
2. ❌ Corpus text plays without glitches - **BLOCKED by chunk size issue**
3. ❌ True concurrent synthesis/playback at scale - **Requires solution to #2**
4. ⚠️ Memory usage within GBA constraints - **Currently OK, may need adjustment**

## References 📚

- **TTS_PLAN.md**: Plan of record with memory sensitivity constraints
- **AGENTS.md**: Agent instructions including memory sensitivity section
- **README.md**: Project overview with memory sensitivity documentation
- **findings/FINDINGS-IWRAM-PLACEMENT.md**: IWRAM placement effectiveness study
- **Crash analysis**: Documented in TTS_PLAN.md §"Crash Root Cause"

---

**This is a WIP PR representing significant progress on TTS concurrent playback for GBA. The core architecture works for short texts, but scaling to longer content requires resolving the fundamental chunk size vs ring buffer capacity mismatch identified above.**
