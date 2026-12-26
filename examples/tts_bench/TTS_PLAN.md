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
- ❌ **The first pull costs 92 seconds of CPU** (1.545B cycles) — a latency problem, not a
  throughput one, and now the single biggest obstacle to usable speech

**Resolved 2026-12-26** (profiling steps 1–2, see [`findings/FINDINGS-PROFILING-STEPS-1-2.md`](findings/FINDINGS-PROFILING-STEPS-1-2.md)):
the "125× slower than real time" figure was an aggregation artefact. It averaged one
1.545-billion-cycle first pull with 31 pulls of ~297k cycles each and reported the mean as a rate.
The steady state is **580 cycles/sample ≈ 0.76× RTF — faster than real time**, within 1.75× of the
budget estimate. The cycle counter is sound (calibration lands at 3.5× prediction, not a power of
two), and the scaffold's own overhead is **0.5%** of the total — conversion, hashing, ring push and
flow control together cost 6.8M cycles out of 1.56B.

**The feasibility question is answered: glottis is fast enough.** Sustained synthesis runs at 0.76×
real time with 23.7% of each audio period to spare. What remains is not "can it keep up" but "why
does the first sample take 92 seconds to arrive" — a different problem, and a tractable one.

---

## The Three Tracks

### Track 1: Audio Output (Flowing Producer/Consumer)

**Problem**: The scaffold synthesizes everything into a ring, then stops and plays the ring. glottis opens with ~9,474 samples of lead-in silence, so a 16,384-sample ring holds the lead-in plus only ~0.3s of speech. The engine synthesized the whole sentence (47,868 samples ≈ 2.17s), but only the ring's worth reaches the speaker.

