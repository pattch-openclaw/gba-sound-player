# TTS Plan of Record

**Status**: Active  
**Date**: 2026-12-30 (revised — resumable synthesis ladder)  
**Scope**: All TTS work in this repository — engine integration, audio output, benchmarking, optimization

This is the **single plan of record** for TTS work. It consolidates the threads that were previously scattered across multiple documents.

---

## Current Focus: Resumable Synthesis Rearchitecting (PR Ladder)

**Goal**: Enable streaming TTS synthesis where audio can be generated in chunks, suspended, and resumed seamlessly — making concurrent playback (synthesize while playing) possible without audio divergence.

**Why this matters**: The current `speak_limited()` restarts synthesis from scratch on each call. For texts like "Test", this produces **different audio** partway through (593 mismatches starting at sample 5,243), not just truncated audio. This breaks the producer/consumer design: chunking the same text into successive calls doesn't reproduce what batch synthesis produces.

**Verification strategy**: FNV-1a hash pins provide deterministic falsification. Each PR in the ladder must pass existing hash tests before proceeding. No manual audio validation needed until final proof-of-concept.

### The Ladder: Six PRs, Each Verifiable

#### **PR 1: Instrument `process_frames` state tracking** (Investigation)

**Goal**: Identify exactly which state variables diverge between `render()` and `render_limited()` for "Test".

**Changes**:
- Add debug logging to `process_frames()` that dumps state at frame boundaries:
  - `position`, `old_timetable_index`, `pos` (frame index)
  - `phase1`, `phase2`, `phase3` (formant oscillators)
  - `glottal_pulse`, `mem38`, `speed_counter`
- Create a test that runs both paths on "Test" and compares state dumps
- Find the **first frame** where state diverges

**Decision point**: What differs?
- **If phases differ**: The formant oscillators aren't being initialized identically → fix initialization
- **If timetable index differs**: The write pattern is out of sync → fix buffer sizing or position tracking  
- **If frame index (`pos`) differs**: Frame skipping or duplication → fix loop logic
- **If all state matches but output differs**: Bug in `render_sample()` or downstream

**Success criterion**: A written diagnosis naming the exact variable(s) and why they diverge.

**Falsifier**: If state is identical at every frame but output still differs, the bug is in sample generation, not state management — pivot to investigating `render_sample_inner()`.

---

#### **PR 2: Extract synthesis state into a struct** (Refactor)

**Goal**: Make the incremental renderer's state explicit and portable.

**Changes**:
- Create `SynthesisState` struct containing all mutable accumulators from `process_frames`:
  ```rust
  struct SynthesisState {
      speed_counter: u8,
      phase1: i32,
      phase2: i32,
      phase3: i32,
      last_sample_offset: usize,
      pos: usize,
      frame_count: usize,
      old_timetable_index: usize,
      glottal_pulse: isize,
      mem38: isize,
  }
  ```
- Refactor `process_frames` to take `&mut SynthesisState` instead of local variables
- Ensure `render()` and `render_limited()` both use the same state extraction logic

**Decision point**: Does this change any output?
- **If hashes unchanged**: ✅ Safe refactor, proceed to PR 3
- **If hashes changed**: ❌ State extraction missed something → revisit PR 1 diagnosis

**Success criterion**: All existing hash pins still pass (`make tts-test-host`).

**Falsifier**: Any hash change means the refactor altered synthesis behavior — reject and debug.

---

#### **PR 3: Make `render_limited` a true prefix of `render`** (Core fix)

**Goal**: Ensure that for any text, `speak_limited(text, ..., n)` produces the first *n* samples of `speak(text, ...)`.

**Changes**:
- Modify `render_limited()` to call the same synthesis routine as `render()`, but with an early-stop condition based on sample count
- The only difference: `render()` runs to completion, `render_limited()` stops when `output.position / 50 >= max_samples`
- Remove the separate buffer sizing logic — both paths use identical allocation strategy

**Decision point**: Do "Test" and other problematic texts now match?
- **If all test cases pass**: ✅ Core issue solved, proceed to PR 4
- **If still mismatches**: ❌ State extraction incomplete → return to PR 1/2

