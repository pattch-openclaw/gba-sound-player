# TTS Engine Research Strategy for GBA Audiobook Player

**Status**: Research plan for AUDIOBOOK-PLAYER.md §0  
**Date**: 2026-12-23 (revised)  
**Goal**: Determine whether a no_std Rust TTS engine can run in real time on ARM7TDMI (GBA), or sketch a minimal implementation path if none exists.

---

## Executive Summary — The Correct Framing

**The user's correction is right**: "TTS must be dramatically lighter than a full codec" was the wrong framing. The correct framing is:

> **TTS cannot be more expensive than a full codec.**

This repo has already proven that codecs are feasible on ARM7TDMI:
- **ULI2 decode**: 90.2% of one audio period (32 kHz) — tight but real-time
- **FLAC decode**: 35.8% worst frame (16 kHz) — comfortable headroom

**The critical insight**: Pushing audio samples to the DMA ring is nearly free. The expensive part is *decoding* or *synthesizing*. If TTS synthesis fits within the same budget as a codec decoder, it's viable.

**Measured budgets from this project**:
- At 16 kHz (FLAC arm): one period = 573,440 cycles
- FLAC worst frame: ~205,000 cycles (35.8%)
- **Headroom under the 95% rule**: ~339,000 cycles per period (59.2%)

**What this means for TTS**:
- If TTS synthesizes one word every ~7 periods (typical speech rate: ~150 wpm), it has **~339,000 cycles per word** on average
- At 3 phonemes per word: **~113,000 cycles per phoneme**
- A rough formant synthesizer estimate: ~16,000 cycles per phoneme (5 formants × 800 samples × 2 multiplies)

**Conclusion**: The budget is not the bottleneck. A lightweight TTS engine should fit comfortably within what this hardware can already do for codec decoding.

---

## The Three Questions That Matter

Per the user's framing:

1. **Can TTS run on the target hardware?**  
   → Yes, if it fits within the codec decode budget (~35–90% of a period depending on sample rate).

2. **Does TTS generate audio at an appropriate pace?**  
   → Real-time speech is ~150 wpm. At 16 kHz, that's one word every ~7 periods. The budget above shows this is feasible.

3. **Can we tune sample rate / fidelity if needed?**  
   → Yes. Start at 16 kHz (proven by FLAC arm). Drop to 8 kHz if CPU or memory becomes tight. The audio quality trade-off is acceptable for intelligible speech.

---

## Phase 0a: Landscape Survey (1 session, not weeks)

**The user is right**: this should be doable in one focused session, not a multi-week investigation.

### Task 1: Crates.io and GitHub Search (30–60 minutes)

**Search terms**:
- `tts`, `speech-synthesis`, `text-to-speech`
- `formant`, `phoneme`, `concatenative`
- `no_std tts`, `embedded speech`
- `rust tts no_std`

**What to look for**:
1. **Existing no_std Rust TTS crates** (likely empty, but verify quickly)
2. **Experimental/embedded-focused projects** on GitHub
3. **Any port attempts** of C TTS engines to Rust

**Deliverable**: A one-page research log (`TTS-LANDSCAPE.md`) with:
- Every crate/project found (likely 0–3 results)
- Why each is unsuitable (std dependency, memory footprint, etc.)
- **Expected outcome**: No suitable existing engine. This is the most likely result.

**Time estimate**: 1 hour. If nothing is found in 30 minutes, move on.

---

### Task 2: Study SanoTTS Architecture (1–2 hours)

**Repository**: https://github.com/Ampixa/sanoTTS (C implementation)

**What to analyze** (quick scan, not a deep dive):
1. **Synthesis approach**: Formant-based? Concatenative? Hybrid?
2. **Phoneme dictionary size**: How much ROM does it need?
3. **Memory layout**: What fits in RAM vs ROM?
4. **CPU cost per phoneme/word**: Any benchmarks or cycle counts?

**Deliverable**: A brief analysis (`SANO-TTS-NOTES.md`) with:
- Architecture overview (1–2 paragraphs)
- Memory footprint estimate
- Key algorithmic insights that could inform a Rust implementation

**Action**: Clone and build SanoTTS on desktop. Measure:
- Code size (compiled binary)
- RAM usage during synthesis
- Real-time factor on desktop (seconds of audio per second of CPU time?)

**Time estimate**: 2 hours. This is reference material, not a porting target.

---

### Task 3: Quick Literature Check (30 minutes)

**Search for**:
1. **Formant synthesizers** with published algorithms (Klatt, EPDC)
2. **Embedded TTS papers** ("TTS on microcontrollers", "low-memory speech synthesis")

**Deliverable**: A brief summary (`TTS-ALGORITHMS.md`) with:
- Which algorithms are feasible for 256 KB RAM + 16 MHz CPU
- Memory requirements (code + tables + working buffers)
- References to papers/code

