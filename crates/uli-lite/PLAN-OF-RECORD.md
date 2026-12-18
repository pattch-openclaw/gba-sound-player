# ULI2 plan of record

[`../../ULI2.md`](../../ULI2.md) is the decision record and the measured facts
of record. **This file owns the threads, what landed and why, the architecture,
the measurement method, and what is left.** ULI2 v1 is finalized: W1–W3 and
S1–S8 closed; W4 optional and unscheduled.

## Reading this file

| file | what it is |
|---|---|
| **this file** | current state, the threads and what landed, architecture, memory placement, the measurement *method*, the closed-world premise |
| [`../../ULI2.md`](../../ULI2.md) | the front door: why ULI2, its gates, its measured facts of record, its risks |
| [`../uli-lite-gba/README.md`](../uli-lite-gba/README.md) | the product path's architecture and gates |
| git history (`RECORD.md`, deleted 2026-12-16; the S1–S8 detail, deleted 2026-12-16) | the chronological record: every PR, every measured arm, the dated verdicts — read it to find the arm behind a number |

## Current state (decode 2026-11-19; encoder 2026-11-27)

mGBA, WAITCNT 4/2, 262,144-cycle period, no UI. Both corpora pinned
(`xover=0 hfnz=0`), two runs per image identical to the cycle.

| | worst | mean | of period |
|---|---:|---:|---:|
| 129-frame fixture decode | 193,317 (f98) | 172,109 | 73.75% / 65.66% |
| album decode wall (16,553 frames) | **194,695** (f4,998) | **169,354** | **74.27% / 64.60%** |
| gate total (decode + convert + IRQ + DMA) | **226,152** | **200,624** | **86.27% / 76.53%** |

- **U2, U3 and U4 are met.** U4's ceiling stays the period: **13.73 points of
  margin at the worst frame, 0 starved periods over 16,552**.
- **1.070x the C + ASM reference on the decode wall** (C: decode 69.43%, gate
  73.63%). Of the 12.6-point gate gap, 4.84 points are decode and **7.80 are the
  convert/IRQ/DMA half at ~2.9x C's cost** — the output path, not the codec, is
  now the largest remaining difference.
- **All five hot kernels are hand-written asm**, each twinned bit-exactly on the
  ARM7TDMI (`make uli-kernel-twin`): `pre` 1.00x C, `fft` 1.05–1.09x, `post`
  ~1.03x, `ola` 1.00x, M/S 0.64x (mean).
- **Entropy/dequant is ~35,656 mean, at or below C's 42–48k.** The product
  reader is **closed-world** — no bounds test, no error flag, 16-bit contract —
  with `crates/uli-lite-gba/tests/premise.rs` asserting the premise and
  `uli_lite` remaining the checked oracle.
- **Placement:** `.iwram` 26,496 B of 32,768 (code + `HotState` 8,192 +
  `ClassTables` 560 + `q3`/`clz6` 148); stack high-water 948 B (fixture) / 1,988 B
  (gate); code tables in `.ewram`.
- **Open:** the non-decode gate half; the dense-frame tail of entropy (re-measure the sub-frame partition on the
  product reader first — see "The closed-world reader"); the ULI2 publish decision (licensing itself
  settled 2026-12-11: first-party, MIT — written from scratch, `gba-audio` is an
  independent project nothing here derives from; the crates stay `publish = false`
  until a standalone format spec exists). These are
  **W4**, and none of them is needed for v1. **W2** is done (asset path local, 2026-11-27), and
  the app switch (**W3**) closed on 2026-12-07, which finalized ULI2 v1 (see "Remaining ULI2
  work" below).
- **The encoder: S1–S8 are done (2026-11-19 → 2026-11-27).** `crates/uli-enc`
  takes the reference's PCM pair and writes a ULA2 blob; the acceptance matrix
  (`make uli-accept`) reports **byte-identical blobs against the recorded
  contraction-free oracle on every cell** (`fast`, `tiny`, `biomaster`,
  `off-default`, `adv`); no frozen fixture moved and the pin ledger is closed.
  The facts worth keeping at this level: the oracle of record is the
  contraction-free rebuild (`-ffp-contract=off -march=armv8-a`, sha256
  `1991ee6c…`, zero fused multiply-adds — `make uli-oracle-check` fails on any
  other binary); the frozen coder differential is identical on 24 of 24 codings;
  `uli-accept ULI_ACCEPT_ONLY=fast` (2.4 s) is the first regression check after
  any encoder change. A 43.5-minute album encodes inside a passed-in budget,
  frame-parallel, byte-identically at any thread count (`biomaster`: 12m16s →
  3m46s at four threads); the cycle-aware re-coding (`mu`, S6) is worth 1.44 dB
  where the cap binds hard and 0.02 dB at the product album's rate. S9 (the
  `--dacw 1` objective and any search-side improvements) is named, unscheduled,
  and admissible only by the licence test. The step summaries are under "The
  encoder" below; the full record is in git history.

## The four threads — three closed, one optional

