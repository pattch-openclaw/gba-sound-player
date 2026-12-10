# ALBUM-UI.md — the interaction spec: panes, focus, items, and who reads what

Status: **ruled 2026-11-27 from the caller's stated preference**, and written down because the plan of
record had no document for it. [`ALBUM-PLAYER.md`](ALBUM-PLAYER.md) stays the authority for
**geometry and budgets** (§5.0's layout spec, §5.1's pools, §5.5's faces, §9.0's refusals) and for the
**phases and gates** (§11, §13). This file is the authority for **behaviour**: which pane has the
focus, what each button means, what a scene owes the shell, and what has to be declared in
`layout_spec.toml` before any of it can be audited. Where the two disagree, the disagreement is
listed in §10 with the passage it supersedes — the plan is amended by reference, not silently.

It is **not** an implementation plan. §9 lists the work and marks the rungs that have landed; the
plan's own state is `ALBUM-PLAYER.md` §11.2 and its v1 checklist §17.1. Where this spec amends the plan,
§10 names the passage it supersedes rather than changing it silently.

**Review pass, 2026-11-28 — feasibility against the code, not a re-litigation of the model.** R1–R9,
the map and the phase ladder stand; what follows are the places the first draft was wrong about the
*code* it describes. **Fixed:** G1's recipe ("re-order the slots") was written as a swap of `right`
and `left`, and **G1's own rule refuses a swap** — a transposition reverses two adjacent items, so the
drawn row would read `play | prev | next` against a ring that reads `prev → play → next`; the fix is a
re-layout of three items into columns 21/23/25, which leaves 22/24/26–29 free (§4.1). **Added:** the
`U4`+`G2` pool arithmetic now carries the indicator term the first draft omitted — net **9** chrome
tiles / **462** distinct against today's 10 / 463, so option A is **pool-neutral**, and G6 is a
declaration gap rather than a budget gap (§4.1). **Specified:** the **delivery** half of the input
layer, which the first draft omitted entirely — the ISR posts one mapped `Action` today and **no repeat
ever reaches the application**, so "hold to walk the list" has no path at all, and a direction held
across the boot boundary keeps repeating (§2.1, G13/G14). **Re-priced:** U14's paused half is a **new
transport path**, not a one-line conditional — and U16 makes it a general one (§4.5). **Corrected:**
U9b's "the card's prompt restored" — the prompt has **never** been drawn and the card's four spans are
title/artist/year/counts (§7.2, G15, U15). **Stated honestly:** §4.4 names *this exact rule* as the one
it replaced with a dedicated restart button; the reconciliation is about *which* ledger the rule needs,
not about press timing, and C15 now says so (§10). New gaps **G13–G17** are the residue (**G13's delivery half is closed by UI-1d-b, 2026-12-03**; G14 waits for `BOOT`'s boot edge).

**Ruled by the caller, 2026-11-28 — the open questions this review raised are closed:**
**U14 = defer** the paused target to the resume. **U15 = the boot screen is its own scene**, `boot`,
`cycle = false` — not a conditional fifth span on the card (§6, §7.2). **U16 = track switching works
while paused**: `next`, `previous` and `A` on a list row all re-target and leave the transport
`Paused` at the new track's `0:00`, deferring the audio to the resume — one mechanism with U14 (§4.5).
**U17 = three icons and nothing else**: no `A` marker, no `L`/`R`/`B` affordance, because a thing that
cannot hold the focus cannot be activated; salience comes from a **spaced** ring plus a shape-bearing
caret (§4.1, §4.3). **U18 = no throwaway scenes in a product ROM** — a `product = false` variant or a
one-off gate ROM may carry one, and the schema's `product` field already says so. **Ring order
confirmed** `previous → play_pause → next`, drawn left to right with a gap (§4.1).

**Ruled by the caller, 2026-12-03 — the indicator may cross the chrome band's boundary.** Only the
*highlighting of the item* has to be right; a ring that overhangs the band into the title band is
acceptable. That removes §4.2's geometric argument ("the item icons must become sprites too"), and
with it UI-4's (then) dependency on `CHROME-OBJ`: the ring is its own PR, centred on the **BG** icon's cell, and the
icons stay background tiles (§4.2, U19, §9, §10 C18).

**Ruled by the caller, 2026-12-04 — UI-4's witness is the sprite audit, not a host preview.** The
ring's asset landed ahead of UI-4 as `assets/sprites/focus-ring.aseprite`, read by
`agb::include_aseprite!` and gated by `make album-sprites-check` (PR #227). That retires two steps
UI-4's row used to own: authoring a 1bpp text table (the `.aseprite` is the tracked source now) and
witnessing the picture through `preview` (which composites BG cells and cannot see a sprite at all).
**Ruled: `scripts/sprite_audit.py`'s unpacking report is UI-4's reviewer-facing witness**, with the
caller's inspection of the `ring-probe` ROM as the human leg; a host OBJ compositor stays §5.7's cost
to pay when a viz needs one (§9, §10 C19).

---

## 0. The preference, in the caller's words

> "I think the Up/Down/Left/Right buttons should be used for UI *navigation* and not pre-programmed
> sequences. The start button maybe makes sense as it is for a reserved play/pause as that's natural
> for a GBA game, but the select button iterating through scenes doesn't make much sense to me.
> Instead, I think scenes could be navigated between using the L/R shoulder buttons. R goes to the
> next scene, L goes to the previous scene. The A button would be used to trigger whatever effect is
> currently selected in the UI. … Importantly, the Chrome and any other UI menu should wrap … If the
> current scene has no menu UI items, the 'focus' should stay in the Chrome, otherwise, the 'focus'
> should transfer to the scene. … Scenes are responsible for handling inputs, and the Chrome handles
> its inputs separately. Both Scenes and the Chrome are stateful. Transitioning in and out of scenes
> should not destroy state, at a minimum for the Chrome."

Everything below is that model made precise enough to build, audit and refuse. Where the caller's
journey and the general rule disagreed, §11 lists the question instead of picking silently.

---

## 1. The model

### 1.1 Two panes, one focus

The screen has exactly **two input panes**:

| pane | what it is | what it may draw |
|---|---|---|
| **Chrome** | the always-shown bands (§5.0 `BANDS`), i.e. the transport items, the clock and the title line | its own band cells, via `Surface`'s chrome/foreground layers |
| **Scene** | the region rectangle (§5.0 `REGION`), one scene at a time | only inside its own rectangle (§5.2's backing rule) |

Exactly **one pane holds the focus** at any instant, and within it exactly **one item**. "Focus" is a
pane+index pair, not a tree: there is no nesting, no stack of menus, and no modal dialog. That is the
line that keeps §16's "no GUI toolkit" intact (§10, C1).

### 1.2 What an item is

- **A chrome item** is one of the transport actions the chrome draws, declared in the layout spec with
  an **identity**, the **verb** its activation performs, and a **slot**. The ruled v1 set is exactly
  **`previous`, `play_pause`, `next`**, in that order (2026-11-27) — the caller's "in the end the order
  should be `Previous Track`, `Play Pause`, `Next Track`". The list is finite, declared, and
  compile-time. **`restart` is retired (U4, ruled 2026-11-27):** its slot, its drawing and its
  `Action` go, and restarting a track becomes the `previous` item's **position-dependent** behaviour
  (§4.5). Order is a declared field the ring reads, and §4.1's refusal is **linear** on purpose: a
  ring's drawn row must not be a transposition of its ring order, because "two items swapped" is
  exactly the backwards-feeling layout G1 found. A variant that legitimately wanted the ring to *start*
  at a different item would need a cyclic relaxation; no declared variant wants one, so the rule stays
  sharp rather than permissive.
- **A scene item** is whatever that scene decides its navigable things are. For `list` it is one
  **track row**, derived from `ALBM1`'s `n_tracks` and the window geometry — i.e. **runtime data, not
  a spec constant**. For a scene with no items (`blank`, the `art` scene, the `title_card`), the set
  is empty and the pane can never take the focus — and **that is a declaration, not an error**: any
  scene kind may say `focus = "none"` (ruled 2026-11-28 at review), because whether a scene wants the
  focus is a product decision the spec records, not a property the bake may refuse. A credits panel
  or a lyrics page is `kind = "text"` and still unfocusable, and it must build.

Item identity is an **action**, never a pixel and never a *button*. `previous` is an item; the `Left`
button is not. The current spec's `[[variant.control]] key = "left"` conflates the two and is one of
the schema gaps in §6 (G3).

### 1.3 The rules of movement

| rule | statement |
|---|---|
| **R1 — one owner per action** | An action is delivered to the focused pane only. There is no broadcast, no "both try it", and no fallback ("if the scene ignores it, the chrome takes it"). |
| **R2 — the chrome is a ring** | Within the chrome, `Left`/`Right` move to the previous/next item **and wrap**: `next` → `previous` at the end, `previous` → `next` at the start. One item per press, one press per item. |
| **R3 — the chrome has no vertical axis** | The chrome is one 8 px row. `Up`/`Down` are **not** a wrap axis in the chrome; they are the **pane-transfer axis** (§1.5): **either enters the scene**, at the row the scene's declared `enter` policy names (ruled 2026-12-05; the earlier reading had `Up` only). The direction never chooses the row. This is the resolution of the caller's "the same should go for up/down" against a journey whose list exits at its edges — the ambiguity is U2. |
| **R4 — a scene owns its ring** | A scene's navigation is its own: 1-D rows, 2-D grid, or nothing. Whether its edges wrap or leave is **declared per scene** (`edge = "wrap" \| "exit_to_chrome"`), because the list's journey wants "one past the end → back to the chrome" while a grid would want "wrap". The default is `exit_to_chrome`; `wrap` is legal and must be declared. |
| **R5 — the pane remembers** | The chrome remembers its last item; the scene remembers its last cursor and scroll. Leaving a pane does **not** reset either, and **a remembered cursor wins on re-entry** — `enter` is what a cold entry (or a declared `first`) uses (§1.6, U3). |
| **R6 — exactly one indicator** | At most one focus indicator is visible: the focused pane draws it, the other draws none. Two indicators on screen at once is a bug, not a style. |
| **R7 — shape, not hue** | The indicator is carried by **shape and luminance** (§5.6). A palette inversion alone is refused: it is the "differs only in colour" defect the plan already names. |
| **R8 — the zero state** | **At boot no pane has the focus and no indicator is drawn.** The first **D-pad** press — *any* direction — gives the chrome the focus **on its first item** (`previous`, §4.1). The direction is not used: entry is always the first item, which is the caller's answer to U1/U13 (2026-11-27). A scene can never be the first pane to take focus. |
| **R9 — unstarted is not paused** | Before `Start` the product is in a **boot state**, not a transport state: no audio chain, no period served, no clock, and **every action except `Start` (and the BIOS chord) is discarded**. It is one one-way flag (`Boot::Unstarted → Boot::Started`), not a modal stack; §7 is its spec. |

### 1.4 The pane transfer

The chrome band sits **below** the region, so the transfer axis follows the screen: **`Up` moves into
the scene, `Down` moves toward the chrome.** Precisely:

| action | no focus yet (R8) | focus is in the chrome | focus is in the scene |
|---|---|---|---|
| `Up` | **chrome takes the focus**, on the **first item** (`previous`) | if the scene has items, the scene takes the focus (its `enter` policy chooses the item); if not, **stays in the chrome** | scene-local (usually one item up) |
| `Down` | **chrome takes the focus**, on the **first item** (`previous`) | no-op in the chrome (there is nothing below it) | scene-local; at the last item/row it leaves per `edge` |
| `Left` | **chrome takes the focus**, on the **first item** (`previous`) | chrome ring (R2) | scene-local |
| `Right` | **chrome takes the focus**, on the **first item** (`previous`) — which is the caller's journey's first `Right` | chrome ring (R2) | scene-local |
| `L`/`R` (shoulders) | **scene cycle, global** — focus stays in the zero state | **scene cycle, global** — `R` next, `L` previous, wrapping the implemented-set (§1.5) | same, still global |
| `A` | **ignored** (there is no focused item) | **activate the focused chrome item** | **activate the focused scene item** |
| `B` | ignored | no-op (B is the game's button, and the chrome is the bottom pane) | **leave the scene**, focus returns to the chrome's remembered item |
| `Start` | **transport toggle, global** — and before the first press, the one key that leaves R9's boot state | **transport toggle, global** (never contextual) | same — a scene cannot claim `Start` |

One thing the zero state deliberately does **not** do: it does not choose an item from the direction
pressed. Every D-pad direction enters at the ring's **first** item (`previous`), because "the first
thing in the list" is the only entry point that needs no convention; the journey's `Right Right` then
reads `previous` → `play_pause`, which is the same two presses the caller described.

Two consequences stated so they are not discovered later:

- **`Up` or `Down` from the chrome both enter the scene** (ruled 2026-12-05), at the scene's
  declared `enter` row — never a row chosen by the direction. The earlier reading had `Up` only,
  because the chrome is the bottom band; the caller's ruling is that either vertical key is the
  transfer, which keeps "focus transfers to the scene" free of a convention the listener has to
  remember.
- **Leaving by the scene's edge and leaving by `B` are the same destination** (the chrome's
  remembered item) and may differ in whether the scene's cursor is kept — `edge = "exit_to_chrome"`
  keeps it, and `B` keeps it too (R5). A scene that wants "B resets" declares it.

### 1.5 Scene cycle (L/R)

`R` → the next **implemented** scene in the variant's declared registry order; `L` → the previous,
wrapping. The registry is `layout::SCENES` filtered to `SceneId::IMPLEMENTED` (§5.2, Q20 (ii)'s
mechanism — the *order* is reused; the *button* changes). The cycle is global: it works from the
chrome and from inside a scene alike, and it does not touch either pane's remembered item.

`L`/`R` are **not** transport verbs any more. The old aliases (`R` = next track, `L` = previous) are
removed (§10, C2). The one platform carve-out survives: **`L + R + Start` is the BIOS soft reset**
and is suppressed at the key layer exactly as today (`keys.rs:129`, `SOFT_RESET_CHORD`), and **hold
`L` at boot** still selects `WAITCNT = 0` (§5.3) because it is read before the application starts.

### 1.6 Enter/leave semantics are the scene's

- **Enter policy.** Each scene declares which item gains focus when the pane is handed to it. The
  rule is: **a remembered cursor wins on re-entry; the policy is what a cold entry uses.** The list's
  policy is **`first`** (ruled 2026-12-05): the first time the pane takes the list's focus it starts
  at the top row, whatever the transport is playing — the now-playing row is a `*` mark, not a
  second cursor. `last`/`now_playing`/`remembered` remain legal policies, declared rather than coded
  per scene.
- **Leave.** A scene may observe that it lost the focus (to release a transient highlight, stop a
  blink timer, or commit a scroll). It is a notification, not a veto.
- **Activation.** `A` on a scene item calls that item's action. For the list that is "start this
  track from the beginning" — which is the transport's own **re-target to that track's start**
  (`start_track` + the fade/truncate/re-prime hand-off), not a seek: Q5 settled that the seam has no
  seek, and §4.5's wording is corrected for the same reason. It is also the *only* activation in the
  model that reaches the transport from a scene. While the transport is `Paused` it moves the
  displayed track and the resume plays it (U16, landed as `PAUSED-SEEK`, §4.5 "As landed").

### 1.7 State, residency, and what survives

There are three different things and the plan has only ever named one of them:

| thing | survives a scene change? | who owns it | cost to restore |
|---|---|---|---|
| **model state** — cursor, scroll offset, remembered index | **yes**, always | the pane | nothing (a few words of RAM) |
| **tile/map state** — the scene's VRAM and map entries | only if the scene is `resident`; otherwise re-pointed on entry (§5.1's residency options) | the surface | the switch/upload price, 212,386 c mean (§13 AP-3b L3) or the sliced upload (§10.2) |
| **chrome state** — remembered item, drawn indicator | **yes**, and the chrome is never unmapped | the shell | nothing; the chrome's cells are rewritten only when they change |

The caller's "transitioning in and out of scenes should not destroy state, at a minimum for the
chrome" is therefore **cheap for the chrome and free for model state**, and only the *pixels* of a
non-resident scene have to be rebuilt — which §5.1/§5.2 already price as an event (§13 AP-3b L3).

---

## 2. The input map

### 2.1 The map (this supersedes §5.3's table, see §10 C2)

| button | action (pane-independent) | scope |
|---|---|---|
| **Up** | `Nav(Up)` | focused pane; chrome → scene transfer (§1.4) |
| **Down** | `Nav(Down)` | focused pane; scene edge may leave |
| **Left** | `Nav(Left)` | focused pane; chrome wraps |
| **Right** | `Nav(Right)` | focused pane; chrome wraps |
| **A** | `Activate` | focused item |
| **B** | `Back` | scene → chrome; no-op in the chrome |
| **Start** | `TransportToggle` | **global** |
| **L** | `ScenePrev` | **global** |
| **R** | `SceneNext` | **global** |
| **Select** | `BackdropToggle` | **global**; only in an album with a `[viz] backdrop` (`ALBUM-PLAYER.md` §8.1 R3), otherwise unbound; §11 U5 (ruled 2026-12-09) |
| **L+R+Start** | BIOS soft reset | platform, never application state |
| **hold L at boot** | `WAITCNT = 0` | platform (read before the app starts) |

The mapping is a **const table** in the UI layer, not a branch per screen, and it is the same table in
every pane; *what an action does* is the pane's business, *which action a button produces* is not.
That is the separation `keys.rs`'s own header already asked for (2026-11-18; §10 C3).

**While `Boot::Unstarted` (§7, R9), the table is not consulted at all.** The only action dispatched
is `TransportToggle` from a `Start` edge; every other edge is **consumed and discarded**, including a
held D-pad's autorepeats — so a thumb resting on `Right` when `Start` is pressed cannot move the
focus on the frame the chain arms. The keys machine still samples and debounces (the vblank handler
is registered before boot work), it is the *dispatcher* that has one door.

**Closed by UI-1d-b (2026-12-03) — the paragraph below is the finding as it stood.** The slot now
carries `Detected { frame, pressed, repeated }`, `keys` maps nothing, and a repeat reaches the focused
pane. It used to post exactly one thing — `Detected { frame, action }`, a **mapped** `Action` — and
`KeyFrame.repeated` was produced by the machine and **consumed by nobody**: the ISR logged it into
the `Input` ledger and the posted slot could not carry it. So "a held direction walks the list" (§2.3) is not
a plumbing detail, it is a change to the ISR's contract: the slot has to carry the frame (or a UI event
that is an *edge or a repeat*), because the repeat is the whole reason the machine exists. Three
consequences the first draft missed:

- **The single-slot policy stays** — newest-wins with a `dropped` count, because a queue is what an
  interrupt must not grow. But a *dropped repeat* is a silently skipped row, which is the artefact a
  134 ms cadence exists to avoid: F6's held-direction arm must assert `dropped = 0` and name what a
  drop would look like in the log, or the cadence is a claim about a path with holes in it.
- **`Keys` needs a repeat-phase reset (G14).** The burst is armed off the debounced held set and
  nothing clears it. So a thumb resting on `Right` at the prompt is discarded *by the dispatcher* —
  and then the burst, already running, fires again within `REPEAT_INTERVAL_FRAMES` (≤ 134 ms) of
  `Start` and moves the focus to `play_pause`. R9's "a thumb resting on `Right` when `Start` is pressed
  cannot move the focus" is therefore true for one frame and false for the next eight. The fix is
  three lines (`Keys::reset_repeat()`, called on the `Unstarted → Started` edge), but it is not in the
  model as written, and a test that presses `Right` and `Start` on the same frame would not catch it —
  the *second* repeat does.
- **The posted vocabulary moves, not just the map.** `Action`/`Cursor` are today's now-playing
  vocabulary and both are read inside `album_play_main.rs` (the replay script's log `match`, the
  `SelectScene` arm, the skip and toggle arms). §5.1's "they move up into `ui.rs`" is right; what it
  also means is that `Detected` stops being `Action`-shaped, and the ROM's `input edge: … action=…`
  log lines become the UI's, so those gate greps move with it (§8.2, F7).

### 2.2 Precedence, when a frame carries two edges

One deterministic order, evaluated top-down: **BIOS chord** (suppresses everything, as today) →
**`TransportToggle`** → **`ScenePrev`/`SceneNext`** → **pane-local** (`Nav`, `Activate`, `Back`). The
order is a `const fn`'s if-chain, exactly as `now_playing_action` is today, so a thumb rolling across
two buttons cannot produce an order the gate has never seen.

**A scene change takes the frame** (review, 2026-12-03). The two channels one posted event can carry
are the edge and the repeat, and the edge is applied first (§2.1). If that edge changes the scene, the
repeat is **not dispatched**: its `Nav` would be decided against the edge policy of the scene the press
has just left, and a frame may not make a pane decision for a scene that is no longer up. Only the edge
can change the scene — a repeat maps to `Nav` only (§2.3) — so the rule can never drop a scene request;
at worst it drops one step of a held direction, and the burst resumes on its next
`REPEAT_INTERVAL_FRAMES`. **One function implements both** (`ui::Ui::dispatch_event`), so the shell
performs the returned commands and cannot re-derive the order or the rule.

### 2.3 Repeat

- **Navigation repeats** (`Nav` only): first repeat after `REPEAT_DELAY_FRAMES` = 24 frames ≈ 402 ms,
  then every `REPEAT_INTERVAL_FRAMES` = 8 frames ≈ 134 ms (`keys.rs:138-147`). Holding `Down`
  walks the list; that is the whole reason the machine exists.
- **Nothing else repeats**: `Activate`, `Back`, `TransportToggle`, `SceneNext`/`ScenePrev` are
  edge-only. A held `R` does not walk the scene cycle; a held `A` does not retrigger.
- **Repeat is a repeat, not a sequence.** There is no time window, no double-tap, no chord that is
  not the BIOS's — the same rule §5.3 already states, now applied to navigation as well.

### 2.4 Deliberately absent

- **No pre-programmed sequences.** The old "Down = restart the track", "Left/Right = skip track",
  and the A≡Start equivalence are all removed: those are *items* now (`previous`, `next`,
  `restart`), reached by focus and triggered by `A`. A button that does something different
  depending on how many times it was pressed in a row is the pattern this rule bans.
- **No aliases.** One button, one action. (`A` no longer mirrors `Start`; `L`/`R` no longer mirror
  `Left`/`Right`.)
- **No per-scene key maps.** A scene says what `Nav`/`Activate`/`Back` *mean to it*; it never sees a
  raw button. Two scenes cannot disagree about which button is "up".

---

## 3. What a scene owes the shell (the contract)

The drawing half of the scene contract is §5.2's and is unchanged: one rectangle, writes only inside
it, every cell backed opaquely. The interaction half is new and is four methods:

| method | input | output | notes |
|---|---|---|---|
| `items()` | — | count (0 allowed) | 0 means the pane can never take focus (R4 with an empty set). Runtime-derived for `list`; a constant for the rest. |
| `enter(policy)` | the declared enter policy + the album | the item index to focus | "the scene itself is responsible for focus enter semantics" — this is where that sentence becomes code. |
| `leave()` | — | — | release transient state; no veto. |
| `handle(action)` | `Nav`/`Activate`/`Back` | `Handled` \| `Leave` \| `Ignored` | `Leave` is how the scene's own edge policy returns focus to the chrome. `Ignored` must be *rare*: an understood action with nothing to do (e.g. `Left` in a 1-D list) — not a way to fall through to the chrome, which R1 forbids. |
| `paint(...)` | its state | writes into its rectangle | unchanged from §5.2. |

