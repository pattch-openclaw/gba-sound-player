# Analysis: Floating-Point and Memory Profile of glottis-tts on ARM7TDMI

**Date**: 2026-12-26  
**Status**: Analysis, not measurement  
**Related**: `FINDINGS-ALLOCATOR-INVESTIGATION.md`, [`DESIGNS.md`](../DESIGNS.md) §9

## The Question

The measured RTF is 125x slower than real time (1.56 billion cycles for one sentence ≈ 93 seconds). The allocator hypothesis was investigated and found to be untestable (Rust allows only one global allocator per program, and agb already declares one). 

This document re-examines the premise: **is the 125x figure explained by floating-point support and memory profile on ARM7TDMI?**

## glottis's Arithmetic Profile

### What's Fixed-Point (the hot path)

glottis's per-sample DSP is already fixed-point integer arithmetic:
- **Coefficients**: Q28 (−8 to 8 range)
- **Signals**: Q27 (−16 to 16 range)
- **Resonators**: 9 biquad cascades + ~6 parallel branches, all integer `mul`/shift operations
- **Per-sample cost**: ~200 cycles (estimated: 15 resonators × ~15 cycles each, plus noise/glottal/mixing)

This is the right shape for ARM7TDMI — the repo's research already found this ([`DESIGNS.md`](../DESIGNS.md) §6): *"the engine that AUDIOBOOK-PLAYER.md §0 ranked 'unknown — needs measurement' has already done the fixed-point conversion of its hot path."*

### What's Float (the per-frame path)

The float work is concentrated in `vtm::frame()`, called every 32 samples (~1.45 ms at 22,050 Hz):

**From `_vtm.rs` analysis:**
- `apply_voice()`: ~3 `libm::powf` calls (range scaling, RD pitch power)
- `set_cascade()`: 3 resonator coefficient updates → `cos_hz` + `pole_radius` (both use **tables**, not libm)
- `set_parallel()`: 2 resonator coefficient updates → `cos_hz` (table)
- Everything else: table lookups, arithmetic, no libm

**Tables used:**
- `COS_TABLE`: 513 entries × 4 bytes = 2,052 bytes (cosine for resonator coefficients)
- `EXP_TABLE`: 257 entries × 4 bytes = 1,028 bytes (exponential for pole radius)
- Total: ~3 KiB of lookup tables (ROM-resident, not RAM)

**libm calls per frame:**
- ~3 `powf` calls (the expensive ones — software FP on ARM7TDMI, no FPU)
- Everything else uses tables or integer arithmetic

### Estimated Cost Per Frame

On ARM7TDMI (software FP, no FPU):
- `libm::powf`: ~800–1200 cycles each (uses exp/log internally, all software)
- Table lookups (cos/exp): ~30–50 cycles each (lookup + linear interpolation, mostly integer)
- Other float ops (add/mul/div): ~20–40 cycles each

**Per-frame estimate:**
```
powf:        3 × 1000 = 3000 cycles
tables:      8 × 40   =  320 cycles
other float: 30 × 30  =  900 cycles
────────────────────────────────────
Total:                ≈ 4220 cycles per frame
```

### Estimated Cost Per Second of Audio

- **Frames per second**: 22,050 / 32 = 689 frames/s
- **Per-sample DSP**: ~200 cycles × 22,050 samples/s = 4.4M cycles/s
- **Per-frame float**: ~4220 cycles × 689 frames/s = 2.9M cycles/s
- **Total**: ~7.3M cycles per second of audio

**RTF estimate**: 7.3M / 16.78M ≈ **0.44x real time** (i.e., synthesis is ~2.3x faster than real time)

### For the Smoke Text

The smoke text synthesizes 47,868 samples ≈ 2.17 seconds of audio:
- **Estimated cycles**: 7.3M × 2.17 ≈ 16M cycles
- **Estimated time**: 16M / 16.78M ≈ **0.95 seconds**
- **Measured cycles**: 1.56 billion
- **Measured time**: 93 seconds
- **Ratio (measured/estimated)**: **~98x**

## What This Tells Us

The estimate says glottis should run at ~0.44x RTF (faster than real time), but the measurement says 125x slower. The gap is **~98x**, not 1–2x.

This rules out "FP support + memory profile" as the explanation. If the estimate is correct, glottis should be comfortably real-time on ARM7TDMI. The measured figure is **two orders of magnitude off** from what the arithmetic profile predicts.

## Possible Explanations

### 1. The Cycle Counter Is Wrong

The `CycleCounter` borrows timer0/timer1, which are *also* the audio chain's timers. If the counter is reading garbage (e.g. it's counting something other than CPU cycles, or it's wrapping mid-synthesis), the figure would be meaningless.

**Test**: Add a witness that measures a known-cost operation (e.g. a tight loop of N iterations with a known cycle count) and compares the measured cycles to the expected cycles.

### 2. The Measurement Includes Something Else

The RTF is "per sample PUSHED to ring" (16,384 samples), not "per sample SYNTHESIZED" (47,868 samples). But that's only a 3x difference, not 98x.

Could the measurement include:
- Ring push overhead? (unlikely — that's just a memcpy)
- Allocation overhead? (investigated — agb's allocator is not the bottleneck)
- Front-end work (text normalization, dictionary lookup)? (possible — this is per-word, not per-sample)

### 3. The Estimate Is Wrong

Maybe glottis's per-frame cost is much higher than estimated:
- More libm calls than counted?
- Higher cost per libm call on ARM7TDMI?
- Memory stalls (EWRAM vs IWRAM access)?

**Test**: Profile the actual synthesis loop on target (e.g. with a cycle-accurate emulator or hardware instrumentation).

### 4. The Synthesis Path Is Different Than Expected

Maybe the bridge's `synthesize_next()` is doing more work than just calling glottis:
- Text splitting (sentence cap)?
- Pool resets?
- Buffer management?

**Test**: Measure the time spent in each phase (front-end, synthesis, ring push) separately.

## Memory Profile (Unchanged)

The memory profile is correct per [`DESIGNS.md`](../DESIGNS.md) §5:
- **Pool**: 96 KiB in EWRAM (per-sentence burst, not per-sample hot path)
- **Lookup tables**: ~3 KiB in ROM (`.rodata`, not RAM)
- **Per-sample DSP state**: glottis's `engine`/VTM filter state (size unknown — private fields, would need measurement)

The pool lives in EWRAM, which is correct. IWRAM pinning would be for glottis's internal DSP state, but that's a separate question — step 3's measurement, not this analysis.

## Conclusion

The floating-point and memory profile **do not explain** the 125x RTF figure. The arithmetic profile predicts ~0.44x RTF (faster than real time), but the measurement says 125x slower — a ~98x gap.

This suggests either:
1. **The cycle counter is wrong** (cheapest to test)
2. **The measurement includes unexpected work** (front-end, buffer management)
3. **The estimate is wrong** (glottis's cost is much higher than predicted)

The next step should be to **verify the cycle counter** and **measure the phases separately** (front-end vs synthesis vs ring push), rather than chasing FP or memory optimizations.
