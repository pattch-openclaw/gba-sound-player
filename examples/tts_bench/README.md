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

## Sample rate

This crate synthesizes audio in real time — it decodes no codec, so there is no encoded stream whose rate constrains the chain. The playback rate is a free variable, and it belongs to whichever TTS engine is being measured.

**The default is a starting point, not a recommendation.** `src/lib.rs` declares 16,384 Hz so the scaffold has *some* working geometry to build and boot with; it is a sanity-check fallback until an engine is integrated. Nothing here claims that rate is sane for TTS on this hardware, and each engine should be configured at whatever rate suits it once measured.

### Why the rate is per-engine

The question this crate answers is whether an engine can synthesize fast enough to keep a playback buffer fed. Sample rate is one of the knobs available to fit that compute budget — but whether it *is* a knob, and where it should sit, depends entirely on the engine. So:

1. **Configure the rate per engine**, at whatever value that engine's measurements point to.
2. **Report any rate-conversion work separately** from synthesis cost, so an RTF figure can be read as "synthesis only" or "synthesis + conversion".

### Playing at a rate the engine does not use

An engine whose native rate differs from the chain's has more than one way to bridge the gap, and resampling is only one of them:

| mechanism | cost | effect |
|---|---|---|
| **Resample** to the chain's rate | cycles per output sample (~8–20 for linear interpolation) | pitch/tempo preserved; bandwidth limited by the chain's Nyquist |
| **Play at the wrong rate** — push frames unchanged | none | audio runs fast or slow by the ratio of the two rates |
| **Move the chain's rate** toward the engine's | none in the audio path | no conversion at all |

The middle option is a real tradeoff, not a mistake: if the two rates are close, the pitch/tempo error is small enough to ignore and it costs nothing. Pushing 22,050 Hz frames through a 16,384 Hz chain runs ~34% fast (about half a semitone), which would be unacceptable — but a fraction of a percent is inaudible.

### Worked example: glottis-tts at `ticks_per_sample = 761`

Glottis synthesizes at **22,050 Hz** natively. Rather than convert, the chain can simply be programmed near that rate:

| timer0 reload | playback rate | error vs 22,050 |
|---|---|---|
| 760 (what `agb` picks) | 22,075.284 Hz | +0.115% (+2.0 cents) |
| **761** | **22,046.276 Hz** | **−0.017%** (−0.3 cents) |

Both are inaudible; 761 is the closer of the two. This needs no resampling and no rate mismatch — it is the third row of the table above, chosen over the other two.

### What a non-power-of-two rate does and does not cost

- **It does not drift.** Timer0's overflow amount is a plain 16-bit register; at `tps = 761` every sample period is *exactly* 761 CPU cycles, so sample *N* always begins at cycle *N*×761. The rate quantizes (22,046.276 Hz rather than 22,050) and holds there for the whole track.
- **It does cost the UI clock.** `gba-playback`'s `nodiv::seconds_at` is a *shift* (`pos >> RATE_LOG2`), exact only when the rate is a power of two. At 761 ticks/sample there is no such shift, so samples→seconds needs a reciprocal multiply instead — the `bar_recip` pattern. Measured over ~700 s of audio at this rate that reciprocal can lag the true floor by **1 second**; a rounding term on the bake-time constant removes it.

### The chain this scaffold builds at today

No engine is integrated, so the default arm is the placeholder above:

| Parameter | Value | Notes |
|-----------|-------|-------|
| ticks_per_sample | 1,024 | **declared** (`backend_stub::StubClock`) — timer0's reload is the primitive |
| Playback rate | 16,384 Hz | derived: 16,777,216 / 1,024 (exact) |
| chunk_samples | 512 | declared per backend; 31.25 ms period (524,288 cycles) |
| dma_words | 128 | derived: chunk_samples / 4 |

`src/lib.rs`'s `rate` module is **tps-first** (#304): each backend declares `ticks_per_sample` through the `Clock` trait, and every other figure — rate (as a milli-Hz rational), period, DMA words, the power-of-two test for `nodiv`'s shift clock — is derived from that declaration and pinned with `const _: () = assert!`, so a declaration whose arithmetic does not hold is a compile error rather than a measurement artifact.

**The clock is a per-backend selection.** The selected backend's `Clock` impl is re-exported at crate level (`SelectedClock`, `ticks_per_sample()`, `rate_hz_x1000()`, …), so the ROM reads one set of figures regardless of which engine is linked. The stub declares `tps = 1,024` (16,384 Hz, power-of-two — the shift clock is exact); glottis declares **`tps = 761`** (22,046.275 Hz, −181 ppm against its native 22,050 Hz — the worked example above, now expressible as a declaration rather than a build failure). A non-power-of-two clock reports `rate_log2() == None`: there is no shift for `nodiv::seconds_at`, and a consumer must bring its own reciprocal (`bar_recip`) — the bounded ~1 s UI-timing cost documented in `rate`'s docs.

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
    moby-dick.txt         # source: the complete novel (1.2 MB), for cutting excerpts
    moby-dick-stub.txt    # THE CORPUS OF RECORD: ch.1 first two paragraphs
