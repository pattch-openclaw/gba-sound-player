//! `ui.rs`'s own host gate: the focus model (ALBUM-UI.md §1–§2, UI-1d's AP-10 legs F1/F2/F4/F5).
//!
//! **What this file is, and what it is not.** It drives the *model* — panes, the ring, the zero state,
//! the transfer axis, the remembered positions — against contexts the ROM cannot produce yet, because
//! every scene this ROM implements has `items() == 0` (`SceneId::IMPLEMENTED` is `art`, `title_card`,
//! `blank` until `LIST`). So the scene-pane legs here use two and three items the list will have, and
//! they are honest as *model* legs: the rules are `ALBUM-UI.md` §1.3–§1.5's, and the rung's ROM legs
//! are the chrome's alone (§9's leg map: F3/F7 belong to `LIST`).
//!
//! What this file deliberately does **not** do: press a button, or assert anything about how a press is
//! *delivered*. The delivery half (an ISR-posted mask reaching a pane, with `dropped = 0`) is F13's and
//! needs the posting change that lands with the map flip; the call sites here are the same
//! `Ui::dispatch` the ROM will call, with the action the map produces.

use album_player::keys::{
    BTN_A, BTN_B, BTN_DOWN, BTN_L, BTN_LEFT, BTN_R, BTN_RIGHT, BTN_SELECT, BTN_START, BTN_UP,
};
use album_player::layout;
use album_player::surface::{LIST_WINDOW, SceneId};
use album_player::ui::chrome::{next_item, prev_item, verb_for, verb_of_item};
use album_player::ui::scene::SceneState;
use album_player::ui::scene::list::List;
use album_player::ui::{
    Action, Boot, Command, Context, Edge, Enter, Focus, Handled, Nav, PREVIOUS_DWELL_SAMPLES, Pane,
    Ui, Verb, action_for, previous_target,
};

/// A context for the scene on screen and its declared edge policy. The **row count is the kind's**
/// (§3's `items()`), so it is installed on the pane, not passed here. `enter` is the default because
/// most legs never enter cold; a leg that asks what the shipped spec declares reads it with
/// [`Context::for_scene`], and a leg that exercises a policy this spec does not declare sets it here.
fn ctx(scene: SceneId, edge: Edge) -> Context {
    Context {
        scene,
        edge,
        enter: Enter::First,
        now_playing: 0,
    }
}

/// A `Ui` whose scene pane holds a list of `rows` rows — the kind every scene leg below drives. The
/// ROM cannot produce this yet (`layout_spec.toml` declares `list` with `focus = "items"`, and `LIST`
/// implements it), which is why §9's leg map gives the pane handoff to `LIST` and these legs to the host.
fn ui_with_list(rows: usize) -> Ui {
    let mut ui = Ui::new();
    ui.show_scene(SceneState::List(List::with_rows(rows)));
    ui
}

/// The chrome's item ids, in the order the ring walks them — asserted against the generated table so a
/// re-layout that changes the order fails here rather than in a picture.
const RING: [&str; 3] = ["previous", "play_pause", "next"];

#[test]
fn the_ring_is_the_declared_items_in_order() {
    assert_eq!(layout::ITEM_SLOTS.len(), RING.len());
    for (slot, id) in layout::ITEM_SLOTS.iter().zip(RING) {
        assert_eq!(
            slot.id, id,
            "the ring's order is not the declared item order"
        );
    }
    // The step functions are the ring's arithmetic, and they are the ones `dispatch` uses.
    assert_eq!(next_item(0, 3), 1);
    assert_eq!(next_item(2, 3), 0, "R2: the last item's next is the first");
    assert_eq!(
        prev_item(0, 3),
        2,
        "R2: the first item's previous is the last"
    );
    assert_eq!(prev_item(1, 3), 0);
}

/// **The ring's arithmetic, enumerated.** `next_item`/`prev_item` are the only place the chrome's wrap
/// lives, so the property is checked at every ring size the model can see rather than spot-checked: a
/// step stays in range, the two directions are inverses, `n` steps close the ring, and — the case this
/// leg exists for — **from item 0, `next` is 1 and `prev` is `n - 1` for any `n > 1`**. `0` is the
/// answer for a ring of one (or none), which is the only state in which there is nothing to step to.
#[test]
fn the_ring_steps_are_inverses_and_leave_item_zero_in_both_directions() {
    for n in 0..=5 {
        let span = if n == 0 { 1 } else { n };
        for i in 0..span {
            let next = next_item(i, n);
            let prev = prev_item(i, n);
            assert!(
                next < span && prev < span,
                "n={n} i={i} left the ring: next={next} prev={prev}"
            );
            if n <= 1 {
                assert_eq!(
                    (next, prev),
                    (0, 0),
                    "a ring of {n} has no neighbour, so both steps must be 0"
                );
                continue;
            }
            assert_eq!(next, if i + 1 == n { 0 } else { i + 1 }, "n={n} i={i} next");
            assert_eq!(prev, if i == 0 { n - 1 } else { i - 1 }, "n={n} i={i} prev");
            assert_eq!(
                prev_item(next, n),
                i,
                "n={n}: next then prev did not return to {i}"
            );
            assert_eq!(
                next_item(prev, n),
                i,
                "n={n}: prev then next did not return to {i}"
            );
        }
        if n > 1 {
            assert_eq!(next_item(0, n), 1, "n={n}: next from item 0 is stuck");
            assert_eq!(prev_item(0, n), n - 1, "n={n}: prev from item 0 is stuck");
        }
        if n > 0 {
            let mut k = 0;
            for _ in 0..n {
                k = next_item(k, n);
            }
            assert_eq!(k, 0, "n={n}: {n} steps did not close the ring");
        }
    }
}

