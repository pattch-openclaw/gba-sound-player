# Notices and third-party licences

The project's own **code** is **MIT licensed** ([`LICENSE`](LICENSE)), copyright
(c) 2026 Samuel Sampson.
The project's **hand-authored assets** (audio, cover art, pixel art, palettes) are
licensed separately under [`LICENSE-ASSETS.md`](LICENSE-ASSETS.md)
(CC BY-NC-SA 4.0 — non-commercial, share-alike); see the **Assets** section below.
The following components keep their own terms; they are not relicensed by the
project licence.

## Third-party code

| component | licence | where |
|---|---|---|
| `agb` 0.25.0 | **MPL-2.0** | crates.io dependency; the ROM links it. Distributing a ROM built with `agb` must satisfy MPL-2.0's source-availability for `agb` (and for any modifications to its files) |
| `opus-rs` (vendored) | **BSD-3-Clause** | `examples/opus_spike/vendor/opus-rs/` (`COPYING`); used by the Opus spike, not the album player |
| `fusion-pixel-8px` and `ark-pixel-10px` cuts | **SIL OFL 1.1** | `assets/fonts/` (licence files beside the fonts) |
| `uli-lite`, `uli-lite-gba`, `uli-enc` | **MIT** (first-party) | implemented from scratch for this project (ruled 2026-12-11, V1-L1); covered by the root `LICENSE` |
| `scripts/uli_prep.py`, `scripts/uli_resample.py` | **MIT** (first-party) | written for this project's asset path so it is self-contained (ruled 2026-12-11); covered by the root `LICENSE` |

`gba-audio` is an **independent project** with its own licence; no code in this
repository derives from it, and its licence has no bearing on anything here.

The rest of `crates/`, `examples/` and `scripts/` is first-party and covered by
the root licence. `flac-lite` is validated against libFLAC (BSD-3-Clause); if it
is ever treated as a port rather than an independent implementation, libFLAC's
notice should be added here.

## Assets

The hand-authored assets — `assets/sound/*.wav` (the reference masters, including
the `bioluminescent` test track), `assets/images/bioluminescent.jpeg` (the
fixture cover), `assets/sprites/*.aseprite`, `assets/backgrounds/*.aseprite` and
`assets/palettes/chrome.aseprite` — are **not** MIT licensed. They are covered by
[`LICENSE-ASSETS.md`](LICENSE-ASSETS.md): **CC BY-NC-SA 4.0**, copyright (c) 2026
Samuel Sampson. The author retains sole ownership of the audio and the artwork;
non-commercial use, remix and sharing are welcome, commercial use and sale are
not. The term covers everything **derived** from them — the bake's encoded
streams and packed fixtures, the dithered cover tiles, and any ROM built from
this project that contains them. The spike/integration fixtures under
`examples/flac_spike/assets/` and `examples/flac_integration/assets/` are derived
from the `bioluminescent` master and fall under the same licence.

`assets/images/bioluminescent.jpeg` is tracked because AP-4's reproduction claim
needs the source (`scripts/album_art.py` regenerates `ART1` from it). Its
embedded Photoshop preview chain — 190 APP1 thumbnail segments plus EXIF/XMP —
was stripped 2026-12-15 without recompression (17,473,190 B → 5,185,584 B;
pixels verified identical through ffmpeg and the art gate re-run).

The imported assets keep their shipped licences: the pixel fonts under
`assets/fonts/` are SIL OFL 1.1 and the other notices in that directory's
`fusion-pixel-LICENSES/`, and the `opus_spike` reference fixtures are data for an
evaluation spike that is closed (`examples/opus_spike/README.md`).

`scripts/data/uli_cross_tracklist.json` — the measurement album's tracklist **and its
record of provenance**: per track the title, artist, licence and licence URL, source
URL, original format and processing recipe. The audio itself is downloaded under
those licences and is never committed; a prepared corpus that is redistributed must
travel with this file. See `scripts/data/README.md`.

If you distribute a ROM or a cart, carry this notice, the root `LICENSE`, the
asset licence (`LICENSE-ASSETS.md`) and the OFL/MPL/BSD notices above with it.
