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
- ❌ RTF measurement is 125x slower than real time (1.56B cycles for one sentence) — untrusted, needs investigation
- ❌ No trustworthy benchmark yet — correctness proven, but timing not measured with IRQ-off windows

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

**Problem**: The measured RTF is 125x slower than real time (1.56B cycles for one sentence ≈ 93 seconds). The arithmetic profile predicts ~0.44x RTF (faster than real time) — a ~98x gap between estimate and measurement.

**Hypotheses investigated and ruled out:**
1. **Allocator pressure**: Untestable by swapping the global allocator (Rust allows only one per program; agb already declares one). See `findings/FINDINGS-ALLOCATOR-INVESTIGATION.md`.
2. **FP support + memory profile**: The arithmetic profile says glottis should be comfortably real-time. See `findings/ANALYSIS-FP-MEMORY-PROFILE.md`.

**Goal**: Measure exactly where the compute budget is going, rather than guessing.

**Tracked as**: `findings/LADDER-PROFILING-MEASUREMENT.md`

**Next steps** (from the profiling ladder):
1. **Verify the cycle counter** with a known-cost loop (cheapest, most likely to explain the gap)
2. **Phase breakdown**: feed vs synthesis vs ring push
3. **Per-frame vs per-sample split**: separate float (per-frame) from DSP (per-sample)
4. **Front-end breakdown**: normalization, dictionary, LTS
5. **Synthesis loop instrumentation**: component-level profile (only if steps 1–4 don't explain the gap)

---

### Track 3: Engine Selection (glottis vs MBROLA vs alternatives)

**Problem**: glottis is integrated and produces audible speech, but the RTF figure is untrusted. If glottis is genuinely too slow for GBA, we need a fallback.

**Candidates:**
1. **glottis-tts** (current): formant synthesizer, 22,050 Hz native, fixed-point DSP hot path, float per-frame work
2. **MBROLA**: diphone engine, pull-based API, bounded internal buffer, int16 in/out but float prosody matching
3. **Formant synthesis (custom)**: minimal Klatt-style synthesizer, no dictionary, fixed phoneme rules

**Goal**: Decide whether to proceed with glottis, pivot to MBROLA, or build a custom formant synthesizer.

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

1. **Fix the audio output** (Track 1): land the flowing producer/consumer path so the full utterance plays
2. **Verify the cycle counter** (Track 2, step 1): confirm the counter reads CPU cycles correctly
3. **Phase breakdown** (Track 2, step 2): measure feed vs synthesis vs ring push separately

---

## References

- **Design decisions and research findings**: [`DESIGNS.md`](DESIGNS.md) — the streaming seam (§1), per-backend clocks (§2), backend selection (§3), front-end memory (§4), memory placement (§5), engine research (§6), measurement discipline (§7), the corpus (§8), what landed where (§9)
- **Profiling ladder**: [`findings/LADDER-PROFILING-MEASUREMENT.md`](findings/LADDER-PROFILING-MEASUREMENT.md)
- **Allocator investigation**: [`findings/FINDINGS-ALLOCATOR-INVESTIGATION.md`](findings/FINDINGS-ALLOCATOR-INVESTIGATION.md)
- **FP/memory analysis**: [`findings/ANALYSIS-FP-MEMORY-PROFILE.md`](findings/ANALYSIS-FP-MEMORY-PROFILE.md)
- **Vendored engine deviations**: [`PATCHES.md`](PATCHES.md)
