//! The one surface (§5.2): the band stack, the composite, element-addressed redraw, and the scene
//! slot a `blank` region gets.
//!
//! **One surface, one flow, and the rectangle is the enforcement** (§5.0). A scene is one function
//! receiving a `Region` and nothing else — it cannot draw over the chrome or repaint the title band,
//! because it was never given those cells. This module owns the cells; a scene owns its rectangle.
//! That is the whole abstraction, and it is why there is no runtime geometry here: every coordinate
//! comes from the generated `layout.rs`.
//!
//! **Nothing in 2a repaints on a timer** (§5.2's cadence rule, added 2026-11-20). The cadences this
//! module implements are exactly the declared ones: the title on a track change, the clock when a
//! displayed second changes, the bar when a cell changes, the control icons never (authored art in
//! fixed slots). A frame that changed nothing writes nothing and commits nothing — not an
//! optimisation but §5.1's rule 2 ("partial map rewrites, changed cells only") read literally, and
//! the reason R1b's measured failure (a full-row 1 Hz redraw reaching a DMA's grace window, 104 late
//! of 16,553 periods) cannot recur here.
//!
//! **Why three layers, and what each one owns.** The display is a background for the chrome/title
//! art, a background for the scene region, and a foreground for everything drawn *over* that art
//! (the glyphs, the control drawings, and the bar). They are separate `RegularBackground`s because
//! a transparent pixel reveals the layer below: glyph and icon tiles are mostly transparent, so
//! keeping them on the same background as the band fill would punch backdrop-coloured holes in the
//! art instead of letting it show through. BG0 is the art background, BG1 the scene region, BG2 the
//! foreground — §5.1's own BG0/BG1/BG2 allocation, with the controls treated as foreground art
//! rather than as part of the fill they sit on.
//!
//! **"Changed cells only" is a statement about the plan, not about the VRAM copy.** The write list is
//! element-addressed and agb's `set_tile` is called only for cells whose tile, bank or tileset
//! changed. agb 0.25 has no partial-map commit: `RegularBackground::show` includes a background's
//! map only when `Tiles::is_dirty` says it changed, but a dirty map is then copied **whole**
//! (2,048 B) by `frame.commit()`; a clean background costs no map copy. So a clock tick pays one
//! dirty foreground screenblock (2 KB), a title/bar or scene change pays its own, and a still frame
//! pays none. At 2a's cadence (clock 1 Hz, title/bar on events) that is bounded, and AP-3b (the
//! per-element legs) and AP-3c (the presentation path, which owns the dirty-screenblock cost) are
//! where it is priced. The phrase must not be reread later as "only changed cells reach
//! VRAM": a changed cell costs its background's whole map, and no agb API on this path makes it
//! smaller.
//!
//! ## The chrome's hot elements: what an update costs, and where OBJ changes the answer
//!
//! **Since `CHROME-OBJ` landed (§11 note (5), ladder step (b)) these cells are OBJ, not BG2.** The diff
//! below is unchanged — it still emits one [`Write`] per changed cell — and [`crate::chrome_obj`] routes
//! each write to the OAM entry the derived plan gives its cell; the vblank handler presents the range
//! with one DMA3, so a chrome-only pass takes no `commit` and no VBlank wait. The cell counts in the
//! table are therefore the entries an update touches (a two-row glyph column is one 8×16 object, so a
//! text update touches half the cells it writes). What the next two paragraphs say about the map's
//! whole-screenblock copy and `commit`'s wait is the cost this module **no longer pays for the chrome**;
//! it is still what a scene paint pays, and it is kept as the reason the split was made.
//!
//! Five chrome elements move while audio is playing, and every one of them lived on the **foreground**
//! background (BG2) until `CHROME-OBJ`: the clock when a displayed second changes, the state word on a transport event,
//! the bar when a §6 cell advances, the title on a track change, and the `start` slot's play/pause
//! drawing on a pause/resume (one cell, and only when the transport really changed state). The other
//! four control drawings move once, at boot, and never again. What each costs *per update*, as the
//! cells the diff emits — every figure below is the declared box in `layout::ELEMENTS` and
//! `draw_text`'s per-cell diff, not an estimate:
//!
//! | element | declared box | cells one update writes |
//! |---|---|---|
//! | clock | 12 × 2 | the digits whose glyph differs — one most seconds, two to four across a carry; the `/total` half is static within a track |
//! | state word | 9 × 2 | every column whose glyph differs — `PLAYING`→`PAUSED` is most of them (debug chrome, feature `state-word`; drawn nowhere when it is off) |
//! | bar | 10 × 1 | the one column the fill boundary sits in — §6's grid is `BAR_CELLS = 80` at `BAR_CELL_PX = 1`, so one cell moves it one pixel |
//! | title | 20 × 2 | the columns whose glyph differs, plus the elision marker and the padding cells a shorter line frees |
//! | start icon | 1 × 1 | one cell, on a transport state change — `chrome::transport_icon` names the tile and the diff skips it when it is already there |
//!
//! The title row is absent on a variant that declares no title (`TITLE` is `Option`), and the four
//! boot-painted icons are not in this table because they never appear in an update batch.
//!
//! **What those cell counts do not decide.** There is no partial-map commit, so one changed cell and
//! forty changed cells cost the *same* `commit`: the foreground's whole 2,048 B map cloned into the
//! frame and copied again into VRAM (`regular_background.rs:401-416` → `tiled.rs:410`), while the two
//! untouched backgrounds cost nothing. The BG path's cost is therefore **quantised by background, not
//! by cell**. That quantisation is the whole of §5.7's chrome-OBJ argument as a storage question: an
//! OAM shadow write is 8 B for the one sprite that moved, and the frame's OAM DMA is a fixed 1 KiB
//! whether one sprite moved or fifty. BG wins when many cells move together or when the layer is
//! static (the art and the region are BG today and stay BG); the item icons are BG today and go with
//! the chrome's OBJ hot set once `CHROME-OBJ` lands (§11's note (5)); OBJ wins when a
//! *few* cells move *often*, which is exactly the clock-digit and bar-boundary case above.
//!
//! **And the axis that actually bites is not storage.** `Painted::commit` is a rendezvous with the
//! display before it is a memory copy: agb waits for a VBlank *first* (`display/mod.rs:314-337`), and
//! that wait is a BIOS halt whose length the screen's cadence sets, not the audio's. Moving the chrome
//! to sprites does not remove it — `oam_frame.commit()` runs inside the same call, after the wait
//! (`object/unmanaged/object.rs:48-66`). So a frequently updated chrome is an argument for
//! VBlank-driven presentation **first**, and for OBJ only because OBJ is the renderer that makes that
//! presentation easy: a shadow to write, a DMA to start, no map to invalidate. §5.7 keeps the two
//! axes separate because the shipped answer is "BG, and spaced so the wait is not taken", and the ruled
//! OBJ answer is "either renderer, presented from VBlank" — two different questions that one sentence about
//! "OBJ vs BG" would have blurred.
//!
//! ## Two halves, and the reason for the split
//!
//! The *decision* half is platform-free: which cells should hold which tiles, and which of those
//! differ from what is on the map. It produces a list of [`Write`]s, so the host gate can assert a
//! track change's cost in cells rather than in prose. The *applying* half is
//! `#[cfg(target_arch = "arm")]`: three agb `RegularBackground`s and one commit. This is `keys.rs`'s
//! arrangement and `text.rs`'s, for the same reason: the checks that matter are on the host.
//!
//! ## One glyph per cell, and the bound that makes it sound
//!
//! Text is drawn from §5.5a's static atlas at **one glyph per 8 px cell** — `tile_for(c, row)` at
//! column `col + i`. That is the addressing the pool audit assumes (§5.1's "one allocation per
//! character cell"), the addressing §10.2's write costs are priced at ("20 columns × 2 tile rows =
//! ≤40 tiles"), and the reason a repeated letter is one tile. It is *not* proportional placement,
//! which would need per-pixel compositing into dynamic tiles and would give up both the dedupe and
//! the static atlas.
//!
//! That choice has a precondition worth stating as a check rather than as a belief: **it is sound
//! only while every advance in the face is ≤ one cell.** With advances ≤ 8 px the advance sum of a
//! line never exceeds its cell span, so cutting a line at a cell boundary is the stricter of §5.5's
//! two bounds (a drawn line must satisfy both `measure` and `tilemap_px`). §5.5a's generalization
//! note records the case where that stops holding — a face with generous sidebearings, where the
//! atlas still builds and `measure` exceeds `tilemap_px` — and [`FACES_FIT_A_CELL`] turns that
//! from a silent mis-draw into a build failure on **every face a declared text element actually
//! names**, not just the first face in the generated table. When a future face trips it the fix is
//! that note's refusal, not a second renderer here.
//!
//! ## What 2a draws, and what it deliberately does not
//!
//! Chrome band (clock, the debug key-labels word, five slots' authored control drawings — the
//! `start` one showing the play/pause pair), title band (the elided title
//! line and §6's progress bar), and the scene region filled flat by the `blank` scene. **No album
//! art, no track list, no title card, no viz** — those are 2b's and 4's (§11's 2a row), and the scene
//! registry here has exactly one entry.

use crate::chrome;
use crate::geometry;
use crate::glyphs;
use crate::layout;
use crate::nodiv;

/// The most cells a single-line text element can hold. The largest declared line is the title's
/// 20×2 = 40; the bound leaves headroom for a clock or label box. A multi-row text window (the
/// `LIST` pane's, 30×16) is
/// not a line and is not drawn through [`draw_text`], which addresses one line box at a time.
pub const MAX_CELLS: usize = 60;

/// The most characters a drawn line can hold: the widest declared text element, in cells.
pub const MAX_LINE: usize = layout::SCREEN_COLS as usize;

/// The most **scene** cells one main-loop pass may apply while it also carries a producer frame
/// (ALBUM-UI.md §9.2, ALBUM-PLAYER.md §10.6) — the paint budget's *N*.
///
/// Derived, not chosen, from the same measured terms the steady pass bound is built from; the
/// arithmetic is §10.6's and is reproduced here so the number cannot drift from its reason:
///
/// ```text
/// steady bound            2,007,360 c  (producer max 1,029,120 + period 573,440 + vblank 280,896)
/// worst steady pass      −1,211,392 c
///                        =  795,968 c of headroom
/// worst commit           −  263,168 c
///                        =  532,800 c for the cells
///                        ÷      917 c per cell (AP-3b, measured)
///                        =      581 cells; rounded **down** to 570
/// ```
///
/// A pass that pushes **no** producer frame paints a whole entry and is not held to this (its pass
/// is bounded by the full steady bound, not by the producer's share + headroom). The constant is
/// platform-free because it is a cost per cell against a measured pass, not a hardware fact; a
/// variant re-derives it from its own three measurements (§10.6). One card entry is two batches of
/// 480 + ≤256 cells, so it fits this budget in two passes when a paint must spread.
pub const PAINT_CELLS_PER_PASS: usize = 570;

/// The scene vocabulary lives in `gba-scene`: a scene crate writes cells into
/// a rectangle and the application owns the backgrounds. Re-exported here so every existing
/// `surface::Writes` / `surface::Source` use-site (and the 2a host legs) is unchanged.
pub use gba_scene::{MAX_WRITES, Rect, Source, Write, Writes};

/// The most 8 px columns a declared bar can span. B's is 10; the bound is generous and asserted.
pub const MAX_BAR_COLS: usize = 16;

const _: () = assert!(
    MAX_WRITES == layout::SCREEN_COLS as usize * layout::SCREEN_ROWS as usize,
    "gba-scene's batch bound and the variant's screen disagree"
);

/// §6's progress cell, in `0..=BAR_CELLS`.
///
/// A distinct type because the painted position it is derived from is **samples**, and the two are
/// both `u32`. Handing a sample count to [`View::bar_cell`] was an early progress-bar bug: a
/// 4.2-million-sample position passed as if it were 0..80 filled every column on the first frame.
/// The only constructors are [`BarCell::new`] for a cell a caller already has (a test, a fixture),
/// [`BarCell::from_samples`], which applies the track's §6 reciprocal, and
/// [`BarCell::from_displayed_second`] — §9.3's cap, and the one the shell publishes. There is
/// deliberately no
/// `From<u32>`: the compiler, not a reader, should have to be convinced a cell is a cell.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default)]
pub struct BarCell(u32);

impl BarCell {
    /// A cell a caller already has, clamped to the declared grid.
    #[must_use]
    pub const fn new(cell: u32) -> Self {
        if cell > layout::BAR_CELLS {
            Self(layout::BAR_CELLS)
        } else {
            Self(cell)
        }
    }

