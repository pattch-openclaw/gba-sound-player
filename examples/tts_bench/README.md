# tts_bench — TTS feasibility measurement vehicle

The measurement scaffold for TTS-on-GBA. It answers one question:

> Can a TTS engine synthesize speech fast enough to keep a playback buffer fed, in real time, on the GBA's 16.78 MHz ARM7TDMI CPU?

**This is a concept document.** For the plan of record — what's landed, what's open, and the threads of work — see [`TTS_PLAN.md`](TTS_PLAN.md).

## What this crate is

A ROM that synthesizes text through a TTS engine and plays it through the GBA's sound hardware. It measures:

1. **Real-time factor (RTF)**: cycles to synthesize / (samples × `ticks_per_sample`). Target: RTF ≤ 1.0.
2. **Memory footprint**: EWRAM and IWRAM usage via `size -A` on the linked ROM.
3. **ROM footprint**: code + tables + corpus size.
4. **Audio quality**: subjective assessment via mGBA audio output (intelligible speech).

The scaffold reuses the repo's measurement discipline: IRQ-off cycle windows, division-free stats folds, FNV-1a output pins, and a host witness suite that proves correctness before any timing claim.

## What gets measured

Once an engine is integrated, this ROM measures:

- **Synthesis cost**: cycles per sample, split into front-end (text → phones) and DSP (phones → samples)
- **Playback flow**: whether the ring stays fed while synthesis runs concurrently
- **Memory profile**: peak heap usage per sentence, EWRAM/IWRAM placement of hot state
- **Determinism**: the same text produces byte-identical output on host and target

## Crate structure

```
examples/tts_bench/
  TTS_PLAN.md             # the plan of record: what's landed, what's open, the threads of work
  DESIGNS.md              # design decisions and research findings, by concept (§1–§9)
  PATCHES.md              # vendored code deviations (glottis-tts)
  src/
    lib.rs                # no_std library: rate derivation, seam re-export, stats
    main.rs               # ROM entry: cycle harness + verdict
    probe.rs              # TtsSource trait + stub implementation
    backend_glottis.rs    # the glottis bridge (streaming seam over glottis)
    backend_stub.rs       # the stub backend (placeholder)
    split.rs              # sentence splitting with a hard word-count cap
    pool.rs               # fixed bump pool for front-end allocations
    stats.rs              # division-free min/max/sum fold
    corpus.rs             # generated: the benchmark text + FNV pin (gitignored)
  tests/
    tts_witness.rs        # host witness: correctness pins
  assets/
    moby-dick.txt         # source: the complete novel, for cutting excerpts
    moby-dick-stub.txt    # THE CORPUS OF RECORD: ch.1 first two paragraphs
  vendor/
    glottis-tts/          # vendored engine (pinned commit, see PATCHES.md)
  findings/               # investigation outcomes and measurement ladders
```

## Documents

| Document | What it is |
|---|---|
| [`TTS_PLAN.md`](TTS_PLAN.md) | **The plan of record.** Current state, the three tracks of work, decision criteria, immediate next steps. Start here. |
| [`SAMPLE_LEVEL_STREAMING_SPEC.md`](SAMPLE_LEVEL_STREAMING_SPEC.md) | **Sample-level streaming engine specification.** Requirements, architecture, API design, acceptance criteria, implementation phases for true concurrent TTS synthesis. |
| [`DESIGNS.md`](DESIGNS.md) | **Design decisions and research findings**, one section per concept: the streaming seam (§1), per-backend clocks (§2), backend selection (§3), front-end memory (§4), IWRAM/EWRAM placement (§5), engine research (§6), measurement discipline (§7), the corpus (§8), voice configuration system (§9), concurrent playback architecture (§10), and what landed where (§11). |
| [`PATCHES.md`](PATCHES.md) | Every deviation from vendored upstream sources, with the reason. Re-vendoring is a diff against the recorded SHA. |
| [`findings/`](findings/) | Investigation outcomes, one file per question: the allocator investigation, the FP/memory-profile analysis, the profiling ladder ([`LADDER-PROFILING-MEASUREMENT.md`](findings/LADDER-PROFILING-MEASUREMENT.md)) and its steps 1–2, 4, 5 and 6, plus [`FINDINGS-OUTPUT-BUFFER-BOUND.md`](findings/FINDINGS-OUTPUT-BUFFER-BOUND.md) — the memory bound that caps sentence length at ~8–9 words and is not the declared cap of 60, and [`FINDINGS-SAM-MEASUREMENT.md`](findings/FINDINGS-SAM-MEASUREMENT.md) — SAM's measured performance on GBA hardware. |

