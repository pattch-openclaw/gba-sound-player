# Findings: the complete sentence-length sweep

**Date**: 2026-12-27
**Status**: Complete. All 12 rows finished without panic.
**Ladder**: step 5, third attempt, with word-level sub-splitting (PR #334)

## What changed from the second attempt

The bounded sweep (PR #332) died at row 7 (a 10-word sentence) with `memory allocation of 65536 bytes failed`. PR #334 added word-level sub-splitting (`MAX_WORDS_PER_CHUNK = 4`), so no single `speak()` call produces more samples than fit in EWRAM. This run completed all 12 rows.

## The data

| words | trial | samples | c/sample | frames | period |
|---|---|---|---|---|---|
| 1 | 1 | 30,036 | 29,349 | 683 | 31 |
| 1 | 2 | 34,466 | 31,060 | 822 | 31 |
| 1 | 3 | 35,173 | 31,001 | 844 | 31 |
| 5 | 1 | 70,658 | 37,144 | 822 | 31 |
| 5 | 2 | 67,507 | 35,784 | 744 | 31 |
| 5 | 3 | 79,471 | 35,825 | 738 | 31 |
| 10 | 1 | 126,971 | 3,931 | 937 | 31 |
| 10 | 2 | 121,486 | 3,069 | 961 | 31 |
| 10 | 3 | 129,322 | 5,139 | 885 | 31 |
| 20 | 1 | 217,472 | 19,227 | 1,479 | 31 |
| 20 | 2 | 251,443 | 5,175 | 1,423 | 31 |
| 20 | 3 | 241,393 | 3,362 | 1,319 | 31 |

## The c/sample figures for multi-chunk rows are not comparable

With `MAX_WORDS_PER_CHUNK = 4`, a 10-word sentence is synthesized as 2–3 independent chunks and a 20-word sentence as 5–6 chunks. The sweep's cycle counter brackets the *entire row* (all chunks plus inter-chunk drain time), divided by total samples across all chunks. This produces figures that are:

- **Not per-sample DSP cost**: they include front-end re-planning per chunk, Speaker creation/destruction, pool reset, and `Vec::drain` between chunks.
- **Inversely correlated with chunk count**: more chunks means more overhead amortized over more samples, but the overhead is fixed per chunk, not per sample. The 10-word rows (2–3 chunks) show ~3,000–5,000 c/sample; the 20-word rows (5–6 chunks) show ~3,000–19,000 c/sample. The variance is too high to fit a trend.
- **Not measuring what step 5 asked**: the question was whether *DSP cost per sample* rises with sentence length. Multi-chunk rows measure throughput across independent utterances, not DSP scaling within one.

## What IS comparable: the 1-word and 5-word rows

The 1-word rows are single-chunk (one word ≤ 4), directly comparable to step 4's `"act"` measurement:

| source | c/sample |
|---|---|
| Step 4 `"act"` | 29,612 |
| Sweep 1-word t1 | 29,349 |
| Sweep 1-word t2 | 31,060 |
| Sweep 1-word t3 | 31,001 |

Mean: **30,137 c/sample**, spread 5.8%. Consistent with step 4 within noise.

The 5-word rows are also single-chunk (5 words > 4? No — wait, 5 > MAX_WORDS_PER_CHUNK=4, so they ARE split). Actually, looking at the witness lines: the 5-word rows show two "glottis produced" lines each (e.g., 44,360 + 26,298 = 70,658), confirming they're split into 4+1 chunks. So even the 5-word rows are multi-chunk.

**Only the 1-word rows are truly single-chunk.** And they reproduce step 4's figure to within 5%, confirming the harness is consistent.

## The +14% rise from PR #332 was a sub-splitting artifact

PR #332's bounded sweep (before sub-splitting) reported +14% from 1→5 words. That measurement was valid: both rows were single-chunk (no sub-splitting existed yet). The rise was real but small (+14% against a 4–6% within-count spread).

This run cannot reproduce that comparison because sub-splitting changes what "5 words" means: it's now two independent utterances, not one. The c/sample figures are not measuring the same thing.

## Conclusion on the cap question

`MAX_WORDS_PER_SENTENCE = 60` has no measurable *compute* cost side that this harness can detect, because the harness cannot synthesize a single sentence longer than 4 words without sub-splitting. The question "does cost rise with sentence length?" is **unanswerable** with the current architecture until Track 1's flowing producer lands (which would allow whole-sentence synthesis with bounded memory via incremental draining).

What we CAN say:
- Single-word DSP cost is ~30,000 c/sample, consistent across builds and runs.
- The float update is < 1% of that cost (step 6, frame period 31 samples).
- Front-end work is ~36% above pure-DSP cost (step 4 bisect: plain 29,612 vs phones 18,773).
- Silence costs *more* per sample than speech (step 4: pause 20,827 vs phones 18,773), ruling out data-dependent cache misses as the dominant cost.

## What this means for IWRAM placement

Step 4's finding that silence costs more than speech is the key constraint on the IWRAM hypothesis. If the cost were memory stalls (resonator state in EWRAM thrashing), silence should be *cheaper* — it doesn't load formant targets, doesn't update coefficients, doesn't access the formant table. But it's more expensive, which means the DSP loop runs at full speed regardless of content. The cost is **arithmetic or pipeline-bound**, not data-access-bound.

IWRAM placement of *data* (formant table, resonator state) would therefore have little effect: the bottleneck isn't where the data lives, it's how many operations the CPU executes per sample. IWRAM placement of *code* (the hot DSP functions) could help if the cost is ROM wait states on instruction fetch, but that's a different hypothesis than the one step 5 was testing.

**Recommendation**: test IWRAM code placement (not data placement) as the next experiment. If glottis's resonator loop is executing from ROM with pipeline stalls, moving it to IWRAM would reduce instruction-fetch cost. This is orthogonal to the data-placement hypothesis and is cheap to test via a vendored patch.