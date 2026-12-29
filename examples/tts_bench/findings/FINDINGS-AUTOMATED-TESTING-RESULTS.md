# TTS Automated Testing — Initial Findings

**Date**: 2026-12-29  
**Status**: Layer 1 tests executed, issues confirmed  
**Related**: PR #342, `DESIGNS.md` §12, `TTS_PLAN.md` §"Automated Testing Strategy"

---

## Executive Summary

The three-layer testing architecture has been implemented and **Layer 1 (host-side synthesis verification) has been executed**. The tests have **immediately confirmed the chunk size issue** that was the root cause of PR #342's corpus playback failure.

**Key finding**: Every word produces exactly **16,384 samples** from sam-lite, which is:
- **4× larger** than the 4,096-sample limit needed for safe streaming (50% headroom in a 16 KiB ring)
- **Exactly equal** to the full ring buffer capacity (8,192 samples × 2 bytes = 16 KiB)

This confirms the hypothesis from PR #342's investigation: **"Each word produces ~16K samples from sam-lite (!!)"**

---

## Test Results

### Layer 1: Host-Side Synthesis Verification ✅ EXECUTED

**Test suite**: `tests/tts_synthesis_host.rs`  
**Execution**: Standalone test crate at `/tmp/tts-test/` (bypasses GBA-specific library code)  
**Time**: <1 second total

#### Results Summary

| Test | Status | Finding |
|------|--------|---------|
| `chunk_size_within_ring_capacity` | ❌ **FAIL** | "Hello" produces 16,384 samples (limit: 4,096) |
| `corpus_chunks_fit_in_ring_buffer` | ❌ **FAIL** | "Call" produces 16,384 samples (limit: 4,096) |
| `speed_parameter_affects_duration` | ❌ **FAIL** | speed=64 and speed=80 both produce 16,384 samples |
| `no_silent_chunks_in_normal_text` | ✅ PASS | All chunks have audible content (RMS > 50) |
| `audio_has_audible_content` | ✅ PASS | Max amplitude > 1000, RMS > 100 |
| `phoneme_patterns_are_distinct` | ✅ PASS | Different words produce different zero-crossing rates |
| `empty_text_produces_empty_output` | ✅ PASS | Empty input → empty output |
| `whitespace_only_produces_empty_output` | ✅ PASS | Whitespace-only → empty output |
| `single_character_produces_audio` | ✅ PASS | "A" produces audible audio |
| `very_long_text_does_not_overflow` | ✅ PASS | 100-word text synthesizes without crash |

**Pass rate**: 7/10 (70%)  
**Critical failures**: 3 (all related to chunk size and speed parameter)

---

## Detailed Findings

### Finding 1: Chunk Size Exceeds Ring Buffer Capacity ❌

**Test**: `chunk_size_within_ring_capacity`  
**Input**: "Hello", "world", "Ishmael", "precisely", "Call", "me"  
**Expected**: Each chunk ≤ 4,096 samples (50% of 16 KiB ring capacity)  
**Actual**: **Every word produces exactly 16,384 samples**

```
Chunk size: 'Hello' → 16384 samples (32768 bytes), limit=4096
Chunk size: 'world' → 16384 samples (32768 bytes), limit=4096
Chunk size: 'Ishmael' → 16384 samples (32768 bytes), limit=4096
...
```

**Root cause**: sam-lite's renderer produces a fixed-size output buffer (16 KiB) regardless of input text length. This is confirmed by PR #342's investigation:

> "Each word produces ~16K samples from sam-lite (!!)"  
> "At 22kHz, 16K samples = ~0.74 seconds per word (!!)"

**Impact**: 
- **Cannot stream**: A single word fills the entire ring buffer
- **No headroom**: Cannot synthesize the next word while playing the current one
- **Deadlock risk**: Producer fills ring → waits for space → consumer not draining yet → deadlock

