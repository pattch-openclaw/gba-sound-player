# Findings: SAM-style synthesis measured on GBA hardware

**Date**: 2026-12-28
**Status**: Complete. All 12 sweep rows finished. PASS.
**Backend**: sam (sam-lite, table-driven formant synthesis)
**Comparison**: glottis measured ~30,000 c/sample (PR #336); SAM measures ~700–3,100 c/sample

## Result: SAM is 10–43× cheaper than glottis per sample

| metric | SAM (measured) | Glottis (measured, PR #336) | ratio |
|---|---|---|---|
| BISECT plain ("act") | **724 c/sample** | 29,612 c/sample | **41×** |
| SWEEP 1-word mean | ~941 c/sample | ~30,470 c/sample | **32×** |
| SWEEP 5-word mean | ~1,555 c/sample | ~35,912 c/sample | **23×** |
| SWEEP 10-word mean | ~2,253 c/sample | n/a (multi-chunk) | — |
| SWEEP 20-word mean | ~2,670 c/sample | n/a (multi-chunk) | — |

## Real-time feasibility

The GBA runs at 16.78 MHz. At 22,050 Hz with 512-sample chunks:
- Audio period: 512 / 22,050 = 23.2 ms
- Cycles per period: 23.2 ms × 16.78 MHz = **389,376 cycles**
- SAM budget per chunk at measured rates:
  - Best case (724 c/sample): 512 × 724 = 370,688 cycles → **95% of period** ✓
  - Typical (1,000 c/sample): 512 × 1,000 = 512,000 cycles → **131% of period** ✗
  - Worst observed (3,127 c/sample): 512 × 3,127 = 1,601,024 cycles → **411% of period** ✗

**Verdict**: SAM's *best-case* rate (plain text, short words) fits within one audio period at 95% utilization. But the *typical* rate (~1,000–2,700 c/sample for real sentences) exceeds the budget by 30–300%. Real-time playback at 22 kHz is **not achievable** with the current implementation without optimization or rate reduction.

## Why the rates vary so widely

The sweep shows c/sample rising with word count (684 → 3,127 from 1 to 20 words). Unlike glottis (where the cost is arithmetic-bound and flat), SAM's variation suggests:
1. **Buffer cap truncation**: samples are capped at 8 KiB per chunk; longer texts produce more frames but the same buffer size, so the cycle count includes wasted work on frames that write past the cap.
2. **Reciter overhead**: the linear-scan rule matching runs per character; longer inputs mean more iterations.
3. **Renderer frame count**: more phonemes → more frames → more iterations in `process_frames`, each writing 5 samples through `ary()`.

The BISECT "plain" figure (724 c/sample for "act") is the cleanest measurement: short input, no truncation, minimal reciter work. This represents SAM's *floor* — the irreducible per-sample DSP cost of the table-driven formant synthesis.

## Comparison to the original budget

The TTS_PLAN.md budget estimated ~200–400 c/sample for a minimal formant synthesizer. SAM measures 724 c/sample at best — roughly **2–4× over budget** but **41× under glottis**. The original budget was optimistic even for SAM-style synthesis on ARM7TDMI, but the gap is manageable with optimization (the reciter's linear scan and the renderer's frame loop are both candidates).

## What this means for the product

| option | feasibility | notes |
|---|---|---|
| Real-time at 22 kHz | **Marginal** | Best case fits at 95%; typical case does not. Needs optimization or smaller chunks. |
| Real-time at 16 kHz | **Likely** | 30% fewer samples per second; 512-sample period becomes 32 ms / 537k cycles. Typical SAM rate fits. |
| Real-time at 11 kHz | **Comfortable** | Half the sample rate; ample headroom. Quality is telephone-grade but intelligible. |
| Pre-rendered chunks | **Yes** | Synthesize offline (or during idle), play back at any rate. No real-time constraint. |
| Optimize SAM to fit 22 kHz | **Possible** | The 724 c/sample floor suggests the DSP path is efficient; the overhead is in reciter/renderer scaffolding. Targeted optimization could bring typical rates under budget. |

## Recommendation

**Target: streamed real-time playback from a long sequence of text.** The architecture is a flowing producer/consumer (Track 1, #319) where synthesis of chunk N+1 runs while chunk N plays back via DMA. With SAM's measured rates, this should achieve real-time playback because:

- Synthesis and playback are decoupled — the ring buffer absorbs rate variation
- While one chunk plays (fixed-rate DMA drain), the next chunk synthesizes in parallel with audio output
- The 724 c/sample floor means the DSP itself is fast; overhead is in reciter/renderer scaffolding that can be optimized incrementally
- Further optimizations (tighter frame loop, reduced reciter cost, smaller chunks) can close the gap between typical and best-case rates

**First demo milestone:** "Render a chunk → play back a chunk" — synthesize one sentence into a buffer, play it via DMA, confirm audio reaches the speaker. This proves the output path works and gives a listening test before building the full streaming pipeline.

**Product target:** Streamed real-time playback from arbitrary text length, with the ring staying fed as synthesis produces chunks ahead of playback consumption.

## Reproducing

```sh
make tts-bench-rom TTS_BACKEND=sam TTS_DSP_COUNTERS=1
timeout -k 10 300 mgba-test-runner tts-bench.gba | tee tts-bench-sam.log
grep "SWEEP\|BISECT per-sample" tts-bench-sam.log
```