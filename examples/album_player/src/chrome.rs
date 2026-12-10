//! The always-shown chrome: §5.1's BG0 — the band fills, §5.3's authored control art, and §6's
//! partial-fill bar patterns.
//!
//! **Authored art, not font glyphs** (§5.3, ruled 2026-11-20). The transport symbols this surface
//! needs (`prev`, `play`, `pause`, `next`) do not exist in the declared face — its cut is
//! U+0020–U+007E — and widening the face is a Q9 decision this module must not take silently. So the
//! icons are pixel art, and the reasoning governs every future icon: an icon is not a character.
//!
//! **The source is the tracked `.aseprite`, since `CHROME-ART-3`** (`ALBUM-PLAYER.md` §11 note (5a),
//! step 3). The four 16 × 16 drawings are `assets/sprites/{play,pause,prev,next}-icon.aseprite`,
//! declared as `[[chrome_icon]]` rows in `layout_spec.toml`; `scripts/chrome_icons.py` remaps their
//! colours onto palette roles and emits them into `layout.rs` as `CHROME_ICON_TILES`, four tiles a
//! drawing in a 1D-mapped object's order. This module names the drawings and says which item shows
//! which ([`icon_for_slot`]); it no longer holds their pixels. (Until step 3 they were 8 × 8 bitmaps
//! typed here.)
//!
//! **Drawings must differ in shape** (§5.3, §5.6): a play triangle, two pause bars and two double
//! arrows. Nothing here differs from anything else only in hue, so the gate that reads shape (and the
//! colourblind verifier) both have something to read; [`icons_are_distinct`] asserts it.
//!
//! **The `start` slot carries two drawings, and that pair is the play/pause indication** (ruled
//! 2026-11-27). [`transport_icon`] answers it: a play triangle while the transport is paused (the
//! press starts audio) and pause bars otherwise (the press pauses, or is refused during a refill).
//! The drawing therefore says what a press will do *and* separates the two states by shape alone,
//! which is §5.6's rule with no word needed. The separate `PAUSED` badge §5.3 reserves an identity
//! for is still undrawn, and the state **word** in `keylabels` is debug chrome behind the crate
//! feature `state-word` (in `default` today): both are the surface's business, and the tile count
//! below is the one tie that moves with them.
//!
//! ## Why the tile count is a compile-time tie to `layout.rs`
//!
//! §5.1's pool audit sums *declared* distinct tiles: `layout::POOL_CHROME_DECLARED`, generated from
//! the spec's `chrome_art_tiles`, whose comment enumerates it as the 4 backdrop fills. Since
//! `CHROME-ART-3` the item drawings are **not** in it: each item is one 16 × 16 OBJ entry drawn from
//! the chrome's OBJ atlas (`layout::OBJ_ICON_TILES`), and agb copies a BG tile into VRAM only when a
//! map cell names it, so drawings no map cell names spend no BG slot. Two asserts at the bottom of the
//! file hold that together: the declared BG term is the fills, and every declared item owns an OBJ
//! entry (so no item drawing can fall back onto a BG map this term does not pay for). Same arrangement
//! as `glyphs.rs`'s cross-module asserts, and for the same reason.
//!
//! ## What this module's tiles do while the album plays
//!
//! Two of the three groups here are static after boot and one is the most frequently rewritten art in
//! the product, and the difference is the reason §5.7's chrome-OBJ plan is scoped the way it is:
//!
//! - **the four fills** ([`FILL_PAGE`], [`FILL_SCENE`], [`FILL_CHROME`], [`FILL_TITLE`]) are written
//!   once per band by `surface::Surface::paint_static` and never touched again; they live on the
//!   *background* layer (BG0), which is what makes them free at commit — a clean background's map is
//!   not copied at all.
//! - **the drawings** are written once (`paint_icons`) as four cells an item, and since `CHROME-OBJ`
//!   those cells route to **one 16 × 16 object** an item (`chrome_obj::route`: the box's top-left cell
//!   sets the object, the other three are covered by it). An icon is mostly transparent pixels, which
//!   show the band art underneath. **One of them is not static:** the `play_pause` item's play/pause
//!   pair is rewritten by `surface::Surface::update` when the transport state changes — one object's
//!   tile index, on an event.
//! - **the nine bar patterns** are the opposite case: `surface::draw_bar` rewrites the column the fill
//!   boundary sits in on every §6 cell, which at `BAR_CELLS = 80` over a 4-minute track is a write
//!   every couple of seconds, forever. Same for anything drawn from `glyphs.rs` — the clock's digits
//!   and the state word are rewritten on the foreground too.
//!
//! So the chrome's *hot* set is: bar columns, clock digits, the state word, the `start` icon on a
//! pause/resume, and the title on a track change — all of them BG2 cells, all of them paying a whole
//! 2,048 B map copy per change because agb has no partial-map commit. That is the exact list §5.7
//! moves to sprites (~56 OAM entries, one 8×16 sprite per text column and one 8×8 per icon/bar
//! cell), and the exact reason the *fills and the scene stay BG*: a layer that changes once per boot
//! has nothing for an OAM shadow to offer it. The per-update arithmetic, and why the presentation
//! axis matters more than this one, is in `surface`'s module doc.
//!
//! ## Palette
//!
//! §5.4 assigns bank 0 to text and banks 1–2 to the chrome and the bar. Both banks are loaded with
//! the same generated table, `layout::CHROME_PALETTE` (`CHROME-ART-1`, `ALBUM-PLAYER.md` §11 note
//! (5a)): the layout spec's `[chrome_palette]` declares the **roles** and the tracked
//! `assets/palettes/chrome.aseprite` holds their **values**, so this module names roles
//! (`layout::CHROME_ROLE_*`) and never a colour. A tile pixel's value is its role's slot, which is why
//! one set of tiles serves both banks. The theme ruled on 2026-12-09 is dark neutral greys under
//! white ink, and the bake refuses a palette whose ink does not reach the declared contrast floor on
//! every surface role (`palette-contrast-below-floor`): the bar's fill (ink) and its track differ in
//! luminance, so a proportion is readable without telling two hues apart (§5.6).

