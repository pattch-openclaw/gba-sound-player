# Profiling and Measurement Ladder

**Status**: steps 1–2 executed; step 3 onward blocked on a harness fix  
**Correction, 2026-12-26**: step 2 produced a *wrong conclusion* that was later withdrawn. The window
wrapped the bridge's `pull_frame`, which either synthesizes a whole sentence or drains 512 samples from an
already-built buffer depending on internal state — and of the run's 32 pulls, exactly one synthesized
anything. The "steady-state" figure measured `Vec::drain`, not DSP. See
[`FINDINGS-PROFILING-STEPS-1-2.md`](FINDINGS-PROFILING-STEPS-1-2.md) for the corrected reading.

**What this means for the ladder below**: step 1 (verify the counter) is done and its result stands — the
counter reads CPU cycles. Step 2 (phase breakdown) ran cleanly but answered the wrong question, because
nothing in the harness distinguished synthesis from draining. **Before steps 3+ run, the harness must be
fixed** to time synthesis separately from draining and to report how many syntheses a run performed;
otherwise step 3 can reproduce the same class of error against a different denominator.
**Date**: 2026-12-26  
**Companion to**: [`TTS_PLAN.md`](../TTS_PLAN.md) (Track 2), `ANALYSIS-FP-MEMORY-PROFILE.md`, `FINDINGS-ALLOCATOR-INVESTIGATION.md`, [`DESIGNS.md`](../DESIGNS.md) §7 (measurement discipline)

## The Problem

The measured RTF is 125x slower than real time (1.56 billion cycles for one sentence ≈ 93 seconds). The arithmetic profile predicts ~0.44x RTF (faster than real time) — a **~98x gap** between estimate and measurement.

Two hypotheses have been investigated and ruled out:
1. **Allocator pressure**: Untestable by swapping the global allocator (Rust allows only one per program; agb already declares one). See `FINDINGS-ALLOCATOR-INVESTIGATION.md`.
2. **FP support + memory profile**: The arithmetic profile says glottis should be comfortably real-time. See `ANALYSIS-FP-MEMORY-PROFILE.md`.

This ladder proposes a sequence of PRs to **measure exactly where the compute budget is going**, rather than guessing.

---

## Ladder Overview

| Step | Title | Shape | Gate |
|------|-------|-------|------|
| 1 | Verify the cycle counter | Implementation + measurement | A known-cost loop measures within ±5% of expected cycles |
| 2 | Phase breakdown: front-end vs synthesis vs ring push | Implementation + measurement | Each phase's cost is reported separately; the sum matches the total |
| 3 | Per-frame vs per-sample split | Implementation + measurement | The float (per-frame) and DSP (per-sample) costs are reported separately |
| 4 | Front-end breakdown: normalization, dictionary, LTS | Implementation + measurement | Each front-end phase's cost is reported; the sum matches the front-end total |
| 5 | Synthesis loop instrumentation | Research + measurement | A cycle-accurate profile of the DSP loop (if mGBA supports it) or a hardware run |

Steps 1–2 are the cheapest and most likely to explain the gap. Step 3 refines the split. Steps 4–5 are deeper investigations if the first three don't explain the discrepancy.

---

## Step 1: Verify the Cycle Counter

**Goal**: Confirm that `CycleCounter` is reading CPU cycles correctly, not garbage or a different quantity.

**Why first**: The counter borrows timer0/timer1, which are *also* the audio chain's timers. If the counter is misconfigured (e.g. it's counting timer overflows instead of CPU cycles, or it's wrapping mid-synthesis), every measurement after it is suspect.

**Files touched**:
- `examples/tts_bench/src/main.rs` — add a calibration witness before the synthesis loop

**Changes**:
1. Add a tight loop with a known iteration count (e.g. 10,000 iterations of a simple integer operation).
2. Measure the cycles with `CycleCounter` before and after the loop.
3. Compute the expected cycles: iterations × cycles_per_iteration (estimated from the assembly or measured on host).
4. Print both figures and compare.

