# tts_bench — TTS feasibility measurement vehicle

The go/no-go measurement scaffold for TTS-on-GBA (AUDIOBOOK-PLAYER.md §0). It answers one question:

> Can a TTS engine synthesize speech fast enough to keep a playback buffer fed, in real time, on the GBA's 16.78 MHz ARM7TDMI CPU?

**Scaffold status**: no TTS engine is integrated yet. This crate provides the structure, seam, and measurement discipline that a future engine integration will plug into.

## What gets measured

Once an engine is integrated, this ROM measures:

1. **Real-time factor (RTF)**: cycles to synthesize / (samples × `ticks_per_sample`). Target: RTF ≤ 1.0 (synthesize 1 second of audio in ≤ 1 second of CPU time). Stretch goal: RTF ≤ 0.5 for headroom.
2. **Memory footprint**: EWRAM and IWRAM usage via `size -A` on the linked ROM.
3. **ROM footprint**: code + tables + corpus size.
4. **Audio quality**: subjective assessment via mGBA audio output (intelligible speech).

## Sample rate: a per-engine decision, not a global constant

### The principle: benchmark each engine fairly

This crate exists to answer *"can engine X synthesize fast enough?"* — and the honest version of that question measures the engine on **its own terms**. Every cycle spent resampling is a cycle the engine did not spend synthesizing, so charging one engine for a conversion another engine never needs makes the two numbers incomparable.

So the rule this scaffold follows:

1. **Each engine is benchmarked at a rate that minimizes its resampling cost.** The clock is a property of the *backend*, chosen when that backend is wired up — not a constant shared by every backend.
2. **The conversion, if any, is measured and reported separately** from synthesis cost, so an RTF figure can always be read as "synthesis only" or "synthesis + resample".
3. **A canonical rate is preferred only when there is spare compute to pay for it.** 16 kHz is the repository's product clock (§9.3) and every existing cost figure is priced there; moving to it is worth doing *if* the engine has headroom, not by default.

Nothing here fixes the rate at build time. `src/lib.rs`'s `rate` module derives the chain geometry from a declared rate, so adding an engine's rate is a declaration plus its measured numbers — not a second module of constants.

### Worked example: glottis-tts and `ticks_per_sample = 761`

Glottis synthesizes at **22,050 Hz** natively. Playing that straight through needs no resampling at all, and the GBA can get close:

| timer0 reload | playback rate | error vs 22,050 |
|---|---|---|
| 760 (what `agb` picks) | 22,075.284 Hz | +0.115% |
| **761** | **22,046.276 Hz** | **−0.017%** |

761 is the better of the two, and it was chosen deliberately rather than by accident — it lands within **−0.3 cents** of native pitch, roughly 20× below the pitch JND (~6–7 cents). So for glottis the fair benchmark is `ticks_per_sample = 761`, with **zero resampling in the measured path**.

The alternative — resample 22,050 → 16,384 to reach the product clock — costs about **0.8–2% of the audio period** on a linear interpolator (≈8–20 cycles per output sample × 512 samples against a 524,288-cycle period). That is affordable, but it is not free, and charging it to glottis while another engine needs no conversion would understate glottis.

**So: use 761 for glottis unless the engine turns out to have enough headroom that resampling to a canonical rate is worth the cycles.** That call belongs to the measurement, not to this scaffold — which is why no engine is integrated yet.

### What a non-power-of-two rate does and does not cost

Worth stating plainly, because both directions are easy to get wrong:

- **It does not drift.** Timer0's overflow amount is a plain 16-bit register; at `tps = 761` every sample period is *exactly* 761 CPU cycles, so sample *N* always begins at cycle *N*×761. A non-power-of-two rate **quantizes** (22,046.276 Hz instead of 22,050) and stays exactly there for the whole track. There is no accumulating error.
- **It does cost the UI clock.** `gba-playback`'s `nodiv::seconds_at` is a *shift* (`pos >> RATE_LOG2`), which is exact only when the rate is a power of two. At 761 ticks/sample there is no such shift, so samples→seconds needs a reciprocal multiply instead — the same `bar_recip` pattern the progress bar already uses. Measured over ~700 s of audio at this rate, that reciprocal can lag the true floor by **1 second**; adding a rounding term to the bake-time constant removes it.

So the real trade is *resampling cycles* against *a multiply and a bounded timing error*, not "exact vs drifty".

### The chain this scaffold builds at today

No engine is integrated, so the default arm is the product clock — the one every existing cost figure in this repository is priced at:

| Parameter | Value | Notes |
|-----------|-------|-------|
| Playback rate | 16,384 Hz | the FLAC product clock (§9.3) |
| ticks_per_sample | 1,024 | derived: 16,777,216 / 16,384 |
| chunk_samples | 512 | 31.25 ms period (524,288 cycles) |
| dma_words | 128 | derived: chunk_samples / 4 |