/// **F1 — the ring wraps.** `Right` past the last chrome item is the first, `Left` past the first is
/// the last, and `n` presses return to where they started (R2).
#[test]
fn f1_the_chrome_ring_wraps_in_both_directions() {
    let c = Context::empty(SceneId::Art);
    let mut ui = Ui::new();
    // R8's zero state: the first D-pad press gives the chrome its first item, whatever the direction.
    for entry in [Nav::Up, Nav::Down, Nav::Left, Nav::Right] {
        let mut zero = Ui::new();
        assert_eq!(zero.dispatch(Action::Nav(entry), &c), Command::None);
        assert_eq!(
            zero.focus(),
            Some(Focus {
                pane: Pane::Chrome,
                item: 0
            }),
            "R8/U13: {entry:?} from the zero state did not enter at the first item"
        );
    }
    // The first press is the zero state's entry and is *consumed* by it (R8/U13), whichever direction
    // it was — so the ring starts walking on the second press.
    ui.dispatch(Action::Nav(Nav::Right), &c);
    assert_eq!(
        ui.focus_item(),
        Some(0),
        "the entry press moved the ring as well as entering"
    );
    ui.dispatch(Action::Nav(Nav::Right), &c);
    assert_eq!(ui.focus_item(), Some(1));
    ui.dispatch(Action::Nav(Nav::Right), &c);
    assert_eq!(ui.focus_item(), Some(2));
    ui.dispatch(Action::Nav(Nav::Right), &c);
    assert_eq!(
        ui.focus_item(),
        Some(0),
        "Right past the last item did not wrap"
    );
    ui.dispatch(Action::Nav(Nav::Left), &c);
    assert_eq!(
        ui.focus_item(),
        Some(2),
        "Left past the first item did not wrap"
    );
    // n presses return to the start, for any n (the entry is one of the n).
    let mut ui = Ui::new();
    for _ in 0..7 {
        ui.dispatch(Action::Nav(Nav::Right), &c);
    }
    assert_eq!(ui.focus_item(), Some(0));
}

/// **The pane takes its item count from the scene's kind** (§3). This is the shape `LIST` fills: a `Ui`
/// whose pane holds the list has rows, and the *same* `Ui` told that an item-less scene is up has none —
/// which is the difference between `Up` entering and `Up` staying in the chrome (§1.4).
#[test]
fn the_pane_takes_its_item_count_from_the_scene_kind() {
    let c = Context::empty(SceneId::Art);
    let mut ui = ui_with_list(3);
    assert_eq!(ui.scene_state(), SceneState::List(List::with_rows(3)));
    ui.dispatch(Action::Nav(Nav::Down), &c);
    ui.dispatch(Action::Nav(Nav::Up), &c);
    assert_eq!(
        ui.focus(),
        Some(Focus {
            pane: Pane::Scene,
            item: 0
        }),
        "Up did not enter a list with rows"
    );
    // The same `Ui`, told an item-less scene is up: `art`/`title_card`/`blank`/`boot` declare
    // `focus = "none"`, so there is nothing to hand the focus to and no file for that kind.
    ui.show_scene(SceneState::Unfocusable);
    ui.dispatch(Action::Back, &c);
    ui.dispatch(Action::Nav(Nav::Up), &c);
    assert_eq!(
        ui.focus().map(|f| f.pane),
        Some(Pane::Chrome),
        "Up entered a scene that declares focus = none"
    );
    assert_eq!(ui.scene_state(), SceneState::Unfocusable);
}

/// **F2 — one owner, no fall-through** (R1, U11). A navigation action moves the focus and never
/// reaches the transport; an activation never moves the focus; and a scene's `Ignored` horizontal step
/// stays in the scene rather than being handed to the chrome.
#[test]
fn f2_each_action_has_exactly_one_owner() {
    let items3 = ctx(SceneId::Art, Edge::ExitToChrome);
    let mut ui = ui_with_list(3);
    ui.dispatch(Action::Nav(Nav::Down), &items3); // R8 entry: chrome, item 0

    // In the chrome: Left/Right ring, and neither is a transport command. (`Down` enters the scene
    // below, since either vertical direction is the transfer axis — ruled 2026-12-05.)
    for nav in [Nav::Right, Nav::Left] {
        assert_eq!(
            ui.dispatch(Action::Nav(nav), &items3),
            Command::None,
            "a Nav reached the transport or the cycle: {nav:?}"
        );
        assert_eq!(
            ui.focus().map(|f| f.pane),
            Some(Pane::Chrome),
            "{nav:?} left the chrome"
        );
    }
    // Activate performs the item's verb and leaves the focus where it was.
    let before = ui.focus();
    assert_eq!(
        ui.dispatch(Action::Activate, &items3),
        Command::Transport(Verb::TrackPrev),
        "A on `previous` is not the declared `track_prev` verb"
    );
    assert_eq!(ui.focus(), before, "an activation moved the focus");
    // `Back` in the chrome is a no-op (§1.4), and it is not a scene cycle either.
    assert_eq!(ui.dispatch(Action::Back, &items3), Command::None);
    assert_eq!(ui.focus(), before);

    // Up **or** Down changes pane (ruled 2026-12-05), and only because the scene has items.
    assert_eq!(ui.dispatch(Action::Nav(Nav::Down), &items3), Command::None);
    assert_eq!(
        ui.focus(),
        Some(Focus {
            pane: Pane::Scene,
            item: 0
        }),
        "Down did not enter the list"
    );
    ui.dispatch(Action::Back, &items3);
    assert_eq!(ui.dispatch(Action::Nav(Nav::Up), &items3), Command::None);
    assert_eq!(
        ui.focus(),
        Some(Focus {
            pane: Pane::Scene,
            item: 0
        }),
        "Up did not enter the list"
    );

    // In the scene: Nav never transports, Activate asks the shell to retarget to the focused row
    // (`LIST`'s only scene activation that reaches the transport), Back returns to the chrome's
    // remembered item, and a horizontal step is `Ignored` rather than falling through.
    for action in [Action::Nav(Nav::Down), Action::Nav(Nav::Right)] {
        assert_eq!(
            ui.dispatch(action, &items3),
            Command::None,
            "{action:?} left the scene"
        );
        assert_eq!(
            ui.focus().map(|f| f.pane),
            Some(Pane::Scene),
            "{action:?} left the scene"
        );
    }
    assert_eq!(
        ui.dispatch(Action::Activate, &items3),
        Command::Track(ui.scene_item()),
        "A on a list row did not ask for the row's track"
    );
    ui.dispatch(Action::Back, &items3);
    assert_eq!(
        ui.focus(),
        Some(Focus {
            pane: Pane::Chrome,
            item: 0
        })
    );
    // Nothing but the scene cycle produces a scene command.
    for action in [Action::Activate, Action::Back, Action::Nav(Nav::Right)] {
        assert!(
            !matches!(ui.dispatch(action, &items3), Command::Scene(_)),
            "{action:?} produced a scene change"
        );
    }
}

