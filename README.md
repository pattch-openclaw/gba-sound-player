# gba-sound-player

A Rust-based Game Boy Advance audio project. Its product is **the album player**:
a GBA ROM that plays one album — baked from a folder of audio files and a cover
image by one command — with real-time on-cartridge decoding, a track list, a
progress bar, album art, and something that moves with the music. It ships on
**ULI2** (a lossy codec tuned for the GBA, 32,768 Hz) with **FLAC** as a
supported lossless choice, and both behind the same surface.

## For users: make an album ROM

```sh
make album-generate-interactive    # point it at a folder of audio + a cover
# or
make album-generate                # with an album.toml you wrote
```

The guide is [`album-generator/ALBUM-BAKE.md`](album-generator/ALBUM-BAKE.md).
Everything the bake accepts, refuses, and derives is written down there and in
[`ALBUM-PLAYER.md`](ALBUM-PLAYER.md) §9; the tool is a *verdict*, not a
converter — bad input is refused by name.

Setting up the toolchain (root-free, no sudo, no container): run
`.agents/skills/gba-build-and-test/scripts/setup-native-toolchain.sh`, then
`. .agents/env.sh && make toolchain-check`. The full guide, the pinned versions,
and the measured gotchas are in
[`.agents/skills/gba-build-and-test/SKILL.md`](.agents/skills/gba-build-and-test/SKILL.md);
for agents, [`AGENTS.md`](AGENTS.md) is the working document.

## Goals

1. **Audio fidelity.** Push the GBA APU: PSG square/noise/wavetable up to
   high-quality PCM sample playback driven by a custom software mixer. The
   album player's fidelity is the codec tracks' witnessed best, on real
   hardware, with zero underruns.
