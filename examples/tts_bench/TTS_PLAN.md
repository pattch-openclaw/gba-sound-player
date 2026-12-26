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

**Tracked as**: `LADDER-PROFILING-MEASUREMENT.md` (in this directory)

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

**Tracked as**: This section + `TTS-RESEARCH-STRATEGY.md` (at repo root, to be consolidated)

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

**Analysis** (from `findings/ANALYSIS-FP-MEMORY-PROFILE.md`):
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
3. **One plan of record**: this file (`TTS_PLAN.md`) consolidates all threads of work
4. **README.md is a concept document** — what the scaffold is, how to use it, not a planning document
5. **PATCHES.md stays** — documents vendored code deviations

**Current structure:**
```
examples/tts_bench/
  TTS_PLAN.md              ← this file (the plan of record)
  README.md                ← concept document (what the scaffold is)
  PATCHES.md               ← vendored code deviations
  LADDER-GLOTTIS-INTEGRATION.md  ← historical: steps 1–4 landed
  DESIGN-302-STREAMING-SEAM.md   ← historical: streaming seam design
  DESIGN-304-FRONTEND-MEMORY.md  ← historical: front-end memory design
  RESEARCH-STREAMING-SHAPE.md    ← historical: engine research
  LADDER-302-IMPLEMENTATION.md   ← historical: seam implementation ladder
  findings/
    FINDINGS-ALLOCATOR-INVESTIGATION.md
    ANALYSIS-FP-MEMORY-PROFILE.md
    LADDER-PROFILING-MEASUREMENT.md
```

**To be consolidated:**
- `TTS-RESEARCH-STRATEGY.md` (repo root) → merge relevant sections into this file, then delete
- `AUDIOBOOK-PLAYER.md` §0 (repo root) → references TTS work; update to point here

---

## Immediate Next Steps

1. **Fix the audio output** (Track 1): land the flowing producer/consumer path so the full utterance plays
2. **Verify the cycle counter** (Track 2, step 1): confirm the counter reads CPU cycles correctly
3. **Phase breakdown** (Track 2, step 2): measure feed vs synthesis vs ring push separately
4. **Consolidate docs**: merge `TTS-RESEARCH-STRATEGY.md` into this file, update `AUDIOBOOK-PLAYER.md` §0

---

## References

- **Landed work**: `LADDER-GLOTTIS-INTEGRATION.md` (steps 1–4)
- **Streaming seam design**: `DESIGN-302-STREAMING-SEAM.md`
- **Front-end memory design**: `DESIGN-304-FRONTEND-MEMORY.md`
- **Engine research**: `RESEARCH-STREAMING-SHAPE.md`
- **Profiling ladder**: `findings/LADDER-PROFILING-MEASUREMENT.md`
- **Allocator investigation**: `findings/FINDINGS-ALLOCATOR-INVESTIGATION.md`
- **FP/memory analysis**: `findings/ANALYSIS-FP-MEMORY-PROFILE.md`
