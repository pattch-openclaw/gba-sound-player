# Profiling and Measurement Ladder

**Status**: steps 1–2 executed (one result stands, one conclusion withdrawn); steps 3+ re-planned below  
**Date**: 2026-12-26 (re-planned 2026-12-26)  
**Companion to**: [`TTS_PLAN.md`](../TTS_PLAN.md) (Track 2), [`FINDINGS-PROFILING-STEPS-1-2.md`](FINDINGS-PROFILING-STEPS-1-2.md), [`DESIGNS.md`](../DESIGNS.md) §7 (measurement discipline)

---

## Where this stands

**Step 1 (verify the counter) — done, result stands.** A known-cost loop measures 3.5× its prediction:
not a power of two, so no prescaler and no wrong quantity. Empty-window overhead is 35 cycles. Pull 0's
window (1.545B) is below the 2³² wrap threshold, so it is a valid single reading. **The counter reads CPU
cycles.**

**Step 2 (phase breakdown) — ran cleanly, answered the wrong question.** The window wrapped the bridge's
`pull_frame`, which either synthesizes a whole sentence or drains 512 samples from an already-built buffer
depending on internal state. Of the run's 32 pulls, **exactly one synthesized anything**; the other
thirty-one memmoved. The "steady-state" figure measured `Vec::drain`, not DSP. See
[`FINDINGS-PROFILING-STEPS-1-2.md`](FINDINGS-PROFILING-STEPS-1-2.md) for the corrected reading and the
arithmetic that shows why 297k cycles per drain is plausible for a memmove.

**What survives**: the counter, and the observation that the scaffold's own overhead is small (conversion,
hashing, ring push and flow control together cost 6.8M cycles against 1.56B; drift between phase parts and
the whole window is 0.0%).

**What does not survive**: any synthesis rate. The only real measurement is pull 0 minus its own drain —
1,544,989,202 cycles for 47,868 samples, **32,276 cycles/sample, ~42× real time, 97× over the budget
estimate**.

---

## Why the old steps 3–5 are obsolete

They were written to explain "why is synthesis 125× too slow" as a single aggregate. That framing was
wrong twice over: the figure wasn't a rate, and even a correct one would have said nothing actionable.

**"Synthesis for this sentence is slow" is a diagnosis, not a direction.** It does not tell us whether to
optimize text processing, phone setup, or the resonator loop — three different codebases with three
different fixes. The ladder below is built around getting that distinction instead of another total.

---

## The synthesis path has five distinguishable stages

Reading `speak()` → `read_english()` → `marked_sentence()` in glottis:

| # | stage | what it does | cost driver |
|---|---|---|---|
| 1 | **Lex** | `_text::engine::lex` over a `cbuf`, char by char | text length |
| 2 | **Front end** | `read_in` per char → dictionary lookup, LTS, morphological analysis; builds `Draft{tokens, texts}` | words × vocabulary hits |
| 3 | **Plan** | `Utterance::build_in`, `apply_rates`, `_dur::assign`, `give_phones`, `split_trills` | segments (phones) |
| 4 | **Per-phone setup** | `engine::load` → `refresh`, `advance`, `set_formant_targets`, `set_duration_markers`, `set_exit_markers` | phones × markers |
| 5 | **DSP loop** | `run_synth`: per sample `synth.sample(f0)` + one sink call; per 32 samples a float frame update | samples, frames |

**Only stages 4–5 are "the DSP."** Stages 1–3 scale with *words*; stage 4 scales with *phones*; stage 5
scales with *samples*. That distinction is the whole optimization question: if cost tracks words, shorter
sentences don't help; if it tracks phones or samples, they do.

---

## The metrics that would actually direct work

| metric | what it answers | why it matters |
|---|---|---|
| **Per-stage cycles** (the five above) | which stage dominates | decides *which* codebase to optimize |
| **Per-sample vs per-frame** within the DSP loop | float frame update or fixed-point resonators? | the question float→integer conversion would answer — currently deferred with no data |
| **Per-phone cost** | where inside the DSP loop the spikes are | vowels vs fricatives, and whether `load()` is expensive |
| **Sentence-length scaling** | is per-sample cost flat in sentence length? | decides whether `MAX_WORDS_PER_SENTENCE` is a free parameter or a constraint |

The last one is directly actionable and has never been measured: the 60-word cap was tuned against memory
pressure with **no measurement of its cost side**. If per-sample cost falls as sentences lengthen, there is
fixed per-sentence overhead worth amortizing; if it rises, long sentences are pathological; if flat, the
cap can be raised for prosody at no compute cost.

---

## What glottis already gives us, unpatched

Two affordances identified in research and never used:

**`Speaker::sentence(tokens, texts, out)`** takes pre-tokenized phone tokens and skips lex + front end
entirely. Timing `speak()` against `sentence()` over the same text isolates stages 1–2 from 3–5 **with no
vendored patches**. This is the highest information-per-unit-effort step available.

**`Speaker.trace` + `SpeechSink::trace`** emits a `TRACE <phone> <stress> seg=N dur=M rules=...` line per
segment — the full plan, phone by phone. Setting `trace = true` gives us the segment structure to attribute
cost against, again without patching.

