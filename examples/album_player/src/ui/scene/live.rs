//! `ui/scene/live.rs` — the scenes that react to the `VIZ` feed, and the one place a reading is routed
//! to them.
//!
//! The main loop takes one [`Reading`] a video frame from `viz::feed::Feed` and gives it to [`Live`]
//! with the scene on screen. [`Live::react`] does two things and only these:
//!
//! - **the on-screen visualiser scene reacts**, writing into the shadow's palette run. Only the scene
//!   that is up runs: a scene off screen costs nothing, and the run belongs to whichever is up. On
//!   entering one, its model starts fresh, so no stale level or peak is shown from the last visit and
//!   its first reading always publishes.
//! - **the cover pulse reacts**, on every frame, because it is an overlay on the cover scenes rather
//!   than a scene of its own. **The backdrop** (R3) reads the same level and kick in the vblank
//!   handler, so it has no line here.
//!
//! A new visualiser scene is a file beside `meter.rs`, a field here, and one `match` arm. Dispatch is
//! static, so the plumbing costs the same with one scene or five.

use crate::surface::SceneId;
use crate::viz::{Reading, Style, shadow::Shadow};

use super::meter::Meter;

/// The visualiser scenes' models, and which scene was up at the last reading.
#[derive(Clone, Copy, Debug)]
pub struct Live {
    style: Style,
    up: Option<SceneId>,
    pub meter: Meter,
}

impl Live {
    #[must_use]
    pub const fn new(style: Style) -> Self {
        Self {
            style,
            up: None,
            meter: Meter::new(),
        }
    }

    /// One reading, with `scene` on screen and `cover_shown` true when that scene shows the cover.
    pub fn react(
        &mut self,
        scene: SceneId,
        cover_shown: bool,
        reading: &Reading,
        shadow: &mut Shadow,
    ) {
        let entered = self.up != Some(scene);
        self.up = Some(scene);
        // One arm per visualiser scene; every other scene has no live view.
        if let SceneId::Meter = scene {
            if entered {
                self.meter = Meter::new();
            }
            self.meter.react(reading, &mut shadow.palette);
        }
        // The pulse's level and onset kick are also what the backdrop (R3) reads, in the handler, so
        // the backdrop has no line here and costs this per-frame share nothing.
        shadow
            .pulse
            .react(self.style.cover_pulse, reading, cover_shown);
    }
}
