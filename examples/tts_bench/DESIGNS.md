# TTS Design Notes

**Status**: Reference  
**Date**: 2026-12-30 (updated with sample-level streaming specification reference)  
**Purpose**: Consolidated design decisions and research findings for the TTS effort. This document replaces five separate design/research/ladder documents that were scattered across the crate.

Each section below is a focused concept, referenced by [`README.md`](README.md) and [`TTS_PLAN.md`](TTS_PLAN.md). Superseded implementation ladders (the #302 seam ladder, the glottis integration ladder steps 1–4) have been deleted: their work landed, and the code plus `PATCHES.md` is the record of it.

**Note on Current Work**: The current focus is implementing a **sample-level concurrent TTS streaming engine** as specified in [`SAMPLE_LEVEL_STREAMING_SPEC.md`](SAMPLE_LEVEL_STREAMING_SPEC.md). Previous attempts at chunk-based or sentence-level approaches (PRs #344-#354) were closed as inadequate. The specification defines requirements for true sample-level synthesis with internal buffer management, granular suspend/resume, and byte-exact equivalence to batch synthesis.

## Table of Contents

1. [The Streaming Seam (`TtsSource`)](#1-the-streaming-seam-ttssource)
2. [Per-Backend Clocks (`tps`-first)](#2-per-backend-clocks-tps-first)
3. [Backend Selection (exactly one engine per build)](#3-backend-selection-exactly-one-engine-per-build)
4. [Front-End Memory (sentence splitting + bump pool)](#4-front-end-memory-sentence-splitting--bump-pool)
5. [Memory Placement: IWRAM vs EWRAM](#5-memory-placement-iwram-vs-ewram)
6. [Engine Research: What the Candidates Actually Do](#6-engine-research-what-the-candidates-actually-do)
7. [Measurement Discipline](#7-measurement-discipline)
8. [The Corpus](#8-the-corpus)
9. [Voice Configuration System](#9-voice-configuration-system)
10. [Concurrent Playback Architecture](#10-concurrent-playback-architecture)
11. [Streamed Buffering and Draining for SAM](#11-streamed-buffering-and-draining-for-sam)
12. [Automated Testing Architecture](#12-automated-testing-architecture)
13. [Historical: What Landed, and Where the Record Is](#13-historical-what-landed-and-where-the-record-is)

---

## 1. The Streaming Seam (`TtsSource`)

**Problem**: The original seam was batch-shaped — `synthesize(text) -> Vec<i16>` — which is incompatible with both candidate engines. MBROLA's library mode is pull-based; glottis is push-with-backpressure. A batch trait also cannot show a live underflow, and the corpus (~1.5 M samples) against a 4 KiB buffer would silently truncate to 2.7% and report an RTF for it.

**Decision**: Three-method streaming shape (landed, PR #305, merge `7d4e09d`):

```rust
pub trait TtsSource {
    fn feed(&mut self, text: &str) -> Result<(), TtsError>;
    fn pull_frame(&mut self, out: &mut [i16]) -> Result<usize, TtsError>;
    fn is_finished(&self) -> bool;
    fn reset(&mut self);
    fn current_word_boundary(&self) -> Option<u32> { None }
}
```

**The contract that matters:**

- **`feed` may be called repeatedly**; more text may follow at any time. It queues, it does not synthesize.
- **`pull_frame` returns however many samples are available right now** — possibly fewer than asked, possibly zero. `Ok(0)` means "nothing ready, but not finished"; the caller retries later.
- **End-of-stream is a distinct state**, queried via `is_finished()`, never signalled through `pull_frame`'s return value. This keeps "empty right now" from being conflated with "done forever."
- **Flow control belongs to the harness**, expressed as pull size. The ring's `free_samples()` is the honest bound; an engine should not declare frame sizes it cannot guarantee.
- **Word boundaries are optional.** glottis tracks phone-granular segments with a `word_start` flag; MBROLA does not report them at all. A required method would force harness-side bookkeeping onto engines whose architecture does not want it. Highlighting sync is an audiobook-UI concern, not a measurement one.

**Rejected alternatives**: redefining `synthesize` to mean "more text" (the name still implies completion); an iterator/pull shape (forces "text fully known up front," which chapter navigation will violate).

---

## 2. Per-Backend Clocks (`tps`-first)

**Problem**: The original `rate` module derived `ticks_per_sample` from a declared `RATE_HZ` and pinned the rate to power-of-two divisors of 2²⁴. That made "declare `tps = 761`, get ≈22,046 Hz" a **compile error** — exactly the per-engine rate the crate's fairness rule asks for. There was also no per-backend clock selection, so a fair cross-engine comparison had no mechanism.

**Decision**: `tps` is the declaration; every other figure derives from it (landed, PR #307, merge `47b3a38`). Each backend declares its clock through a `Clock` trait:

```rust
pub trait Clock {
    const TICKS_PER_SAMPLE: u16;
    const CHUNK_SAMPLES: u32;
}
```

The selected backend's impl is re-exported at crate level (`SelectedClock`, `ticks_per_sample()`, `rate_hz_x1000()`, …), so the ROM reads one set of figures regardless of which engine is linked. Every derived figure — rate (as a milli-Hz rational), period, DMA words, the power-of-two test for the shift clock — is pinned with `const _: () = assert!`, so a declaration whose arithmetic does not hold is a compile error rather than a measurement artifact.

**Why the hardware's primitive is `tps`**: timer0's overflow amount is a plain 16-bit register, and `rate = MIXER_TICK_HZ / reload`. At `tps = 761` every sample period is *exactly* 761 CPU cycles, so sample N always begins at cycle N×761. The rate quantizes and holds for the whole track; it does not drift.

**What a non-power-of-two rate costs**: not drift, but the UI clock. `gba-playback`'s `nodiv::seconds_at` is a shift (`pos >> RATE_LOG2`), exact only when the rate is a power of two. At 761 ticks/sample there is no such shift, so samples→seconds needs a reciprocal multiply (the `bar_recip` pattern) with a bounded ~1 s error unless its bake-time constant is rounded. `rate_log2()` returns `None` for those clocks: there is no shift to take, and the consumer must bring its own reciprocal rather than silently truncating.

**The three ways an engine bridges a rate gap**, in rough order of preference:

| mechanism | cost | effect |
|---|---|---|
| **Move the chain's rate** toward the engine's | none in the audio path | no conversion at all |
| **Play at the mismatched rate** — push frames unchanged | none | audio runs fast or slow by the ratio; fine when the rates are close, unacceptable when they are not |
| **Resample** to the chain's rate | ~8–20 cycles per output sample (linear interpolation) | pitch/tempo preserved; bandwidth limited by the chain's Nyquist |

glottis takes the first: it synthesizes at 22,050 Hz natively, and `tps = 761` programs the chain to 22,046.276 Hz — within −0.3 cents, inaudible, with no conversion anywhere. (For contrast: pushing 22,050 Hz frames through a 16,384 Hz chain runs ~34% fast, about half a semitone.)

---

## 3. Backend Selection (exactly one engine per build)

**Problem**: `main.rs` instantiated `StubSource` unconditionally; the backend feature system existed only as a comment. A `TTS_BACKEND=<engine>` build would link the engine, run the stub, and print `PASS` — the gate going green on an engine never exercised.

**Decision** (landed): exactly one `backend-*` feature must be selected. None selected is a `compile_error!` in `probe.rs`; two engines selected is a `compile_error!` in `main.rs` naming both. Every log's first line and verdict name the active backend (`backend: glottis` / `backend=glottis`), so no fallback-to-stub failure mode exists to guard against again, and a stub run's `PASS` can never be read as an engine measurement.

**Adding an engine**: declare its feature in `Cargo.toml`, implement `TtsSource` and `Backend` (a `NAME` plus a source constructor) beside it, list the feature in the guard's `any(..)` in `probe.rs`, and build with `--features backend-<name>`. The measurement harness is generic over `impl TtsSource`, so the same walk, timing windows and stats fold drive every backend without modification — which is what makes RTF figures comparable across engines.

**Fairness rules that come with it**: identical corpus for every engine; identical build profile (`opt-level = 3`, `lto = "fat"`); each backend declares the rate that minimizes *its* conversion cost, with any conversion reported separately from synthesis. If one engine pays for work another never does, the two RTF numbers are not measuring the same thing.

---

## 4. Front-End Memory (sentence splitting + bump pool)

**Problem**: glottis's front end materializes a whole sentence's plan before emitting a single sample. Measured on host with a counting `GlobalAlloc`: peak live heap is **~1 KB per word of sentence length**, unbounded from the engine's side — nothing in glottis's source bounds a `Draft` or an `Utterance`. The same 400 words cost 410 KB as one sentence, 79 KB as 8×50-word sentences, 27 KB as 40×10-word sentences: a **15× reduction** for identical text.

The binding constraint follows directly: a single sentence whose front-end working set exceeds ~100 KB does not fit the EWRAM headroom a TTS image would have (~130 KB before the ring and UI state), and no external allocator can change that, because the allocation is internal to glottis's whole-sentence plan build.

**Decision** (landed): **bound the sentence at the harness; serve the bounded front end from a fixed pool.** Do not build a general-purpose heap allocator.

- **The harness owns sentence segmentation** (`src/split.rs`): break on sentence-final punctuation (`.`, `?`, `!`) *and* on a hard word-count cap. Punctuation alone is not enough — real ebooks contain run-on sentences, semicolon chains and list-like prose that blow past any punctuation-only rule. The cap is the mechanism that makes the bound hold for *any* text.
- **The cap is a declared tuning constant**: `MAX_WORDS_PER_SENTENCE = 60`, ~65 KB of front-end peak at the measured slope. It trades memory pressure against prosodic fidelity (splitting mid-thought changes prosody at the boundary), and it should be chosen by measurement, then re-measured when the corpus or engine changes — not guessed.
- **A fixed bump pool** (`src/pool.rs`): 96 KiB over a static EWRAM region, sized to the cap with ~50% margin. glottis's allocation pattern is known and bounded — per-sentence, linear in word count, freed before the next sentence (measured: 100 consecutive sentences through one `Speaker`, peak 38 KB, end live 9 KB, no growth) — so it needs a region that cannot fragment and fails **by name** on exhaustion, not a general allocator. `dealloc` is a no-op; the whole region is reclaimed by `reset()` between sentences. Exhaustion returns null, which the bridge turns into a named `TtsError`, never a panic.

**What this deliberately does not do**: support arbitrarily long single sentences. That is not a limitation to engineer around — it is a property of glottis's front end that no external allocator can change. The honest answer is to bound the input and say so. "Robust for long-running sentences" is satisfied by **splitting them**, not by surviving them whole.

**Lifetime model**: front-end allocations live for one sentence and are released before synthesis of the next. glottis's `Speaker` retains nothing across calls, which is what makes the reset-between-sentences pattern correct rather than a leak.

> **Correction (2026-12-27): this section bounded one of two allocations that grow with sentence length.**
> The pool above bounds the *front end's* working set, which scales with word count. It does not bound the
> **output buffer**, which accumulates a whole sentence's samples before draining and scales with
> *synthesized audio* — a different axis entirely. Measured: a 10-word sentence needs ~220 KiB against
> 256 KiB of EWRAM shared with this pool, the engine and the stack, and panics on allocation failure. The
> binding constraint on sentence length is that buffer at roughly **8–9 words**, not the declared cap of 60.
> See [`findings/FINDINGS-OUTPUT-BUFFER-BOUND.md`](findings/FINDINGS-OUTPUT-BUFFER-BOUND.md). The fix is
> incremental draining — Track 1's subject — and until it lands, `MAX_WORDS_PER_SENTENCE = 60` describes a
> sentence length this image cannot synthesize.

---

## 5. Memory Placement: IWRAM vs EWRAM

**The project's rule**: hot-path variables go in IWRAM where possible — EWRAM has a bigger pool but is slower, and we only use it when we can get away with it without performance impact. IWRAM is fast code/data *and the stack, one budget* (32 KiB total; the album player's product image leaves ~6.4 KB of stack under `.iwram` 26,120 B). EWRAM (256 KiB) is the slack.

Applied to TTS:

| what | where | why |
|---|---|---|
| **The front-end pool** (96 KiB) | **EWRAM** | Not hot-path in the per-sample sense: touched during `Utterance::build_in`, a per-sentence burst, released before synthesis. The per-sample DSP loop reads glottis's filter state, not the pool. Putting 96 KiB in IWRAM would consume the entire budget several times over and starve the stack. |
| **glottis's per-sample DSP state** (`engine`/VTM filter state) | **IWRAM where it fits, measured** | This *is* the hot path: the per-sample resonator loop and the per-frame coefficient update touch it every sample / every 32 samples. But glottis's fields are private, so "what fits in IWRAM" cannot be answered from the source alone — it is measured on target (`size -A` of a build with real synthesis linked), not guessed. |
| **The audio ring / FIFO** | **EWRAM** | DMA-targeted; already lives there in every image in this repo. Moving it is not a TTS question. |
| **glottis's static tables** (`dictdat` 495 KB, `KNOWN` 327 KB, formant table 3.6 KB) | **ROM/`.rodata`** | Immutable lookup data read during word lookup, not per-sample. Cart space is abundant (32 MiB ceiling); IWRAM is not. No pinning needed unless a measurement says the lookup path is hot enough to matter — and its structure suggests it is not (per-word, not per-sample). |

**The rule in one line**: IWRAM for what the per-sample loop touches and nothing more; EWRAM for everything whose access class is per-sentence or colder; and every placement that matters gets an A/B before it is trusted. This repo has measured both directions — the album player's OBJ shadow stayed in EWRAM *because* of the measurement (973/1,030 c in EWRAM vs 434/535 c in IWRAM, but the pair did not move because the cost was 432 B of stack).

**A note on `static` and placement**: declaring a large `static` does **not** place it in IWRAM. Default placement is EWRAM (or `.bss` if zero-initialized). IWRAM placement requires an explicit `#[unsafe(link_section = ".iwram")]` attribute, feature-gated so portable consumers build without the GBA link-script contract (`flac-lite`'s `iwram-pin` feature is the precedent). The front-end pool takes no such attribute, deliberately.

---

## 6. Engine Research: What the Candidates Actually Do

### glottis-tts (the current integration)

- **API**: async, sample-at-a-time — `write_sample(&mut self, sample: i16) -> impl Future`. Its docs are explicit that *"`write_sample` may wait, to keep pace with an audio device."* It was designed for a device-paced consumer; it is the only candidate whose API already assumes streaming.
- **Arithmetic split**: the per-sample DSP is **already fixed-point** — Q28 coefficients, Q27 signals, integer biquads (9 cascade resonators + nasal zero, ~6 more in the parallel branch), all integer `mul`/shift. The float work (`libm::powf/sinf/cosf/expf`, 42 call sites in `_vtm.rs`) is concentrated **per-frame** (every 32 samples ≈ every 1.45 ms at 22,050 Hz), not per-sample.
- **Tables, not libm, for the hot coefficients**: `cos_hz` and `pole_radius` interpolate from `COS_TABLE` (513 entries) and `EXP_TABLE` (257 entries) — ~3 KiB total, ROM-resident. The resonator coefficient path is therefore table lookup + interpolation, mostly integer, *not* a libm call.
- **Where the libm calls actually are**: ~3 `powf` per frame in `apply_voice()` (voice-profile scaling of pitch and RD), plus the glottal pulse generator's band-limited impulse (`sinf`/`cosf` over a window). This is the float budget that matters on ARM7TDMI, which has no FPU.
- **Front end**: allocates per sentence — `Reading` holds `Vec<u8>` tokens and `Vec<String>` texts; `Utterance::build_in` materializes the full phone/syllable/word plan. Dictionary lookup (`_dread::lookup`) returns a `Vec<u8>` per word; morphological analysis (`_morph::compose`) allocates per stem/suffix combination; letter-to-sound (`_lts::word`) allocates several `Vec<u8>` per word. This is the allocator-pressure surface, and it is why §4's sentence cap exists.
- **Word boundaries**: tracked natively at phone granularity with a `word_start` flag, reported back through the sink. Unlike MBROLA, glottis can answer "which word is playing" without harness-side bookkeeping.
- **Rate**: 22,050 Hz native (44,100 behind a feature). See §2 for why the chain is programmed at `tps = 761` rather than resampled.
- **Non-ASCII handling**: its normalizer explicitly handles the corpus's tricky characters — its own test suite pins em dash and curly apostrophe transliteration. Not rejected, not mangled.

### MBROLA (the named fallback)

- **Library mode is already streaming**: `readtype_Mbrola(mb, buffer_out, nb_wanted, sample_type)` is output-driven — the caller asks for N samples, the engine synthesizes only as many diphone frames as it needs and returns the effective count (0 = end of stream). Exactly the pull shape a ring-buffered player wants.
- **The unit of work is a pitch-synchronous OLA frame**, not a diphone: output per synthesis step is roughly one pitch period, ~50–200 samples at voice frequencies — sub-millisecond to a few milliseconds of audio per step. Flow control is trivial: the caller decides when to call, and the engine does one frame's worth of work per call.
- **Internal buffering is tiny**: `ola_integer[2*MBRPeriod]` int16 — a few hundred bytes to ~1.6 KB depending on the voice. Plus two diphones' pitch data in flight (synthesis of one diphone needs pitch information from the next).
- **Cost structure**: per OLA frame, a `memmove` of the OLA window plus either an unvoiced weighted-copy loop or a voiced interpolation between two database frames with a Hanning weight. Once per diphone: `MatchProsody` and `Concat`. **The core DSP is int16 in/out but the prosody matching is float** (`theta1/theta2/beta`, `GetPitchPeriod`) — software float on ARM7TDMI, a real cost that an "integer arithmetic" summary would understate.
- **Mimbrola is the embedded precedent**: a working MBROLA-on-ESP32 port that uses the library-mode pull API unchanged into a 1,024-sample int16 buffer, drained one sample at a time by the audio task; synthesis runs only when it empties. Static allocation (`USE_STATIC_MBROLA` puts the whole struct in BSS), no malloc on the synthesis path, voice data read from SPI flash on demand with A-law/µ-law options that halve or quarter the footprint. The GBA analogue is cartridge ROM reads — memory-mapped and cheap. **This is the ring-buffer pattern this crate needs, already proven at microcontroller scale.**
- **No word-boundary tracking**: the parser sees phones; word boundaries are a front-end concern the engine does not report back. `current_word_boundary()` would have to be built by the harness counting samples per word, or by extending the port — evidence for keeping word boundaries optional (§1).
- **Rate**: database-defined, typically 16 kHz — below glottis's 22,050 Hz and close to the scaffold's original 16,384 Hz placeholder.

### Cross-engine comparison

| Property | MBROLA (port) | glottis-tts | Seam implication |
|---|---|---|---|
| Synthesis granularity | OLA frame ≈ one pitch period (50–200 samples) | one sample (frame of 32 for coefficients) | `pull_frame` must accept "produced fewer than asked" as normal, not exceptional |
| Internal buffering | bounded: one OLA window + 2 diphones (~KB) | none beyond current phone state | neither needs a large input queue; feed can be sentence/paragraph-granular |
| Text input shape | phoneme command stream, pulled line-by-line | normalized text or pre-tokenized phones | `feed` means "here is more text," callable repeatedly — not "here is all of it" |
| Backpressure | caller-driven (pull API) | sink-driven (`write_sample` may wait) | both reduce to: **the harness pulls only when the ring has room** |
| Float in hot path | prosody matching (per diphone) | per-frame coefficient update (per 32 samples); DSP is fixed-point | measurement must separate float-heavy phases; neither is "all integer" |
| Word boundaries | none in engine | phone segments with word flags | optional capability, not a required method |
| Voice data | ROM/flash-resident diphone DB, read per diphone | static 3.6 KB formant table + dictionary/LTS in ROM | both fit "data in cart, code in IWRAM"; voice-pack size is a ROM-budget question, not RAM |
| Native rate | database-defined, typically 16 kHz | 22,050 Hz | the chain's rate must be per-engine (§2); neither matches a power-of-two placeholder |
| Allocator use | none on synth path (static + flash reads) | front end allocates per sentence | host witness and ROM must agree on *when* allocation happens; peak heap is part of "can this run on the GBA" |

### What remains open from the research

1. **Worst-case cost per synthesis step.** Neither engine's code tells us cycles; measurement will. For MBROLA it is `MatchProsody + Concat + OverLapAdd` for one diphone (variable with phone pair, float included); for glottis it is one sample's fixed-point DSP plus, every 32nd sample, the float frame update plus, per phone, `load()`/`build_path()`. The flow-control bound the seam needs is **not knowable from the API** for either engine — which pushes toward "the harness chooses the pull size and the engine promises only to make progress," with worst-case *time* per pull measured, not declared.
2. **Front-end vs synthesis cost separation.** glottis offers it structurally (`sentence()` takes pre-tokenized phone tokens and skips the front end entirely); MBROLA's parser is interleaved with synthesis (the `grabLine` callback fires inside `NextDiphone`). A fair comparison needs a way to run the front end once and time synthesis alone for *both* engines.
3. **mGBA timing under concurrent DMA.** Unresolved from code reading; needs an experiment. The album player's `handler_samples`/timer2 pattern is the starting point. This is a harness question, orthogonal to the trait shape.

---

## 7. Measurement Discipline

Carried from `uli_bench` / `opus_spike`, and load-bearing for every number this crate reports:

- **Correctness before speed.** No RTF number is ever trusted from an image whose synthesis is not proven byte-identical to a host pin on its own embedded bytes. The corpus pin is verified *before* synthesizing; a mismatch fails by name (`FAIL corpus pin`) rather than silently falling back to a shorter string.
- **IRQ-off windows.** Every timing window runs inside agb's critical section, so an interrupt landing mid-window cannot inflate the figure.
- **Empty-window calibration first.** Measure harness overhead with an empty window and subtract it from raw, so the reported cost is synthesis, not bookkeeping.
- **No division on the measured path.** The ROM reports sum + count; the mean is derived host-side as arithmetic. ARM7TDMI has no hardware divide, and a divide near the numbers being measured perturbs them. `stats.rs`'s fold is division-free by construction, with cycles accumulating in `u64` so even a pathological 2³²-cycle window cannot wrap the sum.
- **Wrap is loud.** A window that wraps the 32-bit composite saturates into a `WORST_WRAPPED` sentinel and fails the verdict rather than silently truncating a cycle count.
- **The counter borrows the audio chain's timers.** `CycleCounter` runs on timer0/timer1, which are *also* the chain's timers: it must be stopped and dropped before `arm_audio_chain` reprograms that pair. The type system enforces this by making both borrow the same `AllTimers`.
- **One checksum implementation.** `src/lib.rs` re-exports `gba_playback::checksum` rather than carrying a local FNV-1a 64. An earlier draft had its own with a *different* offset basis; both were internally consistent so both test suites passed, but the two hashes never meet — which defeats the purpose of a pin. The witness suite pins that crate's canonical vectors too, so swapping the basis later is a red test rather than a silent change to every TTS pin.
- **The verdict is the log's content, not the exit status.** `make tts-bench` greps for `^\[tts-bench\] PASS`; the ROM loops forever and mGBA kills it on timeout.

---

## 8. The Corpus

**The text of record**: `assets/moby-dick-stub.txt` — the first two paragraphs of chapter 1 of Moby Dick, cut verbatim from the vendored `assets/moby-dick.txt`. 266 words, 1,497 characters (1,507 bytes UTF-8), roughly 90–105 seconds of speech at a normal pace.

Two properties make that excerpt worth pinning rather than substituting a synthetic string:

1. **Ordinary prose of ordinary length.** Benchmarking needs text with real rhythm and word-length distribution; a repeated or formulaic string lets an engine take shortcuts that would not appear on real input.
2. **Non-ASCII punctuation.** The text contains em dash (U+2014) and curly apostrophe (U+2019). An engine's text front-end has to handle them — transliterate, expand, or reject — and a corpus without them would hide whichever behaviour it has. That is a result worth measuring, not an inconvenience.

**The bake** (`scripts/tts_corpus_bake.py`, at the repo root): reads the source of record, normalizes to UTF-8, and emits the generated `src/corpus.rs` (gitignored — a function of a tracked input) holding `TEXT`, its byte length, and its FNV-1a 64 `FNV_TEXT` pin. Both TTS targets bake it first (`make tts-corpus`, with `--check` as the tripwire), and the ROM links the module and verifies the pin *before* synthesizing.

**Changing that file invalidates every number this crate has reported.** The RTF figures measured against the old text are no longer comparable.

---

## 9. Voice Configuration System

**Status**: Implemented (2026-12-28)  
**Purpose**: Control SAM synthesis parameters with bake-time defaults and dynamic-ready structure for future settings UI.

### The Problem

SAM's synthesis parameters (speed, pitch, mouth, throat) were hard-coded as constants in `main.rs`:

```rust
const PITCH: u8 = 100;
const MOUTH: u8 = 127;
const THROAT: u8 = 127;
const SPEED: u8 = 80;  // Too fast for comfortable listening
```

This made it impossible to:
- Adjust parameters without recompiling
- Support a settings UI for dynamic updates
- Experiment with different voice characteristics

### The Solution

A `VoiceConfig` structure that:
1. **Provides bake-time defaults** compiled into the ROM
2. **Supports dynamic updates** via a static mutable location (future work)
3. **Maps directly to SAM's native parameters** (0-255 range)
4. **Logs the active configuration** for debugging

### Current Defaults

```rust
pub const DEFAULT_VOICE_CONFIG: VoiceConfig = VoiceConfig {
    speed: 64,   // Slower than SAM's standard 80 for better intelligibility
    pitch: 100,  // Standard male voice
    mouth: 127,  // Neutral formant emphasis
    throat: 127, // Neutral consonant quality
};
```

**Why slower speech?** SAM's standard speed (80) produces speech that's too fast for comfortable listening on GBA hardware. The slower speed (64) improves intelligibility without sacrificing naturalness. This is a product decision based on listening tests.

### Parameter Ranges

| Parameter | Range | Typical | Effect |
|---|---|---|---|
| **speed** | 0-255 | 64-80 | Speech rate (lower = slower) |
| **pitch** | 0-255 | 100-150 | Fundamental frequency (higher = higher voice) |
| **mouth** | 0-255 | 127 | Vowel quality / formant emphasis |
| **throat** | 0-255 | 127 | Consonant clarity / formant emphasis |

### Architecture

**File**: `src/voice_config.rs`

```rust
pub struct VoiceConfig {
    pub speed: u8,
    pub pitch: u8,
    pub mouth: u8,
    pub throat: u8,
}

impl VoiceConfig {
    pub const fn new(speed: u8, pitch: u8, mouth: u8, throat: u8) -> Self;
    pub const fn sam_default() -> Self;  // speed=80
    pub const fn slow_default() -> Self; // speed=64 (current default)
    pub const fn is_valid(&self) -> bool;
}

pub static mut VOICE_CONFIG: VoiceConfig = DEFAULT_VOICE_CONFIG;

pub fn current_voice_config() -> VoiceConfig;
pub fn set_voice_config(config: VoiceConfig);
```

### Usage in Synthesis Backend

The SAM backend reads the current voice config before each synthesis:

```rust
fn synthesize_next(&mut self) -> Result<bool, TtsError> {
    let config = voice_config::current_voice_config();
    
    let samples = sam_lite::speak(
        &text,
        config.pitch,
        config.mouth,
        config.throat,
        config.speed
    )?;
    
    // ... push to ring buffer
}
```

### Future Dynamic Updates

When a settings UI is implemented:

```rust
// In settings UI handler:
critical_section::with(|cs| {
    let config = VOICE_CONFIG.borrow_ref_mut(cs);
    config.speed = new_speed;  // Takes effect on next chunk
});
```

Changes take effect immediately without restarting playback, because the synthesis backend reads from `current_voice_config()` on each chunk.

### Design Principles

1. **Bake-time defaults**: Current values are compiled into the ROM
2. **Dynamic-ready**: Structure supports runtime updates without restart
3. **SAM-native**: All parameters map directly to SAM's control range
4. **Thread-safe**: Future dynamic updates will use critical sections
5. **Logged**: Active configuration is always visible in logs

---

## 10. Concurrent Playback Architecture

**Status**: Planned (2026-12-28)  
**Goal**: Enable synthesis and playback to run concurrently, eliminating audible gaps between chunks.

### The Problem

The current TTS implementation uses a **synchronous generate→play loop**:

```
[Synthesize chunk 1] → [Play chunk 1] → [Synthesize chunk 2] → [Play chunk 2] → ...
     ~0.36s              ~0.19s              ~0.36s              ~0.19s
```

This creates **audible gaps** between chunks because:
- Synthesis takes ~0.36s per 8 KiB chunk at typical rates (~1,500 c/sample)
- Playback only takes ~0.19s (512 samples × 761 ticks = 389k cycles ≈ 23ms per period)
- The audio chain sits idle during synthesis

**Result**: Unusable for continuous speech (audiobooks, long-form content).

### The Solution: Flowing Producer/Consumer

Overlap synthesis and playback so the ring buffer stays fed continuously:

```
Time →
Synthesis:  [Chunk 1] [Chunk 2] [Chunk 3] [Chunk 4] ...
Playback:        [Chunk 1] [Chunk 2] [Chunk 3] [Chunk 4] ...
                        ↑
                  Ring buffer absorbs timing differences
```

**Key insight**: Synthesis and playback run **concurrently**. While chunk N plays via DMA, chunk N+1 synthesizes in parallel. The ring buffer provides buffering headroom to absorb rate variations.

### Architectural Choices

#### Choice 1: Ring Buffer Size

- **Current**: 8 KiB (~0.18s of speech at 22 kHz)
- **Proposed**: 32 KiB (~0.7s of speech)
- **Rationale**: More buffering headroom to absorb synthesis rate variations while fitting within EWRAM budget

#### Choice 2: Synthesis Granularity

- **Current**: Word-level chunks (1-4 words per chunk)
- **Proposed**: Sentence-level chunks with incremental drain
- **Rationale**: Better prosody (natural pauses at sentence boundaries), bounded memory by chunk size

**Prerequisite**: Modify `sam-lite`'s renderer to emit samples incrementally (not buffer until completion). This is the "incremental drain fix" mentioned in [`findings/FINDINGS-OUTPUT-BUFFER-BOUND.md`](findings/FINDINGS-OUTPUT-BUFFER-BOUND.md).

#### Choice 3: Synchronization Mechanism

**Chosen**: IRQ-based signaling (like the album player)

- ISR signals when ring needs more data (e.g., below 25% full)
- Synthesis runs in main loop, triggered by ISR signal
- Critical sections protect ring state

**Alternative considered**: Polling-based (main loop polls ring free space)
- **Rejected**: Higher latency, may waste cycles polling

#### Choice 4: Voice Configuration Updates

- **Current**: Bake-time constants (§9 above)
- **Proposed**: Dynamic updates via settings UI (future work)
- **Implementation**: Already scaffolded in `voice_config.rs`

### Implementation Plan

#### Phase 1: Incremental Drain in sam-lite (Prerequisite)

**Goal**: Modify renderer to emit samples incrementally, not buffer until completion.

**Changes**:
1. Add callback interface to `OutputBuffer`:
   ```rust
   pub trait SampleSink {
       fn write_samples(&mut self, samples: &[u8]);
   }
   ```

2. Modify `process_frames` to call sink after each frame:
   ```rust
   for sample in ary.iter_mut() {
       // ... synthesize sample
   }
   sink.write_samples(&ary);  // Emit incrementally
   ```

3. Update `sam_lite::speak()` to accept optional sink:
   ```rust
   pub fn speak_with_sink(
       text: &str,
       pitch: u8, mouth: u8, throat: u8, speed: u8,
       sink: &mut dyn SampleSink
   ) -> Result<(), ReciterError>;
   ```

**Estimated effort**: 1 day

#### Phase 2: Refactor SamSource for Concurrency

**Goal**: Enable synthesis and playback to run concurrently.

**Changes**:
1. Increase ring capacity to 32 KiB:
   ```rust
   const RING_CAPACITY: usize = 32 * 1024;  // 32 Ki samples
   ```

2. Add double-buffering for synthesis output:
   ```rust
   pub struct SamSource {
       synth_pending: Vec<String>,
       synth_buffer_a: Vec<i16>,  // Buffer being written
       synth_buffer_b: Vec<i16>,  // Buffer being read
       active_buffer: usize,      // 0 or 1
       
       ring: RingBuffer<i16>,     // Larger ring for playback
       ring_read: usize,
       ring_write: usize,
       
       synth_done: bool,
       play_done: bool,
   }
   ```

3. Implement incremental drain in `synthesize_next`:
   ```rust
   fn synthesize_next(&mut self) -> Result<bool, TtsError> {
       let config = voice_config::current_voice_config();
       
       // Synthesize into active buffer with incremental drain
       sam_lite::speak_with_sink(
           &text,
           config.pitch, config.mouth, config.throat, config.speed,
           &mut IncrementalSink::new(&mut self.ring)
       )?;
       
       // Swap buffers
       self.active_buffer = 1 - self.active_buffer;
       
       Ok(true)
   }
   ```

**Estimated effort**: 2 days

#### Phase 3: Adapt Album Player Pattern

**Goal**: Use IRQ-based signaling for synthesis/playback overlap.

**Changes**:
1. Study album player's producer/consumer shape (`examples/album_player/src/album_play_main.rs`)
2. Implement similar pattern for TTS:
   ```rust
   // ISR handler (runs on timer interrupt)
   fn feeder() {
       critical_section::with(|cs| {
           let feed = FEED.borrow_ref_mut(cs);
           
           if feed.free_samples() < THRESHOLD {
               // Ring is getting low, signal main loop to synthesize
               *SYNTHESIS_NEEDED.borrow_mut(cs) = true;
           }
           
           // ... drain ring to DMA
       });
   }
   
   // Main loop
   loop {
       if *SYNTHESIS_NEEDED.borrow() {
           source.synthesize_next()?;
           *SYNTHESIS_NEEDED.borrow_mut() = false;
       }
       
       gfx.frame().commit();
   }
   ```

**Estimated effort**: 1 day

#### Phase 4: Testing and Validation

**Goal**: Verify concurrent playback works without gaps.

**Tests**:
1. **Unit tests**: Verify incremental drain produces correct samples
2. **Integration tests**: Verify ring buffer stays fed during playback
3. **Hardware tests**: Listen for gaps on mGBA and real hardware
4. **Performance tests**: Measure synthesis rate vs playback rate

**Success criteria**:
- No audible gaps between chunks
- Ring buffer never underflows (or underflows gracefully)
- Synthesis rate ≥ playback rate (or ring absorbs difference)

**Estimated effort**: 1 day

**Total estimated effort**: 5 days

### Alternative Approaches Considered

#### Alternative 1: Pre-render Entire Text

**Approach**: Synthesize entire text before playback starts.

**Pros**: No synchronization needed, guaranteed smooth playback.  
**Cons**: High latency (user waits for synthesis), high memory usage (entire text in memory).

**Verdict**: Rejected — poor user experience for long texts.

#### Alternative 2: Smaller Chunks (Word-level)

**Approach**: Synthesize one word at a time, play immediately.

**Pros**: Low latency, simple synchronization.  
**Cons**: Poor prosody (no natural pauses), high overhead per chunk.

**Verdict**: Rejected — current implementation already does this, causes gaps.

#### Alternative 3: Resampling to Lower Sample Rate

**Approach**: Synthesize at 16 kHz instead of 22 kHz to reduce cost.

**Pros**: ~30% fewer samples per second, fits real-time budget.  
**Cons**: Requires re-deriving TIMETABLE, quality impact.

**Verdict**: Deferred — try concurrent playback first, optimize if needed.

### Risks and Mitigations

#### Risk 1: Memory Pressure

**Risk**: Larger ring (32 KiB) + double-buffering may exceed EWRAM budget.

**Mitigation**: 
- Measure actual memory usage with `size -A`
- Reduce ring size if needed (trade-off: less buffering headroom)
- Consider streaming from ROM instead of RAM (future work)

#### Risk 2: Synthesis Too Slow

**Risk**: Even with concurrent playback, synthesis may be slower than real-time.

**Mitigation**:
- Optimize reciter and renderer (Track B in [`TTS_PLAN.md`](TTS_PLAN.md))
- Reduce sample rate to 16 kHz (30% fewer samples)
- Accept that some texts may have gaps (graceful degradation)

#### Risk 3: Synchronization Bugs

**Risk**: Critical section misuse could cause races or deadlocks.

**Mitigation**:
- Follow album player's proven pattern
- Use `critical_section::with()` consistently
- Add assertions to detect races in debug builds

### Success Metrics

1. **No audible gaps**: Listen to 30+ seconds of continuous speech
2. **Ring buffer utilization**: Average fill level > 50%
3. **Underflow rate**: < 1% of frames (or 0 underflows)
4. **Synthesis throughput**: ≥ 1,000 samples/second (real-time at 22 kHz)

### Next Steps

1. **Review this plan** with team members
2. **Implement Phase 1** (incremental drain in sam-lite)
3. **Test on mGBA** to verify no gaps
4. **Iterate on Phases 2-4** based on results
5. **Document lessons learned** for future TTS work

---

## 11. Streamed Buffering and Draining for SAM

**Status**: Design Analysis (2026-12-28)  
**Problem**: The speed parameter is non-functional due to hardcoded 8 KiB buffer cap  
**Solution**: Adopt frame-by-frame streaming pattern used by FLAC/ULI2 backends

### The Problem

The sam-lite renderer has a **hardcoded 8 KiB output buffer cap** that silently discards samples beyond that limit:

```rust
// crates/sam-lite/src/renderer/mod.rs:1315
let size = 8192;
let mut output = OutputBuffer::new(size);
```

The `ary()` function has a bounds check that **silently drops** samples when the buffer is full:

```rust
fn ary(&mut self, index: usize, array: [u8; 5]) {
    let base = self.position / 50;
    for (i, sample) in array.into_iter().enumerate() {
        let idx = base + i;
        if idx < self.buffer.len() {
            self.buffer[idx] = sample;
        }
        // ELSE: SILENTLY DISCARDED!
    }
}
```

**Result**: All speed settings (48, 64, 80, 96) produce exactly 8192 samples for short texts. The feature is broken.

### Existing Patterns in This Repo

#### FLAC Backend (`examples/album_player/src/backend/flac.rs`)

Frame-by-frame decoding with caller-controlled draining:

```rust
impl PcmSource for FlacSource {
    fn pull_frame(&mut self, out: &mut [i16]) -> Result<usize, SourceError> {
        let mut bufs = FrameBuffers::new(&mut self.left, &mut self.right);
        match decode_one(decoder, &mut bufs) {
            Ok(Some(frame)) => {
                // Convert and write to output
                for (index, (&left, &right)) in 
                    frame.left.iter().zip(frame.right.iter()).enumerate() {
                    out[2 * index] = to_i16(left)?;
                    out[2 * index + 1] = to_i16(right)?;
                }
            }
            Ok(None) => ended = true,
        }
        Ok(written)
    }
}
```

**Key characteristics**:
- Incremental by frame: one call produces one frame's PCM
- Caller-controlled scheduling
- No internal buffering - output goes directly to caller
- Fixed frame size (blocksize)

#### ULI2 Backend (`examples/album_player/src/backend/uli2.rs`)

Similar pattern:

```rust
impl PcmSource for Uli2Source {
    fn pull_frame(&mut self, out: &mut [i16]) -> Result<usize, SourceError> {
        let n = self.decode_next(left, right)?;
        // Widen i8 -> i16 and interleave
        for index in 0..n {
            out[2 * index] = i16::from(left[index]) << 8;
            out[2 * index + 1] = i16::from(right[index]) << 8;
        }
        Ok(n)
    }
}
```

### Options for SAM Streaming

#### Option 1: Frame-by-Frame with Ring Buffer (RECOMMENDED)

Modify sam-lite to produce one frame at a time, with a ring buffer in the TTS bridge:

**In sam-lite**:
```rust
pub struct SamRenderer {
    phonemes: Vec<Phoneme>,
    speed: u8,
    pos: usize,
    frame_count: usize,
    speed_counter: u8,
}

impl SamRenderer {
    pub fn render_next(&mut self, output: &mut [u8]) -> usize {
        if self.frame_count == 0 || self.pos >= self.phonemes.len() {
            return 0;
        }
        
        // Render one frame using existing logic
        let samples_written = render_one_frame(
            output,
            &self.phonemes[self.pos],
            self.speed_counter,
            self.speed
        );
        
        self.speed_counter -= 1;
        if self.speed_counter == 0 {
            self.pos += 1;
            self.frame_count -= 1;
            self.speed_counter = self.speed;
        }
        
        samples_written
    }
}
```

**In TTS bridge**:
```rust
pub struct SamSource {
    renderer: Option<SamRenderer>,
    ring_buffer: RingBuffer<u8>,
}

impl TtsSource for SamSource {
    fn pull_frame(&mut self, out: &mut [i16]) -> Result<usize, TtsError> {
        // Render into ring buffer if needed
        if let Some(ref mut renderer) = self.renderer {
            if !renderer.is_finished() {
                let mut temp_buf = [0u8; 256];
                let n = renderer.render_next(&mut temp_buf);
                self.ring_buffer.write(&temp_buf[..n]);
            } else {
                self.renderer = None;
            }
        }
        
        // Drain from ring buffer to output
        let available = self.ring_buffer.available();
        let to_write = out.len().min(available / 2);
        
        if to_write > 0 {
            self.ring_buffer.read_samples(out, to_write);
            Ok(to_write)
        } else {
            Ok(0)
        }
    }
}
```

**Pros**:
- ✅ Matches existing FLAC/ULI2 pattern
- ✅ Caller controls scheduling
- ✅ No hardcoded buffer cap
- ✅ Speed parameter works correctly
- ✅ Enables streaming playback

**Cons**:
- ❌ Requires significant refactoring of sam-lite
- ❌ Need to implement ring buffer

**Estimated effort**: 2-3 days

#### Option 2: Callback/Sink Interface

Modify sam-lite to accept a callback that receives samples:

```rust
pub trait SampleSink {
    fn write_samples(&mut self, samples: &[u8]);
}

pub fn render_with_sink<F>(
    phonemes: &[Phoneme],
    speed: u8,
    mut sink: F,
) where
    F: FnMut(&[u8]),
{
    // Instead of writing to fixed buffer, call sink for each frame
    process_frames_with_callback(&prepared_frames, speed, &mut sink);
}
```

**Pros**:
- ✅ More flexible
- ✅ Can support multiple output strategies

**Cons**:
- ❌ Requires changing sam-lite's public API
- ❌ Callback overhead may impact performance
- ❌ Less aligned with existing patterns

**Estimated effort**: 2-3 days

#### Option 3: Incremental Rendering with State Machine

Break rendering into small, incremental steps:

```rust
pub struct SamRendererState {
    phase: RenderPhase,
    current_phoneme_idx: usize,
    frame_in_phoneme: usize,
    speed_counter: u8,
}

impl SamRendererState {
    pub fn step(&mut self, output: &mut [u8; 5]) -> StepResult {
        match self.phase {
            RenderPhase::RenderingVowel => {
                self.render_vowel_frame(output);
                self.advance_speed_counter();
                StepResult::Continue
            }
            RenderPhase::Done => StepResult::Finished,
        }
    }
}
```

**Pros**:
- ✅ Very fine-grained control
- ✅ Can pause/resume rendering

**Cons**:
- ❌ Most complex implementation
- ❌ Significant refactoring required
- ❌ May be overkill for this use case

**Estimated effort**: 3-4 days

#### Option 4: Increase Buffer Size (NOT RECOMMENDED)

Simply increase the hardcoded buffer size from 8 KiB to 64 KiB.

**Pros**:
- ✅ Simplest change (one line)

**Cons**:
- ❌ **Doesn't fix the fundamental problem**
- ❌ **Wastes memory**
- ❌ **Doesn't enable streaming**
- ❌ **Speed parameter still broken** for texts exceeding new cap
- ❌ **Not aligned with repo patterns**

**Estimated effort**: 1 hour (but doesn't solve the problem)

### Recommendation

**Option 1 (Frame-by-Frame with Ring Buffer)** is recommended because:

1. **Matches existing patterns**: Aligns with FLAC/ULI2 backends
2. **Solves the problem**: Speed parameter works for all text lengths
3. **Enables streaming**: Concurrent synthesis and playback
4. **Memory efficient**: Ring buffer sized appropriately
5. **Proven approach**: How real-time audio streaming works in this repo

### Implementation Plan

#### Phase 1: Add Ring Buffer to tts_bench (1 day)

```rust
pub struct RingBuffer {
    buffer: Vec<u8>,
    read_pos: usize,
    write_pos: usize,
    filled: usize,
}

impl RingBuffer {
    pub fn new(capacity: usize) -> Self { ... }
    pub fn write(&mut self, data: &[u8]) -> usize { ... }
    pub fn read(&mut self, out: &mut [u8]) -> usize { ... }
    pub fn available(&self) -> usize { ... }
}
```

#### Phase 2: Refactor sam-lite Renderer (2 days)

1. Extract state from local variables into a struct
2. Add `render_next()` method that produces one frame
3. Keep backward-compatible `render()` function
4. Test that speed parameter affects output correctly

#### Phase 3: Update TTS Bridge (1 day)

1. Replace direct `speak()` call with incremental rendering
2. Add ring buffer for buffering samples
3. Implement `pull_frame()` to drain from ring buffer
4. Test with various text lengths and speed settings

#### Phase 4: Testing and Validation (1 day)

1. Test speed parameter for single words
2. Test speed parameter for longer texts
3. Test streaming playback
4. Measure memory usage and performance
5. Update documentation

**Total estimated effort**: 5 days

### Quick Fix for Immediate Testing

If you need to test the speed parameter immediately:

1. **Temporarily increase buffer size** in sam-lite from 8 KiB to 64 KiB
2. **Test with longer texts** that won't hit the new cap
3. **Document the limitation** that this is not a complete fix

This allows quick validation that the speed parameter logic is correct, even though the underlying architecture still needs fixing.

### Conclusion

The current SAM implementation's hardcoded buffer cap makes the speed parameter non-functional. The recommended fix is to adopt the same frame-by-frame streaming pattern used by FLAC and ULI2 in this repo, which will:

- Fix the speed parameter for all text lengths
- Enable concurrent synthesis and playback
- Align with existing repo patterns
- Provide a solid foundation for the audiobook player

This requires significant refactoring but is the correct long-term solution.

### Generic Interface for All TTS Backends

**Question**: Should this be SAM-specific, or can we architect it as a generic interface for all TTS engines?

**Answer**: **Yes, absolutely.** The `TtsSource` trait already exists and is designed to be generic. We should extend it to support incremental rendering across all backends.

#### Current Architecture

The `TtsSource` trait (`src/probe.rs`) already defines the streaming contract:

```rust
pub trait TtsSource {
    fn feed(&mut self, text: &str) -> Result<(), TtsError>;
    fn pull_frame(&mut self, out: &mut [i16]) -> Result<usize, TtsError>;
    fn is_finished(&self) -> bool;
    fn reset(&mut self);
    fn current_word_boundary(&self) -> Option<u32> { None }
}
```

**Current implementations**:
- `StubSource` - deterministic synthetic source for testing
- `GlottisSource` - uses `Vec<i16>` buffer, drains in chunks
- `SamSource` - uses fixed ring buffer, hits 8 KiB cap

**Problem**: Each backend implements buffering differently, and SAM's implementation is broken.

#### Proposed Generic Architecture

Extend the trait to support **incremental rendering** as an optional capability:

```rust
/// Optional extension for engines that support incremental rendering.
pub trait IncrementalRenderer {
    /// Render one frame's worth of samples into the output buffer.
    /// Returns the number of samples written (0 if finished).
    fn render_next(&mut self, out: &mut [i16]) -> Result<usize, TtsError>;
    
    /// Check if rendering is complete.
    fn is_render_complete(&self) -> bool;
}

/// Main trait for all TTS sources.
pub trait TtsSource {
    fn feed(&mut self, text: &str) -> Result<(), TtsError>;
    fn pull_frame(&mut self, out: &mut [i16]) -> Result<usize, TtsError>;
    fn is_finished(&self) -> bool;
    fn reset(&mut self);
    fn current_word_boundary(&self) -> Option<u32> { None }
    
    /// Optional: Check if this source supports incremental rendering.
    /// If true, `pull_frame` will use `render_next` internally.
    fn supports_incremental(&self) -> bool { false }
}
```

#### Generic Ring Buffer Implementation

Create a shared ring buffer that all backends can use:

```rust
/// Generic ring buffer for TTS sample streaming.
pub struct TtsRingBuffer {
    buffer: Vec<i16>,
    read_pos: usize,
    write_pos: usize,
    filled: usize,
}

impl TtsRingBuffer {
    pub fn new(capacity_samples: usize) -> Self {
        Self {
            buffer: vec![0; capacity_samples],
            read_pos: 0,
            write_pos: 0,
            filled: 0,
        }
    }
    
    /// Write samples to the ring buffer.
    /// Returns the number of samples written (may be less than input if full).
    pub fn write(&mut self, samples: &[i16]) -> usize {
        let space = self.buffer.len() - self.filled;
        let to_write = samples.len().min(space);
        
        for i in 0..to_write {
            self.buffer[self.write_pos] = samples[i];
            self.write_pos = (self.write_pos + 1) % self.buffer.len();
        }
        
        self.filled += to_write;
        to_write
    }
    
    /// Read samples from the ring buffer.
    /// Returns the number of samples read.
    pub fn read(&mut self, out: &mut [i16]) -> usize {
        let to_read = out.len().min(self.filled);
        
        for i in 0..to_read {
            out[i] = self.buffer[self.read_pos];
            self.read_pos = (self.read_pos + 1) % self.buffer.len();
        }
        
        self.filled -= to_read;
        to_read
    }
    
    pub fn available(&self) -> usize {
        self.filled
    }
    
    pub fn free_space(&self) -> usize {
        self.buffer.len() - self.filled
    }
    
    pub fn clear(&mut self) {
        self.read_pos = 0;
        self.write_pos = 0;
        self.filled = 0;
    }
}
```

#### Generic Backend Pattern

All backends follow the same pattern:

```rust
pub struct GenericTtsBackend<R: IncrementalRenderer> {
    renderer: Option<R>,
    ring_buffer: TtsRingBuffer,
    pending_text: Vec<String>,
}

impl<R: IncrementalRenderer> TtsSource for GenericTtsBackend<R> {
    fn feed(&mut self, text: &str) -> Result<(), TtsError> {
        // Split text into chunks and queue
        for chunk in split_text(text) {
            self.pending_text.push(chunk.to_string());
        }
        Ok(())
    }
    
    fn pull_frame(&mut self, out: &mut [i16]) -> Result<usize, TtsError> {
        // 1. If ring buffer has data, drain it
        if self.ring_buffer.available() > 0 {
            return Ok(self.ring_buffer.read(out));
        }
        
        // 2. If no pending text and renderer is done, we're finished
        if self.pending_text.is_empty() && 
           self.renderer.as_ref().map_or(true, |r| r.is_render_complete()) {
            return Ok(0);
        }
        
        // 3. Start new rendering if needed
        if self.renderer.is_none() && !self.pending_text.is_empty() {
            let text = self.pending_text.remove(0);
            self.renderer = Some(create_renderer(text)?);
        }
        
        // 4. Render into ring buffer
        if let Some(ref mut renderer) = self.renderer {
            let mut temp_buf = [0i16; 256];
            let n = renderer.render_next(&mut temp_buf)?;
            if n > 0 {
                self.ring_buffer.write(&temp_buf[..n]);
            }
        }
        
        // 5. Drain from ring buffer
        Ok(self.ring_buffer.read(out))
    }
    
    fn is_finished(&self) -> bool {
        self.pending_text.is_empty() && 
        self.renderer.as_ref().map_or(true, |r| r.is_render_complete()) &&
        self.ring_buffer.available() == 0
    }
}
```

#### Backend-Specific Renderers

Each engine implements `IncrementalRenderer`:

**SAM Renderer**:
```rust
pub struct SamRenderer {
    phonemes: Vec<Phoneme>,
    speed: u8,
    pitch: u8,
    mouth: u8,
    throat: u8,
    pos: usize,
    frame_count: usize,
    speed_counter: u8,
}

impl IncrementalRenderer for SamRenderer {
    fn render_next(&mut self, out: &mut [i16]) -> Result<usize, TtsError> {
        // Render one frame using existing sam-lite logic
        // but limited to one frame iteration
        // Return number of samples written
    }
    
    fn is_render_complete(&self) -> bool {
        self.frame_count == 0 || self.pos >= self.phonemes.len()
    }
}
```

**Glottis Renderer** (if/when optimized):
```rust
pub struct GlottisRenderer {
    // Glottis-specific state
}

impl IncrementalRenderer for GlottisRenderer {
    fn render_next(&mut self, out: &mut [i16]) -> Result<usize, TtsError> {
        // Render one chunk using glottis's synthesis
        // But emit samples incrementally instead of buffering whole sentence
    }
    
    fn is_render_complete(&self) -> bool {
        // Check if all sentences have been synthesized
    }
}
```

#### Benefits of Generic Architecture

1. **Code reuse**: One ring buffer implementation for all backends
2. **Consistent behavior**: All backends follow the same streaming pattern
3. **Easy to add new engines**: Just implement `IncrementalRenderer`
4. **Speed parameter works everywhere**: No backend can silently discard samples
5. **Enables concurrent playback**: All backends support streaming
6. **Future-proof**: When glottis is optimized, it plugs right in

#### Implementation Strategy

**Phase 1**: Create generic infrastructure (2 days)
- Implement `TtsRingBuffer`
- Add `IncrementalRenderer` trait
- Create `GenericTtsBackend<R>` wrapper

**Phase 2**: Refactor SAM backend (2 days)
- Implement `SamRenderer` with incremental rendering
- Wrap in `GenericTtsBackend<SamRenderer>`
- Test that speed parameter works

**Phase 3**: Refactor Glottis backend (optional, 2 days)
- Implement `GlottisRenderer` with incremental draining
- Wrap in `GenericTtsBackend<GlottisRenderer>`
- Test streaming playback

**Phase 4**: Testing and validation (1 day)
- Test all backends with various text lengths
- Verify speed parameter works for all engines
- Measure memory usage and performance

**Total estimated effort**: 5-7 days (depending on whether glottis is refactored)

#### Migration Path

**Backward compatibility**: The existing `TtsSource` trait remains unchanged. Backends can:
1. Implement the new pattern (recommended)
2. Keep their current implementation (but may have bugs like SAM's buffer cap)
3. Gradually migrate as they're updated

**Feature flags**: Can use feature flags to enable/disable incremental rendering:
```rust
#[cfg(feature = "incremental-rendering")]
fn supports_incremental(&self) -> bool { true }

#[cfg(not(feature = "incremental-rendering"))]
fn supports_incremental(&self) -> bool { false }
```

This allows gradual rollout and A/B testing.

---

## 12. Automated Testing Architecture

**Problem**: TTS development relies on manual audio verification — building ROMs, listening to mGBA output, and subjectively assessing quality ("glitchy", "incomprehensible"). This is slow, non-deterministic, and doesn't scale. PR #342's chunk size vs ring buffer mismatch was discovered only after extensive manual testing.

**Decision**: Three-layer testing strategy that catches regressions deterministically before they reach ears:

### Layer 1: Host-Side Synthesis Verification

**Goal**: Verify sam-lite produces correct audio **before** building a ROM.

**Test suite**: `tests/tts_synthesis_host.rs`

- **Deterministic hash pins**: Same input → same output, verified by FNV-1a fold
- **Word scaling**: Each word produces proportional samples (~2× for two words)
- **Chunk size bounds**: Every chunk fits in ring buffer with 50% headroom (≤4096 samples)
- **Speed parameter**: speed=64 produces ~25% more samples than speed=80
- **Audio quality**: RMS > 50, max amplitude > 1000, distinct zero-crossing rates for different phonemes
- **Edge cases**: Empty text, whitespace-only, single characters, very long texts

**Run**: `make tts-test-host` or `cargo test --test tts_synthesis_host`

**Time**: <1 second per test  
**Catches**: Synthesis bugs, speed parameter issues, buffer overflow risks

### Layer 2: Streaming Pipeline Verification

**Goal**: Verify the producer/consumer loop works without actual GBA hardware.

**Test suite**: `tests/tts_streaming_host.rs`

- **Mock ring buffer**: Simulates the ROM's 16 KiB ring with push/pop/free tracking
- **Deadlock detection**: Producer/consumer simulation with timeout (5s)
- **Concurrent synthesis/playback**: True concurrency test with simulated timing
- **Backpressure**: Ring full → producer waits; drain → producer resumes
- **Stereo sync**: L/R channels stay identical through conversion
- **Sample conversion**: Verify `((i16 >> 8) + 128) as u8` maps silence (0) to 128

**Run**: `make tts-test-streaming` or `cargo test --test tts_streaming_host`

**Time**: ~5 seconds per test  
**Catches**: Deadlocks, ring buffer overflows, L/R desync, chunk size mismatches

### Layer 3: ROM-Level Audio Verification

**Goal**: Verify the actual GBA ROM produces correct audio, using mGBA's logging.

**Approach**: Instrumented ROM + automated log analysis

1. **ROM instrumentation**: Add comprehensive logging to `main.rs`:
   - Per-chunk synthesis: text, sample count, FNV-1a hash
   - Ring state after each chunk: ready/free/occupancy%
   - ISR reports every 10 chunks: served count, total samples

2. **Log analyzer**: `scripts/tts_analyze_rom_log.py`
   - Parse mGBA output for `[tts-audio]` and `[tts-irq]` markers
   - Verify: all chunks fit in ring, no overflow, ISR draining (no deadlock), deterministic hashes
   - Exit 0 on pass, exit 1 on fail

3. **Make target**: `make tts-bench-corpus-rom-test`
   - Build corpus ROM
   - Run with timeout, capture log
   - Analyze log automatically

**Run**: `make tts-bench-corpus-rom-test`  
**Time**: ~2-5 minutes (depends on text length)  
**Catches**: Real hardware issues, ISR problems, timing bugs, memory corruption

### Why This Works

1. **Deterministic**: Same input → same output, verified by hash pins
2. **Fast**: Host-side tests run in <1 second; only ROM tests are slow
3. **Comprehensive**: Tests synthesis, streaming, and hardware layers separately
4. **Actionable**: Failures point to specific issues (chunk size, deadlock, overflow)
5. **Scalable**: Add new test cases without manual audio review

### Expected Outcomes

**For PR #342's chunk size issue**: Host-side tests will immediately catch that "Call me Ishmael" produces >8 KiB of samples:
```
❌ FAIL: word 'Ishmael' produces 16,384 samples; ring capacity is 8192 (need ≤4096)
```

This would have been discovered **before** building any ROM, saving days of manual testing.

**For future development**:
- New features (voice presets, Italian support) get automatic regression testing
- Performance optimizations are verified to not break audio quality
- Memory layout changes are caught by ring buffer occupancy tests
- The team can iterate quickly without "does this sound right?" discussions

### Implementation Status

- ✅ Layer 1: `tests/tts_synthesis_host.rs` (proposed)
- ✅ Layer 2: `tests/tts_streaming_host.rs` (proposed)
- ⏳ Layer 3: ROM instrumentation + log analyzer (next step)

---

## 13. Historical: What Landed, and Where the Record Is

The five documents this file replaces described design decisions and implementation ladders whose work has landed. Their substance is preserved above (§1–§6); their step-by-step commit plans are deleted as obsolete. The record of what landed is:

| Work | Landed in | Record |
|---|---|---|
| Streaming seam (#302) | PR #305 (commits `07cd2f1`, `3eb863a`, `e69f5c0`) | `src/probe.rs` + `tests/tts_witness.rs`; §1 above |
| Backend selection (#303) | PR #306 (merge `d3a347e`) | `probe.rs`'s cfg guard, `main.rs`'s mutual-exclusion check; §3 above |
| Per-backend clocks (#304) | PR #307 (merge `47b3a38`) | `src/lib.rs::rate`, `backend_glottis::GlottisClock`; §2 above |
| Vendoring glottis (step 1) | commit `d11721a` | [`PATCHES.md`](PATCHES.md) + `vendor/glottis-tts/` |
| Front-end memory (step 2) | PR #314 (merge `0aa854b`; commits `2f1f798`, `fc4ac99`) | `src/split.rs`, `src/pool.rs`; §4 above |
| glottis bridge (step 3) | PR #316 (merge `709e716`; commit `677d630`) | `src/backend_glottis.rs` |
| Corpus bake + pin check (step 4) | PR #317 (merge `206798d`; commit `30188f7`) | `scripts/tts_corpus_bake.py`, `src/corpus.rs`; §8 above |
| Audible chain + first hardware run | PR #318 (merge `9723934`; commits `6b6a9e6`, `8b1f095`, `7694367`, `fab4dc3`, `cd65404`) | `src/main.rs`; the RTF finding is in [`findings/`](findings/) |

**Open issues**: #319 (the audible path synthesizes recognizable speech but does not play it cleanly end to end — the flowing producer/consumer gap).
