//! `CHROME-OBJ`: the chrome's hot set as OBJ, presented from a range shadow by a DMA3 the vblank
//! handler starts, so a chrome-only change takes no `commit` and no VBlank wait (ALBUM-PLAYER.md
//! §5.7, §11 note (5)).
//!
//! **What moves, and what does not.** The decision half is unchanged: [`crate::surface::Surface`]
//! still produces the same element-addressed [`Write`] plan over the same cell geometry, and the host
//! legs that read that plan are not re-baselined. What changes is where a foreground write lands.
//! [`route`] takes one write and answers which OAM entry owns its cell, using only the plan the bake
//! derived (`surface::obj_entry`, `obj_entry_for_item`, `obj_tile_for_*`, `obj_palette_bank`): no
//! index is typed here. The clock, the state word, the title, the bar and the item drawings become
//! sprites, and the foreground BG keeps its page fill and draws nothing (ALBUM-UI.md C22).
//!
//! **One object per glyph column, keyed by its top cell.** A text element's pitch is two tile rows,
//! and the derived term counts one 8×16 object per column (`_obj_term`). The atlas stores a glyph's
//! rows as consecutive tiles (`glyphs::tile_for` is `tile0 + row`), which is exactly what a 1D-mapped
//! 8×16 object reads, so the object takes its tile from the write for its **top** cell and the write
//! for the cell below is [`Route::Covered`]: the same glyph, already drawn. A blank column hides its
//! object rather than drawing a transparent one, so it costs the per-line budget nothing.
//!
//! **Two owners of OAM, kept apart by arithmetic (ruling 1).** agb's object path keeps the focus ring
//! at slot 0 and, on every `frame.commit()`, disables every slot it did not write. This module owns
//! `OBJ_ENTRY_FIRST..OBJ_ENTRY_LIMIT` and re-publishes that range right after each commit, inside the
//! same VBlank, so a scene paint or a focus move never takes the chrome down for a frame.
//!
//! **One shadow, and a write never races its own copy (ruling 2).** The shadow is the entry term × 8 B
//! (432 B on the product variant), persistent and written sparsely: a still frame changes nothing and
//! publishes nothing. The ARM half's flags make the race a counted deferral rather than a torn entry —
//! see [`arm`].
//!
//! Platform-free except [`arm`], so the routing and the attribute encoding are host legs
//! (`album_surface_host`) and the preview composites the same shadow the ROM presents.

use crate::layout;
use crate::surface::{self, Source, Write, Writes};

/// The OAM entries the chrome owns: the derived term, never a typed count.
pub const ENTRIES: usize = layout::OBJ_CHROME_ENTRIES as usize;

/// The shadow's length in 16-bit attribute words: four per entry (attr0, attr1, attr2 and the affine
/// word, which a regular object leaves at 0).
pub const WORDS: usize = ENTRIES * 4;

/// The shadow's size in bytes, which the `obj:` row prints beside the derived entry count.
pub const BYTES: usize = WORDS * 2;

/// attr0's "object disabled" mode (bits 8–9 = `0b10`): the value agb writes to hide a slot, and the
/// value every entry starts at.
pub const ATTR0_HIDDEN: u16 = 0b10 << 8;

/// A regular object's `(shape, size)` fields for a `w × h` pixel object, per the hardware's table
/// (attr0 bits 14–15 = shape: 0 square, 1 wide, 2 tall; attr1 bits 14–15 = size), or `None` for a size
/// the hardware has no object for.
#[must_use]
pub const fn shape_size(w: u32, h: u32) -> Option<(u16, u16)> {
    match (w, h) {
        (8, 8) => Some((0, 0)),
        (16, 16) => Some((0, 1)),
        (32, 32) => Some((0, 2)),
        (64, 64) => Some((0, 3)),
        (16, 8) => Some((1, 0)),
        (32, 8) => Some((1, 1)),
        (32, 16) => Some((1, 2)),
        (64, 32) => Some((1, 3)),
        (8, 16) => Some((2, 0)),
        (8, 32) => Some((2, 1)),
        (16, 32) => Some((2, 2)),
        (32, 64) => Some((2, 3)),
        _ => None,
    }
}

