# TTS Plan of Record

**Status**: Active  
**Date**: 2026-12-30 (revised — sample-level streaming specification)  
**Scope**: All TTS work in this repository — engine integration, audio output, benchmarking, optimization

This is the **single plan of record** for TTS work. It consolidates the threads that were previously scattered across multiple documents.

---

## Current Focus: Sample-Level Concurrent TTS Streaming Engine

**Specification**: [`SAMPLE_LEVEL_STREAMING_SPEC.md`](SAMPLE_LEVEL_STREAMING_SPEC.md)  
**Status**: Specification complete, implementation pending  
**Goal**: Implement true sample-level concurrent synthesis where audio is generated incrementally at the sample/frame level, enabling novel-length audiobook playback with constant memory footprint.

### Why This Approach

Previous attempts (PRs #344-#354, all closed as inadequate) tried various approaches:
- ❌ Chunk-based concurrency using `speak()` per sentence → audible gaps, not sample-level
- ❌ `IncrementalRenderer` / `ConcurrentSynthesizer` → produced incorrect output due to missing initialization
- ❌ Various band-aids (minimum chunk sizes, buffer caps) → didn't solve core problem

The specification-first approach defines requirements clearly before implementing, ensuring we build the right thing correctly from the start.

### Key Requirements (From Spec)

The streaming engine must:
1. Own its internal buffer and synthesize directly into it
2. Support granular suspend/resume at sample-level granularity  
3. Enable concurrent synthesis and playback
4. Produce byte-exact output matching batch `speak()` synthesis
5. Handle arbitrarily long texts (novel-length) with constant memory footprint
6. Pass manual audio validation on mGBA/cartridge hardware
7. Validate against pinned FNV-1a hashes for automated testing

See [`SAMPLE_LEVEL_STREAMING_SPEC.md`](SAMPLE_LEVEL_STREAMING_SPEC.md) for complete requirements, architecture, acceptance criteria, and implementation phases.

---

## Synthesis Validation Infrastructure (2026-12-29)

**Status**: ✅ Complete - PR #342  
**Purpose**: Deterministic validation of TTS synthesis output using FNV-1a hashing

### Overview

Following the same pattern used for FLAC and ULI2 decode validation, we now use **FNV-1a 64-bit hashes** to deterministically validate TTS synthesis output. This provides:

1. **Byte-exact verification**: Same input → same hash (or different = bug)
2. **Fast validation**: Hash computation is instant vs listening to audio
3. **ROM comparison**: Can compare host-side synthesis to ROM output
4. **Regression detection**: Any change in synthesis behavior changes the hash

### Pinned Reference Hashes

Manually verified via WAV inspection:

- **"Hello"**: `0x405c91519386e5ab` (9,242 samples, 419ms)
- **Sentence**: `0xd4c401ab8c3a3d6a` (23,715 samples, 1075ms)  
- **Corpus**: `0xe60c507053ed7f6b` (2,174,028 samples, 98.6s)

### Validation Results

**Host-side synthesis**: ✅ Validated against pinned hashes  
**ROM synthesis**: ⚠️ Previous attempts produced incorrect output (PRs #344-#354 closed as inadequate)

The previous ROM implementations failed to produce byte-exact output matching batch synthesis. The new sample-level streaming engine specification requires passing these hash validations before manual audio validation can proceed.

### Key Fixes Enabled by Validation

1. **Buffer size cap**: Reduced from 4 MiB → 128 KiB (GBA has only 256 KB EWRAM)
2. **Leading silence removal**: Skip initial ~833 samples of silence
3. **Sentence-level splitting**: Natural prosody instead of robotic word-by-word
4. **Dynamic buffer sizing**: Scale with phoneme lengths and speed parameter

### Usage

**Verify host-side synthesis hasn't changed**:
```bash
cd /tmp/tts-test
cargo test --test test_synthesis_hashes
```

**Check ROM output hash**:
```bash
make tts-bench-hello-rom
timeout -k 5 30 mgba-test-runner tts-bench-hello.gba | grep hash
```

**Generate reference WAVs for manual inspection**:
```bash
python3 scripts/generate_reference_wavs.py
aplay /tmp/hello_test.wav
```

### Files

- `examples/tts_bench/src/audio_hash.rs` - FNV-1a hashing module
- `examples/tts_bench/tests/test_synthesis_hashes.rs` - Hash pinning tests
- `examples/tts_bench/findings/HASH-VALIDATION-FINDINGS.md` - Complete findings and analysis
- `scripts/generate_reference_wavs.py` - Reference WAV generation
- `scripts/validate_rom_audio.py` - ROM validation script (placeholder)

### Future Work

1. **Investigate ROM-host mismatch**: Determine if `speak_limited()` vs `speak()` difference is expected or needs fixing
2. **Implement audio capture from mGBA**: Enable fully automated ROM validation
3. **Add to CI pipeline**: Run hash validation automatically on commits once ROM path is stable

See `findings/HASH-VALIDATION-FINDINGS.md` for complete technical details, root cause analyses, and implementation notes.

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

**Current status**: The concurrent playback implementation fails with stack overflow (~3.5 KiB allocations on ~5.3 KiB available stack). The fix requires following the album player's pattern of deliberate placement + careful budgeting rather than trying to work within unmanaged constraints.

See AGENTS.md §"Memory Sensitivity: TTS/Audiobook Player" for full context.

---

## Crash Root Cause: OutputBuffer Overflow (2026-12-28)

**DEFINITIVELY IDENTIFIED via comprehensive instrumentation.**

### The Bug

**Location**: `examples/tts_bench/src/backend_sam_incremental.rs` in `SamIncrementalRenderer::render_next()`

**Problem**: Calling sam-lite's `IncrementalSamRenderer::render_next()` without checking if the OutputBuffer has sufficient space causes a massive buffer overflow.

### Evidence

```
[tts-bench] sam_incremental: [BUFFER-STATE] position=57864, buffer.len()=16384
[tts-bench] sam_incremental: [ERROR] position 57864 exceeds buffer length 16384!
```

The OutputBuffer was allocated with **16,384 bytes**, but after one `render_next()` call, the position reached **57,864** — a **3.5× overflow**!

### Why This Crashes

When `position` exceeds `buffer.len()`:
1. Writes go beyond allocated memory into adjacent heap/EWRAM regions
2. Corrupts other data structures (ring buffers, function pointers, etc.)
3. Eventually jumps to invalid address (F8F4F8F4 = corrupted/garbage memory)

### Root Cause Analysis

Sam-lite's `render_next()` renders one "frame" which can produce:
- **Unvoiced phonemes**: Multiple samples via `render_sample()`
- **Voiced phonemes**: Up to 5 samples per iteration × speed counter iterations

A single frame call writes hundreds or thousands of samples. With only a 16 KiB buffer, this quickly overflows when processing text with long phonemes or high speed settings.

### Key Insight

**This is NOT a memory placement issue or stack overflow!** It's a **buffer management bug** in how we're using sam-lite's incremental API. The GBA memory constraints are fine — the problem is our integration code doesn't properly handle flow control.

### Fix Required

Before calling `self.renderer.render_next(&mut self.output_buffer)`, we must:
1. Check available space in OutputBuffer
2. Return partial results or 0 if buffer would overflow
3. Implement proper backpressure so caller drains before requesting more

Alternatively, revert to synchronous `sam_lite::speak()` which handles buffering internally.

---

## Direction: SAM First, Glottis Later

The profiling ladder (steps 1–6) has established that glottis costs **~30,000 cycles per sample** on
ARM7TDMI — roughly 42× real time at 22 kHz. Every memory-related hypothesis has been eliminated by
measurement: the float update is < 1% (step 6), IWRAM placement has zero effect (PR #336), and the cost
is arithmetic-bound (silence costs *more* than speech, ruling out data-access stalls). The remaining
levers — fewer resonators, hand-written ASM, reduced sample rate — are all expensive experiments with
uncertain payoff.

Meanwhile, **SAM-style synthesis** (the 1982 Software Automatic Mouth algorithm) runs on hardware orders
of magnitude slower than the GBA. The Parlante project (patrik2000k, itch.io) proves it: a complete
SAM-style TTS with UI, effects, sequencer and waveform display fits in a **64 KB GBA ROM** and renders
speech in real time. The engine alone is likely < 15 KB of code + tables.

**Decision (2026-12-27): pursue SAM-style synthesis as the primary path.** Keep glottis available as a
"high fidelity" backend for hosts that can afford it (ESP32-S3 with PSRAM, desktop), but do not block
the GBA product on making it real-time.

Two tracks proceed in parallel:
1. **Track A (primary): SAM + Other Features** — build a SAM-style backend, validate real-time performance,
   land the flowing producer/consumer path against it.
2. **Track B (parallel): Shrink / optimize glottis** — reduce resonator complexity or optimize with ASM
   to pare down the ~30,000 c/sample figure. Higher fidelity than SAM if successful, but not on the
   critical path for the GBA product.

---

## Current State

**What's landed:**
- ✅ Measurement scaffold (`examples/tts_bench/`) with streaming seam, cycle counter, FNV pins
- ✅ glottis-tts vendored (commit `8ab2697f`, builds clean for thumbv4t)
- ✅ Front-end memory design (sentence splitting, 60-word cap, 96 KiB bump pool)
- ✅ GlottisSource bridge (async/sync, block-on executor)
- ✅ Corpus bake + pin check (`moby-dick-stub.txt`, FNV-1a verified on target)
- ✅ First audible milestone: "Hello" comes through clearly on mGBA
- ✅ Profiling ladder complete: cost is ~30,000 c/sample, arithmetic-bound, not memory-bound
- ✅ Word-level sub-splitting bounds synthesis memory (PR #334)
- ✅ IWRAM placement eliminated by measurement (PR #336)

**What's open:**
- ❌ **Glottis is not real-time on GBA** — ~42× over budget, all memory hypotheses eliminated.
  Remaining levers (fewer resonators, ASM, sample rate) are expensive with uncertain payoff.
- ❌ Audio output does not flow — synchronous generate→play loop has audible gaps between chunks (issue #319, Track A step 10)
- ✅ **SAM-style backend exists and produces intelligible speech on mGBA** (PR #340, merged 2026-12-28). Synchronous playback works; flowing producer/consumer is next.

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

**Track 1 is blocked on two things, not one.** The original blocker was Track 2 producing a real synthesis
rate — that now exists (~42× real time, step 4's measurement). The second blocker is the **incremental drain
fix** (Immediate Next Steps, step 4): `GlottisSource::synthesize_next` buffers a whole sentence before
draining, so even with a flowing producer downstream, the source cannot produce in chunks. A flowing
producer/consumer needs a chunked source; without the drain fix, Track 1 cannot be built or tested.

**Tracked as**: Issue #319 (flow), gated on the incremental drain fix and a trustworthy synthesis rate.

**Next steps**:
1. **Land the incremental drain fix** (Immediate Next Steps, step 4). This unblocks both the sweep and Track 1.
2. Then study the album player's producer/consumer shape (`examples/album_player/src/album_play_main.rs`)
   and adapt it: synthesis runs while the ring has room, playback drains concurrently.

---

### Track 2: Benchmarking (Trustworthy RTF Measurement)

**Status**: ✅ Complete (2026-12-27). The six-step ladder ran to conclusion. Glottis costs ~30,000
c/sample on ARM7TDMI; all memory hypotheses eliminated; the cost is arithmetic-bound. See
[`findings/FINDINGS-IWRAM-PLACEMENT.md`](findings/FINDINGS-IWRAM-PLACEMENT.md) and
[`findings/FINDINGS-STEP5-COMPLETE.md`](findings/FINDINGS-STEP5-COMPLETE.md) for the final results.
This track's remaining value is as a reference for Track B (glottis optimization) and for any future
engine that needs measuring on this harness.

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

> Which stage of synthesis costs what — and does cost track words, phones, or samples?

Not "why is synthesis slow": that is a diagnosis, not a direction. It does not say whether to optimize
text processing, phone setup, or the resonator loop — three different codebases with three different fixes.
The ladder below is built around getting that distinction instead of another total.

**The synthesis path has five distinguishable stages** (from `speak()` → `read_english()` →
`marked_sentence()`):

| # | stage | cost driver |
|---|---|---|
| 1 | **Lex** — `_text::engine::lex` over a `cbuf`, char by char | text length |
| 2 | **Front end** — dictionary lookup, LTS, morphological analysis; builds `Draft{tokens, texts}` | words × vocabulary hits |
| 3 | **Plan** — `Utterance::build_in`, `apply_rates`, `_dur::assign`, `give_phones`, `split_trills` | segments (phones) |
| 4 | **Per-phone setup** — `engine::load`: formant targets, duration markers, exit markers | phones × markers |
| 5 | **DSP loop** — per sample `synth.sample(f0)` + one sink call; per 32 samples a float frame update | samples, frames |

Only stages 4–5 are "the DSP." Stages 1–3 scale with *words*, stage 4 with *phones*, stage 5 with
*samples* — and that distinction is the whole optimization question.

**Three affordances glottis already gives us, unpatched:**
- **`Speaker::sentence(tokens, texts, out)`** takes pre-tokenized phone tokens and skips lex + front end
  entirely. Timing `speak()` against it over the same text isolates stages 1–2 from 3–5 with no vendored
  patches — the highest information-per-unit-effort step available.
- **`Speaker.trace` + `SpeechSink::trace`** emits a per-segment plan line (`TRACE <phone> seg=N dur=M`),
  giving the segment structure to attribute cost against.
- **`SpeechSink::sample(x, seg)` already receives the segment index per sample** — but our sink implements
  `WriteSample` (i16 only), so glottis's internal `Pcm` wrapper **drops `seg`** (`lib.rs:144`). Implementing
  `SpeechSink` directly gives per-phone attribution for free, without instrumenting the engine.

**One metric has never been measured and is directly actionable**: sentence-length scaling. The 60-word cap
was tuned against memory pressure with no measurement of its cost side. If cycles/sample falls as sentences
lengthen there is fixed per-sentence overhead worth amortizing; if it rises, long sentences are pathological;
if flat, the cap can be raised for prosody at no compute cost.

**Blocked on a harness fix first.** Nothing in the current harness distinguishes synthesis from draining,
which is how the wrong conclusion got written down. Two rules follow, and they are step 2's whole job:
- **Every per-sample figure carries the count that produced it** — `syntheses: 1, samples synthesized: 47868`.
  The log already printed that line once; it was read past because nothing required it next to the rate.
- **Denominator of samples synthesized, not pushed.** A figure whose denominator does not match what was
  measured is not a rate.

**Tracked as**: [`findings/LADDER-PROFILING-MEASUREMENT.md`](findings/LADDER-PROFILING-MEASUREMENT.md)
(the six-step ladder, with the sequencing rule) and
[`findings/FINDINGS-PROFILING-STEPS-1-2.md`](findings/FINDINGS-PROFILING-STEPS-1-2.md).

---

### Track 3: Engine Selection — RESOLVED (2026-12-27)

> **Resolved.** The profiling ladder eliminated every memory-related hypothesis for glottis's cost.
> The remaining levers (fewer resonators, ASM, sample rate) are expensive with uncertain payoff.
> SAM-style synthesis is proven on GBA hardware (Parlante, 64 KB ROM, real-time). Decision: **SAM first**.

#### Why SAM over glottis for the GBA product

| dimension | SAM (1982) | Glottis (measured) |
|---|---|---|
| **Text-to-phoneme** | Rule-based (~30 rules, no dictionary) | Dictionary lookup (495 KB `dictdat` + 327 KB `KNOWN`) |
| **Synthesis** | 2–3 formant cascade + parallel fricative path | 9-resonator cascade + parallel branch + nasal + aspiration + glottal model + noise shaping |
| **Per-sample cost** | ~70–500 cycles (est. on ARM7TDMI) | ~30,000 cycles (measured) |
| **ROM footprint** | < 15 KB engine + tables | ~830 KB tables alone |
| **Memory (EWRAM)** | < 4 KB state | ~130 KiB front-end + output |
| **Quality** | Robotic but intelligible; "charming personality" | Intelligible English with prosody, stress, liaison |
| **Real-time on GBA?** | **Yes** (Parlante proves it) | **No** (42× over budget) |

The **60–400× cost difference** is the key fact. Glottis does 9 resonators in cascade plus parallel
frication, nasal coupling, aspiration, glottal pulse shaping, breath noise, lip radiation, and per-frame
float coefficient updates. SAM does 2–3 formant filters and a simple buzz/hiss source. For an audiobook
player on retro hardware, SAM's "bounded intelligibility" is arguably more appropriate than glottis's
uncanny-valley naturalness: it matches the platform's aesthetic and doesn't promise what it can't deliver.

#### SAM implementations in Rust (survey)

| crate / project | approach | no_std? | status | notes |
|---|---|---|---|---|
| **rustsam** (thedjinn) | Bug-for-bug C64 SAM port | Unknown (likely std for MSX) | Alpha, experimental | Would need no_std audit. Based on SamJs reference. |
| **s-macke/SAM** (C) | Semi-automatic disassembly → C | N/A (C, portable) | Stable, widely forked | < 39 KB. The reference implementation. Easy to port to Rust. |
| **vidarh/SAM** (C) | Cleaned-up port of s-macke | N/A (C) | Stable | More readable than s-macke. Better starting point for a Rust port. |
| **grail-rs** (Dimev) | Simple formant synth, "built for portability" | WIP, unclear | Heavy WIP | No text-to-phoneme yet. rodio dependency in examples. Not ready. |
| **phoneme-synth** | Source-filter model, phoneme-level API | Unknown | Early | No text input — you supply phonemes directly. Could work as synthesis backend with external T2P. |
| **espeak-ng-rs** (eugenehp) | Pure Rust eSpeak NG port | Likely std-heavy | Mature (v0.4) | Full pipeline, 100+ languages. Probably too heavy for GBA but worth checking. |
| **Parlante** (patrik2000k) | SAM-style, custom T2P + formant engine | N/A (GBA ROM) | Released | Proves the approach on GBA. Source not public. 64 KB total ROM. |

#### Concrete next steps for Track A (SAM)

1. ~~**Audit `rustsam` for no_std compatibility.**~~ ✅ Done (2026-12-27).
   **Result: not suitable as-is.** Uses `std::collections::HashMap`, `once_cell::Lazy`, and `std::error::Error`.
   Output is u8 (not i16). Renderer is table-driven (pre-computed waveforms, not real-time filters).
   See [`findings/FINDINGS-RUSTSAM-AUDIT.md`](findings/FINDINGS-RUSTSAM-AUDIT.md) for the full audit.
   **Recommendation: port from rustsam as reference**, copying its tables verbatim and rewriting the
   reciter/parser/renderer for no_std + i16 output. Expected effort: ~2–3 days for a working prototype.

2. **Port SAM using rustsam as reference.** Copy the sample tables (~500 lines of hex data), port the
   reciter (~30 rules, replace HashMap with sorted array), port the parser (~970 lines, mostly mechanical),
   and write a minimal renderer that produces i16 samples. Wire into `TtsSource` behind `backend-sam`.

3. **Measure before committing.** Build a minimal SAM-style synthesizer prototype (even just the DSP path,
   no T2P) and measure c/sample on mGBA. If it's under 1,000 c/sample at 22 kHz, the approach is validated
   and real-time is feasible with the flowing producer architecture.

**Sample rate note**: rustsam's native rate is 22,050 Hz (tuned to its timetable). The user suggested
16 kHz or 32 kHz might work. Analysis: 22 kHz is likely fine if the engine is real-time at that rate
(the table-driven approach should be well under 1,000 c/sample). 16 kHz would reduce cost ~30% but
requires re-deriving TIMETABLE. 32 kHz would increase quality but also cost. **Start at 22 kHz**; change
only if measurement shows it's necessary.

4. **Land Track 1 (flowing producer) against the SAM backend.** With ~500 c/sample, synthesis fits well
   within one audio period (23.2 ms × 16.78 MHz = ~390k cycles per period; 512 samples × 500 = 256k).
   The ring stays fed without pre-rendering.

5. **Add features on top**: voice presets (SAM, Elf, Robot, etc.), speed/pitch/throat/mouth controls,
   Italian support — all cheap once the engine runs real-time.

#### Track B (glottis optimization) — parallel, not blocking

If reducing glottis's resonator count from 9 to 3–4 (matching SAM's complexity) or hand-writing the
resonator loop in ASM brings the cost under ~2,000 c/sample, it becomes viable for GBA with higher
fidelity than SAM. This is worth exploring but **not on the critical path**:

- Per-resonator attribution (which of the 9 costs what) would tell us if cutting to 3–4 buys enough.
- ASM optimization of `fx_res::step` could help if the compiler is generating suboptimal i64 MAC sequences.
- Sample-rate reduction (22 kHz → 11 kHz) halves cost directly but changes pitch/tempo.

None of these are started until Track A has a working real-time backend. If Track A succeeds, Track B
becomes a "high quality mode" for hosts with more headroom, not a GBA requirement.

---

## Glottis Optimization Options (Track B — reference)

**The ladder is complete.** These options are recorded for Track B (parallel glottis optimization) and
for any future host that wants higher fidelity than SAM. They are **not** on the critical path for the
GBA product; see "Direction: SAM First" above for why.

### What step 4 established

Cost is **linear in samples synthesized** (~34,585 c/sample, fit error under 1.1% across three utterances),
and it holds on **silence**: `[[pause 50]]` produces no phonemes and still costs 20,824 c/sample against a
budget of ~331. The DSP loop runs at ~57× over budget whether or not there is anything to synthesize.

That single fact reorders everything below.

| option | standing after step 4 | why |
|---|---|---|
| **Reduce sample rate** | **Effective, crudest lever** | Cost is linear in samples, so halving the rate halves total cost directly. Changes pitch/tempo unless the engine's internal rate changes too — a quality decision, not a free win. |
| ~~**IWRAM placement**~~ | **Eliminated by measurement (2026-12-27).** Placing the hot DSP functions in IWRAM produces byte-for-byte identical c/sample figures. The cost is arithmetic-bound, not memory-bound — confirmed by step 4's finding that silence costs *more* than speech. See [`findings/FINDINGS-IWRAM-PLACEMENT.md`](findings/FINDINGS-IWRAM-PLACEMENT.md). |
| **Smaller bit depth / simpler calculations** | Plausible | Fewer resonators or narrower Q would cut the per-sample loop directly. Needs step 6 to know *which* resonator costs what — cutting the wrong one buys nothing. |
| **Hand-written ASM in IWRAM** | Strongest lever, most expensive | Worth it only if step 6 shows the loop is arithmetic-bound rather than memory-bound. Do it last; everything above is cheaper. |
| ~~**Float → integer conversion**~~ | **Eliminated by step 6** | The hot path is already fixed-point (Q28 coefficients, Q27 signals, integer biquads), and step 6 measured the frame period at **31 samples**: even at an extreme 3,000 cycles per `powf` and three calls, the float update is ~290 c/sample — **under 1%** of the ~34,585 measured. It cannot explain the cost. See [`findings/FINDINGS-STEP6-DSP-SPLIT.md`](findings/FINDINGS-STEP6-DSP-SPLIT.md). |
| ~~Pre-tokenize at bake time~~ | **Ruled out** | Step 4 measured it: the front end is not the dominant cost. `plain` and `phones` both run at 18k–30k c/sample, and silence at 20,824. Removing front-end work would save a fraction of a total dominated by something else. |

### Steps 5 and 6 have now run — see [`findings/FINDINGS-STEP6-DSP-SPLIT.md`](findings/FINDINGS-STEP6-DSP-SPLIT.md)

Step 6 eliminated the float update (frame period measured at 31 samples; its share under 1%). Step 5's
sweep found that cycles-per-sample **rises with word count** — first reported at +20% from two hand-written
sentences, then corrected to **+14%** by a bounded sweep with randomized word sets
([`FINDINGS-STEP5-BOUNDED-SWEEP.md`](findings/FINDINGS-STEP5-BOUNDED-SWEEP.md)), against a within-count
spread of 4–6%. The rise is real; roughly a third of the original figure was content, not length.

**The sweep stopped at 5 words**, and the reason is a product constraint rather than a measurement one: the
output buffer accumulates a whole sentence before draining, so peak memory scales with sentence length and
a 10-word sentence needs ~220 KiB against 256 KiB of EWRAM shared with everything else. Written up in full
at [`findings/FINDINGS-OUTPUT-BUFFER-BOUND.md`](findings/FINDINGS-OUTPUT-BUFFER-BOUND.md), with a correction
to `DESIGNS.md` §4 — the section that sized memory for this crate bounded one of the two allocations that
grow with sentence length, and never mentioned the other.

**The fix is not Track 1, and conflating the two hides the blocker.** Track 1 (#319) is about the
*playback* side — synthesis and DMA running concurrently so the ring stays fed. The sweep's heap failure
is on the *synthesis* side: `GlottisSource::synthesize_next` buffers an entire sentence into one `Vec<i16>`
before handing anything back, so peak memory scales with synthesized audio length regardless of whether
playback flows downstream. Even with a perfect flowing producer/consumer, if the source still accumulates
a whole sentence internally, the panic remains. Isolation test confirmed 2026-12-27: a single 10-word
sentence panics with `memory allocation of 65536 bytes failed` in a fresh process with no prior synthesis
state — the failure is entirely within one `synthesize_next` call.

**The fix is incremental draining in the sink**: hand samples to the caller as they are produced rather
than buffering a whole sentence. This is already half-built — the bench's drain loop pulls in 512-sample
frames, and the streaming seam (#302) exists for exactly this — but the `Append` sink never releases them
until synthesis completes. Fixing it makes sentence length irrelevant to peak memory, lets the sweep run
at any count, and is a prerequisite for Track 1 (a flowing producer needs a source that produces in chunks).
Tracked as a discrete step below.

**IWRAM placement has been tested and eliminated** (2026-12-27, PR #334 follow-up): placing the hot DSP
functions in IWRAM produces byte-for-byte identical c/sample figures. The cost is arithmetic-bound, not
memory-bound. See [`findings/FINDINGS-IWRAM-PLACEMENT.md`](findings/FINDINGS-IWRAM-PLACEMENT.md).

The complete sweep (all 12 rows) confirms that single-word DSP cost is ~30,000 c/sample, consistent with
step 4. Multi-chunk rows (5/10/20 words) are not comparable due to sub-splitting overhead. The +14% rise
from PR #332's pre-sub-split data was real but small; the question of whether cost rises with sentence
length is unanswerable until Track 1's flowing producer allows whole-sentence synthesis with bounded memory.

The remaining levers are: **reduce sample rate** (effective, crude), **smaller bit depth / simpler
calculations** (needs per-resonator attribution), or accepting that glottis's algorithm does more work
per sample than the original budget estimated and deciding whether that's acceptable for the product.

### What the ladder established (complete)

The question was: **why does glottis cost ~30,000 cycles per sample when the budget estimated ~200–400?**

1. ~~**Memory behaviour**~~ — **Eliminated.** IWRAM placement has zero effect (PR #336). Silence costs
   *more* than speech, ruling out data-access stalls.
2. ~~**Per-frame float update**~~ — **Eliminated.** Frame period is 31 samples; float work is < 1% (step 6).
3. **The estimate was wrong about the work** — **Confirmed.** The algorithm does more per sample than
   budgeted: 9-resonator cascade + parallel branch + nasal + aspiration + glottal model + noise shaping.
   Each resonator is an i64 MAC with saturation, glide interpolation, and stride-2 feedback. The budget
   counted ~2 filters at ~100 cycles each; reality is ~15 operations per filter across 9+ filters.

The answer is option 1 from the original list: **more work than estimated.** The fix is either fewer
filters (Track B: shrink glottis) or a different algorithm entirely (Track A: SAM).

### A note on discipline

AGENTS.md gotcha 13: *placement and cost are measured facts, not tidiness.* Every option above changes
either memory placement or arithmetic, and both have measured consequences in this repo — moving per-frame
state between memories cost +8.2 points of the ULI2 period when it was tried as a tidy-up. None of these
should be attempted without an A/B and a re-run of the memory gate.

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
  DESIGNS.md               ← design decisions and research findings, §1–§13
  README.md                ← concept document (what the scaffold is, where to look)
  PATCHES.md               ← vendored code deviations
  tests/
    tts_witness.rs         ← existing streaming seam tests
    tts_synthesis_host.rs  ← NEW: host-side synthesis verification (Layer 1)
    tts_streaming_host.rs  ← NEW: streaming pipeline verification (Layer 2)
  findings/
    FINDINGS-ALLOCATOR-INVESTIGATION.md
    ANALYSIS-FP-MEMORY-PROFILE.md
    LADDER-PROFILING-MEASUREMENT.md
```

**Deleted as obsolete**: the five per-issue design/research/ladder documents (`DESIGN-302-STREAMING-SEAM.md`, `DESIGN-304-FRONTEND-MEMORY.md`, `RESEARCH-STREAMING-SHAPE.md`, `LADDER-302-IMPLEMENTATION.md`, `LADDER-GLOTTIS-INTEGRATION.md`). Their substance is consolidated into `DESIGNS.md` §1–§6; their step-by-step commit plans described work that landed, and the code plus `PATCHES.md` is the record of it. `DESIGNS.md` §9 maps each piece of landed work to its PR and commits.

**Also deleted**: `TTS-RESEARCH-STRATEGY.md` (repo root). Its budget arithmetic (~113,000 cycles per phoneme under the 95% rule) and its framing correction ("TTS cannot be more expensive than a full codec") are recorded in `AUDIOBOOK-PLAYER.md` §0; its phase plan is complete and its outcome is recorded there too. No TTS planning document lives at the repo root.

---

## Automated Testing Strategy

**Problem**: Current TTS development relies on manual audio verification — building ROMs, listening to mGBA output, and subjectively assessing quality. PR #342's chunk size vs ring buffer mismatch was discovered only after extensive manual testing and instrumentation.

**Solution**: Three-layer testing architecture (see [`DESIGNS.md`](DESIGNS.md) §12 for full design):

### Layer 1: Host-Side Synthesis Verification (`tests/tts_synthesis_host.rs`)

Verifies sam-lite produces correct audio **before** building a ROM:
- Deterministic hash pins (same input → same output)
- Word scaling tests (each word produces proportional samples)
- **Chunk size bounds**: Every chunk fits in ring buffer with 50% headroom (≤4096 samples)
- Speed parameter effects, audio quality metrics, edge cases

**Run**: `make tts-test-host` or `cargo test --test tts_synthesis_host`  
**Time**: <1 second per test  
**Catches**: Synthesis bugs, speed parameter issues, buffer overflow risks

### Layer 2: Streaming Pipeline Verification (`tests/tts_streaming_host.rs`)

Verifies the producer/consumer loop without actual GBA hardware:
- Mock ring buffer simulation (16 KiB capacity)
- Deadlock detection with timeout
- Concurrent synthesis/playback tests
- Backpressure, stereo sync, sample conversion correctness

**Run**: `make tts-test-streaming` or `cargo test --test tts_streaming_host`  
**Time**: ~5 seconds per test  
**Catches**: Deadlocks, ring buffer overflows, L/R desync, chunk size mismatches

### Layer 3: ROM-Level Audio Verification (planned)

Verifies actual GBA ROM output using instrumented logging:
- ROM instrumentation: per-chunk synthesis logs, ring state, ISR reports
- Log analyzer script: `scripts/tts_analyze_rom_log.py`
- Make target: `make tts-bench-corpus-rom-test`

**Run**: `make tts-bench-corpus-rom-test`  
**Time**: ~2-5 minutes  
**Catches**: Real hardware issues, ISR problems, timing bugs, memory corruption

### Why This Works

1. **Deterministic**: Same input → same output, verified by hash pins
2. **Fast**: Host-side tests run in <1 second; only ROM tests are slow
3. **Comprehensive**: Tests synthesis, streaming, and hardware layers separately
4. **Actionable**: Failures point to specific issues (chunk size, deadlock, overflow)
5. **Scalable**: Add new test cases without manual audio review

### Expected Impact on PR #342

Host-side tests will **immediately catch** the chunk size issue:
```
❌ FAIL: word 'Ishmael' produces 16,384 samples; ring capacity is 8192 (need ≤4096)
```

This would have been discovered **before** building any ROM, saving days of manual testing.

---

## Immediate Next Steps

The profiling ladder is complete. The direction is set: **SAM first, glottis later.**

### Track A: SAM-style backend (primary path)

1. ~~**Harness honesty** (ladder step 2).~~ ✅ Done.
2. ~~**Switch the sink to `SpeechSink`** (step 3).~~ ✅ Done.
3. ~~**Bisect: `speak()` vs `sentence()`** (step 4).~~ ✅ Done — cost is per-sample DSP, not front end.
4. ~~**Incremental drain / sub-splitting** (PR #334).~~ ✅ Done — bounds memory for glottis; the same
   seam will serve the SAM backend.
5. ~~**Complete the sentence-length sweep** (PR #336).~~ ✅ Done — all 12 rows complete; cost confirmed
   at ~30,000 c/sample for glottis.
6. ~~**Test IWRAM placement** (PR #336).~~ ✅ Done — eliminated by measurement (zero effect).
7. ~~**Audit `rustsam` for no_std compatibility.**~~ ✅ Done (2026-12-27). Not suitable as-is
   (std dependencies, u8 output, table-driven renderer). See
   [`findings/FINDINGS-RUSTSAM-AUDIT.md`](findings/FINDINGS-RUSTSAM-AUDIT.md).
   **Recommendation: port from rustsam as reference** — copy tables, rewrite reciter/parser/renderer
   for no_std + i16. Expected effort: ~2–3 days.
8. ~~**Port SAM using rustsam as reference.**~~ ✅ Done (PR #340, merged 2026-12-28).
   `crates/sam-lite/` — no_std, zero deps, i16 output. Reciter + parser ported from rustsam;
   renderer rewritten with SIN_TABLE replacing libm::sinf. Wired behind `backend-sam`.
9. ~~**Prototype and measure.**~~ ✅ Done (PR #340). Measured ~724–1,500 c/sample on mGBA
   (target was < 1,000; typical text is at or near target). Audible speech verified:
   "Hello" fixture plays correctly, smoke text recognizable. Synchronous generate→play loop
   with word-level splitting (8 KiB renderer cap fits single words at speed=80).
   **Known limitation**: synchronous playback causes start/stop artifacts between chunks.
10. **Land Track 1 (flowing producer) against the SAM backend.** ← **NEXT**
    The synchronous loop works but has audible gaps between chunks. The fix is to overlap
    synthesis and playback: synthesize chunk N+1 while chunk N plays via DMA. At ~1,500 c/sample,
    synthesizing one 8 KiB chunk (~4,096 samples) takes ~6M cycles ≈ 0.36 s, while playing it
    takes ~0.19 s — so synthesis is ~2× slower than playback. True real-time streaming requires
    either faster synthesis or a larger ring that buffers ahead. Study the album player's
    producer/consumer shape (`examples/album_player/src/album_play_main.rs`) and adapt.
    
    **Design**: See [`DESIGNS.md`](DESIGNS.md) §10 "Concurrent Playback Architecture" for the full
    plan: ring buffer sizing (32 KiB), synthesis granularity (sentence-level with incremental drain),
    synchronization mechanism (IRQ-based signaling), and a 4-phase implementation plan (~5 days).
    
    **Prerequisite**: Incremental drain in sam-lite's renderer (§10 Phase 1) — modify the renderer
    to emit samples incrementally rather than buffering until completion. This is the "incremental
    drain fix" from [`findings/FINDINGS-OUTPUT-BUFFER-BOUND.md`](findings/FINDINGS-OUTPUT-BUFFER-BOUND.md).
11. **Add T2P and features.** Voice presets, speed/pitch/throat/mouth controls, Italian support.
    
    **Voice configuration**: Implemented (2026-12-28). See [`DESIGNS.md`](DESIGNS.md) §9 "Voice
    Configuration System" for the `VoiceConfig` structure with bake-time defaults and dynamic-ready
    architecture. Current default: speed=64 (slower than SAM's standard 80 for better intelligibility).
    Future work: settings UI for dynamic parameter updates.

### Track B: Glottis optimization (parallel, not blocking)

12. **Per-resonator attribution** (optional). If cutting glottis from 9 resonators to 3–4 brings cost
    under ~2,000 c/sample, it becomes viable for GBA with higher fidelity than SAM. Needs vendored
    patches to count per-resonator cycles.
13. **ASM optimization** (optional). Hand-write `fx_res::step` in IWRAM if the compiler's i64 MAC
    sequences are suboptimal. Only worth it if per-resonator attribution shows the cascade dominates.
14. **Sample-rate reduction** (optional). 22 kHz → 11 kHz halves cost directly. A quality decision,
    not a fix. Changes pitch/tempo unless the engine's internal rate changes too.

**Sequencing rule**: Track A is the critical path for the GBA product. Track B proceeds only if Track A
succeeds and there is appetite for a "high quality mode" on hosts with more headroom. Do not start Track
B work until Track A has a working real-time backend.

---

## References

- **Design decisions and research findings**: [`DESIGNS.md`](DESIGNS.md) — the streaming seam (§1), per-backend clocks (§2), backend selection (§3), front-end memory (§4), memory placement (§5), engine research (§6), measurement discipline (§7), the corpus (§8), voice configuration system (§9), concurrent playback architecture (§10), what landed where (§11)
- **Profiling ladder**: [`findings/LADDER-PROFILING-MEASUREMENT.md`](findings/LADDER-PROFILING-MEASUREMENT.md)
- **Allocator investigation**: [`findings/FINDINGS-ALLOCATOR-INVESTIGATION.md`](findings/FINDINGS-ALLOCATOR-INVESTIGATION.md)
- **FP/memory analysis**: [`findings/ANALYSIS-FP-MEMORY-PROFILE.md`](findings/ANALYSIS-FP-MEMORY-PROFILE.md)
- **SAM measurement**: [`findings/FINDINGS-SAM-MEASUREMENT.md`](findings/FINDINGS-SAM-MEASUREMENT.md)
- **Output buffer bound**: [`findings/FINDINGS-OUTPUT-BUFFER-BOUND.md`](findings/FINDINGS-OUTPUT-BUFFER-BOUND.md)
- **Vendored engine deviations**: [`PATCHES.md`](PATCHES.md)
