//! `VIZ` (ALBUM-PLAYER.md §8): the visualisers that read `ALVZ1`, the album's baked timeline.
//!
//! **The rule this module exists to keep: draw once, animate registers.** A changed map cell costs
//! ~489 c and the visualiser's share of a ULI2 period is ~4.8 points (~12,600 c), so nothing here
//! rewrites tiles during playback. Each reactor draws its picture once and then moves only what the
//! hardware moves for free:
//!
//! - **the palette meter** (`meter` scene): fifteen segments drawn once, each in its own palette
//!   entry of the `viz` bank; a level is a colour write per segment, never a tile;
//! - **the backdrop** (BG3, behind every scene): a starfield drawn once in the region rows, drifting
//!   by `BG3HOFS` at a speed set by `loud` and jolted on each `beat`. An album with `[viz]` makes the
//!   region's backing transparent ([`BACKDROP`]), so the backdrop *is* the backing;
//! - **the cover pulse** (the `art` and `title_card` scenes): the colour-effect unit brightens the
//!   scene layer (BG1) on each onset and decays over a few frames — two registers.
//!
//! **Who writes what.** The main loop runs the platform-free [`Reactor`] once a video frame, from
//! the album position and the transport, and publishes a [`Shadow`]. The vblank handler presents the
//! shadow (a few palette words and four registers, inside the handler's measured audio-clock
//! bracket), and integrates the two per-frame quantities — the scroll and the pulse decay — so motion
//! is smooth even when a decode frame spans several video frames. agb's `GraphicsFrame::commit`
//! rewrites every shown background's scroll and the blend registers from its own frame, so the
//! surface re-applies the shadow right after each commit, inside the same VBlank — the same
//! "re-publish after any commit" rule `CHROME-OBJ` keeps for OAM (§11 note (5), ruling 1).

use crate::chrome::{TILE_BYTES, rgb15};
use crate::layout;

/// Whether this album opted into the visualiser (`[viz] streams`). Without it the scene is out of the
/// ring, the backdrop is not built and the region keeps its opaque backing.
pub const ENABLED: bool = crate::assets::HAS_VIZ;

/// Whether the region's backing gives way to the backdrop. The same fact as [`ENABLED`], named for
/// what it changes (`chrome::TILES[FILL_SCENE]`).
pub const BACKDROP: bool = ENABLED;

// ---------------------------------------------------------------------------------------------
// Palette banks: §5.4's `viz` role, read from the generated allocation, never typed here.
// ---------------------------------------------------------------------------------------------

const fn streq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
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

/// The `k`-th bank of the spec's `viz` palette role.
const fn viz_bank(k: usize) -> u8 {
    let mut i = 0;
    while i < layout::PALETTE.len() {
        if streq(layout::PALETTE[i].role, "viz") {
            return layout::PALETTE[i].banks[k];
        }
        i += 1;
    }
    panic!("the spec declares no `viz` palette role");
}

/// The meter's bank: entry `n` (1..=15) is segment `n`'s colour this frame.
pub const BANK_METER: u8 = viz_bank(0);
/// The backdrop's bank: entries 1..=3 are the stars' three brightnesses; 3 twinkles on a beat.
pub const BANK_BACKDROP: u8 = viz_bank(1);

// ---------------------------------------------------------------------------------------------
// The authored tiles (`gba_scene::Source::Viz`).
// ---------------------------------------------------------------------------------------------

/// Meter segments: tile `SEGMENT_FIRST + n - 1` is segment `n`, every pixel palette entry `n`
/// except the rightmost column, which is transparent so adjacent segments read as separate lamps.
pub const SEGMENTS: usize = 15;
pub const SEGMENT_FIRST: u16 = 0;
/// Backdrop stars: four sparse drawings in entries 1..=3.
pub const STARS: usize = 4;
pub const STAR_FIRST: u16 = SEGMENTS as u16;
/// Every tile this module authors, which is the `viz` kind's term in the pool audit
/// (`layout::POOL_VIZ`, asserted below).
pub const TILE_COUNT: usize = SEGMENTS + STARS;

const fn put(out: &mut [u8; TILE_BYTES], x: usize, y: usize, v: u8) {
    let at = y * 4 + x / 2;
    if x % 2 == 0 {
        out[at] = (out[at] & 0xF0) | v;
    } else {
        out[at] = (out[at] & 0x0F) | (v << 4);
    }
}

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