/// The pixel size `(w, h)` a regular object's attributes draw: [`shape_size`] read the other way, so
/// the preview composites exactly the object the ROM presents.
#[must_use]
pub const fn size_px(attrs: &[u16; 4]) -> (u32, u32) {
    let shape = attrs[0] >> 14;
    let size = attrs[1] >> 14;
    match (shape, size) {
        (0, 0) => (8, 8),
        (0, 1) => (16, 16),
        (0, 2) => (32, 32),
        (0, 3) => (64, 64),
        (1, 0) => (16, 8),
        (1, 1) => (32, 8),
        (1, 2) => (32, 16),
        (1, 3) => (64, 32),
        (2, 0) => (8, 16),
        (2, 1) => (8, 32),
        (2, 2) => (16, 32),
        (2, 3) => (32, 64),
        _ => (8, 8),
    }
}

/// The chrome's sprites draw at priority 0, the foreground BG's: an OBJ sorts above a BG of the same
/// priority, so the chrome sits over the band art exactly as BG2 did. The ring is also priority 0 at a
/// **lower** OAM index (slot 0), so where the two overlap the ring draws on top — which, since the
/// ring and the item share a box (`CHROME-ART-3`), is only the ring's stroke: every drawing's ink is
/// inside the ring's clear centre.
const PRIORITY: u16 = 0;

/// A hidden entry.
pub const HIDDEN: [u16; 4] = [ATTR0_HIDDEN, 0, 0, 0];

/// Where one foreground write lands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    /// The OAM entry that owns the write's cell, and that entry's attributes after it.
    Entry { entry: u16, attrs: [u16; 4] },
    /// A lower tile row of a multi-row object: the object keyed by the cell above draws it.
    Covered,
    /// A cell outside the chrome's hot set, or a tile with no OBJ copy: it stays on the foreground BG.
    /// None of the product variant's writes take this path, and the `obj:` row prints the count.
    Bg,
}

/// The attributes of one regular 4bpp object at pixel `(x, y)`, `height` 8 or 16 px tall and one
/// tile wide, drawing OBJ tile `tile` from the chrome's palette bank.
#[must_use]
pub const fn attrs(x: u32, y: u32, tile: u16, height: u32) -> [u16; 4] {
    attrs_sized(x, y, tile, layout::TILE_PX, height)
}

/// The attributes of one regular 4bpp object `w × h` pixels at `(x, y)`, drawing OBJ tiles from
/// `tile` (1D mapping: row-major from `tile`) in the chrome's palette bank. A size the hardware has no
/// object for draws an 8×8 one; `ITEM_OBJECT` below is the `const` check that the items' size is real.
#[must_use]
pub const fn attrs_sized(x: u32, y: u32, tile: u16, w: u32, h: u32) -> [u16; 4] {
    let (shape, size) = match shape_size(w, h) {
        Some(fields) => fields,
        None => (0, 0),
    };
    [
        (y & 0xFF) as u16 | (shape << 14),
        (x & 0x1FF) as u16 | (size << 14),
        (tile & 0x3FF) | (PRIORITY << 10) | ((surface::obj_palette_bank() as u16 & 0xF) << 12),
        0,
    ]
}

/// The object every item is drawn as: one object the size of its drawing (`CHROME-ART-3`; 16×16).
const ITEM_OBJECT: (u16, u16) = match shape_size(layout::CHROME_ICON_PX_W, layout::CHROME_ICON_PX_H)
{
    Some(fields) => fields,
    None => panic!("the item drawings are not a size the hardware draws as one object"),
};
const _: () = assert!(ITEM_OBJECT.0 <= 2 && ITEM_OBJECT.1 <= 3);

/// Whether an attribute set is a hidden entry.
#[must_use]
pub const fn is_hidden(attrs: &[u16; 4]) -> bool {
    attrs[0] & (0b11 << 8) == ATTR0_HIDDEN
}

