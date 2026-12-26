# Findings: Profiling Steps 1–2 — the counter is sound; the synthesis figure is not

**Date**: 2026-12-26 (corrected 2026-12-26, same day)
**Status**: steps 1–2 measured on mGBA. Step 2's *synthesis* conclusion was wrong and is corrected below.
**Ladder**: steps 1–2 of [`LADDER-PROFILING-MEASUREMENT.md`](LADDER-PROFILING-MEASUREMENT.md)

> **Correction notice.** The first version of this document concluded that glottis runs at ~0.76× RTF
> and is therefore fast enough. **That conclusion was wrong.** The figure it rested on measured
> `Vec::drain` moving memory, not synthesis. Sections marked ⚠️ below are the corrected reading; the
> original claims are kept struck-through or quoted so the error is visible rather than silently
> edited away. What survives is step 1 (the counter) and the phase split's *structure* — not its
> interpretation.

---

## What was measured, and what it turned out to be

The cycle window wrapped `source.pull_frame()` — **the bridge's method**, not glottis. The bridge does
two structurally different things depending on its internal state:

```rust
fn pull_frame(&mut self, out: &mut [i16]) -> ... {
    if self.filled > 0 {          // ← pulls 1–31 took THIS path
        out[..n].copy_from_slice(&self.buffer[..n]);
        self.buffer.drain(..n);   //    pure memory movement
        return Ok(n);
    }
    self.synthesize_next()?;      // ← only pull 0 reached THIS
    ...
}
```

The bridge synthesizes one whole sentence into an internal buffer, then drains it. So across the 32
pulls of this run:

- **Pull 0**: `synthesize_next()` → glottis produced all 47,868 samples into the buffer (1,545,286,349
  cycles), then drained 512 of them.
- **Pulls 1–31**: pure drain — `copy_from_slice` plus `Vec::drain` shifting the unconsumed tail,
  ~297,147 cycles each.

**The log confirms exactly one synthesis happened.** A single `glottis produced 47868 samples` line,
and the walk stopped at ring-full. Thirty-one of the thirty-two measured pulls did no synthesis at all.

## ⚠️ The corrected reading: what synthesis actually costs

The only synthesis measurement in this run is pull 0, minus its own drain:

| | value |
|---|---|
| pull 0 total | 1,545,286,349 cycles |
| less one drain (~297,147) | 1,544,989,202 cycles |
| samples synthesized | 47,868 |
| **per sample** | **32,276 cycles** |
| implied RTF at 22,050 Hz | **~42× real time** |
| vs the budget estimate (7.3 M c/s of audio) | **97× over** |

So glottis synthesizes one sentence in ~92 seconds of CPU. **The original 125× figure was roughly
right.** The "aggregation artefact" explanation offered earlier replaced one misreading with another:
it treated pull 0 as a one-off cost against a fast steady state, when pull 0 is the *only* synthesis
measurement and pulls 1–31 are memory movement.

### Why 297k cycles per drain is plausible

`Vec::drain(..512)` shifts the unconsumed tail on every call. Across 31 drains that is 1,245,828
elements moved; at ~2–4 cycles per i16 on EWRAM, 2.5M–5.0M cycles predicted against 9.2M measured —
same order of magnitude, the gap being `copy_from_slice`, loop overhead and the counter reads
themselves. A figure that low for "formant synthesis" should have been the tell: nine biquad resonators
cannot run at 580 cycles/sample when the budget arithmetic puts them above 2,000 before any float work.

## Step 1 survives: the counter is sound

```
CALIBRATION: 20000 iters x 6 c predicted = 120000 c; measured 360669 c raw, 360634 c net of a 35 c empty window
CALIBRATION: measured/predicted = 3.5x
```

**3.5×, not a power of two.** A mis-scaled prescaler would give 8×, 64× or 256×; a counter reading the
wrong quantity would give something arbitrary. 3.5× is what "my per-iteration estimate was too low"
looks like — the loop is `acc.wrapping_mul(3).wrapping_add(i)`, and on ARM7TDMI with the accumulator
spilling that lands nearer 18 cycles than the 6 guessed. Empty-window overhead is 35 cycles.

**The counter reads CPU cycles.** The window was also below the 2³² wrap threshold (1.545B < 4.295B),
so pull 0's figure is a valid single reading, not an alias. This part of the investigation holds.

## Step 2's structure survives; its interpretation did not

