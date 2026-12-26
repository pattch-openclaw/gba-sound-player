# Glottis Integration Ladder

**Status**: Proposed — ready to execute step by step.
**Date**: 2026-12-26
**Companion to**: [`RESEARCH-STREAMING-SHAPE.md`](RESEARCH-STREAMING-SHAPE.md) (what glottis and MBROLA actually do at the synthesis boundary), [`DESIGN-302-STREAMING-SEAM.md`](DESIGN-302-STREAMING-SEAM.md) (the seam's settled shape), and the README's "Next steps" list, whose items 1–5 this ladder sequences into PRs.

This document proposes the PR sequence for integrating glottis-tts as the first real `TtsSource` backend and producing the crate's first trustworthy measurement. The shape follows [`LADDER-302-IMPLEMENTATION.md`](LADDER-302-IMPLEMENTATION.md): each step is self-contained, keeps every gate green on the arm it touches, and lands as one PR. The order matters — earlier steps unblock later ones, and the two research-shaped steps (1 and 2) exist to produce *decisions with evidence* before any integration code is written.

**Ground rules carried from the landed work:**

- **Correctness before speed** (DESIGN-302 §"Smoke Test Verdict"): no RTF number is ever trusted from an image whose synthesis is not proven byte-identical to a host pin on its own embedded bytes.
- **#303's guards stay load-bearing**: the glottis arm must print `backend: glottis` in its first log line and carry it in the verdict; nothing may fall back to the stub.
- **#304's clock is already declared**: `backend_glottis::GlottisClock` pins `tps = 761` → 22,046.275 Hz (−181 ppm vs glottis's native 22,050 Hz). No resampling is expected anywhere in this ladder; if a step needs one, that is a finding to record, not a fix to slip in.
- **One PR per step**, each with its gate named. A step whose gate cannot pass on the arm it touches does not merge.

---

## Ladder Overview

| Step | Title | Shape | Gate |
|------|-------|-------|------|
| 1 | Vendor glottis-tts; thumbv4t build assessment | Research + vendoring | `PATCHES.md` + a build report: the crate compiles for `thumbv4t-none-eabi` (or the exact blockers, named) |
| 2 | Allocator story for the front end | Design decision, possibly code | A documented heap strategy (size, lifetime, failure mode) that step 3 builds on; host-side proof if any allocation policy changes |
| 3 | `GlottisSource`: the async/sync bridge | Implementation | Host witness: glottis synthesizes the smoke text on host through the streaming seam, deterministic, pinned |
| 4 | Bake the corpus + on-target pin check | Implementation | Baked module with FNV pin; ROM verifies the pin *before* synthesizing; mismatch is a named failure |
| 5 | ROM decode proof: glottis on target | Implementation | `TTS_BACKEND=glottis` ROM boots, verifies the corpus pin, synthesizes the smoke text, output hash matches the host pin — `PASS — backend=glottis` |
| 6 | Cycle harness + first measurement | Implementation + measurement | IRQ-off windows around synthesis, calibration, division-free stats; RTF reported with the verdict |
| 7 | mGBA timing fidelity check | Research + measurement | A documented answer to "does the RTF number survive concurrent DMA?"; provisional numbers re-confirmed or revised |

Steps 1–2 are go/no-go shaped: if step 1 finds the dependency tree cannot be made to build, the ladder stops and MBROLA becomes the first target (its *shape* is the better-understood fallback per RESEARCH §4). Steps 3–5 are the correctness chain; 6–7 are the measurement.

---

## Audible findings from hardware (2026-12-26, PR #318 / issue #319)

The first on-hardware run of the glottis arm produced **recognizable synthesized speech** — the
word "Hello" comes through clearly on mGBA. That is a real milestone: the engine, seam, ring, DMA
and speaker path all work end to end at the level of "audio reaches the ear." Three bugs surfaced
by that run were fixed in #318 (the chain was never torn down → looping garbled noise; the signal
witness consumed the ring → truncated output; hand-rolled conversion → now `convert_frame`).

