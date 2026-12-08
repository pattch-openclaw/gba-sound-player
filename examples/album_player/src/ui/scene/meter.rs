//! `ui/scene/meter.rs` — the level meter (`VIZ` R2): a visualiser scene.
//!
//! Like `list.rs`, this file is the whole of its scene: the **model** (the displayed level, the peak
//! lamp, the beat flash) and the **drawing** of it — its tiles, where its cells go, and the colours a
//! state means. `surface.rs` is asked for cells and nothing else, and the `VIZ` plumbing (`crate::viz`)
//! supplies the reading and presents the colours; neither knows what a meter is.
//!
//! **Drawn once, animated by palette.** Fifteen segments each side of the centre, each segment a tile
//! drawn in its own palette entry of the meter's bank. [`paint`] writes the 180 cells on entry; from then
//! on a level is a colour per segment, written into the shadow's palette run by [`Meter::react`] and
//! presented by the vblank handler. No cell moves during playback.
//!
//! **A visualiser scene's contract**, which the next one (R4's colour cycle, R6's history) copies: a
//! file here with its model and drawing, `react(&mut self, &Reading, &mut PaletteRun)` (or a new slot in
//! the shadow, if it writes something other than palette), and one arm in `live.rs`.
//!
//! **Not a pane kind.** The meter declares `focus = "none"`: it holds no cursor and answers no action,
//! so `scene/mod.rs`'s pane keeps it `Unfocusable`. What gives it a file is that it has state of its
//! own — a live view of the feed — not interaction.

use crate::chrome::{TILE_BYTES, rgb15};
use crate::layout;
use crate::surface::{self, REGION_ROW, Source, Write};
use crate::viz::{self, Reading, shadow::PaletteRun};

// ---------------------------------------------------------------------------------------------
// The model.
// ---------------------------------------------------------------------------------------------

/// The meter's fall, in sixteenths of a level per frame (a full meter empties in one second).
pub const FALL_Q4: u16 = 4;
/// Peak hold, in frames, before the peak lamp starts falling one level per [`PEAK_FALL_FRAMES`].
pub const PEAK_HOLD_FRAMES: u32 = 45;
pub const PEAK_FALL_FRAMES: u32 = 6;
/// The beat flash: lit segments move `k / 8` toward white, `k` from this down by one a frame.
pub const FLASH_MAX: u8 = 3;

/// The meter's state between readings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Meter {
    /// Displayed level in sixteenths.
    shown_q4: u16,
    peak: u8,
    peak_hold: u32,
    peak_fall: u32,
    flash: u8,
    /// The last colours published, so an unchanged frame writes no palette. `None` on entry, so the
    /// first reading always publishes.
    last: Option<(u8, u8, u8)>,
}

impl Meter {
    /// A silent meter. `live.rs` starts one each time the scene is entered: the rise is instant, so a
    /// fresh meter shows the music on its first frame, and nothing stale is left from the last visit.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            shown_q4: 0,
            peak: 0,
            peak_hold: 0,
            peak_fall: 0,
            flash: 0,
            last: None,
        }
    }

    /// The level the meter shows, 0..=15.
    #[must_use]
    pub const fn shown(&self) -> u8 {
        (self.shown_q4 >> 4) as u8
    }

    /// The peak lamp's level.
    #[must_use]
    pub const fn peak(&self) -> u8 {
        self.peak
    }

    /// Advance by one reading, and write the colours into `out` if they changed.
    pub fn react(&mut self, reading: &Reading, out: &mut PaletteRun) {
        let frames = reading.frames.max(1);
        let level = reading.level.min(15);

        // Instant rise, a fixed fall.
        let target = u16::from(level) << 4;
        let fall = (FALL_Q4 as u32 * frames).min(u32::from(u16::MAX)) as u16;
        self.shown_q4 = target.max(self.shown_q4.saturating_sub(fall));

        // The peak lamp: hold, then fall one level per PEAK_FALL_FRAMES.
        if level >= self.peak {
            self.peak = level;
            self.peak_hold = PEAK_HOLD_FRAMES;
            self.peak_fall = 0;
        } else if self.peak_hold > frames {
            self.peak_hold -= frames;
        } else {
            self.peak_hold = 0;
            self.peak_fall += frames;
            while self.peak_fall >= PEAK_FALL_FRAMES && self.peak > self.shown() {
                self.peak -= 1;
                self.peak_fall -= PEAK_FALL_FRAMES;
            }
        }

        // The beat.
        self.flash = if reading.onset {
            FLASH_MAX
        } else {
            self.flash.saturating_sub(frames.min(255) as u8)
        };

        // Colours: only when the (level, peak, flash) triple moved.
        let key = (self.shown(), self.peak, self.flash);
        if self.last != Some(key) {
            self.last = Some(key);
            out.bank = BANK;
            out.words = colours(key.0, key.1, key.2);
            out.dirty = true;
        }
    }
}

