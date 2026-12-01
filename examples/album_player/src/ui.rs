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
//! | Start, A | [`NowPlaying::PauseToggle`] | (Phase 2: confirm) |
//! | Right, R | [`NowPlaying::NextTrack`] | [`Cursor::Down`] |
//! | Left, L | [`NowPlaying::PrevTrack`] | [`Cursor::Up`] |
//! | Down | [`NowPlaying::RestartTrack`] | [`Cursor::Down`] / page down |
//! | Select | [`NowPlaying::SelectScene`] | (none — §5.3's scene cycle, 2b PR-(3)) |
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
    BTN_A, BTN_B, BTN_DOWN, BTN_L, BTN_LEFT, BTN_R, BTN_RIGHT, BTN_SELECT, BTN_START, BTN_UP,
};

/// One mapped verb while a track is playing (§5.3's "Now playing" column).
///
/// **This is the now-playing map, and it does not grow a variant per screen.** Menus get
/// [`Cursor`]; a screen that wants its own verbs gets its own `handle` (ALBUM-UI.md §3) reached
/// through the dispatcher UI-1d adds. Growing this enum per screen would put every screen's
/// vocabulary in the Input Dispatch path — the one place that has to stay small enough to run in a
/// vblank handler.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NowPlaying {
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
    pub action: NowPlaying,
}

/// §5.3's now-playing map, **in precedence order** (the first row whose mask intersects wins).
///
/// Select is last on purpose: a transport button and Select on the same frame resolves to the
/// transport, because a scene change must never swallow a pause. That `_` row is the only one the
/// ordering protects today; the rest is the table's reading order.
pub const NOW_PLAYING: [Binding; 5] = [
    Binding {
        buttons: BTN_START | BTN_A,
        action: NowPlaying::PauseToggle,
    },
    Binding {
        buttons: BTN_RIGHT | BTN_R,
        action: NowPlaying::NextTrack,
    },
    Binding {
        buttons: BTN_LEFT | BTN_L,
        action: NowPlaying::PrevTrack,
    },
    Binding {
        buttons: BTN_DOWN,
        action: NowPlaying::RestartTrack,
    },
    Binding {
        buttons: BTN_SELECT,
        action: NowPlaying::SelectScene,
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
pub const fn now_playing_for(pressed: u16) -> Option<NowPlaying> {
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

// =================================================================================================
// UI-1d — the focus model: two panes, one focus, and the map that drives them
// =================================================================================================
//
// **This half is the model, and the ROM still runs the table above.** `ALBUM-UI.md` §9 splits the
// rung on its own rule (i): landing the focus model means re-scripting both replay arms and
// re-deriving `album-test`'s traversal asserts, so the model lands first — with its legs, on the
// host — and the map flip lands with those scripts. `crate::ui::now_playing_for` is the
// "record of Phase 1's map" §10 C2 keeps; `action_for` below is the map that replaces it (§2.1),
// and `Ui` is the state that reads it.

use crate::layout;
use crate::surface::SceneId;

/// One direction of the pane model's navigation axis (§2.1's `Nav(…)`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Nav {
    /// Up, or the D-pad's upward edge.
    Up,
    /// Down.
    Down,
    /// Left.
    Left,
    /// Right.
    Right,
}

/// §2.1's action vocabulary: what a *button* means, independent of which pane has the focus.
///
/// This is the map UI-1d's dispatcher consumes, and it is deliberately **pane-independent**: a
/// button produces one action, and *what that action does* is the pane's business (§2.1's last
/// paragraph, §2.4's "one button, one action"). It therefore has no transport verb in it — those are
/// chrome *items* (`previous`/`play_pause`/`next`), reached by focus and activated with `Activate`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// A D-pad direction.
    Nav(Nav),
    /// A: activate the focused item. Ignored while no pane has the focus (R8).
    Activate,
    /// B: leave the scene, back to the chrome's remembered item. No-op in the chrome.
    Back,
    /// Start: the transport toggle, **global** — never contextual, never claimed by a scene.
    TransportToggle,
    /// L: the previous implemented scene.
    ScenePrev,
    /// R: the next implemented scene.
    SceneNext,
}

/// One row of [`MAP`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MapRow {
    /// The button mask that produces [`MapRow::action`].
    pub buttons: u16,
    /// The action that press performs.
    pub action: Action,
}

