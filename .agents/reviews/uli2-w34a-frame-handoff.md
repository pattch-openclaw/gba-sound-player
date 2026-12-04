# Handoff — the ULI2 album ROM's stack frame (W3.4a, 2026-12-04)

Agent work note, not a product record. The dated measurements that belong in the codec's ledger
are already in `crates/uli-lite/PLAN-OF-RECORD.md` → "W3.4a: the frame, not the placement" and
`ALBUM-PLAYER.md` §10.2; this note is the *starting point for a fresh session*, with the dead ends
marked so they are not walked again.

State: branch `feat/uli2-w3.4a-rom`, PR **#228** (open, `CLEAN`), last commit `af48ffa`, tree clean.

---

## 1. The problem, in one paragraph

`make album-rom BACKEND=uli2` builds a fixed `.gba` and the push starts the album, but the image
**cannot run**: `examples/album_player/src/album_play_main.rs`'s ROM main allocates a stack frame **larger than the IWRAM the
ULI2 arm leaves for the stack**, so the stack lands inside the placed `.iwram` statics and the first
large write smashes a return address. Before the guard existed this looked like
`Jumped to invalid address: 1211100A` (a value that changed between builds). It is now a named halt:

```
[album-rom] FAIL the stack does not fit above .iwram: sp=0x03005368 iwram_end=0x03006608,
so this frame is 4768 B into the placed statics
```

`make album-uli2-rom-test` recognises that line and exits 1 with a `BLOCKED` explanation. **The gate
is red on purpose and is the instrument.** The shipped FLAC arm is unaffected (its `.iwram` is
2,040 B, leaving ~30 KB of stack) and is green.

## 2. The memory model you need first (measured, not assumed)

| fact | value |
|---|---|
| IWRAM | 32 KiB, `0x03000000`…`0x03007FFF`; the BIOS reserves the top 256 B |
| BIOS `SP` at entry | **`0x03007F00`**, and agb's crt0 never moves it |
| ⇒ stack budget | `0x03007F00 − __iwram_end`; **`.iwram` and the stack are one pool** |
| EWRAM | 256 KiB at `0x02000000` — `.ewram` (init data), `.bss`, and the heap (`agb_alloc`) |
| VRAM | 96 KiB — tiles/maps/palettes (not involved here) |
| a Rust *local* lives | on the **stack**, i.e. in IWRAM; nothing local is ever in EWRAM |

