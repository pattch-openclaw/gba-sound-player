//! The shadow: what the vblank handler presents, written by the main loop inside a short critical
//! section and read by the handler inside the one it already holds.
//!
//! It has one slot per *kind of write*, not per visualiser: a [`PaletteRun`] that whichever
//! visualiser scene is on screen fills (one scene is up at a time, so one run is enough), and the
//! pulse's two registers. A new palette-animated scene reuses the run; a scene that needs another kind
//! of write (a scroll register, OAM) adds a slot here and its write to `arm::present` *and*
//! `arm::republish` if agb's commit resets it. The backdrop (R3) is that case: its slot is the
//! scroll and its bank's flash, and `BG3HOFS` is written on both hooks.

use super::backdrop::BackdropShadow;
use super::pulse::PulseShadow;

/// Palette entries 1..=15 of one bank, and whether they changed since the last present. Entry 0 is the
/// bank's transparent colour and is never written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PaletteRun {
    pub bank: u8,
    pub words: [u16; 16],
    pub dirty: bool,
}

impl PaletteRun {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            bank: 0,
            words: [0; 16],
            dirty: false,
        }
    }
}

impl Default for PaletteRun {
    fn default() -> Self {
        Self::new()
    }
}

/// Everything the vblank handler presents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shadow {
    /// Whether anything is presented. False at boot, after the run, and in an album without `[viz]`.
    pub active: bool,
    /// The on-screen visualiser scene's colours.
    pub palette: PaletteRun,
    /// The cover pulse.
    pub pulse: PulseShadow,
    /// The backdrop's scroll and flash (stepped whether or not the album has one; written to the
    /// hardware only when it does).
    pub backdrop: BackdropShadow,
    /// Handler-owned counters, read after the run.
    pub presents: u32,
    pub kicks: u32,
}

impl Shadow {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            active: false,
            palette: PaletteRun::new(),
            pulse: PulseShadow::new(),
            backdrop: BackdropShadow::new(),
            presents: 0,
            kicks: 0,
        }
    }

    /// One vblank's integration: step the pulse and the backdrop, and count. Returns the blend
    /// registers to write, `(BLDCNT, BLDY)`; the backdrop's scroll is `self.backdrop.hofs()`.
    pub fn step(&mut self) -> (u16, u16) {
        let kicked = self.pulse.step();
        if kicked {
            self.kicks = self.kicks.wrapping_add(1);
        }
        self.backdrop
            .step(self.pulse.level, kicked, self.pulse.playing);
        self.presents = self.presents.wrapping_add(1);
        self.registers()
    }

    /// The registers this shadow stands for, without stepping (the post-commit re-publish). `(0, 0)`
    /// when nothing is presented.
    #[must_use]
    pub fn registers(&self) -> (u16, u16) {
        if self.active {
            self.pulse.registers()
        } else {
            (0, 0)
        }
    }
}

impl Default for Shadow {
    fn default() -> Self {
        Self::new()
    }
}
