//! `ui/scene/` — the scene **pane**, and one file per scene *kind* that has interaction.
//!
//! `mod.rs` is the pane: which kind is up, and §3's pane-level contract (`enter`, `leave`, `handle`).
//! It holds no cursor of its own — §5.1 is explicit that **the scene owns its own cursor/scroll** — so
//! every one of those four calls is delegated to the kind, and the pane's job is the dispatch plus the
//! handoff the shell shares with it.
//!
//! ## One file per kind, and only the kinds that need one
//!
//! `list.rs` is the first, because the list is the only scene `layout_spec.toml` declares with
//! `focus = "items"`. The kinds that declare `focus = "none"` — `art`, `title_card`, `blank` today,
//! `boot` when `BOOT` lands — have **no interaction state and no file**: they can never take the focus
//! (§1.2: "a declared decision, not an error"), they need no `handle`, and their drawing is already
//! `surface::paint_*`. A file per item-less kind would be four copies of `Ignored`. When one of them
//! gains interaction (a credits page with a page-down, a card whose `A` returns to the list) it gets
//! `ui/scene/<kind>.rs` **and** the leg that exercises it.
//!
//! **Not `crate::scene`** (there is no such module) and not `crate::surface::SceneId`: that enum is the
//! *registry* of scene ids; this module is their interaction.

use super::{Action, Context, Handled};

pub mod list;

use list::List;

/// The scene on screen, as the pane holds it: **one variant per kind with interaction**.
///
/// [`SceneState::Unfocusable`] is the explicit name for the `focus = "none"` kinds, and it is a
/// declaration rather than a fallback: the schema already refuses `focus = "items"` on a kind that
/// derives no item set (`scene-focus-items-but-fill`), so "no items" is a property the bake checked,
/// not an assumption this file makes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SceneState {
    /// A scene declaring `focus = "none"` — `art`, `title_card`, `blank` (and `boot`, `BOOT`). No
    /// interaction state, no file, and `items() == 0` by declaration.
    Unfocusable,
    /// The track list (`LIST`): the only declared scene with `focus = "items"`.
    List(List),
}

impl SceneState {
    /// How many items this kind has. §3's `items()`; runtime data for the list, a constant for the rest.
    #[must_use]
    pub const fn items(&self) -> usize {
        match self {
            Self::Unfocusable => 0,
            Self::List(list) => list.items(),
        }
    }

    /// §3's `handle`, for the pane-local actions the shell routes here.
    pub fn handle(&mut self, action: Action, ctx: &Context) -> Handled {
        match self {
            // Item-less kinds have nothing to navigate, so every action is `Ignored` — not a
            // fall-through to the chrome (R1, U11); the shell simply does nothing more with it.
            Self::Unfocusable => Handled::Ignored,
            Self::List(list) => list.handle(action, ctx),
        }
    }

    /// §3's `enter`: the item index a handover focuses.
    pub fn enter(&mut self, ctx: &Context) -> usize {
        match self {
            Self::Unfocusable => 0,
            Self::List(list) => list.enter(ctx),
        }
    }

    /// The remembered item, for `Back`'s destination and the host legs' witness.
    #[must_use]
    pub const fn remembered(&self) -> usize {
        match self {
            Self::Unfocusable => 0,
            Self::List(list) => list.cursor(),
        }
    }
}

impl Default for SceneState {
    fn default() -> Self {
        Self::Unfocusable
    }
}

/// Which kind is up. `List` is the only kind with items; every `focus = "none"` kind shares
/// `Unfocusable`, and **the list is kept even while another kind is up** — that is what makes R5's
/// remembered cursor survive a scene excursion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Unfocusable,
    List,
}

/// The scene **pane** (§3): which kind is up, and the handoff.
///
/// The shell tells it which scene is showing ([`Scene::show`]) — the same event that paints the region —
/// and the pane answers §3's four questions by delegating to the kind. Keeping the pane distinct from
/// the kind is what lets a kind be *replaced* (art → list) without the shell knowing which one it holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scene {
    kind: Kind,
    list: List,
}

impl Scene {
    /// No scene's kind installed: `Unfocusable`, the state of every `focus = "none"` scene (R8's boot
    /// frame shows a declared scene, which here is `blank`).
    #[must_use]
    pub const fn new() -> Self {
        Self {
            kind: Kind::Unfocusable,
            list: List::new(),
        }
    }

    /// The shell's scene change: the pane now holds `state`'s kind. Called from the same place that
    /// paints the new scene, so the two cannot disagree about what is up. **The list's model is not
    /// replaced when another kind is shown**: the cursor and scroll are the scene's (R5), and a fresh
    /// `List` value only supplies the album's row count.
    pub fn show(&mut self, state: SceneState) {
        match state {
            SceneState::Unfocusable => self.kind = Kind::Unfocusable,
            SceneState::List(incoming) => {
                self.kind = Kind::List;
                self.list.set_rows(incoming.items());
            }
        }
    }

    /// The kind the pane holds — for the shell and the host legs to read, never to mutate behind the
    /// pane's back.
    #[must_use]
    pub const fn state(&self) -> SceneState {
        match self.kind {
            Kind::Unfocusable => SceneState::Unfocusable,
            Kind::List => SceneState::List(self.list),
        }
    }

    /// §3's `items()`.
    #[must_use]
    pub const fn items(&self) -> usize {
        match self.kind {
            Kind::Unfocusable => 0,
            Kind::List => self.list.items(),
        }
    }

    /// §3's `enter`: the remembered item wins on re-entry (R5); the declared `enter` policy is what a
    /// *cold* entry uses, and that is the list's (`enter = "now_playing"`, read from the generated
    /// registry by the shell's [`Context`]).
    pub fn enter(&mut self, ctx: &Context) -> usize {
        match self.kind {
            Kind::Unfocusable => 0,
            Kind::List => self.list.enter(ctx),
        }
    }

    /// §1.6's `leave`: a notification, not a veto. The kind keeps its cursor (R5), so `Back` and a
    /// scene's `ExitToChrome` edge both return to where the scene was left.
    pub const fn leave(&mut self) {}

    /// §3's `handle`, delegated to the kind.
    pub fn handle(&mut self, action: Action, ctx: &Context) -> Handled {
        match self.kind {
            Kind::Unfocusable => Handled::Ignored,
            Kind::List => self.list.handle(action, ctx),
        }
    }

    /// The remembered item (R5).
    #[must_use]
    pub const fn remembered(&self) -> usize {
        match self.kind {
            Kind::Unfocusable => 0,
            Kind::List => self.list.cursor(),
        }
    }

    /// The list's scroll offset (0 when the scene does not scroll). The shell reads it to compose the
    /// list paint.
    #[must_use]
    pub const fn scroll(&self) -> usize {
        match self.kind {
            Kind::Unfocusable => 0,
            Kind::List => self.list.scroll(),
        }
    }
}

impl Default for Scene {
    fn default() -> Self {
        Self::new()
    }
}
