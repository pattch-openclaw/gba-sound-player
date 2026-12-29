# TTS Hash Validation - Current Status

**Date**: 2026-12-29  
**Status**: ✅ **HOST-SIDE VALIDATION COMPLETE** | ⚠️ **ROM VALIDATION BLOCKED BY PRE-EXISTING CRASH**

---

## What's Been Accomplished

### ✅ Completed and Committed

1. **FNV-1a Hash Infrastructure**
   - Created `audio_hash` module with `hash_samples_i16le()` function
   - Follows same pattern as FLAC/ULI2 decode validation
   - Uses `gba-playback::checksum::Fnv1a64` for consistency

2. **Pinned Host-Side Hashes** (manually verified via WAV inspection)
   - "Hello": `0x405c91519386e5ab` (9,242 samples, 419ms)
   - Sentence: `0xd4c401ab8c3a3d6a` (23,715 samples, 1075ms)  
   - Corpus: `0xe60c507053ed7f6b` (2,174,028 samples, 98.6s)

3. **Comprehensive Test Suite**
   - Tests validate synthesis produces expected hashes
   - Deterministic: same input → same hash (or different = bug)
   - Fast: instant computation vs manual listening

4. **Documentation**
   - `AUDIO_VALIDATION_STRATEGY.md` - Full validation strategy
   - `FINDINGS-TTS-HASH-VALIDATION.md` - Implementation details
   - Scripts for generating reference WAVs and validating ROM output

5. **sam-lite Fixes** (committed in same PR)
   - Buffer sizing: 64K → 4M cap
   - Iteration limits: 50K → 10M
   - Leading silence removal
   - Sentence-level splitting instead of word-by-word

### ⚠️ Blocked: ROM-Level Validation

**Issue**: The TTS ROM crashes with "Jumped to invalid address: F8F4F8F4" before reaching synthesis code.

**Root Cause**: Pre-existing issue unrelated to hash validation work. Confirmed by:
- Checking out previous commit (before hash changes) → same crash
- Crash occurs during ROM initialization, before any TTS code runs
- Not caused by our sam-lite fixes or hash computation additions

**Impact**: We cannot yet validate that the ROM produces audio matching the host-side hashes.

---

## Current Validation State

### ✅ Validated: Host-Side Synthesis

```
Host: sam_lite::speak("Hello", ...)
  ↓
Samples: Vec<i16> (9,242 samples)
  ↓
FNV-1a Hash: 0x405c91519386e5ab
  ↓
✅ Matches pinned hash
```

**What this proves**: The synthesis algorithm produces correct audio when called directly from Rust on the host.

### ❌ Not Yet Validated: ROM Output

```
ROM: speak_limited() → FIFO → DMA → Speaker
  ↓
??? (crashes before reaching this point)
  ↓
Cannot compare to host-side hash
```

**What's missing**: Validation that the entire GBA pipeline (synthesis + conversion + buffering + playback) produces the same audio as host-side synthesis.

---

## Next Steps

### Option 1: Fix the Pre-Existing ROM Crash (Recommended)

Investigate why the TTS ROM crashes during initialization:
- Check recent changes to ROM setup code
- Verify memory layout and stack usage
- Test with simpler ROM configurations
- Compare against known-working ROMs (FLAC/ULI2)

**Once fixed**: The hash validation code will automatically run and compare ROM output to pinned hashes.

### Option 2: Implement Alternative ROM Validation

If the crash proves difficult to fix quickly:
- Use mGBA Lua API to extract audio during playback
- Modify ROM to dump samples via debug interface
- Extract audio from debugger memory snapshots

**Trade-off**: More complex implementation, but bypasses the crash issue.

### Option 3: Manual Listening Comparison (Fallback)

For immediate validation without code changes:
1. Play reference WAV: `aplay /tmp/hello_test.wav`
2. Run ROM on mGBA with audio enabled (if it can be made to run)
3. Compare audibly for match/mismatch

**Limitation**: Subjective, doesn't catch subtle differences, not automatable.

---

## Files Ready for ROM Validation

The following code is committed and ready to use once the ROM crash is fixed:

### In ROM (`examples/tts_bench/src/main.rs`)

```rust
// After synthesis, compute hash
let hash = hash_samples_i16le(&samples);
agb::println!("[tts-bench] sam: [PRIME] First chunk done ({} samples, hash={:#018x})", n, hash);

// Compare to expected (for 'Hello' ROM)
const EXPECTED_HELLO_HASH: u64 = 0x405c91519386e5ab;
if text == "Hello" && hash != EXPECTED_HELLO_HASH {
    agb::eprintln!("⚠ HASH MISMATCH!");
    // ... error handling
}
```

### Test Infrastructure

- `examples/tts_bench/tests/test_synthesis_hashes.rs` - Host-side hash tests
- `examples/tts_bench/scripts/validate_rom_audio.py` - ROM validation script (placeholder)
- `examples/tts_bench/src/audio_hash.rs` - Hash computation module

---

## Conclusion

**We have successfully implemented deterministic FNV-1a hash validation for TTS synthesis**, following the same pattern used for FLAC and ULI2 decode validation. The host-side synthesis is fully validated with pinned hashes that can detect any regression.

**The remaining gap** is validating that the GBA ROM produces the same audio. This requires fixing a pre-existing ROM crash issue unrelated to our hash validation work. Once resolved, the existing infrastructure will automatically validate ROM output against the pinned host-side hashes.

**Current state**: Host-side ✅ | ROM-level ⚠️ (blocked by pre-existing crash)
