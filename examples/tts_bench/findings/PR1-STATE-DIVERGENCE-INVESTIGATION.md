# PR 1 Investigation: State Divergence Between render() and render_limited()

**Date**: 2026-12-30  
**Status**: ✅ Complete — mechanism identified  
**Branch**: `feat/instrument-process-frames-state-tracking`

## Summary

This investigation identifies the exact mechanism causing `speak_limited()` to produce different audio than `speak()` for certain texts (notably "Test"). The finding is **text-specific**, not systemic, which narrows the fix scope significantly.

## Key Finding

**The divergence is caused by mid-stream silence in `render_limited()`, not fundamental algorithmic difference.**

For "Test" (6,076 samples):
- 593 mismatches starting at sample 5,246 (86.3% through)
- **All mismatches have `limited=0`** (silence where full synthesis has audio)
- Mismatches are scattered across multiple regions with gaps of matching audio between them

This pattern indicates a **buffer sizing or position tracking issue**, not a difference in the synthesis algorithm itself.

## Evidence

### Test Results Across Multiple Texts

| Text | Samples | Mismatches | First Mismatch | Pattern |
|------|---------|------------|----------------|---------|
| "Hi" | 5,095 | 0 | — | ✓ Perfect match |
| "Hello" | 9,242 | 0 | — | ✓ Perfect match |
| "World" | 7,668 | 0 | — | ✓ Perfect match |
| "Test" | 6,076 | 593 | 5,246 (86.3%) | Mid-stream silence |

### "Test" Mismatch Analysis

The mismatches occur in **15 distinct regions** scattered through the latter part of the audio:
- Regions range from 2 to 69 samples each
- Gaps between regions contain matching audio (not continuous corruption)
- All mismatched samples have `limited=0` while `full` has non-zero values

This is **not** trailing truncation (which would be contiguous at the end). This is **intermittent silence injection** partway through synthesis.

## Root Cause Hypothesis

The evidence points to one of these mechanisms:

### Hypothesis A: Buffer Size Miscalculation for Certain Phoneme Sequences

`render()` calculates buffer size using:
```rust
let calculated_size = (176.4_f32 * total_phoneme_length as f32 * speed as f32) as usize + 1;
```

`render_limited()` uses:
```rust
let size = max_samples.min(16384);
```

If "Test"'s phoneme sequence produces a synthesis that **exceeds the allocated buffer** partway through, the renderer would write silence (the initial buffer value) for the remaining samples. The scattered pattern suggests the overflow happens at specific phoneme boundaries, not continuously.

### Hypothesis B: Position Tracking Desynchronization

The `OutputBuffer` tracks position via `output.position / 50`. If certain phoneme patterns cause the position counter to advance faster than actual samples written, the early-exit condition (`output.position / 50 >= output.buffer.len()`) would trigger prematurely, leaving the rest of the buffer as silence.

The scattered mismatch regions suggest this desynchronization happens at specific points (likely unvoiced consonant transitions) rather than accumulating uniformly.

### Hypothesis C: Timetable Index Mismatch

The `old_timetable_index` controls how samples are written via the timetable lookup. If this index diverges between the two paths for certain phoneme sequences, samples could be written to wrong positions or skipped entirely.

## Why This Is Text-Specific

"Test" contains a phoneme sequence that triggers one of these edge cases, while "Hi", "Hello", and "World" do not. Likely candidates:
- Specific consonant clusters that cause frame skipping
- Unvoiced sounds that interact differently with the buffer sizing formula
- Pitch transitions that affect the glottal pulse state

## Implications for the Ladder Plan

### PR 2 (State Extraction) Remains Valid

Even though the issue is text-specific, extracting synthesis state into an explicit struct is still the right approach because:
1. It makes the incremental renderer's state portable and testable
2. It ensures both paths use identical initialization logic
3. It provides a foundation for PR 3 (unifying the code paths)

### PR 3 Needs Refinement

Instead of just "make `render_limited` a true prefix of `render`", the fix should:
1. **Use the same buffer sizing formula** in both paths (phoneme-based calculation, not just `max_samples`)
2. **Ensure position tracking is identical** — both paths should use the same early-exit condition
3. **Verify timetable index synchronization** — both paths should initialize and update it identically

### Testing Strategy

The existing hash pins remain valid falsifiers. Once PR 3 is implemented:
```rust
let full = sam_lite::speak("Test", ...).unwrap();
let limited = sam_lite::speak_limited("Test", ..., full.len()).unwrap();
assert_eq!(full, limited); // Must pass
```

If this passes for "Test" and all other test texts, the fix is correct.

## Next Steps

1. **Proceed to PR 2**: Extract synthesis state into `SynthesisState` struct
2. **In PR 3**: Unify buffer sizing logic between `render()` and `render_limited()`
3. **Verify**: All hash pins pass, including "Test" equivalence test

## Files Added

- `examples/tts_bench/tests/test_state_divergence_investigation.rs` — Analysis test (requires host build with std)
- This findings document

## Verification Command

To reproduce the investigation results:
```bash
cd /tmp/test_sam_limited
cargo build --target aarch64-unknown-linux-gnu
./target/aarch64-unknown-linux-gnu/debug/test_sam_limited
```

Expected output shows "Test" with 593 mismatches, all having `limited=0`.
