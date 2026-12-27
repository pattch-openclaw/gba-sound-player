# Finding: the output buffer bounds sentence length, and nothing measured it

**Date**: 2026-12-27
**Status**: Found by measurement; not yet fixed
**Severity**: A product constraint. It caps usable sentence length well below the declared cap.
**Found by**: the step-5 bounded sweep, which panicked on its seventh row

## What happened

The step-5 sweep synthesizes random word sets at increasing counts and measures cycles-per-sample. Six
rows completed; the seventh — a 10-word sentence — panicked:

```
Error: Failed with fatal message: Double panic: panicked at alloc/src/alloc.rs:673:9:
memory allocation of 65536 bytes failed
```

Not a timeout, not a slow run. An allocation failure.

## The mechanism

`GlottisSource::pull` takes the output buffer out of `self`, synthesizes the **entire sentence** into it,
and only then hands it back:

```rust
let mut buffer = core::mem::take(&mut self.buffer);   // backend_glottis.rs:180
// ... speak + finish, appending every sample ...
let buffer_out = sink.buffer;                        // backend_glottis.rs:304
```

The sink never releases samples mid-sentence — `Append` is the backpressure seam and it accumulates. So
peak memory scales with **sentence length in samples**, not with word count, and not with anything that was
bounded during design.

At 22,050 Hz and the ~7,400 samples/word this sweep measured:

| words | ~samples | buffer as `Vec<i16>` |
|---|---|---|
| 1 | ~32k | 64 KiB |
| 5 | ~58k | 116 KiB |
| **10** | **~110k** | **220 KiB** |
| 20 | ~215k | 430 KiB |

The GBA has **256 KiB of EWRAM total**, shared with the front-end pool (96 KiB, a static), the engine's own
state, and the stack. A 10-word sentence does not fit. The declared cap is 60 words.

## Why this was missed — and it is worth stating precisely

`DESIGNS.md` §4 did careful memory work and got it right about what it measured. It sized the front-end
pool at 96 KiB against a measured **~1 KB per word** slope, with ~50% margin, and called 60 words safe. That
analysis is sound.

**It bounded the wrong quantity.** The front end's working set scales with *word count* — it is the plan
before any audio exists. The output buffer scales with *synthesized samples*, which is a different axis
entirely: a short word can produce a long vowel, and a long sentence produces proportionally more audio.

Two allocations grow with sentence length. Only one was measured, sized, and given a pool that fails by
name. The other grows on the general heap, unbounded, until the allocator returns null — which here became
a panic rather than a named error.

The comment on `OUTPUT_BUFFER_SAMPLES` even says so, in passing:

> The buffer grows within a sentence (the sink never waits — see `Append`), so this is a starting point, not
> a bound: the sentence cap (60 words) and, on the ROM arm, the front-end pool are what bound it.

That sentence is **wrong**. The 60-word cap bounds word count; the pool bounds the front end's allocations.
Neither bounds this buffer, and the comment asserts they do. A comment that says a bound exists, where no
bound exists, is worse than no comment — it is the kind of thing a later reader trusts.

## What this means for the declared cap

`MAX_WORDS_PER_SENTENCE = 60` was chosen against front-end memory and is now known to be **unreachable**.
The sweep failed at 10 words. Whatever the front end can afford, the output buffer cannot get past roughly
**8–9 words** on this image.

That does not make the cap wrong — it makes it *not the binding constraint*. Something else is, and that
something was never written down.

## Two fixes, and they are not equivalent

1. **Drain incrementally.** Hand samples to the caller as they are produced rather than buffering a whole
   sentence. This is what the streaming seam exists for (#302), and the bench's drain loop already pulls in
   512-sample frames — it is the *sink* that refuses to release them until synthesis completes. Fixing it
   makes sentence length irrelevant to peak memory and lets the sweep run at any count.

2. **Cap the buffer.** Refuse a sentence whose audio would not fit, rather than panicking. Cheaper, but it
   converts a crash into a limit and leaves the 60-word cap untested — it would just move the failure to a
   lower number.

**Option 1 is the right fix and is already half-built.** It is also **Track 1's subject** (the flowing
producer/consumer), which has been blocked on Track 2 producing a real synthesis rate. Track 2 now has one
(42.4× real time, and step 6 narrowed where it goes). **The block may be lifted**, and this finding is the
reason it matters beyond performance: without it, sentence length is capped by memory rather than by prosody.

## The general lesson

This is the third time in this effort that a bound was asserted where none existed:

- step 2's RTF divided by samples *pushed* rather than *synthesized* (2.92× understatement)
- step 4's bisect subtracted cycles between two texts of different length (attributed audio to front-end work)
- and now, a comment naming two bounds that bound neither

The pattern is the same each time: a number or a claim that was reasonable when written and stopped being
true when something changed around it. The mitigation in all three cases was the same — **make the harness
say what it measured**, so a figure cannot be quoted without its denominator or its scope attached. That is
worth doing here too: the buffer's peak should be *printed*, not inferred from a sample count.

## Reproducing

```sh
make tts-bench-rom TTS_BACKEND=glottis TTS_DSP_COUNTERS=1
timeout -k 10 3000 ~/.local/bin/mgba-test-runner tts-bench.gba | tee sweep.log
grep "SWEEP words" sweep.log     # rows 1-6 print; row 7 panics
```

Six rows take ~12 minutes. The panic is deterministic — it is a size, not a race.
