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
  Step 6 eliminated the float update (<1%); IWRAM placement is the leading candidate but untested.
- ❌ Audio output does not flow — synthesizes into a ring, then plays the ring (issue #319)
- ❌ **The synthesis sink buffers a whole sentence before draining** — caps usable sentence length at
  ~8–9 words on this image (heap panic at 10 words). Blocks both the sweep and Track 1.
  See `findings/FINDINGS-OUTPUT-BUFFER-BOUND.md`.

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

## Potential Options for Improvement

**These are options, not a plan.** Step 4's bisect has narrowed where the cost is — see
[`findings/FINDINGS-STEP4-BISECT.md`](findings/FINDINGS-STEP4-BISECT.md) — but step 6 (DSP-loop
instrumentation) has not run, and choosing among these before it does would be guessing. Recorded here so
the options are visible and their relative standing is traceable to a measurement rather than to intuition.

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

### What step 6 must answer before any of these is chosen

The narrowed question is: **why does glottis's fixed-point resonator loop cost ~34,000 cycles per sample
when the budget estimated ~200–400?** Three possibilities, and they lead to different fixes:

1. **The estimate was wrong about the work** — more filters on the path than counted, or each costing more
   than `mul`/shift suggests. → points at *simpler calculations* or *smaller bit depth*.
2. **Memory behaviour** — filter state and tables in EWRAM thrashing, every access paying a stall the
   budget never modelled. → points at *IWRAM placement*, and makes ASM pointless.
3. **The per-frame float update costs far more than estimated** — if `powf` is worse on ARM7TDMI than
   assumed, or runs more often than every 32 samples. → points back at *float → integer*.

Step 6 instruments the DSP loop per-sample vs per-frame and per-phone. **Until it runs, choosing among the
options above is speculation** — which is exactly the failure mode this effort has already paid for once.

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

The order is forced, not preferred: **fix the memory blocker, complete the sweep, then optimize.**

1. ~~**Harness honesty** (ladder step 2).~~ ✅ Done.
2. ~~**Switch the sink to `SpeechSink`** (step 3).~~ ✅ Done.
3. ~~**Bisect: `speak()` vs `sentence()`** (step 4).~~ ✅ Done — cost is per-sample DSP, not front end.
4. **Incremental drain in the synthesis sink.** The sweep's heap failure and the product's ~9-word ceiling
   are both caused by `GlottisSource::synthesize_next` buffering a whole sentence before draining. Fix:
   hand samples to the caller as they are produced (the `Append` sink releases them mid-synthesis rather
   than accumulating). This is a prerequisite for step 5 below and for Track 1 — a flowing producer needs
   a source that produces in chunks. See `findings/FINDINGS-OUTPUT-BUFFER-BOUND.md` for the mechanism and
   the two options considered; option 1 (drain incrementally) is the right fix.
5. **Complete the sentence-length sweep** (step 5, re-run). With the drain fix, run `[1, 5, 10, 20]` × 3
   trials to completion. The first attempt stopped at 5 words; the +14% rise is real but two points are not
   a trend. This answers whether `MAX_WORDS_PER_SENTENCE = 60` is a constraint or a free parameter.
6. **Test IWRAM placement.** The leading performance candidate: it explains both step 4 (silence costs the
   same as speech) and step 5 (cost rises with length). Cheap to test against the existing memory gate.
   Gated on step 5 completing so there is a full dataset to measure against.
7. **Decide the engine** (Track 3) on that evidence. If IWRAM placement or another fix resolves the cost,
   glottis stays; if synthesis genuinely costs ~42× real time after all options are exhausted, MBROLA
   becomes primary.
8. **Then land the flowing producer/consumer path** (Track 1, #319) — gated on a real synthesis rate and
   on step 4's drain fix (a flowing producer needs a chunked source).

**Sequencing rule**: do not instrument the DSP loop further or attempt placement changes before the sweep
completes. Two data points established direction but not magnitude; the full dataset decides whether
IWRAM placement is worth the A/B or whether the rise is too small to matter against other costs.

---

## References

- **Design decisions and research findings**: [`DESIGNS.md`](DESIGNS.md) — the streaming seam (§1), per-backend clocks (§2), backend selection (§3), front-end memory (§4), memory placement (§5), engine research (§6), measurement discipline (§7), the corpus (§8), what landed where (§9)
- **Profiling ladder**: [`findings/LADDER-PROFILING-MEASUREMENT.md`](findings/LADDER-PROFILING-MEASUREMENT.md)
- **Allocator investigation**: [`findings/FINDINGS-ALLOCATOR-INVESTIGATION.md`](findings/FINDINGS-ALLOCATOR-INVESTIGATION.md)
- **FP/memory analysis**: [`findings/ANALYSIS-FP-MEMORY-PROFILE.md`](findings/ANALYSIS-FP-MEMORY-PROFILE.md)
- **Vendored engine deviations**: [`PATCHES.md`](PATCHES.md)
