//! `ui/scene/list.rs` — the track list (A11, `LIST`): the first scene kind with interaction.
//!
//! **Sparse on purpose, and load-bearing anyway.** The list is the only scene `layout_spec.toml`
//! declares with `focus = "items"`, so it is the only kind that can take the focus — which is why the
//! pane handoff, the ring's neighbour, and every one of `ALBUM-UI.md` §1's movement rules can be
//! *witnessed* here while the region still shows a cover. What this file has today is the **row model**:
//! a row count, a remembered cursor (R5), and the declared edge policy (R4). What it does not have yet,
//! because `LIST` owns them:
//!
//! - **`paint`** — the rows, the now-playing mark, the fit/elision rules (§5.5), which live in
//!   `surface.rs` for every scene and will grow a `paint_list` there;
//! - **`A` on a row** — §1.6's *only* scene activation that reaches the transport (the retarget), and
//!   F12/F14's deferred-target rule (U14/U16);
//! - **the scroll offset** — §1.7's second kind of model state; a cursor is not yet a window.
//!
//! Until those land, `handle` answers `Ignored` to `Activate` — honestly, because there is no transport
//! retarget to perform yet — and the row arithmetic below is what the list (`LIST`) inherits rather than
//! rewrites. The `rows` count is the **album's** `n_tracks` when the shell supplies it (`LIST`); the host
//! legs supply small counts to exercise both edge policies.

use super::super::{Action, Context, Edge, Handled, Nav};

/// The list's model state: how many rows, and which one the cursor is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct List {
    rows: usize,
    cursor: usize,
}

impl List {
    /// An empty list — no album loaded yet, and the state a host leg starts from before `with_rows`.
    #[must_use]
    pub const fn new() -> Self {
        Self { rows: 0, cursor: 0 }
    }

    /// A list of `rows` rows, cursor at the first. The shell passes the album's `n_tracks`; the host
    /// legs pass the same number a future album would, so the edge rules are exercised at more than one
    /// size.
    #[must_use]
    pub const fn with_rows(rows: usize) -> Self {
        Self { rows, cursor: 0 }
    }

    /// §3's `items()`: `ALBM1`'s track count, never a spec constant (§6's `scene-items-not-derived`).
    #[must_use]
    pub const fn items(&self) -> usize {
        self.rows
    }

    /// The remembered row (R5).
    #[must_use]
    pub const fn cursor(&self) -> usize {
        self.cursor
    }

    /// §3's `enter`: a remembered cursor wins on re-entry (R5), clamped so a shorter album cannot focus
    /// a row that is not there. The declared `enter` policy (`now_playing`, §1.6) is what a *cold* entry
    /// uses; it is `LIST`'s, because it reads the transport's current track.
    pub fn enter(&mut self, _ctx: &Context) -> usize {
        self.cursor = clamp(self.cursor, self.rows);
        self.cursor
    }

    /// §3's `handle`, for the pane-local actions the shell routes here: `Nav` and `Activate`.
    ///
    /// Rows only: a 1-D list has no horizontal axis, so `Left`/`Right` are `Ignored` — the canonical
    /// case for that answer, and never a fall-through to the chrome (R1, U11). A step past either end
    /// follows the scene's declared `edge` (R4): `ExitToChrome` asks the shell for the handoff, `Wrap`
    /// rolls over.
    pub fn handle(&mut self, action: Action, ctx: &Context) -> Handled {
        match action {
            Action::Nav(nav) => self.step(nav, ctx),
            // §1.6's row activation: the transport retarget, which `LIST` and F12/F14 own. `Ignored`
            // rather than a guess, because there is nothing to retarget yet.
            Action::Activate => Handled::Ignored,
            // The shell routes the global keys itself; these never arrive. Answering rather than
            // panicking keeps this a total function of §3's inputs.
            Action::Back | Action::TransportToggle | Action::ScenePrev | Action::SceneNext => {
                Handled::Ignored
            }
        }
    }

    /// One row step, with R4's declared edge policy.
    fn step(&mut self, nav: Nav, ctx: &Context) -> Handled {
        if self.rows == 0 {
            return Handled::Ignored;
        }
        let last = self.rows - 1;
        let next = match nav {
            Nav::Left | Nav::Right => return Handled::Ignored,
            Nav::Up => {
                if self.cursor == 0 {
                    match ctx.edge {
                        Edge::Wrap => last,
                        Edge::ExitToChrome => return Handled::Leave,
                    }
                } else {
                    self.cursor - 1
                }
            }
            Nav::Down => {
                if self.cursor >= last {
                    match ctx.edge {
                        Edge::Wrap => 0,
                        Edge::ExitToChrome => return Handled::Leave,
                    }
                } else {
                    self.cursor + 1
                }
            }
        };
        self.cursor = next;
        Handled::Handled(next)
    }
}

impl Default for List {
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
