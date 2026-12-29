# TTS Plan of Record

**Status**: Active  
**Date**: 2026-12-30 (revised — streaming implementation state assessment)  
**Scope**: All TTS work in this repository — engine integration, audio output, benchmarking, optimization

This is the **single plan of record** for TTS work. It consolidates the threads that were previously scattered across multiple documents.

---

## Goal: Streamed SAM TTS on GBA ROMs, Validated Against Host Pins

The deliverable is a **sample-level concurrent TTS streaming engine** running on the GBA that:
1. Synthesizes speech incrementally (frame-by-frame) while DMA playback drains concurrently
2. Produces byte-exact output matching batch `speak()` synthesis (validated via FNV-1a hash pins)
3. Handles novel-length texts with constant memory footprint
4. Supports granular suspend/resume at sample-level granularity

**Specification**: [`SAMPLE_LEVEL_STREAMING_SPEC.md`](SAMPLE_LEVEL_STREAMING_SPEC.md) — 10 acceptance criteria, architecture, API design, implementation phases.

---

## Current State (2026-12-30)

### What works

| Component | Status | Evidence |
|---|---|---|
| Host lib compiles | ✅ | `cargo test --test tts_synthesis_host --no-run` clean (after 2026-12-30 fixes) |
| Batch synthesis: "Hello" pin | ✅ | `0x405c91519386e5ab`, 9,242 samples — passes |
| Batch synthesis: sentence pin | ✅ | `0xd4c401ab8c3a3d6a`, 23,715 samples — passes |
| ROM builds + runs (sync path) | ✅ | `make tts-bench-rom TTS_BACKEND=sam` → mGBA PASS, ~800 c/sample |
| SAM engine (`crates/sam-lite/`) | ✅ | no_std, zero deps, i16 output, reciter+parser+renderer complete |
| Incremental renderer code exists | ✅ | `IncrementalSamRenderer` in `crates/sam-lite/src/renderer/incremental.rs` |
| Generic streaming backend code exists | ✅ | `GenericTtsBackend<R>` in `examples/tts_bench/src/generic_backend.rs` |
| SAM incremental bridge exists | ✅ | `backend_sam_incremental.rs` wraps `IncrementalSamRenderer` as `IncrementalRenderer` trait |
| Voice configuration system | ✅ | `voice_config.rs`, bake-time defaults, speed=64 default |

### What does NOT work

| Component | Status | Root cause |
|---|---|---|
| Incremental ≡ batch byte-exactness | ❌ | Phase-update ordering bug in `render_next()` (see Gap A below) |
| Streaming path wired into ROM | ❌ | `main.rs` uses sync `SamBackend`; never touches `GenericTtsBackend` |
| Corpus hash pin | ❌ | Stale — recorded with 4 MiB buffer; now capped at 128 KiB (see Gap B) |
| Host streaming pipeline tests | ❌ | 4/7 fail (deadlocks, backpressure assertions) — mock pattern issues |
| Host synthesis tests | ❌ | 3/10 fail (chunk-size assumptions, speed semantics inverted in test) |
| Suspend/resume API | ❌ | Not implemented |

---

## Gaps: What's Implemented vs. What's Needed

### Gap A: Incremental renderer produces wrong bytes (THE CORE BLOCKER)

**Symptom**: Parity test (`test_incremental_hash_parity.rs`) shows same sample count but different content. First divergence at sample 1366 of "Hello" — subtle value differences that accumulate (e.g., batch=148 vs incremental=114).

**Root cause** (diagnosed 2026-12-30): In `IncrementalSamRenderer::render_next()` (`crates/sam-lite/src/renderer/incremental.rs`), the oscillator phase is updated **unconditionally before** the `speed_counter` decrement (~line 137):

```rust
output.ary(0, ary);
// Update phases for next iteration   ← WRONG POSITION
self.phase1 += self.prepared_frames.frames[self.pos].f1 as u32;
self.phase2 += self.prepared_frames.frames[self.pos].f2 as u32;
self.phase3 += self.prepared_frames.frames[self.pos].f3 as u32;

self.speed_counter -= 1;
if self.speed_counter == 0 {
    self.pos += 1; // pos advances HERE
    ...
}
```

In `process_frames()` (the batch reference, `crates/sam-lite/src/renderer/mod.rs` ~line 1301), the equivalent phase update happens **after** the `speed_counter` block, inside the continue-path only:

