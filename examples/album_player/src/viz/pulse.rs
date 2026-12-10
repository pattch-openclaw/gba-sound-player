//! The cover pulse (R1): the colour-effect unit brightens the scene layer (BG1) on each onset and
//! decays over a few frames. Two registers, no tiles.
//!
//! It is not a scene: it is an overlay on the scenes that show the cover (`art`, `title_card`), so it
//! lives here with the shared plumbing rather than in `ui/scene/`. The album chooses it —
//! `[viz] cover_pulse`, baked into [`super::STYLE`] — and it is off unless the album names a level.
//!
//! Two halves, like the shadow it sits in: [`PulseShadow::react`] is the main loop's (once a reading:
//! a kick on an onset, whether the cover is up, the level for the floor), and [`PulseShadow::step`]
//! is the vblank handler's (consume the kick, decay one frame), so the decay is smooth even when the
//! loop is held for several frames.

use super::Reading;

/// `[viz] cover_pulse`: how far a beat brightens the cover.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pulse {
    Off,
    Subtle,
    Medium,
    Strong,
}

impl Pulse {
    /// Every value, in the album file's order.
    pub const ALL: [Pulse; 4] = [Pulse::Off, Pulse::Subtle, Pulse::Medium, Pulse::Strong];

    /// The name the album file uses.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Pulse::Off => "off",
            Pulse::Subtle => "subtle",
            Pulse::Medium => "medium",
            Pulse::Strong => "strong",
        }
    }

    /// The peak `BLDY` (of 16) a beat adds. `medium` is what R1 first shipped with.
    #[must_use]
    pub const fn peak(self) -> u8 {
        match self {
            Pulse::Off => 0,
            Pulse::Subtle => 2,
            Pulse::Medium => 5,
            Pulse::Strong => 9,
        }
    }

    /// The floor `loud` holds under the pulse: levels above 11 keep the cover a little brighter.
    /// `subtle` has none, so between beats its cover is the cover.
    #[must_use]
    pub const fn floor(self, level: u8) -> u8 {
        let over = level.saturating_sub(11);
        match self {
            Pulse::Off | Pulse::Subtle => 0,
            Pulse::Medium => over / 2,
            Pulse::Strong => over,
        }
    }

    /// `BLDY` for a pulse `flash` frames from its end (`0..=FLASH_MAX`) over `level`.
    #[must_use]
    pub const fn bldy(self, flash: u8, level: u8) -> u16 {
        if matches!(self, Pulse::Off) {
            return 0;
        }
        // Rounded up, so a subtle pulse still lasts more than one frame.
        let lift = (self.peak() as u16 * flash as u16).div_ceil(FLASH_MAX as u16);
        let y = self.floor(level) as u16 + lift;
        if y > 16 { 16 } else { y }
    }
}

/// `BLDCNT`: first target BG1 (bit 1), effect "brightness increase" (bits 6–7 = 2).
pub const BLDCNT_BRIGHTEN_BG1: u16 = (1 << 1) | (2 << 6);
/// The pulse's length: it decays one step a frame, so a beat is a ~5-frame flash.
pub const FLASH_MAX: u8 = 5;

/// The pulse's half of the shadow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PulseShadow {
    /// The level the album chose.
    pub pulse: Pulse,
    /// Whether its target (the cover) is on screen.
    pub on: bool,
    /// `loud` this frame, for the floor.
    pub level: u8,
    /// Whether the transport is playing this frame. The backdrop reads it beside `level`, so a steady
    /// backdrop can tell a pause from a quiet passage.
    pub playing: bool,
    /// Set by the main loop on an onset; the handler consumes it (restarts the flash).
    pub kick: bool,
    /// Handler-owned: the decaying flash, `0..=FLASH_MAX`.
    pub flash: u8,
}

impl PulseShadow {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            pulse: Pulse::Off,
            on: false,
            level: 0,
            playing: false,
            kick: false,
            flash: 0,
        }
    }

    /// The main loop's half: one reading. A kick is raised on every onset, whatever is on screen, so
    /// the handler's kick count is the feed's onset count (less any two inside one video frame).
    pub fn react(&mut self, pulse: Pulse, reading: &Reading, cover_shown: bool) {
        self.pulse = pulse;
        self.on = cover_shown;
        self.level = reading.level;
        self.playing = reading.playing;
        if reading.onset {
            self.kick = true;
        }
    }

    /// The handler's half: consume a kick or decay one frame. Returns whether a kick was consumed.
    pub fn step(&mut self) -> bool {
        if self.kick {
            self.kick = false;
            self.flash = FLASH_MAX;
            true
        } else {
            self.flash = self.flash.saturating_sub(1);
            false
        }
    }

    /// `(BLDCNT, BLDY)` for this state. `(0, 0)` whenever the pulse is off or the cover is not up, so
    /// the colour-effect unit is back to agb's own state.
    #[must_use]
    pub fn registers(&self) -> (u16, u16) {
        let y = if self.on {
            self.pulse.bldy(self.flash, self.level)
        } else {
            0
        };
        if y == 0 {
            (0, 0)
        } else {
            (BLDCNT_BRIGHTEN_BG1, y)
        }
    }
}

impl Default for PulseShadow {
    fn default() -> Self {
        Self::new()
    }
}
