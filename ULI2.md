# ULI2.md — product codec decision: ULI2 in a standalone `uli-lite` crate

Status: **accepted 2026-11-13; GBA-first since 2026-11-14; decode at 1.070x
the C + ASM reference since 2026-11-19; encoder byte-exact to the recorded
oracle since 2026-11-26; the album player's product codec since 2026-12-07 (W3.5).**
The album app builds ULI2 by default: `album.toml` is a `uli2` album, the crate's default
features are the ULI2 triple, and `make album-rom` / `album-test` and the UI gates run it.
FLAC remains the A/B arm (`BACKEND=flac`, the same `album.toml` baked `--backend flac`).
ULI2's 32,768 Hz is the codec's **default** clock, not a property of it. The one stream profile
is the only one measured; what a 16,384 Hz ULI2 would take is `SAMPLE-RATE.md` §11a. The hardware witness is two
units (GBA 001, GBA SP), both codecs, played to the end by ear and ending `PASSED`. Every
audited ROM now re-decodes the visited tracks on the target and matches the reference
decoder's per-track pins. **ULI2 v1 is finalized.** The next planned item is the "one artifact, one
rule" target cleanup. W4 (optional optimization, S9, publishing) is not needed for v1; the
threads are indexed in
[`crates/uli-lite/PLAN-OF-RECORD.md`](crates/uli-lite/PLAN-OF-RECORD.md) → "The four threads".

Measured (mGBA, WAITCNT 4/2, 262,144-cycle period, no UI, both corpora pinned):

| | worst | mean | of period |
|---|---:|---:|---:|
| album decode wall (16,553 frames) | **194,695** (f4,998) | **169,354** | **74.27% / 64.60%** |
| gate total (decode + convert + IRQ + DMA) | **226,152** | **200,624** | **86.27% / 76.53%** |

**13.73 points of margin at the worst frame, zero starved periods over 16,552**,
and **1.070x the reference on the decode wall** (C's own record: decode 69.43%,
gate 73.63%). U2, U3 and U4 are met; U5 is met on hardware for the three player
ROMs with one open defect (the 1 Hz text redraw delays the feeder on 104 of 16,553
periods). All five hot kernels are hand-written ARM asm, each twinned bit-exactly
on the ARM7TDMI, and the product bit reader is closed-world.

Of the remaining 12.6-point gate gap against C, only **4.84 points are decode** —
the other **7.80 are the convert/IRQ/DMA half, at ~2.9x C's cost**. The output
path, not the codec, is the largest remaining difference.

The history that produced those numbers — every PR, every step, and every
falsification — is the ledger, not this file; see "Where things live" below.

## Where things live

| question | file |
|---|---|
| why ULI2, what it is, capacity, and what it is not | **this file** |
| the acceptance gates (U1–U7) and their verdicts | **this file**, §Gates |
| the risks that survive, and the decisions taken | **this file**, §Risks / §Decision log |
| the current measured state, the threads and what landed | [`crates/uli-lite/PLAN-OF-RECORD.md`](crates/uli-lite/PLAN-OF-RECORD.md), top |
| the measurement method, the kernel table, the closed-world premise, **the encoder contract** | [`crates/uli-lite/PLAN-OF-RECORD.md`](crates/uli-lite/PLAN-OF-RECORD.md) |
| the chronological record: every PR, every arm, the dated verdicts | git history (`RECORD.md` and the pre-2026-12-16 plan files) |
| the product path's architecture and its gates | [`crates/uli-lite-gba/README.md`](crates/uli-lite-gba/README.md) |
| the reference/oracle crate's API and scope | [`crates/uli-lite/README.md`](crates/uli-lite/README.md) |
| the encoder crate's own docs, and the acceptance matrix it is measured by | [`crates/uli-enc/README.md`](crates/uli-enc/README.md) |
| how to run the measurement vehicle | [`examples/uli_bench/README.md`](examples/uli_bench/README.md) |
| how the acceptance corpus is generated and used | **this file**, "The measurement corpus" |
| source preparation (decode, resample, track join) | [`scripts/uli_prep.py`](scripts/uli_prep.py) + [`scripts/uli_resample.py`](scripts/uli_resample.py) |
| the cross-album tracklist and its CC licence notice | [`scripts/data/`](scripts/data/) |

**One owner per topic.** A fact lives in exactly one of these files and the
others link to it: gates, risks and decisions belong to *this* file; the method,
the kernel table and the encoder contract to the plan of record; architecture to
the crate READMEs. The way these docs went stale before was the same gate table
existing in two files and drifting apart — do not re-create that.

---

## Decision in one paragraph

Adopt **ULI2** — the MDCT codec shipped by the sibling `gba-audio` project
(called `ulc-inspired` in its earlier prototype) — as the product codec for
album-length lossy playback on the GBA. Implement the **decoder** as a
standalone, `no_std`, pure-Rust, zero-dependency, zero-allocation crate at
`crates/uli-lite`, with a separate `crates/uli-lite-gba` overlay for the
ARM-mode kernels and memory placement. Do **not** open a new repository yet: the
crate boundary is the extraction seam, exactly as it is for `flac-lite`. Keep
`flac-lite` as the reusable lossless library; remove FLAC from the **product
path**, not from the repository. The decoder port and the in-repo encoder are the two
milestones; both have landed. The offline encoder is now the in-repo Rust encoder
(`crates/uli-enc`, S1–S8): it is byte-exact to the recorded contraction-free
oracle on every acceptance cell, and the C/OpenMP tool from `gba-audio` is kept
only as that oracle. The asset targets and pins now use the in-repo encoder and the
bit-exact Rust decoder (W2, 2026-11-27); what remains is the album app's ULI2 backend
(W3) and S9's quality arms. The target is to replace any other
C-language tooling or source material with Rust, so this project does not depend
on the `gba-audio` repository or its C sources. General Python scripts and
reusable external tools such as `ffmpeg` remain acceptable; the isolation rule
is about not reusing or depending on `gba-audio`'s C implementation, not about
avoiding every non-Rust tool.

The first target is the shape the measurements were taken at: **32,768 Hz,
stereo, hop 512 (N = 1024), about 102 kbit/s for a full album**. Higher rates
and a long-block mode are future format questions, not part of this decision.

---

## Why ULI2

The decision is driven by measured output on the target, not by format
popularity. The comparable rows from the `gba-audio` codec shootout and the
Phase 2 build are:

