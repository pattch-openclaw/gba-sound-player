# Hand-authored asset licence

The **code** in this repository is MIT licensed ([`LICENSE`](LICENSE)). The **imported
assets** (the pixel fonts) keep the licences they ship with
([`assets/fonts/`](assets/fonts/), listed in [`NOTICE.md`](NOTICE.md)).

The **hand-authored assets** — the audio, the cover art, the pixel art and the
palettes written for this project — are **not** MIT licensed. They are covered by
this licence:

> **Creative Commons Attribution-NonCommercial-ShareAlike 4.0 International**
> — [summary](https://creativecommons.org/licenses/by-nc-sa/4.0/) ·
> [legal code](https://creativecommons.org/licenses/by-nc-sa/4.0/legalcode)
>
> Copyright (c) 2026 Samuel Sampson. All rights reserved.

In plain terms: you may use, modify and share these assets for **non-commercial**
purposes, with attribution, and any work you derive from them must carry the same
licence. **Commercial use of these assets — including selling, bundling or
distributing them for payment, and any commercial derivative — is not permitted.**

## What this covers

Every file under these directories, present now and added later:

| path | what |
|---|---|
| `assets/sound/` | the reference masters, including `bioluminescent.wav` — the project's test track |
| `assets/images/` | the fixture album cover (`bioluminescent.jpeg`) |
| `assets/sprites/` | the hand-drawn pixel-art sprite sources (`*.aseprite`) |
| `assets/backgrounds/` | the hand-drawn visualiser backdrops (`*.aseprite`) |
| `assets/palettes/` | the hand-authored palettes (`chrome.aseprite`) |
| `examples/flac_spike/assets/`, `examples/flac_integration/assets/` | the spike/integration fixtures, which are derived from the `bioluminescent` master |

and **everything derived from them**: the encoded album streams and packed
fixtures the bake writes (the `GAFP`/`ULA2` track blobs, `ART1`, the dithered
cover tiles), and any ROM built from this project that contains them. A ROM that
plays `bioluminescent` is a derivative of `bioluminescent`; the non-commercial
term travels with it.

## What this does not cover

- **The code.** Everything under `crates/`, `src/`, `examples/`, `scripts/` and
  the build system is MIT licensed ([`LICENSE`](LICENSE)), per
  [`NOTICE.md`](NOTICE.md). Building a ROM with this project's code does not
  bring the code under this licence — but the *assets the ROM plays* stay under
  this licence wherever the ROM goes.
- **Imported assets.** The pixel fonts keep their shipped licences
  (SIL OFL 1.1 and the other notices in `assets/fonts/`); `agb`, `opus-rs` and
  the rest keep their own terms as listed in [`NOTICE.md`](NOTICE.md).
- **Audio you bring.** This project's tools bake whatever audio and art *you*
  supply; those files are yours and are not covered by this licence. The
  measurement corpus's downloaded audio travels with the per-track provenance in
  [`scripts/data/`](scripts/data/README.md), under its own licences.

## Why

The author retains sole ownership of the hand-authored audio (in particular the
`bioluminescent` track) and the artwork, and wants them to stay free to use,
remix and learn from — but not to be resold or folded into anything commercial.