const fn star(kind: usize) -> [u8; TILE_BYTES] {
    let mut out = [0u8; TILE_BYTES];
    match kind {
        0 => put(&mut out, 2, 3, 3),
        1 => {
            put(&mut out, 5, 1, 2);
            put(&mut out, 1, 6, 1);
        }
        2 => put(&mut out, 6, 5, 1),
        _ => {
            put(&mut out, 4, 3, 2);
            put(&mut out, 3, 4, 2);
            put(&mut out, 5, 4, 2);
            put(&mut out, 4, 5, 2);
            put(&mut out, 4, 4, 3);
        }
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
    let mut s = 0;
    while s < STARS {
        out[SEGMENTS + s] = star(s);
        s += 1;
    }
    out
}

/// The authored set, in tileset order.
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
pub static VIZ_WORDS: [u32; TILE_WORDS] = words();

const _: () = assert!(
    TILE_COUNT == layout::POOL_VIZ as usize,
    "the authored viz tiles and the spec's `viz` scene term disagree"
);
const _: () = assert!(
    BANK_METER != BANK_BACKDROP,
    "the meter and the backdrop share a bank"
);

// ---------------------------------------------------------------------------------------------
// Where things are drawn.
// ---------------------------------------------------------------------------------------------

/// The meter's rows, relative to the region: a 48 px band across the middle of a 128 px region.
pub const METER_ROW0: u32 = 5;
pub const METER_ROWS: u32 = 6;

/// The segment drawn in region column `col`: the meter grows from the centre outwards, both ways,
/// so a mono level fills a symmetric bar (segment 1 at the two centre columns, 15 at the edges).
#[must_use]
pub const fn segment_at(col: u32) -> u8 {
    let half = layout::REGION.cols / 2;
    if col < half {
        (half - col) as u8
    } else {
        (col - half + 1) as u8
    }
}

const _: () = assert!(
    layout::REGION.cols == 2 * SEGMENTS as u32,
    "the meter is fifteen segments each side of the centre: the region must be 30 columns"
);
const _: () = assert!(
    METER_ROW0 + METER_ROWS <= layout::REGION.rows,
    "the meter does not fit the region"
);

/// The backdrop's tile at map cell `(x, y)`: a star drawing or `None` (the transparent page). A fixed
/// hash, so the field is the same picture on every boot and in the host's preview.
#[must_use]
pub const fn star_at(x: u32, y: u32) -> Option<u16> {
    let mut h = x.wrapping_mul(0x9E37_79B1) ^ y.wrapping_mul(0x85EB_CA77);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    let pick = h % 8;
    if pick < STARS as u32 {
        Some(STAR_FIRST + pick as u16)
    } else {
        None
    }
}

// ---------------------------------------------------------------------------------------------
// Colours.
// ---------------------------------------------------------------------------------------------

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

/// A segment's unlit colour: its lit hue at about a quarter brightness, so the meter's shape is
/// always visible.
#[must_use]
pub const fn dim(n: u8) -> u16 {
    scale(lit(n), 1, 4)
}

/// The peak-hold lamp.
pub const PEAK: u16 = rgb15(248, 248, 248);
/// The stars' three brightnesses.
pub const STAR_DIM: u16 = rgb15(48, 56, 96);
pub const STAR_MID: u16 = rgb15(104, 120, 168);
pub const STAR_BRIGHT: u16 = rgb15(200, 208, 240);

const fn channel(c: u16, shift: u16) -> u16 {
    (c >> shift) & 0x1F
}

const fn pack(r: u16, g: u16, b: u16) -> u16 {
    r | (g << 5) | (b << 10)
}

/// `c × num / den`, per channel.
#[must_use]
pub const fn scale(c: u16, num: u16, den: u16) -> u16 {
    pack(
        channel(c, 0) * num / den,
        channel(c, 5) * num / den,
        channel(c, 10) * num / den,
    )
}

/// `c` moved `k / 8` of the way to white, per channel.
#[must_use]
pub const fn toward_white(c: u16, k: u16) -> u16 {
    let k = if k > 8 { 8 } else { k };
    pack(
        lift(channel(c, 0), k),
        lift(channel(c, 5), k),
        lift(channel(c, 10), k),
    )
}

const fn lift(v: u16, k: u16) -> u16 {
    v + (31 - v) * k / 8
}

/// The backdrop bank's static entries (0 is transparent and never shown).
#[must_use]
pub const fn backdrop_palette() -> [u16; 16] {
    let mut out = [0u16; 16];
    out[1] = STAR_DIM;
    out[2] = STAR_MID;
    out[3] = STAR_BRIGHT;
    out
}

// ---------------------------------------------------------------------------------------------
// The reactor: platform-free, host-tested.
// ---------------------------------------------------------------------------------------------

/// What the screen is showing, as far as the reactors care.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Showing {
    /// A scene with the cover on it (`art`, `title_card`): the pulse applies.
    Cover,
    /// The meter scene.
    Meter,
    /// Anything else.
    Other,
}

