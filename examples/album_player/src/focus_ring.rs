//! `focus_ring.rs` — the focus indicator as a sprite (ALBUM-UI.md §4.2 option C, UI-4).
//!
//! **This module is the asset, not the behaviour.** It loads the tracked 16×16
//! `.aseprite` through `agb_image_converter` and hands out an `Object`; where it is
//! drawn, and that it is drawn only for the focused item (R6), is the shell's and
//! `surface`'s business. Nothing here positions, prioritises, shows or commits
//! anything.
//!
//! **Why the path starts with `../../`.** `include_aseprite!` resolves a relative
//! path against `CARGO_MANIFEST_DIR` (this crate) and then falls back one level up —
//! it does not walk to the repository root. The tracked source lives at the root
//! `assets/sprites/` beside `assets/fonts/` and `assets/images/`, because this
//! crate's own `assets/` is gitignored build output (`make album-bake` writes
//! `albm1.bin`, `art1.bin` and the `.gfp` tracks there). `scripts/sprite_audit.py`
//! resolves the path the same way, which is why `make album-sprites-check` is the
//! gate that notices when this line and the file disagree.
//!
//! **One OAM entry, four OBJ tiles, one VPAL bank** — §4.2's declared term
//! (`obj_focus_entries = 1`, `obj_focus_tiles = 4`). Since `CHROME-ART-3`
//! (2026-12-10) each item is a 16×16 drawing in a 2×2-tile box and the ring sits on
//! that box exactly, so it no longer overhangs into the title band (until then it
//! framed an 8×8 icon from 4 px up and left, ruled acceptable on 2026-12-03).
//!
//! **ARM-only, and not by taste.** `agb` is declared under
//! `[target.'cfg(target_arch = "arm")'.dependencies]`, so a host build cannot name
//! it at all. That is also why the asset's host-side witness is
//! `scripts/sprite_audit.py`'s unpacking and not a `const` table in this crate: a
//! `const` half would be a second copy of the same 16×16 bits.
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
/// One 16-colour OBJ bank (`include_aseprite!` derives it from the file's own pixels).
pub const BANKS: u32 = 1;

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
    use agb::display::object::{Object, include_aseprite};

    include_aseprite!(pub mod art, "../../assets/sprites/focus-ring.aseprite");

    /// The tag the `.aseprite` names `ring`, re-exported so a caller can pick a
    /// frame by index if the indicator ever gains one.
    pub use art::RING;

    /// The ring as an object the shell can position and show.
    ///
    /// No position, priority or palette is set here: those are the surface's,
    /// because the ring is drawn over the chrome's BG row and its priority is a
    /// layering decision rather than an asset property.
    #[must_use]
    pub fn object() -> Object {
        Object::new(RING.sprite(0))
    }
}