/// The object an item drawing write becomes, if the write's cell is in an item's box.
///
/// An item is **one object the size of its box** (`CHROME-ART-3`: a 16×16 drawing, 2×2 cells). The
/// box's top-left cell sets it — its tile is the drawing's first, and a 1D-mapped object reads the
/// rest row-major, which is the order `chrome::icon_cell_tile` gave the other cells — and every other
/// cell of the box is [`Route::Covered`], the same rule a text column's lower glyph row follows.
fn route_item(w: &Write) -> Option<Route> {
    let (cx, cy) = (u32::from(w.x), u32::from(w.y));
    let mut slot = 0;
    while slot < layout::ITEM_SLOTS.len() {
        let s = &layout::ITEM_SLOTS[slot];
        let (x0, y0) = (s.px_x / layout::TILE_PX, s.px_y / layout::TILE_PX);
        if cx >= x0 && cx < x0 + s.wt && cy >= y0 && cy < y0 + s.ht {
            if (cx, cy) != (x0, y0) {
                return Some(Route::Covered);
            }
            let Some(entry) = surface::obj_entry_for_item(slot) else {
                return Some(Route::Bg);
            };
            let attrs = match w.source {
                Source::Chrome if w.tile == crate::chrome::FILL_PAGE => HIDDEN,
                Source::Chrome => match surface::obj_tile_for_icon(w.tile) {
                    Some(tile) => attrs_sized(
                        s.px_x,
                        s.px_y,
                        tile,
                        s.wt * layout::TILE_PX,
                        s.ht * layout::TILE_PX,
                    ),
                    None => return Some(Route::Bg),
                },
                _ => return Some(Route::Bg),
            };
            return Some(Route::Entry { entry, attrs });
        }
        slot += 1;
    }
    None
}

/// Where one foreground write lands: the entry that owns its cell, a covered lower row, or the BG.
///
/// Every number comes from the derived plan: the element whose box holds the cell, the glyph row and
/// object part its tile row falls in (the declared pitch, `obj_rows_per_glyph`), the entry
/// `surface::obj_entry` hands that cell, the object height `surface::obj_object_height_px` gives that
/// part, and the OBJ tile `surface::obj_tile_for_*` maps the write's own tile to.
#[must_use]
pub fn route(w: &Write) -> Route {
    if let Some(route) = route_item(w) {
        return route;
    }
    let (x, y) = (u32::from(w.x), u32::from(w.y));
    let mut index = 0;
    while index < layout::ELEMENTS.len() {
        let e = &layout::ELEMENTS[index];
        // Screen cells, from the absolute pixel box — the same addressing `draw_text` and `draw_bar`
        // write with. `xt`/`yt` are band-relative and would put every box in the top-left corner.
        let (bx, by) = (e.x / layout::TILE_PX, e.y / layout::TILE_PX);
        let (bw, bh) = (e.w / layout::TILE_PX, e.h / layout::TILE_PX);
        if e.obj_entry_start != layout::OBJ_ENTRY_NONE
            && x >= bx
            && x < bx + bw
            && y >= by
            && y < by + bh
        {
            let rows_per_glyph = e.obj_rows_per_glyph.max(1);
            let tile_row = y - by;
            let line = tile_row / rows_per_glyph;
            let within = tile_row % rows_per_glyph;
            if within % 2 == 1 {
                return Route::Covered;
            }
            let part = within / 2;
            let Some(entry) = surface::obj_entry(index, line, x - bx, part) else {
                return Route::Bg;
            };
            let height = surface::obj_object_height_px(rows_per_glyph, part);
            let px = x * layout::TILE_PX;
            // The element's declared pixel offset (`dy_px`, ladder step (d)) moves the object, not
            // the cell: the `Write` plan, the entry and the tile are the cell's, and only where the
            // sprite is drawn changes. The bake keeps the drawing inside its band, so this never wraps.
            let py = (y * layout::TILE_PX).wrapping_add_signed(e.dy_px);
            let tile = match (e.kind, w.source) {
                (_, Source::Chrome) if w.tile == crate::chrome::FILL_PAGE => None,
                ("bar", Source::Chrome) => match surface::obj_tile_for_bar(w.tile) {
                    Some(tile) => Some(tile),
                    None => return Route::Bg,
                },
                ("text", Source::Glyph) => match surface::obj_tile_for_glyph(w.tile) {
                    Some(tile) => Some(tile),
                    None => return Route::Bg,
                },
                _ => return Route::Bg,
            };
            let attrs = match tile {
                Some(tile) => attrs(px, py, tile, height),
                None => HIDDEN,
            };
            return Route::Entry { entry, attrs };
        }
        index += 1;
    }
    Route::Bg
}

