# gba-viz — the `ALVZ1` visualiser timeline

`ALVZ1` is the album's visualiser data: coarse per-tick metrics computed **once, at bake time**, on
the album's own sample clock, so the ROM reads a table instead of analysing audio
(`ALBUM-PLAYER.md` §8). This file is the format. `scripts/album_viz.py` writes it, and
`src/alvz1.rs` reads it. Both are written against this file, not against each other.

An album opts in with `[viz] streams = [...]` in its config. An album without `[viz]` (or with an
empty list) bakes no analysis and ships an empty blob. An empty blob means "no visualiser data",
never a refusal.

## The tick

A tick is a fixed number of album samples, **`1 << tick_shift`**, chosen so a tick is 1/32 s at
the album's clock (`tick_shift = log2(rate_hz / 32)`: 9 at 16,384 Hz, 10 at 32,768 Hz). A power of
two is the point: the ROM maps a sample position to a tick with a shift, never a divide (§6). Tick
`i` covers album samples `[i << tick_shift, (i + 1) << tick_shift)`, and the album timeline is
`ALBM1`'s (track `k` starts at the sum of the earlier tracks' `n_samples`). A seek, skip or pause
costs the reader one shift.

`n_ticks = ceil(album_samples / (1 << tick_shift))`. The last tick may be partial. A position at
or past the end reads the last tick.

## Layout (little-endian)

| offset | size | field | rule |
|---:|---:|---|---|
| 0 | 4 | magic | `ALVZ` |
| 4 | 4 | version | `1` |
| 8 | 4 | `rate_hz` | the album's clock; must equal `ALBM1`'s |
| 12 | 4 | `tick_shift` | `6..=14` |
| 16 | 4 | `n_ticks` | `ceil(album_samples / (1 << tick_shift))`, and ≥ 1 |
| 20 | 4 | `streams` | bit 0 `loud`, bit 1 `beat`; no other bit; not 0 |
| 24 | 4 | `album_samples` | must equal `ALBM1`'s album length; ≥ 1 |
| 28 | 4 | `checksum` | FNV-1a/32 over every byte after the header |
| 32 | … | sections | present streams in bit order, each immediately after the last |

The file is exactly `32 + Σ section lengths` bytes.

### `loud` (bit 0): `ceil(n_ticks / 4)` bytes

One **mono** level `0..=15` per **pair of ticks** (16 Hz): tick `i` reads level `j = i >> 1`, and
level `j` is the **low nibble of byte `j >> 1` when `j` is even, the high nibble when odd**. Unused
trailing nibbles are zero. At 4 bits and 16 Hz the stream is 8 B/s.

Each channel's level is computed per tick as RMS in dB, with instant attack and a 20 dB/s release
(0.625 dB a tick) applied before quantising, so a meter falls smoothly instead of flickering. The
stored level is the **largest of the four values** in its pair of ticks (two ticks × two channels),
mapped onto 15 steps over the 24 dB below the album's own reference. Taking the maximum keeps a
transient that lands in either tick or either channel. The reference is the 99.5th percentile of
every non-silent tick's channel RMS, so the meter's top is the album's loud passages, not full
scale.

Why mono and 16 Hz (measured on the test album, 2026-12-08): the two channels' levels were equal on
87 % of ticks and within one step on all of them, and halving the rate changed 20 % of values, only
3 % by more than one step. A display smooths a 16 Hz meter at its own 60 Hz frame rate. A per-channel
meter, if a visualiser wants one, is a separate stream an album opts into.

### `beat` (bit 1): `ceil(n_ticks / 8)` bytes

One bit a tick at the full 32 Hz, so an onset is placed within 31 ms (4 B/s): **tick `i` is bit
`i & 7` of byte `i >> 3`** (LSB first). Unused trailing bits are zero. A set bit marks an onset. The detector is spectral flux on the mono mix, one spectrum a tick,
peak-picked against a local median, gated off in near-silence, with a refractory period of 7 ticks
(~0.2 s), so two set bits are never closer than 7 ticks.

### Streams reserved, not built

`bands` (twelve log-spaced bands at 15 Hz, ~243 KB per 45 min, PV-8) is refused by name at bake
time until a visualiser reads it. A future version adds it as bit 2.

## Reader rules

Refuse before indexing: validate every header field, check the length the header implies, verify
the checksum last (so a wrong-and-stale blob reports the wrong field), and only then slice.
`Alvz1::agrees_with(rate_hz, album_samples)` is the cross-check against `ALBM1`. A blob analysed
for another clock or another track list is refused by name, not read at the wrong speed.

Host-pure: no `agb`, no allocation, no unsafe.
