//! `ui::scene.rs` — the scene **pane**: its remembered row, and the handler that owns its own navigation.
//!
//! **This is the seam UI-2 fills, and the reason it is a file of its own.** Every implemented scene has
//! `items() == 0` today (`art`, `title_card`, `blank`), so [`Scene::handle`] answers `Ignored` and the
//! only navigation it can express is the shell's: `Up` from the chrome enters at [`Scene::enter`]'s row,
//! and a step past the end leaves per the declared `edge`. When the list lands, **this file becomes
//! `ui/scene/mod.rs` and each scene kind gets `ui/scene/<kind>.rs`** behind a `SceneState` enum (U8:
//! an enum, never a trait object), so a new scene adds a file and a variant — it never adds an arm to
//! [`super::Ui::dispatch`].
//!
//! What a scene owes the shell is `ALBUM-UI.md` §3's contract, in the shell's terms here: `items` and
//! `edge` arrive in [`super::Context`] (the declaration), `enter` is the cold/re-entry row, `leave` is
//! the notification (§1.6 — it is not a veto), and `handle` returns [`super::Handled`].
//!
//! Everything here is `const`, `no_std`, allocation-free and reads no register.

use super::{Action, Context, Edge, Handled, Nav};

/// The scene pane (§3): its remembered row, and the handler that owns its own navigation.
///
/// **This is the seam UI-2 fills.** Every implemented scene has `items() == 0` today (`art`,
/// `title_card`, `blank`), so [`Scene::handle`] answers `Ignored` for everything and the *only*
/// navigation it can express is the shell's: `Up` from the chrome enters at [`Scene::enter`]'s row and
/// a step past the end leaves per the declared `edge`. When the list lands, `SceneState` replaces this
/// struct's bodies — rows become real, `Activate` reaches the transport (`Handled::Command`), and a
/// 2-D grid or a lyrics page says `Ignored` to axes it does not have. **A scene never gains an arm in
/// [`Ui::dispatch`]**; that is the whole point of the split (§5.2's layer table, §12's no per-screen
/// key maps).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scene {
    /// The remembered row (R5). A scene that declares `enter = "first"` still starts here on
    /// re-entry — the policy is for a *cold* entry (§1.6), which is UI-2's.
    item: usize,
}

impl Scene {
    /// Row 0, nothing visited yet.
    #[must_use]
    pub const fn new() -> Self {
        Self { item: 0 }
    }

    /// The remembered row (R5).
    #[must_use]
    pub const fn remembered(&self) -> usize {
        self.item
    }

    /// §3's `enter`: the row that takes the focus when the pane is handed over. A **remembered** row
    /// wins on re-entry (R5); the declared `enter` policy is what a cold entry uses, and that is UI-2's
    /// (§1.6). Clamped, so a scene that shrank cannot focus a row that is not there.
    pub fn enter(&mut self, ctx: &Context) -> usize {
        self.item = clamp(self.item, ctx.items);
        self.item
    }

    /// §1.6's `leave`: a notification, not a veto. The cursor is kept (R5) — a scene that wants
    /// "`B` resets" declares it, and that observation is UI-2's.
    pub const fn leave(&mut self) {}

    /// §3's `handle`, for the pane-local actions the shell routes here: `Nav` and `Activate`.
    ///
    /// The scene owns its own navigation (R4): rows here, and a horizontal axis is `Ignored` rather
    /// than being handed to the chrome (U11). `Back` is **not** routed: §1.4 makes it the shell's pane
    /// handoff, and §1.6's "`B` resets" is an observation a scene declares (UI-2).
    pub fn handle(&mut self, action: Action, ctx: &Context) -> Handled {
        match action {
            Action::Nav(nav) => self.step(nav, ctx),
            // §1.6: the only activation that reaches the transport from a scene, and it is the list's
            // row retarget (UI-2, F12/F14). No implemented scene has a row yet.
            Action::Activate => Handled::Ignored,
            // The shell routes the global keys itself; these never arrive, and answering `Ignored`
            // rather than panicking keeps this a total function of the contract's inputs.
            Action::Back | Action::TransportToggle | Action::ScenePrev | Action::SceneNext => {
                Handled::Ignored
            }
        }
    }

    /// One row step, and R4's declared edge policy.
    fn step(&mut self, nav: Nav, ctx: &Context) -> Handled {
        if ctx.items == 0 {
            return Handled::Ignored;
        }
        let last = ctx.items - 1;
        let next = match nav {
            // A 1-D list has no horizontal axis. The canonical `Ignored` (§3).
            Nav::Left | Nav::Right => return Handled::Ignored,
            Nav::Up => {
                if self.item == 0 {
                    match ctx.edge {
                        Edge::Wrap => last,
                        Edge::ExitToChrome => return Handled::Leave,
                    }
                } else {
                    self.item - 1
                }
            }
            Nav::Down => {
                if self.item >= last {
                    match ctx.edge {
                        Edge::Wrap => 0,
                        Edge::ExitToChrome => return Handled::Leave,
                    }
                } else {
                    self.item + 1
                }
            }
        };
        self.item = next;
        Handled::Handled(next)
    }
}

impl Default for Scene {
    fn default() -> Self {
        Self::new()
    }
}

const fn clamp(i: usize, n: usize) -> usize {
    if i >= n {
        if n == 0 { 0 } else { n - 1 }
    } else {
        i
    }
}
