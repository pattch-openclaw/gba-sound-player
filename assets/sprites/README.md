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

## Seeing one on screen

`make album-ring-probe-rom` builds the player with the `ring-probe` feature,
which draws the tracked ring at the scene region's centre on every present. It
is a diagnostic, never a product image: the feature is off by default, and with
nothing referencing the asset the linker drops its tiles entirely.
