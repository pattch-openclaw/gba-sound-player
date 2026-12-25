# Issue #302 Implementation Ladder

**Status**: Ready to execute.  
**Date**: 2026-12-25  
**Companion to**: [`DESIGN-302-STREAMING-SEAM.md`](DESIGN-302-STREAMING-SEAM.md) (design decisions) and [`RESEARCH-STREAMING-SHAPE.md`](RESEARCH-STREAMING-SHAPE.md) (research findings)

This document defines the sequence of incremental commits that close out Issue #302. Each step is self-contained, keeps the scaffold buildable and testable, and lands as a single PR or commit. The order matters: earlier steps unblock later ones, and no step depends on work outside `tts_bench` except where explicitly noted.

---

## Ladder Overview

| Step | Title | Scope | Gate |
|------|-------|-------|------|
| 1 | Revise `TtsSource` trait + update `StubSource` | Trait definition, stub implementation, doc comments | `make tts-test` passes (host witness compiles against new trait) |
| 2 | Rewrite host witness for streaming seam | Incremental feed/pull test, FNV pin validation | `make tts-test` passes with new streaming tests |
| 3 | Wire ROM harness to streaming seam + ring flow control | Main loop uses `feed`/`pull_frame`/`is_finished`, references `RingFeed` from `gba-playback` | `make tts-bench-rom` builds; `make tts-bench` prints `[tts-bench] PASS` with pin match |
| 4 | Update README + close #302 | Document what landed, mark issue closed | Documentation only |

**Total estimated effort**: 3 implementation commits + 1 documentation commit. No external dependencies, no engine integration, no async bridging.

---

## Step 1: Revise `TtsSource` Trait + Update `StubSource`

**Goal**: Replace the batch-shaped trait with the A1 streaming shape defined in DESIGN-302-STREAMING-SEAM.md. Update `StubSource` to implement it. Keep everything compiling and passing existing tests (which will need minor adjustments).

**Files touched**:
- `examples/tts_bench/src/probe.rs` — new trait definition, updated `StubSource`, removed or adapted `synthesize_to_buffer`
- `examples/tts_bench/tests/tts_witness.rs` — adjust imports/calls to match new trait (minimal changes; full rewrite is Step 2)

**Changes**:
1. Define the new `TtsSource` trait per DESIGN-302 §"Trait Shape":
   ```rust
   pub trait TtsSource {
       fn feed(&mut self, text: &str) -> Result<(), TtsError>;
       fn pull_frame(&mut self, out: &mut [i16]) -> Result<usize, TtsError>;
       fn is_finished(&self) -> bool;
       fn reset(&mut self);
       fn current_word_boundary(&self) -> Option<u32> { None }
   }
   ```
2. Update `StubSource` to implement the new trait:
   - `feed(text)`: compute seed + total_samples from text (same logic as old `synthesize`)
   - `pull_frame(out)`: drain samples from internal position (same logic as old `pull_frame`, but no longer tied to a fixed buffer)
   - `is_finished()`: true when `position >= total_samples`
   - `reset()`: clear state (unchanged)
3. Remove or deprecate `synthesize_to_buffer`. If kept for backward compat during transition, mark it `#[deprecated]` and note it will be removed in Step 2.
4. Update doc comments on the trait to reflect streaming semantics (no "returns when synthesis is complete" language).
5. Fix any compilation errors in `tts_witness.rs` caused by the trait change (minimal: update function signatures, remove calls to deleted functions). Tests may fail at this point; that is expected and fixed in Step 2.

**Gate**: `make tts-test` compiles successfully. Some tests may fail — that is acceptable for this step. The goal is a clean build against the new trait.

**Commit message**: `tts_bench: revise TtsSource to streaming shape (A1) per #302`

---

## Step 2: Rewrite Host Witness for Streaming Seam

**Goal**: Replace batch-oriented host tests with streaming-oriented tests that exercise incremental feed/pull and validate output against an FNV-1a pin. This proves the streaming contract works before any ROM code touches it.

