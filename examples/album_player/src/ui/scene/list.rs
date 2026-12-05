//! `ui/scene/list.rs` — the track list (A11, `LIST`): the first scene kind with interaction.
//!
//! The list is the one scene `layout_spec.toml` declares with `focus = "items"`, so it is the one
//! kind that can take the focus. This file is its **model**: the row count (`ALBM1`'s `n_tracks`),
//! the remembered cursor (R5), the scroll offset (§1.7), and the declared edge (R4).
//! [`crate::surface::Surface::paint_list`] draws the window; the shell composes the titles and the
//! now-playing mark.
//!
//! **Cold entry vs re-entry.** The list declares `enter = "first"` (ruled 2026-12-05): the first
//! time the pane takes the list's focus it starts at the **first row**, whatever the transport is
//! playing — the now-playing row is a `*` mark, not the cursor. Once the list has been entered, the
//! remembered cursor wins (R5) — that is what `entered` records.
//!
//! **A row activation** is §1.6's only scene activation that reaches the transport: `A` asks the
//! shell to retarget to this row ([`super::super::Command::Track`]). `previous`'s *target choice* is
//! the shell's (F12); this file says *which* row the listener chose.
//!
//! **The window** is the declared `text_rows` (`LIST_WINDOW`), not a number here: D9's rule is that
//! a screen's geometry is derived once, and the list is the first scene to scroll under one. A cursor
//! move keeps the cursor inside that window; a re-entry keeps the scroll too.

use super::super::{Action, Command, Context, Edge, Handled, Nav};
use crate::surface::LIST_WINDOW;

/// The list's model state: how many rows, which one the cursor is on, and where the window starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct List {
    rows: usize,
    cursor: usize,
    scroll: usize,
    entered: bool,
}

impl List {
    /// An empty list — no album loaded yet, and the state a host leg starts from before `with_rows`.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            rows: 0,
            cursor: 0,
            scroll: 0,
            entered: false,
        }
    }

    /// A list of `rows` rows, cursor at the first and not yet entered. The shell passes the album's
    /// `n_tracks`; the host legs pass the same number a future album would, so the edge rules are
    /// exercised at more than one size.
    #[must_use]
    pub const fn with_rows(rows: usize) -> Self {
        Self {
            rows,
            cursor: 0,
            scroll: 0,
            entered: false,
        }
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

    /// The first visible row (the window's scroll offset, §1.7).
    #[must_use]
    pub const fn scroll(&self) -> usize {
        self.scroll
    }

    /// The shell's album changed size: keep the cursor and the scroll inside it. Deliberately does
    /// **not** reset `entered` — a re-bake is not a re-entry, and R5's remembered cursor still wins.
    pub fn set_rows(&mut self, rows: usize) {
        self.rows = rows;
        self.cursor = clamp(self.cursor, rows);
        self.clamp_scroll();
    }

    /// §3's `enter`: a remembered cursor wins on re-entry (R5); a cold entry follows the declared
    /// `enter = "first"` policy and starts at row 0. Either way the window is moved so the cursor is
    /// visible. The transport's position is deliberately **not** consulted: the now-playing row is
    /// the caller's mark, and a first entry that jumped to it would be a second, unexplained cursor
    /// (ruled 2026-12-05).
    pub fn enter(&mut self, _ctx: &Context) -> usize {
        if self.entered {
            self.cursor = clamp(self.cursor, self.rows);
        } else {
            self.cursor = 0;
            self.entered = true;
        }
        self.ensure_visible();
        self.cursor
    }

    /// §3's `handle`, for the pane-local actions the shell routes here: `Nav` and `Activate`.
    ///
    /// Rows only: a 1-D list has no horizontal axis, so `Left`/`Right` are `Ignored` — the canonical
    /// case for that answer, and never a fall-through to the chrome (R1, U11). A step past either end
    /// follows the scene's declared `edge` (R4): `ExitToChrome` asks the shell for the handoff,
    /// `Wrap` rolls over.
    pub fn handle(&mut self, action: Action, ctx: &Context) -> Handled {
        match action {
            Action::Nav(nav) => self.step(nav, ctx),
            // §1.6's row activation: retarget the transport to this row. The shell performs it
            // through its ordinary hand-off, so "restart this track" and "open that track" are one
            // operation with a different index (§Command::Track).
            Action::Activate => {
                if self.rows == 0 {
                    Handled::Ignored
                } else {
                    Handled::Command(Command::Track(self.cursor))
                }
            }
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
        self.ensure_visible();
        Handled::Handled(next)
    }

    /// Keep the cursor inside the declared window: a window larger than the list shows everything
    /// from row 0, and the scroll never points past `rows - window` (the largest first row that still
    /// fills the window).
    fn ensure_visible(&mut self) {
        if self.rows <= LIST_WINDOW {
            self.scroll = 0;
            return;
        }
        if self.cursor < self.scroll {
            self.scroll = self.cursor;
        } else if self.cursor >= self.scroll + LIST_WINDOW {
            self.scroll = self.cursor + 1 - LIST_WINDOW;
        }
        self.clamp_scroll();
    }

    fn clamp_scroll(&mut self) {
        let max = self.rows.saturating_sub(LIST_WINDOW);
        if self.scroll > max {
            self.scroll = max;
        }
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
