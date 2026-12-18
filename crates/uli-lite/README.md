# `uli-lite`

A minimal, `no_std`, zero-dependency, zero-allocation decoder for the ULI2
bitstream and the ULA2 album container.

Since **2026-11-14 this crate is the reference and oracle**, not the shipped
decoder: ULI2 is a GBA product codec, so the product path lives in
[`../uli-lite-gba`](../uli-lite-gba) and is allowed to be ARM-mode, unchecked
and `.iwram`-resident. The constraints listed below are kept here because they
make this crate a cheap, host-testable witness — not because the product must
be portable. The live plan is
[`PLAN-OF-RECORD.md`](PLAN-OF-RECORD.md).

This is the core described in [`../../ULI2.md`](../../ULI2.md). It is bit-exact
with the C reference in `gba-audio/src/uli/uli_dec_ref.c` and `uli_tables.c`,
which it consults only as an oracle (nothing here derives from that code; see
`NOTICE.md`):

- integer/fixed-point only, no float;
- no allocation; caller-owned [`DecoderState`] and output slices;
- no `agb`, no GBA registers, no platform-bound assembly;
- the ULA2 container parser is a separate module, so raw-frame consumers can
  use the codec without the album layer.

The GBA overlay (`uli-lite-gba`) provides the ARM kernels and the
`.iwram`/`.ewram` placement. The portable kernels here are the correctness
reference and the fallback for platforms without the overlay.

## API shape

```rust,ignore
use uli_lite::{Album, Decoder, DecoderState};

let album = Album::parse(blob)?;
let mut state = Box::new(DecoderState::new()); // on the GBA: a static in EWRAM
let mut decoder = Decoder::new(album, &mut state)?;

let mut out8l = [0i8; 512];
let mut out8r = [0i8; 512];
let info = decoder.decode_frame(&mut out8l, &mut out8r, None, None)?;
```

`decode_frame` fills the GBA DAC samples directly (int8 L/R) and can also fill
the optional pre-DAC PCM16 path for the speaker profile. `seek_track` decodes
the track's preroll frame and returns the samples to drop; `seek_entry` resets
to a seek-table entry without a preroll.

## State and memory

`DecoderState` is large (roughly 100 KiB, dominated by the 10-bit Huffman LUTs).
On the GBA it belongs in EWRAM; the overlay can pin the hot transform/lapping
buffers in IWRAM. The LUT width is an implementation detail, not bitstream, so a
future product can trade memory for the long-code slow path.

`DecoderState::new()` is `const`, so a GBA product can put it in a `static`
instead of constructing a 100 KiB value on the stack.

## Status and gates

The core is complete and green as the oracle:

- the thumbv4t target compiles with `core` only;
- the committed 2-second corpus decodes bit-exactly against the C reference for
  both int8 and int16 outputs, including per-frame operation counts and the
  cycle model;
- track/seek paths and malformed-album/output-size cases are covered;
- `examples/uli_bench` decodes the corpus on the target and matches the
  album-wide int8/int16 pins (`e6e87652` / `b3530978`), with `xover=0 hfnz=0`.

The cycle record of record is [`../../ULI2.md`](../../ULI2.md) (§Gates U4,
"Measured facts of record") — **1.070x the C+ASM reference on the decode
wall**. The early on-target readings (the core-kernel frame at 1133 %, PR A's
product-arm frame at 698 %) are history and are quoted nowhere as current;
they live in git and in the plan of record. **Absolute frame numbers are
image-specific at this fetch-dominated scale** (the core control moved ~8 %
between images with an unchanged kernel sequence), so arms are compared within
one image, never across builds or hosts.

`Decoder` is generic over `uli_lite::Kernels` and defaults to
`PortableKernels`; `uli_lite_gba::ArmKernels` is the product realisation. The
`kernels` feature still exposes the four portable functions
(`uli_lite::imdct`) for the bench and kernel twins. On ARM targets those four
functions carry `#[instruction_set(arm::a32)]`; on the host they are unchanged,
and the committed corpus pins prove the codegen change is bit-exact.

`make uli-test` runs both halves from the repository root. The host half runs
from a neutral directory with `--manifest-path`, because the repository's
`.cargo/config.toml` targets the GBA and is not meant to leak into host tests.

Not in this crate (and not supposed to be):

- the product hot path: entropy, bit reader, dequant and M/S live in
  `uli-lite-gba` (`GbaDecoder`), which is what ships;
- hand-written asm kernels and the `.iwram` placement — all five are asm in
  `uli-lite-gba`;
- a product ROM or playback integration;
- a public license/publish decision (the crate remains `publish = false`).

The core is kept as the oracle on purpose: it is the thing the fast product is
twinned against.

## Licensing

**Settled 2026-12-11:** this implementation was written from scratch for this
project and is first-party code under the root MIT licence (`LICENSE`,
`NOTICE.md`) — `gba-audio` is an independent project whose licence has no
bearing on it. The crate still carries `publish = false`, pending a standalone
format specification (ULI2.md, U7/Risk 1).
