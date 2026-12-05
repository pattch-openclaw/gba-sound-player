# W3.4a — ULI2 album ROM: the frame, fixed (2026-12-05)

Agent work note, not a product record. This closes the open question in
`.agents/reviews/uli2-w34a-frame-handoff.md` §6 and records the landed fix. Branch
`feat/uli2-w3.4a-rom` (PR **#228**).

## 1. Result

| | before | after |
|---|---:|---:|
| ULI2 `main` frame | **11,160 B** | **4,312 B** (4,408 before the UI-4/5 merge) |
| overrun at the guard | **4,768 B** | **0** |
| `.iwram` | 26,120 B | 26,120 B (unchanged) |
| EWRAM sections | 128,044 B | 128,084 B of 262,144 |
| FLAC A/B worst pass | 1,219,584 c | **1,229,824 c** (post-UI-5; 1,220,608 before) |
| FLAC verdict | PASSED | PASSED, `underflows=0` |

`make album-uli2-rom-test` **passes the memory gate** and the ROM boots to its verdict line.
The remaining `underflows=370` / `FAIL the sample ledger is short` are the **W3.4b chain**, not the
frame; see §6.

### Correction to the handoff

The FLAC arm's frame is **9,400 B**, not 11,160. The ULI2 switchover added **+1,760 B of frame**
(`Producer` 624 → 1,464, `Source` 520 → 1,384) *and* took 24,080 B of IWRAM. The app was always
frame-heavy, but the switchover did add pressure.

## 2. Where the frame was

The ELF has full DWARF; resolving `DW_OP_fbreg` for `inner` (`album_play_main.rs:4081-5524`) gives
the slot map. The two findings:

1. **`Box::new(T::new())` left a full `T` on the stack.** The cold-move put the live object in the
   EWRAM heap but not the constructor temporary: `Writes` was materialised twice (2 × 3,608 B),
   and `Visits`/`Skips`/`Advances` added 1,908 B. That was the "≈6 KB unattributed".
2. **The 1,384 B `Uli2Source` was copied three times** (the `open_source` result, the
   `Producer::new` by-value argument, the producer field). It is 1,384 B mostly because it owns two
   512 B PCM frame buffers (`left`/`right`).
3. **One frame was sized for the whole 1,443-line body.** The boot's construction temporaries and
   the loop's `Cells`/`GraphicsFrame`/print slots all shared one frame, so the boot's `start_track`
   paid for the loop's slots.

## 3. The landed fix

| change | where |
|---|---|
| `Writes`, `Surface`, `Visits`, `Skips`, `Advances`, `focus_log` are const-initialised `.ewram` statics (`T::new()` made `const fn` with a `ZERO` record) instead of `Box::leak(Box::new(T::new()))` | `album_play_main.rs`, `surface.rs` |
| `Producer` **borrows** the one source on the ULI2 arm; the FLAC arm keeps it by value | `album_play_main.rs` (`ProducerSource<'a>`) |
| `open_source` is `#[inline(never)]`, so `open_at`'s `UliSource`/`GbaDecoder` construction temps live in its frame rather than `main`'s | `album_play_main.rs` |
| `GbaDecoder::seek_track` uses a shared `.bss` preroll scratch, not two 512 B stack arrays (ARM only; host keeps locals for test isolation) | `uli-lite-gba/src/decoder.rs` |
| `Producer::total_frames` derives from `n_samples.div_ceil(FRAME_SAMPLES)` on the ULI2 arm (the bake's `frames` is the **whole stream's** count) | `album_play_main.rs` |

Measured steps (guard line):

| step | frame |
|---|---:|
| baseline | 11,160 |
| two `Writes` statics | 6,784 |
| + ledgers/`focus_log`/`Surface` statics | 6,368 |
| + ULI2 `Producer` borrows the source | 4,808 |
| + `open_source` `#[inline(never)]` | **4,408** |

The FLAC arm was measured both ways: the borrow alone costs **+22,528 c** on its worst pass
(1,220,608 → 1,243,136 before the merge), so it is gated to `backend-uli2`. The merged UI-5 FLAC arm is
1,229,824 c (1,220,608 before UI-5).

## 4. Why 4,312 is the right target

A canary (paint `[__iwram_end, sp)` with `0xA5`, scan after each boot step) measured the decode
depth before the seek-scratch fix at **3,092 B** below `sp`. With `__iwram_end = 0x03006608` and
the BIOS SP at `0x03007F00`, the budget is 6,392 B, so `frame + depth ≤ 6,392`. The seek scratch
removes 1,024 B of that depth; the out-of-line `open_source` removes 400 B of frame. The full
`album-uli2-rom-test` boot is the acceptance: it reaches the verdict.

Phase measurements (with the statics in place): boot-only frame **4,608**, loop+report adds
~200, report alone ~280. The frame is ~93 % boot, matching the handoff's finding; the fix is the
boot's construction temps and the source copies, not the loop.

## 5. Not the lever

- `Producer`/`Source` to EWRAM: +33,792 c worst pass / +21,504 c producer frame (+12.9 / +8.2
  points), rejected. The source's 1,024 B of frame buffers are per-frame hot.
- Full `iwram-tables` off: ~+9 points. `iwram-tw` instead frees 6,656 B at an estimated ~+9,188
  c/frame ≈ 3.5 points; it was **not needed** and stays the fallback if the frame ever grows.
- `Box::new(T::new())` → `static mut T = T::new()` without a `const` initialiser still leaves the
  temp; that was the earlier −1,024 B/+13,312 c trap.

## 6. What is left: W3.4b, not the frame

The ULI2 arm boots and plays through track 2, but the verdict is:

```
feed: pushed=919552 ... frames=1280/1280 underflows=370
FAIL the sample ledger is short — the verdict cannot pass
```

The `total_frames` fix makes the producer's counts agree (`1280/1280`); the remaining failure is the
chain's own underflow/ledger term and the track 2 → 3 transition (the 300 s gate reaches `visits=2`).
That is W3.4b's "the chain plays the album" row, not W3.4a. The concrete suspect list
(EWRAM ring depth, the missing per-pass line, the leash, the frame-count basis) is in
`crates/uli-lite/PLAN-OF-RECORD.md` → "W3.4b investigation brief (2026-12-05)". `album-uli2-rom-test`'s underflow check is
therefore red on a W3.4b condition even though the memory gate passes.

## 7. Bundling

The memory fix **belongs in #228** (W3.4a): it is the row's blocker, it touches only cold paths,
and it leaves the FLAC arm at its baseline. The W3.4b underflow/ledger is a separate row and should
not be presented as fixed by this change. If #228 must show a green `album-uli2-rom-test`, the
underflow check should be moved to the W3.4b gate (the W3.4a row's claim is "the image boots to its
verdict line and the memory gate holds"), rather than weakening the memory gate.

## 8. Artifacts

- `/tmp/uli2-album-exp12.elf` — the fixed full-tables ELF; `/tmp/uli2-dwarf-exp12.txt` if dumped.
- `/tmp/uli2-run-exp12.log` — boot through track 2, `underflows=370`.
- `/tmp/flac-gated.log` — FLAC A/B 1,220,608 c, PASSED.
- The landed code is in the working tree (uncommitted at the time of writing).