/// The hardware tile: 8×8 pixels, 4bpp, 32 bytes (§5.0's `tile_px`).
pub const TILE_PX: u32 = 8;

/// Bytes in one 4bpp tile: 8 rows × 8 pixels × 4 bits.
pub const TILE_BYTES: usize = 32;

/// The flat fills that tile the three bands and the region's opaque backing — §5.1's "~4 tiles of
/// backdrop", which the spec's `chrome_art_tiles` comment enumerates as one per band plus the
/// scene's backing.
pub const FILL_TILES: usize = 4;
/// Tiles in one item drawing: a 16 × 16 drawing is 2 × 2 tiles, in row-major tile order (what a
/// 1D-mapped object reads). Generated from the drawings' declared size (`CHROME-ART-3`).
pub const ICON_TILES_EACH: usize = crate::layout::CHROME_ICON_TILES_EACH;
/// One item drawing's width in tiles (the object's tile row stride in 1D mapping).
pub const ICON_COLS: u32 = crate::layout::CHROME_ICON_PX_W / TILE_PX;
/// ALBUM-UI.md §4.1's three items — `previous`, `play_pause`, `next` — plus the `play_pause` item's
/// second drawing ([`transport_icon`]): four drawings of [`ICON_TILES_EACH`] tiles. `select` and
/// `down` are retired (U4/U17): the chrome is three icons and nothing else, because a thing that
/// cannot hold the focus is not drawn as though it could.
pub const ICON_DRAWINGS: usize = crate::layout::CHROME_ICON_IDS.len();
/// Every item-drawing tile: [`ICON_DRAWINGS`] × [`ICON_TILES_EACH`].
pub const ICON_TILES: usize = crate::layout::CHROME_ICON_TILES.len();
/// §6's partial-fill patterns: every reachable fill offset inside an 8 px tile (0–7 px), plus the
/// full tile. At this variant's 1 px cells every residue is reachable, which is why it is 8 + 1.
pub const BAR_TILES: usize = 9;

/// The focus indicator's authored tiles. **0 since UI-4** (2026-12-04): the indicator is
/// `focus_ring`'s 16x16 OBJ — declared as `obj_focus_entries`/`obj_focus_tiles` in the
/// variant — and the UI-1 caret this term used to pay for is retired (R6: one indicator).
pub const FOCUS_TILES: usize = 0;

/// Every tile this module authors, in tileset order.
pub const TILE_COUNT: usize = FILL_TILES + ICON_TILES + FOCUS_TILES + BAR_TILES;

