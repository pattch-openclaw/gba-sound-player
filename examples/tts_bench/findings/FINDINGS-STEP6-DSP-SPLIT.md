# Findings: Steps 5 + 6 — the frame period, and a sweep that contradicts step 4

**Date**: 2026-12-27
**Status**: Measured on mGBA. Step 5 incomplete (the run is cut by the harness timeout); step 6 answered.
**Ladder**: steps 5 and 6 of [`LADDER-PROFILING-MEASUREMENT.md`](LADDER-PROFILING-MEASUREMENT.md), folded into one effort

## Step 6: the float update is eliminated, by measurement

The question step 4 left open was *where do ~34,585 cycles per sample go*, with three candidates:
arithmetic, memory behaviour, or the per-frame float update. This step eliminates the third.

**Method.** A feature-gated patch (`dsp-counters`, see [`PATCHES.md`](../PATCHES.md)) counts samples and
frame boundaries inside `run_synth` — the one place that can see both cost centres, because
`engine::sample_fed` computes a `frame` bool gating the float update.

**Result: the frame period is 31 samples**, measured on every sentence in the sweep. That bounds what any
per-frame explanation could account for:

- The float work runs once per 31 samples.
- Even at an extreme 3,000 cycles per `powf` and three calls per frame, that is ~9,000 cycles per frame
  or **~290 cycles per sample**.
- Against the ~34,585 measured, that is **under 1%**.

**The float update cannot explain the cost.** That is a real result and it is what step 6 was for: it
removes a candidate by measurement rather than by estimate. It also demotes "float → integer conversion"
from the options table in [`TTS_PLAN.md`](../TTS_PLAN.md) to near-worthless — the per-frame float work was
already suspected to be small, and now it is known to be.

### What step 6 could not do, stated plainly

The counters count **events, not time**. The vendored crate is `no_std` and has no access to the GBA's
timers, so it cannot read a cycle counter itself, and it cannot split cycles between the two cost centres
on its own. An earlier draft of this work printed a `frame_share=0.0%` column as though it were data; it
was structurally always zero, because nothing ever incremented `per_frame`. That was removed rather than
left to mislead — the same class of error as step 2's denominator mistake and step 4's cycle-subtraction
trap, in a third guise.

Attributing the remaining cycles to specific resonators would need per-call-site counters inside
`_vtm.rs`: a much larger patch for a narrower question. Worth taking only if IWRAM placement and
sample-rate reduction both fail.

## Step 5: the sweep contradicts step 4's prediction

Step 4 fitted cost as linear in samples with a **negative** intercept — no meaningful fixed cost per
utterance — which predicts cycles-per-sample should be flat across sentence lengths. The sweep says
otherwise.

| words | samples synthesized | c/sample | frames | period |
|---|---|---|---|---|
| 1 (`"act"`) | 29,125 | 29,612 | 655 | 31 |
| 9 | 66,928 | 35,466 | 1,836 | 31 |

**Cycles grew 2.75× while samples grew 2.30×.** Cycles-per-sample *rises* ~20% with sentence length. A
fixed per-utterance cost would make it fall, not rise — so whatever this is, it is not fixed overhead.

> **Superseded in magnitude, confirmed in direction.** The bounded sweep
> ([`FINDINGS-STEP5-BOUNDED-SWEEP.md`](FINDINGS-STEP5-BOUNDED-SWEEP.md)) randomized the word sets and put
> the number at **+14%**, not +20%, against a within-count spread of 4–6%. Roughly a third of the original
> figure was the two hand-picked sentences differing in *content* rather than length. The rise is real;
> this paragraph's magnitude was overstated and should be read as ~14%.

Two rows are not a trend, and the run was cut by the harness timeout before the 14- and 32-word sentences
finished (each takes minutes at these rates). **The sweep is incomplete and should not be quoted as one.**
What the two points do establish:

- The direction is opposite to step 4's prediction, so that prediction was wrong or incomplete.
- The 1-word row reproduces step 4's `"act"` figure (29,600) to within **12 cycles** across separate runs
  and builds — the harness is consistent, and this is not measurement noise.

### Three candidates for the rise

None is established; all are testable:

1. **Front-end work per word grows with sentence length** — context rules and prosody see neighbours, so a
   longer sentence does more work per word. Step 4 measured the front end's *share* (36.5% above `[[ph]]`)
   but not its scaling.
2. **Cache pressure** — a longer utterance has a larger working set; if it spills EWRAM into stalls, the
   per-sample cost rises with it. This would connect step 5 to the IWRAM-placement option.
3. **Per-phone setup** — more phones means more `synth.load()` calls, each with its own cost.

Candidate 2 is the one that would change the plan: it would make IWRAM placement worth trying *before*
the resonator-level work, and it would explain both this rise and step 4's silence-is-still-expensive
finding.

## What to do next

The options table in [`TTS_PLAN.md`](../TTS_PLAN.md) after these two steps:

| option | standing |
|---|---|
| **IWRAM placement** | **Now the leading candidate.** It is the only one that explains both step 4 (silence costs the same as speech) and step 5 (cost rises with length). Cheap to test against the existing memory gate. |
| Reduce sample rate | Effective and crude — cost is linear in samples, so halving the rate halves cost. A quality decision, not a fix. |
| ~~Float → integer~~ | **Effectively eliminated by step 6.** The float update is under 1% of the cost. |
| Smaller bit depth / simpler calculations | Still open, but needs per-resonator attribution — the larger `_vtm.rs` patch. |
| Hand-written ASM | Last resort; pointless if the cost is memory stalls rather than arithmetic. |

**Recommendation**: test IWRAM placement next. It is the cheapest experiment that could explain both
findings, and the repo has a measured precedent for both directions of the move.

## Reproducing

```sh
make tts-bench-rom TTS_BACKEND=glottis TTS_DSP_COUNTERS=1
timeout -k 5 300 ~/.local/bin/mgba-test-runner tts-bench.gba | tee tts-bench.log
grep -E "SWEEP|STEP-6" tts-bench.log
```

The sweep's longer sentences take minutes each; the run above was cut before rows 3 and 4 completed.
Raise the timeout, or shorten the sweep texts, to get all four.

`TTS_DSP_COUNTERS=1` changes no audio — the pinned hash holds with it on and off.