**Files touched**:
- `examples/tts_bench/tests/tts_witness.rs` — full rewrite of probe seam tests; keep checksum/stats tests unchanged

**Changes**:
1. Remove old tests that depend on `synthesize_to_buffer` (e.g., `stub_source_deterministic_output`, `synthesize_to_buffer_respects_buffer_limit`).
2. Add new streaming tests:
   - **Incremental feed + pull**: Feed text in sentence-sized chunks via `feed()`, pull in small buffers (e.g., 512 samples) via `pull_frame()`, concatenate all pulled samples, fold through FNV-1a, compare against a known pin.
   - **Backpressure handling**: Use a fake/slow source that produces fewer samples than requested, verify no data loss or corruption across multiple pulls.
   - **End-of-stream detection**: Verify `is_finished()` returns false while samples remain, true after all samples drained.
   - **Reset correctness**: Verify `reset()` clears state and allows re-synthesis from the beginning.
3. Pin the expected output hash for the stub source on a fixed test string (e.g., "Hello, world."). This pin becomes the reference for Step 3's ROM verification.
4. Keep existing checksum tests (`fnv1a64_*`) and stats tests (`cycles_between_*`, `synth_cost_*`) unchanged — they are orthogonal to the seam change.

**Gate**: `make tts-test` passes all tests, including new streaming tests. The pin for the stub source is established here.

**Commit message**: `tts_bench: rewrite host witness for streaming seam with FNV pin (#302)`

---

## Step 3: Wire ROM Harness to Streaming Seam + Ring Flow Control

**Goal**: Update `main.rs` to use the new streaming trait instead of `synthesize_to_buffer`. Reference `RingFeed` from `gba-playback` for flow control. Verify the ROM's output matches the host pin before reporting any timing numbers.

**Files touched**:
- `examples/tts_bench/src/main.rs` — replace batch synthesis with streaming loop using ring buffer
- `examples/tts_bench/Cargo.toml` — ensure `gba-playback` dependency is available (already present per existing Cargo.toml)

**Changes**:
1. Remove the old `synthesize_to_buffer` call and fixed 4096-sample buffer.
2. Set up a `RingFeed<RING_SAMPLES>` from `gba_playback::playback::RingFeed`. Choose `RING_SAMPLES` appropriate for TTS (e.g., 8192 or 16384 samples — enough headroom for synthesis latency without wasting EWRAM). This constant should be documented with rationale.
3. Implement the streaming producer loop:
   ```
   loop {
       if source.is_finished() { break; }
       
       // Flow control: only pull if ring has room
       let free = feed.free_samples();
       if free == 0 { continue; /* or yield to vblank */ }
       
       let n = source.pull_frame(&mut staging_buffer[..free.min(BATCH_SIZE)])?;
       if n > 0 {
           feed.push_bytes(&staging_buffer[..n], &staging_buffer[..n])?; // mono → both channels
       }
   }
   ```
4. After the loop, fold all produced samples through FNV-1a and compare against the host pin from Step 2. Print `[tts-bench] PASS` only if the pin matches. If it doesn't match, print `[tts-bench] FAIL — output hash mismatch` and exit non-zero.
5. Keep the existing cycle harness / stats infrastructure for future use, but don't gate on RTF yet (per DESIGN-302 §"Smoke Test Verdict": correctness before speed).
6. Update doc comments to reflect the streaming approach and reference DESIGN-302.

**Notes**:
- The exact `RING_SAMPLES` value and batch size are implementation details; choose values that work and document them. They can be tuned later.
- Mono-to-stereo conversion: duplicate each sample to both L/R channels when pushing to the ring. This matches what the album player does for mono sources.
- If `RingFeed` requires planar u8 bytes rather than i16 samples, add a conversion step (i16 → u8 via `fifo_byte`). Check `gba-playback`'s API during implementation.