/// The page fill: the transparent role, i.e. the screen backdrop. Drawn under everything else once,
/// so a band fill only has to cover its own rows.
pub const FILL_PAGE: u16 = 0;
/// The scene region's opaque backing: the selected skin's `scene` pattern (`CHROME-ART-2`). §5.2's
/// `blank` row is "a flat fill of the region at a declared palette entry"; every shipped skin keeps
/// it flat `chrome_light`, so the region rectangle is visible against the page without competing
/// with the text on it. In an album with a backdrop (`viz::BACKDROP`) it is transparent instead, and
/// the backdrop on BG3 is the backing.
pub const FILL_SCENE: u16 = 1;
/// The chrome band's fill: the selected skin's `chrome` pattern. The default skin's is a 50 % dither
/// of `chrome_mid` on `chrome_dark`, so the band reads as a distinct dark strip under the icons.
pub const FILL_CHROME: u16 = 2;
/// The title band's fill: the selected skin's `title` pattern. The default skin's is `chrome_light`
/// at one pixel in four on `chrome_dark`: a different texture from the chrome band at the same
/// darkness, so a line of white text over it keeps its contrast.
pub const FILL_TITLE: u16 = 3;

/// The first tile of drawing `index` in `layout::CHROME_ICON_IDS` order. A drawing is
/// [`ICON_TILES_EACH`] consecutive tiles; the `ICON_*` constants below are each drawing's first tile,
/// which is what an item's top-left cell (and its object) names.
const fn icon_first(index: usize) -> u16 {
    (FILL_TILES + index * ICON_TILES_EACH) as u16
}

/// The `play_pause` item while the transport is **paused**: a play triangle. The drawing says what the
/// press will do — start audio — and [`transport_icon`] swaps it for [`ICON_PAUSE`] otherwise, so the
/// two states are told apart by shape and not by a word (§5.6, ruled 2026-11-27).
pub const ICON_PLAY: u16 = icon_first(0);
/// The `play_pause` item while audio is running: two pause bars. Same box, second drawing; the shape
/// is the whole difference from [`ICON_PLAY`], which is what §5.6's "not by hue alone" asks for.
pub const ICON_PAUSE: u16 = icon_first(1);
/// The `previous` item: two left-pointing triangles.
pub const ICON_PREV: u16 = icon_first(2);
/// The `next` item: two right-pointing triangles.
pub const ICON_NEXT: u16 = icon_first(3);

/// The tile drawing cell `(dx, dy)` of an item's box, for a drawing whose first tile is `first`:
/// row-major inside the drawing, which is the order a 1D-mapped object reads its tiles in, so the BG
/// composite and the object draw the same pixels at the same place.
#[must_use]
pub const fn icon_cell_tile(first: u16, dx: u32, dy: u32) -> u16 {
    first + (dy * ICON_COLS + dx) as u16
}

/// The first bar pattern: an empty column. `BAR_TILES` of them run from 0 to 8 filled pixels.
pub const BAR_FIRST: u16 = (FILL_TILES + ICON_TILES + FOCUS_TILES) as u16;

/// The `play_pause` item's drawing for the transport's state (§5.3, ruled 2026-11-27).
///
/// The convention is the media-player one: the control shows the **action** a press performs, so a
/// transport that a press would start shows a play triangle and one a press would pause shows pause
/// bars. `shows_play` is therefore true for `Paused` and, since `BOOT`, for `Idle` — the two states
/// where the press starts audio (ALBUM-UI.md §7.2). The transient states (`PAUSING`, `RESUME`, `SKIP`,
/// `PRIME`, `BUFFER`) draw the pause bars, because a press during them either pauses or is refused —
/// and the state word, when the debug feature is on, is what names them.
#[must_use]
pub const fn transport_icon(shows_play: bool) -> u16 {
    if shows_play { ICON_PLAY } else { ICON_PAUSE }
}

/// The palette bank §5.4 gives text, and the one the scene's backing draws in.
pub const BANK_TEXT: u8 = 0;
/// The palette bank §5.4 gives the chrome and the bar.
pub const BANK_CHROME: u8 = 1;