/// **F4 — state survives** (§1.7, R5). Both panes remember their position across a scene excursion and
/// across the zero state's one-way entry, and a re-entry restores the remembered row rather than the
/// policy's first item.
#[test]
fn f4_both_panes_remember_their_positions() {
    let items = ctx(SceneId::Art, Edge::ExitToChrome);
    let mut ui = ui_with_list(4);
    ui.dispatch(Action::Nav(Nav::Right), &items); // the zero state's entry: chrome item 0
    ui.dispatch(Action::Nav(Nav::Right), &items); // chrome: 0 -> 1
    ui.dispatch(Action::Nav(Nav::Right), &items); // chrome: 1 -> 2
    assert_eq!(ui.focus_item(), Some(2));
    assert_eq!(ui.chrome_item(), 2);
    // Into the scene, two rows down.
    ui.dispatch(Action::Nav(Nav::Up), &items);
    assert_eq!(
        ui.focus(),
        Some(Focus {
            pane: Pane::Scene,
            item: 0
        })
    );
    ui.dispatch(Action::Nav(Nav::Down), &items);
    ui.dispatch(Action::Nav(Nav::Down), &items);
    assert_eq!(
        ui.focus(),
        Some(Focus {
            pane: Pane::Scene,
            item: 2
        })
    );
    // Out with `B`: the chrome's *remembered* item, not its first.
    assert_eq!(ui.dispatch(Action::Back, &items), Command::None);
    assert_eq!(
        ui.focus(),
        Some(Focus {
            pane: Pane::Chrome,
            item: 2
        })
    );
    // Back in: the scene's remembered row wins on re-entry (R5).
    ui.dispatch(Action::Nav(Nav::Up), &items);
    assert_eq!(
        ui.focus(),
        Some(Focus {
            pane: Pane::Scene,
            item: 2
        }),
        "a re-entry did not restore the scene's remembered row"
    );
    // A scene change does not reset either pane (the shell re-enters with the new context).
    let other = ctx(SceneId::Art, Edge::ExitToChrome);
    assert!(matches!(
        ui.dispatch(Action::SceneNext, &other),
        Command::Scene(SceneId::List)
    ));
    assert_eq!(
        ui.focus(),
        Some(Focus {
            pane: Pane::Scene,
            item: 2
        })
    );
}

/// **R3/R4 — the transfer axis is spatial, and the scene declares its own edge.** `Up` **or** `Down`
/// enters the scene (ruled 2026-12-05), and only when it has items; a scene's last row leaves or wraps
/// as it declares.
#[test]
fn the_transfer_axis_and_the_scene_edge_are_declared() {
    let empty = Context::empty(SceneId::Art);
    let mut ui = Ui::new();
    ui.dispatch(Action::Nav(Nav::Down), &empty);
    ui.dispatch(Action::Nav(Nav::Up), &empty);
    assert_eq!(
        ui.focus(),
        Some(Focus {
            pane: Pane::Chrome,
            item: 0
        }),
        "Up entered a scene with no items (§1.4)"
    );
    ui.dispatch(Action::Nav(Nav::Down), &empty);
    assert_eq!(
        ui.focus_item(),
        Some(0),
        "Down in the chrome moved the focus"
    );

    // With items: Down enters too, at the same declared row.
    let items = ctx(SceneId::Art, Edge::ExitToChrome);
    let mut ui = ui_with_list(2);
    ui.dispatch(Action::Nav(Nav::Right), &items); // entry: chrome item 0
    ui.dispatch(Action::Nav(Nav::Down), &items); // Down enters at row 0
    assert_eq!(
        ui.focus(),
        Some(Focus {
            pane: Pane::Scene,
            item: 0
        }),
        "Down did not enter the scene at the declared row"
    );

    // Up enters the same way, and a step past the last row exits to the chrome's remembered item.
    let mut ui = ui_with_list(2);
    ui.dispatch(Action::Nav(Nav::Right), &items); // entry: chrome item 0
    ui.dispatch(Action::Nav(Nav::Right), &items); // chrome: 1
    ui.dispatch(Action::Nav(Nav::Up), &items);
    assert_eq!(
        ui.focus(),
        Some(Focus {
            pane: Pane::Scene,
            item: 0
        })
    );
    ui.dispatch(Action::Nav(Nav::Down), &items);
    assert_eq!(
        ui.focus(),
        Some(Focus {
            pane: Pane::Scene,
            item: 1
        })
    );
    ui.dispatch(Action::Nav(Nav::Down), &items);
    assert_eq!(
        ui.focus(),
        Some(Focus {
            pane: Pane::Chrome,
            item: 1
        }),
        "the scene's last row did not exit to the chrome's remembered item"
    );
    // A 1-D list ignores the horizontal axis, in the scene (R1: it never falls through).
    ui.dispatch(Action::Nav(Nav::Up), &items);
    let before = ui.focus();
    for nav in [Nav::Left, Nav::Right] {
        assert_eq!(ui.dispatch(Action::Nav(nav), &items), Command::None);
        assert_eq!(ui.focus(), before, "{nav:?} moved a 1-D list");
    }
    // The other edge policy wraps instead of leaving.
    let wrap = ctx(SceneId::Art, Edge::Wrap);
    let mut ui = ui_with_list(2);
    ui.dispatch(Action::Nav(Nav::Up), &wrap); // entry: chrome item 0
    ui.dispatch(Action::Nav(Nav::Up), &wrap); // Up enters the scene at the remembered row (0)
    assert_eq!(
        ui.focus(),
        Some(Focus {
            pane: Pane::Scene,
            item: 0
        })
    );
    ui.dispatch(Action::Nav(Nav::Up), &wrap); // a *step* up from row 0 wraps to the last
    assert_eq!(
        ui.focus(),
        Some(Focus {
            pane: Pane::Scene,
            item: 1
        }),
        "Wrap did not roll the first row to the last"
    );
    ui.dispatch(Action::Nav(Nav::Down), &wrap);
    assert_eq!(
        ui.focus(),
        Some(Focus {
            pane: Pane::Scene,
            item: 0
        })
    );
}

