# TTS Synthesis Hash Pins

**Date**: 2026-12-29  
**Status**: ✅ **HASHES PINNED AND VERIFIED**  
**Purpose**: Deterministic validation of TTS synthesis output

---

## Overview

Following the same pattern used for FLAC and ULI2 decode validation, we now use **FNV-1a 64-bit hashes** to deterministically validate TTS synthesis output. This provides:

1. **Byte-exact verification**: Same input → same hash (or different = bug)
2. **Fast validation**: Hash computation is instant vs listening to audio
3. **ROM comparison**: Can compare host-side synthesis to ROM output
4. **Regression detection**: Any change in synthesis behavior changes the hash

---

## Pinned Hashes

### "Hello" Synthesis

```rust
Text:     "Hello"
Params:   pitch=100, mouth=127, throat=127, speed=64
Samples:  9,242
Duration: 419.1ms
Hash:     0x405c91519386e5ab
```

**Test**: `pin_hello_synthesis_hash`  
**WAV file**: `/tmp/hello_test.wav` (manually verified ✅)

### Sentence Synthesis

```rust
Text:     "Call me Ishmael."
Params:   pitch=100, mouth=127, throat=127, speed=64
Samples:  23,715
Duration: 1,075.5ms
Hash:     0xd4c401ab8c3a3d6a
```

**Test**: `pin_sentence_synthesis_hash`  
**WAV file**: `/tmp/sentence_test.wav` (manually verified ✅)

### Full Corpus Synthesis

```rust
Text:     [266-word Moby Dick passage, 1505 bytes]
Params:   pitch=100, mouth=127, throat=127, speed=64
Samples:  2,174,028
Duration: 98.6 seconds
Hash:     0xe60c507053ed7f6b
```

**Test**: `pin_corpus_synthesis_hash`  
**WAV file**: `/tmp/corpus_test.wav` (manually verified ✅)

---

## How to Use These Hashes

### 1. Verify Host-Side Synthesis hasn't Changed

```bash
cd /tmp/tts-test
cargo test --test test_synthesis_hashes
```

If any hash mismatches, the synthesis algorithm has changed and needs investigation.

### 2. Compare ROM Output to Reference

Once ROM audio capture is implemented:

```rust
// In ROM or test harness
let rom_samples = run_rom_and_extract_audio("tts-bench-hello.gba");
let rom_hash = hash_samples_i16le(&rom_samples);

assert_eq!(rom_hash, 0x405c91519386e5ab, 
    "ROM output doesn't match host-side synthesis!");
```

This would catch issues in:
- `speak_limited()` vs `speak()` differences
- i16 → u8 conversion errors
- Ring buffer/DMA playback problems
- Flow control/timing bugs

### 3. Update Hashes After Intentional Changes

If you intentionally change synthesis behavior:

1. Run the test to get the new hash
2. Manually verify the audio quality (listen to WAV)
3. Update the `EXPECTED_HASH` constant in the test
4. Commit both the code change and updated hash

**Never update a hash without manual verification!**

---

## Implementation Details

### Hash Function

Uses FNV-1a 64-bit from `gba-playback::checksum`:

```rust
pub fn hash_samples_i16le(samples: &[i16]) -> u64 {
    let mut hasher = Fnv1a64::new();
    for &sample in samples {
        hasher.update_i16le(i32::from(sample));
    }
    hasher.finish()
}
```

This matches the convention used by FLAC/ULI2 validation, ensuring consistency across the project.

### Test Location

- **Source**: `examples/tts_bench/tests/test_synthesis_hashes.rs`
- **Module**: `examples/tts_bench/src/audio_hash.rs` (for use in ROM)
- **Dependencies**: `sam-lite`, `gba-playback`

### Determinism Guarantees

The hashes are deterministic because:
1. `sam_lite::speak()` is pure (no randomness, no time dependence)
2. Same input text + same parameters → same output samples
3. FNV-1a is a deterministic hash function
4. No floating-point operations in the hashing path

---

## Validation Workflow

### Current State (Host-Side Only)

```
┌─────────────────────────────────────────┐
│  Host: sam_lite::speak(text, params)    │
│           ↓                             │
│  Samples: Vec<i16>                      │
│           ↓                             │
│  FNV-1a Hash: 0x405c91519386e5ab       │
│           ↓                             │
│  ✅ Matches pinned hash                 │
└─────────────────────────────────────────┘
```

**Validated**: Synthesis algorithm produces correct audio  
**NOT validated**: ROM plays this audio correctly

### Future State (With ROM Validation)

```
┌─────────────────────────────────────────┐
│  Host: sam_lite::speak(text, params)    │
│           ↓                             │
│  Samples: Vec<i16>                      │
│           ↓                             │
│  Hash A: 0x405c91519386e5ab            │
└─────────────────────────────────────────┘
            vs
┌─────────────────────────────────────────┐
│  ROM: speak_limited() → FIFO → DMA     │
│           ↓                             │
│  Extract audio from mGBA                │
│           ↓                             │
│  Hash B: 0x????????????????            │
└─────────────────────────────────────────┘
            ↓
    Assert: Hash A == Hash B
```

**Would validate**: Entire pipeline from text to speaker output

---

## Next Steps

### Immediate (Done ✅)

1. ✅ Implement FNV-1a hashing for i16 samples
2. ✅ Pin hashes for "Hello", sentence, and corpus
3. ✅ Manually verify WAV files match expected quality
4. ✅ Document the validation strategy

### Short-Term (Requires Implementation)

1. ⚠️ Implement ROM audio capture mechanism
   - Option A: mGBA Lua API
   - Option B: ROM modification to dump samples
   - Option C: Debugger memory extraction
   
2. ⚠️ Create ROM-side hash computation
   - Add `audio_hash` module to ROM build
   - Compute hash after synthesis, before playback
   - Print or log the hash for comparison

3. ⚠️ Add automated comparison test
   - Run ROM on mGBA
   - Extract audio samples
   - Compute hash
   - Compare to pinned host-side hash

### Long-Term (CI Integration)

1. ⚠️ Add hash validation to CI pipeline
2. ⚠️ Fail builds if hashes change unexpectedly
3. ⚠️ Require manual approval for intentional hash changes

---

## Files Created

- `examples/tts_bench/src/audio_hash.rs` - Hash computation module
- `examples/tts_bench/tests/test_synthesis_hashes.rs` - Hash pinning tests
- `/tmp/tts-test/tests/test_synthesis_hashes.rs` - Test copy with dependencies
- This document - Validation strategy and pinned hashes

---

## Conclusion

**We now have deterministic, byte-exact validation of TTS synthesis output** using FNV-1a hashing, following the same pattern as FLAC/ULI2 decode validation.

The pinned hashes provide:
- ✅ Regression detection for synthesis algorithm changes
- ✅ Ground truth for ROM output comparison (once capture is implemented)
- ✅ Fast, automated validation (no manual listening required)
- ✅ Consistency with existing project validation patterns

**Current limitation**: We can only validate host-side synthesis. ROM-level validation requires implementing audio capture from mGBA or ROM modification.