/// What one batch did to the shadow.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Applied {
    /// Entries whose attributes changed — the shadow's dirty term.
    pub entries: usize,
    /// Writes a multi-row object above them already draws.
    pub covered: usize,
    /// Writes left on the foreground BG. Zero on the product variant; a non-zero value is a write the
    /// OBJ path could not take, so the pass that made it still needs a `commit`.
    pub bg: usize,
}

/// The range shadow: the chrome's OAM entries as the next present will copy them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C, align(4))]
pub struct ObjShadow {
    words: [u16; WORDS],
}

impl ObjShadow {
    /// Every entry hidden: the state OAM is in before the first present, and the state a column with
    /// no glyph goes back to.
    #[must_use]
    pub const fn new() -> Self {
        let mut words = [0u16; WORDS];
        let mut i = 0;
        while i < ENTRIES {
            words[i * 4] = ATTR0_HIDDEN;
            i += 1;
        }
        Self { words }
    }

    /// The shadow slot of OAM entry `entry`, or `None` outside the chrome's range.
    #[must_use]
    pub const fn slot(entry: u16) -> Option<usize> {
        let entry = entry as u32;
        if entry < layout::OBJ_ENTRY_FIRST || entry >= layout::OBJ_ENTRY_LIMIT {
            None
        } else {
            Some((entry - layout::OBJ_ENTRY_FIRST) as usize)
        }
    }

    /// The attributes entry `entry` holds; hidden outside the range.
    #[must_use]
    pub fn entry(&self, entry: u16) -> [u16; 4] {
        match Self::slot(entry) {
            Some(s) => [
                self.words[s * 4],
                self.words[s * 4 + 1],
                self.words[s * 4 + 2],
                self.words[s * 4 + 3],
            ],
            None => HIDDEN,
        }
    }

    /// Set one entry; whether it changed. Sparse by construction: an unchanged entry is not a change,
    /// so a still frame publishes nothing.
    pub fn set(&mut self, entry: u16, attrs: [u16; 4]) -> bool {
        let Some(s) = Self::slot(entry) else {
            return false;
        };
        let at = &mut self.words[s * 4..s * 4 + 4];
        if at == attrs {
            return false;
        }
        at.copy_from_slice(&attrs);
        true
    }

    /// Route a batch: entries into the shadow, covered rows dropped, and everything else handed to
    /// `bg` (the foreground map), in order.
    pub fn apply(&mut self, writes: &Writes, mut bg: impl FnMut(&Write)) -> Applied {
        let mut applied = Applied::default();
        for w in writes.as_slice() {
            match route(w) {
                Route::Entry { entry, attrs } => {
                    if self.set(entry, attrs) {
                        applied.entries += 1;
                    }
                }
                Route::Covered => applied.covered += 1,
                Route::Bg => {
                    bg(w);
                    applied.bg += 1;
                }
            }
        }
        applied
    }

    /// The attribute words, in OAM order from `OBJ_ENTRY_FIRST`.
    #[must_use]
    pub const fn words(&self) -> &[u16; WORDS] {
        &self.words
    }

    /// How many entries are drawing something.
    #[must_use]
    pub fn shown(&self) -> usize {
        (0..ENTRIES)
            .filter(|&s| self.words[s * 4] & (0b11 << 8) != ATTR0_HIDDEN)
            .count()
    }
}

impl Default for ObjShadow {
    fn default() -> Self {
        Self::new()
    }
}