```rust
output.ary(0, ary);
// ... speed_counter decrement, pos may advance ...
if glottal_pulse != 0 {
    mem38 -= 1;
    if mem38 != 0 || flags == 0 {
        phase1 += frames[pos].f1; // ← uses NEW pos (after increment)
        continue;
    }
}
```

**The difference**: At phoneme boundaries where `speed_counter == 0` causes `pos` to advance, `render_next` accumulates phase using the **old** frame's `f1/f2/f3` values, while `process_frames` uses the **new** frame's. One stale phase step per phoneme boundary compounds into audible divergence over the full utterance.

**Fix**: Move the `self.phase1/2/3 +=` lines from their current position (before `speed_counter--`) to inside the continue-condition block (right before `return true`), matching `process_frames`' ordering. The unconditional update is harmless on fall-through paths (phase gets reset to 0 at the bottom anyway) but wrong on the return-true path at phoneme boundaries.

**Validation**: After fix, `test_incremental_hash_parity.rs` must pass all three tests (Hello, sentence, corpus) with incremental hash == batch hash == pinned value.

### Gap B: Corpus hash pin is stale

The pin `0xe60c507053ed7f6b` (2,174,028 samples, 98.6s) was recorded when `render()` had a 4 MiB buffer (commit `810a8a2`). Commit `ecaeb9c` re-capped `calculate_buffer_size()` at 128 KiB for GBA memory reasons, truncating corpus synthesis to ~129,825 samples. The "Hello" and sentence pins still pass because their outputs fit within 128 KiB.

**Fix options**:
- (a) Re-record the corpus pin against the current 128 KiB-capped output (~129,825 samples, hash `0x546d7a6bd506f3ac`)
- (b) Replace with a shorter excerpt that fits in 128 KiB and is representative

Option (b) is preferred: the spec's criterion 7 ("arbitrarily long sequences") is about the *streaming* path, not batch `speak()`. Batch synthesis with a 128 KiB cap cannot produce novel-length output by design — that's exactly why streaming exists. The corpus pin test should validate a text that fits; the streaming path handles the rest.

**Also update**: `SAMPLE_LEVEL_STREAMING_SPEC.md`'s pinned hashes section — the corpus entry's expected sample count (2,174,028) and duration (98.6s) are wrong for the current 128 KiB cap.

### Gap C: Streaming path not wired into the ROM

