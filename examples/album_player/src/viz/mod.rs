//! `VIZ` (ALBUM-PLAYER.md §8): what every visualiser shares. The visualiser **scenes** are not here:
//! each is a file in `ui/scene/` (the meter is `ui/scene/meter.rs`), beside the list, owning its model
//! and its drawing. This module is the plumbing they all stand on.
//!
//! **The rule it keeps: draw once, animate registers.** A changed map cell costs ~489 c, so nothing in
//! `VIZ` rewrites tiles during playback. A scene draws its picture once on entry; after that only
//! palette entries and the colour-effect registers move, and only from VBlank.
//!
//! **The data path, once a video frame:**
//!
//! 1. [`feed::Feed`] turns the album position into one [`Reading`] — `loud` at the playing tick, whether
//!    a beat fell since the last reading, and how many video frames that spans. It knows the timeline
//!    (`ALVZ1`, through the [`feed::Timeline`] trait) and the transport's one rule (paused reads silence),
//!    and nothing about any scene.
//! 2. `ui::scene::live::Live` hands that reading to the visualiser scene on screen, which writes its
//!    colours into the shadow's [`shadow::PaletteRun`], and to the [`pulse`], which writes its own half.
//! 3. The vblank handler presents the [`shadow::Shadow`] ([`arm::present`]); after agb's commit, which
//!    rewrites the blend registers, the surface puts them back ([`arm::republish`]) — the same
//!    "re-publish after any commit" rule `CHROME-OBJ` keeps for OAM (§11 note (5), ruling 1).
//!
//! A reading is a few bytes and `Copy`; a scene is static-dispatched (`match`, no `dyn`), so a second
//! visualiser scene costs its own work and nothing in the plumbing. Its contract is the meter's:
//! `react(&mut self, &Reading, &mut PaletteRun)`, a file in `ui/scene/`, and one arm in `live.rs`.
//!
//! **The backdrop** (R3, [`backdrop`]) is the one visualiser that is not a scene: an authored picture
//! on BG3 behind every scene, drawn once at boot and moved by `BG3HOFS` from VBlank. An album asks for
//! it with `[viz] backdrop = "<name>"` and gets nothing on BG3 otherwise ([`BACKDROP`]).

use crate::layout;

pub mod backdrop;
pub mod feed;
pub mod pulse;
pub mod shadow;

#[cfg(target_arch = "arm")]
pub mod arm;

pub use backdrop::{Motion, Speed};
pub use feed::Reading;
// The generated `assets.rs` names `crate::viz::Style`, `crate::viz::Pulse`, `crate::viz::Speed` and
// `crate::viz::Motion`.
pub use pulse::Pulse;

// ---------------------------------------------------------------------------------------------
// The album's choices (`[viz]` in the album file, baked into `assets::VIZ_STYLE`).
// ---------------------------------------------------------------------------------------------

/// The album's visualiser, as baked.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Style {
    pub cover_pulse: Pulse,
    /// How fast the backdrop drifts (`[viz] backdrop_speed`); unused without a backdrop.
    pub backdrop_speed: Speed,
    /// How far a beat brightens the backdrop (`[viz] backdrop_pulse`); unused without a backdrop.
    pub backdrop_pulse: Pulse,
    /// How the backdrop moves (`[viz] backdrop_motion`): with the music, or at a steady rate; unused
    /// without a backdrop.
    pub backdrop_motion: Motion,
}

impl Style {
    /// What an album file that names no style key gets.
    pub const OFF: Style = Style {
        cover_pulse: Pulse::Off,
        backdrop_speed: Speed::Normal,
        backdrop_pulse: Pulse::Off,
        backdrop_motion: Motion::Music,
    };
}

/// Whether this album draws a backdrop on BG3 (`[viz] backdrop`). With one, the region's backing
/// tile is transparent (`chrome::TILES[FILL_SCENE]`), so the backdrop *is* the backing.
pub const BACKDROP: bool = crate::assets::HAS_BACKDROP;

const _: () = assert!(
    ENABLED || !BACKDROP,
    "a backdrop without [viz] streams: the bake refuses this (`viz-style-without-streams`)"
);

/// Whether this album opted into the visualiser (`[viz] streams`). Without it the meter is out of the
/// ring, nothing is presented, and the bake refuses every style key.
pub const ENABLED: bool = crate::assets::HAS_VIZ;

/// This album's choices.
pub const STYLE: Style = crate::assets::VIZ_STYLE;

const _: () = assert!(
    ENABLED || matches!(STYLE.cover_pulse, Pulse::Off),
    "a cover pulse without [viz] streams: the bake refuses this (`viz-style-without-streams`)"
);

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

/// The `k`-th bank of the spec's `viz` palette role. A visualiser scene takes its bank from here.
#[must_use]
pub const fn bank(k: usize) -> u8 {
    let mut i = 0;
    while i < layout::PALETTE.len() {
        if streq(layout::PALETTE[i].role, "viz") {
            return layout::PALETTE[i].banks[k];
        }
        i += 1;
    }
    panic!("the spec declares no `viz` palette role");
}

// ---------------------------------------------------------------------------------------------
// Palette maths a palette-animated scene shares.
// ---------------------------------------------------------------------------------------------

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