/// One `Rgb15` from 8-bit components, as agb packs it: 5 bits per channel, red low (truncating; the
/// chrome palette's own rounding is the bake's, `scripts/chrome_palette.py`). Platform-free on purpose:
/// the `meter` scene builds its bank with it and the host legs read the values.
pub const fn rgb15(r: u8, g: u8, b: u8) -> u16 {
    ((r as u16 >> 3) | ((g as u16 >> 3) << 5) | ((b as u16 >> 3) << 10)) & 0x7FFF
}

/// §5.4's bank 0: the generated chrome palette. The glyph atlas draws in value 1, the `ink` role, so
/// the convention `text.rs` shipped with (0 transparent, 1 glyph) still holds; slot 0's value is
/// the screen backdrop.
pub const PALETTE_TEXT: [u16; 16] = crate::layout::CHROME_PALETTE;
/// §5.4's banks 1–2: the same generated table. Two banks with identical contents is deliberate: a
/// tile's pixel values are roles, so one set of tiles reads the same in either bank, and there is one
/// table to judge and one source to change (`CHROME-ART-1`).
pub const PALETTE_CHROME: [u16; 16] = crate::layout::CHROME_PALETTE;

// The roles this module's tiles draw with, as the spec names them: a role renamed or removed in
// `layout_spec.toml` is a compile error here, not a tile that silently draws another role's colour.
use crate::layout::{
    CHROME_ROLE_BAR_TRACK as BAR_TRACK, CHROME_ROLE_INK as INK,
    CHROME_ROLE_TRANSPARENT as TRANSPARENT,
};

/// A solid tile: every pixel the same palette value. Used for the page fill (the transparent role).
const fn solid(value: u8) -> [u8; TILE_BYTES] {
    [(value << 4) | value; TILE_BYTES]
}

/// The selected skin's fill for one declared band id (`layout::CHROME_FILLS`: `chrome`, `title`,
/// `scene`). The tiles are generated (`CHROME-ART-2`, `scripts/chrome_patterns.py`): each pixel is a
/// palette role, so the palette re-themes a pattern and the skin chooses which pattern a band draws.
const fn skin_fill(band: &str) -> [u8; TILE_BYTES] {
    let mut i = 0;
    while i < crate::layout::CHROME_FILLS.len() {
        if streq(crate::layout::CHROME_FILLS[i], band) {
            return crate::layout::CHROME_FILL_TILES[i];
        }
        i += 1;
    }
    panic!("the generated skin has no fill for a band this module draws")
}

/// One bar pattern: the leftmost `filled` pixels in the `ink` role, the rest in `bar_track`. `filled`
/// is clamped to 0..=8, and the nine distinct values are exactly [`BAR_TILES`].
const fn bar(filled: usize) -> [u8; TILE_BYTES] {
    let mut out = [0u8; TILE_BYTES];
    let mut y = 0usize;
    while y < 8 {
        let mut x = 0usize;
        while x < 8 {
            let v = if x < filled { INK } else { BAR_TRACK };
            if x % 2 == 0 {
                out[y * 4 + x / 2] |= v;
            } else {
                out[y * 4 + x / 2] |= v << 4;
            }
            x += 1;
        }
        y += 1;
    }
    out
}

/// Every tile this module authors, in tileset order: the four fills, the item drawings
/// (`layout::CHROME_ICON_TILES`, verbatim), and the nine bar patterns (§5.1's declared terms, in the
/// order the constants above name).
pub const TILES: [[u8; TILE_BYTES]; TILE_COUNT] = tiles();

const fn tiles() -> [[u8; TILE_BYTES]; TILE_COUNT] {
    let mut out = [[0u8; TILE_BYTES]; TILE_COUNT];
    out[FILL_PAGE as usize] = solid(TRANSPARENT); // the backdrop, never a skin's choice
    // FILL_SCENE: the skin's scene pattern, unless the album has a backdrop (`[viz] backdrop`, §8.1
    // R3) — then the backing is transparent and BG3's picture shows through it. The tile index is
    // the same either way, so every scene paints the same cells.
    out[FILL_SCENE as usize] = if crate::viz::BACKDROP {
        solid(TRANSPARENT)
    } else {
        skin_fill("scene")
    };
    out[FILL_CHROME as usize] = skin_fill("chrome");
    out[FILL_TITLE as usize] = skin_fill("title");
    let mut i = 0;
    while i < ICON_TILES {
        out[FILL_TILES + i] = crate::layout::CHROME_ICON_TILES[i];
        i += 1;
    }
    let mut k = 0;
    while k < BAR_TILES {
        out[BAR_FIRST as usize + k] = bar(k);
        k += 1;
    }
    out
}

