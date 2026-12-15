# Backgrounds

Hand-authored pictures for the visualiser's scrolling backdrop (`ALBUM-PLAYER.md` §8.1, R3).

An album shows one with `[viz] backdrop = "<file name without .aseprite>"`; leave the key out (or write
`"none"`) and it has none. On the cart, `Select` hides it (one solid colour from the chrome palette)
and shows it again. The bake checks the one it names (`scripts/album_backdrop.py`): one indexed
frame and layer, 256 px wide (so it wraps), exactly the scene region's height (128 px on the product
layout), no transparent pixels, at most 15 colours. Its distinct 8×8 tiles, with flips folded, go into
the album's BG tile pool beside the cover, and an album they do not fit **does not bake**
(`backdrop-tiles-over-budget`).

**The budget is tight.** With the largest cover box the product album's pool holds 476 of 512 tiles
before any backdrop, so a backdrop has about 36. Repeating texture (sky, sea, a pattern) costs little;
a detailed subject costs a tile for nearly every 8×8 cell it covers.

**Simplifying a picture to fit** is an authoring step, run by hand and committed like any other edit:

```sh
python3 scripts/tile_merge.py assets/backgrounds/<name>.aseprite --budget 34 --texture-colours 3 \
    --dry-run --preview /tmp/preview.png     # look first
python3 scripts/tile_merge.py assets/backgrounds/<name>.aseprite --budget 34 --texture-colours 3
```

It merges near-identical tiles (nearest neighbour by palette index, flips allowed) until the picture
uses at most `--budget` distinct tiles, and reports how many pixels changed. `--texture-colours K`
keeps every tile drawn outside the picture's K most-used colours exact (for `pirate-bg`, K = 3 is the
sky, the sea and the wave streaks, so the ship is untouched); without it every tile may merge. It is
deterministic and knows nothing about what the picture shows.

These files are not sprites: `assets/sprites/` is audited as OBJ sources by
`make album-sprites-check`, and a background would fail it.

| file | size | colours | distinct 8×8 tiles (flips folded) | status |
|---|---|---|---|---|
| `pirate-bg.aseprite` | 256 × 128, indexed, 1 layer | 10 | 34 (ship 26 exact, sky and sea merged to 8) | redrawn and merged 2026-12-09; the test album shows it |

---

**Licence:** hand-authored project asset under [`LICENSE-ASSETS.md`](../../LICENSE-ASSETS.md) (CC BY-NC-SA 4.0 — non-commercial, share-alike), not the root MIT licence.