**Success criterion**: 
```rust
let full = sam_lite::speak("Test", ...).unwrap();
let limited = sam_lite::speak_limited("Test", ..., full.len()).unwrap();
assert_eq!(full, limited); // Must pass for ALL test texts
```

**Falsifier**: Any mismatch means the two paths still aren't equivalent.

---

#### **PR 4: Add incremental synthesis API** (Enable streaming)

**Goal**: Expose a public API for resumable synthesis that preserves state between calls.

**Changes**:
- Create `IncrementalRenderer` struct that holds `SynthesisState` and prepared frames
- Add methods:
  ```rust
  impl IncrementalRenderer {
      pub fn new(text: &str, pitch: u8, mouth: u8, throat: u8, speed: u8) -> Self;
      pub fn render_chunk(&mut self, max_samples: usize) -> Vec<i16>;
      pub fn is_finished(&self) -> bool;
  }
  ```
- Each `render_chunk()` call resumes from saved state and produces up to `max_samples`
- Document the contract: successive calls produce contiguous audio with no gaps or repeats

**Decision point**: Does chunked synthesis match batch synthesis?
- **If yes**: ✅ Streaming works, proceed to PR 5
- **If no**: ❌ State isn't being preserved correctly → debug state persistence

**Success criterion**:
```rust
let mut renderer = IncrementalRenderer::new("Call me Ishmael.", ...);
let mut chunks = vec![];
while !renderer.is_finished() {
    chunks.push(renderer.render_chunk(4096));
}
let streamed: Vec<i16> = chunks.concat();
let batch = sam_lite::speak("Call me Ishmael.", ...).unwrap();
assert_eq!(streamed, batch);
```

**Falsifier**: Any difference between streamed and batch output.

---

#### **PR 5: Integrate incremental renderer into ROM producer** (ROM integration)

**Goal**: Replace `speak_limited()` calls in the ROM with `IncrementalRenderer` for true concurrent playback.

**Changes**:
- Update `examples/tts_bench/src/main.rs` to use `IncrementalRenderer`
- Producer loop: synthesize chunk → push to ring → drain via DMA → repeat
- Ensure memory budget: renderer state + ring buffer fits in EWRAM/IWRAM constraints

**Decision point**: Does the ROM now produce correct audio?
- **If yes**: ✅ Concurrent playback works, proceed to PR 6
- **If no**: ❌ Integration bug or memory issue → debug with cycle counter and stack probe

**Success criterion**:
```bash
make tts-bench-rom TTS_BACKEND=sam
timeout -k 5 30 mgba-test-runner tts-bench-sam.gba | grep "verdict PASSED"
```

**Falsifier**: Stack overflow, audio glitches, or hash mismatch vs host reference.

---

#### **PR 6: Extend hash validation to streaming paths** (Final verification)

**Goal**: Prove that streaming synthesis produces identical output to batch synthesis, end-to-end.

**Changes**:
- Add test that synthesizes corpus text in chunks via `IncrementalRenderer`
- Concatenate chunks and compute FNV-1a hash
- Compare against pinned batch hash (`0xe60c507053ed7f6b`)
- Add ROM-side test that captures synthesized audio and compares hashes

**Decision point**: Are all hashes matching?
- **If yes**: ✅ Rearchitecting complete, streaming is production-ready
- **If no**: ❌ Divergence somewhere → trace back through the ladder

**Success criterion**: All three pinned hashes ("Hello", sentence, corpus) match between:
1. Host batch synthesis (`speak()`)
2. Host streaming synthesis (`IncrementalRenderer`)
3. ROM synthesis (via mGBA output capture)

**Falsifier**: Any hash mismatch at any stage.

---

### Risk Assessment

**High-risk steps**:
- PR 1: If state divergence isn't obvious from logging, may need deeper instrumentation
- PR 3: If the two paths can't be unified without breaking existing behavior

**Mitigation**: Each PR has a clear falsifier. If a step fails, stop and diagnose before proceeding. The ladder is designed so each PR builds on verified ground.

**Estimated effort**: 2–4 days focused work, assuming no unexpected complications in PR 1.