**Example witness**:
```rust
// Calibration: measure a known-cost loop
let cal_start = synth_counter.read();
let mut acc = 0u32;
for i in 0..10_000 {
    acc = acc.wrapping_add(i);
}
let cal_end = synth_counter.read();
let cal_cycles = cal_end.wrapping_sub(cal_start);

// Expected: ~5 cycles per iteration (load, add, store, loop overhead)
let expected_cycles = 10_000 * 5;
agb::println!(
    "[tts-bench] calibration: {} cycles measured, {} expected (ratio {:.2})",
    cal_cycles,
    expected_cycles,
    cal_cycles as f32 / expected_cycles as f32
);

// If the ratio is within ±5%, the counter is correct.
// If it's way off, the counter is reading something else.
```

**Gate**: The calibration witness prints a ratio within ±5% of 1.0. If it's outside that range, the counter is wrong and must be fixed before any other measurement is trusted.

**Commit message**: `tts_bench: verify the cycle counter with a known-cost loop`

---

## Step 2: Phase Breakdown — Front-End vs Synthesis vs Ring Push

**Goal**: Measure the cost of each phase separately, rather than one big "synthesis" number.

**Why second**: The current measurement wraps the entire drain loop (feed → synthesize → push to ring). If the front-end work (text normalization, dictionary lookup, letter-to-sound) is expensive, or if the ring push has unexpected overhead, we wouldn't see it in the aggregate figure.

**Files touched**:
- `examples/tts_bench/src/main.rs` — add cycle counters around each phase
- `examples/tts_bench/src/backend_glottis.rs` — optionally expose phase boundaries (if the bridge needs to report them)

**Changes**:
1. Measure the cost of `source.feed(SMOKE_TEXT)` separately.
2. Measure the cost of the synthesis loop (`pull_frame` calls) separately.
3. Measure the cost of the ring push (`convert_frame` + `push_bytes`) separately.
4. Print each phase's cost and the total, and verify the sum matches.

**Example witness**:
```rust
// Phase 1: feed
let feed_start = synth_counter.read();
source.feed(SMOKE_TEXT)?;
let feed_end = synth_counter.read();
let feed_cycles = feed_end.wrapping_sub(feed_start);

// Phase 2: synthesis (the drain loop)
let synth_start = synth_counter.read();
loop {
    // ... pull_frame, convert_frame, push_bytes ...
}
let synth_end = synth_counter.read();
let synth_cycles = synth_end.wrapping_sub(synth_start);

// Phase 3: ring push (already inside the synthesis loop, but measure it separately)
// This requires instrumenting the loop body to time each operation.

agb::println!(
    "[tts-bench] phase breakdown: feed={} cycles, synthesis={} cycles, total={} cycles",
    feed_cycles,
    synth_cycles,
    feed_cycles + synth_cycles
);
```

**Gate**: The sum of the phases matches the total (within rounding error). Each phase's cost is reported separately. If one phase dominates (e.g. front-end is 90% of the cost), that's the bottleneck.

**Commit message**: `tts_bench: break down the measurement into feed, synthesis, and ring push phases`

---

## Step 3: Per-Frame vs Per-Sample Split

**Goal**: Separate the float (per-frame) cost from the DSP (per-sample) cost.

**Why third**: The arithmetic profile predicts ~2.9M cycles/s for per-frame float and ~4.4M cycles/s for per-sample DSP. If the measurement shows a different split, that tells us which part of the estimate is wrong.

**Files touched**:
- `examples/tts_bench/vendor/glottis-tts/src/_vtm.rs` — add cycle counters around `frame()` and `step()` (requires patching vendored code, but this is a measurement-only patch)
- `examples/tts_bench/PATCHES.md` — document the patch

**Changes**:
1. Patch `_vtm.rs` to measure the cost of `frame()` (the per-frame float work) and `step()` (the per-sample DSP).
2. Accumulate the totals across all frames/samples.
3. Print both figures and their sum.

**Example patch** (conceptual):
```rust
// In _vtm.rs, add a static counter:
static mut FRAME_CYCLES: u64 = 0;
static mut SAMPLE_CYCLES: u64 = 0;

// In frame():
let start = cycle_counter_read();
// ... existing frame() work ...
let end = cycle_counter_read();
unsafe { FRAME_CYCLES += (end - start) as u64 };

// In step():
let start = cycle_counter_read();
// ... existing step() work ...
let end = cycle_counter_read();
unsafe { SAMPLE_CYCLES += (end - start) as u64 };

// At the end, print:
agb::println!(
    "[tts-bench] per-frame: {} cycles, per-sample: {} cycles",
    unsafe { FRAME_CYCLES },
    unsafe { SAMPLE_CYCLES }
);
```

