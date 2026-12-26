# TTS Plan of Record

**Status**: Active  
**Date**: 2026-12-26  
**Scope**: All TTS work in this repository — engine integration, audio output, benchmarking, optimization

This is the **single plan of record** for TTS work. It consolidates the threads that were previously scattered across multiple documents.

---

## Current State

**What's landed:**
- ✅ Measurement scaffold (`examples/tts_bench/`) with streaming seam, cycle counter, FNV pins
- ✅ glottis-tts vendored (commit `8ab2697f`, builds clean for thumbv4t)
- ✅ Front-end memory design (sentence splitting, 60-word cap, 96 KiB bump pool)
- ✅ GlottisSource bridge (async/sync, block-on executor)
- ✅ Corpus bake + pin check (`moby-dick-stub.txt`, FNV-1a verified on target)
- ✅ First audible milestone: "Hello" comes through clearly on mGBA

**What's open:**
- ❌ Audio output does not flow — synthesizes into a ring, then plays the ring (issue #319)
- ❌ The first pull costs 1.545B cycles (3,966× the audio period) — what is it made of?

**Resolved 2026-12-26** (profiling steps 1–2, see [`findings/FINDINGS-PROFILING-STEPS-1-2.md`](findings/FINDINGS-PROFILING-STEPS-1-2.md)):
the "125× slower than real time" figure was an aggregation artefact. It averaged one
1.545-billion-cycle first pull with 31 pulls of ~297k cycles each and reported the mean as a rate.
The steady state is **580 cycles/sample ≈ 0.76× RTF — faster than real time**, within 1.75× of the
budget estimate. The cycle counter is sound (calibration lands at 3.5× prediction, not a power of
two), and the scaffold's own overhead is **0.5%** of the total — conversion, hashing, ring push and
flow control together cost 6.8M cycles out of 1.56B.

---

## The Three Tracks

### Track 1: Audio Output (Flowing Producer/Consumer)

**Problem**: The scaffold synthesizes everything into a ring, then stops and plays the ring. glottis opens with ~9,474 samples of lead-in silence, so a 16,384-sample ring holds the lead-in plus only ~0.3s of speech. The engine synthesized the whole sentence (47,868 samples ≈ 1.1s), but only the ring's worth reaches the speaker.

**Goal**: Land a flowing producer/consumer path (the album player's shape) where synthesis and playback run concurrently, and the ring is a buffer rather than a one-shot container.

**Why first**: This is the structural gap that prevents the full utterance from playing. It also makes step 6's cycle harness meaningful — a one-shot ring cannot measure sustained synthesis rate.

**Tracked as**: Issue #319

**Next steps**:
1. Study the album player's producer/consumer shape (`examples/album_player/src/album_play_main.rs`)
2. Adapt it for TTS: synthesis runs while the ring has room, playback drains the ring concurrently
3. Remove the lead-in waste (the silence plays while later speech is synthesized)

---

### Track 2: Benchmarking (Trustworthy RTF Measurement)

**Status**: steps 1–2 done. The question they were asking has been answered, and it changed shape.

**What steps 1–2 found** ([`findings/FINDINGS-PROFILING-STEPS-1-2.md`](findings/FINDINGS-PROFILING-STEPS-1-2.md)):

1. **The counter is sound.** A known-cost loop measures 3.5× its predicted cost — not a power of two,
   so no prescaler and no wrong quantity; my per-iteration estimate was simply low. Empty-window
   overhead is 35 cycles.
2. **The scaffold's overhead is 0.5%.** `pull` is 99.5% of the walk; convert 62 c/sample, fold 344,
   push 5, flow ~0. Nothing in the harness was inflating the figure.
3. **The 125× figure was an aggregation artefact.** The first pull cost 1,545,286,349 cycles; the
   other 31 averaged ~297,147 each — **the first is 5,200× the rest**. Dividing the sum by the samples
   and calling it a rate turned a one-off cost into a number that looks like a sustained one.
4. **The steady state is 580 cycles/sample ≈ 0.76× RTF** — faster than real time, within 1.75× of the
   budget estimate's 0.44×. The estimate was directionally right; the aggregation was wrong.

**Hypotheses ruled out before this** (both recorded, both dead ends):
- **Allocator pressure**: untestable by swapping the global allocator — Rust allows one per program and
  agb declares one. See [`findings/FINDINGS-ALLOCATOR-INVESTIGATION.md`](findings/FINDINGS-ALLOCATOR-INVESTIGATION.md).
- **FP support / memory profile**: the budget says glottis should be comfortably real time, and the
  steady-state measurement now agrees. See [`findings/ANALYSIS-FP-MEMORY-PROFILE.md`](findings/ANALYSIS-FP-MEMORY-PROFILE.md).

**The question that remains** — narrower and better posed than the one this started from:

> What is the first pull's 1.545B cycles made of?

Not "why is synthesis too slow" (it isn't). glottis offers a structural split for this: `Speaker::sentence()`
takes pre-tokenized phone tokens and skips the front end entirely, so front-end cost (dictionary lookup,
letter-to-sound, `Utterance::build_in`) and DSP warm-up can be timed separately **without patching the
engine** — which matters, because steps 3+ of the old ladder would have meant instrumenting vendored code.

**Tracked as**: [`findings/LADDER-PROFILING-MEASUREMENT.md`](findings/LADDER-PROFILING-MEASUREMENT.md)
(steps 1–2 done; step 3 re-scoped as above) and
[`findings/FINDINGS-PROFILING-STEPS-1-2.md`](findings/FINDINGS-PROFILING-STEPS-1-2.md).

---

### Track 3: Engine Selection (glottis vs MBROLA vs alternatives)

**Problem**: glottis is integrated and produces audible speech, but the RTF figure is untrusted. If glottis is genuinely too slow for GBA, we need a fallback.

**Candidates:**
1. **glottis-tts** (current): formant synthesizer, 22,050 Hz native, fixed-point DSP hot path, float per-frame work
2. **MBROLA**: diphone engine, pull-based API, bounded internal buffer, int16 in/out but float prosody matching
3. **Formant synthesis (custom)**: minimal Klatt-style synthesizer, no dictionary, fixed phoneme rules

**Goal**: Decide whether to proceed with glottis, pivot to MBROLA, or build a custom formant synthesizer.

**Status after steps 1–2**: glottis stays. At ~0.76× RTF it is not the problem this track assumed it
was; MBROLA's fallback value is unchanged but no longer urgent.

**Tracked as**: this section + [`DESIGNS.md`](DESIGNS.md) §6 (what the candidates actually do). The full candidate survey — five categories, ranked by feasibility, with sanoTTS ruled out on the ESP32-C3 evidence — is in `../../AUDIOBOOK-PLAYER.md` §0, which stays as the reference for the fallback question.

**Decision criteria:**
- **RTF ≤ 1.0** (real-time or faster) with headroom for UI/rendering
- **Memory footprint**: EWRAM ≤ ~130 KB (leaves room for ring, UI state)
- **ROM footprint**: code + tables + corpus ≤ a few MB (cart space is abundant)
- **Audio quality**: intelligible speech, not necessarily natural-sounding

**Next steps**:
1. Complete the profiling ladder (Track 2) to understand where glottis's cost is
2. If glottis is genuinely too slow, evaluate MBROLA's shape and porting effort
3. If neither works, sketch a minimal formant synthesizer prototype

---

## Optimization Opportunities (Deferred)

These are potential optimizations, but they come **after** we know where the cost is:

### Float → Integer Conversion

**Question**: Would it be feasible to convert glottis's floating-point arithmetic operations to integer arithmetic?

**Analysis** (from [`findings/ANALYSIS-FP-MEMORY-PROFILE.md`](findings/ANALYSIS-FP-MEMORY-PROFILE.md) and [`DESIGNS.md`](DESIGNS.md) §6):
- glottis's per-sample DSP is **already fixed-point** (Q28 coefficients, Q27 signals, integer biquads)
- The float work is concentrated **per-frame** (every 32 samples), not per-sample
- ~3 `libm::powf` calls per frame (the expensive ones on ARM7TDMI)
- Table lookups for cos/exp (not libm): ~3 KiB of lookup tables in ROM

**Verdict**: The hot path is already integer. Converting the per-frame float work to integer would require:
- Replacing `libm::powf` with fixed-point approximations (possible, but requires care)
- Accepting some quality loss (the float work shapes prosody and formant transitions)

**When to pursue**: Only if the profiling ladder shows the per-frame float cost is the bottleneck. If it's not, this optimization is premature.

---

## Document Organization

**Principles:**
1. **All TTS docs live in `examples/tts_bench/`** — no TTS planning documents at the repo root
2. **Findings and results go in `findings/`** — investigation outcomes, analysis, measurement ladders
3. **Exactly one plan of record**: this file (`TTS_PLAN.md`) consolidates all threads of work
4. **One design document with focused sections**: `DESIGNS.md` holds every design decision and research finding, one section per concept — not ten documents
5. **README.md is a concept document** — what the scaffold is, how to use it, and where to find things; not a planning document
6. **PATCHES.md stays** — vendored code deviations, re-vendoring as a diff against the recorded SHA

**Current structure:**
```
examples/tts_bench/
  TTS_PLAN.md              ← this file (the plan of record)
  DESIGNS.md               ← design decisions and research findings, §1–§9
  README.md                ← concept document (what the scaffold is, where to look)
  PATCHES.md               ← vendored code deviations
  findings/
    FINDINGS-ALLOCATOR-INVESTIGATION.md
    ANALYSIS-FP-MEMORY-PROFILE.md
    LADDER-PROFILING-MEASUREMENT.md
```

**Deleted as obsolete**: the five per-issue design/research/ladder documents (`DESIGN-302-STREAMING-SEAM.md`, `DESIGN-304-FRONTEND-MEMORY.md`, `RESEARCH-STREAMING-SHAPE.md`, `LADDER-302-IMPLEMENTATION.md`, `LADDER-GLOTTIS-INTEGRATION.md`). Their substance is consolidated into `DESIGNS.md` §1–§6; their step-by-step commit plans described work that landed, and the code plus `PATCHES.md` is the record of it. `DESIGNS.md` §9 maps each piece of landed work to its PR and commits.

**Also deleted**: `TTS-RESEARCH-STRATEGY.md` (repo root). Its budget arithmetic (~113,000 cycles per phoneme under the 95% rule) and its framing correction ("TTS cannot be more expensive than a full codec") are recorded in `AUDIOBOOK-PLAYER.md` §0; its phase plan is complete and its outcome is recorded there too. No TTS planning document lives at the repo root.

---

## Immediate Next Steps

1. **Fix the audio output** (Track 1): land the flowing producer/consumer path. It now has two numbers
   to design against — a steady-state pull at **76% of one audio period** (fits, not comfortably) and a
   first pull at **3,966× the period** (would underflow instantly). Concurrency handles the first; the
   second needs a pre-roll before the chain arms, or a split first sentence.
2. **Attribute the first pull** (Track 2): front-end vs DSP warm-up, via `Speaker::sentence()`'s
   pre-tokenized path — no vendored patches needed.

---

## References

- **Design decisions and research findings**: [`DESIGNS.md`](DESIGNS.md) — the streaming seam (§1), per-backend clocks (§2), backend selection (§3), front-end memory (§4), memory placement (§5), engine research (§6), measurement discipline (§7), the corpus (§8), what landed where (§9)
- **Profiling ladder**: [`findings/LADDER-PROFILING-MEASUREMENT.md`](findings/LADDER-PROFILING-MEASUREMENT.md)
- **Allocator investigation**: [`findings/FINDINGS-ALLOCATOR-INVESTIGATION.md`](findings/FINDINGS-ALLOCATOR-INVESTIGATION.md)
- **FP/memory analysis**: [`findings/ANALYSIS-FP-MEMORY-PROFILE.md`](findings/ANALYSIS-FP-MEMORY-PROFILE.md)
- **Vendored engine deviations**: [`PATCHES.md`](PATCHES.md)