/// The same tiles as 4bpp words, which is the form `TileSet::new` wants and the form that is
/// guaranteed 4-byte aligned as a `static`.
pub const TILE_WORDS: usize = TILE_COUNT * 8;

const fn words() -> [u32; TILE_WORDS] {
    let mut out = [0u32; TILE_WORDS];
    let mut t = 0;
    while t < TILE_COUNT {
        let mut w = 0;
        while w < 8 {
            let b = w * 4;
            out[t * 8 + w] = u32::from_le_bytes([
                TILES[t][b],
                TILES[t][b + 1],
                TILES[t][b + 2],
                TILES[t][b + 3],
            ]);
            w += 1;
        }
        t += 1;
    }
    out
}

/// The pixels of the whole authored set, as words.
pub static CHROME_WORDS: [u32; TILE_WORDS] = words();

// ---------------------------------------------------------------------------------------------
// The control-slot map: §5.3's "slots keyed by identity, not by pixels".
// ---------------------------------------------------------------------------------------------

/// Which authored tile belongs to the item whose identity string is `id`.
///
/// The *positions* are not here: they are `layout::ITEM_SLOTS`, generated from the spec's
/// `[[variant.item]]` rows, which is the other half of §5.3's split — the variant declares where a
/// control sits, this module declares what it looks like. Keying on the identity string is what makes
/// a renamed slot a build failure rather than an icon in the wrong place: [`every_slot_has_icon`]
/// walks the generated table and refuses an item with no drawing.
#[must_use]
pub const fn icon_for_slot(id: &str) -> Option<u16> {
    if streq(id, "previous") {
        Some(ICON_PREV)
    } else if streq(id, "play_pause") {
        // The item's *default* drawing: play. `Surface::update` swaps it for `ICON_PAUSE` while the
        // transport runs, through `transport_icon` — the position is the item's, the drawing is the
        // state's, and both are declared rather than transcribed.
        Some(ICON_PLAY)
    } else if streq(id, "next") {
        Some(ICON_NEXT)
    } else {
        None
    }
}

