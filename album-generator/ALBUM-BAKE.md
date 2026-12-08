# Baking an album you bring

**Status (2026-12-07): draft — RB-1 is in progress.** The generator does not run yet: every
`./generate.sh` invocation exits 2 and names the step that is missing. The plan, its steps and its
rulings are in [`../ALBUM-PLAYER.md`](../ALBUM-PLAYER.md) §9.2. This page is the one a person reads
first. Each limit it lists names the tool that enforces it, so this page is never the only copy of a
rule.

## Bring your own assets

This tool bakes **your** album: your audio, your cover, your titles. None of it is tracked in git,
and neither is the ROM it builds. That is the difference between a *generated album* (this) and the
*test albums* in `examples/album_player/`, which exist to validate the tool and whose sources are
tracked so anyone can re-run its gates. Only test albums are held to that rule.

## What the generator will do

```
album-generator/assets/   album.toml (your title), your cover, your audio, an optional tracks.tsv
        │
        ▼  ./generate.sh [--backend uli2|flac] [--variant ID] [--audited]
examples/album_player/album-generated.toml     derived and gitignored
        │
        ▼  album_bake.py --check-only          every refusal, before any encoding
        ▼  make album-player-rom ALBUM=<derived> BACKEND=<arm>    (or album-rom with --audited)
album-generator/build/my-album.gba             gitignored; printed with what it does not verify
```

When you are done: `./generate.sh --clean` removes the intermediates and keeps `build/`.
`./generate.sh --clean-all` also removes `build/`.

The generator is glue. It derives a config and calls the existing make targets; it packs nothing
and emits no geometry. There is exactly one implementation of "make a ROM" (`ALBUM-PLAYER.md` §12.1).

## Inputs

See [`assets/README.md`](assets/README.md): an album file, one cover image, 1..32 audio files, and
an optional `tracks.tsv`.

### The album file: `assets/album.toml`

Your album's own settings. It uses the same names as the test album's config
(`examples/album_player/album.toml`), and later steps will let it carry more options (art, layout,
codec, sprites, scenes). Today it takes only `[album]`:

```toml
[album]
title  = "My Album"   # required; also names the ROM: build/my-album.gba
artist = "Someone"    # optional; default "unknown"
year   = 2026         # optional; default none (not shown on the player)
```

A missing file or a missing `title` is refused, and so is any other section or key
(`album-file-key`): the file never holds an option the build would ignore. The ROM's name is the
title ASCII-folded and lowercased, with other characters turned into `-`; FLAC and audited builds
add `-flac` and `-audited`.

## Codec, clock and look

- `--backend uli2` is the default and the target codec. `--backend flac` is available if you want it.
  The same derived config bakes either one.
- The clock is **not** an option. The derived config copies the per-codec `clock` table from the
  tracked `examples/album_player/album.toml`, whose values are the codecs' defaults. A different
  clock is admission work (`SAMPLE-RATE.md` §11), not a flag.
- The art settings (box, palette, dither, bit depth) are copied from the same file. `--variant`
  picks a layout variant the layout spec already declares.
- A ULI2 encode of ~10 min of audio takes 7–9 min the first time. Repeat runs hit the encode cache.

## Limits and refusals (each enforced by the tool named)

| limit | enforced by | refusal id |
|---|---|---|
| `assets/album.toml` exists and gives `[album] title` | `generate.sh` (RB-1.3) | — |
| the album file holds only `[album]` `title`, `artist`, `year` | `generate.sh` (RB-1.3) | `album-file-key` |
| 1..32 tracks | `scripts/album_bake.py` (`MAX_TRACKS`) | `over-track-count` |
| the art box is a square multiple of 8 that the layout variant derives | `scripts/album_bake.py` (`prepare_art`) | `art-box-not-derived` |
| art is 4 bpp, ≤ 15 colours, dither `bayer2` or `bayer4` | `scripts/album_bake.py` (`[art]` parsing) | `config` |
| the selected codec has a declared clock that it admits | `scripts/album_bake.py` (`CLOCK_PROFILES`) | `clock-missing`, `clock-unknown`, `clock-not-admissible` |
| the whole ROM fits the 32 MiB cart — **checked only after the encode**, because it depends on the encoded size | `scripts/album_bake.py` (`rom_budget`) | `over-budget` |

Titles that do not fit, and the ASCII fold of titles, are **printed, not refused**
(`ALBUM-PLAYER.md` §5.5).

**Today the bake still refuses an untracked cover** (`art-source`). RB-1.2 limits that rule to test
fixtures (`[album] fixture = true`); the generator will not run before that lands.

## One run at a time

The generator writes the same generated files every album make target writes. Do not run it
alongside another album target. A gate run afterwards re-bakes its own fixture first.

## What this does not do (RB-1)

One crate and one layout spec; no new layout variants; only the codecs' admitted clocks; no
per-album sprites, scenes or `[viz]`/`[game]` yet; titles stay ASCII-folded and the font is the
tracked face. The gates stay scoped to the test albums: a generated album gets a ROM, not a green
`album-check`.