    /// The cell a sample position falls in, through the track's §6 reciprocal (`floor(2^32 ×
    /// BAR_CELLS / n_samples)`). This is the only conversion from samples to a cell.
    #[must_use]
    pub const fn from_samples(pos_in_track: u32, recip: u32) -> Self {
        // `new` clamps: a stale or corrupt reciprocal must not index a bar column that is not
        // declared, and the draw path treats a cell as a position rather than a bound.
        Self::new(nodiv::bar_cell(pos_in_track, recip))
    }

    /// **ALBUM-UI.md §9.3: the cell of the *displayed second*, not of the sample position.** This
    /// is the one the shell publishes; [`BarCell::from_samples`] stays the raw conversion.
    ///
    /// What the bar owes the listener is the song's progression: it follows the position, never runs
    /// ahead of it, and stands at the end of its grid when the track ends. The cap is what keeps that
    /// progress *clock*-paced rather than *content*-paced, and it is a derivation, not a mechanism: no
    /// latch, no timer, no state between passes.
    ///
    /// The bar's own change rate is `BAR_CELLS / length` columns per second — 320 Hz for a
    /// 0.25 s clip, five columns per audio period — and each column was a map write and a present,
    /// which is the mechanism §9.3 bisected a short-track underflow to. Quantizing here rather
    /// than latching in the caller is what makes clause 2 true by construction: a cell can only
    /// change on a pass where the displayed second changed, and that is the pass where a clock
    /// digit changed too, so the bar adds no present of its own. It costs no state and no clock,
    /// and `Paint`'s monotonicity witness stays about the position it is about.
    ///
    /// Two edges, both §9.3's own:
    /// - **a track shorter than a second keeps an empty bar for its whole visit** (clause 4 says
    ///   that is acceptable, and its clock reads `0:00` for the same reason, so the two agree). Filling
    ///   it at its end instead would be a 0→full flip per frame across an album of them — a sub-second
    ///   album has more track changes than it has seconds;
    /// - **a track of a second or more reaches the end of its grid**: at its end the cell is the
    ///   maximum §6's conversion can produce, which is what the uncapped path produced at the same
    ///   position — the reciprocal is a floor, so that is the last cell of the grid (`BAR_CELLS - 1`),
    ///   the fourth of `bar_cell_has_the_four_properties_on_the_baked_reciprocals`. The cap does not
    ///   move that number. It is one boundary event per visit rather than the bar's rate, and the
    ///   ROM's `bar:` ledger counts it as a `fill`, not a `move`, so clause 1's "at most one per
    ///   displayed second" stays a statement about time passing.
    #[must_use]
    pub const fn from_displayed_second(pos_in_track: u32, total_samples: u32, recip: u32) -> Self {
        let rate = geometry::RATE_HZ;
        let quantized = if total_samples >= rate && pos_in_track >= total_samples {
            total_samples
        } else {
            pos_in_track - pos_in_track % rate
        };
        Self::from_samples(quantized, recip)
    }

    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }
}

// ---------------------------------------------------------------------------------------------
// The line: §5.5's one-line elision at the bound a cell-addressed renderer actually has
// ---------------------------------------------------------------------------------------------

/// One drawn line: the characters to draw, and whether a marker follows them.
///
/// A fixed buffer rather than a `&str` because the cut owns its bytes on a ROM with no allocator;
/// [`as_str`](Self::as_str) is the only view a caller needs.
pub struct Line {
    buf: [u8; MAX_LINE],
    len: usize,
    cut: bool,
}

impl Line {
    #[must_use]
    pub const fn empty() -> Self {
        Self {
            buf: [0; MAX_LINE],
            len: 0,
            cut: false,
        }
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        // Only ASCII is ever written: `line_for` stops at the first non-ASCII byte rather than
        // slicing a multi-byte character in half.
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }

    /// Whether the marker was added, i.e. whether the input was longer than the box holds.
    #[must_use]
    pub fn cut(&self) -> bool {
        self.cut
    }

    #[must_use]
    pub fn chars(&self) -> usize {
        self.len
    }
}

/// The marker §5.5a chose: three ASCII periods. Re-exported rather than re-typed, so the drawn
/// marker and the measured one are one string.
pub const ELLIPSIS: &str = glyphs::ELLIPSIS;

/// Cut `text` to `cols` cells, adding §5.5's marker when it does not fit.
///
/// **This is the drawing rule, and it is a cell rule.** A cell-addressed renderer's real bound is
/// "characters ≤ cells", which for a face whose advances are ≤ 8 px is *stricter* than §5.5's
/// advance-sum bound — see the module docs and [`FACES_FIT_A_CELL`]. The bake's verdict
/// (`glyphs::elide`, advance-based) decides whether an album's wording is a note, and it is never
/// stricter than this; `tests/album_surface_host.rs` pins that relationship on the shipped face, so
/// the two rules cannot drift into disagreeing about a drawn line.
///
/// A box of fewer cells than the marker holds nothing, which is the state §9.0's `title-fit` refuses
/// at bake time. A shipped variant can never ask for it: the atlas module's suite asserts no declared
/// text box is narrower than the marker.
#[must_use]
pub fn line_for(text: &str, cols: usize) -> Line {
    let mut line = Line::empty();
    let mut count = 0usize;
    let mut whole = true;
    for ch in text.chars() {
        if !ch.is_ascii() {
            // The fold is upstream (§5.5); a multi-byte character in a byte buffer would draw half
            // of itself, which is worse than drawing none of it.
            whole = false;
            break;
        }
        if count >= cols || count >= MAX_LINE {
            whole = false;
            break;
        }
        line.buf[count] = ch as u8;
        count += 1;
    }
    if whole {
        line.len = count;
        return line;
    }
    if cols < ELLIPSIS.len() {
        return Line::empty();
    }
    let keep = cols.min(MAX_LINE) - ELLIPSIS.len();
    line.buf[keep..keep + ELLIPSIS.len()].copy_from_slice(ELLIPSIS.as_bytes());
    line.len = keep + ELLIPSIS.len();
    line.cut = true;
    line
}

// ---------------------------------------------------------------------------------------------
// Element lookup: by identity string, at compile time
// ---------------------------------------------------------------------------------------------

/// Byte-wise string comparison, for `const` contexts (`PartialEq` is not const on this toolchain;
/// the shape `glyphs.rs` and `chrome.rs` carry for the same reason).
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

/// The index of the declared element with id `id`, at compile time, if the variant declares it.
///
/// Variant A declares no title line (§5.0's A row: its title band is art/bar only), so the lookup is
/// optional and [`TITLE`] is the one element a variant may omit. The required elements keep
/// [`element_index`], whose missing id is a compile error: §5.3 keys things by identity, so a spec
/// that renames `clock` should fail the build rather than draw the clock into whatever element
/// happens to sit at index 3 (the drift D9 is about).
const fn element_index_opt(id: &str) -> Option<usize> {
    let mut i = 0;
    while i < layout::ELEMENTS.len() {
        if streq(layout::ELEMENTS[i].id, id) {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// The index of a declared element a variant must carry.
const fn element_index(id: &str) -> usize {
    match element_index_opt(id) {
        Some(index) => index,
        None => panic!("this variant declares no element with this id"),
    }
}

/// The chrome band's clock: `elapsed / total` (§5.5, A6).
pub const CLOCK: usize = element_index("clock");
/// The word beside the control icons: the transport state as text — **debug chrome**, not the
/// product's state signal (§5.3, ruled 2026-11-27). It is drawn only under the crate feature
/// `state-word`; the product's indication is the `start` slot's play/pause drawing, and the word is
/// what names the transient states until the flip ruling answers for them.
pub const KEYLABELS: usize = element_index("keylabels");
/// The title line in the title band: one line, elided, never wrapped (§5.5). `None` on variant A,
/// whose 1-row title band deliberately carries no text line.
pub const TITLE: Option<usize> = element_index_opt("title_text");
/// §6's progress bar, in the title band's lower row.
pub const BAR: usize = element_index("bar");
/// The authored control art's element; the five slots sit inside it (§5.3), and one of them
/// (`start`) shows a play/pause drawing chosen at run time.
pub const KEYART: usize = element_index("keyart");

/// The title card's spans and picture. `Option`, like [`TITLE`], because a
/// variant that declares no card (the 8 px instrument, §5.0's A) must still compile —
/// and then the card scene is not in [`SceneId::IMPLEMENTED`].
pub const CARD_TITLE: Option<usize> = element_index_opt("card_title");
pub const CARD_ARTIST: Option<usize> = element_index_opt("card_artist");
pub const CARD_YEAR: Option<usize> = element_index_opt("card_year");
pub const CARD_COUNTS: Option<usize> = element_index_opt("card_counts");
pub const CARD_ART: Option<usize> = element_index_opt("card_art");

/// The boot screen's spans (`BOOT`, ALBUM-UI.md §7.1/§6.2).
///
/// The spec declares the boot screen's boxes **under `scene = "boot"`** rather than letting it draw
/// `title_card`'s, so “what the boot screen shows” is a fact about the spec, not about which element
/// ids the card painter happens to use. The geometry is the card's; the one extra span is the prompt.
/// The 8 px instrument (variant A) declares none — its boot screen is the page and the chrome, which is
/// that row's declared behaviour — so every lookup is optional and the same whole-or-none rule as the
/// card's applies.
pub const BOOT_TITLE: Option<usize> = element_index_opt("boot_title");
pub const BOOT_ARTIST: Option<usize> = element_index_opt("boot_artist");
pub const BOOT_YEAR: Option<usize> = element_index_opt("boot_year");
pub const BOOT_COUNTS: Option<usize> = element_index_opt("boot_counts");
pub const BOOT_ART: Option<usize> = element_index_opt("boot_art");
/// The `PRESS START` prompt: the boot screen's one visible act, and the only span a card has no
/// counterpart for.
pub const BOOT_PROMPT: Option<usize> = element_index_opt("boot_prompt");

/// The prompt's text. Declared here rather than in the spec's `text` key because it is drawn by
/// `paint_boot` from a constant: the spec's span declares its box, and the word in it is this screen's
/// one message.
pub const BOOT_PROMPT_TEXT: &str = "PRESS START";

/// The five spans a card-shaped screen draws into: `title_card`'s own ids, or the boot screen's.
///
/// A parameter rather than a second copy of the painter: the two screens show the same four strings and
/// the same picture, and the difference between them is *which declared boxes they name* — a fact the
/// spec owns. Keeping it a parameter is what lets `BOOT` add a screen without adding a painter.
struct CardSpans {
    title: Option<usize>,
    artist: Option<usize>,
    year: Option<usize>,
    counts: Option<usize>,
    art: Option<usize>,
}

/// The title card's declared spans.
const CARD_SPANS: CardSpans = CardSpans {
    title: CARD_TITLE,
    artist: CARD_ARTIST,
    year: CARD_YEAR,
    counts: CARD_COUNTS,
    art: CARD_ART,
};

/// The boot screen's declared spans (ALBUM-UI.md §7.1).
const BOOT_SPANS: CardSpans = CardSpans {
    title: BOOT_TITLE,
    artist: BOOT_ARTIST,
    year: BOOT_YEAR,
    counts: BOOT_COUNTS,
    art: BOOT_ART,
};

/// §5.2's `list` element — the track window (`LIST`). Every variant this tree ships declares it,
/// because a list scene with no `list` element would have no rectangle to draw in, which the
/// bake's scene derivation refuses.
pub const LIST: usize = element_index("list");

/// How many track rows the list's box holds: its declared `text_rows`, derived from `h / row_px` by
/// the generator (§11's D9), never a constant in this file. It is the window the list scrolls under.
pub const LIST_WINDOW: usize = layout::ELEMENTS[LIST].text_rows as usize;

/// A card is declared whole or not at all: four spans and its picture are one scene, and
/// a variant that declared only some of them would paint a card with a hole in it at
/// run time. The 8 px instrument (A) declares none, which is why these are `Option`s.
const _: () = assert!(
    CARD_TITLE.is_some() == CARD_ARTIST.is_some()
        && CARD_ARTIST.is_some() == CARD_YEAR.is_some()
        && CARD_YEAR.is_some() == CARD_COUNTS.is_some()
        && CARD_COUNTS.is_some() == CARD_ART.is_some(),
    "the title card declares its four spans and its picture together"
);

// …and so does the boot screen: its spans are the card's boxes plus its prompt, and a variant that
// declared two of them would paint a boot screen with a hole in it.
const _: () = assert!(
    BOOT_TITLE.is_some() == BOOT_ARTIST.is_some()
        && BOOT_ARTIST.is_some() == BOOT_YEAR.is_some()
        && BOOT_YEAR.is_some() == BOOT_COUNTS.is_some()
        && BOOT_COUNTS.is_some() == BOOT_ART.is_some()
        && BOOT_COUNTS.is_some() == BOOT_PROMPT.is_some(),
    "the boot screen declares its five spans, its picture and its prompt together"
);

/// The scenes this ROM implements, in the spec's order (§5.2's registry).
///
/// It is a **filtered view** of the generated `layout::SCENES`: the spec declares
/// `boot`, `art`, `list`, `title_card` and `blank`, and this ROM implements all five. A host leg
/// proves every id here exists in `layout::SCENES` and that this relative
/// order is the spec's, so the `L`/`R` cycle is checked against the declaration rather
/// than against a match arm nobody rereads. Scenes land by extending this table, not
/// by rewriting the cycle.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SceneId {
    /// `BOOT`: the unstarted screen — the card's content with a `PRESS START` prompt, the only screen
    /// whose answer to every action but `Start` is no, and the only one the `L`/`R` ring cannot reach
    /// (ALBUM-UI.md §7).
    Boot,
    /// A8: the album's cover in the region (the art leg).
    Art,
    /// A11: the track list (`LIST`) — the one scene with `focus = "items"`.
    List,
    /// A12: the album's title card, with the cover's centre crop when `[art]` exists.
    TitleCard,
    /// `VIZ` (§8): the palette meter. Drawn once; a level is a palette write (`ui/scene/meter.rs`). In the ring
    /// only when the album has `[viz]` data.
    Meter,
    /// 2a's flat region fill — the boot scene under option (c).
    Blank,
}

impl SceneId {
    /// The implemented scenes, in `layout::SCENES` order. `boot` is first because the spec declares it
    /// first, and `list` precedes `title_card` because the spec declares it first; the order is the
    /// registry's, not this file's taste. Being listed here means **this firmware can paint it**; being
    /// in the `L`/`R` ring is the separate declared fact [`cycles`](Self::cycles) answers.
    pub const IMPLEMENTED: [SceneId; 6] = [
        SceneId::Boot,
        SceneId::Art,
        SceneId::List,
        SceneId::TitleCard,
        SceneId::Meter,
        SceneId::Blank,
    ];

    /// The spec's name for this scene, as `layout::SCENES[].id` spells it.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            SceneId::Boot => "boot",
            SceneId::Art => "art",
            SceneId::List => "list",
            SceneId::TitleCard => "title_card",
            SceneId::Meter => "meter",
            SceneId::Blank => "blank",
        }
    }

    /// Whether the spec puts this scene in the `L`/`R` cycle: its declared `cycle` flag (`BOOT`,
    /// U15/§6.2). `boot` declares `cycle = false` — the screen is entered by the shell before the
    /// transport exists and left by `Start`, and a ring that could walk *into* it would leave the
    /// listener on a screen no key answers. Read from `layout::SCENES`, so a spec that flipped the
    /// flag changes what `L`/`R` do rather than needing this file edited (D9).
    ///
    /// A scene with no declaration is not in the registry at all — the pack gates' agreement leg
    /// refuses that — so the fallback is `true`: an unregistered scene stays where the walk found it
    /// rather than silently removing a step from the ring.
    ///
    /// The meter is also out of the ring when the album has no `[viz]` data: a meter with nothing to
    /// read would be a dead screen (`VIZ`, ALBUM-PLAYER.md §8).
    #[must_use]
    pub const fn cycles(self) -> bool {
        if matches!(self, SceneId::Meter) && !crate::viz::ENABLED {
            return false;
        }
        let mut i = 0;
        while i < layout::SCENES.len() {
            if streq(layout::SCENES[i].id, self.id()) {
                return layout::SCENES[i].cycle;
            }
            i += 1;
        }
        true
    }

    /// The next scene in the ring — the `L`/`R` cycle (R2), one press per step, **skipping every
    /// scene the spec keeps out of the ring** ([`cycles`](Self::cycles)).
    #[must_use]
    pub const fn next(self) -> SceneId {
        self.step(true)
    }

    /// The previous scene in the ring — ALBUM-UI.md §1.5's `L`. Derived from [`Self::next`]'s walk
    /// through [`Self::IMPLEMENTED`] rather than written as a second `match`, so extending the
    /// registry cannot leave the two directions disagreeing.
    #[must_use]
    pub const fn prev(self) -> SceneId {
        self.step(false)
    }

    /// Walk [`IMPLEMENTED`] in registry order from `self`, `forward` or back, and answer with the next
    /// scene the ring admits. Going a full turn without finding one means the scene is the ring's only
    /// member: answer with itself, which is a key that does nothing rather than a key that leaves the
    /// screen in an undefined state.
    #[must_use]
    const fn step(self, forward: bool) -> SceneId {
        let list = Self::IMPLEMENTED;
        let n = list.len();
        let mut i = 0;
        while i < n {
            if same_scene(list[i], self) {
                let mut k = 1;
                while k <= n {
                    let cand = if forward {
                        list[(i + k) % n]
                    } else {
                        list[(i + n - k) % n]
                    };
                    if cand.cycles() {
                        return cand;
                    }
                    k += 1;
                }
                return self;
            }
            i += 1;
        }
        // Not in the runtime's list: the pack gates refuse that pairing; stay put.
        self
    }
}