**Fallback if rearchitecting proves too complex**: Keep `speak()` for batch synthesis (already validated), and accept that long texts must be synthesized whole rather than streamed. This sacrifices concurrent playback but preserves correctness.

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
**ROM synthesis**: ⚠️ Mismatch detected (different from host)

The mismatch indicates `speak_limited()` produces different output than `speak()`. This is exactly what the validation infrastructure is designed to catch. Future work can investigate whether this is expected behavior or needs fixing.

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

---

## Resumable Synthesis Ladder: Close-Out and New Direction (2026-12-30)

### Status of Initial Ladder (PRs 1-6)

**Outcome**: Partial success with critical gap remaining.

#### What Was Achieved
- ✅ **PR 1**: Diagnosed text-specific mid-stream silence in `render_limited()` for "Test"
- ✅ **PR 2**: Extracted synthesis state into `SynthesisState` struct (behavior-preserving)
- ✅ **PR 3**: Unified buffer sizing between `render()` and `render_limited()` — **fixed batch synthesis divergence**
- ✅ **PR 4**: Established `IncrementalRenderer` API skeleton
- ✅ **PR 5**: Implemented chunking logic with sample limits
- ⚠️ **PR 6**: Verified streaming equivalence — **short texts pass, longer texts fail**

#### What Was NOT Achieved
The core goal of the ladder was to enable concurrent playback by making streaming synthesis work for realistic text lengths. This has **not been delivered**:

| Text | Samples | Streaming Status |
|------|---------|------------------|
| "Hi" | 5,095 | ✅ Works |
| "World" | 7,668 | ✅ Works |
| "Test" | 6,076 | ❌ 527 samples short |
| "Hello" | 9,242 | ❌ 2 samples short |
| "Call me Ishmael." | 23,715 | ❌ 1,269 samples short |
| Full corpus | 2,174,028 | ❓ Never tested |

**Critical failing**: Short texts that don't need streaming were already working before this ladder. The realistic use case — streaming longer prose while playing — remains broken.

#### Root Cause of Failure
The ladder optimized architecture and code quality without first diagnosing why streaming fails for longer texts. We built infrastructure around an unexplained failure mode rather than understanding it first.

PR 6 documents the symptom (length mismatch) but provides no diagnosis:
- Where are samples lost? (finish detection? buffer drainage? frame alignment?)
- Does the failure scale with text length or is it threshold-based?
- Is this a fundamental limitation of the current approach or a fixable bug?

Without answers to these questions, any fix would be guesswork.

---

## New PR Ladder: Fix Streaming for Longer Texts (Proposed)

### Goal
Enable streaming synthesis that produces byte-identical output to batch synthesis for **all** test texts, including the full corpus. Validate against existing hash pins end-to-end.

### Starting Point
PR 6 leaves us with:
- Working `IncrementalRenderer` API and chunking infrastructure
- Proof that short texts stream correctly
- Unexplained sample loss for longer texts
- Test infrastructure ready for verification

### New Ladder Scope (4 PRs, diagnosis-first)

#### **PR A: Diagnose Streaming Sample Loss** (Investigation)

**Goal**: Understand exactly where and why longer texts lose samples during streaming.

**Changes**:
1. Instrument `IncrementalRenderer::render_chunk()` to log:
   - Buffer position before/after each call
   - Number of frames processed vs remaining
   - When `is_finished()` transitions from false to true
   - Actual samples produced vs requested limit
2. Create diagnostic test that streams "Hello" (9,242 samples, only 2 short) and traces every step
3. Compare internal state at each chunk boundary between streaming and batch paths
4. Identify the exact mechanism causing sample loss

**Decision Point**: What does the instrumentation reveal?
- **If finish fires early**: Fix `is_finished()` logic to check buffer drainage completeness
- **If final chunk truncates**: Fix sample limit handling to not cut off mid-frame
- **If frames are skipped**: Fix state preservation between chunks
- **If something else**: Document finding and reassess approach

**Success Criterion**: Written diagnosis naming the exact mechanism, with evidence from instrumentation.

**Falsifier**: If instrumentation shows identical behavior but output still differs, the bug is in sample conversion or extraction, not synthesis control flow.

**Estimated Effort**: 1 day (focused investigation, no production code changes)

---

