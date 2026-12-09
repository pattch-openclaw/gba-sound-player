//! `ui/scene/list.rs` — the track list (A11, `LIST`): the first scene kind with interaction.
//!
//! The list is the one scene `layout_spec.toml` declares with `focus = "items"`, so it is the one kind
//! that can take the focus. This file is the whole of it: the **model** (the row count, which is
//! `ALBM1`'s `n_tracks`; the remembered cursor, R5; the scroll offset, §1.7; the declared edge, R4) and
//! the **drawing** of what that model shows ([`paint`], [`Window`], [`Marks`]).
//!
//! **Where the drawing lives, and why it is here.** A list's picture *is* its model — which row is the
//! cursor, which row is playing, where the window starts — so the two cannot live in separate files
//! without one of them knowing the other's business. `surface.rs` is asked for cells and nothing else:
//! [`surface::TextRow`] gives a row of a declared element and [`surface::Mark`] says what a mark
//! *means*; what the list decides is which rows exist, which column each mark sits in, and which
//! titles to show. The row's glyph, palette bank and elision rule stay in the drawer, so a marker that
//! becomes a sprite or a BG-paint is a change in `surface.rs` and not here (§5.2's split).
//!
//! **Cold entry vs re-entry.** The list declares `enter = "first"` (ruled 2026-12-05): the first time
//! the pane takes the list's focus it starts at the **first row**, whatever the transport is playing —
//! the now-playing row is a `*` mark, not the cursor. The policy is read from the declaration into
//! [`Context::enter`] and honoured for all four of its values, because a declared vocabulary this
//! model ignored would be a scene entering somewhere its author did not write. Once the list has been
//! entered, the remembered cursor wins (R5) — that is what `entered` records.
//!
//! **A row activation** is §1.6's only scene activation that reaches the transport: `A` asks the
//! shell to retarget to this row ([`super::super::Command::Track`]). `previous`'s *target choice* is
//! the shell's (F12); this file says *which* row the listener chose.
//!
//! **The window** is the declared `text_rows` (`LIST_WINDOW`), not a number here: D9's rule is that
//! a screen's geometry is derived once, and the list is the first scene to scroll under one. A cursor
//! move keeps the cursor inside that window; a re-entry keeps the scroll too. The one place `scroll`
//! becomes a window row is [`track_at`] and [`Marks::at`] — in this file, because it is this model's
//! coordinate system.

