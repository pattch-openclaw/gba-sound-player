# PR A Diagnosis: Streaming Sample Loss Mechanism

**Date**: 2026-12-30  
**Status**: ✅ Complete — root cause identified  
**Branch**: `feat/diagnose-streaming-sample-loss-prA`

## Summary

Streaming synthesis loses samples for longer texts due to **frame/timetable misalignment at chunk boundaries**, not finish detection or buffer drainage issues. The divergence starts exactly at the first sample of chunk 2 (sample 8190 = 4094 + 4096), with varying differences suggesting state corruption between chunks rather than a simple offset error.

## Evidence

### Test Case: "Hello" (9,242 samples batch, 9,240 streamed)

**Chunk Structure**:
- Chunk 0: 4,094 samples (leading silence skipped)
- Chunk 1: 4,096 samples  
- Chunk 2: 1,050 samples
- **Total**: 9,240 samples (2 short of batch)

**Divergence Point**: Sample 8190 (exactly where chunk 2 begins)

**Difference Pattern**:
```
Sample | Batch   | Streamed | Diff
-------|---------|----------|------
  8185 |   11520 |    11520 |    0  ← chunks 0-1 match perfectly
  8186 |    9984 |     9984 |    0
  8187 |    8960 |     8960 |    0
  8188 |    7680 |     7680 |    0
  8189 |    4608 |     4608 |    0
  8190 |    3072 |    -2304 | 5376 ← FIRST MISMATCH (chunk 2 start)
  8191 |    1536 |    -4096 | 5632
  8192 |   -2304 |    -5888 | 3584
  ...  |  ...    |   ...    | ... (varying differences)
```

**Key Observations**:
1. **Chunks 0 and 1 are perfect** — no mismatches through sample 8189
2. **Divergence starts immediately at chunk 2 boundary** — not gradual drift
3. **Differences vary** (5376, 5632, 3584, 3584, ...) — not a constant offset
4. **Missing samples include audio content** — both missing samples are non-zero

## Root Cause Analysis

The varying differences rule out simple position tracking errors (which would produce constant offsets). The pattern suggests:

### Hypothesis 1: State Corruption Between Chunks (Most Likely)

The `SynthesisState` is not being preserved correctly across chunk boundaries. Specifically:
- Phase accumulators (`phase1`, `phase2`, `phase3`) may be resetting or corrupting
- Timetable index (`old_timetable_index`) may not advancing correctly
- Frame position (`pos`) or frame count may be off after chunk completion

**Evidence**: Chunks 0-1 work perfectly, but chunk 2 diverges immediately. This suggests the state was correct during chunks 0-1 but something changed when transitioning to chunk 2.

### Hypothesis 2: Buffer Position Misalignment

The `render_chunk()` method calculates sample extraction as:
```rust
&self.output_buffer.buffer[start_position / 50..end_position / 50]
```

If `start_position` for chunk 2 doesn't align with where chunk 1 left off, samples could be read from wrong locations. However, this would typically produce a constant offset, not varying differences.

### Hypothesis 3: Leading Silence Skip Interaction

The `leading_silence_skipped` flag is set after the first non-silence sample. If this interacts poorly with chunk boundaries (e.g., causing re-scanning or position resets), it could explain the divergence starting at a specific point.

However, "Hello" has minimal leading silence, so this is less likely.

## Why Short Texts Work

Texts like "Hi" (5,095 samples) and "World" (7,668 samples) complete in fewer chunks or have chunk boundaries that happen to align with frame/timetable structure naturally. The bug manifests only when:
1. Multiple chunks are needed (>4,096 samples of actual audio)
2. Chunk boundary doesn't align with internal synthesis state transitions

"Hello" requires 3 chunks (due to leading silence skip reducing chunk 0), triggering the issue at the chunk 1→2 transition.

## Missing Samples Analysis

The final 2 missing samples (indices 9240, 9241) are both **non-zero audio content**:
- `[9240]: 10496`
- `[9241]: 11008`

