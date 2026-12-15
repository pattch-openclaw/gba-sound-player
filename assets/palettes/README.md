# Tracked palettes

`chrome.aseprite` is the chrome's palette: the colours behind the text, the
icons, the band fills and the progress bar (`CHROME-ART-1`, `ALBUM-PLAYER.md`
§11 note (5a)). The bake reads it and writes `layout::CHROME_PALETTE` into the
generated `examples/album_player/src/layout.rs`; nothing in the Rust names a
colour.

## Roles and values

The **roles** are declared in `examples/album_player/layout_spec.toml`
(`[chrome_palette] roles`): slot `i` is palette index `i`. The **values** are
this file's palette: an indexed sprite with exactly one palette entry per role,
in role order, and each entry **named after its role** (Aseprite's palette
entry name). The 8 × 8 image is only a swatch, one column per slot; the bake
reads the palette and ignores the pixels.

| slot | role | value (ruled 2026-12-09) |
|---:|---|---|
| 0 | `transparent` | (8, 8, 8): transparent in a tile; bank 0's value is the screen backdrop |
| 1 | `ink` | (248, 248, 248): text, icons and the bar's fill |
| 2 | `ink_dim` | (168, 168, 168): secondary text |
| 3 | `accent` | (200, 168, 64): used sparingly |
| 4 | `chrome_dark` | (24, 24, 24): the bands' base |
| 5 | `chrome_mid` | (40, 40, 40): a pattern's second colour |
| 6 | `chrome_light` | (64, 64, 64): a pattern's highlight; the scene's backing |
| 7 | `bar_track` | (88, 88, 88): the bar's unfilled part |

## Changing a colour

Open the file in Aseprite, edit a palette entry's colour, keep its name and its
position, and save. Then `make album-layout-test` and `make album-snapshots`.
The bake:

- refuses a palette with a missing, extra, reordered or misnamed entry
  (`chrome-palette-roles`);
- refuses a palette whose `ink` does not reach `contrast_floor` (WCAG 2 ratio)
  against every role in `contrast_surfaces` (`palette-contrast-below-floor`):
  that is the rule that keeps a theme legible;
- **warns** (never refuses) when a value is off the GBA's 5-bit grid and is
  rounded (`chrome-palette-quantised`). A channel that is a multiple of 8 is on
  the grid.

Adding a role is a spec edit (a new name in `roles`) plus a new, named palette
entry at the same position here; slots 8–15 are free.

---

**Licence:** hand-authored project asset under [`LICENSE-ASSETS.md`](../../LICENSE-ASSETS.md) (CC BY-NC-SA 4.0 — non-commercial, share-alike), not the root MIT licence.