**Gate**: The per-frame and per-sample costs are reported separately. If the per-frame cost is much higher than predicted (~2.9M cycles/s), that's where the estimate is wrong. If the per-sample cost is much higher, the DSP loop is more expensive than expected.

**Commit message**: `tts_bench: split the synthesis cost into per-frame (float) and per-sample (DSP)`

---

## Step 4: Front-End Breakdown — Normalization, Dictionary, LTS

**Goal**: Measure the cost of each front-end phase separately.

**Why fourth**: If step 2 shows the front-end is expensive, this step tells us *which part* of the front-end is the bottleneck (text normalization, dictionary lookup, or letter-to-sound).

**Files touched**:
- `examples/tts_bench/vendor/glottis-tts/src/lib.rs` — add cycle counters around `read_english`, `word_tokens`, `morph_word`, `lts_tokens` (requires patching vendored code)
- `examples/tts_bench/PATCHES.md` — document the patch

**Changes**:
1. Patch `lib.rs` to measure the cost of each front-end phase.
2. Accumulate the totals across all words in the sentence.
3. Print each phase's cost and the total.

**Gate**: Each front-end phase's cost is reported separately. If one phase dominates (e.g. dictionary lookup is 80% of the front-end cost), that's where to optimize.

**Commit message**: `tts_bench: break down the front-end cost into normalization, dictionary, and LTS`

---

## Step 5: Synthesis Loop Instrumentation

**Goal**: A cycle-accurate profile of the DSP loop (the resonators, noise generation, glottal pulse).

**Why last**: This is the deepest investigation, and it may require hardware instrumentation or a cycle-accurate emulator. It's only worth doing if steps 1–4 don't explain the gap.

**Files touched**:
- `examples/tts_bench/vendor/glottis-tts/src/_vtm.rs` — add fine-grained cycle counters around each resonator, the noise generator, the glottal pulse
- `examples/tts_bench/PATCHES.md` — document the patch

**Changes**:
1. Patch `_vtm.rs` to measure the cost of each component in the DSP loop.
2. Print a breakdown: cascade resonators, parallel resonators, noise, glottal, mixing.
3. Compare to the estimate (~200 cycles per sample).

**Gate**: A detailed profile of the DSP loop is available. If the measured cost is much higher than ~200 cycles/sample, that tells us which component is expensive.

**Commit message**: `tts_bench: instrument the synthesis loop at the component level`

---

## Execution Order

1. **Step 1** (verify the counter) — cheapest, most likely to explain the gap
2. **Step 2** (phase breakdown) — if the counter is correct, this tells us which phase is expensive
3. **Step 3** (per-frame vs per-sample) — refines the split within synthesis
4. **Step 4** (front-end breakdown) — only if step 2 shows the front-end is expensive
5. **Step 5** (synthesis loop instrumentation) — only if steps 1–4 don't explain the gap

Each step builds on the previous one. If step 1 finds the counter is wrong, fix it and re-run the measurement before proceeding. If step 2 shows the front-end is 90% of the cost, skip step 3 and go straight to step 4.

---

## What This Ladder Does NOT Do

- **It does not optimize anything yet.** The goal is to *measure* where the cost is, not to fix it. Optimization comes after we know what to fix.
- **It does not patch glottis for performance.** The patches in steps 3–5 are measurement-only (cycle counters), not algorithmic changes.
- **It does not assume the estimate is correct.** The arithmetic profile predicts ~0.44x RTF, but the measurement says 125x. This ladder treats both as hypotheses to test, not facts.

---

## Expected Outcomes

After this ladder completes, we will know:
1. Whether the cycle counter is reading correctly (step 1)
2. Which phase of the pipeline is expensive (step 2)
3. Whether the per-frame or per-sample cost is higher than predicted (step 3)
4. Which part of the front-end is the bottleneck, if any (step 4)
5. A detailed profile of the DSP loop, if needed (step 5)

With that information, we can decide whether to:
- Fix a measurement bug (if the counter is wrong)
- Optimize the front-end (if it's the bottleneck)
- Optimize the DSP loop (if it's more expensive than predicted)
- Pivot to MBROLA (if glottis is genuinely too slow and the estimate was wrong)