/// §2.1's map, **in §2.2's precedence order**: the BIOS chord (suppressed in `keys.rs`, so not a row)
/// first, then `TransportToggle`, then the scene cycle, then the pane-local actions in the table's
/// reading order. A frame carrying two edges resolves to the earlier row, which is what makes a thumb
/// rolling across two buttons deterministic instead of a race.
///
/// `Select` has no row: §2.1 leaves it unbound and reserved (U5), and an unbound button is a promise
/// rather than an oversight.
pub const MAP: [MapRow; 9] = [
    MapRow {
        buttons: BTN_START,
        action: Action::TransportToggle,
    },
    MapRow {
        buttons: BTN_L,
        action: Action::ScenePrev,
    },
    MapRow {
        buttons: BTN_R,
        action: Action::SceneNext,
    },
    MapRow {
        buttons: BTN_UP,
        action: Action::Nav(Nav::Up),
    },
    MapRow {
        buttons: BTN_DOWN,
        action: Action::Nav(Nav::Down),
    },
    MapRow {
        buttons: BTN_LEFT,
        action: Action::Nav(Nav::Left),
    },
    MapRow {
        buttons: BTN_RIGHT,
        action: Action::Nav(Nav::Right),
    },
    MapRow {
        buttons: BTN_A,
        action: Action::Activate,
    },
    MapRow {
        buttons: BTN_B,
        action: Action::Back,
    },
];

/// §2.1's map over a mask of freshly pressed buttons, in precedence order.
///
/// Note what a *repeat* does not do here: §2.3 repeats `Nav` and nothing else, and the repeat path
/// calls this with the repeated mask, whose rows that matter are the four directions. A held `R` does
/// not walk the scene cycle because `SceneNext` is not a `Nav`.
#[must_use]
pub const fn action_for(pressed: u16) -> Option<Action> {
    let mut i = 0;
    while i < MAP.len() {
        if pressed & MAP[i].buttons != 0 {
            return Some(MAP[i].action);
        }
        i += 1;
    }
    None
}

/// The transport verb a chrome item performs — §6's closed vocabulary, as `layout::ITEM_SLOTS[].activate`
/// spells it (`track_prev`, `transport_toggle`, `track_next`).
///
/// The identity-not-position rule: the verb is read from the declared item, so a re-laid-out chrome
/// cannot silently change what `previous` does. §4.5's position-dependent `previous` is a
/// *target-selection* rule and belongs to UI-2 (F12), not here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verb {
    /// `track_prev`: the previous track (UI-2 adds §4.5's 2-second target rule).
    TrackPrev,
    /// `transport_toggle`: the faded pause/resume.
    TransportToggle,
    /// `track_next`: the next track.
    TrackNext,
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
// same class of check as `chrome.rs`'s `every_slot_has_icon`: a build failure rather than a silence.
const _: () = {
    let mut i = 0;
    while i < layout::ITEM_SLOTS.len() {
        assert!(
            verb_of_item(i).is_some(),
            "a declared chrome item names a verb outside the transport vocabulary"
        );
        i += 1;
    }
    let mut j = 0;
    while j < MAP.len() {
        assert!(MAP[j].buttons != 0, "a map row has no buttons");
        j += 1;
    }
};

/// The two input panes (§1.1). There is no third, no nesting and no modal: a focus is a pane+index
/// pair, which is the line that keeps §16's "no GUI toolkit" intact.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pane {
    /// The always-shown bands: the three transport items.
    Chrome,
    /// The region rectangle, one scene at a time.
    Scene,
}

/// The focus: **one pane and one item** (§1.1). A pair, not a tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Focus {
    /// Which pane owns the focus.
    pub pane: Pane,
    /// The item index inside that pane. Chrome: an index into `layout::ITEM_SLOTS`. Scene: a row.
    pub item: usize,
}

/// How a scene treats a navigation step past its last item (§1.3 R4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    /// Past the last row the focus leaves for the chrome's remembered item — the list's journey, and
    /// the default in the spec.
    ExitToChrome,
    /// Past the last row the focus wraps to the first.
    Wrap,
}

/// What the shell must tell the model about the scene it is showing (§3's contract, as the shell sees
/// it). **UI-1d supplies `items = 0`** for every implemented scene, which is why the pane handoff has
/// no ROM legs until UI-2 lands the list (§9's leg map): `Up` from the chrome stays in the chrome, and
/// the transfer's positive branch is witnessed here on the host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Context {
    /// The scene on screen.
    pub scene: SceneId,
    /// Its item count — runtime data for the list, a constant for the rest (§6's
    /// `scene-items-not-derived` refusal is about the *declaration*, not this value).
    pub items: usize,
    /// Its declared edge policy.
    pub edge: Edge,
}

