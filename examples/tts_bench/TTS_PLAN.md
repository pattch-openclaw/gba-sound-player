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
- ❌ **Is glottis fast enough? Unknown.** The only synthesis measurement we have says ~42× real time.
- ❌ Audio output does not flow — synthesizes into a ring, then plays the ring (issue #319)
- ❌ The harness cannot yet tell synthesis apart from buffer draining — fix before measuring again

> **Correction, 2026-12-26.** An earlier revision of this plan concluded that glottis runs at ~0.76× RTF
> and is therefore fast enough, and closed the engine-selection track on that basis. **That was wrong**
> and has been withdrawn. The figure rested on measuring `Vec::drain` moving memory rather than synthesis:
> of the 32 pulls in the run, exactly one synthesized anything and the other thirty-one memmoved.
> Details and the corrected arithmetic are in
> [`findings/FINDINGS-PROFILING-STEPS-1-2.md`](findings/FINDINGS-PROFILING-STEPS-1-2.md).

**What survives from profiling steps 1–2:**
- ✅ **The cycle counter is sound.** A known-cost loop measures 3.5× its prediction — not a power of two,
  so no prescaler and no wrong quantity. Empty-window overhead is 35 cycles.
- ✅ **The scaffold's own overhead is small** — conversion, hashing, ring push and flow control together
  cost 6.8M cycles against a 1.56B total, and drift between the phase parts and the whole window is 0.0%.
- ❌ ~~Sustained synthesis runs at 0.76× RTF~~ — that was buffer draining. **Withdrawn.**

**The one real synthesis measurement**: pull 0, minus its own drain, is 1,544,989,202 cycles for 47,868
samples — **32,276 cycles per sample, ~42× real time, 97× over the budget estimate.** The original 125×
figure was roughly right.

---

## The Three Tracks

### Track 1: Audio Output (Flowing Producer/Consumer)

**Problem**: The scaffold synthesizes everything into a ring, then stops and plays the ring. glottis opens with ~9,474 samples of lead-in silence, so a 16,384-sample ring holds the lead-in plus only ~0.3s of speech. The engine synthesized the whole sentence (47,868 samples ≈ 2.17s), but only the ring's worth reaches the speaker.

**Goal**: Land a flowing producer/consumer path (the album player's shape) where synthesis and playback run concurrently, and the ring is a buffer rather than a one-shot container.

**⚠️ The budget figure this track was going to design against was wrong.** An earlier revision tabulated
a "steady-state pull" at 297,147 cycles = 76.3% of one audio period and concluded flow was arithmetically
viable. **That figure measured `Vec::drain`, not synthesis.** There is currently *no* measurement showing
that synthesis fits an audio period — the only real one (pull 0) implies ~42× real time, which does not.

**So Track 1 is blocked on Track 2.** Building a flowing producer against a rate we have not measured
would be designing against a guess, which is the thing this whole effort exists to stop doing. The flow
work (#319) is still needed and its shape is unchanged — but it cannot be validated until synthesis has
a trustworthy cost.

**Tracked as**: Issue #319 (flow), gated on Track 2 producing a real synthesis rate.

**Next steps**:
1. **Wait for Track 2.** A flowing path needs a measured synthesis rate to design against.
2. Then study the album player's producer/consumer shape (`examples/album_player/src/album_play_main.rs`)
   and adapt it: synthesis runs while the ring has room, playback drains concurrently.

---

### Track 2: Benchmarking (Trustworthy RTF Measurement)

**Status**: open, and this is the critical path. Steps 1–2 produced a sound counter and a clean phase
split, then a wrong conclusion — corrected in place rather than quietly edited.

**What survives** ([`findings/FINDINGS-PROFILING-STEPS-1-2.md`](findings/FINDINGS-PROFILING-STEPS-1-2.md)):

1. **The counter is sound.** A known-cost loop measures 3.5× its predicted cost — not a power of two, so
   no prescaler and no wrong quantity. Empty-window overhead is 35 cycles. Pull 0's window (1.545B) is
   below the 2³² wrap threshold, so it is a valid single reading.
2. **The scaffold's overhead is small.** Conversion, hashing, ring push and flow control together cost
   6.8M cycles against 1.56B; drift between phase parts and the whole window is 0.0%.

**What was withdrawn**: the claim that synthesis runs at 0.76× RTF. The window wrapped
`source.pull_frame()` — the *bridge's* method — and the bridge either synthesizes a whole sentence or
drains 512 samples from an already-built buffer, depending on internal state. Of the run's 32 pulls,
**exactly one synthesized anything**; the other thirty-one memmoved. The "steady state" of 580
cycles/sample was `Vec::drain`.

**The only real synthesis measurement**: pull 0 minus its own drain = 1,544,989,202 cycles for 47,868
samples → **32,276 cycles/sample, ~42× real time, 97× over the budget estimate.**

**Hypotheses ruled out earlier** (both recorded, both dead ends):
- **Allocator pressure**: untestable by swapping the global allocator — Rust allows one per program and
  agb declares one. See [`findings/FINDINGS-ALLOCATOR-INVESTIGATION.md`](findings/FINDINGS-ALLOCATOR-INVESTIGATION.md).
- **Vec growth in the sink**: from an 8 KiB start, reaching 47,868 samples takes 3 reallocs copying
  ~229 KB — microseconds, not seconds.

**The question, as it now stands:**

> Why does synthesizing one sentence cost 97× the arithmetic budget?

Not "why is the first pull slow" — that framing was itself an artefact of misreading which operation
each window measured. The honest question is about a single measured synthesis: 47,868 samples in 92
seconds of CPU.

**Four candidate explanations**, in the order they should be tested:

1. **The budget estimate is wrong about where the work is.** `_vtm.rs` has 42 libm call sites; only the
   obvious path was traced. Cheap to check from the bridge side.
2. **It is the front end.** glottis offers a structural split: `Speaker::sentence()` takes pre-tokenized
   phone tokens and skips normalization, dictionary lookup and LTS entirely. Time both paths over the
   same text — no vendored patching needed.
3. **mGBA scales this workload differently than the calibration loop.** The 3.5× calibration was a pure
   integer loop with no MMIO, no trait-object calls and no cache misses. Compare *relative* phase costs
   against a host `perf` run rather than absolute ones.
4. **The async bridge is pathological per sample.** Every sample goes through `write_sample` → a boxed
   future → a poll: 47,868 futures for one sentence. The module docs claim glottis never suspends for a
   real sink, but the *per-sample* cost of constructing and polling was never measured. This is the one
   most likely to be embarrassing, and it is fixable without touching glottis — drive its inner loop
   directly instead.

**Blocked on a harness fix first.** Nothing in the current harness distinguishes synthesis from draining,
which is how the wrong conclusion got written down. Before measuring again:
- Time synthesis separately from draining — expose which phase a pull performed, or call
  `synthesize_next` directly under its own window.
- Report *how many* syntheses a run performed alongside any per-sample figure.
- Prefer a denominator of samples *synthesized*, not samples *pushed*.

**Tracked as**: [`findings/LADDER-PROFILING-MEASUREMENT.md`](findings/LADDER-PROFILING-MEASUREMENT.md),
[`findings/FINDINGS-PROFILING-STEPS-1-2.md`](findings/FINDINGS-PROFILING-STEPS-1-2.md).

---

### Track 3: Engine Selection — REOPENED

> **Reopened 2026-12-26.** This track was closed on the claim that glottis sustains 0.76× RTF. That claim
> was wrong — it measured buffer draining, not synthesis — so the closure is withdrawn. glottis's
> feasibility is **unknown again**, and MBROLA's fallback value is live rather than dormant.

**Candidates:**
1. **glottis-tts** (current): formant synthesizer, 22,050 Hz native, fixed-point DSP hot path, float per-frame work
2. **MBROLA**: diphone engine, pull-based API, bounded internal buffer, int16 in/out but float prosody matching
3. **Formant synthesis (custom)**: minimal Klatt-style synthesizer, no dictionary, fixed phoneme rules

**Where each stands:**

| criterion | target | glottis |
|---|---|---|
| RTF | ≤ 1.0 with headroom | **unknown** — one measurement says ~42× over budget |
| Memory (EWRAM) | ≤ ~130 KB | not measured on target; `size -A` is owed |
| ROM footprint | a few MB | glottis's tables are ~807 KB (`dictdat` 495 KB + `KNOWN` 327 KB + formant table 3.6 KB) ✅ |
| Audio quality | intelligible | "Hello" clear on mGBA; full-utterance playback blocked by Track 1 ⚠️ |

**Decision is gated on Track 2.** If the four candidate explanations above resolve into something
fixable — a pathological bridge, front-end cost that pre-tokenization removes — glottis stays and this
closes again. If synthesis genuinely costs ~42× real time after those are ruled out, MBROLA becomes the
primary path rather than the fallback.

MBROLA's shape stays documented in [`DESIGNS.md`](DESIGNS.md) §6 — including the Mimbrola ESP32 precedent
that proves the ring-buffer pattern at microcontroller scale.

**Tracked as**: this section + [`DESIGNS.md`](DESIGNS.md) §6 (what the candidates actually do). The full candidate survey — five categories, ranked by feasibility, with sanoTTS ruled out on the ESP32-C3 evidence — is in `../../AUDIOBOOK-PLAYER.md` §0.

**One criterion was never measured at all**: the EWRAM figure. The design says ~130 KB of headroom and the
pool is 96 KiB, but nobody has run `size -A` on a glottis-linked image and recorded it. That is a small
piece of work (ladder step 5's memory check) and it belongs here rather than being assumed.

---

## Optimization Opportunities (Deferred)

These come **after** we know where the cost is. Track 2's attribution work is what tells us whether any
of them is worth doing — and right now we do not have a trustworthy cost to attribute.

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

**When to pursue**: Only if a measurement shows per-frame float is the bottleneck. There is currently no
trustworthy measurement either way — the withdrawn 0.76× figure was draining, not DSP — so this stays
deferred until Track 2 produces a real synthesis cost. Do not optimize against a number that has not
survived scrutiny (AGENTS.md gotcha 13: placement and cost are measured facts, not tidiness).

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

The order is forced, not preferred: **fix the harness, then measure, then decide.**

1. **Fix the harness so synthesis cannot be confused with draining.** Expose which phase a pull performed
   (or call `synthesize_next` under its own window), report how many syntheses a run performed alongside
   any per-sample figure, and prefer a denominator of samples *synthesized* over samples *pushed*. Without
   this, the next measurement can produce the same class of error.
2. **Measure synthesis cost properly** (Track 2). Four candidate explanations to test in order: budget
   estimate wrong about where the work is; front-end cost (via `Speaker::sentence()`'s pre-tokenized path);
   mGBA scaling this workload differently than the calibration loop; a pathological per-sample async bridge.
3. **Decide the engine** (Track 3) on that measurement. If it resolves into something fixable, glottis
   stays; if synthesis genuinely costs ~42× real time, MBROLA becomes primary.
4. **Then land the flowing producer/consumer path** (Track 1, #319) — gated on step 2, because designing a
   flow against an unmeasured rate is guessing.

---

## References

- **Design decisions and research findings**: [`DESIGNS.md`](DESIGNS.md) — the streaming seam (§1), per-backend clocks (§2), backend selection (§3), front-end memory (§4), memory placement (§5), engine research (§6), measurement discipline (§7), the corpus (§8), what landed where (§9)
- **Profiling ladder**: [`findings/LADDER-PROFILING-MEASUREMENT.md`](findings/LADDER-PROFILING-MEASUREMENT.md)
- **Allocator investigation**: [`findings/FINDINGS-ALLOCATOR-INVESTIGATION.md`](findings/FINDINGS-ALLOCATOR-INVESTIGATION.md)
- **FP/memory analysis**: [`findings/ANALYSIS-FP-MEMORY-PROFILE.md`](findings/ANALYSIS-FP-MEMORY-PROFILE.md)
- **Vendored engine deviations**: [`PATCHES.md`](PATCHES.md)
