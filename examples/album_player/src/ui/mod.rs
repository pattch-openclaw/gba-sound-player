//! `ui.rs` — what a button *means*: the action vocabulary, the panes, and the one dispatch call.
//!
//! This is the layer `keys.rs`'s header has asked for since 2026-11-18 (PR-3b review): the machine
//! — edges, debounce, autorepeat, the single posted slot — stays in [`crate::keys`] and keeps its
//! ignorance of screens; what a press *means* lives here, where the context lives.
//!
//! **UI-1c moved the map here** (2026-12-01) and **UI-1d-a built the model** (2026-12-02): two panes,
//! one focus, the chrome ring, the zero state, the scene cycle. **UI-1d-b is the flip**: the ROM
//! posts masks, calls [`Ui::dispatch`] once per action, and draws the focus it returns. The Phase-1
//! "now playing" vocabulary (`NowPlaying`/`Cursor`, and the aliases that made `A` ≡ `Start`,
//! `R` ≡ `Right` and `L` ≡ `Left`) is **deleted with its last consumer replaced** (§9's rule (iii),
//! §10 C2), so there is one map ([`MAP`]) and no second reading of it.
//!
//! ## Why a table and not an `if`-chain
//!
//! **Precedence is data.** A frame can carry more than one mapped edge (a thumb rolling across two
//! buttons); the rule is "the first row wins", which is a property of the *declared order* rather
//! than of the order someone happened to type the branches in. [`MAP`] is the declaration,
//! [`MapRow`] carries a button mask and its action together, and the host gate asserts the table and
//! the lookup agree row by row.
//!
//! Everything here is `const`, `no_std`, allocation-free and free of `agb`: the map is a pure
//! function of one mask, which is why the whole module is host-testable.
//!
//! ## §2.1's map, as code
//!
//! | button | action ([`MAP`]) | scope |
//! |---|---|---|
//! | Start | [`Action::TransportToggle`] | global |
//! | L / R | [`Action::ScenePrev`] / [`Action::SceneNext`] | global |
//! | Up/Down/Left/Right | [`Action::Nav`] | focused pane; `Up` is the transfer axis |
//! | A | [`Action::Activate`] | the focused item; ignored in the zero state |
//! | B | [`Action::Back`] | scene → chrome; no-op in the chrome |
//! | Select | [`Action::BackdropToggle`] | global; answered only in an album with a `[viz] backdrop` (R3) |
//!
//! Three properties of that table are *rules*, not conveniences:
//!
//! - **One button, one action; no aliases** (§2.4). `A` does not mirror `Start`, and `L`/`R` do not
//!   mirror `Left`/`Right`; the old equivalences are the deletion that made this rung possible.
//! - **Nothing is time-dependent.** There is no "Left twice within 3 s" chord; the only frame counts
//!   in the input path are repeat and debounce, and neither changes *what* an edge means (§2.3).
//! - **L + R + Start is the BIOS's**, never the application's: there is no [`Action`] for the chord,
//!   no row here produces one, and while all three are held [`crate::keys::Keys`] reports no events
//!   at all ([`crate::keys::SOFT_RESET_CHORD`]).
//!
//! The lookup is exhaustive over [`crate::keys::BUTTON_MASK`] by construction (every row's mask is a
//! subset of it), and the host gate pins the rows' order rather than only their results — the order
//! *is* the precedence rule.

use crate::keys::{
    BTN_A, BTN_B, BTN_DOWN, BTN_L, BTN_LEFT, BTN_R, BTN_RIGHT, BTN_SELECT, BTN_START, BTN_UP,
};

// The two panes. **One file per pane, and one file per scene kind when scenes gain behaviour**
// (`LIST`): this module is the router and the vocabulary the panes share, so a new scene adds a file
// under `ui/scene/` and an arm in the dispatcher's *kind* — never an arm here.
//
// `crate::chrome` is the band's *art* (the authored tiles); `chrome` here is the band's *interaction*
// (its ring, its remembered item, and what its items do). The two are named for the same band, which
// is the only thing they have in common.
pub mod chrome;
pub mod scene;

use chrome::Chrome;
use scene::Scene;