use super::super::{Action, Command, Context, Edge, Enter, Handled, Nav};
use crate::surface::{self, LIST_WINDOW};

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
    /// `enter` policy, which the shell read off the registry into [`Context::enter`]. Either way the
    /// window is moved so the cursor is visible.
    ///
    /// The four policies are the bake's vocabulary (`scene-enter-not-a-policy`), and all four are
    /// honoured here rather than the one this spec happens to declare. A cold `now_playing` entry is
    /// the one that reads the transport: the list declares `first` (ruled 2026-12-05), so on this tree
    /// the transport's position never picks a cursor — the now-playing row is the caller's `*` mark.
    pub fn enter(&mut self, ctx: &Context) -> usize {
        if self.entered {
            self.cursor = clamp(self.cursor, self.rows);
        } else {
            self.cursor = match ctx.enter {
                Enter::NowPlaying => clamp(ctx.now_playing, self.rows),
                Enter::First => 0,
                Enter::Last => clamp(self.rows.saturating_sub(1), self.rows),
                // "Whatever the scene still had" — for a cold entry that is its first row, which is
                // also what the scene has not forgotten.
                Enter::Remembered => self.cursor,
            };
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
            Action::Back
            | Action::TransportToggle
            | Action::ScenePrev
            | Action::SceneNext
            | Action::BackdropToggle => Handled::Ignored,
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

// ---------------------------------------------------------------------------------------------
// The window: what the list shows, and the drawing that says so
// ---------------------------------------------------------------------------------------------

/// The list's columns, in cells from a row's left edge: [`MARK_COLUMNS`] marker columns, then the
/// title. **This scene's** layout, not the drawer's: `surface` is told a mark is a mark, and only here
/// is it decided that the cursor and the playing row take *different* columns so one row can carry
/// both. Public because it is the list's layout *contract*: a witness that asks "does the title begin
/// after the marker area?" asks it here rather than re-typing the number.
pub const MARK_COLUMNS: usize = 2;

/// The marker area has to fit inside the box the declaration gives the list, and every mark the
/// drawer knows has to have a column in it. Both are the kind of thing that should fail the build,
/// not a scene that quietly draws its third indicator one column too far right.
const _: () = assert!(MARK_COLUMNS >= surface::Mark::ALL.len());
const _: () = assert!(MARK_COLUMNS < crate::layout::ELEMENTS[surface::LIST].wt as usize);

/// Which column a mark takes. A fact about this list's layout, not about a frame: a new kind of
/// indicator is a variant in [`surface::Mark`], an arm here, and an arm in [`Marks::row`].
#[must_use]
pub const fn mark_column(mark: surface::Mark) -> usize {
    match mark {
        surface::Mark::Focus => 0,
        surface::Mark::Current => 1,
    }
}

/// The absolute track a window row shows.
///
/// The window mapping in one place, because `scroll` is this model's coordinate system: the shell names
/// titles through this and never adds `scroll` to a row index itself. The caller bounds the result — a
/// window that runs past the end of the list is real (a short album) and those rows have no title.
#[must_use]
pub const fn track_at(scroll: usize, row: usize) -> usize {
    scroll + row
}

/// Which visible row carries which kind of mark, in **window-local** rows (`0..LIST_WINDOW`).
///
/// Two optional rows rather than a list of positions, because these are the two facts a list can be
/// asked to show and they are independent: a cursor exists only while a pane holds the scene focus, and
/// the playing row exists whether or not it is the cursor's row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Marks {
    /// The focused row — `None` when the scene pane does not hold the focus (R8's zero state, or the
    /// chrome focused). A cursor mark with no focus is a lie: the bug the 2026-12-05 review found.
    pub focus: Option<usize>,
    /// The row of the track being played, `None` when there is none.
    pub current: Option<usize>,
}

impl Marks {
    /// No marks: an unfocused pane over an album with no current track.
    #[must_use]
    pub const fn none() -> Self {
        Self {
            focus: None,
            current: None,
        }
    }

    /// The window-local rows for the **absolute** rows the model and the transport hold.
    ///
    /// A mark scrolled out of the window is absent, not clamped to its edge: a `*` pinned to the
    /// bottom row would say the wrong track is playing.
    #[must_use]
    pub const fn at(scroll: usize, focus: Option<usize>, current: Option<usize>) -> Self {
        Self {
            focus: in_window(scroll, focus),
            current: in_window(scroll, current),
        }
    }

    /// Which window-local row carries this **kind** of mark, if any: the mapping from a mark to the
    /// fact that backs it. It sits beside [`mark_column`] on purpose — a new kind of indicator has to
    /// say both which row it comes from and which column it takes, or it does not build.
    #[must_use]
    pub const fn row(&self, mark: surface::Mark) -> Option<usize> {
        match mark {
            surface::Mark::Focus => self.focus,
            surface::Mark::Current => self.current,
        }
    }
}

/// `row` as a window row, or `None` when it is outside the window that starts at `scroll`.
const fn in_window(scroll: usize, row: Option<usize>) -> Option<usize> {
    match row {
        Some(row) if row >= scroll && row - scroll < LIST_WINDOW => Some(row - scroll),
        _ => None,
    }
}

/// One visible window of the list: the titles on screen and the marks on them, both in **window-local**
/// rows.
///
/// This is the list's own input type, not the surface's. [`surface::TextRow`] takes a row of a declared
/// element, an indent, a string and marks by meaning, and knows nothing about tracks; the shell builds
/// a `Window` from the model and the transport, and [`paint`] draws it.
pub struct Window<'a> {
    /// One title per row, `""` past the album's end.
    pub titles: [&'a str; LIST_WINDOW],
    /// The marks on those rows.
    pub marks: Marks,
}

impl Window<'_> {
    /// An empty window: what a list with no rows draws.
    #[must_use]
    pub const fn empty() -> Self {
        Self {
            titles: [""; LIST_WINDOW],
            marks: Marks::none(),
        }
    }
}

/// Draw the whole window: every row of the declared `list` element, backed opaquely, with its title
/// and its marks.
///
/// This is a **scene** repaint rather than an element diff — §5.1's changed-cell rule is the
/// foreground's, and a scene paint is one rectangle that UI-5 schedules and spreads (§9.2). The row
/// geometry, a mark's glyph, its palette bank and §5.5's elision all belong to [`surface::TextRow`];
/// which rows exist, which columns marks take and which titles to show belong here.
pub fn paint(writes: &mut surface::Writes, window: &Window<'_>) {
    writes.clear();
    let mut row = 0;
    while row < LIST_WINDOW {
        let line = surface::TextRow::line(surface::LIST, row);
        // One entry per kind the drawer knows, so a new kind is drawn the day it is named — and
        // `mark_column` / `Marks::row` refuse to compile until it is given a column and a fact.
        let mut marks = [None; surface::Mark::ALL.len()];
        let mut at = 0;
        while at < surface::Mark::ALL.len() {
            let mark = surface::Mark::ALL[at];
            marks[at] = mark_at(window.marks.row(mark), row, mark);
            at += 1;
        }
        line.draw(writes, MARK_COLUMNS, window.titles[row], marks);
        row += 1;
    }
}

/// The mark for this row, if this kind is on `row` — at the column this list gives it.
const fn mark_at(
    marked: Option<usize>,
    row: usize,
    mark: surface::Mark,
) -> Option<surface::MarkAt> {
    match marked {
        Some(r) if r == row => Some(surface::MarkAt {
            col: mark_column(mark),
            mark,
        }),
        _ => None,
    }
}