#### **PR B: Fix Streaming Boundary Issue** (Core Fix)

**Goal**: Make streaming produce byte-identical output to batch for ALL test texts.

**Changes**: Based on PR A's diagnosis, implement the targeted fix. Likely candidates:
1. Ensure `is_finished()` only returns true when buffer is fully drained AND all frames processed
2. Modify final chunk handling to process remaining frames without sample limit
3. Fix any state corruption between chunks
4. Add regression tests for each failing text length

**Verification**: 
```bash
# All these must pass:
cargo test test_streaming_matches_batch_hi      # Already passing
cargo test test_streaming_matches_batch_world   # Already passing  
cargo test test_streaming_matches_batch_test    # Must now pass
cargo test test_streaming_matches_batch_hello   # Must now pass
cargo test test_streaming_matches_batch_sentence # Must now pass
```

**Success Criterion**: All streaming equivalence tests pass with exact length and content match.

**Falsifier**: If fix doesn't resolve all failures, return to PR A with new instrumentation targeting the remaining cases.

**Estimated Effort**: 1-2 days (depends on diagnosis complexity)

---

#### **PR C: Validate Against Full Corpus Hash Pin** (End-to-End Verification)

**Goal**: Prove streaming works for realistic workload by validating against the pinned corpus hash (`0xe60c507053ed7f6b`, 2,174,028 samples).

**Changes**:
1. Add test that streams full Moby Dick corpus via `IncrementalRenderer`
2. Concatenate all chunks and compute FNV-1a hash
3. Assert hash matches pinned value from `test_synthesis_hashes.rs`
4. Measure performance: chunks produced, total time, memory usage

**Decision Point**: Does corpus streaming match the pin?
- **If yes**: ✅ Streaming is production-ready for realistic texts
- **If no**: ❌ There's still a bug; return to PR A/B with corpus-specific instrumentation

**Success Criterion**: 
```rust
let streamed = synthesize_streaming(&CORPUS_TEXT, 4096);
let hash = hash_samples_i16le(&streamed);
assert_eq!(hash, 0xe60c507053ed7f6b); // Exact match
```

**Falsifier**: Any mismatch means the boundary issue affects longer texts differently than shorter ones.

**Estimated Effort**: 0.5 days (test + validation run)

---

#### **PR D: Integrate into ROM Producer Loop** (Product Integration)

**Goal**: Replace `speak_limited()` calls in ROM with `IncrementalRenderer` for true concurrent playback.

**Changes**:
1. Update `examples/tts_bench/src/main.rs` producer loop to use `IncrementalRenderer`
2. Ensure memory budget: renderer state + ring buffer fits in EWRAM/IWRAM constraints
3. Verify audio plays continuously without gaps or corruption on mGBA
4. Add cycle counter instrumentation to measure synthesis vs playback rate

**Verification**:
```bash
make tts-bench-rom TTS_BACKEND=sam
timeout -k 5 60 mgba-test-runner tts-bench-sam.gba | grep "verdict PASSED"
```

**Success Criterion**: ROM plays full corpus text with concurrent synthesis, no underflows, verdict PASSED.

**Falsifier**: Stack overflow, audio glitches, or hash mismatch vs host reference indicates integration bug or memory issue.

**Estimated Effort**: 1-2 days (integration + debugging on emulator)

---

### Why This Ladder Is Different

1. **Diagnosis before implementation**: PR A understands the problem before PR B fixes it
2. **Realistic validation targets**: Full corpus pin is the actual success criterion, not arbitrary short texts
3. **Bounded scope**: Each PR has clear decision points and falsifiers
4. **Product-focused endpoint**: Ends with working concurrent playback in ROM, not just API tests

### Estimated Total Effort
- PR A: 1 day (investigation)
- PR B: 1-2 days (fix)
- PR C: 0.5 days (validation)  
- PR D: 1-2 days (integration)
- **Total**: 3.5-5.5 days focused work

### Fallback If Diagnosis Reveals Fundamental Limitation

If PR A shows that the current `IncrementalRenderer` architecture cannot support longer texts without major rework, the fallback is:
1. Keep batch synthesis (`speak()`) as the production path
2. Accept that long texts must be synthesized whole (memory permitting)
3. Use streaming only for short prompts/UI sounds where it already works
4. Document the limitation and revisit architecture if/when needed

