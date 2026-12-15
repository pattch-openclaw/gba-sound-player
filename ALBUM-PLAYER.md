# ALBUM-PLAYER.md — the Album Player application

**Status (2026-12-08).** The album player is the project's product: a GBA ROM that plays one
album, baked from a folder of audio files and a cover by one command (`make album-generate`).
ULI2 is the default codec and FLAC a supported choice. **Where v1 stands is §17.1 (the checklist)
and §17.2 (what is deferred). This file is where the album player's work is tracked.** GitHub
issues hold only one-offs that fit no thread. History lives in git, not here.

How to read this file:

- §1–§4: what the product is and how it is built (requirements, architecture, the seam, the
  manifest, the transport).
- §5–§8: the screen (bands, scenes, layers, text, art, visualisation).
- §9: the bake tools and the album generator, including the RB-2 plan.
- §10: budgets, all measured.
- §11: the work ladder: what has landed, and what is next.
- §12–§16: reach items, gates, risks, open questions, non-goals.
- §17: definition of done, the v1 checklist and the deferred list.

**Companion files.** [`ALBUM-UI.md`](ALBUM-UI.md) is the interaction spec (panes, focus, the
input map, the UI ladder). It is developed in a separate work thread, and its rungs (`CHROME-OBJ`,
`CHROME-ART`, `PAUSED-SEEK`, `BADGE`, `VIZ`) are listed in §11 and §17.1 but scoped
there. [`album-generator/ALBUM-BAKE.md`](album-generator/ALBUM-BAKE.md) is the user guide for baking an
album. The codec tracks keep their own plans: [`ULI2.md`](ULI2.md) and
[`crates/uli-lite/PLAN-OF-RECORD.md`](crates/uli-lite/PLAN-OF-RECORD.md) for ULI2,
[`FLAC.md`](FLAC.md) for FLAC. [`SAMPLE-RATE.md`](SAMPLE-RATE.md) holds the clock rulings (Q22).

> **Scope: this file is the application, and nothing else.** It governs the `album_player`
> crate, its UI/viz/tooling modules, the `ALBM1` manifest the application owns, and the `album-*`
> Make targets. It reopens no codec decision: the codec tracks' rulings travel into this file only
> by citation. Where the app needs something a codec track owes, it gates on it rather than
> assuming it.
>
> **The one architectural law: the application plays an album through either FLAC or ULI2, and
> is coupled to neither.** The app sees one `PcmSource` trait (§4.2) and one application
> manifest (§4.3). No screen, layout constant, tool, asset format or ROM module above
> `src/backend/` may branch on which decoder is linked in, parse a codec's own container, or
> assume a codec container's fields exist.

Every number in this file is either transcribed from this repository with its source named,
arithmetic on such a number, or written as a question.

---

## 1. The product in one paragraph

One cartridge, one album. `make album-generate` (or `album-generator/generate.sh`) takes a
folder of audio files plus a cover image and produces a ≤ 32 MiB `.gba` that boots to a
"press Start" screen, plays the record start to finish, and lets you pause, skip, browse the track
list and watch something move with the music. The track title, elapsed and total time and a
progress bar are always on screen. Audio plays at the fidelity the codec tracks have witnessed on
real hardware, with zero underruns.

---

## 2. What this app stands on

| Thing | Where | What it gives the app |
|---|---|---|
| ULI2 decode and playback, 32,768 Hz | `crates/uli-lite`, `crates/uli-lite-gba`, `crates/uli-playback` | The default codec. U4 (real time), U5 (hardware playback) and U6 (memory) are met; the authority is [`ULI2.md`](ULI2.md) §Gates. In this app's image the worst producer frame is 89.8–90.2 % of the period (§10.2c) |
| FLAC decode, 16,384 Hz | `crates/flac-lite`, `crates/flac-lite-gba` | The supported lossless choice. Accepted (C1 + C2), bit-exact against `flac -d`, real audio on two GBA units |
| The feeder: ring, chunk classification, 8-bit convert, DMA/timer/IRQ discipline, `RingFeed::truncate()` | `crates/gba-playback` (`make playback-test`) | Pause, skip and track end are *states of this feeder*, not new machinery |
| Geometry: clock, chunk, ring, prefill, re-arm grace | `examples/album_player/src/geometry.rs`, `clock_profiles.rs` | Every timing number in §4 and §10. Per chain shape, derived from the declared clock (§4.2b) |
| Two codec containers, neither the application's | `GAFP` (`crates/flac-lite`), `ULA2` (`crates/uli-lite`) | The reason A1/A6/A10/A11 are answered by the application manifest, not a container (§4.3) |
| The refuse-at-pack-time pattern | `scripts/gafp_pack.py` (profile guard, `flac -d` differential, self-audit re-read) | The shape of `scripts/album_bake.py`: the bake tool is a *verdict*, not a converter |

### 2.1 This plan is self-contained