| Arm | Codec-only SNR mean / worst | Plain 8-bit DAC SNR mean / worst | CPU / latency |
|---|---:|---:|---|
| **ULI2 hop 512** (product) | **32.29 / 25.78 dB** | **29.48 / 23.87 dB** | **86.27% worst gate total** at WAITCNT 4/2 in this tree; one 512-sample frame (~15.6 ms) |
| `ulc-inspired` hop 1024 (ULI2's prototype) | 32.87 / 30.79 dB | 29.87 / 24.56 dB | ~82% worst estimated; ~31 ms; not the production form |
| ULC-L (gba-audio's ULC reimplementation) | 25.28 / 21.78 dB | 24.71 / 20.25 dB | 87% mean / 95.6% worst in its 2048-block model |
| ULC2 MSE encoder | 21.52 / 20.02 dB | — | — |
| ULC2 stock-like encoder | 18.02 / 15.29 dB | — | — |
| FLAC lossy prequant (current FLAC product experiment) | 24.55 / 24.29 dB | 24.02 / 22.01 dB | already in this tree |

Sources: `gba-audio/proto/judge/RESULTS.md` (ranked shootout),
`gba-audio/docs/phase2/1-codec.md` (ULI2 construction and quality),
`gba-audio/docs/phase2/2-gba-decoder.md` (bit-exact GBA port and CPU), and
`gba-audio/proto/ulc/REPORT.md` (the ULC prototype). These are external
references from the sibling `gba-audio` checkout, not files in this repository.

The ULC-format rows are gba-audio’s **own reimplementation**, not a measurement
of stock ULC: their harness blocked building the stock codec. Treat them as
strong evidence about the companded-ULC format and as the reason ULC needs its
own spike before it is compared with ULI2. (The ULC scoping note, `ULC.md`, was
deleted 2026-12-16 — the codec was never planned; it is in git history.)

The important reading:

- **ULI2 is the best measured real-time result after the GBA's 8-bit DAC.**
  It is about **5 dB** ahead of the ULC-L arm and about **5.5 dB** ahead of the
  lossy-FLAC experiment on mean plain-DAC SNR.
- The lossless-to-plain-DAC ceiling is about 35.2 dB. ULI2 is within roughly
  **5.7 dB** of that ceiling; ULC-L is roughly 10.5 dB below it. The DAC, not
  the codec, is the dominant limit from here.
- The gain is not an encoder accident. ULI2 uses a **linear quantiser** with
  per-band classes, per-album-trained Huffman tables, a DAC-floor-weighted
  album-wide allocation, and an encoder-side **per-frame CPU cap**. Stock ULC's
  companded quantiser is the weaker format; gba-audio's ULC-L linear variant
  gained about 3.8 dB over its MSE ULC2 encoder and about 7 dB over the
  stock-like encoder, which is the same lesson in the other direction.
- ULI2 gives up about **0.4 dB mean** against the hop-1024 `ulc-inspired`
  prototype, and buys back one-frame latency, a simpler fixed-hop decoder, and
  a real-time CPU model that fits the product. That is the right trade for a
  sound player.
- The reference's 73.63% is *its* gate total (decode + conversion + IRQ + DMA) at
  4/2, with a 69.43% decode wall. **This tree measures 86.27% gate / 74.27%
  decode** — the codec is at 1.070x the reference on the decode wall, and the
  remaining gate gap is mostly the convert/IRQ/DMA half (see "Where things live"
  above and §Gates). Never inherit the reference's percentage for our CPU.

## What ULI2 is, and what it is not

**It is:**

- A fixed-point, integer-only MDCT codec. The normative C reference,
  `gba-audio/src/uli/uli_dec_ref.h`, is explicitly “portable integer C (no
  float, no malloc, no libc beyond memset/memcpy).”
- A decoder that writes the GBA's DAC samples directly: int8 L/R, with an
  optional pre-DAC int16 path. Frame f produces 512 samples per channel.
- A complete album container (`ULA2`): header, track table, seek table, strings,
  and the bitstream. Header fields include `sample_rate`, `hop`, `n_frames`,
  `n_tracks`, `seek_interval`, and `est_max_cycles`.
- A codec with existing **bit-exact test vectors and hashes** from the host
  reference and the GBA port. That is the strongest accelerator for a Rust port.

**It is not:**

- **Stock ULC.** ULI2 is a derivative with a different quantiser, entropy coding,
  fixed hop, and container. Do not use the names interchangeably. See
  git history (`ULC.md`, deleted 2026-12-16).
- **Hardware-coupled.** The GBA-specific parts are the ARM asm kernels, the
  `.iwram`/`.ewram` placement, and the DMA/timer player. The codec core is
  portable C and can be a portable Rust crate.
- **A public standard.** It has one encoder, one GBA player, no packaged
  encoder library, no standalone format specification outside the source
  comments, and no LICENSE file in the `gba-audio` repository. Publishing a
  crate is a separate packaging/licensing decision, not an automatic consequence
  of porting the decoder.
- **A general-purpose codec.** The current format is fixed to 32,768 Hz stereo,
  hop 512, 32 bands of 16 coefficients, and no block switching. It is a
  specialised GBA album codec, not a replacement for FLAC/Opus/ULC outside that
  use case.

---

## Capacity: how much audio fits a cartridge

The product configuration carries **12,735 B/s ≈ 101.9 kbit/s**, and that is a
measured constant rather than a target: the reference album is 33,280,736 B over
2,612.815 s (12,737 B/s) and `assets/sound/bioluminescent.wav` encoded at the same
settings is 3,293,048 B over 258.613 s (12,733 B/s). Capacity is therefore
arithmetic on one number plus the ROM's own code — **~304 KB measured**, from
`uli-play.gba`'s 3,597,068 B against its 3,293,048 B blob. That image is the
minimal one (codec, feeder, no UI); a product ROM with a screen, art and a
manifest carries more code and correspondingly less audio, so read the table as
an upper bound.

| cartridge | audio payload (after ROM code) | **play time** |
|---|---:|---:|
| 1 MiB | 744,556 B | 0:58 |
| 2 MiB | 1,793,132 B | 2:21 |
| 4 MiB | 3,890,284 B | 5:05 |
| 8 MiB | 8,084,588 B | 10:35 |
| 16 MiB | 16,473,196 B | 21:34 |
| **32 MiB** | 33,250,412 B | **43:31** |
| — per MiB | 1,048,576 B | 1:22 |

The reference project's album is 43:32 for the same reason this table's largest
row is: it was encoded with `--budget 33,292,288` (32 MiB less 256 KiB), so the
encoder *fills the cart* and "an album" is
whatever 43½ minutes at ~102 kbit/s is. **The C and Rust sides are the same
number**: there is one bitstream format, and the Rust decoder is bit-exact, so a Rust
build cannot store more or fewer minutes than the C one. The Rust encoder exists now
(`crates/uli-enc`, S1–S8) and honours the same rate contract, with the byte budget as
its knob.

### There is no sample-rate table, and in v1 there cannot be one

ULI2's rate is **fixed at 32,768 Hz** (decision log, "Rate flexibility — v1
fixed"): the container carries `sample_rate`, and this decoder rejects anything
but 32,768 (`format::RATE`). So capacity is a function of **bitrate**, and
bitrate is the encoder's album-wide allocation (`--budget`, `--cap`), not a rate
choice. An album longer than ~43 minutes therefore has two levers, and they are
not equivalent.

**Lever 1 — a lower bitrate budget: no format change, costs fidelity.** Fill the
same 33,250,412 B payload at a lower rate:

| target bitrate | bytes/s | **play time on 32 MiB** | what else moves |
|---|---:|---:|---|
| 101.9 kbit/s (product) | 12,735 | 43:31 | the reference album's 32.29 / 25.78 dB; this tree's worst frame 96.02% |
| 80 kbit/s | 10,000 | 55:25 | fidelity cost **unmeasured**; entropy/dequant CPU falls |
| 64 kbit/s | 8,000 | 69:16 | as above, further |
| 51 kbit/s | 6,375 | 86:56 | as above, further |

This lever *helps* part of the CPU: a coarser quantiser leaves fewer nonzero
coefficients, so the entropy, dequant and M/S work falls. The synthesis half does
not move — it was ~68% of the frame at the last attribution — so read the saving
as confined to the other third. Its cost is fidelity, and nothing in this
repository measures the trade below 102 kbit/s — the reference's own record only prices `--cap 74`
against uncapped (~0.3 dB), not a budget change. A fidelity figure for 80 or
64 kbit/s would have to be measured on the committed corpus first.

**Lever 2 — a 16,384 Hz mode: a format and encoder change, costs the top
octave.** At the same bits per stereo sample, halving the rate halves the bytes
per second (~50.9 kbit/s, 6,367 B/s), so the same 32 MiB cart holds **≈ 87:03**
— and because a frame is still 512 samples, the decoder's work per frame is
unchanged while frames arrive half as often. The frame period doubles to 524,288
cycles, so the album's measured costs become **decode 42.2% / gate total 48.0%**
of the period: half the CPU per second of audio, and roughly double the headroom
for a UI. What it costs is everything above 8 kHz
(Nyquist), all of this file's measurements would have to be re-taken (none of
them transfer), the parser's rate check and `format::RATE` change, and the
encoder needs the new rate plus a budget at the same bits/sample.

One note on the application seam, so none of this is read as a conflict. The
album player is being built out against **one** backend today — FLAC — and its
16,384 Hz product clock is *that backend's* rate: the `rate_hz` declaration and
the GAFP packer's profile refusal (`ALBUM-PLAYER.md` Q14), and the single
`RATE_LOG2` the application currently ties its geometry to. §4.2b's
one-backend-per-ROM choice already has the clock derived from whichever backend
is linked as PR-3 work (PR-2's D4), so a ULI2 backend at 32,768 Hz does not
contradict the application: it exercises the seam as designed. A 16,384 Hz ULI2
*mode* would instead coincide with the app's present constant (no geometry change
at all), while keeping 32,768 Hz keeps the band every ULI2 measurement in this
file was taken in. Decide that on capacity, CPU and the top octave — not on the
application's present constant, which is the FLAC path's.

The two levers compose, and the composition is where "long album" stops being
interesting: 16,384 Hz at ~25.5 kbit/s (half the product's bits per sample again)
fills the same cart with **≈ 174 minutes**, at a fidelity nobody has measured. The
empirical check for any of this is one corpus run — encode the same master at the
new target, `make uli-album-bench` and `make uli-gate` for the cycles, and a
fidelity run for the dB. Until that exists, none of these rows is a claim.

## What we are building

### Crates

```
crates/uli-lite/           reference + oracle (not shipped since 2026-11-14)
  src/lib.rs               public facade; `Kernels`/`PortableKernels` seam
  src/bitstream.rs         MSB-first u16 reader, EG0
  src/format.rs            ULI2/ULA2 constants
  src/tables.rs            ULA2 tables-blob parser; canonical Huffman + LUT
  src/tables_data.rs       synthesis tables generated from the reference
  src/imdct.rs             integer pre/FFT/post and window/OLA (the reference;
                           compiled in ARM mode on ARM targets since 1b)
  src/frame.rs             dequant, M/S, frame decode, int8/int16 output
  src/album.rs             ULA2 header, track/seek tables, strings
  tests/reference_corpus.rs + tests/fixtures/
  examples/gen_expected.rs frozen-vector maintenance tool

crates/uli-lite-gba/       the product decoder — every hot kernel hand-written ARM
                           asm in `.iwram`, plus the ARM-mode entropy/dequant path
  src/decoder.rs           `GbaDecoder`: closed-world reader, `HotState`, `ClassTables`
  src/lib.rs               `ArmKernels` + the kernel dispatch and `.iwram` statics
  asm/{pre,post,ola,ms}_arm.s, asm/fft_arm_v5.s   the five kernels, each twinned
                           bit-exactly against `uli_lite::imdct` on the ARM7TDMI
  tests/twin.rs            kernel differential vs the portable reference
  tests/product_twin.rs    full-frame differential vs the portable decoder
  tests/premise.rs         the closed-world premise (`rbits`/`esck`) over the
                           fixture and every generated corpus

examples/uli_bench/        the measurement vehicle: proves its own decode, then
                           times full frames, per-kernel sums and both kernel
                           realisations; also the attribution and gate arms
examples/uli_player/,      the shipped player ROM, the ring/feeder host suite
crates/uli-playback/       and the playback data path
examples/album_probe/      the album manifest probe (AP-0), not the codec
```

Both crates are **standalone workspaces** with their own `[workspace]` table,
exactly like `crates/flac-lite` and `crates/flac-lite-gba`. They inherit the
root `.cargo/config.toml` (`thumbv4t-none-eabi`, `-Zbuild-std=core,alloc`,
`-Tgba.ld`, `arm7tdmi`); do **not** add a local `.cargo/config.toml`, because
cargo concatenates target rustflags and the linker script would be passed
twice. The overlay is `publish = false`; the core can be published when its API
is stable.

### Boundaries

- **Decoder and Rust encoder both landed; the asset path is local.** `crates/uli-enc`
  is the product encoder (S1–S8), and `scripts/uli_prep.py` / `scripts/uli_resample.py`
  are the local source-preparation path (W2, 2026-11-27). The C/OpenMP tool from
  `gba-audio` is the optional byte-exactness oracle only. General Python
  orchestration and reusable external tools such as `ffmpeg` stay allowed.
- **No C, no dependency, everything in-repo.** Arm-mode asm may be adapted from
  the reference implementation; **C source may not be incorporated,** and there
  is **no build, link or vendoring dependency on `gba-audio`** — every artefact this
  project builds, tests or ships lives in this repository, and the asset path uses
  the in-repo encoder, prep scripts and Rust pin (W2, 2026-11-27). The C tool is
  only the optional `make uli-accept` oracle. *(Updated 2026-12-11: the adaptation
  permission was never exercised — the implementation was written independently
  from scratch, and `gba-audio` is an independent project whose licence has no
  bearing on this repository; see `NOTICE.md`.)* This is the form the isolation rule
  takes for the asm work (PR C-1) and it is unchanged for tooling.
- **No `agb` in the core.** The core is platform-free; the product ROM composes
  it with the playback layer. This is what makes host tests and future reuse
  possible.
- **No allocation.** The caller owns the decoder state and the output buffers.
  The `UliDec` state is large (~105 KB, mostly the 10-bit Huffman LUTs) and
  belongs in EWRAM on the GBA; the core crate must not hard-code that placement.
- **No float.** Integer/fixed-point only. The ARM7TDMI has no FPU, and the
  fixed-point reference already exists.
- **Codec core separate from the `ULA2` container.** A consumer that has raw
  frames or a different container can use `frame` without `album`.
- **Unsafe is confined to the overlay.** The core can be `#![deny(unsafe_code)]`
  (or an audited, tiny budget for slice split/placement); the overlay’s asm/FFI
  carries the SAFETY blocks, following `flac-lite-gba`’s pattern.

### The encoder and the asset path, as they stand

`crates/uli-enc` **is** the product encoder (S1–S8): forward MDCT, the RD search
with M/S, two-pass table training, album-wide allocation, the per-frame cycle
cap, the ULA2 container/tables/seek/strings writer. Its blobs are what every
bake ships, and it is **byte-exact to the recorded oracle on every acceptance
cell** (`make uli-accept` MATCH on `fast`, `tiny`, `biomaster`, `off-default`,
`adv`; `cross60` is not run while `adv` is present). The C/OpenMP tool from
`gba-audio` is that oracle and nothing else — never linked, never on an asset
target. The asset targets (`uli-album-asset`, `uli-adversarial-asset`,
`uli-cross-asset`, `uli-two-track-asset`) use `crates/uli-enc`,
`scripts/uli_prep.py` / `uli_resample.py` and the Rust pin generator: a fresh
clone needs ffmpeg and Python, not a `gba-audio` checkout (**W2 closed the last
dependency, 2026-11-27**). Determinism is E-R5's four rules plus
`tests/determinism.rs` and a round trip through `uli_lite::Album`.

What remains on the encoder track is **S9** (the `--dacw 1` objective, the SNR
licence test) and one named follow-up from S8: **E-R9 is met in mechanism, not
in rationale** — the 43.5-minute album encodes in ~40 min against the
reference's 14½, because every candidate is coded exactly rather than
estimated.

**The isolation rule, in its settled form:** C-language tooling and `gba-audio`
source may not be **reused or depended on**; general Python orchestration and
reusable external tools (`ffmpeg`) are fine. The adaptation permission for asm
was never exercised — the implementation was written independently from scratch
(2026-12-11, `NOTICE.md`). The test tree follows the rule too:
`gen_expected.c` became `crates/uli-lite/examples/gen_expected.rs`, and the
committed expected file remains the frozen C-pinned reference — the Rust tool is
a maintenance generator, **not** an independent oracle, so a failing decoder
test must never be "fixed" by regenerating it. And the finding that is not about
this encoder at all: **the oracle is a binary, not a specification** — see the
decision log's ruling of 2026-11-25 and `make uli-oracle-check`.


### Suggested public API

The implemented shape:

```rust
pub trait Kernels {
    fn pre(x: &[i32; M], z: &mut [i32; 2 * H]);
    fn fft(z: &mut [i32; 2 * H]);
    fn post(z: &[i32; 2 * H], y: &mut [i32; M]);
    fn ola(y: &[i32; M], p: &mut [i32; H], out8: &mut [i8], out16: Option<&mut [i16]>);
}

pub struct Decoder<'a, 's, K: Kernels = PortableKernels> { /* album + caller state */ }

impl<'a, 's> Decoder<'a, 's, PortableKernels> {
    pub fn new(album: Album<'a>, state: &'s mut DecoderState) -> Result<Self, Error>;
}

impl<'a, 's, K: Kernels> Decoder<'a, 's, K> {
    pub fn with_kernels(album: Album<'a>, state: &'s mut DecoderState) -> Result<Self, Error>;
    pub fn decode_frame(/* int8 L/R, optional int16 L/R */) -> Result<FrameInfo, Error>;
}
```

`FrameInfo` reports bits consumed and the per-frame operation counts used by the
cycle model. `PortableKernels` is the reference; `uli_lite_gba::ArmKernels` is
the product's ARM/IWRAM realisation. The core keeps the reference for host
tests and as the oracle; the product is free to be GBA-shaped.

---

## The measurement corpus — how `examples/uli_bench/assets` is generated and used

The acceptance corpus is **generated, never committed**. The tracked inputs are the master
audio and the scripts/targets that transform it; the blob, the `album.f32` intermediate, the
reference decode and the pin modules are build output (`.gitignore` has the whole list under
"PR E's album corpus"). This is the tree's normal division: a tracked instrument input, its
per-build forms as output.

### `biomaster` — the 4.3-minute reference master

`assets/sound/bioluminescent.wav` is the **96 kHz / 24-bit stereo master** (258.6 s). The
`bioluminescent-32768hz-8bit-stereo.wav` beside it is a preprocessed derivative for listening,
**not** the encoder's input; the encoder path resamples the 96 kHz master itself.

```sh
. .agents/env.sh                 # the venv python3 + ffmpeg; no GBA_AUDIO needed
make uli-album-asset
```

That target is now self-contained in this repository:

1. `scripts/uli_prep.py assets/sound/bioluminescent.wav --out examples/uli_bench/assets`
   — decode with ffmpeg and resample 96 kHz → 32,768 Hz through the in-repo
   `scripts/uli_resample.py` (copied from the reference's FFT resampler); writes
   `album.f32` (f32 interleaved stereo at PCM16 scale) and `tracks.tsv` (one track here,
   `bioluminescent`);
2. `crates/uli-enc` — `uli-enc --album … --tracks … --out … --rd --budget 3294000 --cap 74
   --threads 8` (override with `ULI_ALBUM_BUDGET` / `ULI_ALBUM_THREADS`) →
   `examples/uli_bench/assets/biomaster.uli`;
3. `crates/uli-lite/examples/gen_album_pin.rs` — the bit-exact Rust decoder's FNV over its
   int8 output → `examples/uli_bench/src/album_pin.rs`, the pin the bench ROM checks itself
   against.

No step needs `$GBA_AUDIO`. The optional C oracle is used only by `make uli-accept` (the
byte-exactness measurement) and by the fixture/probe maintenance instruments, never by an
asset target.

`make uli-accept` uses the **PCM pair**, not the blob: the `biomaster` and `off-default` cells
encode `assets/album.f32` + `assets/tracks.tsv` with the flags in `scripts/uli_accept.py`.
`make uli-bench` / `uli-gate` / `uli-album-bench` use the blob and/or the generated pin.
`ULI_ALBUM_WAV` points the same target at another master; the corpus's identity for
acceptance is the PCM pair and the flags, not the WAV.

### The other corpora

| target | input / recipe | outputs (gitignored) | used by |
|---|---|---|---|
| `make uli-cross-asset` | `scripts/data/uli_cross_tracklist.json`; `scripts/uli_cross_album.py` downloads the 12 CC-licensed tracks (cache `ULI_CROSS_CACHE`), trims/fades per the vendored recipe, then `scripts/uli_prep.py` | `assets/cross/{album.f32,tracks.tsv}`, `cross.uli`, `src/album_pin_cross.rs` | the `cross60` cell, album-scale bench/gate |
| `make uli-adversarial-asset` | `scripts/gen_adversarial_corpus.py` (synthetic 10 s, offline) | `assets/adv/{album.f32,tracks.tsv}`, `adv.uli`, `src/album_pin_adv.rs` | the matrix's fourth slot when present — it **replaces `cross60`**, which is how the matrix has always behaved |
| `make uli-two-track-asset` | `assets/sound/bioluminescent.wav` twice through `scripts/uli_prep.py` | `assets/two/{album.f32,tracks.tsv}`, `biotwo.uli`, `src/album_pin_two.rs` | `uli-player-two-track`, the seek witness |

`make uli-accept` defaults `ULI_ACCEPT_ASSETS=examples/uli_bench/assets` and resolves it to an
absolute path (the encoders run with `cwd` inside a temp directory). Pass
`ULI_ACCEPT_ASSETS=<dir>` for a corpus elsewhere. The `fast` and `tiny` cells are generated in
that temp directory by `scripts/gen_uli_fast_cell.py` and the fixture generator and need no
corpus at all; `make uli-accept ULI_ACCEPT_ONLY=fast,tiny` therefore runs on a bare checkout.

**Why the prep script is local.** The asset path used to shell to the sibling's
`encoder/prep.py` and `eval/gba_dac_model.py`. It now uses `scripts/uli_prep.py` and
`scripts/uli_resample.py`, copied into this repository with the resampler's arithmetic kept
verbatim, so a fresh clone can prepare and encode a corpus without a `gba-audio` checkout.
The cross-album tracklist and its CC licence notice are vendored under `scripts/data/`.
ffmpeg/ffprobe, numpy and scipy remain ordinary external tools, which the project's rule
allows. The optional C oracle is not a build or asset dependency.

**Where the pins come from.** None of the `album_pin*.rs` files is an oracle of its own:
`crates/uli-lite/examples/gen_album_pin.rs` decodes the blob with the bit-exact Rust
reference decoder and emits the FNV-1a 32 of the little-endian per-frame int8 hashes. The
product decoder is twinned against that reference, so the pin is a reference-vs-product
witness. `scripts/uli_album_pin.py` is retained only as an **optional** off-tree cross-check
against a C decoder's `--ref` output; it is not used by any target. The blob and the pin are
regenerated together; a pin without its corpus is unreachable, which is why both are
gitignored.

### As measured

The asset targets run from a bare checkout with ffmpeg and the venv python; no
`GBA_AUDIO`. The generated blobs are byte-identical to the C-produced
predecessors — `biomaster` `sha256 49eb6a11…` (3,293,128 B; pin `16553` /
`0x82452d43`), `adv` `sha256 1a0c8856…` (127,380 B; pin `641` / `0x58163b26`) —
and `make uli-accept` reports MATCH on all five cells. The two-track corpus uses
**`--dacw 0`** (the reference's default `--dacw 1` is S9); pin `33104` /
`0xf585bb77`. `cross60` is not run while `adv` is present; its target is
code-complete but its 2026-11-16 blob/period figure predates the clean-oracle
rebuild and is **flagged for re-measurement at the next full `uli-cross-asset`**.

## Implementation status

**ULI2 is at near-parity with the C + ASM reference and is the repository's
product codec.** The figures of record are §Gates and "Measured facts of record"
below; the step-by-step ladder that produced them (PRs A–E, the root-cause
audit, the closed-world pass, the asm landings) is git history. What the
measurement sequence established, in the order it was established:

1. **Codegen and placement dominated, and were portable fixes.** The first
   on-target frame was 25.3x the period: Thumb-1 has no 64-bit multiply (44
   `__aeabi_lmul` sites — compiling the kernels ARM-mode, a bit-exact
   source-level no-op, cut the frame 2.2x), and cartridge fetch at WAITCNT 4/2
   cost 2.5x versus the *same code* in `.iwram`. Bounds checks were only an 8%
   residual once the code was ARM. Lesson kept: **price codegen and placement
   before asm**, and before any micro-optimisation.
2. **The entropy/bit-reader path was the real blocker** (911,465 c/frame at
   Phase 1b, untouched by kernel work) — hence PR B's GBA-first hot path with
   the 32-bit cached window, then the closed-world reader.
3. **The kernel prize was bounded by arithmetic** — a perfect kernel port
   removes at most what the kernel table says — so asm was written where the
   table said it paid (`pre`/`fft`/`post`/`ola`/M-S), each twinned bit-exactly
   on the ARM7TDMI, and never where it did not.
4. **Playback was gated on decode** the whole way: at PR B's 204% a feeder
   would underrun continuously; the feeder (`crates/gba-playback`, the FLAC
   path's ring, `RingFeed<const RING: usize>` with `truncate()`) was reused,
   not forked, and the output stage serves mono fold-down after full stereo
   decode, preserving ULI2's fused rounding (`(acc + 2^39) >> 40`).
5. **The retirement step is done**: both units run both codecs, ULI2 is the
   default, FLAC is the A/B arm, and `flac-lite` remains in the tree as the
   library C1 built.

Phase vocabulary (Phase 0/1/1b/1c/1d/2/3, PRs A–E, C-1/C-2/C-3) is historical:
the names appear in old commit messages and in the decision log; no current
text depends on them.


## Gates

These are the ULI2 equivalents of the FLAC C1/C2 acceptance criteria. They are
claims to be measured, not inherited from `gba-audio`.

| Gate | Claim | Witness |
|---|---|---|
| **U1 — reference** | `uli-lite` remains a bit-exact, host-testable reference and oracle (no longer a portable-product claim). | `make uli-test`; committed corpus; thumbv4t `check` |
| **U2 — bit-exact host** | The Rust core matches the C integer reference frame-for-frame on the committed corpus and rejects malformed frames without panic. | `make uli-test`; pinned hashes |
| **U3 — bit-exact product** | The product path decodes the corpus to the pinned int8/int16 frames, in the host full-frame twin and on the target. | **Met.** The product path is `GbaDecoder` with all five kernels in hand-written ARM asm (`ArmKernels` remains as a kernel overlay, not the product). `make uli-overlay-test` (host, both builds), `make uli-bench` (target pins), `make uli-kernel-twin` (asm vs Rust on the ARM7TDMI). |
| **U4 — real-time decode** | Worst decode frame fits the product budget at WAITCNT 4/2; the gate total (decode + convert + IRQ + DMA) is under the agreed ceiling, written down as the **262,144-cycle period** (mGBA, no UI — not a hardware playback claim). | **Met (2026-11-19):** album decode wall **194,695 worst / 169,354 mean = 74.27% / 64.60%**; gate total **226,152 / 200,624 = 86.27% / 76.53%** — **13.73 points of margin at the worst frame, zero starved periods over 16,552**, `frames_over_period=0`. Against the C+ASM reference's own record (decode 69.43%, gate 73.63%) that is **1.070x on the decode wall**; of the remaining 12.6-point gate gap only 4.84 points are decode, the other 7.80 being the convert/IRQ/DMA half at ~2.9x C's cost. `make uli-gate`. The ladder that got here (PRs A–E, the root-cause audit, the closed-world pass) is git history. |
| **U5 — product playback** | 32,768 Hz product path runs with zero underruns and a clean period audit. | **Met on hardware (GBA SP, 2026-11-16) for the three player ROMs, two runs each, identical to the cycle**: headphone 94.52% worst / 81.39% mean, speaker 95.89% / 82.61%, two-track 94.56% / 80.92%, all with 0 underruns; the GBA 001 was unavailable. **With one open defect**: the 1 Hz text redraw delays the feeder past the DMA's grace on 104 of 16,553 periods (audible splices; `late`, not underruns), so the audio default is the end-only screen until the UI is made non-blocking. **Met in mGBA too.** `make uli-player` (headphone) and `make uli-player-speaker`: zero underruns, period audit closed (periods = served + 1 tail), ring full, three builds measured (2026-11-16). **Remaining hardware debt:** the GBA 001 was unavailable, so the two-unit half is not done; the SP run above covers the three player ROMs, two runs each. The open UI defect is W4's. |
| **U6 — memory** | IWRAM/EWRAM/stack stay inside the product budget with the UI and feeder linked. | **Met for the decode/player path (2026-11-19):** `.iwram` 26,496 B of 32,768 (code + `HotState` 8,192 + `ClassTables` 560 + `q3`/`clz6` 148); stack high-water 948 B (bench) / 1,988 B (gate); code tables in `.ewram`. The UI is not in the gate arm, so this is re-checked when the UI lands. `make uli-gate`; linker map. |
| **U7 — licensing/spec** | A public crate, if published, has a permissive license and a standalone format specification; otherwise it remains `publish = false`. | **Licensing settled (2026-12-11): the crates are first-party and MIT**, covered by the root [`LICENSE`](LICENSE) — the ULI2 implementation was written from scratch for this project, and `gba-audio` is an independent project none of it derives from; `NOTICE.md`'s two "unresolved" rows are resolved. **They remain `publish = false`** until a standalone format specification exists (the other half of this row). |

The U4 ceiling is not copied from `gba-audio`'s 75%: this tree's UI, feeder and
animation budget decide it, and it was written down as **the 262,144-cycle
period** — the gate total is measured, not assigned, and it now sits at **86.27%
worst with 13.73 points of margin**. Whether that margin survives the UI is the
open question, which is why U4's claim stays "the period" rather than a playback
claim on hardware; the hardware half lives in U5.

---

## Measured facts of record

The durable measurements, condensed from the per-run ledger
(`crates/uli-lite/RECORD.md`, deleted 2026-12-16 — the full per-run arms and the
step-by-step narrative are in git history). mGBA, WAITCNT 4/2
(0x0000, no prefetch), 262,144-cycle period, no UI. Every figure is at
32,768 Hz / hop 512 (`SAMPLE-RATE.md` §3); a different configuration inherits
none of them.

**Decode wall and gate total (of record, 2026-11-19):** album decode wall
(worst 194,695 / mean 169,354) = 74.27 % / 64.60 % of the period; gate total
(decode + convert + IRQ + DMA) 226,152 / 200,624 = 86.27 % / 76.53 %, zero
starved periods over 16,552. Against the C+ASM reference (decode 69.43 %, gate
73.63 %) that is **1.070x on the decode wall**; of the 12.6-point gate gap,
4.84 points are decode and **7.80 are the convert/IRQ/DMA half at ~2.9x C's
cost** — the output path, not the codec, is the largest remaining difference
(W4's optional target).

**Kernel attribution (the clean 2026-11-18 table, 129-frame corpus).** Removal
arms are contaminated (removing a stage charges downstream cost changes to it;
`pre`'s delta measured 1.61x too large), so the arms *add a second identical
instance* and stay bit-exact. Mean share of a decode frame, and ratio to C's
per-channel rows: `fft` 66,079 c (36.3 %, 1.05–1.09x — the only derived row,
`synth − pre − post − ola`); entropy + dequant 41,972 c (23.0 %, at or below
C's 42–48k); `ola` 30,120 c (0.98x, ahead); `pre` 17,669 c (0.91x, ahead);
M/S 2,834 c mean (0.64x, ahead); `post` ~1.03x after its asm landing (18 → 14
instructions per iteration, −3,061 c on every frame). Kernel cost varies with
frame content more than the gaps being adjudicated (entropy spread 26x across
the corpus), so single-frame ratios against C prove nothing; only all-frames
means on the same corpus do.

**The wins, in order** (frame deltas of real changes, not projections): FFT
multiply operands reversed (twiddle→Rn, data→Rs; −6,993 mean — the largest win
since register pinning); the M/S kernel (`asm/ms_arm.s`, worth ~3,300 by
instruction count, −2,289 mean); frame-pointer omission (the target-spec
change, `targets/README.md`); asm FFT v5 (−9,516 at f98), `pre` (the
cursor shape, not the arithmetic, −2,569), `ola` (−3,836), `post` (−3,061);
the entropy/dequant rewrite plus register-pinned window (`Step 1a/1`) and the
cursor rewrite; the `ldrh` reader and loose-ends contract sweep (−1,925 mean).
Three things tried and rejected: register relief in `dec_chan`, the branchless
clamped reader refill (+1,352 c — the branch stays), folding `bad` per refill.

**Placement (codec arm):** `.iwram` 26,496 B of 32,768 (code + `HotState` 8,192
+ `ClassTables` 560 + `q3`/`clz6` 148); stack high-water 948 B (bench) /
1,988 B (gate); code tables in `.ewram`. The product image's placement (with
the app) is `PLAN-OF-RECORD.md` W3.4a and `AGENTS.md` gotcha 13.

**Synthesis-table placement (the #321 first-cut A/B, 2026-12-27).** The five
synthesis tables (PERM/PRE/POST/TW/WIN, 8,672 B) are placed by a `uli-lite-gba`
feature arm: `iwram-tables` puts all five in `.iwram` (the C reference's layout,
the fastest, and the pre-#321 default); `iwram-tw` puts only TW in `.iwram`;
`ewram-tables` — the default since #321's first cut — moves **PRE alone**
(2,048 B) to `.ewram` to buy back stack headroom for the hardware-crash fix
(`HARDWARE-CRASH.md` §14). The per-table EWRAM read penalty, same-image A/B on
the 129-frame fixture (worst `prod8` frame, every other table in `.iwram`):
**PRE/POST/WIN each +5,120 c/frame (2.5 c/B), PERM +1,024 c (2.0 c/B); all four
together +16,384 c** (the decomposition is self-consistent: 3 × 5,120 + 1,024).
EWRAM is also *cheaper than cartridge* for these tables — the all-four-EWRAM arm
ran 2,048 c/frame faster than PRE-EWRAM-rest-in-ROM — so a moved table belongs
in EWRAM, not back in ROM. Against the product's 13,516 c of headroom to the 95%
producer-frame cap, all four bust it (96.1%); **PRE alone (+5,120 c) is the
smallest subset that clears both bars** — ≥ 2× the ~852 B the hog fixture needs
bought back, and ≥ 2 points under the cap. Product effect: `.iwram` 26,120 →
24,072 B (stack budget 6,392 → 8,440 B), producer frame 235,520 → 241,152 c
(89.8% → **92.0%**), hog fixture margin −60 → **+1,988** (the seated breach now
survives). Bit-exactness is placement-invariant and witnessed by the bench pins
on every arm. The measured follow-up if a cart still crashes is PRE+POST
(4,096 B, +10,240 c, 93.8%); PRE+POST+WIN busts the cap (95.7%).

**Method that earned these numbers** (apply to any measurement-bearing change
here): by-difference arms must be bit-exact (double-call, not remove); every
arm carries a same-image control and two runs identical to the cycle; a kernel
row is a locator, a frame delta is a result; the pins (`xover=0 hfnz=0`, the
album folds, the on-target kernel twin) gate every arm.

---

## Keeping FLAC

FLAC and ULI2 answer different questions:

- **FLAC is lossless and standard.** Where an asset fits, it is the highest
  fidelity the 8-bit DAC can produce. `flac-lite` is also a genuinely reusable
  `no_std` Rust library, which was the point of C1.
- **ULI2 is lossy and fits a full album.** At 32 MiB and ~43 minutes, it is the
  best measured codec in this tree’s target class.

Therefore:

- The **product default** moves to ULI2 for album-length music.
- The **`flac-lite` crate stays** as a standalone library and an optional
  backend. Its C1 acceptance is unchanged.
- The FLAC **product example/gates** may be archived or kept as an A/B arm;
  they are not deleted. The root crate already has no FLAC dependency, so the
  baseline ROM is unaffected either way.
- Do **not** link both decoders in a shipping ROM. Use mutually exclusive
  features; the memory and code budgets are tight.

This preserves the reusable lossless library and adds the high-fidelity lossy
product codec without pretending one codec covers both jobs.

---

## Risks and open questions

1. **Licensing — settled (2026-12-11); publishing still open.** The repository carries
   MIT at the root ([`LICENSE`](LICENSE), commit `1bbd9e1`) and
   [`NOTICE.md`](NOTICE.md) records the third-party terms. The provenance question is
   ruled: the ULI2 implementation was written **from scratch** for this project —
   `gba-audio` is an independent project, and nothing here derives from it — so
   `uli-lite`, `uli-lite-gba`, `uli-enc` and the two prep scripts are **first-party
   code under the root MIT licence**. The
   hand-authored assets (audio, art) are licensed separately under
   [`LICENSE-ASSETS.md`](LICENSE-ASSETS.md) (CC BY-NC-SA 4.0). What remains open is the
   **publish** decision: the crates stay `publish = false` until a standalone format
   specification (`FORMAT.md`) exists, per U7.
2. **Format stability.** ULI2 is versioned (`ULA2` version 1) but not a
   standard. Pin the reference commit, write a standalone `FORMAT.md` before
   publishing, and treat bitstream changes as breaking.
3. **Tonal/sustained material — accepted for v1 (2026-11-14).** The format is
   fixed: no long-block mode, no window switching. Recorded for fidelity
   reporting, not as work. Fixed hop 512 regressed on the harpsichord
   track in `gba-audio` (24.8 dB plain vs 28.4 dB at hop 1024). ULC’s window
   switching is the alternative. Measure the repertoire before claiming ULI2 is
   universally better; a long-block ULI2 mode would be a format change.
4. **Memory.** The reference `UliDec` is ~105 KB, mostly 10-bit Huffman LUTs;
   the GBA port uses ~22.6 KB IWRAM and ~96 KB EWRAM. The LUT width is an
   implementation detail, not part of the bitstream, so an 8-bit or smaller LUT
   is possible at a CPU cost. Measure before deciding.
5. **CPU inheritance — closed (2026-11-19), and it was codegen.** The
   reference's 73.63 % gate total is *its* C/ARM build's and must never be read
   as transferable. This port started at **25.3x the period** and the causes
   were fixed in the order §Implementation status lists. It now measures
   **1.070x on the decode wall**; the residual is the densest frames, not a
   systemic gap. What is *not* closed is the gate: the convert/IRQ/DMA half
   costs ~2.9x C's — 7.80 of the 12.6 points still behind (W4's optional
   target).

6. **Encoder independence — closed (W2, 2026-11-27).** See "The encoder and the
   asset path, as they stand". S9's quality arm and the publish decision remain
   separate (Risk 1).
7. **Rate flexibility — v1 fixed (2026-11-14; the model is Q22).** 32,768 Hz,
   hop 512, stereo. Higher rates (65,536 Hz) would be a format/encoder change,
   explicitly out of scope, and no configuration other than the measured profile
   may be assumed — see the Q22 ruling in the decision log and
   [`SAMPLE-RATE.md`](SAMPLE-RATE.md) §11a for what admitting one would take.
8. **Output-stage fairness.** Compare ULI2 against FLAC/ULC through the same
   8-bit quantiser, or preserve ULI2’s fused rounding and account for the
   difference. Half an LSB matters at this noise floor.

---

## Decision log — the rulings that bind, not the diary

The dated diary (every landing, every re-take, every correction) is git history;
the numbers inside those entries were the numbers *of that day*. What follows is
every ruling from it that still binds a change today, plus the alternatives the
product decision rejected.

**A codec does not own a clock (Q22, ruled 2026-12-01).** Reviewing the W3.2
bake, the caller rejected "a backend selector names its stream clock": rates are
**explicitly configured, never inferred from the codec**; their derived
properties — periods above all — are **computed or read from the configuration,
never assumed**; an incompatible rate **may be refused**, but refusing it must
not become a reason to treat the rate as a codec property; and **defaults are
allowed but are not the only path**. The full spec is
[`SAMPLE-RATE.md`](SAMPLE-RATE.md). The consequence this track owns: ULI2's
admitted set is still **one profile** (`uli2-32768x512`), every cost figure here
is stated at it, and "ULI2 supports other rates" remains **a decision plus a
measurement this track has not made** — which is why `format::admits_stream` is
a predicate and nothing else (two numbers in, a bool out: asking is legal,
supplying is not).

**The oracle is a binary, not a specification (ruled 2026-11-25).**
Byte-exactness is pinned to the contraction-free rebuild (`-ffp-contract=off`,
sha256 `1991ee6c…`, zero fused decision sites); the old `-march=native` binary,
with 35 fused multiply-adds, survives only as the `native` acceptance profile.
`make uli-oracle-check` fails on any other binary — run it before any
byte-exactness claim. Corollaries, all learned the hard way: FP contraction is
a *build-time* choice that changes stream bytes; an algebraic cancellation
(`lam*(bands+1)` vs `lam*bands`) **does not cancel in floating rounding** — the
M/S header bit's `+1` belongs in the domain comparison, at two separate sites;
and a table blob the reader never parses (the 1,053-byte residue class) is
invisible to every round trip and needs a golden of the oracle's own bytes.

**The product ROM is closed-world (ruled 2026-11-19).** A well-formed stream is
an assumption the bake gate proves before the ROM exists, so the hot reader does
no bounds tests and carries no error flag — under a 16-bit refill contract, with
`rbits ≤ 5` / `esck ≤ 2` owned by the **encoder** (`E-R4`). `tests/premise.rs`
seeds the proof; `uli_lite` remains the checked oracle. The correction the first
version of this ruling needed (`rbits == 0` → `≤ 5` per PAIR class) is recorded
in PLAN-OF-RECORD → "The closed-world reader".

**The build target is a checked-in spec (2026-11-17).** The frame-pointer-
omission target change (`targets/README.md`) was the single largest
build-level win; a bare `-C target-cpu` or a guessed flag set is not the build.

**v1 scope is frozen (2026-11-14).** Stereo; 32,768 Hz / hop 512; no long-block
mode and no window switching (the tonal-material regression at fixed hop is
accepted and recorded, not worked); 65,536 Hz would be a format change and is
out; higher fidelity is S9/repertoire work, not a container edit. GBA-first:
portability is not a product goal, and the ARM-mode attribute is gated on
`cfg(target_arch = "arm")` so the core stays host-clean.

**asm is in-repo, C is not (2026-11-14).** Hand-written ARM asm may live here
and is twinned against this repo's oracle; no `gba-audio` source or C tool is
on any build or asset path (E-R1; W2 closed the last one 2026-11-27 — the C
encoder is only the off-tree oracle `uli-accept` runs).

**Licensing is settled (2026-12-11); publishing is not.** The ULI2 implementation
was written **from scratch** for this project — `gba-audio` is an independent
project and nothing here derives from it — so the crates are first-party under
the root MIT licence; hand-authored assets are separately CC BY-NC-SA 4.0. The
crates stay `publish = false` until a standalone `FORMAT.md` exists (U7).

**W3.5's switch rulings (2026-12-07).** The margin-to-failure sweep is **not** a
precondition for the codec switch (caller); the UI gates move with it because
the UI only implements layout elements; and the `uli2` bake writes **real
per-track content pins** (`gen_track_folds`), so **every audited ROM re-decodes
the visited tracks on the target and matches the reference decoder's fold** —
ARM-vs-reference on the bytes that ship. The two-unit / two-codec witness is
that run: played to the end, by ear, clean, `PASSED`.

### Alternatives considered and rejected for the product

- **Stock ULC** — public and reusable, but lower measured fidelity in the
  gba-audio ULC-format arms, a float reference with no integer oracle, a
  2,403-line asm player, and 2–3 frame latency at its default block size. It
  still needs its own spike before any comparison (git history: `ULC.md`,
  deleted 2026-12-16).
- **Opus** — more compression, but float/CELT cost on a no-FPU target and a
  std-heavy Rust ecosystem; closed after a real decode instrument measured it
  (`examples/opus_spike/README.md`).
- **Lossy-prequant + FLAC** — keeps the FLAC container but measured about
  5.5 dB behind ULI2 after the DAC.
- **New repository first** — rejected as premature; the crate boundary is the
  extraction seam, and cross-repo version skew would slow decoder / player
  co-evolution.