**And one thing we are currently throwing away**: `SpeechSink::sample(x, seg)` receives the segment index
per sample, but our sink implements `WriteSample` (i16 only), so glottis's internal `Pcm` wrapper drops the
`seg` argument (`lib.rs:144`). Implementing `SpeechSink` directly would give per-sample segment attribution
for free — cost per phone, without instrumenting the engine at all.

---

## The ladder

| Step | Title | Shape | Needs vendored patches? | Gate |
|------|-------|-------|------------------------|------|
| 1 | ~~Verify the cycle counter~~ | **done** | no | counter reads CPU cycles ✅ |
| 2 | ~~Harness honesty: phase report + synthesis-count invariant~~ | **done** | no | a per-sample figure cannot be printed without stating how many syntheses produced it ✅ |
| 3 | ~~Switch the sink to `SpeechSink`~~ | **done** | no | per-sample `seg` attribution available; output hash unchanged ✅ |
| 4 | Bisect: `speak()` vs `sentence()` | Measurement | no | front-end cost and downstream cost reported separately for the same text |
| 5 | Sentence-length sweep | Measurement | no | cycles/sample reported at 1, 5, 20 and 60-word sentences; the cap question answered with data |
| 6 | DSP-loop instrumentation: per-sample vs per-frame, per-phone | Implementation | **yes** — decide then | float frame cost and fixed-point resonator cost reported separately |

### What steps 2–3 landed, and what they show

The walk now reports its own shape before any figure:

```
WALK: 32 pulls = 1 synthesized + 31 drained + 0 idle; syntheses performed: 1; samples pushed: 16384
PHASES: synth=1544445670 drain=9212048 idle=0 convert=1029952 fold=5648370 push=82752 flow=3597
SYNTH SPREAD over 1 synthesizing pulls: min=1544445670 c, max=1544445670 c, sum=1544445670 c
DRAIN SPREAD over 31 draining pulls (memory moves, NOT synthesis): min=239504 c, max=355313 c, sum=9212048 c
```

**One synthesis, thirty-one memmoves** — stated on the first line rather than inferable from a spread. The
synthesis and drain accumulators are separate, so no total can mix them again.

The drain figure is now correctly labelled what it is: **239k–355k cycles per pull of memory movement.**
That is the number previously read as a synthesis rate.

**The denominator is samples SYNTHESIZED, not samples pushed.** The ring holds only part of what the engine
produces — 16,384 pushed of 47,868 synthesized for the smoke text — so dividing by pushed inflates every
figure by that ratio. It turned a **42× RTF into a printed 123×**. Both counts now appear in the log, and
the wrong figure is printed alongside the right one so the correction is visible rather than a silent change
to a number that had been quoted:

```
SYNTH COST: 1544445665 cycles over 1 synthesizing pulls, / 47868 samples SYNTHESIZED = 32264 c/sample
            (8.2% of one 389632-cycle period). [16384 samples reached the ring; dividing by those
            instead would read 94265 c/sample]
RTF (SYNTH phase — the figure that means anything): 1544445665 cycles to synthesize 47868 samples
            vs 36427548 playback cycles = 42.397x real time (SLOWER than real time)
RTF (WRONG denominator, for contrast — 16384 samples PUSHED instead of 47868 SYNTHESIZED): 123.870x.
            Any figure quoted from an earlier run on this basis is inflated by 2.92x.
```

**The current state of the question**: glottis synthesizes at **42× real time**, roughly 97× over the
arithmetic budget. That is not a tuning problem — it is a different order of magnitude, and we do not yet
know whether it is salvageable. Ladder step 4 (`speak()` vs `sentence()`) is what distinguishes a fixable
front-end cost from genuine DSP cost on ARM7TDMI.

Steps 2–5 need **no vendored changes**. Step 6 does, and whether it is needed at all depends on what steps
4–5 show: if the front end dominates, we never instrument the DSP loop.

### Sequencing rule

**Do not run step 6 before knowing which side of the front-end/DSP fork we are on.** Instrumenting the
resonator loop to discover the cost was in dictionary lookup would be a week of vendored patches for
nothing. Steps 4–5 answer the fork cheaply; step 6 is only worth its cost after that.

---

## The invariant that would have caught the last error

Every per-sample figure must carry the count that produced it. One line — `syntheses: 1, samples
synthesized: 47868` — makes "32 pulls but only one did work" impossible to miss.

The log already printed `glottis produced 47868 samples` exactly once. It was read past because nothing
*required* the count to sit next to the rate. Making them adjacent is the fix, and it is step 2's whole job.

Two rules that follow:

- **Denominator of samples synthesized, not pushed.** The current RTF line flags this caveat in prose; it
  should become the rule. A figure whose denominator does not match what was measured is not a rate.
- **A measurement must say what operation it measured.** If a window can cover two different code paths,
  either split the windows or report which path was taken. The last error was not a bad counter — it was a
  good number attached to an unknown operation.

---

## Reproducing the current state

```sh
make tts-bench-rom TTS_BACKEND=glottis
timeout -k 5 300 ~/.local/bin/mgba-test-runner tts-bench.gba | tee tts-bench.log
grep -E "CALIBRATION|PHASES|PULL SPREAD|RTF|glottis produced" tts-bench.log
```

**The `glottis produced` line count is the check that matters**: one line means one synthesis, and any
per-sample figure derived from that run describes memory movement, not DSP.