/// Byte-wise string comparison, for `const` contexts: `PartialEq` is not stable as a const trait on
/// this toolchain, and `glyphs.rs` reached the same conclusion for its cross-module face-id check.
const fn streq(a: &str, b: &str) -> bool {
    let a = a.as_bytes();
    let b = b.as_bytes();
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// Every item the variant declares has a drawing.
const fn every_slot_has_icon() -> bool {
    let mut i = 0;
    while i < crate::layout::ITEM_SLOTS.len() {
        if !matches!(icon_for_slot(crate::layout::ITEM_SLOTS[i].id), Some(_)) {
            return false;
        }
        i += 1;
    }
    true
}

/// The bar pattern for a column: how many of its eight pixels are filled.
#[must_use]
pub const fn bar_tile(filled_px: u32) -> u16 {
    let k = if filled_px > 8 { 8 } else { filled_px };
    BAR_FIRST + k as u16
}

// ---------------------------------------------------------------------------------------------
// The ties to the other generated module. §5.1's audit sum and §6's pattern count are *declared*
// numbers in the spec; these are the tiles they claim exist, so the two are asserted equal here —
// a build failure in the ROM build as well as on the host, which a `#[test]` can never be.
// ---------------------------------------------------------------------------------------------

const _: () = assert!(
    FILL_TILES + FOCUS_TILES == crate::layout::POOL_CHROME_DECLARED as usize,
    "the BG chrome tiles (the fills; the item drawings are OBJ) and §5.1's declared chrome term disagree"
);
// CHROME-ART-3: the BG term above does not pay for the item drawings, so no item may draw on a BG map.
// Every declared item owning an OBJ entry is what keeps `chrome_obj::route` from ever answering
// `Route::Bg` for an item's cell.
const fn every_item_has_an_obj_entry() -> bool {
    let mut i = 0;
    while i < crate::layout::ITEM_SLOTS.len() {
        if crate::layout::ITEM_SLOTS[i].obj_entry == crate::layout::OBJ_ENTRY_NONE {
            return false;
        }
        i += 1;
    }
    true
}
const _: () = assert!(
    every_item_has_an_obj_entry(),
    "an item has no OBJ entry, so its drawing would fall back onto a BG map the chrome term does not price"
);
const _: () = assert!(
    FILL_TILES == crate::layout::CHROME_FILLS.len() + 1,
    "the skin names one pattern per fill, and the page fill (the backdrop) is the one it cannot name"
);
const _: () = assert!(
    BAR_TILES == crate::layout::BAR_PATTERN_TILES as usize,
    "§6's pattern-tile count and the authored bar patterns disagree"
);
const _: () = assert!(
    ICON_DRAWINGS == crate::layout::ITEM_SLOTS.len() + 1
        && ICON_TILES == ICON_DRAWINGS * ICON_TILES_EACH,
    "one drawing per declared item, plus the play_pause item's second drawing, each ICON_TILES_EACH tiles"
);
// The drawing ids are the ones this module's constants name, in order: a reordered `[[chrome_icon]]`
// table is a build failure, not a play triangle on the `next` item.
const _: () = assert!(
    streq(crate::layout::CHROME_ICON_IDS[0], "play")
        && streq(crate::layout::CHROME_ICON_IDS[1], "pause")
        && streq(crate::layout::CHROME_ICON_IDS[2], "prev")
        && streq(crate::layout::CHROME_ICON_IDS[3], "next"),
    "layout::CHROME_ICON_IDS is not the play, pause, prev, next order the ICON_* constants name"
);
// Every item's box is one drawing: the object the box's top-left cell sets covers the whole box.
const fn every_item_box_is_a_drawing() -> bool {
    let mut i = 0;
    while i < crate::layout::ITEM_SLOTS.len() {
        let s = &crate::layout::ITEM_SLOTS[i];
        if s.wt * TILE_PX != crate::layout::CHROME_ICON_PX_W
            || s.ht * TILE_PX != crate::layout::CHROME_ICON_PX_H
        {
            return false;
        }
        i += 1;
    }
    true
}
const _: () = assert!(
    every_item_box_is_a_drawing(),
    "an item's box is not the size of its drawing"
);
// CHROME-OBJ's tile plan (§11's note (5), ruling 4b) copies this module's icon run into OBJ tile
// memory verbatim, so the block the bake reserved has to be the run this module authors, and that run
// has to start where the plan offsets from. `surface::obj_tile_for_icon` takes a tileset index and
// subtracts `FILL_TILES`; these two asserts are what make that subtraction the right one — a
// re-ordered tileset is a build failure here, not a chrome drawn with the wrong pictures.
const _: () = assert!(
    ICON_TILES == crate::layout::OBJ_ICON_TILES as usize,
    "the OBJ item-drawing block the plan reserved is not the icon run this module authors"
);
const _: () = assert!(
    ICON_PLAY == FILL_TILES as u16
        && BAR_FIRST == FILL_TILES as u16 + ICON_TILES as u16 + FOCUS_TILES as u16,
    "the authored tileset's runs are not where the OBJ tile plan offsets from"
);
const _: () = assert!(every_slot_has_icon(), "a declared item has no drawing");
const _: () = assert!(
    INK == 1 && TRANSPARENT == 0,
    "the glyph atlas draws in value 1 on value 0: the spec's ink role must be slot 1"
);
const _: () = assert!(
    TILE_COUNT * TILE_BYTES == TILE_WORDS * 4,
    "the tileset is not a whole number of 4bpp tiles"
);

// One more, and it is the one a diffuse palette would silently break: §5.6 says a state must be
// carried by more than hue, so two drawings that differ must differ in shape. The four drawings are
// pairwise different tile runs, which is the cheap half of that rule — and it is the *whole* of the
// play/pause indication's claim (those two drawings are the state signal with no word on).
const fn drawings_equal(a: usize, b: usize) -> bool {
    let mut t = 0;
    while t < ICON_TILES_EACH {
        let ta = &crate::layout::CHROME_ICON_TILES[a * ICON_TILES_EACH + t];
        let tb = &crate::layout::CHROME_ICON_TILES[b * ICON_TILES_EACH + t];
        let mut k = 0;
        while k < TILE_BYTES {
            if ta[k] != tb[k] {
                return false;
            }
            k += 1;
        }
        t += 1;
    }
    true
}
const fn icons_are_distinct() -> bool {
    let mut i = 0;
    while i < ICON_DRAWINGS {
        let mut j = i + 1;
        while j < ICON_DRAWINGS {
            if drawings_equal(i, j) {
                return false;
            }
            j += 1;
        }
        i += 1;
    }
    true
}
const _: () = assert!(
    icons_are_distinct(),
    "two control icons are the same drawing"
);

// ---------------------------------------------------------------------------------------------
// The ARM half: the one thing that needs agb is turning the words into a sets.
// ---------------------------------------------------------------------------------------------

#[cfg(target_arch = "arm")]
pub mod vram {
    use super::*;
    use agb::display::Palette16;
    use agb::display::Rgb15;
    use agb::display::tiled::{TileFormat, TileSet};

    /// The chrome, as one tileset. Same arrangement and same reasoning as `glyphs::vram::tile_set`:
    /// the `unsafe` lives beside the two facts it depends on — `CHROME_WORDS` is a `static [u32; N]`,
    /// so 4-byte aligned by construction, and `N` is a whole number of 32-byte tiles, which the
    /// asserts above re-check in the compiler.
    ///
    /// SAFETY: `TileSet::new` requires a 32-byte-aligned slice whose length is a multiple of the tile
    /// size (agb-0.25.0/src/display/tiled/vram_manager.rs:58-68).
    #[must_use]
    pub fn tile_set() -> TileSet {
        let bytes: &[u8] = unsafe {
            core::slice::from_raw_parts(CHROME_WORDS.as_ptr().cast::<u8>(), TILE_WORDS * 4)
        };
        unsafe { TileSet::new(bytes, TileFormat::FourBpp) }
    }

    /// One blank 4bpp tile, for a source the app has a slot for but has not loaded yet.
    ///
    /// `gba-scene` gained `Source::Art` with 2b PR-(4); the art tileset itself is built from the
    /// parsed `ART1` in PR-(4b), so until then `Tilesets` carries this valid one-tile set rather
    /// than an `unreachable!` that would be the only arm a scene could hit.
    static BLANK_WORDS: [u32; 8] = [0; 8];

    #[must_use]
    pub fn blank_tile_set() -> TileSet {
        // SAFETY: `BLANK_WORDS` is a `[u32; 8]` static (4-byte aligned) and 32 bytes is one
        // whole 4bpp tile — `TileSet::new`'s two preconditions.
        let bytes: &[u8] =
            unsafe { core::slice::from_raw_parts(BLANK_WORDS.as_ptr().cast::<u8>(), 32) };
        unsafe { TileSet::new(bytes, TileFormat::FourBpp) }
    }

    /// A palette bank from this module's platform-free `u16` table.
    #[must_use]
    pub fn palette(bank: &[u16; 16]) -> Palette16 {
        let mut colours = [Rgb15::BLACK; 16];
        let mut i = 0;
        while i < 16 {
            colours[i] = Rgb15::new(bank[i]);
            i += 1;
        }
        Palette16::new(colours)
    }
}

// ---------------------------------------------------------------------------------------------
// The packing rule and its witness. These are unit tests rather than host-gate legs because
// they read the authored bitmaps directly; the layout gate also checks one known row of
// `TILES` so a change to the packing cannot reach a ROM without a gate seeing it.
// ---------------------------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    /// Unpack one pixel of a 4bpp tile the way the hardware does: low nibble is the left pixel.
    fn pixel(tile: u16, x: usize, y: usize) -> u8 {
        let byte = TILES[tile as usize][y * 4 + x / 2];
        if x % 2 == 0 { byte & 0x0F } else { byte >> 4 }
    }

    #[test]
    fn the_icon_run_is_the_generated_drawings_verbatim() {
        for i in 0..ICON_TILES {
            assert_eq!(TILES[FILL_TILES + i], crate::layout::CHROME_ICON_TILES[i]);
        }
    }

    #[test]
    fn a_drawings_cells_are_row_major_tiles() {
        // The play triangle's tip column (x = 3) is lit on rows 3..=12 of the 16 × 16 drawing: rows
        // 3..=7 come from the top-left tile and rows 8..=12 from the bottom-left one, two tiles on.
        for y in 3..=12usize {
            let tile = icon_cell_tile(ICON_PLAY, 0, (y / 8) as u32);
            assert_eq!(pixel(tile, 3, y % 8), INK, "play row {y}");
        }
        assert_eq!(icon_cell_tile(ICON_PLAY, 1, 1), ICON_PLAY + 3);
    }
}
