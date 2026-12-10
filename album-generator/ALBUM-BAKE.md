# Baking an album you bring

**Status (2026-12-08): RB-1 is complete.** The generator reads your album file, checks it, and
builds the ROM into `build/<slug>.gba`. Its self-test proves it produces the same bytes as the
hand-written test album. The plan, its steps and its rulings are in [`../ALBUM-PLAYER.md`](../ALBUM-PLAYER.md) §9.2. This page is the one a person reads
first. Each limit it lists names the tool that enforces it, so this page is never the only copy of a
rule.

## Bring your own assets

This tool bakes **your** album: your audio, your cover, your titles. None of it is tracked in git,
and neither is the ROM it builds. That is the difference between a *generated album* (this) and the
*test albums* in `examples/album_player/`, which exist to validate the tool and whose sources are
tracked so anyone can re-run its gates. Only test albums are held to that rule.

## Quick start

1. Put `album.toml`, a cover and your audio in `album-generator/assets/`
   ([`assets/README.md`](assets/README.md) has a complete example).
2. Check it, in under a second: `album-generator/generate.sh --check-only`.
3. Build it: `make album-generate` (or `album-generator/generate.sh`). Your ROM is in
   `album-generator/build/`.
4. Tidy up: `make album-generate-clean` keeps the ROM; `make album-generate-clean CLEAN_ALL=1`
   removes it too.

The make targets take `BACKEND=flac`, `AUDITED=1`, `VARIANT=<id>` and
`ALBUM_GENERATE_ASSETS=<dir>` (an album folder elsewhere). The script takes the same options as
flags (`--help`).

## What the generator does

```
album-generator/assets/   album.toml (title, cover, tracks in order), your cover, your audio
        │
        ▼  ./generate.sh [--backend uli2|flac] [--variant ID] [--verdict] [--audited]
examples/album_player/album-generated.toml     derived and gitignored
        │
        ▼  album_bake.py --check-only          every refusal, before any encoding
        ▼  make album-player-rom ALBUM=<derived> BACKEND=<arm>    (or album-rom with --audited)
album-generator/build/my-album.gba             gitignored; printed with what it does not verify
```

**The ROM's name** is the album title folded to ASCII and lowercased, with each run of other
characters turned into `-`: "Tide Pool — Live" becomes `tide-pool-live.gba`. The FLAC arm adds
`-flac` and the audited image adds `-audited`, so the builds never overwrite each other. A title
with no ASCII letter or digit is refused (`title-slug-empty`), because the GBA shows the same
ASCII fold and would show it blank.

**Which image.** By default you get the *player image*: it opens on the first track, and it does
not check the decoded audio on the device (its log prints those checks as `SKIPPED`). `--audited`
builds the image the test runs use instead. It checks every decoded sample against the bake's
reference while it plays, and prints `verdict PASSED` when played to the end in mGBA. It boots
more slowly, it opens on the **second** track, and so it needs at least two
(`audited-one-track`).

**When the album ends.** The player image goes back to the "press Start" screen: the first
track's title, `0:00`, no focus ring, and nothing playing. Press Start and the album plays again.
The backdrop stays as you left it: if you hid it with Select, it is still hidden. If a check fails
quietly during play (a ledger mismatch, for example), the ROM writes it to the emulator's log and
restarts anyway; it never shows a listener a test result. Only a failure the player cannot continue
from takes the screen. `--verdict` ends the album on the PASSED/FAILED screen the test runs use
instead, and `--audited` always does, because its checks are only meaningful at a verdict
(`ALBUM-UI.md` §7.5). The derived config records the choice as `[play] at_end`, and the generator
prints it as `end: …`.

**The start screen.** Today both images open on the album art with "press Start", and nothing plays
until you press it. That screen is going to be configurable, and a generated album will skip it
and play from power-on (ruled 2026-12-08). Both images will then open on the first track, so
`--audited` will work for a one-track album too. This is planned as the first RB-2 step
(`ALBUM-PLAYER.md` §9.2), not done yet.

**How long.** The ULI2 encode is the slow part, about 0.7 s per second of audio on this project's
reference host (an arm64 board), so a 40-minute album takes about half an hour. A repeat build of
the same audio reads the encode cache and takes under a minute. FLAC encodes much faster.

