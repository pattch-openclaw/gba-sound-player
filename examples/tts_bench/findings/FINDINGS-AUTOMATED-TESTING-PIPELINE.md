# TTS Automated Testing Pipeline — Summary

**Status**: Proposed  
**Date**: 2026-12-29  
**Related**: PR #342, `TTS_PLAN.md`, `DESIGNS.md` §12

---

## Problem

Current TTS development relies on manual audio verification:
1. Build ROM for different text fixtures ("Hello", smoke test, corpus)
2. Listen to mGBA output manually
3. Subjectively assess quality ("glitchy", "incomprehensible")

**This is slow, non-deterministic, and doesn't scale.** PR #342's chunk size vs ring buffer mismatch was discovered only after extensive manual testing.

---

## Solution: Three-Layer Testing Architecture

### Layer 1: Host-Side Synthesis Verification
**File**: `tests/tts_synthesis_host.rs`  
**Run**: `make tts-test-host` or `cargo test --test tts_synthesis_host`  
**Time**: <1 second per test

Verifies sam-lite produces correct audio **before** building a ROM:
- ✅ Deterministic hash pins (same input → same output)
- ✅ Word scaling tests (each word produces proportional samples)
- ✅ **Chunk size bounds**: Every chunk fits in ring buffer with 50% headroom (≤4096 samples)
- ✅ Speed parameter effects
- ✅ Audio quality metrics (RMS, max amplitude, zero-crossing rates)
- ✅ Edge cases (empty text, whitespace, single chars, long texts)

**Catches**: Synthesis bugs, speed parameter issues, buffer overflow risks

### Layer 2: Streaming Pipeline Verification
**File**: `tests/tts_streaming_host.rs`  
**Run**: `make tts-test-streaming` or `cargo test --test tts_streaming_host`  
**Time**: ~5 seconds per test

Verifies the producer/consumer loop without actual GBA hardware:
- ✅ Mock ring buffer simulation (16 KiB capacity)
- ✅ Deadlock detection with timeout
- ✅ Concurrent synthesis/playback tests
- ✅ Backpressure (ring full → producer waits)
- ✅ Stereo sync (L/R channels stay identical)
- ✅ Sample conversion correctness (`((i16 >> 8) + 128) as u8`)

**Catches**: Deadlocks, ring buffer overflows, L/R desync, chunk size mismatches

### Layer 3: ROM-Level Audio Verification (Planned)
**Approach**: Instrumented ROM + automated log analysis  
**Run**: `make tts-bench-corpus-rom-test`  
**Time**: ~2-5 minutes

Verifies actual GBA ROM output using mGBA's logging:
1. **ROM instrumentation**: Add comprehensive logging to `main.rs`
   - Per-chunk synthesis: text, sample count, FNV-1a hash
   - Ring state after each chunk: ready/free/occupancy%
   - ISR reports every 10 chunks: served count, total samples

2. **Log analyzer**: `scripts/tts_analyze_rom_log.py`
   - Parse mGBA output for `[tts-audio]` and `[tts-irq]` markers
   - Verify: all chunks fit in ring, no overflow, ISR draining (no deadlock), deterministic hashes

3. **Make target**: `make tts-bench-corpus-rom-test`
   - Build corpus ROM
   - Run with timeout, capture log
   - Analyze log automatically

**Catches**: Real hardware issues, ISR problems, timing bugs, memory corruption

---

## Why This Works

1. **Deterministic**: Same input → same output, verified by hash pins
2. **Fast**: Host-side tests run in <1 second; only ROM tests are slow
3. **Comprehensive**: Tests synthesis, streaming, and hardware layers separately
4. **Actionable**: Failures point to specific issues (chunk size, deadlock, overflow)
5. **Scalable**: Add new test cases without manual audio review

---

## Expected Impact on PR #342

Host-side tests will **immediately catch** the chunk size issue:
```
❌ FAIL: word 'Ishmael' produces 16,384 samples; ring capacity is 8192 (need ≤4096)
```

This would have been discovered **before** building any ROM, saving days of manual testing.

---

## Implementation Status

- ✅ Layer 1: `tests/tts_synthesis_host.rs` (created)
- ✅ Layer 2: `tests/tts_streaming_host.rs` (created)
- ⏳ Layer 3: ROM instrumentation + log analyzer (next step)

---

## Next Steps

1. **Run Layer 1 tests** against current code to validate chunk size hypothesis
2. **Decide on fix strategy** based on test results:
   - Option A: Smaller text chunks (character-level or sub-word splitting)
   - Option B: Increase ring buffer size (16 KiB → 32 KiB or larger)
   - Option C: Reduce synthesis rate (lower sample rate)
3. **Implement Layer 3** (ROM instrumentation + log analyzer) for hardware verification
4. **Add to CI**: Host-side tests in `ci-fast.yml`, ROM tests in nightly workflow

---

## Documentation

Full design details: [`DESIGNS.md`](DESIGNS.md) §12 "Automated Testing Architecture"  
Plan integration: [`TTS_PLAN.md`](TTS_PLAN.md) §"Automated Testing Strategy"

---

**Document Owner**: TTS Team  
**Last Updated**: 2026-12-29
