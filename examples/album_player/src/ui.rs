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

/// What one pane does with a **pane-local** action — §3's contract, as the shell sees it.
///
/// The three arms are §3's `Handled | Leave | Ignored` plus the one activation that reaches the
/// transport from a scene (§1.6: "the only activation in the model that reaches the transport from a
/// scene"). The shell answers all three, and **never falls through** (R1, U11): `Ignored` is
/// "understood, nothing to do", not "let the other pane try".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handled {
    /// The pane kept the action and put its focus on this item.
    Handled(usize),
    /// The pane asked for the focus back in the chrome — a scene's declared edge (§1.3 R4, §1.6), or
    /// (UI-2) a row activation that retargets the transport.
    Leave,
    /// Understood, nothing to do. The shell does nothing else with the action.
    Ignored,
    /// The pane reaches the transport. UI-2's `A` on a list row is the first producer of this; UI-1d's
    /// scenes never are.
    Command(Command),
}

/// The chrome pane (§4.1): its remembered item, its ring, and the verb its focused item performs.
///
/// **Why this is a type rather than three methods on [`Ui`].** Every pane-local decision the chrome
/// makes — the ring step (R2), where `Activate` goes, what "remembered" means (R5) — lives here, and
/// the same three questions are asked of a scene at [`Scene`]. `Ui` then has no per-pane branches
/// beyond routing, which is what keeps the dispatcher from growing an arm per scene: a new scene
/// fills in [`Scene`]'s bodies (UI-2's `SceneState`), it does not add a `match` arm here.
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

/// The focus model (§1.1–§1.5): **one focus, two panes, and the global keys.**
///
/// `Ui` is a **router**. It owns the one focus (an `Option`, so R8's zero state is representable and
/// "exactly one indicator" (R6) is a property of the type), the two panes' state, and the actions that
/// are the shell's own — `Start` (global, R9's future one key) and `L`/`R` (the scene cycle, which is
/// global and touches neither pane). Everything **pane-local** goes to the pane that owns the focus:
/// [`Chrome::activate`] for the chrome's items, [`Scene::handle`] for a scene's rows. That split is why
/// this file does not grow an arm per scene: a scene's behaviour lives with the scene (§3), and what
/// stays here is the handoff §1.4 gives the shell — the zero state, the ring's pane, the transfer axis,
/// and `Back`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ui {
    focus: Option<Focus>,
    chrome: Chrome,
    scene: Scene,
}

impl Ui {
    /// R8's zero state: no pane focused, both panes at their first item.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            focus: None,
            chrome: Chrome::new(),
            scene: Scene::new(),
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
        self.chrome.cursor()
    }

    /// The scene's remembered row (R5).
    #[must_use]
    pub const fn scene_item(&self) -> usize {
        self.scene.remembered()
    }

    /// Focus chrome item `item`, remembering it (R5).
    fn focus_chrome(&mut self, item: usize) {
        let item = self.chrome.remember(item);
        self.focus = Some(Focus {
            pane: Pane::Chrome,
            item,
        });
    }

    /// Focus scene row `item`.
    fn focus_scene(&mut self, item: usize) {
        self.focus = Some(Focus {
            pane: Pane::Scene,
            item,
        });
    }

    /// Dispatch one action.
    ///
    /// **Total, and with one owner per action** (R1): each arm either is the shell's or hands the
    /// action to exactly one pane, and no arm consults the other pane afterwards. `Start` and `L`/`R`
    /// are global (§2.1); `Nav`/`Activate`/`Back` are pane-local, and `Back` is the shell's pane
    /// handoff (§1.4) — the scene is *notified* (`Scene::leave`), it is not asked to veto.
    pub fn dispatch(&mut self, action: Action, ctx: &Context) -> Command {
        match action {
            // Global, never contextual: `Start` is the transport's whatever has the focus — and in R8's
            // zero state too, which is what makes it the one key that can start audio later (R9).
            Action::TransportToggle => Command::Transport(Verb::TransportToggle),
            // Global, and it does not touch either pane's remembered item (§1.5).
            Action::SceneNext => Command::Scene(ctx.scene.next()),
            Action::ScenePrev => Command::Scene(ctx.scene.prev()),
            Action::Nav(nav) => {
                self.nav(nav, ctx);
                Command::None
            }
            Action::Activate => match self.focus {
                // R8/§1.4: nothing is focused, so `A` has nothing to activate. This is the press
                // `album-test`'s script opens with, and why UI-1d-b re-scripts it.
                None => Command::None,
                Some(focus) => match self.pane(focus.pane, Action::Activate, ctx) {
                    Handled::Command(command) => command,
                    _ => Command::None,
                },
            },
            Action::Back => {
                // No-op in the chrome (there is nothing below it, §1.4); in a scene it is the handoff,
                // and the scene keeps its cursor (R5).
                if matches!(
                    self.focus,
                    Some(Focus {
                        pane: Pane::Scene,
                        ..
                    })
                ) {
                    self.scene.leave();
                    self.focus_chrome(self.chrome.cursor());
                }
                Command::None
            }
        }
    }

    /// Route a pane-local action to its pane (§1.4's "one owner per action").
    fn pane(&mut self, pane: Pane, action: Action, ctx: &Context) -> Handled {
        match pane {
            Pane::Chrome => match action {
                Action::Activate => self.chrome.activate(),
                // `Back` is the shell's, and the chrome has no other pane-local verbs.
                _ => Handled::Ignored,
            },
            Pane::Scene => match self.scene.handle(action, ctx) {
                Handled::Handled(item) => {
                    self.focus_scene(item);
                    Handled::Handled(item)
                }
                Handled::Leave => {
                    self.focus_chrome(self.chrome.cursor());
                    Handled::Leave
                }
                other => other,
            },
        }
    }

    /// §1.3–§1.4's movement: R8's entry, the transfer axis, and the pane's own navigation.
    ///
    /// The shell's part is the **handoff** — the zero state, `Up` as the only way in and only when the
    /// scene has something to focus, `Down` doing nothing below the chrome. What the focused pane does
    /// with a direction is the pane's: [`Chrome::nav`] for the ring, [`Scene::handle`] for rows.
    fn nav(&mut self, nav: Nav, ctx: &Context) {
        let Some(focus) = self.focus else {
            // R8's entry: the chrome, first item — and the chrome remembers it (R5). The direction is
            // not consulted: "the first thing in the list" is the only entry point needing no
            // convention (U13).
            self.focus_chrome(0);
            return;
        };
        match focus.pane {
            Pane::Chrome => match self.chrome.nav(nav) {
                // R2: the ring, which wraps.
                Some(item) => self.focus_chrome(item),
                // R3: the chrome has no vertical axis — `Up` is the transfer axis and `Down` is a
                // no-op, because there is nothing below the bottom pane (§1.4).
                None => {
                    if nav == Nav::Up && ctx.items > 0 {
                        let row = self.scene.enter(ctx);
                        self.focus_scene(row);
                    }
                }
            },
            Pane::Scene => {
                let _ = self.pane(Pane::Scene, Action::Nav(nav), ctx);
            }
        }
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
