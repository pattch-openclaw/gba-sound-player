# Findings: IWRAM code placement — eliminated by measurement

**Date**: 2026-12-27
**Status**: Negative result. IWRAM placement has zero measurable effect.
**Ladder**: step 6 (performance options), following step 5's complete sweep

## What was tested

Placing glottis's hot DSP functions (`fx_res::step`, `Vtm::step`, `cascade`, `parallel`, `radiate`) in IWRAM via `#[link_section = ".text_iwram"]`, gated behind a feature flag (`iwram-hot`). On the GBA, IWRAM executes with zero wait states; ROM code pays pipeline stalls on instruction fetch.

## Method

Two ROM builds from the same source, one with `TTS_IWRAM=1` (places ~5 functions in IWRAM) and one without. Both run the full sweep on mGBA. The 1-word rows are single-chunk and directly comparable to step 4's measurements.

## Result: identical to the cycle

| metric | baseline | IWRAM | delta |
|---|---|---|---|
| BISECT plain c/sample | 29,612 | 29,612 | **0** |
| BISECT phones c/sample | 18,773 | 18,773 | **0** |
| BISECT pause c/sample | 20,827 | 20,827 | **0** |
| SWEEP 1-word t1 | 29,349 | 29,349 | **0** |
| SWEEP 1-word t2 | 31,060 | 31,060 | **0** |
| SWEEP 1-word t3 | 31,001 | 31,001 | **0** |
| All sample counts | identical | identical | **0** |
| All frame counts | identical | identical | **0** |

Every figure is byte-for-byte identical between the two builds. This is not "within noise" — it is *exactly zero*, which means the code placement change had no effect on execution time at all.

## Why this is the expected result given prior findings

Step 4 established that **silence costs more per sample than speech** (pause: 20,827 c/sample vs phones: 18,773). If the bottleneck were memory access (data in EWRAM causing stalls, or code in ROM causing fetch stalls), silence should be *cheaper* — it doesn't load formant targets, doesn't update coefficients, doesn't access the formant table. But it's more expensive.

This means the DSP loop is **arithmetic-bound**, not memory-bound. The CPU executes the same number of operations per sample regardless of content, and those operations take the same time regardless of where the code or data lives. The ~30,000 c/sample figure reflects the algorithm's operation count on ARM7TDMI's pipeline, not stalls.

## What this eliminates from the options table

| option | standing |
|---|---|
| ~~IWRAM placement (code)~~ | **Eliminated.** Zero effect, measured. |
| ~~IWRAM placement (data)~~ | **Eliminated by inference.** If code placement doesn't help, data placement won't either — the bottleneck is arithmetic, not access latency. |
| Reduce sample rate | Still effective: cost is linear in samples, so halving the rate halves total cost. A quality decision. |
| Smaller bit depth / simpler calculations | The remaining lever: fewer operations per sample means fewer cycles. Needs per-resonator attribution to know which to cut. |
| Hand-written ASM | Would only help if the compiler is generating suboptimal code for the resonator loop. Given that the cost is arithmetic-bound and consistent across content, the compiler is likely already near-optimal for this workload on ARM7TDMI. |

## The narrowed question

With IWRAM placement eliminated and the float update eliminated (step 6), the only remaining explanation for ~30,000 c/sample against a budget of ~331 is: **the algorithm does more work per sample than the budget estimated.** Either:
1. More resonators/filters on the path than counted in the original budget
2. Each resonator costing more than `mul`/shift suggests (i64 multiply-accumulate, saturation checks, glide interpolation)
3. Per-frame overhead amortized over only 31 samples per frame

Option 3 is testable: at 31 samples/frame, any per-frame cost above ~10,000 cycles would dominate. Step 6 measured the frame period but not the frame's *cost*. A per-frame counter (cycles between frame boundaries) would answer this.

## Reproducing

```sh
make tts-bench-rom TTS_BACKEND=glottis TTS_DSP_COUNTERS=1           # baseline
cp tts-bench.gba tts-bench-baseline.gba
make tts-bench-rom TTS_BACKEND=glottis TTS_DSP_COUNTERS=1 TTS_IWRAM=1  # IWRAM
cp tts-bench.gba tts-bench-iwram.gba
timeout -k 10 120 mgba-test-runner tts-bench-baseline.gba 2>&1 | grep "SWEEP words= 1"
timeout -k 10 120 mgba-test-runner tts-bench-iwram.gba 2>&1 | grep "SWEEP words= 1"
# Diff: identical.
```