impl Context {
    /// The context UI-1d's ROM can produce: every implemented scene has no items yet.
    #[must_use]
    pub const fn empty(scene: SceneId) -> Self {
        Self {
            scene,
            items: 0,
            edge: Edge::ExitToChrome,
        }
    }
}

/// What a dispatched action asks the shell to do. The model owns the *decision*; the shell owns the
/// transport and the scene registry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    /// Nothing reached the transport: a focus move, a consumed edge, or an ignored action.
    None,
    /// A transport verb, from a chrome item's `Activate` or from the global `Start`.
    Transport(Verb),
    /// The scene the cycle moved to. The shell paints it (and UI-5 decides *when*).
    Scene(SceneId),
}

/// The focus model (§1.1–§1.5): which pane and item holds the focus, and both panes' remembered
/// positions.
///
/// **Two fields of memory, one of them not obvious.** `chrome` is the chrome's remembered item (R5):
/// leaving the pane never resets it, and it is where `Back` and a scene's `ExitToChrome` edge return
/// to. `scene_item` is the scene's remembered row, for the same reason. The *focus itself* is
/// `Option<Focus>` rather than a `Focus` so that R8's zero state is representable — at boot no pane has
/// the focus and no indicator is drawn — and so that "exactly one indicator" (R6) is a property of the
/// type rather than of a code path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ui {
    focus: Option<Focus>,
    chrome: usize,
    scene_item: usize,
}