/// Whether two ids name the same scene, at compile time (a derived `PartialEq` is not `const`).
const fn same_scene(a: SceneId, b: SceneId) -> bool {
    matches!(
        (a, b),
        (SceneId::Boot, SceneId::Boot)
            | (SceneId::Art, SceneId::Art)
            | (SceneId::List, SceneId::List)
            | (SceneId::TitleCard, SceneId::TitleCard)
            | (SceneId::Meter, SceneId::Meter)
            | (SceneId::Blank, SceneId::Blank)
    )
}

const _: () = assert!(
    layout::ELEMENTS[CLOCK].w / chrome::TILE_PX == 12,
    "the clock's box is not 12 cells: the `M:SS/M:SS` line assumes it"
);
const _: () = assert!(
    layout::ELEMENTS[BAR].w % chrome::TILE_PX == 0
        && (layout::ELEMENTS[BAR].w / chrome::TILE_PX) as usize <= MAX_BAR_COLS,
    "the bar's box is not a whole number of cells, or is wider than the declared bound"
);
/// Whether every declared chrome item names the element this module draws icons in.
const fn items_share_keyart() -> bool {
    let mut i = 0;
    while i < layout::ITEM_SLOTS.len() {
        if !streq(layout::ITEM_SLOTS[i].element, "keyart") {
            return false;
        }
        i += 1;
    }
    true
}
const _: () = assert!(
    items_share_keyart(),
    "a chrome item does not sit in the element this module draws icons in"
);

// ---------------------------------------------------------------------------------------------
// The precondition of one-glyph-per-cell, as a compile-time fact
// ---------------------------------------------------------------------------------------------

/// Whether every face a declared text element actually names has advances that fit in one cell —
/// the premise the module docs state.
///
/// `max_advance_permyriad` is ten-thousandths of a pixel, generated from the same `hmtx` read the
/// atlas packs from, so this is the face's own number rather than a copy of one. It walks the
/// elements rather than checking `FACES[0]`: the face order is the spec's declaration order, not a
/// promise that index 0 is the face the text draws in, and a variant whose first face is not its
/// text face would otherwise pass a check about the wrong file.
const fn faces_fit_a_cell() -> bool {
    let mut element = 0;
    while element < layout::ELEMENTS.len() {
        let e = &layout::ELEMENTS[element];
        if streq(e.kind, "text") {
            let mut face = 0;
            let mut found = false;
            while face < layout::FACES.len() {
                if streq(layout::FACES[face].id, e.face) {
                    found = true;
                    if layout::FACES[face].max_advance_permyriad > chrome::TILE_PX * 10_000 {
                        return false;
                    }
                }
                face += 1;
            }
            if !found {
                return false;
            }
        }
        element += 1;
    }
    true
}
const FACES_FIT_A_CELL: bool = faces_fit_a_cell();
const _: () = assert!(
    FACES_FIT_A_CELL,
    "a declared text element's face advances more than one 8 px cell per glyph: a one-glyph-per-cell drawing would overlap glyphs and clip the line, so the atlas's cell model is not this face's model"
);

/// Whether every single-line text element fits [`MAX_CELLS`]. A multi-row window (`LIST`'s pane) is not
/// drawn by [`draw_text`] and is deliberately exempt.
const fn text_elements_fit_max_cells() -> bool {
    let mut i = 0;
    while i < layout::ELEMENTS.len() {
        let e = &layout::ELEMENTS[i];
        if streq(e.kind, "text") && e.text_rows == 1 && (e.wt * e.ht) as usize > MAX_CELLS {
            return false;
        }
        i += 1;
    }
    true
}
const _: () = assert!(
    text_elements_fit_max_cells(),
    "a single-line text element has more cells than MAX_CELLS can hold"
);

/// The fill tile and palette bank a band's background uses, by the band's declared id.
const fn band_fill(band: &str) -> (u16, u8) {
    if streq(band, "chrome") {
        (chrome::FILL_CHROME, chrome::BANK_CHROME)
    } else if streq(band, "title") {
        (chrome::FILL_TITLE, chrome::BANK_CHROME)
    } else {
        (chrome::FILL_SCENE, chrome::BANK_TEXT)
    }
}

/// The band's first tile row on screen, from the generated band table.
const fn band_row(band: &str) -> u32 {
    let mut i = 0;
    while i < layout::BANDS.len() {
        if streq(layout::BANDS[i].id, band) {
            return layout::BANDS[i].screen_row;
        }
        i += 1;
    }
    panic!("the variant declares no band with this id");
}

/// The scene region's first tile row: 0 for every variant this tree declares, derived rather than
/// assumed.
pub const REGION_ROW: u32 = band_row(layout::REGION.band);

/// The backdrop's map entry at BG3 cell `(x, y)` (§8.1 R3): the baked tile and its flips
/// (`assets::BACKDROP_MAP`, tile in bits 0–9, H flip bit 10, V flip bit 11) inside the region's rows,
/// `None` outside them or in an album without a backdrop. One rule for the ROM's map and the preview.
#[must_use]
pub const fn backdrop_entry(x: u32, y: u32) -> Option<u16> {
    if !crate::viz::BACKDROP || x >= layout::MAP_COLS || y < REGION_ROW {
        return None;
    }
    let row = y - REGION_ROW;
    if row >= crate::assets::BACKDROP_ROWS {
        return None;
    }
    Some(crate::assets::BACKDROP_MAP[(row * layout::MAP_COLS + x) as usize])
}

const _: () = assert!(
    !crate::viz::BACKDROP || crate::assets::BACKDROP_ROWS == layout::REGION.rows,
    "the baked backdrop is not the region's height: the bake refuses this (`viz-backdrop-invalid`)"
);

/// Rows occupied by the always-shown bands below the region, derived from the generated table.
const fn always_band_rows() -> u32 {
    let mut total = 0;
    let mut i = 0;
    while i < layout::BANDS.len() {
        if layout::BANDS[i].always {
            total += layout::BANDS[i].rows;
        }
        i += 1;
    }
    total
}

const _: () = assert!(
    REGION_ROW == 0 && layout::REGION.rows + always_band_rows() == layout::SCREEN_ROWS,
    "the region is not the top of the screen with the always-shown bands beneath it"
);

// ---------------------------------------------------------------------------------------------
// A text row: the generic half of a row-based scene (a list, a table, a credits page)
// ---------------------------------------------------------------------------------------------

/// What a **row mark** means, never what it looks like.
///
/// A row-based view says *which row carries which mark, in which column*; this module decides how a
/// mark is drawn. That indirection is the entire point of the type. The list's cursor and its
/// now-playing marker are two different facts — ALBUM-UI.md §1.6 R6's focus, and D13's "the current
/// track stays visible while the focus is elsewhere" — and today they happen to be drawn the same
/// way, one glyph in one column, because U10's R7 refuses a hue-only difference. No caller knows
/// that: a sprite, a BG-paint, a palette role, or two different glyphs are all changes inside
/// [`TextRow::cell`], and a new kind of indicator is one variant here plus whatever a view asks for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mark {
    /// The row a pane's **focus** is on.
    Focus,
    /// The row that is the **current track**.
    Current,
}

impl Mark {
    /// Every kind of mark a view may place.
    ///
    /// A witness that asks "does any row carry a mark it should not" enumerates this rather than
    /// listing variants, so a new kind of indicator is covered the day it is added.
    pub const ALL: [Mark; 2] = [Mark::Focus, Mark::Current];

    /// The character this mark draws, and the **only** place either character is written — a view asks
    /// for a kind, and a witness asks what a kind looks like. Nothing in either is allowed to say
    /// `b'>'`.
    #[must_use]
    pub const fn byte(self) -> u8 {
        match self {
            Self::Focus => b'>',
            Self::Current => b'*',
        }
    }
}

