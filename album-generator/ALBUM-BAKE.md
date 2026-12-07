# Baking an album you bring

**Status (2026-12-07): draft — RB-1 is in progress.** The generator does not run yet: every
`./generate.sh` invocation exits 2 and names the step that is missing. The plan, its steps and its
open questions are in [`../ALBUM-PLAYER.md`](../ALBUM-PLAYER.md) §9.2. This page is the one a person
reads first. It states what is already true of the bake, and each limit cites the tool that enforces
it, so this page is never the only copy of a rule.

## What the generator will do

```
album-generator/assets/   your cover, your audio, an optional tracks.tsv
        │
        ▼  ./generate.sh [--backend uli2|flac] [--audited]
examples/album_player/album-generated.toml   derived, gitignored (RB-α, ALBUM-PLAYER.md §9.2)
        │
        ▼  make album-bake ALBUM=<derived> BACKEND=<arm>
        ▼  make album-player-rom   (or: make album-rom, with --audited)
a .gba path, printed with what that image does not verify
```

The generator is glue. It derives a config and calls the existing make targets; it packs nothing
and emits no geometry. There is exactly one implementation of "make a ROM" (`ALBUM-PLAYER.md` §12.1).

## Inputs

See [`assets/README.md`](assets/README.md): one cover image, 1..32 audio files, and an optional
`tracks.tsv`.

## Codec and clock

- `--backend uli2` (the default, the product codec) or `--backend flac` (the A/B arm). The same
  derived config bakes either one.
- The clock is **not** a generator option. The derived config copies the per-codec `clock` table
  from the tracked `examples/album_player/album.toml`, whose values are the codecs' defaults. A
  different clock is admission work (`SAMPLE-RATE.md` §11), not a flag.
- A ULI2 encode of ~10 min of audio takes 7–9 min the first time. Repeat runs hit the encode cache.

## Limits and refusals (each enforced by the tool named)

| limit | enforced by | refusal id |
|---|---|---|
| 1..32 tracks | `scripts/album_bake.py` (`MAX_TRACKS`) | `over-track-count` |
| the cover is tracked in git | `scripts/album_bake.py` (`prepare_art`, `git_tracked`) | `art-source` |
| the art box is a square multiple of 8 that the layout variant derives | `scripts/album_bake.py` (`prepare_art`) | `art-box-not-derived` |
| art is 4 bpp, ≤ 15 colours, dither `bayer2` or `bayer4` | `scripts/album_bake.py` (`[art]` parsing) | `config` |
| the selected codec has a declared clock that it admits | `scripts/album_bake.py` (`CLOCK_PROFILES`) | `clock-missing`, `clock-unknown`, `clock-not-admissible` |

Titles that do not fit, and the ASCII fold of titles, are **printed, not refused**
(`ALBUM-PLAYER.md` §5.5).

## The cover must be tracked

The bake refuses an untracked cover, because a ROM's reproduction claim is about inputs anyone with
a clone can re-run. Your album folder is never tracked. So either `git add` your cover or (planned,
RB-β) use `--copy-cover` to place it under `assets/images/`. This is open question Q23 in
`ALBUM-PLAYER.md` §15.

## What this does not do (RB-1)

One crate and one layout spec; no new layout variants; only the codecs' admitted clocks; no
`[viz]`/`[game]`; titles stay ASCII-folded and the font is the tracked face. The gates stay scoped
to the fixture album: a personal album gets a ROM, not a green `album-check`.