// =================================================================================================
// UI-1d — the focus model: two panes, one focus, and the map that drives them
// =================================================================================================
//
// **This half is the model, and since UI-1d-b the ROM runs it.** `ALBUM-UI.md` §9 split the rung on
// its own rule (i): the model landed first with its host legs, and the flip landed with the two
// re-scripted replay arms. [`action_for`] is §2.1's map; `Ui` is the state that reads it, and it is
// the only thing the ROM's input path calls.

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
    /// Select: hide or show the album's scrolling backdrop (§8.1 R3), **global** like `Start`. In an
    /// album without a backdrop it does nothing ([`Ui::dispatch`] answers [`Command::None`]), so
    /// `Select` stays the unbound button there it has always been.
    BackdropToggle,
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
/// `Select` is the last row (2026-12-09): the backdrop toggle, the first use of the button §2.1 kept
/// reserved (U5). It is last so that it never outranks a press that was already mapped.
pub const MAP: [MapRow; 10] = [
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
    MapRow {
        buttons: BTN_SELECT,
        action: Action::BackdropToggle,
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
/// *target-selection* rule and belongs to `LIST` (F12), not here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verb {
    /// `track_prev`: the previous track (`LIST` adds §4.5's 2-second target rule).
    TrackPrev,
    /// `transport_toggle`: the faded pause/resume.
    TransportToggle,
    /// `track_next`: the next track.
    TrackNext,
}

// Every map row names a button: an empty mask would match every frame and swallow the rows after it.
const _: () = {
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
/// it). The shell shows a list with its row count (`SceneState::List`) and supplies `now_playing`
/// here; an item-less scene has `items() == 0`, so `Up` from the chrome stays in the chrome.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Context {
    /// The scene on screen.
    pub scene: SceneId,
    /// Its declared edge policy (R4). The *item count* is deliberately not here: §3 makes `items()` the
    /// scene's own, so the pane's kind holds it and there is one source of truth for "does this scene
    /// have rows" — which is the question `Up` asks before it enters (§1.4).
    pub edge: Edge,
    /// Its declared **cold-entry** policy (§1.6), read from the same generated row as `edge`.
    pub enter: Enter,
    /// The track the transport is on. A scene whose declared `enter` is `now_playing` reads it; the
    /// list declares `first` (ruled 2026-12-05), so this spec's cold entry ignores it, and the list's
    /// now-playing `*` mark is composed by the shell from its own transport.
    pub now_playing: usize,
}

impl Context {
    /// The context UI-1d's ROM could produce: hand-made policies, for a host leg that needs an edge
    /// or an entry policy the shipped spec does not declare. A context read from the spec is
    /// [`for_scene`](Self::for_scene).
    #[must_use]
    pub const fn empty(scene: SceneId) -> Self {
        Self {
            scene,
            edge: Edge::ExitToChrome,
            enter: Enter::First,
            now_playing: 0,
        }
    }

    /// The context `LIST`'s ROM produces: the scene's **declared** edge and entry policy (from the
    /// generated registry) and the track the transport is on. `scene_edge`/`scene_enter` read
    /// `layout::SCENES`, so the policy the pane enforces is the one the spec declares rather than a
    /// second copy in this file (D9).
    #[must_use]
    pub fn for_scene(scene: SceneId, now_playing: usize) -> Self {
        Self {
            scene,
            edge: scene_edge(scene.id()),
            enter: scene_enter(scene.id()),
            now_playing,
        }
    }
}

/// A scene's declared **cold-entry** policy (§1.6): which row the *first* handover focuses. The four
/// values are the bake's `SCENE_ENTER` vocabulary (`scene-enter-not-a-policy` refuses anything else),
/// and the vocabulary is repeated here on purpose: a spec that declares a policy this model does not
/// implement would otherwise be a scene that silently enters somewhere its author did not write.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Enter {
    /// The row the transport is playing, clamped into the list.
    NowPlaying,
    /// The first row (what `list` declares).
    First,
    /// The last row.
    Last,
    /// Whatever the scene still had; for a first entry, its first row. The scene keeps its position
    /// across a focus loss under every policy (R5), so this only fixes the cold case.
    Remembered,
}

/// A scene's declared edge policy (R4), read from `layout::SCENES`. An id with no declaration, or an
/// unknown value, falls back to `exit_to_chrome` — the spec's default and the bake's default, so the
/// fallback is the declaration rather than a third policy.
fn scene_edge(id: &str) -> Edge {
    let mut i = 0;
    while i < crate::layout::SCENES.len() {
        let decl = &crate::layout::SCENES[i];
        if decl.id.as_bytes() == id.as_bytes() {
            return if decl.edge.as_bytes() == b"wrap" {
                Edge::Wrap
            } else {
                Edge::ExitToChrome
            };
        }
        i += 1;
    }
    Edge::ExitToChrome
}

