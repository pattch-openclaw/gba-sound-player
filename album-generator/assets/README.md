# album-generator/assets/ — put your album here

This folder is where an album you bring goes: **bring your own assets**. Nothing in it is tracked
except this README (`.gitignore` keeps it that way), so your audio and cover never enter the
repository by accident, and they never need to.

**Status (2026-12-08):** `make album-generate` (or `../generate.sh`) reads this folder, checks it,
and builds the ROM into `../build/<slug>.gba`. `../generate.sh --check-only` checks it alone.
See [`../ALBUM-BAKE.md`](../ALBUM-BAKE.md). The complete example below is
tested: `scripts/album_generate.py --self-test` derives it and runs the bake's own checks on it.

## What goes here

| file | required | what it is |
|---|---|---|
| `album.toml` | yes | your album file: the title, the cover, and the tracks in play order |
| a cover image | yes | `.png`, `.jpg`/`.jpeg`, or anything ffmpeg decodes; named in `album.toml` |
| audio files | yes, 1..32 tracks | `.wav`, `.flac`, or anything ffmpeg decodes; named in `album.toml`. A file you take a clip from must be `.wav` or `.flac` |

See [`../ALBUM-BAKE.md`](../ALBUM-BAKE.md) for the limits and what is refused.

## A complete example

A folder like this:

```
album-generator/assets/
  README.md                 (this file; the only tracked one)
  album.toml
  night-swim-cover.jpg
  01 Shoreline.wav
  02 Undertow.flac
  live-session.wav
```

with this `album.toml`:

```toml
# The album. Only `title` is required.
[album]
title  = "Night Swim"     # shown on the player, and names the ROM: build/night-swim.gba
artist = "Harbour Lights" # optional; default "unknown"
year   = 2026             # optional; default none (the player shows no year)

# The cover. The path is relative to this folder.
[art]
cover = "night-swim-cover.jpg"

# Optional: the visualiser's data. The bake analyses the album once (a loudness level and
# beat onsets) into a small table the ROM can read: about 32 KB per 45 minutes. The player then
# has a level-meter screen (reached with L/R). Leave the section out and the bake runs no analysis,
# adds no bytes, and the player looks as it did before. `bands` is not built yet and is refused.
#
# `cover_pulse` brightens the cover on each beat: "off", "subtle", "medium" or "strong". It is off
# unless you name it, and it needs the "beat" stream.
#
# `backdrop` puts a scrolling picture behind every screen: the name of one in assets/backgrounds/
# (e.g. "pirate-bg"), or "none", the default. `backdrop_speed` is "still", "slow", "normal" (the
# default) or "fast"; `backdrop_pulse` ("off" by default) brightens it on a beat and needs "beat".
# `backdrop_motion` is "music" (the default: faster when loud, a jolt on each beat) or "steady" (one
# even rate while playing, a slower one while paused; smoother on a cart).
# Its tiles share the screen's tile pool with the cover, and an album they do not fit is refused
# (`backdrop-tiles-over-budget`). On the cart, Select hides it and shows it again.
[viz]
streams = ["loud", "beat"]
cover_pulse = "subtle"
# backdrop = "pirate-bg"

# The tracks, in play order: the first [[track]] plays first. 1..32 of them.
# Every `file` is relative to this folder.

[[track]]
file  = "01 Shoreline.wav"
title = "Shoreline"

# `title` and `artist` are optional per track. Left out, each comes from the file's own tags
# (FLAC Vorbis comments, or WAV INFO chunks); with no tag, the title is the file name without
# its extension and the artist is left blank. A track does not inherit the album's artist.
[[track]]
file   = "02 Undertow.flac"
title  = "Undertow"
artist = "Harbour Lights feat. Mara"

# A clip: play only part of a file. Give both `start_sample` and `end_sample`, counted in the
# file's OWN sample rate: for a 48,000 Hz file, 480000 is 10 s and 2400000 is 50 s, so this
# track is the 40 s between them. `end_sample` must be after `start_sample` and inside the file,
# and the file must be .wav or .flac (its rate and length are read from its header).
[[track]]
file         = "live-session.wav"
title        = "Undertow (Live, excerpt)"
start_sample = 480000
end_sample   = 2400000

# The same file can appear more than once, e.g. a second excerpt.
[[track]]
file         = "live-session.wav"
title        = "Shoreline (Live, excerpt)"
start_sample = 3360000
end_sample   = 5280000
```

## The smallest album file

```toml
[album]
title = "Night Swim"
```

With no `[art] cover`, the generator uses the one file in this folder named `cover.png`,
`cover.jpg` or `cover.jpeg` (and refuses if there is none, or more than one). With no `[[track]]`,
every audio file in this folder becomes a track, in file-name order, with titles from tags or file
names as above. The generator prints both decisions, so you can see exactly what it chose.

## What the file does not accept (yet)

Only the keys shown above: `[album]` `title`, `artist`, `year`; `[art]` `cover`; `[viz]` `streams`;
and `[[track]]` `file`, `title`, `artist`, `start_sample`, `end_sample`. Anything else is refused by name
(`album-file-key`) rather than ignored, so the file never holds a setting the build would skip.
Later steps add options (art style, layout, codec, sprites, scenes) to this same file. The codec
and the layout variant are command-line options for now: `../generate.sh --help`.