```

The checksum is **not** a local module — see Dependencies below.

## The benchmark corpus

Every engine is measured on the same text, so their RTF figures are comparable:

| File | Role |
|---|---|
| [`assets/moby-dick-stub.txt`](assets/moby-dick-stub.txt) | **The canonical benchmark text** — first two paragraphs of chapter 1. 266 words, ~90–105 s of speech. |
| [`assets/moby-dick.txt`](assets/moby-dick.txt) | The source: the complete novel, for cutting a different or longer excerpt. Not benchmarked directly. |

The excerpt is public-domain prose with real rhythm and word-length distribution, and
it contains non-ASCII punctuation (em dash U+2014, curly apostrophe U+2019) — so it
exercises an engine's text front-end and not only its synthesis loop. See
[`assets/README.md`](assets/README.md) for the full rationale.

**Changing that file invalidates every number this crate has reported.**

Today `src/main.rs` synthesizes a short smoke string (`"Hello, world! This is a test."`)
to prove the seam runs, and links the corpus in without measuring it. Turning the
corpus into an actual measurement needs a bake step that normalizes it and pins its
checksum — described in [`assets/README.md`](assets/README.md) and in the `CORPUS`
docs in `src/main.rs`.

## Makefile targets

```makefile
tts-bench-rom    # build + agb-gbafix the ROM
tts-bench        # run headless in mGBA, write log, grep for PASS
tts-test         # host witness suite (correctness pins)
```

`make tts-bench` judges by the log's `[tts-bench] PASS` line, never by the exit status — the ROM loops
forever and mGBA kills it on timeout.

## Dependencies

- **`gba-playback`** (`../../crates/gba-playback`): the playback data path, and the source of this crate's FNV-1a 64 checksum. Platform-free `no_std`, so it builds for both the host gate and the ROM.
- **`agb` 0.25.0**: GBA target only (ROM entry, timers, println). Host tests don't link it.
- **`gba-audio-hw`** (`../../crates/gba-audio-hw`): arm-only sound-hardware bootstrap — the register map, `enable_sound`, the DMA re-arm, timer-chain arming, and `CycleCounter`. Gated to arm for the same reason as `agb`.

### Why the checksum is reused rather than local

An earlier draft carried its own FNV-1a 64 module. It was a near-copy of `gba-playback`'s, but with a **different offset basis** (`0xcbf29ce484222325` against `0xCBF4_3CE9_5DE6_84B7`). Both were internally consistent, so both sets of tests passed — but the two hashes never meet, which defeats the purpose of a pin: two implementations of "the same" hash cannot be compared.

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

3. **Identical corpus**: All backends synthesize `assets/moby-dick-stub.txt`. Same input → comparable output.

4. **Same build profile**: `opt-level = 3`, `lto = "fat"` for all backends. No engine gets a faster build than another.

5. **Makefile integration**: `TTS_BACKEND=glottis make tts-bench-rom` builds with the glottis feature; default is `stub`.

6. **A rate that does not handicap anyone**: each backend declares the playback rate that minimizes *its* conversion cost, and any conversion it needs is measured separately from synthesis. Fairness here is the same principle as the identical corpus — if one engine pays for work another never does, the two RTF numbers are not measuring the same thing. See [Sample rate](#sample-rate) above.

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

## Known gaps — must close before a first measurement

This scaffold builds, boots and passes its gates, but two structural gaps remain before it can produce
a trustworthy number. Each is tracked as an issue.

**Issue #302 (streaming seam) landed 2026-12-25.** The `TtsSource` trait now uses the A1 streaming
shape (`feed` + `pull_frame` + `is_finished`), the ROM harness drives it through a `RingFeed` with
flow control, and the host witness validates output against an FNV-1a pin. See:
- [`DESIGN-302-STREAMING-SEAM.md`](DESIGN-302-STREAMING-SEAM.md): design decisions and rationale
- [`LADDER-302-IMPLEMENTATION.md`](LADDER-302-IMPLEMENTATION.md): four-commit implementation plan
- [`RESEARCH-STREAMING-SHAPE.md`](RESEARCH-STREAMING-SHAPE.md): research findings from MBROLA,
  Mimbrola and glottis-tts that informed the design

| Issue | Gap | Status |
|---|---|---|
| ~~[#302](https://github.com/pattch-openclaw/gba-sound-player/issues/302)~~ | ~~The seam is **batch-shaped**; the measurement is streaming.~~ | ✅ **Landed** (commits `07cd2f1`, `3eb863a`, `e69f5c0`) |
| ~~[#303](https://github.com/pattch-openclaw/gba-sound-player/issues/303)~~ | ~~`main.rs` instantiates `StubSource` unconditionally; the backend feature system is a comment. A `TTS_BACKEND=<engine>` build would link the engine, run the stub, and print `PASS`.~~ | ✅ **Landed** — exactly one `backend-*` feature must be selected (none = `compile_error!`, two engines = `compile_error!`), and every log's first line and verdict name the active backend (`backend: stub` / `backend=stub`). The `CORPUS` loose end is deferred to the baking step below. |
| ~~[#304](https://github.com/pattch-openclaw/gba-sound-player/issues/304)~~ | ~~The `rate` module derives rate→tps and pins to power-of-two divisors of 2²⁴, so a per-engine rate is a build failure — and there is no per-backend clock selection.~~ | ✅ **Landed** — `rate` is tps-first (each backend declares `ticks_per_sample` via the `Clock` trait; rate/period/DMA figures derive from it), the clock is a per-feature selection re-exported at crate level, and glottis's worked example (`tps = 761` → 22,046.275 Hz, −181 ppm) is now a compiling declaration with its figures pinned by `const` asserts. |

**The whole-sentence RTF measurement (PR #318, commit `cd65404`) — reported, not trusted**: a
`CycleCounter` around the drain prints `1561261485 cycles / 16384 samples = 125.219x real time`. That
is ≈93 s for one sentence against the host's ~3 ms — a 30,000x gap too large to be a DSP figure, and
pointing instead at allocation pressure on target (the bridge's output `Vec` grows to ~96 KB through
agb's block allocator; the step-2 pool is not the global allocator). **The recommended next step is an
allocation/counter investigation before #319's flowing path and before step 6's harness** — see
[`LADDER-GLOTTIS-INTEGRATION.md`](LADDER-GLOTTIS-INTEGRATION.md) → "The whole-sentence RTF
measurement". Do not treat "glottis is too slow for GBA" as a verdict until it is settled.

**Audible milestone and the flowing-path finding (2026-12-26, PR #318 / issue #319)**: the first
on-hardware run of the glottis arm produced **recognizable synthesized speech** — "Hello" comes
through clearly on mGBA. Three bugs surfaced by that run were fixed in #318 (chain never torn down →
looping garbled noise; signal witness ate the ring → truncated output; hand-rolled conversion → now
`convert_frame`). What remains is structural: the scaffold *synthesizes into a ring, then plays the
ring* rather than flowing, and glottis's ~9,474-sample lead-in fills most of a 16 KiB ring, so only
~0.3 s of speech reaches the speaker even though the engine synthesized the whole sentence (47,868
samples, ~1.1 s). The compute is **not** all spent on one word — playing more of it needs a flowing
producer/consumer (issue #319), which step 5's decode proof and step 6's cycle harness both want
anyway. See [`LADDER-GLOTTIS-INTEGRATION.md`](LADDER-GLOTTIS-INTEGRATION.md) → "Audible findings from
hardware" for how this reshapes steps 5–6.

**Ladder step 4 (corpus bake + on-target pin check) landed**: `scripts/tts_corpus_bake.py` bakes the tracked `assets/moby-dick-stub.txt` into a generated, gitignored `src/corpus.rs` carrying the text, its byte length, and its FNV-1a 64 pin (`FNV_TEXT`); both TTS targets bake it first (`make tts-corpus`, with `--check` as the tripwire), the ROM links the module, and it verifies the pin *before* synthesizing — a mismatch fails by name (`FAIL corpus pin`) rather than silently falling back. The smoke test still synthesizes `SMOKE_TEXT`; whether the *measurement* runs on the full corpus or a fixed excerpt is step 6's decision.

**Ladder step 2 (front-end memory) landed**: `src/split.rs` splits text into sentences at punctuation *and* a hard **60-word cap** (`MAX_WORDS_PER_SENTENCE`, the declared tuning constant — ~65 KB of front-end peak at the measured ~1 KB/word slope, per [`DESIGN-304-FRONTEND-MEMORY.md`](DESIGN-304-FRONTEND-MEMORY.md) §1.1/§4), and `src/pool.rs` is a fixed 96 KiB bump pool over a static EWRAM region sized to the cap with ~50% margin, exhaustion returning null (the bridge turns it into a named `TtsError`, never a panic). Both are host-tested (splitter boundaries incl. run-on sentences and mid-word safety; pool contiguity, reset, realloc, and a 60-word workload fitting); the ROM builds on both arms unchanged. The pool is not yet *wired* to glottis — that is step 3's bridge, which supplies the `GlobalAlloc` and resets the pool between sentences.

## Next steps (after the above)

Sequenced into PRs by [`LADDER-GLOTTIS-INTEGRATION.md`](LADDER-GLOTTIS-INTEGRATION.md): vendor + thumbv4t build assessment → allocator story → `GlottisSource` bridge + host pins → corpus bake + on-target pin check → ROM decode proof → cycle harness + first RTF → mGBA timing fidelity check. The list below is the same work in README order; the ladder adds the gates and the go/no-go shape.

1. Vendor glottis-tts, attempt a thumbv4t build, document any patches in `PATCHES.md`
2. Bake `assets/moby-dick-stub.txt` into a generated module with an FNV pin, and check that pin on target before synthesizing
3. Implement the real `TtsSource` backend over glottis
4. Wire up the cycle harness in `main.rs`
5. Run on mGBA and document the verdict and baseline numbers
6. Add additional backends (MBROLA, Klatt, etc.) for comparison