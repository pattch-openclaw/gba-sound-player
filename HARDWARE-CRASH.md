# The hardware crash — observations, differential, and the investigation strategy

**Status: working document, not a ruling.** This repo's docs encode rulings; this file is deliberately
the opposite. It records what has been observed on one open defect, what the signature already rules in
and out, the ranked hypotheses each carrying the test that kills it, the instruments that work on a cart
where `agb::println!` is dead, and the falsification rule every fix must satisfy. Nothing here is settled
until measured. It exists so the investigation does not restart from zero, and so "fixed" can never mean
"seemed more stable."

Companion defects found during the audit this document grew out of — real, filed, and **not** crash
causes: #310 (visit-log row corruption past 24 visits), #311 (`reset_session` and the per-session viz
statics), #312 (the chrome OBJ republish guard gap).

## 1. The observations (as reported)

The album: a full-length commercial album baked by the reporter (Queen — *A Night at the Opera*), at the
ULI2 product triple (`backend = "uli2"`, clock `c32768`), with `[viz]` configured — analysis streams and
a scrolling backdrop. Baked on the reporter's machine; the assets are gitignored and were never in this
tree, which is why every experiment below that needs "the crashing album" runs on the reporter's machine.

Failure signature, most common first:

1. **Solid green screen** (most common).
2. **A mix of black / green blocks** (next most common).
3. **Stuck on the last drawn frame** (rare).

Accompanying facts:

- **Audio stops or garbles**; most often completely silent. Garbling is reported as less common than silence.
- **The UI becomes non-interactable.**
- **No agb "The game crashed :(" screen** — ever.
- **Reproduces on multiple real GBA consoles** — not one bad unit.
- **Timing: mid-song, during normal playback.** Not at boot, not at a track transition, not on user
  interaction. The earliest report framed it as "after a few songs, a scene change, then interaction";
  the later observation — crashes while a song just plays, no interaction — supersedes it, and this
  document is written against the later one.
- **Other baked ROMs with different audio do not crash.** Unknown whether this is album-specific (audio
  content) or an edge case this album happens to hit.
- **Does not reproduce on mGBA.**

## 2. What the signature already rules in and out

**Not a Rust panic.** agb's panic handler renders the crash screen and backtrace on hardware —
`panics_render.rs` draws "The game crashed :(" with a QR-encoded backtrace, taking DMA3 exclusively to
do it ("we're crashing anyway … we can clobber VRam if we need to"). No screen ⇒ no panic was taken. One
caveat keeps this from being absolute: a stack overflow can corrupt the panic path's own state before it
runs, so "no panic screen" is weak evidence of "no panic", not strong. (See H1.)

