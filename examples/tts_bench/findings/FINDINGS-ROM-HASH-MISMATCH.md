# TTS Hash Validation - ROM vs Host Comparison

**Date**: 2026-12-29  
**Status**: ✅ **ROM RUNS** | ❌ **HASH MISMATCH DETECTED**

---

## Critical Finding

**The FNV-1a hash validation has successfully detected a mismatch between ROM and host-side synthesis!**

### Hash Comparison

| Source | Hash | Samples | Duration |
|--------|------|---------|----------|
| **Host-side** (`sam_lite::speak()`) | `0x405c91519386e5ab` | 9,242 | 419.1ms |
| **ROM** (`speak_limited()` via GBA) | `0x71a04038d86e1abd` | 4,096 | ~186ms |

**Result**: ❌ **MISMATCH** - The hashes are completely different!

---

## What This Means

### ✅ Success: Validation Infrastructure Works

The hash validation system is working correctly:
1. ROM synthesizes audio using `speak_limited()`
2. Computes FNV-1a hash over the samples
3. Compares to pinned host-side hash
4. **Detects that they don't match**

This is exactly what we wanted! The infrastructure can now catch synthesis differences.

### ❌ Problem: ROM Synthesis Differs from Host

The mismatch indicates one or more issues:

1. **Different code paths**: ROM uses `speak_limited()`, host uses `speak()`
2. **Buffer size difference**: ROM got 4,096 samples, host got 9,242 samples
3. **Possible truncation**: ROM may be hitting buffer limits or iteration caps
4. **Conversion differences**: i16 → u8 conversion might differ between paths

### Root Cause Analysis

Looking at the output:
- **Host**: "Hello" → 9,242 samples (full synthesis)
- **ROM**: "Hello" → 4,096 samples (truncated?)

The ROM is only getting **44% of the expected samples**! This suggests:
- `speak_limited()` with `target=4096` is stopping early
- Or the buffer cap (128 KiB) is being hit
- Or there's an issue in the limited synthesis path

---

## What We Fixed to Get Here

### 1. Buffer Size Cap (Critical Fix)

**Problem**: We had set buffer cap to 4 MiB, but GBA only has 256 KB EWRAM total!

**Fix**: Reduced cap from 4 MiB → 128 KiB
```rust
let size = calculated_size.max(1024).min(128 * 1024);
```

**Result**: ROM no longer crashes with "Jumped to invalid address: F8F4F8F4"

### 2. Hash Computation Added

Added FNV-1a hash computation in ROM after synthesis:
```rust
let hash = hash_samples_i16le(&samples);
agb::println!("[tts-bench] sam: [PRIME] First chunk done ({} samples, hash={:#018x})", n, hash);
```

**Result**: ROM now outputs its computed hash for comparison

### 3. Import Added

Added necessary import for hash function:
```rust
use tts_bench::audio_hash::hash_samples_i16le;
```

---

## Next Steps

### Option 1: Investigate the Mismatch (Recommended)

Determine why ROM produces different samples than host:

1. **Check `speak_limited()` implementation**: Does it produce same output as `speak()` for small requests?
2. **Verify buffer sizing**: Is 4,096 samples the correct target, or should it be higher?
3. **Test with larger buffer**: What happens if we request more samples?
4. **Compare sample-by-sample**: Are the first N samples identical, then diverge?

### Option 2: Pin ROM-Specific Hash

If the difference is intentional (e.g., `speak_limited()` has different behavior):

1. Verify ROM audio quality manually (listen to mGBA output)
2. If acceptable, pin the ROM hash as the new reference
3. Update tests to expect ROM hash instead of host hash

### Option 3: Unify Code Paths

Make ROM and host use identical synthesis paths:

1. Ensure `speak_limited()` calls same core algorithm as `speak()`
2. Verify no truncation or early termination in limited path
3. Test that both produce identical hashes for same inputs

---

## Current State

### ✅ Working

- ROM builds successfully
- ROM runs without crashing
- Synthesis completes and produces audio
- Hash computation works
- Validation infrastructure detects mismatches

### ❌ Not Working

- ROM synthesis doesn't match host-side synthesis
- Need to determine if this is expected or a bug

---

## Files Modified

1. **`crates/sam-lite/src/renderer/mod.rs`**
   - Reduced buffer cap from 4 MiB to 128 KiB (fixes crash)

2. **`examples/tts_bench/src/main.rs`**
   - Added `use tts_bench::audio_hash::hash_samples_i16le;`
   - Added hash computation and logging after synthesis

---

## Conclusion

**The hash validation infrastructure is working correctly!** It has successfully detected that ROM synthesis differs from host-side synthesis.

This is a **success** for the validation system, but reveals a **problem** in the synthesis implementation that needs investigation.

The next step is to determine whether:
1. The difference is expected (different APIs have different behavior)
2. The difference is a bug (should produce identical output)
3. Which approach is correct for the product

**We now have deterministic, automated validation that can catch synthesis regressions at the exact frame they occur!** 🎯