`src/lib.rs`'s `rate` module derives every figure from the declared rate and pins the arithmetic with `const _: () = assert!`, so a rate whose derivation does not hold is a compile error rather than a measurement artifact. Note what those asserts check — that the declared rate is consistent with its derived geometry, and (for the power-of-two clocks) that the shift-based UI clock stays exact. They do **not** forbid a non-power-of-two rate; `tps = 761` is expressible here once its reciprocal constant is supplied.

## Benchmark procedure (once an engine is integrated)

Following the repo's correctness-before-speed discipline:

1. **Host witness** (`make tts-test`): Synthesize the corpus on the host triple, fold the output through FNV-1a, pin the hash. This proves the synthesis is deterministic and correct before any timing claim.

2. **ROM build** (`make tts-bench-rom`): Build for `thumbv4t-gba`, fix with `agb-gbafix`, verify it links and boots.

3. **ROM decode proof**: Run the same synthesis on-target, verify the output hash matches the host pin. A fast wrong decode measures nothing.

4. **Cycle harness** (`make tts-bench`): Time the synthesis inside IRQ-off windows using `gba_audio_hw::CycleCounter` — the free-running 32-bit counter on timer0/timer1 that `crates/gba-audio-hw` already provides, with a tearing-safe re-read. Report:
   - Total cycles for the corpus
   - Samples produced
   - RTF = total_cycles / (samples × ticks_per_sample)
   - Min/max/sum with worst-index (division-free fold, from `stats.rs`)

   Note that `CycleCounter` borrows timer0/timer1, which are *also* the audio chain's timers: drop the counter before `arm_audio_chain` reprograms that pair. The type system enforces this by making both borrow the same `AllTimers`.

5. **Verdict**: Print `[tts-bench] PASS` or `FAIL` with the numbers. The gate is the log's content, not the exit status.

## Crate structure

```
examples/tts_bench/
  Cargo.toml              # standalone workspace, inherits root config
  src/
    lib.rs                # no_std library: rate derivation, seam re-export, stats
    main.rs               # ROM entry: cycle harness + verdict (stub)
    probe.rs              # TtsSource trait + stub implementation
    stats.rs              # division-free min/max/sum fold
  tests/
    tts_witness.rs        # host witness: correctness pins
  assets/
    (corpus.txt)          # future: Moby Dick excerpt, embedded with FNV pin
```

The checksum is **not** a local module — see Dependencies below.

## Makefile targets (to be added)

```makefile
tts-bench-rom    # build + agb-gbafix the ROM
tts-bench        # run headless in mGBA, write log, grep for PASS
tts-test         # host witness suite (correctness pins)
```

## Dependencies

- **`gba-playback`** (`../../crates/gba-playback`): the playback data path, and the source of this crate's FNV-1a 64 checksum. Platform-free `no_std`, so it builds for both the host gate and the ROM.
- **`agb` 0.25.0**: GBA target only (ROM entry, timers, println). Host tests don't link it.
- **`gba-audio-hw`** (`../../crates/gba-audio-hw`): arm-only sound-hardware bootstrap — the register map, `enable_sound`, the DMA re-arm, timer-chain arming, and `CycleCounter`. Gated to arm for the same reason as `agb`.

### Why the checksum is reused rather than local

An earlier draft carried its own FNV-1a 64 module. It was a near-copy of `gba-playback`'s, but with a **different offset basis** (`0xcbf29ce484222325` against `0xCBF4_3CE9_5DE6_84B7`). Both were internally consistent, so both sets of tests passed — but the two hashes never meet, which defeats the entire purpose of a pin: when TTS output is cross-checked against the FLAC/ULI reference blobs, the values would not match and the mismatch would look like a decode bug.

`src/lib.rs` re-exports `gba_playback::checksum`, so there is one implementation. The witness suite pins that crate's canonical vectors too, so swapping the basis later is a red test rather than a silent change to every TTS pin.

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

6. **A rate that does not handicap anyone**: each backend declares the playback rate that minimizes *its* resampling cost, and any conversion it needs is measured separately from synthesis. Fairness here is the same principle as the identical corpus — if one engine pays for work another never does, the two RTF numbers are not measuring the same thing. See [Sample rate](#sample-rate-a-per-engine-decision-not-a-global-constant) above.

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

   If the engine's native rate is not the chain's, resample inside `pull_frame` so the conversion is charged to this backend, and declare the rate it wants alongside its measured numbers (see the sample-rate section). Report synthesis cycles and resampling cycles separately.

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