```
PHASES: pull=1554497900 convert=1030020 fold=5648370 push=82528 flow=3597 (total 1561262415)
PHASES: whole-window=1561277804 drift=15389 (0.0% of the parts)
```

What this legitimately shows:

- **The scaffold's own overhead is small.** Conversion, hashing, ring push and flow control together
  cost 6.8M cycles against a 1.56B total. Whatever else is true, the harness is not inflating anything.
- **No window leaked into another** — drift between parts and whole is 0.0%.
- **Window 0 is structurally different from the rest**, by a factor of 5,200. The correct inference from
  that is *"something different happens in window 0"* — and given the code, the obvious candidate was
  that it does a different job entirely.

What it does **not** show: any synthesis rate. The `pull` accumulator summed one synthesis with thirty-one
memmoves and reported the total as if it were a per-sample cost of DSP.

```
PULL SPREAD over 32 windows: min=239488 c (at 31), max=1545286349 c (at 0), sum=1554497900 c
```

The spread is real and was measured correctly. Reading it as "a one-off cost amortised over a short run"
was the error — it is a *different operation*, not the same operation done expensively once.

## The printing confound

`agb::println!` costs an mGBA handshake (two MMIO writes and a read at `0x04FFF780`) plus one MMIO store
per formatted byte, and agb's own docs call it "reasonably slow." The previous measurement printed from
inside its walk (the ring-full branch).

This rewrite moves every print outside every window: accumulators are registers, witnesses report after
the walk closes. The three `DEBUG:` lines before the measured region are gone.

**Effect on these figures**: small. `fold` — pure hashing, no printing — costs 344 cycles/sample, so
printing was not what made the total large. Removed anyway, because a measurement that prints inside its
own window is not measuring cleanly.

## How the error happened, recorded so it is not repeated

The instrumentation was fine. The reading wasn't. Three specific failures:

1. **Nobody checked how many syntheses the run performed.** The log printed `glottis produced 47868
   samples` exactly once. One line, read past — and it says immediately that 31 of 32 pulls did no
   synthesis.
2. **A spread was read as evidence about cost when it was evidence about identity.** "Window 0 is 5,200×
   the rest" implies *something structurally different happens there*. Instead it was read as "a one-off
   cost," a story about magnitude rather than about what was measured.
3. **The steady-state figure was never sanity-checked against its own claim.** 580 cycles/sample for nine
   biquad resonators is below the budget's floor before float work. A number that low should have
   triggered "this isn't measuring DSP."

This is exactly the failure class the repo's measurement discipline exists to prevent — *a number that
looks like a measurement and isn't one*. The counter was calibrated, the windows were clean, the drift
was zero, and the conclusion was still wrong, because nothing connected the figure back to what the code
under it actually did.

## What this means for the tracks

**Track 2 (benchmarking)**: not resolved. We have exactly one synthesis measurement — one sentence, one
number — and it says ~42× real time, 97× over budget. The question "is glottis fast enough" is open again.

**Track 1 (flowing producer/consumer)**: the budget figure used to design against it was wrong. A steady
pull at 76% of one period was `Vec::drain`, not synthesis; there is no measured evidence that synthesis
fits an audio period at all. Track 1 should wait for a real synthesis rate.

**Track 3 (engine selection)**: **reopened.** It was closed on the 0.76× figure. glottis's feasibility is
now unknown again, and MBROLA's fallback value is live rather than dormant.

## What the harness must fix before any further measurement

The absence that allowed this: **nothing distinguished synthesis from draining.** Before measuring again:

- Time synthesis separately from draining — either expose which phase a pull performed, or call
  `synthesize_next` directly under its own window.
- Report *how many* syntheses a run performed alongside any per-sample figure, so a rate cannot be
  produced by a run that mostly memmoved.
- Prefer a measurement whose denominator is samples *synthesized*, not samples *pushed*. The current RTF
  line already flags this caveat; it should become the rule rather than the exception.

## Reproducing

```sh
make tts-bench-rom TTS_BACKEND=glottis
timeout -k 5 300 ~/.local/bin/mgba-test-runner tts-bench.gba | tee tts-bench.log
grep -E "CALIBRATION|PHASES|PULL SPREAD|RTF|glottis produced" tts-bench.log
```

The `glottis produced` line count is the check that matters: **one line means one synthesis**, and any
per-sample figure derived from that run describes memory movement, not DSP.