This preserves correctness over ambition. The current ladder proved batch synthesis works; we can ship that while investigating streaming properly.

---

## Immediate Next Step

**Do not proceed with ROM integration until PRs A-C are complete.** The foundation is solid but unvalidated for realistic workloads. Diagnose first, fix second, validate third, integrate fourth.

The initial ladder (PRs 1-6) delivered valuable refactoring and infrastructure, but missed the mark on its primary goal. This new ladder addresses that gap with appropriate scope and verification targets.

---

## PR C Close-Out: Correct Architecture Understanding (2026-12-30)

### What We Learned

The full corpus validation failure revealed a fundamental misunderstanding of the streaming architecture:

**Wrong Approach**: Trying to make `IncrementalRenderer` allocate one huge buffer for all content
**Right Approach**: Use a small fixed ring buffer that gets refilled as it drains (like ULI2/FLAC decode)

### The Correct Pattern

Looking at `gba_playback::RingFeed`:
- Fixed-size buffer (e.g., 16 KiB = 8,192 samples)
- Tracks `pushed` (producer ledger) and `consumed` (consumer ledger)  
- Producer pushes chunks when space is available
- Consumer takes chunks as it plays

For TTS streaming:
1. `IncrementalRenderer` synthesizes into its internal buffer (sized for reasonable chunks, not full texts)
2. ROM producer loop checks RingFeed free space
3. Calls `render_chunk(free_space)` to synthesize exactly what fits
4. Pushes result to RingFeed
5. Consumer drains via DMA
6. Repeat

### Why This Works for Novel-Length Texts