**Time estimate**: 30 minutes. This is a sanity check, not a comprehensive review.

---

## Phase 0b: Feasibility Assessment (1–2 sessions)

### Task 4: Prototype a Minimal Formant Synthesizer (2–4 hours)

**Goal**: Build a proof-of-concept formant synthesizer in Rust (no_std) that can synthesize a few phonemes.

**Why this matters**: Even if we don't ship it, building one tells us:
- How many cycles per phoneme on ARM7TDMI
- What memory layout works
- Where the bottlenecks are

**Approach**:
1. **Start with a simple Klatt-style cascade formant synthesizer**:
   - 3–5 formants (resonators) in series or parallel
   - Glottal source (pulse train for voiced, noise for unvoiced)
   - Fixed phoneme rules (no dictionary yet)

2. **Implement in pure Rust, no_std**:
   - No allocation on the synthesis path
   - Caller-owned state and output buffers (like `uli-lite`)
   - Integer/fixed-point arithmetic only

3. **Benchmark on desktop first**:
   - Measure cycles per phoneme (scale to 16.78 MHz)
   - Estimate memory footprint (code + tables)

4. **Port to GBA** (if desktop prototype is promising):
   - Build for `thumbv4t-none-eabi`
   - Measure actual cycle cost on mGBA or hardware
   - Test audio quality

**Deliverable**: 
- A minimal Rust crate (`tts-formant-proto/`) with a working synthesizer
- Benchmark results: cycles/phoneme, memory usage, audio quality samples
- Decision: is this approach viable?

**Success criteria**:
- Synthesize 10–20 phonemes intelligibly
- Fit within 50–100 KB code + tables
- Cycle cost ≤ 50,000 cycles per phoneme (rough estimate; refine after measurement)

**Time estimate**: 4 hours for the prototype. If it works, we're done with research.

---

### Task 5: Estimate GBA Performance Budget (30 minutes)