**Goal**: Land a flowing producer/consumer path (the album player's shape) where synthesis and playback run concurrently, and the ring is a buffer rather than a one-shot container.

**The budget it has to fit** (measured, not estimated):

| | cycles | share of one 389,632-cycle period |
|---|---|---|
| steady-state pull (512 samples = one chunk) | ~297,147 | **76.3%** |
| headroom for the ISR, UI and everything else | 92,485 | 23.7% |
| first pull | 1,545,286,349 | **3,966×** |

The steady state fits — comfortably under the repo's 95%-of-period rule, with 73,003 cycles to spare.
A flowing producer is therefore *arithmetically* viable: one pull per period, each inside the period.

**But the first pull breaks it outright.** At 3,966× the period it would starve the ring for ~92
seconds before a single sample reached the speaker. Concurrency does not help — the producer has to
catch up *before* the consumer can start. So Track 1 now has two sub-problems, and only the first is
about flow:

1. **Flow** (the original #319): synthesis and playback run concurrently so more than a ring's worth plays.
2. **First-sample latency**: the 92-second stall has to go away, or no amount of flow fixes what the
   listener hears first.

**Tracked as**: Issue #319 (flow); the latency question is new and belongs with Track 2's attribution work.

**Next steps**:
1. Study the album player's producer/consumer shape (`examples/album_player/src/album_play_main.rs`)
2. Adapt it for TTS: synthesis runs while the ring has room, playback drains the ring concurrently
3. Remove the lead-in waste (the silence plays while later speech is synthesized)
4. **Decide how to pay the first pull's cost** — see Track 2. Options in rough order of preference:
   - Attribute it first (Track 2), because the fix depends on what it is
   - If front-end: pre-tokenize at bake time and feed `Speaker::sentence()` directly
   - If DSP warm-up: a pre-roll that synthesizes into a discarded buffer before the chain arms,
     so the stall happens while the boot screen is up rather than mid-sentence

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

> What is the first pull's 1.545B cycles made of, and why does it cost 56× a steady-state sample?

**Why this matters more than it first appeared.** Reframed as latency rather than throughput, the
first pull is **92 seconds of CPU before the first sample reaches the speaker** — and 168× the entire
rest of the run (the other 31 pulls together cost 0.55 s). No flowing producer fixes that; the
producer has to catch up before the consumer can start. It is now the biggest obstacle between this
scaffold and usable speech, ahead of #319's flow problem.

**What we have ruled out as the explanation:**

- **Counter artefact.** The window is 1.545B cycles, below the 2³² wrap threshold (4.295B), so it is a
  valid single reading and not an alias. The counter calibrated at 3.5× on a known loop.
- **Vec growth in the sink.** The sink pushes one sample at a time into a `Vec`, but from an 8 KiB
  initial capacity that reaches 47,868 samples in **3 reallocs** copying ~229 KB total — microseconds,
  not seconds.
- **The scaffold's overhead.** Measured at 0.5% of the walk (Track 2, finding 2).

**What that leaves**, and why it is a real question rather than a shrug: the first pull produces 47,868
samples for **32,282 cycles each**, against a steady state of 580. Something happens once, at the
start, that does not happen again — and it is not allocation.

glottis offers a structural split to find out: `Speaker::sentence()` takes pre-tokenized phone tokens
and skips the front end entirely, so front-end cost (dictionary lookup, letter-to-sound,
`Utterance::build_in`) and DSP warm-up can be timed separately **without patching the engine** — which
matters, because steps 3+ of the old ladder would have meant instrumenting vendored code.

**Tracked as**: [`findings/LADDER-PROFILING-MEASUREMENT.md`](findings/LADDER-PROFILING-MEASUREMENT.md)
(steps 1–2 done; step 3 re-scoped as above) and
[`findings/FINDINGS-PROFILING-STEPS-1-2.md`](findings/FINDINGS-PROFILING-STEPS-1-2.md).

---

### Track 3: Engine Selection — CLOSED for v1 (glottis chosen)

**Status: decided.** glottis-tts is the engine. It sustains **0.76× RTF** with 23.7% of each audio
period spare, which clears the decision criterion (RTF ≤ 1.0 with headroom) on measured numbers rather
than estimates.

This track existed because the RTF figure was untrusted and glottis might have been too slow. That
question is answered, so the track is closed rather than merely paused: **no further engine evaluation
is planned.** MBROLA's shape stays documented in [`DESIGNS.md`](DESIGNS.md) §6 — including the Mimbrola
ESP32 precedent that proves the ring-buffer pattern at microcontroller scale — as the record of what a
fallback would look like, not as scheduled work.

**What would reopen it**: a measurement showing sustained synthesis cannot fit the audio period even
after the first-pull cost is addressed. Nothing currently suggests that; the steady state has 23.7%
to spare.

**The criteria it was judged against**, and how it did:

| criterion | target | measured |
|---|---|---|
| RTF | ≤ 1.0 with headroom | **0.76×** — 23.7% of each period spare ✅ |
| Memory (EWRAM) | ≤ ~130 KB | not yet measured on target — `size -A` is owed |
| ROM footprint | a few MB | glottis's tables are ~807 KB (`dictdat` 495 KB + `KNOWN` 327 KB + formant table 3.6 KB) ✅ |
| Audio quality | intelligible | "Hello" clear on mGBA; full-utterance playback blocked by Track 1 ⚠️ |

**One criterion is still owed**: the EWRAM figure. The design says ~130 KB of headroom and the pool is
96 KiB, but nobody has run `size -A` on a glottis-linked image and recorded it. That is a small piece
of work (ladder step 5's memory check) and it belongs here rather than being assumed.

**Tracked as**: this section + [`DESIGNS.md`](DESIGNS.md) §6 (what the candidates actually do). The full candidate survey — five categories, ranked by feasibility, with sanoTTS ruled out on the ESP32-C3 evidence — is in `../../AUDIOBOOK-PLAYER.md` §0.

---

## Optimization Opportunities (Deferred)

These come **after** we know where the cost is. The first-pull attribution (Track 2) is what tells us
whether any of them is worth doing.

### First-Pull Cost — the one that matters now

Not an optimization in the usual sense: 92 seconds of startup latency makes the product unusable
regardless of how good the steady state is. Attributing it comes first; the fix follows from what it
turned out to be. See Track 1's step 4 and Track 2's remaining question.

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

**When to pursue**: Only if a measurement shows per-frame float is the bottleneck. **Current evidence
says it is not**: at 0.76× RTF with 23.7% of the period spare, there is no budget problem for this to
solve. It would be optimization in search of a problem — the kind this repo's discipline exists to
prevent (AGENTS.md gotcha 13: placement and cost are measured facts, not tidiness).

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

The order matters: **attribute the first pull before building the flowing path**, because what it turns
out to be decides whether flow alone is enough.

1. **Attribute the first pull** (Track 2). Front-end vs DSP warm-up, via `Speaker::sentence()`'s
   pre-tokenized path — no vendored patches needed. Three explanations are already ruled out (counter
   artefact, Vec growth, scaffold overhead), so this is a real question with a bounded answer.
2. **Fix the first-sample latency** (Track 1 step 4). The fix follows from step 1: pre-tokenize at bake
   time if it is front-end; a pre-roll before arming if it is DSP warm-up.
3. **Land the flowing producer/consumer path** (Track 1, #319). Arithmetically viable now — a steady pull
   is 76.3% of one period — but it only becomes audible once step 2 removes the stall in front of it.

Steps 2 and 3 are independent enough to land in either order if step 1 shows they do not interact.

---

## References

- **Design decisions and research findings**: [`DESIGNS.md`](DESIGNS.md) — the streaming seam (§1), per-backend clocks (§2), backend selection (§3), front-end memory (§4), memory placement (§5), engine research (§6), measurement discipline (§7), the corpus (§8), what landed where (§9)
- **Profiling ladder**: [`findings/LADDER-PROFILING-MEASUREMENT.md`](findings/LADDER-PROFILING-MEASUREMENT.md)
- **Allocator investigation**: [`findings/FINDINGS-ALLOCATOR-INVESTIGATION.md`](findings/FINDINGS-ALLOCATOR-INVESTIGATION.md)
- **FP/memory analysis**: [`findings/ANALYSIS-FP-MEMORY-PROFILE.md`](findings/ANALYSIS-FP-MEMORY-PROFILE.md)
- **Vendored engine deviations**: [`PATCHES.md`](PATCHES.md)