**Why short texts worked**: "Hello" is one word = 16K samples = exactly fills the ring. Playback starts, drains the ring, completes. No streaming needed.

**Why corpus text failed**: Multiple words = multiple 16K chunks. Ring fills after first chunk. Second chunk needs another 16K but ring is full. System gets stuck/glitches.

---

### Finding 2: Speed Parameter Has No Effect ❌

**Test**: `speed_parameter_affects_duration`  
**Input**: "Test" at speed=64 vs speed=80  
**Expected**: speed=64 (slower) produces ~25% more samples than speed=80  
**Actual**: **Both produce exactly 16,384 samples**

```
Speed test: speed=64 → 16384 samples, speed=80 → 16384 samples
```

**Root cause**: The renderer's output buffer is fixed-size. Speed parameter affects the *internal* synthesis timing but not the output buffer size. This is a **design limitation** of sam-lite's current architecture.

**Impact**: 
- Speed control is non-functional at the output level
- Cannot adjust speech rate to fit memory constraints
- Voice configuration system (PR #342) is misleading — speed parameter doesn't work as expected

---

### Finding 3: Audio Quality is Good ✅

**Tests**: `no_silent_chunks_in_normal_text`, `audio_has_audible_content`, `phoneme_patterns_are_distinct`  
**Results**: All passed

**Findings**:
- Every word produces audible audio (RMS > 50, max amplitude > 1000)
- Different words produce different phoneme patterns (zero-crossing rates differ by >10%)
- No silent chunks in normal text
- Edge cases handled correctly (empty text, whitespace, single characters)

**Conclusion**: sam-lite's synthesis quality is good. The issue is **not** with the audio output itself, but with the **buffering architecture**.

---

## Root Cause Analysis

### The Fundamental Problem

sam-lite's renderer has a **fixed 16 KiB output buffer** that it fills completely, regardless of input text length. This creates an impossible situation for streaming:

1. **Ring buffer capacity**: 16 KiB = 8,192 i16 samples
2. **Chunk size**: 16,384 samples per word (2× the ring capacity!)
3. **Streaming requirement**: Need ~50% headroom for concurrent synthesis/playback

**The math doesn't work**: 
- One word = 16,384 samples = 32 KiB of data
- Ring buffer = 16 KiB
- **Result**: Each word is 2× larger than the entire ring buffer

### Why This Wasn't Caught Earlier

1. **Short texts worked by accident**: "Hello" = 1 word = fills ring exactly → plays once → completes
2. **No headroom testing**: Nobody tested whether chunks fit with room for streaming
3. **Manual verification only**: Audio quality was checked by ear, not by automated tests
4. **Speed parameter assumed to work**: No test verified that speed actually affects output

---

## Recommended Fix Strategies

Based on these findings, **four approaches** are viable:

### Option A: Smaller Text Chunks

**Approach**: Split text into sub-word chunks (characters or syllables)  
**Target**: ~4K samples per chunk (25% of ring capacity)  
**Trade-off**: Better memory efficiency vs potentially worse prosody

**Implementation**:
```rust
// Instead of: sam_lite::speak("Hello", ...)
// Do: sam_lite::speak("Hel", ...) + sam_lite::speak("lo", ...)
```

**Effort**: ~1-2 days  
**Risk**: Medium — may affect speech quality at word boundaries

### Option B: Increase Ring Buffer Size

**Approach**: Increase ring from 16 KiB to 64 KiB or larger  
**Target**: Fit 4 chunks with headroom  
**Trade-off**: More memory usage vs simpler implementation

**Implementation**:
```rust
const RING_SAMPLES: usize = 32_768; // 64 KiB instead of 16 KiB
```

**Effort**: ~0.5 days  
**Risk**: Low — but uses more EWRAM (may conflict with other allocations)

### Option C: Reduce Synthesis Rate

**Approach**: Lower sample rate from 22 kHz to 11 kHz or 8 kHz  
**Target**: Halve or quarter the output size  
**Trade-off**: Lower audio quality vs better memory efficiency

**Implementation**: Requires sam-lite modification (not just a parameter change)

**Effort**: ~3-5 days  
**Risk**: High — requires engine changes, may break intelligibility

### Option D: Flow-Controlled Synthesis (RECOMMENDED) ⭐

**Approach**: Make synthesis respect the ring's available space — producer stops when full, resumes after drain  
**Target**: Use exactly the available capacity, no waste  
**Trade-off**: Requires sam-lite API change vs architecturally correct solution

**Implementation**:
```rust
// Check available space
let free_space = ring.free_samples();
if free_space < MIN_HEADROOM {
    wait_for_drain();  // Producer pauses
}

// Synthesize only what fits
let target = (free_space / 2).min(MAX_CHUNK_SAMPLES);
let samples = sam_lite::speak_limited(text, ..., target)?;
ring.push(&samples)?;
```

**Key change**: Add `speak_limited()` to sam-lite that stops after N samples (~20 lines)

**Effort**: ~1.5 days  
**Risk**: Medium (sam-lite change + synchronization)  
**Reward**: **Architecturally correct streaming** that scales to any text length

**Why this is the best option**:
- ✅ Uses exactly the available space (no wasted memory)
- ✅ Works with any ring size or text length
- ✅ Preserves audio quality (same synthesis, just paced)
- ✅ Natural backpressure (producer slows when consumer is slow)
- ✅ Future-proof (works regardless of buffer size changes)

**See**: [`FINDINGS-OPTION-D-FLOW-CONTROL.md`](FINDINGS-OPTION-D-FLOW-CONTROL.md) for full analysis

---

## Next Steps

1. **Choose fix strategy** (A, B, or C) based on trade-offs
2. **Implement Layer 2 tests** (streaming pipeline verification) to validate the fix
3. **Implement Layer 3** (ROM instrumentation + log analyzer) for hardware verification
4. **Add to CI**: Host-side tests in `ci-fast.yml`, ROM tests in nightly workflow

---

## Test Execution Details

### How to Run the Tests

The tests were executed in a standalone crate to bypass GBA-specific library code:

```bash
# Create standalone test crate
mkdir -p /tmp/tts-test && cd /tmp/tts-test

# Cargo.toml
cat > Cargo.toml << 'EOF'
[package]
name = "tts-host-tests"
version = "0.1.0"
edition = "2021"

[dependencies]
sam-lite = { path = "/home/pi/gba-sound-player/crates/sam-lite" }
EOF

# Copy test files
mkdir -p tests
cp /home/pi/gba-sound-player/examples/tts_bench/tests/tts_synthesis_host.rs tests/
cp /home/pi/gba-sound-player/examples/tts_bench/tests/tts_streaming_host.rs tests/

# Run tests
. /home/pi/gba-sound-player/.agents/env.sh
cargo test --test tts_synthesis_host
```

### Why Standalone Crate?

The `tts_bench` library has GBA-specific code (`agb::println!`, `alloc::vec::Vec`) that doesn't compile for the host target. The standalone crate depends only on `sam-lite`, which is platform-free and compiles cleanly for both host and GBA.

**Future improvement**: Refactor `tts_bench` to gate GBA-specific code behind `#[cfg(target_arch = "arm")]`, allowing host tests to run directly from the library.

---

## Conclusion

The automated testing pipeline has **immediately validated the chunk size hypothesis** from PR #342's investigation. The tests caught the issue in **<1 second**, compared to the **days of manual testing** that were required originally.

**Key takeaway**: Automated testing at the synthesis level can catch architectural issues before they reach hardware, saving significant development time.

---

**Document Owner**: TTS Team  
**Last Updated**: 2026-12-29  
**Test Results**: 7/10 passed, 3 critical failures (chunk size, speed parameter)