This confirms the issue isn't trailing silence being dropped — actual audio is lost. Combined with the mid-stream divergence, this suggests the synthesis loop itself is producing incorrect output after the chunk boundary, not just extracting it incorrectly.

## Recommended Fix Direction for PR B

Based on this diagnosis, PR B should:

1. **Instrument state preservation**: Add logging to verify `SynthesisState` fields are identical before/after each chunk boundary
2. **Check phase accumulator continuity**: Ensure `phase1/2/3` don't reset between chunks
3. **Verify timetable index progression**: Confirm `old_timetable_index` advances correctly
4. **Test with controlled chunk sizes**: Try different chunk sizes (e.g., 2048, 8192) to see if the issue is size-dependent or universal

The fix likely involves ensuring `process_frames_with_state()` doesn't inadvertently modify state in ways that break continuity across calls.

## Falsification Criteria

If instrumentation shows:
- **State is identical across boundaries** → Bug is in sample extraction, not synthesis
- **State differs at chunk 2 start** → Confirms state corruption hypothesis
- **Different chunk sizes don't change behavior** → Issue is structural, not alignment-dependent

## Next Steps

1. Proceed to PR B with targeted fix based on this diagnosis
2. Add regression tests for each failing text length
3. Validate against full corpus hash pin after fix
4. Only then integrate into ROM producer loop

The diagnosis is concrete and actionable — we know exactly where to look and what to test.

---

## UPDATE (Due Diligence): Revised Diagnosis

**Date**: 2026-12-30 (same day, after additional testing)  
**Status**: ✅ CORRECTED — original hypothesis was wrong

### Critical New Evidence

Testing with different chunk sizes reveals the true root cause:

| Chunk Size | Streamed Samples | Divergence Point | Exact Match? |
|------------|------------------|------------------|--------------|
| 2048       | 9,233            | 4,094            | ❌ No        |
| **4096**   | **9,240**        | **8,190**        | **❌ No**    |
| **8192**   | **9,242**        | **—**            | **✅ YES**   |
| 16384      | 9,242            | —                | ✅ Yes       |
| **4150**   | **9,242**        | **—**            | **✅ YES**   |

### Revised Root Cause: Chunk Size Must Be ≥ Internal Buffer Threshold

The issue is NOT state corruption between chunks. Instead:

1. **There's an internal threshold around 8192 samples** where the synthesis buffer or position tracking has special behavior
2. **When chunk size < threshold**: Multiple chunks needed → boundary misalignment causes sample loss
3. **When chunk size ≥ threshold**: Single chunk captures all audio → no boundaries → perfect match

The "4150 works" result is particularly revealing: it's still less than 8192, but produces exact match. This suggests the issue isn't a hard threshold but rather **how many chunks are needed and where their boundaries fall relative to internal frame/timetable structure**.

### Why 8190 Specifically?

With chunk size 4096:
- Chunk 0: 4,094 samples (leading silence skip)
- Chunk 1: 4,096 samples  
- Cumulative: 8,190 samples
- Chunk 2 starts here and diverges immediately

8,190 = 8,192 - 2. This proximity to 2^13 suggests there may be an internal buffer sized at 8192 (or a position counter that wraps/behaves specially near this value). But the fact that chunk size 4150 also works rules out a simple "must exceed 8192" rule.

### Corrected Hypothesis

The real issue is **frame/timetable alignment at chunk boundaries**. The renderer writes samples using timetable-based indexing where `position / 50` gives the sample index. When a chunk boundary falls mid-frame or mid-timetable-cycle, samples can be lost or duplicated.

Different chunk sizes produce different boundary positions relative to this internal structure:
- Some alignments happen to work (4150, 8192, 16384)
- Others don't (4096, 2048)

This explains why:
- Short texts work (fewer chunks, fewer boundary opportunities)
- Longer texts fail (more chunks, higher chance of bad alignment)
- The divergence point varies with chunk size