Nothing outside this repository is treated as an authority, a donor or a compatibility target. No
other project's code, assets, byte layouts or screenshots are cited as justification or imported.
The formats this file defines (`ALBM1`, `ART1`, `ALVZ1`), the control map, the art pipeline and the
reaction-data layout are designed here, from this hardware's constraints and this repository's
measurements. ffmpeg, numpy/scipy and the pinned Rust toolchain are ordinary external tools. The
codec tracks froze the same boundary on 2026-11-14 ("every artefact this project builds, tests or
ships lives in this repository"); this plan applies it one layer up.

### 2.2 Spike directories are not a foundation (ruled 2026-11-15)

`examples/flac_spike/` and `examples/e5_fetch/` are spikes and instruments: they exist to gather
information, and their Make entrypoints have been retired once already (`flac-docs/history.md`,
"Retired Make entrypoints"). **No album player module may `#[path]`-include, or depend on, anything
under a spike or instrument directory. What the app needs from one is lifted into general project
source first.**

| what the app needs | where it lives |
|---|---|
| `RingFeed`, `convert_frame`, `fold_bytes`, the FNV fold helpers | `crates/gba-playback` (lifted 2026-11-15) |
| the timer2→timer3 cycle `Counter`, `timed`, `calibrate` (§10's instrument) | still `examples/e5_fetch/src/timer.rs`, with private copies in `examples/uli_bench/`. Lifting it into a crate is open |

A lift is a measured change, not a rename: moving a file compiled into a shipped image changes that
image's bytes, so its consumers' gates are run together as the witness.

### 2.3 Per-album assets are build output; scaffolding assets are tracked (ruled 2026-11-15)

Two questions, in this order, decide where an asset lives:

| ask | if yes |
|---|---|
| **Does it belong to one album or one generated ROM** (would swapping the music change it)? | **Build output**: generated at build time, gitignored, removed by `make clean`, and pinned so a stale copy is loud (R11) |
| **Is it a fixture of a development instrument** (a `ctrl` arm, an iteration corpus, a format fixture, a probe's bytes, or the reference master)? | **Tracked**: those exact bytes are what a gate reads and what a quoted number refers to |

What is tracked for the album player: the test albums' configs (`examples/album_player/album.toml`
and `album_uli2.toml`, both `[album] fixture = true`), the reference master
`assets/sound/bioluminescent.wav` and the fixture cover `assets/images/bioluminescent.jpeg`.
What is generated and ignored: each track's `GAFP` blob or the `ULA2` stream, `ALBM1`, `ART1`,
`ALVZ1`, and the generated `src/assets.rs`, `layout.rs`, `glyphs.rs` (with sha256 pins). A user's
album, its derived config and its ROMs are never tracked (`album-generator/build/` is ignored; Q23).

Consequences this plan keeps:

1. **Nothing is hand-packed.** One tool, `scripts/album_bake.py`, goes from a config to the
   generated assets. There is never a second path from an album config to a `.gba`.
2. **Reproducibility means "two builds match"**, not "a committed blob still matches" (AP-5).
3. **Staleness is the cost, and pins are the mitigation** (R11): the ROM checks its embedded
   blobs against the generated pins, and `make album-rom` depends on the bake.

The rule is scoped to this application. Other ROM lines in the README keep their own judgement.

---

## 3. Requirements: the fifteen asks

`Gate` is §13's. A3 is one ask split in two (A3a packs, A3b judges). Two items are **[reach]**
(§12). Status is as of 2026-12-08; §17.1 is the checklist that rolls these up.

| # | Requirement | Gate | Status / notes |
|---|---|---|---|
| A1 | Multiple tracks on one cartridge | AP-1 | **Done.** `ALBM1` indexes N tracks over whichever backend is linked (§4.3) |
| A2 | Skip next / previous on the cartridge itself | AP-1 | **Done.** `PcmSource::start_track` + a fade + a ring re-prime; a short, bounded delay is accepted product behaviour (§4.4) |
| A3a | Tool: a declared track list → a packed ROM | AP-1 | **Done.** `scripts/album_bake.py` (§9.0) |
| A3b | Tool: the bake's verdict set (refusals by name) | AP-5 | **Done for the current register** (§9.0). Input gaps: #259 |
| A4 | Play / pause | AP-1 | **Done.** Fade-in/out over the DMA boundary, silent-ring state, no click (§4.4) |
| A5 | General UI layout support | AP-3 | **Done.** One surface: chrome bands from a tracked layout spec, generated into `src/layout.rs`, with host snapshots of every declared variant (§5) |
| A6 | Elapsed / total time | AP-2 | **Done.** Shifts, not divides (§6) |
| A7 | Progress bar | AP-2 | **Done.** Bake-time reciprocal per track; monotonic; agrees with the time (§6). Its cadence constraint is `ALBUM-UI.md` §9.3 |
| A8 | Album art, even low-res | AP-4 | **Done.** 4bpp palettised tiles with ordered dither, from our own host tool (§7) |
| A9 | Visualisation, "like old Windows Media Player" | AP-6 | **Done for v1** (`VIZ`, closed 2026-12-09): the meter scene and the cover pulse, configured per album with `[viz]` and measured on both GBA units (§8, §8.1). R3, the scrolling backdrop, was added 2026-12-09 (opt-in, `[viz] backdrop`); R4–R6 are PV-14 |
| A10 | Track titles | AP-1 | **Done.** From `ALBM1`'s string pool, ASCII-folded at bake time (§5.5) |
| A11 | Track list | AP-3 | **Done** (`LIST`). A scene in the region (§5.2): a window of `floor(region height ÷ row_px)` rows, cursor, scroll, now-playing mark |
| A12 | Opening screen / title card with the album title | AP-3 | **Done** (`BOOT` + the title-card scene) |
| A13 | A tool that configures the album and bakes the ROM | AP-5 | **Done** (RB-1, §9.2): `make album-generate` from an album file. Per-album configuration beyond that is RB-2 |
| A14 | **[reach]** A web UI that writes the album config | AP-8 | Deferred (§12.1, §17.2) |
| A15 | **[reach]** A background toy game | AP-8 | Deferred (§12.2, §17.2) |

**Three things share the name "track list".** The *config* track list is the `[[track]]` entries
in the album file. `ALBM1`'s per-track table (§4.3) is the generated internal map: per track, its
asset `(offset, len)`, `start_sample` and `n_samples` on the album timeline, string-pool offsets and
§6 reciprocal. The *track list scene* (A11) is the user-visible browser.

---

## 4. Architecture

### 4.1 Where the code lives

The application is the workspace crate `examples/album_player/`: its own `Cargo.toml`, committed
`Cargo.lock` and `target/`, the ROM binary `album-play`, and host suites under `tests/`. Moving it
out of `examples/` is #243. The root crate stays a dependency-free baseline (README, "The FLAC
sanity-check triangle").

```
examples/album_player/
  src/album_play_main.rs   the ROM: boot, the main loop, the paint block, the verdict
  src/pcm.rs               PcmSource, the codec seam (§4.2)
  src/backend/{mod,flac,uli2,stub}.rs   the only place a codec crate is named (§4.2b)
  src/geometry.rs, clock_profiles.rs    period/ring/prefill arithmetic, derived per chain shape and clock
  src/transport.rs         ring states: play / fade-out / silence / re-prime / fade-in / pause / end
  src/position.rs          the 32-bit session clock the UI reads (§4.4, §10.4)
  src/keys.rs              edge detect, repeat, the replay source (`input-replay`)
  src/ui/                  the focus model, the action map, scenes (ALBUM-UI.md §5): `ui/scene/list.rs`,
                           `meter.rs` (the VIZ meter) and `live.rs` (routes the VIZ reading to them)
  src/viz/                 VIZ's shared plumbing (§8): `feed.rs` (ALVZ1 → one reading a frame), `pulse.rs`,
                           `shadow.rs` and `arm.rs` (the vblank present and the post-commit republish)
  src/surface.rs           the one surface: band stack, scene slot, element-addressed redraw (§5.2)
  src/chrome.rs            the always-shown bands: title line, bar + clock, control art
  src/text.rs, glyphs.rs   text layout and the GENERATED glyph atlas (§5.5a)
  src/meta.rs              the ALBM1 reader (§4.3)
  src/preview.rs           the host composite behind `make album-preview` and the snapshots
  src/layout.rs            GENERATED from layout_spec.toml: the selected variant's constants (§5.0)
  src/assets.rs            GENERATED: include_bytes! + sha256 pins over assets/
  layout_spec.toml         TRACKED: the declared layout variants (§5.0)
  album.toml, album_uli2.toml   TRACKED test albums (§2.3; moving them is #261)
  assets/                  GENERATED: per-track GAFP or one ULA2 stream, ALBM1, ART1
```

The verdict screen (`PASSED` /
`FAILED <term>` / `DATA ERROR`) is drawn by `album_play_main.rs`.

### 4.2 The seam is `PcmSource`

`examples/album_player/src/pcm.rs` is the codec seam. It is deliberately narrow, and every
position is in **album samples**:

```rust
pub trait PcmSource {
    fn n_tracks(&self) -> usize;
    fn track(&self, i: usize) -> Option<TrackMeta>;      // start_sample, n_samples, title, artist
    fn album(&self) -> AlbumMeta;                        // title, artist, year, art handle, n_samples
    fn rate_hz(&self) -> u32;                            // reports the build's clock; never chooses one (Q22)
    fn start_track(&mut self, i: usize) -> Result<(), SourceError>;   // positions at the preroll frame
    fn start_sample(&mut self, s: u32) -> Result<(), SourceError>;    // seek; `Unsupported(Seek)` today
    fn pull_frame(&mut self, out: &mut [i16]) -> Result<usize, SourceError>;  // at most one frame
    fn producer_frame(&self) -> FrameCostModel;          // worst/mean cycles, for the budget audit
    fn reset_decoder_state(&mut self);                   // cold-start after a pause or a skip
}
```

`crates/uli-playback` has a different trait with the same name (`source.rs`: planar int8,
per-track positions, titles from `ULA2`). The app's `backend/uli2.rs` wraps it and cross-checks
its tables against the manifest (§4.3).

The rules, which are where a naive player leaks the codec into the UI:

1. **Position is in samples on the album timeline, always.** `ALBM1` defines the timeline, and
   every consumer (bar, mm:ss, reaction-data index) reads the same number. Frames, chunks and
   periods never cross the seam.
2. **The app never branches on which codec is loaded.** If a screen needs something one backend
   cannot do, `PcmSource` gains a **capability query**, and the capability is what the screen tests.
3. **`producer_frame()` is in the API because the budget is part of the product** (§10).
4. **The seam carries a form, not only a buffer** (2026-12-05, measured). Interleaved int16 is the
   default form. A codec whose output is planar int8 (ULI2) hands that form straight over:
   `backend::FRAME_FORM` is asked once at open, and the producer keeps one loop per form. The int16
   round trip cost ~101,000 c a frame on ULI2 (144 % of the period); the planar form brought
   underflows from 783 to 0 (`PLAN-OF-RECORD.md`, "W3.4b: the output form").

Known exceptions in `album_play_main.rs` (three `backend-uli2` `cfg`s for the per-track frame count
and the producer's source ownership) are #239, deferred as code health (PV-12).

### 4.2b One ROM, one backend, chosen by cargo, and geometry that follows

A ROM links exactly one codec, so the backend is a **build-time feature**, not a runtime mode:

```
src/backend/mod.rs    the only module that knows an implementor exists
src/backend/flac.rs   flac-lite / flac-lite-gba    feature "backend-flac"
src/backend/uli2.rs   uli-lite / uli-lite-gba / uli-playback   feature "backend-uli2"
src/backend/stub.rs   synthetic PCM, no codec      feature "backend-stub" (host UI tests)
```

**Three flags, and a build must agree on all three** (Q22, `SAMPLE-RATE.md`; `AGENTS.md`
gotcha 10): a **codec** (`backend-*`), a **chain shape** (`shape-uli2`, or the FLAC shape by
default) and a **clock** (`clock-c16384` / `clock-c32768`). None implies another.
`src/backend/mod.rs` asks the selected codec whether it admits the chain's clock and frame size
(`codec_admits`) and asserts the answer at compile time, so an incoherent triple fails to link
rather than playing at the wrong rate. A codec may refuse a configuration; it never supplies the
value.

| arm | features | clock | period |
|---|---|---|---|
| ULI2 (default) | `backend-uli2, shape-uli2, clock-c32768` | 32,768 Hz | 512 samples, 262,144 c |
| FLAC | `backend-flac, arm-kernel` (`ALBUM_FLAC_BACKEND_FEATURES`) | 16,384 Hz | 560 samples, 573,440 c |

`make album-rom BACKEND=flac|uli2` selects the arm, and the album config declares a clock per codec
(§9). `geometry.rs` derives the period arithmetic from the clock profile and the chain shape and
pins it with `const` assertions; a pair that has never been measured does not link. The rules it
derives from: a chunk is a multiple of 4 words (the FIFO refills in 4-word requests); ring depth
and prefill are lead-time decisions in seconds; `PREFILL + one frame ≤ RING`;
`REARM_GRACE_SAMPLES = 16` is hardware and rate-independent. The FLAC arm's 560-sample chunk is
inherited from a library table rather than derived (#218, PV-9). Rate and geometry differences
never surface as UI behaviour, only as capabilities on the seam.

#### W3.3 decision: the ULI2 arm is an adapter

`src/backend/uli2.rs` is an adapter over `uli-playback`'s `UliSource`, behind the app's
`PcmSource`. What it decided (2026-12-02, landed through W3.5 on 2026-12-07):

- **One `ULA2` stream per album** (W3.1). Every `ALBM1` entry's `(offset, len)` addresses that whole
  stream, and `start_sample`/`n_samples` are ranges inside it (W3.2).
- **Every track occupies whole 512-sample periods.** The chain plays whole periods, so the bake pads
  each track (`pad_to_period`) rather than let a mid-period boundary play the next track's opening
  audio. A doctored mid-period boundary is refused by name. The cost is up to 511 samples
  (~15.6 ms) of padding per track boundary, so ULI2 is not strictly gapless (PV-4).
- **The clock is the manifest's**, never the codec's: the arm reports the clock its build declares.
- **The codec/chain pairing is a compile-time term** (Q22's fourth rule, above).
- **The output form is planar** (§4.2 rule 4).
- **Per-track content pins are real** (W3.4c): `gen_track_folds` decodes each track the way the app
  does, and the `deep-audit` image re-decodes on the target and compares (`pcm`/`fifo` MATCH).

`make album-uli2-seam-test` is the adapter's host witness (12 legs; `AGENTS.md`'s gate table).

### 4.3 The manifest: the application owns the album, the codecs own their streams

| the app needs | `GAFP` (FLAC) has | `ULA2` (ULI2) has | owned by |
|---|---|---|---|
| Track count, order, boundaries, durations | one stream per blob, `total_samples` | its own track table | **app**, in album samples |
| Track titles / artists | ✘ | its own string pool | **app** |
| Album title / artist / year, cover art, reaction data, progress reciprocal | ✘ | ✘ | **app** |
| Seek granularity | 125 ms (one 2,048-sample frame) | its own | backend, as a **capability** |

Any feature built on one codec's container is a feature the other cannot have without an `if`, so
the app stores what it needs in its own blobs. Each is a header plus sections, 4-byte aligned,
written by a tool that refuses before it emits and read back by a parser that refuses before it
indexes:

- **`ALBM1`, the manifest, and the only album-structural thing the UI reads.** Album
  title/artist/year, `n_tracks`, and per track: string-pool offsets, `start_sample`, `n_samples`,
  the §6 reciprocal, the backend selector and the `(offset, len)` of its asset bytes (one `GAFP`
  per track on FLAC; the one `ULA2` stream on ULI2). The backend byte names the stream clock, every
  entry's selector must equal the album's, and fields a codec does not have are reserved at zero.
  The refusals are §9.0's `backend-clock`, `rate-not-this-build`, `track-backend` and
  `ula2-agreement`.
- **`ART1`**: palettised tile sets, BG maps and `Rgb15` palettes (§7).
- **`ALVZ1`**: the reaction-data streams (§8), indexed on the album-sample timeline. Baked when `[viz]` asks for it; read by `crates/gba-viz`.

**Two rules make the decoupling real:**

1. **The manifest is authoritative.** Boundaries, durations and titles come from `ALBM1`. The bake
   cross-checks it against the codec container and refuses on disagreement, so the two cannot drift.
   This is also Q13's answer: the adapter reads `ULA2`'s tables to position the decoder, and the
   bake proves they agree with the manifest.
2. **No module above `src/backend/` imports a codec crate.** The host UI suites run against the
   `stub` backend with no decoder linked, which is the test that the coupling is absent.

Every app blob is validated at bake time and re-read by the reader that ships ("a blob is not
accepted because it was written").

### 4.4 Skipping and pausing

**Ruling: a skip is allowed to take a moment.** The deep audio queue is what protects playback
from a long decode frame, so instant skipping would be bought by weakening it. The contract is
stated in what the user observes:

| observable | target | measured (FLAC arm, mGBA) |
|---|---|---|
| Press → audible transition | short and bounded | **18 video frames ≈ 306 ms**, gated per leg (below) |
| Audio of the new track begins | ≤ ~0.6 s | `SKIP_PRIME_CHUNKS + 1` = 5 periods after the hand-off; ≈ 580 ms onto a track that opens with digital silence |
| Clicks / pops at the transition | none: fades, never a mid-waveform splice | fades are served before a hand-off (below) |
| Underruns attributed to a skip | 0, including the silence fed during the re-prime | 0 |

A skip drops and re-primes rather than re-seeking and playing the queue out:

```
skip(direction)
  1. fade out over FADE_SAMPLES (256)
  2. truncate the ring: queued chunks are dropped, not played   (RingFeed::truncate, Q13b)
  3. source.start_track(i ± 1)
  4. feed silence chunks so the DMA gets a whole chunk every period
  5. re-prime the ring to SKIP_PRIME_CHUNKS
  6. fade in
```

Step 4 keeps the underrun counter a real measurement of the producer. Step 5 uses a smaller
watermark than the boot prefill, because nothing is cold during a skip. Truncating is what makes
the skip short: AP-0 measured that draining or discarding a full queue takes 1.33–1.81 s however it
is done, while a truncate makes the delay `SKIP_PRIME_CHUNKS + 1` periods regardless of depth.

**The latency chain.** Keys are sampled in the vblank handler, because a FLAC producer frame is
1.04–1.09 M c (3.7–3.9 video frames) and uninterruptible, so no main-loop poll can meet a one-frame
target. The ROM's `latency:` line prints each leg and gates it separately:

| leg | bound |
|---|---|
| press → edge detected | ≤ 1 video frame (sampled in the vblank ISR) |
| detected → action taken | the run's worst main-loop pass (3 frames measured on FLAC) |
| taken → hand-off (a skip) | `take_to_handoff_bound(pass)` = pass + 1 periods |
| taken → freeze (a pause) | `pause_to_freeze_bound(pass)` = `FADE_PERIODS` + 1 + pass |
| hand-off → the new track's first sample | `SKIP_PRIME_CHUNKS + 1` periods |

**A fade must be served, not merely handed over.** A transition waits for the hand-off after the
ramped chunk has been played (`served_silent`, latched by the feeder), at a cost of one period;
otherwise the listener hears the previous chunk end mid-waveform.

**Pause / resume.** `pause` ramps the hand-off gain to zero, then **freezes**: both sound DMAs and
the timer chain stop, the producer halts, and the ring stays exactly as it was. `resume` re-primes
both DMA buffers from the ring head, re-arms in the shipped order and ramps back up. No truncate,
no seek, no re-decode, and the session clock stops with the chain. A resume on an underrun ring is
Q18's.

**Inter-track gaps.** FLAC: 214 / 229 ms at a track-end boundary (Q4). ULI2: the period padding of
§4.2b.

**The ISR stays inside the re-arm grace.** There is no interrupt nesting on the ARM7TDMI, so a
vblank handler running when timer1 overflows delays the feeder, and the whole margin is
`REARM_GRACE_SAMPLES = 16`. The handler's own worst duration is a verdict term (measured 1 sample
= 1,024 c, 6 % of the grace).

**The clock the UI shows.** `paint_position = committed_samples − LEAD_SAMPLES`, from the
feeder's own count of chunks committed to the DMA, reset at each drop. Gated host-side (AP-2): the
bar and mm:ss never move backwards within a track, across pause or across a skip; both are 0 at a
track start and reach the manifest's `n_samples` at its end; the displayed total equals what the
bake printed. There is no per-buffer position ledger, because the product needs no sub-frame
accuracy. The `previous` item's position-dependent rule (restart past 2 s, previous track under
2 s; `ALBUM-UI.md` §4.5) reads the same published position, so it needs none either.

### 4.5 The frame

Two clocks meet here: the audio period (262,144 c on ULI2, 573,440 c on FLAC) and the video frame
(280,896 c, measured at AP-0). The audio timer IRQ owns the tightest deadline:

```
audio timer IRQ  : hand the DMA the next chunk; classify it; count it. Nothing else, ever.
VBlank           : sample keys; latch the frame
main loop        : loop {
    producer: while the ring has room, pull_frame → convert → push
    paint:    on a latched frame, update position and paint, within the paint budget (§10.6)
}
```

The producer is the thief of leftover time; the UI is a guest admitted while the ring has headroom.
The ROM measures stages with interrupts live, separates **work share** from **wait**, and keeps the
closure identity `audio time = stages + feeder + drain spin + residual` with the residual named.

**Drawing is driven off the vblank latch**, not the main-loop iteration, or a screen change would
wait for a decoder that has nothing to do with it. One pass carries a decode frame or a large paint,
never both (§10.6).

**agb gotcha.** `GraphicsFrame::commit` derives DISPCNT's background-enable mask from the
backgrounds shown into that frame, so a commit from a fresh frame with nothing shown blanks the
screen. The app owns its backgrounds for the ROM's lifetime and shows every live one every frame.

---

## 5. The surface: one band stack, and the scenes that swap into it

240×160 px, mode 0 (tiled, 4 BGs), 30 × 20 cells of 8×8 tiles. Interaction (panes, focus, the
input map, scene enter/leave) is specified in [`ALBUM-UI.md`](ALBUM-UI.md); this section is the
geometry, the layers and the costs that interaction draws on.

### 5.0 The band model (ruled 2026-11-20)

**One band stack, laid from the bottom up.** The bottom bands are always shown; everything above
them is a swappable **scene**.

```
┌────────────────────────────────────────┐   y=0   scene region: 16 tile rows = 128 px
│              SCENE REGION              │         (8 text rows at a 16 px pitch)
│   boot · art · list · title card ·     │
│   blank · later: visualiser            │
│                                        │
├────────────────────────────────────────┤   y=128 title band: 2 tile rows = 16 px
│ 03 · Shellbound          ▓▓▓▓▓▓▒░░░░░  │         title (one line, elided) + progress bar
├────────────────────────────────────────┤   y=144 chrome: 2 tile rows, always shown
│   ◀◀   ▶/❚❚   ▶▶            1:47 / 3:12 │         transport items + elapsed / total
└────────────────────────────────────────┘   y=160
```

- **Chrome** (2 rows): the transport items and the clock (elapsed / total, §6). Always shown: a
  control you cannot see is not a control.
- **Title band** (2 rows): the track title, one line, elided, never wrapped (§5.5), with the progress
  bar in the same band. Two rows is a floor: the smallest line box of any tracked face is 12 px,
  which needs two 8 px tile rows. The bar's width and cell count are declared fields (§6's floor is
  16 cells).
- **Scene region**: one rectangle, one scene at a time.

**The rectangle is the enforcement.** A scene receives a `Region` and nothing else, so it cannot
draw over the chrome or the title band. There is no runtime geometry (§16). **A scene covers its
rectangle with opaque tiles** (`backing = true`) unless it is only ever shown over a declared
picture, because agb cannot hide a regular background, so the outgoing scene stays enabled
underneath and shows through any transparent pixel.

**Geometry is declared in one tracked file and generated at bake time.**
`examples/album_player/layout_spec.toml` declares named variants: band rows, per-element tile
spans, per-element `row_px` (line pitch), bar cells and pixel width, face per element, image box,
`image_tiles`, `tile_budget`, `resident_scenes`, palette banks, the chrome's focusable items, the
scene registry (`focus`/`enter`/`edge`/`cycle`), and a `product` flag. `album-layout-gen` (inside
`scripts/album_bake.py`, run by `make album-bake`, gated by `make album-layout-test`) generates
`src/layout.rs`: `pub const`s, `const` assertions that the bands tile 20 rows and every box sits in
its region, the derived legal art boxes (§7), the title fit box (§5.5), the list window
(`floor(region_height / row_px)`) and the slot table. The album config selects a variant
(`[layout] variant`); it never produces runtime geometry.

| variant | `product` | title band | scene region | largest square art box |
|---|---|---|---|---|
| **A**: the 8 px instrument face, a title band with no text | false | 1 row (bar only) | 17 rows, 240×136 | 120×120, 4 px off true centre (no square tile-centres in 17 rows) |
| **B**: the product face at a 16 px pitch | **true** | 2 rows | 16 rows, 240×128, 8 text rows | **128×128**, exactly centred |

AP-3 snapshots every declared variant and gates fit and pool arithmetic on product-eligible ones
(B). The ROM prints its layout id on its boot line.

Two facts the generated table carries:

- **A region is a canvas, not an image budget.** A 240×128 canvas is 480 tiles, nearly all of agb's
  512-slot regular pool (§5.1), so `scene_region` (where a scene may draw) and `image_tiles` (what an
  image may occupy) are separate fields, and the bake sums the variant's `tile_budget` from them.
- **`row_px` is a whole number of tile rows and at least the declared face's line box.** A band that
  draws text is at least two tile rows tall.

**Previews.** `make album-preview LAYOUT=… TITLE=… ART=…` composites one variant at 1× and 4× (ASCII +
PNG) with the same code that bakes. The tracked set a reviewer sees is
`examples/album_player/tests/snapshots/`, checked byte-for-byte by `make album-preview-check`. The
preview composites BG cells only and cannot draw sprites, so focused screens are not snapshotted
(#233, a host OBJ compositor).

### 5.1 Layer budget

| layer | contents | notes |
|---|---|---|
| BG0 | the chrome and title bands' art (backdrop, band fills) | never hidden, which keeps DISPCNT's enable mask non-empty |
| BG1 | the scene region (art, list, title card, blank, boot) | one scene's map |
| BG2 | the foreground: glyphs, control icons, the bar | transparent where empty, so band art shows through |
| BG3 | the album's scrolling backdrop (§8.1 R3), when `[viz] backdrop` names one; otherwise unused | priority P3, under every other layer; shown only in an album with a backdrop |
| OBJ | the focus ring (UI-4, 1 entry / 4 tiles); later the chrome (`CHROME-OBJ`), the `PAUSED` badge, viz sprites | its own 32 KiB pool (below) |
| palettes | 16 BG banks × 15 colours, 16 OBJ banks | §5.4 |

Every visible cell of the three backgrounds is written with the transparent `chrome::FILL_PAGE`
before content, because a cell left at agb's reserved blank tile reads whatever VRAM held, and a
Quick-Boot loader does not clear VRAM (`no-page-fill` is the A/B diagnostic, `make album-diff-rom`).

**The tile pools (agb 0.25.0, read from source).**

- A BG map entry has a 10-bit tile index, so one background can address 1,024 tiles (two character
  blocks). The real ceiling is agb's allocator: an **affine pool of 510 4bpp slots** and a **regular
  (BG) pool of 512 slots in total**. When the regular pool is exhausted, `alloc_for_regular` falls
  back into the affine pool; exhaust both and agb **panics** at run time (R14).
- **Maps** are a separate pool: eight 2,048 B screenblocks, one whole screenblock per background.
- **OBJ tiles** are a separate 32 KiB pool at `0x0601_0000` (1,024 4bpp tiles), in mapping mode 1. A
  sprite never competes with the BG pools, but it has its own ceiling, which AP-6 audits. No
  `album-*` code may write DISPCNT bit 6: mode 0 would put OBJ data where the regular BG pool begins.

So a 600-tile full-bleed image is placeable (it spills into the affine pool) but cannot come out of
the 512-slot pool the chrome and glyphs use. The bake computes each variant's tile sum and refuses
before compiling (`image-tiles-over-budget`, §9.0).

**How a scene is switched.** agb has no map-only write: `set_tile` allocates, refcounts and writes
the map entry in one call. An unchanged cell still costs 407 c (against 489 c changed, AP-3b L1),
so the rule is "track changed cells", not "a re-show is free". A whole-region rewrite measured
550,437 c (917 c/cell, 2.1 ULI2 periods), so it is never done during playback. The ordering:

1. **Keep every scene the variant allows resident, and switch by BG priority** (`set_priority`, which
   lands at the next `show()`). Measured: a switch is 212,386 c with a 73 c priority store. The price
   is that every resident scene holds its tiles and map at once, and **`resident_scenes ≤ 3`** (four
   BG layers, one the chrome's), declared and refused at bake time.
2. **Partial map rewrites, changed cells only**, for content that changes in place (a list row, the
   title line).
3. **Tile uploads only when a scene's tiles are not resident** (art, first show), sliced across
   passes (§10.6).

**Residency rule: a scene's cells belong to whoever is showing them.** agb refcounts tiles by
`(tileset, index)`, so a hidden scene's map is frozen, and only the visible scene and the chrome
write. The alternatives (one tileset per scene; re-point on switch; upload on every show) are worse
on pool or time.

**The text term.** Measured from the two tracked `.ttf` files (`glyf` outlines, no bitmap strike):
only the design size and an exact 2× land every outline coordinate on the pixel grid; every other
scale puts all 94 drawn glyphs off-grid.

| face @ raster | line box | min `row_px` | grid-aligned |
|---|---|---|---|
| `fusion-pixel-8px` @ 8 (design) | 12 | 16 | yes |
| `fusion-pixel-8px` @ 16 | 24 | 24 | yes |
| `ark-pixel-10px` @ 10 (design, **the product face**) | 16 | 16 | yes |
| `ark-pixel-10px` @ 20 | 32 | 32 | yes |
| any other raster of either face | | | no: 94 of 94 off-grid, refused |

agb's dynamic text path allocates one tile per drawn cell and never dedupes, so eight list rows at
a 16 px pitch would need 704 slots against 512 before any art. **The static glyph atlas (§5.5a) is
what makes it fit**: 94 glyphs × 2 tile rows = 188 tiles, refcounted per map cell. With it, eight
list rows plus a 128×128 cover is 444 slots of 512; a 24 px pitch loses three rows and still does
not fit. So **16 px is the largest pitch at which the product keeps eight rows and an art box**,
and a bigger-looking face needs a face with a shorter line box than its ink, not a bigger number
(Q19).

### 5.2 The surface and its scenes

```
power-on ──► scene `boot` ──Start──► the default scene ──L/R──► the next/previous scene in the ring
             album title/artist/year,   (art, list, title_card, blank: the variant's declared order)
             "press Start"
             (the chrome is up before any scene runs)

any scene ──► verdict (R5): PASSED / FAILED <term> / DATA ERROR, once audio has stopped
```

**`boot` is the start screen** (`BOOT`, landed 2026-12-07; `ALBUM-UI.md` §7). Before `Start` there
is no audio chain, no clock and no navigation; the boot scene refuses every action but `Start` and
counts the refusals. `Start` arms the chain and enters the default scene. `boot` is declared
`cycle = false`, so `L`/`R` never reach it. Making it skippable per album is PV-1 (RB-2).

| scene | what it draws in the region | refuses |
|---|---|---|
| `boot` | album title/artist/year and the prompt | |
| `blank` | a flat fill at a declared palette entry | |
| `art` (A8) | the cover at one of the variant's derived boxes (§7) | an image over `image_tiles` or the `tile_budget` |
| `list` (A11) | rows `NN Title … m:ss`, cursor, scroll, now-playing mark; visible rows = `floor(region height ÷ row_px)` (8 on B) | |
| `title_card` (A12) | album art when present, title/artist/year, `N tracks · M minutes` | an art box outside its region |
| `viz` (A9) | §8; not built | |

- **Geometry is derived, never repeated.** No row count appears in a Rust file.
- **A scene cannot invalidate a measurement.** It may not touch a chrome cell, so the chrome's and
  the bar's cost rows stay true whichever scene is showing.
- **The verdict screen is not a scene.** It is the only full-screen takeover, legal because the audio
  path has stopped.
- **Paused is chrome, not a screen.** There is no pause menu (§16).
- **A redraw cadence is declared, not defaulted.** Nothing in the current scenes is frame-paced: the
  clock redraws only the digit cells whose glyph changed, the bar at most once per cell (its cadence
  cap is `ALBUM-UI.md` §9.3), the title on a track change. The only UI latency ever measured on
  hardware was a 1 Hz text redraw reaching the DMA's grace window (R1b), which is why.
- **Presentation has its own cadence** (§5.7).

The display is three backgrounds (art, scene, foreground) so text sits over band art rather than
punching holes in it. Text is placed one glyph per 8 px cell from the atlas, which is sound only
while every advance in a declared face is ≤ 8 px: `surface.rs` asserts that at compile time for
every face a declared text element names. A `Write` names the tileset it means (`surface::Source`),
and a host leg checks every planned write's index exists in that set, because agb's `set_tile` does
not bounds-check and a wrong index silently uploads whatever follows in ROM. The bar's cell is a
distinct type (`BarCell`), derived from the painted position and the track's reciprocal, so a raw
sample count cannot be drawn as a cell.

### 5.3 Controls

The input map and focus model are [`ALBUM-UI.md`](ALBUM-UI.md)'s (§1, §2): two panes (chrome,
scene), `Left`/`Right` navigate with wrap, `Up`/`Down` transfer the pane, `A` activates the focused
item, `B` returns to the chrome, `Start` is the global play/pause, `L`/`R` cycle the scene, and
`Select` hides or shows the scrolling backdrop in an album with one (§8.1 R3) and is unbound otherwise. The chrome's ring is three items: `previous`, `play_pause`, `next`.
`previous` restarts the track past 2 s of the current visit and goes back a track under 2 s. Read
before the application's map: `L + R + Start` (the BIOS soft-reset chord) and hold-`L`-at-boot
(`WAITCNT = 0x0000`, the conservative-cartridge arm).

**Nothing reads differently in an emulator than on hardware, with one stated exception:**
`mgba-test-runner` cannot inject input, so the gates replay a compiled-in key script through
`keys.rs` (`input-replay`), the same state machine the hardware path drives. Physical-press claims
are AP-7's. The ROM prints which input source it used.

**The controls are drawn art, never font glyphs.** The transport symbols are not in the ASCII cut,
and widening it is Q9's decision. The tracked sources are `assets/sprites/*.aseprite` (ring, play,
pause, prev, next, and two 8×8 fills), audited by `make album-sprites-check`; incorporating them is
`CHROME-ART` (§11). Placeholders must differ in **shape**, not hue (§5.6).

**The play/pause signal is the `start` slot's drawing** (ruled 2026-11-27). It shows the action a
press performs: a `Paused` transport draws the play triangle; every other state draws the pause bars.
The transport's state word (`IDLE`, `PLAYING`, `PAUSED`, `BUFFER`, …, in the nine-cell `keylabels`
box at chrome columns 12–20) is **debug chrome behind the `state-word` feature**, on in `default`
today. Turning it off is its own ruling, because the word is still the only channel that names the
transient states (`BUFFER`, `SKIP`). With it off, that 72 × 16 px box is where `BADGE` or chrome art
can go without new geometry. The separate `PAUSED` badge is reserved and undrawn (`BADGE`).

### 5.4 Palette allocation

| bank | use |
|---|---|
| 0 | text: the chrome role table (§11 note (5a)); its slot 0 is the screen backdrop |
| 1–2 | progress bar + chrome: the same role table |
| 3–6 | album art, up to 4 × 15 colours (§7) |
| 7–10 | visualisation |
| 11–15 | reserved |

Banks are declared per element in the variant, and AP-4's audit checks the ROM against them. Fades
and dimming rewrite palette entries, not tiles. A BG map entry selects its bank **per tile**, so band
tiles in bank 0 and art tiles in banks 3–6 share a layer with no blending; text over a picture is a
composition problem (§5.6's luminance rule, the band-backing rule below), not a hardware one.
`CHROME-ART` carries the tracked `.aseprite` palettes into the ROM (the files are the source of
truth; quantising to the format is a bake warning). Since `CHROME-ART-1` (2026-12-09) banks 0–2 are
one generated table of named roles (`transparent`, `ink`, `ink_dim`, `accent`, `chrome_dark`,
`chrome_mid`, `chrome_light`, `bar_track`) read from `assets/palettes/chrome.aseprite`.

### 5.5 Text rules: one line, a derived fit box, and a face per element

**Titles are ASCII-folded at bake time** (NFKD, drop what is not ASCII, collapse whitespace, strip a
whole title wrapped in parentheses), because the atlas covers U+0020–U+007E. A title that folds to
nothing is refused (`title-slug-empty`); one that loses characters is not yet warned about (#260,
PV-5). Extending coverage is Q9.

**The product face is the ASCII cut of `ark-pixel-10px` at its design size** (16 px line box, 9 px
of ink). The 8 px `fusion-pixel` cut is a development instrument: too small to ship, so only a
`product = false` variant may declare it (ruled 2026-11-20). A new face is allowed and sought, but
not an unmeasured one: a declared raster must be a design size or an exact 2× of one
(`pitch-not-tileable`). One declared face compiles into one atlas; a second face is a second
188-tile atlas in the same 512-slot pool, so it is a budget decision (Q19).

**One line, elided, never wrapped.** Measure; if it does not fit, cut at the last whole glyph that
fits and append the marker (three ASCII periods, because U+2026 is not in the face's `cmap`). The
track number is never cut (`keep`). The rule exists twice and the copies are pinned to each other:
the bake's `FaceMetrics.elide` (which prints a note for an over-long title, and refuses only a box
narrower than the marker plus the kept prefix: `title-fit`) and the generated `glyphs::elide` /
`glyphs::fit`, whose test suite re-runs a case table the Python path derived. "No glyph" and "does
not fit" stay two answers.

**The fit box is derived from the variant's declared span** (a pixel width) and the face's real
advances. No character count stands in for a box anywhere in product code, except the verdict line's
`text.rs` `COLUMNS = 30`, which is the instrument face's full row.

**Cost ordering, not taste.** A face's cost is paid per changed cell, so a large pitch is cheap on
rarely-changing text (title, title card) and expensive on text that changes every second (the
clock). Each glyph cell at the 16 px pitch is two tile writes.

**Every band drawn over a scene carries its own backing**: opaque tiles in its own bank, or a
declared dither, so a band never inherits whatever the picture put under it.

### 5.5a The glyph atlas

**Scope** (each cut is a decision): one face at one raster (`ark-pixel-10px` @ 10, a 16 px cell);
4bpp, one palette bank, ink = 1, background = 0; no kerning, hinting, antialiasing or sub-pixel
placement; coverage `cmap ∩ U+0020–U+007E`, with space as agb's blank sentinel (no tile); elision by
three periods (a one-cell ellipsis would be +2 tiles).

**The build.**

1. **The cut** is an asset step: `pyftsubset --unicodes=U+0020-007E`, committed under `assets/fonts/`
   with its licence rows (95 mapped codepoints, 94 with outlines). The layout self-test re-cuts it and
   requires byte identity, which holds with the pinned venv's fontTools 4.68.0 (#231).
2. **`scripts/album_glyphs.py`** reads the cut (through `album_bake.py`'s `layout_for` and
   `FaceMetrics`, so there is one reader of face metrics) and emits `src/glyphs.rs`. Each glyph is
   rasterised with an integer even-odd scanline fill over the `glyf` contours (exact at the design
   size, no freetype, no second rasteriser) into two 8×8 4bpp tiles. It refuses an off-grid
   coordinate (`atlas-not-on-pixel-grid`), ink outside the glyph's cell (`atlas-glyph-outside-cell`)
   and a line box that is not whole tile rows (`pitch-not-tileable`).
3. **The module**: `GLYPHS` (`static [u32; N]`, aligned for `TileSet::new`), `SLOT` (`tile0`,
   `advance_px`, `lead_px`), `BASELINE_PX`, `LINE_BOX_PX`, `ATLAS_TILES`, `measure`, `unwritten`,
   `tile_for(char, row)`, `ELLIPSIS`, `elide`, `fit`, the `ELISION_CASES` table, a `vram::tile_set()`,
   and `const` assertions tying it to `layout::FACES[0]` and every text element's `row_px`, so a stale
   `glyphs.rs` does not compile.
4. **`make album-bake`** writes it after `layout.rs`; **`make album-glyphs-test`** checks byte identity
   against a fresh run, every advance against the TTF's `hmtx` (a different path), every glyph's ink
   bounding box against its outline, the 4bpp bit order (on the most asymmetric glyph, with a mirror
   negative), and runs the module's own host tests behind a count floor.
5. **Runtime**: two `set_tile` writes per changed glyph cell, at `y = i × row_px / 8`. Rows are placed,
   not stacked through agb's `Layout`.

**Generalising to another face.** Everything the elision and fit depend on is read from the face file
on every emit, so a 10 px replacement that lands on the grid with ink inside one cell is close to
free: change the `[[face]]` entry in `layout_spec.toml`, commit the cut, `make album-bake`,
`make album-glyphs-test`. A 20 px face is a model change (ink two cells wide), and the 8 px face
cannot have an atlas at all (its 12 px line box is not whole tile rows). One gap: the emitter checks
ink but not advance, so a face with an advance wider than 8 px emits silently; `surface.rs`'s
compile-time assert catches it at the consumer. The emitter-side refusal belongs to the first PR that
changes the face.

### 5.6 Every on-screen state must be readable by the person who reads it (ruled 2026-11-16)

**The person who verifies this product is colourblind**: they separate full red from full blue easily
and cannot separate violet from blue. That is a hardware constraint in the same class as 240×160.

**The rule: a state is carried by something other than colour** (a word or a shape); colour may
accompany it. Within colour, use the red/blue axis, never short-wavelength neighbours. Pure blue on
black is a 0.072-vs-0.000 relative-luminance step: nearly invisible. The verdict scheme is a white
backdrop while running, then **blue + `PASSED`** or **red + `FAILED`**.

The same rule governs size and shape, **judged at 1×** on hardware or in an emulator at exactly 1×,
never on a scaled-up mock: `make album-preview` emits 1× (legibility) and 4× (dither and alignment).
The play/pause pair differs in shape; the state word is a second channel while it is on.

Lesson kept from 2026-11-16: ask the verifier what they can perceive before designing a signal, and
when a restriction of your own making causes a feature, remove the restriction.

### 5.7 Presentation first, and what OBJ is for (ruled 2026-11-24)

**The rule: while audio is playing, the main loop may not block on presenting the display.** There
are two legitimate `commit` sites, the boot scene upload (before the chain starts) and the verdict
takeover (after it stops). An **event-scoped** main-loop commit is an interim exception, allowed only
where its measured cadence keeps it away from the DMA grace and never for a per-frame UI.

**Why `commit` is the wrong primitive for the steady state.** agb 0.25's `GraphicsFrame::commit`
calls `VBlank::wait_for_vblank` first. Its fast path needs **two** VBlanks since the previous commit;
otherwise it runs `swi 0x05`, a BIOS halt until the next VBlank. So one commit per video frame halts
every time, for up to 280,896 c, while one every few seconds never halts. The audio ISR still runs
during the halt; the **producer** is what stops, so the exposure is the ring's slack, not the
16-sample re-arm grace. Objects do not avoid it: `oam_frame.commit()` runs inside the same call.

**Measured (AP-3c, 2026-11-25 and 2026-12-08, `examples/album_probe`):**
- the current 1 Hz event commit (arm A): mean 12,222 c, takes the fast path, `late_max=0`, zero
  underflows. The exception stays for the current chrome;
- a `commit()` with three backgrounds and nothing dirty: 3,811 c at the floor; each dirty 2 KiB
  screenblock adds ~4.8 k c; at one commit per video frame the mean is 158,746 c (max 287,625 c),
  almost all of it the wait;
- VBlank-started DMA3 presentation: 2,026 c for 1 KiB of OAM (arms B/C), 4,282 c mean for a 2 KiB BG
  map from the VBlank handler (arm D2), about 8 c per 32-bit word, with the audio chain live and zero
  underflows.

**So the path that removes the exception is VBlank-driven presentation**: the draw decision writes a
shadow, and a DMA started in VBlank copies it while the main loop continues. Two independent axes:

| axis | choices | decides |
|---|---|---|
| presentation timing | main-loop `commit` vs VBlank DMA | whether the display can pause the producer |
| storage | BG cells + map vs OBJ sprites | where the pixels live, which pool pays |

**`CHROME-OBJ`: the chrome as OBJ** (its rulings are §11's note (5); **the presentation module landed
2026-12-10**, ladder step (b) — `src/chrome_obj.rs`, measured there; (c)'s hardware legs and (d)'s bar
offset remain). Scope is
the chrome only, and its reservation is **derived from the declared boxes, not counted by hand**
(note (5) ruling 4, landed 2026-12-09): variant B asks for **54 OAM entries of 128** — clock (12),
state word (9), title (20), bar (10), three item drawings — as 8×16 sprites per text column and 8×8
per icon or bar cell, with **30 on the worst scanline** of the declared 64 (the title's two tile rows
and the bar's row are the same scanlines: per-line is the budget two boxes spend without touching);
the measurement variant A asks for 33 entries, 24 on a line. The OBJ duplication is **201 tiles** for B
(188-glyph atlas + 4 item drawings + 9 bar patterns ≈ 6.3 KiB of the 1,024-tile pool) and 195 for A.
The chrome's elements **name two palette banks**; whether those become one merged VPAL bank is a
palette decision, so the bake prints that count instead of deciding it. The **range-scoped OAM shadow**
is the entry term × 8 B — 54 × 8 = **432 B** in `.bss` — presented by a DMA3 started in VBlank. The shadow is never written while its own DMA is in
flight: read DMA3's enable bit, defer one vblank, count the deferral. Chrome entries are hidden and
the DMA stopped before the verdict takeover. The cell geometry and the `Write` plan stay; a sprite is
placed at `x*8, y*8`. One follow-up adds a declared pixel offset: the bar moved 4 px up to sit centred on
the title band's two rows (§11 note (5), ladder step (d)).

- **It buys** no main-loop commit for the chrome, 8 B OAM writes per changed cell, and a 448 B DMA in
  VBlank instead of a 2 KiB screenblock copy plus the wait.
- **It costs** the OAM/atlas/palette/DMA subsystem, the shadow's race rule, and a duplicate of the
  chrome's glyphs in OBJ VRAM. The duplication is the hardware's (BG and OBJ tile data are separate
  address ranges), and it was confirmed reasonable by the caller (2026-12-08). The BG pool keeps the
  188-tile atlas for the list.
- **Bus contention, not channel contention**: the sound feed uses DMA1/DMA2; this uses DMA3. The probe
  arms run it with audio live and zero underflows in mGBA; the CPU-slowdown half needs a hardware leg
  (R3, AP-7a).
- **The list, title card and art stay BG.** The list draws on the scene layer, so the foreground BG is
  freed outright; it stays allocated and shown for AP-6's "viz paired with art" leg.

**Memory today.** The BG pool is the tight one: variant B's `POOL_DISTINCT` is 476 / 512 on the product album (`VIZ` added the 15-tile `viz` term, the meter's lamps, §8.1) at its
declared ceiling, and AP-3b's stand-up read 460 live slots with one glyph slot carrying 45
references. OBJ: the focus ring (slot 0, agb's path) and, since `CHROME-OBJ`'s module (2026-12-10), the chrome's 54 entries / 201 tiles / one bank at the top of each pool. What remains for a visualiser after `CHROME-OBJ` is read from the
derived OBJ reservation (§11 note (5), ruling 4), not restated here; **the scarce shared resource is the
OAM / per-line budget**, which AP-6 audits before the first moving sprite — and what it audits is derived
numbers now, so an album that spends past them is a bake refusal rather than a run.

| | BG tiles/map | OBJ sprites |
|---|---|---|
| memory | the shared 512-slot BG pool | the separate 1,024-tile OBJ pool |
| motion | map rewrites | per-object x/y/tile |
| limits | `tile_budget`, residency (R14) | 128 OAM, per-line budget, 16 OBJ banks |
| good for | art, list rows, bands | moving bars, particles, a beat-driven badge |

Not planned: the list as OBJ (240 cells > 128 entries), full-bleed art as OBJ. **There is no partial
BG commit, and OBJ is not a way to get one**: `commit` copies a whole 2 KiB map. The lever for a large
scene paint is scheduling (§10.6, `ALBUM-UI.md` §9.2).

---

## 6. Time, and a progress bar, with no divide (A6, A7)

The ARM7TDMI has no divide, and no `__aeabi_*div*` may appear on the playback or UI path (AP-2 checks
the linked image). The clocks are powers of two:

| quantity | how (at 2¹⁵ = 32,768 Hz; 2¹⁴ at 16,384) | cost |
|---|---|---|
| seconds | `pos >> 15` | 1 cycle |
| frame ↔ sample | a shift by `log2(frame)` | shift |
| `ALVZ1` tick (§8) | `pos >> tick_shift` (a tick is 1/32 s: shift 10 at 32,768 Hz, 9 at 16,384) | shift |
| mm:ss | `m = (sec * 0x4444445) >> 32; s = sec - m*60`, exact for `sec < 2^20` (host-tested) | ~10 cycles |
| elapsed in a track, and its total | `pos - start`; `n_samples` from `ALBM1` | 1 sub |

**The chrome shows `elapsed / total`** (re-ruled 2026-11-20 from elapsed/remaining): `total` is the
number the manifest states and the list prints per row, so the surfaces agree by construction.

**The bar uses a bake-time reciprocal.** `ALBM1`'s track entry stores
`recip = floor(2^32 × bar_cells / n_samples)` (the host divides), and the ROM computes
`cell = (pos_in_track as u64 * recip) >> 32`: one `UMULL`, one shift. Bake-time assertions: `cell` is
monotonic, never reaches `bar_cells`, lands on `bar_cells − 1` at the last sample, and differs from
the exact quotient by at most one cell.

**The grid is declared per variant** (`bar_cells`, `bar_px`), with a floor of 16 cells: the ±1-cell
error is `100 / bar_cells` percent of the track, which the bake prints. Partial-fill pattern tiles let
a narrow bar have fine cells; the number of pattern tiles is the residues of `bar_px / bar_cells`
inside an 8 px tile plus the full tile, counted by the layout self-test.

**The declared `bar_cells`, `ALBM1`'s reciprocals and `layout.rs` must agree.** The cell count is
declared once in `layout_spec.toml`, generated into `layout::BAR_CELLS`, and passed to
`bar_recip(n_samples, bar_cells)` (`crates/gba-playback/src/nodiv.rs`); no shared crate holds a grid of
its own. Three checks keep them together: `bar-cells-disagree` and `bar-cells-out-of-range` at bake
time (§9.0), and `meta::parse`'s boot-time `Refusal::BarCellsMismatch`, the only check that catches a
stale `layout.rs` linked against a newer manifest (R11).

**The cell the ROM publishes is the capped one (2026-12-08, `CHROME-OBJ`'s first commit).**
`surface::BarCell::from_displayed_second` quantizes the position to the displayed second before applying
that reciprocal, so a bar move lands only on a pass where a clock digit changes, and below one second the
two agree on zero — no displayed second, no bar, the same reason the clock reads `0:00`. `from_samples`
is the raw conversion above and stays as the control leg. The cap changes only *when* a cell may move: it
cannot move the end-of-grid value the bake asserts, and it is inert on a track long enough that a cell is
already wider than a second (`bar_cells` seconds is where the two meet). Constraint, witnesses and the
finding about the closing track: `ALBUM-UI.md` §9.3; fixture: `make album-short-test`.

**AP-2 is the gate**: the bar cell and the printed elapsed derive from the same session-clock read and
never disagree by more than one cell; the displayed total is `ALBM1`'s `n_samples`, which the bake
cross-checks against the container and prints.

---

## 7. Album art (A8)

The constraint is palette, not pixels: 4bpp tiles pick 16 colours from an `Rgb15` palette.

**The pipeline** (`scripts/album_art.py`, stdlib, no Pillow): downsample the cover to a declared box,
order-dither (Bayer 4×4) before quantising, quantise to ≤ 15 colours per chosen bank, and emit 4bpp
tiles + a BG map + palettes into `ART1`. An off-palette colour is an error, never a nearest-match.
Palette entry 0 is transparent on the GBA, so cover pixels are kept off it (#257). The tracked fixture
cover is `assets/images/bioluminescent.jpeg`; a generated album's cover is the user's (RB-1).
Hardware conventions the tool satisfies: a 4bpp tile is 32 B, pixel *x* of a row is nibble *x* with the
low nibble on the left, a map entry is `tile | hflip<<10 | vflip<<11 | palette_bank<<12`.

**Legal boxes are derived from the variant; anything else is refused.** A box is legal when its
dimensions are multiples of 8 px, it sits inside the variant's scene region, and its tile count is
within `image_tiles` so the variant's `tile_budget` holds. On B the largest is 128×128, exactly
centred; 120×120 is legal on both variants.

**Full-bleed (`bleed = true`) is legal, not default.** Legibility is free (per-tile palette selection
composes bands over art with no blending), and ROM is nearly free (19.2 KB ≈ 1.5 s of ULI2 audio). VRAM
is the cost: 600 tiles cannot come from the 512-slot regular pool and spill into the affine pool, so it
is an AP-4 audit of pool state with an occlusion report (which rows sit under the bands, and what
fraction is never seen). Time is the other cost: a full upload is roughly 0.75–0.9 M c (scaled from
AP-0's 225-tile measurement, not measured), so it is only ever paid sliced.

**Cost.** 120×120 at 4bpp is 7.2 KB of ROM and 7,650 B of VRAM including the map (measured). Art and
reaction data are **carved out of the audio budget, never the other way round** (§10.1), and the bake
reports both.

**Modes.** `cover` (a still, one bank) is built. `cover+breathe` (a one-palette-per-frame hue or
brightness cycle, ~15 c a frame) and 8bpp art (one 256-colour bank, double the bytes; 8bpp full-bleed
cannot be allocated at all) are options, not planned work. Non-goals: video, per-frame art streams,
an art decoder.

---

## 8. Visualisation (A9): "like old Windows Media Player"

**Both halves have a first cut.** `ALVZ1` is baked when an album asks for `[viz] streams`
(`scripts/album_viz.py`), read by `crates/gba-viz`, and gated by `make album-viz-check`. The first
`VIZ` PR draws it two ways: §8.1's R1, the cover pulse, which the album sets with
`[viz] cover_pulse`, and R2, the palette meter scene. `make album-viz-test` is AP-6's runtime
witness for both. R3, a scrolling backdrop, was built and measured, withdrawn for want of authored
artwork, and **is back since 2026-12-09** with an authored picture (`assets/backgrounds/pirate-bg`),
opt-in per album with `[viz] backdrop` (§8.1). R4–R6 are scoped and not built.

**`VIZ` is closed for v1 (2026-12-09).** V1-U6 is met:
- the meter runs in real time on a GBA 001 and a GBA SP;
- a generated album configures it (`make album-generate`, `[viz]`);
- the with/without A/B in §8.1 prices it.

R4–R6 are deferred past v1 as **PV-14** (§17.2). They come back as new scenes in `ui/scene/` on the
same feed. R3 left PV-14 on 2026-12-09 (§8.1, "R3, the scrolling backdrop").

**The budget it has to fit.** On ULI2 the image's worst producer frame is 90.2 % of the period, so a
visualiser's per-period work fits inside the **4.8 points** under the 95 % rule (§10.2c). A
visualiser is per-period work, so the worst frame is the number, not the mean. A UI redraw can cause
audible splices with every headless term green (R1b: one 1 Hz text redraw, 104 late of 16,553 periods
on hardware), so AP-6 measures with the late/coalesced ledger, not underflows alone.

**Ruling: analysis is offline; the GBA only reads and draws.** The bake answers "what is the loudness,
the beat, the spectrum right now" once per album and writes a table the ROM walks. The format is
`ALVZ1`, specified in [`crates/gba-viz/README.md`](crates/gba-viz/README.md):

- **Opt-in, per album.** `[viz] streams = ["loud", "beat"]` in the album config (or the generator's
  album file). Without it the bake runs no analysis and ships an empty blob, so an album that does not
  want a visualiser pays no bake time and no cart bytes. The test album opts in.
- **Timeline: 32 ticks a second of album time**, on the manifest's album-sample clock. A tick is a
  power of two of samples (1,024 at 32,768 Hz, 512 at 16,384), so a position maps to a tick with a
  shift, never a divide (§6), and seek, skip and pause cost the reader one shift. The bake refuses a
  clock with no power-of-two tick (`viz-tick-not-shift`).
- **Streams**: `loud`, one **mono** 4-bit level per **pair of ticks (16 Hz)**, the louder channel
  and the louder tick of the pair, dB-scaled over the 24 dB below the album's own 99.5th percentile,
  instant attack, 20 dB/s release; `beat`, one bit a tick at the full 32 Hz, an onset flag from
  spectral flux with a 7-tick (~0.2 s) refractory period. `bands` (twelve log-spaced bands) is refused
  by name until a visualiser reads it (PV-8).
- **Why mono and 16 Hz (ruled 2026-12-08).** The first cut stored both channels at 32 Hz: 36 B/s,
  0.29 % of a 32 MiB cart for 45 minutes. On the test album the channels' levels were equal on 87 % of
  ticks and within one step on all of them, and halving the rate changed 20 % of levels, 3 % by more
  than one step; a display smooths a 16 Hz meter at its 60 Hz frame rate. The onset stays at 32 Hz,
  where a 62 ms error would show on anything that moves on the beat. A per-channel meter, if a
  visualiser wants one, is a separate stream an album opts into.
- **Size and time, measured on the 9.6-minute test album**: 6,959 B (12 B/s, ≈ **32 KB for 45
  minutes, 0.10 % of a 32 MiB cart**), priced in the bake's cart budget; the analysis takes about a
  second of a bake.
- **Cost on target**: one or two ROM reads per tick plus the drawing. AP-6 measures it.

Runtime analysis (a filterbank on the int16 tap) is an experiment, not the plan; if pursued it enters
as a second source behind the same reader and must not move the audio ledger.

`beat` is what makes any of them read as reactive. A sprite that hops on an onset, sleeps while paused
and startles on a skip costs one bit a tick.

### 8.1 The reactors (scope ruled 2026-12-08)

**Ruling: draw once, animate registers.** A changed map cell costs ~489 c (§10.1), and 4.8 points of a
ULI2 period is ~12,600 c, about 25 cells. So a visualiser draws its picture **once**, on entry or at
boot, and then moves only what the hardware moves for a few cycles: palette entries (a colour change
repaints every pixel that uses it), a background's scroll registers, the colour-effect unit
(`BLDCNT`/`BLDY`), and OBJ attributes. Tile rewrites during playback are the exception, and each one
is priced.

**Presentation: VBlank, never a commit.** agb writes scroll and blend only inside
`GraphicsFrame::commit`, which waits for VBlank first, and §5.7 forbids a per-frame commit during
playback. So the main loop runs a platform-free reactor once per video frame and publishes a small
shadow. The vblank handler presents it inside its audio-clock bracket, so the grace term prices it
(`REARM_GRACE_SAMPLES`). The handler integrates the pulse decay, so it stays smooth when a decode
frame spans several video frames. agb's commit rewrites the blend registers (and every shown
background's scroll) from its own frame, so the surface **re-publishes the shadow right after each
commit**, inside the same VBlank. This is `CHROME-OBJ`'s ruling 1, applied to registers (§11 note (5)).
Palette RAM is written directly; agb rewrites palettes at a commit only when the frame owns a copy,
and this app's frames never do.

**Ruling: no generated artwork (2026-12-08).** This project bakes the art an album brings and the
art the repo tracks as authored sources (`.aseprite`, the cover); it does not ship pictures drawn in
code. Lamp shapes and fills are not pictures: the meter's segments are solid 7 × 8 blocks, the same
kind of tile as `chrome.rs`'s fills and bar patterns. A backdrop, a pattern or a character is a
picture, so a reactor that needs one waits for authored artwork.

| | reactor | streams | what moves | per-frame cost | memory | status |
|---|---|---|---|---|---|---|
| R1 | **cover pulse**: the `art`/`title_card` scene layer (BG1) brightens on each onset and decays over 5 frames. `[viz] cover_pulse` = `off` (the default) / `subtle` / `medium` / `strong` sets the peak `BLDY` (0 / 2 / 5 / 9 of 16) and whether loud passages raise a floor (`medium` and `strong` only) | beat (and loud, for the floor) | `BLDCNT`, `BLDY` | 2 register writes | none | **built, configurable** |
| R2 | **palette meter**: the `meter` scene (kind `viz`), fifteen segments each side of the centre in one 4bpp tile each; segment *n* is entry *n* of the `viz` bank, so a level is a colour write, with a peak-hold lamp and a beat flash | loud, beat | 15 palette entries, only when the level/peak/flash moved | ≤ 15 palette writes | 15 BG tiles, one bank, 180 cells drawn on entry (one content batch) | **built** |
| R3 | **scrolling backdrop**: a picture on BG3 behind every scene, drifting at a speed `loud` sets and moved on the beat | loud, beat | `BG3HOFS`, a few palette entries | 1 write a frame, 15 on a flash | the picture's tiles (an album-scoped pool term), one bank, one screenblock | **built, configurable** (2026-12-09): `[viz] backdrop`, `backdrop_speed`, `backdrop_pulse`, `backdrop_motion` (`music` or `steady`, 2026-12-10); off unless named (below) |
| R4 | **colour-cycle field**: an authored indexed picture whose colours are rotated at a speed `loud` sets and flashed on a beat | loud, beat | up to 15 palette entries | 15 writes | the picture's tiles; a full-region image needs a residency ruling (R14) | scoped; needs authored artwork; **deferred past v1 (PV-14)** |
| R5 | **beat critter**: a sprite that bobs, hops on onsets, sleeps while paused | beat, loud | a few OAM entries | 8 B per entry | a sprite sheet in OBJ VRAM; its entries, tiles and banks become a term in the derived OBJ reservation (§11 note (5), ruling 4) when it is scheduled | scoped; after `CHROME-OBJ`, from an authored `.aseprite`; **deferred past v1 (PV-14)** |
| R6 | **scrolling history**: a strip of recent loudness, one new 16-cell column per 16 Hz level, scrolled smoothly between | loud | one column per 4 frames + a scroll | ~2,000 c a period, estimated | one screenblock, ~16 level tiles (lamp shapes, like the meter's) | scoped; the one tile-writing reactor; **deferred past v1 (PV-14)** |

`skyline` (twelve bands, PV-8) is R4–R6's sibling and waits for the `bands` stream.

**How R1 and R2 fit together.**
- **Without `[viz]` nothing changes.** The meter is out of the `L`/`R` ring (`SceneId::cycles`), and
  the vblank handler presents nothing. `cover_pulse` without `streams` is refused
  (`viz-style-without-streams`), and so is a pulse without the `beat` stream (`viz-style-needs-beat`).
- **With `[viz]`, the ring gains the meter** between `title_card` and `blank`, so the replay scripts'
  walks are unchanged. The cover pulse is a separate choice, and off unless the album names a level.
- **Playback state.** Paused reads level 0 and no onset: the meter falls, the pulse settles with no
  floor, nothing kicks. A seek or a skip reads only the new tick (`viz::feed::onset_between`), so it
  never fires a burst of stale beats.
- **Where the code lives (2026-12-08).** A visualiser *scene* is a file in `ui/scene/` beside the list,
  owning its model and its drawing: the meter is `ui/scene/meter.rs`. `crate::viz` is only what every
  visualiser shares:
  - `viz/feed.rs` turns the album position into one `Reading` a video frame (level, onset, frames)
    and holds the pause and seek rules;
  - `viz/pulse.rs` is the cover pulse, an overlay rather than a scene;
  - `viz/shadow.rs` is one palette run for whichever visualiser scene is up, plus the pulse's
    registers;
  - `viz/arm.rs` has the two hooks.

  `ui/scene/live.rs` is the one dispatch from the scene on screen to the scene that reacts. Only the
  meter runs while it is up, and it starts fresh on each entry. The ROM main supplies only what it
  alone knows: the frame, the transport, the position, the scene and the clock. A new visualiser scene
  is a file with `react(&mut self, &Reading, &mut PaletteRun)` plus one arm in `live.rs`. Dispatch is
  static (`match`, no `dyn`). After the move, `update_worst` read 4,602 / 3,072 c on ULI2 and
  4,582 / 3,295 c on FLAC, unchanged within noise; `.iwram` stayed at 26,120 B.
- **The verdict takeover** stops the presentation and clears the colour-effect unit first.
- **Memory.** The `viz` kind's tiles are a pool term (`layout::POOL_VIZ` = 15, the meter's lamps), so
  variant B's audited sum is 476 / 512.
- **The test album** names `cover_pulse = "medium"` so every product ROM gate runs the pulse.

**Measured (2026-12-08, mGBA, product album, `make album-viz-test`: the gate script with the meter on
screen from frame ~200 to the end and the test album's `medium` pulse).** On ULI2: `underflows=0`,
`coalesced=0 late=0`. The vblank handler's worst bracket is 2 samples of its 16-sample grace. The
producer frame's worst is **235,520 c**, the same figure W3.5 recorded before the visualiser existed.
The reactor read 21,395 of 21,401 presented frames, kicking 2,415 onsets, and the meter reached
level 15. The FLAC arm (`BACKEND=flac`) passes too:
- **Cost:** its producer frame is 1,149,952 c, against 1,155,072 c with no visualiser on
  `album-paint-test`'s FLAC leg, which is run-to-run noise. The handler's worst bracket is 1 sample.
- **Reading rate:** a FLAC decode frame holds the loop for up to 5 video frames, so the reactor
  reads less often (13,401 readings).
- **Onsets:** onsets inside one reading collapse into one kick (1,903, against ULI2's 2,415).
- **The pulse still decays smoothly**, because the handler steps it every frame (21,419 presents).

**The main loop's share, printed (`update_worst=`, added 2026-12-08).** The `viz:` row prints the
per-frame main-loop work — the feed's reading (blob reads, onset scan) and the scenes' `react` — as
`update_worst=… update_mean=… preempted=… period=…`, so a rise in the pass is attributable to the
visualiser or ruled out, not bisected. The bracket is read to the CPU cycle (the audio clock plus
timer0's position in its sample; no new timer). It is wall-clock, so a bracket an interrupt lands in
— the audio period IRQ or the vblank handler — is counted in `preempted` and kept out of the
figures: the first unfiltered run read a 37,351 c worst, which was the audio IRQ, not this code.
Measured: **ULI2 4,656 c worst / 3,081 c mean, 253 of 21,397 preempted; FLAC 4,626 c / 3,234 c,
154 of 13,389.** `album-viz-test` requires the worst ≤ 2 % of the run's period (5,242 c on ULI2, so
the margin there is ~11 %) and `preempted` ≤ 5 % of updates. The handler's share is already inside
the vblank bracket the `input:` row gates.

**Accepted: on FLAC the meter moves at the main loop's rate (ruled 2026-12-08).** The meter's colours
are computed in `Meter::react`, in the main loop, so on FLAC, where a decode frame holds the loop
for up to 5 video frames, the meter updates at roughly 13,400 of 21,400 frames and can step by more
than one level at once. Moving its fall into the vblank handler would make it 60 Hz on both codecs, at
the cost of palette maths inside the interrupt, which is the handler budget the audio shares. The cover
pulse already lives in the handler. ULI2, the product codec, reads nearly every frame, so this stays as
is; revisit only if FLAC becomes a product arm again.

**What `VIZ` relies on, and what it does not (agreed with `CHROME-OBJ`, 2026-12-08).**
- **Two named hooks.** `viz::arm::present` runs in the vblank handler and `viz::arm::republish` runs
  after every commit, because agb's commit rewrites `BLDCNT`/`BLDY`. They stay separate so the OAM
  path's matching pair can be driven from the same call sites with each owner attributable. Neither
  waits on anything (§11 note (5), ruling 2: no spinning in a handler that shares a priority with the audio).
- **No per-frame commit.** Nothing in `VIZ` needs a commit to happen each frame: the shadow is
  published from the main loop and presented by the handler, and the meter's 180 cells are painted once
  on entering the scene, inside the paint budget. When `CHROME-OBJ` makes chrome-only passes
  commit-free, nothing here loses its frame.
- **OBJ: no reservation.** `VIZ` uses no OAM entries, OBJ tiles or OBJ banks today, and asks for none
  in the derived OBJ reservation (§11 note (5), ruling 4). R5 asks for its own term when it is scheduled.
  Read OBJ headroom from that derived figure; do not restate a number here.
- **BG3 stays reserved**, and the foreground BG `CHROME-OBJ` keeps empty (C22) is untouched.

**The with/without A/B (2026-12-09, mGBA, AP-6).** One run pair per script and codec, the two arms
differing only in `[viz]`. The no-`[viz]` arm was a copy of `album.toml` with the section removed:
same audio, same encode, same layout. **Scripts:**
- *gate* is `album-test`'s script: the pulse is live on the cover and the meter is never entered;
- *meter* is `album-viz-test`'s: the meter is on screen from frame ~200. Without `[viz]` the same
  presses land on `blank`, so that run's meter assertions fail by construction and its figures still
  stand.

Both scenes are painted on entry inside the paint budget. Every run printed `verdict PASSED`,
`underflows=0` and `coalesced=0 late=0`.

| | ULI2 gate (with / without) | ULI2 meter | FLAC gate | FLAC meter |
|---|---|---|---|---|
| producer frame, worst | 235,520 / 235,008 c | 235,520 / 235,520 c | 1,149,952 / 1,149,952 c | 1,150,976 / 1,149,952 c |
| steady pass, worst | 518,144 / 520,704 c | 517,632 / 519,680 c | 1,223,680 / 1,219,584 c | 1,223,680 / 1,219,584 c |
| vblank handler, worst | 2 / 2 samples | 2 / 2 | 1 / 1 | 1 / 1 |
| `VIZ`'s main-loop share, worst / mean | 2,403 / 2,194 c | 4,602 / 3,072 c | 2,418 / 2,152 c | 4,582 / 3,295 c |
| main-loop passes, with / without | 413,445 / 501,539 | 399,096 / 499,308 | 1,507,945 / 1,608,012 | 1,483,415 / 1,605,441 |

**What it says:**
- **The audio path does not see the visualiser.** The producer frame and the handler's worst are the
  same with and without it, to within one sample of the clock (512 c).
- **The cost is visible in two places.** The main loop's idle passes fall by ~4–5 per video frame,
  the visualiser's ~2–3 k c a frame taken from time the loop spent waiting. And FLAC's steady pass grows
  by 4,096 c, the share landing inside one long pass. The ULI2 steady pass moved the other way by a
  similar amount, which is noise.
- **The meter's own share is ~0.9 k c a frame on average** (3,072 − 2,194 c on ULI2): the feed and the
  pulse cost ~2.2 k c with no meter on screen. The worst bracket, 4,602 c, is 1.8 % of the ULI2 period.

**On hardware (2026-12-09, AP-7a).** A generated album with `[viz]` on and the pulse off ran on a
GBA 001 and a GBA SP: on both, the meter works in real time as expected (the caller's witness). The
cover pulse was not on in that image. It is two register writes a frame inside the same present, and
the meter's per-frame palette run is the heavier write. Ruled sufficient for the data plumbing (the
caller, 2026-12-09).

#### R3, the scrolling backdrop: built, withdrawn, and back with authored art (2026-12-09)

**What we want.** A picture behind every scene that moves with the music: it drifts sideways faster
when the music is loud, slows to a crawl when paused, and moves or brightens on the beat. Checked by hand
(2026-12-08, the PR #269 ROM) it read as alive without costing the audio anything. What it lacked was
authored art: the only picture it had was a starfield drawn in code, so it was withdrawn. **It came back
on 2026-12-09** with an authored picture, `assets/backgrounds/pirate-bg.aseprite`, and with the album
choosing it (below, "How it is built now").

**How it was first built** (commit `6e975e2` on `feat/viz-reactors`; `viz.rs`, `surface.rs`, `chrome.rs`):
- **The layer.** BG3, §5.1's reserved background, at priority P3 under the art (BG0), the scene
  (BG1) and the foreground (BG2). `Painted::new` built it once at boot as a 32 × 32 regular
  background and showed it fourth, so agb numbered it BG3 and kept it in DISPCNT's mask.
- **The map.** All 32 map columns (a horizontal scroll shows the two the screen does not), in the
  region rows only; every other visible row got the transparent page fill, so the bands above and
  below never showed the picture. Stars sat on a fixed hash of `(x, y)` so the picture was the same
  on every boot and in the host preview. Drawing it at boot cost 640 cells, once.
- **Seeing it.** With a backdrop, the region's backing tile (`chrome::FILL_SCENE`) became transparent,
  so the backdrop *was* the backing behind every scene: the art, the list text, the card and the
  meter drew over it.
- **The motion.** The reactor set a velocity in 1/256 px a frame, a floor of 1/4 px plus 0.1 px per
  `loud` level (1.75 px at 15); the vblank handler integrated it into `BG3HOFS` every frame and added
  a 2 px jolt on each onset, so the drift stayed smooth when a FLAC frame held the loop for 5 frames.
  The post-commit re-publish put `BG3HOFS` back after agb's commit.
- **The beat.** The stars' brightest entry eased toward white on an onset: one palette word.
- **Its tiles** (4 then) were part of the `viz` pool term, so the BG pool read 480 / 512.

**What it measured.** With the backdrop, the meter and the pulse all live, mGBA's `album-viz-test`
booked `underflows=0`, `coalesced=0 late=0`, the handler's worst bracket 2 samples of 16, and the
ULI2 producer frame unchanged at 235,520 c; the FLAC arm the same at 1,155,072 c. Checked by hand it
sounded clean.

**How it is built now (2026-12-09).** The withdrawn version's plan for coming back, done:
1. **The art.** `assets/backgrounds/<name>.aseprite`: one indexed frame and layer, 256 px wide (the
   32-column map, so it wraps), exactly the region's height (128 px on variant B), opaque, at most
   15 colours after 5-bit truncation. `pirate-bg` is 256 × 128, 10 colours, **34 tiles** with flips
   folded.
2. **The bake.** `[viz] backdrop = "<name>"` selects one; `"none"`, the default, is no backdrop.
   `scripts/album_backdrop.py` reads it, refuses a wrong one (`viz-backdrop-unknown`,
   `viz-backdrop-invalid`), folds flips and emits the tiles, a map over the region's rows and one
   bank into `assets.rs` (`HAS_BACKDROP`, `BACKDROP_WORDS`, `BACKDROP_MAP`, `BACKDROP_PALETTE`). It
   deduplicates and nothing else: simplifying a picture is an authoring step (below). The tiles are
   an album-scoped pool term, `POOL_BACKDROP`, in the same `POOL_DISTINCT` sum as the cover, and an
   album whose sum passes `tile_budget` **does not bake** (`backdrop-tiles-over-budget`, checked before
   the encode). The test album's sum is cover 256 + text 188 + chrome 4 + meter 15 + bar 9 +
   backdrop 34 = **506 of 512**: a backdrop is the most expensive thing an album can ask the BG pool
   for, and with the largest cover box there are 6 slots left for anything else. (It was 510, with
   2 left, until `CHROME-ART-3` moved the item drawings out of the BG chrome term on 2026-12-10.)
3. **The album's other choices**, named levels as `cover_pulse` is: `backdrop_speed` (`still` /
   `slow` / `normal` / `fast`, default `normal`: the drift and the jolt at ×0, ½, 1, 2) and
   `backdrop_pulse` (`off` / `subtle` / `medium` / `strong`, default `off`: the picture's bank eased
   1, 2 or 4 eighths toward white on a beat, decaying over 5 frames; independent of the cover pulse,
   which uses `BLDY`). Either level without a backdrop is refused, a backdrop needs `streams`, and a
   backdrop pulse needs `beat`.

   **`backdrop_motion`** (added 2026-12-10, after the hardware run) is `music` (the default, the
   motion described above) or `steady`. Under `steady` the picture moves at one fixed rate while the
   transport plays, 1 px a frame at `normal`. While it does not play, it moves at the drift's floor,
   1 px every 4 frames. A beat never jolts it. `backdrop_speed` scales both rates. On a GBA, `music`
   read as jitter, and the cause is arithmetic as much as taste: its velocity is a fraction of a pixel
   that changes every frame, so the whole-pixel `BG3HOFS` steps unevenly, and each beat adds a 2 px
   jump on top.

   Every `steady` rate is a whole pixel per a whole number of frames, so every step is the same.
   The pause is read from the transport (`Reading::playing`), not from `loud`, so a quiet passage
   keeps the playing rate. The beat flash is `backdrop_pulse`'s and works under either motion.
   `music` stays built as the example a richer reactor starts from, and `album_viz_host` holds both
   motions. The test album is `steady`, and the ROM prints the backdrop's choices on a row of their
   own, `viz: backdrop motion= speed= pulse=`. They are not on the `viz: on` row, which is at the
   ROM's 256-character print limit: a key added there cut off the `backdrop_toggles=` term the gate
   reads.
4. **The ROM.** BG3 at P3, built once at boot from the map (`surface::backdrop_entry`, one rule for
   the ROM and the preview); the region's backing tile is transparent in an album with a backdrop,
   so the picture is the backing behind every scene. **All of the motion is in the vblank handler**
   (`viz/backdrop.rs`): the drift from the `loud` level and the onset kick the cover pulse's half of
   the shadow already carries, and the flash from a table the compiler builds (`FLASH_COLOURS`), so
   the main loop does no backdrop work at all. `BG3HOFS` is written on both hooks: every frame by the
   handler, and again by `viz::arm::republish` after agb's commit resets it.
   **`Select` hides and shows it** (ruled 2026-12-09, `ALBUM-UI.md` §11 U5): the press flips one bit
   in the shadow (`BackdropShadow::toggle`), and the handler writes the bank as one solid colour, the
   chrome palette's `chrome_light` (the region's themed backing, `HIDDEN_COLOURS`), or the picture
   again. No cell, map entry or layer changes, so the toggle costs one bank write and no paint. Hidden,
   the picture stands still (no drift, no jolt, no flash, no colour writes; ruled 2026-12-09) and
   comes back at the scroll it was hidden at, moving again from there. An album without a backdrop
   leaves `Select` unbound.
5. **The gates.** `album-viz-check` runs `album_backdrop.py --self-test` (the tiles, map and palette
   redraw the source exactly; both refusals fire) and `tile_merge.py --self-test`, and
   `album_viz_host` has the backdrop's legs (the map covers the region rows only, the drift and jolt
   per speed, the flash table, `Select`'s hidden bank and return); `album_ui_host` has `Select`'s dispatch; `album-layout-test` fits `pirate-bg` into the product pool and fires
   `backdrop-tiles-over-budget` one tile past it; the preview composites BG3, and the snapshots show
   it. The test album names `pirate-bg` (`normal`, pulse `subtle`), so every product ROM gate runs it, and `album-viz-test`'s script presses `Select` twice (frames 243 and 513) and requires `shown=true backdrop_toggles=2` on the `viz:` row.

**What it measured (mGBA, ULI2, 2026-12-09).** `album-viz-test` with the backdrop, the meter and the
pulse live: `verdict PASSED`, `underflows=0`, `coalesced=0 late=0`, the vblank handler's worst
3 samples of 16 (2 without the backdrop), the producer frame 235,520 c. `album-test`: `PASSED`, and
building the map adds ~0.3 M c to the boot (well inside AP-1's 1.5 s). **One finding:** the
visualiser's main-loop share (`update_worst=`) rose from 4,621 c to 5,416 c, over AP-6's 2 % (5,242 c),
although the backdrop puts no line in that path — the same with BG3 hidden, so it was the 42 KB
inlined ROM main's code generation moving, not work. The per-frame update is now an `#[inline(never)]`
function (`viz_update` in `album_play_main.rs`), and the share reads **4,803 c worst, 3,263 c mean**.
Owed: the hardware leg (AP-7a), by eye and ear on a GBA.

#### R3's budget: tile headroom and simplifying authored art (concept 2026-12-08, resolved 2026-12-09)

**Resolved 2026-12-09.** The artist redrew the ship (26 distinct tiles, from 94), and the sky and sea
were merged by `scripts/tile_merge.py --budget 34 --texture-colours 3` to 8 tiles (671 pixels
changed, all in the wave streaks; judged fine by eye by the caller). Both steps are commits of the
picture (`assets/backgrounds/pirate-bg.aseprite`), so the bake ships the drawing as committed and
only deduplicates it. **Ruled by the caller:** a merge is an authorship and taste question, so a
mechanical tool is fine, as long as it is deterministic and needs no understanding of what the
picture shows. `tile_merge.py` is that: palette indices, nearest-neighbour tiles, flips folded, ties
to the tile seen first; by default every tile may merge, and `--texture-colours K` keeps any tile
drawn outside the picture's K most-used colours exact. It is run by hand, never by the bake. The
two-layer format below (a mergeable layer and a kept one) is the natural next option if a picture
ever needs it; this one is one layer. What follows is the record of the first candidate.

**The candidate.** `assets/backgrounds/pirate-bg.aseprite` (added as `a838097`, moved out of
`assets/sprites/` by #269), as it was on 2026-12-08, before the redraw: a pirate ship on a sea
under a flat sky. Its format is right for a backdrop:
- 256 × 128 px, which is the 32-column map's width (so it wraps) and the region's full height;
- indexed colour, one frame, one layer, no partial alpha;
- 9 colours, distinct after the 5-bit truncation, so they fit one bank;
- fully opaque, with a seamless join where it wraps.

What it does not fit is the budget.

**The headroom.** The backdrop's tiles are a term in the shared 512-slot BG pool, which reads 476 on
the product album (the cover's image term is 256 of it). So a backdrop has **36 tiles** today. The
candidate has **240** distinct 8 × 8 tiles (224 with flips folded): 94 touch the ship, and 146 are
pure sky and sea, made distinct only by where the sea's streaks start.

**Simplifying authored art automatically (measured on the candidate, scratch tooling, not built).**
Greedy tile clustering: every distinct tile starts as its own representative, the one whose loss adds
the least colour error is dropped until the budget is met, and every cell is redrawn with its
nearest representative, flips allowed. Half a second on this picture.

| method | tiles | result |
|---|---|---|
| merge everything | 64 | the sea is fine; the bowsprit rope breaks, the bow's red trim is lost |
| merge everything | 36 | the sea is fine; the rope is gone, the sails smear |
| merge everything, ship colours weighted higher | 36 / 64 | worse: ship tiles are swapped for other ship tiles (trim on the hull, a mast fragment in the sky) |
| **merge only the sky and sea, keep the ship exact** | **102** (ship 94 + sea 8) | indistinguishable from the original at a glance (1,040 px changed, all in the streak pattern) |

Lessons:
- **Repeating texture compresses almost for free; a subject does not.** The ship is nearly all
  unique tiles, and merging those is what damages a picture.
- **The artist should mark what may be simplified.** Guessing by colour failed. The workable format
  is two layers: one the bake may merge (sky, sea, texture), one it keeps exact (the subject).
  Exact deduplication and flip folding are always safe; merging only where the artist allowed it,
  to a stated budget, with the changed-pixel count reported.
- **"No generated art" holds:** the source stays the drawing, and the bake repacks only what the
  artist marked, the same family of step as the cover's quantise and dither (`album_art.py`).
  This is to be ruled when the work resumes.

**Where a ~100-tile backdrop could live.**
1. **A larger BG budget for the backdrop.** The hardware addresses more tile memory per background
   than the project's 512-slot pool. Whether agb 0.25's allocator gives an app more is unchecked;
   this is the residency ruling R4 already owes (R14).
2. **The subject as sprites.** The texture stays a BG of a few tiles, which fits today's headroom,
   and the subject moves to OBJ: the candidate's ship is 111 × 93 px, 168 OBJ tiles of the 1,024-tile
   pool. OBJ priority 3 draws it behind BG0–BG2 and in front of BG3. The scroll moves it with the
   picture, and code re-places it across the 256 px wrap (OAM x wraps at 512). It is the bigger
   change and needs `CHROME-OBJ`'s OAM path. It is also the better fit for subjects that move on
   their own (R5's critter).

**Where an authored backdrop lives in the tree.** Not `assets/sprites/`: `album-sprites-check` audits
every `.aseprite` there as a sprite, and a 256 × 128 picture with no tags fails it
(`sprite-size-invalid`, `sprite-tag-missing`). Backdrops live in `assets/backgrounds/`, and since
2026-12-09 the bake checks the one an album names (size, layers, colours, opacity, and its tiles
against the album's pool), and `album_backdrop.py --self-test` checks every picture in the folder.

---

## 9. The bake tools (A3a, A3b, A13)

One code path, and the ROM is a pure function of the config:

```
album file + audio + cover ──► album-generator/generate.sh (RB-1, §9.2)
                                   │  derives examples/album_player/album-generated.toml
                                   ▼
album config ──► scripts/album_bake.py ──► per track: GAFP (FLAC) or one ULA2 stream (ULI2)
                                        ├──► ALBM1 + ART1 (+ ALVZ1, §8)
                                        ├──► src/assets.rs, layout.rs, glyphs.rs (generated, pinned)
                                        └──► make album-rom / album-player-rom ──► cargo ──► agb-gbafix ──► .gba
```

| tool | job |
|---|---|
| `scripts/album_bake.py` | The driver: reads the config and the layout spec, prepares and packs or encodes each track, writes `ALBM1`, runs the art tool and the layout generator (`album-layout-gen`), writes the generated modules. **Refuses before it writes**, and re-reads everything it wrote through the shipping parsers. `--check-only` (alias `--dry-run`) runs every refusal that needs no encode, in under a second, and writes nothing |
| `scripts/album_prep.py` | Prepares PCM at the declared clock, joins tracks onto one album timeline (`start_sample` / `n_samples`), reads tags (FLAC Vorbis comments, WAV INFO) and ASCII-folds titles (§5.5). Codec-blind |
| `scripts/gafp_pack.py` | Per-track `GAFP` for the FLAC arm: normalisation, the profile refusal, the `flac -d` differential, `--emit-pin` |
| `scripts/uli_prep.py` + `crates/uli-enc` | The ULI2 arm's prep and encoder, in-tree and byte-exact to the recorded oracle. The bake caches encoded streams under `examples/album_player/target/uli2-encode-cache/`, keyed by a sha256 of every input that decides the bytes (a hit is ~4 s; an uncached encode of ~10 min of audio is 7–9 min). `ALBUM_ULI2_NO_CACHE=1` forces an encode |
| `scripts/album_art.py` | Image → `ART1` (§7) |
| `scripts/album_glyphs.py` | The glyph atlas (§5.5a) |
| `scripts/album_generate.py` | The generator's helper: reads the album file, derives the config, names the ROM (§9.2) |
| `scripts/album_viz.py` | The prepared tracks → `ALVZ1` (§8): loudness and onsets on the album timeline. Runs only when `[viz] streams` names something |

### 9.0 The refusal register

**The rule that decides ownership: a step may refuse only facts about input its own tool can read.**
Each refusal has an id, so a test asserts on it by name. `album-layout-test` and `album-glyphs-test`
print which ids they fired and which they name without firing, with the reason.

| id | the condition | raised by |
|---|---|---|
| `layout-variant-unknown` | `[layout] variant` names nothing in `layout_spec.toml` | `album_bake.py` |
| `bands-not-tiling` | the bands do not tile 20 rows, or a box falls outside its region | `album-layout-gen` |
| `pitch-not-tileable` | an element's `row_px` is not whole tile rows, or is below the face's line box at its raster | `album-layout-gen` |
| `face-not-resolvable` | a declared face is not a tracked asset, or lacks its licence rows; the variant stops being product-eligible | `album-layout-gen` |
| `image-tiles-over-budget` | `image_tiles` + the text term + chrome art exceed the variant's `tile_budget` / `resident_scenes` (R14) | `album-layout-gen` |
| `art-box-not-derived` | `[art] box` is not one the selected variant derives | `album-layout-gen` |
| `scene-minimum` | a scene's declared minimum cannot be met (a list under ~4 rows; an art box outside its region) | `album-layout-gen` |
| `bar-cells-out-of-range` / `bar-reciprocal` | `bar_cells` below §6's floor or not whole pixels per cell; a track too short for its reciprocal to fit a `u32` | `album_bake.py` |
| `bar-cells-disagree` | declared `bar_cells` ≠ the `ALBM1` reciprocals' grid ≠ `layout.rs` | `album_bake.py` (`assert_bar_grid_agrees`); on target `meta.rs` (`Refusal::BarCellsMismatch`) |
| `title-fit` | the title box is narrower than the kept prefix plus the elision marker (an over-long title is a printed note, not a refusal) | `album_bake.py` |
| `chrome-skin-unknown` | `[layout] chrome` names a skin the selected variant does not declare (§11 note (5a)) | `album_bake.py` (`chrome_patterns.select`) |
| `chrome-pattern-unmapped` | a `[[chrome_pattern]]` does not name one role per distinct source colour (or per mark of its builtin): a merge is declared, never silent (§11 note (5a)) | `chrome_patterns.py` |
| `palette-contrast-below-floor` | a palette's ink misses the contrast floor on a surface role, or a pattern draws a role the floor does not cover (§11 note (5a)) | `chrome_palette.py` / `chrome_patterns.py` |
| `scene-boot-and-cycled` and the scene-schema refusals | the scene registry's `focus`/`enter`/`edge`/`cycle` fields (`ALBUM-UI.md` §6) | `album-layout-gen` |
| `atlas-face-ambiguous` / `atlas-face-not-truetype` / `atlas-not-on-pixel-grid` / `atlas-glyph-outside-cell` / `atlas-ink-not-matching-outline` | the atlas's input facts (§5.5a); the last is the rasteriser's own bug path, named and not fired | `album_glyphs.py` |
| `rate-bridge` / `frames-out-of-profile` / `n-samples-mismatch` | a declared rate that is not the build's clock; FLAC frames outside the encode profile; `ALBM1`'s totals ≠ the packed container's | `album_bake.py` / `album_prep.py` / `gafp_pack.py` |
| `clock-missing` / `clock-unknown` / `clock-not-admissible` / `clock-rate-key` / `rate-not-this-build-profile` / `backend-clock` / `track-backend` / `ula2-agreement` | the clock is declared by profile name per codec (Q22): absent for the selected codec, unknown, not admitted by the chain, given as a rate; a manifest for another build's clock; an entry whose backend byte disagrees; a `ULA2` stream that disagrees with the manifest | `album_bake.py`; on target `meta.rs` |
| `art-palette-count` / `art-off-palette-source` / `art-image-tiles-exceed` | an image needs more palettes than §5.4 allocates, has an off-palette colour, or exceeds the image term | `album_art.py` |
| `art-source` | the `[art] cover` does not exist; or, for a test album only (`[album] fixture = true`), it is not tracked in git | `album_bake.py` (`prepare_art`) |
| `out-rom-key` | the config names `[out] rom` (the ROM's name is the build's) | `album_bake.py` |
| `glyphs` | the selected variant has no derivable glyph atlas (variant A) | `album_bake.py --check-only` |
| `album-file-missing` / `album-file-syntax` / `album-file-key` / `album-file-value` / `cover-fallback` / `no-audio` | the generator's album file is absent, not TOML, has a key RB-1 does not accept, lacks a `title` or has a mistyped value; or a fallback finds no cover or no audio | `album_generate.py` |
| `title-slug-empty` / `audited-one-track` | the title has no ASCII letter or digit; `--audited` asked of a one-track album (removed by PV-1) | `album_generate.py` |
| `over-budget` / `over-track-count` | cart budget (album + art + viz + code reserve) exceeded; more than 32 tracks | `album_bake.py` |
| `viz-stream-unknown` / `viz-stream-not-built` / `viz-tick-not-shift` / `viz-source` | `[viz] streams` names an unknown stream, names one twice, or names `bands` (PV-8); the clock has no power-of-two tick of 1/32 s; a prepared track is not the album profile or is longer than `ALBM1` says | `album_viz.py`, through `album_bake.py` (`Config`, `prepare_viz`) |
| `viz-style-unknown` / `viz-style-without-streams` / `viz-style-needs-beat` | `[viz] cover_pulse` is not `off`/`subtle`/`medium`/`strong`; a pulse or a backdrop with no streams; a cover or backdrop pulse without the `beat` stream | `album_bake.py` (`Config`); `album_generate.py` passes the keys through so these are the refusals a user sees |
| `viz-backdrop-unknown` / `viz-backdrop-invalid` | `[viz] backdrop` names no picture in `assets/backgrounds/` (or an untracked one in a test album); `backdrop_speed`/`backdrop_pulse` is not a level, or is given with no backdrop; the picture is not one indexed frame and layer, not 256 px wide and the region's height, has a transparent pixel, or has more than 15 colours | `album_bake.py` (`Config`, `prepare_backdrop`), `album_backdrop.py` |
| `backdrop-tiles-over-budget` | the backdrop's tiles, added to everything else the album put in the BG pool (cover, text, chrome, meter, bar), exceed the variant's `tile_budget`. The album does not bake; a smaller `[art] box`, a simpler picture or no backdrop is its choice | `album_bake.py` (`VariantFacts.select_backdrop`), before the encode |
| `unused-viz-streams` / `audit-ceiling` | `ALVZ1` streams the chosen viz never reads; the album longer than the 16-bit period counter can audit (§10.4) | not built (`VIZ`) |

Known input gaps: a source that decodes to zero samples passes `--check-only` and crashes in the
ULI2 encode (#259); a title fold that drops characters is not warned about (#260).

**The bake is deterministic**: two runs on the same inputs give byte-identical generated files and
ROM (AP-5), and the generated assets record no source paths.

### 9.0a The configuration model (ruled 2026-11-26)

- **Two tracked masters, different scopes.** `layout_spec.toml` is the **variant library**
  (geometry, bands, elements, faces, art boxes, slots, banks, scenes), reusable across albums and
  gated on its own (AP-3). The **album config** is per ROM: metadata, `[[track]]`, `[out]`
  (backend, a per-codec `clock` table, `cart_bytes`), `[layout] variant` and `[layout] chrome` (names:
  a variant, and one of its declared skins, since `CHROME-ART-2`), `[art]`.
- **Scene data, geometry and code stay separate.** Data is album-scoped (`ART1`, `ALBM1`); geometry is
  spec-scoped; code is the crate. "Which scenes are included" has three meanings: declared (the spec's
  registry), implemented (the ROM's), shown (the cycle's filtered view).
- **Three generated scopes.** `layout.rs` is spec + face files only (album-independent); `assets.rs`
  is album-scoped (`ALBM1`, pins, `ART1`, the selected image term); `layout_report.txt` spans both.
- **The crate seam**: `crates/gba-scene` is the vocabulary a scene writes through (`Rect`,
  `Write`/`Writes`, `Source`); `crates/gba-art` is the `ART1` reader and `paint`.

A test album's config (`examples/album_player/album.toml`, abridged):

```toml
[album]
title   = "Bioluminescent"
artist  = "unknown"
year    = 2026
fixture = true                 # test albums only: the cover must be tracked (art-source)

[out]
backend    = "uli2"
clock      = { uli2 = "c32768", flac = "c16384" }   # per codec, by profile name (Q22)
cart_bytes = 33554432

[art]
cover   = "assets/images/bioluminescent.jpeg"
mode    = "cover"
box     = "128x128"            # must be a box the variant derives (§7)
dither  = "bayer2"

[viz]
streams = ["loud", "beat"]     # opt-in: omit it and the bake runs no analysis (§8)

[[track]]
file         = "assets/sound/bioluminescent.wav"
title        = "Bioluminescent Clip 1"
start_sample = 96000           # a clip, in the source's own sample rate
end_sample   = 2976000
```

The keys `[art] mode = "cover+breathe"`, `bit_depth = 8`, `[viz] streams = ["bands"]`, `[ui]` and `[game]` are refused by
name until the work that reads them exists.

### 9.1 The Make surface

All album targets are listed by `make help`. `BACKEND=uli2|flac` (default `uli2`) selects the arm, and
`ALBUM=` the config. Never run two album targets at once: they share the generated files.

| target | does |
|---|---|
| `make album-generate` / `-clean` / `-check` | the generator (§9.2) and its witness |
| `make album-bake` | the bake for the selected arm |
| `make album-rom` | bake → the **audited** image (`deep-audit`: re-decodes and folds content after the run; carries the memory gate) |
| `make album-player-rom` | the **player** image: no `deep-audit`, `product-start` (opens on track 0); its verdict says what it did not verify |
| `make album-test`, `album-card-test`, `album-list-test`, `album-paint-test` | AP-1/AP-2 and the UI legs: replayed key scripts in headless mGBA, on the selected arm |
| `make album-rom-test` | the image boots to its prompt (alias `album-uli2-rom-test`) |
| `make album-seam-test`, `album-pack-check` | the FLAC chain's host suites (they build the FLAC arm explicitly) |
| `make album-uli2-bake`, `album-uli2-pack-check`, `album-uli2-seam-test`, `album-uli2-test` | the ULI2 codec's fixture (`album_uli2.toml`) and its seam |
| `make album-geometry-test` | the clock/shape/codec pairing; compiles `--bin album-play` for the default and ULI2 features |
| `make album-layout-test`, `album-glyphs-test`, `album-preview`, `album-preview-check`, `album-sprites-check` | AP-3, the atlas, the previews, the sprite audit |
| `make album-clean` | removes the bake's generated files and the album ROMs (`make clean` runs it) |
| `make album-viz-check` | `ALVZ1`: the tool's self-test, the reader's unit tests, two byte-identical bakes, the host suite (§8) |
| `make album-viz-test` | AP-6's runtime leg: the card walk plus one `R` onto the meter, then the gate script with the reactors live: audio ledger, handler grace, producer frame ≤ 95 % of the printed period, ACT-1/2, and the `viz:` row (§8.1) |
| `make album-check` | The aggregate: not built |

`make clean` keeps the tracked configs and `layout_spec.toml`, and keeps the ULI2 encode cache
(`make clean-deep` drops it).

### 9.2 Robust building: the album you bring (RB-1 complete 2026-12-08; RB-2 next)

**RB-1 made §17's first clause true**: a ROM from a folder of audio and a cover with one command.
The user guide is [`album-generator/ALBUM-BAKE.md`](album-generator/ALBUM-BAKE.md), and the worked
album file is `album-generator/assets/README.md`.

**Two kinds of album (ruled 2026-12-07, Q23).**

- **Test albums** validate the tool: `examples/album_player/album.toml` and `album_uli2.toml`, both
  `fixture = true`. Their sources are tracked so a clone can re-run every gate. Moving them under a
  test directory with `test_*` names is #261.
- **Generated albums** are the product. Neither their assets nor their ROMs are ever tracked.

**How RB-1 works.**

```
album-generator/
  ALBUM-BAKE.md   the page: what goes where, what is derived, what is refused, the limits
  generate.sh     inputs in → config derived → the existing make targets → a ROM in build/
  assets/         the user's album file, cover and audio (only README.md is tracked)
  build/          <slug>[-flac][-audited].gba (gitignored)
```

1. `generate.sh` sources `.agents/env.sh`, runs `make toolchain-check`, then
   `scripts/album_generate.py derive`. That reads the **album file** (`assets/album.toml`: `[album]`
   with a required `title`, `artist` defaulting to `"unknown"`, optional `year`; `[art] cover`, else
   the single `cover.png|jpg|jpeg`; `[[track]]` entries in play order, else every audio file in
   file-name order), checks it against a key table (`album-file-*`), copies `[art]` (except `cover`),
   `[out]` and `[layout]` from the tracked test album, applies `--backend` and `--variant`, and writes
   `examples/album_player/album-generated.toml` (gitignored). It prints every decision it made.
2. `album_bake.py --check-only` runs every bake refusal before any encode, because the ULI2 encode is
   the expensive step.
3. One make call: `make album-player-rom` (or `album-rom` under `--audited`) with `ALBUM=<derived>`
   and `BACKEND=<arm>`. The ROM is copied to `build/<slug>.gba`; the slug is the ASCII-folded title,
   lowercased, with runs of other characters turned into `-`. The generator prints the path and what
   the image does not verify.
4. `--clean` runs `make album-clean` and removes the derived config, keeping `build/` and the encode
   cache; `--clean-all` also removes `build/`.

The generator is glue: it packs nothing and emits no geometry, so there is one implementation of
"make a ROM" (§12.1). `make album-generate-check` is its witness: an album file reproducing the test
album bakes byte-for-byte like `make album-bake` (`ALBM1`, `assets.rs`, `art1.bin`, `album.uli`),
the ROM lands in `build/`, `--clean` leaves only `build/`, a title-only album file gets the defaults
and fallbacks, and the named negatives fire (no album file, no `title`, an unaccepted key, a 33rd
track, and an untracked cover that is **accepted**). It runs in about 16 s on a warm encode cache and
re-bakes the test album last.

**Limits a user meets**, all refused by name before the encode: 1–32 tracks; an art box the variant
derives; 4 bpp, ≤ 15 colours, `bayer2`/`bayer4`; a clip's source must be `.wav` or `.flac` (its rate
and length come from the header); the clock is each codec's admitted default.

**What RB-1 deliberately did not do**, the starting list for RB-2: one crate and one layout-spec path
(the bake writes its generated modules beside the config, so an album directory elsewhere in the tree
compiles nothing); no layout variant choice beyond `--variant` naming a declared one; no clock other
than the codecs' defaults (`SAMPLE-RATE.md` §4); no per-album sprites, scenes, visualiser choice or `[game]` (an album file may ask for `[viz] streams`, §8);
titles stay ASCII-folded and the font stays the tracked face; the gates stay fixture-scoped (a
generated album buys a ROM, not a green `album-check`).

#### RB-2: per-album configuration (deferred past v1, high priority: PV-1, PV-2)

**RB-2's first item, ruled 2026-12-08: the boot screen is configurable per album, and a generated
album skips it.** The "press Start" screen becomes a per-album choice instead of a fixed property of
the layout. A generated album plays from power-on, as the ROM did before `BOOT`; the test albums keep
the prompt, because `album-test`'s `BOOT` leg asserts it.

- It changes what the ROM does at boot and what the bake emits, so it is a ROM and bake change, not
  generator glue. The config key, its build plumbing and its refusals (for example a skip asked of a
  layout whose ring needs the boot screen) are decided when it is planned.
- **Both of a generated album's images then open on track 0.** The audited image builds for a
  one-track album, `audited-one-track` is removed, and with no prompt the audited image reaches
  `verdict PASSED` headless with no key pressed. The test albums keep the gate's track-1 start.
- **The UI track owns the boot screen's spec** (`ALBUM-UI.md` §7), and #242 moves the boot scene into
  `ui/scene/boot.rs`. Sequence the two together.

**The rest of RB-2** opens the reconfigurable surface step by step: per-album scenes and sprites,
layout variants, `CHROME-ART`'s per-album skin (a declared tile menu plus four colours, §11 note
(5a)), the choice of visualiser, and an album directory anywhere in the tree (lifting item 1 above). Each step widens
the album file's accepted keys; a key the build would ignore is never accepted.

**RB-2 step: album folders, the scan and the ULI2 density (2026-12-10).** This step ships ahead of
PV-1 because it is generator glue plus one bake key, and it touches no ROM code.
- **Album folders and the scan.** An album is a folder in `album-generator/albums/` (gitignored). The
  folder scan (`scripts/album_scan.py`, `generate.sh --scan`) writes its `album.toml` from the tags
  and file names, with each value's source as a comment. Disagreements a person should check are
  written as `# check:` lines: tags against file names, repeated track numbers, several images.
- **The interactive loop** (`generate.sh --interactive`, `make album-generate-interactive`). It shows
  what the GBA will show: ASCII folds, shortened titles, the cover as drawn, and whether the album
  fits. It bakes only through `generate.sh`, so there is still one way a ROM is made.
- **The density key.** An album may lower ULI2's encode density with `[out] uli2_kbps`, from 32 kbit/s
  up to the product density. Above the product density it is refused
  (`uli2-kbps-above-product`), because the hardware decode cost was measured there. Below 32 it is
  refused as a probable typo (`uli2-kbps-below-floor`). Below the product density the fidelity cost
  is **unmeasured** (`ULI2.md` "Capacity"), and every surface that offers the key says so.
  Absent, the bake is byte-for-byte what it was: the product album's encode-cache key is unchanged.
- **The fit check runs before the encode.** `album_bake.py --check-only` estimates the cart total
  from the encoder's budget, which its stream never exceeds: measured 7,355,319 B against the real
  7,353,120 B on the product album. An album that cannot fit is refused before encoding
  (`over-budget-estimate`), and the refusal names the highest `uli2_kbps` that fits. The bake's own
  `over-budget` still judges the encoded bytes.
- **The split.** When the album does not fit at the product density, the menu offers one. It picks
  the fewest ROMs that each fit at the product density and hold at most `MAX_TRACKS` tracks, then the
  most even cut. Disc cuts are used when they cost no extra ROM. The split writes sibling folders
  `<folder> (i of n)/album.toml` that point back at the original's audio and cover. It is
  *recommended* (listed first) when the density that fits one ROM is below 64 kbit/s, the lowest this
  tree has baked. It does not cut inside a track, so a track longer than a cart has no split.
- **What is not measured.** A ROM at a lowered density was baked and host-decoded (64 kbit/s, 2
  tracks: the encoder wrote 239,780 of a 240,000 B budget). It has not been played on hardware, and
  no fidelity figure exists below the product density.

---

## 10. Budgets

Every row is measured, or says it is not. **Cycles, not wall time**: headless mGBA runs faster than
real time, so every timing claim is made in cycles and divided by 16,777,216 in the log. mGBA models
no ROM wait states or prefetch (R3), so hardware is stricter than every mGBA figure here.

### 10.1 ROM (32 MiB = 33,554,432 B)

| item | budget | basis |
|---|---|---|
| code, tables, headers, metadata | 512 KiB reserve | reserved before the encoder sizes the audio, so code growth never silently eats samples; the real figure is the linker map. **Was 256 KiB until 2026-12-11**, when the real figure was measured at 414,069 B (the listener image) and 420,053 B (audited) and a 45-minute album passed `over-budget` only to fail the link 91,684 B past the cart (`CODE_RESERVE_BYTES` in `scripts/album_bake.py` has the measurement) |
| `ALBM1` | ~64 B + 32 B a track + strings | §4.3 |
| `ART1` | 7–20 KiB | §7 |
| `ALVZ1` | 0 without `[viz]`; 12 B/s for `loud` + `beat` (~32 KB per 45 min, 0.10 % of the cart, measured); `bands` is not built | §8 |
| audio | the remainder, and the loser | art and viz take from the audio budget by rule |

At ULI2's ~102 kbit/s a 32 MiB cart holds about 43 minutes of audio; at FLAC's ~364 kbit/s on the
reference master, about 12 minutes (R2).

### 10.2 CPU per audio period

| arm | period | worst producer frame | headroom under the 95 % rule |
|---|---|---|---|
| **ULI2** (default) | 512 samples = 262,144 c | **236,544 c = 90.2 %** (§10.2c) | **12,492 c = 4.8 points** |
| FLAC | 560 samples = 573,440 c | a 2,048-sample frame is 3.66 periods; real music decodes at 23.7 % of audio time, 32.2 % total work, 35.8 % worst frame (§10.2b) | ample; the FLAC arm's constraint is that a frame is uninterruptible for 3.7–3.9 video frames (§4.4) |

**The rule (ruled 2026-12-04): an image's worst producer frame stays ≤ 95 % of its period, and the
late/underrun ledger stays at zero.** The claim that must survive is `underflows = 0`, `late = 0`,
`coalesced = 0` **with the UI, a scene changing, and a viz enabled, on hardware**.

| consumer | figure | status |
|---|---|---|
| UI: key read, position, bar, two text lines, palette fade | 1.89 % of a FLAC period (AP-0's `full` arm) | measured, a basic UI only |
| one 4bpp tile write via `set_tile` | 726 c disarmed; 1,096–1,242 c live; 917 c a cell in a whole-region change; an unchanged cell 407 c | measured (AP-0, AP-3b) |
| scene switch between resident scenes | 212,386 c (a 73 c priority store plus the frame) | measured (AP-3b L3) |
| whole-region rewrite, 600 cells | 550,437 c, 2.1 ULI2 periods | measured; never during playback |
| art upload, 225 tiles | 346,057 c whole, worst tile 6,998 c | measured; first show only, sliced |
| main-loop `commit` | §5.7's figures | measured (AP-3c) |
| viz reactors (R1, R2) | a reading a video frame in the pass, the present in the vblank handler | measured: producer frame unchanged (235,520 c), handler worst 2 samples of 16, the pass's reading 4,656 c worst / 3,081 c mean (`update_worst=`, 1.8 % of the period; §8.1, `album-viz-test`) |
| content fold on the push path | 553 underflows in 1,430 periods | measured once: never on the push path |
| post-audio proof + asset audit (`deep-audit`) | ~75 s of CPU on the FLAC fixture | measured; after the audio, audited image only |

### 10.2b Which FLAC decode row an album is budgeted against

`MEASURED_DECODE` (`scripts/gafp_pack.py`) holds one row at the product block size, `(2048, "fixed",
0)`, from a synthetic fixture. **Real music contains no FIXED-0 frames** (a 30 s slice encodes as
FIXED orders 1–3), and `-l 0` cannot force them. So the FLAC arm budgets against real music's
hardware row: decode 23.656 %, total work 32.208 % of a period, worst frame 35.831 %
(`flac-docs/measurements.md`). LPC is not an escape: `-l 4` measured 86.64 % mean of the frame and
marks the blob non-product. The FIXED-only constraint costs 1.8 % in size and ~18 % more decode
cycles than the fixture suggests (Q16).

### 10.2c The ULI2 arm's own producer frame (measured 2026-12-05; moved 2026-12-07)

**The budget row for an arm is that image's measured producer frame, not the codec bench's.** The
bench (`uli_bench`, 226,152 c = 86.27 %) bypasses the app's seam. Through the seam, the interleaved
int16 round trip cost 376,832 c (144 %); the planar form (§4.2 rule 4) landed lower than its
prototype:

| run (mGBA, the shipped ULI2 image) | worst producer frame |
|---|---:|
| `album-uli2-test`, gate script (**the row of record**) | **236,544 c (90.2 %)** |
| `album-uli2-test`, card script | 235,008–236,032 c |
| `album-test`, product album | 235,520 c (89.8 %) |
| `album-list-test`, product album | 234,496 c (89.5 %) |

`FrameCostModel::ULI2.worst_frame_permille` is **902** (`src/pcm.rs`), asserted by
`album_uli2_seam_host`. The codec's real-time gate on the 12-track `cross` corpus reads 79.0 % worst
on the decode path, in line with the reference master, so the margin does not depend on the test
material. Treat 4.8 points as an upper bound on hardware; the margin-to-failure sweep (PV-7) is the
instrument if a UI item needs more.

### 10.3 RAM

| pool | size | today (ULI2 product image) | notes |
|---|---|---|---|
| IWRAM | 32 KiB | `.iwram` **26,120 B**, leaving **6,392 B of stack** | code pinned there, hot state, and the stack: one budget |
| EWRAM | 256 KiB | **129,312 B** | data, `.ewram` tables, `.bss`, the heap, the ring |
| VRAM | 96 KiB | §5.1 | BG tiles + maps + OBJ tiles |
| OAM | 1 KiB | the focus ring | 128 entries |

**Audio first** (U6, ruled 2026-11-14): the IWRAM budget goes to code, hot state and stack, and UI
affordances are the slack.

**The memory gate** runs on every `make album-rom` build: `.iwram` ≤ 32,768 B and EWRAM ≤ 262,144 B,
by placed region (`size -A`, `.ewram` included).

**`.iwram` and the stack are one budget.** The BIOS leaves `SP = 0x03007F00`, so every byte `.iwram`
claims comes out of the stack, and an overrun lands inside the placed statics and presents as
`Jumped to invalid address`. The ROM compares SP with `__iwram_end` at `main`'s entry and refuses by
name, but that sees `main`'s frame (2,432 B since 2026-12-07), not the deepest call: the boot's first
`start_track` goes ~1.96 KB below `main`, so the measured worst is ~4.4 KB of 6,392, about 1.9 KB free
(V1-C2). Gating the high-water mark on every build is PV-13 (#238).

**Placement follows the access class, and moving data is a performance change** (`AGENTS.md`
gotcha 13). Cold buffers (`Writes`, `Surface`, the run ledgers) moved to EWRAM for free; the per-frame
`Producer`/`Source` cost +33,792 c on the worst pass when moved (+8.2 points of the ULI2 period), so
they stay on the stack. The ULI2 `Producer` borrows its `Uli2Source`; the FLAC arm keeps it by value
(the borrow cost +22,528 c there, #239). The largest single resident is `Writes` (`[Write; 600]`,
3,608 B), sized for a full-screen paint (#232).

### 10.4 The 16-bit period counter

The audio-time instrument is a 16-bit hardware counter (timer2 cascaded from timer1, one tick a
period), which rolls at 37.4 minutes on FLAC. Playback, the screen and the manifest never read it: the
UI runs on `committed_samples`, a 32-bit album-sample count (~36 hours at 32,768 Hz). After the roll the
ROM stops reporting duty-cycle shares rather than divide by a wrapped clock. **Ruled 2026-11-14:** one
`u32` session clock in `.iwram`, incremented in the period IRQ (4 bytes, one load/add/store a period),
keeping timer3 free.

### 10.5 The pre-audio path (measured 2026-11-16)

**Verification cost may never sit in front of the speaker.** A check whose cost is proportional to the
cart belongs in the bake, a host gate, or after the audio. Boot may read O(album structure + a fixed
per-track window), never O(album bytes). The first album ROM broke this (52.56 s of silence before the
first sample, invisible headless), so `ALBM1` v2 folds structure at boot and a bounded per-track
tripwire (32 KiB / 4 KiB), with `boot_audit_bytes < 1 MiB` asserted on the host. The full asset fold
is a post-audio audit in the audited image only.

Since `BOOT`, `album-test` gates the player's own boot work, `total − wait` (the prompt's frames
excluded), at **1.5 s = 25,170,000 c**; measured 12.78 M c on the product album. A 32-track album would
need the per-track windows shrunk.

### 10.6 The paint budget: what one main-loop pass may carry (landed 2026-12-04 as UI-5)

**The rule: a pass carries a producer frame or a large scene paint, not both.** A pending scene entry
is painted on a pass whose producer block pushed nothing, forced within **20 video frames** (applied
one pass early, since a pass cannot be preempted), and spread under a cell budget when the ring is
below the prefill depth. The behaviour half is `ALBUM-UI.md` §9.2.

**The cell budget is derived**, not chosen: whatever a pass writes must fit the steady pass bound
less the worst steady pass, less one commit, at 917 c a cell. On the FLAC arm (where it was derived):

```
2,007,360 − 1,211,392 (worst steady pass) ≈ 796 k c of headroom
796 k − 263,168 (worst commit)            ≈ 533 k c for cells
533 k / 917 c a cell                      ≈ 581 cells  →  PAINT_CELLS_PER_PASS = 570
```

A scene entry is two batches (the 480-cell region fill and up to 256 content cells). A pass that
pushes nothing may paint a whole entry; a forced paint and every pass on a shallow ring are clamped
to the budget. The list's window repaint only fits whole on an idle pass. Slicing is a pass-length
tool, not a throughput win.

**Witness** (the ROM's `paint:` line; `ALBUM-UI.md` §9.2's ACT-1…4): `mixed_over=0`,
`wait_max ≤ 20`, the idle duty cycle `pushes ÷ video_frames`, and on a shallow ring `spread=1` with
`underflows=0`. On ULI2, short producer frames refill the ring before the deadline, so the shallow-ring
spread witness runs on the FLAC leg of `album-paint-test`. The tightest UI figure on ULI2 is the list
scene's `wait_max=19` of 20. A list cursor move during a skip's re-prime waits for the deadline
(#237, not a blocker): row-granular repaints would fix it.

---

## 11. Where the work stands, and what is next

The phase log that used to live here is in git history. What landed, in one table:

| phase | shipped | gate |
|---|---|---|
| 0 — probes | the UI, art, skip, render and present probes (`examples/album_probe/`) | AP-0, AP-3b, AP-3c |
| 1 — builds and plays an album | the feeder lifted into project source with `truncate()`; `ALBM1`; the `PcmSource` seam; the bake; skip, pause and seek | AP-1, AP-2, AP-5 |
| 2a — the surface | the band model, `layout_spec.toml` → `layout.rs`, the progress bar, the chrome and the text path | AP-3 |
| 2b — the region has content | album art (`ART1`), the title card, the scene registry, the list (`LIST`), the boot screen (`BOOT`), the focus model and ring (UI-0…UI-4), the paint budget (UI-5) | AP-3, AP-4, `album-list-test`, `album-paint-test` |
| 3 — the bake is a verdict | the refusal register (§9.0), `--check-only`, the generator (RB-1) | `album-layout-test`, `album-refusal-test`, `album-generate-check` |
| 4 — visualisation | `VIZ`: the `ALVZ1` timeline, the feed, the meter scene and the cover pulse (closed for v1 2026-12-09; R3–R6 are PV-14) | AP-6, `album-viz-check`, `album-viz-test` |
| 5 — hardware and the second codec | ULI2 as the product codec (W3, closed 2026-12-07), both units, both codecs, `PASSED` by ear | AP-7a, AP-7b |

**Open:** the rest of the UI ladder below, AP-7a's remaining hardware legs, and
Phase 6's reach items (§12). The v1 cut is §17.1.

**The rules the ladder is built on.** *(i)* The scene-kind vocabulary is closed and every kind is
statically derivable, so the budget is exact at bake time (§16, §5.0). *(ii)* Albums select names,
never numbers: `[layout] variant` stays an album's whole layout input, so AP-3's snapshot per variant
remains the gate. *(iii)* Refusal before panic, and determinism: pool exhaustion is a hardware panic
(R14), so no album may reach it, and art is built twice and compared like audio.

### 11.1 The codec arms' manifest decisions

#### W3.1 decision: one ULA2 album blob; `ALBM1` stays the app manifest (2026-11-27)

- **The ULI2 asset is one `ULA2` album blob**: tracks, titles, a seek table and one gapless stream,
  read by `crates/uli-playback`. Per-track blobs would discard the gapless join and the seek table.
- **`ALBM1` remains the application manifest**: metadata, the timeline the UI and session clock use,
  the bar reciprocals, and the pins. The bake cross-checks it against the `ULA2` track table and
  refuses a disagreement (§4.3).
- **FLAC keeps per-track `GAFP`.** The two are compile-time arms of one manifest reader, never a
  runtime branch above `src/backend/`.

#### W3.2 decision: what a non-GAFP backend puts in an `ALBM1` entry (2026-11-28)

Each rule is a refusal or a test.

- **The clock is declared by profile name, not implied by the backend byte** (Q22, `SAMPLE-RATE.md`
  §1b/§10; this replaced the original "a backend byte names a stream clock"). A config says
  `[out] clock = "c16384"` or `"c32768"` (or a per-codec table), the number is derived from the name on
  both sides of the seam, and `[out] rate_hz` is refused. Two repairs, two rules: a clock this chain was
  never measured at is the config's (`clock-not-admissible`); a manifest at a clock the reading binary
  does not play is `RateNotThisBuildProfile`, whose repair is a re-bake or the other build. A backend
  byte changing alone never produces a clock refusal.
- **Every entry names the album's codec**: byte 28 must equal the header's backend byte
  (`TrackBackendMismatch`). For `BACKEND_ULI2`, byte 29 (`max_fixed_order`) must be zero.
- **Fields that keep their meaning**: `asset_off`/`asset_len` address the one `ULA2` stream;
  `start_sample`/`n_samples` are ranges inside it and remain the timeline; `frames` counts the
  container's frames including frame 0, the decoder's preroll; `recip`, strings, the bar grid and both
  structure folds are unchanged.
- **Fields that stop meaning anything are declared, not reused**: the GAFP sub-block witnesses are
  emitted as zeros, and the host suite asserts so. ULI2's witness is one pair per entry,
  `[container n_frames, decoder EXPECTED_INT8]`, the same fold the codec's own gate uses. It is folded
  host-side by `album-uli2-seam-test` and on target by the audited image's post-audio audit, never at
  boot.
- **Three statements of a boundary must agree**: the config, the prepared sources and the container's
  track table (`rate`, `track-timeline`, `manifest-samples`).
- **The tools are passed, never guessed**: the bake takes `ULI_ENC_BIN` and `ULI_PIN_BIN` and refuses
  without them (`uli2-tool`).
- **The probe list is arm-specific**: `audit_mutations(rate_hz, backend_byte)` emits the other arm's
  clock and selector byte, and each host suite compares the list it applies with
  `assets::AUDITED_MUTATIONS` byte for byte.

`make album-refusal-test` is the arm-independent half of the register, and both pack gates depend on
it. W3.3's decision (the ULI2 arm is an adapter) is in §4.2b.

### 11.2 The UI ladder: what remains

The ladder's specification is [`ALBUM-UI.md`](ALBUM-UI.md) §9. Landed: UI-0…UI-4 (the focus model
and the ring), UI-5 (the paint budget, §10.6), `LIST`, `BOOT`. Remaining, and each is a v1 row in
§17.1: **`CHROME-OBJ`** (note (5) below), **`CHROME-ART`** (note (5a)), **`PAUSED-SEEK`** (landed and witnessed on hardware 2026-12-10) and
**`BADGE`**. `VIZ` closed for v1 on 2026-12-09 (§8). `PRODUCTION` (V1-U10) was delivered by RB-1. `CHROME-ART-1` (the palette) landed on
2026-12-09, and `CHROME-ART-2` (the patterns and skins) the same day; it left the BG chrome term at 8, so `CHROME-OBJ`, landing after it, derives its pool terms
(ruling 4) against an unchanged BG term.
`CHROME-ART-3` (the item drawings) follows `CHROME-OBJ`'s presentation module: the drawings are the
icons that module moves to OBJ, and their box size is an input to its derived reservation (note (5a)).
It landed 2026-12-10: four 16 × 16 drawings at `x0 = 21/24/27`, one object an item, and the BG chrome
term 8 → 4 (note (5a), step 3).

#### Note (5): `CHROME-OBJ`, the presentation path (shape ruled 2026-12-08)

The chrome's hot set (clock, title, state word, item icons, bar) moves to OBJ, presented by DMA3 at
VBlank, so a chrome-only change takes no `commit` and no VBlank wait (§5.7). Must not re-baseline: the
`Write` plan and cell geometry, the host geometry legs, or the list's BG model (30 × 8 = 240 cells is
more than 128 OAM entries).

1. **OAM has two owners, and the app re-publishes after any commit.** agb's `OamFrame::commit` writes
   its own slots and hides every slot above them, so any BG commit erases a table the app wrote. The
   ring stays on agb's object path in slot 0 (`focus_ring.rs` and `album-sprites-check` unchanged); the
   app's table is slots `1..N`; every `frame.commit()` is followed at once by a re-publish of that range,
   inside the same VBlank. One owner for all of OAM is blocked today because a generated sprite's tiles
   cannot be placed at an app-chosen index in agb 0.25.0; revisit when `CHROME-ART-1` emits raw tile bytes.
2. **One range shadow, and a write never races its own DMA.** The entry term × 8 B — **432 B for the
   derived 54** (the 448 B this ruling first wrote down was the hand-typed 56; nothing allocates either
   yet, and the code that does must read `layout::OBJ_CHROME_ENTRIES`), persistent, written
   sparsely. No double buffer (with sparse writes it is strictly more work). At write time, if DMA3 is in
   flight, mark dirty again and present next VBlank. The present is 108 words at ~8 c a word, **~864 c,
   ≈ 0.31 % of a video frame** (arithmetic from arms B/C and D2's measured coefficient, read at the
   derived entry term; no range-scoped
   present has run yet). The `obj:` row prints `deferred=`, which decides whether Phase 4 needs a second
   buffer. The product handler must not spin on the DMA: it shares a priority with the audio IRQ (§4.5).
3. **Nothing in this change belongs in IWRAM.** The shadow defaults to `.bss` (EWRAM). Owed: the A/B
   with the shadow in `.iwram`, reading the `obj:` VBlank cost and the pass and producer-frame worsts,
   and the memory gate re-run. Move the data only if the pair says to (§10.3).
   **The A/B, 2026-12-10: the shadow stays in EWRAM.** Same image (`make album-test`'s ULI2 gate build),
   one arm with the `obj-shadow-iwram` measurement feature. The `obj: present cost` row times each copy to
   the cycle in the vblank handler (`audio_cycles_now`; a bracket a period boundary landed in is counted
   as `preempted`, not timed):

   | | EWRAM (default) | `.iwram` |
   |---|---|---|
   | present, mean / worst | 973 c / 1,030 c | 434 c / 535 c |
   | vblank handler worst | 5 samples | 4 samples (grace 16) |
   | producer frame worst | 235,520 c | 235,520 c |
   | pass worst | 498,176 c | 497,664 c |
   | `.iwram` / stack under 0x03007F00 | 26,120 B / 6,392 B | 26,552 B / 5,960 B |

   Both arms `PASSED`, `underflows=0`, `deferred=0`, 555 presents. IWRAM saves ~540 c per present —
   about once a displayed second, 0.2 % of a video frame — and moves neither worst that the period or
   the pass bounds are written against; the handler's bracket keeps 11 of its 16 samples free in EWRAM.
   What it costs is 432 B of the stack, the budget gotcha 13 names as the tight one on this arm. The pair
   does not say to move it. The first measured present cost replaces the ~864 c arithmetic above (EWRAM's
   16-bit bus reads each word in two halves); revisit if a per-frame OBJ consumer (R5) presents every
   vblank, where ~1 k c a frame is the number to weigh.
4. **The OBJ reservation is derived from the spec, and the bake refuses what does not fit.** As it was
   ruled, `obj_chrome_entries = 56` / `obj_chrome_tiles = 206` were typed by hand and `obj-over-budget`
   audited that
   copy. Build the OBJ term the way the BG term is built: entries, tiles and banks from the declared
   `clock`, `keylabels`, `keyart`, `title_text` and `bar` boxes plus every `[[variant.item]]` at its own
   box size; refuse when the declared ceiling is below the derived value; emit the derived counts into
   `layout.rs` with `const` asserts; print them in the bake report. This is about declared geometry and
   pools, not strings: a long title stays a printed note.
   **Landed 2026-12-09 as a pre-term of (b)** (ruled that day: the derived reservation joins the cap as a
   term that rides *before* the module, because it moves no pixel and touches no presentation path — and
   it is the term `VIZ` needs settled, since the OAM pool is the one the visualiser spends). What it is:
   `VariantFacts._obj_term()` in `scripts/album_bake.py`, and the hot set is a **declaration** — every
   element and item in an **always-shown band** (§5.0's `always = true`: the chrome and title bands), which
   is exactly the set whose content changes while audio plays; the scene region's elements stay BG as this
   note's own ruling says. Two exclusions are arithmetic, not taste: an `art` element is a *container* for
   item cells (counting the box and its items would count them twice), and the band backdrops and region
   backing are BG fills, so they are not duplicated into OBJ VRAM — which is why this term and
   `chrome_derived` (the BG chrome term, 8) are deliberately different numbers. Object shape comes from the
   declared pitch: `row_px / tile_px` is the tile rows one glyph occupies, and at both shipped faces that
   is 2 = one 8×16 object per text column; at a 1-row pitch it is 8×8 per cell; a larger pitch takes
   ⌈rows/2⌉ objects per glyph. A `bar` element is 8×8 per cell of its box, an item one 8×8 at its own cell.
   **Derived, and now the number of record:** variant B **54 entries / 201 tiles / 30 on a worst line**
   against declared ceilings of 56 / 206 / 64; variant A 33 / 195 / 24. The parts are printed
   (`OBJ_GLYPH_TILES` + `OBJ_ICON_TILES` + `OBJ_BAR_TILES`) and the ceilings survive as
   `OBJ_CHROME_*_CEILING`, so the gap between what a layout asks for and what a variant will pay is
   readable. Two refusals, each with a leg in `--layout-self-test`: `obj-term-over-ceiling` and
   `obj-line-over-ceiling` (the register went 22 → 24 rows, all fired). The generated module re-asserts the
   same three inequalities as `const`, so a ROM build cannot carry a term past its ceiling.
   **Two places the prose was wrong, found by deriving it:** the worst scanline is **30, not 26** — the
   title element's two tile rows and the bar's row are the same two scanlines, and a per-line budget is
   spent by boxes that never touch; and the duplication is **201 tiles, not ~202**, because the glyph term
   is the atlas of the faces the *chrome* names, not of every face the variant draws (they coincide here —
   the chrome and the list share a face — which is why the old figure was nearly right). The bank term was
   the one part left declared: it counted the palette banks the chrome's elements *name* (text, and the
   authored art of the box each item sits in) and printed that against the declared `OBJ_CHROME_BANKS = 1`
   as a mismatch. **Ruling 4b found that this count answers a different question** — it is the BG *map* bank
   ids a `Write` names, and since `CHROME-ART-1` one generated table is loaded into more than one of them.
   It is emitted as `OBJ_CHROME_BG_BANK_IDS` now, and the OBJ bank count is derived (4b, below).
   `make album-test`'s `obj:` row prints the derived term, its parts, both bank figures under their own
   names, and the worst line, so the running artifact reports the same derived numbers the bake refused on.
   **Re-checked against `VIZ`, which landed the same week:** the meter is a `viz` *scene* in the **scene**
   band, so it is outside the hot set by construction, and its term is BG (`POOL_VIZ`, 15 tiles) — the
   derived chrome term is 54 / 201 / 30 with the meter declared or not, which is what §8.1's "OBJ: no
   reservation" line states as a fact about R1/R2. R5 (the beat critter) is the first visualiser that
   would add to this term, and after this ruling that is a spec edit and a ceiling, not a surprise in a
   run.

   **Ruling 4b — the index plan, landed the same day as the module's second pre-term (2026-12-09).**
   Ruling 4 derived the *counts*; a renderer still has to decide which cell owns which entry, and a table
   typed there would repeat the same mistake one level down — a count and a picture that agree by chance.
   So the plan is not a table the module will copy: it is the **same walk** that counted, handing out what
   it counted. For every hot element the bake records
   `[obj_entry_start, +rows × row_stride)` with `row_stride = wt × ⌈rows_per_glyph / 2⌉`, and
   `obj_rows_per_glyph` — the declared pitch in tile rows — so the entry and the object's height come from
   one number rather than two that happen to agree. Items take one entry each **after** the elements, in
   the declared item order, which is the order the item ring already walks. The handout starts after
   `obj_focus_entries`, not at 0: agb's managed object path keeps the ring's slots (`OBJ_ENTRY_FIRST`,
   `OBJ_ENTRY_LIMIT`), so the plan says which slots the app may write instead of shifting by one somewhere
   and hoping nothing collided. The generated module re-asserts all of it as `const`
   (`obj_entry_ranges_are_the_hot_set`): ranges contiguous and in element order, non-hot elements
   (`OBJ_ENTRY_NONE`) zero everywhere, each element's rows and stride equal to its own box and pitch, and
   the item block ending exactly at the derived entry count — so the module cannot be handed a plan that
   is not the count.
   Tiles are three contiguous blocks — the glyph atlas, the item drawings, the bar patterns — placed at
   the **top** of OBJ tile memory (`OBJ_TILE_BASE = 823` on variant B, `+201 = 1,024`), because agb's
   sprite allocator bumps upward from the bottom of that pool and the ring's tiles are allocated there:
   the two owners cannot meet, and that is arithmetic rather than a load order. Each block is a verbatim
   copy of a table that already exists, so the mapping is one add and there is no second index table:
   `surface::obj_entry`, `obj_entry_for_item` and `obj_tile_for_glyph` / `_icon` / `_bar` are the only
   places an OBJ index is named outside the generated module, and `chrome.rs` now asserts that its own
   icon run *is* the reserved block and starts where the plan offsets from. Six `album_surface_host`
   legs hold the plan where the module will read it — totality and disjointness through the mapping, not
   the table; nothing outside a hot box owns an entry; object heights that **add up to the declared
   pitch**; every mapped tile coming from a table that exists; the atlas at the top of the pool, out of
   the loader's reach; and the palette bank likewise. The floor moves 38 → 44 on the merged base — the
   38 is `CHROME-ART-2`'s own skin leg, not this note's. **Nothing moved:** the
   chrome still composites on BG, and `make album-rom`'s gate is unchanged
   (`.iwram` 26,120 B, EWRAM 129,420 — +108 B, the wider generated tables).
   The bank question ruling 4 left open is settled **for the OBJ side** by the same walk, and what it
   printed turns out to have been a naming error rather than an unresolved need. OBJ palette memory is a
   separate 16-bank space, and agb allocates sprite palettes by taking the first free bank scanning
   upward (`display/object/sprites/sprite_allocator/palette.rs:81-95`) — the focus indicator's palette,
   derived from the ring's own `.aseprite`, is one it allocates, so the ring's bank is a **low** index
   (bank 0 today). The plan therefore takes the chrome's bank from the **top**, `OBJ_BANK_BASE` (15 on
   the product variant), for the same reason the tile atlas is at the top of OBJ tile memory, and
   `OBJ_BANK_BASE >= OBJ_FOCUS_BANKS` is a compile error rather than a reading of what agb happened to
   allocate. How many banks the chrome needs is arithmetic, not a decision: its blocks are verbatim copies
   of BG bytes whose colour indexes are the single `[chrome_palette]` role table, one 4bpp bank holds 16
   colours, and the palette rule refuses a table wider than that — so `OBJ_BANKS_NEEDED = 1`, the variant's
   `obj_chrome_banks` is a **ceiling on a derived number** rather than a knob, and the bank's contents are
   `layout::CHROME_PALETTE` copied in at boot: 32 bytes once, a third copy of one table because the two
   address spaces are separate. The duplication this item buys is the 201 tiles, not that. The unit is
   named rather than assumed — `OBJ_PALETTE_ENTRIES` (16) is generated beside the count, and the generated
   `const fn` that places the bank is the thing that checks the role table fits it. What the assert
   compares against is the **declared** ring footprint (`OBJ_FOCUS_BANKS`, from `layout_spec.toml`), so the
   claim is only as current as that declaration: `make sprites-check` — which since #273 knows which
   `.aseprite` sources are BG (read by the bake as a `[[chrome_pattern]]`) and which are sprites, and
   reports the OBJ tiles and palette banks the sprite ones need — is where a second object would appear
   before that premise went stale. `surface::
   obj_palette_bank()` is the only place the bank is named outside the generated module, and the sixth
   surface leg holds both the placement and the "one bank is enough" premise — including that
   `chrome::PALETTE_TEXT` and `PALETTE_CHROME` are the same array, which is what makes one bank the right
   answer rather than a coincidence of two tables agreeing.
   What `CHROME-ART-1` left open is a **BG-side** question, and the bake now says so in its own names:
   the figure printed as `OBJ_CHROME_BANKS_NAMED = 2` counts the BG *map* bank ids the hot cells name —
   one generated table loaded into two of them — and says nothing about OBJ palette memory. Keeping two
   identical BG banks or setting one stays a palette decision (C20); the printed figures no longer invite
   anyone to "fix" a difference that is only a name. The one genuinely unthemed chrome colour is the focus
   indicator's own: its palette comes from `assets/sprites/focus-ring.aseprite` through `include_aseprite!`
   (3 colours + transparent, one bank — `make sprites-check` is the instrument), is not named by any role,
   and is not covered by `palette-contrast-below-floor`, while the ring is drawn on the chrome's own row.
   Whether to bring it into the theme is issue #275, deliberately outside this item.
   **Themed 2026-12-10 (#275, option (a) with (b)'s loading):** the spec's `[chrome_ring]` maps the
   ring's three colours, dark to light, onto `chrome_dark` / `ink_dim` / `accent` (the theme's accent,
   drawn by nothing before). It names `stroke = "accent"` and the roles the ring is drawn `over`
   (`chrome_dark`, `chrome_mid`, `chrome_light`). The bake holds the stroke to the contrast floor on each
   of those (8.19 / 6.71 / **4.63**:1 against 4.5) and refuses a skin whose chrome-band fill draws any
   other role (`palette-contrast-below-floor`). `accent` reaches only 3.2:1 on `bar_track`, which is why
   the ring is judged against what it is drawn on rather than against every surface.
   The bake emits `layout::CHROME_RING_TILES`. `focus_ring.rs` builds the sprite from them with
   `DynamicSprite16::from_bytes` and a `static Palette16` of `CHROME_PALETTE`, through agb's
   allocator, so the ring stays on agb's object path in slot 0 (ruling 1) and its `obj_focus_*` term is
   unchanged (1 entry, 4 tiles, 1 bank). No `include_aseprite!` call remains.
   The layout self-test's ring legs are three refusals: the stroke below the floor, a skin fill outside
   `over`, and unmapped colours. `album_surface_host` (51) checks that the ring draws only its declared
   roles, including its stroke, and never covers an item drawing's ink. `album-test` (ULI2) passes:
   producer frame 235,520 c, `.iwram` 26,120 B unchanged, boot surface setup +37 k c once (the sprite
   is now built at boot rather than linked).
5. **The freed foreground BG stays, empty.** Deleting it saves one map block nothing else can use and
   costs a DISPCNT change and several legs; keeping it costs one page fill and no per-frame cycles. Its
   buyer is AP-6's "each viz alone and paired with art": a BG-shaped viz over a cover needs a second
   region layer. The item cells go with the chrome's hot set (ruled 2026-12-08), so this layer draws
   nothing until a viz claims it (`ALBUM-UI.md` C22).
6. **The ladder.**
   - *(a)* **Arm D, landed 2026-12-08** (`present_probe`'s `present paced` and `present map_vblank`
     rows). Writes are 974–1,263 c a cell (480 cells = 2.16 video frames); the dominant cost of a
     frame-paced path is the `commit` wait; no row underflowed the producer. Presenting a 2 KiB map block
     by DMA from the handler costs 4,282 c (arm D2).
   - *(b)* **The product PR, undivided**: the OAM/atlas/VPAL/DMA module, ~~the derived entry table~~
     (ruling 4, landed 2026-12-09 as a pre-term — see ruling 4), a loop
     that stops committing for a chrome-only change, the `obj:` ledger, and the OBJ half of `preview.rs`
     with the surface legs (the preview snapshots change in the same commit, so it cannot be split). Its
     green: a chrome-only pass takes no commit, `commits=` on the `focus:` row falls, the producer and
     pass bounds hold or improve. **Two terms ride inside it (ruled 2026-12-08), cap first as a bisect
     point — and the cap has landed (2026-12-08), as this PR's first commit:** the bar cell is derived from
     the displayed second (`BarCell::from_displayed_second`, one call site; no latch, no state,
     `paint.last` and §4.5's witnesses untouched), and the test album is tracked as
     `examples/album_player/album_short.toml` (3 s, 2 s, 1 s, 0.5 s, 0.25 s, 10 ms clips of the tracked
     master, played through with `replay-script-a` at the ULI2 triple — the three ≥ 1 s tracks are kept off
     the end for the reason below) under **`make album-short-test`**: the name that was open is taken. It
     reads the new `bar:` row (`moves= max_per_second= fills= ends_short= final_cell=`); on the fixture
     that is `moves=3 max_per_second=1 fills=3 ends_short=0` with `underflows=0` and `PASSED` — three
     completions and three empty bars, which is §9.3's *two* claims (the bar follows the song and stands
     full at its end; at most one move a displayed second) rather than a rate alone. The same row on the
     product album reads `moves=167 max_per_second=1 fills=2 ends_short=0` and on `album_uli2.toml`'s gate
     and card scripts `moves=50 max_per_second=1`, all `[PASS]` and with the producer frame unchanged at
     235,520–236,544 c — on album-length tracks the cap is near-inert by arithmetic (§6), which is why
     the fixture, not the product run, is where it is proved.
     **Found wiring it:** an album's **closing** track publishes no end position — the display follows what
     reached the DMA and the drain ends when the ring empties — so a final frame is a *presentation*
     question, this PR's and not the cap's; §9.3 records it, and `final_cell=` is informational.
     **(b) landed 2026-12-10: the module, the loop, the `obj:` ledger and `preview.rs`'s OBJ half.**
     `src/chrome_obj.rs` routes each foreground `Write` the unchanged diff produces to the OAM entry the
     derived plan gives its cell (`chrome_obj::route`: one 8×16 object per glyph column keyed by its top
     cell — the atlas stores a glyph's rows as consecutive tiles, which is what a 1D-mapped tall object
     reads, so the lower row's write is `Covered`; an 8×8 per bar cell and per item; a blank column
     **hides** its object). The shadow is `ObjShadow`, 432 B in EWRAM (`.data`: its initial value is
     "every entry hidden"), written sparsely. The vblank handler presents it with one immediate DMA3 of
     108 words when it is dirty and the main loop is not inside a write; otherwise it counts a deferral
     and presents next vblank — it never spins. `Painted::commit` re-publishes the range right after
     agb's `frame.commit()`, which disables every slot it did not write. The boot upload writes the three
     tile blocks verbatim to OBJ tiles 823–1023 and `CHROME_PALETTE` to OBJ bank 15. The main loop
     commits only for a scene paint, a focus move (the ring stays on agb's path, ruling 1) or a write the
     OBJ path could not take (`Refresh::bg`, 0 on the product variant); the drain likewise. The takeover
     and every boot refusal stop the range first.
     **Measured (`make album-test`, ULI2, against `main` the same day):** `commits=` **570 → 17** (the
     17 are the script's focus moves), `chrome_only=553` passes changed the chrome and took no commit,
     `presents=554 deferred=0 bg=0`; producer frame worst **235,520 c, unchanged**; worst pass
     517,120 → **497,664 c**; the vblank handler's worst bracket **3 → 5 samples** of the 16-sample grace
     (the 108-word DMA is inside it); `underflows=0`, `coalesced=0 late=0`, `verdict PASSED`. `.iwram`
     26,120 B, unchanged. The `obj: present` row is read by `album-test`, `album-card-test`,
     `album-short-test` and `album-viz-test` (`album_obj_check`: a chrome-only pass, a present, `bg=0`,
     the shadow = derived entries × 8 B, and fewer commits than chrome-only passes). **The preview
     snapshots did not move**, and that is the witness rather than an omission: the plan expected them to
     change in this commit, but the OBJ composite is the BG composite pixel for pixel (a new
     `album_surface_host` leg draws every chrome batch both ways and compares), so `album-preview-check`
     is byte-identical through the OBJ path. Surface floor 44 → **49**. Also measured with it: `album-card-test`
     (`commits=20`), `album-short-test` (`chrome_only=21 commits=0`), `album-viz-test` (handler worst 5
     samples, producer frame 236,544 c), `album-geometry-test`, and `album-test BACKEND=flac` (`commits=17`,
     handler worst 3 samples) all pass. **ACT-3's FLAC script was re-timed** (ruled by the caller
     2026-12-10): the chrome's per-second commits had been slowing the post-skip refill enough for the `R`
     at frame 248 to be forced onto a shallow ring; without them the refill finished first and the entry
     painted whole (`spread=0`, `underflows=0`) — the rule working, with nothing left to witness. The FLAC
     arm's `R` moved to 240, which reads `spread=1 forced=2 max_cells=570 wait_max=17` again, as on
     `main`; the ULI2 arm's script and expectation are unchanged, and no gate term moved.
     **Found, not caused:** `album-list-test` is red on `main` too — the same run, number for number
     (`underflows=2` on the `→track 3` skip after the 960-cell list window, `FAILED LEDGER`) — so it is
     recorded here and left for its own fix. **Ruling 3's A/B ran 2026-12-10** (results under ruling
     3). (c)'s hardware run followed on 2026-12-10 (below).
   - *(c)* **AP-7a's legs**: the bus contention in §5.7's cost list, the ring's placement re-baselined
     with the 16 × 16 icons, and whether a bar that moves at most once a displayed second still reads as
     playing.
     **Run on hardware 2026-12-10.** The images were built from the (d) tree, which has the same app
     source, bake and spec as #278's head. Each ran the tracked `examples/album_player/album_hardware.toml`:
     the product album's two 30 s clips, with its cover, `[viz]`, backdrop, layout and per-codec clocks.
     They were built with `make album-player-rom`, so the content proofs are skipped and each run takes
     about a minute.

     **All four runs passed** (ULI2 and FLAC on both units; the caller's report). That is the sprite
     chrome's first run on real CPU timing and cartridge wait states, which mGBA does not model, so it
     is the hardware witness for §5.7's bus contention on both codecs.

     **The bar's cadence reads as playing** (the caller, the same day). It looks fine, but it jumps in
     visibly large steps on these clips. That follows from the arithmetic: 80 cells over a 30 s track
     is about 2.7 cells a displayed second, so each once-a-second move skips several cells. On the
     product album's 4.3-minute tracks it is about one cell every 3 s, the cap never binds, and each
     move is one cell.

     The caller's read is that the cap could safely go above 1 Hz. That is a possible follow-up to
     §9.3's cap, not a ruling. A faster cadence spends more presents (one DMA3 copy each,
     ~1,000 c, ruling 3's A/B), and its gate legs (`album-short-test`'s `max_per_second=1`, the surface
     cadence legs) would move with it.

     **Still owed:** the ring's placement re-baselined with the 16 × 16 icons. That needs `CHROME-ART-3`'s
     drawings, so it moves to that PR. The host half landed with it on 2026-12-10 (the ring on the box's
     own origin, 194 of 194 ink pixels inside its clear window; note (5a), step 3); the hardware look is
     what is still owed.
   - *(d)* **Follow-up: the bar centred on the title band (asked by the caller 2026-12-09).** On B the
     bar sits in the title band's lower tile row (pixels 136–143 of the band's 128–143). The aim is the
     band's vertical middle: the same 8 px bar moved **4 px up**, so it straddles the band's two rows by
     4 px each (132–139). This is a **position change only**: the bar keeps its full 8 px height and its
     9 patterns, and a styled bar (a thinner stroke, a patterned track, rounded ends) is a separate
     question nobody has asked. It is a follow-up to (b), not part of it: on BG the offset would cost two
     tiles a column (18 patterns, not 9), a two-row element box and two writes per moved column, all of
     which (b) replaces, so it is **not built on BG**. After (b) a sprite takes any pixel y, and the work
     is:
     - a declared per-element pixel offset in the spec (e.g. `dy_px = -4` on B's `bar`), applied where
       the sprite's y is computed (`y*8 + dy_px`);
     - `_obj_term()`'s worst-scanline count reading pixel spans, not tile rows, so an offset box is
       counted on the lines it really covers (B's 30 should hold: the title's 8 × 16 objects already
       cover both rows);
     - a bake refusal for an offset on an element still drawn on BG, rather than ignoring it;
     - `preview.rs`'s OBJ half placing the sprite at the same pixel y, and the snapshots re-baselined.
     Together with `CHROME-ART-3`'s 16 × 16 item drawings, this is the polish the chrome is owed after
     (b): small in cost, large in how finished the screen looks.
     **(d) landed 2026-12-10, as planned.** `[[variant.element]]` takes `dy_px` (B's `bar`:
     `dy_px = -4`), emitted as `Element::dy_px`, and `chrome_obj::route` adds it to the object's y.
     The cell, the `Write` plan, the entry and the tile are unchanged. `_obj_term()` counts screen
     pixel lines (the refusal text prints runs such as `y132..139 30`). B still derives
     **54 entries / 201 tiles / 30 on a line**, because the title's 8 × 16 objects already cover the
     scanlines the moved bar now spans. Two new register rows, each with a leg, are now fired by
     `album-layout-test` (**28 of 28**):
     - `offset-on-bg-element`: a `dy_px` on a scene or art element, which is drawn on BG.
     - `offset-leaves-band`: a drawing moved outside its band. A sprite is not clipped to its band.

     The preview needed no change because it reads each object's y from its attributes. Only the two
     boot snapshots moved, in pixel rows 132–135 and 140–143. The composite leg now holds an offset
     element to the map's ink moved by `dy_px`, and to the backdrop where the bar used to sit. A new
     leg checks that each bar column's object is drawn at its cell row + `dy_px`, at its own planned
     entry, inside the band. The surface floor is 49 → **50**. The ROM gates:
     - `album-test` (ULI2): `PASSED`, `underflows=0`, `commits=17`, producer frame 235,520 c,
       `bar: moves=167 max_per_second=1`.
     - `album-short-test`: `bar: moves=3 fills=3`; its producer frame of 250,368 c is the same on the
       (b) tree.

#### Note (5a): `CHROME-ART`, the chrome's look (scope drawn 2026-12-07)

`CHROME-OBJ` decides when pixels reach the screen; `CHROME-ART` decides what they look like. Neither
waits for the other, except at one step: `CHROME-ART-3`'s drawings are the icons `CHROME-OBJ` moves to OBJ
(see "The steps").

**Status, and where to pick up (2026-12-09).** Step 1 (the palette) is **done**. Its PR is
`feat/chrome-art-1`. The chrome's colours are a role table: `[chrome_palette]` in `layout_spec.toml`,
values in `assets/palettes/chrome.aseprite` (see `assets/palettes/README.md`), emitted by
`scripts/chrome_palette.py` into `layout.rs`. **Step 2** (the fill patterns and the skins) landed on
2026-12-09 on `feat/chrome-art-2`, stacked on step 1 (see "Landed" under step 2). **Step 3** (the
16 × 16 icons, at `x0 = 21/24/27`) landed 2026-12-10 on `feat/chrome-art-3` (see "Landed" under step 3),
and the focus ring joined the theme the same day (#275). **`CHROME-ART` is closed for v1 (2026-12-10):**
its hardware look was witnessed on a GBA 001 and a GBA SP (AP-7a), which closes V1-U9 (§17.1).
The bar's vertical centring on the title band is not a `CHROME-ART` step, because it moves pixels
rather than changing them, but it is the same polish and lands beside step 3: `CHROME-OBJ`'s
follow-up, note (5) step (d).
Gates for any step: `album-layout-test`, `album-preview-check` (re-baseline with `make album-snapshots`),
`album-pack-check`, `album-sprites-check`, and `album-geometry-test` for a change that reaches the ROM's
bin.

**The facts the scope rests on.**

- **The backdrop stays BG.** A BG tile is 32 bytes of palette indices, so one 8 × 8 picture tiled across
  a whole band is **1 slot and 0 cycles**, whatever its colour count. As OBJ the same band is 60 entries
  (or eight `32×16`; there is no `64×16` or 24 × 24 object) and ≈ 13.5 k c a present, because a present
  pays for every entry it shows. The OBJ pool is `VIZ`'s.
- **The BG pool is the constraint.** The product variant prints `pool_distinct = 476` of 512 (256 image,
  188 glyph, 8 chrome, 9 bar, 15 viz since `VIZ`): 36 free. With 16 × 16 item drawings as BG tiles the chrome term goes
  8 → 20 and the pool to **488, 24 free**. If the icons move to OBJ under `CHROME-OBJ` (the ruled
  destination), the chrome term falls instead. `chrome.rs` asserts the declared term against the tiles,
  so art and budget cannot drift.
- **Legibility is the real limit.** 21 of the chrome band's 30 columns carry glyphs, and §5.6's rule is
  about luminance. That is why today's fills are dark: a 50 % checker of `chrome_mid` on `chrome_dark`
  (the chrome band) and `chrome_light` at one pixel in four on `chrome_dark` (the title band). Since
  step 1 the leg is the bake's contrast floor: a pattern is drawn only in roles the floor covers.
- **Animation is priced, not free**: 489 c a changed cell; sixteen animated cells a period is 3.0 % of a
  ULI2 period, over §10.2's UI row on its own. Affordable forms are event-scoped, bar-rate, or OBJ.
- **The free 72 × 16 px `keylabels` box** draws the debug word only under `state-word`; it belongs to
  `BADGE`.

**The intent (the caller, 2026-12-07).** The chrome background is **one authored 8 × 8 picture tiled
across the band, or two for variability** (a 2 × 1 or 2 × 2 rule, or one picture per band): 1–2 BG slots,
0 cycles. Per-album means selecting which one or two declared pictures, and optionally the palette's
values, never generating pictures per album. Not authorised without a new ruling: a unique tile per cell, a
sprite backdrop, or animation.

**The axes and their prices.**

| what | BG slots | OAM | per present | verdict |
|---|---:|---:|---:|---|
| a new palette (the role table: 8 of 16 slots, banks 0–2) | 0 | 0 | 0 | fits; **landed** (step 1) |
| one or two authored 8 × 8 pictures, tiled | 1–2 | 0 | 0 | fits: the first cut |
| a menu of ≤ 12 patterns across all skins | ≤ 12 | 0 | 0 | fits |
| a repeating motif ≤ 4 × 2 tiles, or an ≤ 8-step gradient | ≤ 8 | 0 | 0 | fits |
| 2-tone icons; a second icon set | 0; 4 | 0 | 0 | fits |
| sprite accents, ≤ 8 | 0 | ≤ 8 of the 56 reserved | ~1.8 k c | fits, event-scoped |
| a whole band as sprites | 0 | 60, or 8 × `32×16` | ≈ 13.5 k c | fails |
| a unique tile per band cell | 60 | 0 | 0 | fails |

**Per-album selection.** Definitions stay in the spec: named chrome skins (`[[variant.chrome.skin]]`),
each naming a pattern per band and the region backing, optionally a palette source with the same roles,
and an icon set. An album selects one with `[layout] chrome = "<skin-id>"` (default: today's look, so
existing configs bake byte-identically), refused as `chrome-skin-unknown`. Or `palette = "derive"` takes
the colours from the album's own cover. Its guard, `palette-contrast-below-floor`, exists since step 1
and already refuses any palette whose ink misses the floor; `album_surface_host`'s palette leg
re-checks it in Rust. The skins are built since step 2 (pattern per band, and `[layout] chrome`); a
per-skin palette source, a per-skin icon set and `derive` are not.

**The steps.** No per-frame cost in any of them. Steps 1 and 2 can land before `CHROME-OBJ`; step 3 follows
its presentation module (ruled 2026-12-09), because its drawings are the icons that module moves to
OBJ, and each item's box size feeds the derived OBJ reservation (§11 note (5), ruling 4).

1. **`CHROME-ART-1`: the palette.** The `.aseprite` file's palette is the chrome palette. A bake step
   (not `include_background_gfx!`, ruled 2026-12-07: it runs inside `rustc`, cannot pick a per-variant
   skin, and its deduplication would override `chrome_art_tiles`) reads the tracked sources and emits the
   4bpp tiles, a generated `CHROME_PALETTE_*` `[u16; 16]`, and the **index remap** it applied, so a leg
   can assert each drawing survived the renumbering (same distinct ink count, same ink bounding box). It
   rounds to rgb15 (`(v + 4) >> 3`, clamped) and warns, never refuses, when a value moves
   (`chrome-palette-quantised`). `PALETTE_TEXT`/`PALETTE_CHROME` become reads of the generated bank; the
   §5.6 contrast legs re-baseline to the new values in this step. Chrome art reads banks 0–3. Gates:
   `album-layout-test`, `album-pack-check`, `album-preview-check`.

   **The roles and the theme (ruled 2026-12-09).** The palette is a fixed **role table**, so a later
   palette tool swaps values and never code. The layout spec's `[chrome_palette]` declares the roles
   (slot `i` is index `i`); the tracked `assets/palettes/chrome.aseprite` holds the values, one palette
   entry per role, in order, each named after its role. The roles are: 0 `transparent` (the
   hardware's transparent index; bank 0's value is the screen backdrop), 1 `ink` (text, icons **and the
   bar's fill**, merged on purpose), 2 `ink_dim`, 3 `accent`, 4–6 `chrome_dark`/`_mid`/`_light`, and 7
   `bar_track`. Slots 8–15 are free. The theme is dark **neutral** greys (R = G = B) under white ink,
   chosen fresh rather than taken from the sprites' tinted 32-colour palette. "Themed sensibly" is a
   rule, not a taste: every `contrast_surfaces` role must reach `contrast_floor` (WCAG 2 ratio, 4.5)
   against the ink on the displayed colour, or the bake refuses `palette-contrast-below-floor`. That is
   the id this note reserved for `derive` mode; it now guards every palette.

   **Landed 2026-12-09 (palette half).** `scripts/chrome_palette.py` reads the source through
   `sprite_audit.py`'s reader and `album_bake.py` emits `CHROME_PALETTE`, `CHROME_PALETTE_ROLES`, one
   `CHROME_ROLE_*` per role and the contrast terms into `layout.rs`. The bake also writes a
   `[chrome palette]` block into the layout report. `PALETTE_TEXT`/`PALETTE_CHROME` are that table, the
   tiles draw named roles (`chrome.rs`), and `NAVY`/`WHITE`/`SLATE`/`AMBER` are gone. The refusals
   `chrome-palette-unreadable`, `chrome-palette-roles` (count, order or name), the contrast floor, and
   the slot-0 rule fire by id in `--layout-self-test`, beside the `chrome-palette-quantised` warning
   (`album-layout-test`: "chrome palette legs fired: 6 of 6"). `album_surface_host`'s palette leg
   re-derives the floor in Rust and checks that every value a fill or the bar draws is a covered
   surface. Measured contrast, ink on: `chrome_dark` 17.76, `chrome_mid` 14.55, `chrome_light`
   10.05, `bar_track` 6.90 (the report's `chrome_palette_contrast_*` lines). `boot-1x.png` is
   re-baselined. **Not yet in it:** emitting chrome *tiles* from the `.aseprite` sources and the index
   remap. Both have their first consumer in step 2 (the fills) and step 3 (the drawings), so they land
   there, and the tiles stay `chrome.rs`'s tables until then.
2. **`CHROME-ART-2`: the pattern table and the skins.** The tracked 8 × 8 fills
   `assets/sprites/maze.aseprite` and `rounded-tile.aseprite` are its first sources. The menu is capped
   and audited; `album-preview-check` grows one snapshot per skin.
   **The fills are patterns, not pictures (ruled 2026-12-09).** Their authored colours are *not* kept:
   each source colour is remapped onto a role of the theme (the chrome greys, for a band fill), so a
   pattern reads as texture in whatever palette is current and swapping the palette re-themes it with no
   re-authoring. The bake emits the 4bpp tile and the index remap it applied (source colour → role), and
   a leg asserts the drawing survived it (same number of distinct inks, same ink bounding box). A pattern
   whose distinct colours outnumber the roles it maps onto is refused, not merged silently.

   **Owed (the next session's work list).** Nothing in it waits for a ruling.
   - **The four-colour pattern (ruled 2026-12-09).** `maze.aseprite` has 2 distinct colours and
     `rounded-tile.aseprite` has 4, against 3 chrome greys. `rounded-tile`'s darkest colour, the navy
     (34, 32, 52), is only its four corner pixels and is darker than everything else in the tile. It may
     map to the **darkest grey**, `chrome_dark`, merging with the shadow. It may instead map to any
     available dark role that is not a grey (slot 0, the backdrop, is the one there is today). Mapping by
     luminance, `rounded-tile` is: corners (34, 32, 52) and shadow (69, 40, 60) → `chrome_dark`, body
     (50, 60, 57) → `chrome_mid`, highlight (89, 86, 82) → `chrome_light`. `maze` is (34, 32, 52) →
     `chrome_dark` and (69, 40, 60) → `chrome_mid`. **So a merge is legal when the skin declares it**
     (the same role named for two source colours). A pattern with more colours than roles and *no*
     declared mapping is still refused (`chrome-pattern-unmapped`), never merged silently. The survival
     leg then compares *distinct roles* against the declared mapping's distinct roles, not against the
     source's count.
   - **The remap rule**: sort the source's distinct colours by luminance and map them, in order, onto
     the roles the skin names for that pattern (dark to light, a role repeated for a merge). Keep the order
     of the source's own lightness, so the drawing keeps its relief.
   - **Emission**: beside `scripts/chrome_palette.py` (same reader, `sprite_audit.read_aseprite` +
     `frame_rgba`), emit each pattern's 4bpp tile and its remap into `layout.rs`. Give `sprite_audit.py` a
     role per source (`bg`/`obj`), because it prices `maze`/`rounded-tile` as OBJ today; step 3 needs the
     same field.
   - **The spec and the config**: `[[variant.chrome.skin]]` (a new `VariantSpec` key) names a pattern
     per band and the region backing. A built-in default skin reproduces today's checker/sparse fills
     byte-identically. The album config gets `[layout] chrome = "<skin-id>"`, refused as
     `chrome-skin-unknown`, a new register row. `album-layout-test` greps the register count
     (`register rows fired: N of N`), so move that number with it.
   - **The pool term**: only the selected skin's patterns are baked into a ROM, so the chrome term is that
     skin's distinct tiles (1–2 per the intent above). `chrome.rs`'s `FILL_*` tiles come from the
     generated table, and the `POOL_CHROME_DECLARED` assert still ties them to `chrome_art_tiles`.
   - **Snapshots**: one 1× image + character grid per declared skin (`SNAPSHOT_STATES` in the `Makefile`),
     re-baselined with `make album-snapshots`.

   **Landed 2026-12-09 (`feat/chrome-art-2`).** The work list above, with these shapes:
   - **The menu** is the spec's top-level `[[chrome_pattern]]` (application-wide, like `[[face]]`),
     capped at 12. A row is either `source` (a tracked 8 × 8 `.aseprite`) or `builtin`
     (`solid`/`checker`/`sparse`, the procedural fills the chrome drew before this step), with `roles`.
     `scripts/chrome_patterns.py` reads a source through `sprite_audit.read_aseprite` + `frame_rgba`,
     sorts its distinct colours by WCAG relative luminance (ties broken on RGB) and maps them in order
     onto `roles`. A wrong count is `chrome-pattern-unmapped`. A role outside `contrast_surfaces` is
     `palette-contrast-below-floor`, because a fill is what text is drawn over. A transparent pixel in a
     source is refused (`spec`): a band fill is opaque. The bake packs each tile, unpacks it again and
     asserts the survival leg (same distinct-role count as the mapping, each role on exactly the pixels
     its source colours held).
   - **The skins** are `[[variant.chrome.skin]]`, each naming a pattern for `chrome`, `title` and
     `scene` (the region's backing). The page fill is not a skin's to choose. The first skin is the
     variant's default. A variant with `chrome_art_tiles > 0` must declare at least one. Both shipped
     variants declare `dither` (the pre-skin look: `checker_mid`, `sparse_light`, `solid_light`) and
     `tile` (`maze`, `rounded`, `solid_light`).
   - **The config**: `[layout] chrome = "<skin-id>"`, refused as `chrome-skin-unknown`. The register is
     **26 of 26** (`chrome-skin-unknown`, `chrome-pattern-unmapped`); 28 since `CHROME-OBJ` step (d)'s two offset rows.
   - **The emission**: `layout.rs` carries `CHROME_SKIN`, `CHROME_SKINS`, `CHROME_FILLS`,
     `CHROME_FILL_PATTERNS`, `CHROME_FILL_TILES` (the selected skin's three tiles) and
     `CHROME_FILL_DISTINCT`. The layout report gains a `[chrome patterns]` block with each remap.
     `chrome.rs` draws `FILL_SCENE`/`FILL_CHROME`/`FILL_TITLE` from the generated table; its `checker`
     and `sparse` builders are gone.
   - **The pool term is unchanged**: a skin fills the same three slots, so `chrome_art_tiles` stays 8 and
     `POOL_CHROME_DECLARED` needs no move. "Two pictures for variability" (a 2 × 1 rule per band) would
     add slots, and is not built.
   - **`sprite_audit.py`** gives each source a role: `--bg-spec <layout_spec.toml>` marks the
     `[[chrome_pattern]]` sources `bg`, which spend no OBJ tile or bank and need no tag.
     `album-sprites-check` passes it, and the summary falls from 22 to 20 OBJ tiles (`maze` and
     `rounded-tile` were priced as sprites before).
   - **Legs.** `--layout-self-test` adds "chrome pattern legs passed: 8 of 8": five spec refusals, each
     variant's default skin **byte-identical** to the pre-skin fills (written out as bytes, a second
     path), and `rounded-tile`'s ruled remap. `album_surface_host` adds
     `the_fills_are_the_selected_skins_patterns` (floor 37 → 38). `boot-1x.png` did not move.
     `boot-tile-1x.png` is new: `make album-snapshots` re-emits `layout.rs` per skin (`--emit-layout
     --chrome`) and puts the album's own back afterwards.
3. **`CHROME-ART-3`: the item drawings.** The 16 × 16 drawings are authored and tracked
   (`assets/sprites/{play,pause,prev,next}-icon.aseprite`, plus the redrawn `focus-ring.aseprite`). The
   ring coincides with the item box: its 10 × 10 centre is clear and every drawing's ink sits inside it.
   The pitch is adjacent (`x0 = 21/23/25`; 21/24/27 is the one wider step that fits `keyart`). Owed:
   - each `[[variant.item]]` box becomes 2 × 2 tiles;
   - remove the one-tile-per-item refusal (`ItemSpec.__init__` in `album_bake.py`, "an item's drawn
     cell is one tile"), and count the declared area instead of one tile an item (`chrome_derived` in
     `VariantFacts`);
   - `ICON_TILES` 4 → 16, `TILE_COUNT` 17 → 29, four-cell `paint_icons`/`draw_transport_icon`, and
     `focus_sprite_xy` at the box's own origin;
   - re-baseline `album_surface_host`'s one-drawing-per-item legs, AP-4's control-art leg and AP-7a (5);
   - composite each drawing at its cel's own offset, and add the leg that every ink pixel lies inside the
     ring's clear window (0 in the stroke, 194 of 194 inside today);
   - give `sprite_audit.py` a role per source (`obj`/`bg`), because it prices all seven sources as OBJ
     today while the drawings and fills spend BG slots.

   Because this step follows `CHROME-OBJ`'s module, the drawings are OBJ entries, and the BG figures
   above (the chrome term 8 → 20, the pool to 488) are the alternative it no longer takes.

   **The pitch, ruled 2026-12-10: `x0 = 21/24/27`.** On B the bar is columns 20–29 (x 160–239, centre
   200). At 21/23/25 the three 16 px boxes cover x 168–215 (centre 192): 8 px of bar beyond them on the
   left and 24 px on the right, so the group reads as left-aligned. At 21/24/27 they cover x 168–231
   (centre 200), 8 px inside each end of the bar, with 8 px between drawings, so the 16 × 16 ring on
   one item does not touch its neighbours. 22/24/26 was the other centred choice, a tight cluster. A's
   bar is elsewhere (columns 0–8); A keeps B's columns so the two variants' chrome matches.

   **Landed 2026-12-10** (`feat/chrome-art-3`), as planned, with these choices:
   - **The drawings are baked, not `include_aseprite!`'d.** `[[chrome_icon]]` rows in `layout_spec.toml`
     name the four sources, and `scripts/chrome_icons.py` reads them with `sprite_audit`'s parser. It
     maps transparent to the `transparent` role and the opaque colours, dark to light, onto declared
     roles (`["ink"]` for all four), then emits `layout::CHROME_ICON_TILES`: 4 drawings × 4 tiles, row-major
     inside a drawing, which is the order a 1D-mapped object reads. `chrome.rs`'s 8 × 8 bitmaps are gone;
     `ICON_*` are each drawing's first tile, and `TILES` carries the run verbatim, so the OBJ icon block
     is still a verbatim slice (ruling 4b).
   - **One 16 × 16 object per item.** `paint_icons` and `draw_transport_icon` write the box's four cells
     (all or none). `chrome_obj::route` turns the top-left cell into one square object (`attrs_sized`)
     and reports the other three as `Covered`, the same rule a glyph's lower row follows. The entry term
     is unchanged: **B 54 entries / 213 tiles / 30 on a line, A 33 / 207 / 24**. The tile ceiling moved
     206 → **218** on both variants. The items now cover both of the chrome band's rows, and the worst
     line is still the title band's.
   - **The BG chrome term is the fills alone: 8 → 4** (`chrome_art_tiles = 4`, `chrome_derived` without
     the items). The drawings are never placed on a BG map, and agb copies a BG tile into VRAM only when
     a map cell names it. `chrome.rs` asserts that every item owns an OBJ entry, so an item cannot fall
     back onto the BG path. The product variant's pool is **472** at the ceiling, and the test album with
     its backdrop is **506 of 512** (was 510).
   - **The ring sits on the box's own origin** (`focus_sprite_xy`, no −4 offset), and
     `focus_sprite_fits` requires the box to be the ring's size. The layout self-test's `chrome icon`
     legs pin **194 of 194** ink pixels inside the ring's clear window (x 3–12, y 3–12, measured from
     `focus-ring.aseprite` as the transparent region the stroke encloses), the four drawings distinct,
     and a set missing a drawing refused.
   - **Two register rows** (30 of 30): `item-box-not-drawing` (an item box that is not the drawings'
     size) and `chrome-icon-unmapped` (a colour/role count mismatch). Each has a leg in the fixture. The
     old one-tile `spec` refusal is gone.
   - **`sprite_audit.py`** reads `--bg-spec`'s `[[chrome_icon]]` rows as role `chrome-obj`: OBJ tiles in
     the chrome's atlas, no tag needed, no agb bank, and noted `sprite-chrome-icon` instead of
     `sprite-unreferenced`.
   - The preview composites any object size (`chrome_obj::size_px`, 1D tile order). Only `boot-1x.png`
     and `boot-tile-1x.png` moved: the chrome band's columns 21–29 now read `<<=BB=>>=` on both rows.

   Gates: `album-layout-test` (`album_surface_host` 50, six legs re-baselined to 2 × 2 boxes), `album-preview-check`
   after `make album-snapshots`, `album-sprites-check`, `album-art-check`, `album-pack-check`,
   `album-geometry-test`, `make check`. `album-test` (ULI2): `PASSED`, `underflows=0`, producer frame
   **236,032 c** (235,520 on (d)), worst pass 498,176 c (497,664), `obj: … shown=48 bg=0 shadow=432B`,
   `.iwram` 26,120 B unchanged. **Owed: the hardware look** (AP-7a): the ring on the 16 × 16 drawings at
   21/24/27, on a cart.

---

## 12. Reach items

### 12.1 A14 — the web UI

**A form over the album config**, so it is small and duplicates nothing: a local page
(`scripts/album_web.py` on `localhost`, stdlib `http.server`, no build step, no framework, no network)
that points at a folder, orders tracks, edits titles and artists, picks art, viz and game options, and
previews the actual quantised, dithered cover by calling the same `scripts/album_art.py` the bake uses.
Its output is a reviewed album file plus the command line. Baking from the browser shells out to the same
entry point (`generate.sh`), so there is one implementation of "make a ROM", and the page can never
produce a config the CLI refuses.

`[layout] variant` is a dropdown of the declared names, never geometry editing: geometry a browser can
edit is geometry no host test snapshots (AP-3). The page may show a variant's composite using
`make album-preview`'s own code. Non-goals: hosting, accounts, uploads, audio in the browser, anything
that needs `npm install`.

### 12.2 A15 — a toy game behind the album

There is compute room (a pong is ~12 objects and integer AABB collisions); the danger is scheduling.

**Admission rule:** a non-audio subsystem runs only while `ring_ready >= GAME_ADMIT_CHUNKS`, and yields
as soon as it falls. A busy passage makes the game slow down, never makes the audio glitch. The same rule
admits the viz and any art upload.

Rules: the game reads no audio state and writes no VRAM the audio path uses; it is deterministic and
integer-only (agb's `fixnum`, no divide); palette banks 11–15 and part of the OBJ pool are its allocation;
it may be observed to skip frames. Its gate: **the audio measurement is unchanged with the game on and
off** (same underflow count, same stage shares against the `none` arm, and a sample-for-sample capture
comparison). Order: pong, then snake, then breakout.

---

## 13. Gates

`AP-*` numbering (`U*` is ULI2's, `C*` FLAC's). Each is a `make` target, verify-only; a gate touching a
non-default configuration runs as its own target. The codec tracks' gates (`flac-check`, `uli-*`) stay the
authorities on decode, and an app change never re-decides them.

| gate | claim | witness | status |
|---|---|---|---|
| **AP-0** | The probe ROMs run: objects + 3 BGs + text together, the frame cost closes with UI terms, the skip gap measured | `examples/album_probe/README.md` | **closed** 2026-11-14 (UI 1.89 %, feeder 0.92 %, tile write 726 c) |
| **AP-1** | The ROM built by `make album-rom` from a fresh clone with no untracked input (§2.3) plays every track to the end; pause/resume and next/previous work from a replayed key log; `underflows = 0`; `dropped > 0` on every pressed skip and `= 0` on every track-end advance; the boundary gap printed with its decomposition (§4.4). Since `BOOT`: the prompt is the zero state, a non-`Start` press there is refused and counted, and the player's own boot work (`total − wait`) fits **1.5 s** | `make album-test` (and `album-card-test`, `album-list-test`, `album-paint-test`), on either arm | **passing** on both arms; a 2,048-session property fuzz finds no transport or ledger violation |
| **AP-2** | Elapsed and **total** time match the bake's printed durations to ≤ 1 s (§6); bar and time never disagree by more than one cell and never move backwards; no `__aeabi_*div*` in the playback/UI path. **Since 2026-12-08 the bar's cadence is in this row**: at most one move per displayed second, and full at the end of any track that has a second in it (`ALBUM-UI.md` §9.3) | host twin on `position.rs`/`layout.rs`, a symbol fact on the linked `.gba`, the bake's track table; **`make album-short-test`** reads the ROM's `bar:` row (`max_per_second` / `fills` / `ends_short`), and `album_surface_host` holds the rate and completion legs beside the drawing leg | **passing** — the fixture reads `moves=3 max_per_second=1 fills=3 ends_short=0`; product arm `moves=167 max_per_second=1 fills=2 ends_short=0` (near-inert at album lengths — §6) |
| **AP-3** | Every product-eligible declared variant composes to its host snapshot from the generated `layout.rs`, and every string fits its derived box; non-product variants are skipped by name with the reason. The boot line prints `layout=<id>` | `make album-layout-test`, `album-glyphs-test`, `album_surface_host`, `album-preview-check`; `album-preview`'s 1× composite is the human leg (§5.6) | **passing** |
| **AP-3b** | Three render legs at the app's cadence, live audio: (L1) per-element redraw, (L2) whole-region change, (L3) scene switch by priority, plus (L4) residency | `render_probe` | **measured** (mGBA): a changed cell 489 c, unchanged 407 c (83 %, not free); the switch is the commit, 212,386 c. The hardware leg is AP-7a's |
| **AP-3c** | While audio plays, the main loop does not block on a display `commit` (§5.7) | `present_probe` arms A/B/C/D/D2 | **measured**; the product half is `CHROME-OBJ` (§11 note (5)): a chrome-only pass must show no commit on the `focus:`/`paint:` rows. `album-probe-present.gba` is the ROM to put on a cart for R3 |
| **AP-4** | `ART1` is reproducible byte-for-byte, re-reads through the shipping parser, stays inside its tile and palette allocation, and refuses an off-palette source; control art: every icon slot has authored art and play/pause differ by shape with colour removed; the full-bleed occlusion report | `make album-art-check` | **passing** for the fixture cover. Since `CHROME-ART-3` (2026-12-10) the control-art half is held by the layout self-test's `chrome icon` legs (every drawing distinct, ink inside the ring) and `chrome.rs`'s `icons_are_distinct`, because the drawings are baked from `[[chrome_icon]]` rows rather than read by `album_art_host` |
| **AP-5** | Config + audio → ROM end to end; two runs give identical bytes; every §9.0 refusal fires with its message | `make album-generate-check`, `album-refusal-test`, `album-layout-test`'s register, `album-bake-check` | **passing**; the generator witness extends it to an album file |
| **AP-6** | Each viz, alone and paired with art, holds `underflows = 0`, stays inside its §10.2 line, and leaves the audio cost breakdown unchanged against the `none` arm. The OBJ pool (1,024 4bpp tiles, 128 entries) is declared and audited: a sprite is invisible to every BG-side `tile_budget` refusal | `make album-viz-test` (R1, R2, both arms); `make album-sprites-check` (the sprite sources against the declared OBJ ceilings, landed #227) | **passing for v1** (2026-12-09): R1 and R2 pass `album-viz-test` in mGBA on both codecs; the with/without A/B, one run pair per script and codec, leaves the producer frame and the handler's worst unchanged within one sample (§8.1); the meter is witnessed on both GBA units (AP-7a). R3–R6 are deferred (PV-14). The OBJ chrome term is **derived and refused at the bake** (§11 note (5), ruling 4, landed 2026-12-09): 54 entries / 201 tiles / a 30-object worst scanline on the product variant, printed as an `obj:` row on every run, so a viz that would push a variant past its ceiling is a bake refusal before it is a run |
| **AP-7** | Hardware: GBA 001 + GBA SP, two runs each, `none` / `bar` / `skyline` / `game`, with the memory report attached; the verdict legible without colour vision (§5.6) | two units and a written record | **partial**: both units, both codecs, `PASSED` and clean by ear (W3.5, 2026-12-07); the `VIZ` meter in real time on both units (2026-12-09, a generated album with `[viz]` on and the pulse off). The game arm does not exist (PV-11), and the arm names this row was written with (`bar` / `skyline`) predate §8.1's reactors |
| **AP-7a** | Hardware legs witnessed by a person, informal but named | the caller's notes | witnessed: clean audio, the `PASSED` screen, keys live (skip, pause, restart), the hard-cycling session that closed R13, the zero state drawing no indicator, and the `VIZ` meter in real time on both units (2026-12-09). **2026-12-10, `CHROME-OBJ`:** the sprite chrome with the centred bar, `PASSED` on both units and both codecs (`album_hardware.toml`, §11 note (5), step (c)), which is the hardware witness for §5.7's bus contention, and the bar cadence read as playing (large steps on 30 s clips; a cap above 1 Hz noted as a possible follow-up). **2026-12-10, the hardware look (`CHROME-ART`, closes V1-U5 and V1-U9):** the `CHROME-ART-3` image with the themed ring (#275), built from `album_hardware.toml` at the ULI2 triple without `deep-audit` (`make album-player-rom`). On both units: the 16 × 16 item drawings at 21/24/27 look correct, and so do all the other drawings; the chrome shows no problem on any scene change; `A` on previous, play/pause and next does what it names; the list plays any track it selects; the bar and the backdrop look correct; the audio is clean throughout; and the verdict screen shows `PASSED`. The `pcm/fifo/assets` SKIPPED terms are printed only to the log, so they are not visible on a cart. **2026-12-10, `END` (closes V1-U12):** a `generate.sh` player image at the defaults (three clips, ~17 s, a backdrop) on both units. The album end returns to `PRESS START`. Over several restarts the focus ring came back to the zero state and the backdrop kept the shown or hidden state the listener had chosen, with no problem on either unit. **2026-12-10, `PAUSED-SEEK` (closes V1-U7):** a `generate.sh` player image at the defaults (three clips of 8, 5 and 4 s) on both units. `next`, `previous` (a restart or the previous track, by how far into the track it was) and a list row while paused each moved the screen, and the resume played the target with no click and none of the old track's audio. Ordinary pause and resume, and the restart at the album's end, were unchanged |
| **AP-8** | Reach: the web config produces an album file the CLI bakes unchanged; the game never admits an underrun | `make album-web-check` + AP-6's arms with the game on | **not built** |
| **AP-9** | The seam holds: the same screen/layout suite passes against `backend-flac`, `backend-uli2` and `stub`; no module outside `src/backend/` names a codec crate | the cargo arms + a dependency check on the module graph | **passing**: both codecs run the ROM gates (W3.5) |
| **AP-10** | The focus model holds (`ALBUM-UI.md`): the chrome ring wraps; one pane owns an action; `Up` enters a scene only when it has items; `B` and the scene's edge return to the remembered chrome item; a scene cycle keeps both cursors; at most one indicator; a held direction's repeats reach the pane | `album_ui_host` and the journey replays (`ALBUM-UI.md` §8.1, F1–F14) | **passing** |

Aggregate: **`make album-check`** = AP-0…AP-6 plus AP-9 and AP-10, mirroring `make flac-check`. Not
built: it waits on AP-6.

---

## 14. Risks

Closed risks keep their ids and one line; their history is in git.

| # | risk | status and mitigation |
|---|---|---|
| R1 | The album-length build waits on the lossy codec's gates | **Closed**: U4, U5 and PR D met; ULI2 is the product codec (W3.5) |
| R1b | The app's UI cost spends the codec's margin | **Open, measured**: 4.8 points under the 95 % rule (§10.2c). Every UI item prices itself against that; `VIZ` is the largest unpriced term |
| R2 | Lossless cannot hold an album (~12.3 min on 32 MiB of real music) | **Mitigated** by ULI2 (~43 min). The bake reports minutes a cart |
| R3 | Cartridge bus contention: the app adds ROM data traffic around the decoder's fetches; mGBA models neither wait states nor prefetch | The 95 % rule's margin; a hardware run for every UI item that adds ROM reads; the admission rule keeps it off the audio deadline. AP-7a owes the measurement |
| R4 | A skip that sounds broken | **Closed**: the ring truncate (Q13b), served fades, `underflows = 0` across every skip (§4.4, AP-1) |
| R5 | Silent failure modes (a bad blob, an off-profile asset) | Refuse at bake time; a named on-screen verdict at run time; the 32-bit session clock (§10.4) |
| R6 | IWRAM is the scarce RAM | **Measured and gated**: the memory gate on every `album-rom` (§10.3); ~1.9 KB of stack free. The high-water gate is PV-13 (#238) |
| R7 | The lossy codec has no in-repo encoder | **Closed** (W2): `crates/uli-enc`, byte-exact |
| R8 | Scope: too many features done badly | Phases are each usable; §17.1 is the v1 cut and §17.2 what waits; §16 lists what is never built |
| R9 | Font, charset and licensing | ASCII fold at bake with offenders printed (#260 adds the warning); OFL fonts; the ULI2 crates' licence settled 2026-12-11 (V1-L1) |
| R10 | The app's foundation lived in spike directories | **Closed**: the feeder, checksum and counter live in `crates/gba-playback` (§2.2); the timer counter's lift is the open remainder |
| R11 | A generated asset can go stale | The ROM checks its embedded pins at boot; `make album-rom` depends on the bake; AP-5's byte-identical rebuild |
| R12 | A verification cost proportional to the cart, paid before the first sample | **Closed**: §10.5's rule, `boot_audit_bytes < 1 MiB` on the host, and `album-test`'s 1.5 s boot-work gate |
| R13 | Interactive input ends a cartridge run in `FAILED` where a scripted run passes | **Closed** 2026-11-19 on hardware. The rule it leaves: every bound comes from the run's own measurement, never from an instrument's frame count, so a cart cannot fail for being a cart; a red must not be louder than its witness |
| R14 | The tile pool runs out at run time, as a panic | **Mitigated**: every variant's pool is derived at bake time and refused by `image-tiles-over-budget` (§5.1). The VRAM ceiling is on tile *data*, the time ceiling on map *cells*: different currencies |
| R15 | There is no real cover in the tree | **Closed** for the test album (`assets/images/bioluminescent.jpeg`, AP-4). Its 17 MB Photoshop preview chain was stripped 2026-12-15 (V1-L3) |
| R16 | A user's album needs a hand-written build | **Closed** by RB-1 (§9.2) |

---

## 15. Open questions

Numbered in this file's own space. Ruled questions keep one line; the reasoning is in git history.

| # | question | answer |
|---|---|---|
| Q1 | Which codec is the default artifact? | **ULI2** (W3.5, 2026-12-07): the only one that holds an album. FLAC stays a supported choice and the A/B control (V1-P6). Nothing in the app may depend on the default (AP-9) |
| Q2 | App manifest, or album fields in a codec container? | **`ALBM1`, for both codecs** (§4.3) |
| Q3 | An in-repo encoder for the lossy codec? | **Done**: `crates/uli-enc` (W2) |
| Q4 | Gapless playback? | **FLAC**: an inter-track gap of 214–229 ms at a track-end boundary (§4.4), documented. **ULI2**: one gapless stream, but the bake pads each track to whole 512-sample periods (up to 511 samples, 15.6 ms, §4.2b), so a boundary inside a period is not gapless. Sample-exact boundaries are PV-4 |
| Q5 | Seek inside a track? | Deferred past v1 (PV-6). It arrives as a `PcmSource` capability (§4.2), and its granularity is the codec's. Not to be confused with `PAUSED-SEEK` (V1-U7), which retargets the *track* while paused |
| Q6 | Does `bands` earn its ~243 KB? | Probably not: v1 ships `loud` + `beat`; `bands` is a priced switch (§8) |
| Q7 | Art box size and default mode? | A field of the selected variant, validated against the derived list (§5.0, §7). The test album uses `128x128`, `cover`. `cover+breathe` is refused until built |
| Q8 | Output profiles (headphone vs speaker)? | Ruled into the output stage: the decoder produces stereo and the fold happens after it (`crates/uli-playback/src/fold.rs`, `(L+R)/2`). Exposing it in the UI is PV-scope |
| Q9 | Font coverage and non-ASCII titles? | ASCII-fold at bake and print offenders; #260 makes a lossy fold a warning. Latin-1 is cheap if wanted |
| Q10 | Resume position in SRAM? | Deferred (PV list); needs a save-type header decision |
| Q11 | One album a cart, or a picker? | **One album a ROM** |
| Q12 | Mono or stereo; int8 or int16 for the viz? | **Stereo.** The viz reads the album timeline, not the PCM (§8) |
| Q13 | Where does the codec track's player stop and this app start? | The feeder, convert and fold live in shared crates; the player (screens, manifest, keys, viz) lives here; `src/backend/uli2.rs` wraps the codec's source, and the manifest cross-check holds both statements. The codec's `UliSource` and this app's `PcmSource` share a name: do not add a third (#239 covers the arms' shape) |
| Q13b | May the shared feeder truncate the ring at a skip? | **Yes, landed**: `RingFeed::truncate()` (§4.4) |
| Q14 | Does the viz need the codec's int16 path? | No: it reads the timeline (§8) |
| Q15 | What is the test album made of? | **N entries over one tracked master** (`assets/sound/bioluminescent.wav`), full tracks and clips with unequal durations. Because identical audio hides a substitution bug, the witness is *track index → content pin*, not "audio came out". Budget refusals and bus-contention runs need distinct bytes |
| Q16 | Who measures FLAC's FIXED-1/2/3 decode rows at 2,048-sample frames? | The FLAC track, not this app. Until then the FLAC arm budgets against real music's aggregate (§10.2b) |
| Q17 | Does `assets/sound/bioluminescent-32768hz-8bit-stereo.wav` earn its 17 MB? | Kept as an instrument, renamed for what it is (§2.3) |
| Q18 | What does a listener hear on resume over an underrun ring? | Ruled 2026-11-19: the resume borrows the skip's re-prime geometry instead of ending the album; the visible indicator is `BADGE`'s; the hardware witness is AP-7's. What remains is measurement |
| Q19 | Which face draws which element? | A declared per-element field. The product variant's declaration is the answer; the 8 px cut is an instrument and verdict face (`product = false`) only. No raster that is not a design size or a whole multiple of one; no glyph count quoted as a budget |
| Q20 | Scene build order, the cycle order, and what the title card means mid-album | Built (`LIST`, `BOOT`). The cycle order is a declared registry field; the boot screen is its own scene with `cycle = false` |
| Q21 | Is full-bleed 240 × 160 art a feature? | **Legal, not default**: `bleed = true` is a declared variant field priced in §7 (600 tiles the regular pool cannot serve). A full-bleed cover declares a safe-area pad; `bleed = false` needs none |
| Q22 | Does a codec own a sample rate, or does the configuration? | **The configuration** (ruled and implemented 2026-12-01): the clock is declared by profile name, per codec, and a codec only admits or refuses it. `SAMPLE-RATE.md` §1; §11.1's W3.2 decision |
| Q23 | Where does a real album live, and what does it track? | **Ruled 2026-12-07**: test albums are tracked fixtures; generated albums track nothing, and their ROMs go to `album-generator/build/` (§9.2). An album directory anywhere in the tree is RB-2 |

---

## 16. Non-goals

- On-device file browsing, or more than one album a cart (Q11).
- Committing album audio or per-ROM assets: the build generates them and git ignores them (§2.3).
- Streaming, link-cable or MIDI input.
- Codec work, format revisions or encoder rewrites inside an app PR.
- Runtime FFT, video, per-frame art streams, or alpha blending beyond palette tricks (the bands-over-art
  composition is per-tile palette selection, not blending).
- **A general GUI toolkit.** `layout.rs`, one surface and a `Scene` slot are the whole abstraction: a
  scene is one rectangle and one function, the focus model is the declared item table and two panes
  (`ALBUM-UI.md`), and nothing a scene does may touch a chrome cell. It earns extraction into a shared
  crate only when a second application needs it.
- Anything outside this repository cited as authority or linked in (§2.1).
- A claim of real-time, hardware playback or battery life that has not gone through a gate in §13.

---

## 17. Definition of done, v1

A ROM that a person builds from a folder of audio and a cover image with one command; that boots
through one surface to the album; plays the whole record at the codec's accepted fidelity with zero
underruns on both GBA units; shows a dithered cover, a track title, elapsed and total time and a progress
bar that agree with each other, on a chrome that never moves when a scene changes, with the layout it
draws printed on its boot line (`layout=<id>`) and every product-eligible variant's snapshots green before
it reaches hardware; lets Start pause and resume and L/Left and R/Right skip with no click and a correct
position; lists every track and plays any of them; returns to its start screen when the record ends
(a gate ROM ends on its verdict instead); animates something in time with the music; and whose
frame closes in a ledger where the residual is named, on both codecs behind the same surface and the same
manifest, with every budget in §10 a measurement. §17.1 enumerates that sentence; §17.2 is what waits.

### 17.1 The v1 checklist *(added 2026-12-08)*

The sentence above is the definition. This section is the same definition enumerated, plus the
items it implies, with a status per row. **This file is where the album player's work is
tracked**; the rows cite the sections, gates and threads that hold the detail (the UI ladder in
`ALBUM-UI.md` §9, the codec in `crates/uli-lite/PLAN-OF-RECORD.md`), and GitHub issues hold only
one-offs that fit no thread. A row closes when its evidence names a gate, a measurement or a
ruling. IDs are `V1-*`, so they cannot collide with `AP-*`, `U*`, `C*` or `Q*`.

Status: ✅ done and witnessed · ⚠️ done, with an open caveat · ❌ not done.

**Audio and playback**

| ID | Item | Status | Evidence / what is open |
|---|---|---|---|
| V1-P1 | Multiple tracks; next/previous skip with no click and a correct position | ✅ | AP-1, `make album-test` |
| V1-P2 | Play/pause with fades, no click | ✅ | AP-1 |
| V1-P3 | The whole album plays with `underflows=0`, `late=0`, `coalesced=0` in mGBA | ✅ | W3.5: worst producer frame 89.8 % (§10.2c) |
| V1-P4 | The same on a GBA 001 and a GBA SP | ✅ | W3.5 hardware witness: both units, both codecs, `PASSED` (`PLAN-OF-RECORD.md` → "W3.5 landed") |
| V1-P5 | On-device decode matches the reference decoder | ✅ | W3.4c pins, `pcm`/`fifo` MATCH on every `album-test` run |
| V1-P6 | FLAC is a supported codec choice when generating an album | ✅ | `generate.sh --backend flac`, `album-test BACKEND=flac` and the FLAC-chain host suites (ruled 2026-12-08: a supported choice, not only an A/B instrument) |

**Screen and UI** — the UI track's rows; their scope and order are `ALBUM-UI.md` §9's, and this
table only records where they stand.

| ID | Item | Status | Evidence / what is open |
|---|---|---|---|
| V1-U1 | Boot → title card → `Start` starts audio | ✅ | `BOOT`, `album-test` |
| V1-U2 | Dithered, palette-correct cover art | ✅ | AP-4; the palette-entry-0 fix (#257) |
| V1-U3 | Track title, elapsed/total time and a progress bar that agree | ✅ | 2a's chrome; confirmed working 2026-12-08 |
| V1-U4 | A track list that plays any track | ✅ | `LIST`, `album-list-test`; confirmed working 2026-12-08. #237's cursor lag is not a blocker |
| V1-U5 | The chrome never moves on a scene change | ✅ | `CHROME-OBJ` (the module landed 2026-12-10, §11 note (5)). Witnessed on a GBA 001 and a GBA SP on 2026-12-10 (AP-7a): no visible movement or redraw of the chrome on any `L`/`R` scene change |
| V1-U6 | Something animates in time with the music | ✅ | `VIZ` (§8.1): the meter scene and the cover pulse (`[viz] cover_pulse`), configured per album and through `make album-generate`; `make album-viz-test` on both codecs; the with/without A/B (2026-12-09) leaves the audio path unchanged; **the meter witnessed in real time on a GBA 001 and a GBA SP** (2026-12-09, AP-7a). R3–R6 are PV-14 |
| V1-U7 | Retarget while paused | ✅ | `PAUSED-SEEK` landed 2026-12-10 (`ALBUM-UI.md` §4.5 "As landed"): `next`, `previous` and a list row while paused move the displayed track to `0:00`, and the resume plays it. `make album-seek-test` (nine presses, two pairs, a 10 ms target, the content proof) and `album-test` (`seeks=1 applied=1`). Witnessed on a GBA 001 and a GBA SP on 2026-12-10 (AP-7a): `next`, `previous` and a list row while paused, each resume clean, with ordinary pause and the album-end restart unchanged |
| V1-U8 | The `PAUSED` badge | ❌ | `BADGE` |
| V1-U9 | Chrome art from the tracked `.aseprite` sources | ✅ | `CHROME-ART`: steps 1 (the palette) and 2 (the patterns and skins) landed 2026-12-09; step 3 (the 16 × 16 item drawings) landed 2026-12-10, and the focus ring joined the theme the same day (#275). The hardware look (AP-7a) was witnessed on both units on 2026-12-10: the drawings are correct |
| V1-U10 | The 2b close-out | ✅ | `PRODUCTION` (2b's note (7)) asked for per-album configs, `make album-rom ALBUM=…`, an output path that does not overwrite the test album, and docs for adding an album. RB-1 delivered all of it (§9.2). The remainder, an album directory anywhere in the tree, is PV-2 |
| V1-U11 | The verdict is readable without colour vision | ✅ | §5.6, witnessed on hardware (AP-7a) |
| V1-U12 | At the album's end a listener's ROM returns to `PRESS START`. The verdict is a gate ROM's opt-in | ✅ | `END`, ruled and landed 2026-12-10 (`ALBUM-UI.md` §7.5): `[play] at_end`, default `restart`. The `verdict` opt-in is the test albums' and `generate.sh --verdict`/`--audited`'s. Under `restart` a ledger mismatch is logged and never shown; only a halt takes the screen. The backdrop's `Select` state survives the restart. Witnessed in mGBA by `make album-end-test`: two sessions, the zero state read at both prompts, the same heap address, and a clean second session. Witnessed on a GBA 001 and a GBA SP on 2026-12-10 (AP-7a): several restarts on each, the focus ring back to the zero state each time, and the backdrop kept as the listener left it |

**Tool**

| ID | Item | Status | Evidence / what is open |
|---|---|---|---|
| V1-T1 | A folder of audio plus a cover becomes a ROM with one command | ✅ | RB-1, `make album-generate` (§9.2) |
| V1-T2 | Deterministic: two runs give identical bytes | ✅ | AP-5, `album-generate-check` |
| V1-T3 | Bad input is refused by name, never with a traceback | ⚠️ | Open: #259 (an empty audio file crashes the ULI2 encode) |
| V1-T4 | A user can find the tool from `README.md` | ❌ | `README.md` does not mention `make album-generate`; the guide is `album-generator/ALBUM-BAKE.md` |

**Correctness and engineering**

| ID | Item | Status | Evidence / what is open |
|---|---|---|---|
| V1-C1 | Memory gate on every ROM build | ✅ | `make album-rom` (`AGENTS.md` gotcha 13) |
| V1-C2 | The ULI2 image's stack fits its budget | ✅ | Measured in #228: the worst depth is ~4.4 KB of 6,392 B, ~1.9 KB free; both hardware units `PASSED`. Gating it on every build is PV-13 |
| V1-C3 | A fresh clone plus the setup script turns every gate green | ⚠️ | Last verified 2026-11-25, before W3.5. #231 passes on the pinned venv (fontTools 4.68.0, checked 2026-12-08) |

**Distribution** — the project is an MIT-licensed tool; users bring their own audio and art, and
the project makes no claim about those assets' copyright.

| ID | Item | Status | Evidence / what is open |
|---|---|---|---|
| V1-L1 | Everything on the ROM's code path is MIT or a listed third-party licence | ✅ | Ruled 2026-12-11: all code — including `uli-lite`, `uli-lite-gba`, `uli-enc` and the two prep scripts, **written from scratch for this project** (`gba-audio` is an independent project nothing here derives from) — is first-party under the root MIT licence; `NOTICE.md`'s two "unresolved" rows are resolved. The hand-authored *assets* (audio, cover, pixel art) are licensed separately under `LICENSE-ASSETS.md` (CC BY-NC-SA 4.0), per the author's ruling: code permissive, hand-authored assets source-available and non-commercial, imported assets (fonts) under their shipped licences |
| V1-L2 | The user guide says what a distributed ROM must carry | ✅ | Ruled 2026-12-11: the guide makes **no claims about the generated ROM** — no warranty, and it does not enumerate distribution obligations. `ALBUM-BAKE.md` carries a short "Licence and distribution" section saying exactly that and pointing at `NOTICE.md` for the components inside the bits (`agb`'s MPL-2.0, the fonts' OFL, the hand-authored assets' CC BY-NC-SA 4.0); whatever terms the bits carry are the distributor's to satisfy, not the tool's to promise |
| V1-L3 | The tracked cover is stripped of its embedded preview | ✅ | Done 2026-12-15: the cover's 190 chained Photoshop APP1 thumbnail previews and its EXIF/XMP/APP13 metadata were removed by marker surgery — no recompression — taking it from 17,473,190 B to 5,185,584 B. Pixels verified byte-identical through both PIL and ffmpeg (the bake's decoder, sha256 `bc8e623e…` on the raw RGB stream), and `make album-art-check` passes on the stripped file (self-test, two runs agree, blob re-reads) |

### 17.2 Deferred past v1 *(ruled 2026-12-08)*

Each row is a ruling, not an omission. A row moves into §17.1 only by a new ruling.

| ID | Feature | Where it was named | Ruling |
|---|---|---|---|
| PV-1 | A configurable boot screen; a generated album plays from power-on and its audited image opens on track 0 (removes `audited-one-track`) | §9.2, the first RB-2 item | Deferred, **high priority**. It no longer blocks testing: the replay scripts press `Start` |
| PV-2 | Per-album scenes, sprites, visualiser choice, layout variants, an album directory anywhere in the tree | §9.2, "What RB-1 deliberately does not fix" | Deferred, **high priority** |
| PV-3 | Resume the last track/position from SRAM | Q10 | Deferred |
| PV-4 | Gapless ULI2 across track boundaries | §"W3.3 decision": the bake pads each track to whole 512-sample periods. Q4's "gapless by construction" predates that padding | Deferred |
| PV-5 | Non-ASCII titles: a warning on a lossy fold (#260), transliteration, Latin-1 coverage | Q9, #260 | Deferred |
| PV-6 | Seek within a track | Q5 | Deferred |
| PV-7 | The margin-to-failure sweep | `PLAN-OF-RECORD.md`, OPEN item Step 2 | Deferred: the image is within its compute budget |
| PV-8 | A spectrum view from the `bands` analysis data | Q6 | Deferred. Cheaper now that `VIZ` has landed: a `bands` stream in the feed's `Reading` and one more scene file (§8.1) |
| PV-9 | A second clock / sample rate | `SAMPLE-RATE.md` §4, #218 | Deferred |
| PV-10 | ULI2 optimisation (W4) | `PLAN-OF-RECORD.md` W4 | Deferred: the image is within its compute budget |
| PV-11 | The web config UI (A14) and a background toy game (A15) | §12 | Deferred |
| PV-12 | No codec names above `src/backend/` (AP-9, §4.2 rule 2) | #239 | Deferred: code health, not a functional requirement |
| PV-13 | Gate every build on the stack high-water mark, and CI | #238 | Deferred: regression protection. The budget itself is met (V1-C2) |
| PV-14 | `VIZ` R4–R6: the colour-cycle field, the beat critter and the scrolling history (R3, the scrolling backdrop, was built on 2026-12-09 and left this row) | §8.1's reactor table | Deferred (2026-12-09). R4 waits for authored artwork; R5 waits for `CHROME-OBJ`'s presentation module and asks for its own term in the derived OBJ reservation; R6 is the one tile-writing reactor and is priced before it is built. Each is a scene file beside `ui/scene/meter.rs` on the same feed (§8.1, "Where the code lives") |
| PV-15 | Other ends of an album: `at_end = "repeat"` (wrap to the start track with no prompt) and `"stop"` (stay on the player, idle on the last track) | `ALBUM-UI.md` §7.5 | Deferred (2026-12-10). v1 has two ends, `restart` (the default) and `verdict` |

**Dropped:** the speaker/headphone output profile on `Select` (Q8), and the SRAM diagnostic
counters (`PLAN-OF-RECORD.md`, OPEN item Step 4). **Not a feature row:** making the verdict screen
list every failed term is test tooling, to be taken when a failure needs it, and is tracked as a
GitHub issue rather than here.

---

## 18. Companion files

- [`ALBUM-UI.md`](ALBUM-UI.md): **the interaction spec**, the authority for behaviour as this file is
  for geometry and budgets: the panes and focus rules, the button→action map, the scene contract's
  interaction half, the UI ladder (§9), AP-10's legs. Read it before changing any input, scene or focus
  behaviour.
- [`album-generator/ALBUM-BAKE.md`](album-generator/ALBUM-BAKE.md): the user guide for baking an album.
- [`SAMPLE-RATE.md`](SAMPLE-RATE.md): the clock ruling (Q22) and the roadmap for a new clock (§4).
- [`ULI2.md`](ULI2.md), [`crates/uli-lite/PLAN-OF-RECORD.md`](crates/uli-lite/PLAN-OF-RECORD.md),
  [`crates/uli-lite/PLAN-OF-RECORD.md`](crates/uli-lite/PLAN-OF-RECORD.md): the codec's plan and state.
  Measured facts of record live in [`ULI2.md`](ULI2.md). Read codec numbers there, not here.
- [`FLAC.md`](FLAC.md), [`flac-docs/`](flac-docs/): the lossless codec.
- [`examples/album_probe/README.md`](examples/album_probe/README.md): the probe ROMs' measurement record
  (AP-0, AP-3b, AP-3c).
- [`assets/sound/`](assets/sound/): the tracked reference master the test albums are cut from (Q15), and
  its 8-bit instrument render (Q17).
- [`.gitignore`](.gitignore): where the source-versus-build-output split (§2.3) is enforced, each rule
  with its reason.
- [`NOTICE.md`](NOTICE.md): third-party licences, the code/asset licence split, and the ULI2 crates' settled provenance (V1-L1).
- [`LICENSE-ASSETS.md`](LICENSE-ASSETS.md): the hand-authored assets' licence (CC BY-NC-SA 4.0 — non-commercial, share-alike); the author retains sole ownership of the `bioluminescent` track and the artwork.
