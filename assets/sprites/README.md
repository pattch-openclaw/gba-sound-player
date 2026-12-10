# Tracked sprite sources

`*.aseprite` files here are **tracked inputs**, read at compile time by
`agb::include_aseprite!` (Path A). They are not build output: the generated
`static`s live in the ROM and the crate keeps no copy.

They sit at the repository root, beside `assets/fonts/` and `assets/images/`,
because `examples/album_player/assets/` is gitignored build output (`make
album-bake` writes `albm1.bin`, `art1.bin` and the `.gfp` tracks there).

## Referencing one

`include_aseprite!` resolves a relative path against `CARGO_MANIFEST_DIR` (the
crate) and then one level up — **not** the repository root. From
`examples/album_player` that makes the path form:

```rust
include_aseprite!(pub mod art, "../../assets/sprites/focus-ring.aseprite");
// art::RING is a Tag; RING.sprite(0) is the sprite
```

`src/focus_ring.rs` is the working example, and it is ARM-only because `agb` is
declared under `[target.'cfg(target_arch = "arm")'.dependencies]`.

## The rules the file must satisfy

- **A legal GBA sprite size**: 8×8, 16×16, 32×32, 64×64, 8×16, 16×8, 8×32,
  32×8, 16×32, 32×16, 32×64 or 64×32.
- **A tag.** `include_aseprite!` emits a `Tag` per *tag*, so a file with none
  generates no symbol. The tag name becomes the symbol, uppercased with spaces
  and dashes turned into underscores (`ring` → `RING`).
- **≤ 15 opaque colours + transparent**, one shared palette per sheet. Index 0
  is the transparent entry; a 4bpp sprite bank is 16 entries.
- **No anti-aliasing and no opacity below 255.** agb treats any `alpha != 255`
  as transparent, so a soft edge becomes a hole.
- **Normal blend mode** on every layer, and no tilemap layers.

## The gate

`make album-sprites-check` unpacks every source here and every file an
`include_aseprite!` call site names, and reports each way the build would panic
(`TooManyColoursInSprite`, `The sprite size (x, y) is invalid`,
`DoesNotFitError`, a duplicate tag's `pub static`, an unresolved path) as a
named refusal beside the file that caused it, plus the OBJ tile/bank budget the
set spends. It reads the pre-1.0 `0x0004` palette chunk as well as `0x2019`,
because a current Aseprite writes the former for a small sprite.

## Fill patterns are not sprites

`maze.aseprite` and `rounded-tile.aseprite` are **chrome patterns**
(`CHROME-ART-2`, `ALBUM-PLAYER.md` §11 note (5a)): the layout spec's
`[[chrome_pattern]]` rows read them, and the bake remaps their colours onto
chrome palette roles and emits one BG tile each. No `include_aseprite!` reads
them. `album-sprites-check` passes `--bg-spec`, so the audit prices them as BG
slots (no OBJ tile, no OBJ bank, no tag needed). A pattern must be 8×8 and
fully opaque, and its distinct colours are mapped dark to light onto the roles
the spec lists for it.

## Item drawings are baked, not included

`play-icon`, `pause-icon`, `prev-icon` and `next-icon` are the chrome's item
drawings (`CHROME-ART-3`, `ALBUM-PLAYER.md` §11 note (5a), step 3). The layout
spec's `[[chrome_icon]]` rows read them, and `scripts/chrome_icons.py` remaps
their colours onto chrome palette roles (transparent stays transparent) and
emits them into `layout.rs` as the chrome's OBJ atlas: four tiles per drawing,
each item drawn as one 16×16 object. No `include_aseprite!` reads them, so
`album-sprites-check` audits them as role `chrome-obj`: OBJ tiles, but no tag
and no palette bank of their own. A drawing must be 16×16 (every item box is
2×2 tiles, `item-box-not-drawing`), and its ink must sit inside the focus
ring's clear centre, which the layout self-test checks.

## Where the ring is drawn

The ring **is** the focus indicator from UI-4: `surface::Painted` shows it on
the item the chrome's focus names, at the item box's own origin (since
`CHROME-ART-3` the box and the ring are both 16×16), on every present, and it
is not shown at all in R8's zero state. `src/focus_ring.rs` is
the only reader of the file, and its `ENTRIES`/`TILES`/`BANKS` consts are
asserted against the variant's `obj_focus_*` terms — so a sprite that grows a
tile without the spec moving is a build failure, not a budget surprise.