/// **F5's model half — exactly one indicator** (R6). The focus is one `Option`, and the surface's
/// indicator reads only the chrome's index, so a scene focus cannot also draw the chrome's caret (U7).
#[test]
fn f5_the_model_can_hold_only_one_focus() {
    let items = ctx(SceneId::Art, Edge::ExitToChrome);
    let mut ui = ui_with_list(3);
    assert_eq!(ui.focus(), None);
    assert_eq!(ui.focus_item(), None);
    ui.dispatch(Action::Nav(Nav::Down), &items);
    assert_eq!(
        ui.focus_item(),
        Some(0),
        "the chrome's focus is not the indicator's index"
    );
    ui.dispatch(Action::Nav(Nav::Up), &items);
    assert_eq!(
        ui.focus_item(),
        None,
        "a scene focus still handed the chrome's caret index to the surface"
    );
    assert!(matches!(
        ui.focus(),
        Some(Focus {
            pane: Pane::Scene,
            ..
        })
    ));
}

/// **R8's zero state and the global keys.** Before any D-pad press: no focus, `A` and `B` are ignored,
/// `Start` is not, and neither `L` nor `R` disturbs the state (they cycle the scene, which is not a
/// pane).
#[test]
fn r8_the_zero_state_ignores_everything_but_start_and_the_cycle() {
    let c = Context::empty(SceneId::Art);
    let mut ui = Ui::new();
    for action in [Action::Activate, Action::Back] {
        assert_eq!(ui.dispatch(action, &c), Command::None);
        assert_eq!(ui.focus(), None, "{action:?} gave the zero state a focus");
    }
    assert_eq!(
        ui.dispatch(Action::TransportToggle, &c),
        Command::Transport(Verb::TransportToggle),
        "Start is not global (it must work before anything is focused, R9's one key)"
    );
    assert_eq!(ui.focus(), None, "Start moved the focus");
    assert!(matches!(
        ui.dispatch(Action::SceneNext, &c),
        Command::Scene(SceneId::List)
    ));
    assert_eq!(ui.focus(), None, "the scene cycle moved the focus");
}

/// **The scene cycle is the declared ring, both ways** (§1.5, and `BOOT`'s amendment to it: U15, F12).
/// `R`/`L` walk `SceneId::IMPLEMENTED` and wrap, and `prev` is derived from `next` rather than written
/// twice — but since `BOOT` the ring is the registry **minus** the scenes the spec keeps out of it, and
/// the boot screen is one of them (`cycle = false`): it is entered by the shell before a transport exists
/// and left by `Start`, so a ring that could walk into it would strand the listener on a screen no key
/// answers.
#[test]
fn the_scene_cycle_walks_the_declared_ring_and_never_the_boot_screen() {
    // The registry, and the ring the spec declares inside it (`BOOT`, U15/§6.2, F12). Before `BOOT` the
    // claim was "the ring *is* the registry": every scene declared cyclic, so walking `IMPLEMENTED` was
    // the whole rule. Now the two differ by one member, so the leg has to name it and hold the ring
    // closed under both directions.
    let ring: Vec<SceneId> = SceneId::IMPLEMENTED
        .iter()
        .copied()
        .filter(|scene| scene.cycles())
        .collect();
    assert_eq!(
        ring.len(),
        SceneId::IMPLEMENTED.len() - 1,
        "`BOOT` takes exactly one scene out of the ring"
    );
    assert!(
        !ring.contains(&SceneId::Boot) && !SceneId::Boot.cycles(),
        "and the scene it takes out is the boot screen's"
    );
    for scene in SceneId::IMPLEMENTED {
        if !scene.cycles() {
            // Neither direction *enters* it, and neither direction is stranded by it: from the screen the
            // ring skips, both steps land inside the ring. `L` and `R` cannot leave the album on a screen
            // no key answers, and they cannot reach one.
            assert_ne!(scene.next(), scene, "{} is a step onto itself", scene.id());
            assert_ne!(scene.prev(), scene);
            assert!(scene.next().cycles() && scene.prev().cycles());
            continue;
        }
        assert_eq!(
            scene.prev().next(),
            scene,
            "prev/next disagree at {}",
            scene.id()
        );
        assert_eq!(scene.next().prev(), scene);
    }
    let mut ui = Ui::new();
    let mut scene = SceneId::Art;
    for _ in 0..ring.len() {
        let c = Context::empty(scene);
        scene = match ui.dispatch(Action::SceneNext, &c) {
            Command::Scene(s) => s,
            other => panic!("SceneNext produced {other:?}"),
        };
    }
    assert_eq!(scene, SceneId::Art, "R did not wrap the ring");
    let c = Context::empty(SceneId::Art);
    assert!(matches!(
        ui.dispatch(Action::ScenePrev, &c),
        Command::Scene(SceneId::Blank)
    ));
}

