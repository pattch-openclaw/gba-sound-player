# ULI2 measurement-corpus metadata

`uli_cross_tracklist.json` is copied from the sibling `gba-audio` reference
project's `music/tracklist.json` so `make uli-cross-asset` is self-contained in
this repository. The audio itself is **not** tracked: `scripts/uli_cross_album.py`
downloads the CC-licensed Internet Archive sources into the cache
(`ULI_CROSS_CACHE`, default `/tmp/uli-cross-src`) and prepares the corpus as build
output.

## The tracklist is the record of provenance

`uli_cross_tracklist.json` is the single record for the measurement album. For
each of the twelve tracks it carries everything an attribution obligation is made
of, and everything needed to re-derive the corpus:

| field | what it records |
|---|---|
| `title`, `artist` | who to credit |
| `license`, `license_url` | the exact terms the source is under |
| `source_url`, `item_url` | where it came from (archive.org) |
| `original_format` | the source's rate and bit depth |
| `processing`, `gain_db` | what was changed — the CC BY / BY-SA "indicate modifications" duty |
| `duration_s`, `wav` | the prepared track's length and destination |

There is deliberately **one** record and not two. The reference project also kept a
prose `LICENSES.md` rendering of the same fields; because nothing built from it and
nothing checked it against the JSON, it could drift silently. It is not copied here.
The JSON is what `scripts/uli_cross_album.py` parses, so it cannot drift from the
recipe unnoticed.

Before publishing a prepared corpus: a redistributed `cross.uli` / `album.f32` must
travel with this tracklist, since it carries the attribution for each source and the
record of what was changed. The one licence here that binds derived works is track
01's CC BY-SA 3.0; the rest are CC BY, CC0 and Public Domain Mark.