2. **Reusability.** The codecs, the playback data path, and the art/viz
   machinery are each a `no_std` crate designed to stand alone:
   `flac-lite` (bit-exact against `flac -d`), `uli-lite` / `uli-lite-gba`
   (the product codec's checked oracle and its ARM path), `gba-playback`
   (the ring/feeder), `gba-art`, `gba-viz`, `gba-scene`.
3. **Instrument input.** Real-time instrument input (MIDI or equivalent) so a
   ROM can be a playable instrument, not just a playback device. Open goal.
4. **Compressed audio (codecs).** Each codec is a separate track with its own
   entry point, plan of record, and gates — none of them a repository-wide
   spec:

   | Track | Entry point | Status |
   |---|---|---|
   | **ULI2** | **[ULI2.md](ULI2.md)** (decision record, gates, measured facts) · [crates/uli-lite/PLAN-OF-RECORD.md](crates/uli-lite/PLAN-OF-RECORD.md) | **the product codec.** Real time on the GBA: an album costs 86.27 % of one audio period at the worst frame (74.27 % decoding) with no starved frames, measured over 16,553. At ~102 kbit/s a 32 MiB cart holds ~43 minutes — ~3.5× what FLAC fits on the same card. The in-repo encoder (`crates/uli-enc`) is byte-exact to the recorded oracle; the album app switched to ULI2 as its default backend on 2026-12-07 (W3.5), witnessed on two GBA units. |
   | **FLAC** | **[FLAC.md](FLAC.md)** | the lossless library: **done and accepted**. `no_std`, zero-dependency, bit-exact against `flac -d`, real audio at 16,384 Hz on two GBA units with zero underruns. Detail in **[flac-docs/](flac-docs/)**. |

## Memory Sensitivity: Critical for TTS/Audiobook Development

**The GBA has extremely tight memory constraints that must be respected when implementing TTS features.**

### Album Player Baseline (Measured)

The album player deliberately places **~25.5 KiB in IWRAM** through explicit `#[link_section = ".iwram"]` attributes for performance-critical code and data:
- Hot decode paths (ULI2/FLAC lookup tables)
- Performance-critical functions (bit-readers, sample generation)
- Optional feature-gated placements for tuning

This leaves only **~6.2 KiB for the stack**, which is carefully budgeted:
- Main frame: 4,312 bytes
- Decode descent: 1,416 bytes  
- IRQ amplification: ~200 bytes
- Unsampling band: 68 bytes
- Hardware budget: ~360 bytes
- **Total worst-case**: ~6,456 bytes (enforced by memory gates)

### TTS Implementation Constraints

When implementing TTS as a hook into the album player:

1. **Never assume implicit IWRAM placement** - Only compiler runtime (~556 bytes) ends up in .iwram by default
2. **Explicitly declare IWRAM needs** - Use `#[unsafe(link_section = ".iwram")]` for hot paths that benefit from zero-wait-state execution
3. **Budget stack usage carefully** - With ~6 KiB available, every byte counts; avoid large stack arrays like `[0i16; 512]` (1 KiB each!)
4. **Add memory gates** - Enforce IWRAM/EWRAM budgets at build time to catch regressions early
5. **Measure placement effectiveness** - See `examples/tts_bench/findings/FINDINGS-IWRAM-PLACEMENT.md`: some optimizations show zero benefit from IWRAM placement because they're arithmetic-bound, not memory-bound

### Current TTS Bench Status

**Comprehensive profiling has definitively shown:**
- ✅ Stack space is sufficient (5.2 KiB available, using <1 KiB)
- ✅ EWRAM/heap allocations work correctly
- ❌ Crash occurs during `backend.pull_frame()` with address F8F4F8F4 (garbage/uninitialized memory)
- ⚠️ 26.2 KiB gap between .iwram end and SP is baseline environment (BIOS + agb runtime), not our problem

**Root cause**: Bug in backend/renderer initialization or execution, NOT a memory placement issue.

### Key Lessons Learned

1. **The glottis lesson**: Placing DSP functions in IWRAM showed ZERO improvement because the cost is arithmetic-bound, not memory-bound. Don't assume placement helps - measure it!
2. **Stack vs heap**: Large buffers should be heap-allocated (EWRAM), not stack-allocated. The album player uses this pattern successfully.
3. **Memory gates are essential**: Build-time checks prevent regressions and catch violations before runtime crashes.
4. **Profile first, optimize second**: Understand where the actual bottleneck is before trying to fix it with memory placement changes.

### For Future TTS Work

See `examples/tts_bench/TTS_PLAN.md` §"Memory Sensitivity: Critical Constraint" and `AGENTS.md` §"Memory Sensitivity: TTS/Audiobook Player" for full context on working within these constraints.
   | **Opus** | [`examples/opus_spike/README.md`](examples/opus_spike/README.md) | **closed: the answer is no.** Patched `opus-rs` misses the packet budget by 8.4×–49× on ARM7TDMI. Kept as a measuring stick. |
   | **Stock ULC** | *(git history: `ULC.md`, deleted 2026-12-16)* | a `no_std` pure-Rust decoder for the public ULC codec was scoped (2026-11-13) and **never planned**. Nothing here derives from it; ULI2 is its own format. |

   The FLAC documents use "the product" in the **FLAC** sense (the
   `product-play.gba` image and its asset). Read that as track-local: the
   repo's product-codec choice is recorded in **[ULI2.md](ULI2.md)**.

5. **Upstream higher sample rates.** Support for higher rates (65 kHz+) in the
   upstream `agb` library. Open goal.
6. **Audio books (TTS on GBA).** Generalize the album player to support long-form
   text content (40+ hour audiobooks) via real-time text-to-speech synthesis instead
   of pre-baked audio. This would store book text in ROM and synthesize speech on-the-fly,
   with word-level highlighting synchronized to playback. **Status: planning phase** —
   see [`AUDIOBOOK-PLAYER.md`](AUDIOBOOK-PLAYER.md) for the full plan. The blocking question
   is TTS engine selection (§0 of that document): we need a Rust-compatible engine that can
   run in real time on ARM7TDMI. Research into candidates (including porting C-based engines
   like SanoTTS) must complete before implementation begins.

## The map: two pipelines, one driver

The album application is built from **two independent inputs** which meet in
**one driver** and are assembled into **one binary blob** — so the first
question about any album behaviour is which of the two it belongs to.

```
  AUDIO    album.toml ────────► album_prep.py ──► gafp_pack.py ───┐
           (the album)          codec-blind       the codec       │  GAFP bytes
                                PCM · tags ·      frames ·        │
                                ASCII fold        profile · pin   │
                                                                  │
  LAYOUT   layout_spec.toml ──► album-layout-gen ─────────────────┤
           (the app)            inside album_bake.py,             │
           + tracked .ttf       reads no audio at all             │
                                                                  ▼
                                              album_bake.py — the single driver
                                              resolves · checks · bundles
                                                                  │
                                         ┌────────────────────────┘
                                         ▼
                assets/albm1.bin         ALBM1 = header ‖ track table ‖ string pool ‖ asset bytes
                src/assets.rs            generated: the pin table + include_bytes!("albm1.bin")
                src/layout.rs            generated: the selected variant's geometry
                                         │
                                         ▼  make album-rom
                                  album-player.gba
```

| | `examples/album_player/album.toml` | `examples/album_player/layout_spec.toml` |
|---|---|---|
| owns | **the album** — what is recorded: tracks, backend, clock, art, viz | **the app** — how it is drawn: variants, bands, elements, items, palettes |
| the clock | `[out] clock` names a profile per codec (`SAMPLE-RATE.md`) | nothing — a variant states no rate |
| refuses | an unknown clock, an unmeasured pairing, `[out] rate_hz` | an OBJ/pool term past what the geometry implies |

**Which file answers your question:** anything about timing, the seam, or the
manifest → `ALBUM-PLAYER.md` §4; anything about panes, focus, buttons, scenes →
`ALBUM-UI.md`; a codec's format, gates, numbers → its entry point above; the
bake tool's behaviour → `album-generator/ALBUM-BAKE.md`; what is tracked vs
generated → `.gitignore`, each rule with its reason.

## Architecture, in one paragraph

The application plays an album through either FLAC or ULI2 and is coupled to
neither: one `PcmSource` seam, one application manifest (`ALBM1`), one feeder
(`crates/gba-playback`'s `RingFeed` — the ring, chunk classification, 8-bit
convert, DMA/timer/IRQ discipline). Below the seam sit the codecs; above it,
the UI: a band stack the scenes swap into (`layout_spec.toml` → generated
`layout.rs`), chrome presented from an OBJ range by DMA3 at VBlank, and a
paint budget that lets one main-loop pass carry a decode frame *or* a paint,
never both. Every timing number is derived from the clock profile the album
declares (a codec never supplies a clock — `SAMPLE-RATE.md`). The authority for
each layer: `ALBUM-PLAYER.md` (the application), `ALBUM-UI.md` (the interaction
spec), `PLAN-OF-RECORD.md` / `ULI2.md` (the codec). The target is the
checked-in `targets/thumbv4t-gba.json` (the built-in triple with
`frame-pointer: may-omit` — a measured lever, `targets/README.md`).

## Codecs, at a glance

| | ULI2 (product) | FLAC (supported) |
|---|---|---|
| lossy / lossless | lossy — ~102 kbit/s, 32,768 Hz stereo, hop 512 | lossless — `GAFP` at 16,384 Hz |
| decode on target | `crates/uli-lite-gba` (`GbaDecoder`), five hand-written ARM kernels in `.iwram`, closed-world reader; `uli-lite` stays the checked oracle | `crates/flac-lite` + the ARM `rice-arm` kernel in `.iwram` (`crates/flac-lite-gba`) |
| encoder | `crates/uli-enc` (in-repo, byte-exact to the recorded oracle), driven by `scripts/uli_prep.py` | libFLAC 1.5.0 via `scripts/gafp_pack.py` |
| the clock | `c32768` — its default, declared per codec in the album config | `c16384` — same |
| what it costs (with the full UI) | producer frame 236,544 c = **90.2 %** of the 262,144-c period (4.8 points under the 95 % rule), zero underflows, both GBA units | a 2,048-sample decode frame spans ~3.7 periods; real music runs at 23.7 % decode / 32.2 % total work on silicon, so the arm's constraint is uninterruptibility, not headroom (`ALBUM-PLAYER.md` §10.2) |

Never link both decoders in a shipping ROM: use mutually exclusive features.

## Build and test

The Make surface is large because every claim is a gate. `make help` lists it;
`AGENTS.md` keeps the verified-gates table (what each gate proves, what it
prints, when it was last measured) and the gotchas. The short version:

```sh
make toolchain-check      # the pinned toolchain is present
make check                # every workspace is rustfmt-clean
make album-generate-check # the generator's self-test, end to end (~16 s warm)
make album-test           # the product ROM: boot, play, pause, skip, scenes,
                          # verdict — at the product triple (ULI2 default)
make album-test BACKEND=flac   # the same gate on the FLAC arm
make uli-test uli-accept ULI_ACCEPT_ONLY=fast   # the codec's host gates
```

Host gates run from a gate-neutral cwd (`/tmp/gba-sound-player-host-gate`)
because cargo merges the root `.cargo/config.toml` upward — the Makefile
already does this; copy the shape for new gates. A gate ROM ends on its
verdict and its exit status is the verdict; the *listener's* ROM does not end
(`[play] at_end`, `ALBUM-UI.md` §7.5).

Two build-state facts that surprise people: `make album-pack-check` needs
`make album-bake` first on a fresh clone (the pack gate compiles generated
files the bake writes), and two bakes share one set of generated files — never
run two album targets at once (`AGENTS.md` gotcha 12/14).

## Layout

- `crates/` — the reusable libraries (codecs, feeder, art, viz, scene).
- `examples/album_player/` — the application: the ROM (`album-play`), the UI,
  the seam, the bake's Rust-side readers. Its configs are the tracked album
  fixtures.
- `examples/album_probe/`, `examples/uli_bench/`, `examples/uli_player/`,
  `examples/flac_spike/`, `examples/opus_spike/` — instruments and spikes:
  measurement vehicles and witnesses, never gate inputs, never product
  dependencies (the `ctor-probe` rule).
- `scripts/` — the bake and its tools (`album_bake.py`, `gafp_pack.py`,
  `uli_prep.py`, the generators).
- `album-generator/` — the user-facing generator and its guide.
- `assets/` — tracked reference media (the master, the fixture cover, fonts,
  sprites, palettes, backgrounds). Per-album assets are build output.
- `targets/` — the checked-in target spec.

## References

- <https://doc.rust-lang.org/nightly/rustc/platform-support/armv4t-none-eabi.html> — `thumbv4t-none-eabi` is Tier 3, `#![no_std]` (`core` + `alloc` only, no prebuilt std)
- <https://gbadev.net/> — GBA hardware reference
- <https://gbadev.net/gbadoc/audio/registers.html> — GBA audio hardware registers reference
- <https://github.com/agbrs/agb> — the `agb` Rust library this project builds on
- [RFC 9639](https://www.rfc-editor.org/rfc/rfc9639.html) — the FLAC format specification the decoder is written against
- <https://jsgroth.dev/blog/posts/gba-audio/> — detailed GBA audio hardware analysis (mixing, DMA, timers)

## Licence

Copyright (c) 2026 Samuel Sampson.

This project is **MIT licensed** (open source) — see [`LICENSE`](LICENSE). The
hand-authored **assets** under `assets/` (the reference audio, the fixture
cover, the pixel art, the palettes) are **not** MIT: source-available under
[`LICENSE-ASSETS.md`](LICENSE-ASSETS.md) (CC BY-NC-SA 4.0), and the author
retains sole ownership of them. Third-party components keep their own licences
— [`NOTICE.md`](NOTICE.md): `agb` (MPL-2.0), the vendored `opus-rs`
(BSD-3-Clause), the OFL font cuts. The `uli-*` crates are first-party code
covered by the root MIT licence.