/// The OBJ tile block, as `(first OBJ tile, the source words)`, in the order the plan placed them:
/// the glyph atlas, the item drawings, the bar patterns. Each is a **verbatim** run of a table that
/// already exists (ruling 4b), so this is three slices, not a second copy of any tile.
#[must_use]
pub fn tile_blocks() -> [(u32, &'static [u32]); 3] {
    let icon_first = crate::chrome::FILL_TILES * 8;
    let bar_first = crate::chrome::BAR_FIRST as usize * 8;
    [
        (
            layout::OBJ_GLYPH_BASE,
            &crate::glyphs::GLYPHS[..layout::OBJ_GLYPH_TILES as usize * 8],
        ),
        (
            layout::OBJ_ICON_BASE,
            &crate::chrome::CHROME_WORDS
                [icon_first..icon_first + layout::OBJ_ICON_TILES as usize * 8],
        ),
        (
            layout::OBJ_BAR_BASE,
            &crate::chrome::CHROME_WORDS[bar_first..bar_first + layout::OBJ_BAR_TILES as usize * 8],
        ),
    ]
}

/// One OBJ tile's words, as `tile_blocks` placed them, or `None` outside the chrome's blocks.
#[must_use]
pub fn obj_tile_words(tile: u16) -> Option<&'static [u32]> {
    let tile = u32::from(tile);
    for (base, words) in tile_blocks() {
        let tiles = (words.len() / 8) as u32;
        if tile >= base && tile < base + tiles {
            let at = ((tile - base) * 8) as usize;
            return Some(&words[at..at + 8]);
        }
    }
    None
}

const _: () = assert!(
    layout::OBJ_ENTRY_LIMIT - layout::OBJ_ENTRY_FIRST == layout::OBJ_CHROME_ENTRIES,
    "the chrome's OAM range is not the derived entry term"
);
const _: () = assert!(
    BYTES % 4 == 0,
    "the shadow must be a whole number of 32-bit words for DMA3"
);

#[cfg(target_arch = "arm")]
pub mod arm {
    //! The ARM half: the shadow, the boot upload, and the three hooks.
    //!
    //! - [`apply`], from the main loop: route a batch into the shadow and mark it dirty. No critical
    //!   section: the `BUSY` flag brackets the writes instead, so the audio interrupt is never masked
    //!   for a chrome update.
    //! - [`present`], from the vblank handler: if the shadow is dirty and nobody is writing it, copy
    //!   the range with one DMA3 transfer. If the main loop is inside a write (`BUSY`), or DMA3 is
    //!   already enabled, the present waits one vblank and counts a **deferral** (ruling 2) — it never
    //!   spins, because the handler shares a priority with the audio IRQ (§4.5).
    //! - [`republish`], right after agb's commit, which disables every slot it did not write: copy the
    //!   range again inside the same VBlank.
    //!
    //! A DMA3 started with "immediate" timing holds the bus until it finishes, so the CPU cannot run
    //! a shadow write while its own copy is in flight; the flags cover the other order (a vblank landing
    //! between two writes of one batch), which would otherwise present a half-updated title.

    use super::{Applied, BYTES, ObjShadow, Writes, tile_blocks};
    use crate::layout;
    use crate::surface::Write;

    const OAM: usize = 0x0700_0000;
    const OBJ_VRAM: usize = 0x0601_0000;
    const OBJ_PALETTE: usize = 0x0500_0200;
    const REG_DMA3_SOURCE: usize = 0x0400_00D4;
    const REG_DMA3_DEST: usize = 0x0400_00D8;
    const REG_DMA3_COUNT: usize = 0x0400_00DC;
    const REG_DMA3_CONTROL: usize = 0x0400_00DE;
    /// enable | 32-bit units | immediate timing; source and destination increment.
    const DMA3_GO: u16 = 0x8000 | (1 << 10);

