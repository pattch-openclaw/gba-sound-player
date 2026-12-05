//! `ui::chrome.rs` — the chrome **pane**: its ring, its remembered item, and what its items do.
//!
//! **Not `crate::chrome`**, which is the band's *art* (the authored tiles, `transport_icon`, the
//! carets). This file is the band's *interaction*: one 8 px row of three declared items
//! (`layout::ITEM_SLOTS`), the ring that walks them (R2), the remembered position the focus returns to
//! (R5), and `Activate`'s answer — the verb the focused item declares.
//!
//! It exists so that [`super::Ui`] is a router rather than a dispatcher with a branch per pane: the
//! chrome answers its own questions here, and a scene answers its own in [`super::scene`]. The one
//! thing it does **not** own is the vertical axis: R3 says the chrome has no `Up`/`Down`, so
//! [`Chrome::nav`] answers `None` and the shell decides (that is §1.4's transfer axis, a decision
//! about *both* panes).
//!
//! Everything here is `const`, `no_std`, allocation-free and reads no register: the ring is arithmetic
//! on `layout::ITEM_SLOTS.len()`, and the verb is a compile-time parse of the item's `activate` string.

use super::{Command, Handled, Nav, Verb};
use crate::layout;

/// The chrome pane (§4.1): its remembered item, its ring, and the verb its focused item performs.
///
/// **Why this is a type rather than three methods on [`Ui`].** Every pane-local decision the chrome
/// makes — the ring step (R2), where `Activate` goes, what "remembered" means (R5) — lives here, and
/// the same three questions are asked of a scene at [`Scene`]. `Ui` then has no per-pane branches
/// beyond routing, which is what keeps the dispatcher from growing an arm per scene: a new scene
/// fills in [`Scene`]'s bodies (`LIST`'s `SceneState`), it does not add a `match` arm here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chrome {
    /// The remembered item (R5): where `Back` and a scene's `ExitToChrome` edge return to.
    cursor: usize,
}

impl Chrome {
    /// The ring at its first item, nothing remembered yet.
    #[must_use]
    pub const fn new() -> Self {
        Self { cursor: 0 }
    }

    /// The remembered item (R5).
    #[must_use]
    pub const fn cursor(&self) -> usize {
        self.cursor
    }

    /// Remember `item` as the chrome's position. **The one writer**, so "remembered" cannot drift
    /// from "last focused" (R5) the way two hand-written assignments would.
    pub fn remember(&mut self, item: usize) -> usize {
        self.cursor = item;
        item
    }

    /// One ring step (R2). The chrome has **no vertical axis** (R3): `Up`/`Down` are not this pane's
    /// business, so they answer `None` and the shell decides (the transfer axis is §1.4's).
    #[must_use]
    pub fn nav(&self, nav: Nav) -> Option<usize> {
        let n = layout::ITEM_SLOTS.len();
        match nav {
            Nav::Left => Some(prev_item(self.cursor, n)),
            Nav::Right => Some(next_item(self.cursor, n)),
            Nav::Up | Nav::Down => None,
        }
    }

    /// `Activate`: the focused item's own verb, from its declared `activate` (§4.1, §6's closed
    /// vocabulary). Nothing to activate in the zero state is the shell's check, not this pane's.
    #[must_use]
    pub fn activate(&self) -> Handled {
        match verb_of_item(self.cursor) {
            Some(verb) => Handled::Command(Command::Transport(verb)),
            // Unreachable: the compile-time assert above refuses an item with no verb. `Ignored`
            // rather than a panic, because a console has no handler for one.
            None => Handled::Ignored,
        }
    }
}

impl Default for Chrome {
    fn default() -> Self {
        Self::new()
    }
}

/// `i + 1` inside `n`, wrapping — the chrome ring's step (R2).
#[must_use]
pub const fn next_item(i: usize, n: usize) -> usize {
    // A ring of one (or none) has no neighbour, so every step is 0 — and that is the only case in
    // which the answer for item 0 is 0.
    if n <= 1 {
        return 0;
    }
    // Past the last item wraps **forwards** to the first: i == n - 1 -> 0.
    if i + 1 >= n {
        return 0;
    }
    i + 1
}

/// `i - 1` inside `n`, wrapping: **from the first item this is `n - 1`, not 0** (R2's backwards wrap).
#[must_use]
pub const fn prev_item(i: usize, n: usize) -> usize {
    // A ring of one (or none) has no neighbour, so every step is 0.
    if n <= 1 {
        return 0;
    }
    // The first item wraps **backwards** to the last: i == 0 -> n - 1.
    if i == 0 {
        return n - 1;
    }
    i - 1
}

/// The verb an item's declared `activate` names, at compile time.
#[must_use]
pub const fn verb_for(activate: &str) -> Option<Verb> {
    if streq(activate, "track_prev") {
        Some(Verb::TrackPrev)
    } else if streq(activate, "transport_toggle") {
        Some(Verb::TransportToggle)
    } else if streq(activate, "track_next") {
        Some(Verb::TrackNext)
    } else {
        None
    }
}

/// The verb chrome item `slot` performs, from its declared `activate`.
#[must_use]
pub const fn verb_of_item(slot: usize) -> Option<Verb> {
    verb_for(layout::ITEM_SLOTS[slot].activate)
}

const fn streq(a: &str, b: &str) -> bool {
    let a = a.as_bytes();
    let b = b.as_bytes();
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

// Every declared item's verb must resolve, or `Activate` on it would be a dead press. This is the
// same class of check as `crate::chrome`'s `every_slot_has_icon`: a build failure rather than a
// silence.
const _: () = {
    let mut i = 0;
    while i < layout::ITEM_SLOTS.len() {
        assert!(
            verb_of_item(i).is_some(),
            "a declared chrome item names a verb outside the transport vocabulary"
        );
        i += 1;
    }
};