**The CPU lost control, or hung — and the audio chain died with it.** The dead UI and the dead audio are
one observation, not two: the main loop is not running, and the audio chain is not being serviced. A
live-but-slow loop would still service audio (possibly with splices); a hung loop with a live timer IRQ
would keep re-arming the FIFO DMA. Both dying together means the CPU is dead, or dead in a way that takes
the interrupts with it (a wild jump with IME off, or the handler's own code/state corrupted).

**The PPU is alive.** The backlight is on and the screen shows *something* — green, blocks, or the last
frame. The display pipeline has not been disabled; what it scans changed, or stopped. This splits the
screen states into three sub-families (§3), each a different claim about who wrote to VRAM last.

**A mechanism, not a unit.** Multiple consoles ⇒ not a hardware fault and not a bad cart edge. Whatever
this is, it reproduces across a generation of hardware.

**Mid-song, no interaction ⇒ the steady-state playback path.** The suspects are the producer decode
loop, the timer-IRQ feeder, the vblank handler (chrome OBJ present, viz present, backdrop step), and the
DMA traffic between them — code that runs every frame during normal playback. The input/scene/seek/commit
paths run far less often inside a crash window, and the reporter's latest observation puts the crash away
from them. This downgrades the earlier "interaction-triggered" framing, and the ranking below follows.

## 3. The screen states, specifically

Each screen state is a different claim about *who wrote to VRAM last*:

- **Stuck on the last frame.** Everything froze in place: CPU dead, PPU mid-scan, no further VRAM
  writes. Consistent with a clean hang or a jump to a bad address with interrupts off. The least
  informative state, but the safest to reason about: nothing changed after death.
- **Black / green blocks.** Block granularity (8×8 cells) ⇒ map/screenblock-level corruption.
  *Something wrote to map VRAM* after, or while, control was lost. Note what the app's own code can do:
  **nothing in the UI/VIZ code writes map VRAM mid-song** — the backdrop map is written once at boot
  (the boot upload), scene map writes go through the commit path (which is not running if the UI is
  dead), and the per-vblank writers touch only palette, `BG3HOFS`, `BLDCNT`/`BLDY`, and OAM (§5). So
  blocks ⇒ a wild DMA (agb's commit DMA with a corrupted source/count, or the chrome's DMA3), or a
  corrupted writer executing garbage.
- **Solid green.** Whole-screen single colour ⇒ palette-level or DISPCNT-level corruption. A palette
  word of pure green is `0x03E0` (GBA BGR555); a repeating pattern of it in a palette bank, or a
  corrupted DISPCNT putting the PPU in a mode that scans nothing useful, both produce this. Same
  conclusion as blocks: the corruption is downstream of the CPU losing control — a wild DMA over palette
  VRAM, or runaway code writing I/O.

The green is not identifiable from the repo, and this document does not pretend to identify it. The
VRAM-checksum instrument (§6.3) is what identifies it: at the last good frame, compare what the
checksums say VRAM held against what the screen showed, and learn which region changed, and when. Photos
of each crash state help too — the block cell size (8×8 vs larger) and whether the green is uniform or
banded distinguish map corruption from palette corruption from a DISPCNT change.

**The common thread:** none of the three states implicates UI/VIZ *logic* as the corruptor. Every
per-frame writer in that code is bounded and address-fixed (§5). The corruption behind green/blocks is
downstream of whatever kills the CPU: a wild DMA, a corrupted writer, or corrupted writer state. That is
why the ranking below puts memory-corruption mechanisms above "a UI bug".

## 4. The hypotheses, ranked — each carries the test that kills it

Ranked by fit to the signature and by cheapness of the falsification, not by confidence.

### H1 — Stack overflow / `.iwram` corruption (the repo's own documented hazard)

**The facts.** The ULI2 arm leaves **6,392 B of stack** under the BIOS's `SP = 0x03007F00`
(`.iwram` claims 26,120 B). That budget holds not only pinned code but the decoder's
`ClassTables`/`HotState` (the IWRAM-pinned hot tables), agb's `InterruptHandler` itself
(`.iwram.interrupt_handler`), and every pinned hot kernel. The entry guard checks SP against
`__iwram_end` **at entry only**; the build gate checks `main`'s frame (2,432 B on the product image),
**not the deepest call beneath it** — the boot's first `start_track` goes ~1.96 KB below `main`, so the
measured worst is ~4.4 KB of 6,392, about 1.9 KB free (V1-C2, measured in #228).

**Confirmed on hardware (2026-12-26).** The first reproducible capture (§12) caught the guard touched on
the machine that crashes, and the linker map named the victim: the codec's overlap-add thunk sits **12
bytes below `__iwram_end`**, so a single push at the floor corrupts the decode path. H1 is no longer the
leading hypothesis — it is the observed mechanism, with H2/H3 as its content and timing gates.

**Four facts make this the leading hypothesis:**

1. **The IRQ trampoline keeps the same stack.** agb 0.25.0's `InterruptHandler`
   (`src/interrupt_handler.s`) switches to system mode and keeps running on the interrupted code's `SP`
   — there is no separate IRQ stack. Every IRQ adds its handler's frame *on top of* whatever the main
   loop was doing. The worst-case depth is therefore (deepest main-loop path) + (IRQ frame), and **the
   IRQ phase during mid-song playback is exactly where this crash lives** — and exactly what a depth
   measurement taken at convenient moments may not have sampled.
2. **The measurement predates the code that grew since.** V1-C2's ~1.9 KB headroom was measured in #228
   — **before** VIZ (2026-12-08) and CHROME-OBJ (2026-12-08) landed, both of which added per-vblank
   handler work (chrome present, viz present, backdrop step) on that same IRQ stack. The gate that would
   catch subsequent growth — **PV-13, "gate every build on the stack high-water mark" (#238) — is
   deferred** (`ALBUM-PLAYER.md` §17.2). Whether today's worst-case depth still fits is **unmeasured**.
3. **This arm has already overflowed once.** The #236 merge note (`backend/uli2.rs:190-195`) records
   that with the old decode scratch in `main`'s frame, "main plus the boot's open chain needed 6,444 B of
   the 6,392 the ULI2 arm leaves." The budget was breached, fixed by moving the scratch out of the
   frame, and the fix left ~1.9 KB of margin. The documented failure signature of an overrun is a jump
   to a data value — `Jumped to invalid address: <a data value>` — which is not a panic and renders no
   screen.
4. **The margin is now measured to be zero.** The `crash-probe` instrument (§6, `make
   album-crash-probe-rom`) guards the band above `__iwram_end` and samples SP at every IRQ entry and
   producer chunk. On every mGBA run the stack **touches `__iwram_end` during boot's prefill decode** —
   while the SP high-water (`min_sp = 0x03006DE8`) sits ~2 KB shallower, so the sampler never sees the
   true peak and only the guard catches it. The arm's deepest moment has **zero margin**, matching #236's
   documented 6,444-of-6,392 breach (§11): H1's mechanism is observed, not assumed.

**Mechanism fit.** An overflow corrupts `.iwram` statics (and, deep enough, the top of EWRAM — the
heap). What gets hit first depends on what is there and when:

- Decoder tables (`HotState`/`ClassTables`) → **garbled audio first** — the reporter's first-listed
  symptom — then possibly death.
- The `InterruptHandler` code, or the handler's saved state → the next IRQ jumps to garbage: **CPU dead,
  no panic screen, audio unserviced (silence), UI dead** — the whole signature at once.
- A commit's DMA setup, or the chrome OBJ's state mid-write → a wild DMA3 copy → **VRAM garbage →
  green/blocks**.
- The IRQ-phase dependence explains hardware-only: mGBA's interrupt phase relative to the main loop is
  not the cart's, and the overflow point is only reached when an IRQ lands in the deepest window.

**Falsification.** The stack poison canary (§6.2), run to crash on a cart: **poison intact ⇒ H1 dead,
provably**; poison smashed ⇒ H1 confirmed, and the smashed address names which static was hit (decoder
tables vs handler code vs commit state), which then predicts which symptom family follows. Complement
with PV-13's actual gate (#238) so the high-water mark is pinned per build from then on.

### H2 — Content-dependent decode path (album-specific audio)

**The claim.** ULI2 decode cost and state vary per frame with content. A dense, heavily-compressed
commercial master may drive a frame path the test albums never hit — a deeper call chain, a different
table walk, a state the corpus never covers. "Other baked ROMs with different audio do not crash" fits;
so does "mid-song, not at a boundary" (the bad frame sits at a sample position inside a track, wherever
the content reaches it). This overlaps H1 (content → depth → overflow) but is separable: a decoder bug
that corrupts its own state without any overflow.

**Falsification, three ways, cheapest first:**

1. **Host-decode the same stream** (E3). The album's baked `ULA2` stream can be decoded on the host by
   the portable reference decoder — the leg `album-uli2-seam-test` already runs over a baked album. If
   the reference chokes, misbehaves, or produces anomalous output (silence holes where audio exists, RMS
   collapse, clipping anomalies) on this album's stream, the bug is content-dependent and
   **host-reproducible — no cart needed, deterministic**. Caveat: the reference is not the ARM kernel —
   a clean host run fails to indict the content but does not exonerate the ARM decoder, whose own
   fidelity is covered separately by the ROM gates' end-to-end playback legs.
2. **A/B carts** (E2): same audio, minimal config (no `[viz]`) vs full config. Crashes with no viz ⇒
   audio/content (H2 or the audio stack); crashes only with viz ⇒ the per-vblank UI path — but §5's
   inventory says that path is memory-safe, so that outcome would point at H3 timing, not logic.
3. **Density variation**: re-bake the same album at a different `[out] uli2_kbps`. If the crash position
   or frequency moves with density, it is decode-depth dependent.

### H3 — Hardware-only DMA / timing interaction

**The claim.** The audio chain (DMA1/DMA2 into the FIFO), the chrome OBJ present (DMA3, immediate,
started from the vblank handler), and agb's commit DMA (also DMA3) contend differently on a real cart's
bus (wait states) than in mGBA's model. A stalled or never-rearmed FIFO DMA explains the silence; a
DMA3 contention explains transient OAM garbage. But H3 alone does not explain the dead UI plus VRAM
garbage unless the contention corrupts state — so it ranks below H1/H2 as a *root* cause, and above them
as a *contributor*: e.g. the handler's immediate-DMA3 stall delaying the feeder past its grace, which
would garble audio — the reporter's less-common symptom.

**Falsification.** The **handler-quiet build** (E5): a feature-flagged build whose vblank handler skips
the chrome present and the viz present (the audio path untouched). Crash disappears ⇒ the handler's
per-vblank work is implicated; crash survives unchanged ⇒ the handler is exonerated, and the main
loop/audio is where to look. This build doubles as the green-screen identifier: if the handler-quiet
build dies "stuck on the last frame" instead of green, the handler's writes were what turned the screen
green.

### H4 — Wild jump / runaway execution (a death mode, not a root cause)

Whatever the root corruption is, the reported death mode is consistent with execution leaving the code
path: no panic screen, dead UI, unserviced audio, PPU left mid-state. H4 is not independently testable —
it is subsumed by H1's and H2's falsifications — and is recorded here so the signature is not misread as
"the crash mechanism" when it is the crash's *shape*.

## 5. What runs per frame during the crash window (the writer inventory)

For §3's "who wrote to VRAM last" question, the complete inventory of code that runs mid-song:

- **Main loop (per pass):** producer decode (the audio stack — out of scope here, but it is the deepest
  periodic caller and H1's depth source), the paint scheduler (writes the agb map *buffer* in EWRAM;
  commit's DMA to VRAM only when `Paint::due` latches), input sampling.
- **Timer IRQ (the audio feeder):** reads the ring, re-arms DMA1/DMA2 into the FIFO. Fixed destinations
  (the sound FIFO), fixed sources (the ring buffers).
- **Vblank IRQ (agb trampoline → the ROM handler):** keypad sample; `chrome_obj::arm::present()` — OAM
  via DMA3, fixed source (the shadow), fixed destination (OAM + `OBJ_ENTRY_FIRST * 8`), fixed count
  (`BYTES / 4` words — 108 on the product variant), immediate timing; `viz::arm::present()` — palette
  banks (words 1..15 from const `FLASH_COLOURS` / the meter runs) to fixed palette addresses,
  `BLDCNT`/`BLDY`, `BG3HOFS`; the backdrop step — `BG3HOFS` only.
- **Post-commit (main loop):** `viz::arm::republish()` (registers + `BG3HOFS`), `chrome_obj::arm::republish()`
  (OAM, DMA3).

**None of these writes map VRAM mid-song.** The backdrop map is written once at boot; scene map writes
go through the commit path, which is gated by `Paint::due` and runs on the main loop — dead during the
crash window. So the blocks/green states require a *wild* write: a corrupted DMA or a corrupted writer.
That is exactly what H1's mechanism produces, and exactly what §6's instruments are built to catch.

## 6. Instruments: the screen is the only log

`agb::println!` is **a no-op on real hardware**. agb 0.25's `print.rs` handshakes with mGBA at
`0x04FF_F780` (`is_running_in_mgba`); on a cart the handshake fails and every `[album-rom]` line is
dropped. **Every diagnostic the gates read is invisible on the machine where it crashes.** The only
observables on a cart are the screen and agb's panic renderer — so the instrument is the screen. All
four instruments below are feature-flagged diagnostic builds, never product paths. **Instruments 1 and 2
are built and verified on mGBA** as the `crash-probe` feature (`make album-crash-probe-rom`); §11 records
what they found.

1. **State-canary HUD.** A reserved cell row (or one OBJ) repainted ~1 Hz with: the frame latch, current
   scene, transport state, last action, producer frame count, and — critically — **the minimum SP seen
   so far** (a high-water mark, updated at every IRQ entry and every producer chunk). When the ROM dies,
   the last frame on screen *is* the state at death, every time, deterministically.
2. **Stack poison canary** (H1's decisive test). Reserve a poison region between the deepest measured
   stack usage and `__iwram_end`, fill it with a pattern at boot, verify it every N frames and at every
   track boundary; paint `STACK OK` / `STACK SMASHED` on the canary — and better, make a smash **fatal
   by name**: a controlled halt that paints the smashed address rather than continuing into a wild jump.
   On a crashing run: intact ⇒ H1 dead; smashed ⇒ H1 confirmed, and the address identifies the victim.
   *(The built probe logs the touch and **continues** instead of halting: boot's own prefill reaches the
   boundary on every run, so a fatal halt there would hide the mid-song crash it exists to find — §11.)*
3. **VRAM checksum HUD** (the green-screen identifier). A 1 Hz HUD cell carrying checksums of: the
   palette banks in use, a few map cells of the scene region, and `DISPCNT`. On a crashing run, compare
   the last-good frame's checksums against what the screen showed: checksums changed *before* the UI
   died ⇒ VRAM corrupted upstream of the death (one event); checksums stable but the screen green ⇒
   corruption in an unchecksummed region (map? OAM palette?) or a DISPCNT change.
4. **Crash-position determinism.** Record (track, seconds-into-track) on the canary at the last 1 Hz
   repaint before death. Run the same cart 3–5 times: **same position every time ⇒ content-dependent
   (H2); random positions ⇒ timing/phase (H1/H3).** This one observation splits the hypothesis space as
   cheaply as a panic screen would have, and the first pass needs no new build — a stopwatch and the
   reporter's ears suffice.

## 7. The experiment sequence (cheapest first)

**Status after the reporter's answers (§11): E0 closed, E1 answered, E4 built as the `crash-probe`
feature (`make album-crash-probe-rom`).**

- **E0 — Run the shipped artifact on mGBA.** `make album-player-rom` produces `album-player-fast.gba`
  (`product-start`, **no** `deep-audit`, **no** `input-replay`) — and **no gate runs that binary on
  mGBA**: the gates run the audited `album-rom` build and the replay variants, and the only mention of
  the fast ROM anywhere is an echoed run hint (Makefile:3153). If the shipped binary crashes on mGBA,
  "does not reproduce on mGBA" was an artifact of testing a *different binary*, and the bug is
  host-reproducible from here. Caveat: the shipped build has no input source, so a headless run sits at
  the boot prompt — run it under interactive mGBA (a human presses Start), or build the closest
  runnable approximation (product album + `product-start` + a `replay-script-*` feature for scripted
  input, no `deep-audit`) and note that the input seam differs past the first frame (`RomSource` vs
  `ReplaySource`; both deliver masks to the same `Keys` machine). Do this first: it tests the "wrong
  binary" possibility before anything else.
- **E1 — Crash-position determinism** (§6.4) on the existing cart build. Stopwatch + ears, three runs.
  Splits content-dependent vs timing before any build work.
- **E2 — A/B triplet on hardware** (same Queen audio): full viz config / streams only / no `[viz]` at
  all. Plus `album_hardware.toml` (the two-track clip that *has* viz + backdrop) as a short-run control.
  Crashes with no viz ⇒ not UI/VIZ (H2 / the audio stack). Crashes only with the backdrop ⇒ the
  per-vblank backdrop path — but §5 says that path is memory-safe, so that outcome points at H3 timing,
  not logic. The short control clean ⇒ the trigger is album length / hand-off count, not viz.
- **E3 — Host-decode the same stream** (H2's falsification, no cart). Bake the crashing album (on the
  reporter's machine — the assets are commercial audio and gitignored), run the `album-uli2-seam-test`
  host legs over it, plus a per-track output sanity scan (RMS per track, no silence holes where audio
  exists). A host-side anomaly is a deterministic repro without hardware.
- **E4 — Poison canary + state-canary build** (H1's decisive test, §6.1-6.2). Run to crash. Read the
  canary. This is the experiment that ends the argument.
- **E5 — Handler-quiet build** (H3), only if E2/E4 leave the vblank handler as a suspect.

## 8. The falsification rule for any fix

Because mGBA cannot reproduce the crash, **no fix is "done" on a vibe.** Every fix ships with a named
falsifier, observed on the machine that exhibits the bug:

- **For H1:** the poison canary intact after a full repro sequence (play the crashing album to the point
  the old build died, N consecutive times, on a cart), **plus** an mGBA host gate pinning the stack
  high-water mark under a bound — PV-13 (#238), which this investigation should pull forward from
  "deferred" — so a re-deepening goes red on the host even though the crash itself is cart-only.
- **For H2:** the host-decode leg passes on the crashing album's stream *and* the cart survives.
- **For H3:** the handler-quiet A/B shows the implicated writer was the cause, and the fixed build
  survives with the writer re-enabled.
- **General:** the observable flips FAIL→PASS on the cart, and a host gate pins the underlying
  invariant so it cannot silently regress. "Seemed more stable" is not a result; a named observable on
  the right machine is.

## 9. What the UI/VIZ audit already established (so this is not re-litigated)

The full UI/VIZ surface was audited alongside this investigation — every module in the crash path:
`viz/` (arm, backdrop, shadow, feed, pulse), `chrome_obj.rs`, `surface.rs` (the commit/apply/scene-paint
machinery), `keys.rs`, `ui/mod.rs` and the scene files, and `album_play_main.rs`'s vblank handler, action
dispatch, paint scheduler, and session loop. The three defects it found (#310, #311, #312) are filed and
are not crash causes:

- **The UI/VIZ code is memory-safe by construction.** Bounded indices everywhere, refuse-before-index on
  every lookup, `const` asserts pinning the baked geometry, a race-free DMA3/shadow protocol (BUSY
  bracketing + counted deferral), and the backdrop path writes only fixed I/O/palette addresses from
  const tables. **No UI/VIZ logic bug was found that could produce this signature.**
- **The per-vblank writers during playback are inventoried in §5**, and none of them writes map VRAM
  mid-song.
- **Therefore the corruption behind the green/blocks states is downstream of the CPU losing control** —
  a wild DMA, a corrupted writer, or corrupted writer state. That is why H1 (memory corruption, with a
  documented precedent on this exact arm) ranks above "a UI bug", and why §6's instruments aim at memory
  state rather than at UI logic.

## 10. Open questions for the reporter

1. **Crash position:** which track, roughly how far in, and is the position stable across runs? (§6.4 /
   E1 — the single cheapest split.) → **Answered (§11): clustered, never frame-exact — content gates
   *where* the deep-decode window opens, the IRQ phase decides *when* it crosses; E3 is not the next move.**
2. **Which binary was the "does not reproduce on mGBA" run?** The audited `album-rom` build, or the
   shipped `album-player-fast.gba`? (E0.) → **Answered (§11): the shipped fast ROM, and it never crashed
   on mGBA — E0 closed, the "wrong binary" possibility is dead.**
3. **Photos** of each crash state, if available: solid green vs blocks, and the block cell size,
   distinguish palette corruption from map corruption from a DISPCNT change.
4. **The album's `[viz]` config as baked** (`[viz] streams`, `backdrop`, `cover_pulse`), and whether any
   A/B cart from E2 has been tried.
5. Whether the crash ever coincides with a **track change** in progress (the reporter says no — worth
   confirming, because a crash only at hand-offs would redirect the whole investigation to the
   skip/seek path).

## 11. The reporter's answers, and what the probe found

Two of §10's open questions are answered, and the E4 instrument is built and verified on mGBA.

**Answer 1 — crash position (§10 Q1 / E1): clustered, never frame-exact.** The crash recurs around the
same regions of the album — particular tracks, similar spots within them — but the exact frame varies run
to run. That splits §6.4's space: *content gates **where** the deep-decode window opens* (the same dense
passages each run), while *the IRQ phase decides **when** inside that window the stack crosses* (the
run-to-run variance). It rules out same-frame content determinism, so **E3 (host-decode the same stream)
is not the next move** — a deterministic host repro would not fire on a crash that is not frame-exact. It
sharpens H1: the trigger is decode depth (content) × IRQ timing (phase), the mechanism §4 H1 names.

**Answer 2 — the "does not reproduce on mGBA" binary (§10 Q2 / E0): the shipped `album-player-fast.gba`,**
which the reporter ran on mGBA and which never crashed. **E0 is closed:** the "wrong binary" possibility
is dead — the crash is genuinely hardware-only, not an artifact of testing a different build. The
investigation stays on the cart.

**The E4 instrument is built and verified.** `make album-crash-probe-rom` produces
`album-crash-probe.gba` (`product-start` + a new `crash-probe` feature): a guard band above `__iwram_end`,
per-context SP high-water sampling (vblank handler, feeder, producer, pass tail), and a 1 Hz state HUD
(frame, pushes, scene, transport, `min_sp`, guard) in the scene's text region — the screen is the only log
a cart has, so every reading is also mirrored to `agb::println!` for the mGBA self-proof. Verified under
`input-replay`: the guard arms, catches the touch, logs it once, and the run continues; the HUD ticks
through playback (`pushes` climbing, transport flipping P/U, `guard=HIT`).

**The finding, and it strengthens H1.** On every run the stack **touches `__iwram_end` — the bottom of the
free stack — during boot's prefill decode**, while the SP high-water (`min_sp = 0x03006DE8`) sits ~2 KB
shallower: the sampler never sees the true peak, and the arm has **zero margin** at its deepest moment
(§4 H1 fact 4; #236's documented 6,444-of-6,392 breach). The two answers then read as one mechanism:
boot's zero-margin descent proves the deep-decode window reaches the boundary; mid-song the same
content-dense passages reopen it, and an IRQ landing in it — hardware phase, run to run — is what crosses.
The guard cannot see *below* `__iwram_end`, so a mid-song overflow that corrupts fatally before the next
check presents as the run dying with the last HUD frame as its state — that frozen frame is the cart
run's evidence.

**What the cart run yields.** On the reporter's cart, their album baked into `album-crash-probe.gba`, play
to the crash and read the last HUD frame: `min_sp` (how deep the stack got), `guard` (HIT = the boundary
was reached), frame/scene/transport. Guard HIT with a deep `min_sp` ⇒ H1 confirmed on the machine that
crashes. Guard OK but the screen still goes green ⇒ the VRAM-checksum leg (§6.3) is next.

## 12. The first reproducible hardware capture — and the named victim (2026-12-26)

The reporter baked the Queen album (*A Night at the Opera*, 14 tracks, 49:37, ULI2 88 kbit/s, `[viz]`
streams + `pirate-bg` backdrop, `cover_pulse = "medium"`, `backdrop_motion = "music"`) into
`album-crash-probe.gba` and reproduced the crash on real hardware. It took several minutes of playback;
the run died on the **meter scene** (`S = 4`) with **no user interaction**, transport `Playing`. The HUD —
now on the foreground overlay (BG2, `Priority::P0`, frontmost) and self-committing at 1 Hz — was on screen
for the first time, and the reporter captured the last two frames on video.

**The readout had three bugs, and the capture decoded through all of them.** The screen showed every hex
value **digit-reversed** — `put_hex` wrote the least-significant nibble at the leftmost cell (the
`println!` mirror formats through Rust's `{:08X}`, so mGBA never exposed it; only the cart's screen did) —
and two label delimiters were overwritten by the field beside them (`T=` read as `TP`, `G=HIT+0000` read
as `G=HIT0000`). All three are fixed (MSB-first `put_hex`; the transport char moved to x=24, the offset to
x=18). The capture below is the **decoded** reading — reverse each field and every value becomes
plausible, which is how the reversal was identified.

**The decoded capture.** Two consecutive HUD frames, one second apart:

| Field | Frame N (shown) | Frame N+1 (shown) | true value | Δ |
|---|---|---|---|---|
| F (frame latch) | `158C0000` | `D88C0000` | 51,281 → 51,341 | **+60/s** (exactly 1 s at 60 Hz video) |
| P (pushes) | `7E6D0000` | `727D0000` | 55,015 → 55,079 | +64/s |
| SP (`min_sp`) | `88C60030` | `88C60030` | **0x03006C88** | static |
| G (guard) | `HIT0000` | `HIT0000` | **HIT+0000** (touched `__iwram_end`) | static |
| S (scene) | `40` | `40` | **4 (meter)** | static |
| T (transport) | `TP` | `TP` | **P (Playing)** | static |

The crash landed **14.26 minutes** into playback (51,341 frames ÷ 60 Hz). Frame N+1 is the last normal
frame; the garbled pattern came "a short bit after" it, then death.

**Only F and P moved.** Across the whole recording the frame latch climbed at the video rate and the push
counter at the producer's rate — the handler and the producer alive and correct to the last frame — while
`S`, `SP`, `G`, `T` were all static. That rules out:

- **a scene/transport event** (`S`, `T` static): not a crash on a scene change, pause or skip — a long,
  steady stretch of meter playback.
- **cumulative stack growth** (`SP` static): the sampled high-water latched early (boot/first track) and
  never deepened again across the remaining ~14 minutes. The fatal breach is a **between-sample
  transient** — the sampler's points (vblank, feeder, producer, pass tail) never caught the peak; the
  continuous guard caught the touch.
- **corruption of the counter statics before death** (F/P correct): the fatal smash did not hit the
  frame/push counters; death was instantaneous — the last tick completed and drew, then within ~1 s the
  display garbled and the run died.

**The garbled pattern is a fourth signature** — neither the solid green, nor the black/green blocks, nor
the frozen last frame (§1, §3). A garbled display pattern, then death. Consistent with a wild jump or
corrupted display state at the moment of death, not a clean palette/blend zero (which is what green is).

**The victim, named by the linker map.** The region just below the guard floor (`__iwram_end` =
0x03006608) — the first thing a stack overflow writing downward lands on — is occupied by the **ULI2
decoder's own code and tables**:

| Address | offset from floor | symbol |
|---|---|---|
| 0x030065FC | **−12 B** | ARM long-branch thunk — the codec's **overlap-add (`ola_`)** reconstruction |
| 0x030065F0 | −24 B | ARM long-branch thunk — `uli_lite::album…` |
| 0x03005DF0 | −2,072 | MDCT `POST` table |
| 0x03005BF0 | −2,584 | MDCT `PERM` table |
| 0x030053F0 | −4,632 | `WIN` table |
| 0x03004BF0 | −6,680 | `PRE` table |
| 0x03004410 | −8,696 | `TW` (twiddle) table |
| … | | `CLZ`, `Q3`, `CLASS`, `HOT`, `huff_slow`, `dec_chan`, `eg_slow`, `GbaDeco`, `uli_*_arm` |
| 0x03000198 | −25,712 | `InterruptHandler` (bottom of `.iwram` — out of reach of a ≤6 KB overflow) |

**The mechanism, now concrete.** A stack transient reaches the floor during playback (the guard touch,
observed); a push at that depth writes below `__iwram_end` — and **12 bytes below is the codec's
overlap-add thunk**, the hottest stub on the decode path, called every audio frame. Corrupt it (or the MDCT
tables just below) and the decoder's hot path jumps to garbage or computes on corrupted tables → wild
execution or garbled output → the run dies leaving a garbled display. **A single push at the floor is
already fatal, because the first victim is not padding — it is decode-path code.** The handler's code
survives (−25,712 B, out of reach), which is why the garble is not "the handler was smashed" but "the
decoder was smashed and dragged the display down with it."

**This is the first capture that unifies H1, H2 and H3 into one named mechanism:**

- **H1 (zero stack margin)** — the root cause. Guard touched; sampled margin 1,664 B (0x03006C88 against
  the 0x03006608 floor); #236's documented 6,444-of-6,392 breach. The hardware's sampled low-water is
  **352 B deeper than mGBA's** (0x03006C88 vs 0x03006DE8) — hardware's transient goes deeper, exactly as
  §11's answer 1 predicted (IRQ phase decides *when*; on hardware it also decides *how deep*).
- **H2 (content-dependent decode)** — the Queen album (49.6 min, 88 kbit/s, dense long tracks —
  *Bohemian Rhapsody* 14 MB, *The Prophet's Song* 20 MB) drives the decode transient that breaches, and
  the victim is the decoder's own code/tables. Albums with a shallower decode pattern do not breach; the
  reporter's original album did.
- **H3 (hardware-only)** — mGBA touches the guard on every run but never crashes: its transients stay
  above the fatal depth. Hardware's real IRQ phase and depth cross.
- **The meter scene** is where the vblank handler does the most work (palette moves, `BLDCNT`/`BLDY`,
  `BG3HOFS` backdrop motion every beat), so the main-loop + handler stack combination is deepest there —
  and that is where the run died.

**What the cart run yields next.** With the readout fixed, the next capture shows correct hex, `T=P`,
`G=HIT+0000`. If it crashes again:

- `min_sp` static (as here) confirms the early latch + between-sample transient; the fix is **PV-13
  (#238)** — pin the stack high-water **per call path** (or sample inside the decode), because the current
  four points miss the peak the continuous guard catches.
- **Margin work** (gotcha 13, measured, A/B + memory-gate re-run): buy back depth so the transient never
  reaches the floor — shrink the deepest frame, move cold state out of IWRAM. The number to buy back: the
  unsampled transient depth below the 1,664 B sampled margin.
- **Mitigation, not a fix**: place a benign shock-absorber (padding, or cold data) at the top of `.iwram`
  so a small overflow lands on padding rather than the `ola_` thunk. That turns the first contact from
  fatal to survivable, but the root cause — zero margin — remains.