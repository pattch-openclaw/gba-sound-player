//! `ui.rs` — what a button *means*: the action vocabulary and §5.3's map, as a declared table.
//!
//! This is the layer `keys.rs`'s header has asked for since 2026-11-18 (PR-3b review): the machine
//! — edges, debounce, autorepeat, the single posted slot — stays in [`crate::keys`] and keeps its
//! ignorance of screens; what a press *means* lives above it, where the context will live.
//!
//! **UI-1c is the move and nothing else.** The vocabulary and the two lookups are lifted out of
//! `keys.rs` with their behaviour unchanged, so no replay script moves and the audio path does not
//! notice (`ALBUM-UI.md` §9's rung table, §10 C3). **UI-1d** is what gives this module its subject —
//! panes, the chrome's ring, the zero state, the scene cycle — and what turns the constant below
//! into a pane-dependent dispatch. Until then [`action_for`] is the same pure function of one
//! frame's edges that `keys::now_playing_action` was, and the ROM's behaviour is bit-identical.
//!
//! ## Why a table and not an `if`-chain
//!
//! Two reasons, and the second is the one that matters for the ladder:
//!
//! - **Precedence is data.** A frame can carry more than one mapped edge (a thumb rolling across two
//!   buttons); the rule is "the first row wins", which is a property of the *declared order* rather
//!   than of the order someone happened to type the branches in. [`NOW_PLAYING`] and [`CURSOR`] are
//!   the declaration, [`Binding`] carries the buttons and the verb together, and the host gate
//!   asserts the table and the lookup agree row by row.
//! - **UI-1d replaces the lookup, not the table.** The focus model dispatches by pane (`Chrome` →
//!   the item table, `Scene` → the scene's `handle`). Keeping the now-playing map as a table now
//!   means that rung adds a *reader*, rather than having to first unpick an `if`-chain.
//!
//! Everything here is `const`, `no_std`, allocation-free and free of `agb`: the map is a pure
//! function of one mask, which is why the whole module is host-testable and why the vblank handler
//! can stamp an action without learning what a screen is.
//!
//! ## §5.3's map, as code
//!
//! | button | now playing ([`NOW_PLAYING`]) | track list / menu ([`CURSOR`]) |
//! |---|---|---|
//! | Start, A | [`Action::PauseToggle`] | (Phase 2: confirm) |
//! | Right, R | [`Action::NextTrack`] | [`Cursor::Down`] |
//! | Left, L | [`Action::PrevTrack`] | [`Cursor::Up`] |
//! | Down | [`Action::RestartTrack`] | [`Cursor::Down`] / page down |
//! | Select | [`Action::SelectScene`] | (none — §5.3's scene cycle, 2b PR-(3)) |
//! | Up | *(nothing, §5.3's `—`)* | [`Cursor::Up`] / page up |
//!
//! Two properties of that table are *rules*, not conveniences:
//!
//! - **Nothing is time-dependent.** There is no "Left twice within 3 s" chord: §4.4 replaced it with
//!   Down = restart precisely so no rule needs an audible-position ledger. The only frame counts in
//!   the input path are repeat and debounce, and neither changes *what* an edge means.
//! - **L + R + Start is the BIOS's**, never the application's: there is no [`Action`] for the chord,
//!   no row here produces one, and while all three are held [`crate::keys::Keys`] reports no events
//!   at all ([`crate::keys::SOFT_RESET_CHORD`]).
//!
//! Both lookups are exhaustive over [`crate::keys::BUTTON_MASK`] by construction (every row's mask is
//! a subset of it), and the host gate pins the rows' order rather than only their results — the
//! order *is* the precedence rule.

use crate::keys::{
    BTN_A, BTN_DOWN, BTN_L, BTN_LEFT, BTN_R, BTN_RIGHT, BTN_SELECT, BTN_START, BTN_UP,
};

/// One mapped verb while a track is playing (§5.3's "Now playing" column).
///
/// **This is the now-playing map, and it does not grow a variant per screen.** Menus get
/// [`Cursor`]; a screen that wants its own verbs gets its own `handle` (ALBUM-UI.md §3) reached
/// through the dispatcher UI-1d adds. Growing this enum per screen would put every screen's
/// vocabulary in the Input Dispatch path — the one place that has to stay small enough to run in a
/// vblank handler.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Start or A: pause ⇄ resume. The faded pause/resume itself is §4.4's (PR-3b-ii).
    PauseToggle,
    /// Right or R: next track, wrapping at the album ends.
    NextTrack,
    /// Left or L: previous track, wrapping at the album ends.
    PrevTrack,
    /// Down: restart the current track. An edge, never a repeat — see `keys::KeyFrame::repeated`.
    RestartTrack,
    /// Select: cycle the scene (§5.3, §5.2's scene registry). A presentation change, not a transport
    /// state — the card is `Select`-reachable and audio keeps playing (2b PR-(3), Q20 (ii): the
    /// registry order is `layout::SCENES` filtered to what the ROM implements).
    ///
    /// **UI-1d retires the binding, not the verb** (ALBUM-UI.md §1.5, C2): `L`/`R` cycle scenes and
    /// `Select` becomes unbound. This row is kept until that rung lands, because UI-1c changes no
    /// behaviour and no script.
    SelectScene,
}