| thread | state | what it was, and what it leaves |
|---|---|---|
| **W1 — S8 bookkeeping** | done 2026-11-27 | the pin ledger and the status text. `uli-accept` MATCHes every cell; no frozen fixture moved |
| **W2 — asset path onto the in-repo encoder** | done 2026-11-27 | all four asset targets use `crates/uli-enc` + `scripts/uli_prep.py` / `uli_resample.py`; `biomaster`/`adv` blobs byte-identical to the C-produced predecessors; the C tools remain **only** for `make uli-accept`. Residual: the full 12-track `cross` corpus was not regenerated (its ROM-scaled figure predates the clean-oracle rebuild and is flagged for re-measurement at the next `uli-cross-asset`) |
| **W3 — the app switches to ULI2** | done 2026-12-07 | the adapter, the bake/manifest seam, the geometry, the ROM, hardware, the default flip. The ladder below |
| **W4 — codec/player residuals and S9** | **optional, unscheduled** | the non-decode gate half (7.80 points at ~2.9x C), the dense-frame entropy tail (both *measured* — the work is optimization, wanted only if a UI item spends the image's 4.8 points of margin); S9 (the `--dacw 1` objective, admitted only by the licence test); and the ULI2 publish decision (licensing settled 2026-12-11 — first-party MIT, written from scratch; `publish = false` until a standalone format spec exists). U5's 1 Hz-redraw defect is **retired, not fixed**: it belonged to the standalone `uli_player`'s UI, which the product does not have; the album player's own verdict (`late=0 coalesced=0 underflows=0`, `PASSED` on both units) is the witness |


### W3 — the app switch, closed 2026-12-07 (the ladder, one line each)

W3 was run as a ladder over four independent risk surfaces (the backend adapter,
the bake/manifest model, the 16,384 → 32,768 Hz geometry, ROM/UI/hardware), each
gated on its own. Two terms rode every row from W3.4a on: `make check`, and the
**memory gate** — a parsed `size -A` including `.ewram`, `.iwram` ≤ 32,768 B and
EWRAM ≤ 262,144 B, **with the stack counted, not assumed**: the BIOS puts SP at
0x03007F00, so every byte `.iwram` claims is a byte the stack does not have
(W3.4a found exactly that, and it looked like an emulator fault until SP was
compared with `__iwram_end`). The gate now runs on every `album-rom` build.

- **W3.1 — geometry and the asset model** (2026-11-27): one `ULA2` album blob,
  `ALBM1` stays the app manifest; `geometry.rs` parameterised per backend.
- **W3.2 — the ULI2 bake and manifest** (2026-11-28): `backend = "uli2"` through
  `album_bake.py` + `crates/uli-enc` + the Rust pin; `make album-uli2-pack-check`.
  Its "a backend byte names a stream clock" rule was reopened the same week and
  replaced by the Q22 clock ruling (`SAMPLE-RATE.md`).
- **W3.3 — the adapter** (2026-12-02): `src/backend/uli2.rs` (`PcmSource` over
  `UliSource`, one track at a time, re-seek for cold start) and
  `make album-uli2-seam-test` (12 host legs, sample-for-sample against the
  reference decoder), including the whole-period rule: the bake **pads each track
  to whole 512-sample periods** (`pad_to_period`) and refuses a mid-period
  boundary by name — a mid-frame track would otherwise close with the **next**
  track's opening audio. The gapless cost of that choice is PV-4.
- **W3.4a — the image exists** (2026-12-05): the `BACKEND=` selector, the
  halfword-aligned `ALBUM1` region, the memory gate, and the frame fix described
  below. The bin-build regression that preceded it (#224: an ungated
  `input-replay` split; `MAX_BOUNDARY_FRAMES` and `open_source` keyed per
  shape/codec) is why `album-geometry-test` compiles `--bin album-play` for both
  shapes — a ROM main that does not link is a red gate, not a discovery.
- **W3.4b — the chain plays the album** (2026-12-07): zero underflows, producer
  frame under 95 % of the period, `coalesced=0 late=0`, `ALBUM_END`, on both
  scripts — the output-form fix below is what did it.
- **W3.4c — the integrity close-out** (2026-12-07): real per-track ULI2 content
  pins instead of `n/a` (see "W3.5 landed").
- **W3.5 — hardware and the default switch** (2026-12-07): below.

#### W3.4a: the frame, not the placement (2026-12-04, corrected 2026-12-07)

The ULI2 arm put `main`'s stack frame into the 6,392 B of IWRAM the codec left
unclaimed — and the reason was a **stack frame**, not the codec's placement. The
harnesses (`uli_player`, `uli_bench`) carry the *same* IWRAM placement and fit
because every multi-KiB object they own is a module static and their frames are
1.3–1.7 KB; the album app had been a ~14.6 KB-frame ROM all along and fitted only
because FLAC's `.iwram` is 2,040 B, leaving 30 KB of stack. What changed was the
pool, not the code.

What the fix taught, in three rules (measured deltas, this image):

1. **Placement costs what the data's access class costs.** Moving the **cold**
   residents (the `Writes`/`Surface`/run-ledgers, boot-only temporaries) to const
   `.ewram` statics was **free-to-cheap** (−7,168 c on the FLAC worst pass — the
   frame shrank and its spill reloads left with it). Moving **per-frame** state
   (`Producer`/`Source`) to EWRAM cost **+33,792 c on the worst pass, +21,504 c
   on the worst producer frame — +8.2 points of the ULI2 period**. So the hot
   set stays on the stack and the cold set does not; `AGENTS.md` gotcha 13 is
   this measurement, and any relocation owes an A/B and a re-run of the memory
   gate.
2. **The frame guard checks the frame, not the deepest call under it.** After
   the first fix the 4,312 B frame fitted by ~12 B — and a +176 B merge (LIST)
   ran the boot's first `start_track` (the by-value open plus `UliSource::new`'s
   preroll decode: ~1,956 B below `main`) 52 B into the statics, which presents
   as `Jumped to invalid address: <a data value>` on the *second* entry. The fix
   was the ULI2 source's 1,024 B decode scratch (a frame local inside a 1,384 B
   struct): with the planar form the playback path needs no such local, and
   `pull_frame`'s i16 destination moved to a shared `.bss` pair. Frame:
   11,160 → 4,312 → **2,432 B** (player; 2,504 replay); worst depth ~4.4 KB of
   6,392, ~1.9 KB free; producer frame unchanged; `.iwram`/EWRAM unchanged.