When you are done: `./generate.sh --clean` removes the intermediates and keeps `build/`.
`./generate.sh --clean-all` also removes `build/`. Neither touches the encode cache, which
`make clean-deep` drops.

The generator is glue. It derives a config and calls the existing make targets; it packs nothing
and emits no geometry. There is exactly one implementation of "make a ROM" (`ALBUM-PLAYER.md` §12.1).

## Inputs

An album file, one cover image and 1..32 audio files, all in `assets/`.

### The album file: `assets/album.toml`

Your album in one file: its title, its cover, and its tracks in play order. It uses the same names
as the test album's config (`examples/album_player/album.toml`), and later steps will let it carry
more options (art style, layout, codec, sprites, scenes). **The complete worked example**, with
clips, per-track artists and a file used twice, is in [`assets/README.md`](assets/README.md). The
shape:

```toml
[album]
title  = "My Album"   # required; also names the ROM: build/my-album.gba
artist = "Someone"    # optional; default "unknown"
year   = 2026         # optional; default none (not shown on the player)

[art]
cover = "cover.jpg"   # relative to assets/

[viz]                 # optional: omit it and the bake runs no visualiser analysis
streams = ["loud", "beat"]
cover_pulse = "subtle"  # optional: off (the default), subtle, medium or strong

[[track]]             # tracks play in the order listed
file  = "01 First.wav"
title = "First"       # optional: else the file's tag, else its file name
```

- With no `[art] cover`, the one `cover.png`/`.jpg`/`.jpeg` in `assets/` is used.
- With no `[[track]]`, every audio file in `assets/` becomes a track, in file-name order.
- `[viz] streams` asks the bake to analyse the album once for a visualiser: `loud` (one level,
  16 times a second) and `beat` (onsets, 32 times a second): about 32 KB per 45 minutes and about
  a second of bake time. With it, the player gains a level-meter screen (reached with `L`/`R`).
  Without it nothing is analysed, nothing is added to the cart, and the player looks as it did
  before (`ALBUM-PLAYER.md` §8.1).
- `[viz] cover_pulse` brightens the cover on each beat: `"off"` (the default), `"subtle"`,
  `"medium"` or `"strong"`. It needs the `beat` stream.
- `[viz] backdrop` puts a scrolling picture behind every screen: the name of a hand-drawn picture in
  `assets/backgrounds/` (without `.aseprite`), e.g. `backdrop = "pirate-bg"`, or `"none"` (the
  default). `backdrop_motion` says how it moves:
  - `"music"`, the default, drifts faster with the loudness and jolts forward on each beat.
  - `"steady"` scrolls at one even rate while playing and a slower one while paused. It reads as
    smoother on a cart, because every step is the same whole number of pixels.

  `backdrop_speed` is `"still"`, `"slow"`, `"normal"` (the default) or `"fast"`, and scales either
  motion. `backdrop_pulse` brightens the picture on each beat: `"off"` (the default), `"subtle"`,
  `"medium"` or `"strong"`. It needs the `beat` stream, and it works with either motion. Any of
  these three keys without a `backdrop` is refused. **A backdrop is expensive:** its tiles share the screen's
  tile pool with the cover, and an album they do not fit is refused (`backdrop-tiles-over-budget`);
  use a smaller `[art] box`, a simpler picture (`assets/backgrounds/README.md`) or no backdrop.
  On the cart, `Select` hides the picture (the region turns one solid colour from the theme) and a
  second `Select` brings it back where it stopped, scrolling again. Hidden, it does not move.
- The generator prints both of those decisions.
- A missing file or a missing `title` is refused, and so is any other section or key
  (`album-file-key`): the file never holds an option the build would ignore.
