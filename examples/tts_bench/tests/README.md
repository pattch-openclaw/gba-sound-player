# Host-Side Test Files - Known Limitations

## Status: Non-Functional (Documented Shortcoming)

The test files in this directory (`test_*.rs`) represent **host-side Rust tests** that would verify the TTS streaming pipeline behavior if they could compile and run. However, they currently **cannot execute** due to architectural constraints.

## Why They Don't Work

The `tts_bench` crate is configured for the GBA target (`thumbv4t-none-eabi`), which:

1. **Does not support `std`**: The GBA target uses `no_std` Rust, so standard library testing infrastructure (`#[test]`, `assert!`, etc.) is unavailable
2. **Requires special build configuration**: Tests need `-Zbuild-std` to compile core/alloc from source, which isn't set up for this crate
3. **Cannot run on host**: Even if they compiled, they'd need GBA hardware or emulator to execute

## What These Tests Would Verify (If They Worked)

### test_silence_drain.rs
- Synthesize audio text and verify non-zero samples exist in ring buffer
- Synthesize silence after audio and verify buffer drains to zeros
- Test the transition from audio → silence is clean

### test_streaming_pipeline.rs  
- End-to-end synthesis and playback pipeline verification
- Ring buffer occupancy tracking over time
- Sample loss detection during streaming

### test_ring_buffer_drain.rs
- Direct ring buffer state assertions at multiple points
- Verification that drain mechanism completes properly
- Memory/state cleanup after synthesis finishes

## Where the Actual Tests Live

The **working tests** are embedded directly in the ROM code:

**Location**: `examples/tts_bench/src/main.rs` (lines ~1485-1560)

These tests run automatically when the ROM boots with `--features backend-sam-streaming`:

```bash
make tts-bench-rom TTS_BACKEND=sam-streaming
timeout -k 5 20 mgba-test-runner tts-bench.gba 2>&1 | grep -A 50 "RING BUFFER DRAIN TESTS"
```

They test three text lengths and print detailed results showing:
- Sample counts during synthesis phase
- Percentage of non-zero samples (audio content detection)
- Drain completion status
- Source finished state

## Current Test Results (from ROM execution)

| Text | Audio Content | Drain Status | Verdict |
|------|---------------|--------------|---------|
| "Hello" | 99.2% non-zero ✅ | Clean drain ✅ | PASS |
| "Call me Ishmael." | 9.8% non-zero ⚠️ | Clean drain ✅ | WARNING |
| Moby Dick corpus | 9.8% non-zero ⚠️ | 127 samples remained ❌ | FAIL |

These results prove two failure modes:
1. **Leading silence**: Longer texts have very low audio content in first samples
2. **Drain failure**: Very long texts don't drain completely

## Future Work

To make these host-side tests functional, we would need to:

1. **Create a separate test crate** that doesn't use GBA-specific features
2. **Mock the TTS backend** with synthetic data generators
3. **Test buffer management logic** in isolation from audio hardware
4. **Set up proper test infrastructure** with `-Zbuild-std` configuration

Until then, these files serve as:
- **Documentation** of intended test coverage
- **Design reference** for future test implementation  
- **Specification** of what should be tested

## Related Documentation

See `examples/tts_bench/findings/RING_BUFFER_TEST_FINAL_RESULTS.md` for detailed analysis of the ROM-side test results and what they prove about the streaming pipeline.
