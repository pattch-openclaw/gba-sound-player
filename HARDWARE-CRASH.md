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

**Where this stands (2026-12-26), and how to proceed.** The mechanism is **proven**: §13's A/B
demonstrates H1, a stack overflow that crosses `__iwram_end` *during decode*. The ULI2 decoder's true
depth is **D ≈ 1416 B** below the decode entry, and the victim is the `.iwram` codec (`dec_chan`,
`huff_slow`, `HOT`, `CLASS`, the tables, and the `ola_`/`Album::stream` thunks), never the app. The
crash-probe HUD and guard (PR #315) are the screen-as-log instrument this was measured with. **The plan,
in order — start at step 1:** (1) **PV-13 / #238** — instrument the stack high-water *inside the decode
call path*; the guard band and the boot-fill scan detect that the stack reached the floor but not how far
below it the transient descends (§12, #238's 2026-12-26 addendum), and this is the number step 2 must buy
back. **Landed 2026-12-26** (§14 "Landed"): `uli-lite-gba`'s `stack-probe` feature samples SP at the top
every out-of-line decode body; the first measurement says the deepest sampled path is `dec_chan`, **168 B
below the decode entry**, `guarantee=1816` B on mGBA, and `make album-stack-gate` bounds it at 1024 B.
(1½) **Worst-case fixtures (§14)** — as soon as PV-13's per-path numbers exist, build the two
fixtures that state the worst case instead of hoping for it: a synthetic maximum-density album and a
hardware hog, each calibrated **once** on a cart against the *current* build (each must fail in seconds).
Every fix iteration after that is judged by one bounded cart pass per fixture, with the Queen album as
the representative end-to-end baseline, not the primary falsifier. (2) **Margin work / #321** — buy back
depth so the transient never reaches the floor: shrink the
deepest frame on the decode path, move cold state out of IWRAM (gotcha 13: measured A/B + memory-gate
re-run); blocked on step 1. (3) **`.iwram` shock absorber** — optional mitigation only, not a fix.
Budget against the hardware case, not mGBA: the capture's `min_sp` sits ~360 B deeper than mGBA's
control. **The product-album end-to-end cart pass landed 2026-12-28** (§14 "Landed: the
product-album end-to-end cart pass"): the reporter ran the Queen album on the real cart on the
post-#321-cut build — played to the end, no crash. One ledger mismatch is recorded as an open
observation there; it is not a reopening of the stack crash.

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

- **For H1:** the poison canary intact after a full repro sequence — which since 2026-12-26 is
  **§14's calibrated fixtures** (the synthetic worst-case album and the hardware hog, each of which
  fails the *current* build within seconds on a cart), not N hopeful playthroughs of a 49-minute album
  with run-to-run variance, **plus** an mGBA host gate pinning the stack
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
- **Margin work** (**#321**; gotcha 13, measured, A/B + memory-gate re-run): buy back depth so the
  transient never reaches the floor — shrink the deepest frame, move cold state out of IWRAM. The number
  to buy back: the unsampled transient depth below the 1,664 B sampled margin.
- **Mitigation, not a fix**: place a benign shock-absorber (padding, or cold data) at the top of `.iwram`
  so a small overflow lands on padding rather than the `ola_` thunk. That turns the first contact from
  fatal to survivable, but the root cause — zero margin — remains.

## 13. The A/B mechanism proof — the decoder, crashed on purpose (2026-12-26)

§12 named the victim (the codec's own thunks and tables, immediately below the guard floor) and stated the
mechanism (a stack transient crosses `__iwram_end` during playback). §13 validates that mechanism end to
end: build a ROM in which the decode stack *certainly* crosses the floor, watch it die the same way, and
set it beside a control that survives. The difference between the two ROMs is one feature-gated flag, so
the outcome isolates the cause. This turns H1 from "the observed mechanism" into "the demonstrated cause."

### The experiment

Two ROMs, one Queen album (*A Night at the Opera*), one source tree, differing by exactly one flag
(`crash-on-purpose`, which exists only for this measurement):

- **ROM A — `album-ab-crash.gba`.** A deliberately deep stack frame ("the hog") held live across the ULI2
decode in `Producer::next_frame_planar` — the single per-frame decode chokepoint that boot prefill and
  steady playback both go through — plus a decode-entry SP diagnostic (`CRASHDIAG`).
- **ROM B — `album-ab-control.gba`.** The same build without the flag: the product path.

Both carry `crash-probe` (the HUD and the continuous stack guard). Both were built by hand
(`cargo build --release --features backend-uli2,shape-uli2,clock-c32768,state-word,replay-script-a,crash-probe[,crash-on-purpose]`
then `agb-gbafix`); **there is deliberately no Makefile target for `crash-on-purpose`** — it is one-off
scaffolding, never a product image, and it is removed after this measurement (§13 disposition). Album,
audio, layout, scene, replay script and every other feature are identical: the hog is the only variable.

### The measurement: the decoder's true depth

`CRASHDIAG` reads SP at the decode entry — after the hog is reserved, before `pull_planar` — which the
probe's four sample points (vblank, feeder, producer, pass tail) never see, because all four land *after*
the decode:

| hog | decode-entry SP | margin above `__iwram_end` | deepest SP seen | guard | outcome |
|---|---|---|---|---|---|
| none (B) | — | — | 0x03006DF8 | `+0` | survives 25 s |
| 1024 B | — | — | 0x03006DEC | `+0` | survives |
| 1536 B | 0x03006DC0 | 1976 | 0x03006BEC | `+0` | survives |
| 2560 B | 0x030069C0 | 952 | 0x030067EC | `+0` | survives |
| **3456 B** | **0x03006640** | **56** | **0x030060B8** | **gate** | **dies at first decode** |

Three facts this pins down:

1. **The decode entry moves 1:1 with the hog** (1536→0x03006DC0, 2560→0x030069C0, 3456→0x03006640). The
   frame is really reserved, not optimised away.
2. **The guard's `+0` (the touch of `__iwram_end`) is constant across every hog size.** It is the **vblank
   handler's own fixed frame** touching the floor, not the decode. That is why 1024/1536/2560 B all read
   `+0` and still survive: the vblank touch is not fatal — the *decode* breach is.
3. **The decoder's true depth is D ≈ 1416 B.** At 3456 B the decode entry is seated at 0x03006640, 56 B
   above the floor, and the deepest SP the decode reaches is 0x030060B8 — a 1416 B descent. This is the
   number the four sample points miss and the continuous guard only catches as a touch.

### The A/B result (mGBA, 25 s each)

- **ROM A (hog = 3456 B).** The decode entry is seated 56 B above `__iwram_end`; the decoder's 1416 B
  descent runs **1360 B below `__iwram_end`** — straight through the `ola_` thunk (−12 B), the
  `Album::stream` thunk (−24 B) and into the MDCT `POST` table region. The smash corrupts control flow; the
  run's last two log lines are a second `entry` banner and then the gate — the ROM re-entered `main()` with
  the stack still at the decode's depth, where the **§10.2 stack-fit gate catches it by name**:

  ```
  [album-rom] FAIL the stack does not fit above .iwram: sp=0x030060B8 iwram_end=0x03006608,
  so this frame is 1360 B into the placed statics — see ALBUM-PLAYER.md §10.2's memory gate
  ```

  and spins. The run ends at the **first decode** — 18 lines of log, zero probe frames.

- **ROM B (control).** Survives the full run — 450 lines, probe frames ticking
  (`frame=25760 … min_sp=0x03006DF8 guard=HIT`). The decode stays 2032 B above the floor. The guard `+0`
  is present (the vblank's fixed frame) and is not fatal.

One variable, opposite outcomes. The hog is the only difference, and it is the difference between a decoder
that breaches and one that does not.

### What this establishes

- **H1 is the mechanism, demonstrated end to end.** The ULI2 decoder's stack depth (D ≈ 1416 B) is the
  victim. The product build's stack margin is thin; when the decode's transient descent crosses
  `__iwram_end` — as it does intermittently on hardware under IRQ timing (H3) — it corrupts the codec's own
  code and tables, and the ROM jumps to a data value. That is the "Jumped to invalid address: 1211100A"
  signature. The hog removes the timing dependence and makes the crossing deterministic, which proves the
  crossing is what kills.
- **The victim is the codec, never the app.** Of the text symbols, 260 live in cart-ROM (`0x08xxxxxx`);
  only 43 live in `.iwram` (`0x03xxxxxx`) — the hot codec (`dec_chan`, `huff_slow`, `HOT`, `CLASS`) and its
  tables. Every `album_player` function (the producer, `next_frame_planar`, `main`) is in ROM. A floor
  breach therefore corrupts the decoder's code and tables, not the app's — exactly the victim zone §12's
  capture named.
- **The §10.2 gate is the right instrument.** It caught the collision by name ("1360 B into the placed
  statics") instead of letting the emulator report a fault. W3.4a wrote it for precisely this ("a frame
  that overruns it lands *inside* the placed statics … this check is what says so instead of the emulator's
  fault message"). On hardware the same collision lands as the raw fault; the mechanism is identical.

### What this does not establish

- **The hardware-only intermittency.** On mGBA with the hog the overflow is deterministic (first decode).
  On hardware it is intermittent — §12's capture died **14.26 minutes** into playback. The H3 IRQ timing
  decides *when* the transient crosses the floor; the hog proves the crossing is fatal, but it does not
  reproduce the intermittency.
- **The raw fault on mGBA.** Here the smash re-entered `main()` and the §10.2 gate caught it (a controlled
  spin). Whether a smash lands as a raw "Jumped to invalid address" or as a gate catch depends on where the
  corrupted control flow lands; both share the same root cause — the decode stack writing below
  `__iwram_end`.

### Relation to the §12 capture

- The capture's low-water `min_sp = 0x03006C88` sits **~360 B deeper** than the control's mGBA low-water
  (0x03006DF8 this run; 0x03006DE8 in §12's run — a 16 B run-to-run variance). Hardware's stack runs closer
  to the floor (H3), consistent with the intermittent crossing.
- The capture's `guard=HIT` at `+0` with a static `min_sp` is exactly the between-sample transient this
  experiment reproduces deterministically: the sampler's points miss the peak, the continuous guard catches
  the touch, and the decode's own descent (D ≈ 1416 B) is what crosses.

### Disposition

The `crash-on-purpose` scaffolding — the hog and the `CRASHDIAG` row — is **removed after this measurement**.
It is one-off validation, never a product image, and no build entry point ever named it. `crash-probe` (the
HUD and the guard, PR #315) stays. The fix is the margin work §12 named: **PV-13 (#238)** — pin the stack
high-water per call path, or sample inside the decode, so the peak the guard catches is measured — then buy
back depth (shrink the deepest frame, move cold state out of IWRAM; gotcha 13, measured A/B and a memory-
gate re-run), with a `.iwram` shock-absorber as mitigation only, not a fix. Every iteration of that work
is falsified by **§14's** calibrated fixtures, not by hoping the Queen album is representative.

## 14. Worst-case fixtures — a calculated failure mode, not a hoped-for one (2026-12-26)

§12's capture is **one instance** of the failure at one depth. Before iterating fixes, the plan states
what the worst case *is* and builds ROMs that exercise it, so each hardware pass is a bounded, calibrated
test instead of "hope the Queen album is representative". The Queen capture stays valuable as the
representative end-to-end baseline; it stops being the primary falsifier.

**What density actually changes.** Stack depth is bounded by the decode **call graph**, not the content —
there is no recursion on the decode path, so no album makes the descent arbitrarily deeper than the
deepest code path allows. Content controls three things instead:

1. **Which branch paths run** — dense, high-entropy audio drives `huff_slow`, `eg_slow` and heavy
   `dec_chan` class walks; sparse audio may never touch the deepest descent (§13's 1416 B ride one of
   those paths, not necessarily every frame).
2. **How often the deepest path runs** — the worst-case fixture's job is to make *every* frame take the
   deepest path, converting "14.26 minutes to crash, never frame-exact" into "crosses in seconds".
3. **Time in the decode window** — dense frames lengthen the producer's decode per frame, widening the
   window an IRQ can land in (H3's phase gate).

The worst case is therefore **deepest path × maximum frequency × maximum overlap** — constructible, and
its ceiling is *calculated* from PV-13's per-path measurement, not guessed from content.

### Fixture A — content-side: a synthetic maximum-density album

- **Adversarial audio, built deliberately**: full-band noise, impulses, maximal entropy — the spirit of
  `uli-adversarial-asset` (which feeds the encoder acceptance corpus) transfers to an album bake.
- Baked as a tracked short fixture at **product density** (~102 kbit/s; the Queen album was 88) via the
  `album_short.toml` / `album-end.toml` derivation pattern, and run on the **meter scene with a
  backdrop** — §12 measured the meter scene as where the stack runs deepest.
- **Host-verified first**: decode every frame on the host, with PV-13's in-decode instrumentation on, to
  confirm the fixture reaches the deepest path at the maximum rate. The host run does not need the crash
  — it needs the depth *record*: fixture peak = measured ceiling.
- **Hardware calibration**: one cart run against the *current* build — it must die fast (seconds to a
  minute, not 14 minutes). If it does not die, either the fixture is not worst-case or the Queen album
  was not representative — both are findings, not failed builds.

### Fixture B — mechanism-side: the hardware hog fixture

§13's hog is content-independent and already sized (3456 B) to breach deterministically on mGBA. Kept as
a **feature-gated fixture** — like `crash-probe`: no product target, no Makefile entry except the
fixture's own:

- Sized so the **current** build crosses within seconds under *real* IRQ timing on *any* audio — silence
  included.
- It proves what Fixture A cannot: that the margin fix holds under real hardware IRQ phase regardless of
  content stress, and that the mechanism itself is demonstrated **on the cart**, not only on mGBA.
- **Sizing rule:** it must exceed PV-13's measured decode peak by the margin the fix is meant to buy —
  pre-fix build fails, post-fix build's recovered budget is what makes it pass. A hog sized by guess
  calibrates against nothing.

### Calibration rule and sequencing

1. **PV-13 first.** Its per-path decode peak is the ceiling the fixtures must saturate and the number
   #321 must buy back. Fixtures built before that measurement are calibrated against a guess.
2. **Build both fixtures; calibrate each once on hardware against the current build.** A fixture that
   never failed on the machine that crashes is not a falsifier.
3. **Every fix iteration is then judged by the fixtures**: one bounded cart pass per fixture, plus a
   product-album run as the representative end-to-end sanity check.
4. **H1's falsification (§8) is thereby upgraded**: canaries intact on calibrated fixtures, plus the
   PV-13 host gate pinning the high-water per build — instead of N playthroughs of a 49-minute album
   whose crash position varies run to run.

### Landed (2026-12-26): the in-decode instrument — step 1

The instrument behind sequencing rule 1 exists: `uli-lite-gba`'s `stack-probe` feature samples SP at
the top of every out-of-line decode body — `decode_frame`, `dec_chan`, `eg_slow`, `huff_slow`, after
each frame's prologue, so the reading includes it — and the app reads the per-path minima through the
`backend` seam (§4.2 rule 2) and prints a `stack:` line after the boot prefill and at the verdict.
`make album-stack-gate` runs the short fixture and bounds the verdict line's `guarantee=` (the deepest
sampled margin minus the 68 B unsampled ASM-kernel band) at `ALBUM_STACK_GUARANTEE_MIN`; the
`crash-probe` artifact carries it too, and the 1 Hz mirror names the codec minima beside the guard
reading. The hand-written kernels' prologues are not sampled — the reported minima are the codec's
Rust frames, and `band=68` is the documented band beside every number.

**The first measurement** (short album, mGBA, 2026-12-26):

```
[album-rom] stack: when=verdict frame=0x03006E58 chan=0x03006DB0 eg_slow=0x03006E38 huff_slow=0x03006E88
       deepest=0x03006DB0(chan) floor=0x03006654 margin=1884 band=68 guarantee=1816
```

What it says, and what it does not:

- **The deepest sampled path is `dec_chan`, 168 B below the decode entry.** The decode's own descent is
  modest on its own; the fatal event is the IRQ frame stacking on top of it — the guard's `+0` touch
  (the vblank handler's fixed frame, §13 fact 2) is unchanged, and it is that combination the hardware
  crosses. The instrument now names the decode half of the sum per build; the IRQ half stays the guard's.
- **`guarantee=1816` B on mGBA** sets the gate's bound: `ALBUM_STACK_GUARANTEE_MIN = 1024` — the
  measured figure less the ~360 B hardware budget (§12: the cart's sampled low-water sits deeper than
  mGBA's) and run-to-run jitter. A frame deepening by several hundred bytes now goes red on the host.
- **The floor moved**: the sampler's code sits in the `.iwram`-pinned functions, so the probe builds'
  `__iwram_end` is 0x03006654 — 76 B above the product's 0x03006608. Diagnostic builds measure
  themselves, not the product's exact geometry; the product build carries none of this code.
- **`huff_slow=never` on the short fixture is the content's fact, not a failure** — the sparse short
  tracks never take the long-code search (the test album does: its mirror printed
  `huff_slow=0x03007240`). §14's fixtures exist to make every path true.

What is **not** landed: the CI pipeline half of #238 (every-push checks, required on `main`). The
gate target is the instrument's witness for now; the pipeline is when #238 closes.

**Follow-ups planned from this PR**, in order:

1. **The CI pipeline half of #238** — run `make album-stack-gate` (and the existing gate set) on
   every push, required on `main`. Until it lands, the gate target is run by hand and #238 stays
   open; this is the only piece of #238 this PR does not deliver.
2. **§14 Fixture B — the hardware hog**, feature-gated, resurrected from §13's `crash-on-purpose`:
   sized from *this* instrument's per-path peak (the `dec_chan` figure above is the ceiling), so the
   **pre-fix** build crosses the floor within seconds on any audio — silence included — under real
   IRQ timing. Calibrate once on hardware against the current build; a fixture that never failed on
   the machine that crashes is not a falsifier. **Landed 2026-12-26, and the cart calibration was
   confirmed the same day** — the note at the end of this file.
3. **§14 Fixture A — the synthetic maximum-density album**: short, tracked, at product density
   (~102 kbit/s, `ULI2_KBPS_FLOOR`), meter scene + backdrop, adversarial audio (full-band noise,
   impulses, maximal entropy) so every sampled path — including `huff_slow`, which the short
   fixture never takes — runs at its maximum rate. Its ceiling is this instrument's per-path peak;
   host-verify the deepest path at the maximum rate before it ever touches a cart, then calibrate
   once on hardware against the current build.
4. **#321 — the margin work**, now sized: buy back depth (shrink the deepest decode frame, move
   cold state out of IWRAM) until the calibrated fixtures pass. Every relocation is a measured A/B
   per gotcha 13 plus a memory-gate re-run; every iteration is judged by one bounded cart pass per
   fixture plus a product-album run — not by playthroughs of a 49-minute album whose crash position
   varies run to run.

The Queen album is demoted by all of this: it stays the representative end-to-end sanity check, no
longer the primary falsifier.

### Landed (2026-12-26): Fixture B — the hardware hog

Follow-up 2 exists as a permanent, feature-gated fixture: `stack-hog`
(`examples/album_player/src/album_play_main/stack_hog.rs`), §13's hog promoted from one-off
scaffolding into the artifact §14's sequencing rules require before #321 starts. The hog — 3,456 B,
§13's measured breach value, `BYTES` — is held live across the ULI2 decode in
`Producer::next_frame_planar`, the one per-frame decode chokepoint the boot prefill and steady
playback both go through. The fixture is the short album with `replay-script-a` + `product-start`
(the `album-stack-gate` shape: the breach is hog-driven and content-independent, and the short
fixture keeps the loop to a minute) plus both diagnostics — `crash-probe` for the cart's
screen-as-log, `stack-probe` for the per-path minima beside it. Never a product: `make
album-stack-hog-rom` / `album-stack-hog-test` are the only builds that turn it on, and a
`stack-hog` build without `backend-uli2` is a compile error that names the rule.

The mGBA leg witnesses both halves of the fixture's claim, in the first decode window:

```
[album-rom] hog: seat=3456 entry=0x03006620 floor=0x03006654 margin=-52 — the fixture's decode entry vs __iwram_end (first frame only)
Error: Failed with fatal message: Jumped to invalid address: 480D480C
```

- **The seat.** §13's 3,456 B seated the entry 56 B *above* the product's floor (0x03006608); this
  build carries `stack-probe`, whose sampler code sits in the `.iwram`-pinned decode bodies and
  lifts the floor to 0x03006654 (+76 B, §14's first measurement), so the same hog seats the entry
  **52 B below the floor** — the breach is seated before any decode path runs, whatever the content.
  `album-stack-hog-test` asserts exactly that (`margin <= 0`) and that the run never reaches its
  verdict; a pass is a dead run.
- **The death.** The raw `Jumped to invalid address: <a data value>` of §1/§13 — `480D480C` is table
  bytes, not code: the smashed codec's control flow left for a data value. 17 lines of log, zero
  probe frames — §13's shape, deterministic on mGBA. (§13's run re-entered `main()` and the §10.2
  gate caught it by name; where a smash lands depends on what the corrupted control flow hits first,
  and both shapes share the root cause.)

**The cart calibration is landed (2026-12-26, the reporter's cart).** `album-stack-hog.gba` crashes
**basically instantaneously**: the UI renders, but interaction is never possible, and no audio
plays. That is the fixture doing exactly what §14 asked of it — the breach seats in the first decode
window (the boot prefill), ahead of the audio chain arming and of any input the main loop would
sample, so the current build fails on the machine that crashes within seconds, and the observation
matches the mGBA seat line exactly. §14's calibration rule is met: *a fixture that never failed on
the machine that crashes is not a falsifier* — this one has now failed on both machines.

**What is not landed**: the **post-fix pass** — #321's margin work buys the ~1.4 KB of mGBA depth
the hog sits past (plus the ~360 B hardware budget, §12), and the recovered budget is what makes the
same fixture survive. Until then this fixture is a red gate on the current build — by design: that
redness is the bar #321 is measured against, now witnessed on a cart as well as on mGBA.
### Landed (2026-12-26): the IRQ half of the transient — #321's first piece

The margin work's first piece was to size the fatal total before cutting it, and the sizing found
two things: a geometry that rules out the obvious lever, and an instrument gap that had to close
first. Both are landed; the cut is picked from the attributed numbers, not before them.

**The geometry (measured, product build, disassembly of `album-stack-gate`'s ELF).** Every frame
on both halves of the fatal total, in bytes:

| half | frame | frame size |
|---|---|---|
| decode | `GbaDecoder::decode_frame` | 196 (push 40 + `sub sp, #156`) |
| decode | `dec_chan` | ~172 (push 40 + `sub sp, #132`) |
| decode | `eg_slow` | 32 (push 8, no locals) |
| decode | `huff_slow` | 16 (push 4, **no locals** — all in registers) |
| decode | `uli_fft_arm_v5` | 68 (= `ASM_BAND_B`; push 36 + `sub sp, #32`) |
| decode | `uli_lite_gba::ola` | 56 (push 40 + `sub sp, #16`) |
| decode | `ola_kernel` (ROM text) | ~120 (push 20 + push 20 + `sub sp, #92`) |
| IRQ | trampoline (`InterruptHandler`) | 20 |
| IRQ | dispatch glue | ~16 |
| IRQ | `vblank` handler | 56 (push 20 + `sub sp, #36`; the inlined `present` bodies live inside it) |
| IRQ | `keys::Sampler::sample` | 24 (push 20 + `sub sp, #4`) |
| IRQ | `feeder` handler | 88 (push 20 + `sub sp, #68`) |

Two consequences, both measured rather than assumed:

1. **There is no fat frame to shrink.** The deepest decode frame is 196 B; the escapes that dense
   content takes are the two *thinnest* functions on the path (16–32 B). The composite static worst
   — decode entry chain ≈ 196 + 172 + 16 + synthesis ≈ 600 B, IRQ chain ≈ 124 B stacked on top —
   is ≈ 720 B against a product decode entry ≈ 2.2 KB above the floor (PV-13's `frame` sample
   +2052 B plus the 196 B prologue). The
   "shrink the deepest frame" lever (§14's first-listed cut for #321) has nothing fat to bite on,
   and the relocation lever is closed by measurement too: everything in `.iwram` is hot (the
   Huffman/MDCT tables and the codec's kernels — gotcha 13's +8.2-points disaster was per-frame
   state moved the same direction). What is left is the term nobody could name per build until
   now: how deep the transient actually goes when an IRQ lands on a deep decode, on the content
   that crashes.
2. **§13's 1,416 B does not decompose into the static frames.** 1,416 B below the decode entry is
   ~700 B more than the static composite predicts. The excess is IRQ-phase stacking the per-path
   minima never saw (PV-13's four points are decode-body samples; `crash-probe`'s `min_sp`
   collapses four contexts into one number) and the diagnostic machinery of §13's one-off build.
   The instrument below names the IRQ half per build so the excess is attributed, not argued.

**The instrument: `stack-probe` gains the two IRQ handler entries.** Ids 4 (`vblank`) and 5
(`feeder`) join the four decode ids in `crates/uli-lite-gba/src/stack_probe.rs`; the app's two
handlers sample their entries through the seam (`backend::uli2::stack_probe::sample`, the only
place above `src/backend/` that may name the codec crate). Two writer contexts, disjoint slots —
the decode ids in main-loop context, the handler ids in IRQ context — so each slot keeps its
single writer, and the reader's aligned volatile reads are atomic on ARM7TDMI. The seam exports
the ids because a `stack-probe` build need not carry `backend-uli2`; the handler cfgs name both
features, as the crash-probe mirror does. The print line now carries all six minima plus
`transient=` — the sampled high-water across all six slots, the conservative composite of the
fatal total; the unsampled handler tails (vblank ≈ 80 B below its entry: the sampler's frame;
feeder ≈ 16 B) and the ASM band are priced here, in this table, not folded into the printed
number. `deepest`/`margin`/`guarantee` stay decode-only (PV-13's pinned quantities, gate bound
unchanged, `guarantee` stays end-of-line so the gate's sed is untouched); the crash-probe HUD
mirror carries the two new minima beside the four decode ones, because a cart has no `println`
and the screen is the log.

**First numbers (short fixture, `album-stack-gate`, 2026-12-26):**

```
stack: when=prefill frame=0x03006E58 chan=0x03006DB0 eg_slow=0x03006E38 huff_slow=never vblank=0x03006ECC feeder=never ... guarantee=1816
stack: when=verdict frame=0x03006E58 chan=0x03006DB0 eg_slow=0x03006E38 huff_slow=0x03006E88 vblank=0x03006E3C feeder=0x0300727C ... transient=1884 guarantee=1816
```

The vblank entry's floor-relative minima are +2024 B (verdict) and +2168 B (prefill); the feeder
+3112 B; `huff_slow` (verdict) +2100 B. On this sparse fixture the decode half remains the deepest of the six (`chan`, +1884 B)
and `transient=` equals `margin=` — the IRQ side never landed deeper than the decode side in this
run, which is the content's fact, not a bound: `transient=` is a sampled high-water, and the
bound arithmetic (handler entry − tail) is this section's table.

**Dense-content attribution (the product album — "Bioluminescent", 4 tracks, 18,915,328 samples;
the gate build's shape plus `deep-audit`, which left the floor identical, 0x03006654; `replay-script-a`
+ `product-start`, full run to `verdict PASSED`, `underflows=0`, 2026-12-26):**

```
stack: when=verdict frame=0x03006DA8 chan=0x03006D00 eg_slow=0x03006D88 huff_slow=0x03006DD8 vblank=0x03006DD8 feeder=0x03007174 deepest=0x03006D00(chan) floor=0x03006654 margin=1708 band=68 transient=1708 guarantee=1640
```

Floor-relative: `chan` +1708 (deepest), `eg_slow` +1844, `frame` +1876, `huff_slow` +1924, `vblank`
+1924, `feeder` +2848. Two findings, both per-build facts rather than bounds:

1. **The densest content this machine has does not deepen the transient.** `huff_slow` — the
   long-code escape the sparse fixtures never take — runs here at +1924 B, shallower than `chan`'s
   +1708; the decode half's bound is the same quantity PV-13 pins, not a new one. The IRQ half
   never landed deeper than the decode half on any frame of this run either: the vblank entry's
   floor-relative +1924 B means the deepest vblank of the run interrupted code at ≈ +1960 B
   (entry + the 36 B trampoline/dispatch), and its ≈ 80 B tail still stops above the decode
   minimum. `transient=` equals `margin=` on both builds — the fatal total's sampled deep end is
   the decode half.
2. **§13's 1,416 B stays unattributed — and that is now a bounded statement, not a mystery.**
   Neither half of the total reaches the depth §13's one-off measured, on any content this machine
   has: the excess was the hog build's own diagnostic machinery (the `seated_entry` print's
   formatting frame, the crash-probe HUD) stacked on Queen content's escapes, deeper than anything
   here exercises. What the instrument now says per build is the part that is reproducible: on the
   product build the decode half peaks at `chan` with `guarantee=1640` B (dense) / 1816 B (short),
   and the IRQ half stays above it. #321's first cut is picked against these numbers plus the
   hardware budget (§12's ~360 B), not against a one-off's 1,416; the fixture bar is unchanged —
   the hog build still dies in the first decode window, red by design, and the margin it needs is
   the recovered budget, whatever cut buys it.

The hog's seat re-measures at `margin=-60` (entry 0x03006618, same floor 0x03006654) on the build
that carries this instrument: the 8 B shift from −52 is code-placement jitter, and the seat is
build-dependent while the breach is not — the gate's `margin <= 0` assertion holds and the dead run
is unchanged. (The stale "cart calibration is the remaining half" echo in
`album-stack-hog-test` is corrected in the same change; the calibration landed with #328, and the
remaining half is #321's post-fix pass.)

### Landed (2026-12-27): #321's first cut — one table to `.ewram` (the `ewram-tables` arm)

The geometry survey that preceded this cut closed the two levers §14 first listed: there is no fat
decode frame to shrink (the dense escapes take the two *thinnest* functions on the path — `huff_slow`
16 B, `eg_slow` 32 B — against `decode_frame`'s 196 B and `dec_chan`'s ~172 B, and the composite
static worst is ≈ 720 B against a ≈ 2.2 KB decode-entry margin), and the relocation lever is closed
by measurement too: everything left in `.iwram` is hot (gotcha 13). What the survey did *not* price
is the synthesis tables — ~10 KB assumed hot because the C reference keeps them in IWRAM. It is the
one block with slack, so this cut prices it.

**The arm.** A fourth placement arm in `uli-lite-gba` (`ewram-tables`, now the default): TW stays in
`.iwram` (the measured hot table — ~6.2 cycles per twiddle load outside it, cd2a771; only 2,016 B),
and **PRE alone** (2,048 B) moves to `.ewram`. POST/WIN/PERM stay in `.iwram`. The arm is precedence-
ordered behind the explicit `iwram-tables` and `iwram-tw` arms, so both older A/B arms still reproduce.

**The price, measured per table** (same-image A/B, `uli_bench` fixture corpus, worst `prod8` frame;
each arm is the all-`.iwram` baseline with exactly one table moved):

| table | size | EWRAM penalty (c/frame) | c per byte |
|---|---|---|---|
| PRE  | 2,048 B | +5,120 | 2.5 |
| POST | 2,048 B | +5,120 | 2.5 |
| WIN  | 2,048 B | +5,120 | 2.5 |
| PERM |   512 B | +1,024 | 2.0 |
| all four | 6,656 B | **+16,384** | — |

The decomposition is self-consistent (3 × 5,120 + 1,024 = 16,384 = the all-four arm's measured
delta). Against the product's 13,516 c of headroom to the 95% cap (235,520 → 249,036): all four
would push the frame to **96.1% and bust the cap**; PRE alone costs +5,120 c and is the **smallest
subset that clears both bars** — ≥ 2× the stack requirement and ≥ 2 points under the cycle cap.
(EWRAM is also cheaper than cartridge for these tables — the all-four-EWRAM arm beat the
PRE-EWRAM-rest-in-ROM arm — so a moved table belongs in EWRAM, not back in ROM.)

**What it bought (all measured on the merged-tree build, 2026-12-27):**

- **Memory gate** (`make album-rom`): `.iwram` 26,120 → **24,072 B** (−2,048 = PRE), of 32,768;
  stack budget 6,392 → **8,440 B**. `ewram` 132,280 / 262,144.
- **Producer frame** (`make album-test`, product album, ULI2 arm): 235,520 → **241,152 c (+5,632)
  = 92.0%** of the 262,144 period — under the 249,036 (95%) cap with 3.0 points of margin.
  `underflows=0`, `coalesced=0 late=0`, every content proof MATCH, `verdict PASSED`.
- **The hog fixture — the post-fix pass, §14's bar.** The unchanged 3,456 B seat that breached by
  60 B now clears the lifted floor: `hog: seat=3456 entry=0x03006618 floor=0x03005E54 margin=1988`
  (floor rose exactly PRE's 2,048 B, 0x03006654 → 0x03005E54), and the seated decode path **reaches
  `verdict PASSED`** where it died in the first window before. `guarantee=1528` ≥ the 1,024 bound.
  The gate's assertions inverted with it — from *witness the breach* (`margin <= 0`, dead run) to
  *guard the fix* (`margin > 0`, verdict reached) — so a revert of this arm re-seats the breach and
  reddens `album-stack-hog-test`. The seat is never re-sized: `BYTES` stays at §13's measured 3,456 B.
- **Bit-exactness**: the bench's int8/int16 pins PASS on every arm (placement cannot change decoded
  output; the pins witness it on-target), and `album-test`'s content proofs MATCH.

**What this is not.** It is the first cut of the margin work, not the whole of it, and not a claim
that every cart is now safe: it buys back 2,048 B against a ~852 B cart-calibrated requirement
(2.4×). **Cart pass confirmed 2026-12-27** — the reporter ran `album-stack-hog.gba` from this cut
on a real cart: the instantaneous pre-fix crash is gone, audio plays through to the end, and the
screen reaches `PASSED` — §14's post-fix bar met on the machine that calibrated the breach (#328).
The fallback below stays recorded as a contingency, not a pending step. If a *different* cart still
crashes, the measured follow-up is **PRE+POST** (4,096 B, +10,240 c, product
93.8% — still under the cap, 1.2 points of margin); PRE+POST+WIN busts it (95.7%). The optional
`.iwram` shock absorber remains deferred — mitigation, not a fix. §14's sequencing holds: the fixtures
are the bar, and this cut clears the one calibrated to die. **The full per-instance triage of the
placed image — every `.iwram` instance, its footprint, its measured placement sensitivity, and the
fallback order (PERM → POST → stop) if a cart still crashes — is recorded in the next subsection,
"Triage: every `.iwram` instance".**

### Triage: every `.iwram` instance, and the fallback order if a cart still crashes (2026-12-27)

The first cut moved PRE because it was the only instance where the stack bar demanded a move and
the cycle budget could absorb it. That was not a guess about the rest of the image — a full
inventory of every `.iwram` placement in the product build was triaged against the measurements of
record, and the result is the reason no further move is proposed. Placed footprint at this cut:
**24,072 B** of the 32,768 B region (`nm` on `album-player.gba`, sizes summing exactly), leaving
**8,440 B** of stack (`__iwram_end` 0x03005E08 → the BIOS SP 0x03007F00; the last 256 B of the
region are BIOS-reserved and never allocated).

**Tier 1 — synthesis tables (the only movable class, each priced by the same-image A/B):**

| instance | B | cost to move to EWRAM | ruling |
|---|---|---|---|
| PRE | 2,048 | +5,120 c (2.5 c/B) | **moved** — this cut |
| PERM | 512 | +1,024 c (2.0 c/B) | keep; cheapest c/B of the five, but 512 B is a sliver of stack — first fallback only |
| POST | 2,048 | +5,120 c (2.5 c/B) | keep; **the documented fallback** (PRE+POST → 93.8%, 1.2 points under the cap) |
| WIN | 2,048 | +5,120 c (2.5 c/B) | keep; PRE+POST+WIN busts the cap (95.7%) — past the fallback |
| TW | 2,016 | ~6.2 c per twiddle load (cd2a771); FFT is 36.3% of the frame | **never move** — the most cycle-sensitive item in the image |

**Tier 2 — hot decoder data (large footprints, worst sensitivity; never move):**

- `HOT` (`HotState`, **8,192 B** — a third of placed IWRAM): C-3 — in EWRAM *every coefficient
  write and the M/S pass* pay 16-bit wait states. Its size is `const`-asserted in
  `uli-lite-gba/src/lib.rs` precisely so this budget is not re-litigated silently. The nearest
  measured relocation analog (gotcha 13, `Producer`/`Source` to EWRAM) cost **+21,504 c on the
  worst producer frame, +8.2 points of the ULI2 period** — that alone would eat the entire headroom
  to the 95% cap. Footprint is not the argument here; this is the trap the inventory exists to
  name.
- `CLASS` (`ClassTables`, 560 B): moving it EWRAM→IWRAM measured −897 c mean / −2,498 c at the
  densest frame (P2); `rq` is read per nonzero coefficient. 560 B is not worth ~1–2.5k c/frame.
- `Q3` + `CLZ6` (145 B combined): decoder lookup tables, part of the hot 148 B (U6). 145 B buys
  ~nothing of stack; even a costless move would be pointless.
- `COMMITTED` (`position.rs`, **4 B**): written by the audio IRQ; in IWRAM deliberately, because
  an EWRAM read-modify-write carries wait states *inside an interrupt handler*. 4 B is noise.

**Tier 3 — code in `.iwram` (8,132 B; never move, as a class):** cartridge fetch at WAITCNT 4/2
measured **2.5× the same code in IWRAM** (the project's first root-cause finding — price placement
before asm), and EWRAM fetch is wait-state-charged too. This class is the decode chokepoints the
crash lives in: `dec_chan` 3,820 B, `decode_frame` 1,508 B, `eg_slow` 788 B, `uli_fft_arm_v5` 780 B,
`ola` 312 B, `huff_slow` 208 B, `uli_ola_s8/s16` 160 B each, `uli_post_arm` 84 B, `uli_pre_arm` 76 B,
`uli_ms_arm` 68 B, two long-branch thunks 12 B each — plus the agb runtime (~412 B:
`InterruptHandler` 144 B, the memcpy/memset family ~264 B, `program_counter` 4 B), which runs on
every IRQ frame and is upstream code regardless. Every asm kernel in this class *is* a measured win
(v5 −9,516, ola −3,836, post −3,061, pre −2,569, ms −2,289 mean); moving code out of IWRAM has no
measured upside anywhere in this project's history.

**Tier 4 — not in the product image (no action):** the FLAC path's `iwram-pin` tables
(`LEADING_ONES`/`CTZ8`/`REV8` 256 B each, `BRUIJN_INDEX` 32 B — a different ROM's budget, gated off
by default), the `flac_spike`/`uli_bench`/`uli_player` instrument copies, and `obj-shadow-iwram`'s
`SHADOW` (measurement arm, never product).

**The frontier, stated once.** The stack bar needed ~852 B bought back; PRE alone delivered 2,048 B
(2.4×) at 92.0% of the period, 3.0 points under the cap. Every remaining instance is measured-hot
data, code, or too small to matter — there is no instance left where removal is both
footprint-significant *and* cycle-cheap. If a cart still crashes, the fallback order, cheapest stack
per cycle first, is:

1. **+ PERM** — +512 B for +1,024 c → ~92.4% (cheapest c/B; tiny yield, so it is a stop-gap, not a plan)
2. **+ POST** — +2,048 B for +5,120 c → **93.8%** (the documented next step; 1.2 points of margin remain)
3. **Stop.** PRE+POST+WIN (95.7%) trades playback for stack. Past that the remaining lever is the
   deferred `.iwram` shock absorber — mitigation, not a fix — or the honest conclusion that the
   hardware case is out of budget.

Each fallback iteration is one bounded pass, not a cart bisect: the arm is the same `tables`-module
feature pattern in `uli-lite-gba` (PRE+POST needs one more `link_section` flip), and
`album-stack-hog-test` + `album-stack-gate` (`guarantee=` ≥ 1,024 B) re-price it on mGBA before it
goes to a cart.

**Scope: ULI2 only, by construction and by gate.** The whole fix — and any fallback in the order
above — lives inside `uli-lite-gba`, which the FLAC arm's dependency graph does not contain at all
(`backend-uli2` is the only feature that pulls it in; the FLAC arm's `flac-lite`/`flac-lite-gba`
path never saw the stack crash). So no placement change here can touch the FLAC arm's `.iwram`, and
the FLAC arm's layout stays exactly as measured. `album-geometry-test`'s **codec-separation leg**
asserts the split in both directions on every run — the FLAC arm's `cargo tree` must contain **no**
`uli-lite-gba`, and the ULI2 (default) graph must contain it, so the negative leg cannot pass
vacuously if the dependency were ever dropped from both arms. A future edit that links
`uli-lite-gba` into a shared or FLAC-reachable feature goes red there, by name.

### The stack-budget gate — a build-time refusal against geometry drift, and why it is not album-scoped (2026-12-27)

A sharp review of #321 asks the right question: moving PRE buys *margin*, not a *bound* — nothing at
runtime stops a stack from crossing `__iwram_end` again. The GBA has no MPU, no guard pages, no
canaries, and agb runs IRQ handlers on the interrupted code's SP (no separate IRQ stack). What
bounds the stack is a **static** fact — the call graph is a DAG of fixed-size frames, so the worst
case is a constant of a few kilobytes, independent of album, track count or content (§14 above:
content picks *which* branches run and *how often*; it never deepens the descent — the hog breaches
on silence). The question this gate answers is therefore not "will *this album* overflow IWRAM" —
no album can; the bake writes no `.iwram` (assets/layout/glyphs land in ROM, EWRAM, VRAM) — but
"**has this build's geometry eaten the stack's room?**", which is checkable at build time, on every
album, with no emulator.

**The gate.** Every `album-rom` build (hence every album, either codec) computes, from the same
`size -A` listing the memory gate already reads:

```
stack budget = 0x03007F00 − __iwram_end        (SP the BIOS hands over; the region's last 256 B are BIOS-reserved)
```

and refuses by name if the budget falls below `ALBUM_STACK_BUDGET_MIN` = **4,608 B** — the declared
worst-case stack composite, rounded up to a 64 B multiple, sourced entirely from measurements of
record:

| term | B | source |
|---|---|---|
| `main`'s frame (product) | 2,432 | measured 2026-12-07, W3.4a |
| decode descent D below the decode entry | 1,416 | §13/§14, `stack-probe` |
| IRQ amplification (agb push + vblank/feeder tails) | ~200 | §14 "IRQ half" |
| unsampled ASM-kernel band | 68 | `album-stack-gate`'s own term |
| hardware budget + jitter | ~360 | §12 (the cart's sampled low-water sits ~360 B deeper than mGBA's) |
| **composite** | **4,476 → 4,608** | |

Current geometry: `.iwram` 24,072 B, floor `0x03005E08`, **budget 8,440 B** — 3.8 KB above the
floor. The pre-#321 geometry (26,120 B placed) would have answered budget 6,392 — also above it,
and correctly so: the product's measured worst case fit pre-fix on mGBA; the crash was the hardware
IRQ-phase event the hog fixture *states*, and the hog is a fixture worse than the product, not a
product claim. This gate's job is the drift in between: a table moved back into `.iwram`, code
added to the hot section, a frame that grows the placed region — any of which shrinks the budget
toward the composite and goes red **before** anything runs.

**What it cannot see, and why the runtime gates stay.** The map knows placed geometry, not frame
sizes: a frame that grows inside an already-placed function may not move a section byte. That drift
is `album-stack-gate`'s (`guarantee ≥ 1,024`, mGBA) and the hog fixture's (the worst composite,
stated, content-independent). The two layers are complementary, not redundant: **this** refuses
geometry drift for free on every build; **those** catch depth drift the map cannot. The composite
is a measurement product, so it moves only by a fresh `stack-probe` reading — the refusal text says
so, and forbids lowering the floor to fit.

**Falsification (2026-12-27, recorded):** a 4,096 B `#[used]` stub placed in `.iwram` (the
`#[used]` is load-bearing — an unreferenced static is dropped by `--gc-sections`, and the first
falsification attempt passed green for exactly that reason) moved the floor to `0x03006E08` and the
budget to 4,344 B; `make album-rom` exited 2 with the rule named. The stub was removed; the clean
tree answers budget 8,440 B, exit 0.

### Landed (2026-12-28): the product-album end-to-end cart pass — the Queen album

§14's sequencing rule 3 judges every fix iteration on three legs: one bounded cart pass per
fixture, **plus a product-album run as the representative end-to-end sanity check**. Fixture B's
cart pass is recorded above (#328, pre-fix crash → post-fix `PASSED`). This records the third leg.

**The run.** The reporter baked the Queen album (*A Night at the Opera* — the crashing album of
§1/§11/§12, 14 tracks, 49:37, ULI2 88 kbit/s, `[viz]` streams + `pirate-bg` backdrop) on the
post-#321-cut build (the `ewram-tables` arm: PRE to `.ewram`, stack budget 8,440 B) and played it
**end to end on the real cart**. Result: **no crash** — none of the §1 signatures (green, blocks,
frozen frame, garble) appeared across the full album, and the audio played throughout. On the
machine that crashed, with the content that crashed it, the fix holds end to end.

**What this does and does not establish.** Per §8's falsification rule the crash's named observable
flipped FAIL→PASS on the right machine — the sanity check passes. Per §14's own framing this is the
*representative* check, not the primary falsifier: it does not replace the calibrated fixtures (a
pass on the Queen album alone was never the bar — §12's capture took 14.26 minutes and varied
run to run), and it does not retire Fixture B, whose red-by-design/reverted-breach role is unchanged.

**The open observation: a ledger mismatch.** The run did **not** pass the ledger — as reported by
the reporter, minor and **not audible** while listening to the album end to end. It is recorded
here as an observation, not a crash finding: the stack mechanism's observables (guard, HUD,
crash signature) are absent, and §13/§14 attribute the crash to the decode stack, not the ledger.
**Not yet diagnosed:** which ledger row mismatched; whether the run involved skips or revisits
(a straight play of this 14-track album is 14 visits, below **#310**'s 24-visit threshold — so
#310, the visit-log row corruption, is only a candidate if the run exceeded it); and whether the
mismatch reproduces on mGBA, where the `println!` mirror makes the ledger readable. Those are the
first facts to capture. Until then this is a separate defect to triage, and the crash fix's
record stands on the no-crash result above.