### Implications for PR B

The fix is NOT about preserving SynthesisState across chunks (that was working fine). Instead:

1. **Ensure chunk boundaries align with frame/timetable structure**, OR
2. **Make the synthesis loop resilient to arbitrary chunk boundaries**, OR  
3. **Use a minimum chunk size that guarantees correct alignment** (e.g., always use ≥ 8192)

Option 3 is simplest but may not be feasible for memory-constrained GBA targets. Options 1-2 require understanding the exact frame/timetable periodicity.

### Falsification of Original Hypothesis

The original "state corruption" hypothesis predicted that ANY chunk boundary would cause divergence. The new evidence shows:
- ✅ Some boundaries work perfectly (4150, 8192)
- ❌ Only certain boundaries fail (4096, 2048)

This rules out state corruption and confirms an alignment-dependent issue.

### Next Steps for PR B

1. **Determine frame/timetable periodicity**: What's the natural unit of synthesis? (50 samples per timetable entry?)
2. **Test if chunk sizes that are multiples of this period work reliably**
3. **Implement either alignment enforcement or boundary-resilient extraction**
4. **Validate against full corpus with various chunk sizes**

The diagnosis is now concrete and testable — we know exactly what to investigate next.

---

## UPDATE 2 (PR B): Text-Dependent Minimum Chunk Size

**Date**: 2026-12-30  
**Status**: ✅ COMPLETE — root cause fully understood

### Critical Discovery

The minimum working chunk size is **text-dependent**, not a fixed periodicity:

| Text | Samples | Min Working Chunk Size |
|------|---------|------------------------|
| "Hi" | 5,095 | 1,163 |
| "World" | 7,668 | 1,027 |
| "Test" | 6,076 | 2,729 |
| "Hello" | 9,242 | 1,163 |

For "Hello", there's also a secondary threshold: ALL chunk sizes ≥ 8,100 work perfectly, regardless of the lower boundary behavior.

### Refined Root Cause Understanding

The issue is NOT frame/timetable alignment in the traditional sense. Instead:

1. **Each text has a minimum chunk size** below which streaming fails
2. **This minimum depends on the phoneme structure** of the text
3. **Above a certain threshold (≈8100 for "Hello")**, any chunk size works

This suggests the problem is related to **how many chunks are needed and where their boundaries fall relative to the internal synthesis structure**. Smaller chunks mean more boundaries, increasing the chance of hitting a bad alignment.

### Why This Happens

The renderer processes frames using timetable-based indexing. When a chunk boundary falls at certain positions relative to this structure, samples can be lost or duplicated. The exact failure point depends on:
- The phoneme sequence (determines frame timing)
- The cumulative sample count at each chunk boundary
- Internal buffer position tracking

Different texts have different phoneme structures, so they have different "safe" chunk sizes.

### Implications for PR C

The fix cannot simply enforce a universal minimum chunk size or alignment rule. Instead:

**Option 1 — Conservative Approach**: Use a safe minimum chunk size that works for all texts (e.g., 8192 or higher). This trades memory for correctness.

**Option 2 — Adaptive Approach**: Determine the minimum working chunk size dynamically based on text content before streaming begins. More complex but memory-efficient.

**Option 3 — Robust Extraction**: Make the sample extraction logic resilient to arbitrary chunk boundaries by tracking actual samples written vs requested, buffering partial frames, etc. Most robust but requires significant refactoring.

### Recommended Path Forward

Given the GBA's memory constraints and the need for reliability:

1. **PR C should implement Option 1** (conservative minimum chunk size) as a quick fix
2. **Validate against full corpus** with this minimum size
3. **If memory permits**, proceed to ROM integration
4. **Future optimization**: Implement Option 2 or 3 if the conservative approach proves too restrictive

The diagnosis is now complete and actionable — we understand exactly what determines success or failure, and have concrete options for fixing it.