3. **The stack budget is `0x03007F00 − __iwram_end`, and the guard compares at
   entry.** The ROM refuses by name when the frame overruns; the canary
   (`album-rom-build`'s depth check) is the instrument for any placement change.

#### W3.4b: the output form — the seam, not the codec (measured 2026-12-05)

The ULI2 arm's underflows (783 on the replay arm) were measured, not modelled,
and the cause was a **seam shape**: the app's `PcmSource` seam is interleaved
int16, so the ULI2 arm widened the decoder's planar int8 into i16,
de-interleaved it back into planar i32, and converted it to the FIFO's u8 — a
lossless round trip costing **~101,000 c mean / ~132,000 worst per 512-sample
frame (~39 % of the CPU spent converting bytes to a form and back)**. The app's
frame was 376,832 c (144 % of the period) where the bench's measured chain is
226,152 c; the difference is almost entirely the round trip.

The fix (landed in #228): **the output form is a per-codec compile-time
property** (`backend::FRAME_FORM`). ULI2 overrides `pull_frame_bytes` — decode
straight into the producer's byte buffers (`pull_planar`; the OLA stage stores
with `strb`, so no alignment is assumed) — while `pull_frame` (the `deep-audit`
proof path, and every other codec) keeps the i16 form and the audit pin
identity. The trait gained one defaulted method, so the stub and FLAC impls and
the ~25 host call sites are unchanged; FLAC is byte-for-byte unchanged on its
arm. Result: 783 underflows → **0**; the image's producer frame below 95 % with
**4.8 points** of margin where the fused prototype had left 1.6.

The investigation's housekeeping, all closed: the leash was raised for the ULI2
gate's run; ring depth stayed a transient-spike lever, not an average-fixer;
gate honesty fixed (a target's closing message must assert what its checks
check); the whole-period padding rule untouched (PV-4 owns the gapless
question). The method note worth keeping: the suspects (memory placement, ring
depth, the leash, the sample rate) were each ruled out by a measurement or a
source fact before the seam was priced — and the EWRAM/IWRAM A/B done along the
way is `AGENTS.md` gotcha 13's placement lesson re-taken on this image.

#### W3.5 landed (2026-12-07): ULI2 is the album player's product codec

Closed together with W3.4b and W3.4c in one PR, by the caller's rulings of
2026-12-07 (the margin-to-failure sweep is not a precondition; the UI gates move
in the same PR). The durable facts:

- **Hardware witness.** Two ROMs at `5325f5e`, identical features (`state-word`,
  `product-start`, no `deep-audit`) except the codec —
  `album-player-hw-uli2.gba` sha256 `78098e6d…`, `album-player-hw-flac.gba`
  `2c05da59…` — played by the caller on a **GBA 001 and a GBA SP** (SD-card-backed
  carts). All four runs played audibly without defects to the end and ended
  `PASSED`, as did the earlier listening image on both units.
- **The switch.** `album.toml` declares the album once for both codecs
  (`clock = { uli2 = "c32768", flac = "c16384" }`, `backend = "uli2"`); the crate's
  default features are the ULI2 triple; `BACKEND ?= uli2`; every ROM gate builds
  the selected arm; the FLAC-chain host suites build the FLAC arm explicitly (they
  are cfg-gated and would collect zero tests otherwise); `album_uli2.toml` stays
  the codec's seam fixture. `album_uli2.toml`'s gates re-bake `album.toml
  --backend flac` where they need that arm.
- **W3.4c landed stronger than planned: real ULI2 content pins.** The `uli2` bake
  computes `fnv_pcm`/`fnv_fifo_l`/`fnv_fifo_r` per track (via
  `crates/uli-playback/examples/gen_track_folds.rs`, the reference decoder
  through the app's seek/widen/fold path, indexed by play position), so the
  verdict reads `pcm=true, fifo=true, assets=true` on both arms — and the
  `deep-audit` proof's on-target re-decode **is** W3.5's bounded on-target decode
  fold, ARM-vs-reference on these bytes (the fixture's tracks and both product
  30-second clips MATCH on every `album-test` run). Three ULI2 facts the proof
  learned: a track's frame count is its samples ÷ 512; the folded key includes
  the track's window (every track addresses one stream range); the caps are in
  ULI2 frames.
- **Encode cache.** An uncached ULI2 encode of the 9.6-minute product album is
  7–9 min, so `album_bake.py` caches encoded streams under
  `examples/album_player/target/uli2-encode-cache/`, keyed by a sha256 over every
  input that decides the bytes (~4 s on a hit; `ALBUM_ULI2_NO_CACHE=1` forces an
  encode; the ULI2 pack gate's determinism leg sets it). `make clean` keeps the
  cache; `make clean-deep` drops it.
- **Measured on the product album (`make album-test`, 2026-12-07):**
  `underflows=0`, `coalesced=0 late=0`, `ALBUM_END`, `PASSED`; producer frame
  worst **235,520 c = 89.8 %**; boot work `total − wait` 12.78 M c against the
  25.17 M budget; memory gate `.iwram` **26,120 / 32,768 B**, EWRAM **129,312 /
  262,144 B**. `FrameCostModel::ULI2.worst_frame_permille` = **902** — the
  image's own 236,544 c, not the bench's 863 — leaving **4.8 points** under the
  95 % line. The UI gates all pass at ULI2; the list scene's `wait_max=19` of 20
  is the tightest UI figure in the set. FLAC passes on every arm and gate.
- **Follow-ups, as ruled 2026-12-07:** interaction artifacts closed as a fluke
  (the caller no longer hears them; SRAM counters return only if a hardware run
  ever reads other than `PASSED`); the margin-to-failure sweep not planned — the
  instrument stays written up (git history, OPEN item Step 2) for a UI item that
  needs more than the 4.8 points; the "one artifact, one rule" cleanup done
  (#249); W4 nothing-needed for v1; and RB-1 (the album generator) chosen next —
  an album-tooling item whose whole ladder (RB-1.0 … RB-1.5, complete 2026-12-08)
  lives in `ALBUM-PLAYER.md` §9.2, along with the first RB-2 ruling (a
  configurable boot scene; a generated album plays from power-on).

Nothing on the ULI2 audio track blocks anything. The plan of record carries
issue #218 (the FLAC chain's period; matters only for a FLAC clock change,
`SAMPLE-RATE.md` §4) and W4's optional rows.

**The hardware `FAILED LEDGER` that preceded the switch, closed.** The screen
printed one failed term (`LEDGER` precedes `AUDIT`), so three causes shared it:
underflows on silicon, late re-arms, or a position off-by-one
(`frames=2878 of 2877`). It was the third: the paint reader started at
`Paint::new()` with `served = 0`, so its first serve was the seam's *install*
frame, which the vblank handler never sampled. Fixed in the reader's start (the
latch is read in the critical section that installs the seam;
`Paint::new(installed)`). The verdict line now names all ten `ledger_ok` terms
instead of "the sample ledger is short", and every run must print
`verdict PASSED`. The fixed image ended `PASSED` on both units with audio clean
by ear, track 2 included; **the rare track-2 artifacts did not reproduce and are
not attributed** — margin-to-failure (PV-7) and the decode fold (answered by
W3.4c's pins) are the desk instruments if they ever return. Two rules this item
earned: a verdict screen must name every failed term, and a gate's closing
message must assert what its checks actually check (the old
`album-uli2-rom-test` "reaches verdict PASSED" message passed over a `FAILED`;
since then each target names its own claims and their owner).

### One production artifact, one make rule (ruled 2026-12-04, done 2026-12-07)

The principle, still true of the Make surface: **the product artifact is one
image whose backend, clock and chain are flags with a compile-time agreement
check** (Q22's four terms, `src/backend/mod.rs`) — not a family of near-duplicate
targets a reader has to diff to learn what ships. A target is *production* if it
is named in an exit gate of the shipping ladder; the replay arm, the card arm,
the page-fill pair, `uli_player`, `uli_bench` and the probes are instruments, and
they stay instruments whatever `make help` says. Gate structure was untouched by
the pass — the classification is about target names, never about what is
witnessed.

What landed (#249) is in the block above: `BACKEND` selects the bake, the memory
gate moved into every `album-rom` build, `album-rom-test [BACKEND=…]` runs the
boot prompt on either arm, `album-uli2-test` stays as the fixture's instrument,
and `make help` reads product → gates → instruments. **Removing the two aliases
(`album-flac-bake`, `album-uli2-rom-test`) is the open follow-up**, once
`ALBUM-UI.md`, `ALBUM-PLAYER.md` and `AGENTS.md` use only the new names.


## Architecture

```
crates/uli-lite/            reference + oracle, not shipped
  album.rs, tables.rs       cold ULA2/table parsing (reused by the product)
  bitstream.rs, frame.rs    safe codec + the Kernels seam
  imdct.rs                  portable synthesis (ARM-mode on ARM targets)
  PLAN-OF-RECORD.md         this file

crates/uli-lite-gba/        the product decoder
  src/lib.rs                ARM-mode, unchecked synthesis kernels in .iwram
  src/decoder.rs            GbaDecoder + HotState: the 32-bit closed-world bit
                            reader, unchecked Huffman, dequant and M/S hot path
  tests/                    host twins against the core, the corpus pins, and
                            the premise (`premise.rs`)

examples/uli_bench/         the measurement vehicle
  full frames through both kernel sets, plus per-kernel decomposition
```

The seam is `uli_lite::Kernels`. `Decoder<K>` defaults to `PortableKernels`, so
every host caller and test is unchanged; the bench can instantiate
`Decoder<ArmKernels>` and measure a **full frame through the product kernels**
instead of projecting it from per-kernel sums, and `uli-lite-gba`'s `GbaDecoder`
is the full-frame decoder the player ROMs call. The product calls the core for
cold work (album and table parsing); the core remains the control and the
host-testable oracle (`make uli-overlay-test` runs the bit-exact differential
over the whole corpus). `crates/uli-playback` owns the ring/seek source chain
(`UliSource`) that the app's `backend/uli2.rs` wraps.

---

## Memory layout — mirrored from the C reference (2026-11-15)

Placement is **not a guess and not trial-and-error**. It is read from the C
reference's own linker script (`gba-audio/tools/gba/gba.ld`) and working-set
declarations (`src/uli/gba/uli_gba_int.h`, `uli_gba_dec.iwram.c`). Analysis
only — no C source is incorporated.

### The two projects have opposite defaults

This is the root of the earlier ambiguity:

- **C**: plain `static`/global data goes to **IWRAM** — `.data` and `.bss` are
  both placed in IWRAM. Only things explicitly marked `.ewram`/`.ewram_bss`, or
  compiled into a `*.ewram.o`, go to EWRAM. The linker `ASSERT`s that `≥1 KiB`
  of IWRAM is left for the user stack, so **C's decoder uses essentially no
  stack**: every working buffer is a static in IWRAM.
- **ours (agb)**: `.bss`/`.data` go to **EWRAM**; IWRAM receives only what is
  explicitly `#[link_section = ".iwram"]`. A plain `static` here is the opposite
  of the same declaration in C.

So "which section does this buffer belong in" is answered by C's source, not by
our defaults.

### C's IWRAM working set (measured from the source)

| C object | bytes | meaning |
|---|---:|---|
| `uli_g_X[2][512]` i32 | 4,096 | per-channel coefficient buffer |
| `uli_g_buf[512]` i32 | 2,048 | FFT scratch |
| `uli_g_P[2][256]` i32 | 2,048 | overlap (OLA) state |
| `uli_g_preP[512]` i32 | 2,048 | pre-twiddle table (IWRAM copy) |
| `uli_g_postP[512]` i32 | 2,048 | post-twiddle table |
| `uli_g_twP[504]` i32 | 2,016 | FFT twiddles |
| `uli_g_winP[512]` i32 | 2,048 | window table |
| `uli_g_perm[256]` u16 | 512 | post permutation |
| `uli_g_q3[81]` u8 | 81 | quad-class lookup |
| `UliGState uli_g` | ~600 | bit reader + per-frame state |
| **sum** | **~19,545** | |
| + ARM code (their doc: ~5 KB) | ~5,000 | kernels + IRQ + conv |
| + user stack (assert floor) | ≥1,024 | C uses almost none |
| **total** | **~25.5 KB of 32 KB** | |

The ~100 KB Huffman `UliCodeTables` is the only large object, and it is in
**EWRAM** (`UliGState.T` is documented `/* EWRAM */`). The audio ring buffer is
also EWRAM.

### Ours today vs the C-mirrored target

| buffer | C | ours now | target |
|---|---|---|---|
| X/buf/P (`HotState`) | IWRAM 8,192 | **EWRAM** 8,192 | IWRAM (C-3) |
| tables (perm/pre/post/tw/win) | IWRAM 8,672 | **ROM** (feature copies) | IWRAM |
| synthesis kernels | IWRAM | IWRAM | IWRAM |
| Huffman code tables | EWRAM | EWRAM | EWRAM |
| decoder state | IWRAM ~600 | EWRAM | IWRAM (small) |

### The stack figure was a measured quantity, twice corrected

The old "~15.0 KiB stack" figure was an artifact of stack-local twin buffers and
is withdrawn. The measured budget runs from the BIOS stack top
(`0x03007F00`; agb never sets `sp`), and the instrument's high-water is **≈2,960
B** = 2,192 B above `run()` (entry wrapper + `agb::Gba`) + 768 B of descent
(canary-probed). Write the budget as `usable = 0x03007F00 − __iwram_end`. The
first figure measured a *relative* quantity and was read as an absolute one —
which had frozen `iwram-tables` (all tables in IWRAM, worth −10.4 %) as
"crashing" for weeks. With the real figure the layout fits: `.iwram` 25,548 B,
6,196 B of stack headroom, all twins and pins green. **The binding constraint was
never the stack, it was a stale measurement** — the same lesson W3.4a relearned
one level up, and why `AGENTS.md` gotcha 13 treats placement as measured.


## Measurement method

Every number in this file follows the Phase 1b rules, so the arms stay
comparable:

- **Correctness before speed.** The measured image proves its own decode
  against the C-reference pins (`e6e87652` / `b3530978`) before any timing
  line is emitted; the timed pass is hashed too.
- `WAITCNT = 0x0000` (4/2, no prefetch) for the recorded arm; the boot value
  (`0x4317`, 3/1 + prefetch) is printed alongside.
- Free-running timer2→timer3 at 16.78 MHz, IRQs off inside every window,
  empty-window overhead measured and subtracted.
- Sums and counts are reported; means are derived host-side. No divide on the
  measured path (ARM7TDMI has none).
- A wrapped window is `u32::MAX` and fails the verdict; it is never truncated.
- **mGBA, not hardware.** mGBA does not model the ROM prefetch buffer, so
  cartridge-resident code is charged pessimistically; this is stated per
  record. U4 keeps a hardware run as its witness.
- Any arm that changes arithmetic must have an on-target twin against the
  reference, not just a host twin.
- **Iteration corpus vs verification corpus (decided 2026-11-14).** The
  129-frame `uli2_tiny` corpus is the iteration corpus: it is what every arm is
  measured on while the decoder is still multiple × over budget, because
  full-album runs would slow the loop without changing which differential is
  next. It is **not** a worst-case witness — gba-audio's hardest frame was
  frame 27,806 of 167,222. A comprehensive worst-frame analysis (FLAC-style:
  min/max with frame index and arm, paired deltas, a second mechanism rather
  than a second transcription — see [`../../flac-docs/measurements.md`](../../flac-docs/measurements.md))
  was deferred to PR E (the album-scale witness, since landed), and no
  real-time claim may rest on the 129-frame number alone.

---

### Caveats that must travel with these numbers

- **Per-kernel rows are ±3%** (they disagree by up to ~10% between two
  re-measurements a day apart). The single-kernel deltas sum to 148,347 at f98
  against the measured sequence 147,074 (+0.9%). After 1e the *mean* is the
  comparator of record: the worst frame moved from f93 to f125, so worst-vs-worst
  across images is not like-for-like. The interaction is the FFT's
  data-dependent trivial-butterfly path: removing `pre` feeds it a stale `buf`.
  Quote the sequence row for synthesis.
- **`attrib-entropy` alone is not quotable.** Removing `dec_chan` freezes the bit
  position, so all 129 frames synthesise one stale frame. The entropy row comes
  from `synth` minus `synth-entropy`.
- **`attrib-entropy-nowrite` is not quotable at all** — see the table.
- **The sub-frame arms are substitutions, not pure removals, wherever they touch
  symbol resolution** (`reader`, `nolut`): their bit volume and their coefficient
  counts differ from the real stream, so the delta prices "resolution plus what
  it consumes" with a ~7,200-cycle correction, not the lookup alone. `nodequant`
  and `count` are exact.
- **The wrapper is 432 cycles.** The frame has no glue left to win.
- **83.6% is the worst of a 129-frame iteration corpus, not a worst-case
  guarantee** — C's hardest frame was #27,806 of 167,222. Plan for margin; the
  album-scale corpora are the real witness.
- Hand-written asm is only worth it once placement is right. Placement is still
  right (code, tables, hot buffers in IWRAM) and Step 1 did not disturb it —
  `.iwram` *shrank* 76 B.

### The kernel table, re-derived with bit-exact arms (2026-11-18, mGBA, WAITCNT 4/2)

**Why the old table was replaced rather than adjusted.** Every by-difference arm
worked by *removing* a stage, and every stage after it then multiplied different
data — so each arm charged the downstream cost change to the part it removed.
The 2026-11-18 `attrib-pre2` arm measured that bias directly: `pre`'s delta came
out **1.61x** too large at the densest frame (31,150 vs a true 19,336), and the
inflation tracked frame density exactly. Three bit-exact arms replace it —
they **add a second, identical instance** of a stage instead of removing one, so
every downstream stage sees the data it would have and the pins still PASS:

| arm | how | bit-exact? |
|---|---|---|
| `attrib-pre2` | `pre` is a pure function of `x` into `z`; call it twice | **yes** |
| `attrib-post2` | `post` reads `z`, writes `y`; call it twice | **yes** |
| `attrib-entropy2` | `bitReader` is `Copy`; replay `dec_chan` from a saved reader | **yes** |
| `attrib-ola` | removal; nothing runs downstream of `ola` | contaminated only via its own stale `p` |
| `attrib-synth` | removes all 8 synthesis calls; no *other* stage changes | **yes** as a total |

`fft` is in-place and `ola` mutates `p`, so neither can be double-called; `fft`
is therefore the one **derived** row (`synth − pre − post − ola`), and it is
flagged as such.

**Clean attribution, 129-frame corpus, product image** (control f83 = 208,867,
mean = 182,132):

| part | at f83 | share | mean | share | source |
|---|---:|---:|---:|---:|---|
| `fft` | 68,694 | 32.9% | 66,079 | 36.3% | **derived** |
| entropy + dequant | 61,751 | 29.6% | 41,972 | 23.0% | bit-exact |
| `ola` | 30,521 | 14.6% | 30,120 | 16.5% | removal (clean) |
| `post` | 23,682 | 11.3% | 23,458 | 12.9% | bit-exact |
| `pre` | 19,336 | 9.3% | 17,669 | 9.7% | bit-exact |
| ms + wrapper | 4,883 | 2.3% | 2,834 | 1.6% | residual |
| synthesis total | 142,233 | 68.1% | 137,326 | 75.4% | removal (`synth`), exact |

Closes exactly by construction. The previous table's per-kernel rows summed to
+5.9% over `synth`; this one to −2.4%, inside the file's own ±3% tolerance.

**Three corrections this buys, against C's per-channel rows doubled:**

| part | old claim | **now** |
|---|---|---|
| `pre` | "31,150 → 1.61x C, the worst ratio left" | **19,336 = 1.00x**; mean 17,669 = **0.91x, ahead of C** |
| `ola` | "1.12x" | 30,521 = **1.00x**; mean 30,120 = **0.98x, ahead** |
| ms | "1.20x" | mean 2,834 = **0.64x, ahead** |

**And one methodological limit the numbers impose.** Because the audit put the
*data* in `Rs` (so multiplies early-terminate), kernel cost now genuinely varies
with frame content, and it varies by more than the gaps being adjudicated:

| part | spread across our 129 frames (max/min) |
|---|---:|
| `pre` | 1.20x |
| `post` | 1.15x |
| `fft` | 1.13x |
| `ola` | 1.08x |
| entropy | 26x (2,478 → 64,227) |

C's entropy row (42,600) sits at our **43rd percentile** — C's worst frame is
synthesis-heavy and entropy-light, ours is the opposite. So a single-frame ratio
against C cannot distinguish a deficit from a frame-mix difference; only an
all-frames mean on the *same* corpus can, and that is why the `cross` row above
is the number to trust.

## The closed-world reader, and the premise it rests on (2026-11-19)

The product reader (`uli-lite-gba`) has **no bounds test, no error flag, and a
16-bit refill contract**: *"the stream is well formed" is an input assumption,
not a runtime obligation*. This is the same split as the kernels — `uli-lite`
(checked, host, the oracle) versus the product build (unchecked) — applied to the
entropy reader, and it is what took ~5,420 c/frame off the mean (the registers
the bounds check and error flag held are the ones the coefficient loop wants).
Three things make it sound, and all three must stay true:

- **The encoder owns the premise**: `format::ENC_PAIR_RBITS_MAX` (5) /
  `ENC_ESCK_MAX` (2) plus `CodeTables::premise()` — called by `uli-enc` before it
  emits a byte. The window arithmetic alone would tolerate `rbits ≤ 15`; the
  table parser accepts `rbits ≤ 16` (one bit past the contract); **the parser is
  not the guard, only the blob's author is.** Measured maxima on all five
  corpora: `r = 5`, `esck = 2`. `esck` is *derived* by training, not copied from
  `tables_default` — trained tables must be re-validated, never assumed.
- **`tests/premise.rs` asserts it before the ROM is baked**, on the committed
  fixture and every generated corpus present, with a negative control
  (`rbits == 6` must reject) so the green cannot come back from checking nothing.
  It once did exactly that: a local `const CT_PAIR = 1` was `CT_QUAD`, the class
  names in the census were transposed, and a doc claim ("both pair classes have
  `rbits == 0`") was false while its conclusion was not — the raw pair arm
  refills mid-group, so no read run exceeds 16 bits. The 16-bit contract stands
  on that refill. The test now imports the format's real constants.
- **The 17-bit contract is gone because the run-length arithmetic says so**: a
  band symbol is `len ≤ 16`; an escape field is `t = 2z + 1 + esck ≤ 13`; `esc!`
  refills after taking it; every run between refills fits 16, and `esck ≤ 2` is
  what makes the escape guard dead. The safety items the 2026-11-16 sweep
  declined *for safety reasons* (the per-symbol length test, the escape guard,
  the no-match returns) became free under the premise and are gone with it.

Against the C+ASM reference the product path is now at or below C on entropy
(~35.7k mean against C's 42–48k), with the densest frames the residual (W4). The
structural comparison that produced P1/P2/P3/P5 — reader state, table placement,
the falsified P4 (`m == 1` fast path: worth more before P1/P2 made the arithmetic
cheap; re-size an item *after* the changes that alter its inputs) — is in git
history. Its method note is the transferable part: attribute by bit-exact arms,
price a cause not a count, and a measurement is true of the setting it was taken
at.


## The encoder (`crates/uli-enc`) — contract and settled decisions

**The gap it closed.** Everything downstream was ready (the seam, the ULA2
container, the app's backend spec); what was missing was the ability to *make* a
ULI2 blob from our own audio without the off-tree C encoder. `crates/uli-enc`
closes it: S1–S8, byte-exact to the recorded oracle, and W2 put every asset
target on it. The crate's README owns the API surface; this section owns the
permanent claims and the decisions code cannot re-derive.

**Namespaces, and only two.** **E-R1 … E-R10** are the requirements — permanent,
testable claims; an amendment changes a requirement, it never opens a ticket.
**S1 … S8** are the steps, each discharging named requirements with an exit gate;
they are closed. R5a–R5d are E-R5's determinism rules. **Observations,
measurements and defects are not a namespace** — they are rationale under the
requirement they inform, cited by name ("the 1,053-byte row"), never by number.
(`E1`–`E10` are *not* step names: they mean the FLAC spike's experiments and PR
E's gates.)

### The requirements

| # | requirement | the point |
|---|---|---|
| **E-R1** | In-repo Rust, host-only, no `gba-audio` dependency at build or encode time | a C oracle we cannot ship is not an encoder — but running the reference **as an oracle off-tree and checking in its bytes** is the precedent posture (`make uli-accept`, the tables golden) |
| **E-R2** | The contract boundary is **PCM**: `album.f32` (float32 interleaved stereo at PCM16 scale) + `tracks.tsv` in, one blob out; the **track table sets the album length** (`NS = last.start + last.len`; a padded tail is a refusal). The WAV front end is a convenience whose resample is exempt from the byte contract | byte-exactness at the PCM boundary is testable; at the WAV boundary it would depend on which resampling library answered. A source already at 32,768 Hz touches no sample and reaches the identical blob |
| **E-R3** | Writes exactly the ULA2 container `uli-lite` parses — including the header's two cycle fields, whose owner is decision 4 | anything else is a second format |
| **E-R4** | **The encoder owns the closed-world premise: `rbits ≤ 5` per PAIR class, `esck ≤ 2`; refuse to emit otherwise** | the tighter bound is the format's design, not a margin: `tables_default` ships `esck ≤ 2` and `rbits ≤ 5`, training tightens `esck` further, and `esck` is *derived* — validate the final trained tables, never assume the defaults satisfy it. Home: `format::ENC_PAIR_RBITS_MAX` / `ENC_ESCK_MAX` + `CodeTables::premise()` |
| **E-R5** | **Deterministic**: same input + flags → byte-identical blob at any `--threads`, wherever the bytes come from integers; **on the reference host wherever they cross a float** (R5a threads compute, never order; R5b every decision-sum reduces in frame-index order; R5c transform constants from checked-in integer tables; R5d every tie names its winner) | IEEE addition is not associative: an unordered float reduction can flip a near-tie and change every byte after it. And "deterministic" is *per binary* — S8-4b measured that the C oracle's FP depends on its compile flags |
| **E-R6** | **Size is an argument**: `--budget BYTES` (default 32 MiB − 256 KiB), `--cap PCT` (default 74, of the 262,144-c period); compute overhead → derive the target → **refuse the whole album before encoding any frame** if it cannot fit, citing both numbers | no encoder can know the cart layout; art and viz are carved out of the audio budget, never the reverse. A silent squeeze varies by input and breaks E-R5 |
| **E-R7** | Quality parity on identical PCM: **codec-only** SNR within tolerance of 32.29 mean / 25.78 worst dB at cap 74 | the metric is codec-only — the CLI's own `verify:` line is full-band time-domain SNR, and the two must never be quoted against each other. **S9 owns the SNR arm it sets** |
| **E-R8** | The RD search carries the decoder-cycle term (`mu`) | the project's distinguishing knob: trade a little distortion for decode speed |
| **E-R9** | A 43-minute album encodes in minutes: parallel compute, ordered emit | the bake is in the edit loop |
| **E-R10** | **Never writes a ROM and never learns one exists.** Output is a file sized against `--budget`; aggregation into a cartridge is `album_bake.py`'s | the tools stay independently configurable because the set of assets per ROM is not fixed |

### The decisions code cannot re-derive

1. **Plan, then emit.** Every `SEEK_INTERVAL`-th frame's container entry needs
   that frame's bit position and its differentially coded `g`, so the encoder
   must know every frame's size and `g` before writing the header — which also
   fixes the parallel shape (frame bodies are independent once the plan is
   fixed). The default code tables are transcribed integers (provenance line,
   `publish = false`) with the lengths *computed* from the geometric model, not
   pasted; the witness is a golden of the reference's own `tables_blob
   (tables_default)` — and it had to be: 1,053 bytes of residue hid in the one
   blob region the reader never looks at, invisible to any round trip.
2. **The cycle number has one owner: the decode.** The header's
   `est_max/mean_cycles` are ours from `self_verify` (a real decode of the
   finished stream), not the reference's trial-decode estimate from the RD
   search; measured on the bytes that ship, the claim is fairer.
3. **`uli-lite` stays read-only, on purpose.** The write side lives in
   `uli-enc`; the tables-blob geometry it reproduces is duplicated arithmetic
   inside `CodeTables::parse_into`, and that duplication is *tolerated* because
   it is self-witnessing (get an offset wrong and the parse rejects) — unlike
   bounds and defaults, which drift silently.
4. **Refusal is early, whole-album, arithmetic** — never a trim until it
   squeaks in. Two non-size refusals share the mechanism (a track table that
   disagrees with the file; a `g` outside the reader's window): a blob that
   passes everything and then will not play is the failure being designed out.


### S8 — closed: byte-exactness on the `--dacw 0` arm (2026-11-23 → 2026-11-27)

The plan, the nine sub-steps, the divergence inventory and the pin ledger are
summarised in "Current state" above; the full working record (each sub-step's
measurements, the eight decisions, the residual-risk list) is in git history.
What the closed step established, in the sentences worth keeping:

- **The premise held:** the oracle is deterministic *for a given binary*. S8-4b
  measured that the shipped C oracle's float arithmetic depends on its compile
  flags — `-O2 -march=native` produced **35 fused multiply-adds, 13 on the
  encoder's decision path** — so the oracle of record is the contraction-free
  rebuild (`-ffp-contract=off -march=armv8-a`, sha256 `1991ee6c…`, **zero**
  fused sites), checked by `make uli-oracle-check`. "The reference's bytes" is
  only a well-formed phrase once the binary is named; every exactness claim here
  is same-host by construction (E-R5's float clause).
- **The difference was upstream of the coder.** S8-3's plan diff found it at
  frame 0 of `biomaster`; at a frozen plan the coder reproduces the reference's
  bits on 24 of 24 codings (S8-5, `make uli-frame-diff`). The tables were
  downstream of the plan (S8-6: fed a matching pass-1 plan, the 5,212-byte table
  region is the reference's). Instruments first, bytes never: `make
  uli-dump-plan`, `make uli-plan-diff`, `make uli-train-diff`, and the `fast`
  cell (`make uli-accept ULI_ACCEPT_ONLY=fast`, 2.4 s) as the standing progress
  signal and first regression check after any encoder change.
- **The coder's terms** (S8-5): `D` derived from the incurred `J`, the
  terminator charged, the `allz` guard in place, every term added in the
  reference's order. The committed `band_rdo` golden is a *fused* build's answer,
  so a clean build differs by 2 ULP there — expected, not a bug.
- **The test a difference must pass** governs S9, not S8: a non-exact blob is
  acceptable exactly when it is *better* — mean and worst SNR above the
  oracle's, at no more bytes. "Not byte-exact and worse" is a deficiency, never
  a stylistic difference. **S9 owns the return of improvements**: the
  reference's default `--dacw 1` DAC water-level objective and every
  search-side idea S8-0/S8-7 deleted (fine grid, full-range sweep, stacked
  training) — each as a labelled arm, off by default, admissible only by that
  licence test against the reference, not against a previous version of
  ourselves. Not scheduled.
- **The pin ledger is closed:** no frozen fixture moved; `uli-accept` MATCHes
  every cell (`fast`, `tiny`, `biomaster`, `off-default`, `adv`). The one
  flagged residual (the cross-corpus ROM figure predates the clean-oracle
  rebuild and W2) is tracked under W4.

### S1–S7 — the encoder's steps, closed (2026-11-19 → 2026-11-21)

`crates/uli-enc` implements the reference's shape end to end; its contract lives
in the crate (`src/lib.rs`, the README). What each step settled, one line each
(the dated narratives, measurements and reviews are in git history):

- **S1 — the skeleton.** PCM boundary, bit writer, plan-then-emit container,
  default tables, budget arithmetic. Its review found 1,053 bytes of residue in
  the one blob region the reader never looks at (each class carries one
  coefficient length row; `to_blob` wrote it into both) — the reason the default
  tables are witnessed by a **byte golden** of the reference's own
  `tables_blob(tables_default)`, and the reusable method note: diff a *section*
  against a built oracle, not a whole blob against a hope.
- **S2 — the forward MDCT and quantisation.** The terminator is **conditional**:
  a channel that codes all `NBANDS` bands owes no EOB symbol, and writing one
  anyway silently drops the next channel's half-spectrum while decoding without
  error. Only real audio could say so; the fixture could not.
- **S3 — the RD search.** Per-tuple `J = D + λ·R` with zero as a candidate took
  the rate ratio against the reference from 1.14–2.58× to 0.968–0.9997× at fixed
  `g`. Two expensive lessons, kept because both were relearned elsewhere:
  a rate cannot distinguish "the search failed" from "the search never ran"
  (the `--rd` flag never reached `encode()`, so the suite passed on silence —
  the report now prints the step, the λ and the `g` range unconditionally, and
  a test asserts `--rd` *changed* the album); and the reference's
  `target_bits − 3.5·NF` is the differentially coded `g` delta and the M/S bit,
  not slack.
- **S4 — two-pass table training,** worth ~1 dB at a binding budget; trained
  tables must be re-validated against E-R4 (`premise()`), since `esck` is
  *derived* by training, not copied from the defaults.
- **S5 — album assembly:** the WAV front end (a convenience over E-R2's PCM
  boundary — natively-32,768 Hz input is untouched, everything else is held to
  SNR), `--budget`/`--cap` on real sizes, and frame-parallel curve passes, which
  turned out to be nearly all of the encode time.
- **S6 — the decoder-cycle price (`mu`).** With `mu = 0` the search reproduces
  the S5 blob byte for byte; where the cap binds it is worth **1.48 dB** to the
  oracle, so it is on the critical path exactly in that regime. (A correction
  this file went through: "musearch showed no activity" was measured where the
  cap did not bind and was generalised beyond what it had earned. A measurement
  is true of the setting it was taken at.)
- **S7 — the acceptance matrix** (`make uli-accept` → `scripts/uli_accept.py`):
  our encoder and the off-tree reference on identical PCM and flags, compared
  byte for byte, localised to container regions. Its original **DIFF** verdict
  is superseded by S8's MATCH. Three things S7 was not: not a gate (E-R1 keeps
  the oracle off `make uli-test` by construction), not an encoder change, not
  the quality question — every time-domain SNR it prints must never be quoted
  against E-R7's codec-only 32.29/25.78 dB figure.

### The acceptance question, answered — and what the encoder does not have to do

**Target gate: given the same PCM and the same flags, the Rust encoder reproduces
the C encoder's blob byte-for-byte.** The plan first treated this as a hope with a
documented fallback; it is now a gate that runs today. Re-encoding off-tree with
the reference at `gba-audio/encoder` reproduced two committed corpora **exactly** —
the 129-frame fixture and the 16,553-frame `biomaster` album — and `--threads 1`
agreed with `--threads 8` byte for byte (the dated entry, with commands and
hashes, are in git history). This is S7's spec.

So the gate stands, with three refinements:

- **Measured at the PCM boundary** (`album.f32` + `tracks.tsv` → blob), not at the
  WAV boundary. The earlier reason for exempting the resampler was the wrong
  reason: it is not that `ffmpeg`'s filter is unmatchable, it is that the
  reference's own PCM preparation is **library-dispatched** — `prep.py` calls
  `gba_dac_model.resample`, which takes its FFT path when the rate ratio's
  denominator fits in 2¹⁶ and otherwise falls through to `soxr` *if installed*,
  then to `scipy.resample_poly`. The same flags can therefore yield different
  bytes on two machines depending on which library answers, which is not a
  property worth pinning a codec gate to. A source already at 32,768 Hz bypasses
  the resampler entirely — which is why the fixture has no resampler in its path.
- **The proof is a matrix, not an exhaustive sweep.** Fixture at `--threads 1`;
  `biomaster` at its build settings (`--budget 3294000 --cap 74 --threads 8`);
  one point from `adv` or `cross`; **plus one deliberately off-default sweep**
  (say `--cap 60`, budget halved). Without that last cell both encoders could
  agree by sharing a lucky path and the gate would pass for nothing.
- **It is host-qualified.** The reference builds with `-O2 -march=native`, so
  "byte-identical" means byte-identical *on the reference host* (this machine,
  where both reproductions above ran). Fine for a dev gate; worth naming so nobody
  reads it as a cross-platform guarantee — which is what E-R5's split clause now
  says, and why the default tables are frozen rather than computed at encode time.
  One datum, recorded here: the golden came out identical with and without
  `-march=native` on this host.

**Standing on this gate does not break E-R1, and this needs saying.** E-R1 forbids
a *build, link or vendoring* dependency on `gba-audio`; it has never forbidden
running the reference as an oracle, which is what `uli-album-asset` already does
when it shells out to `$(GBA_AUDIO)/build/uli_enc` to make a corpus. So the
byte-exactness gate is a host target that builds nothing of ours from C source,
calls the off-tree binary, and compares SHA-256s — the same posture the project
took for the decoder's C-pinned hashes, with the oracle one notch further out.

If exactness nevertheless proves unreachable on some input, the fallback gate is
unchanged in shape: **same rate and quality within tolerance, all E-R4 bounds
held, and a bit-exact decode** — with the C-produced blobs frozen as the reference
corpus and the Rust encoder's output pinned separately. But it is now a fallback
for a *cell* of the matrix, not for the gate: the reproductions above show the
reference is reachable on both a synthetic fixture and a real album.

Two aids fall out of the same experiment, and taking them makes a future mismatch
localise instead of becoming a bisect: the reference prints its intermediates
(`bits/frame`, λ per training iteration, the `retrain … (±x%)` delta, `g range
89..135`, `M/S frames 87.1%`, `verify: decoded N frames OK`, SNR), so `uli-enc`
should print the same columns (S5).

**Corrected 2026-11-20:** this paragraph used to end "`musearch` showed no activity on either
reproduced corpus, so S6 stays off the byte-exactness critical path *for these two*". That was
true of the two corpora and the settings it was measured on — where the cycle cap did not bind
— and it was then generalised beyond what it had earned. Measured since, on 20 s of
`bioluminescent` at `--budget 400000 --cap 74`, switching the cycle-aware re-coding off costs
the oracle **1.48 dB** (41.02 → 39.54) and moves its chosen `g` range from 66..108 to 66..113.
So it is not inert wherever the cap binds, and S6 is on the critical path for exactly the
regime where the cap is a constraint. The lesson is the one this file keeps relearning: a
measurement is true of the setting it was taken at.

Not a general-purpose codec; not portable (host only); no encoder-side seeking or
streaming; no obligation to accept non-WAV input directly; it does not validate
its own output — `uli-lite` is the oracle, in the same round-trip test that
already exists for the decoder. And, per decision 3 and **E-R10**: it does not
write ROMs, does not know `cart_bytes`, and does not decide what else shares the
cartridge. It is one asset producer among several, and the bake aggregates them.


---

## Gate verdicts

The gate *claims* live in [`../../ULI2.md`](../../ULI2.md) §Gates — the
acceptance record. The verdict history in one row each: U1 met and redefined
("oracle, not portable product", 2026-11-14); U2 met from Phase 0; U3 met
(2026-11-14); U4 met with the gate total and 13.73 points of margin (2026-11-19);
U5 met on a GBA SP (2026-11-16), its 1 Hz-redraw defect retired with the
standalone player's UI (W4); U6 met after the "≈15.0 KiB stack" figure was
withdrawn — it was an artifact of stack-local twin buffers, and the measured
high-water is 948 B bench / 1,988 B gate (the same lesson as the stack/`.iwram`
budget in W3.4a, one level down); U7: licensing settled 2026-12-11 (first-party
MIT), `publish = false` until a standalone format spec exists.