/// A scene's declared entry policy (§1.6), read from the same generated row as [`scene_edge`]. An id
/// with no declaration, or a value outside [`Enter`], falls back to `first` — the bake's default for
/// the key, so again the fallback is the declaration rather than a fifth policy.
fn scene_enter(id: &str) -> Enter {
    let mut i = 0;
    while i < crate::layout::SCENES.len() {
        let decl = &crate::layout::SCENES[i];
        if decl.id.as_bytes() == id.as_bytes() {
            if decl.enter.as_bytes() == b"now_playing" {
                return Enter::NowPlaying;
            } else if decl.enter.as_bytes() == b"last" {
                return Enter::Last;
            } else if decl.enter.as_bytes() == b"remembered" {
                return Enter::Remembered;
            } else {
                return Enter::First;
            }
        }
        i += 1;
    }
    Enter::First
}

/// Whether the spec says this scene has items a thumb can reach (`focus = "items"`). The **only**
/// place that answer is read: [`SceneState::declared`] is the only thing that turns it into a kind,
/// so a scene with rows and a scene with a kind cannot drift apart (D9).
fn scene_has_items(id: &str) -> bool {
    let mut i = 0;
    while i < crate::layout::SCENES.len() {
        let decl = &crate::layout::SCENES[i];
        if decl.id.as_bytes() == id.as_bytes() {
            return decl.focus.as_bytes() == b"items";
        }
        i += 1;
    }
    false
}

/// §4.5/F12's dwell threshold: a `previous` press inside the first two seconds restarts the track;
/// after it, the press goes back one track. Two seconds at the declared clock, not a stored number.
pub const PREVIOUS_DWELL_SAMPLES: u32 = 2 * crate::geometry::RATE_HZ;

/// §4.5/F12's `previous` target, as one rule: **the current track at 0** when the visit has played
/// for at least [`PREVIOUS_DWELL_SAMPLES`], otherwise the previous track with `0 → last` wrapping.
///
/// A target index, not a verb: the shell re-opens whatever this names through its ordinary skip
/// hand-off, so "restart" and "the previous track" are the same operation with a different index.
/// Host-testable because it reads only its arguments — the threshold is the declared clock's, and
/// the visit is the *painted* one, which is what makes the paused rule (F14) the same function.
#[must_use]
pub const fn previous_target(track: usize, visit_samples: u32, n_tracks: usize) -> usize {
    if n_tracks == 0 {
        return 0;
    }
    if visit_samples >= PREVIOUS_DWELL_SAMPLES {
        track
    } else if track == 0 {
        n_tracks - 1
    } else {
        track - 1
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
    /// **`LIST`'s row activation**: retarget the transport to this absolute track. Distinct from
    /// [`Command::Transport`] because a verb says *direction* and a row says *which* — the shell
    /// re-opens the named track through its ordinary hand-off, so the two share one path.
    Track(usize),
    /// The scene the cycle moved to. The shell paints it (and UI-5 decides *when*).
    Scene(SceneId),
    /// Hide the scrolling backdrop if it shows, show it if it is hidden (`Select`, §8.1 R3). The shell
    /// flips one bit in the vblank half's shadow; nothing is painted and the transport is untouched.
    Backdrop,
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
    /// The pane asked for the focus back in the chrome: a scene's declared edge (§1.3 R4, §1.6), which
    /// is its only producer today. A row activation is **not** this — it is [`Command`](Self::Command),
    /// because the pane keeps the focus and asks the shell to move the transport instead.
    Leave,
    /// Understood, nothing to do. The shell does nothing else with the action.
    Ignored,
    /// The pane reaches the transport. `LIST`'s `A` on a list row is the first producer of this; UI-1d's
    /// scenes never are.
    Command(Command),
}

/// `BOOT`: whether the album has been started (ALBUM-UI.md §7). **One bit, not a mode.**
///
/// The runtime's unstarted state: the title card with a prompt, and the transport not yet armed. It is
/// deliberately *not* a pause, not a mode stack and not a scene — it changes nothing about the pane
/// model, the item model or the scene registry — because the whole safety of the state is that entering
/// and leaving it cannot leave a second reading of those behind.
///
/// The one thing the bit decides is which actions reach the panes at all ([`Ui::boot_allows`]), and the
/// one thing that clears it is `Start`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Boot {
    /// The boot screen is up. Every action but `Start` is discarded (F10), and the transport does not
    /// exist yet — no period is served, no clock moves, no indicator prints.
    Unstarted,
    /// `Start` has been taken. The normal model, and the normal transport, from here.
    Started,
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
    boot: Boot,
    /// Actions discarded while [`Boot::Unstarted`] (F10's `refused=`). Counted here rather than in the
    /// shell because the discard is the model's rule, and a shell that forgot to count would leave the
    /// leg asserting nothing.
    boot_refused: u32,
    focus: Option<Focus>,
    chrome: Chrome,
    scene: Scene,
}