/// One frame's reading.
#[derive(Clone, Copy, Debug)]
pub struct Input {
    /// `loud` at the playing tick, 0..=15 (0 while paused).
    pub level: u8,
    /// Whether an onset fell in the ticks played since the last update.
    pub onset: bool,
    /// Video frames since the last update (≥ 1 on a normal pass; 0 is treated as 1).
    pub frames: u32,
    pub showing: Showing,
}

/// What the vblank handler presents. Plain fields: the handler reads it inside the critical section
/// it already holds, and the main loop writes it inside a short one of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shadow {
    /// Whether anything is presented. False at boot, after the run, and in an album without `[viz]`.
    pub active: bool,
    /// The meter bank's 16 entries, and whether they changed since the last present.
    pub meter: [u16; 16],
    pub meter_dirty: bool,
    /// The backdrop's twinkling entry (3).
    pub star: u16,
    pub star_dirty: bool,
    /// Scroll velocity, 1/256 px per video frame; the handler integrates it.
    pub velocity: u16,
    /// Set by the reactor on an onset; the handler consumes it (a jolt and a pulse).
    pub kick: bool,
    /// Whether the pulse targets the scene layer (the cover is showing).
    pub pulse_on: bool,
    /// The pulse's floor, 0..=16, from `loud`.
    pub pulse_base: u8,
    /// Handler-owned: the scroll position (1/256 px) and the pulse's decaying flash.
    pub scroll_q8: u32,
    pub flash: u8,
    /// Handler-owned counters, read after the run.
    pub presents: u32,
    pub kicks: u32,
}

impl Shadow {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            active: false,
            meter: [0; 16],
            meter_dirty: false,
            star: STAR_BRIGHT,
            star_dirty: false,
            velocity: 0,
            kick: false,
            pulse_on: false,
            pulse_base: 0,
            scroll_q8: 0,
            flash: 0,
            presents: 0,
            kicks: 0,
        }
    }

    /// One vblank's integration: advance the scroll, consume a kick, decay the pulse. Returns the
    /// registers to write: `(BG3HOFS, BLDCNT, BLDY)`.
    pub fn step(&mut self) -> (u16, u16, u16) {
        self.scroll_q8 = self.scroll_q8.wrapping_add(u32::from(self.velocity));
        if self.kick {
            self.kick = false;
            self.kicks = self.kicks.wrapping_add(1);
            self.scroll_q8 = self.scroll_q8.wrapping_add(JOLT_Q8);
            self.flash = FLASH_MAX;
        } else if self.flash > 0 {
            self.flash -= 1;
        }
        self.presents = self.presents.wrapping_add(1);
        self.registers()
    }

    /// The registers this shadow stands for, without stepping (the post-commit re-publish).
    #[must_use]
    pub fn registers(&self) -> (u16, u16, u16) {
        let hofs = ((self.scroll_q8 >> 8) & 0x1FF) as u16;
        if self.active && self.pulse_on {
            let y = (u16::from(self.pulse_base) + u16::from(self.flash)).min(16);
            (hofs, BLDCNT_BRIGHTEN_BG1, y)
        } else {
            (hofs, 0, 0)
        }
    }
}

impl Default for Shadow {
    fn default() -> Self {
        Self::new()
    }
}