    /// The range shadow. `.data` in EWRAM (its initial value is "every entry hidden", not zero) —
    /// ruling 3: nothing in this change belongs in IWRAM until an A/B says so. The `obj-shadow-iwram`
    /// measurement arm places it in `.iwram` for that A/B and is never a product image.
    #[cfg_attr(feature = "obj-shadow-iwram", unsafe(link_section = ".iwram"))]
    static mut SHADOW: ObjShadow = ObjShadow::new();

    /// Where the shadow was placed, for the `obj:` row: an A/B log has to say which arm it is.
    pub const SHADOW_REGION: &str = if cfg!(feature = "obj-shadow-iwram") {
        "iwram"
    } else {
        "ewram"
    };

    const ACTIVE: u32 = 1;
    const DIRTY: u32 = 2;
    const BUSY: u32 = 4;
    /// The handshake: one word, written by both sides with single aligned stores.
    static mut FLAGS: u32 = 0;

    /// The counters the `obj:` present row prints.
    #[derive(Clone, Copy, Debug, Default)]
    pub struct Stats {
        /// Presents the vblank handler performed.
        pub presents: u32,
        /// Vblanks that found the shadow dirty but could not copy it (a write in progress, or DMA3
        /// busy): each is one vblank of latency, never a torn entry.
        pub deferred: u32,
        /// Re-publishes after a `commit`.
        pub republishes: u32,
        /// Batches `apply` routed that changed at least one entry.
        pub batches: u32,
        /// Entries changed, over the run.
        pub entries: u32,
        /// The most entries one batch changed.
        pub max_entries: u32,
        /// Writes the OBJ path left on the foreground BG (0 on the product variant).
        pub bg: u32,
    }

    static mut STATS: Stats = Stats {
        presents: 0,
        deferred: 0,
        republishes: 0,
        batches: 0,
        entries: 0,
        max_entries: 0,
        bg: 0,
    };

    fn flags() -> u32 {
        // SAFETY: an aligned 32-bit load, atomic on ARM7TDMI.
        unsafe { core::ptr::read_volatile(core::ptr::addr_of!(FLAGS)) }
    }