**A sequencing fact this exposes, and §9 now obeys it:** `SceneId::IMPLEMENTED` is `art`, `title_card`,
`blank` today and **all three return `items() == 0`** — so until `list` lands, *no scene can take the
focus at all*, and F3's transfer legs exist only in the host suite against a synthetic scene. The pane
handoff can be built before that (it is a shell concern), but a ladder that put the ROM legs of F3 in
the same PR would be green on a path no thumb can reach.

Constraints that keep this inside the plan's budget:

- **No allocation, no trait objects.** Each scene is a struct with `const`-constructible state, held
  in an enum in the shell (U8). Dynamic dispatch would make the call graph unbounded and the
  per-frame cost un-auditable, which is §5.1's whole objection to a widget tree.
- **A scene may not draw outside its rectangle** — so it draws its *own* focus indicator when it has
  the focus, and the chrome draws its own. R6's "one indicator" is a *coordination* rule between the
  two, not a shared sprite (U7).
- **A scene change does not stop audio.** The cycle is a presentation change; the transport is
  untouched (already true today: `SelectScene` and `PauseToggle` are separate actions).

---

## 4. The chrome

### 4.1 Items and order

**Ruled 2026-11-27: the ring is exactly three items, in this order — `previous`, `play_pause`,
`next`.** The order is a **declared field**, not the order the slots happen to sit in, and the two
must agree: the generator refuses an item order that is not the left-to-right order of its slots
(G4). `restart` is **retired** (U4, ruled 2026-11-27): the ring is the three items above, the
return-glyph slot is dropped, and the chrome term moves 10 → 9 with B's distinct pool sum 463 → 462.
Restarting a track does not disappear — it moves into `previous` (§4.5).

