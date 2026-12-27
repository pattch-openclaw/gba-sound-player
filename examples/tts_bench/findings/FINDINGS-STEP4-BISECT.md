# Findings: Step 4 bisect — the cost is per-sample DSP, and it is not the front end

**Date**: 2026-12-27
**Status**: Measured on mGBA
**Ladder**: step 4 of [`LADDER-PROFILING-MEASUREMENT.md`](LADDER-PROFILING-MEASUREMENT.md)

## The question

Not "is synthesis slow" — we knew it was (~42× real time). The question was **which stage** is slow:
the text front end (normalization, dictionary lookup, letter-to-sound), the plan build, per-phone setup,
or the DSP loop.

## The method

glottis's `[[ph ...]]` inline command injects phone tokens directly, skipping the front end entirely.
Timing three utterances against each other isolates the stages with **no vendored patches**:

| utterance | what it exercises | cycles | samples synthesized | c/sample |
|---|---|---|---|---|
| `"act"` | everything: front end + plan + phones + DSP | 862,109,856 | 29,125 | 29,600 |
| `"[[ph ae1 k2 t0]]"` | plan + phones + DSP, **no front end** | 174,464,831 | 9,294 | 18,772 |
| `"[[pause 50]]"` | plan + DSP over silence, **no phones** | 216,488,795 | 10,396 | 20,824 |

Three host tests pin the mechanism before the ROM measures with it: `[[ph]]` synthesizes, produces audio
*different* from the plain text that would reach the same phones through the dictionary (if they matched,
the command were being ignored and every figure derived from it would be fiction), and both paths terminate.

## Finding 1: cost is linear in samples, not in what you synthesize

A least-squares fit of `cost = fixed + per_sample × samples` across the three points:

```
fixed      = -145,069,375 cycles   (negative → the slope dominates; there is no meaningful intercept)
per_sample = 34,585 cycles/sample

plain : actual 862,109,856   predicted 862,221,633   err 0.0%
phones: actual 174,464,831   predicted 176,364,534   err 1.1%
pause : actual 216,488,795   predicted 214,477,314   err 0.9%
```

**Under 1.1% error on all three.** The cost is essentially a straight line through the origin: ~34,585
cycles per sample synthesized, regardless of whether those samples are speech, phones, or silence.

## Finding 2: synthesizing *silence* costs the same as speech

The decisive number. `[[pause 50]]` produces 10,396 samples of essentially nothing — no phonemes, no
formant targets to chase — and costs **20,824 cycles per sample**. The budget arithmetic put the whole
synthesis path at ~331 cycles per sample.

**The DSP loop runs at ~57× over budget on silence.** Nine biquad resonators, noise generation and the
glottal source execute per sample whether or not there is anything to synthesize.

## Finding 3: the front end is real but small — and reading it off cycles is a trap

**A correction worth recording, because the first draft of this measurement got it wrong.** The obvious
reading of `plain` (862M) vs `phones` (174M) is "the front end costs 687M cycles, 7.9% of the total." That
is arithmetically true and completely misleading: **`plain` synthesizes 19,831 more samples than `phones`**
different words, different lengths — and at ~34,585 c/sample those extra samples account for ~686M cycles,
esentially the entire gap. Subtracting cycles attributes extra *audio* to front-end *work*.

What can be compared is the **rate** — cycles per sample synthesized — because it divides out how much audio
each utterance happened to produce:

| | c/sample |
|---|---|
| plain (`"act"`) | 29,600 |
| phones (`"[[ph ae1 k2 t0]]"`) | 18,772 |
| pause (`"[[pause 50]]"`) | 20,824 |

**Plain runs 36.5% above phones per sample.** That excess is the front end's share — real, measurable, and
now correctly attributed. It is not nothing, but it sits on top of a per-sample cost that is already ~57×
over budget before any text is read.

**This rules out pre-tokenizing at bake time as a meaningful optimization.** It would remove the 36.5% rate
excess at best, leaving the dominant per-sample DSP cost untouched.

## Finding 4: it is not the async bridge either

The remaining candidate was the per-sample future: `run_synth` calls `out.sample(...).await?` once per
sample, and our sink constructs an `Append` future each time. But `Append` is a plain struct — no heap
allocation, and the outer future is boxed **once**, not per sample. The bridge's per-sample cost is
construct-and-poll of a stack value, which cannot account for ~34,000 cycles.

## What this leaves

Per sample, the path is:

1. `synth.sample(f0)` → f32 — the DSP: 9 cascade resonators + nasal zero, ~6 parallel branches, noise
   generation, glottal source, lip radiation. Fixed-point integer arithmetic (Q28/Q27).
2. Every 32nd sample: a float frame update (`powf`, plus table-based cos/exp).
3. `to_i16` — clamp, `roundf`, scale.
4. Construct + poll the `Append` future; `buffer.push`.

Steps 2–4 are cheap by inspection. **Step 1 is where ~34,000 cycles per sample go**, and it is fixed-point
integer arithmetic that was supposed to be fast on ARM7TDMI.

That is a much narrower and more actionable question than "why is TTS slow": *why does glottis's
fixed-point resonator loop cost ~34,000 cycles per sample when the budget estimated ~200–400?*

Three possibilities remain, and they need step 6 (DSP-loop instrumentation) to separate:

- **The budget estimate was wrong about the resonator count or cost.** `_vtm.rs` has more filters on the
  path than the estimate counted, or each costs more than `mul`/shift suggests.
- **Cache/memory behaviour.** The filter state and tables are in EWRAM; if the working set thrashes, every
  access pays a stall the budget never modelled. This is where IWRAM placement earns its keep.
- **The per-frame float update costs far more than estimated.** Every 32nd sample runs `powf` and friends;
  at ~1,000 cycles each and three calls, that is ~3,000 cycles per frame — but a frame is 32 samples, so
  ~94 c/sample. Not enough to explain it alone, unless the float path is worse than assumed.

## What this means for the improvement options

Recorded in [`TTS_PLAN.md`](../TTS_PLAN.md) → "Potential options for improvement", with what this
measurement says about each:

| option | what step 4 says |
|---|---|
| **Float → integer** | The hot path is *already* integer. Only the per-frame update is float, and it is ~94 c/sample by estimate — not the problem. Low value unless step 6 shows otherwise. |
| **Reduce sample rate** | Cost is linear in samples, so halving the rate halves total cost directly. **Effective, and the crudest lever available.** But it changes pitch/tempo unless the engine's internal rate changes too. |
| **IWRAM placement** | Now a serious candidate. If the ~34,000 c/sample is memory stalls rather than arithmetic, moving filter state and tables to IWRAM is the fix — and the repo has measured both directions before. |
| **Smaller bit depth / simpler calculations** | Plausible: fewer resonators or narrower Q would cut the per-sample loop directly. Needs step 6 to know which resonator costs what. |
| **Hand-written ASM in IWRAM** | The strongest lever if step 6 shows the resonator loop is arithmetic-bound rather than memory-bound. Expensive; do it last. |
| ~~Pre-tokenize at bake time~~ | **Ruled out by this measurement.** The front end is not the dominant cost. |

## Reproducing

```sh
make tts-bench-rom TTS_BACKEND=glottis
timeout -k 5 300 ~/.local/bin/mgba-test-runner tts-bench.gba | tee tts-bench.log
grep BISECT tts-bench.log
```

Host-side, the mechanism is pinned by three tests in `tests/tts_witness.rs` → `mod bisect`.
