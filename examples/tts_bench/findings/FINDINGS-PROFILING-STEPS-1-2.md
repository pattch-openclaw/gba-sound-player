# Findings: Profiling Steps 1–2 — the 125× figure is real, and it is one pull

**Date**: 2026-12-26
**Status**: Measured on mGBA, both arms
**Ladder**: steps 1–2 of [`LADDER-PROFILING-MEASUREMENT.md`](LADDER-PROFILING-MEASUREMENT.md)

## The headline

**glottis is not 125× slower than real time. It is ~0.76× — faster than real time — and one
first-call cost was masquerading as a sustained rate.**

The 1.56-billion-cycle figure was accurate. What it measured was wrong: it averaged a single
1.545-billion-cycle first pull together with 31 pulls that each cost ~297k cycles, and reported
the mean as if it were the steady state.

## Step 1: the counter is sound

```
CALIBRATION: 20000 iters x 6 c predicted = 120000 c; measured 360669 c raw, 360634 c net of a 35 c empty window
CALIBRATION: measured/predicted = 3.5x
CALIBRATION: loop accumulator = 996250897 (proves the work ran)
```

**3.5×, not a power of two.** A mis-scaled prescaler would give 8×, 64× or 256×; a counter reading
the wrong quantity would give something arbitrary. 3.5× is what "my per-iteration estimate was too
low" looks like — the loop is `acc.wrapping_mul(3).wrapping_add(i)`, and on ARM7TDMI a 32-bit
`MUL`/`MLA` pair plus the loop's compare-and-branch, with the accumulator spilling, lands nearer
18 cycles than the 6 I guessed. The empty window measured 35 cycles, so harness overhead is
negligible against anything we are timing.

**The counter reads CPU cycles.** Every figure below stands on that.

## Step 2: the breakdown, and where the cost actually is

```
PHASES: pull=1554497900 convert=1030020 fold=5648370 push=82528 flow=3597 (total 1561262415)
PHASES: whole-window=1561277804 drift=15389 (0.0% of the parts)
PHASE SHARES: pull=99.5% convert=0.0% fold=0.3% push=0.0% flow=0.0%
```

**The scaffold's overhead is 0.5%.** Conversion, hashing, ring push and flow control together cost
6.8M cycles out of 1.56B. The engine's `pull_frame` is 99.5% of it. Nothing in this harness was
inflating the figure — which rules out the last structural excuse and leaves only the engine.

Drift between the parts and the whole window is 15,389 cycles (0.0%), so no window leaked into
another and the breakdown is internally consistent.

## The finding: one pull, not a rate

```
PULL SPREAD over 32 windows: min=239488 c (at 31), max=1545286349 c (at 0), sum=1554497900 c
```

Window 0 — the **first** pull — cost 1,545,286,349 cycles. The other 31 together cost 9,211,551,
a mean of ~297,147 each.

**The first pull is 5,200× the mean of the rest.**

| | cycles | per sample (512) |
|---|---|---|
| window 0 (first pull) | 1,545,286,349 | 3,018,137 |
| windows 1–31 (mean) | 297,147 | **580** |

The old figure divided the *sum* by the samples and called it a rate. A one-off cost amortised over
a short run does not become a rate; it becomes a number that looks like one.

## What the steady state actually is

At 580 cycles/sample and glottis's native 22,050 Hz:

- **12.79 M cycles per second of audio**
- **RTF ≈ 0.76× — faster than real time**, with ~24% headroom

Against the budget arithmetic in [`ANALYSIS-FP-MEMORY-PROFILE.md`](ANALYSIS-FP-MEMORY-PROFILE.md),
which predicted ~7.3 M cycles/s and ~0.44× RTF: **the measurement is 1.75× the estimate.** That is
a normal gap between a back-of-envelope budget and real code — not two orders of magnitude. The
estimate was directionally right; it was the *aggregation* that was wrong.

## What this means for the three tracks

**Track 2 (benchmarking)**: resolved, at least to the point where the question changes shape. The
engine is feasible. The remaining measurement question is not "is it fast enough" but "what does
the first-call cost consist of, and can it be paid earlier or spread."

**Track 1 (flowing producer/consumer)**: now has a concrete number to design against. The audio
period at `tps = 761` is 389,632 cycles. A steady-state pull costs ~297k — **76% of one period**,
which fits, but not comfortably. The first pull costs 3,966× the period and would underflow a
flowing producer instantly. So the flowing path needs *both*: concurrency for the steady state, and
something else for the first call (a pre-roll before the chain arms, or splitting the first
sentence).

**Track 3 (engine selection)**: glottis stays. At 0.76× RTF it is not the problem this investigation
assumed it was. MBROLA's fallback value is unchanged but no longer urgent.

## The printing confound, and what it turned out to be worth

The previous measurement printed from inside its walk — a ring-full branch fired `agb::println!`
mid-loop. `agb::println!` costs an mGBA handshake (two MMIO writes and a read at `0x04FFF780`) plus
one MMIO store per formatted byte, and agb's own docs call it "reasonably slow."

This rewrite moves every print outside every window: accumulators are registers, witnesses report
after the walk closes. The three `DEBUG:` lines that sat immediately before the measured region are
gone.

**Honest accounting of its effect**: the confound was real but small here. `fold` — pure hashing, no
printing — costs 344 cycles/sample, and `convert` 62; if printing had been dominating, those would
have been orders of magnitude larger. The prints were not what made the figure 125×. They are
removed anyway, because a measurement that prints inside its own window is not measuring cleanly,
and because the next round of windows will be much shorter, where per-print cost matters more.

## What step 3 would now be for

The original ladder's step 3 (per-frame vs per-sample) was aimed at explaining a figure that turned
out to be an aggregation artefact. It is still worth doing, but the question has changed:

- **Not** "why is synthesis 125× too slow" — it isn't.
- **Instead**: "what is the first pull's 1.545B cycles made of?" Front-end (dictionary lookup, LTS,
  `Utterance::build_in`) versus DSP warm-up? glottis offers a structural split for this:
  `Speaker::sentence()` takes pre-tokenized phone tokens and skips the front end entirely, so the
  two can be timed separately without patching the engine.

That is a smaller and better-posed question than the one this PR started from.

## Reproducing

```sh
make tts-bench-rom TTS_BACKEND=glottis
timeout -k 5 300 ~/.local/bin/mgba-test-runner tts-bench.gba | tee tts-bench.log
grep -E "CALIBRATION|PHASES|PULL SPREAD|RTF" tts-bench.log
```

Stub arm for comparison (its `pull` is a synthetic generator, so its figures are not an engine
measurement — they show the harness's own overhead is real and small):

```
PHASES: pull=2457450 convert=183611 fold=999064 push=15024 flow=702 (total 3655851)
synthesis RTF (pull phase only): 2457450 cycles = 0.827x real time
```