/// `BOOT` F10 (ALBUM-UI.md §7.2): while the boot screen is up, **no action but `Start` reaches the
/// panes** — and the refusals are counted where the rule lives.
///
/// The count is asserted inside the model on purpose. The runtime leg (`[album-rom] boot: started …
/// refused=N`) reads `Ui::boot_refused`, so a firmware that implemented the gate but forgot to count, or
/// counted in its own variable, fails the leg rather than passing with a `refused=0` nobody produced.
#[test]
fn the_boot_screen_answers_nothing_but_start_and_counts_every_refusal() {
    let mut ui = Ui::at(Boot::Unstarted);
    assert_eq!(ui.boot(), Boot::Unstarted);
    assert_eq!(ui.boot_refused(), 0);
    // The zero state, before anything is possible: no focus, and the boot screen does not create one.
    assert_eq!(ui.focus(), None);

    // Every action the map can produce except `Start`. The scene for the context is the boot screen's
    // own — the one the generated registry puts first — because the refusal is the model's rule and not a
    // property of whatever happens to be on screen.
    let refused = [
        Action::Nav(Nav::Up),
        Action::Nav(Nav::Down),
        Action::Nav(Nav::Left),
        Action::Nav(Nav::Right),
        Action::Activate,
        Action::Back,
        Action::ScenePrev,
        Action::SceneNext,
        Action::BackdropToggle,
    ];
    let ctx = Context::for_scene(SceneId::Boot, 0);
    for (i, action) in refused.iter().enumerate() {
        assert_eq!(
            ui.dispatch(*action, &ctx),
            Command::None,
            "the boot screen answered {action:?}"
        );
        assert_eq!(
            ui.boot_refused(),
            i as u32 + 1,
            "the refusal was not counted"
        );
        assert_eq!(ui.focus(), None, "a refused action touched the panes");
    }

    // The gate is on the **action**, not the button: `Activate` on a chrome item can perform the very
    // same verb (`transport_toggle`), and that is not the boot screen's answer.
    assert!(!Ui::boot_allows(Action::Activate));
    assert!(Ui::boot_allows(Action::TransportToggle));

    // `Start` — one press, not counted as a refusal, and the model is still unstarted: what the press
    // *requests* is the transport verb; the shell turns it into the arm and only then calls `start()`.
    assert_eq!(
        ui.dispatch(Action::TransportToggle, &ctx),
        Command::Transport(Verb::TransportToggle)
    );
    assert_eq!(
        ui.boot(),
        Boot::Unstarted,
        "the press does not start the album by itself"
    );
    assert_eq!(ui.boot_refused(), refused.len() as u32);

    // The transition the shell performs, and the contrast that makes the leg worth having: the same
    // actions, on the same scene, now reach the panes.
    ui.start();
    assert_eq!(ui.boot(), Boot::Started, "`start` is idempotent and total");
    ui.start();
    assert_eq!(ui.boot(), Boot::Started);
    assert_eq!(ui.dispatch(Action::Nav(Nav::Right), &ctx), Command::None);
    assert_eq!(
        ui.focus(),
        Some(Focus {
            pane: Pane::Chrome,
            item: 0
        }),
        "R8's entry from the zero state: the first chrome item"
    );
    let refused_before = ui.boot_refused();
    assert!(matches!(
        ui.dispatch(Action::SceneNext, &ctx),
        Command::Scene(_)
    ));
    assert_eq!(
        ui.boot_refused(),
        refused_before,
        "nothing is refused once the album has started"
    );

    // And a started model is a model that was never at a boot screen: `Ui::new()` and `Ui::at(Started)`
    // are the same object, so the boot screen cannot leave a second reading of the panes behind.
    let mut same = Ui::at(Boot::Started);
    let c = Context::empty(SceneId::Art);
    assert_eq!(
        same.dispatch(Action::SceneNext, &c),
        Ui::new().dispatch(Action::SceneNext, &c)
    );
}

/// **§2.1's map, and §2.2's precedence.** One row per button, `Select` unbound, and a frame carrying two
/// edges resolves to the earlier row — `Start` before the cycle before the pane's own actions.
#[test]
fn the_map_is_the_tables_and_precedence_is_its_order() {
    assert_eq!(action_for(BTN_START), Some(Action::TransportToggle));
    assert_eq!(action_for(BTN_L), Some(Action::ScenePrev));
    assert_eq!(action_for(BTN_R), Some(Action::SceneNext));
    assert_eq!(action_for(BTN_UP), Some(Action::Nav(Nav::Up)));
    assert_eq!(action_for(BTN_DOWN), Some(Action::Nav(Nav::Down)));
    assert_eq!(action_for(BTN_LEFT), Some(Action::Nav(Nav::Left)));
    assert_eq!(action_for(BTN_RIGHT), Some(Action::Nav(Nav::Right)));
    assert_eq!(action_for(BTN_A), Some(Action::Activate));
    assert_eq!(action_for(BTN_B), Some(Action::Back));
    assert_eq!(
        action_for(BTN_SELECT),
        Some(Action::BackdropToggle),
        "Select is the backdrop toggle (R3)"
    );
    assert_eq!(action_for(0), None);

    // Precedence, in §2.2's order: Start > L/R > the pane-local rows.
    assert_eq!(
        action_for(BTN_START | BTN_RIGHT),
        Some(Action::TransportToggle)
    );
    assert_eq!(action_for(BTN_START | BTN_A), Some(Action::TransportToggle));
    assert_eq!(action_for(BTN_L | BTN_RIGHT), Some(Action::ScenePrev));
    assert_eq!(action_for(BTN_R | BTN_A), Some(Action::SceneNext));
    assert_eq!(action_for(BTN_A | BTN_RIGHT), Some(Action::Nav(Nav::Right)));
    assert_eq!(action_for(BTN_B | BTN_DOWN), Some(Action::Nav(Nav::Down)));
    // `Select` is last: it never outranks a press that was mapped before it.
    assert_eq!(action_for(BTN_SELECT | BTN_B), Some(Action::Back));
    assert_eq!(
        action_for(BTN_SELECT | BTN_START),
        Some(Action::TransportToggle)
    );
    // The map's rows are all inside the button bits the seam can report.
    for row in album_player::ui::MAP {
        assert_ne!(row.buttons, 0);
        assert_eq!(row.buttons & !album_player::keys::BUTTON_MASK, 0);
    }
}