**Given** (from this repo's measurements):
- Audio period at 16 kHz: 573,440 cycles
- FLAC worst frame: ~205,000 cycles (35.8%)
- Headroom under the 95% rule: ~339,000 cycles per period

**Real-time constraint**:
- A word takes ~200–300 ms to speak (average)
- At 16 kHz, that's 3,200–4,800 samples = 6–9 periods
- If TTS synthesizes one word every 6–9 periods, it has **~339,000 cycles per word**

**Phoneme budget**:
- Average English word: 2–4 phonemes
- Budget per phoneme: **~113,000 cycles** (very generous)

**Question**: Does a formant synthesizer fit in this budget?

**Action**: 
- Measure the prototype's cycle cost per phoneme
- If it fits → proceed to full implementation
- If it doesn't → optimize (simplify formant model, reduce sample rate, etc.) or abandon

**Time estimate**: 30 minutes. This is arithmetic on measured numbers.

---

### Task 6: Memory Footprint Assessment (30 minutes)

**GBA memory budget for TTS**:
- **ROM**: Text storage (~1–2 MB for a book) + phoneme dictionary + voice pack
- **EWRAM**: Synthesis state, working buffers, audio ring buffer
- **IWRAM**: Hot synthesis kernels (if hand-written ARM assembly is needed)

**Estimates**:
| Component | Size | Notes |
|---|---|---|
| Formant synthesizer code | 20–50 KB | Pure Rust, no allocation |
| Phoneme dictionary | 10–30 KB | ~100 phonemes × rules/parameters |
| Voice pack (concatenative) | 100–500 KB | Pre-recorded diphones/tripphones |
| Synthesis state | 5–10 KB | Filter states, buffers |
| Audio ring buffer | 16–32 KB | ~1 second at 16 kHz |

**Total EWRAM**: ~30–70 KB (well within 256 KB)  
**Total ROM**: ~150–600 KB (depending on approach)

**Question**: Does this leave room for text storage?
- A 40-hour audiobook ≈ 360,000 words ≈ 2.5 MB raw text
- With 2× compression: ~1.25 MB
- **Yes**, fits comfortably in 32 MiB ROM

**Time estimate**: 30 minutes. This is back-of-the-envelope arithmetic.

---

## Phase 0c: Decision (30 minutes)

### Task 7: Choose Path Forward

**Decision matrix**:

| Criterion | Formant Synthesis | Concatenative | Pre-baked Audio |
|---|---|---|---|
| **ROM footprint** | ✅ Minimal (~50 KB) | ⚠️ Moderate (~200–500 KB) | ❌ Large (~1–2 MB for 40 hrs) |
| **CPU cost** | ✅ Low (fits budget easily) | ⚠️ Moderate (concatenation + filtering) | ✅ Minimal (just decode) |
| **Quality** | ❌ Robotic, intelligible | ⚠️ Natural, limited prosody | ✅ Natural (if recorded well) |
| **Development effort** | ❌ High (implement synthesis) | ⚠️ Moderate (record + concatenate) | ✅ Low (use existing bake tools) |
| **Flexibility** | ✅ Any text, any voice (parametric) | ❌ Fixed voice, limited text | ❌ Fixed content |

**Recommendation**: 
1. **Primary path**: Formant synthesis (minimal footprint, fits CPU budget easily)
2. **Fallback 1**: Concatenative with small voice pack (if quality is critical)
3. **Fallback 2**: Pre-baked audio (if TTS proves infeasible; use ULI2/FLAC like albums)

**Deliverable**: Decision document (`TTS-DECISION.md`) with:
- Measured numbers from prototypes
- Rationale for chosen path
- Risk assessment
- Implementation plan outline

**Time estimate**: 30 minutes. The decision should be obvious after the prototype.

---

## Revised Timeline Estimate

| Phase | Duration | Dependencies |
|---|---|---|
| **0a: Landscape survey** | 1 session (2–4 hours) | None |
| **0b: Feasibility assessment** | 1–2 sessions (4–8 hours) | 0a complete |
| **0c: Decision** | 30 minutes | 0b complete |

**Total**: 1–2 focused sessions (6–12 hours total), not weeks.

---

## The Real Question: Can We Find a Suitable Engine?

**The user's hypothesis**: "I think we should be able to find a suitable TTS engine if it exists in one session."

**My assessment**: 
- **Likelihood of finding an existing no_std Rust TTS engine**: Very low (< 5%)
- **Likelihood of building a minimal formant synthesizer in one session**: High (> 80%)

**Why the low likelihood for existing engines**:
1. The no_std Rust ecosystem is young and focused on embedded/IoT, not audio synthesis
2. TTS is a complex problem (phoneme dictionaries, prosody, naturalness) that most developers avoid
3. The GBA target is extremely constrained (ARM7TDMI, no FPU, 256 KB RAM)

**Why building a prototype is feasible**:
1. Formant synthesis is a well-understood algorithm from the 1980s (Klatt synthesizer)
2. The budget is generous (~113,000 cycles per phoneme is very comfortable)
3. This repo has already proven that no_std Rust + ARM7TDMI works (ULI2, FLAC)

**Conclusion**: Plan to build a minimal prototype, not to find an existing engine. The research phase should be short and focused on feasibility, not on searching for something that probably doesn't exist.

---

## Deliverables Summary

| Phase | Deliverable | Purpose | Time |
|---|---|---|---|
| **0a** | `TTS-LANDSCAPE.md` | Survey existing engines (likely empty) | 1 hour |
| **0a** | `SANO-TTS-NOTES.md` | Study reference implementation | 2 hours |
| **0a** | `TTS-ALGORITHMS.md` | Quick literature check | 30 minutes |
| **0b** | `tts-formant-proto/` crate | Prototype formant synthesizer | 4 hours |
| **0b** | Benchmark results | Measure cycles/phoneme, memory | 1 hour |
| **0c** | `TTS-DECISION.md` | Choose path forward | 30 minutes |

**Total**: ~9 hours of focused work.

---

## Success Criteria

**Phase 0 is complete when**:
1. ✅ Landscape survey done (existing engines documented, likely empty)
2. ✅ Feasibility demonstrated (prototype synthesizes audio within budget)
3. ✅ Decision made (chosen path documented with measured numbers)
4. ✅ AUDIOBOOK-PLAYER.md §0 marked RESOLVED

**Gate**: Do not proceed to Phase 1 (implementation) until §0 is resolved.

---

## Next Steps After Phase 0

Once TTS engine is selected:
1. **Phase 1**: Implement `TtsSource` trait and backend wrapper
2. **Phase 2**: Integrate with audiobook player UI (text rendering, highlighting)
3. **Phase 3**: Bake tools (text preprocessing, phoneme dictionary generation)
4. **Phase 4**: Optimization and testing on real GBA hardware

See AUDIOBOOK-PLAYER.md §10 for the full work ladder.

---

## References

- **SanoTTS**: https://github.com/Ampixa/sanoTTS (C reference implementation)
- **Klatt synthesizer**: "Software for a cascade/parallel formant synthesizer" (1980)
- **ALBUM-PLAYER.md**: CPU budget and performance measurements (§10)
- **ULI2.md**: Codec performance baseline (90.2% of period at 32 kHz)
- **FLAC.md**: Alternative codec performance (35.8% worst frame at 16 kHz)

---

**Author**: Research strategy for gba-sound-player audiobook player  
**Last updated**: 2026-12-23 (revised after user feedback on framing)