    fn set_flags(value: u32) {
        // SAFETY: an aligned 32-bit store, atomic on ARM7TDMI. The main loop and the handler never
        // store concurrently on a single core: the handler runs to completion inside the main loop.
        unsafe { core::ptr::write_volatile(core::ptr::addr_of_mut!(FLAGS), value) }
        core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::SeqCst);
    }

    fn io_write16(addr: usize, value: u16) {
        // SAFETY: fixed, aligned I/O addresses on this hardware.
        unsafe { core::ptr::write_volatile(addr as *mut u16, value) }
    }

    fn io_write32(addr: usize, value: u32) {
        // SAFETY: as above.
        unsafe { core::ptr::write_volatile(addr as *mut u32, value) }
    }

    fn dma3_busy() -> bool {
        // SAFETY: a fixed I/O register, read only.
        unsafe { core::ptr::read_volatile(REG_DMA3_CONTROL as *const u16) & 0x8000 != 0 }
    }

    /// Copy the whole range to OAM with one DMA3 transfer: `BYTES / 4` words (108 on the product
    /// variant). Immediate timing holds the bus for the transfer, so it returns with the copy done.
    fn copy_range() {
        let src = core::ptr::addr_of!(SHADOW) as u32;
        io_write16(REG_DMA3_CONTROL, 0);
        io_write32(REG_DMA3_SOURCE, src);
        io_write32(
            REG_DMA3_DEST,
            (OAM + layout::OBJ_ENTRY_FIRST as usize * 8) as u32,
        );
        io_write16(REG_DMA3_COUNT, (BYTES / 4) as u16);
        io_write16(REG_DMA3_CONTROL, DMA3_GO);
        // Immediate DMA stalls the CPU until it is done; the bounded read is a belt for an emulator
        // that models it otherwise, not a wait this path expects to spend.
        let mut spins = 0;
        while dma3_busy() && spins < 64 {
            spins += 1;
        }
    }

    /// Upload the chrome's OBJ tiles and its palette bank, once, at boot (ruling 4b's placement: the
    /// three blocks at the top of OBJ tile memory, the bank at the top of OBJ palette memory, both out
    /// of agb's allocators' reach), and start presenting.
    pub fn load() {
        for (base, words) in tile_blocks() {
            let dst = OBJ_VRAM + base as usize * 32;
            for (i, word) in words.iter().enumerate() {
                io_write32(dst + i * 4, *word);
            }
        }
        let bank = OBJ_PALETTE + usize::from(crate::surface::obj_palette_bank()) * 32;
        for (i, colour) in layout::CHROME_PALETTE.iter().enumerate() {
            io_write16(bank + i * 2, *colour);
        }
        set_flags(ACTIVE | DIRTY);
    }

    /// Route a batch into the shadow (the main loop's only write path); `bg` receives what the OBJ
    /// path does not take.
    pub fn apply(writes: &Writes, bg: impl FnMut(&Write)) -> Applied {
        let before = flags();
        set_flags(before | BUSY);
        // SAFETY: the main loop is the only writer, and `BUSY` keeps the handler's copy out while it
        // writes; the handler only reads.
        let applied = unsafe { (*core::ptr::addr_of_mut!(SHADOW)).apply(writes, bg) };
        // DIRTY before BUSY clears: a vblank between the two stores defers rather than missing it.
        let dirty = if applied.entries != 0 { DIRTY } else { 0 };
        set_flags(flags() | dirty);
        set_flags(flags() & !BUSY);
        // SAFETY: main-loop-owned counters.
        unsafe {
            let s = &mut *core::ptr::addr_of_mut!(STATS);
            if applied.entries != 0 {
                s.batches = s.batches.saturating_add(1);
                s.entries = s.entries.saturating_add(applied.entries as u32);
                s.max_entries = s.max_entries.max(applied.entries as u32);
            }
            s.bg = s.bg.saturating_add(applied.bg as u32);
        }
        applied
    }

    /// The vblank half: copy the range if it changed and nothing is writing it. Waits on nothing.
    /// Returns whether it copied, so the handler can time the copies it made and nothing else.
    pub fn present() -> bool {
        let f = flags();
        if f & ACTIVE == 0 || f & DIRTY == 0 {
            return false;
        }
        // SAFETY: handler-owned counters (`deferred`, `presents`); the main loop reads them only
        // after `stop`.
        let s = unsafe { &mut *core::ptr::addr_of_mut!(STATS) };
        if f & BUSY != 0 || dma3_busy() {
            s.deferred = s.deferred.saturating_add(1);
            return false;
        }
        copy_range();
        set_flags(f & !DIRTY);
        s.presents = s.presents.saturating_add(1);
        true
    }

    /// The post-commit half: agb's commit has just disabled every slot it did not write, so put the
    /// range back inside the same VBlank.
    pub fn republish() {
        let f = flags();
        if f & ACTIVE == 0 {
            return;
        }
        set_flags(f | BUSY);
        copy_range();
        // The copy carried every pending change, so a deferred present has nothing left to do.
        set_flags(flags() & !(BUSY | DIRTY));
        // SAFETY: main-loop-owned counter.
        unsafe {
            let s = &mut *core::ptr::addr_of_mut!(STATS);
            s.republishes = s.republishes.saturating_add(1);
        }
    }

    /// Stop presenting and take the range down, before a takeover owns the screen. Returns the run's
    /// counters. Idempotent.
    pub fn stop() -> Stats {
        set_flags(0);
        let mut slot = layout::OBJ_ENTRY_FIRST as usize;
        while slot < layout::OBJ_ENTRY_LIMIT as usize {
            io_write16(OAM + slot * 8, super::ATTR0_HIDDEN);
            slot += 1;
        }
        // SAFETY: the handler no longer writes (ACTIVE is clear), so this is the only access.
        unsafe { *core::ptr::addr_of!(STATS) }
    }

    /// The entries currently drawing something, for the `obj:` row.
    pub fn shown() -> usize {
        // SAFETY: a read of main-loop-owned data from the main loop.
        unsafe { (*core::ptr::addr_of!(SHADOW)).shown() }
    }
}
