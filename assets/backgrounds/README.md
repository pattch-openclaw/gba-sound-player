# Backgrounds

Hand-authored pictures for the visualiser's scrolling backdrop (`ALBUM-PLAYER.md` §8.1, R3).

**Nothing reads this folder yet.** The backdrop is withdrawn until there is authored art that fits
its budget, and the bake refuses `[viz] backdrop` by name (`viz-backdrop-not-built`). §8.1's
"R3's budget" section records the format, the tile headroom and how a picture could be simplified
to fit.

These files are not sprites: `assets/sprites/` is audited as OBJ sources by
`make album-sprites-check`, and a background would fail it.

| file | size | colours | distinct 8×8 tiles | status |
|---|---|---|---|---|
| `pirate-bg.aseprite` | 256 × 128, indexed, 1 layer | 9 | 240 (224 with flips folded) | the right format; over the 36-tile headroom (§8.1) |
