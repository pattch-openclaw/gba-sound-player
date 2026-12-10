//! `focus_ring.rs` — the focus indicator as a sprite (ALBUM-UI.md §4.2 option C, UI-4).
//!
//! **This module is the asset, not the behaviour.** It builds the ring's 16×16 sprite
//! and hands out an `Object`; where it is drawn, and that it is drawn only for the
//! focused item (R6), is the shell's and `surface`'s business. Nothing here
//! positions, prioritises, shows or commits anything.
//!
//! **Themed, since #275 (2026-12-10).** The ring's pixels are the bake's
//! `layout::CHROME_RING_TILES`: `assets/sprites/focus-ring.aseprite` remapped onto
//! chrome palette roles by the spec's `[chrome_ring]` (`scripts/chrome_icons.py`), its
//! stroke held to the theme's contrast floor on the fills it is drawn over. They are
//! loaded with `layout::CHROME_PALETTE`, so a theme change in `chrome.aseprite`
//! re-colours the ring with the rest of the chrome. Until then `include_aseprite!` read
//! the file and agb derived a palette from its own pixels: the one chrome colour no
//! role named and no rule covered. The ring stays on agb's object path in slot 0
//! (§11 note (5), ruling 1): agb allocates its four tiles and its one bank, as before;
//! only the bank's contents are now the theme's.
//!
//! **One OAM entry, four OBJ tiles, one VPAL bank** — §4.2's declared term
//! (`obj_focus_entries = 1`, `obj_focus_tiles = 4`). Since `CHROME-ART-3`
//! (2026-12-10) each item is a 16×16 drawing in a 2×2-tile box and the ring sits on
//! that box exactly, so it no longer overhangs into the title band (until then it
//! framed an 8×8 icon from 4 px up and left, ruled acceptable on 2026-12-03).
//!
//! **The `vram` half is ARM-only, and not by taste.** `agb` is declared under
//! `[target.'cfg(target_arch = "arm")'.dependencies]`, so a host build cannot name
//! it at all. The tiles are a platform-free generated table, so the host legs read
//! the same bytes the ROM uploads.
//!
//! **Drawn, since UI-4 landed (2026-12-04).** `surface::Surface::new` builds the one
//! `Object` when it builds the surface (`Priority::P0`, as the only OBJ the chrome
//! has), and every `present` that is given a focused item positions it with
//! `surface::focus_sprite_xy(slot)` — the platform-free "the item box's own origin"
//! rule a host leg reads — and shows it into that frame. An OAM frame is rebuilt by
//! each `commit`, so a sprite shown once disappears on the next one; that is why this
//! is per-present and not once. `None` — R8's zero state, and a scene's focus, which
//! never reaches that field — draws nothing. What is *not* this module's: `CHROME-OBJ`
//! (§5.7) is the presentation change that would put the chrome's ~56 entries on a
//! VBlank-presented OAM shadow, and the 2026-12-03 ruling keeps this ring off that
//! path — one sprite on the ordinary object path needs none of the shadow
//! (`ALBUM-UI.md` §9's UI-4 row; `ALBUM-PLAYER.md` §11's note (5), ruling 1).

/// §4.2's declared term, from `layout_spec.toml`'s `obj_focus_*` (ALBUM-PLAYER.md §13
/// AP-6): **one OAM entry, four OBJ tiles, one palette bank** for a 16x16 4bpp sprite.
pub const ENTRIES: u32 = 1;
/// A 16x16 4bpp sprite is a 2x2 block of 8x8 tiles.
pub const TILES: u32 = 4;
/// One 16-colour OBJ bank, allocated by agb and holding `layout::CHROME_PALETTE`.
pub const BANKS: u32 = 1;

/// The ring's pixels, as the sprite reads them: the generated tiles, flattened. Row-major tiles, which
/// is a 1D-mapped 16x16 object's order and the layout `DynamicSprite16` stores.
pub const BYTES: [u8; TILES as usize * 32] = {
    let mut out = [0u8; TILES as usize * 32];
    let mut t = 0;
    while t < TILES as usize {
        let mut b = 0;
        while b < 32 {
            out[t * 32 + b] = crate::layout::CHROME_RING_TILES[t][b];
            b += 1;
        }
        t += 1;
    }
    out
};

const _: () = assert!(
    crate::layout::CHROME_RING_TILES.len() == TILES as usize
        && crate::layout::CHROME_RING_PX_W == 16
        && crate::layout::CHROME_RING_PX_H == 16,
    "the baked ring is not the 16x16, four-tile sprite the declared term prices"
);

// The spec declares the term and this is the code that spends it. A ring that grows a tile
// without `obj_focus_tiles` moving is a bake refusal (`obj-over-budget`) — and a ROM could
// not see it, because a sprite is invisible to every BG-side pool check.
const _: () = assert!(
    TILES == crate::layout::OBJ_FOCUS_TILES,
    "the ring's tile count and the variant's `obj_focus_tiles` disagree"
);
const _: () = assert!(
    ENTRIES == crate::layout::OBJ_FOCUS_ENTRIES,
    "the ring's OAM entries and the variant's `obj_focus_entries` disagree"
);
const _: () = assert!(
    BANKS == crate::layout::OBJ_FOCUS_BANKS,
    "the ring's palette banks and the variant's `obj_focus_banks` disagree"
);

#[cfg(target_arch = "arm")]
pub mod vram {
    use agb::display::object::{DynamicSprite16, Object, PaletteVramSingle, Size};
    use agb::display::{Palette16, Rgb15};

    /// The chrome palette as an OBJ bank's contents. A `static`, because agb's allocator keeps a
    /// reference to the palette it loaded.
    static PALETTE: Palette16 = {
        let mut colours = [Rgb15::BLACK; 16];
        let mut i = 0;
        while i < 16 {
            colours[i] = Rgb15::new(crate::layout::CHROME_PALETTE[i]);
            i += 1;
        }
        Palette16::new(colours)
    };

    /// The ring as an object the shell can position and show. Called once, when the surface is
    /// built: the sprite's bytes are copied into OBJ VRAM by agb's allocator, and the temporary
    /// buffer is dropped.
    ///
    /// No position or priority is set here: those are the surface's, because the ring is drawn
    /// over the chrome's row and its priority is a layering decision rather than an asset property.
    #[must_use]
    pub fn object() -> Object {
        let sprite = DynamicSprite16::from_bytes(Size::S16x16, &super::BYTES);
        Object::new(sprite.to_vram(PaletteVramSingle::new(&PALETTE)))
    }
}