/// **§6's closed verb vocabulary, read from the declaration.** Each chrome item's `activate` resolves,
/// and it names the verb rather than its position — so a re-layout cannot silently change what a press
/// on `previous` does.
#[test]
fn the_chrome_items_verbs_come_from_the_declaration() {
    assert_eq!(verb_for("track_prev"), Some(Verb::TrackPrev));
    assert_eq!(verb_for("transport_toggle"), Some(Verb::TransportToggle));
    assert_eq!(verb_for("track_next"), Some(Verb::TrackNext));
    assert_eq!(verb_for("teleport"), None, "an unknown verb resolved");
    for (slot, id) in layout::ITEM_SLOTS.iter().zip(RING) {
        assert_eq!(slot.id, id);
    }
    for slot in 0..layout::ITEM_SLOTS.len() {
        assert!(
            verb_of_item(slot).is_some(),
            "{} names no verb from §6's vocabulary",
            layout::ITEM_SLOTS[slot].id
        );
    }
    // And the model performs it, one item at a time.
    let c = Context::empty(SceneId::Art);
    let mut ui = Ui::new();
    ui.dispatch(Action::Nav(Nav::Down), &c);
    assert_eq!(
        ui.dispatch(Action::Activate, &c),
        Command::Transport(Verb::TrackPrev)
    );
    ui.dispatch(Action::Nav(Nav::Right), &c);
    assert_eq!(
        ui.dispatch(Action::Activate, &c),
        Command::Transport(Verb::TransportToggle)
    );
    ui.dispatch(Action::Nav(Nav::Right), &c);
    assert_eq!(
        ui.dispatch(Action::Activate, &c),
        Command::Transport(Verb::TrackNext)
    );
}

/// **The premise of §2.2's scene rule — this is not the rule itself.** A `Nav` never asks the shell
/// for anything: it is a pane move, so `Command::Scene` and `Command::Transport` can only come from an
/// edge. That is what makes "a scene change takes the frame" sound — it can drop a repeat without
/// ever dropping a scene request (a repeat maps to `Nav` only, §2.3). Asserted in the state where a
/// wrong arm would show: a scene with rows and an `ExitToChrome` edge. The rule itself is
/// [`a_scene_change_takes_the_frame`].
#[test]
fn a_nav_never_asks_the_shell_for_a_scene_or_the_transport() {
    for nav in [Nav::Up, Nav::Down, Nav::Left, Nav::Right] {
        let mut ui = ui_with_list(4);
        let context = ctx(SceneId::Blank, Edge::ExitToChrome);
        // R8's entry, then the transfer axis: the focus is in the scene, on a row.
        let _ = ui.dispatch(Action::Nav(Nav::Right), &context);
        let _ = ui.dispatch(Action::Nav(Nav::Up), &context);
        assert_eq!(ui.focus().map(|focus| focus.pane), Some(Pane::Scene));
        let command = ui.dispatch(Action::Nav(nav), &context);
        assert!(
            !matches!(command, Command::Scene(_) | Command::Transport(_)),
            "{nav:?} returned {command:?} — a Nav is a pane move, never a shell request"
        );
    }
}

/// **§2.2's rule, asserted: a scene change takes the frame.** If the frame's edge cycles the scene,
/// the repeat is not dispatched at all — even when it would have moved the focus — because it was
/// armed while the *old* scene was up, and its `Nav` would be decided against that scene's edge
/// policy. The control is the same event with a non-scene edge: the repeat still steps the ring.
#[test]
fn a_scene_change_takes_the_frame() {
    let context = ctx(SceneId::Blank, Edge::ExitToChrome);

    // Control: `Start` is not a scene change, so a held direction still steps the ring. The focus is
    // entered first (R8 puts it on item 0), so the repeat's step is what `moves` and the item show.
    let mut ui = ui_with_list(4);
    let _ = ui.dispatch(Action::Nav(Nav::Right), &context);
    assert_eq!(ui.focus_item(), Some(0));
    let control = ui.dispatch_event(BTN_START, BTN_RIGHT, &context);
    assert_eq!(control.moves, 1, "the repeat did not step the ring");
    assert_eq!(
        ui.focus_item(),
        Some(1),
        "the repeat did not reach the second item"
    );
    assert!(matches!(
        control.commands[0],
        Command::Transport(Verb::TransportToggle)
    ));

    // The rule: `R` cycles the scene, so the repeat's slot is empty and the focus does not move.
    let mut ui = ui_with_list(4);
    let _ = ui.dispatch(Action::Nav(Nav::Right), &context);
    let cycled = ui.dispatch_event(BTN_R, BTN_RIGHT, &context);
    assert!(
        matches!(cycled.commands[0], Command::Scene(SceneId::Art)),
        "the edge's scene command was not handed to the shell: {:?}",
        cycled.commands[0]
    );
    assert_eq!(
        cycled.commands[1],
        Command::None,
        "the repeat was dispatched"
    );
    assert_eq!(
        cycled.moves, 0,
        "the repeat moved the focus against the old scene"
    );
    assert_eq!(ui.focus_item(), Some(0), "the repeat moved the ring");

    // And a scene edge with no repeat still does its job: the rule drops a repeat, never an edge.
    let mut ui = ui_with_list(4);
    let alone = ui.dispatch_event(BTN_R, 0, &context);
    assert!(matches!(alone.commands[0], Command::Scene(SceneId::Art)));
    assert_eq!(alone.commands[1], Command::None);
    assert_eq!(alone.moves, 0);
}