/// The shell's work for one posted event, and what the model did to the focus (§2.1–§2.2).
///
/// `commands[0]` is the **edge**'s slot and `commands[1]` the **repeat**'s, so the shell reads them in
/// the order they were decided. A slot is [`Command::None`] when that channel carried no mapped
/// button, produced no shell request, or was **dropped** by [`Ui::dispatch_event`]'s scene rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dispatched {
    /// One slot per channel, in §2.2's order.
    pub commands: [Command; 2],
    /// Channels that moved the focus (0–2): an edge and a repeat can both be `Nav`s in one frame.
    pub moves: u8,
}

impl Dispatched {
    /// No event, no command, no focus move — what the shell has on a frame the ISR posted nothing.
    pub const NONE: Self = Self {
        commands: [Command::None; 2],
        moves: 0,
    };
}

impl Ui {
    /// R8's zero state: no pane focused, both panes at their first item.
    #[must_use]
    pub const fn new() -> Self {
        Self::at(Boot::Started)
    }

    /// The same model with the album's start state chosen — which is all `BOOT` adds to it
    /// ([`Boot`]). The ROM builds this with [`Boot::Unstarted`]; a host leg that is testing the panes and
    /// not the start gate uses [`new`](Self::new), which is the started case.
    #[must_use]
    pub const fn at(boot: Boot) -> Self {
        Self {
            boot,
            boot_refused: 0,
            focus: None,
            chrome: Chrome::new(),
            scene: Scene::new(),
        }
    }

    /// The start state. The shell reads this to decide what to do with [`Command::Transport`]: the
    /// first `Start` arms audio, every later one is the pause (§7.2's "one flag, one way").
    #[must_use]
    pub const fn boot(&self) -> Boot {
        self.boot
    }

    /// Whether an action is allowed to reach the panes at all (`BOOT`, F10).
    ///
    /// Only `Start` — which the map names [`Action::TransportToggle`], because `Start` is one button
    /// with one action and the map does not change for the boot screen (§2.4's rule, and the reason
    /// there is no `Action::Start`). The test is on the **action**, not on a button: a chrome item's
    /// `Activate` that would perform the same verb is not the boot screen's answer.
    #[must_use]
    pub const fn boot_allows(action: Action) -> bool {
        matches!(action, Action::TransportToggle)
    }