- The ROM's name is the title ASCII-folded and lowercased, with other characters turned into `-`.
  FLAC and audited builds add `-flac` and `-audited`.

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
| `assets/album.toml` exists, is valid TOML, and gives a non-empty `[album] title` | `scripts/album_generate.py` | `album-file-missing`, `album-file-syntax`, `album-file-value` |
| the album file holds only `[album]` `title`/`artist`/`year`, `[art]` `cover`, `[viz]` `streams`/`cover_pulse`, and `[[track]]` `file`/`title`/`artist`/`start_sample`/`end_sample`, each of the right type (text, or a whole number for `year` and the sample indices) | `scripts/album_generate.py` (`ACCEPTED`) | `album-file-key`, `album-file-value` |
| without `[art] cover`, exactly one `cover.png`/`.jpg`/`.jpeg` in `assets/` | `scripts/album_generate.py` | `cover-fallback` |
| without `[[track]]`, at least one audio file in `assets/` (by extension: `.wav`, `.flac`, `.mp3`, `.ogg`, `.opus`, `.m4a`, `.aiff`, …) | `scripts/album_generate.py` | `no-audio` |
| `--variant` names a variant with a glyph atlas (today only `B`) | `scripts/album_bake.py` (`check_only`, via `album_glyphs.py`) | `glyphs` |
| the title has at least one ASCII letter or digit (it names the ROM) | `scripts/album_generate.py` (`checked_slug`) | `title-slug-empty` |
| `--audited` needs at least two tracks (the audited image opens on the second) | `scripts/album_generate.py` (`derive`) | `audited-one-track` |
| every audio file exists and ffmpeg can decode it | `scripts/album_bake.py` (`check_source`) | `source` |
| a clip gives both `start_sample` and `end_sample`, end after start, inside the file | `scripts/album_bake.py` (`TrackConfig`, `check_source`) | `config`, `clip window` |
| a clip's file is `.wav` or `.flac` (its rate and length come from its header) | `scripts/album_prep.py` (`probe`) | `unreadable source` |
| 1..32 tracks | `scripts/album_bake.py` (`MAX_TRACKS`) | `over-track-count` |
| the art box is a square multiple of 8 that the layout variant derives | `scripts/album_bake.py` (`prepare_art`) | `art-box-not-derived` |
| art is 4 bpp, ≤ 15 colours, dither `bayer2` or `bayer4` | `scripts/album_bake.py` (`[art]` parsing) | `config` |
| `[viz] streams` names only `loud` and `beat`, each once (`bands` is not built) | `scripts/album_viz.py`, via `album_bake.py` | `viz-stream-unknown`, `viz-stream-not-built` |
| `[viz] cover_pulse` is `off`/`subtle`/`medium`/`strong`, and a pulse needs `streams` with `beat` | `album_bake.py` | `viz-style-unknown`, `viz-style-without-streams`, `viz-style-needs-beat` |
| `[viz] backdrop` names a picture in `assets/backgrounds/` of the right size, layers and colours; its levels are known names and need a backdrop; a backdrop needs `streams` (and `beat` for its pulse); its tiles fit the album's tile pool | `album_bake.py`, `album_backdrop.py` | `viz-backdrop-unknown`, `viz-backdrop-invalid`, `viz-style-without-streams`, `viz-style-needs-beat`, `backdrop-tiles-over-budget` |
| the selected codec has a declared clock that it admits | `scripts/album_bake.py` (`CLOCK_PROFILES`) | `clock-missing`, `clock-unknown`, `clock-not-admissible` |
| the whole ROM fits the 32 MiB cart — **checked only after the encode**, because it depends on the encoded size | `scripts/album_bake.py` (`rom_budget`) | `over-budget` |

Titles that do not fit, and the ASCII fold of titles, are **printed, not refused**
(`ALBUM-PLAYER.md` §5.5).

Every row above except `over-budget` is checked **before any encoding** by
`python3 scripts/album_bake.py <config> --check-only` (alias `--dry-run`), which the generator runs
first. It takes under a second and writes nothing.

**Your cover does not need to be tracked in git.** Only the test albums declare
`[album] fixture = true`, and only they are refused an untracked cover (`art-source`). The
generator never writes that key.

## One run at a time

The generator writes the same generated files every album make target writes. Do not run it
alongside another album target. A gate run afterwards re-bakes its own fixture first.

## What this does not do (RB-1)

One crate and one layout spec; no new layout variants; only the codecs' admitted clocks; no
per-album sprites, scenes or `[viz]`/`[game]` yet (the first per-album scene option, skipping
the start screen, is ruled and planned for RB-2); titles stay ASCII-folded and the font is the
tracked face. The gates stay scoped to the test albums: a generated album gets a ROM, not a green
`album-check`.