/// The track list's cursor column (§5.3). Delivered for a *press* and, when a direction is held, for
/// a *repeat*; Phase 2 owns the list that consumes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cursor {
    /// Up, or Left.
    Up,
    /// Down, or Right.
    Down,
}

/// One row of [`NOW_PLAYING`]: the buttons that produce a verb, and the verb.
///
/// The two halves are declared together on purpose — a map that kept its buttons in one list and its
/// verbs in another is how "Right means next track" and "Right means cursor down" drift apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Binding {
    /// The button mask that produces [`Binding::action`]. Relative to `keys::BUTTON_MASK`.
    pub buttons: u16,
    /// The verb a press of any of those buttons performs.
    pub action: Action,
}

/// §5.3's now-playing map, **in precedence order** (the first row whose mask intersects wins).
///
/// Select is last on purpose: a transport button and Select on the same frame resolves to the
/// transport, because a scene change must never swallow a pause. That `_` row is the only one the
/// ordering protects today; the rest is the table's reading order.
pub const NOW_PLAYING: [Binding; 5] = [
    Binding {
        buttons: BTN_START | BTN_A,
        action: Action::PauseToggle,
    },
    Binding {
        buttons: BTN_RIGHT | BTN_R,
        action: Action::NextTrack,
    },
    Binding {
        buttons: BTN_LEFT | BTN_L,
        action: Action::PrevTrack,
    },
    Binding {
        buttons: BTN_DOWN,
        action: Action::RestartTrack,
    },
    Binding {
        buttons: BTN_SELECT,
        action: Action::SelectScene,
    },
];

/// One row of [`CURSOR`]. Movement only — no `Confirm`, no `Back`: §5.3 gives Start/A "confirm" and
/// B "back" *in a list*, and both belong to the screen that has something to confirm (UI-1d).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CursorBinding {
    /// The button mask that produces [`CursorBinding::cursor`].
    pub buttons: u16,
    /// The cursor step those buttons perform.
    pub cursor: Cursor,
}

/// §5.3's track-list cursor map, in precedence order. Down/Right precede Up/Left, so a thumb
/// straddling both axes reads as "down" rather than as an ambiguous frame.
pub const CURSOR: [CursorBinding; 2] = [
    CursorBinding {
        buttons: BTN_DOWN | BTN_RIGHT,
        cursor: Cursor::Down,
    },
    CursorBinding {
        buttons: BTN_UP | BTN_LEFT,
        cursor: Cursor::Up,
    },
];

/// What a mask of freshly pressed buttons means while a track is playing.
///
/// "Freshly pressed" is [`crate::keys::KeyFrame::pressed`] — an edge, never the held set and never a
/// repeat — so the answer is a pure function of one frame and needs no clock. `const` so the map is
/// also checkable at compile time, and a linear scan over five rows so the declared order is the
/// precedence rule rather than a branch order.
#[must_use]
pub const fn action_for(pressed: u16) -> Option<Action> {
    let mut i = 0;
    while i < NOW_PLAYING.len() {
        if pressed & NOW_PLAYING[i].buttons != 0 {
            return Some(NOW_PLAYING[i].action);
        }
        i += 1;
    }
    None
}

/// The track-list cursor step for a mask of freshly pressed (or repeated) buttons, if any.
#[must_use]
pub const fn cursor_for(pressed: u16) -> Option<Cursor> {
    let mut i = 0;
    while i < CURSOR.len() {
        if pressed & CURSOR[i].buttons != 0 {
            return Some(CURSOR[i].cursor);
        }
        i += 1;
    }
    None
}

// The one invariant the table needs and cannot state in its own type: every row is reachable, i.e.
// no row's mask is empty (an empty mask would match *every* frame and swallow the rows after it).
const _: () = {
    let mut i = 0;
    while i < NOW_PLAYING.len() {
        assert!(
            NOW_PLAYING[i].buttons != 0,
            "a now-playing row has no buttons"
        );
        i += 1;
    }
    let mut j = 0;
    while j < CURSOR.len() {
        assert!(CURSOR[j].buttons != 0, "a cursor row has no buttons");
        j += 1;
    }
};