**What remains, and how it reshapes the ladder's middle**: the scaffold *synthesizes everything
into a ring, then stops and plays the ring* — it does not flow. glottis opens its first utterance
with ~9,474 samples of lead-in silence (measured), so a 16,384-sample ring holds the lead-in plus
only ~6,900 samples (~0.3 s) of speech. The engine synthesized the **whole** smoke sentence (47,868
samples, 24,880 non-zero ≈ 1.1 s of speech) — the compute is *not* all spent on one word; only the
ring's worth reaches the speaker. Playing the whole utterance needs a **flowing producer/consumer**
(the album player's shape), tracked as issue #319.

This does not change steps 1–4 (landed) or step 7 (mGBA timing fidelity). It sharpens steps 5 and
6:

- **Step 5 (decode proof)** gains a concrete obligation beyond the hash pin: the proof should run on
  the *flowing* path, because a one-shot ring cannot witness sustained synthesis. The flowing shape
  is also what makes "the host and ROM agree" meaningful for a full utterance rather than a ring's
  worth.
- **Step 6 (cycle harness)** is now explicitly asked to answer the question with numbers: measure
  cycles-to-synthesize vs cycles-to-output for **one word**, then for **multiple words**, and report
  whether cost grows sublinearly (the lead-in is a fixed per-utterance cost; per-word DSP is the
  marginal cost). That measurement is what tells us whether growing from one word to two sentences
  is a compute problem or purely a playback-flow problem — and the hardware run already suggests the
  latter (the engine synthesized ~1.1 s of speech in the time the scaffold took to fill a ring and
  stop).

The iteration path — benchmark one word, grow to two sentences, profile and optimize along the way —
is therefore: land #319's flowing path (so more than a ring's worth plays), then step 6's harness
measures the one-word and multi-word RTF figures on that path. The measurable artifact is the same
either way; what changes is that the flowing path makes the multi-word figure *audible*, not just
logged.

### The whole-sentence RTF measurement, and the number that needs explaining (PR #318, commit `cd65404`)

We already pay for the whole sentence up front, so the first RTF figure was taken at that level: a
`CycleCounter` around the drain. On target it prints

```
[tts-bench] synthesis RTF (per sample PUSHED to ring): 1561261485 cycles / 16384 samples
            (12468224 playback cycles) = 125.219x real time (SLOWER than real time)
```

**This number is reported, not trusted.** 1.56 billion cycles ≈ 93 s at 16.78 MHz for one sentence;
the host synthesizes comparable work in ~3 ms (50 words in 24.6 ms; the smoke text is smaller). A
**30,000x** host-vs-GBA gap is not "the GBA is slower" — compute-bound DSP would be 50–100x. It
points at something pathological on target, most likely **allocation pressure**: the bridge's sink
never waits, so its output `Vec` grows to hold the whole sentence (~96 KB for 47,868 i16), and on
target that goes through agb's `BlockAllocator` over EWRAM (the step-2 front-end pool is *not*
installed as the global allocator — agb already declares one, and Rust allows one per program; see
PR #318's allocator note). A ~96 KB `Vec` growth through a block allocator on a tight EWRAM budget
could cost this much. It could also be a counter read issue. **Both are flagged, not silently
fixed.**

Denominator caveat (printed in the log): the figure is per sample *pushed to the ring* (16,384), not
per sample *synthesized* (47,868 — the engine-output witness prints that). The engine synthesized
ahead of the ring; threading the synthesized count through the bridge is a larger change.

**What this means for the three questions the measurement was asked to answer:**

1. *Cycles vs playback cycles, ≤ 1 is real time* — measured 125x, **but not trustworthy as a DSP
   figure** until the allocation/counter question is resolved. Step 6's harness (IRQ-off windows,
   empty-window calibration) is where it gets settled.
2. *How to get the rest of the audio to stream* — #319's flowing producer/consumer; unchanged by this
   measurement.