**The current drawn order is wrong for this model and has to move.** Today the slots are declared in
button order — `select@21, start@22, right@23, left@24, down@25` — and the drawings are
`diamond, play/pause, '>' (next), '<' (previous), restart`. So "next" is drawn **left of** "previous":
`Right` from `play_pause` would move to "next" and then to "previous", which reads backwards. The
item model wants `previous | play_pause | next` left to right (the caller's journey assumes it). This
is a *layout* change (slot positions in `layout_spec.toml`), not a code change, and it is G1.

**The mechanical fix, and the trap in the obvious reading of it.** `select@21` and `down@25` retire
(U4, G2), which leaves three items to place in ring order. **Ruled 2026-11-28: with a gap between
them — `previous@21, play_pause@23, next@25`** (all three fit inside the declared `keyart` box,
columns 21–29, both tile rows; columns 22/24/26–29 stay backdrop). The gap is not decoration: the
focus indicator is **salience**, and a caret under an item with a blank cell beside it is legible at a
glance in a way that three touching 8×8 drawings with a caret under one of them is not. Consequences of
the spacing:

- **A focus move is now two cell writes, not one** — clear the old caret's cell, set the new one's —
  so §4.2's option A costs 2 × 489 c ≈ 1 k c plus the commit, against 489 c for the touching layout.
  That is 4.5% of the 12,222 c commit it rides on, so the gap is nearly free; F6's "1–3 cells" already
  bounds it.
- **The ring order is unchanged by the gap**: 21 < 23 < 25 is still `previous → play_pause → next`
  left to right, so G4's rule is satisfied by the layout rather than beside it.

What the fix is *not* is "swap `right` and `left`": a swap moves two adjacent items and reverses them,
so the drawn row would read `play | previous | next` while the ring reads
`previous → play → next`. **G4's rule refuses that, correctly** — the rule is doing its job, which is
why G1's recipe is corrected here rather than G4's rule. Two more consequences worth having written
down:

- **Nothing else in the chrome is drawn.** Ruled 2026-11-28 (U17): the three item icons are the whole
  chrome's interactive content, and **no `L`/`R` affordance, no `A` marker and no `B` hint are
  declared** — `L`/`R` cycle scenes and `B` leaves a scene, neither is focusable, and a thing that
  cannot hold the focus naturally cannot be activated, so it needs no drawing to say so. This closes G2
  as *retire both slots and declare nothing in their place*; the columns 24–29 that the draft
  considered spending on affordances stay backdrop, and the `keyart` box can shrink from 9 columns to
  5 (21–25) whenever someone wants the cells for something else.
- The ring's order is the *item* order, and the item order is derived from the slots; nothing in the
  generator knows what a ring is. G4's refusal is the only thing standing between a re-layout and a
  backwards chrome, which is why it must land **with** the layout change (UI-0) rather than after it
  (UI-1).

### 4.2 The indicator

The chrome band is two tile rows; the control drawings are one tile tall and live on the upper row, so
**the lower row is free under every item**. That is the cheapest place for an indicator and it is the
default proposal:

| option | how | cost per focus move | verdict |
|---|---|---|---|
| **A. underline caret — the UI-1 stepping stone** | one authored 8×8 tile in the band's *lower* row, under the focused item's cell | 1–2 cell writes (489 c each; two when the items are spaced, as ruled) + one commit path | lands now; cheap; shape-bearing; no OBJ |
| **B. bracket/frame** | 2–3 authored tiles around the item | 2–3 writes | same class |
| **C. sprite — RULED 2026-11-28** | **one 16×16 hollow ring** (1 OAM entry, 4 OBJ tiles) over the item, as one entry on agb's ordinary object path — OAM's commit already runs on every `frame.commit()` (`surface.rs` measures it as a small fixed cost even with no objects), so one sprite adds an 8 B shadow write, not a present path; `CHROME-OBJ`'s shadow is a chrome-scale optimisation, not a prerequisite | ~226 c/entry in-loop / 236 c on the sparse VBlank path + a 2,026 c batched present; no map copy, no BG commit | the §5.7-aligned option, and the caller's choice; needs **AP-6's OBJ ceiling** declared (`obj_focus_entries = 1`, `obj_focus_tiles = 4`) because no BG-side `tile_budget` can see a sprite |
| **D. palette inversion only** | recolour the item's cell(s) | 1 write | **refused by R7** (hue alone) |

Whichever is chosen, **the per-move cost is a commit, not the cells**: agb has no partial-map commit,
so a one-cell indicator change pays the foreground's whole 2,048 B map on the fast path
(12,222 c, §13 AP-3c arm A) and up to 280,360 c when a vblank has not elapsed. At repeat cadence
(134 ms ≈ 8 vblanks) the fast path is what a held direction sees. The spec's budget rule is therefore:
**at most one commit per pass, and a held direction must not raise the commit rate above one per
`REPEAT_INTERVAL_FRAMES`**.

**That rule is a new global invariant, not something the existing latch already gives (corrected
2026-11-28).** `paint.due()` bounds the *clock/bar* reader to one sample per latched video frame; it
does not bound the number of *commits* in a pass. The loop already has two committers —
`refresh_surface` under `paint.due()`, and a scene change's own commit, which suppresses the former
through `scene_committed` — and the indicator would be a third claimant on the same pass (a focus move
and a clock tick in one frame). So the rule needs an owner: one commit site at the end of the pass
body, with all three writers registering into it, and a counter in the log (`commits=`) that F6 reads.
Stated the other way round: **if the indicator is allowed its own `commit()` call, F6 cannot be true**,
because two writers would each believe they were the only one.

**Ruled 2026-11-28 (the caller): the indicator is a 16×16 hollow ring, and it is an OBJ — option C.**
Not 32×32: the chrome band is **2 tile rows = 16 px**, so 16×16 is the largest ring that is *the
band* rather than four times it. The hollow centre is free (OBJ palette index 0 is transparent), and
the sprite model makes the term smaller than it sounds: GBA object sizes are **per entry**, so a
16×16 ring is **one OAM entry and four OBJ tiles**, not four entries. Declared as
`obj_focus_entries = 1` / `obj_focus_tiles = 4` in AP-6's budget, with `focus_art_tiles` retired to 0
— a sprite is invisible to every BG-side refusal, which is exactly why AP-6's ceiling has to exist
before one is drawn.

**Superseded 2026-12-03 by the caller, and this is why the ring is its own PR now.** The item icons
are 8×8 background tiles on the band's *upper* row, so a 16×16 ring centred on one starts 4 px above
the band — across variant B's bar row — and ends 4 px into the band's lower row. **Ruled: that
overhang is acceptable**, because what has to be right is the *highlighting of the item*, not the ring
staying inside a band. The ring's hollow centre holds the icon with 3 px clearance on every side, so
the indicator is the sprite placed 4 px up and 4 px left of the icon's cell. Consequences, stated so
they are not re-derived: the icons **stay BG tiles** (no re-layout, no re-authoring); the ring needs
**no** chrome-as-OBJ migration, so `CHROME-OBJ`'s presentation path is no longer a prerequisite; the 16 px
size stands (it is the band's height, not four times it); and AP-6's ceiling still has to exist,
because a sprite is invisible to every BG-side refusal. **A ring and a caret are two indicators, so
the caret (UI-1) retires in the same PR** (R6 is about what is on screen, not about who owns the
pixels).

**Ruled 2026-12-07 (the caller): the item drawings become 16 × 16, and the ring coincides with them
exactly.** The four drawings — `previous`, `play`, `pause`, `next` — are authored at 16 × 16, and the
indicator is the same 16 × 16 ring placed at the **item box's own origin**: no offset, no overhang, its
centre transparent (OBJ index 0) so the drawing shows through it. That supersedes this section's placement rule
(`(cell − 4, row − 4)`) and the 2026-12-03 ruling that accepted a 4 px overhang into the title band: the ring
is now exactly the band's height and no longer crosses its boundary, so the question that ruling answered does
not arise. Unchanged by the new one: the 16 px size (still the band's height, still the largest ring that *is*
the band rather than four times it), **one OAM entry and four OBJ tiles**, `focus_art_tiles = 0`, the icons
staying BG tiles, and AP-6's declared ceiling still having to exist — a sprite is still invisible to every
BG-side refusal.

**The 24 × 24 escape does not exist (correction, §10 C21).** The alternative this section offered to a
coincident ring was "a 24 × 24 ring (nine OBJ tiles)". The hardware has no such size: agb 0.25.0's `Size` is
8/16/32/64 plus the wide and tall rectangles. The next enclosing square is **32 × 32, sixteen OBJ tiles**, and
it could not be centred on this band anyway — the chrome band is screen rows 18–19 (`y = 144…159`), flush with
the bottom edge, so a 32 px sprite centred on it runs 8 px off the screen and can only be placed by covering
the title band and a scene row. **So the option set here was never "a bigger ring or a different
indicator": with a 16 × 16 drawing, option C at the same size is the only ring that fits the band — and it
costs nothing, which is why the ruling took it.**

**The geometric consequence, stated so it is not re-derived: the drawing must stay inside the ring's window.**
A coincident ring hides whatever its stroke covers, and this ring's stroke is 3 px on every side, so its clear
window is the 10 × 10 at rows and columns 3…12 of the 16. The four authored sources honour that today — ink
bounding boxes x3–12/y3–12 (play), x4–11/y3–11 (pause), x3–12/y4–11 (prev), x3–12/y4–11 (next) — and the
redrawn ring no longer carries the three stray pixels its window used to. Nothing in the current gates would
notice a future redraw that does not honour it, so the leg (*no ink of an item drawing inside the stroke*)
belongs in `scripts/sprite_audit.py`, which already unpacks the ring and the drawings. If an item is ever drawn bigger than
the window, then and only then does the ring change — into a 32 × 32 at the cost above, or into a different
kind of indicator. That is a ruling to make then, not a licence now.

**And the item box stops being one tile.** `[[variant.item]]` boxes become two tiles on a side, and the BG
chrome term goes **8 → 20** — measured on this tree: the product variant's pool audit reads **473 of 512, i.e.
39 slots left**, the ROM carries +384 B of tile data, and nothing moves in `.iwram` or `.ewram`. **Those are
the BG-side figures, and they are what this step pays only while the icons are still BG:** the item cells are
ruled (2026-12-08) to go with the chrome's OBJ hot set, so when `CHROME-OBJ` lands the icon term leaves
`chrome_art_tiles` rather than growing it, and those four tiles are paid from the OBJ pool —
`ALBUM-PLAYER.md` §11's note (5a), `CHROME-ART-3`'s last bullet. Two bake
validators stand in the way today: `scripts/album_bake.py:3067` refuses any multi-tile item box with a
rationale that died when the caret's row was retired (UI-4), and `scripts/album_bake.py:3946` counts exactly
one tile per item. Both, the ruled pitch (adjacent — 21/23/25, with one widening step left), the event price
of a four-cell
play/pause swap and the legs that re-baseline are in `ALBUM-PLAYER.md` §11's `CHROME-ART-3`.

**The pool arithmetic, which the first draft left out.** Retiring `restart` takes the chrome term
10 → 9 (B's distinct sum 463 → 462); retiring the `select` diamond too takes it to 8; **option A adds
one authored tile back, so UI-1 lands on 9 tiles and 462 distinct — one tile *under* today's 463, not
over it.** Option C (sprite) leaves 8 and spends an OAM entry instead, from AP-6's ceiling (§4.2's own
"needs a declared OBJ term"). Either way the indicator is paid for by the two retirements rather than
found in headroom nobody had counted, so **G6 is a declaration gap rather than a budget gap**: the
measured sum does not move, but no gate would notice if it did.

**Where a person actually looks at it (2026-12-01, corrected 2026-12-07).** The paragraph this one
replaces described the UI-1 caret (`surface::draw_focus`) and told a reviewer to render it with
`make album-preview ALBUM_PREVIEW_FOCUS=<item id>`. Both are gone: the caret tile was retired when the
indicator became an OBJ (UI-4), `draw_focus` no longer exists, and the preview argument went with it —
`preview.rs` composites **BG cells and cannot draw a sprite at all** (§10 C19). So the honest split is:
the **placement** rule is pinned in code (`album_surface_host`'s `focus_sprite_xy` leg; the plan's
forward version of that placement is `ALBUM-PLAYER.md` §11's note (5a), `CHROME-ART-3`), and **the picture
of a focused screen is the ROM's and the cart's** (§13 AP-7a's ring-placement leg, which is where it was
walked on a cart). What the instrument does give
is the un-focused screen, and its **tracked** set in `examples/album_player/tests/snapshots/` is the one a
reviewer sees in a diff — one 1× render per state `SNAPSHOT_STATES` declares (that is one state, `boot`,
today), each beside its character grid, byte-compared by `make album-preview-check` with a flipped-byte
negative control and a refusal if the tracked set is not the declared one. That is deliberately not "the
ROM, and a screenshot somebody took": a golden image regenerates from tracked inputs, so it can be
*refused* when the drawing moves — which is exactly why it, not a screenshot, is the gate `CHROME-ART`
rows on.

### 4.3 The freed cells, and the L/R affordances

Two layout facts follow from this model:

- **The `select` slot has nothing to draw.** `Select` is unbound (§2.1) and the scene cycle moved to
  `L`/`R`. **Ruled 2026-11-28: retire it and declare no affordance in its place** (U17) — the diamond
  and the `restart` drawing both leave, the chrome is three icons, and its tile goes back to the pool
  (G2, U4).
- **The debug word's strip is not needed for affordances any more, and it is staying debug chrome**
  (ruled 2026-11-28, U12). `keylabels` is **9 characters** wide (9 columns × 2 tile rows = 18 cells at
  `ark10`'s 8 px maximum advance — "nine cells" in the first draft read as a count of characters and a
  count of cells at once), at columns 12–20, and it remains debug chrome behind `state-word`: no
  `L`/`R`/`A`/`B` legend (U17) and **no focused-item name either**. The caller's reason is the one that
  survives the review: the chrome does not need the extra information, and the caret carries the state.
  Resurrecting the strip for a name later costs nothing a model change would—it is a debug feature whose
  removal is a feature-flag flip, not a schema question—so the flip has no pending decision at all.

### 4.4 What the chrome does on activation

`A` on `next` and on `play_pause` is the transport's existing skip / faded-toggle path. `A` on
`previous` is those same paths with a **conditional target** (§4.5). **No new transport transition is
introduced by this spec** — the verbs already exist and are already measured (pause: action→freeze 2
periods, measured frame 45→49 ≈ 67 ms; skip: ≤ ~0.6 s; both §4.4/R13). What changes is *how they are
reached*, and, for `previous`, *which* of two already-existing targets it picks.

### 4.5 The `previous` item is position-dependent (ruled 2026-11-27)

**The rule.** Activating `previous` restarts the current track when the current visit is past a dwell
threshold, and otherwise goes to the previous track (wrapping at the album's start):

```
visit >= PREVIOUS_RESTART_SAMPLES   ->  target = the current track, re-targeted to its start
visit <  PREVIOUS_RESTART_SAMPLES   ->  target = the previous track (wrap 0 -> last)
```

**The threshold is 2 s**, expressed once at the product rate (`2 × RATE_HZ` = 32,768 samples at
16,384 Hz), owned by the transport where the position lives, and **not** an album or variant field for
v1 — a different threshold is taste, not a budget. The comparison uses the **same visit position the
clock and the bar already display** (`paint.visit`), so the rule agrees with the screen: if the clock
has not reached `0:02`, `previous` goes back a track.

**Why this is not the pattern the plan bans — stated honestly, because the first draft's version of this
paragraph was a rationalisation (corrected 2026-11-28).** The plan objects to this rule in **two**
places, and they are different objections:

- §5.3 refuses anything that needs *two buttons within a time window* — the "press `Left` twice
  quickly" chord. This rule does not do that: it counts nothing, and one press is one deterministic
  decision. The first draft answered this objection and stopped there.
- **§4.4 refuses the rule itself, in words that describe this rule exactly:** *"the control map uses no
  time-dependent chord — 'previous track if within 3 s of the start' is exactly the rule that would
  need the ledger, so it is replaced by a dedicated restart button."* The objection there is not press
  timing at all; it is that the comparison would need the **audible-position ledger** — the block map
  from DMA buffer to sample range — that §4.4 declines to build, and AP-2 is the gate that would have
  to hold if one ever were.

**So the reconciliation has to be about the ledger, not about the chord.** The rule does **not** need
that ledger: `paint.visit` is `committed_samples − visit base`, a whole-track-sample count the
position module already produces for the clock and the bar. What changed since §4.4 was written is
*that the product now displays this number* — the objection was to an invisible ledger kept for a
policy, and the thing being read here is the number on the screen, at the same instant, with no second
source that could disagree. That is the strongest form of the argument, and it is still weaker than the
position the plan took: **C15 records this reversal as a deliberate product ruling by the caller (U14),
not as a re-reading of §4.4.** §4.4's own paragraph is annotated in place (2026-11-28) rather than left
standing, so a reader cannot find a live contradiction.

**The restart target exists; the pause's version of it does not (corrected 2026-11-28).** A restart is
the existing target — the same track, **re-targeted to its own start** through the same fade → truncate
→ re-prime machinery as a skip (measured ≤ 0.6 s, never a click, §4.4). There is no seek in the seam
(Q5), so "seek to 0" is the wrong phrase; the code calls `start_track` again. Either way the merge
costs one conditional in the target choice, not a transition — **while the transport is playing**. The
paused case is a different matter; see below.

**Three edges the spec fixes rather than leaving to the implementation:**

| case | behaviour |
|---|---|
| track 1, visit < 2 s | `previous` **wraps to the last track** — the album's ends wrap (§5.3), and the rule does not special-case track 0 |
| a transition in flight (`Skipping`/`Repriming`/`Pausing`/`Resuming`/`Buffering`) | **ignored and counted**, exactly as `Transport::skip` is today (it only acts from `Playing`); the contract has no cancel |
| the transport is `Paused` | **Ruled 2026-11-28 (U14 = defer): the press changes the *selection* and the transport stays `Paused` on it**, with the target applied at the resume. This is a new transport *path*, not a one-line change — `Transport::skip` acts only from `Playing`; `Paused`'s own contract refuses a re-target (the ring's head is the sample the freeze stopped on, and the resume ledger refuses a re-arm whose head moved); and the `Buffering` route that *would* refill ends by arming the chain (`end_buffer → Step::Prime`), which is not "stay paused". The options and their real costs are below |

**Why "change the track and stay paused" is not the cheap option it reads as.** Everything needed
exists — just not in the shape the sentence implies. A frozen chain cannot serve a fade, so retargeting
in place would have to truncate the ring with no cover (booking `dropped`), call `start_track(track)`
again, decode to `PREFILL_SAMPLES` with the chain still frozen, and then *not* arm. That is a
**frozen-feed state beside `Buffering`**, plus an amendment to §4.4's no-seek invariant — which today is
exactly what makes a paused resume provably play the sample the freeze stopped on — splitting "resumed
the same visit" from "re-targeted while frozen" — plus the pause ledger's head-equality term learning
the difference. It is a transport PR with its own gate legs.

| option | what it costs | verdict |
|---|---|---|
| **defer the target — RULED 2026-11-28 (U14)** | the press records a pending target and moves the *painted* track to it at `0:00`; the **resume** applies it, which is the one moment the ring is legitimately replaced (a `Buffering`-shaped prefill that ends in the prime it already ends in). No new state, no invariant amended — one field beside the existing `pending`, one branch in the resume arm, one field on the `View` | **ruled**: the screen tells the truth immediately, the audio goes where the rule says, and the wait is the resume's own already-bounded one |
| retarget while frozen | the new frozen-feed state + §4.4's no-seek invariant amended + the pause ledger's head term split in two | legal, most work, and it weakens the paused-resume claim for every listener who never presses a transport item |
| ignore while paused | one line — and a transport item that does nothing at exactly the moment the user is looking at its position | **refused 2026-11-28**: the caller's answer to U16 is that track switching while paused is a deficiency, not a behaviour |
| change the track and resume | one line (the existing skip path) — and a pause the user did not lift | refused on product grounds: `Start` is the key that starts audio |

**Three properties worth noting, because they are what make the deferred option faithful rather than a
compromise.** *(i)* The pending target is **not** a queue or a mode: one `Option`, cleared by the press
that supersedes it. *(ii)* With the painted visit already at `0:00`, a **second** `previous` while
paused reads `visit < 2 s` and goes back one more track — so the CD-player behaviour the caller
described ("two presses go back two tracks") holds while paused too, without a second rule. *(iii)* The
"painted track" is more than the clock: **the title line, the bar, and the list's now-playing mark all
read the pending target**, otherwise the chrome shows track 2's title over track 3's `0:00`. That is one
field carried through the `View`, not three, but it is a display commitment the first draft did not
name.

**U16, ruled 2026-11-28 — the rule is general, not `previous`'s** (caller: *"not being able to switch
tracks while paused is a deficiency … going to the next track or the previous track should work
similarly to while music is playing"*). So while `Paused`: `next` selects the next track, `previous`
applies §4.5's 2 s rule against the painted visit, and `A` on a list row selects that row — all of them
deferring to the resume and leaving the transport `Paused` at `0:00` of the new selection. **The same
hole exists today because `Transport::skip` is `Ignored` outside `Playing`; a focus model makes it far
more likely to be hit, because pausing and then navigating is the natural thing to do.** One
consequence the implementation owes: the pending target and the deferred resume are now **one**
mechanism (`{kind, index}` plus "apply at resume"), not a `previous` flag and a separate `next` path —
which is why U14 and U16 were answered together rather than months apart.

**As landed (2026-12-10, `PAUSED-SEEK`, V1-U7).** The deferred option, as ruled, with no new transport
state:
- **The press.** While the transport is `Paused`, `next`, `previous` and a list row's `A` do not reach
  `Transport::skip`. The shell records the target in one `Option` (`paused_target`, replaced by a later
  press) and restarts the painted visit at the frozen session clock, so the clock reads `0:00` and the
  bar is empty. The title, the clock, the bar, the list's now-playing mark and the visualiser's track
  all read the **displayed** track, `paused_target` or the playing track. The transport, the ring and
  the decoder are untouched.
- **The target rule is the playing one, read against the displayed pair.** `next` is
  `neighbour(displayed track)`, `previous` is `previous_target(displayed track, displayed visit)`, and a
  row names its track. So the first `previous` of a pause reads the paused position (a restart past two
  seconds, back one before), and a second reads `0:00` and goes back one more: property (ii) with no
  second rule. A target equal to the paused track is a restart from `0:00`.
- **The resume applies it** (`apply_paused_seek`, out of line), with the chain still frozen. It empties
  the ring (the paused track's queued audio is booked in `dropped`, like a skip's stale span), closes
  the visit on the session clock, opens the target and starts its visit on the **same** clock reading,
  because nothing was played in between. No silence cover: a frozen chain cannot starve. The toggle
  then finds an empty ring and takes PR-3c's refill route (`Buffering`). That route decodes to the
  prefill's depth, or until the visit has nothing left to push, and arms with the ordinary resume's
  prime, with the gain ramping in on the new track's first chunk.
- **The refill's end gained one clause:** it also ends when the visit has no frames left. A target
  shorter than the prefill's depth (the short fixture's 10 ms track) could never reach that depth, and
  the chain would have stayed frozen. The wedge bound only counts while `Playing`.
- **The pause ledger holds the seek.** Its rows keep their meaning: the session clock does not move
  across the pair (`dropped=0`), and the press-to-arm wait (`resume→arm`, which now includes the track
  open) stays inside the resume bound. The summary adds `seeks=` and `applied=`. A pair that took
  presses prints a `pause-seek N:` row (from, to, presses, the truncate's count and the route), and
  `record_ok` requires that a pair with presses resumed onto a target, by the refill route.
  `paused-seek:` rows log each press: the displayed track and visit it read, and the track it chose.
  `refills=` still counts only starved resumes.
- **Measured** (`make album-seek-test`, the short album, `deep-audit`): nine presses chose
  `0→5 5→4 4→5 5→0` and `0→1 → … → 5`, and the second press read `visit=0`. The pairs resumed onto track 0
  (a restart) and onto the 10 ms track, with `resume→arm` of 4 and 1 frames against a bound of 25. The
  visits were tracks 0, 0 and 5, ending at `end=ALBUM_END`. `verdict PASSED` with the content proof
  (`pcm`/`fifo` MATCH), `underflows=0`, and the ring and hand-off ledgers matched.
- **The gate script's paused `next` now applies.** `GATE_REPLAY_SCRIPT` has always pressed `next` while
  paused (`A` at 620, before the resume's `Start` at 650), and it was the run's `ignored=1` skip. It is
  now the run's one `PAUSED-SEEK`: `album-test` asserts `seeks=1 applied=1`, and the run resumes onto
  track 2 instead of continuing track 1. That run's visit sequence changes from pause 2 on, and its
  verdict, its content proof (2 of 4 tracks folded, as before) and its producer frame (235,520 c) are
  unchanged.
- **Memory (AGENTS.md gotcha 13).** Nothing moved between memories. `main`'s frame on the product image
  is 2,528 B, from 2,520 B (the `paused_target` local). On `album-test`'s build it is unchanged at
  2,624 B. EWRAM is 130,232 B, from 129,948 B: the pause ledger's new fields and its 12-row press log,
  in the cold `.ewram` static it already lived in. `.iwram` is unchanged at 26,120 B. The apply step is
  out of line.
- **Witnessed on hardware (AP-7a, 2026-12-10):** a `generate.sh` player image at the defaults (three
  clips of 8, 5 and 4 s, with a backdrop) on a GBA 001 and a GBA SP. On both units:
  - `next` while paused moved the screen, and the resume played the target with no click and none of
    the old track's audio;
  - `previous` restarted the track or went back one, depending on how far in it was;
  - a list row while paused behaved the same way;
  - ordinary pause and resume, and the restart at the album's end, were unchanged.

---

## 5. Architecture

### 5.1 Shape

```
album_play_main.rs          owns the frame loop, the transport, the feeder          (unchanged)
├── keys.rs                 buttons → edges / repeats / debounce; NO screen knowledge
├── ui/              (new)  the router: buttons → Actions (§2.1), the panes, the globals
│   ├── mod.rs              `Ui` — one focus, R8's zero state, the transfer axis, `Back`
│   ├── chrome.rs           the chrome pane: the ring, the remembered item, the item verbs
│   └── scene/              the scene pane, and one file per **kind that has interaction**
│       ├── mod.rs          `Scene` + `SceneState` (`Unfocusable` | `List`), and §3's handoff
│       └── list.rs         the track list: rows, cursor, the declared edge (`LIST` paints it)
├── chrome.rs               authored tiles; transport_icon (already state-dependent)
├── surface.rs              draws writes; no notion of focus
└── scene/           (new)  one struct per scene: items/enter/leave/handle/paint + state
```

- **`keys.rs` keeps its ignorance** — it must not learn what a screen is (its own header's rule, and
  the reason the sample lives in the vblank handler). Its `Action` enum and `Cursor` plumbing move
  *up* into `ui.rs`, where the map becomes a const table and the context lives.
- **`ui/` owns exactly two things**: which pane has the focus, and each pane's remembered item — and it
  is **one file per pane** (`mod.rs` routes, `chrome.rs` and `scene.rs` own their own answers), so a new
  scene adds `ui/scene/<kind>.rs` rather than an arm in the router. The
  scene owns its own cursor/scroll (§1.6). That split is what makes "the scene is responsible for
  its enter semantics" literal rather than a comment.
- **`surface.rs` stays a drawer.** It already takes a `View` of plain values; the focus indicator
  becomes two more fields on it (or a small `FocusView`), and it must not gain a dispatcher. This
  keeps AP-3's host composite testable with no input at all.
- **Dispatch is an enum `match`, not a trait object** (U8): `Pane::Chrome` → the item table;
  `Pane::Scene` → the scene enum's `handle`. Bounded call graph, audit-able cost, no allocator.
- **`album_play_main.rs` is the one line above that is visibly *not* unchanged**, and the first draft's
  diagram said otherwise. Three of its jobs move: the ISR's posted slot becomes frame-shaped (§2.1,
  G13), the four hand-written `if let Some(detected) && detected.action == …` blocks (`:4380-4430`)
  collapse into one `ui.dispatch(…)` call, and the pass gains **one** commit site (§4.2's invariant).
  What stays exactly where it is: the transport, the feeder, the paint reader and the gate ledgers.

### 5.2 What each layer is allowed to know

| layer | knows | must not know |
|---|---|---|
| `keys.rs` | button bits, edges, repeat timing | panes, items, scenes, transport |
| `ui/` | the button→action table (**UI-1c**), the panes and their remembered items (**UI-1d-a**), and the scene registry | tile indices, cells, palettes |
| scene modules | their own items, cursor, scroll, what `A` means to them, and the drawing of what that state shows — which rows exist, which columns their marks take, which strings to show | the chrome, other scenes, the transport's internals, what a glyph or a palette bank is |
| `surface.rs` | rectangles, cells, tiles, glyphs, and what a *mark* looks like (`Mark` → a cell); a declared element's row geometry | why an item is focused, which rows a scene has, or where a scene puts its marks |

### 5.3 The per-frame budget this adds

Nothing here is a new audio-path term. The costs are **events**, and they are the already-measured
ones: a focus move is 1–3 cells plus one commit (12,222 c fast path); a list scroll step is one row
(88 writes ≈ 81 k c at 917 c/cell) plus the indicator; a scene cycle is the existing switch
(212,386 c mean / 280,360 c worst) or the sliced upload; a row activation is the existing skip.
**The one new figure to add to §10.2 is "navigation move" — this spec proposes it be recorded, not
invented**: `1–3 cells + one commit`, and the *measured* figure arrives with the first replay that
holds a direction (AP-10's F6).

**And one latency distinction the dispatch must keep, because the existing loop does not have it.**
Every transport action today is issued **at a period boundary** — the frame slice exists so the DMA is
never changed mid-buffer (§4.4's splice rule) — and the `reaction` term is gated against that wait
(`MAX_BOUNDARY_FRAMES`). A `Nav`, an `Activate` that is not a transport verb, and the indicator's cell
write have no such constraint: they are state changes plus cells, and they land on the next **pass**. A
UI that routes a focus move through the period-boundary door pays up to a period (34 ms) plus a pass
for a keystroke the transport never asked for, and it would make a held direction's cadence depend on
the audio clock rather than on `REPEAT_INTERVAL_FRAMES`. F6 should measure the pass, and the dispatch
should say which of its arms are period-bound (exactly two: `next`/`previous`'s transport half and
`play_pause`'s).

---

## 6. What `layout_spec.toml` has to declare (the schema gaps)

The generator derives everything it audits from the spec, so a model that exists only in Rust is a
model no gate can refuse. These declarations are the *minimum* for the focus model to be auditable.
Each is a gap today (G1–G12, listed at the end of this section).

```toml
# The chrome's focusable items, in focus order. Order is declared, and must equal the
# left-to-right order of the slots it names (refused otherwise).
[[variant.item]]
id       = "previous"        # the focus identity, not a button
band     = "chrome"
slot     = "keyart"
x0 = 21                      # the cell the item occupies, inside the declared art element
y0 = 0
x1 = 21
y1 = 0
activate = "track_prev"      # what A does; a closed vocabulary of transport verbs

[[variant.item]]
id       = "play_pause"
...

```

and per scene:

```toml
[[variant.scene]]
name    = "list"
kind    = "text"
resident = true
focus    = "items"           # "items" | "none"  — can this scene ever take the focus?
enter    = "first"           # "now_playing" | "first" | "last" | "remembered"
edge     = "exit_to_chrome"  # "exit_to_chrome" | "wrap"
cycle    = true              # is this scene in the `L`/`R` cycle? (false: boot only)
```

The **boot screen is a scene, and it is the `cycle = false` one** (ruled 2026-11-28, U15):

```toml
[[variant.scene]]
name    = "boot"
kind    = "composite"
resident = false             # like the card: entered and left once per run
shares_image = "art"         # the same cover — one image, two boxes (§9.0a)
focus    = "none"            # R8: no indicator at boot; R9: nothing navigates
cycle    = false             # never reached by L/R, and the registry filter must say so
```

Its spans are the card's own five boxes declared again under `scene = "boot"` (elements are keyed by
scene, so a shared box is a *declaration*, not an alias): title, artist, year, counts, and the prompt.
**The renderer is not duplicated** (ruled 2026-11-28): `boot` paints through the card's own function,
which takes the prompt as an **optional span** (`Option<(element_index, &str)>`, the same shape as the
already-optional `card_year`). A second paint path would re-implement §5.5's elision, the backing fill
and the per-span `Cells` diffing, and **the drift would be invisible** — AP-3 snapshots each scene
separately, so a card that elides at 103 px and a boot span that does not is two greens, not a red.
What *is* duplicated is the element boxes, and that duplication is **still the caller's to review**;
the alternative, a `shares_elements = "title_card"` alias, is more schema for less text and is not
taken unless the review asks for it.

The text pool does not move — `text_distinct` is the face's **atlas** tile count, not a count of used
characters — and the image term is shared by `shares_image`, so the boot scene costs **0 tiles**; what
it costs is spec surface (six element blocks), one registry field and one scene entry at the press
(§7.3).

plus the indicator term for whichever §4.2 option is used. **Ruled 2026-11-28: the sprite pair** —
`obj_focus_entries = 1` and `obj_focus_tiles = 4` for a 16×16 hollow ring, declared in the variant
and audited by AP-6's OBJ ceiling, because a sprite is invisible to every BG-side refusal.
`focus_art_tiles` stays declared and goes to **1** for UI-1's caret (a BG tile in
`chrome_art_tiles`'s enumeration) and back to **0** when the ring replaces it (UI-4, its own PR
since the 2026-12-03 ruling) — the field is what makes the two options priceable without either
being an unaudited tile.

**Refusals that must exist before the model is real** (proposed §9.0 ids; the plan's register is the
place they belong). **UI-0 implemented ten of the eleven as register rows** (`album-layout-test` fires
them by id, 19 of 19 with 2a's nine); the eleventh, `scene-boot-and-cycled`, joined the register with
**`BOOT`** (2026-12-07) and the two OBJ-reservation rows (`obj-term-over-ceiling`,
`obj-line-over-ceiling`) with **note (5) ruling 4** (2026-12-09), and `CHROME-ART-2`'s two
(`chrome-skin-unknown`, `chrome-pattern-unmapped`, `ALBUM-PLAYER.md` §11 note (5a)), so the gate fires
**26 of 26**. Note
that this
table is ten *rows* and eleven *ids* — `item-outside-band` and `item-overlaps-item` share one row and
are two register entries.

| id | fires when | why it is a *build* refusal |
|---|---|---|
| `item-order-not-slot-order` | the declared item order is not the left-to-right order of the slots | a ring that moves backwards is a taste claim the spec cannot see, so the geometry must agree with the order |
| `item-outside-band` / `item-overlaps-item` | an item's box leaves the chrome band or shares a cell with another | two items on one cell is two indicators R6 cannot draw |
| `item-activate-unknown` | `activate` names a verb outside the closed transport vocabulary | the vocabulary is the transport's; a typo would be a dead item |
| `scene-focus-items-but-fill` | a scene whose kind derives **no item set** declares `focus = "items"` | nothing declares the items such a scene would walk, so no `items()` and no audit can make the claim true. **The other direction is deliberately not a refusal** (2026-11-28 review): `focus = "none"` is legal on *any* scene, because a scene that does not want the focus is a configurable design decision — a credits panel or a lyrics page is `kind = "text"` and still unfocusable — and the runtime already says so through `items() == 0` (§1.4, R5) |
| `scene-enter-not-a-policy` | `enter` outside `now_playing`/`first`/`last`/`remembered` | the policy is what the scene's `enter()` receives |
| `focus-indicator-over-budget` | the indicator's tiles/entries push their pool over | same arithmetic as `image-tiles-over-budget` (R14's panic is not a refusal) |
| `scene-items-not-derived` | a scene declares a *count* of items where the count is runtime data (`list`) | the album's track count is `ALBM1`'s, not the spec's — a declared number would be wrong per album |
| `scene-cycle-not-a-bool` | `cycle` is anything but a bool | the flag is the only thing keeping a boot screen out of `L`/`R`, so a "mostly" is not an answer |
| `scene-ring-empty` | **no** scene is in the ring, on a variant with more than one scene | `L`/`R` are the only way a scene changes, so an empty ring leaves every scene but the starting one unreachable. **A registry rule, not a scene rule** (2026-11-28 review): one `cycle = false` is legal — it is the boot screen's shape — and a one-scene variant is exempt because there is nothing to be unreachable |
| `scene-boot-and-cycled` | the **first** declared scene (the boot screen) declares `cycle = true`; or it is the *only* scene, so the ring is empty; or it declares `focus = "items"` while it answers no action but `Start`. All three fire as probes on both variants — a fixture spec whose first scene *is* in the ring still passes, because the rule is not "the first row is unreachable" but "a boot screen is not in the ring" | a `PRESS START` reachable by `L`/`R` over a playing album is exactly the dishonesty Q20(iii) refused; and a cycle with nothing in it is an unreachable screen |

**And one meaning change that is not a new field:** `[[variant.control]] key` currently names a
**button** (`select`/`start`/`right`/`left`/`down`). Under this model the chrome's focusable things are
**actions**, so either `control` gains an `action` and keeps `key` as the button it *illustrates*, or
`item` replaces it (G3). The current five keys also cannot express `A`, `B`, `L`, `R`, which this map
needs as affordances.


### 6.1 The gap register — what the layout plan does not have yet

The list below is the answer to "where are the gaps in the layout effort" as a checklist, so a later
PR can tick a line instead of rediscovering it. **G1–G6 and G8 closed with UI-0 (2026-11-28)**: the
item table, the declared order and its refusal, the scene interaction fields, the indicator term and
the re-layout are in `layout_spec.toml`, and the register fires them by id. What is still open is
G7/G9/G10 and G11–G17 across UI-1a–UI-1d, `LIST` and `BOOT`, which are delivery or re-baselining work and land with the step
that owns them (§9).

| # | gap | where it bites | closed by |
|---|---|---|---|
| **G1** | **The drawn order is the button order, and it disagrees with the focus order.** Slots are `select@21, start@22, right@23, left@24, down@25`, and the drawings are `diamond, play/pause, '>' (next), '<' (previous), restart` — next is drawn **left of** previous, so a ring over them moves backwards | §4.1, the journey's `Right Right` | re-layout the three items into columns 21–23 in ring order + `item-order-not-slot-order`. **Not a swap** (§4.1): swapping `right`/`left` is refused by that very rule, correctly |
| **G2** | **The `select` slot has no item** (`Select` is unbound) and there are **no `L`/`R`/`A`/`B` affordance slots at all** — the five declared slots are the old button map | §4.3, the chrome row | **Ruled 2026-11-28 (U17): retire `select` and `down` and declare no affordance in their place.** `L`/`R` cycle and `B` leaves, neither is focusable, so neither is drawn; the chrome is three item icons with a gap between them (21/23/25) and nothing else. The columns 24–29 and the `keylabels` strip stay free |
| **G3** | **`[[variant.control]] key` names a button, not an action**, so the schema cannot express "this is the `next` item" apart from "this is where the Right button's icon sits"; `A`/`B`/`L`/`R` are not expressible | §1.2, §6 | `[[variant.item]]` (this section) |
| **G4** | **No declared focus order.** Nothing ties the item order to the slot geometry, so a ring can be built backwards and no gate can see it | §4.1, F1/F5 | declared order + `item-order-not-slot-order` |
| **G5** | **The scene schema is tiles-only**: `kind`/`resident`/`shares_image` say what a scene *draws*, and nothing says whether it can take the focus or how it enters/leaves | §1.6, §3, `LIST` | `focus`/`enter`/`edge` fields + three refusals |
| **G6** | **No indicator term in any budget.** Chrome tiles (10 today, 9 after U4's retirement) and the OBJ ceiling (AP-6's) both have no focus-indicator line, so either option in §4.2 would be an *unaudited* tile | §4.2, R14's rule | `focus_art_tiles` (BG) or `obj_focus_*` (sprite) + `focus-indicator-over-budget`. **Closed 2026-12-04 (UI-4):** the variant declares `obj_focus_entries`/`obj_focus_tiles`/`obj_focus_banks`, `obj-over-budget` refuses a sum above the OBJ budget, and `focus_ring.rs`'s consts assert the code against the spec. The source-side half is `make album-sprites-check` |
| **G7** | **Scenes are functions, not stateful objects.** `SceneId` is an enum and `surface.rs` paints each scene from `(album, scene)`; there is no place a cursor or a scroll offset could live | §1.7, §3 | the `scene/` structs + the `SceneState` enum (U8) |
| **G8** | **No item-count declaration, and there must not be one for `list`** — the count is `ALBM1`'s `n_tracks`. The schema has `min_visible_rows` (a floor), not an item count, and the audit must not start reading one | §1.2, §6 | stated here; `scene-items-not-derived` refuses the temptation |
| **G9** | **No prompt/hint element, and the art scene has no text element.** The `title_card` has four spans and an 80×80 picture; the caller's boot screen is cover + "PRESS START" | §7, U9 | U9's ruling; a declared span (card) or a backing-strip element (full-bleed) |
| **G10** | **No gate row for interaction.** AP-0…AP-9 name probes, phases and budgets; nothing names focus, wrap, ownership or state survival | §8.1 | AP-10 (proposed) |
| **G11** | **The existing replay scripts encode the old map** (`replay-script-a/b/c`, the `album-test` script, the card's two `Select` edges) | §8.2 | re-script through focus (UI-1/`LIST`) |
| **G12** | **No §10.2 budget row for a navigation move or a list scroll step.** The element rows price a bar cell, a clock digit, a title line and a region repaint — the two costs a focus model actually spends are both missing | §5.3, F6 | one row each, measured by F6's arm |
| **G13** | **The ISR's posted slot cannot carry a repeat.** `Sampler` posts one mapped `Action` (`Detected`); `KeyFrame.repeated` never leaves the ISR (it is only *logged*, by `Input`). So "hold to walk the list" has no delivery path, and a `dropped` repeat becomes a silently skipped row | §2.3, §5.1, F6/F13 | the frame-shaped post (§2.1) + `dropped = 0` on the held-direction arm |
| **G14** | **No repeat-phase reset.** The autorepeat burst is armed off the debounced held set and cleared only by a direction *change*, so a direction held across the `Unstarted → Started` edge fires again ≤ 134 ms after `Start` — R9's "cannot move the focus" is true for one frame and false for the next eight | §2.1, §7.2, R9 | `Keys::reset_repeat()` on the boot edge + F13 |
| **G15** | **The boot prompt has no element and never had one.** `title_card`'s four spans are title/artist/year/counts (`card_title`/`card_artist`/`card_year`/`card_counts`), deliberately — the prompt was dropped in 2b PR-(3) because audio auto-starts. So U9b's "the card with its prompt restored" is a **new** `[[variant.element]]` + a `paint_card` span + a fit verdict, and on the *cycle* path it says "PRESS START" over a playing album unless the prompt is conditioned on `Boot::Unstarted` | §7.2, U9b, U15 | one declared element, painted only while unstarted (U15) |
| **G16** | **The unstarted state meets the wedge leash.** `WEDGE_PASSES` = `(36+2)×4096` passes, incremented every pass with a full ring and no frame due; at the video cadence that is ≈ 43 minutes, after which a prompt left on screen prints `FAIL the ring wedged` and halts. The unstarted arm must either skip the leash or count "waiting for `Start`" as progress | §7.2, F10 | one condition in the leash, printed so the arm is not silently weaker |
| **G17** | **`next`/`previous` (and a list row's `A`) are dead while `Paused`.** `Transport::skip` acts only from `Playing`, and nothing in this spec binds a paused transport item — U14 covers `previous` only, and a focus model makes all of them far likelier to be pressed, because pausing and then navigating is the natural thing to do | §4.5, U16 | the deferred target generalised to `{kind, index}`. **Closed 2026-12-10 by `PAUSED-SEEK`** (§4.5 "As landed"): one displayed target for all three, applied at the resume |


---

## 7. The boot flow: the unstarted state (U9, approved in principle 2026-11-27)

The caller's journey opens on **album art with "PRESS START"**, and nothing happens until `Start` —
**including no navigation**. That is a new boot state, and this section is its spec: what is on screen,
what has been computed, what has not, and what the measurement becomes. The *flip is approved in
principle*, **and the placement is ruled (U9a = C, 2026-11-27)**; the boot screen (U9b) is what
remains open. The boot path is not one step, so what follows itemises it and says exactly where the
gate sits under C.

### 7.1 What the boot path does today, and what the gate could sit in front of

Measured on the 4-track fixture (`album-test.log:9-10`, 9,477,295 c = 564 ms, and the same
decomposition in `album-rom-run.log`):

| stage | cycles | ≈ time | what it does | before `Start`? |
|---|---|---|---|---|
| vblank handler + input source | (before the clock) | — | the keypad sampler exists; it reads, it does not act | **yes** |
| `surface` / `parse` / `ui` | ≈ 25 k + ε | ≈ 2 ms | `Album::parse` (the `ALBM1` reader), then the first UI frame and its commit | **yes** — the screen must be up |
| `open` | 4,343,040 | ≈ 259 ms | `open_source`: every pin cross-checked against the blob (R11's staleness check, R5's `DATA ERROR` class) | *the placement question* |
| `gate` | 86,781 | ≈ 5 ms | the track's container/profile gate | *the placement question* |
| `prefill` | 5,022,982 | ≈ 299 ms | 16 chunks / 8,960 samples decoded into the ring — **the only stage that decodes audio** | *the placement question* |
| `prime` | — | — | the first chunk handed to the DMA | **no** |
| `enable_sound` + `arm_audio_chain` | — | — | `SOUNDCNT` master enable, timer1 handler, timers armed | **no** |
| the loop | — | — | `paint.due()` → clock/bar/scene refresh; produce/serve one period | **no** |

So "nothing happens before `Start`" has a precise meaning, and three honest placements:

| placement | validated at boot? | decoded before the press? | `Start` → first audible sample |
|---|---|---|---|
| **A — before `open`** | no | no | ≈ **563 ms** (open + gate + prefill + prime) |
| **B — after `prefill`** | yes | **yes** (≈ 560 ms of CPU spent before the user asks) | **≈ 0** |
| **C — after `gate`, before `prefill`** | **yes** | **no** | ≈ **305 ms** (prefill + prime) |

**Ruled 2026-11-27: C.** It splits the boot path where the two concerns actually separate: *validating the
album* is boot work whose failure must be shown **before** the prompt (a `PRESS START` that then
refuses is the worst possible moment for R5's error screen), while *decoding the first half-second of
audio* is playback work that has no business running before the user asked for playback. A is the
strictest reading and it is **rejected for the reason above** — it moves the pin check and the
container gate to the press. B is legal and would make the press feel instantaneous; it is the option
to take **if** the press latency is judged a product problem, and the cost is that the device has
already spent 560 ms of CPU on audio nobody asked for.

Under all three the **UI is up in ≈ 2 ms** (parse + one frame), which is the number a user perceives.

**What the landed ROM measures (2026-12-07, `make album-test`).** The ledger prints the prompt as two
legs — `prompt=` (paint the screen + one frame) and `wait=` (the frames the listener takes) — and the
gate arm's row reads `surface=1,845,526c parse=31,366c ui=231,187c open=4,330,093c gate=65,128c
prompt=687,461c wait=1,933,347c prefill=8,042,354c total=14,550,952c`. The cart's own boot work is
therefore `total − wait` = **12,617,605 c ≈ 751 ms**, and the wait is excluded from the ceiling rather
than included in it: it is a person deciding, and it is the same quantity §12.4 refuses to let a
wall-clock number swallow (the `late` test's "work share and wait never combine" is the same rule,
applied at the prompt). Placement C is visible in the order of the terms — `open` and `gate` before
`prompt`, `prefill` after it — and `make album-test` refuses if that order changes.

Two things this does **not** claim. The prefill term reads higher than the 5,022,982 c recorded above
(different fixture, different tree, and the difference is unreconciled here — do not compare the two
rows as a regression or an improvement; the gate compares the *sum of the player's own legs* against the
ceiling, whatever they are). And the ceiling is set on the player's whole boot, not on `boot → prompt`
as a separate term: the table above proposed that term and it is still printed but not bounded, so
"the prompt is on screen in 2 ms" remains an observation rather than a gate.

### 7.2 What the unstarted state is

- **One flag, one way.** `Boot::Unstarted | Boot::Started`; `Start` (and only `Start`) sets it. It is
  not a pause, not a mode stack, and not a scene: it does not change the pane model, the item model,
  or the scene registry.
- **The screen is its own scene — `boot` — not the `title_card`** (ruled 2026-11-28, U15). This
  corrects the draft twice over: the card's four spans are title/artist/year/counts and **no prompt has
  ever been drawn** (it was removed by decision in 2b PR-(3), because audio auto-started), and a prompt
  *added* to the card would have to be conditioned on `Boot::Unstarted` or it says `PRESS START` over a
  playing album when the card is reached with `L`/`R`. A separate scene removes the condition instead of
  adding one: **`boot` is a declared scene with `cycle = false`**, `focus = "none"`, `shares_image =
  "art"`, and its own five spans (title, artist, year, counts, prompt) laid out over the card's boxes.
  Its spec surface is six element blocks and one registry field; its **pool cost is 0 tiles**
  (`text_distinct` is the face's atlas count, not a count of used characters, and the image is shared);
  and it keeps `paint_card` a pure function with no notion of transport or boot state. The alternative
  — a fifth span on the card, painted only while unstarted — is one element cheaper in the spec and
  costs a two-state composite in every snapshot plus an `if` in the one paint function that currently
  has no state at all. **What it does *not* buy** is the full-bleed boot screen: that still needs G9's
  backing strip, and it is now a change to `boot` alone rather than to the card as well.
- **The full-bleed "art + prompt" variant** additionally needs the backing strip G9 describes. `U9b`
  picks between the card-shaped boot scene now and that variant later.
- **The leash must know about this state (G16).** The loop's `idle` counter increments on every pass
  with nothing due, and `WEDGE_PASSES` fires after ≈ 43 minutes at the video cadence — so a prompt
  left on screen long enough prints `FAIL the ring wedged` and halts. "Waiting for `Start`" has to be
  progress: the leash is skipped while `Unstarted`, and the boot line says so, because an arm whose
  wedge bound was silently disabled is the same green-that-means-something-else this section refuses.
- **The chrome is up and inert.** The clock reads `0:00/total`, the bar is at cell 0, the play/pause
  icon shows the **play triangle** (`Paused`-equivalent: a press starts audio), and **no focus
  indicator is drawn** (R8).
- **The transport is not `Paused`.** `transport::State` gains an `Idle` state — never armed, no
  committed sample, nothing consumed — because `Paused` already means "a frozen chain whose ring head
  is the sample the freeze stopped on" (§4.4), and boot has no such head. `Start` from `Idle` runs the
  prefill (if C/A deferred it) + the existing prime path and enters `Playing`; the *resume* path is
  untouched.
- **No period is served, no clock ticks, no bar advances, no scene cursor moves.** The loop still
  waits on vblank (so the screen is stable and the sampler runs) and dispatches nothing but `Start`.
- **A discarded edge is discarded.** `A`/`B`/`Select`/D-pad/`L`/`R` edges are dropped and held
  directions are not allowed to autorepeat into the started state (§2.1). The BIOS chord still works.

### 7.3 The measurement this replaces, exactly

AP-1's term today is **"audio begins within 1.5 s of boot"**, and AP-1's own row already says what a
press-gated boot does to it: *"if 2a chooses (b), this term splits into an auto-start arm and a
Start-gated arm, and that belongs in this row's text at the moment the choice is made."* The choice is
now, in principle, made, so the flip's PR restates **three** terms, not one:

| term | instrument | ceiling |
|---|---|---|
| **boot → the prompt is on screen** (parse + one frame) | the existing boot ledger's `surface`/`parse`/`ui` legs, printed | ≈ 2 ms measured; a ceiling is the gate's to set, and it must not be a number nobody compares (the row's own lesson) |
| **`Start` → first audible sample** | a new ledger leg around the deferred stages (`open`+`gate`+`prefill`+prime under C), **plus the boot scene's exit** (below) | **1.5 s**, kept, because every placement above is inside it with ≥ 0.9 s of headroom under C |
| **the old unpressed "boot → audio"** | unchanged code path, now reached only on an auto-start build | either retired or kept on a **second arm** (a feature flag that arms at boot, run as a control), which is exactly what AP-1's row called "an auto-start arm and a Start-gated arm" |

The measurement half already exists — the ROM has printed its boot decomposition since PR-3a — so
this is a restatement plus one new leg, not a new instrument. **What must not happen:** the gate
silently keeps asserting the old unpressed term on a ROM that now waits for a press (that is a green
that measures a run the product no longer performs).

**One term the draft was missing, and it is the boot scene's fault (added 2026-11-28).** `Start` does
not only arm the chain: it **leaves the `boot` scene for the default scene**, and every scene entry
paints the whole region through the backing rule — `paint_blank` (480 cells) then the scene's own
content, which is L2's measured leg (**550,437 c mean, 917 c/cell**, ≈ 33 ms) plus the switch/commit
(212,386 c mean, 13 ms). The boot scene raises the same bill the card would have (the card is a scene
too), so this is not an argument between U15's two options — it is a term that belongs in the press
budget either way: **≈ 305 ms press→sound becomes ≈ 350 ms**, still far inside the 1.5 s ceiling but
not the "≈ 305 ms" §7.1 prints. It is paid once, at the press, and it is the one place the flip's cost
is *visible* to a person (the screen changes), which is also why the audio decode and the region paint
should be ordered so the paint does not sit between the press and the first decode pass.

**The terms as they are gated (2026-12-07).** Of the three rows above: **the old unpressed term is
retired, not kept on a second arm** — every replay arm now begins at the prompt, so no gate measures a
run that never waited for a press. The `input:` row counts the prompt's presses apart from the run's
own: the gate arm reports **`edges=25` = a `Select` the model refused + the `Start` that began the run +
the run's own 23**, and the run's own `action:` rows are still 23 — precisely so the old count is not
silently redefined.
**`Start` → first audible sample`** is the `prefill` + `prime` + `enable_sound` + `arm` legs after the
press, and the bounded term is the player's own work (`total − wait ≤ 25,170,000 c`, 1.5 s at
16.78 MHz) — measured 12.6 M c, with 0.75 s spent and 0.75 s of headroom left. **`boot → prompt`** is
printed and not bounded. And the ≈ 350 ms scene-entry bill this section added does **not** fall at the
press: the prompt frame is painted once, whole, before the wait (there is no producer frame to yield to
at the prompt, so the preemptible paint scheduler is not used), and the first scene entry happens after
the chain is armed — `scene: changes=0` is the gate's word for it.

### 7.4 One consequence for the existing gates

`album-test`, `album-card-test` and every replay script boot into a prompt now. They gain a `Start`
edge at frame 0 (`Replay::new(&[(0, BTN_START), …])` — expressible today), and
`album-test`'s verdict terms that depend on the chain being armed (`underflows`, `late`, the period
audit) now measure from the press. The card test's two `Select` edges become `Start`, then `R`/`L`.

**As landed (2026-12-07).** The first scripted press is at frame **2**, not 0: a `Replay` source
delivers a mask two frames after the entry that sets it, so frame 2 is the first vblank at which a press
is visible. On the gate arm frame 2 is deliberately **not the answer** — a held `Select`, which is the
scene cycle, so if the boot screen let anything through this is the press that would visibly move the
screen; the model refuses it and counts it (`refused=1`) beside `scene: … changes=0` — and `Start`
follows at frame 5, arriving on frame 7 (`boot: started frames=7`). The list arm and the seam's ROM-shaped
script begin with the `Start` pair itself. Every arm — `gate`, the card arm, the ACT-3 arm, the list arm,
the preview runs — carries those rows, and the card/ACT-3 arms' scripts are now *derived*
(`GATE_REPLAY_SCRIPT.len() + INSET.len()`) instead of carrying a hand-written length, which is what let
them drift. The run's own counts are unchanged (23 edges, 7
repeats, 8 skips, 2 pause pairs, 80 held-direction frames): the prompt's presses are counted separately, and so
is the cadence window, which opens at the arm rather than at power-on — otherwise `video_frames` would
silently include the frames the listener spent deciding. `Keys::reset_repeat` is what keeps a direction
held across the boundary from arriving as an autorepeat burst; the same `Input` the prompt polled is the
one the run installs, so the held key is present in the first pass's mask (F13) while the burst is not.

**The journey's step 1 is now "the ROM shows the boot screen; `Start` begins the album"** — until
2026-12-07 it was "the ROM is already playing, `Start` pauses it". Nothing in the model changed for
that, which is the one thing the paragraph above predicted correctly: the pane model, the item model and
the scene registry are identical whether audio is armed at boot or at a press.

### 7.5 The end of the album: back to the unstarted state *(ruled 2026-12-10; **landed 2026-12-10** as `END`, see "As landed" below)*

**What happens today.** The run has one main loop. When the last track drains (`end=ALBUM_END`;
there is no wrap, because §5.3's wrap is the skip buttons' rule, not the album's), the loop breaks. The
ledgers print, and the ROM takes the screen with the verdict: BLUE `PASSED` or RED `FAILED <term>`. It
holds that screen until power-off. A halt (`FAIL …`, e.g. a wedged ring) ends on the same screen with
`NOT_REACHED`. That is right for a gate artifact. It is wrong for a listener: a generated album ends on a
test result, and a subtle ledger mismatch would show a person a `FAILED` they can do nothing about.

**The ruling.** An album config chooses the end with one key, and the default is the listener's:

```toml
[play]
at_end = "restart"   # the default when [play] or the key is omitted
# at_end = "verdict" # the PASSED/FAILED screen: gate and witness ROMs
```

- **`restart` (default).** When the last track drains naturally, the player returns to the **unstarted
  state of §7.2**:
  - the `boot` scene with `PRESS START`, transport `IDLE`, no period served;
  - **no focus** (R8's zero state) and the play icon;
  - the start track's title, `0:00` and an empty bar.

  It reaches that state by the power-on route: placement C again, which means the start track is opened
  and gated before the prompt and prefilled after `Start`. The next `Start` plays the album again.
  The skip buttons keep wrapping as they do now; only the natural end restarts.
- **`verdict`.** Today's behaviour, unchanged.

**What a listener is shown, under `restart`.**
- **A ledger or witness failure is never shown.** A mismatch in an always-on term (the feed, hand-offs,
  cadence, pause/skip/advance, the period audit) is printed to the log, where an emulator run can read
  it. The player then restarts as if the album had passed. Do the best possible, and restart gracefully.
- **Only a halt surfaces.** A halt is a failure the shell has caught and cannot continue from: the
  wedge bound, a track end that cannot start its transition, the stack guard. Under `restart` a halt
  still takes the screen, because there is no safe state to return to. Its wording is the implementation
  PR's to propose. Anything that is not such a halt restarts.

**What survives a restart.** The **backdrop's `Select` state** (U5) is the listener's choice, so a
restart keeps it. It is one bit in the vblank shadow, and keeping it costs nothing. Everything else
returns to the zero state above.

**How the build holds it.**
- The bake writes `assets::AT_END`.
- A `deep-audit` build refuses `restart` at compile time, because its pcm/fifo/assets proofs mean
  something only at a verdict.
- Every gate ROM's album, and every tracked test album (`album.toml`, `album_short.toml`,
  `album_uli2.toml`, `album_hardware.toml`), declares `at_end = "verdict"`. Every existing gate therefore
  reads exactly what it reads today.
- A generated album (`make album-generate` / `generate.sh`) gets `restart` unless it asks for the verdict:
  `--verdict` asks for it, and `--audited` implies it.

**The witness `END` owes.**
- A replay arm over `album_short.toml` with `at_end = "restart"`: `Start`, play to the end, the
  zero-state `boot:` line printed a **second** time (`session=2`), `Start`, play to the end again.
- Under `input-replay`, the script's **last** album end ends in the verdict, so a headless run still
  terminates.
- The second session must be clean too: `underflows=0`, `coalesced=0 late=0`, and the same placed memory
  and heap high-water as the first. A restart that leaks heap or VRAM shows only on the second or third
  pass, so this is the leg that catches it.
- AP-7a confirms it on a cart: play to the end, see `PRESS START` with no focus, press `Start`, and the
  album plays again with the backdrop as it was left.

**The implementation risk is the session loop.** Today's main loop sets audio up once and shuts it
down for good. `restart` needs:
- the audio path torn down at the album's end;
- the ring and decoder reset;
- the boot stages run again, while the surface and the ring's sprite are **reused**, not rebuilt.

**As landed (2026-12-10).**
- **The bake.** `album_bake.py` reads `[play] at_end`, defaults it to `restart`, refuses any other value
  (`play-at-end-unknown`) or key, and emits `assets::AT_END_RESTART`. The four tracked test albums
  declare `verdict`. `generate.sh --verdict` writes `verdict` into the derived config, and `--audited`
  implies it.
- **The session loop.** `album_play_main.rs`'s `main` is now `'session: loop { … }`. Everything the
  cart builds once stays above it: the surface, the tilesets, the vblank handler, the manifest and the
  input seam (`Input`, handed back to the next prompt). Below it is one session, from the boot screen
  to the album's end. At a natural end under `restart`, the verdict is printed as
  `end: session=N verdict … — logged, not shown`. `reset_session` then puts the session statics back
  (the ring in place, `Stats`, the transport, the session clock, the run ledgers), out of line so its
  temporaries never join `main`'s frame. The chrome's OBJ range is re-loaded and the loop comes round
  to the prompt.
- **Kept across a restart:** the video clock, the cart-wide OBJ counters and the viz shadow, which
  holds the backdrop's `Select` bit.
- **The boot clock.** Each session starts its own boot clock (it borrows the timers the arm needs).
  Session 1 carries over the cycles spent before the loop, so its `boot:` row is still the whole
  power-on boot.
- **The prompt's row reads its terms.** `boot: … transport= periods= focus=` are read from the
  transport, the feeder's served periods and the model, no longer printed as literals. That row is the
  restart's zero-state witness.
- **The leak witnesses.** `session: n=… heap=0x…` prints, at each prompt, the address of a fresh
  one-word allocation (`heap_probe`). `heap: session=… producer=…` prints the addresses of the
  producer's five buffers, which are the largest blocks a session allocates and the last ones it
  allocates, so a block the previous session left behind moves at least one of them. It reads their
  own addresses and allocates nothing, so it cannot fail on a full heap. It is out of line,
  `log_producer_heap`.
- **What a session puts in each memory (the memory profile across a restart, AGENTS.md gotcha 13).**
  Nothing moves between memories, and a restart places nothing the first session did not:
  - *Heap (EWRAM), per session, all freed at the restart:* the producer's five buffers (about 7 KB),
    the Timer1 interrupt handler (agb allocates two small blocks for it; dropping it unregisters it),
    and the verdict and input-report strings, which are freed as soon as they are printed.
  - *Stack (IWRAM), per session:* the `Uli2Source` (1,384 B), the producer, the focus model and the
    bar ledger. They are locals of the one `main` frame, which each turn of the loop reuses, so the
    stack does not grow.
  - *Statics, reset in place:* the ring, `Stats`, the transport, the session clock and the run
    ledgers (`reset_session`). The ULI2 decoder's tables (`TABLES`, `CLASS`, `HOT`) are **not** reset.
    The next session's source inherits them as the previous one left them, which is the state a
    mid-album skip back to track 1 starts from too; `start_track` takes the stream from there. One
    source is live at a time, because the previous session's source is dropped before the next is
    opened.
  - *Built once at power-on, never again:* the backgrounds, the tilesets, the focus ring's sprite (in
    VRAM), the chrome's OBJ range, the backdrop, the album, the input source and the VBlank handler.
    A restart re-loads the chrome's OBJ range with what it already holds, and allocates no VRAM.
  - *CPU, not memory:* each session re-runs `open_source`'s pin cross-check and the first track's
    gate before the prompt. Nothing from them stays allocated, and the listener is still reaching for
    Start.
  - *Fixed with this record:* the codec-free (`backend-stub`) arm leaked its synthetic track list on
    every `open_source`, i.e. once per restart. No gate or listener's ROM builds that arm, but it now
    leaks the list once and reuses it.
- **Build rules.** `deep-audit` and every replay script except `replay-script-end` refuse
  `AT_END_RESTART` at compile time.
- **Measured:**
  - `make album-end-test` passes. Both prompts read `transport=IDLE periods=0 focus=none icon=play`,
    and both heap probes are `0x02021608`. Both sessions play six tracks to `end=ALBUM_END` with
    `underflows=0` and a clean audit. Session 1's verdict is logged and session 2 ends `PASSED`. The
    `viz:` row reads `shown=false backdrop_toggles=1` in session 2.
  - The producer's buffers are at the same five addresses in both sessions:
    `0x2025268, 0x2025a68, 0x2026268, 0x2026a68, 0x2026c68`. A one-off run that also allocated a
    16 KB block after them put it at `0x2029be8` in both sessions. The heap comes back to the layout
    the first session found.
  - `main`'s frame, read from the ELF's prologue, on three builds. Each is unchanged by the
    `heap:` row, which is out of line:

    | build | frame |
    |---|---|
    | `album-test` (`input-replay deep-audit`) | **2,624 B**, from 2,840 B on the base commit with the same features: the loop costs no stack |
    | the product image (`make album-rom`) | 2,520 B |
    | `album-end-test` (`replay-script-end`, no `deep-audit`) | 2,816 B |

    EWRAM on the product image is 129,948 B of 262,144 B and `.iwram` is 26,120 B. Both are the same
    before and after the `heap:` row and the stub fix.
  - `album-test` (ULI2) is unchanged: producer frame 235,520 c, `.iwram` 26,120 B.
- **Witnessed on hardware (AP-7a, 2026-12-10):** a `generate.sh` player image at the defaults (three clips, ~17 s, with a backdrop) on a GBA 001 and a GBA SP. Over several restarts on both units, the focus ring came back to the zero state each time, the backdrop stayed shown when it was shown and hidden when it was hidden, and no problem appeared.

**Not ruled, deferred** (`ALBUM-PLAYER.md` §17.2, PV-15):
- `at_end = "repeat"`: wrap to the start track with no prompt;
- `at_end = "stop"`: stay on the player, idle on the last track.

---

## 8. Gates

### 8.1 A new gate row: AP-10, "the focus model"

Proposed for §13 (none of its legs exist):

| leg | what it asserts | instrument |
|---|---|---|
| **F1** ring wrap | `Right` past the last chrome item is the first; `Left` past the first is the last; `n` presses return to the start | host test over `ui.rs` |
| **F2** one owner | every `Nav`/`Activate`/`Back` changes exactly one pane's state, and the chrome cannot consume a scene's action or vice versa | host test |
| **F3** transfer | `Up` from the chrome enters the scene only when `items() > 0`; `B` and the scene's edge both return to the **remembered** chrome item; `Down` in the chrome is a no-op | host test |
| **F4** state survives | focus in one pane, a scene cycle and back, cursor and remembered index unchanged; no allocation path exists | host test + a `no_std` link check |
| **F5** indicator rule | at most one indicator per frame; it is shape-bearing (the tile mask differs from its neighbours' by pixels, not palette); palette-inversion-only is refused | host test on the write plan, like AP-3's snapshot |
| **F6** cost | a focus move is 1–3 cells + at most one commit; a held direction's commit rate ≤ one per `REPEAT_INTERVAL_FRAMES`; the figures are recorded in `layout_report.txt` | probe/replay arm |
| **F7** the journey | the caller's journey is one replay script, and the ROM logs `focus: pane=… item=…` on every change; the gate greps the log, so the *sequence* is the witness and no screenshot is needed | `album-test`-shaped replay |
| **F8** refusals | every §6 refusal id fires by id on a spec written to be wrong about it | `album-layout-test`'s self-test |
| **F9** no regressions from the remap | audio is bit-identical (the input path is not the audio path), and no scene write leaves its rectangle | the existing `album-test` + AP-3 legs |
| **F10** the unstarted state | before `Start`: the `boot` scene is up (`scene=boot` in the log), no period is served, the clock does not move, no focus indicator exists, and **every** action except `Start` is discarded (including held-direction repeats); a `Start` edge at frame 0 starts the same run the gate had before | replay arm asserting `state=Idle`, `scene=boot`, `periods_served=0`, `focus=none` until the press |
| **F11** the split boot ledger | `boot → prompt` and `Start → first audible sample` are both printed and both inside their ceilings, on the arm that actually waits for the press, **including the boot scene's exit** (a full region entry, ≈ 45 ms) | `album-test`-shaped, one log line each |
| **F12** the `previous` rule — **owned by `LIST`** (it is a target-selection rule beside U16's deferred target, not a dispatcher rule: §9's leg map) | at `visit ≥ 2 s` the target is the **current** track at 0; at `visit < 2 s` it is the previous track, wrapping `0 → last`; a second activation after a restart therefore goes back a track; a press during a transition is ignored and counted | host test over the target choice + a replay leg that reads `track=`/`visit=` from the log |
| **F13** the delivery — **split across two rungs**: the `dropped = 0` half is **UI-1d**'s, the boot-boundary half is **`BOOT`**'s because it needs `Boot` to exist (§9's leg map) | a held direction's repeats **reach the pane** and move one item per `REPEAT_INTERVAL_FRAMES` with `dropped = 0`, and a drop prints what it dropped; an edge and a repeat in the same frame both arrive in the declared order (UI-1d). A direction held across `Unstarted → Started` produces **no** focus move until it is released and pressed again — `Keys::reset_repeat()`, G14 (`BOOT`) | host test over the posted type + a replay arm that holds a direction through the press and prints `focus:` with `dropped=` |
| **F14** the paused transport — **owned by `LIST`** | whatever U14/U16 rule, with the *deferred* option as the reference: `track=`/`visit=` show the target applied **at the resume**, the clock reads `0:00` while paused after the press, and a second `previous` while paused reads the displayed visit and goes back one more track | replay leg reading `track=`/`visit=`/`state=` + host test over the target choice. **Landed 2026-12-10:** `make album-seek-test` reads the `paused-seek:` rows (`read track= visit= → track= visit=0 state=Paused`), the `pause-seek` rows and the visits; the choice's host leg is F12's paused sequence in `album_ui_host` |

### 8.2 What the new map breaks, and how each is re-baselined

| gate/arm | what breaks | disposition |
|---|---|---|
| `album-seam-test` (68+ host legs) | asserts §5.3's control map, `Cursor`, the chord rules and the debounce/repeat behaviour | re-write the map legs against `ui.rs`'s table; the *machine* legs (edges, repeats, chord) stay verbatim |
| `album-test` (`input-replay deep-audit`) | its script presses `Left`/`Right`/`Down` and expects track changes / restart / pause | re-script through focus: **two** `Right`s (`previous` → `play_pause`, because the first D-pad press only *enters*) then `A`; a focus walk for `next`/`previous`; a separate walk for the list. The audio assertions do not change |
| `album-card-test` | reaches the card with **two `Select` edges**; `Select` is unbound | use `R`/`L` (scene cycle); the assertion becomes "`R` reached the card, underflows=0" |
| `album-test`'s boot-flow terms | none today (audio still auto-starts) | §7's flip **splits AP-1's term into three** (prompt-visible, press→sound, and the unpressed arm as a control) in the same PR; F10/F11 are the new legs |
| every replay script | they boot a ROM that now waits at a prompt | a `Start` edge at frame 0; the card's `Select` edges become `Start`, then `R`/`L`. **And every script's first press must be a D-pad edge (2026-11-28):** the gate script opens with `A` at frame 8, and under R8 `A` has no focused item and is **ignored** — a re-scripted suite that kept it would be asserting a pause that never happened. The zero state is silent about it, so `F5`'s "the journey is the witness" needs the rule written down: *a script that presses a non-D-pad action before any D-pad edge is testing the discard path* |
| AP-3 snapshots / boot composite | the chrome row gains an indicator; the item order moves (`prev`/`play_pause`/`next`) | re-baseline with the layout change (G1) and record the new composite |
| AP-7a hardware legs | the old map was witnessed on a cart (**and its own legs name it**: "Left/Right skip … Down restarts the current track"); the new one has been **in part** — `ALBUM-PLAYER.md` §13 AP-7a's ring-placement leg is the cartridge walk (2026-12-04) and its zero-state leg was witnessed on **mGBA and hardware** (2026-12-07) | **One half of the human pair is now closed**: in the zero state the chrome renders and **no** focus indicator is drawn anywhere, and it reads as intended (caller, on both instruments) — so R8's "nothing focused" is not mistaken for a broken chrome. **The other half is one question, and it is restated here without the compressed phrasing that made it unreadable:** when the ring is sitting on the play / previous / next drawing, does someone who has never read this spec *learn from the picture* that `A` now performs that drawing's action — or does the drawn arrow **fight** it, reading as a position marker ("you are here") rather than as a thing to press? That is a claim about what a drawing teaches, so it belongs to a hardware session and no host leg can stand in for it (U17). A walk of the list that activates items with `A` is the session that would answer it. **(2026-12-07: that session now has something to judge, and one of its earlier readings is retired — the 16 × 16 drawings and the coincident ring are authored and tracked (§4.2), so the cartridge witness of the `(cell − 4)` placement is a claim about a geometry that is going away and must be re-walked with the new art.)** |
| AP-4/AP-6 | the indicator's tiles/OBJ entries are new pool terms | §6's own refusal + AP-6's OBJ ceiling. **The BG side is pool-neutral** (§4.2: 9 tiles / 462 distinct after U4+G2+option A), so this leg is a declaration check, not a headroom check |
| `album_surface_host.rs`'s boot-frame composite | pins `writes.len() == 5` (one icon per slot) and the chrome row's exact cells `"SB><R"` — the **drawn order G1 is about**, in one string — plus a second-row assertion that the icon columns are band fill, which is exactly the cell the indicator caret wants | re-baseline with UI-0's re-layout: the string becomes the new three-item row and the second row gains one non-fill cell. `src/preview.rs`'s `ICON_*`→character map needs a caret arm or `the_composite_is_printable_for_a_human` breaks |
| `chrome.rs`'s const asserts | `ICON_TILES == CONTROL_SLOTS.len() + 1`, `FILL_TILES + ICON_TILES == POOL_CHROME_DECLARED`, `every_slot_has_icon()` over the declared slots, and `a_pause_swaps_the_start_slot…`, which *finds* `start` by scanning `CONTROL_SLOTS` and is therefore order-sensitive | both asserts follow the generator once `focus_art_tiles` exists; the slot-scanning test follows the re-layout |
| `album-layout-test`'s pinned counts | the Makefile greps `register rows fired: 26 of 26`, `budget rows fired: 2 of 2`, `scene schema legs fired: 4 of 4`, and `grep -c '  ok   <-' ≥ 126`; the Python side hardcodes `schema_fired != 4` | each new *layout* refusal row moves `26 of 26` (it went 9 → 19 → 22 → 24 → 26 as UI-0, `BOOT`, note (5) ruling 4 and `CHROME-ART-2` added rows); the three scene rules move `4 of 4` in **both** the Python and the Makefile; `FIXTURE_BASE` grows by the item table and the three scene fields, and every existing leg mutates that base, so its lines must stay stable |
| the boot scene (`boot`, `cycle = false`) | the declared scene count goes 4 → 5; `SceneId::IMPLEMENTED` must stay the *cycle* set (`art`/`title_card`/`blank`) so the host leg `the_scene_registry_is_the_spec_order…` gains a second assertion ("the boot scene is not in the cycle"); the ROM's boot line prints `scenes=N of M declared`, and `M` moves; `scene=` in every log gains a fourth value | one new `SceneId` arm in `paint_scene`, the `cycle` field + its refusal, five duplicated element blocks, and the boot composite as its own AP‑3 snapshot (the card's four-span composite is unchanged, which is the point of the split) |

---

## 9. Phasing

The work does not need a new phase; it lands inside the ladder that already exists, in this order.

**Naming: the remaining work is named by what it delivers, not by a second number.** The landed rungs keep their `UI-N` numbers — they are in commit messages, PR titles and the record — but from UI-5 onward a work item is named by a **slug**, and that slug is its stable ID. `UI-N`, and the phase-local `PR-(N)` ids the plan used before its 2026-12-08 rewrite, survive only as
aliases — in commit messages, PR titles and the `was` column below. `ALBUM-PLAYER.md` no longer numbers
work that way: its ladder is §11.2 and its checklist §17.1. `AP-N` names a **gate** (evidence), never a step; `F`/`R`/`U`/`G`/`C`/`ACT` name a leg, rule, question, gap, disposition or acceptance leg. A PR is titled with its slug (`LIST: …`) and quotes its old name once in the body (`Was: UI-2 / 2b PR-(6)`).

| step | was | scope |
|---|---|---|
| **`LIST`** — **LANDED 2026-12-05** | UI-2 / 2b PR-(6) | the scene pane and the track list: `SceneState`, cursor, scroll, now-playing mark, enter/leave, and the pane handoff; F3/F7/F12, and F14's *target choice* |
| **`PAUSED-SEEK`** — **LANDED 2026-12-10** (witnessed on both GBA units; §4.5 "As landed") | F14's shell half (was bundled into UI-2) | retarget while `Paused`: the displayed track moves at the press and the resume applies it (U14/U16); the paused *application*, not the choice (which `LIST` landed) |
| **`BOOT`** — **LANDED 2026-12-07** | UI-3 | the `boot` scene, `Start` gating audio, `Keys::reset_repeat`, and AP-1 restated; F10/F11/F13's boot half |
| **`CHROME-OBJ`** | 2b PR-(5) | the chrome as OBJ, presented from an app-owned **range** shadow by a DMA3 started in VBlank — never from a main-loop `commit` (agb's `GraphicsFrame::commit` waits for VBlank before it touches anything). Ruled in `ALBUM-PLAYER.md` §11's note (5): the ring stays on agb's object path at slot 0 and the app owns slots `1..N`, re-publishing its range after any `frame.commit()`; **one** range shadow (**432 B = the derived 54 entries × 8 B**, sized from `layout::OBJ_CHROME_ENTRIES` and not typed, `.bss`), and a write never touches it while its own DMA is in flight — that update defers by one vblank and `obj: … deferred=` counts the deferrals, which is the witness that decides whether a per-frame consumer ever needs a second buffer; the OBJ entry/tile/bank term is **derived from the declared boxes**, so an album whose geometry and art do not fit is a **bake refusal** (AP-6) — **that derivation landed 2026-12-09 as this row's second pre-term** (ruled by the caller: a term like the cap, riding before the module because it moves no pixel and touches no presentation path, and the term `VIZ` needs settled first): `VariantFacts._obj_term()` builds entries from every element and item in an always-shown band at the object shape its declared pitch implies (8×16 per text column, 8×8 per icon or bar cell), tiles as the chrome's glyph atlas + item drawings + bar patterns, and the worst scanline those objects put up; on the product variant that is **54 entries / 201 tiles / 30 on a line**, against declared ceilings of 56 / 206 / 64, and past a ceiling the bake refuses (`obj-term-over-ceiling`, `obj-line-over-ceiling`, both with legs — the register is 26 rows, all fired, #273's skin and pattern rows included). It corrected two figures this row used to carry: the worst line is **30, not 26** (the title's two tile rows and the bar's row are the same scanlines, and a per-line budget is spent by boxes that never touch), and the duplication is **201 tiles, not ~202** (the glyph term is the faces the *chrome* names). What it printed as "banks named 2 of declared 1" counted BG **map** bank ids and is emitted as `OBJ_CHROME_BG_BANK_IDS` now; the OBJ palette bank count is derived by the same walk (§11 note (5), ruling 4b, landed with the index plan): **one** bank, because the blocks are verbatim copies whose colour indexes are the single `[chrome_palette]` role table and a 4bpp bank is 16 colours, placed at the **top** of OBJ palette memory (`OBJ_BANK_BASE` 15) because agb takes sprite palettes from the first free bank upward and the ring's is one it allocates. Keeping two identical **BG** banks or one stays a palette decision (C20). and the foreground BG the chrome vacates stays allocated, shown and empty as the reserved second scene-region layer — C22. **Ladder:** AP-3c **arm D first, as its own probe-only commit**, then this PR **undivided** (the plumbing, the chrome, and `preview.rs`'s OBJ half land together — split, they ship a green whose picture lies), then AP-7a's hardware legs. **Chosen first by the caller, 2026-12-07** — it and `PAUSED-SEEK` were "(either order)", and that is now an order. It carries the chrome's **hot** set only (clock digits, bar columns, item cells, the title on a change): **the band fills stay BG**, and this is not the chrome's art work — see C20. **Its bar obeys §9.3's cadence constraint** (at most one move per displayed second, riding the clock's tick; recorded 2026-12-08 from a short-track `FAILED LEDGER`), **and it carries that constraint's witnesses with it** — the tracked short-track fixture, the surface cadence leg, the `bar:` ledger term — with the cap as that PR's first commit, so a red fixture bisects instead of becoming a rebuild (ruled by the caller 2026-12-08: the cap rides here, it is not its own PR). **§9.3's cap landed 2026-12-08 as that first commit** — the derivation, `examples/album_player/album_short.toml`, `make album-short-test`, the `bar:` row and the 37-leg surface floor. **The index plan landed as this row's third pre-term the same day** (§11 note (5), ruling 4b): the bake hands out the ranges it counted — each hot element gets `[obj_entry_start, +rows × row_stride)` derived from its own box and declared pitch, items take one entry each after the elements in declared item order, and the handout starts after the ring's slots (`OBJ_ENTRY_FIRST`/`OBJ_ENTRY_LIMIT`, because agb's managed path owns those); the three tile blocks — the chrome's glyph atlas, the item drawings, the bar patterns — sit at the **top** of OBJ tile memory, where agb's bump allocator cannot reach, and each is a verbatim copy of a table that already exists, so the mapping is one add (`surface::obj_entry`, `obj_entry_for_item`, `obj_tile_for_*` are the only places an OBJ index is named). The surface floor moves 38 → 44 on the merged base with six legs that hold the plan through that mapping, including the OBJ palette bank's placement and the "one bank is enough" premise. **The module landed 2026-12-10** (`src/chrome_obj.rs`; `ALBUM-PLAYER.md` §11 note (5), ladder step (b), "(b) landed"): the routing of every chrome write to its planned entry, the 432 B range shadow and its VBlank DMA3 with counted deferrals, the re-publish after agb's commit, a loop that commits for no chrome-only change, the `obj: present` ledger and `preview.rs`'s OBJ half — `album-test`'s `commits=` 570 → 17 with the producer frame unchanged, and the previews byte-identical through the OBJ path. AP-7a's hardware legs (c) ran 2026-12-10: `PASSED` on both units and both codecs (`ALBUM-PLAYER.md` §11 note (5), step (c)), and what is left of them is the ring's placement with `CHROME-ART-3`'s 16 × 16 icons; the bar's pixel offset (d) landed 2026-12-10 (the cap landed 2026-12-08, the derived OBJ term and the index plan 2026-12-09); the OBJ bank question is closed by ruling 4b — one bank, at the top, its contents the generated `CHROME_PALETTE` — and the ring's own palette is issue #275, not this row's work. **A follow-up after the module (asked 2026-12-09):** the bar moved 4 px up to sit centred on the title band's two rows, by a declared per-sprite pixel offset, at its full 8 px height; `ALBUM-PLAYER.md` §11 note (5), ladder step (d) |
| **`CHROME-ART`** | *(named 2026-12-07; **scoped the same day** — `ALBUM-PLAYER.md` §11's note (5a), "The `CHROME-ART` scope"; **the authoring path and the palette process are ruled the same day**: the tracked `.aseprite` palettes are the source of truth, a bake step emits the chrome tile bytes + palette bank + index-remap table, and quantising to the 5-bit grid is a build *warning*, never a refusal (`CHROME-ART-1`). Nothing is left open: the pitch is **ruled adjacent** — 21/23/25, a first attempt, with 21/24/27 available later as a spec edit (`CHROME-ART-3`). **Re-ruled 2026-12-10 with `CHROME-ART-3`: 21/24/27**, which centres the three 16 × 16 drawings on B's bar with 8 px between them (`ALBUM-PLAYER.md` §11 note (5a), step 3)*) | the chrome region's **art**: its backdrop fills and the three item drawings (prev / play-pause / next). **A different axis from `CHROME-OBJ`** — what the pixels look like, not when they reach the screen — so it is not inside that PR, and its first two steps (palette, patterns) do not wait for it, since a pattern is chosen at boot and a palette is written once, which makes the whole item **zero** per-frame cost. **`CHROME-ART-1` (the palette) landed 2026-12-09**: a role table in the spec's `[chrome_palette]`, values from `assets/palettes/chrome.aseprite`, dark neutral greys under white ink, and a contrast floor the bake enforces (`ALBUM-PLAYER.md` §11 note (5a)). **`CHROME-ART-2`'s fills are patterns** (ruled 2026-12-09): their authored colours are remapped onto the theme's roles, not carried as colours of their own. **Its third step (the 16×16 item drawings) follows `CHROME-OBJ`'s presentation module** (ruled 2026-12-09): the drawings are the icons that module moves to OBJ, and each item's box size feeds its derived reservation. The scope prices three axes: **the palette** (0 slots, 0 cycles; since step 1 a role table of 8 of 16 slots), **the pattern** (one slot per *distinct* 8×8 tile and nothing for how many cells point at it — so **one authored picture tiled across the band is 1 slot at 0 cycles, whatever its colour count** — and a bounded menu of dither/hatch/cap patterns plus a motif of ≤ 4×2 tiles fits while a unique tile per cell does not). **The caller's stated intent (2026-12-07): one authored 8×8 picture tiled across the chrome, with two allowed purely for variability — 1 or 2 slots, 0 cycles; the shape, its two-tile mechanics and what it does *not* authorise are recorded in the scope**), and **the item drawings at 2-tone** (0 slots — `pack()` writes only index 1, so the flat look is the authoring, not the hardware). **Amended the same day: the drawings are now 16 × 16 and 12 BG slots, and they are authored as tracked `.aseprite` sources rather than bit tables — see `ALBUM-PLAYER.md` §11's `CHROME-ART-3`.** It is per-album without touching §5.0: the **menu** is declared in the tracked spec and shared, the **selection** is one new name key in `[layout]`, and a `derive` mode would take the four colours from the album's own cover palette, which moves §5.6's floor to a bake-time refusal (`palette-contrast-below-floor`). **Two pattern sources are already tracked and are the art this item will use** (`assets/sprites/maze.aseprite`, `assets/sprites/rounded-tile.aseprite`: 8 × 8, opaque, tagged) — 2 pool slots and no cycles; their authored colours reach the screen through the generated bank, since a BG tile has no palette of its own (`ALBUM-PLAYER.md` §11 note (5a), `CHROME-ART-1`). **Not in it:** a sprite backdrop, icon *size* (**ruled 2026-12-07 — 16 × 16 drawings with the ring coincident; the "16×16-icon ↔ 24×24-ring" coupling this row pointed at is off the table, and the 24 × 24 half of it was never hardware: §4.2, §10 C21**), the `keylabels` box (`BADGE`'s and `state-word`'s), and animation. Gate: `album-layout-test` (pool legs + a new refusal fired by `--layout-self-test`), `album-pack-check`, and `album-preview-check`, whose tracked snapshot set grows one 1× image + character grid per declared skin; the legibility leg stays a human one on hardware (§5.6, AP-7a) |
| **`BADGE`** | 2b "`PAUSED` badge" | the paused badge sprite (reserved, still undrawn) |
| **`END`** — **LANDED 2026-12-10** (witnessed on both GBA units) | *(named 2026-12-10)* | §7.5: the album config's `[play] at_end`, `restart` by default. At the natural end the player returns to the unstarted state, with no focus and the backdrop as the listener left it. Only a halt is ever shown, and a ledger mismatch is logged. `verdict` is the gate ROMs' and test albums' opt-in, and a `deep-audit` build refuses `restart`. The witness is a two-session replay arm on `album_short.toml` |
| **`VIZ`** — **R1–R2 LANDED 2026-12-08; CLOSED for v1 2026-12-09** (both GBA units; R3, the scrolling backdrop, added 2026-12-09 as an album's opt-in `[viz] backdrop`; R4–R6 deferred as `ALBUM-PLAYER.md` PV-14) | Phase 4 / A9 | the reactors over `ALVZ1` (`ALBUM-PLAYER.md` §8.1): the cover pulse on `art`/`title_card` (the album's `[viz] cover_pulse`, off unless named) and the `meter` scene (kind `viz`, in the ring only with `[viz]`, between `title_card` and `blank`), presented from VBlank. R3, a scrolling BG3 backdrop, was built and withdrawn until it has authored art (§8.1 records how). R4–R6 (colour-cycle field, beat critter, scrolling history) are scoped; R4 and R5 need authored art, R5 waits for `CHROME-OBJ` |
| **`PRODUCTION`** | 2b PR-(7) | the 2b close-out ("productionization") |

`UI-4` (the ring), `UI-5` (the paint budget), `LIST` and `BOOT` are **landed history** and keep their names/numbers. The ULI2 track (`W3.x`) keeps its own naming and is not part of this list.

**Re-cut 2026-11-28, for the second time, because the first re-cut's UI-1 was still not a rung.** Its
four stated jobs were a spec schema, a generator change, an ISR contract change and a runtime
dispatcher; the schema was split off as UI-0 and landed. What remained was still one interlocking
**deletion cascade**: moving `keys::Action`/`Cursor` up into `ui.rs` changes the type `Sampler` posts,
which changes the ROM's dispatch, which changes the replay scripts, which changes
`album_seam_host.rs`'s map legs — five files, one commit, every input gate moving together. An attempt
at it settled the question cheaply: **the caret's tile and its pool term landed alone and green in one
sitting; the dispatch rewrite did not land at all.** So UI-1 is four rungs, each with one reason to
change, and the three rules that produced the cut are stated under the table.

| step | what | depends on | existing home |
|---|---|---|---|
| **UI-0 — the schema — LANDED 2026-11-28** | `[[variant.item]]` (identity, verb, slot), the scene's `focus`/`enter`/`edge`/**`cycle`**, the indicator term, **G1's re-layout** (three items at 21/23/25, `select`/`restart` retired), and **the eleven refusals by id** in `album-layout-test`'s register (F8). **What it landed as:** three `[[variant.item]]` rows per variant at 21/23/25 and no `[[variant.control]]`; `layout.rs` emits `ITEM_SLOTS`; chrome **8**, B's distinct sum **461**; register **19 of 19** (the eleventh, `scene-boot-and-cycled`, named-not-fired until `BOOT`), 126 reproduction legs. Gates green: `album-layout-test`, `album-pack-check`, `album-card-test`, `album-test`, `album-seam-test`, `make check`. **Not purely declarative:** retiring the two slots deletes their authored drawings (`ICON_TILES` 6 → 4, `TILE_COUNT` 19 → 17, `BAR_FIRST` 10 → 8, `preview.rs`'s char map, the boot composite's `"SB><R"`) | G1–G6, G8 | its own PR **before** `CHROME-OBJ`. No audio, no `ui.rs`, no runtime behaviour |
| **UI-1a — the caret exists — LANDED 2026-11-28** | one authored tile (`ICON_FOCUS`, an upward chevron in the band's lower row), `focus_art_tiles = 1`, `chrome_art_tiles = 9`, so B's distinct sum **461 → 462** — exactly §4.2's predicted figure — plus the pool leg and the shape-distinctness leg (F5's shape half). **Nothing draws it yet**, and that is the point: the tile, the term and the audit agree at every commit | UI-0 | this PR |
| **UI-1b — the caret is drawn, from a value the shell supplies — LANDED 2026-12-01** (PR #214) | `View` gains the focus index, `surface.rs` draws the caret as a **one-cell diff in the band's lower row** (two writes per move: clear + set), and two surface host legs pin it. The shell passes `None` — R8's zero state — so **the ROM's appearance does not change**. **What it landed as:** `View.focus: Option<usize>`; `draw_focus` with the clear writing the *transparent page tile* (so the band art shows through again) and a `const` assert that every caret cell stays inside its item's band; a `^` arm in `preview.rs`; 28 surface legs (floor 18 → 20). The PR also carried §9.1's measurement fix and §9.2/§10.6, because the bound had no term for the event this rung's cost exposed | UI-1a | its own PR |
| **UI-1c — the map and the vocabulary move to `ui.rs`; no behaviour change — LANDED 2026-12-01** | `ui.rs` owns `Action` and the const button→action table; `keys::Action`/`Cursor`/`now_playing_action`/`cursor_action` are **deleted with their last consumer replaced** (`album_play_main.rs` calls `ui::action_for(pressed)`); `Sampler` still posts one mapped action, the replay scripts do not change, and **F9 is the witness**: the audio and the cartridge's behaviour are bit-identical. **What it landed as:** `ui::NOW_PLAYING` (5 `Binding` rows, precedence order) and `ui::CURSOR` (2 rows) with `const fn action_for` / `cursor_for` as linear readers of them — so the *declared order* is the precedence rule rather than a branch order; `keys.rs` keeps the machine, the `BTN_*` bits, the chord and the slot, and names the two lookups to stamp one posted action; **one new seam leg** (`the_now_playing_table_and_its_lookup_agree_row_by_row`: every row reachable, masks inside `BUTTON_MASK`, no duplicate verb, pairwise order = precedence) takes the seam suite to **69**. `album-test`'s verdict is unchanged, `pcm`/`fifo` still `MATCH`, `album-card-test` green | UI-1b | its own PR |
| **UI-1d-a — the model — LANDED 2026-12-01** | the focus model, with its legs, on the host: `Pane`/`Focus`/`Ui`, the chrome ring with wrap (R2), the zero state (R8) as an `Option` so "one indicator" is a type property, the transfer axis (R3) and the scene's declared edge (R4), R5's two remembered positions through one writer (`focus_chrome`), §2.1's `Action`/`MAP` in §2.2's precedence order, and §6's `Verb` read from each item's declared `activate`. **`Ui` is a router, not a dispatcher with a branch per pane**: the chrome's ring, activation and remembered item are [`ui::Chrome`]'s and a scene's rows are [`ui::Scene`]'s (`enter`/`handle`/`leave`, §3's contract), so a future scene fills in the scene type's bodies rather than adding an arm to `Ui::dispatch` — which is what stops the dispatcher growing with the registry (§5.2, §12). **Plus the instrument that makes the caret visible before the product has a focus**: `make album-preview ALBUM_PREVIEW_FOCUS=<id>` **(that flag and the caret are both gone since UI-4 — §4.2 says what a reviewer looks at now).** **What the split is, and why** — §9's rule (i): the flip re-scripts *both* replay arms and re-derives `album-test`'s traversal asserts, so the model lands first with the legs that can be witnessed now (F1, F2, F4, F5's model half, U11's no-fall-through, U13's entry, the cycle both ways, the map and its precedence) and the ROM keeps `now_playing_for` — the Phase-1 table §10 C2 keeps as the record. **One file per pane, and one per scene kind that has interaction:** `ui/mod.rs` is the router and the shared vocabulary; `ui/chrome.rs` owns the ring/activation/remembered item; `ui/scene/mod.rs` is the pane (`Scene` + `SceneState`) and **`ui/scene/list.rs` is the first kind** — its rows, its remembered cursor and its declared edge, with the sparse parts (`Activate`, `paint`, scroll) named as `LIST`'s. The kinds that declare `focus = "none"` (`art`, `title_card`, `blank`, and `boot` from `BOOT`) are `SceneState::Unfocusable` and get **no file**: they have no interaction, and their drawing is already `surface::paint_*`. So a new scene is a file and a variant, never an arm in the router. **New gate:** `tests/album_ui_host.rs`, 10 legs, run inside `make album-seam-test` with its own floor | UI-1c | this PR |
| **UI-1d-b — the map flip — LANDED 2026-12-03** | the ROM consumes `ui::action_for` and `Ui`: one `match` on `panes.dispatch(…)` over the frame's edge and then its repeat (§2.2's order; a scene change from the edge drops the repeat), and the four hand-written blocks are gone; **the ISR posts masks** (`keys::Detected { frame, pressed, repeated }`) so a repeat reaches a pane (G13), and the `NowPlaying`/`Cursor` vocabulary is **deleted with its last consumer replaced** (§9's rule (iii), §10 C2); **one commit site per pass** — the pass's `present()`, with `focus: moves= printed= commits= max_cells=` and a `cells=` on every move row (F6); and the two re-scripted arms — `album-test` (23 edges, 7 repeats, 8 skips, 2 pause pairs, and 80 held-direction frames walking the ring) and `album-card-test`'s two `Select` edges become two `R` shoulders. **`Keys::reset_repeat` is not here**: §8.1's leg map puts F13's boot-boundary half in `BOOT`, because it is the boot edge that needs the reset. **What it landed as:** `album-seam-test` 68 legs (the map leg is `album_ui_host`'s; the seam keeps the posting and delivery contract), `album-test`/`album-card-test` green, `album-preview-check`/`album-layout-test`/`make check` green | UI-1d-a | this PR, before `CHROME-OBJ` |
| **`LIST` — the scene pane and the track list — LANDED 2026-12-05** *(was UI-2 / 2b PR-(6))* | the `SceneState` enum and `items`/`enter`/`leave`/`handle`, `list` with cursor, scroll, now-playing mark, enter/leave; **F3, F7, F12**, and F14's *target choice*. **What it landed as:** the bake emits a scene's `focus`/`enter`/`edge`/`cycle` into `layout::SCENES` (one declaration, read by the model); `SceneId::List` joins the cycle (`blank → art → list → title_card`, four implemented scenes); `List` holds `rows` (`ALBM1`), `cursor`, `scroll` under the declared `LIST_WINDOW` (8), a cold `first` entry and R5's remembered cursor across scene switches, and `A` returns `Command::Track(row)`; **the list draws itself** — `ui/scene/list.rs::paint` composes its window and asks the drawer's generic `surface::TextRow` for each row (480 cells) with `surface::Mark::Focus`/`Mark::Current` placed in the list's own columns, so no marker character, row count or cell arithmetic lives in `surface.rs` (the 2026-12-05 review's four points; §5.2's split); `ui::previous_target` is F12's one rule and the shell's `TrackPrev` uses it; the replay arm `replay-script-list` walks to the list, moves three rows (cold entry is the first row) and activates the short final track, and `make album-list-test` gates it. `album_ui_host` 14 → **21** legs (F3/F7/F12 + declared-field agreement + all four `enter` policies + the pane kind from `focus`; floor 18 → 21), `album_surface_host` 27 → **32** (the scene's window paint read through the scene, the marker-area/title-area split, a mark outside its window, the drawer's mark placement, the declared-window leg), the card arm's cycle script 2 → 3 `R` edges (`implemented=4`) | UI-1d; the list's geometry is already declared; UI-5's paint budget (landed) makes the window repaint schedulable | **landed** as its own PR (the former 2b PR-(6)), which already owns "scroll, cursor, now-playing mark" |
| **`BOOT` — the boot flow — LANDED 2026-12-07** *(was UI-3)* | `Boot::Unstarted` + `State::Idle`; the **`boot` scene** (five spans + prompt, `cycle = false`) is what is up; `Start` arms audio *and* enters the default scene; the leash condition (G16); `Keys::reset_repeat` on the boot edge (G14, F13's other half); the three AP-1 terms restated in the same PR, including the scene entry. **What it landed as:** the `boot` scene is the **first row of both variants' registries** — `cycle = false`, `focus = "none"`, and (B) `shares_image = "art"` — with its own six elements (`boot_title`/`boot_artist`/`boot_year`/`boot_counts`/`boot_art`/`boot_prompt`), so `surface::paint_boot` is `paint_card`'s body through a `CardSpans` parameter plus the prompt's declared box and `paint_card` stays the pure card painter; the bake refuses a registry whose first scene is in the `L`/`R` ring (`scene-boot-and-cycled`, now a fired refusal with three probe fixtures: boot in the ring, boot as the only scene, a start screen that claims a focus), so `SceneId::IMPLEMENTED` is five and `layout::SCENES` is five while **the ring stays four** — `SceneId::cycles()` reads the declared field, and a scene whose own key is `Start` cannot be entered and left only by `L`/`R`; `Transport::new()` begins `State::Idle` and `Transport::arm()` is the shell's single call after the prefill, the prime and the chain start; `Ui::at(Boot::Unstarted)` refuses every action but `Start` and **counts** the refusals itself, so the row cannot print a number the model did not produce; the prompt is placed at **C** — after `gate`, before the prefill — and `make album-test` refuses if the ledger order changes or if the player's own work (`total − wait`) exceeds **25,170,000 cycles — 1.5 s at 16.78 MHz** (measured 12,617,605 c); a held direction crosses the boundary as one edge and no burst (`Keys::reset_repeat` holds the burst off without inventing a release edge, and the same `Input` the prompt polled is the one the run installs, so the held key is in the first pass's mask while the cadence window opens at the arm); the prompt's `start` slot draws the **play triangle** — the field is `View::shows_play`, not `paused`, because the icon follows the action a press performs, and `State::Idle` is not `Paused`; every replay arm begins at the prompt — the gate arm scripts a held `Select` at frame 2 (refused, counted, the panes unmoved) and then the `Start` that arrives on frame 7 — and the `input:` row counts those two apart from the run's own 23 edges (`edges=25`). `album_ui_host` **21 → 22**, `album_seam_host` **68 → 70** (F13's held key, and the pre-boot transport that refuses every verb until its arm), `album_surface_host` **32 → 34** (the boot body and prompt against its declared boxes, and the icon both ways). **The shared picture is declared and drawn but not run**: no fixture album carries art, so F11's `shares_image` half is witnessed at the declaration and in the drawer, not in a ROM log — the same limitation ART-6 already records for the title card. **One consequence reaches outside these gates:** `make album-uli2-rom-test` builds the ULI2 *player* image with no `input-replay`, and a headless `input: HARDWARE (REG_KEYINPUT)` run cannot answer a prompt — after `BOOT` it stops at the prompt and never reaches a `feed:` row, which is the grep that row asserted. Its runtime half is re-targeted here rather than re-run: it asserts the prompt row in the zero state and that **no** `prefilled`/`feed:`/`verdict` line appears (placement C proved on a product artifact, and the only target that draws the boot screen at the ULI2 triple), while the playthrough claims belong to `make album-uli2-test`, green with `BOOT` in — exit 0 on both scripts, `underflows=0`, `coalesced=0 late=0`, producer frame 236,544 c = 902 permille. The memory half is unchanged (26,120 B of 32,768): the prompt paints through the EWRAM buffers W3.4a introduced and adds no statics. The unpressed playthrough is retired, not kept on a second arm — if one is ever wanted, it is AP-1's auto-start control, not a grep | UI-1d (focus); **U9a ruled: C**; **U15 ruled: its own scene** | its own PR (§5.2/§5.3 say so) |
| **UI-4 — the focus ring — LANDED 2026-12-04** | the **16×16 hollow ring** (ruled 2026-11-28): `obj_focus_entries`/`obj_focus_tiles`, the OAM placement — **centred on the item's cell at `(cell − 4)`, overhanging the band by 4 px into the title band (ruled acceptable 2026-12-03)** — and the caret's retirement (`focus_art_tiles` → 0). **The asset is already authored and tracked (2026-12-04, PR #227):** `assets/sprites/focus-ring.aseprite`, read through `include_aseprite!` by `src/focus_ring.rs`, with `make album-sprites-check` as its gate — so it authored no art, and its reviewer-facing witness is that audit's unpacking report plus the caller's inspection of the `ring-probe` ROM (§10 C19). **Its placement half is superseded (2026-12-07, §4.2 / §10 C21): with the item drawings at 16 × 16 the ring goes at the item box's own origin, not at `(cell − 4)`, and there is no overhang to accept.** The size, the one-entry/four-tile term and the caret's retirement stand; AP-7a's on-cart leg re-baselines with the icon set | AP-6's **declared** OBJ ceiling must exist: the source-side audit landed with PR #227 (`album-sprites-check`), but no `[variant.obj]` term and no `focus-indicator-over-budget` id does, and a declared sprite is still invisible to every BG-side refusal. **Not `CHROME-OBJ`**: the 2026-12-03 ruling drops the icons-as-sprites geometry, and one entry needs none of its shadow/DMA3 present | **landed** as its own PR, after UI-1d-b and independent of `CHROME-OBJ` (it was "inside" it until 2026-12-03; §10 C18): the ring is the indicator, `focus_art_tiles` is 0, and the caret and the probe are gone |
| **UI-5 — the paint budget — LANDED 2026-12-04** | §9.2's rule as its own PR: a pass carries a decode frame **or** a large scene paint, never both; a pending paint is forced within 20 video frames; and a paint never blocks the producer when the ring is below its prefill, where an entry is instead spread under the cell budget (*N* = 570 cells, `surface::PAINT_CELLS_PER_PASS`). **What it landed as:** the loop's `pushed` boolean, a resumable `ScenePaint` (two batches, `batch`/`offset`, rebuilt each pass) with `surface::Painted::apply_scene_range`, and a `paint:` line (`passes= pushes= video_frames= paint_passes= pushes_with_paint= max_cells= budget= wait_max= deadline= spread= forced= mixed_over=`). Its legs are **ACT-1…4**: `album-test` reads ACT-1/2/4 (gate arm: `mixed_over=0`, `wait_max=0`, duty **0.135** = 2,892 ÷ 21,430 — the gate script paints no scene, so its ACT-1/2 are the printed vacuous case and the card/paint arms are the real ones); `album-card-test` pins the healthy-ring whole-entry path (`max_cells=736`, `spread=0`, `wait_max=0`); **the new `make album-paint-test`** owns ACT-3 (`replay-script-act3`, one `R` after a skip: `spread=1`, `max_cells=570`, `wait_max=20`, `forced=2`, `underflows=0`) | UI-1d (it changes the `R` arm's scheduling) and **must land before `LIST`**: the list's window repaint (704 at AP-3b's mean-advance bound; 480 cell-addressed) is more than one pass may carry beside a frame. It does **not** depend on `CHROME-OBJ` | **landed** as its own PR, before `LIST` (§9.2, `ALBUM-PLAYER.md` §10.6) |

**The three rules the cut produced, stated so a later rung is not scoped the same way twice.**

*(i) A rung is landable green with the gates it does not change.* If landing a rung means editing three
other gates' inputs, those inputs — not the rung's feature — are its subject, and the rung is really two
changes wearing one title. UI-1c and UI-1d are the split this rule forces: the vocabulary moves with no
behaviour change (no script moves), and the behaviour changes only once the vocabulary is already home.

*(ii) A rung's acceptance legs must be witnessable by the ROM that rung builds.* The first re-cut put
F13 in UI-1, whose boot half needs `Boot::Unstarted` (`BOOT`), and F3 in UI-1 too, whose transfer half
needs a scene with items (`LIST`) — so two of its legs could only be witnessed against states that did not
exist yet. **When a leg needs a later state, the leg moves; the rung never absorbs the state to keep its
legs.**

*(iii) A vocabulary is deleted by the PR that replaces its last consumer, not by the PR that adds the
new feature.* `keys::Action` and `Cursor` are now UI-1c's — a rung whose whole content is "the same map
in a new home, with the old one gone". In the first re-cut they were UI-1's, alongside the dispatcher
that also redefined them, which is what made the diff unreviewable: a reader could not tell a rename
from a behaviour change.

**The leg map, since F1–F14 are now spread across four rungs** (each leg lands with the rung that can
witness it, per rule *ii*): **F1, F2, F4, F5** (movement, one-indicator), **F6** and **F13**'s delivery
half → **UI-1d**; **F5**'s shape half → **UI-1a** (landed: the caret is in the distinctness leg);
**F8** → **UI-0** (landed); **F3, F7, F9's remap witness, F12** → **`LIST`** (landed); **F14**'s
target choice → **`LIST`** and its paused application → **`PAUSED-SEEK`** (both landed); **F10, F11, F13**'s
boot-boundary half → **`BOOT`**. **F9** is every rung's own leg: it says the input path is not the audio
path, so it is the cheapest thing to re-run at each step rather than a claim one rung owns.

**The pane handoff and the scene pane are one step, and it is `LIST`**, because `SceneId::IMPLEMENTED`
is `art`, `title_card`, `blank` today and **all three have no items** — a scene pane built before the
list has nothing to hand the focus to, so its ROM legs would be unreachable and its host legs would be
the only witness. UI-1d's ROM leg is therefore the chrome ring alone (fully testable: wrap, one owner,
zero state, the indicator, the commit count), and F3/F7 are `LIST`'s.

**UI-4's home moved twice, and the second move is the caller's ruling (2026-12-03).** The 2026-11-28
placement put the ring inside `CHROME-OBJ` because the ring's asset and the chrome-as-OBJ path were one
change: an 8×8 BG icon cannot be centred in the 16 px band, so the icons had to become sprites too, and
a 16×16 ring centred on a BG icon would spill into the title band over variant B's bar. **The caller
ruled that spill acceptable** — only the highlighting of the item has to be right — which deletes the
icons-as-sprites requirement and therefore the dependency. So the ring is its own PR: an AP-6 term, the OAM
placement and the caret's retirement — **not** the text bitmap and preview snapshot this paragraph
used to name. **Superseded 2026-12-04 by the caller:** the asset is the tracked
`assets/sprites/focus-ring.aseprite`, authored ahead of UI-4 in PR #227 and read through
`include_aseprite!`; its reviewer-facing witness is `scripts/sprite_audit.py`'s unpacking report,
which reads the file, applies agb's own rules and prints the pixel grid — and the `preview` composite
cannot stand in for it, because it draws `Write`s into BG cells and a sprite is invisible to it. A
host OBJ compositor is §5.7's cost to pay when a viz needs one, not UI-4's (§10 C19). **Themed
2026-12-10 (#275):** the ring's pixels are now chrome palette roles, set by the spec's `[chrome_ring]`
and loaded with `CHROME_PALETTE`. `include_aseprite!` no longer reads the file
(`ALBUM-PLAYER.md` §11 note (5a)).
**`CHROME-OBJ` keeps its own reason**: the chrome's 54 entries — derived from the declared boxes, not
typed (§11's note (5) ruling 4) — want a range OAM shadow presented by DMA3 at VBlank, because a full
per-frame OAM commit is the cost AP-3c arm B
prices; one sprite on the ordinary object path does not. (One shadow, not a double buffer: note (5)
ruling 2, and the `obj: … deferred=` count is the witness that would ever change that.)

The ladder is therefore serial through UI-1d-b, and the two presentation items no longer compete for a
window: **UI-0 → UI-1a → UI-1b → UI-1c → UI-1d-a → UI-1d-b → UI-4 (landed) / `CHROME-OBJ` → UI-5
(landed) → `LIST` (landed) → `BOOT` (landed)**, with `PAUSED-SEEK` (landed 2026-12-10) independent of everything after
`UI-4`. `CHROME-OBJ` was the item **chosen next** (caller, 2026-12-07), and its module landed 2026-12-10; `CHROME-ART` was named the same
day and **scoped the same day** (C20; `ALBUM-PLAYER.md` §11 note (5a), "The `CHROME-ART` scope") — it
adds no per-frame cost at all, so it competes for no window and may land before, after or beside
`CHROME-OBJ` (its step 1, the palette, landed 2026-12-09; step 2 landed the same day, and step 3, which followed `CHROME-OBJ`'s
module, is unblocked); the whole ladder is priced on the **ULI2** arm, the default backend since W3.5
landed (2026-12-07), which is a pricing note, not a new rung.

**None of the four UI-1 rungs is the smallest *runtime* step any more — that title belonged to a rung
that could not be built.** UI-1a is a tile and a term; UI-1b is a drawing and a diff; UI-1c is a move;
UI-1d is the model. `LIST` is the first step whose behaviour generalises past one pane, and `BOOT` was
the only step that moves AP-1.

### 9.1 The finding UI-1b hit, and the measurement fix that cleared it *(2026-12-01)*

**UI-1b could not land because `album-card-test`'s `reaction` term went red by 704 cycles**:
`pass worst=2008064c` against `bound=2007360c` (0.035 %), `underflows=0`, `late=0`, every other term
green. The first published reading of it — "the margin has zero headroom against a commit halt" — was
**wrong**, and the correction matters more than the failure did.

**What the worst pass actually is.** A temporary probe timed each pass's three blocks — the producer
loop (`gen`), the frame slice + paint (`serve`), and every `commit` — and printed the worst of each. It
was run on this branch, on `10150a1` (the baseline), and on the baseline carrying the same probe:

| build | worst pass | its `gen` | its `serve` | scene pass? | worst **non**-scene pass |
|---|---|---|---|---|---|
| baseline `10150a1` | 1,944,576 c | 1,029,120 | 908,288 | **yes** | 1,211,392 c |
| UI-1b branch | 1,952,768 c | 1,029,120 | 917,504 | **yes** | 1,211,392 c |

Both runs have exactly **two** scene passes — the two `Select` card entries — and **the run's worst pass
is one of them in both builds**. Its price is the card entry: the region fill at AP-3b's measured
per-cell figure (480 cells × 917 c ≈ 440,160 c), the card's four text spans, and **one commit**
(measured 0–263,168 c over the run's 713 commits). The worst *steady* pass is 1,211,392 c — 40 % under
the bound.

**So the failure was structural and pre-existing.** `pass_bound_cycles` is
`producer max + one period + one vblank` — a **steady-state** model: one decode frame, one period of
flow control, one vblank of frame service. A scene entry is an **event** and the plan prices it as one
(L2/L3, §13), but the bound had no term for it. It ever fitted only because `period + vblank`
(854,336 c) happens to sit within a few per cent of a card entry's price: the baseline's headroom was
**62,784 c (3.1 %)**.

**Nothing about UI-1b caused it; the coincidence broke.** ~1 k c of extra per-pass work shifted the
phase between the pass cadence and the video latch, so the card pass inherited a slightly heavier
producer frame — the sum moved by 63,488 c. That a *two-cycle* `black_box` call in the caret's
early-return path moved the same run's worst pass by 41,472 c, in the opposite direction, is the
signature: the pass that fails is selected by queue phase, not by cost.

**The measurement fix, landed with UI-1b (same PR, its own commit).** `Input` now measures the pass
length in **two classes** and prints both:

- `input: pass worst=` — **every** pass, scene entries included. This is the wait a press can sit
  behind, so it stays conservative; it is the bound `take_latency` is gated against and the number the
  skip rows' `take→hand-off` bound is derived from.
- `input: steady pass worst=` — passes that painted **no** scene entry. This is the class
  `pass_bound_cycles` models, and it is the one the `reaction` term's cost leg gates.
- `input: event passes=<n> worst=` — printed, counted, and **not gated here**. The exclusion is stated
  in the log rather than applied silently, which is the difference between a bound with a named hole
  and a bound with a hidden one.

Result on the same run that failed: steady **1,211,392 c** against the unchanged bound
**2,007,360 c**, all-passes worst 1,957,888 c (7 frames) bounding a `take_latency` of 3 frames, two
event passes printed. **No bound was widened** — the number is the same one, applied to the class it
describes. The event class's own budget is §9.2's, and that is the honest shape of the hole this leaves
open today.

**Two facts the probe settled on the way, both worth keeping:**
- **It was never a halt.** `commit()` always waits for a vblank in agb (`display/mod.rs:314-317`) and
  skips the BIOS halt only when a vblank has been counted since the previous wait
  (`interrupt.rs:417-427`, i.e. ≥2 video frames between commits). Measured: **713 commits, 13 over
  100 k c, worst 263,168 c (0.94 vblank)**. §5.7's "do not commit to avoid halting" holds on *cadence*
  (3.3 % of passes), not absolutely — and the failing pass is a `Select` event, not a per-frame commit.
- **It was never the compute budget.** FLAC at 16,384 Hz decodes one 2,048-sample frame (2,097,152 c of
  audio) in a measured worst of 1,153,024 c — **55 % of real time**, with the 1,230 ms ring / 547 ms
  prefill absorbing the jitter and `underflows=0` across 10,491 periods.

### 9.2 The paint budget: a pass carries a decode frame **or** a paint, never both *(approved in principle 2026-12-01; **landed 2026-12-04 as UI-5**)*

§9.1 leaves one class unbounded by design: the event pass. This section is the rule that bounds it, and
it is **not** part of UI-1b — it changes the loop's scheduling, so it needs its own witness.

**The rule.** A main-loop pass may carry **one producer frame** or **one large scene paint**, not both.
`pending_scene` stays a one-slot latch; the frame slice paints only on a pass whose producer block
pushed nothing.

**Liveness: a deadline, not an optimisation.** A pending paint is **forced after 20 video frames**
(≈335 ms) whatever the producer is doing — **applied one pass early**: a pass cannot be preempted
mid-frame, so waiting for the first pass *at* 20 can paint at 21–24 and overshoot the bound by one
pass. The caller's ruling (2026-12-01) is what licenses that number: *visible lag is not important
for this project; only audible artifacts are.* Without a deadline the rule degenerates into "never
paint" whenever the transport is behind — a wedge that no existing leg would catch.

**Tie-break: audio wins, and the paint spreads instead of blocking.** The deadline must not be spent
by putting a ~2 M c no-decode pass on the *shallowest* ring — that is the one combination this whole
line of work exists to avoid (a `Select` pressed immediately after a skip, when the truncate has left
the ring at its 5-period re-prime). So: **when the ring is below the prefill depth, the entry is
spread across passes under the cell budget below; when it is not, the entry is painted whole on the
first idle pass.** The audio is never blocked by a paint; the paint is always bounded by cell count.

**The cell budget, derived rather than chosen.** A pass that also **pushes a producer frame** may
write at most *N* scene cells, where *N* is whatever keeps `N × 917 c` (AP-3b's measured per-cell
price) plus one commit inside the steady bound's headroom: `producer max + period + vblank − steady
pass worst ≈ 800 k c`, less the commit's measured worst 263,168 c, leaves ≈ 530 k c ⇒ **N ≈ 570
cells** for this variant (`surface::PAINT_CELLS_PER_PASS`).

**`N` is a per-pass budget, not a per-batch one, and that settles the one accounting question this
rule opened.** A scene entry is **two** `Writes` batches — the 480-cell region fill and up to 256
cells of content (a whole card measures `max_cells=736`; the art scene likewise) — and a pass counts
both. A pass that pushes **nothing** is not a mixed pass and is **not** held to `N`: it may paint the
whole entry, because its price is bounded by the full steady bound rather than by the producer's
share plus headroom. That is why "painted whole on the first idle pass" and "spread under *N* when
shallow" are both true and neither needs a third rule: the entry spreads only when it must share a
pass with a frame (the deadline) or when the ring is below prefill. The **list's** window repaint
(measured 480 cell-addressed writes; 704 at AP-3b's mean-advance bound) does not fit `N` beside a frame, so it can only be painted whole on a
pass that pushes nothing and is spread (`N` per pass) whenever it is forced or the ring is shallow —
which is why this rule has to exist before **`LIST`** rather than after it.

**What this is not: partial commits.** The question came up and the answer is no, for three reasons
that should stop it being re-proposed:

- **The API cannot do it.** agb 0.25 has no partial-map commit: `show()` marks a background dirty and
  `frame.commit()` copies the whole 2,048 B screenblock. The unit of commit is a whole map.
- **OBJ cannot carry this content.** A 128×128 cover is 256 tiles (8 KiB) as four 64×64 entries — it
  fits the 32 KiB pool arithmetically but spends the chrome's ~206-tile reservation's neighbourhood and
  halves to 512 tiles at 8bpp, and OBJ's scarce resource is the per-line entry budget, not VRAM. The
  list and every text scene **cannot** be OBJ at all. And OBJ would not make the *fill* cheaper anyway:
  the tiles still have to be written; what OBJ buys is the **presentation** (a shadow DMA'd in VBlank,
  AP-3c: 2,026 c per present), not the paint.
- **Slicing trades pass length for wall time, not for work.** N slices are N commits, each copying a
  whole map, and consecutive commits are <2 video frames apart — so most of them **halt** for a
  vblank. Slicing is therefore a *pass-length* tool, to be spaced ≥2 video frames apart, and it must
  never be mistaken for a throughput win.

**The invariant to state, the way "one commit per pass" is stated:** *a pass carries a decode frame or
a large paint, not both; a pending paint is forced within 20 video frames; a paint never blocks the
producer when the ring is below the prefill depth.* It belongs beside §4.2's commit invariant because
it is the same kind of rule — a bound on what one pass may do.

**Legs it owes — all four landed 2026-12-04, and each is read from the `paint:` line rather than a
screenshot:**
- **ACT-1 · no mixed pass.** No pass writes more than *N* scene cells *and* pushes a producer frame —
  the line's `mixed_over=`, gated at 0 in `album-test`, `album-card-test` and `album-paint-test`. It
  is structurally 0: a pushed pass's budget is clamped to `N`, and the counter is printed so a
  regression that removed the clamp is visible.
- **ACT-2 · the deadline.** `wait_max=` is the largest wait a pending paint's *first* pass saw, and
  `deadline=20` is printed beside it; gated `≤ 20` in all three arms. Measured: **0** on the
  card's healthy ring, **20** on the shallow-ring ACT-3 arm (a pass cannot be preempted mid-frame, so
  the first pass at or after frame 20 is the one that forces).
- **ACT-3 · the shallow-ring press.** `Select` **immediately after a skip**, asserting `underflows=0`
  and the entry's spread. `replay-script-act3` inserts one `R` edge at frame 248, a few frames after
  the first skip's hand-off while the ring is still below `PREFILL_SAMPLES`; `make album-paint-test`
  reads `spread=1` and `underflows=0` from the run (measured: `spread=1 forced=2 max_cells=570
  wait_max=20 mixed_over=0`).
- **ACT-4 · the premise.** The producer's idle duty cycle is printed as `pushes=` ÷ `video_frames=`, because
  the deferral's whole value rests on idle passes being the common case. Measured on the gate arm:
  **2,892 pushes / 21,430 video frames = 0.135**, matching the ≈0.13 this section predicted.
  Note the earlier pass *counts* in this investigation are not trustworthy for this (the probe's own
  clock reads changed pass lengths by 3×); the push/frame counters are.

**Where the counters live, and why.** In the ROM's loop (`album_play_main.rs`), not a library: they are
this loop's own actions (a pass, a push, a pass's `pushed` and `cells`), and a host twin cannot witness
what a real transport does to them. `album-test` reads ACT-1/2/4 from the gate arm, `album-card-test`
pins the healthy-ring whole-entry path (`max_cells=736`, `spread=0`, `wait_max=0`), and
`album-paint-test` owns ACT-3.

**Home and order.** Its own PR — **UI-5** — landed 2026-12-04, after **UI-1d** and **before `LIST`**,
whose list is the first scene whose paint exceeds one pass. It does not depend on **`CHROME-OBJ`**'s
chrome-as-OBJ path. `ALBUM-PLAYER.md` §10.6 is the budget half of this rule; §5.7 is why the
partial-commit route is closed.

### 9.3 The progress bar's cadence: at most once per displayed second *(constraint recorded 2026-12-08; implemented 2026-12-08, as `CHROME-OBJ`'s first commit)*

**This is a constraint on the bar for whoever changes it next — `CHROME-OBJ` first.** **It is
implemented now**, as that PR's first commit: the derivation is `BarCell::from_displayed_second`
(`src/surface.rs`), its one publishing call site is `refresh_surface`, and the witnesses are the ROM's
`bar:` row, the surface legs, and `make album-short-test` — all named below. It is not part of the
album-generator work (`ALBUM-PLAYER.md` §9.2's RB items); a generated album only exposed it.

**Where it lands (ruled by the caller, 2026-12-08): inside `CHROME-OBJ`, not as a separate PR, and
as that PR's first commit.** The cap has no dependency on the presentation change — it is one
derivation at the call site, and the OBJ reservation is untouched by it, because entries are
allocated per declared box however often a cell changes — so it costs that PR a term, not a
redesign. The reason for not splitting it is the caller's and it is stated plainly: progress on
the presentation work outweighs a separable record, and the one real cost is accepted with it — a
fix for a live defect stays invisible on `main` until the presentation change lands. Inside the PR
the cap goes first for exactly one reason — if the short-track fixture below comes back red, "the
cap or the new primitive?" should be a bisect rather than a rebuild. Recorded with the ladder in
`ALBUM-PLAYER.md` §11's note (5), ruling 6(b).

**What was found (2026-12-08, on `main` at `a46f1b6`).** A generated album with very short tracks
(`thirty-two`: 32 tracks, two of them 10 ms and 0.25 s) ended `FAILED LEDGER`. The only false
ledger term was `underflows` (periods where the ring was empty while the visit still had audio to
decode), with every sample eventually played. Bisected headlessly (`replay-script-a`, ULI2 product
triple, `product-start`):

| track | underflows | bar cells per audio period | verdict |
|---|---|---|---|
| 0.25 s | 4–5 | 5.0 (one change per pass, since a pass commits at most once) | FAILED |
| 0.5 s | 12 | 2.5 | FAILED |
| 1 s | 23 | 1.25 | FAILED |
| 2 s | 5 | 0.63 | FAILED |
| 3 s | 0 | 0.42 | PASSED |
| 1 s, **bar frozen** (probe) | **0** | 0 (`commits` 554 → 32, the clock's alone) | **PASSED** |

Content, position, track count and title length were ruled out by controls. Every underflow fell
inside the short track, in a 3-periods-served / 2-starved rhythm: the producer was running at about
60 % of real time.

**The mechanism.** The bar's resolution is per *track* (`BAR_CELLS` = 80 cells across any track), so
its change rate is `80 / track length`: one change per 3 s on a 4-minute track, but one per period
or faster on a short one. Today each change is a BG2 map write. That means one `present()` per pass,
and `refresh_surface`'s §5.7 exception: a VBlank halt of up to one video period (280,896 c). That
halt is longer than one audio period (262,144 c), on an arm whose producer frame already uses about
90 % of a period. The exception's own premise was "clock 1 Hz, title/bar on events". A short track
makes the bar a per-frame chrome, which that exception explicitly does not cover. The non-monotonic
counts follow: below ~1 s the deficit lasts the whole (short) track; by 2 s the rate is under one
change per period and the deficit is small; at 3 s the slack absorbs it.

**The constraint, for the bar going forward:**

1. **The bar moves at most once per displayed second of playback** (1 Hz), whatever the track's
   length. There is no visual reason to move it faster. The rate must not scale with
   `1 / track length`.
2. **A bar move rides the clock's tick.** It lands on a pass where the clock's displayed second
   changes, a visit restarts, or the track changes, so the bar never adds a present of its own. Paused
   means no moves, because the position does not advance. **And the intent this clause serves, stated
   where it belongs: the bar is a *position* display — it follows the song and stands full at the end of
   its track.** The cap is a ceiling on its rate, never a substitute for that. A bar that moves once
   every four frames and never fills is the same defect in a different costume, and `moves=` alone cannot
   tell the two apart — which is why the `bar:` row carries `fills=`/`ends_short=` next to
   `max_per_second=` (see the witnesses).
3. **This holds on the OBJ path too.** `CHROME-OBJ` removes the main-loop halt (VBlank DMA from a range
   shadow), which removes this failure's *cost*, but not the reason for the cap. An OBJ write still
   costs a present (~226 c per entry, §13 AP-6), and a write whose shadow's DMA is in flight defers a
   vblank (`obj: … deferred=`). A bar that is per-frame on short tracks would make that counter
   track-length-dependent.
4. **Consequence, accepted with the cap:** a track shorter than one second shows an empty bar for its
   whole visit. Its clock reads `0:00` for the same reason.

**What the cap is, as implemented**: one derivation at one call site. `refresh_surface` published
`BarCell::from_samples(paint.last, track.recip)`; it publishes
`BarCell::from_displayed_second(paint.last, track.total_samples, track.recip)`, which floors the position
at the second it has reached and asks the existing conversion what cell **that** is. The second's width is
`geometry::RATE_HZ` (`clock_profiles::ACTIVE`) — the same constant the clock's own digits are derived
from, in the same file (`surface.rs:1424`) — so the quantisation is in the units the printed seconds are
in, and at the declared geometry a bar's second *is* its cell width: the cell boundary and the digit
boundary are one event. That is an observation about this geometry, not a knob. The track's *duration*
still comes from the baked reciprocal, which is why the bar stays exact at its boundaries (§6). **No mechanism, no new state, and `paint.last` / `paint.visit` keep the exact monotonicity the
§4.4/§4.5 ledgers assert.** A track's end is not quantised: the call passes the true end cell whenever
the position has reached `total`, so the bar stands full at its end rather than up to a second short —
and "a track with a second in it ends full" is a *claim*, while "a track with no second in it shows
nothing" is clause 4.

**Witnesses the change must carry** → **witnesses, and where they are.** The host legs are in
`tests/album_surface_host.rs` (**37**, the floor `make album-layout-test` enforces); the ROM fixture is
`examples/album_player/album_short.toml`, baked by `make album-short-bake` and run by
**`make album-short-test`** — the name that was owed is taken, and it joins the gate set with the cap
rather than after `CHROME-OBJ`, because the short-track stress is something the presentation PR needs
anyway.

- **Host** (`tests/album_surface_host.rs`, one 512-sample period per frame, on the per-track lengths the
  fixture declares — the same table the target plays):
  `the_published_bar_cell_follows_the_song_and_is_full_at_the_end_of_its_track` asserts the published cell
  is non-decreasing inside a visit, reaches its end-of-grid at the end of any visit with seconds in it,
  stays at zero for a sub-second visit (clause 4), and never runs ahead of its own position's displayed
  second; `the_published_bar_cell_moves_at_most_once_per_displayed_second` adds clause 1's ceiling and
  that every move coincides with a digit boundary. A cap that froze the bar fails the first leg, which is
  the failure mode this section warns about. `the_uncapped_cell_is_what_the_cap_exists_to_stop` is the
  control that stops the cap leg being satisfied by a bar that simply never moves: the same positions
  through `BarCell::from_samples` on §9.3's worst row (a 250 ms clip, advanced one mixer period at a
  time, which is what the seam actually hands the display) still change cell **five times per audio
  period**, while the capped path changes it **zero** times across the whole visit. That gap is the
  finding, and it is why the control stays — asserting a capped number in a drawing leg would hide it.
- **ROM** (`make album-short-test`): six tracks — 3 s, 2 s, 1 s, 500 ms, 250 ms, 10 ms — cut from the
  same tracked 96 kHz master `album.toml` names, played straight through at the ULI2 product triple
  through `replay-script-a`, which since `BOOT` presses `Start` and nothing else. It asserts
  `underflows=0`, `coalesced=0 late=0`, `traversal: visits=6`, `end=ALBUM_END`, `verdict PASSED`, and
  the `bar:` row the ROM now prints — `bar: moves= max_per_second= fills= ends_short= final_cell=`; the
  target asserts four of those terms and reports the fifth:
  - `fills=3` — the fixture has exactly three visits of a track with a second in them **that reach an end
    the run can see**, so three is the fixture's own count and one is a claim;
  - `ends_short=0` — none of them ended with the bar short of its end cell;
  - `max_per_second≤1` and `moves=3` — 2 from the 3 s track, 1 from the 2 s track, 0 from the 1 s track
    (its one cell *is* its end claim), none from the three sub-second tracks, whose clock reads `0:00`;
  - `final_cell=` is **informational**: the last cell the screen was asked to draw. Here it is 0, which is
    clause 4 on a 10 ms closer. The completion claim is the pair above.

  Measured: `bar: moves=3 max_per_second=1 fills=3 ends_short=0`, `underflows=0`, `verdict PASSED`,
  `visits=6`. The same row on the product album reads `moves=167 max_per_second=1 fills=2 ends_short=0`,
  and `album_uli2.toml`'s gate and card scripts `moves=50 max_per_second=1 fills=2 ends_short=0` — every
  one `[PASS]`, and the producer frame unchanged (235,520–236,544 c of 262,144). Those long-album rows
  are not the cap's proof: past `bar_cells` seconds a cell is already wider than a second, so the cap is
  near-inert there. They are the witness that it does not *break* a real album.
- **The same-build A/B, which is the part that says this fixed anything.** The one call site in
  `refresh_surface` swapped back to `BarCell::from_samples` — same branch, same ROM, same fixture,
  nothing else changed — and `make album-short-test` run again (on `main` past ALVZ1, 2026-12-08):

  | the call site | the `bar:` row | the feed row | the verdict |
  |---|---|---|---|
  | uncapped (`from_samples`) | `moves=244 max_per_second=55 [FAIL]` | `underflows=35`, `handler_entries=497` | `FAILED LEDGER`, `underflows` the only false term |
  | capped (this PR) | `moves=3 max_per_second=1 [PASS]` | `underflows=0`, `handler_entries=462` | `PASSED` |

  Three things about those rows are worth keeping together. The uncapped bar was **not wrong** —
  `fills=3 ends_short=0` there too; it filled every track it should have, at a rate no producer loop
  can pay, which is why `max_per_second` is the asserted term and completion alone is never the claim.
  The 35 lost periods are the whole difference in the ISR's entry count (462 + 35 = 497), so nothing
  else in the run changed. And the mechanism is now a fact rather than an inference: `present()` is
  reached only when `refresh_surface` returns a non-zero cell count (the `!= 0` test at both of the
  loop's paint sites), so a bar cell that moves every pass makes **every pass dirty**, and a dirty
  pass pays the VBlank wait.

  What the cap fixes, precisely: it removes the bar as a source of dirty passes, on the BG path that
  is still shipping. It does not remove the cost of a pass that legitimately is dirty — so a chrome
  element that genuinely wants 60 Hz (a badge, a viz, a scrolling list) puts this failure right back,
  and that is `CHROME-OBJ`'s to remove.
- **The drawing leg stays a drawing leg.** `the_bar_fills_left_to_right_and_stops_at_its_box` walks every
  fill position (`0..=BAR_CELLS`) at `elapsed = 0` and asserts which column and which fill tile each one
  produces — §6's cell→pixel mapping and "never a partial tile". It is not a
  rate leg, and rewriting it to carry one would be the same category error: a cell mapping contains no
  clock, so it cannot be where a cadence is shown. Rate and drawing are two legs on purpose.

**One finding, and it is not this constraint's.** The fixture's first run closed on a 2 s track and
printed `final_cell=40`: an album's **closing** track never publishes its end position. The display
follows what has been handed to the DMA and the drain ends when the ring empties, so an album's last
painted frame is short of its end while its audio is complete — `position:` read `65536/65536` with
`regressions=0` at that same moment, and the product album's row ends at `final_cell=77` for the same
reason. Every **non-final** visit does publish its end, and it arrives twice (the position clamps at
`total` across the hand-off), which is why `BarLedger` claims an end once per visit and why the fixture
orders its ≥ 1 s tracks away from its end. This is a display-terminates-with-the-ring gap, not a bar that
refused to fill, and it is outside §9.3: a final frame is a *present*, so it belongs to §5.7's
presentation path — `CHROME-OBJ` is where that is decided. Named here so nobody reads `final_cell=` as a
completion claim.

**A second candidate, not measured: the title on a track change.** The same test as the bar's (does
the element change at a rate set by the album's content, rather than by a person or the clock?)
names exactly one other chrome path. The title redraws once per track change, so a run of
consecutive very short tracks (say a dozen 10 ms tracks, one period each) would redraw it once per
period. That is the bar's failure in a different element. **Untested:** the one measurement taken was
a single 10 ms track between ordinary ones, which added no underflows. If a fixture of consecutive
tiny tracks shows it, the analogous rule is to draw a new title only once its visit has played for a
minimum time, so a track that flashes past does not cost a redraw. The same short-track ROM fixture
above should include such a run, which makes it this candidate's witness too. **Not candidates:**
- the clock: already whole seconds, and the tick the bar rides;
- held-button actions (list scroll, focus moves, a held `next`): bounded by `REPEAT_INTERVAL_FRAMES`,
  not by content. They are still to be measured against the interaction failures reported by hand
  on 2026-12-08, with the R13 replay scripts;
- scene entries and the state word: event-driven, and already under §9.2's paint budget.

**Home and order.** Landed with **`CHROME-OBJ`**, as its first commit — the ruling the caller made on
2026-12-08 ("inside, not a separate PR; the cap first for the bisect") is what the branch follows, and
the split-PR option this paragraph used to offer is closed. It is one derivation in
`surface::BarCell::from_displayed_second`, called from `refresh_surface`; it is *not* a rule in
`surface::Surface::update` (where §5.2's clock cadence lives) and not a throttle in the loop: the bar's
cell stops changing on the same tick the clock's digits do, which is the whole mechanism.

## 10. What this supersedes, and what it leaves alone

| # | passage | disposition |
|---|---|---|
| **C1** | §16: *"no widget tree, no runtime layout engine, **no focus model**, no stacking order anyone can change"* | **Amended, not deleted.** This spec's model is a declared, finite item table and one index per pane — no widget tree, no runtime layout, no reorderable stacking. The non-goal's *subject* (a general GUI toolkit) stands; the literal words "no focus model" are replaced with "no focus model beyond the declared item table (ALBUM-UI.md)". §16 is amended in the same commit that adds this file |
| **C2** | §5.3's control-map table (Start `\|` A, Right `\|` R, Left `\|` L, Down=restart, Up=none, Select=cycle, B reserved) | **Superseded for behaviour** by §2.1. The table is kept as the record of Phase 1's map, with a dated pointer here; the BIOS chord and the `WAITCNT` hold survive unchanged |
| **C3** | `keys.rs:156-175` (2026-11-18): "the D-pad navigates those screens … Right stops meaning next track … that layer belongs above this module" | **Confirmed and implemented.** This spec is that layer's contract; `keys.rs`'s `Action`/`Cursor` **moved up to `ui.rs` in UI-1c (2026-12-01)**, as declared tables (`NOW_PLAYING`, `CURSOR`) — the panes that read them are UI-1d's |
| **C4** | §5.2's scene table and §11/Q20: *"a scene is one rectangle and one function"* | **Amended**: one rectangle, one draw call, one handler, one state cell. The *rectangle* rule is untouched; "one function" was a statement about 2a's stateless scenes |
| **C5** | Q20 (ii): "the runtime scene-cycle order `Select` walks" | **Superseded on the button** (L/R), **kept on the order** (the declared registry order, filtered to the implemented set) |
| **C6** | Q20 (iii) / §5.3's 2026-11-25 answer: the card drops the prompt because audio auto-starts | **Reopened by §7, and U9 has since ruled** (approved in principle, placement C). What is *not* settled is the mid-album half: see **C16** and **U15** — the prompt is a boot-state element or it is a lie on the cycle path |
| **C7** | A11: "scroll + cursor + now-playing marker" | **Confirmed**, and its interaction half is now §3's contract: the cursor is the scene's, the pane handoff is the shell's |
| **C8** | §5.2's boot-flow diagram (`title_card → Start → default scene → Select → next scene`) | The **scene cycle's button** changes to L/R; the diagram is otherwise the target of §7 |
| **C9** | §5.3's "the two 'do the obvious thing' buttons are deliberately equivalent" | **Withdrawn** (no aliases, §2.4). `A` is contextual; `Start` is global |
| **C10** | §5.3's "Deliberately absent: anything requiring two buttons within a time window" | **Confirmed and extended** to navigation (§2.3) |
| **C11** | §5.1's OBJ line: "OBJ `\|` cursor, …" | **Confirmed** and given a budget question (§4.2, §6): a cursor sprite is legal, its OBJ entries must be declared |
| **C12** | AP-1: "audio begins within 1.5 s of boot", unpressed | **Approved in principle to change (2026-11-27):** §7's flip splits it into three terms — prompt-visible, `Start`→first sample, and the unpressed arm kept as a control — **in the same PR that lands the flip**. Until that PR the row stands exactly as written, and no gate may quietly re-point it at a ROM that waits for a press |
| **C13** | §5.3's `[[variant.control]]` key = button identity | **Decided (UI-0):** `[[variant.item]]` carries the identity, the verb and the slot; `control` is retired with `select`/`down` (`U17`). G3 records what the old key could not express |
| **C14** | The `state-word` debug feature and its nine cells | **Untouched, and it stays that way (ruled 2026-11-28, U12).** The strip is debug chrome for v1: no affordance legend and no focused-item name, so it buys nothing the caret does not already say. Nothing in this spec reads it. **What the thing actually is, because this row assumed it was known (asked 2026-12-07):** `state-word` is a crate *feature* that prints the transport state as a word — `IDLE`, `PLAYING`, `PAUSED`, `BUFFER`, … (`album_play_main.rs`'s `transport_word`) — into the declared `keylabels` box: chrome columns 12–20, both rows, **72 × 16 px = nine cells**. It is in `default` today so the gates, the boot composite and `album-preview` still witness it; with it off the ROM draws nothing there and those nine cells keep the band fill. **The ruling in one line:** it is *diagnostics* — so no interaction rule, journey leg or acceptance claim may depend on it, and the product's state signal stays the `start` slot's play/pause drawing. **What the ruling does not say:** that the feature is removed. Flipping it out of `default` is its own future ruling, owed because the word is today the only channel that names `BUFFER`/`SKIP` (§5.6's readability rule) — and it is also why `BADGE` has no declared slot while that box exists (ALBUM-PLAYER.md §5.3, §11's note (5a)) |
| **C15** | §5.3's "**Down** = restart the current track … replaces the usual 'press Left twice quickly' chord on purpose (§4.4)", `keys.rs`'s "nothing is time-dependent", **and §4.4's own paragraph**: *"the control map uses no time-dependent chord — 'previous track if within 3 s of the start' is exactly the rule that would need the ledger, so it is replaced by a dedicated restart button"* | **Superseded in part (2026-11-27), with the reconciliation corrected 2026-11-28.** Restart is folded into `previous` as a **position-dependent** rule (§4.5). Two objections were in play and the first draft answered only the second: §5.3 refuses a *press-timing window* (this rule has none — one press, one decision), but **§4.4 refuses this exact rule** on the ground that it needs the **audible-position ledger** §4.4 declines to build. The rule does not need that ledger — it reads `paint.visit`, the same track-local position the clock and bar already display — but that is a narrower argument than "not the banned pattern", and **the reversal is a product ruling by the caller (U14), not a re-reading of §4.4**. §4.4's paragraph is annotated in place (2026-11-28) so no live contradiction remains on disk |
| **C16** | Q20(iii)'s "the card is in the cycle and **drops the prompt**", and §7.2's boot screen | **RESOLVED 2026-11-28 (U15): the card keeps no prompt, and the boot screen is its own scene.** Q20(iii)'s answer is untouched rather than reopened, and §7 gets a prompt by putting it where no cycle can reach it: `boot` is declared with `cycle = false`, so `L`/`R` cannot land on a `PRESS START` over a playing album. The fifth-span alternative — a prompt on the card, painted only while unstarted — is refused because it buys the same screen by *adding a condition* to the one paint function that has no state at all, and by giving every card snapshot two states |
| **C17** | §4.4's no-seek invariant for `Paused` ("the ring's head is the sample the freeze stopped on"), and the pause ledger's head-equality refusal | **Untouched for the ordinary resume; the one place it could move is U14's paused half.** The deferred-target option (recommended) keeps it exactly as written — the ring is replaced at the *resume*, which is the one moment a re-prime is sanctioned. The retarget-while-frozen option would amend it, and that is the price that makes it the second choice |
| **C18** | §4.2's *"one geometric consequence, and it is why the ring lands with PR-(5) rather than before it"* (the icon-at-band+4 / chrome-as-OBJ plan), U19's "author it in PR-(5)", and §9's UI-4 row and home paragraph | **Superseded 2026-12-03 by the caller.** The indicator may cross the chrome band's boundary; only the highlighting of the item matters. The ring is centred on the **BG** icon's cell (`cell − 4`, a 4 px overhang into the title band) and the icons stay BG tiles, so UI-4 is its own PR and no longer waits on PR-(5). Unchanged: the 16×16 size, one OAM entry / four tiles, `focus_art_tiles` → 0, AP-6's ceiling, and the caret's retirement in the same PR (R6) |
| **C19** | §9's UI-4 row and home paragraph: *"the ring's asset is authored — a 16-row 1bpp bitmap table beside `chrome.rs`'s `TILES`"*, and *"its reviewer-facing half a distinctness/shape leg like `chrome.rs`'s, an AP-6 term, and a preview snapshot"* | **Superseded 2026-12-04 by the caller.** The asset landed ahead of UI-4 as a tracked `.aseprite` read by `include_aseprite!` (PR #227), so there is no 1bpp table to author; and both the host shape leg and the preview snapshot need the sprite in a host build, which the ARM-only `agb` dependency makes impossible — `preview.rs` composites `Write`s into BG cells and never sees an OBJ. **Ruled: `scripts/sprite_audit.py`'s unpacking report is UI-4's reviewer-facing witness**, with the caller's inspection of the `ring-probe` ROM as the human leg. Unchanged: the 16×16 size, one OAM entry / four tiles, `focus_art_tiles` → 0, AP-6's declared ceiling, and the caret's retirement (R6) |

| **C20** | §9's `CHROME-OBJ` row and `ALBUM-PLAYER.md` §5.7 with §11's note (5), read together, made the chrome's *presentation* plan sound like the chrome's *art* plan — so "can the chrome background use sprite art?" (asked 2026-12-07) had no answer anywhere | **Two axes, recorded separately.** `CHROME-OBJ` is a presentation path for the chrome's **hot** set (the clock digits, the bar columns, the item cells, the title on a track change — the 54 entries / 201 tiles the variant's declared boxes **derive** (§11's note (5) ruling 4 landed: that reservation is arithmetic now, and an album that exceeds it is a bake refusal)), and §5.7 already rules the band fills stay BG: a layer written once per boot by `paint_static` has nothing for an OAM shadow to offer, and moving it would put 60-odd entries into every present — which costs what a present *shows*, not what it changed (agb's `OamFrame::commit` copies `object_count × 4` words and disables the rest of the 128; the measured coefficient is ~226 c per entry, §13 AP-6). A sprite backdrop **would** fit the declared pools (a 240×16 band is eight `32×16` entries — `64×16` is not one of the GBA's twelve object shapes — or sixty `8×8` ones, against 128 entries / 1,024 tiles) — that is not the reason not to; the reason is that it spends what `VIZ` needs (AP-6's per-viz OBJ audit is still owed) to change pixels that never change, at ≈ 5 % of a period per present on an arm already at 93.3 % of one. The art work is therefore named **`CHROME-ART`** (row in §9.1's remaining table), **scoped on 2026-12-07**, and its facts and prices — 51 free BG slots at the product variant, the 1 bpp 8×8 authoring format, the sprite arithmetic, the 16×16-icon ↔ 24×24-ring coupling, the `keylabels` box that is band fill with `state-word` off — are written once, in `ALBUM-PLAYER.md` §11's note (5a) |
| **C21** | §4.2's placement rule as it landed (§9's UI-4 row: *"centred on the item's cell at `(cell − 4)`, overhanging the band by 4 px into the title band (ruled acceptable 2026-12-03)"*), U19's *"the ring is centred on the icon's cell and overhangs by 4 px"*, and `ALBUM-PLAYER.md` §11's note (5a): *"Enlarging the icons therefore means a 24 × 24 ring (nine OBJ tiles, `obj_focus_*` moves) or a different way to show focus"* | **Ruled 2026-12-07 by the caller, with one factual correction.** The item drawings are **16 × 16** (`previous` / `play` / `pause` / `next`, authored as tracked `.aseprite` sources in `assets/sprites/`), and the ring **coincides with the item box exactly** — transparent centre over the drawing, no offset — so `focus_sprite_xy` becomes the box's origin and the 4 px offset, with the 2026-12-03 ruling that accepted its overhang, is gone. **The 24 × 24 ring is not hardware:** agb 0.25.0's `Size` is 8/16/32/64 plus the rectangular variants, and the next enclosing square (32 × 32, sixteen tiles) cannot be centred on a band that is flush with the bottom of the screen — so the choice (5a) framed as "bigger ring or a different indicator" has a third answer, and it costs nothing. Unchanged: the 16 px size, one OAM entry / four tiles, `focus_art_tiles` → 0, the icons as BG tiles, AP-6's ceiling, the caret's retirement. Consequences in one place: §4.2's four new paragraphs and `ALBUM-PLAYER.md` §11's (5a) priced bullets + `CHROME-ART-3` |
| **C22** | The clause §5.7 carried before the 2026-12-08 rewrite — "the freed foreground BG is exactly the layer 2b's list text needs over the scene art", with the same wording in that section's phase row. **That passage is gone** (§5.7 and §11 were rewritten that day), so the quote is kept as what was superseded; the live text is §11's note (5), ruling 5. Read against how `LIST` actually landed | **The claim is overtaken; the layer is not deleted** (2026-12-08). `LIST` draws its rows through `surface::Painted::apply_scene_range`, on the **scene** layer, so no third text layer was ever needed — and the follow-up question, "then may we delete BG2?", is answered **no** for one named reason: AP-6's row requires each viz "alone **and paired with art**", art sits on the scene layer, and §5.7 decides BG-versus-OBJ *per viz*, so a BG-shaped viz over a cover needs a second region layer, and once `CHROME-OBJ` vacates it this is the only free one. Keeping it costs one of the four 2 KiB map blocks and one page fill at boot: a clean map is never copied, so the per-frame cost is **zero**. Deleting it would change DISPCNT (agb derives the enable mask from the backgrounds *shown*), the `no-page-fill` A/B arm, Quick-Boot's page-fill legs, `preview.rs`'s three-layer model, and the number of backgrounds AP-3b's L4 and AP-3c's arm D measure. Ruled: allocated, page-filled, shown in every frame, drawing nothing, reserved for a scene-region overlay and for nothing else — no v1 arm may write chrome cells into it. **Confirmed by the caller on 2026-12-08, both halves**: this layer stays, and the item cells go with the chrome's OBJ hot set (so it draws nothing). Full text: `ALBUM-PLAYER.md` §11's note (5), ruling 5 |

**Left alone deliberately:** every geometry constant, every pool term, every face, the audio path, the
transport's own contracts (fade/truncate/re-prime), the BIOS chord, the `WAITCNT` hold, and AP-1's
measurement until §7's own PR.

---

## 11. Open questions (numbered for the plan's register)

| # | question | recommendation, and why |
|---|---|---|
| **U1** | — | **Answered 2026-11-27 (the caller).** *No indicator at first*: the **zero state** (R8) — nothing owns the focus until the first D-pad press, which gives it to the **chrome on its first item** (`previous`). A scene can never be the first pane to take focus |
| **U2** | — | **Answered 2026-11-27 (the caller).** "Wrapping is a principle, but individual scenes are responsible for their own behaviour": the chrome is a ring (R2), its vertical axis is the pane transfer (R3), and a scene declares its own `edge` (R4) — **the list uses `exit_to_chrome`**, which is the journey, and `wrap` stays legal for a scene that wants it |
| **U3** | — | **Answered 2026-11-27 (the caller): remembered cursor wins.** R5/§1.6: a re-entry restores the scene's cursor; `enter` is what a **cold** entry uses. **Amended 2026-12-05 (the caller): a cold entry is the `first` row.** The list declared `now_playing` until that ruling; the now-playing row is the `*` mark, and starting the cursor there on a first entry was an unexplained second cursor ("there is no intelligible reason to focus the second element"). `first` is now the declared policy, and `now_playing` remains a legal policy for a scene that wants it |
| **U4** | — | **Answered 2026-11-27 (the caller): retire the slot, the drawing and the action**, and roll restarting into `previous` (§4.5). Drawn set = focusable set = ring = three items; chrome term 10 → 9, B's pool sum 463 → 462. This is the CD-player model: the player assumes the last "track" was a mis-press |
| **U14** | The `previous` rule's two parameters: the dwell threshold, and what a transport item does while **paused** | **Answered 2026-11-28 (the caller): threshold 2 s, paused behaviour = defer.** 2 s (32,768 samples) is the upper end of "one or two seconds", so a deliberate press just after the start does not fight the rule. While paused the press moves the **painted** track to the target at `0:00` and the **resume** applies the audio — no frozen re-target, no amendment to §4.4's no-seek invariant, one `Option` and one branch (§4.5). It folds into U16, which is the same mechanism for every transport item |
| **U5** | What does `Select` become? | **Unbound and reserved for v1** (recorded, not merely unimplemented), because an unbound button is a promise and a bound one is a decision. Candidates for later: a settings/menu entrance (currently a §16 non-goal) or "toggle the now-playing pane". **The caller, 2026-12-07: there are no plans for `Select` in the short term.** So the reservation is a reservation, not a plan: nothing in the remaining ladder may take the button, and **no open work item waits on it** — if it is ever wanted it is a new ruling in this table, not a gap to fill. **New ruling, the caller, 2026-12-09: `Select` toggles the scrolling backdrop** (`ALBUM-PLAYER.md` §8.1 R3) in an album that names one: one press hides the picture and leaves the region one solid colour (the chrome palette's `chrome_light`, the region's themed backing), the next brings it back where it was hidden and it scrolls again from there; while hidden it stands still (ruled the same day). It is global, the last row of the map (so it never outranks another press), refused on the boot screen like every action but `Start`, and answers nothing in an album without a backdrop, where the button stays unbound. A menu of `VIZ` or similar options is a separate, later concept, and would be its own ruling here |
| **U6** | Does `L`/`R` cycle scenes while a **scene** holds the focus, or only from the chrome? | **Always global** (§2.1). It is the one thing a user must be able to do from anywhere, and the pane's remembered cursor survives the cycle (R5) |
| **U7** | One indicator sprite for both panes, or one per pane? | **One per pane.** A pane may only draw inside its own rectangle (§5.2), so a shared sprite would be the one exception to the backing rule — and it would have to be presented by the chrome's OAM path anyway. R6 is about what is *visible*, not about who owns the pixels |
| **U8** | Trait objects for scenes, or an enum? | **Enum.** No allocation, a bounded call graph, and a cost a probe can attribute. A trait object is the first step towards the widget tree §16 refuses |
| **U9** | Does boot gate audio behind `Start`? | **Approved in principle 2026-11-27 (the caller): yes** — an unstarted state where the starting scene and the chrome are up and nothing else happens, "including not letting the user navigate the UI". §7 is its spec. Two sub-decisions remain: **U9a** where the line sits (recommended **C**: validate at boot, defer the prefill to the press, ≈ 305 ms from press to sound), and **U9b** the boot screen. Neither changes the model, only the payload |
| **U9a** | — | **Answered 2026-11-27 (the caller): C.** Boot validates the album (`open` + `gate`) and draws the prompt; the **prefill is deferred to the press** (≈ 305 ms from `Start` to the first sample), so no audio is decoded before the user asks and a `PRESS START` is never shown over an album that then refuses |
| **U9b** | The boot screen: the `title_card` with a prompt, a **separate boot scene**, or full-bleed art plus a prompt with a backing strip | **Answered 2026-11-28 (the caller): its own scene.** `boot`, `cycle = false`, `focus = "none"`, `shares_image = "art"`, five spans (title/artist/year/counts/prompt) over the card's boxes. It costs **0 pool tiles** (`text_distinct` is the face's atlas count; the image is shared) and buys the thing the fifth-span route cannot: Q20(iii)'s "no prompt over a playing album" is enforced by the *registry* instead of by an `if`, and `paint_card` stays a pure function. Full-bleed remains a later change to `boot` alone (G9's backing strip) |
| **U10** | Does the list's row highlight invert the row's palette bank, or draw a marker? | **Marker + luminance**, because a bank inversion re-writes 88 cells per move and is hue-only (R7). The marker can be a sprite (cheap) or a cell in a dedicated column (the row numbering column is the natural home) |
| **U11** | When a scene's `handle` says `Ignored`, may the shell pass the action to the chrome? | **No** (R1). `Ignored` is for "understood, nothing to do"; a scene that cannot use `Left` says so by having no horizontal axis, and the shell does not fall through |
| **U12** | Is the debug word's strip (9 cells) the long-term hint line, i.e. does the `state-word` flip now have a *reason* to happen? | **Answered 2026-11-28 (the caller): keep it debug-only.** No affordance legend (U17) and no focused-item name — "I don't think we need that extra UI information, but can always resurrect it later". So the strip stays behind `state-word` for v1, the caret is the whole of the chrome's state signal, and resurrecting a name later is a feature-flag flip rather than a schema question |
| **U13** | — | **Answered 2026-11-27 (the caller): the first menu item, for every direction.** Entering the chrome with no previous focus always lands on `previous`; the pressed direction is not consulted. `A`/`B` from the zero state are still ignored — no focused item to activate, no pane to leave |
| **U15** | **The boot prompt: a fifth span on the card, or a scene of its own?** (raised 2026-11-28; C16) | **Answered 2026-11-28 (the caller): a scene of its own — `boot`, `cycle = false`.** What the fifth span would have bought is *one element instead of six*; what the scene buys is the rule enforced by the registry rather than by an `if`, a `paint_card` that stays stateless, and a boot screen that can later go full-bleed without touching the card. **`cycle = false` is a per-scene declared field, not a boot-specific flag** (confirmed 2026-11-28: the scene says it should not be in the `L`/`R` toggle), and the boot scene **reuses the card's renderer** with the prompt as an optional span so there is one copy of the drawing rules; only the element boxes are duplicated, and that is still under the caller's review. The scene's real costs are named rather than waved at: a `cycle` field + two refusals (UI-0), five duplicated element blocks, `SceneId::Boot` kept *out* of `IMPLEMENTED`, one registry-count assertion, and one scene entry at the press (§7.3). Pool cost: **0 tiles** |
| **U16** | **What a transport-reaching item does while the transport is `Paused`** (G17) | **Answered 2026-11-28 (the caller): it works like it does while playing.** *"Not being able to switch tracks while paused is a deficiency … going to the next track or the previous track should work similarly to while music is playing."* So `next`, `previous` and `A` on a list row all re-target, and the transport **stays `Paused`** on the new track at `0:00`; the audio is deferred to the resume (U14's mechanism, generalised to `{kind, index}`). The display half is named in §4.5: the title line, the clock, the bar and the list's now-playing mark all read the pending target, or the chrome shows the old title over the new `0:00`. **This is a `LIST` prerequisite** because it decides what `A` on a row means |
| **U17** | **Does the chrome still read as a button legend?** The drawn row was five *button* icons; after the remap they are three *items* activated by `A`, and `L`/`R` cycle scenes | **Answered 2026-11-28 (the caller): three icons, no affordance text, salience from the focus indicator.** *"Nothing on the screen needs to tell the user to press A … so long as focus indicators are salient. The other UI affordances can't be focused and so naturally won't be interactable."* So: `previous`, `play_pause`, `next` and nothing else; the ring is **spaced** (21/23/25) so a caret under one item is unambiguous; and the dismissal of the `L`/`R`/`B` drawings follows from the focus model itself — an unfocusable thing needs no drawing to say it cannot be activated. AP-7a's human leg still judges whether the caret is salient *enough* — **and its placement half has that witness since 2026-12-04 (ring placement on a cartridge, `ALBUM-PLAYER.md` §13 AP-7a's ring-placement leg), as does the zero state (2026-12-07, its zero-state leg). What it still lacks is the teaching leg, restated at §8.2: whether an `A` taken while the ring sits on an icon reads as "press `A` and this drawing acts", or whether the drawing reads as a place marker instead** — **and (2026-12-07) that placement witness is at a geometry that has since been superseded (C21: 16 × 16 drawings, coincident ring), so it re-baselines with the icon set — and that walk is the session which answers the teaching half.** |
| **U19** | **What *is* the focus indicator, and when is its sprite asset authored?** (raised and answered 2026-11-28; placement amended 2026-12-03) | **A 16×16 hollow ring, as an OBJ, authored in UI-4 (its own PR)** — the caller's vision, and the largest ring that is the chrome band rather than four times it (the band is 16 px). One OAM entry and four OBJ tiles, so the term is `obj_focus_entries = 1` / `obj_focus_tiles = 4` in AP-6's budget. **UI-1 still ships the caret** (one BG tile, `focus_art_tiles` 0 → 1, chrome 9 / distinct 462) because it needs none of the OAM machinery; the ring replaces it in UI-4, and the caret retires then — a ring plus a caret is two indicators. **There is no separate sprite-asset task to start early:** the ring's asset is a tracked `.aseprite` read by `include_aseprite!` and audited by `make album-sprites-check` — **this sentence read "the ring is a 16-row 1bpp bitmap table beside `chrome.rs`'s `TILES`" until C19 corrected it (2026-12-04)**: that is how the **BG** chrome tiles are authored, not how an OBJ asset is (and the distinction is exactly what `CHROME-ART` has to know — ALBUM-PLAYER.md §11's note (5a)), not an `album_art.py` render. **The early-placement argument is gone (ruled 2026-12-03):** the ring may cross the chrome band's boundary, so the icon stays a BG tile, the ring is centred on the icon's cell and overhangs by 4 px, and UI-4 can land before `CHROME-OBJ` (§4.2, §10 C18) |
| **U18** | **Does the scene pane need a throwaway one-item scene so F3/F7 can be witnessed on the ROM before the list exists?** | **Answered 2026-11-28 (the caller): no, and not in a product ROM at all.** *"We can always build a one-off ROM with strange scene implementations / variants for testing purposes. Anything esoteric like that should not make its way into final ROMs, which should be configurable to not include them."* That mechanism already exists twice: a `product = false` variant (§5.0) and a gate-only build. So §9's answer stands — the pane handoff ships with the list in `LIST`, F3 is a host leg over `SceneState` until then — and a synthetic scene, if someone wants one, is a **non-product variant's** scene and never a registry entry in the shipped variant |

---

## 12. Non-goals this model keeps

- No widget tree, no runtime layout engine, no arbitrary stacking, no z-order a scene can change.
- No nested menus, no modal dialogs, no pointer, no scrolling sub-windows inside a scene.
- No per-screen key maps; one button→action table, and panes interpret actions.
- No pointer-driven focus, no tab order, no focus traversal outside the two panes.
- No new transport verbs: every `activate` in the chrome is an existing, measured path.
- No allocation, no `Vec`, no recursion in dispatch.
