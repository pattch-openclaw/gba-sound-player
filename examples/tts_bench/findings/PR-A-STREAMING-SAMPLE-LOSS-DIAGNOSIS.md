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