3. *Can we compute in the background while audio streams* — yes structurally (that is what flowing
   enables), but if synthesis genuinely costs 93 s for one sentence, backgrounding it would not make
   it real time. **The fix, if the number is real, is making synthesis fast on target first.**

**So the recommended next step, narrowly**: resolve whether 1.56B cycles is real — an allocation /
counter investigation *before* #319's flowing path and before step 6's harness. If it is allocation,
the fix may be small (bound the `Vec` growth, or give the bridge a fixed output buffer sized to the
sentence cap); if it is real DSP cost, that is a much bigger finding and changes the engine-selection
calculus (RESEARCH §4's MBROLA fallback becomes live again). Do **not** treat "glottis is too slow for
GBA" as a verdict until this is settled — the host-vs-GBA gap is too large to be a DSP figure as it
stands.

---

## Step 1: Vendor glottis-tts; thumbv4t build assessment

**Goal**: get `rommix0/glottis-tts` into the repo (vendored source, not a git dependency — the ROM build must be reproducible without network) and answer the question RESEARCH §4 leaves open: *does it build for `thumbv4t-none-eabi`, and what does it cost?*

**Why first**: everything downstream depends on the answer. glottis is `no_std` but "needs only an allocator" (`lib.rs:49`), its hot path is already fixed-point (Q28 coefficients, Q27 signals, integer biquads — RESEARCH §2), and its float work is concentrated per-frame (every 32 samples) via `libm`. None of that is a measurement yet.

**Files touched**:
- `examples/tts_bench/vendor/glottis-tts/` (or a workspace member) — the vendored source, at a pinned commit, with local patches isolated
- `examples/tts_bench/PATCHES.md` — every deviation from upstream, with the reason (the README's next-steps item 1 names this file)
- `examples/tts_bench/Cargo.toml` — `backend-glottis = ["dep:glottis"]` becomes real; the feature stops being empty

**Changes**:
1. Vendor at a pinned commit; record the upstream SHA in `PATCHES.md`.
2. Attempt `cargo build --target thumbv4t-none-eabi` with `backend-glottis` on. Expect at least: an allocator (step 2's subject — for this step, a stub that panics on allocation is acceptable *if* the build itself succeeds), and possibly `libm`/core incompatibilities to patch.
3. Record what it cost: binary size of the engine's code+tables as far as linkable, any `#![feature]` or nightly needs, and whether the front end's `Vec`/`String` use compiles at all under the declared `alloc`.

**Gate**: the crate compiles for `thumbv4t-none-eabi` with `backend-glottis` on — **or** `PATCHES.md` + a build report names the exact blockers and this becomes a stop-and-decide PR (MBROLA fallback or upstream patches). A green gate here means "builds", not "works": no synthesis is claimed.

**Commit message**: `tts_bench: vendor glottis-tts; thumbv4t build assessment (#<n>)`

---

## Step 2: Allocator story for the front end

**Design document**: [`DESIGN-304-FRONTEND-MEMORY.md`](DESIGN-304-FRONTEND-MEMORY.md) — the measurements that decide this step (peak heap is ~1 KB/word of *sentence* length, unbounded in glottis; the same text split into sentences costs 15× less; the Speaker retains nothing across calls), the design they point to (harness-owned sentence splitting with a hard word-count cap + a fixed bump pool over reserved EWRAM, not a general allocator), the IWRAM-vs-EWRAM placement rule (hot per-sample state in IWRAM where an A/B says so; the per-sentence pool in EWRAM), and the cap as a declared tuning constant (60 words default, tuned by measurement).

**Goal**: decide and document how glottis's front-end allocations (`Reading` holds `Vec<u8>` tokens and `Vec<String>` texts — RESEARCH §2) are served on target, because the bench has no heap yet (`no_std` + `alloc` is declared in `lib.rs` but nothing supplies one — RESEARCH §4).

**Why it is its own step**: this is a memory-budget decision, and this repo's measured history (AGENTS.md gotcha 13) says placement and lifetime are performance facts, not tidiness. The front end allocates *per sentence*; the synthesis path does not allocate (that is glottis's property worth preserving). So the question is narrow: what serves per-sentence `Vec`/`String`, how big must it be, when is it freed, and what happens on exhaustion?

**Files touched**:
- `examples/tts_bench/src/lib.rs` (or a new `alloc.rs`) — the allocator wiring for the ROM arm
- `examples/tts_bench/tests/` — a host-side leg if any allocation *policy* is testable (e.g. peak usage per sentence, reuse across sentences)

**Changes**:
1. Choose the strategy: a fixed static pool sized from the corpus's worst sentence, a bump allocator over a reserved EWRAM region, or `alloc`'s default with a documented ceiling. Prefer the cheapest that bounds peak; RESEARCH §3 already says "bench should measure peak heap".
2. Document lifetime: front-end allocations live for one sentence and are released before synthesis of the next — if glottis's API forces longer lifetimes, record that as a constraint on step 3's bridge, not something to work around silently.
3. Define the exhaustion behavior: a named `TtsError::EngineError` variant path, never a panic on the ROM (the album player's discipline: fail by name).

**Gate**: the strategy is documented with a peak-usage figure derived from the corpus, and (if code lands) a host test pins the policy. No ROM gate yet — this step decides, step 3 builds.

**Commit message**: `tts_bench: front-end allocator story for the glottis arm (#<n>)`

---

## Step 3: `GlottisSource` — the async/sync bridge

**Goal**: implement `TtsSource` over glottis on the host, replacing the `probe::GlottisSource` placeholder. This is the piece #302 deferred to "the glottis integration issue", and the first real test of the streaming contract: the stub never exercised genuine mid-stream `Ok(0)` returns or backpressure.

**The shape problem** (RESEARCH §2): glottis's public surface is **async, sample-at-a-time** — `write_sample(&mut self, sample: i16) -> impl Future`, and its docs are explicit that *"`write_sample` may wait, to keep pace with an audio device"*. The seam is pull-based: `pull_frame(&mut [i16]) -> Result<usize>`. The bridge must turn "the engine pushes one sample at a time into a sink that may apply backpressure" into "the harness pulls up to N samples when it has room".

**Files touched**:
- `examples/tts_bench/src/backend_glottis.rs` — the real `GlottisSource` (replacing the placeholder), or a sibling module
- `examples/tts_bench/src/probe.rs` — the placeholder's removal; `Backend` impl now constructs the real source
- `examples/tts_bench/tests/tts_witness.rs` — new legs: glottis arm synthesizes deterministically, pinned

**Changes**:
1. Choose the bridging strategy and record it (this is a design decision worth its own section in the PR body): either drive glottis's synthesis loop *inside* `pull_frame` — run until the output buffer fills or the engine pauses, return what was produced — or expose a step function the harness calls between pulls. RESEARCH §5 already notes glottis "was designed for a device-paced consumer", so the natural mapping is: **`pull_frame` runs synthesis while its buffer has room and the engine is running; `Ok(0)` means "engine paused, call me again"; `is_finished()` mirrors glottis's `is_running()` plus drained-output state.**
2. The executor question: glottis's API is `async`, and the ROM has no executor. Options are a trivial block-on-pending executor (the futures here resolve synchronously in practice — record that as an assumption to verify, not assume), or driving glottis's inner loop directly if its internals allow. Whichever is chosen, document why the other was rejected.
3. Feed granularity: sentence/paragraph, per RESEARCH §5 — `feed()` buffers text and hands glottis whole sentences; the corpus's em dash and curly apostrophe must survive glottis's normalizer (its own tests cover these characters — RESEARCH §2).
4. Host witness legs: deterministic output for a fixed text (the FNV pin pattern from #302), distinct texts → distinct hashes, `reset()` re-synthesizes identically, and at least one leg that exercises a mid-stream `Ok(0)` (if glottis's pacing produces one on host; if it never does on host, record that and let the ROM arm be where backpressure is first exercised).

**Gate**: `make tts-test` passes with the glottis arm on (`--features backend-glottis`), including the new pins. The stub arm's 17 tests stay green — both arms must pass, because #303 made the feature selection real and the witness suite is arm-agnostic.

**Commit message**: `tts_bench: GlottisSource over the streaming seam; host witness pins (#<n>)`

---

## Step 4: Bake the corpus + on-target pin check

**Goal**: make "host and ROM synthesized the same bytes" a *checked* fact rather than a hope. This is README next-steps item 2, and it is the correctness gate every measurement after it rests on.

**Files touched**:
- `scripts/` (or `examples/tts_bench/`) — a bake step reading `assets/moby-dick-stub.txt`, normalizing to the one encoding glottis accepts, emitting a generated module with the text plus its FNV-1a 64 pin (the pattern `main.rs`'s `CORPUS` doc comment already sketches: bake → embed → verify on target → synthesize)
- `examples/tts_bench/src/main.rs` — `CORPUS` links the generated module; the ROM folds the text through the same checksum and compares against the pin *before* synthesizing

**Changes**:
1. The bake is host-side and deterministic; generated output is gitignored, the `.txt` is the source of record (the doc comment's steps 1–2).
2. On target: verify-then-synthesize. A mismatch means the image and the host witness measured different bytes — a named failure (`FAIL corpus pin`), never a silent fallback to a shorter string.
3. The smoke text stays `SMOKE_TEXT` for now; this step pins the *corpus* path so step 5 can switch the ROM from smoke text to corpus without new infrastructure. (Whether the measurement itself runs on the full corpus or a fixed excerpt is step 6's decision — record it there.)

**Gate**: `make tts-bench-rom` builds with the baked module; a deliberately corrupted pin fails the ROM by name (a host-side test of the verify logic suffices if corrupting the ROM fixture is awkward). The stub arm is unaffected.

**Commit message**: `tts_bench: bake the corpus with an FNV pin; verify on target before synthesizing (#<n>)`

---

## Step 5: ROM decode proof — glottis on target

**Goal**: the first on-target synthesis through the real engine, proven correct. README next-steps item 3's landing.

**Files touched**:
- `examples/tts_bench/src/main.rs` — the streaming section drives the real `GlottisSource` when `backend-glottis` is on; the corpus pin check (step 4) runs first; the output hash is compared against the host pin from step 3's witness
- `examples/tts_bench/tests/tts_witness.rs` — the pin of record, exported or duplicated as a constant the ROM compares against

**Changes**:
1. `TTS_BACKEND=glottis make tts-bench-rom` builds; the ROM boots, prints `backend: glottis` (#303's log discipline), verifies the corpus pin, synthesizes, folds through FNV-1a, and compares.
2. The verdict line becomes a real claim: `PASS — backend=glottis` only when the hash matches the host pin. A mismatch is `FAIL` by name.
3. Memory check per this repo's discipline (AGENTS.md gotcha 13): `size -A` on the linked image, EWRAM/IWRAM figures recorded in the PR body — glottis's code+tables and the step-2 heap are new residents, and the 32 KiB IWRAM/stack budget is the tight one.

**Gate**: `make tts-bench` with `TTS_BACKEND=glottis` prints `[tts-bench] PASS — backend=glottis` with a hash matching the host pin. The stub arm's gate stays green unchanged. **This is the first PR where a number could be called a measurement — and it is not yet one: no timing is claimed here.**

**Commit message**: `tts_bench: glottis decode proof on target; hash matches host pin (#<n>)`

---

## Step 6: Cycle harness + first measurement

**Goal**: the crate's first RTF figure. README next-steps items 4–5.

**Files touched**:
- `examples/tts_bench/src/main.rs` — wire the cycle harness: `CycleCounter` windows (IRQ-off via agb's critical section), empty-window calibration subtracted from raw, division-free stats fold (`stats.rs` already exists for this)
- `examples/tts_bench/README.md` — the verdict and baseline numbers, per next-steps item 5

**Changes**:
1. Time synthesis inside IRQ-off windows; calibrate with an empty window first and subtract; report sum + count, derive the mean host-side (no division on the measured path — the measurement discipline uli_bench/opus_spike established).
2. RTF = cycles / (samples × ticks_per_sample), target ≤ 1.0, stretch ≤ 0.5. With `tps = 761` there should be **no rate-conversion work to report separately** — if any appears, that is a finding (RESEARCH §5 anticipated front-end vs synthesis separation; glottis offers it structurally via `sentence()`, so report the split if measurable).
3. Wrap is loud: a window that wraps the 32-bit composite fails the verdict (the existing discipline).
4. Decide and record what text the measurement runs on (smoke text vs a fixed corpus excerpt vs full corpus) and why — the RTF figure is only comparable across engines if the text is fixed.

**Gate**: `make tts-bench` with `TTS_BACKEND=glottis` prints the verdict **and** the RTF figures, with the calibration and window counts visible in the log. The numbers are recorded in the README as *provisional* until step 7.

**Commit message**: `tts_bench: cycle harness wired; first glottis RTF measurement (#<n>)`

---

## Step 7: mGBA timing fidelity check

**Goal**: answer the question RESEARCH §3 leaves open — *does the RTF number survive concurrent DMA?* — before any of it is quoted as a feasibility verdict.

**Why last, and why it exists**: mGBA's timer/DMA interleaving under a busy synthesis loop is unresolved from code reading (RESEARCH §3 item 3). The album player's `handler_samples`/timer2 pattern is the starting point. A number measured while the emulator is lying about timing is worse than no number: it looks like a measurement and isn't one — the same failure class #303 exists to prevent.

**Changes**:
1. An experiment: synthesize under the real audio chain (DMA running, timer interrupts live) vs. synthesis alone; compare cycle counts and output hashes.
2. If mGBA's fidelity is insufficient for the claim being made, say so and name what would be needed (hardware run, or a narrower claim). The album player has hardware witnesses (GBA 001 + SP); whether this ladder needs one is step 7's call, not assumed here.
3. Re-confirm or revise step 6's numbers; the README's verdict line states which it is.

**Gate**: a documented answer — either "the RTF figure holds under concurrent DMA (evidence: …)" or "it does not; the claim is narrowed to …". The ladder is complete when this is answered, whatever the answer is.

**Commit message**: `tts_bench: mGBA timing fidelity check under concurrent DMA (#<n>)`

---

## What this ladder deliberately does not do

- **MBROLA integration.** The fallback is named (RESEARCH §4) but not scheduled; a second engine is a comparison exercise once glottis's number exists, and its own ladder would start at step 1 with MBROLA's shape already understood.
- **Word-boundary tracking.** The seam carries `current_word_boundary()` as optional (DESIGN-302); glottis tracks phone-granular segments with a `word_start` flag (RESEARCH §2), so the data exists — but highlighting sync is an audiobook-UI concern, not a measurement one.
- **A product path.** This crate measures; it does not ship. The album player's session/verdict discipline is the pattern a future product would borrow, not something this ladder builds.
- **Async executor infrastructure.** Step 3 chooses the cheapest bridge that works and documents the assumption; building a general executor for one engine's futures would be infrastructure in search of a use.

## Dependencies on landed work (why the ladder can start now)

| Landed | What it gives this ladder |
|--------|---------------------------|
| #302 (PR #305) | The streaming seam the bridge in step 3 implements against; the FNV pin pattern steps 3–5 reuse |
| #303 (PR #306) | `backend-glottis` is a real selection: the arm builds, runs, and self-identifies (`backend: glottis`) from step 1 onward; no fallback-to-stub failure mode exists to guard against again |
| #304 (PR #307) | The chain clock is declared at `tps = 761` with its figures pinned — step 5's on-target proof runs at glottis's native rate with no resampling, and step 6's RTF denominator is already correct |
