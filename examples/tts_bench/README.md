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

## Sample rate plan

The chain runs at **16,384 Hz**, `ticks_per_sample = 1,024` — derived in `src/lib.rs`'s `rate` module, not stated as a literal.

| Parameter | Value | Notes |
|-----------|-------|-------|
| Playback rate | 16,384 Hz | the FLAC product clock |
| ticks_per_sample | 1,024 | derived: 16,777,216 / 16,384, exact |
| chunk_samples | 512 | 31.25 ms period (524,288 cycles) |
| dma_words | 128 | derived: chunk_samples / 4 |

**Why 16,384?** Two reasons, and the second is decisive:

1. `AUDIOBOOK-PLAYER.md` §9.3 lists the TTS candidates and recommends starting at 16 kHz ("proven feasible") — it is also the clock every cost figure in this repository is already priced at, so a TTS number measured here is comparable to the FLAC and ULI2 ones without a rescale.
2. **It divides the mixer clock exactly.** `2^24 % 16,384 == 0`, so timer0's reload lands on an integer and playback is exact.

### The rate rule, and why an earlier draft was wrong

An earlier draft of this crate used `ticks_per_sample = 761` (≈22,046 Hz) to sit near glottis's native 22,050 Hz. **That rate is not legal on this hardware.** The repo's rate rule (Q14/Q22, in `examples/album_player/src/clock_profiles.rs`) requires the rate to divide `MIXER_TICK_HZ = 2^24` exactly, because timer0's overflow amount is an integer: `2^24 % 761 == 210`, so no reload lands on 761 and every sample boundary drifts. The only legal rates are the powers of two dividing `2^24` — 8,192 / 16,384 / 32,768 Hz.

The draft's "−0.017% drift is inaudible" framing also had it backwards: a rate that cannot be expressed exactly does not drift *slightly*, it drifts continuously, and the error accumulates over the length of a track rather than cancelling.

`src/lib.rs`'s `rate` module carries `const _: () = assert!` pins for every one of these facts, so an illegal rate is a compile error rather than a measurement artifact.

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