impl Ui {
    /// R8's zero state: no pane focused, both panes remembering their first item.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            focus: None,
            chrome: 0,
            scene_item: 0,
        }
    }

    /// The focus, if any. This is the *only* thing the surface's indicator reads (`View.focus`).
    #[must_use]
    pub const fn focus(&self) -> Option<Focus> {
        self.focus
    }

    /// The chrome item the indicator should draw, if the chrome holds the focus.
    ///
    /// The surface takes an index into `layout::ITEM_SLOTS` and nothing else (§5.2's "surface.rs must
    /// not know why an item is focused"), so the pane is resolved here: a scene focus returns `None`,
    /// because a scene draws its own indicator inside its own rectangle (U7).
    #[must_use]
    pub const fn focus_item(&self) -> Option<usize> {
        match self.focus {
            Some(Focus {
                pane: Pane::Chrome,
                item,
            }) => Some(item),
            _ => None,
        }
    }

    /// The chrome's remembered item (R5).
    #[must_use]
    pub const fn chrome_item(&self) -> usize {
        self.chrome
    }

    /// Put the focus on chrome item `item`, and remember it.
    ///
    /// **One writer for the chrome's remembered item, and that is the point** (R5): a focus move, a
    /// `Back` and a scene's `ExitToChrome` edge all land here, so "the remembered item" cannot drift
    /// from "where the focus last was in the chrome" the way two hand-written assignments would.
    fn focus_chrome(&mut self, item: usize) {
        self.chrome = item;
        self.focus = Some(Focus {
            pane: Pane::Chrome,
            item,
        });
    }

    /// Dispatch one action. This is the whole of UI-1d's behaviour, and it is total: every action is
    /// answered by exactly one branch, so R1's "one owner" holds by construction — there is no path a
    /// scene's action can fall through to the chrome, and none the other way.
    pub fn dispatch(&mut self, action: Action, ctx: &Context) -> Command {
        match action {
            // Global, and never contextual: `Start` is the transport's whatever has the focus — and in
            // R8's zero state too, which is what makes it the one key that can start audio later (R9).
            Action::TransportToggle => Command::Transport(Verb::TransportToggle),
            // Global, and it does not touch either pane's remembered item (§1.5).
            Action::SceneNext => Command::Scene(ctx.scene.next()),
            Action::ScenePrev => Command::Scene(ctx.scene.prev()),
            Action::Nav(nav) => {
                self.nav(nav, ctx);
                Command::None
            }
            Action::Activate => self.activate(ctx),
            Action::Back => {
                // No-op in the chrome (§1.4): there is nothing below it to go back to.
                if matches!(
                    self.focus,
                    Some(Focus {
                        pane: Pane::Scene,
                        ..
                    })
                ) {
                    self.focus_chrome(self.chrome);
                }
                Command::None
            }
        }
    }

    /// §1.3–§1.4's movement: the ring in the chrome, the remembered row in the scene, and R3's transfer
    /// axis. The **first** Nav press of the zero state always lands on the chrome's first item, whichever
    /// direction it was (R8, U13) — the direction is not consulted, because "the first thing in the list"
    /// is the only entry point that needs no convention.
    fn nav(&mut self, nav: Nav, ctx: &Context) {
        let Some(focus) = self.focus else {
            // R8's entry: the chrome, first item — and the chrome remembers it (R5).
            self.focus_chrome(0);
            return;
        };
        match focus.pane {
            Pane::Chrome => match nav {
                // R2: one 8 px row, so Left/Right are the ring and they wrap.
                Nav::Left => self.focus_chrome(prev_item(focus.item, layout::ITEM_SLOTS.len())),
                Nav::Right => self.focus_chrome(next_item(focus.item, layout::ITEM_SLOTS.len())),
                // R3: the chrome has no vertical axis. `Up` is the only way into the scene, and only
                // when the scene has something to hand the focus to (§1.4).
                Nav::Up => {
                    if ctx.items > 0 {
                        self.focus = Some(Focus {
                            pane: Pane::Scene,
                            item: clamp(self.scene_item, ctx.items),
                        });
                    }
                }
                // Nothing below the chrome: a no-op, not a wrap (§1.4).
                Nav::Down => {}
            },
            Pane::Scene => match nav {
                Nav::Up => self.scene_step(focus.item, -1, ctx),
                Nav::Down => self.scene_step(focus.item, 1, ctx),
                // A 1-D list has no horizontal axis; `Ignored` is "understood, nothing to do", never a
                // fall-through to the chrome (R1, U11).
                Nav::Left | Nav::Right => {}
            },
        }
    }

    /// One step in the scene's rows, with R4's declared edge policy.
    fn scene_step(&mut self, item: usize, step: i32, ctx: &Context) {
        if ctx.items == 0 {
            return;
        }
        let last = ctx.items - 1;
        let next = if step < 0 {
            if item == 0 {
                match ctx.edge {
                    Edge::Wrap => last,
                    Edge::ExitToChrome => {
                        self.focus_chrome(self.chrome);
                        return;
                    }
                }
            } else {
                item - 1
            }
        } else if item >= last {
            match ctx.edge {
                Edge::Wrap => 0,
                Edge::ExitToChrome => {
                    self.focus_chrome(self.chrome);
                    return;
                }
            }
        } else {
            item + 1
        };
        self.scene_item = next;
        self.focus = Some(Focus {
            pane: Pane::Scene,
            item: next,
        });
    }

    /// `Activate`: the focused item's own verb. In the chrome that is §6's closed transport vocabulary;
    /// in the scene it is the scene's business (UI-2's `handle`), so UI-1d answers `None` — and with no
    /// scene holding an item today, that branch is unreachable in the ROM (§9's leg map).
    fn activate(&mut self, ctx: &Context) -> Command {
        let Some(focus) = self.focus else {
            // R8/§1.4: nothing is focused, so `A` has nothing to activate. This is the press
            // `album-test`'s script opens with, and why UI-1d re-scripts it.
            return Command::None;
        };
        match focus.pane {
            Pane::Chrome => match verb_of_item(focus.item) {
                Some(verb) => {
                    // Activating never moves the focus: the ring stays where the thumb left it.
                    let _ = ctx;
                    Command::Transport(verb)
                }
                None => Command::None,
            },
            Pane::Scene => Command::None,
        }
    }

    /// The scene the shell switched to, remembered so a re-entry restores the row (R5). Called by the
    /// shell when a `Command::Scene` is applied, so the two cannot disagree.
    pub fn entered(&mut self, ctx_items: usize) {
        self.scene_item = clamp(self.scene_item, ctx_items);
    }
}

/// `i + 1` inside `n`, wrapping — the chrome ring's step (R2).
#[must_use]
pub const fn next_item(i: usize, n: usize) -> usize {
    if n == 0 {
        0
    } else if i + 1 >= n {
        0
    } else {
        i + 1
    }
}

/// `i - 1` inside `n`, wrapping.
#[must_use]
pub const fn prev_item(i: usize, n: usize) -> usize {
    if n == 0 {
        0
    } else if i == 0 {
        n - 1
    } else {
        i - 1
    }
}

const fn clamp(i: usize, n: usize) -> usize {
    if i >= n {
        if n == 0 { 0 } else { n - 1 }
    } else {
        i
    }
}

impl Default for Ui {
    fn default() -> Self {
        Self::new()
    }
}
