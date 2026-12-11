# Album generator

Turn a folder of music into a Game Boy Advance ROM. You drop an album folder in, the generator works
out the title, artist, year, track order and cover, shows you what the GBA will show, and bakes the
ROM when you say so.

```sh
album-generator/generate.sh help     # every option, with examples
```

## Before the first run

From the repository root, once per shell:

```sh
. .agents/env.sh          # the pinned toolchain, ffmpeg, flac and the Python venv
make toolchain-check
```

If the check fails, `AGENTS.md` → "Reproduce the toolchain from scratch" sets everything up.

## Where to put things

```
album-generator/
├── albums/                                    ← put your albums here, one folder each
│   └── Harbour Lights - Night Swim (2019)/
│       ├── 01 Shoreline.flac                  ← the audio: FLAC, WAV, MP3, M4A, OGG, … (up to 32)
│       ├── 02 Undertow.flac
│       ├── cover.jpg                          ← a cover image (or one embedded in the audio)
│       └── album.toml                         ← written by the generator, then yours to edit
├── build/
│   ├── night-swim.gba                         ← the ROM
│   └── night-swim-cover-preview.png           ← the cover as the GBA draws it
├── assets/                                    ← the older place for a hand-written album.toml
├── generate.sh                                ← the script
└── ALBUM-BAKE.md                              ← the reference: every option and limit
```

Nothing you put in `albums/` or `assets/`, and nothing in `build/`, is tracked by git.

**Naming the folder** `Artist - Album (Year)` helps when your files have no tags: the generator reads
the title, artist and year from the folder name. With tags, the tags win.

## Making a ROM

```sh
album-generator/generate.sh -i       # or: make album-generate-interactive
```

1. **Pick the album** from the list of folders in `albums/`.
2. **The first time, the folder is scanned** into `album.toml`. Each value has a comment saying where
   it came from (a tag, the folder name, a file name). Lines starting `# check:` mark what the scan
   was unsure of, e.g. track tags that disagree with the file names, or several images.
3. **Choose the visualiser.** You're asked once per album; press Enter to accept each default:

   | question | default | what it does |
   |---|---|---|
   | Visualiser on? | yes | analyses the music once at bake time; adds a level-meter screen (`L`/`R`) |
   | Pulse on the beat? | off | the cover and backdrop brighten on each beat: `off`, `subtle`, `medium`, `strong` |
   | Backdrop picture? | `pirate-bg` | a picture behind every screen, from `assets/backgrounds/`, or `none` |
   | Scroll the backdrop? | yes | it drifts with the music; `n` keeps it still |

   An album folder scanned before this question existed is asked the first time you open it. Press
   `v` later to change your answers; `Select` on the GBA hides and shows the backdrop.
4. **Review the screen:**
   ```
   == Harbour Lights - Night Swim (2019) — ULI2 ==
   'Night Swim' by 'Harbour Lights', 2019
      1. Shoreline                            3:21  01 Shoreline.flac
      2. Bjork Cover                          4:02  02 Björk Cover.flac
         ASCII for 'Björk Cover'
   fit: 41:10 of audio at 101.9 kbit/s (product) -> about 31.2 of 32 MiB (fits)
   encode: about 28:49 the first time (ULI2, on the reference host); …
   ROM: album-generator/build/night-swim.gba
   cover preview (as the GBA draws it): …/build/night-swim-cover-preview.png
   ```
   The GBA shows titles in plain ASCII (`Björk` becomes `Bjork`) and shortens titles too long for
   the screen; both are listed here, so nothing surprises you on the cart.
5. **Choose:**

   | key | does |
   |---|---|
   | `b` | bake the ROM into `build/` (offered only when every check passes) |
   | `e` | open `album.toml` in your editor (`$VISUAL`, `$EDITOR`, else nano/vi), then review again |
   | `v` | change the visualiser: on/off, pulse, backdrop, scrolling |
   | `r` | scan the folder again (the old `album.toml` is kept as `album.toml.bak`; your visualiser choice is kept) |
   | `k` | set the ULI2 bitrate, for an album too long for one cart |
   | `s` | split an album too long for one cart into several ROMs, at full quality |
   | `c` | switch between ULI2 (the default) and FLAC for this run |
   | `q` | quit |

The first bake of an album encodes its audio. That takes about 0.8 s per second of music on 4
cores (a 40-minute album: about half an hour), and less with more cores. A progress bar shows how far
it has got and how long is left:

```
  uli-enc: [##########--------------]  42% · 13:05 elapsed · about 18:10 left
```

Baking the same audio again takes under a minute. Changing `ULI2_THREADS` re-encodes everything once
(it is part of the cache key).

## Fixing what the scan got wrong

Edit `album.toml` (press `e`). The useful parts:

```toml
[album]
title  = "Night Swim"        # shown on the GBA and names the ROM (night-swim.gba)
artist = "Harbour Lights"
year   = 2019

[art]
cover = "cover.jpg"          # any image ffmpeg reads; a non-square one shows its centre square

[[track]]                    # tracks play in the order they are listed: reorder these blocks
file  = "01 Shoreline.flac"
title = "Shoreline"
```

Delete each `# check:` line once you have checked it. The full list of keys is in
[`ALBUM-BAKE.md`](ALBUM-BAKE.md) → "The album file".

## An album longer than one cart

A 32 MiB cart holds about 40 minutes at ULI2's full quality. A longer album is refused **before**
the encode, and the screen offers two ways out:

- **`s` — split it** into several ROMs at full quality. The generator picks the fewest ROMs that
  fit, cuts at track boundaries to make them even (at disc boundaries when that costs no extra ROM),
  and writes one folder per part beside the original: `Night Swim (1 of 3)/album.toml` and so on.
  Those folders point at the original's audio, so nothing is copied, and each ROM's title says which
  part it is. It can bake all the parts in one go.
- **`k` — lower the bitrate** until it fits on one cart. Below full quality, how much worse it sounds
  **has not been measured**; listen before you share the ROM.

When the bitrate that fits is below 64 kbit/s, the split is marked *recommended*. A 2-hour album, for
example, is 3 ROMs at full quality or one at 36 kbit/s.

## Without the menu

```sh
album-generator/generate.sh --album "Harbour Lights - Night Swim (2019)" --scan     # write album.toml
album-generator/generate.sh --album "Harbour Lights - Night Swim (2019)"            # build the ROM
album-generator/generate.sh --assets /path/to/any/album/folder                      # a folder elsewhere
album-generator/generate.sh --clean       # remove the intermediates; keep build/
```

Run one build at a time. `generate.sh help` lists everything else (FLAC, layout variants, the audited
image, the self-test).