/// **F3 — the pane handoff reaches the list and returns.** `Up` **or** `Down` enters the list
/// (ruled 2026-12-05), and a *cold* entry focuses the **first** row (`enter = "first"`) whatever the
/// transport is playing — the now-playing row is a `*` mark, not the cursor. `Down` past the last row
/// leaves for the chrome's remembered item, and a re-entry restores the scene's remembered cursor.
#[test]
fn f3_the_pane_handoff_reaches_the_list_and_returns() {
    // Track 5 is playing; the cold entry must still start at row 0 (the ruling), not row 5.
    let cold = Context::for_scene(SceneId::List, 5);
    let mut ui = Ui::new();
    ui.show_scene(SceneState::List(List::with_rows(12)));
    // R8/U13: the first D-pad press enters the chrome; then `Down` is the transfer (R3, amended).
    ui.dispatch(Action::Nav(Nav::Right), &cold);
    assert_eq!(ui.dispatch(Action::Nav(Nav::Down), &cold), Command::None);
    assert_eq!(
        ui.focus(),
        Some(Focus {
            pane: Pane::Scene,
            item: 0
        }),
        "the cold entry did not focus the first row (enter = first)"
    );
    // Eleven rows reach the last one; one more is the declared `exit_to_chrome`.
    for _ in 0..11 {
        ui.dispatch(Action::Nav(Nav::Down), &cold);
    }
    assert_eq!(
        ui.focus(),
        Some(Focus {
            pane: Pane::Scene,
            item: 11
        })
    );
    ui.dispatch(Action::Nav(Nav::Down), &cold);
    assert_eq!(
        ui.focus(),
        Some(Focus {
            pane: Pane::Chrome,
            item: 0
        }),
        "the list's last row did not exit to the chrome"
    );
    // Back in: the remembered row, not the cold policy.
    ui.dispatch(Action::Nav(Nav::Up), &cold);
    assert_eq!(ui.scene_item(), 11, "a re-entry did not restore the cursor");
    assert_eq!(ui.dispatch(Action::Back, &cold), Command::None);
    assert_eq!(
        ui.focus(),
        Some(Focus {
            pane: Pane::Chrome,
            item: 0
        })
    );
    ui.dispatch(Action::Nav(Nav::Up), &cold);
    assert_eq!(
        ui.scene_item(),
        11,
        "the scene forgot its cursor across Back"
    );
}

/// **F7 — the focus is the list's cursor, and the window follows it** (R5/§1.7). A row move moves
/// the focus *and* the scroll under the declared window, and an activation names the cursor's
/// absolute track rather than a window-local row.
#[test]
fn f7_the_focus_is_the_lists_cursor_and_the_window_follows_it() {
    let c = Context::for_scene(SceneId::List, 0);
    let mut ui = Ui::new();
    ui.show_scene(SceneState::List(List::with_rows(12)));
    ui.dispatch(Action::Nav(Nav::Right), &c); // R8's chrome entry
    ui.dispatch(Action::Nav(Nav::Up), &c); // the transfer into the list, row 0
    assert_eq!(ui.scene_item(), 0);
    assert_eq!(ui.scene_scroll(), 0);
    let max_scroll = 12 - LIST_WINDOW;
    for row in 1..=11 {
        ui.dispatch(Action::Nav(Nav::Down), &c);
        assert_eq!(ui.scene_item(), row, "the focus is not the list's cursor");
        assert_eq!(
            ui.scene_scroll(),
            row.saturating_sub(LIST_WINDOW - 1).min(max_scroll),
            "the window did not follow the cursor at row {row}"
        );
    }
    // A row activation names the absolute track the cursor is on.
    assert_eq!(ui.dispatch(Action::Activate, &c), Command::Track(11));
    assert_eq!(
        LIST_WINDOW, 8,
        "the list window is not the element's declared text_rows"
    );
}

/// **F12 — `previous` restarts inside the dwell and goes back after it** (§4.5, U14). The rule is
/// one function of the *painted* visit: under two seconds it is the previous track (wrapping), and
/// from two seconds it is the current track at 0. F14's paused target choice is the same function
/// on the displayed visit (0 after a press), which is why the sequence below is also its witness.
#[test]
fn f12_previous_restarts_inside_the_dwell_and_goes_back_after_it() {
    // Under the dwell: back one track, wrapping at 0.
    assert_eq!(previous_target(2, 0, 3), 1);
    assert_eq!(previous_target(0, 0, 3), 2);
    // At and past the dwell: the current track, at 0 (the shell re-opens it).
    assert_eq!(
        previous_target(2, PREVIOUS_DWELL_SAMPLES, 3),
        2,
        "the dwell boundary did not restart the current track"
    );
    assert_eq!(previous_target(2, PREVIOUS_DWELL_SAMPLES + 1, 3), 2);
    // One sample short is still the previous track.
    assert_eq!(previous_target(2, PREVIOUS_DWELL_SAMPLES - 1, 3), 1);
    // The paused sequence (F14's choice half): each press reads the displayed visit, which is 0
    // after the first, so two presses go back two tracks rather than restarting.
    let mut target = 2;
    target = previous_target(target, 0, 3);
    assert_eq!(target, 1);
    target = previous_target(target, 0, 3);
    assert_eq!(target, 0);
    // An empty album has no target; the shell never calls it, but the function is total.
    assert_eq!(previous_target(0, 0, 0), 0);
}

/// **The interaction fields the shell reads are the declared ones** (D9: one rule, one copy). The
/// list's `focus`/`enter`/`edge` live in `layout_spec.toml` and are emitted into `layout::SCENES`;
/// the model's edge comes from there, not from a second table in `ui.rs`.
#[test]
fn the_scene_interaction_fields_are_the_declared_ones() {
    for scene in SceneId::IMPLEMENTED {
        let decl = layout::SCENES
            .iter()
            .find(|decl| decl.id == scene.id())
            .unwrap_or_else(|| panic!("{} is implemented but not declared", scene.id()));
        let expected = if decl.edge == "wrap" {
            Edge::Wrap
        } else {
            Edge::ExitToChrome
        };
        assert_eq!(
            Context::for_scene(scene, 0).edge,
            expected,
            "{}'s declared edge is not what the model reads",
            scene.id()
        );
        let expected = match decl.enter {
            "now_playing" => Enter::NowPlaying,
            "last" => Enter::Last,
            "remembered" => Enter::Remembered,
            _ => Enter::First,
        };
        assert_eq!(
            Context::for_scene(scene, 0).enter,
            expected,
            "{}'s declared entry policy is not what the model reads",
            scene.id()
        );
    }
    let list = layout::SCENES
        .iter()
        .find(|decl| decl.id == "list")
        .expect("the spec declares the list");
    assert_eq!(list.focus, "items");
    assert_eq!(list.enter, "first");
}

