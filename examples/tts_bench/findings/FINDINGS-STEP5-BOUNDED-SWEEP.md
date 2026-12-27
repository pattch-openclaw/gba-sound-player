# Findings: the bounded sweep — and a heap bug it exposed

**Date**: 2026-12-27
**Status**: Partial. Six of twelve rows completed; the run died on a 10-word sentence.
**Ladder**: step 5, second attempt, with randomized word sets

## What changed from the first sweep

The first attempt compared two hand-written sentences and read a ~20% rise in cycles-per-sample as a
length effect. That was unsound: the two texts differ in **content** as well as length — different phones,
different vowels, different resonator targets — so the rise could have been nothing but different words.

This attempt controls for that. `scripts/tts_sweep_bake.py` draws random word sets from the tracked Moby
Dick stub at fixed counts (`[1, 5, 10, 20]`, three trials each), deterministically (xorshift32, seed
`0x57735eed`) and baked to a pinned module so host and target synthesize identical texts. Within-count
variance is then measurable, and a length trend can be told apart from it.

## Result: the rise is real, but smaller than first reported

| words | trial | samples | c/sample |
|---|---|---|---|
| 1 | 1 | 30,036 | 29,349 |
| 1 | 2 | 34,466 | 31,060 |
| 1 | 3 | 35,173 | 31,001 |
| 5 | 1 | 54,133 | 35,523 |
| 5 | 2 | 53,089 | 34,167 |
| 5 | 3 | 64,037 | 34,503 |

| count | mean | min | max | spread |
|---|---|---|---|---|
| 1 word | 30,470 | 29,349 | 31,060 | **5.6%** |
| 5 words | 34,731 | 34,167 | 35,523 | **3.9%** |

**The 1→5 rise is +14.0%, against a within-count spread of 4–6%.** The effect is larger than the noise,
so it is real rather than a content artifact — but the earlier **+20% was overstated**, and roughly a
third of it was the two hand-picked sentences differing in content.

That correction matters: `FINDINGS-STEP6-DSP-SPLIT.md` reports +20% as established, and it is not. It is
established that cycles-per-sample rises with word count; the magnitude is ~14%, not ~20%.

## The run died, and why that is the more useful finding

Row 7 (a 10-word sentence) panicked:

```
memory allocation of 65536 bytes failed
```

**The output buffer accumulates an entire sentence before draining.** `GlottisSource::pull` takes the
buffer out of `self`, synthesizes the whole sentence into it, and only then hands it back — so peak memory
scales with sentence length. At 22,050 Hz and ~7,400 samples/word:

| words | ~samples | buffer (i16) |
|---|---|---|
| 1 | ~32k | 64 KiB |
| 5 | ~58k | 116 KiB |
| 10 | ~110k | **220 KiB** |
| 20 | ~215k | 430 KiB |

The GBA has 256 KiB of EWRAM total, shared with the front-end pool (96 KiB), the engine's own state and
the stack. **A 10-word sentence does not fit.** The sweep's `[10, 20]` counts were never going to run.

This is not a sweep artifact — it is a real constraint on the product. `DESIGNS.md` §4 sized the front-end
pool at 96 KiB against a measured ~1 KB/word slope and called 60 words safe; that analysis covered the
*front end's* allocations and never bounded the *output* buffer, which grows with synthesized audio rather
than with word count. The two are different quantities and only one was measured.

### What this means for the plan

The sweep cannot reach 10 or 20 words without fixing the buffer first. Two options, and they are not
equivalent:

1. **Drain incrementally** — hand samples to the caller as they are produced rather than buffering a whole
   sentence. This is what the streaming seam was *for* (#302), and the bench's own drain loop already
   pulls in 512-sample frames; it is the sink that refuses to release them until synthesis completes. Fixing
   it would make sentence length irrelevant to peak memory and let the sweep run at any count.
2. **Cap the buffer** — refuse a sentence whose audio would not fit, rather than panicking. Cheaper, but it
   converts a crash into a limit and leaves the 60-word cap untested.

Option 1 is the right fix and is already half-built. It is also **Track 1's subject** (the flowing
producer/consumer), which has been blocked on Track 2 producing a real synthesis rate — and Track 2 now
has one. The block may be lifted.

## Reproducing

```sh
make tts-bench-rom TTS_BACKEND=glottis TTS_DSP_COUNTERS=1
timeout -k 10 3000 ~/.local/bin/mgba-test-runner tts-bench.gba | tee sweep.log
grep "SWEEP words" sweep.log
```

The six rows above take ~12 minutes. Rows 7–12 will panic on the 10-word sentence until the buffer is
fixed.