**Gate**: 
- `make tts-bench-rom` builds successfully.
- `make tts-bench` runs in mGBA, prints `[tts-bench] PASS`, and the output hash matches the host pin from Step 2.
- No underflows occur during the smoke test (the ring should be large enough that synthesis keeps up for this short corpus).

**Commit message**: `tts_bench: wire ROM to streaming seam with ring flow control (#302)`

---

## Step 4: Update README + Close #302

**Goal**: Document what landed, update the "Known gaps" section, and mark Issue #302 as closed.

**Files touched**:
- `examples/tts_bench/README.md` — update "Known gaps" table to remove #302; add a note about the streaming seam landing
- Possibly `DESIGN-302-STREAMING-SEAM.md` — add a "Landed" section noting the commit hashes

**Changes**:
1. In README.md, under "Known gaps — must close before a first measurement", remove the #302 row or mark it as resolved with a link to this ladder document.
2. Add a brief note: "The streaming seam (#302) landed in commits X, Y, Z. The scaffold now uses incremental feed/pull with ring-buffer flow control and validates output against a host-side FNV pin."
3. Update the "Next steps" section to reflect that #302 is done and the next priority is engine integration (glottis or MBROLA).
4. Optionally: add a short section to DESIGN-302-STREAMING-SEAM.md titled "Landed" listing the commit hashes and date.

**Gate**: Documentation only. No code changes. Review for accuracy.

**Commit message**: `tts_bench: document #302 landing, update README`

---

## Dependencies & Risks

### External Dependencies
- **None.** All steps operate within `examples/tts_bench/` and reference existing crates (`gba-playback`, `gba-audio-hw`). No engine integration, no async bridging, no new crate extraction.

### Risks & Mitigations
| Risk | Likelihood | Impact | Mitigation |
|------|------------|--------|------------|
| `RingFeed` API doesn't match expectations (e.g., requires planar bytes, different push signature) | Medium | Low | Check `gba-playback` docs/source during Step 3 implementation. Adapt conversion logic as needed. The ring is already used by the album player; its API is stable. |
| Stub source produces too few samples for meaningful pin test | Low | Low | The stub generates 100 samples per character deterministically. Even a short test string yields hundreds of samples — enough for a reliable hash. |
| mGBA timing causes spurious underflows during smoke test | Low | Medium | Choose `RING_SAMPLES` generously (e.g., 16384 = ~1 second at 16kHz). The stub is fast; underflows would indicate a bug, not a tuning issue. |
| Host pin doesn't match ROM output due to floating-point or encoding differences | Low | High | Both host and ROM use the same integer-based stub source. No float arithmetic involved. If mismatch occurs, it indicates a real bug in the streaming path — investigate before proceeding. |

### What This Ladder Does NOT Do
- Integrate any real TTS engine (glottis, MBROLA)
- Bridge async/sync for glottis
- Extract shared harness components beyond direct `RingFeed` reference
- Implement word boundary tracking
- Measure or gate on RTF / compute budget
- Add long-running performance tests

These are all deferred to future issues per DESIGN-302 §"Deferred to Future Issues".

---

## Execution Notes

- **Each step should land independently.** If Step 3 reveals an issue with Step 1's trait design, fix it in a follow-up commit rather than rewriting Step 1. The ladder is a guide, not a straitjacket.
- **Test after every step.** `make tts-test` after Steps 1–2; `make tts-bench` after Step 3. Don't accumulate untested changes.
- **Keep commits focused.** One logical change per commit. If a step grows beyond ~200 lines of diff, consider splitting it.
- **Reference the design doc.** Every commit message and code comment should cite DESIGN-302-STREAMING-SEAM.md so future readers understand why decisions were made.

---

## Summary

Four commits close #302:
1. **Trait revision** — new streaming shape, stub updated
2. **Host witness rewrite** — incremental feed/pull tests with FNV pin
3. **ROM wiring** — streaming loop + ring flow control + pin verification
4. **Documentation** — README update, issue closure

No external dependencies. No engine integration. Correctness before speed. Ready to execute.