ULI2 arm today: `.iwram` **26,120 B** (`HotState` 8,192 + `ClassTables` 560 + synthesis tables 8,672
+ the codec's ARM kernels ≈ 7,900 + agbabi ≈ 550 + 4 B app) → **6,392 B of stack**. The frame is
**11,160 B**. Overrun **4,768 B**.

The guard is at the top of `examples/album_player/src/album_play_main.rs`'s `#[agb::entry] fn main`
(search `FAIL the stack does not fit`), and it is the cheapest frame instrument in the tree: build
the ULI2 image and run it headless; it prints `sp`, `__iwram_end` and the overrun in bytes.

## 3. Why this is *not* the codec's placement (the finding that reframes everything)

| ROM | `.iwram` | stack left | `main` frame | stack high-water |
|---|---:|---:|---:|---:|
| `examples/uli_player` (the player; U5 hardware runs) | 26,116 | 6,396 | **1,344 B** | — |
| `examples/uli_bench` (measurement vehicle; the U4 numbers) | 25,984 | 6,528 | **1,744 B** | **768 B** (canary) |
| album app, FLAC arm | 2,040 | 30,472 | 11,160 B | — |
| album app, ULI2 arm | 26,120 | **6,392** | **11,160 B** | — |

Both harnesses use the **same IWRAM placement** (`examples/uli_bench/src/main.rs:151-172`: `PRODUCT_HOT` and
the class tables in `.iwram`, ~94 KiB of Huffman tables in `.ewram`; moved back to IWRAM on
2026-11-15 once the stack figure was corrected) and both fit because **every multi-KiB object they
own is a module static** and their frames are 1.3–1.7 KiB.

The album app is the outlier, and it has been all along: it fitted only because FLAC's `.iwram` is
2,040 B. **The switchover introduced nothing.** This project has met this class three times and the
recorded remedy was always smaller frames + statics, never a placement change:
`crates/uli-lite/RECORD.md:1311-1318` (PR B hung at `pc=0x00000004` when `HotState` in `.iwram` left
~14 KiB for a path needing 15 KiB and the stack ran into `PRODUCT_HOT` and the thunks) and
`crates/uli-lite/RECORD.md:2505-2515` (the kernel twin's scratch moved "from `run()`'s stack to EWRAM statics").

## 4. Where the 11,160 B actually is (phase table, measured by stubbing)

| build | frame | ⇒ |
|---|---:|---|
| everything | 11,160 B | start |
| report block removed (604 lines, `examples/album_player/src/album_play_main.rs:4920-5524`) | 10,480 B | report = **680 B** |
| loop body stubbed (438 lines, `album_play_main.rs:4481-4919`) | 10,928 B | loop = **232 B** |
| **boot half only** (`examples/album_player/src/album_play_main.rs:4081-4480`) | **9,352 B** | **boot = 92 %** |

`main` spans `examples/album_player/src/album_play_main.rs:4081-5524` (1,443 lines, 55 `println!`, 11 of them in the loop). The boot half's *data*
is only ~3 KB — `Producer` 1,464 (which owns `Source` 1,384 in the ULI2 build), `Pauses` 196,
`Tilesets` 96, `Painted` 60, `Ui` 24, `Album`/`Track`/`View` ~100. **≈6 KB of the boot frame is
unattributed.** That is the open question.

Measured type sizes (for arithmetic): `Writes` 3,608 · `Surface` 828 · `Producer` 624 FLAC /
1,464 ULI2 · `Source` 520 / 1,384 · `Visits` 416 · `Skips` 716 · `Advances` 776 · `Pauses` 196 ·
`Ui` 24 · `Painted` 60 · `Tilesets` 96 · `focus_log` 384 · `Paint` 28 · `Watch` 32 · `View` 40.

## 5. What has been tried and **rejected, with numbers** (do not re-walk these)

| variant | frame effect | compute effect | verdict |
|---|---:|---|---|
| Cold buffers → EWRAM heap: `Writes`, `Surface`, the three ledgers, `focus_log` (**in the branch now**) | 14,648 → 11,160 B | **−7,168 c** on the worst pass, +1,024 c on the producer frame (noise) | **keep** |
| The same move *including* `Producer`/`Source` | more | **+33,792 c** worst pass, **+21,504 c** producer frame = **+12.9 / +8.2 points** of the 262,144-cycle ULI2 period (86.27 % → 94.47 %, against the 95 % rule) | rejected, reverted |
| `Box::new(T::new())` → `static mut T = T::new()` for the same cold buffers | **−1,024 B** | **+13,312 c** worst pass, reproduced twice | rejected, reverted |
| `#[inline(never)]` on `Uli2Source::open_at`, `GbaDecoder::new`, `UliSource::new` | **0 B** | — | they were not inlined |
| `[profile.release.package.album-player] opt-level = 2` | 148 B | app codegen change | not worth it |
| Extract the report block | 680 B | — | insufficient alone |
| Extract the loop body | 232 B | — | insufficient alone |
| Drop `iwram-tables` (+8,672 B of headroom) | would fit | ~23.5 k c/frame ≈ **+9 points** (387,879 ↔ 411,431 measured) | breaks the 95 % rule |

**The law this produced, now in `AGENTS.md` gotcha 13:** a relocation costs what the data's *access
class* costs, not what the memory costs. Cold (event-scoped) data is free in EWRAM; per-frame state is
+8.2 points.

## 6. The open question, and how to answer it

**What is the ≈6 KB in the boot half?** Ranked hypotheses:

1. **`agb` boot temporaries.** `Gba` (size never measured — do that first: print
   `core::mem::size_of::<agb::Gba>()`), `gba.graphics.get()`, `surface::Painted::new(&mut gfx, …)`
   (which *allocates backgrounds* inside `gfx`), and the two `agb::interrupt::add_interrupt_handler`
   calls (agb boxes the closure; the `vblank`/`feeder` closures capture).
2. **The `#[agb::entry]` wrapper's frame.** The guard runs in `__agb_main_func…inner`; the outer
   wrapper builds `Gba` by value (`Gba::new_in_entry()`) before calling it, so the SP the guard reads
   includes the wrapper. If `Gba` is several KiB this is most of the mystery.
3. **LLVM not colouring stack slots across the function** (one frame sized for the whole 1,443-line
   body). If so, per-phase function extraction is the fix *and* must be applied to the boot half.

Instruments, cheapest first:

- **Print sizes**: a temporary `agb::println!` of `size_of::<T>()` for `agb::Gba`, `Painted`, and each
  boot local — one build, one run (~2 min). This alone may name the culprit.
- **Canary**: paint `[__iwram_end, sp)` with `0xA5` at the top of the main body, then scan for the
  lowest clobbered byte after each boot step and print the high-water per step (the pattern is in
  `crates/uli-lite/RECORD.md` → "stack prod high-water", and `examples/uli_bench/src/main.rs:645,652`). This gives a
  per-call profile rather than one number.
- **`-Zemit-stack-sizes`**: rustc emits `.stack_sizes`, but agb's linker script (`gba.ld`, generated
  in `target/…/build/agb/*/out/`) does not map that section, so it is dropped — adding
  `.stack_sizes : { *(.stack_sizes) }` to a local copy is possible but the script is vendored; try the
  two above first.

## 7. The proposed fix (not yet done)

**Decompose the boot half into cold functions**, one per boot phase — e.g. `boot_surface()` (clock,
tilesets, `Painted`, panes) and `boot_audio()` (manifest parse + pins, `open_source`, `start_track`,
prefill, prime), plus the `Gba` acquisition if hypothesis 2 holds — so each function's temporaries are
released before the next call and the peak is the largest rather than the sum. Target ≤ ~2 KiB per
function (the harnesses are 1,344 / 1,744 B); the budget affords ~4 KiB of callee headroom.

- Cold code only: no hot path is touched, so no cycle A/B is needed for *this* change — but re-run the
  FLAC A/B anyway (it costs 4 minutes) to prove that.
- The loop and the report stay where they are (0.9 KB together).
- Acceptance: the guard stops printing; `make album-uli2-rom-test` reaches
  `verdict PASSED` with `underflows=0`; `make album-test`, `make album-seam-test`,
  `make album-pack-check`, `make album-geometry-test`, `make check` stay green; the FLAC A/B stays at
  `worst pass 1,219,584 c` / `producer frame 1,149,952 c`.

## 8. Reproduce / verify (commands)

```sh
. .agents/env.sh                    # pinned Rust, flac 1.5.0, ffmpeg, venv python — every fresh shell
make toolchain-check

# the gate under investigation (bakes the ULI2 album, builds the image, runs the memory gate, boots it)
make album-uli2-rom-test            # currently exit 1 with `BLOCKED … 4768 B into the placed statics`
# read the frame directly:
grep -E "FAIL the stack|iwram=" album-uli2-rom-run.log

# the shipped arm + the A/B instrument (FLAC bake; one arm at a time in examples/album_player/assets)
make album-bake && make album-test
grep -E "input: (pass|steady)|audit: hw_periods|verdict PASSED" album-test.log
```

A/B protocol (from `PLAN-OF-RECORD.md` §W3.4a): same arm, same replay script, compare
`worst pass` and `worst producer frame`; both are maxes, so re-run once before believing a change.

## 9. Traps that cost time already

- **One arm baked at a time.** `examples/album_player/assets/` holds *one* arm's output;
  `album-seam-test` and `album-pack-check` need the **FLAC** bake, `album-uli2-*` need the **ULI2**
  bake. Running two `make` targets concurrently clobbers them.
- **Make subtleties** in the `BACKEND=` selector: `ifeq` is evaluated at *parse* time (a
  target-specific `BACKEND` never reaches it — use recursively-expanded `$(if …)`), `$(if)` splits its
  own arguments on **commas** (keep a feature list in its own variable), and a target-specific
  assignment **closes** the rule it follows (put it before the rule).
- **The guard is ARM-only** (`#[cfg(target_arch = "arm")]`); host builds never exercise it.
- **`.iwram` placement is byte-for-byte the budget.** Do not "fix" the frame by moving app data
  around: `AGENTS.md` gotcha 13 has the two measured laws, and §5 above has every rejected variant.
- **`Writes` is 3,608 B and sized for a full-screen paint** (`[Write; 600]`, `MAX_WRITES =
  SCREEN_COLS*SCREEN_ROWS`, `crates/gba-scene/src/lib.rs:30,90-94`). It is now in EWRAM, so it is no
  longer frame, but shrinking it is a genuine ~1.8 KiB of the app's memory and is **issue #232** (UI
  track, not this one).

## 10. Where the record lives

- `crates/uli-lite/PLAN-OF-RECORD.md` → **"W3.4a: the frame, not the placement"** + the W3.4a row
  (harness table, the phase table, the cold/hot law, the fix).
- `ALBUM-PLAYER.md` §10.2 — the memory gate's account and the issue #232 pointer.
- `AGENTS.md` — gotcha 11 (`--lib` gates cannot see the bin) and gotcha 13 (the memory-profile rule).
- `ULI2.md` §Gates — the IWRAM/EWRAM contract and the codec's placement decision.
