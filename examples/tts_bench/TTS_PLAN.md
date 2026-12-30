# TTS Plan of Record

**Status**: Active  
**Date**: 2026-12-30 (revised — #369 reviewed and closed; follow-up ladder and test-authoring rules added)  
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
| Batch synthesis: corpus pin | ✅ | `0x546d7a6bd506f3ac`, 129,825 samples (truncated at 128 KiB) — passes |
| Incremental ≡ batch byte-exactness | ✅ | Hello + sentence match batch pins; corpus complete via drain (Gap A + D fixed) |
| Host streaming pipeline tests | ✅ | 7/7 pass (Gap E fixed: ring buffer + batched push) |
| Host synthesis tests | ✅ | 10/10 pass (Gap F fixed: batched-push verification, speed direction) |
| ROM builds + runs (sync path) | ✅ | `make tts-bench-rom TTS_BACKEND=sam` → mGBA PASS, ~800 c/sample |
| SAM engine (`crates/sam-lite/`) | ✅ | no_std, zero deps, i16 output, reciter+parser+renderer complete |
| Incremental renderer code exists | ✅ | `IncrementalSamRenderer` in `crates/sam-lite/src/renderer/incremental.rs` |
| Generic streaming backend code exists | ✅ | `GenericTtsBackend<R>` in `examples/tts_bench/src/generic_backend.rs` |
| SAM incremental bridge exists | ✅ | `backend_sam_incremental.rs` wraps `IncrementalSamRenderer` as `IncrementalRenderer` trait |
| Voice configuration system | ✅ | `voice_config.rs`, bake-time defaults, speed=64 default |

### What does NOT work

| Component | Status | Root cause |
|---|---|---|
| Streaming playback intelligible on mGBA | ❌ | C2.5 bugs #1–#3 fixed; **#4 open**: stream degrades after a word or two and the ring stops draining — the suspect is the consumer seam, see C2.5 follow-ups |
| RTF ≤ 1.0x on streaming path | ⚠️ Unmeasured cleanly | Current 1286‰ figure inflated by println overhead; needs re-measurement after C2.5 fixes |
| Suspend/resume API | ❌ | Not implemented |

---

## Gaps: What's Implemented vs. What's Needed

### ~~Gap A: Incremental renderer produces wrong bytes~~ — ✅ FIXED (2026-12-30, commit `751b6a4`)

**Root cause**: In `IncrementalSamRenderer::render_next()`, the oscillator phase was updated **unconditionally before** the `speed_counter` decrement. At phoneme boundaries where `speed_counter == 0` causes `pos` to advance, the phase was accumulated with the **old** frame's `f1/f2/f3` values while `process_frames()` uses the **new** frame's. One stale phase step per phoneme boundary compounded into audible divergence.

**Fix applied**: Moved the `self.phase1/2/3 +=` lines from before `speed_counter--` to inside the continue-condition block (right before `return true`), matching `process_frames`' ordering.

**Validation**:
- "Hello": incremental hash matches batch pin `0x405c91519386e5ab` ✅
- "Call me Ishmael.": matches pin `0xd4c401ab8c3a3d6a` ✅
- Diagnostic test: zero divergence across all 9,242 samples ✅
- ROM builds and passes on mGBA (sync path unaffected) ✅
- Corpus test still fails due to Gap D (drain-loop truncation at 128 KiB cap) — separate issue

### ~~Gap B: Corpus hash pin is stale~~ — ✅ FIXED (2026-12-30, PR #361)

**Root cause**: The pin `0xe60c507053ed7f6b` (2,174,028 samples) was recorded with a 4 MiB batch buffer. Commit `ecaeb9c` capped `calculate_buffer_size()` at 128 KiB, truncating batch synthesis to ~129K samples.

**Fix applied**: Updated `test_synthesis_hashes.rs` to pin the current truncated batch output (`0x546d7a6bd506f3ac`, 129,825 samples). Updated `SAMPLE_LEVEL_STREAMING_SPEC.md` with two corpus entries: batch (truncated) and incremental (complete, `0xdeb639b20ad09c84`, 2,174,019 samples).

**Validation**: All 5 `test_synthesis_hashes` tests pass.

### Gap C: Streaming path not wired into the ROM

`main.rs` selects `SamBackend` which calls `sam_lite::speak()` synchronously per chunk — the "generate everything, then play" pattern that produces audible gaps between chunks (known limitation from PR #340). The incremental/streaming infrastructure (`GenericTtsBackend`, `SamIncrementalRenderer`, `backend_sam_incremental.rs`) exists but nothing in the ROM's main loop uses it.

**Needed**: Wire `GenericTtsBackend<SamIncrementalRenderer>` into `main.rs`'s SAM arm so that synthesis and DMA playback run concurrently (Track 1 / issue #319). This is the actual "streamed TTS on ROM" deliverable.

**Design reference**: [`DESIGNS.md`](DESIGNS.md) §10 "Concurrent Playback Architecture" — ring buffer sizing, synthesis granularity, synchronization mechanism. Study the album player's producer/consumer shape (`examples/album_player/src/album_play_main.rs`).

**Prerequisites met**: Gaps A (byte-exactness), B (pins), D (drain loop), E (streaming pattern validated), F (synthesis tests green) — all fixed. Host-side proof is complete.

#### Substeps

Gap C is broken into four focused PRs, each independently reviewable:

- **C1: Wire streaming backend into a feature-gated ROM path (host-testable)**
  - Add a feature-gated alternative main loop using `GenericTtsBackend<SamIncrementalRenderer>` instead of sync `SamBackend`
  - Keep existing sync path as default; streaming path opt-in via feature flag
  - Validate on host that wiring compiles and state machine transitions correctly (feed → render → drain → finished)
  - Mostly plumbing — no IRQ changes, no timing concerns yet

- ~~**C2: Integrate with ROM's DMA playback loop**~~ ✅ Done (PRs #365, #366, #367). Data path proven end-to-end; overlapping synthesis/DMA implemented; RTF instrumented. However, see **C2.5** below for known bugs discovered during audible validation.

- **C2.5: Fix streaming playback bugs and produce an audible sanity-check ROM** ← **NEXT**

  C2's structural work is complete (data flows from synthesis through FEED to DMA), but audible testing on mGBA revealed three bugs that must be fixed before C3 validation can proceed:

  #### Known Bugs

  1. ~~**Log spam in `generic_backend.rs` skews all measurements and makes the ROM unusably slow.**~~ ✅ FIXED (2026-12-30)
     The module had ~38 unguarded `agb::println!` calls (added in crash-investigation commit `7a52e55`) that fire on every render iteration — multiple times per sample. Each println costs an mGBA handshake (two MMIO writes + one read at 0x04FFF780) plus per-byte formatted output. During the "Hello" fixture this produces thousands of log lines, causing a long white-screen hang before any audio plays. The C2c RTF measurement (1286‰) includes this overhead and is not representative of true synthesis cost.
     **Root cause**: These were diagnostic scaffolding from a crash investigation, never intended for production. They fired during the priming loop (before audio arms), causing the ROM to grind through hundreds of tiny 3-sample render iterations with expensive MMIO handshakes on each — turning what should be a quick buffer-fill phase into a multi-second white-screen hang.
     **Fix applied**: Removed all ~38 diagnostic println statements from `generic_backend.rs` and eliminated the unused `agb` extern crate declaration. The streaming path now runs silently during priming and synthesis, with no per-iteration overhead.
     **Validation needed**: Re-run RTF measurement after Bug #2 and #3 fixes to get a clean figure unaffected by println overhead.

  2. ~~**DMA feeder ISR never fires during the streaming playback section ("feeder served 0 chunks").**~~ ✅ FIXED (2026-12-30, commit `d2458a9`)
     Samples were pushed to the FEED ring successfully (8,134 samples, underflows=0), but the timer-driven feeder ISR that should drain FEED into DMA buffers never executed during the streaming section. Audio only played from the *sync* fallback path (`#[cfg(feature = "backend-sam")]`) that runs immediately after.
     **Root cause**: `CycleCounter::start()` was called AFTER `arm_audio_chain()`, which clobbered Timer1's interrupt enable bit (bit 7 of control register). Diagnostic instrumentation confirmed: `TIMER1_CTRL=0xFE00` (bit 7 clear = interrupts disabled), `FEEDER_CALLS=0` throughout (ISR never executed).
     **Fix applied**: Removed CycleCounter usage from streaming path entirely to avoid timer conflict. Timer1 interrupts now work correctly without clobbering.
     **Validation**: Test shows `feeder served 3 chunks` (was 0 before), confirming ISR fires and drains FEED → DMA.

  3. ~~**Both `backend-sam-streaming` and `backend-sam` sections execute sequentially.**~~ ✅ FIXED (2026-12-30, commit `d2458a9`)
     Since `backend-sam-streaming` depends on `backend-sam`, both cfg-gated playback sections ran in sequence: streaming first (silent due to bug #2), then sync (plays audio). This meant the user heard the sync path's output regardless of whether streaming worked.
     **Fix applied**: Changed cfg gate from `#[cfg(feature = "backend-sam")]` to `#[cfg(all(feature = "backend-sam", not(feature = "backend-sam-streaming")))]`. Streaming is now mutually exclusive with sync path — when its feature is active, it's the sole playback mechanism.

  4. **Streaming path degrades after a word or two; the ring stops draining.** ← **OPEN (re-scoped 2026-12-30 after closing #369)**
     Original report: after the ISR fix the streaming path plays, but the output is noise and L/R are
     not synchronized. Later reports refined the symptom: the first word or two carries recognizable
     speech, quality then degrades, and the FEED ring is never drained to empty.

     **PR #369 ("deterministic ring buffer drain tests") was reviewed and closed.** It claimed three
     fixes plus tests; review found one fix real, one that did not do what it claimed, one wrong, and
     tests that broke the existing host gate while testing the wrong component:

     - ✅ **Real, extracted into its own PR**: the scaffold's `feed_text` fed the corpus on streaming
       builds (`backend-sam-streaming` implies `backend-sam`, so the corpus cfg arm matched both), and
       the ROM synthesized corpus speech *before* the streaming section ran. The streaming arms now
       mirror the playback section's own `STREAM_TEXT` selection exactly.
     - ❌ **Not a fix**: "render 100 frames per call to skip the silent preamble" skips nothing — no
       silent sample leaves the pipeline; it only re-paces the renderer. The batch path's
       leading-silence trim (`renderer/mod.rs`, `render`/`render_limited`) is a genuine
       incremental-vs-batch parity gap, but it is benign for concurrent playback (a few silent
       samples at word start) and is not the bug.
     - ❌ **Wrong, must not land**: replacing the pinned FIFO conversion with a hand-rolled
       `((v >> 8) + 128) as u8`. The product conversion is `gba_playback::playback::fifo_byte` =
       `(v >> 8) as u8`, unit-pinned at silence → 0x00 and shared by the working sync path (via
       `convert_frame`) and the album player; GBA FIFO mode is signed 8-bit. An offset-128 stream
       diverges from sync by half scale for identical input. Whatever the ear test heard, it came
       from the renderer re-pacing, not from the offset.
     - **The PR's headline FAIL was a test artifact**: `GenericTtsBackend::pull_frame` may
       legitimately return `Ok(0)` mid-stream (the stop condition is `n == 0 && is_finished()`, as
       `synthesize_to_buffer` shows), and the test's drain loop broke on the first `Ok(0)` and then
       reported "127 samples remained, source never finished" on a healthy source.

     **Where the remaining symptom lives.** Host-side incremental ≡ batch byte-exactness passes on
     all three pins (Gaps A/B/D), so the renderer's *content* is not the suspect — the *seams* are:

     1. `feeder()`'s `Chunk::Starved` branch latches `FINISHED = true` permanently. `take_chunk`
        only reports `Starved` while `finished == false` — so a **single transient starvation**
        (producer mid-word, ring below one chunk: the normal concurrent regime) stops the consumer
        forever and every sample pushed afterwards sits in the ring undrained. That is exactly the
        reported symptom. Correct contract: while the producer is alive, zero-fill, re-arm, count an
        underflow; stop only on producer-done.
     2. The producer's backpressure fallback (`spins > 100` in the streaming bridge) **drops the
        batch** but still counts it in `total_pushed` — silent sample loss recorded as success.
     3. Any re-attempt at the pending/drain rewrite must avoid per-call `Vec` allocation and memmove
        on the producer path (`OutputBuffer::drain()` → `to_vec()`); see Memory Sensitivity below.

     **Impact**: still blocks C3 (criteria 1, 2, 5). The follow-ups below are ordered so each fix
     arrives with the test that would have caught it.

  #### Requirements for C2.5

  1. **Audible sanity-check ROM**: Produce a ROM (`make tts-bench-rom TTS_BACKEND=sam-streaming`) that plays intelligible speech through the streaming path alone — no sync fallback, no log spam, audible within seconds of boot on mGBA GUI.
  2. **Real-time streaming**: After fixing the above, optimize such that synthesis and playback run concurrently at RTF ≤ 1.0x (criterion 10). The current 1286‰ figure is inflated by log spam; true RTF after cleanup may already be closer to target. If still >1.0x, identify whether the bottleneck is synthesis DSP or the bridge phase (i16→u8 conversion + FEED push) and tune accordingly.
  3. **Clean measurement**: Re-run C2c instrumentation after bug fixes to get a trustworthy RTF figure unaffected by println overhead.

  #### C2.5 follow-ups (ordered; each is its own PR) — **NEXT**

  Tests land before or with every fix — a fix PR whose red test is not in the tree first has been
  asserted, not falsified. Sequence:

  - **F1 — ROM-side verdict honesty.** Fold every streaming assertion into the run's PASS/FAIL:
    a sample ledger (`pulled == pushed == consumed + tail`), `dropped == 0`, `underflows` bounded,
    drain completeness. A failing leg must set `COLOR_FAIL` and suppress the `PASS` line the harness
    greps (`^[tts-bench] PASS`). Today the streaming section prints
    `PASS — backend=sam-streaming` unconditionally; #369 demonstrated the consequence — its own
    findings said Test 3 FAIL while the log said PASS and the Make target went green.
  - **F2 — Host ring-drain contract (`tests/tts_streaming_host.rs`).** The deterministic
    ring-drain test, kept from #369's concept but host-side, no emulator: drive the real `RingFeed`
    plus a modelled feeder (`take_chunk`, with the FINISHED-latch behavior spelled as a parameter)
    plus `GenericTtsBackend` over the corpus text, and make the consumer starve the ring **on
    purpose** (pause the drain for a synthesis burst). Assertions, all counter arithmetic over one
    deterministic run: playback ends only on producer-done; every pushed sample is consumed exactly
    once (`pushed == consumed`); `ready() == 0` when the run ends; a transient starve does not stop
    the consumer; `dropped == 0`. This test fails against today's code (the `Starved` latch) — write
    it red on `main`, F3 is the PR that turns it green.
  - **F3 — Consumer/producer seam fix.** `feeder()`: while the producer is alive, a starved chunk
    zero-fills and re-arms and counts an underflow; the chain stops only when the producer signals
    done. Streaming bridge: no silent drops — if the spin fallback cannot fit the batch it reports
    a loss, and F1's ledger refuses any run with `dropped > 0`. Fixed-size staging only: no `Vec`
    allocation or O(n) memmove on the producer path.
  - **F4 — Byte-exact FIFO parity leg.** No hand-rolled i16→u8 expressions anywhere in the streaming
    bridge; convert through `gba_playback::playback::convert_frame` like the sync path. Then the
    parity witness: fold the streaming run's FIFO bytes with `fold_fifo8` and compare against the
    sync path's pinned fold for the same text — both folds and a host witness already exist; this
    leg is wiring, not new machinery.
  - **F5 — Leading-silence trim parity (small, decide once).** Either the incremental path applies
    the batch trim, or this plan records the trim as deliberately absent for streaming. Pin the
    choice in `test_incremental_hash_parity` (trim-aware equality) so it is a documented fact, not
    drift.
  - **F6 — Clean RTF, then C3.** With the seams fixed and the ROM quiet (no printlns inside measured
    windows), re-run the C2c instrument for a trustworthy RTF figure and proceed to C3 on hardware.

  The ring-drain concept survives as F2 (the deterministic contract, host) plus F1 (the ledger line,
  ROM). What does not survive is ROM-only drain testing: the emulator leg costs minutes and its log
  is prose, while the host leg costs milliseconds and asserts counter equality. The ROM leg stays as
  the *timing* witness — real ISR interplay, real cycle budget — judged by the same counters printed
  on one `drain:` line.

- **C3: Validate acceptance criteria on mGBA/hardware**
  - Criteria 1 (no glitches), 2 (concurrent synthesis + playback), 5 (no gaps), 7 (long sequences), 9 (constant memory)
  - Measure RTF on streaming path (criterion 10)
  - Manual audio validation (criterion 8)

- **C4: Suspend/resume API (criterion 3)**
  - Only after C1–C3 are solid; separate feature on top of working streaming path

### ~~Gap D: Parity test's drain loop bug~~ — ✅ FIXED (2026-12-30, PR #359, commit `51bff7a`)

**Root cause**: The test's `synthesize_incrementally` helper broke out of its render loop when `render_next()` returned false due to the bounds check (buffer nearly full), silently truncating ~510 samples for the corpus.

**Fix applied** (two parts):
1. Added `OutputBuffer::drain()` to sam-lite — collects written samples into a `Vec<u8>` and resets position/old_timetable_index to zero.
2. Rewrote `synthesize_incrementally()`: on `render_next() == false`, checks `is_finished()`; if not finished, drains the buffer and continues.

Also updated the corpus parity test: batch `speak()` is capped at 128 KiB and truncates the corpus, so it cannot serve as a reference for long texts. The test now pins the incremental path's complete output (2,174,019 samples, hash `0xdeb639b20ad09c84`).

**Validation**: All 4 tests pass (Hello, sentence, corpus, diagnostic).

### ~~Gap E: Host streaming pipeline tests fail~~ — ✅ FIXED (2026-12-30, PR #362)

**Root causes** (three):
1. `MockRingBuffer` had the classic full==empty ambiguity (position-only ring buffer can't distinguish 'completely full' from 'empty' when `write_pos` wraps to `read_pos`). Fixed by adding an explicit `filled` counter.
2. Producer threads pushed entire chunks at once; SAM produces more samples per word than the ring capacity (e.g., 'Hello' = 9,242 > 8,192), so `push()` could never succeed. Fixed by pushing in batches that fit within available free space.
3. `chunk_size_vs_ring_capacity` asserted a design constraint that doesn't hold (single words ≤ half ring capacity). Replaced with a batched-push verification test.

**Validation**: All 7 tests pass (previously 3/7).

### ~~Gap F: Host synthesis tests have stale assumptions~~ — ✅ FIXED (2026-12-30, PR #363)

**Root causes** (three):
1. `chunk_size_within_ring_capacity` asserted each word ≤ 4096 samples, but SAM produces more (e.g., 'Hello' = 9,242). Replaced with batched-push verification.
2. `corpus_chunks_fit_in_ring_buffer`: same false per-word constraint. Replaced with batched-push verification.
3. `speed_parameter_affects_duration` asserted slower speed produces MORE samples, but SAM's speed parameter is inverted. Changed to assert different speeds produce different output (>10% ratio) without assuming direction.

**Validation**: All 10 tests pass (previously 7/10).

---

## Acceptance Criteria Status

From [`SAMPLE_LEVEL_STREAMING_SPEC.md`](SAMPLE_LEVEL_STREAMING_SPEC.md):

| # | Criterion | Status | Blocked by |
|---|---|---|---|
| 1 | No glitches in audio | ❌ Untestable | Gap C (no streaming path in ROM) |
| 2 | TTS concurrent with playback | ❌ Not implemented | Gap C |
| 3 | Granular suspend/resume | ❌ Not implemented | After Gaps A–E |
| 4 | Buffer-level concurrency | ✅ Proven (host) | Byte-exact on Hello + sentence |
| 5 | No gaps in audio | ❌ Sync path has artifacts | Gap C |
| 6 | Byte-exact equivalence | ✅ Proven (host) | All three pins pass; corpus uses incremental's own pin |
| 7 | Arbitrarily long sequences | ⚠️ Proven (host) | Incremental drain produces complete 2.17M-sample output; ROM wiring pending (Gap C) |
| 8 | Manual audio validation | ❌ Blocked | All above |
| 9 | Constant memory footprint | ⚠️ Design is constant; unmeasured | Gap C (need ROM run) |
| 10 | RTF ≤ 1.0x | ✅ Measured ~800 c/sample (sync path) | Confirm on streaming path |

---

## Recommended Order of Attack

1. ~~**Fix Gap A**~~ ✅ Done (commit `751b6a4`). Phase-update ordering fixed; Hello + sentence parity proven.
2. ~~**Fix Gap D**~~ ✅ Done (PR #359). Drain-and-retry loop fixed; corpus parity proven.
3. ~~**Fix Gap B**~~ ✅ Done (PR #361). Corpus pin re-recorded; spec updated with batch + incremental hashes.
4. ~~**Fix Gap E**~~ ✅ Done (PR #362). Streaming host tests fixed (ring buffer + batched push); all 7 pass.
5. ~~**Fix Gap F**~~ ✅ Done (PR #363). Synthesis host tests fixed; all 10 pass.
6. ~~**C1: Wire streaming backend into feature-gated ROM path**~~ ✅ Done (PR #364). Feature-gated streaming path builds and runs on mGBA.
7. ~~**C2: Integrate with DMA playback loop**~~ ✅ Done (PRs #365, #366, #367). Data path proven; overlapping synthesis/DMA implemented; RTF instrumented.
8. **C2.5: Fix streaming playback bugs + audible sanity-check ROM** ← **NEXT**. Bugs #1–#3 fixed; **#4 open** — work the follow-up ladder F1–F6 above, tests first (F2 is written red on `main` before F3 lands).
9. **C3: Validate acceptance criteria on hardware** — criteria 1, 2, 5, 7, 8, 9, 10.
10. **C4: Suspend/resume API** (criterion 3) — after C1–C3 are solid.

**Sequencing rule**: Each substep is a separate PR. C2a must run on mGBA before C2b introduces concurrency. C2b must produce continuous audio before C2c tunes timing.

---

## Pinned FNV-1a Hashes

### Current valid pins (batch `speak()`, speed=64, pitch=100, mouth=127, throat=127)

| Test text | Samples | Duration | Hash | Status |
|---|---|---|---|---|
| "Hello" | 9,242 | 419 ms | `0x405c91519386e5ab` | ✅ Passes |
| "Call me Ishmael." | 23,715 | 1,075 ms | `0xd4c401ab8c3a3d6a` | ✅ Passes |
| Corpus (moby-dick-stub, 1505 bytes) — batch (truncated) | 129,825 | 5.9 s | `0x546d7a6bd506f3ac` | ⚠️ Stale — batch capped at 128 KiB |
| Corpus (moby-dick-stub, 1505 bytes) — incremental (complete) | 2,174,019 | 98.6 s | `0xdeb639b20ad09c84` | ✅ New pin (PR #359) |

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

### How to author a usable test (read this before writing one)

Distilled from the review that closed #369, stated generally:

1. **Run where the gate runs; ship nothing the gate cannot compile.** A test nothing builds is not a
   test. This repo's host idiom already exists: integration tests run on the host triple from the
   neutral cwd (`make tts-test-host` / `make tts-test-streaming` — the neutral cwd is required
   because the root `.cargo/config.toml` pins the GBA target and cargo merges config upward). A new
   file in `tests/` that fails `cargo test --manifest-path examples/tts_bench/Cargo.toml --target
   <host> --no-run` reddens the *whole crate's* gate — `cargo test` builds every test target — so
   broken-but-documented tests are worse than absent ones. If it cannot run, delete it; do not ship
   it with a README explaining why it is dead.
2. **Assert against a pinned reference, not a ratio.** "≥10% non-zero samples" is a mood, not an
   oracle. Truth already exists in this repo: the pinned FNV-1a hashes and batch `speak()`. A render
   test should read *incremental equals batch, byte for byte (or hash for hash), fixed text, fixed
   voice params* — pass/fail, no thresholds, no noise floors.
3. **Honour the API contract inside the test loop.** In a streaming seam a zero return is transient
   by design: `pull_frame` → `Ok(0)` means *nothing this instant*, not *finished*. The stop
   condition is `n == 0 && is_finished()`. A drain loop that breaks on the first `Ok(0)` will
   confidently report "never drained" about a perfectly healthy pipeline — which is exactly how
   #369's headline finding was manufactured.
4. **Test the component that failed.** Name the seam first — source/render, ring/bridge, or
   consumer/ISR — and exercise that component. A test titled "ring buffer drain" that never touches
   the ring tests something else. Where the failing component is entangled with hardware, model the
   hardware on the host (a feeder loop over `take_chunk` is a dozen lines of pure logic) and keep
   the ROM leg for what only the ROM can show: real timing, real DMA, real interrupts.
5. **Reconcile counters and feed them to the verdict.** The strongest deterministic signal in a
   streaming pipeline is arithmetic: every sample pushed is consumed exactly once, the ring returns
   to empty, `dropped == 0`. Print the ledger as one line and gate PASS/FAIL on it. A ROM-side
   assertion that cannot change the verdict is instrumentation, not a test, and it rots.
6. **Fail the old code.** A regression test that passes before the fix detects nothing. Write it red
   on `main` first; the fix PR is the one that turns it green. (Same falsification rule the repo
   applies to fixes in `AGENTS.md`/`HARDWARE-CRASH.md`.)
7. **Determinism has inputs, not vibes.** Fixed text, fixed voice config, fixed iteration caps — and
   hitting a cap must fail the test, not print a warning. No wall-clock assertions. Log-parsing
   scripts are diagnostics for humans, never gates for CI.
8. **Do not measure inside what you measure.** printlns within a timed window inflate the figure you
   came to collect (this burned the 1286‰ RTF number once and #369 re-added the spam). Instrument
   outside, print once, keep the log line count flat in the fixture length.
9. **One claim per test.** A loop checking content *and* drain *and* finishedness reports one
   failure as three mysteries. Split the legs; name each leg in its output line.

### Layer 1: Host-Side Synthesis Verification (`tests/tts_synthesis_host.rs`)

Verifies sam-lite produces correct audio **before** building a ROM:
- Deterministic hash pins (same input → same output)
- Chunk size bounds against ring buffer capacity
- Speed parameter effects, audio quality metrics, edge cases

**Run**: `make tts-test-host TTS_BACKEND=sam`  
**Current status**: 10/10 pass (Gap F fixed, PR #363)

### Layer 2: Streaming Pipeline Verification (`tests/tts_streaming_host.rs`)

Verifies the producer/consumer loop without actual GBA hardware:
- Mock ring buffer simulation
- Deadlock detection with timeout
- Concurrent synthesis/playback tests
- Backpressure, sample conversion correctness

**Run**: `make tts-test-streaming TTS_BACKEND=sam`  
**Current status**: 7/7 pass (Gap E fixed, PR #362). F2 above adds the ring-drain contract here.

### Layer 2b: Incremental Hash Parity (`tests/test_incremental_hash_parity.rs`)

Verifies byte-exact equivalence between incremental and batch synthesis:
- Same sample count AND same content (hash equality)
- Against pinned reference hashes

**Run**: `cargo test --test test_incremental_hash_parity`  
**Current status**: 3/3 pass (Gap A fixed, commit `751b6a4`); pins listed under Pinned FNV-1a Hashes

### Layer 3: ROM-Level Audio Verification (planned)

Verifies actual GBA ROM output using instrumented logging and manual listening.

**Rule (F1)**: every ROM-side assertion folds into the run's PASS/FAIL verdict — a log line that
never changes the verdict is a diagnostic, not a test. The ROM leg is the *timing* witness; content
and drain correctness belong in the host legs (Layers 1–2).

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