    /// Take the album's start: the transition `Start` performs, and it is idempotent.
    ///
    /// The key state is **not** reset here — that is [`Keys::reset_repeat`](crate::keys::Keys::reset_repeat)'s,
    /// called by the shell that owns the seam, because holding off a repeat is a fact about the input
    /// machine and not about the panes (F13).
    pub fn start(&mut self) {
        self.boot = Boot::Started;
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

    /// The scene's scroll offset — the first visible row of a list window, 0 for a kind that does not
    /// scroll. The shell reads it to compose the list paint; it never sets it (§5.1: the scene owns
    /// its cursor and scroll).
    #[must_use]
    pub const fn scene_scroll(&self) -> usize {
        self.scene.scroll()
    }

    /// The shell's scene change: the pane now holds this kind. Called from the place that paints the new
    /// scene, so the pane and the region cannot disagree about what is up. Neither pane's remembered
    /// position is touched (§1.5).
    pub fn show_scene(&mut self, state: scene::SceneState) {
        self.scene.show(state);
        // A scene focus cannot outlive the scene's items. `L`/`R` are global and deliberately do
        // not touch the remembered positions (R5), but cycling away from the list to a
        // `focus = "none"` scene would otherwise leave the focus held by a pane with nothing to
        // navigate — no indicator, and every D-pad press a no-op. The chrome's remembered item is
        // where §1.5 says a scene's edge returns, so that is where this returns too.
        if self.scene.items() == 0
            && matches!(
                self.focus,
                Some(Focus {
                    pane: Pane::Scene,
                    ..
                })
            )
        {
            self.focus_chrome(self.chrome.cursor());
        }
    }

    /// The kind the pane holds — the shell's and the host legs' witness.
    #[must_use]
    pub const fn scene_state(&self) -> scene::SceneState {
        self.scene.state()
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

    /// Actions discarded because the album was not started yet, including discarded **repeats**.
    #[must_use]
    pub const fn boot_refused(&self) -> u32 {
        self.boot_refused
    }

    /// Dispatch one action.
    ///
    /// **Total, and with one owner per action** (R1): each arm either is the shell's or hands the
    /// action to exactly one pane, and no arm consults the other pane afterwards. `Start` and `L`/`R`
    /// are global (§2.1); `Nav`/`Activate`/`Back` are pane-local, and `Back` is the shell's pane
    /// handoff (§1.4) — the scene is *notified* (`Scene::leave`), it is not asked to veto.
    ///
    /// **…and while the album is unstarted, only `Start` reaches any of them** (`BOOT`, F10). The rule
    /// is here rather than in the shell so that a ROM cannot implement the boot screen and forget the
    /// discard: there is no path into a pane that does not pass this line. Nothing about the panes is
    /// changed by it — no focus is cleared, no scene is re-entered — the actions simply do not arrive.
    pub fn dispatch(&mut self, action: Action, ctx: &Context) -> Command {
        if self.boot == Boot::Unstarted && !Self::boot_allows(action) {
            self.boot_refused = self.boot_refused.saturating_add(1);
            return Command::None;
        }
        match action {
            // Global, never contextual: `Start` is the transport's whatever has the focus — and in R8's
            // zero state too, which is what makes it the one key that can start audio later (R9).
            Action::TransportToggle => Command::Transport(Verb::TransportToggle),
            // Global, and it does not touch either pane's remembered item (§1.5).
            Action::SceneNext => Command::Scene(ctx.scene.next()),
            Action::ScenePrev => Command::Scene(ctx.scene.prev()),
            // Global, and it touches neither pane: the backdrop is behind every scene. An album
            // without one answers nothing, so the button is as unbound as it was before R3.
            Action::BackdropToggle => {
                if crate::viz::BACKDROP {
                    Command::Backdrop
                } else {
                    Command::None
                }
            }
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

    /// Dispatch one **posted event**: the edge, then the repeat (§2.2's order), with **a scene change
    /// taking the frame**.
    ///
    /// The rule, and why it is here rather than in the shell: a repeat is a `Nav` (§2.3), and a `Nav`
    /// is decided *against the scene that is up*. If the edge changed the scene, the repeat would be
    /// decided against the edge policy of the scene the press has just left, so it is **not dispatched
    /// at all**. Only an edge can change the scene — a repeat maps to `Nav` only, from the machine's
    /// own `repeatable` set — so the rule can never drop a scene request; at worst it drops one step
    /// of a held direction, and the burst resumes on its next `REPEAT_INTERVAL_FRAMES`.
    ///
    /// `moves` counts the channels that moved the focus, because the shell's `focus:` census and its
    /// redraw flag need to know *whether* (and how much) the model changed, not only what to perform.
    pub fn dispatch_event(&mut self, pressed: u16, repeated: u16, ctx: &Context) -> Dispatched {
        let mut commands = [Command::None; 2];
        let mut moves = 0u8;
        let mut scene_changed = false;
        let mut channel = 0;
        while channel < 2 {
            // Slot 0 is the edge and slot 1 the repeat; only the repeat can be dropped, and only by
            // the edge that precedes it.
            if channel == 1 && scene_changed {
                break;
            }
            let mask = if channel == 0 { pressed } else { repeated };
            if let Some(action) = action_for(mask) {
                let before = self.focus;
                commands[channel] = self.dispatch(action, ctx);
                if self.focus != before {
                    moves += 1;
                }
                if channel == 0 && matches!(commands[channel], Command::Scene(_)) {
                    scene_changed = true;
                }
            }
            channel += 1;
        }
        Dispatched { commands, moves }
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
    /// The shell's part is the **handoff** — the zero state, and **`Up` or `Down`** as the way into
    /// the scene, and only when it has something to focus (ruled 2026-12-05: either vertical
    /// direction enters; the entry row is the scene's declared `enter` policy, not the direction).
    /// What the focused pane does with a direction is the pane's: [`Chrome::nav`] for the ring,
    /// [`Scene::handle`] for rows.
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
                // R3: the chrome has no vertical axis of its own — `Up` **and** `Down` are the
                // pane-transfer axis (§1.4, amended 2026-12-05), so either enters the scene.
                None => {
                    // §1.4: either vertical direction enters, and only when the scene has something
                    // to hand the focus to — the kind's own `items()`, not a count the shell passed
                    // in. The row is the scene's `enter` policy (first on a cold entry, remembered
                    // after), never the direction: both keys land on the same row.
                    if matches!(nav, Nav::Up | Nav::Down) && self.scene.items() > 0 {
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

impl Default for Ui {
    fn default() -> Self {
        Self::new()
    }
}