The organizing principles: all TTS docs live in this directory; findings and results go in `findings/`; there is exactly one plan of record; this README is a concept document, not a planning one.

## Makefile targets

```makefile
tts-corpus       # bake the corpus into src/corpus.rs (with --check as a tripwire)
tts-bench-rom    # build + agb-gbafix the ROM
tts-bench        # run headless in mGBA, write log, grep for PASS
tts-test         # host witness suite (correctness pins)
```

`make tts-bench` judges by the log's `[tts-bench] PASS` line, never by the exit status — the ROM loops forever and mGBA kills it on timeout.

## Backend selection

The active backend is chosen at build time via Cargo features. Exactly one must be on:

```sh
make tts-bench-rom                      # default: stub (no real engine)
make tts-bench-rom TTS_BACKEND=glottis  # the glottis arm
```

The ROM prints `backend: <name>` in its first log line, so "which engine produced this number" is answerable from the log alone.

## Sample rate

This crate synthesizes audio in real time — it decodes no codec, so there is no encoded stream whose rate constrains the chain. The playback rate is a free variable, and it belongs to whichever TTS engine is being measured.

**The default is a starting point, not a recommendation.** `src/lib.rs` declares 16,384 Hz so the scaffold has *some* working geometry to build and boot with; it is a sanity-check fallback until an engine is integrated. Each engine should be configured at whatever rate suits it once measured.

### The clock is per-backend

Each backend declares its own clock through the `Clock` trait (`TICKS_PER_SAMPLE`, `CHUNK_SAMPLES`). The crate re-exports the selected backend's figures under stable names (`ticks_per_sample()`, `rate_hz_x1000()`, …), so the ROM reads one set of figures regardless of which engine is linked.

**Worked example**: glottis synthesizes at 22,050 Hz natively. Rather than resample, the backend declares `tps = 761`, programming the chain to 22,046.276 Hz — within −0.3 cents of native, inaudible, with no conversion anywhere.

## The benchmark corpus

Every engine is measured on the same text, so their RTF figures are comparable:

| File | Role |
|---|---|
| [`assets/moby-dick-stub.txt`](assets/moby-dick-stub.txt) | **The canonical benchmark text** — first two paragraphs of chapter 1. 266 words, ~90–105 s of speech. |
| [`assets/moby-dick.txt`](assets/moby-dick.txt) | The source: the complete novel, for cutting a different or longer excerpt. Not benchmarked directly. |

The excerpt is public-domain prose with real rhythm and word-length distribution, and it contains non-ASCII punctuation (em dash U+2014, curly apostrophe U+2019) — so it exercises an engine's text front-end and not only its synthesis loop. See [`assets/README.md`](assets/README.md) for the full rationale.

**Changing that file invalidates every number this crate has reported.**

## Dependencies

- **`gba-playback`** (`../../crates/gba-playback`): the playback data path, and the source of this crate's FNV-1a 64 checksum.
- **`agb` 0.25.0**: GBA target only (ROM entry, timers, println). Host tests don't link it.
- **`gba-audio-hw`** (`../../crates/gba-audio-hw`): arm-only sound-hardware bootstrap — the register map, `enable_sound`, the DMA re-arm, timer-chain arming, and `CycleCounter`.
- **glottis-tts** (vendored at `vendor/glottis-tts/`): the formant synthesizer engine, pinned commit recorded in [`PATCHES.md`](PATCHES.md).

## Related documents

- [`TTS_PLAN.md`](TTS_PLAN.md): the plan of record — what's landed, what's open, the threads of work
- [`DESIGNS.md`](DESIGNS.md): design decisions and research findings, by concept
- [`PATCHES.md`](PATCHES.md): vendored code deviations (glottis-tts)
- [`findings/`](findings/): investigation outcomes and measurement ladders
- `../../AUDIOBOOK-PLAYER.md` §0: the audiobook player's TTS engine-selection question, which this crate measures