/// `BLDCNT`: first target BG1 (bit 1), effect "brightness increase" (bits 6–7 = 2).
pub const BLDCNT_BRIGHTEN_BG1: u16 = (1 << 1) | (2 << 6);
/// The pulse's peak (of 16) and its decay: one step a frame, so a beat is a ~5-frame flash.
pub const FLASH_MAX: u8 = 5;
/// The backdrop's jolt on an onset: 2 px forward.
pub const JOLT_Q8: u32 = 2 << 8;
/// The drift: a floor of 1/4 px a frame, plus 0.1 px per level (1.75 px a frame at 15).
pub const DRIFT_BASE_Q8: u16 = 64;
pub const DRIFT_PER_LEVEL_Q8: u16 = 26;
/// The meter's fall, in sixteenths of a level per frame (a full meter empties in one second).
pub const FALL_Q4: u16 = 4;
/// Peak hold, in frames, before the peak lamp starts falling one level per [`PEAK_FALL_FRAMES`].
pub const PEAK_HOLD_FRAMES: u32 = 45;
pub const PEAK_FALL_FRAMES: u32 = 6;
/// The meter's own beat flash: lit segments move `k / 8` toward white, `k` from this down by one
/// a frame.
pub const METER_FLASH_MAX: u8 = 3;

/// The main loop's half: smoothing and colour, once a video frame.
#[derive(Clone, Copy, Debug)]
pub struct Reactor {
    /// Displayed level in sixteenths.
    shown_q4: u16,
    peak: u8,
    peak_hold: u32,
    peak_fall: u32,
    flash: u8,
    /// The last colours published, so an unchanged frame writes no palette.
    last: Option<(u8, u8, u8)>,
    pub updates: u32,
    pub onsets: u32,
    pub max_level: u8,
}

impl Reactor {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            shown_q4: 0,
            peak: 0,
            peak_hold: 0,
            peak_fall: 0,
            flash: 0,
            last: None,
            updates: 0,
            onsets: 0,
            max_level: 0,
        }
    }

    /// The level the meter shows, 0..=15.
    #[must_use]
    pub const fn shown(&self) -> u8 {
        (self.shown_q4 >> 4) as u8
    }

    #[must_use]
    pub const fn peak(&self) -> u8 {
        self.peak
    }

    /// Advance by one reading and write what changed into `shadow`.
    pub fn update(&mut self, input: Input, shadow: &mut Shadow) {
        let frames = input.frames.max(1);
        let level = input.level.min(15);
        self.updates = self.updates.wrapping_add(1);
        self.max_level = self.max_level.max(level);

        // The meter: instant rise, a fixed fall.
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
        if input.onset {
            self.onsets = self.onsets.wrapping_add(1);
            self.flash = METER_FLASH_MAX;
            shadow.kick = true;
        } else {
            self.flash = self.flash.saturating_sub(frames.min(255) as u8);
        }

        // Colours: only when the (level, peak, flash) triple moved.
        let key = (self.shown(), self.peak, self.flash);
        if self.last != Some(key) {
            self.last = Some(key);
            let (shown, peak, flash) = key;
            let mut n = 1u8;
            while n as usize <= SEGMENTS {
                shadow.meter[n as usize] = if n <= shown {
                    toward_white(lit(n), u16::from(flash))
                } else if n == peak && peak > 0 {
                    PEAK
                } else {
                    dim(n)
                };
                n += 1;
            }
            shadow.meter_dirty = true;
            shadow.star = toward_white(STAR_BRIGHT, u16::from(flash) * 2);
            shadow.star_dirty = true;
        }

        shadow.velocity = DRIFT_BASE_Q8 + DRIFT_PER_LEVEL_Q8 * u16::from(level);
        shadow.pulse_on = matches!(input.showing, Showing::Cover);
        shadow.pulse_base = level.saturating_sub(11) / 2;
    }
}

impl Default for Reactor {
    fn default() -> Self {
        Self::new()
    }
}

/// The onset test over the ticks played since the last reading: every tick in `(from, to]`, at most
/// [`ONSET_SCAN_MAX`] of them. A jump backwards (a rewind or a skip to an earlier track) or past the
/// scan bound (a skip forward) reads only `to` itself, so a seek never fires a burst of stale beats.
pub fn onset_between(beat: impl Fn(u32) -> bool, from: u32, to: u32) -> bool {
    if to <= from || to - from > ONSET_SCAN_MAX {
        return beat(to);
    }
    let mut t = from + 1;
    while t <= to {
        if beat(t) {
            return true;
        }
        t += 1;
    }
    false
}