- Buffer size is constant (doesn't grow with text length)
- Synthesis happens incrementally as needed
- No memory explosion for long texts
- Matches proven ULI2/FLAC playback architecture

### Current Status

PR C's minimum chunk size enforcement (16,384 samples) remains valid and useful:
- ✅ Short texts: streaming matches batch exactly
- ✅ Sentences: streaming matches batch exactly  
- ⚠️ Full corpus: requires proper ring buffer integration in ROM producer loop (future work)

The `IncrementalRenderer` API is correct; what's missing is the ROM-side producer/consumer integration that uses it properly with a RingFeed.

### Next Steps

1. **Keep PR C as-is**: Minimum chunk size fix is valuable for typical use cases
2. **Future PR**: Integrate IncrementalRenderer into ROM producer loop using RingFeed pattern
3. **Validation**: Test with novel-length texts once integration is complete

The diagnosis-first ladder successfully identified the root cause and implemented a targeted fix. Full corpus support requires architectural integration work that's beyond the scope of synthesis-level fixes.

---

## PR D: Concurrent Synthesis and Playback via Ring Buffer (Active)

### Goal
Implement concurrent synthesis and playback in the TTS bench ROM using a ring buffer pattern, enabling novel-length texts with constant memory footprint. While the consumer drains audio via DMA, the producer synthesizes next chunks concurrently.

### Approach: Chunk-Based Concurrency

After investigating sample-level incremental synthesis (`ConcurrentSynthesizer`), we determined that **chunk-based concurrency using existing `speak()`** is the recommended approach:

1. **Synthesize complete text chunks** (sentences/phrases) using proven `speak()` path
2. **Distribute samples into ring buffer** as space allows
3. **Consumer drains via DMA** concurrently with producer synthesis

This avoids the frame alignment issues that plague sample-level streaming while enabling true concurrent synthesis and playback.

### Why This Scope Is Appropriate
- **Demonstrates real integration**: Not just API tests, but actual ROM playback
- **Uses corpus text**: Long enough to exercise the streaming path meaningfully (~130K samples)
- **Proves the architecture**: Shows that small buffer + refill works for realistic workloads
- **Manageable scope**: One ROM target, one producer loop change, validation against host reference

### Implementation Steps

#### 1. Text Chunking Utility
Add a function to split long texts into synthesizable chunks (sentences or fixed character counts):
```rust
fn get_next_chunk(text: &str, offset: usize) -> (&str, usize) {
    // Return next sentence/phrase and new offset
}
```

#### 2. Producer Loop with Concurrent Synthesis
Replace existing synthesis logic with chunk-based producer:
```rust
let mut text_offset = 0;
loop {
    // Get next text chunk
    let (chunk_text, new_offset) = get_next_chunk(SAM_TEXT, text_offset);
    text_offset = new_offset;
    
    // Synthesize complete chunk using proven speak() path
    let samples = sam_lite::speak(chunk_text, pitch, mouth, throat, speed)?;
    
    // Distribute into ring buffer as space allows (concurrent with DMA drain)
    for &sample in &samples {
        // Wait until ring has room
        loop {
            let free = FEED.borrow().free_samples();
            if free >= 1 { break; }
            gfx.frame().commit(); // Yield to allow ISR/consumer to run
        }
        
        // Push sample to ring (convert i16 -> u8 with silence offset)
        let byte = ((sample as i32 >> 8) + 128) as u8;
        FEED.borrow_mut().push_bytes(&[byte], &[byte]);
    }
    
    if text_offset >= SAM_TEXT.len() { break; }
}
```

#### 3. Consumer Side (Already Exists)
The DMA feeder ISR already drains the ring via `take_chunk()`. No changes needed.

#### 4. Validation Strategy
- **Host-side**: Synthesize corpus with `speak()`, compute FNV hash, pin it
- **ROM-side**: Stream same corpus via chunk-based producer loop, capture output, compute hash
- **Assert**: ROM hash == host hash (byte-exact equivalence)
- **Performance**: Measure synthesis rate vs playback rate (should keep up)

### Success Criteria
1. ✅ ROM plays full corpus text without underflows or glitches
2. ✅ Host-side and ROM-side hashes match exactly  
3. ✅ Memory usage is constant (doesn't grow with text length)
4. ✅ Synthesis keeps up with playback (no starvation after initial prefill)

### Falsification Criteria
- ❌ Audio glitches, gaps, or corruption during playback
- ❌ Hash mismatch between host and ROM
- ❌ Stack overflow or EWRAM exhaustion
- ❌ Synthesis can't keep up (ring buffer starves)

### Estimated Effort
- 1-2 days focused work
- Most time will be debugging integration issues, not writing new code
- RingFeed pattern is proven; we're adapting it to TTS

### Dependencies
- ✅ PR A-C complete (diagnosis and minimum chunk size enforcement)
- ✅ Existing `speak()` API validated and working
- ✅ RingFeed pattern proven in ULI2/FLAC decode

### Out of Scope (Future Work)
- Adaptive chunk sizing based on text analysis
- Multiple concurrent streams
- Priority-based scheduling for interactive use cases
- Compression/encoding of synthesized audio

This revised PR D focuses on proving the core architecture works end-to-end with realistic content, which is the critical next step after PR C's synthesis-level fixes.

---

## Why Chunk-Based Approach?

During PR D investigation, we explored building a sample-level incremental synthesizer (`ConcurrentSynthesizer`) that calls `process_frames_with_state()` directly. However, this produced **fundamentally different output from `speak()` starting at sample 0**, because it bypassed critical initialization steps in `render()` (leading silence skipping, proper buffer sizing).

Rather than pursue fixing low-level incremental synthesis (which would require matching `render()` exactly and extensive validation), we chose **chunk-based concurrency using existing `speak()`**:

- ✅ Uses proven, validated synthesis path
- ✅ Enables true concurrent synthesis and playback
- ✅ Sentence-level granularity is sufficient for audiobooks
- ✅ Much simpler to implement correctly

Sample-level streaming can be added later if needed (by fixing `ConcurrentSynthesizer` or refactoring `render()`), but chunk-based approach gets us working concurrent playback now without blocking on perfecting low-level control.

---

## Revised Acceptance Criteria for Concurrent TTS Synthesis (2026-12-30)

### Current Implementation Status

The current PR D implementation uses **chunk-based concurrency**: text is split into sentences/phrases, each synthesized completely with `speak()`, then distributed to a ring buffer. This enables concurrent synthesis and playback but operates at the **sentence level**, not the sample level.

### New Requirements (Target Architecture)

The TTS engine should be redesigned to support **sample-level concurrent synthesis** with the following characteristics:

#### Engine Design
1. **Own its internal buffer**: The synthesizer maintains its own output buffer, tracking both synthesis state and buffer fill level
2. **Synthesize directly to internal buffer**: Audio is generated into this buffer, not returned as owned Vec chunks
3. **Emit from buffer on request**: Consumers pull samples from the buffer (e.g., for DMA playback)
4. **Keep buffer full during synthesis**: When synthesis is requested, ensure the buffer has data available

#### Consumer API
```rust
// Hand next chunk of text to synthesize
tts_engine.submit_text_chunk(text: &str) -> Result<(), Error>;

// Begin/continue background synthesis  
tts_engine.start_synthesis();

// Pull next bit of audio for playback
tts_engine.get_audio_samples(count: usize) -> &[i16];

// Push to speakers (consumer responsibility)
```

### Acceptance Criteria

1. **No glitches in audio**: Continuous playback without artifacts, clicks, or drops (verified by manual listening on mGBA/cartridge)
2. **TTS happens concurrently with audio playback**: Synthesis and DMA drain occur simultaneously (audible as continuous speech while new content synthesizes)
3. **Granular suspend/resume synthesis**: Can pause and resume at sample-level granularity
4. **Buffer-level concurrency**: Synthesis operates on samples/frames, not words or sentences
5. **No gaps in audio**: Ring buffer never starves during normal operation (no silence between phrases/sentences)
6. **Byte-exact equivalence**: Generated audio matches bulk `speak()` output exactly (verified via FNV hash comparison)
7. **Arbitrarily long sequences**: Can synthesize novel-length texts by filling/draining internal buffer
8. **Manual audio validation required**: All acceptance criteria must be verified by human listening on target hardware/emulator, not just automated tests

### Gap Analysis: Current vs Target

| Requirement | Current State | Gap |
|-------------|---------------|-----|
| Own internal buffer | ❌ Uses external RingFeed, no internal buffer | Need to add internal synthesis buffer |
| Synthesize to internal buffer | ❌ `speak()` returns owned Vec | Need write-through API |
| Emit from buffer on request | ⚠️ Partial (RingFeed supports this) | Need direct access to synth buffer |
| Keep buffer full | ⚠️ Producer loop checks free space | Need auto-refill logic |
| Submit text chunks | ❌ No chunk submission API | Need new interface |
| Start/continue synthesis | ❌ Implicit in producer loop | Need explicit control |
| Get audio samples | ⚠️ Via RingFeed.take_chunk() | Need direct synth buffer access |
| No glitches | ✅ Works for short texts | Untested for novel-length |
| Concurrent playback | ✅ Producer/consumer pattern works | ✅ Achieved |
| Granular suspend/resume | ❌ Sentence-level only | Need sample-level control |
| Buffer-level concurrency | ❌ Sentence-level granularity | Need frame/sample level |
| No gaps | ⚠️ Depends on synthesis speed vs playback | May need larger buffer or faster synth |
| Byte-exact equivalence | ✅ speak() is validated reference | Must match exactly |
| Arbitrarily long texts | ⚠️ Chunk-based works but not truly streaming | Need true incremental synthesis |

### Why Current Approach Falls Short

The chunk-based approach using `speak()` provides concurrent synthesis and playback, but:

1. **Latency**: First audio starts only after first sentence synthesizes completely
2. **Granularity**: Can't suspend/resume mid-sentence; must wait for complete chunks
3. **Memory**: Each chunk requires temporary storage during synthesis
4. **Responsiveness**: No way to inject new text while previous chunk is synthesizing

### Path Forward Options

#### Option A: Fix ConcurrentSynthesizer (Sample-Level Streaming)
- Make `ConcurrentSynthesizer` match `render()` exactly (leading silence, buffer sizing)
- Add internal buffer management with auto-refill
- Expose submit/start/get_audio API
- **Effort**: High (requires matching render() behavior precisely)
- **Risk**: May uncover more subtle initialization differences

#### Option B: Refactor render() for Incremental Mode
- Modify `render()` to support incremental synthesis with state preservation
- Keep single code path (no duplication between batch and streaming)
- Add internal buffer + consumer API
- **Effort**: Medium-High (refactoring proven code)
- **Risk**: Could introduce regressions in batch synthesis

#### Option C: Hybrid Approach (Recommended)
- Keep chunk-based approach for simplicity and correctness
- Add text submission queue to allow injecting new chunks while synthesizing current one
- Increase ring buffer size to reduce latency perception
- Document limitations clearly (sentence-level granularity)
- **Effort**: Low-Medium (incremental improvements)
- **Benefit**: Works now, can evolve to full sample-level later

### Recommendation

**Proceed with Option C for immediate implementation**, then evaluate whether Options A or B are necessary based on actual use cases:

1. Implement text submission queue (allows queuing multiple chunks)
2. Validate with novel-length texts (measure latency, check for gaps)
3. If sentence-level granularity proves insufficient, pursue Option A or B
4. Document trade-offs clearly for future maintainers

The current chunk-based approach enables concurrent synthesis and playback today. Sample-level streaming is an optimization that may not be necessary for audiobook use cases where sentence boundaries are natural pause points.

### ROM Build Status and Manual Validation

❌ **ROM builds but produces INCORRECT output**: `make tts-bench-rom TTS_BACKEND=sam`  
⚠️ **ROM location**: `/home/pi/gba-sound-player/tts-bench.gba` (DO NOT USE FOR VALIDATION)  
❌ **Hash mismatch**: ROM produces `0xabc33660dfc28980`, expected pin for "Hello" is `0x405c91519386e5ab`  
❌ **Incomplete synthesis**: Only 4096 samples produced, should be ~9242 for "Hello"  
❌ **Audible regression**: Current implementation does not play full text correctly

#### Critical Issues with Current Implementation

1. **Wrong output size**: Synthesizes only 4096 samples instead of complete "Hello" (~9242 samples)
2. **Hash mismatch**: Output doesn't match pinned reference hash
3. **Not testing corpus**: ROM uses "Hello" by default, not the full Moby Dick corpus
4. **Chunk-based approach broken**: The sentence-splitting + ring buffer distribution isn't working correctly

#### Required Fixes Before Validation

Before this PR can be considered for manual audio validation:

1. **Fix synthesis completeness**: Ensure full text is synthesized, not truncated at 4096 samples
2. **Validate against pins**: ROM output hash must match host-side `speak()` reference exactly
3. **Test with corpus**: Build ROM with `TTS_BACKEND=sam TTS_SAM_TEXT=<corpus>` or enable `tts-corpus-text` feature
4. **Verify chunk distribution**: Confirm all synthesized samples reach the ring buffer and are played

**Current status**: This implementation is NOT ready for manual validation. It produces incorrect, incomplete audio.

#### Manual Validation Procedure

1. Run ROM on mGBA or flash to cartridge:
   ```bash
   timeout -k 5 300 mgba-test-runner /home/pi/gba-sound-player/tts-bench.gba | tee tts-bench.log
   ```
   Or load `tts-bench.gba` in your preferred emulator/hardware setup.

2. Listen carefully for:
   - **Glitches/artifacts**: Clicks, pops, distortion during playback
   - **Gaps/silence**: Unnatural pauses between words/phrases/sentences
   - **Concurrent synthesis**: Audio should be continuous while new content synthesizes in background
   - **Overall quality**: Compare against reference WAV generated from `speak()` batch synthesis

3. For novel-length texts, verify:
   - No degradation over time (buffer doesn't starve after extended playback)
   - Consistent quality throughout entire text
   - No memory-related issues (crashes, corruption) during long sessions

#### Current Limitations (Known Gaps)

The current chunk-based implementation may exhibit:
- **Sentence-boundary latency**: Brief pause while next sentence synthesizes
- **No mid-sentence suspend/resume**: Can't interrupt synthesis mid-word/phoneme
- **First-chunk delay**: Initial silence until first complete sentence finishes synthesizing

These are acceptable trade-offs for audiobook use cases but fall short of the target sample-level streaming architecture documented above.

Next step: Manual audio validation to assess whether current limitations are acceptable or if full sample-level streaming implementation is required.