/// **A pane's kind is the declaration's `focus`, read in one place.** `SceneState::declared` is the
/// only thing in the tree that turns `focus = "items"` into a pane with rows: the shell hands it the
/// album's row count and the spec says whether any of it is navigable. Asserted across every scene this
/// ROM implements, so a scene that *gains* items gains a list pane rather than needing a new `if` in
/// the shell — and this spec's exactly-one item scene is the reason `ui/scene/` has exactly one file.
#[test]
fn a_panes_kind_is_the_declarations_focus() {
    let mut item_scenes = 0;
    for scene in SceneId::IMPLEMENTED {
        let decl = layout::SCENES
            .iter()
            .find(|decl| decl.id == scene.id())
            .unwrap_or_else(|| panic!("{} is implemented but not declared", scene.id()));
        let state = SceneState::declared(scene, 7);
        match (decl.focus, &state) {
            ("items", SceneState::List(list)) => {
                item_scenes += 1;
                assert_eq!(
                    list.items(),
                    7,
                    "{}'s pane does not hold the rows the shell passed",
                    decl.id
                );
            }
            ("none", SceneState::Unfocusable) => {}
            (focus, state) => panic!(
                "{} declares focus = {focus} and the model gives {state:?}",
                decl.id
            ),
        }
    }
    assert_eq!(
        item_scenes, 1,
        "the spec's item scenes and `ui/scene/`'s files are not the same list"
    );
}

/// **A cold entry is the declared `enter` policy — all four values.** `LIST` declares `first` and F3
/// rules that one case, but the model reads `Context::enter`, which is the generated field, and the
/// bake's vocabulary has four values. Honouring only the shipped one would make a future declaration a
/// scene entering somewhere nobody wrote, so all four are exercised here; and under every policy a
/// *re-entry* is the remembered cursor (R5).
#[test]
fn a_cold_entry_follows_the_declared_enter_policy() {
    const ROWS: usize = 12;
    for (enter, want) in [
        (Enter::First, 0),
        (Enter::Last, ROWS - 1),
        // The one policy that reads the transport at all.
        (Enter::NowPlaying, 5),
        // "Whatever the scene still had" — a list that has never been entered has row 0.
        (Enter::Remembered, 0),
    ] {
        let c = Context {
            scene: SceneId::List,
            edge: Edge::Wrap,
            enter,
            now_playing: 5,
        };
        let mut list = List::with_rows(ROWS);
        assert_eq!(list.enter(&c), want, "a cold entry under {enter:?}");
        assert_eq!(
            list.cursor(),
            want,
            "the cursor left after a cold entry under {enter:?}"
        );
        // The entry never leaves the cursor it chose off screen.
        assert!(
            list.scroll() <= want && want < list.scroll() + LIST_WINDOW,
            "the window does not show the cursor a cold entry under {enter:?} chose"
        );
        // R5: the second entry is the remembered row, whatever the policy says.
        let moved = match list.handle(Action::Nav(Nav::Up), &c) {
            Handled::Handled(row) => row,
            other => panic!("a row move under a wrapped edge returned {other:?}"),
        };
        assert_ne!(moved, want, "the row move did not move");
        assert_eq!(
            list.enter(&c),
            moved,
            "a re-entry under {enter:?} did not keep the remembered cursor"
        );
    }
}

/// **A scene focus cannot outlive the scene's items.** `L`/`R` are global, so cycling from the list
/// to a `focus = "none"` scene returns the focus to the chrome's remembered item rather than leaving
/// it held by a pane with nothing to navigate; the list's remembered cursor survives.
#[test]
fn a_scene_change_away_from_an_item_less_scene_returns_the_focus_to_the_chrome() {
    let list = Context::for_scene(SceneId::List, 0);
    let mut ui = Ui::new();
    ui.show_scene(SceneState::List(List::with_rows(4)));
    ui.dispatch(Action::Nav(Nav::Right), &list); // R8's chrome entry
    ui.dispatch(Action::Nav(Nav::Up), &list); // into the list
    assert!(matches!(
        ui.focus(),
        Some(Focus {
            pane: Pane::Scene,
            ..
        })
    ));
    // The shell shows the next scene; it declares `focus = "none"`.
    ui.show_scene(SceneState::Unfocusable);
    assert_eq!(
        ui.focus(),
        Some(Focus {
            pane: Pane::Chrome,
            item: 0
        }),
        "the focus stayed in a scene with no items"
    );
    // The list keeps its cursor for the next entry (R5).
    ui.show_scene(SceneState::List(List::with_rows(4)));
    ui.dispatch(Action::Nav(Nav::Up), &list);
    assert_eq!(ui.scene_item(), 0);
}

/// **`Select`, the backdrop toggle (§8.1 R3).** Global like `Start`: it answers the same from either
/// pane and from the zero state, moves no focus, and is answered only in an album with a backdrop —
/// the product album names one, and an album without asks nothing of the shell.
#[test]
fn select_toggles_the_backdrop_from_anywhere_and_moves_no_focus() {
    let expect = if album_player::viz::BACKDROP {
        Command::Backdrop
    } else {
        Command::None
    };
    let c = Context::for_scene(SceneId::Art, 0);
    let mut ui = Ui::new();
    // The zero state.
    assert_eq!(ui.dispatch(Action::BackdropToggle, &c), expect);
    assert_eq!(ui.focus(), None, "Select moved the focus");
    // The chrome, on its second item: the focus stays where it was.
    ui.dispatch(Action::Nav(Nav::Right), &c);
    ui.dispatch(Action::Nav(Nav::Right), &c);
    let focus = ui.focus();
    assert_eq!(ui.dispatch(Action::BackdropToggle, &c), expect);
    assert_eq!(ui.focus(), focus, "Select moved the chrome's focus");
    // Through the posted-event path, as the ROM calls it.
    let d = ui.dispatch_event(BTN_SELECT, 0, &c);
    assert_eq!(d.commands[0], expect);
    assert_eq!(d.moves, 0);
}