/// A mark and the column it occupies. A row's marks are a fixed array of these with `None` for "no
/// mark here", so a view never carries a length alongside them.
#[derive(Clone, Copy)]
pub struct MarkAt {
    /// Column from the row's left edge, in cells. **Where** marks go is the view's layout — the
    /// drawer only knows a mark claims a column the text may not.
    pub col: usize,
    /// What the mark means.
    pub mark: Mark,
}

/// One **text line of a declared element**: its box, its backing cell, and [`draw`](Self::draw).
///
/// A `text_rows` element *is* that many of these at the declared pitch — §5.2's `list` row is 8 lines
/// of 16 px in a 240×128 region — and every number in here is that element's, derived at compile time
/// from the generated table. This is the row-based counterpart of [`draw_text_on`]: one write per
/// cell, the same glyph-or-fill rule, and the same column-not-index rule an early
/// hardware run exists to remember. A scene composes rows and calls [`draw`](Self::draw); it does not
/// walk cells.
#[derive(Clone, Copy)]
pub struct TextRow {
    /// First map column of the line.
    x: u32,
    /// First map row of the line.
    y: u32,
    /// Columns the line spans.
    cols: usize,
    /// Map rows one line occupies (`row_px / 8`, so a 16 px line is two).
    rows: usize,
    /// The cell a column nothing drew takes: the element's band fill (§5.2's backing rule).
    fill: u16,
    fill_bank: u8,
}

impl TextRow {
    /// The `line`-th text line of element `element`, from the generated layout and nothing else —
    /// including its backing cell, which is the element's **band** fill because a scene covers the
    /// rectangle it is given.
    #[must_use]
    pub const fn line(element: usize, line: usize) -> Self {
        let e = &layout::ELEMENTS[element];
        let (fill, fill_bank) = band_fill(e.band);
        let rows = (e.row_px / chrome::TILE_PX) as usize;
        Self {
            x: e.xt,
            y: e.yt + line as u32 * (e.row_px / chrome::TILE_PX),
            cols: e.wt as usize,
            rows,
            fill,
            fill_bank,
        }
    }

    /// Draw the whole line: every mark naming this column, otherwise `text` from column `indent`,
    /// otherwise the row's backing cell. **One write per cell**, which is what keeps a window of
    /// `text_rows` lines inside one [`Writes`] batch — see [`text_windows_fit_one_batch`].
    ///
    /// The cut is over the columns the text may actually use: a mark column is not the title's, and
    /// §5.5's elision marker belongs at the end of the text rather than at the end of the row.
    pub fn draw<const N: usize>(
        &self,
        writes: &mut Writes,
        indent: usize,
        text: &str,
        marks: [Option<MarkAt>; N],
    ) {
        let line = line_for(text, self.cols.saturating_sub(indent));
        let bytes = line.as_str().as_bytes();
        let mut col = 0;
        while col < self.cols {
            let mut mark = None;
            let mut at = 0;
            while at < N {
                if let Some(m) = marks[at] {
                    if m.col == col {
                        mark = Some(m.mark);
                    }
                }
                at += 1;
            }
            let byte = match mark {
                Some(m) => Some(m.byte()),
                // A column the marks do not claim and the text has reached: its character, or the
                // fill past the end of the line (`line_for` has already elided it).
                None if col >= indent => bytes.get(col - indent).copied(),
                None => None,
            };
            self.cell(writes, col, byte);
            col += 1;
        }
    }

    /// Both tile rows of one cell: the glyph for `byte`, or this row's backing cell where there is
    /// none — a space, a character the cut does not carry, or a column nothing drew.
    fn cell(&self, writes: &mut Writes, col: usize, byte: Option<u8>) {
        let mut row = 0;
        while row < self.rows {
            let (tile, bank, source) = match byte {
                Some(b) => match glyphs::tile_for(b as char, row) {
                    Some(tile) if tile != glyphs::BLANK_TILE => {
                        (tile, chrome::BANK_TEXT, Source::Glyph)
                    }
                    _ => (self.fill, self.fill_bank, Source::Chrome),
                },
                None => (self.fill, self.fill_bank, Source::Chrome),
            };
            writes.push(Write {
                x: (self.x + col as u32) as u8,
                y: (self.y + row as u32) as u8,
                tile,
                bank,
                source,
            });
            row += 1;
        }
    }
}

/// Whether one repaint of **every** declared text window fits a single [`Writes`] batch. A scene
/// paints its whole rectangle (the element diff is the foreground's rule, not a scene's), so a
/// multi-line element whose rows do not fit would silently drop cells: `Writes::push` reports the
/// overflow, and a list missing its bottom rows is exactly the kind of thing a gate should refuse
/// rather than a thing a person notices on hardware.
const fn text_windows_fit_one_batch() -> bool {
    let mut i = 0;
    while i < layout::ELEMENTS.len() {
        let e = &layout::ELEMENTS[i];
        if streq(e.kind, "text")
            && (e.text_rows * e.wt * (e.row_px / chrome::TILE_PX)) as usize > MAX_WRITES
        {
            return false;
        }
        i += 1;
    }
    true
}
const _: () = assert!(
    text_windows_fit_one_batch(),
    "a declared text window's whole repaint does not fit one Writes batch: the paint would drop cells"
);

// ---------------------------------------------------------------------------------------------
// What a frame should say
// ---------------------------------------------------------------------------------------------

/// Everything a frame's drawing depends on, gathered from the run loop.
pub struct View<'a> {
    /// The current track's title, folded (§5.5). Drawn one line, elided, never wrapped.
    pub title: &'a str,
    /// Samples played in this track's visit.
    pub elapsed_samples: u32,
    /// This track's length in samples.
    pub total_samples: u32,
    /// §6's progress cell, `0..=BAR_CELLS`, from [`BarCell::from_displayed_second`] — the shell's
    /// path, §9.3's cap and then the track's §6 reciprocal — or [`BarCell::from_samples`], for a
    /// fixture that already knows the cell it wants drawn. **Never a sample count**; the type exists
    /// so that mistake cannot compile.
    pub bar_cell: BarCell,
    /// Whether the `start` slot shows the **play triangle** rather than the pause bars — the one bit that
    /// drawing needs (§5.3, ruled 2026-11-27). Named for the drawing, not for a transport state: the rule
    /// is the action a press performs, so it is true for `Paused` and, since `BOOT`, for `Idle` — at the
    /// boot prompt a press *starts* audio (`ALBUM-UI.md` §7.2, "the play/pause icon shows the play
    /// triangle"). The transient states still ask for the pause bars, because a press during them either
    /// pauses or is refused.
    pub shows_play: bool,
    /// The transport state as a word, drawn into `keylabels` **only** under the `state-word`
    /// feature. Carried unconditionally so a caller and the host suite compile the same way in both
    /// builds; with the feature off the drawing ignores it and the cells keep the band fill.
    pub state_word: &'a str,
    /// The chrome item that holds the focus, as an index into [`layout::ITEM_SLOTS`], or `None` for
    /// R8's zero state — no pane has the focus and no indicator is drawn (ALBUM-UI.md §4.2, UI-1b).
    ///
    /// The surface learns **which slot**, never **which pane or why**: §5.2's rule is that
    /// `surface.rs` knows rectangles, cells, tiles and glyphs, and not why an item is focused. A
    /// scene's own indicator therefore stays the scene's (U7's one-indicator-per-pane), and no scene
    /// can be marked focused through this field. An index that names no declared item draws **no**
    /// focus rather than panicking: the shell derives it from the ring, so an out-of-range value is a
    /// shell bug, not a frame the surface should guess at.
    ///
    /// **The shell passes `None` until UI-1d** (ALBUM-UI.md §9), which is what makes UI-1b landable
    /// on its own: the drawing path exists and is gated, and the ROM's appearance does not change.
    pub focus: Option<usize>,
}

/// The cells one text element currently holds, so a frame writes only the cells that changed.
struct Cells {
    cols: usize,
    rows: usize,
    tiles: [u16; MAX_CELLS],
    banks: [u8; MAX_CELLS],
    /// Which tileset each cell names. Compared as part of the diff: a glyph and a band fill can share
    /// an index, and a redraw that changed only the tileset would otherwise be invisible here.
    sources: [Source; MAX_CELLS],
    seeded: bool,
}

impl Cells {
    const fn new() -> Self {
        Self {
            cols: 0,
            rows: 0,
            tiles: [0xFFFF; MAX_CELLS],
            banks: [0; MAX_CELLS],
            sources: [Source::Chrome; MAX_CELLS],
            seeded: false,
        }
    }

    /// Point this element at a declared box and pre-fill it with the band's own tile, which is what
    /// the band fill already wrote there — so the first frame writes only the glyphs.
    fn seed(&mut self, cols: usize, rows: usize, fill: u16, bank: u8) {
        self.cols = cols;
        self.rows = rows;
        for i in 0..cols * rows {
            self.tiles[i] = fill;
            self.banks[i] = bank;
            self.sources[i] = Source::Chrome;
        }
        self.seeded = true;
    }
}

/// The declared items, one drawing each.
const ITEMS: usize = layout::ITEM_SLOTS.len();

/// Push the cells of item `slot`'s box drawing `first` (a drawing's first tile): row-major, top-left
/// first, which is the cell `chrome_obj::route` turns into the item's one object. All or nothing: a
/// batch that cannot take every cell takes none, so the diff never believes a half-drawn item is on
/// the screen. Returns whether the cells went in.
fn push_item(writes: &mut Writes, slot: usize, first: u16) -> bool {
    let s = &layout::ITEM_SLOTS[slot];
    let cells = (s.wt * s.ht) as usize;
    if writes.len() + cells > MAX_WRITES {
        return false;
    }
    let (x0, y0) = (s.px_x / chrome::TILE_PX, s.px_y / chrome::TILE_PX);
    let mut dy = 0;
    while dy < s.ht {
        let mut dx = 0;
        while dx < s.wt {
            writes.push(Write {
                x: (x0 + dx) as u8,
                y: (y0 + dy) as u8,
                tile: chrome::icon_cell_tile(first, dx, dy),
                bank: chrome::BANK_CHROME,
                source: Source::Chrome,
            });
            dx += 1;
        }
        dy += 1;
    }
    true
}

/// The control slot whose drawing is state-dependent (the play/pause pair, §5.3). `Option` because
/// a variant that declares no `start` key still compiles — and then no icon is swapped.
const TRANSPORT_SLOT: Option<usize> = item_index_opt("play_pause");