/// A pass spans at most a few ticks; eight is a quarter second at 32 ticks a second.
pub const ONSET_SCAN_MAX: u32 = 8;

// ---------------------------------------------------------------------------------------------
// The ARM half: the blob, the shared shadow, and the present.
// ---------------------------------------------------------------------------------------------

#[cfg(target_arch = "arm")]
pub mod arm {
    use super::*;
    use agb::display::tiled::{TileFormat, TileSet};
    use agb::external::critical_section::{self, CriticalSection, Mutex};
    use core::cell::RefCell;

    /// The shadow the vblank handler presents.
    pub static SHADOW: Mutex<RefCell<Shadow>> = Mutex::new(RefCell::new(Shadow::new()));

    const PALETTE_BG: usize = 0x0500_0000;
    const REG_BG3HOFS: usize = 0x0400_001C;
    const REG_BLDCNT: usize = 0x0400_0050;
    const REG_BLDY: usize = 0x0400_0054;

    fn write16(addr: usize, value: u16) {
        // SAFETY: fixed, aligned I/O and palette addresses on this hardware; 16-bit writes are the
        // access width both regions take.
        unsafe { core::ptr::write_volatile(addr as *mut u16, value) }
    }

    fn write_registers((hofs, bldcnt, bldy): (u16, u16, u16)) {
        write16(REG_BG3HOFS, hofs);
        write16(REG_BLDCNT, bldcnt);
        write16(REG_BLDY, bldy);
    }

    /// The vblank half: present what changed and integrate one frame. Called from the vblank
    /// handler, inside its audio-clock bracket, so its cost is in the handler's measured worst.
    pub fn present(cs: CriticalSection<'_>) {
        let mut s = SHADOW.borrow_ref_mut(cs);
        if !s.active {
            return;
        }
        if s.meter_dirty {
            s.meter_dirty = false;
            let base = PALETTE_BG + usize::from(BANK_METER) * 32;
            let mut n = 1;
            while n <= SEGMENTS {
                write16(base + n * 2, s.meter[n]);
                n += 1;
            }
        }
        if s.star_dirty {
            s.star_dirty = false;
            write16(PALETTE_BG + usize::from(BANK_BACKDROP) * 32 + 3 * 2, s.star);
        }
        let regs = s.step();
        write_registers(regs);
    }

    /// The post-commit half: agb's commit has just rewritten BG3's scroll and the blend registers
    /// from its own frame, so put the shadow's back, inside the same VBlank, without stepping.
    pub fn republish() {
        critical_section::with(|cs| {
            let s = SHADOW.borrow_ref(cs);
            if s.active {
                write_registers(s.registers());
            }
        });
    }

    /// The main loop's publish: run the reactor against the shared shadow.
    pub fn update(reactor: &mut Reactor, input: Input) {
        critical_section::with(|cs| {
            let mut s = SHADOW.borrow_ref_mut(cs);
            s.active = true;
            reactor.update(input, &mut s);
        });
    }

    /// Stop presenting and put the colour-effect unit back, before the verdict takes the screen.
    /// Returns the handler's counters: `(presents, kicks)`.
    pub fn stop() -> (u32, u32) {
        critical_section::with(|cs| {
            let mut s = SHADOW.borrow_ref_mut(cs);
            s.active = false;
            write16(REG_BLDCNT, 0);
            write16(REG_BLDY, 0);
            (s.presents, s.kicks)
        })
    }

    /// The authored tiles as an agb tileset.
    #[must_use]
    pub fn tile_set() -> TileSet {
        // SAFETY: `VIZ_WORDS` is a `static [u32; N]` (4-byte aligned) and `N` is a whole number of
        // 32-byte tiles — `TileSet::new`'s two preconditions.
        let bytes: &[u8] =
            unsafe { core::slice::from_raw_parts(VIZ_WORDS.as_ptr().cast::<u8>(), TILE_WORDS * 4) };
        unsafe { TileSet::new(bytes, TileFormat::FourBpp) }
    }
}
