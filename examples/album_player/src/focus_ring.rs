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
//! (`obj_focus_entries = 1`, `obj_focus_tiles = 4`). A 16×16 entry overhangs the
//! chrome band's upper row by 4 px into the title band; the caller ruled that
//! acceptable on 2026-12-03, which is what lets the item icons stay BG tiles and
//! this be the chrome's only sprite.
//!
//! **ARM-only, and not by taste.** `agb` is declared under
//! `[target.'cfg(target_arch = "arm")'.dependencies]`, so a host build cannot name
//! it at all. That is also why the asset's host-side witness is
//! `scripts/sprite_audit.py`'s unpacking and not a `const` table in this crate: a
//! `const` half would be a second copy of the same 16×16 bits.
//!
//! **Not drawn yet.** UI-4 wires this into `surface`'s arm half: one `Object`,
//! `set_pos((cell * 8 - 4, row * 8 - 4))`, and `show(frame)` on **every** present —
//! an OAM frame is rebuilt by each `commit`, so a sprite shown once disappears on
//! the next one. Until then this module compiles the asset and nothing else.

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