`main.rs` selects `SamBackend` which calls `sam_lite::speak()` synchronously per chunk — the "generate everything, then play" pattern that produces audible gaps between chunks (known limitation from PR #340). The incremental/streaming infrastructure (`GenericTtsBackend`, `SamIncrementalRenderer`, `backend_sam_incremental.rs`) exists but nothing in the ROM's main loop uses it.

**Needed**: Wire `GenericTtsBackend<SamIncrementalRenderer>` into `main.rs`'s SAM arm so that synthesis and DMA playback run concurrently (Track 1 / issue #319). This is the actual "streamed TTS on ROM" deliverable.

**Design reference**: [`DESIGNS.md`](DESIGNS.md) §10 "Concurrent Playback Architecture" — ring buffer sizing, synthesis granularity, synchronization mechanism. Study the album player's producer/consumer shape (`examples/album_player/src/album_play_main.rs`).

**Prerequisite**: Gaps A and D must be fixed first — the streaming path is only trustworthy once byte-exactness is proven.

### Gap D: Parity test's drain loop bug

The test's `synthesize_incrementally` helper (`examples/tts_bench/tests/test_incremental_hash_parity.rs`) does:
```rust
while !renderer.is_finished() {
    if !renderer.render_next(&mut output) {
        break; // ← WRONG: should drain and retry
    }
}
```

With the bounds check added in `5178824`, `render_next` returns `false` when the buffer has < 512 samples free. For short texts (Hello, sentence) this doesn't trigger because 128 KiB is enough, but for the corpus or any text approaching the cap, the loop exits early and silently truncates.

**Fix**: On `render_next()` returning `false`, check whether the renderer is actually finished (`renderer.is_finished()`). If not, drain the output buffer (consume samples into a Vec) and retry. Only break when `is_finished()` is true.

### Gap E: Host streaming pipeline tests fail

`tts_streaming_host.rs` has 4/7 failures:
- `streaming_producer_consumer_no_deadlock`: producer deadlock on chunk 2 ('Ishmael') — only drained 8,494 of 41,091 samples
- `concurrent_synthesis_and_playback`: producer deadlock on chunk 0
- `backpressure_works_correctly`: ring should be full but has 1,024 free (assertion inverted?)
- `chunk_size_vs_ring_capacity`: 'Hello' produces 9,242 samples; ring capacity is 8,192 (need ≤4,096)

These test the mock producer/consumer pattern independent of sam-lite. The deadlocks suggest the mock producer's ring-write logic doesn't properly yield when full. The chunk-size test encodes an assumption (≤4,096 samples per chunk) that SAM violates for single words like "Hello" — this is the same class of issue as PR #342's original discovery.

**Fix**: These need to be rewritten to match actual SAM output characteristics, or the mock needs to use a renderer that respects the ring capacity. They validate the *pattern*, not the engine — but they must pass before the ROM's streaming path can be trusted.

### Gap F: Host synthesis tests have stale assumptions

`tts_synthesis_host.rs` has 3/10 failures:
- `chunk_size_within_ring_capacity`: 'Hello' → 9,242 samples (limit=4,096) — SAM produces more than the test assumes
- `corpus_chunks_fit_in_ring_buffer`: chunk 'Call' → 5,388 samples (max 4,096)
- `speed_parameter_affects_duration`: speed=64 → 6,076 samples; speed=80 → 6,956 samples. Test asserts slower speed produces MORE samples, but SAM's speed parameter is inverted from the test's assumption (higher speed = more samples per unit time, not fewer)

**Fix**: Update the chunk-size limits to match actual SAM output (or split into smaller chunks). Fix the speed assertion direction.

---

## Acceptance Criteria Status

From [`SAMPLE_LEVEL_STREAMING_SPEC.md`](SAMPLE_LEVEL_STREAMING_SPEC.md):

| # | Criterion | Status | Blocked by |
|---|---|---|---|
| 1 | No glitches in audio | ❌ Untestable | Gap C (no streaming path in ROM) |
| 2 | TTS concurrent with playback | ❌ Not implemented | Gap C |
| 3 | Granular suspend/resume | ❌ Not implemented | After Gaps A–E |
| 4 | Buffer-level concurrency | ⚠️ Code exists, unproven | Gap A (wrong bytes) |
| 5 | No gaps in audio | ❌ Sync path has artifacts | Gap C |
| 6 | Byte-exact equivalence | ❌ Fails | **Gap A** (phase bug) |
| 7 | Arbitrarily long sequences | ❌ Not proven | Gaps A + B + C |
| 8 | Manual audio validation | ❌ Blocked | All above |
| 9 | Constant memory footprint | ⚠️ Design is constant; unmeasured | Gap C (need ROM run) |
| 10 | RTF ≤ 1.0x | ✅ Measured ~800 c/sample (sync path) | Confirm on streaming path |

---

## Recommended Order of Attack

1. **Fix Gap A** — phase-update ordering in `incremental.rs`. Small, surgical fix; unblocks the parity test and proves the incremental renderer is correct.
2. **Fix Gap D** — parity test drain loop. Needed to trust parity results for long texts.
3. **Fix Gap B** — re-record or replace corpus pin. Quick; also update the spec's hash table.
4. **Fix Gap F** — host synthesis test assumptions. Quick; gets `tts_synthesis_host` green.
5. **Fix Gap E** — streaming pipeline tests. Validates the producer/consumer pattern before wiring it into the ROM.
6. **Wire streaming into ROM** (Gap C) — the actual deliverable. Depends on 1–5 being green.
7. **Implement suspend/resume** (criterion 3) — after the basic streaming path works.
8. **Manual audio validation** (criteria 1, 5, 8) — listen on mGBA/cartridge.

**Sequencing rule**: Do not wire the streaming path into the ROM (step 6) until byte-exactness is proven on host (steps 1–3). A streaming path that produces wrong bytes is worse than the sync path's known artifacts.

---

## Pinned FNV-1a Hashes

### Current valid pins (batch `speak()`, speed=64, pitch=100, mouth=127, throat=127)

| Test text | Samples | Duration | Hash | Status |
|---|---|---|---|---|
| "Hello" | 9,242 | 419 ms | `0x405c91519386e5ab` | ✅ Passes |
| "Call me Ishmael." | 23,715 | 1,075 ms | `0xd4c401ab8c3a3d6a` | ✅ Passes |
| Corpus (moby-dick-stub, 1505 bytes) | 129,825 | 5.9 s | `0x546d7a6bd506f3ac` | ⚠️ **Re-record needed** — old pin `0xe60c507053ed7f6b` predates 128 KiB cap |

### Validation procedure

For each test text:
1. Batch synthesis (reference): `let batch = sam_lite::speak(text, 100, 127, 127, 64)?;`
2. Incremental synthesis: stream through `IncrementalSamRenderer` with same parameters
3. Compute hash: `let hash = hash_samples_i16le(&samples);`
4. Assert: incremental hash == batch hash == pinned value
5. Verify sample count matches expected

These tests must pass before proceeding to ROM integration or manual audio validation.

---

## Memory Sensitivity: Critical Constraint

**The TTS audiobook player will be based on the album player code and must follow its explicit IWRAM management patterns.**

The album player deliberately places ~25.5 KiB in IWRAM through `#[link_section = ".iwram"]` attributes, leaving only ~6.2 KiB for the stack. This is carefully budgeted with memory gates that enforce placement constraints at build time.

**Implications for TTS implementation:**

1. **Never assume implicit IWRAM placement** - Only compiler runtime (~556 bytes) ends up in .iwram by default
2. **Explicitly declare IWRAM needs** - Use `#[unsafe(link_section = ".iwram")]` for hot paths that benefit from zero-wait-state execution
3. **Budget stack usage carefully** - With ~6 KiB available, every byte counts; avoid large stack arrays
4. **Add memory gates** - Enforce IWRAM/EWRAM budgets at build time to catch regressions early
5. **Measure placement effectiveness** - See `findings/FINDINGS-IWRAM-PLACEMENT.md`: some optimizations show zero benefit from IWRAM placement because they're arithmetic-bound, not memory-bound

See AGENTS.md §"Memory Sensitivity: TTS/Audiobook Player" for full context.

---

## Direction: SAM First, Glottis Later (RESOLVED)

**Decision (2026-12-27): SAM-style synthesis is the primary path.** Glottis costs ~30,000 cycles per sample on ARM7TDMI (~42× real time at 22 kHz); all memory hypotheses eliminated by measurement. SAM runs at ~800 c/sample — well within real-time budget.

Glottis remains available as a "high fidelity" backend for hosts that can afford it (ESP32-S3 with PSRAM, desktop). Track B (glottis optimization) is **not on the critical path** and should not be started until the SAM streaming path is complete.

The profiling ladder that established this is complete. See [`findings/LADDER-PROFILING-MEASUREMENT.md`](findings/LADDER-PROFILING-MEASUREMENT.md) and the step-by-step findings in `findings/`.

---

## Automated Testing Strategy

Three-layer testing architecture (see [`DESIGNS.md`](DESIGNS.md) §12):

### Layer 1: Host-Side Synthesis Verification (`tests/tts_synthesis_host.rs`)

Verifies sam-lite produces correct audio **before** building a ROM:
- Deterministic hash pins (same input → same output)
- Chunk size bounds against ring buffer capacity
- Speed parameter effects, audio quality metrics, edge cases

**Run**: `make tts-test-host TTS_BACKEND=sam`  
**Current status**: 7/10 pass; 3 fail on stale assumptions (Gap F)

### Layer 2: Streaming Pipeline Verification (`tests/tts_streaming_host.rs`)

Verifies the producer/consumer loop without actual GBA hardware:
- Mock ring buffer simulation
- Deadlock detection with timeout
- Concurrent synthesis/playback tests
- Backpressure, sample conversion correctness

**Run**: `make tts-test-streaming TTS_BACKEND=sam`  
**Current status**: 3/7 pass; 4 fail (Gap E)

### Layer 2b: Incremental Hash Parity (`tests/test_incremental_hash_parity.rs`)

Verifies byte-exact equivalence between incremental and batch synthesis:
- Same sample count AND same content (hash equality)
- Against pinned reference hashes

**Run**: `cargo test --test test_incremental_hash_parity`  
**Current status**: 0/3 pass (Gap A — phase bug); diagnostic test added to locate divergence

### Layer 3: ROM-Level Audio Verification (planned)

Verifies actual GBA ROM output using instrumented logging and manual listening.

---

## Historical Reference (completed work, kept for context)

### Glottis profiling ladder (complete, 2026-12-27)

The six-step ladder established that glottis costs ~30,000 c/sample on ARM7TDMI, arithmetic-bound. All memory hypotheses eliminated. Key findings preserved in:
- [`findings/FINDINGS-PROFILING-STEPS-1-2.md`](findings/FINDINGS-PROFILING-STEPS-1-2.md) — cycle counter validation, withdrawn 0.76× RTF claim
- [`findings/FINDINGS-IWRAM-PLACEMENT.md`](findings/FINDINGS-IWRAM-PLACEMENT.md) — IWRAM placement has zero effect
- [`findings/FINDINGS-STEP5-COMPLETE.md`](findings/FINDINGS-STEP5-COMPLETE.md) — sentence-length sweep
- [`findings/FINDINGS-STEP6-DSP-SPLIT.md`](findings/FINDINGS-STEP6-DSP-SPLIT.md) — float update < 1% of cost
- [`findings/FINDINGS-OUTPUT-BUFFER-BOUND.md`](findings/FINDINGS-OUTPUT-BUFFER-BOUND.md) — memory bound caps sentence length

### SAM backend landing (PR #340, merged 2026-12-28)

`crates/sam-lite/` — no_std, zero deps, i16 output. Reciter + parser ported from rustsam; renderer rewritten with SIN_TABLE. Measured ~724–1,500 c/sample on mGBA. Synchronous playback works; "Hello" fixture plays correctly.

### Host build fix (2026-12-30)

The `tts_bench` host lib was red at HEAD due to:
1. Ungated `agb::println!` calls in `generic_backend.rs` (38 sites, added in `7a52e55`) — agb is arm-only
2. `extern crate alloc` gated on `cfg(any(test, target_arch = "arm"))` which doesn't fire for integration-test builds of the lib (`cfg(test)` is false when the lib is built as a dependency)

Fixed by: ungating `extern crate alloc` in all modules (matching opus_spike's precedent), arm-gating all `agb::println!` call sites, and gating the ARM-only SP-instrumentation asm block.

### OutputBuffer overflow fix (commit `5178824`, 2026-12-29)

Added bounds check to `IncrementalSamRenderer::render_next()` preventing the 57,864-into-16,384 overflow. Added `OutputBuffer` helpers (`sample_count()`, `free_space()`, `is_full()`). Fixed `backend_sam_incremental.rs` position handling (timetable units vs sample count).

---

## Document Organization

**Principles:**
1. **All TTS docs live in `examples/tts_bench/`** — no TTS planning documents at the repo root
2. **Findings and results go in `findings/`** — investigation outcomes, analysis, measurement ladders
3. **Exactly one plan of record**: this file (`TTS_PLAN.md`) consolidates all threads of work
4. **One design document with focused sections**: `DESIGNS.md` holds every design decision and research finding, one section per concept — not ten documents
5. **README.md is a concept document** — what the scaffold is, how to use it, and where to find things; not a planning document
6. **PATCHES.md stays** — vendored code deviations, re-vendoring as a diff against the recorded SHA

---

## References

- **Specification**: [`SAMPLE_LEVEL_STREAMING_SPEC.md`](SAMPLE_LEVEL_STREAMING_SPEC.md) — acceptance criteria, architecture, API, phases
- **Design decisions**: [`DESIGNS.md`](DESIGNS.md) — streaming seam (§1), clocks (§2), backend selection (§3), memory (§4–§5), voice config (§9), concurrent playback (§10)
- **Profiling ladder**: [`findings/LADDER-PROFILING-MEASUREMENT.md`](findings/LADDER-PROFILING-MEASUREMENT.md)
- **SAM measurement**: [`findings/FINDINGS-SAM-MEASUREMENT.md`](findings/FINDINGS-SAM-MEASUREMENT.md)
- **Output buffer bound**: [`findings/FINDINGS-OUTPUT-BUFFER-BOUND.md`](findings/FINDINGS-OUTPUT-BUFFER-BOUND.md)
- **Vendored engine deviations**: [`PATCHES.md`](PATCHES.md)