/// The index of the declared chrome item with id `id`, at compile time, if the variant declares it.
/// The same identity-not-position rule as [`element_index_opt`]: ALBUM-UI.md §1.2 keys items by
/// *action*, so a renamed item fails to be found rather than silently drawing the wrong icon.
const fn item_index_opt(id: &str) -> Option<usize> {
    let mut i = 0;
    while i < layout::ITEM_SLOTS.len() {
        if streq(layout::ITEM_SLOTS[i].id, id) {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// The ring's size in pixels: `focus_ring`'s 16x16 sprite (`obj_focus_tiles = 4`).
const FOCUS_RING_PX: u32 = 16;

/// The screen position of the focus ring for item `slot`: **the item's own box origin**. Since
/// `CHROME-ART-3` an item's box is its 16x16 drawing, the ring is the same size, and every drawing's
/// ink sits inside the ring's clear centre (the layout self-test's `chrome icon` leg), so the ring
/// frames the drawing with no offset (`ALBUM-PLAYER.md` §11 note (5a), step 3). Until then the ring
/// sat 4 px up and left of an 8x8 drawing.
///
/// Platform-free on purpose: the ARM half hands this pair to `Object::set_pos`, and a host leg reads
/// it against the declared slots — so the placement is a rule a test can see, not a number typed into
/// the ROM loop.
#[must_use]
pub const fn focus_sprite_xy(slot: usize) -> (i32, i32) {
    let s = &layout::ITEM_SLOTS[slot];
    (s.px_x as i32, s.px_y as i32)
}

/// Whether the ring is on the screen for every declared item, and is the size of the box it frames.
/// No BG-side refusal can see a sprite, so the check lives here.
const fn focus_sprite_fits() -> bool {
    let mut i = 0;
    while i < layout::ITEM_SLOTS.len() {
        let s = &layout::ITEM_SLOTS[i];
        if s.wt * chrome::TILE_PX != FOCUS_RING_PX || s.ht * chrome::TILE_PX != FOCUS_RING_PX {
            return false;
        }
        if s.px_x + FOCUS_RING_PX > layout::SCREEN_COLS * chrome::TILE_PX
            || s.px_y + FOCUS_RING_PX > layout::SCREEN_ROWS * chrome::TILE_PX
        {
            return false;
        }
        i += 1;
    }
    true
}
const _: () = assert!(
    focus_sprite_fits(),
    "an item's 16x16 focus ring would leave the screen, or is not the size of the item's box"
);

/// The chrome's OBJ presentation contract (§11's note (5), ruling 4b): which OAM entry a cell owns,
/// and which OBJ tile a glyph, an item drawing or a bar pattern is.
///
/// These are the **only** place outside the generated module where an OBJ index is named, and they
/// are one lookup each into the plan `layout.rs` emits — no table is kept here, no index is typed.
/// The plan is derived from the same declared boxes the entry count is derived from, and the
/// generated module asserts that the two agree, so a renderer cannot number its entries in an order
/// the budget was not counted in. One convention to carry when writing the module: the entries are
/// numbered from `OBJ_ENTRY_FIRST`, not from 0 — agb's managed object path owns the slots the focus
/// indicator uses — so an OAM shadow sized `OBJ_CHROME_ENTRIES` is indexed `entry - OBJ_ENTRY_FIRST`, and
/// the writable window ends at `OBJ_ENTRY_LIMIT`.
///
/// `CHROME-OBJ`'s presentation module is the intended consumer. The host legs in
/// `album_surface_host` are what make the mapping total over the declared boxes: on hardware a write
/// past the end of a range shows nothing and says nothing, and "the chrome's chrome disappeared"
/// is not a failure mode a ROM gate would name.

/// The object height the declared pitch implies for object `part` of a glyph row: a row
/// `rows_per_glyph` tile rows tall is `⌈rows/2⌉` objects, each two tile rows tall except a last one
/// of one. That is `_obj_term`'s shape rule read the other way — the same arithmetic, so the entry
/// the plan hands out and the object that gets drawn at it belong to one layout.
#[must_use]
pub const fn obj_object_height_px(rows_per_glyph: u32, part: u32) -> u32 {
    let left = if rows_per_glyph > part * 2 {
        rows_per_glyph - part * 2
    } else {
        0
    };
    let rows = if left >= 2 { 2 } else { left };
    rows * layout::TILE_PX
}

/// The OAM entry cell `(row, column, part)` of element `index` owns, or `None` when that element is
/// outside the chrome's OBJ hot set (every scene element, and an art container like `keyart`) or the
/// cell is outside its box. `index` is one of this module's `element_index` constants — identity,
/// never a position in a table someone reordered.
#[must_use]
pub const fn obj_entry(index: usize, row: u32, column: u32, part: u32) -> Option<u16> {
    let e = &layout::ELEMENTS[index];
    if e.obj_entry_start == layout::OBJ_ENTRY_NONE
        || row >= e.obj_entry_rows
        || column >= e.wt
        || part >= e.obj_entry_per_glyph
    {
        return None;
    }
    Some(
        (e.obj_entry_start + row * e.obj_entry_row_stride + column * e.obj_entry_per_glyph + part)
            as u16,
    )
}

/// The OAM entry item `slot`'s drawing owns. Items take theirs after the elements, in the declared
/// item order — the order the focus ring already walks — so "the entry for this item" is one read of
/// the declared slot, not a slot the renderer picked.
#[must_use]
pub const fn obj_entry_for_item(slot: usize) -> Option<u16> {
    let entry = layout::ITEM_SLOTS[slot].obj_entry;
    if entry == layout::OBJ_ENTRY_NONE {
        None
    } else {
        Some(entry as u16)
    }
}

/// The OBJ tile of a glyph, given the atlas index [`crate::glyphs::tile_for`] already returns for
/// the BG map. The chrome's OBJ glyph block is a **verbatim copy** of that atlas, which is what makes
/// the mapping one add and keeps the atlas one table rather than two; `None` says the index is not in
/// the block the plan reserved, i.e. a face the chrome does not name.
#[must_use]
pub const fn obj_tile_for_glyph(atlas_tile: u16) -> Option<u16> {
    if atlas_tile >= layout::OBJ_GLYPH_TILES as u16 {
        return None;
    }
    Some((layout::OBJ_GLYPH_BASE + atlas_tile as u32) as u16)
}

/// The OBJ tile of an item drawing, given the tileset index [`chrome::icon_for_slot`] returns for the
/// item's id. The icon block is a **verbatim copy** of `chrome::TILES`'s icon run, so the offset
/// inside the block is the offset inside the tileset: `icon_for_slot` stays the one authority on which
/// drawing an item gets, and this only moves it into OBJ memory. `None` says the index is outside that
/// run — the authored art and the reserved block no longer describe one tileset.
#[must_use]
pub const fn obj_tile_for_icon(tileset_tile: u16) -> Option<u16> {
    if tileset_tile < chrome::FILL_TILES as u16 {
        return None;
    }
    let offset = tileset_tile - chrome::FILL_TILES as u16;
    if offset >= layout::OBJ_ICON_TILES as u16 {
        return None;
    }
    Some((layout::OBJ_ICON_BASE + offset as u32) as u16)
}

/// The OBJ tile of a §6 bar pattern, given the tileset index [`chrome::bar_tile`] returns. Same
/// verbatim-copy rule, so the pattern table is not re-derived for sprites.
#[must_use]
pub const fn obj_tile_for_bar(tileset_tile: u16) -> Option<u16> {
    if tileset_tile < chrome::BAR_FIRST {
        return None;
    }
    let offset = tileset_tile - chrome::BAR_FIRST;
    if offset >= layout::OBJ_BAR_TILES as u16 {
        return None;
    }
    Some((layout::OBJ_BAR_BASE + offset as u32) as u16)
}

/// The OBJ palette bank every chrome object's colour index is looked up in (§11's note (5),
/// ruling 4b). It is the last term the same walk derives, and it is the one place an OBJ palette
/// bank may be named: the blocks above are **verbatim copies** of BG tiles, so their indexes are
/// the chrome's own role slots (`layout::CHROME_ROLE_*`), and the bank's contents are
/// `layout::CHROME_PALETTE` — the same table the BG path loads into [`chrome::PALETTE_TEXT`] and
/// [`chrome::PALETTE_CHROME`] at boot, in a third 32-byte copy because OBJ palette memory is a
/// separate address space, not a second palette.
///
/// The bank is the **top** of OBJ palette memory rather than a low index for the reason the tile
/// atlas is: agb allocates sprite palettes from the first free bank scanning upward, and the focus
/// indicator's palette is one it allocates (from the ring's own `.aseprite`). The generated
/// `layout::obj_banks_are_out_of_the_loaders_reach` is what keeps the two owners apart.
#[must_use]
pub const fn obj_palette_bank() -> u8 {
    layout::OBJ_BANK_BASE as u8
}

/// The surface's drawing state: what is on the map, and what the clock has shown.
pub struct Surface {
    clock: Cells,
    /// The debug state word's cells. Absent from the type when the feature is off, so a build that
    /// does not draw the word carries no state for it and cannot half-draw it.
    #[cfg(feature = "state-word")]
    labels: Cells,
    title: Cells,
    bar: [u16; MAX_BAR_COLS],
    bar_seeded: bool,
    /// Each item's current drawing (its first tile, `chrome::ICON_*`), in `layout::ITEM_SLOTS` order.
    icons: [u16; ITEMS],
    icons_seeded: bool,
    /// The visit's last sample count, to notice a new visit (a skip restarts the clock at 0).
    visit: u32,
    /// Displayed elapsed seconds, advanced by whole seconds rather than divided per frame.
    seconds: u32,
    /// The sample count at which `seconds` next changes.
    next_second_at: u32,
    /// The track length the total was computed from, so a track change re-derives it.
    total_samples: u32,
    total_seconds: u32,
}

impl Surface {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            clock: Cells::new(),
            #[cfg(feature = "state-word")]
            labels: Cells::new(),
            title: Cells::new(),
            bar: [0xFFFF; MAX_BAR_COLS],
            bar_seeded: false,
            icons: [0xFFFF; ITEMS],
            icons_seeded: false,
            visit: 0,
            seconds: 0,
            next_second_at: 0,
            total_samples: 0,
            total_seconds: 0,
        }
    }

    /// The transparent page fill: every visible cell of a background set to `chrome::FILL_PAGE`,
    /// which is a real zero tile, not agb's reserved blank tile.
    ///
    /// This is the hardware-robustness layer. An agb `RegularBackground` map starts as tile index 0,
    /// the *reserved* blank tile agb never writes; after a normal BIOS boot VRAM is zero and that
    /// reads as transparent, but agb's own entrypoint says Quick Boot on an Everdrive does not
    /// initialise RAM, and it clears `.bss` for that reason while leaving VRAM alone. A ROM that
    /// leaves visible cells unwritten therefore shows whatever VRAM held on such a loader. Writing
    /// `FILL_PAGE` over every cell makes each visible cell point at a tile this ROM uploaded, so the
    /// surface no longer depends on the loader's VRAM state. The diagnostic `no-page-fill` feature
    /// omits this deliberately, to A/B that hypothesis on hardware (`make album-diff-rom`).
    pub fn paint_page(writes: &mut Writes) {
        writes.clear();
        writes.fill(
            0,
            0,
            layout::SCREEN_COLS,
            layout::SCREEN_ROWS,
            chrome::FILL_PAGE,
            chrome::BANK_TEXT,
        );
    }

    /// The background layer's static content: the always-shown bands' fills. Written once at boot.
    ///
    /// The scene region is its own background and the foreground is its own background (see the ARM
    /// half), because §5.2's switch mechanism needs the region to be a layer of its own and because
    /// glyphs and icons must show the band art through their transparent pixels. `FILL_PAGE` is the
    /// page fill [`paint_page`](Self::paint_page) writes *under* these cells.
    pub fn paint_static(&mut self, writes: &mut Writes) {
        writes.clear();
        let mut i = 0;
        while i < layout::BANDS.len() {
            let band = &layout::BANDS[i];
            // The region is the scene background's, not this one's.
            if band.always {
                let (tile, bank) = band_fill(band.id);
                writes.fill(
                    0,
                    band.screen_row,
                    layout::SCREEN_COLS,
                    band.rows,
                    tile,
                    bank,
                );
            }
            i += 1;
        }
    }

    /// The foreground layer's static content: §5.3's control icons, in the slots the variant
    /// declares. Written once at boot, above the band art so the icon's negative space shows it.
    ///
    /// Positions come from the generated table and drawings from `chrome.rs`; neither is transcribed
    /// into the other. The `start` slot is painted with its default drawing (play) and
    /// [`update`](Self::update) swaps it for the pause bars as soon as the transport says so — which
    /// is correct at boot too, because before the first sample the transport is not yet playing.
    pub fn paint_icons(&mut self, writes: &mut Writes) {
        writes.clear();
        let mut slot = 0;
        while slot < layout::ITEM_SLOTS.len() {
            let s = &layout::ITEM_SLOTS[slot];
            if let Some(tile) = chrome::icon_for_slot(s.id) {
                // Only record the icon as painted if the writes fit; otherwise the next frame would
                // believe a drawing was on the screen that never got there.
                if push_item(writes, slot, tile) {
                    self.icons[slot] = tile;
                }
            }
            slot += 1;
        }
        self.icons_seeded = true;
    }

    /// The scene's own static layer: §5.2's `blank` row, "a flat fill of the region at a declared
    /// palette entry". One rectangle, nothing else — which is why 2a needs no asset and no art tool.
    pub fn paint_blank(writes: &mut Writes) {
        writes.clear();
        writes.fill(
            0,
            REGION_ROW,
            layout::REGION.cols,
            layout::REGION.rows,
            chrome::FILL_SCENE,
            chrome::BANK_TEXT,
        );
    }

    /// Paint the title card into the scene region.
    ///
    /// Every cell the card names is written with an **opaque** tile — the region fill,
    /// not the foreground's transparent page tile — because a scene must cover its
    /// rectangle (§5.2's backing rule, whose first consumer this is). The picture is a
    /// placeholder fill until `ART1`/`album_art.py` land: the element is
    /// declared and its box painted, so the layout and the pool audit are already the
    /// product's, while the pixels are still a later PR's.
    ///
    /// The counts line is ASCII. §5.5a's cut is U+0020-U+007E and has no middle dot,
    /// so the separator is `-` — the same finding made about U+2026, stated
    /// once here rather than rediscovered as a blank glyph.
    pub fn paint_card(
        writes: &mut Writes,
        card: &Card<'_>,
        art: Option<(&gba_art::art1::Art1<'_>, u8)>,
    ) {
        Self::paint_card_into(writes, card, art, &CARD_SPANS);
    }

    /// Paint the **boot screen** (`BOOT`): the card's content, from the spans the spec declares under
    /// `scene = "boot"`, plus the `PRESS START` prompt.
    ///
    /// The composition is the card's on purpose: the boot screen *is* the album's identity screen, and
    /// its picture is the art scene's (`shares_image = "art"`), which is why the boot screen's own tile
    /// term is zero. What it adds is the prompt; what it does not have is anything about the transport —
    /// no position, no played time, no focus. `paint_card` stays a pure card renderer with no idea of
    /// boot or transport state (ALBUM-UI.md §7.1's last paragraph, §7.2's “no second composition”).
    pub fn paint_boot(
        writes: &mut Writes,
        card: &Card<'_>,
        art: Option<(&gba_art::art1::Art1<'_>, u8)>,
    ) {
        Self::paint_card_into(writes, card, art, &BOOT_SPANS);
        let Some(index) = BOOT_PROMPT else {
            return;
        };
        let mut cells = Cells::new();
        draw_text_on(
            &mut cells,
            index,
            BOOT_PROMPT_TEXT,
            writes,
            chrome::FILL_SCENE,
            chrome::BANK_TEXT,
        );
    }

    /// One card-shaped screen, drawn into whichever spans the caller names.
    fn paint_card_into(
        writes: &mut Writes,
        card: &Card<'_>,
        art: Option<(&gba_art::art1::Art1<'_>, u8)>,
        spans: &CardSpans,
    ) {
        writes.clear();
        if let Some(index) = spans.art {
            let e = &layout::ELEMENTS[index];
            let cols = e.w / chrome::TILE_PX;
            let rows = e.h / chrome::TILE_PX;
            match art {
                Some((image, bank)) => {
                    // A centre crop of the album's one ART1: the card's picture and the art
                    // scene's are the same tracked cover, one image, two boxes (§9.0a).
                    let sx = image.tile_cols.saturating_sub(cols) / 2;
                    let sy = image.tile_rows.saturating_sub(rows) / 2;
                    gba_art::paint_at(
                        image,
                        sx,
                        sy,
                        Rect::new(e.x / chrome::TILE_PX, e.y / chrome::TILE_PX, cols, rows),
                        bank,
                        writes,
                    );
                }
                None => writes.fill(
                    e.x / chrome::TILE_PX,
                    e.y / chrome::TILE_PX,
                    cols,
                    rows,
                    chrome::FILL_SCENE,
                    chrome::BANK_TEXT,
                ),
            }
        }

        let mut counts = [0u8; 32];
        let counts = fmt_counts(card.n_tracks, card.seconds, &mut counts);
        let mut year = [0u8; 8];
        let year = if card.year == 0 {
            None
        } else {
            let n = fmt_u32(u32::from(card.year), &mut year);
            core::str::from_utf8(&year[..n]).ok()
        };
        let artist = if card.artist.is_empty() {
            "UNKNOWN"
        } else {
            card.artist
        };

        // One `Cells` per span: the state is the element's diff, and two spans with the
        // same dimensions but different origins would otherwise share it.
        if let Some(index) = spans.title {
            let mut cells = Cells::new();
            draw_text_on(
                &mut cells,
                index,
                card.title,
                writes,
                chrome::FILL_SCENE,
                chrome::BANK_TEXT,
            );
        }
        if let Some(index) = spans.artist {
            let mut cells = Cells::new();
            draw_text_on(
                &mut cells,
                index,
                artist,
                writes,
                chrome::FILL_SCENE,
                chrome::BANK_TEXT,
            );
        }
        if let (Some(index), Some(year)) = (spans.year, year) {
            let mut cells = Cells::new();
            draw_text_on(
                &mut cells,
                index,
                year,
                writes,
                chrome::FILL_SCENE,
                chrome::BANK_TEXT,
            );
        }
        if let Some(index) = spans.counts {
            let mut cells = Cells::new();
            draw_text_on(
                &mut cells,
                index,
                counts,
                writes,
                chrome::FILL_SCENE,
                chrome::BANK_TEXT,
            );
        }
    }

    /// Paint the album cover into the region, centred in the declared box (the art leg).
    pub fn paint_art(writes: &mut Writes, art: &gba_art::art1::Art1<'_>, base_bank: u8) {
        writes.clear();
        let side = art.tile_cols.min(art.tile_rows);
        let x = (layout::REGION.cols.saturating_sub(side)) / 2;
        let y = (layout::REGION.rows.saturating_sub(side)) / 2;
        gba_art::paint(
            art,
            Rect::new(x, REGION_ROW + y, side, side),
            base_bank,
            writes,
        );
    }

    /// Bring the foreground map up to date with `view`, appending only the cells that changed.
    ///
    /// The writes go to the foreground background: glyphs, the bar, and the transparent page tile in
    /// the cells a line does not use, so the band art on the background below shows through.
    ///
    /// Returns whether anything was written. A frame with no change writes nothing and the caller
    /// must not commit — §5.1's rule 2 and §5.2's cadence rule in one return value.
    pub fn update(&mut self, view: &View<'_>, writes: &mut Writes) -> bool {
        writes.clear();
        self.advance_clock(view);
        self.draw_clock(view, writes);
        // The debug word (§5.3's 2026-11-27 ruling): compiled out with `state-word` off, and then
        // `keylabels`' nine cells keep whatever the band fill put there.
        #[cfg(feature = "state-word")]
        draw_text(&mut self.labels, KEYLABELS, view.state_word, writes);
        self.draw_transport_icon(view.shows_play, writes);
        if let Some(title) = TITLE {
            draw_text(&mut self.title, title, view.title, writes);
        }
        self.draw_bar(view, writes);
        !writes.is_empty()
    }

    /// The `play_pause` item's drawing, swapped on a transport state change (§5.3, ruled
    /// 2026-11-27). The box's cells (one object on the OBJ path), and nothing at all when the drawing
    /// is already the right one — so a still frame still writes nothing.
    fn draw_transport_icon(&mut self, shows_play: bool, writes: &mut Writes) {
        let Some(slot) = TRANSPORT_SLOT else {
            return;
        };
        let tile = chrome::transport_icon(shows_play);
        if self.icons[slot] == tile {
            return;
        }
        if push_item(writes, slot, tile) {
            // Only remember it if the writes fit: the same rule `paint_icons` follows, so a dropped
            // write cannot leave the diff believing the map already shows the new drawing.
            self.icons[slot] = tile;
        }
    }

    /// Advance the displayed second by whole seconds, never by a divide per frame.
    ///
    /// §5.2's cadence rule for the clock is "at most when a displayed digit changes", and this is
    /// that sentence as arithmetic: a compare per frame, a counter bump per second. It also makes the
    /// new-visit case exact — a skip restarts the position at 0, which a subtraction of samples would
    /// show as going backwards, and this shows as a clock that starts again.
    fn advance_clock(&mut self, view: &View<'_>) {
        let rate = geometry::RATE_HZ;
        if view.elapsed_samples < self.visit {
            self.seconds = 0;
            self.next_second_at = 0;
        }
        self.visit = view.elapsed_samples;
        if self.next_second_at == 0 {
            self.next_second_at = rate;
        }
        while view.elapsed_samples >= self.next_second_at {
            self.seconds = self.seconds.saturating_add(1);
            self.next_second_at = self.next_second_at.saturating_add(rate);
        }
        if view.total_samples != self.total_samples {
            // Once per track change, not per frame: the divide is on the visit's length, which is the
            // same reason §6's bar arithmetic avoids one.
            self.total_samples = view.total_samples;
            self.total_seconds = if rate == 0 {
                0
            } else {
                view.total_samples / rate
            };
        }
    }

    fn draw_clock(&mut self, _view: &View<'_>, writes: &mut Writes) {
        let mut buf = [0u8; 16];
        let mut n = fmt_mmss(self.seconds, &mut buf);
        buf[n] = b'/';
        n += 1;
        n += fmt_mmss(self.total_seconds, &mut buf[n..]);
        let text = core::str::from_utf8(&buf[..n]).unwrap_or("");
        draw_text(&mut self.clock, CLOCK, text, writes);
    }

    /// §6's bar: one tile per 8 px column, of which only the fill offset moves.
    fn draw_bar(&mut self, view: &View<'_>, writes: &mut Writes) {
        let e = &layout::ELEMENTS[BAR];
        let cols = (e.w / chrome::TILE_PX) as usize;
        if !self.bar_seeded {
            for i in 0..MAX_BAR_COLS {
                self.bar[i] = u16::MAX;
            }
            self.bar_seeded = true;
        }
        let base_x = e.x / chrome::TILE_PX;
        let base_y = e.y / chrome::TILE_PX;
        let cell_px = layout::BAR_CELL_PX;
        let bar_cell = view.bar_cell.get();
        let mut col = 0;
        while col < cols {
            let column_start = (col as u32) * chrome::TILE_PX;
            let filled = if bar_cell.saturating_mul(cell_px) <= column_start {
                0
            } else {
                let inside = bar_cell.saturating_mul(cell_px) - column_start;
                if inside > chrome::TILE_PX {
                    chrome::TILE_PX
                } else {
                    inside
                }
            };
            let tile = chrome::bar_tile(filled);
            if self.bar[col] != tile {
                // The shadow records a cell only when the write fit; a dropped write must be
                // retried by a later frame rather than believed.
                if writes.push(Write {
                    x: (base_x + col as u32) as u8,
                    y: base_y as u8,
                    tile,
                    bank: chrome::BANK_CHROME,
                    source: Source::Chrome,
                }) {
                    self.bar[col] = tile;
                }
            }
            col += 1;
        }
    }

    /// §5.3's control drawings as currently shown, one per item in `layout::ITEM_SLOTS` order (each
    /// drawing's first tile) — the `play_pause` item's is the current play/pause drawing. Exposed so
    /// the swap is checkable from a host test.
    #[must_use]
    pub fn icons(&self) -> &[u16; ITEMS] {
        &self.icons
    }

    /// Whether the foreground's static layer (the control icons) has been written.
    #[must_use]
    pub fn static_painted(&self) -> bool {
        self.icons_seeded
    }

    /// The displayed elapsed second, exposed for the boot line: a surface that says what it thinks
    /// the clock reads is testable against the log.
    #[must_use]
    pub fn shown_seconds(&self) -> u32 {
        self.seconds
    }
}

impl Default for Surface {
    fn default() -> Self {
        Self::new()
    }
}

/// Lay one line into an element's cells, writing only the cells that differ.
///
/// A free function rather than a method, because it borrows one field of [`Surface`] mutably while
/// the caller still needs the rest: a method would need `&mut self` and `&mut self.clock` at once.
fn draw_text(cells: &mut Cells, element: usize, text: &str, writes: &mut Writes) {
    // Text lives on the foreground layer, so its padding is the *transparent* page tile rather than
    // the band fill. The band fill is on the background below it; writing it here would paint the
    // text layer opaque and hide the art the user wants behind the words.
    draw_text_on(
        cells,
        element,
        text,
        writes,
        chrome::FILL_PAGE,
        chrome::BANK_TEXT,
    );
}

/// [`draw_text`] on a caller-chosen backing cell.
///
/// The title card draws text on the **scene** background, whose empty cells are the
/// region fill and must stay opaque (§5.2's backing rule). `fill`/`band_bank` are the
/// cell a glyph-less position takes: `FILL_PAGE` on the foreground, `FILL_SCENE` on
/// the scene. Everything else — the cell model, the column-not-index rule, the
/// tileset-named writes — is shared, because a second copy of this loop is exactly the
/// bug an early run found.
fn draw_text_on(
    cells: &mut Cells,
    element: usize,
    text: &str,
    writes: &mut Writes,
    fill: u16,
    band_bank: u8,
) {
    let e = &layout::ELEMENTS[element];
    let cols = (e.w / chrome::TILE_PX) as usize;
    let rows = (e.h / chrome::TILE_PX) as usize;
    if !cells.seeded || cells.cols != cols || cells.rows != rows {
        cells.seed(cols, rows, fill, band_bank);
    }
    let line = line_for(text, cols);
    let bytes = line.as_str().as_bytes();
    let mut index = 0;
    let mut row = 0;
    while row < rows {
        let mut col = 0;
        while col < cols {
            // `col`, not `index`: the character for a cell is decided by its column, and the same
            // character occupies every tile row of its cell (§5.5a's glyph is one 8 px column wide
            // and `TILE_ROWS_PER_LINE` tall). Indexing the string by the row-major cell index was
            // the bug the first hardware run found: row 0 drew the line correctly and row 1
            // read past its end, so every glyph lost its bottom half and the screen showed
            // unreadable fragments in the right places.
            let (tile, bank, source) = match bytes.get(col).copied() {
                Some(byte) => match glyphs::tile_for(byte as char, row) {
                    // A glyph this cut does not carry, and the blank sentinel (space): the
                    // transparent page tile, so the background below shows through.
                    Some(t) if t != glyphs::BLANK_TILE => (t, chrome::BANK_TEXT, Source::Glyph),
                    _ => (fill, band_bank, Source::Chrome),
                },
                None => (fill, band_bank, Source::Chrome),
            };
            if cells.tiles[index] != tile
                || cells.banks[index] != bank
                || cells.sources[index] != source
            {
                if writes.push(Write {
                    x: (e.x / chrome::TILE_PX + col as u32) as u8,
                    y: (e.y / chrome::TILE_PX + row as u32) as u8,
                    tile,
                    bank,
                    source,
                }) {
                    cells.tiles[index] = tile;
                    cells.banks[index] = bank;
                    cells.sources[index] = source;
                }
            }
            index += 1;
            col += 1;
        }
        row += 1;
    }
}

/// A decimal `u32` into `buf`, returning the bytes written (no padding).
fn fmt_u32(mut value: u32, buf: &mut [u8]) -> usize {
    let mut digit = [0u8; 10];
    let mut n = 0;
    loop {
        digit[n] = b'0' + (value % 10) as u8;
        n += 1;
        value /= 10;
        if value == 0 {
            break;
        }
    }
    let mut out = 0;
    while out < n && out < buf.len() {
        buf[out] = digit[n - 1 - out];
        out += 1;
    }
    out
}

/// `N TRACKS - M MIN` into `buf`, returning it as a `&str`.
///
/// Minutes round **up**: a 9:37 album is a ten-minute card, not a nine-minute one, and
/// this is a metadata line rather than the transport clock (which truncates
/// deliberately, §6). `seconds / 60` is a constant divisor, which the compiler
/// strength-reduces — no `__aeabi_uidiv` is introduced on the card's event path.
fn fmt_counts<'a>(n_tracks: u32, seconds: u32, buf: &'a mut [u8]) -> &'a str {
    let minutes = (seconds + 59) / 60;
    let mut out = 0;
    out += fmt_u32(n_tracks, &mut buf[out..]);
    for byte in b" TRACKS - " {
        if out < buf.len() {
            buf[out] = *byte;
            out += 1;
        }
    }
    out += fmt_u32(minutes, &mut buf[out..]);
    for byte in b" MIN" {
        if out < buf.len() {
            buf[out] = *byte;
            out += 1;
        }
    }
    core::str::from_utf8(&buf[..out]).unwrap_or("")
}

/// The strings the card draws, separated from the album so the host gate can paint a
/// card without a baked manifest. The app fills this from `meta::Album`.
pub struct Card<'a> {
    /// The album title (§5.2's card row).
    pub title: &'a str,
    /// The album artist; empty renders `UNKNOWN` rather than an empty line.
    pub artist: &'a str,
    /// The album year; `0` omits the line.
    pub year: u16,
    /// The number of tracks.
    pub n_tracks: u32,
    /// The album's total length in **seconds**, for the rounded minutes line.
    pub seconds: u32,
}

/// `M:SS` into `buf`, returning the bytes written. Minutes lose their leading zero only above 9;
/// the fixture album is 9:37 and a track is under ten minutes, but the arithmetic is general because
/// a title is allowed to be longer than the one this tree ships.
fn fmt_mmss(seconds: u32, buf: &mut [u8]) -> usize {
    let minutes = seconds / 60;
    let secs = seconds % 60;
    let mut digit = [0u8; 10];
    let mut n = 0;
    let mut m = minutes;
    loop {
        digit[n] = b'0' + (m % 10) as u8;
        n += 1;
        m /= 10;
        if m == 0 {
            break;
        }
    }
    let mut out = 0;
    let mut i = 0;
    while i < n {
        if out < buf.len() {
            buf[out] = digit[n - 1 - i];
            out += 1;
        }
        i += 1;
    }
    if out < buf.len() {
        buf[out] = b':';
        out += 1;
    }
    if out < buf.len() {
        buf[out] = b'0' + (secs / 10) as u8;
        out += 1;
    }
    if out < buf.len() {
        buf[out] = b'0' + (secs % 10) as u8;
        out += 1;
    }
    out
}

// ---------------------------------------------------------------------------------------------
// The ARM half: the three backgrounds, the palettes, and one commit
// ---------------------------------------------------------------------------------------------

#[cfg(target_arch = "arm")]
pub use arm::{Painted, Tilesets};

#[cfg(target_arch = "arm")]
mod arm {
    use super::*;
    use agb::display::Graphics;

    /// `Painted::new`'s boot-only write batch. A by-value `Writes::new()` here is a 3,608 B stack
    /// temporary in the ROM main's frame (W3.4a's measured defect); const-initialised in `.ewram`
    /// it costs no stack and the same EWRAM wait states the heap batch had.
    #[unsafe(link_section = ".ewram")]
    static mut BOOT_WRITES: Writes = Writes::new();

    /// `Painted::new`'s boot-only `Surface` (828 B, four 252 B `Cells` plus the bar/icon state).
    /// The same rule as `BOOT_WRITES`: a by-value `Surface::new()` here is a stack temporary in the
    /// ROM main's frame even though the *live* surface is already a `.ewram` static.
    #[unsafe(link_section = ".ewram")]
    static mut BOOT_SURFACE: Surface = Surface::new();
    use agb::display::Priority;
    use agb::display::object::Object;
    use agb::display::tiled::{
        RegularBackground, RegularBackgroundSize, TileEffect, TileFormat, TileSet, TileSetting,
    };

    /// The surface as the display sees it: BG0 the chrome/title art, BG1 the scene region, BG2 the
    /// foreground — page-filled and empty since `CHROME-OBJ` moved the glyphs, control icons and bar
    /// to OBJ ([`crate::chrome_obj`]), kept as the reserved region overlay (ALBUM-UI.md C22). All three
    /// are always shown.
    ///
    /// **Three backgrounds, and why each is separate.** §5.2's switch mechanism is a priority write,
    /// so the scene region needs to be a layer of its own. The foreground is a layer of its own for a
    /// different reason: glyph and icon tiles are mostly transparent, and a transparent pixel reveals
    /// the layer below. On one background with the band fills, every character and icon would punch a
    /// backdrop-coloured hole in the art instead of letting it show through; on separate layers the
    /// text sits *over* the fill, which is the composition the plan's BG0/BG2 split exists for.
    ///
    /// All three are shown into every frame. agb derives DISPCNT's enable mask from the backgrounds
    /// shown into *that* frame (`display/tiled.rs:372-377`), so dropping one from a frame does not
    /// merely skip it — it disables it. That is the trap `text.rs` documents, and the reason
    /// [`commit`](Self::commit) takes `&mut self` and shows all three.
    pub struct Painted {
        /// BG0: the always-shown bands' fills and, later, their art.
        background: RegularBackground,
        /// BG1: the scene region.
        scene: RegularBackground,
        /// BG2: the foreground. Page-filled and empty since `CHROME-OBJ` (the chrome is OBJ); a write
        /// the OBJ path cannot take lands here (none on the product variant), and C22 reserves the
        /// layer for a scene-region overlay.
        foreground: RegularBackground,
        /// BG3: the album's backdrop (`[viz] backdrop`, ALBUM-PLAYER.md §8.1 R3), only when it has
        /// one. The authored picture in the region rows, drawn once and scrolled by `BG3HOFS` from the
        /// vblank handler; shown fourth, so agb numbers it BG3 and keeps it in DISPCNT's mask.
        backdrop: Option<RegularBackground>,
        /// The focus indicator: one 16x16 OBJ (ALBUM-UI.md §4.2 option C, UI-4).
        ///
        /// Shown only when a pane holds the focus (R8's zero state draws no indicator), and
        /// positioned from [`focus_sprite_xy`] on every present — an OAM frame is rebuilt by
        /// each `commit`, so a sprite not shown into *this* frame disappears from it.
        ring: Object,
    }

    impl Painted {
        #[must_use]
        pub fn new(gfx: &mut Graphics<'_>, tiles: &Tilesets) -> Self {
            let mut background = RegularBackground::new(
                Priority::P1,
                RegularBackgroundSize::Background32x32,
                TileFormat::FourBpp,
            );
            let mut scene = RegularBackground::new(
                Priority::P2,
                RegularBackgroundSize::Background32x32,
                TileFormat::FourBpp,
            );
            let mut foreground = RegularBackground::new(
                Priority::P0,
                RegularBackgroundSize::Background32x32,
                TileFormat::FourBpp,
            );
            gfx.set_background_palette(
                chrome::BANK_TEXT,
                &chrome::vram::palette(&chrome::PALETTE_TEXT),
            );
            gfx.set_background_palette(
                chrome::BANK_CHROME,
                &chrome::vram::palette(&chrome::PALETTE_CHROME),
            );
            if let Some(image) = &tiles.art_image {
                let mut bank = 0;
                while bank < image.n_palette_banks {
                    let entries = image.palette_bank(bank);
                    let mut colours = [agb::display::Rgb15::BLACK; 16];
                    for (dst, src) in colours.iter_mut().zip(entries.iter()) {
                        *dst = agb::display::Rgb15::new(*src);
                    }
                    gfx.set_background_palette(
                        tiles.art_bank + bank as u8,
                        &agb::display::Palette16::new(colours),
                    );
                    bank += 1;
                }
            }

            let writes = unsafe { &mut *core::ptr::addr_of_mut!(BOOT_WRITES) };

            page_fill(&mut background, writes, tiles);
            let s = unsafe { &mut *core::ptr::addr_of_mut!(BOOT_SURFACE) };
            s.paint_static(writes);
            apply_to(&mut background, writes, tiles);

            page_fill(&mut scene, writes, tiles);
            Surface::paint_blank(writes);
            apply_to(&mut scene, writes, tiles);

            // The foreground keeps its page fill and nothing else (ALBUM-UI.md C22): the chrome's hot
            // set — the item drawings here, the clock, title, state word and bar on every update —
            // is OBJ since `CHROME-OBJ`. Its tiles and bank go up once, then the icons route into
            // the range shadow the first commit re-publishes.
            page_fill(&mut foreground, writes, tiles);
            crate::chrome_obj::arm::load();
            s.paint_icons(writes);
            crate::chrome_obj::arm::apply(writes, |w| set_one(&mut foreground, w, tiles));

            // `VIZ` (§8.1): the meter's bank starts at its unlit colours, so its first entry shows
            // the meter's shape before the scene's first present.
            if crate::viz::ENABLED {
                gfx.set_background_palette(
                    crate::ui::scene::meter::BANK,
                    &chrome::vram::palette(&crate::ui::scene::meter::idle_colours()),
                );
            }

            // The backdrop (§8.1 R3): every column of the 32-wide map, because a horizontal scroll
            // shows the two the screen does not; the region rows get the picture, every other row
            // the transparent page, so the bands above and below never show it.
            let backdrop = crate::viz::BACKDROP.then(|| {
                gfx.set_background_palette(
                    crate::viz::backdrop::BANK,
                    &chrome::vram::palette(&crate::assets::BACKDROP_PALETTE),
                );
                let mut bg = RegularBackground::new(
                    Priority::P3,
                    RegularBackgroundSize::Background32x32,
                    TileFormat::FourBpp,
                );
                for y in 0..layout::SCREEN_ROWS {
                    for x in 0..layout::MAP_COLS {
                        let (set, entry, bank) = match backdrop_entry(x, y) {
                            Some(e) => (&tiles.backdrop, e, crate::viz::backdrop::BANK),
                            None => (&tiles.chrome, chrome::FILL_PAGE, chrome::BANK_TEXT),
                        };
                        bg.set_tile(
                            (x as i32, y as i32),
                            set,
                            TileSetting::new(
                                entry & 0x3FF,
                                TileEffect::new(
                                    entry & (1 << 10) != 0,
                                    entry & (1 << 11) != 0,
                                    bank,
                                ),
                            ),
                        );
                    }
                }
                bg
            });

            Self {
                background,
                scene,
                foreground,
                backdrop,
                ring: {
                    let mut ring = crate::focus_ring::vram::object();
                    // Over the chrome's BG row, under nothing: the ring is the only OBJ.
                    ring.set_priority(Priority::P0);
                    ring
                },
            }
        }

        /// Apply a chrome batch (the glyphs, icons and bar): each write goes to the OAM entry the
        /// derived plan gives its cell (`chrome_obj::route`), and the vblank handler presents the
        /// range. Only a write the OBJ path cannot take reaches the foreground map, and only then
        /// does the pass need a `commit` — [`chrome_obj::Applied::bg`](crate::chrome_obj::Applied)
        /// says so, and it is 0 on the product variant.
        pub fn apply(&mut self, writes: &Writes, tiles: &Tilesets) -> crate::chrome_obj::Applied {
            let foreground = &mut self.foreground;
            crate::chrome_obj::arm::apply(writes, |w| set_one(foreground, w, tiles))
        }

        /// Apply a batch of writes to the **scene** map — the title card's layer.
        ///
        /// The scene background was written once at construction (the page fill and the
        /// blank fill) and has been static since 2a. A card is the first scene to draw
        /// at run time, and it draws here rather than on the foreground because §5.0's
        /// rectangle rule is the whole split: the scene owns its cells, the foreground
        /// owns the chrome's.
        pub fn apply_scene(&mut self, writes: &Writes, tiles: &Tilesets) {
            apply_to(&mut self.scene, writes, tiles);
        }

        /// Apply the slice `writes[from..from + count]` to the **scene** map (UI-5).
        ///
        /// A paint that must be spread under [`PAINT_CELLS_PER_PASS`] applies only the cells its
        /// pass can carry; the caller keeps the batch and the offset. Out-of-range bounds are
        /// clamped rather than trusted, so a short batch cannot read past its own `len`.
        pub fn apply_scene_range(
            &mut self,
            writes: &Writes,
            from: usize,
            count: usize,
            tiles: &Tilesets,
        ) {
            apply_range(&mut self.scene, writes, from, count, tiles);
        }

        /// Apply a batch of writes to the **foreground** overlay layer — the `crash-probe`
        /// instrument's HUD.
        ///
        /// BG2 is the layer C22 reserves for scene-region overlays (the field comment above
        /// names it), `Priority::P0` — frontmost of every background — and nothing repaints
        /// it during a run: the construction page-fill is the only other writer, and on a
        /// product build the OBJ path's fallback that reaches this map is empty. So overlay
        /// cells persist until another cell replaces them, and every [`commit`](Self::commit)
        /// shows the layer (`foreground.show` is on the commit path). The scene map cannot
        /// serve a HUD: every scene entry repaints it, and a cell written there is
        /// overwritten between ticks — and since `CHROME-OBJ` a steady pass commits nothing,
        /// so even a surviving cell would never reach VRAM on its own.
        #[cfg(feature = "crash-probe")]
        pub fn apply_overlay(&mut self, writes: &Writes, tiles: &Tilesets) {
            apply_to(&mut self.foreground, writes, tiles);
        }

        /// Show the three backgrounds into one frame and commit it.
        ///
        /// The show order fixes the BG numbers: background BG0, scene BG1, foreground BG2 — the
        /// allocation §5.1's layer table names, so the comment above and the commit agree.
        ///
        /// **The commit is not element-addressed.** The write plan is, but agb has no partial-map
        /// commit: `show()` includes a background's map only when it is dirty, and a dirty map is
        /// copied whole (2,048 B). A clean background costs no map copy, so a clock tick pays one
        /// foreground screenblock and a still frame pays none; OAM's own commit still runs on every
        /// `frame.commit()` (it copies the object count and clears the unused entries), a small
        /// fixed cost even with no objects. At 2a's cadence this is bounded; AP-3b (per-element) and
        /// AP-3c (the presentation path, whose row names the dirty-screenblock cost) price it.
        /// Nothing here writes VRAM cell by cell.
        ///
        /// **The first thing this call does is wait, and that is why the main loop is not supposed to
        /// call it while audio is running (§5.7).** `GraphicsFrame::commit` runs
        /// `VBlank::wait_for_vblank()` before it copies anything (`display/mod.rs:317`), and that is
        /// `swi 0x05` — `VBlankIntrWait`, a BIOS **halt**, not a spin (`syscall.rs:25-29`). Its fast
        /// path is narrower than it looks (`interrupt.rs:417-427`): the previous call leaves
        /// `last_waited_number = n + 1` where `n` was the vblank count then, and the fast path is
        /// `last_waited_number < n'` — so **two** vblanks must have elapsed since the last commit for
        /// this one to return without halting. One commit per video frame therefore halts every time,
        /// for up to `VIDEO_PERIOD_CYCLES` = 280,896 c, which is AP-0's measured number and
        /// 0.49 of the 573,440-cycle feeder period: exactly the shape a per-frame chrome would be,
        /// and the reason that is `CHROME-OBJ`'s VBlank-presentation work rather than a rate this call site
        /// can raise. Commits seconds apart — 2a's cadence — take the fast path as a matter of
        /// arithmetic.
        ///
        /// **What the halt pauses, and what it cannot.** The audio chain is not the thing being
        /// paused: the Timer1 ISR still fires during the halt, and agb's display path masks no
        /// interrupts and holds no lock the ISR needs (checked against 0.25.0 — no `critical_section`
        /// or `interrupt::disable` anywhere under `src/display/`), so the period's `take_chunk` +
        /// `rearm_dma` stay the ISR's business (`album_play_main.rs`'s handler). What stops is the
        /// **producer**, for up to one video period, and the ring's prefill is what absorbs that.
        /// `PASS_MARGIN_CYCLES` is the same reservation written down as a bound: one video frame per
        /// main-loop pass, which is enough for one worst-case commit and is spent by it — so the
        /// invariant this call site has to keep is *at most one commit per pass*, and
        /// `Paint::due`'s latch compare is what keeps it (`sample()` stamps the latch before the
        /// commit, so a second serve cannot happen in the same frame).
        ///
        /// **So: an exception, measured, not a model.** §5.7's rule names two unconditional commit
        /// sites — this surface's boot upload and the verdict takeover, neither of which has a live
        /// producer to starve — and treats a main-loop commit during playback as an interim exception
        /// that AP-3c either retires (arm B, chrome as OBJ presented by a VBlank DMA) or keeps with a
        /// number on it (arm A, this path). Nothing here should be read as licensed to commit per
        /// frame: the fix for a chrome that needs 60 Hz is never a tighter loop around this call.
        pub fn commit(&mut self, gfx: &mut Graphics<'_>, focus: Option<usize>) {
            let mut frame = gfx.frame();
            self.background.show(&mut frame);
            self.scene.show(&mut frame);
            self.foreground.show(&mut frame);
            // Fourth, so agb numbers it BG3; a background not shown into a frame is disabled.
            if let Some(backdrop) = &mut self.backdrop {
                backdrop.show(&mut frame);
            }
            // The indicator (ALBUM-UI.md §4.2 option C). `focus` is the chrome's item index
            // (R8's zero state is `None`, and draws nothing); the placement is the
            // platform-free rule a host leg reads. An OAM frame is rebuilt by every
            // `commit`, so the sprite has to be shown into each one.
            if let Some(slot) = focus
                && slot < layout::ITEM_SLOTS.len()
            {
                self.ring.set_pos(focus_sprite_xy(slot));
                self.ring.show(&mut frame);
            }
            frame.commit();
            // agb's commit has just disabled every OAM slot it did not write — the chrome's range
            // included — and written the blend registers and BG3's scroll from its own frame: put the
            // chrome's sprites, the cover pulse's and the backdrop's back inside the same VBlank
            // (`chrome_obj::arm::republish`, `viz::arm::republish`).
            crate::chrome_obj::arm::republish();
            crate::viz::arm::republish();
        }
    }

    /// Write the transparent page fill over every visible cell of `bg`, unless the hardware
    /// diagnostic feature `no-page-fill` deliberately omits it.
    ///
    /// The default (fill present) is the robust build: every visible cell points at a tile this ROM
    /// uploaded, so a Quick-Boot loader that leaves VRAM uninitialised cannot show through agb's
    /// reserved blank tile. The `no-page-fill` build is the A/B half of `make album-diff-rom`.
    fn page_fill(bg: &mut RegularBackground, writes: &mut Writes, tiles: &Tilesets) {
        #[cfg(not(feature = "no-page-fill"))]
        {
            Surface::paint_page(writes);
            apply_to(bg, writes, tiles);
        }
        #[cfg(feature = "no-page-fill")]
        {
            let _ = (bg, writes, tiles);
        }
    }

    /// The two tilesets a surface draws from, as values that live for the run.
    ///
    /// **A write names which one it means, and this is why the plan carries `Source` at all.** agb's
    /// `set_tile` takes the tileset *by reference* and copies the tile's bytes from it with a raw
    /// pointer, bounds check included only in `TileSet::get_tile_data` — which `set_tile` does not
    /// call (`display/tiled/vram_manager.rs:962-1000`, `tile_set.tiles.as_ptr().add(offset)`). So a
    /// glyph index handed to the chrome tileset reads past its end in ROM, silently and without a
    /// panic: an early run sent every glyph tile to the 18-tile chrome set, which is exactly
    /// the "correct positions, garbage glyphs" the screen showed. The type now makes that a compile
    /// error rather than a picture.
    /// The album's `ART1`, copied into a 4-byte-aligned static so `TileSet::new`'s alignment
    /// precondition holds. The bake writes an empty file for a no-art album, and `HAS_ART`
    /// decides whether it is parsed at all.
    #[repr(align(4))]
    struct AlignedArt([u8; crate::assets::ART1_BYTES]);
    static ART_BLOB: AlignedArt = AlignedArt(*include_bytes!("../assets/art1.bin"));

    pub struct Tilesets {
        pub chrome: TileSet,
        pub glyphs: TileSet,
        /// The album art tileset, built from the parsed `ART1` (the art leg). A one-tile
        /// placeholder when the album has no art, so `Source::Art` is always a valid set.
        pub art: TileSet,
        /// The parsed image, kept for the paint plan and the palette load.
        pub art_image: Option<gba_art::art1::Art1<'static>>,
        /// The first `[palette] role = "art"` bank (variant B: 3).
        pub art_bank: u8,
        /// The visualiser's authored tiles (`ui/scene/meter.rs`, `Source::Viz`): uploaded only when a cell uses them.
        pub viz: TileSet,
        /// The album's backdrop tiles (`assets::BACKDROP_WORDS`, §8.1 R3): one blank tile without one.
        pub backdrop: TileSet,
    }

    impl Tilesets {
        #[must_use]
        pub fn new() -> Self {
            let art_image = if crate::assets::HAS_ART {
                gba_art::art1::parse(&ART_BLOB.0).ok()
            } else {
                None
            };
            let art = match art_image.as_ref() {
                // SAFETY: `ART_BLOB` is `repr(align(4))`, and the parsed tile section is a
                // whole number of 32-byte 4bpp tiles inside it (`art1::parse` checks length).
                Some(image) => unsafe { TileSet::new(image.tiles, TileFormat::FourBpp) },
                None => chrome::vram::blank_tile_set(),
            };
            let mut art_bank = 0u8;
            let mut i = 0;
            while i < layout::PALETTE.len() {
                let role = &layout::PALETTE[i];
                if role.role == "art" && !role.banks.is_empty() {
                    art_bank = role.banks[0];
                    break;
                }
                i += 1;
            }
            Self {
                chrome: chrome::vram::tile_set(),
                glyphs: glyphs::vram::tile_set(),
                art,
                art_image,
                art_bank,
                viz: crate::ui::scene::meter::tile_set(),
                // SAFETY: `BACKDROP_WORDS` is a `static [u32; N]` (4-byte aligned) whose length the
                // bake writes as 8 words a tile (one blank tile without a backdrop) — `TileSet::new`'s
                // two preconditions, as `chrome::vram::tile_set`.
                backdrop: unsafe {
                    TileSet::new(
                        core::slice::from_raw_parts(
                            crate::assets::BACKDROP_WORDS.as_ptr().cast::<u8>(),
                            crate::assets::BACKDROP_WORDS.len() * 4,
                        ),
                        TileFormat::FourBpp,
                    )
                },
            }
        }

        const fn for_source(&self, source: Source) -> &TileSet {
            match source {
                Source::Chrome => &self.chrome,
                Source::Glyph => &self.glyphs,
                Source::Art => &self.art,
                Source::Viz => &self.viz,
            }
        }
    }

    impl Default for Tilesets {
        fn default() -> Self {
            Self::new()
        }
    }

    fn apply_to(bg: &mut RegularBackground, writes: &Writes, tiles: &Tilesets) {
        apply_range(bg, writes, 0, writes.len(), tiles);
    }

    /// Apply `writes[from..from + count]`, clamped to the batch. The one map-write loop both the
    /// whole-batch and the sliced path use, so a slice and a whole apply cannot paint differently.
    fn apply_range(
        bg: &mut RegularBackground,
        writes: &Writes,
        from: usize,
        count: usize,
        tiles: &Tilesets,
    ) {
        let writes = writes.as_slice();
        let start = from.min(writes.len());
        let end = from.saturating_add(count).min(writes.len());
        for w in &writes[start..end] {
            set_one(bg, w, tiles);
        }
    }

    /// One map write: the loop body both batch paths and the OBJ path's BG fallback share.
    fn set_one(bg: &mut RegularBackground, w: &Write, tiles: &Tilesets) {
        bg.set_tile(
            (w.x as i32, w.y as i32),
            tiles.for_source(w.source),
            TileSetting::new(w.tile, TileEffect::new(false, false, w.bank)),
        );
    }
}