impl Default for Meter {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------------------------
// What a state looks like.
// ---------------------------------------------------------------------------------------------

/// The meter's bank (§5.4's `viz` role, read from the generated allocation): entry `n` (1..=15) is
/// segment `n`'s colour this frame.
pub const BANK: u8 = viz::bank(0);

/// A segment's lit colour: green, then amber, then red at the top three steps.
#[must_use]
pub const fn lit(n: u8) -> u16 {
    if n >= 13 {
        rgb15(240, 72, 56)
    } else if n >= 10 {
        rgb15(240, 200, 64)
    } else {
        rgb15(72, 224, 104)
    }
}

/// A segment's unlit colour: its lit hue at about a quarter brightness, so the meter's shape is always
/// visible. This is also the bank's boot state and what the preview shows.
#[must_use]
pub const fn dim(n: u8) -> u16 {
    viz::scale(lit(n), 1, 4)
}

/// The peak-hold lamp.
pub const PEAK: u16 = rgb15(248, 248, 248);

/// The bank for a state: lit segments up to `shown` (lifted toward white by the beat flash), the peak
/// lamp, the rest dim.
#[must_use]
pub const fn colours(shown: u8, peak: u8, flash: u8) -> [u16; 16] {
    let mut out = [0u16; 16];
    let mut n = 1u8;
    while n as usize <= SEGMENTS {
        out[n as usize] = if n <= shown {
            viz::toward_white(lit(n), flash as u16)
        } else if n == peak && peak > 0 {
            PEAK
        } else {
            dim(n)
        };
        n += 1;
    }
    out
}

/// The bank as the scene is first painted: every segment dim.
#[must_use]
pub const fn idle_colours() -> [u16; 16] {
    colours(0, 0, 0)
}

// ---------------------------------------------------------------------------------------------
// The drawing: tiles and cells.
// ---------------------------------------------------------------------------------------------

/// Segments each side of the centre.
pub const SEGMENTS: usize = 15;
/// Tile `SEGMENT_FIRST + n - 1` of the `viz` set is segment `n`.
pub const SEGMENT_FIRST: u16 = 0;
/// Every tile the meter draws — today the whole of the `viz` kind's term in the pool audit
/// (`layout::POOL_VIZ`, asserted below). A second visualiser scene with tiles of its own adds to it.
pub const TILE_COUNT: usize = SEGMENTS;

const _: () = assert!(
    TILE_COUNT == layout::POOL_VIZ as usize,
    "the meter's tiles and the spec's `viz` scene term disagree"
);

/// The meter's rows, relative to the region: a 48 px band across the middle of a 128 px region.
pub const ROW0: u32 = 5;
pub const ROWS: u32 = 6;

const _: () = assert!(
    layout::REGION.cols == 2 * SEGMENTS as u32,
    "the meter is fifteen segments each side of the centre: the region must be 30 columns"
);
const _: () = assert!(
    ROW0 + ROWS <= layout::REGION.rows,
    "the meter does not fit the region"
);

/// The segment drawn in region column `col`: the meter grows from the centre outwards, both ways, so
/// a mono level fills a symmetric bar (segment 1 at the two centre columns, 15 at the edges).
#[must_use]
pub const fn segment_at(col: u32) -> u8 {
    let half = layout::REGION.cols / 2;
    if col < half {
        (half - col) as u8
    } else {
        (col - half + 1) as u8
    }
}

/// The scene's **content** batch: [`ROWS`] rows of segments, every cell in the meter's bank. Drawn
/// once on entry; the level is the palette's business from then on, so this batch is the scene's whole
/// map cost (180 cells).
pub fn paint(writes: &mut surface::Writes) {
    writes.clear();
    let mut row = 0;
    while row < ROWS {
        let mut col = 0;
        while col < layout::REGION.cols {
            let n = segment_at(col);
            writes.push(Write {
                x: col as u8,
                y: (REGION_ROW + ROW0 + row) as u8,
                tile: SEGMENT_FIRST + u16::from(n) - 1,
                bank: BANK,
                source: Source::Viz,
            });
            col += 1;
        }
        row += 1;
    }
}

const fn put(out: &mut [u8; TILE_BYTES], x: usize, y: usize, v: u8) {
    let at = y * 4 + x / 2;
    if x % 2 == 0 {
        out[at] = (out[at] & 0xF0) | v;
    } else {
        out[at] = (out[at] & 0x0F) | (v << 4);
    }
}

/// Segment `n`'s tile: every pixel palette entry `n` except the rightmost column, which is transparent
/// so adjacent segments read as separate lamps. Lamp shapes, the meter's equivalent of `chrome.rs`'s
/// solid fills — not artwork.
const fn segment(n: u8) -> [u8; TILE_BYTES] {
    let mut out = [0u8; TILE_BYTES];
    let mut y = 0;
    while y < 8 {
        let mut x = 0;
        while x < 7 {
            put(&mut out, x, y, n);
            x += 1;
        }
        y += 1;
    }
    out
}

const fn tiles() -> [[u8; TILE_BYTES]; TILE_COUNT] {
    let mut out = [[0u8; TILE_BYTES]; TILE_COUNT];
    let mut n = 0;
    while n < SEGMENTS {
        out[n] = segment(n as u8 + 1);
        n += 1;
    }
    out
}

/// The meter's tiles, in tileset order (`gba_scene::Source::Viz`).
pub const TILES: [[u8; TILE_BYTES]; TILE_COUNT] = tiles();

const TILE_WORDS: usize = TILE_COUNT * 8;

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

/// The same tiles as aligned words, the form `TileSet::new` wants.
pub static TILE_WORDS_ALIGNED: [u32; TILE_WORDS] = words();

/// The meter's tiles as an agb tileset.
#[cfg(target_arch = "arm")]
#[must_use]
pub fn tile_set() -> agb::display::tiled::TileSet {
    use agb::display::tiled::{TileFormat, TileSet};
    // SAFETY: `TILE_WORDS_ALIGNED` is a `static [u32; N]` (4-byte aligned) and `N` is a whole number
    // of 32-byte tiles — `TileSet::new`'s two preconditions.
    let bytes: &[u8] = unsafe {
        core::slice::from_raw_parts(TILE_WORDS_ALIGNED.as_ptr().cast::<u8>(), TILE_WORDS * 4)
    };
    unsafe { TileSet::new(bytes, TileFormat::FourBpp) }
}
