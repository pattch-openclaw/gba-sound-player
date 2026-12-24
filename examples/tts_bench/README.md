# tts_bench — TTS feasibility measurement vehicle

The go/no-go measurement scaffold for TTS-on-GBA (AUDIOBOOK-PLAYER.md §0). It answers one question:

> Can a TTS engine synthesize speech fast enough to keep a playback buffer fed, in real time, on the GBA's 16.78 MHz ARM7TDMI CPU?

**Scaffold status**: no TTS engine is integrated yet. This crate provides the structure, seam, and measurement discipline that a future engine integration will plug into.

## What gets measured

Once an engine is integrated, this ROM measures:

1. **Real-time factor (RTF)**: cycles to synthesize / (samples × 761). Target: RTF ≤ 1.0 (synthesize 1 second of audio in ≤ 1 second of CPU time). Stretch goal: RTF ≤ 0.5 for headroom.
2. **Memory footprint**: EWRAM and IWRAM usage via `size -A` on the linked ROM.
3. **ROM footprint**: code + tables + corpus size.
4. **Audio quality**: subjective assessment via mGBA audio output (intelligible speech).

## Sample rate plan

The GBA audio chain will run at **ticks_per_sample = 761**, giving **22,046.28 Hz** playback — within **0.017%** of glottis's native 22,050 Hz. This is inaudible drift: no resampling, no pitch correction, no tempo adjustment needed.

| Parameter | Value | Notes |
|-----------|-------|-------|
| ticks_per_sample | 761 | u16, fits in timer0 overflow |
| Playback rate | 22,046.28 Hz | 16,777,216 / 761 |
| Drift from glottis native | −0.017% | Inaudible |
| chunk_samples | 768 | ~34.8 ms period (584,448 cycles) |
| Cycles per sample | 761 | The RTF denominator |

**Why not 16,384 or 32,768 Hz?** Those are the album player's declared clock profiles, but they introduce −25.7% or +48.6% pitch/tempo drift. For a benchmark, we want to measure the engine as-is, without confounding artifacts. For the full audiobook player later, we can revisit (the drift is acceptable for speech per the AUDIOBOOK-PLAYER.md discussion).

## Benchmark procedure (once an engine is integrated)

Following the repo's correctness-before-speed discipline:

1. **Host witness** (`make tts-test`): Synthesize the corpus on the host triple, fold the output through FNV-1a, pin the hash. This proves the synthesis is deterministic and correct before any timing claim.

2. **ROM build** (`make tts-bench-rom`): Build for `thumbv4t-gba`, fix with `agb-gbafix`, verify it links and boots.

3. **ROM decode proof**: Run the same synthesis on-target, verify the output hash matches the host pin. A fast wrong decode measures nothing.

4. **Cycle harness** (`make tts-bench`): Time the synthesis inside IRQ-off windows using the timer2/timer3 cascade counter (same mechanism as `uli_bench`). Report:
   - Total cycles for the corpus
   - Samples produced
   - RTF = total_cycles / (samples × 761)
   - Min/max/sum with worst-index (division-free fold, from `stats.rs`)

5. **Verdict**: Print `[tts-bench] PASS` or `FAIL` with the numbers. The gate is the log's content, not the exit status.

## Crate structure

```
examples/tts_bench/
  Cargo.toml              # standalone workspace, inherits root config
  src/
    lib.rs                # no_std library: seam, checksum, stats
    main.rs               # ROM entry: cycle harness + verdict (stub)
    probe.rs              # TtsSource trait + stub implementation
    checksum.rs           # FNV-1a 64-bit for output pins
    stats.rs              # division-free min/max/sum fold
  tests/
    tts_witness.rs        # host witness: correctness pins
  assets/
    (corpus.txt)          # future: Moby Dick excerpt, embedded with FNV pin
```

## Makefile targets (to be added)

```makefile
tts-bench-rom    # build + agb-gbafix the ROM
tts-bench        # run headless in mGBA, write log, grep for PASS
tts-test         # host witness suite (correctness pins)
```

## Dependencies

- **libm 0.2.16**: already in the lockfile (via ttf-parser → core_maths). glottis will need it for soft-float math on ARM7TDMI.
- **agb 0.25.0**: GBA target only (ROM entry, timers, println). Host tests don't link it.

## What this gives us

1. **Baseline metrics**: RTF, memory footprint, and ROM size for the first TTS engine tried on ARM7TDMI — numbers any future engine must beat.
2. **Scaffolding reuse**: The `TtsSource` seam, cycle harness, host witness pattern, and measurement discipline all carry forward into the full audiobook player.
3. **Early risk retirement**: If the engine is too slow (like opus-rs was 8.4×–49× over budget), we find out now — before building UI, text rendering, or chapter navigation on top of it.
4. **A working prototype**: Even if the engine is too slow for the product, the scaffolding proves the pipeline works end-to-end (text → synthesis → ring → DMA → speaker).

## Related documents

- [`AUDIOBOOK-PLAYER.md`](../../AUDIOBOOK-PLAYER.md) §0: TTS engine selection (the open question this scaffold addresses)
- [`TTS-RESEARCH-STRATEGY.md`](../../TTS-RESEARCH-STRATEGY.md): the research plan that led to glottis-tts as a candidate
- [`examples/opus_spike/README.md`](../opus_spike/README.md): the opus perf-gate spike (a precedent for this pattern)
- [`examples/uli_bench/`](../uli_bench/): the ULI2 decoder cycle harness (the measurement discipline template)

## Backend Swapping (Fair Comparison)

The scaffold is designed for **fair benchmarking across multiple TTS engines**. The key mechanisms:

1. **Feature-gated backends**: Each engine lives behind a Cargo feature (`backend-stub`, `backend-glottis`, etc.). Only one engine's code is linked into any given ROM build.

2. **Generic measurement harness**: `synthesize_to_buffer()` is generic over `impl TtsSource`, so the exact same walk, timing windows, and stats fold drive every backend. No per-engine special cases in the measurement path.

3. **Identical corpus**: All backends synthesize the same embedded text (once the corpus is added). Same input → comparable output.

4. **Same build profile**: `opt-level = 3`, `lto = "fat"` for all backends. No engine gets a faster build than another.

5. **Makefile integration**: `TTS_BACKEND=glottis make tts-bench-rom` builds with the glottis feature; default is `stub`.

### Adding a New Backend

1. Add the engine's dependency to `Cargo.toml` under a new feature:
   ```toml
   [features]
   backend-glottis = ["dep:glottis"]
   
   [dependencies]
   glottis = { version = "...", optional = true }
   ```

2. Create a module implementing `TtsSource`:
   ```rust
   // src/glottis_backend.rs
   pub struct GlottisSource { /* engine state */ }
   impl TtsSource for GlottisSource { /* ... */ }
   ```

3. Gate it in `lib.rs`:
   ```rust
   #[cfg(feature = "backend-glottis")]
   pub mod glottis_backend;
   ```

4. Build and benchmark:
   ```sh
   TTS_BACKEND=glottis make tts-bench-rom
   make tts-bench
   ```

The measurement discipline (IRQ-off windows, empty-window calibration, division-free stats) applies identically to every backend.

## Next steps (not in this scaffold)

1. Vendor glottis-tts, attempt a thumbv4t build, document any patches in `PATCHES.md`
2. Generate the benchmark corpus (Moby Dick excerpt) and embed it with FNV pins
3. Implement the real `TtsSource` backend over glottis
4. Wire up the cycle harness in `main.rs`
5. Run on mGBA and document the verdict and baseline numbers
6. Add additional backends (MBROLA, Klatt, etc.) for comparison