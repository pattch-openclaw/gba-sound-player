# TTS Plan of Record

**Status**: Active  
**Date**: 2026-12-31 (R0 opened, closed out through R0.3, and made unloseable by R0.4's fold witness + per-push CI leg; a listener's corpus playthrough then found the **over-ring** hang — a whole-word offer wider than the ring spinning the sync loop forever — now refused by name on both sides of the fold, corpus ROM completes with `skipped=19` + `MATCH` + `PASS` and the listener confirms every non-refused word is intelligible on hardware; playing over-ring words is the streaming seam's job (an F6 requirement). **R0 CLOSED 2026-12-31** — the last item, the three pre-existing red `tts-test` lib tests, was fixed-or-deleted and the fold gate's `--lib` exclusion lifted. Same day, **F3a landed**: the ruled seam contract turned F2's two red legs green and the streaming ROM now drains to producer-done on an honest `drain:` line — the deadlock and the booked loss are gone; what remains of streaming is F0's margin, F3b's numbers, and the listener's word at C3. F0 leg 0 landed AND ruled 2026-12-31: the priced-fallback harness (`make tts-fallback-preview`) and the listener's verdict — naive rejected, **retuned accepted as insurance, `SamClock` preferred** — so the ≥ ~700 clock branch is now a named, pre-listened profile and F0's measurement leg (1) is unblocked. **F0 leg 1 landed 2026-12-31**: on-target phase probes (`make tts-probe`, audio unarmed) attribute the ~800 — render core ≈ 780 c/sample (77 % of the synth span), reciter 172, the u8↔FIFO round-trip ≈ 120, pipeline ≈ 1,134 c/sample = RTF 1.49 — and the runner is now stopped at the verdict line, making ROM iteration seconds where it was minutes; the "reciter is not a lever" ruling is corrected by measurement, and the streaming arm's dead `last_pull` wiring (every C2c phase figure since) is fixed.
**F0 leg 5 landed 2026-12-31/01-01**: FIFO bytes are carried producer→ring→bridge (the
`conv`/`widened` counters read 0), drain-before-finish closes a per-chunk tail drop, the probe's
attribution closes — render window = spans 54.6 % + wrapper 28.8 % + entry/exit 3.9 % + between
12.5 % — and names the next lever: `position / 50` compiles to a runtime `__aeabi_uidiv` on
thumbv4t (no `umulhi`), ≈ 225 c/output-sample outside the unit spans plus a division per
`render_sample` bit-write inside them — division-elimination is leg 3's first item.
**F1 landed 2027-01-01**: the streaming ROM's verdict is honest — seven ledger terms fold into
one anchored `PASS`/`FAIL`, led by the **ruled zero-underflow** acceptance term (user ruling
2027-01-01, option (c): zero, not a bound — the streaming gate lands and stays RED on
hello/sentence, `underflows0` the only busted term, until F0's margin and F3b's sizing buy the
dips out). The byte-path-loss arm that printed a mid-run `FAIL` and fell through to `PASS` is
closed; falsified four ways, incl. the F3a-era never-ends class.)
**F0 leg 2 landed 2027-01-01**: the placement A/B ran its three arms on the corpus probe,
and the same day a **product ruling** (`TTS is mutually exclusive of the album audio codecs`,
user) retired the amendment's music+TTS-coexistence premise — so the default arm is
**`TTS_PLACE ?= iwram`**: hot tables in `.iwram` plus the bit-expansion body and
`process_frames`, synth 890.2 → **864.5** c/sample (6,176 B placed on the streaming/probe
link, 7,456 on the sync link; ≥ 25 KiB of stack remains on the codec-free link the product
lives on). `ewram` keeps the main win (−20.7 of the −25.7) at zero stack cost, selectable;
content falsified unchanged across all three arms (fold MATCH, pins). **Pinning the per-unit
drive to `.iwram` measured a net loss (875.5)** — the cross-memory call per unit eats the
fetch win; the code-pin re-opens only in a link whose caller is pinned too. `mix` saturates
at EWRAM (arithmetic-bound, the `FINDINGS-IWRAM-PLACEMENT` lesson re-confirmed); `write` does
not move with placement — it is the EWRAM heap writes leg 3's LUT prices against. See
"F0 leg 2 as landed".  
**F0 leg 3's first item landed**: `OutputBuffer` carries its sample count incrementally — no divide
executes on the render path (thumbv4t compiles constant `/ 50` to a `__aeabi_uidiv` libcall); corpus
probe arm: CORE 382.1 → 287.2 c/output-sample, synth span 1066 → 890 c/sample, Σ-advance row
byte-identical; see "F0 leg 3 (first item) as landed".  
**F0 leg 3's second item was a harvest, and the harvest killed the LUT (2027-01-01)**: the bit-
expansion is **phase-coupled** — 0 of the 584 reachable (family, pattern) pairs is phase-free,
the classes are contiguous in `rem` but differ internally (not a shift of one pattern), and a
byte-exact content table would be ≈ 40 KiB — so the plan's "256-entry LUT of two-word values"
is falsified. The witness is pinned as sam-lite `renderer::expansion_harvest` assertions; the
`write` lever (130.3 c/output-sample, placement-invariant) stands, re-scoped to in-loop work —
visible-span stores, a slack pad, a specialized carry; see "F0 leg 3 (second item) as landed".  
**F0 leg 3's third item landed 2027-01-01**: the in-loop write-path shrink — `write_expansion`
stores each bit's value over its visible span only (deferred one advance, final 5-byte window
flushed whole), the `OutputBuffer` carries a derived `position()` and a `SLACK`-4112 pad so the
stores are unconditional and check-free, and `ary` loses its position RMW and `TIMETABLE` load.
Σ-advance byte-identical; fold/hash pins unmoved; **and the probe re-attributes the `write`
window: it brackets the *voiced mixer* `ary(0, ·)`, not the bit loop — the bit path measured
≈ 13.5 all along.** CORE 262.0 → **248.0** c/out-smp (`write` 130.3 → 116.7), synth span
864.5 → **852.8** (1135‰ → 1119‰ of the 761-c clock); see "F0 leg 3 (third item) as landed".  
**F0 leg 4 refined 2027-01-01 — plan only, no code**: a code survey at HEAD (`8fda5e1`) priced both
named levers against the actual loops. The reciter's 172 c/sample has a concrete substance:
`find_matching_rule` materializes a `ReciterRule` — two pattern parses and three heap `Vec<char>` —
for **every rule, for every input character, before the first-character filter can reject it**
(392 `RULES` entries ⇒ ≈ 1,170 allocations per character — recounted at HEAD: **403** entries
⇒ ≈ 1,209; `rules.rs` is unchanged since its introduction, so the survey undercounted the
table rather than the table having grown). Allocation churn on the SAM arm remains
**unmeasured** (leg 1's scope note), so the allocation lever must carry its own probe row before any
optimization. The leg therefore splits into **PR A** (reciter-churn elimination; its A/B already
exists as leg 1's front-end row) and a **conditional PR B** (allocation shape — instrument first,
optimize only if the row fires; a "term negligible" landing is a legitimate outcome). One PR is
refused: one claim per verdict, each lever its own A/B (F0's own rule; leg 3's three-PR precedent).
See "F0 leg 4 — refined plan".  
**F0 leg 4 PR A landed 2027-01-01**: the reciter scan stopped allocating — the rule scan is now a
const-built A–Z bucket index over pattern strings (step 1 gated the first-character rejection on
the raw `&'static str`; step 2, priced by step 1's re-measure, deleted the per-character 403-rule
walk outright). The corpus probe's reciter row **172.2 → 19.0 c/sample (−89 %)**, synth span
852.8 → **699.5 c/sample (918 ‰ of the 761-c `SamClock` period)** — inside the judgment band,
adjudicated by F3b's evidence per the ruling, and still probe-inflated per rule 8. Phoneme/fold/hash
pins unmoved; Σ-advance byte-identical; the streaming gate stays red on `underflows0` alone
(hello 7, sentence 23 → 20). See "F0 leg 4 PR A as landed".
**F0 leg 4 PR A′ landed 2027-01-01**: the rule representation is now typed, not parsed. One
const parser turns the vendored `"(prefix(source)suffix)"` strings into a POD rule table at
compile time (bucket-sorted, zero runtime parsing, zero survivor allocation, `character_rules()`
a const slice — 0 allocations in the reciter path), the text is a byte buffer with a 256-entry
flag table, and a malformed rule is a compile error. The corpus probe's reciter row
**19.0 → 2.3 c/sample (−88 %)**, synth span **699.5 → 682.9 c/sample (896 ‰)**, hello-arm synth
703.7 → 676.7, worst span halved; phoneme/fold/hash pins unmoved (a sixth pin covers the
byte-ingest mapping), Σ-advance byte-identical, the streaming gate stays red on `underflows0`
alone. See "F0 leg 4 PR A′ as landed".
**F0 leg 4 PR B landed 2027-01-02**: the allocator row is defined in **cycles, not counts** — timed
windows at the known construction sites (`SamIncrementalRenderer::new`, with its
`OutputBuffer::new` prefill sub-window), sum + min/max, printed amortized c/sample and worst-case
in DMA periods. It reads: prefill ≈ 1.1 c/sample on the corpus arm (0.14 % of the clock), assembly
remainder ≈ 0, worst prefill burst 9.0 % of a period (an F3b sizing fact) — and the prefill
falsification caught that **the 128 fill is load-bearing content**: the batch leading-silence trim
reads it, and changing it reddens the fold pins and the incremental parity pins. Commit 2 therefore
fires on neither ground; PR B lands as the planned instrument plus a recorded term-negligible
section. **F0's lever menu is exhausted — the ladder's next step is F3b**, whose zero-underflow
evidence adjudicates the ~680 c/sample judgment band per the ruling. See "F0 leg 4 PR B as landed".
**F4-scout landed 2027-01-02 and F3b is NOT the next step anymore.** The delivered-stream preview
(`make tts-delivered-preview`) found the defect F4 was built to catch, and it is worse than the
named tail gap: the streaming drive emits canon-exact audio for **1,158 samples**, then a single
**stuck FIFO byte (0xD0) for the rest of the run** (7,494 bytes on hello), ending short. The freeze
bisects to `SamIncrementalRenderer::drain_ready` alone — engine-direct is clean, the full backend
is byte-faithful to the wrapper — and every green suite agrees with **itself** (the wrapper parity
leg compares the wrapper's two shapes, both equally corrupted; the fold pins cover the sync path).
Streaming is unintelligible primarily because of **this content bug**, not the dips — and the
listener's 2027-01-02 pass says so directly: the no-dip stream is itself unintelligible, its
**voiced content missing altogether** ("Hello" → "H … p"), while the dip-injected reconstruction
matches the ROM's sound. *(An earlier draft of this row called the between-dip stream "~70 %
clean audio" — wrong: past the freeze those bytes are stuck DC, not audio. Corrected by the ear
the same day; the correction is kept as the lesson.)* See "F4-scout as landed".
**F4 landed 2027-01-02**: the concurrent canon is a witness, not a hope —
`tts-fifo-witness --stream` drives the real `GenericTtsBackend` byte path and
folds the whole stream (hello/sentence/smoke/corpus pinned, `--test
tts_stream_fold_host`, per-push); the streaming ROM folds the bytes its ring
accepted at both push sites and folds `MISMATCH` into its verdict via the
Makefile-injected `TTS_EXPECT_STREAM_FOLD`. Hello, smoke and the **full corpus**
all read `fold … MATCH` + seven terms green + `underflows=0` on mGBA; the
2,173,842-byte corpus canon carries every one of the 19 over-ring words the sync
shape refuses. Falsified: a witness-byte drift keeps the ledger green and is
caught by the fold alone (M1); a witness-construction drift reddens 4/7 host
legs (M2 — which itself caught a mutation-verification miss, see the row). See
"F4 as landed".
**F5 RULED 2027-01-02 — the batch leading-silence trim stays DELIBERATELY ABSENT for the
incremental/streaming path; record-only landing, no bytes moved.** The listener's ruling: the
streaming backend's audible output is already correct and adequate, and trim parity would trade
inaudible head bytes for a re-baseline of every stream fold pin — so the incremental path keeps its
leading silence and the head stays part of the pinned streaming canon. Measured at this ruling
(parity harness, speed 64): "Hello" carries a 3-byte silent head (9,245 streamed vs the 9,242 batch
pin); the sentence fixture's silent head is 1,247 bytes (24,962 raw vs 23,715 batch). No engine, ROM
or pin change accompanies this; F5's suggested trim-aware equality in `test_incremental_hash_parity`
was scoped out of the landing by the ruling — the guard against drift is the F4 stream fold: any
move of the head is a same-PR fold-pin re-baseline under the no-silent-re-baseline rule, never
silence. **The ladder's next step is F6** (quiet-build RTF of record + the 266-token audible corpus
witness), then C3 and C4. See the F5 entry under "C2.5 follow-ups".
**Scope**: All TTS work in this repository — engine integration, audio output, benchmarking, optimization

This is the **single plan of record** for TTS work. It consolidates the threads that were previously scattered across multiple documents.

---

## Goal: Streamed SAM TTS on GBA ROMs, Validated Against Host Pins

The deliverable is a **sample-level concurrent TTS streaming engine** running on the GBA that:
1. Synthesizes speech incrementally (frame-by-frame) while DMA playback drains concurrently
2. Produces byte-exact output matching batch `speak()` synthesis (validated via FNV-1a hash pins)
3. Handles novel-length texts with constant memory footprint
4. Supports granular suspend/resume at sample-level granularity

**Specification**: [`SAMPLE_LEVEL_STREAMING_SPEC.md`](SAMPLE_LEVEL_STREAMING_SPEC.md) — 10 acceptance criteria, architecture, API design, implementation phases.

---

## Current State (2026-12-30)

### What works

| Component | Status | Evidence |
|---|---|---|
| Host lib compiles | ✅ | `cargo test --test tts_synthesis_host --no-run` clean (after 2026-12-30 fixes) |
| Batch synthesis: "Hello" pin | ✅ | `0x405c91519386e5ab`, 9,242 samples — passes |
| Batch synthesis: sentence pin | ✅ | `0xd4c401ab8c3a3d6a`, 23,715 samples — passes |
| Batch synthesis: corpus pin | ✅ | `0x546d7a6bd506f3ac`, 129,825 samples (truncated at 128 KiB) — passes |
| Incremental ≡ batch byte-exactness | ✅ | Hello + sentence match batch pins; corpus complete via drain (Gap A + D fixed) |
| Host streaming pipeline tests | ✅ | 7/7 pass (Gap E fixed: ring buffer + batched push) |
| Host synthesis tests | ✅ | 10/10 pass (Gap F fixed: batched-push verification, speed direction) |
| Sync SAM playback audible on mGBA | ✅ **Restored 2026-12-30 (R0.2/R0.3)** | Listener: "Both the hello and call me ishmael ROMs produce intelligible audio with the correct words, with no stereo defects. Both ROMs pass." Whole-word sessions, pinned `fifo_byte`, L=R stereo, gaps between words — the #340 shape. ROMs `tts-r02-sam-hello.gba` / `tts-r02-sam-sentence.gba`. |
| Streaming ROM builds and boots | ⚠️ Log-only | Builds and logs `PASS`, ~800 c/sample — but no intelligible speech (C2.5 #4 consumer-seam latch). The sync reference it needed now exists. |
| SAM engine (`crates/sam-lite/`) | ✅ | no_std, zero deps, i16 output, reciter+parser+renderer complete |
| Incremental renderer code exists | ✅ | `IncrementalSamRenderer` in `crates/sam-lite/src/renderer/incremental.rs` |
| Generic streaming backend code exists | ✅ | `GenericTtsBackend<R>` in `examples/tts_bench/src/generic_backend.rs` |
| SAM incremental bridge exists | ✅ | `backend_sam_incremental.rs` wraps `IncrementalSamRenderer` as `IncrementalRenderer` trait |
| Voice configuration system | ✅ | `voice_config.rs`, bake-time defaults, speed=64 default |

### What does NOT work

| Component | Status | Root cause |
|---|---|---|
| Audible intelligibility on mGBA — **streaming** backend, both fixtures | ❌ (audible pass open) | The seam is closed (F3a, below); the **ear** has not ruled. The streaming `PASS` is no longer unconditional (F1, 2027-01-01): the ROM reads `FAIL — backend=sam-streaming` with `terms: … underflows0=[FAIL]` by the ruled zero-underflow term, and stays red until F0's margin and F3b's sizing buy the dips out — counted **and gated**, never hidden. C3's verdict is the listener's, on the F6 witness. The sync half of this row was closed by the R0.2 restoration, listener-verified 2026-12-30. **2027-01-02 the ear re-ruled: unchanged — and the cause is now content, not margin: the wrapper `drain_ready` freezes the voiced path at sample 1,158; that fix and the dips both precede F3b (see "F4-scout as landed").** |
| Streaming ring drains at all | ✅ **Fixed by F3a 2026-12-31** | C2.5 #4's consumer seam: the `Starved → finished` latch and the booked drop are gone (F2 legs green, 11/11). Both streaming ROM fixtures drain whole: `drain:` rows read `ready=0 dropped=0 ended=tail drained=yes`, `consumed == ring_pushed`. |
| RTF ≤ 1.0x on streaming path | ⚠️ Unmeasured cleanly | Current 1286‰ figure inflated by println overhead; needs re-measurement after C2.5 fixes |
| Suspend/resume API | ❌ | Not implemented |

---

## R0: Restore the audible baseline — CLOSED 2026-12-31 (R0.1–R0.4, the over-ring listener fix, and the three pre-existing reds)

A listening session against `main` (`cbb75f5`) found **no path to intelligible speech — neither backend, either fixture**. The four-ROM matrix was built from one tree; the report is verbatim:

| ROM | Backend | Fixture | Listener report (verbatim) |
|---|---|---|---|
| `tts-baseline-sam-hello.gba` | `sam` (sync) | "Hello" | "somewhat glitchy 'Hello', possibly cut off at 'Hell' but definitely not correct" |
| `tts-baseline-sam-corpus.gba` | `sam` (sync) | 2-paragraph corpus | "I hear possibly duplicated audio, 'Call Call me Ishmael', then fully glitchy audio that is unintelligible" |
| `tts-baseline-stream-hello.gba` | `sam-streaming` | "Hello" | "brief noise only, then silence" |
| `tts-baseline-stream-corpus.gba` | `sam-streaming` | 2-paragraph corpus | "Noise, with gaps, and then glitchy audio, no intelligible phonemes" |

**This is a regression.** The merged state of PR #340 (merge `f05e683`, 2026-12-28) is recorded here and in `AGENTS.md` as "a working synchronous generate→play loop with word-level splitting and DMA playback on mGBA", under the fixture rule *"'Hello' fixture must remain intelligible after any change"*. No gate enforced that rule: every ROM in the matrix logs `PASS` at HEAD, which is the concrete cost of ROM-side assertions that never reach the verdict (follow-up F1, pulled forward by R0.4). The regression window is `f05e683..cbb75f5`.

### R0.1 baseline row — recorded 2026-12-30: `f05e683` speaks ✅ (left channel)

| row | revision | ROM | sha256 | verdict (verbatim) |
|---|---|---|---|---|
| **R0.1 baseline** | `f05e683` (#340 merge, 12-28 08:28) | `tts-baseline-sam-hello-f05e683.gba` (repo root, untracked, 238,348 B) | `4eccdc1074278e73e9b41e3809d0a517fc210db9f9189a9b6196ff5891b94094` | *"this is much better, but has an old stereo issue where the left channel is playing the correct audio while the right channel is playing something else entirely / glitchy. That being said, the left channel for this 'Hello' build is **correct**"* — 2026-12-30 |

**Provenance.** Detached checkout at `f05e683`; `. .agents/env.sh && make tts-bench-rom TTS_BACKEND=sam` (the fixture is the revision's built-in `"Hello"` — `TTS_SAM_TEXT` does not exist yet at that commit), copy the artifact, return to `main`. Pinned toolchain identical to HEAD (`nightly-2026-09-04`); cargo compiled the tree's exact sources fresh; the `format` pre-step touched nothing. This ROM speaks at **speed 80** (the `SPEED` constant; voice-config and its speed-64 default postdate it).

**The right-channel defect is a known, in-window-fixed bug — not a reopened #340 question.** The `f05e683` sync loop pushes mono (`push_bytes(&fifo, &[])`); `push_bytes` with an empty right plane writes left only, and the ring's reset/truncate contract deliberately never zeroes ring bytes (`gba-playback`), while the scaffold walk *does* push both channels (its sync-arm feed is the corpus). So the right channel replayed stale walk/corpus ring bytes — precisely the defect `a3b0afb` ("Fix stereo audio output for TTS — duplicate mono to both channels", in-window) names and fixes. The restored loop expresses the duplication at the DMA hand-off, not by carrying a second channel through the pipeline (the mono ruling, R0.2); the baseline row therefore passes on the mono/GBA criterion the #340 experience was recorded against.

**Consequence for R0.1's method:** the recorded-good state speaks, so no redirect is needed and the ear-walk is demoted from discovery tool to contingency (see revised R0.1 below).

### Facts recorded while assembling the matrix (verified against HEAD; no fixes made here)

- **Three coexisting i16→FIFO conversions.** The scaffold walk converts through `gba_playback::playback::convert_frame` (the pinned product path); the streaming section calls its twin, `fifo_byte`, directly (byte-identical); the **sync playback section** hand-rolls `((s >> 8) + 128) as u8` at both sites in `main.rs` (its priming loop and its chunk loop). The pinned conversion is `(s >> 8) as u8`, unit-tested at silence → `0x00` — FIFO mode is signed 8-bit — so the `+128` form diverges by a half-scale DC offset plus sign-mapping distortion at zero crossings. It is the exact expression the #369 review refused for the streaming path.
- **Where the `+128` came from.** The family was introduced by `c52f6ba` ("Fix SAM sample conversion for GBA FIFO (add silence offset)"). `918f38e` later replaced it with `fifo_byte` in the **streaming** arms only — its own message: *"The old code added DC offset (+128), causing distortion and wrong audio levels"* — and left the sync section holding precisely the expression that commit condemns. The sync distortion therefore has a named, in-repo history; it is not a DMA mystery.
- **`+128` is not the whole sync story — truncation is the second, independent half (new 2026-12-30).** `810a8a2` ("Add FNV-1a hash validation for TTS synthesis") rewrote the sync arm into its current flow-control shape: each chunk synthesized via `sam_lite::speak_limited(..., target = (free/2).min(MAX_CHUNK_SAMPLES = 4096))`. `speak_limited` → `render_limited` **truncates**; the tail is never re-queued and `chunk_idx` advances past it. "Hello" is 9,242 samples — it is synthesized to ≤4,096 (~44%), which *is* the listener's "possibly cut off at 'Hell'", written in code, not a DMA mystery. The same commit switched the sync arm to `split_for_synthesis` sentence chunks (the word-level split `7265999` had introduced to respect the 8 KiB renderer cap is gone), so "Call me Ishmael." (23,715 samples) survives as its first ~17% and every chunk re-crosses the renderer cap. Consequence: **deleting the `+128` alone cannot restore sam-hello.** And `810a8a2`'s own `[PRIME] … hash=` line prints the *truncated* first chunk's hash — never compared against the host pin it was added to validate; R0.4's fold would have caught the whole defect class at landing.
- **Starved→FINISHED is correct in the loop it was written for and fatal in the one it now lives in.** `feeder()` latches `FINISHED` permanently on one starved chunk (and early-returns forever after). Under `f05e683`'s per-chunk play→teardown→reset loop that *is* the stop mechanism; under concurrent flow control a transient starve is the normal regime, so the consumer dies once and the rest of the ring sits undrained — the same latch behind C2.5 #4's "feeder served 3 chunks" then silence.
- **Each observation matches a suspect already on record — none accepted without proof.** Sync distortion ↔ the `+128` conversion; the cutoff at "Hell" and the corpus's chopped-attack garbage ↔ the `810a8a2` `speak_limited` truncation (+ sentence-split over the 8 KiB cap). The "Call Call" duplication ↔ the pre-buffered chunk-handoff family (`5546295`, `2677e50`, `db5b640`) — still no mechanism found statically at HEAD; stays a suspect, not a conclusion. Stream-hello "brief noise, then silence" ↔ the C2.5 #4 consumer-seam latch — this very matrix's `stream-hello` run logs 8,134 samples pushed, **feeder served 3 chunks**, `PASS`.

### The matrix, for regeneration at any revision

```
make tts-bench-rom TTS_BACKEND=sam                          TTS_SAM_TEXT=Hello TTS_BENCH_ROM=tts-baseline-sam-hello.gba
make tts-bench-rom TTS_BACKEND=sam,tts-corpus-text                              TTS_BENCH_ROM=tts-baseline-sam-corpus.gba
make tts-bench-rom TTS_BACKEND=sam-streaming                TTS_SAM_TEXT=Hello TTS_BENCH_ROM=tts-baseline-stream-hello.gba
make tts-bench-rom TTS_BACKEND=sam-streaming,tts-corpus-text                     TTS_BENCH_ROM=tts-baseline-stream-corpus.gba
```

Baseline row regeneration (one extra row, not part of the HEAD matrix): `git switch --detach f05e683 && . .agents/env.sh && make tts-bench-rom TTS_BACKEND=sam && cp tts-bench.gba tts-baseline-sam-hello-f05e683.gba && git switch main`.

One audio variable per ROM: the scaffold feed/walk section *runs* in SAM builds (its feed line logs the corpus on every SAM arm — `feed_text`'s sync arm is still `corpus::TEXT`) but its prime/arm/play tail is `cfg(not(feature = "backend-sam"))`-skipped, so the walk's samples never reach the speaker and each ROM plays only its playback section's fixture (the walk is flow-controlled — it stops when the ring fills — so this costs seconds of boot, not minutes; verified by probe build at `cbb75f5`: `feed: … for 1507 bytes`, then `sam: starting pre-buffered playback for 'Hello'`).

### The plan — R0 is the sole active effort; C2.5/F work is blocked until it closes

- **R0.1 — Baseline row: DONE (✅ speaks, left channel — table above). Ear-walk: demoted to contingency (re-scoped 2026-12-30).** The walk was written to *find* where audio broke; the sync half of that discovery is now settled statically: `c52f6ba` introduced `+128`, `810a8a2` introduced the truncation + sentence-split, and both deltas from `f05e683` are quotable in the tree. So R0.2 proceeds directly; the walk runs only if the restored build still fails to speak, in which case something beyond the loop body drifted under it and the ear locates it. **The walk list is corrected:** the window opens at `f05e683` (12-28 08:28), and `git log f05e683..cbb75f5 -- examples/tts_bench/src/main.rs` contains seven commits the original walk list omitted before its first entry `5546295`: `30eadfa` (voice-config — sync speed 80→64), `b2ad32b`, **`a3b0afb`** (mono→stereo L=R push — an audible-path change), `cc55597`, `b72f46e`, `9ac7501` (docs), **`c565a52`** ("Revert to synchronous TTS playback", likely the last tree resembling the good loop). Corrected chronological walk for the sync arm: `30eadfa → b2ad32b → a3b0afb → cc55597 → b72f46e → c565a52 → 5546295 → 2677e50 → 09b4ba3 → c52f6ba → db5b640 → 810a8a2 → b5a1ef9 → 4d63e77 → 04757ce → 7cd9c76 → a03d360 → 31c55f3 → b33af77 → 918f38e → d2458a9 → cbb75f5` (`b33af77` is streaming-only — it never touches `main.rs`'s sync arm). Criterion per revision, one line of log: *"Hello" intelligible and complete, yes/no*; record every row so the next person does not re-listen.
- **R0.2 — Minimal restoration PR — LANDED in the working tree 2026-12-30, pending R0.3's ear; see "R0.2 as landed" below.** It ports the `f05e683` loop shape forward and does **not** repair the flow-control loop: per-chunk **whole-word `speak()`** (`split_whitespace` — no `speak_limited`, no `split_for_synthesis` on the sync path), conversion through the pinned `fifo_byte` (the `+128` deleted), the `a3b0afb` **stereo L=R duplication kept**, and **per-chunk prime → arm → wait-starved → teardown → reset** — the shape that makes the `Starved→FINISHED` latch correct rather than fatal. Keep HEAD's harness around it: fixture selection, corpus target, log lines. What is *not* restored: the flow-control/concurrent sync form — its truncation, its Starved-latch interaction, and its sub-real-time producer are exactly what the streaming seam (F3a's contract, F3b's numbers) exists to redesign; concurrency belongs to streaming, not to a second copy of it in sync. No renderer changes, no streaming changes, no re-litigating `+128` in either direction — `fifo_byte` is pinned by unit test and shared with the shipped playback path. If "Call Call" survives this restoration, *then* it gets its own suspect hunt (`5546295`-family). Recorded decision: **speed stays at the voice-config default (64)** and the run line **prints it** (`speed=64 pitch=100`); at 64 the hello ROM's first-chunk i16 hash equals the host pin — see the landed section — which is the content witness speed-80 could not offer.
- **R0.3 — Re-record the baseline.** Rebuild the matrix on the restored tree. Acceptance is the listener, not the log: **sam-hello intelligible and complete; sam-corpus intelligible with the word-gap pauses** — the #340 user experience, gaps and all. The baseline is the first commit where both rows pass; its shas and the matrix result are recorded in the table above. The row for sam-hello at `f05e683` (left channel ✅) is already on record above and is not re-listened; the restored build is compared against it. Listening is stereo on mGBA: expect **both** channels carrying the same "Hello" — via the L=R duplicated push until the mono follow-up lands — so right-channel silence or foreign audio in the restored build is a defect.
- **R0.4 — Make the baseline unloseable.** The gap the regression slipped through is a gate, not a person. Add the one log line the ear can trust: the sync section folds the bytes it *pushes to the ring* (`fold_fifo8`) and compares against the host witness's fold for the same fixture — F4's mechanism, applied to sync — folded into `PASS`/`FAIL` per F1's rules. That is the first F-ladder item pulled forward, and its justification is on the record: green log gates passed three days of broken audio. Note what the fold witnesses, which the current `[PRIME] hash=` line demonstrably did not: the fold is over the bytes **actually pushed to the ring**, so a truncated word (the `810a8a2` defect class — 4,096 of 9,242 samples) and a mis-converted word (`+128`) both diverge from the host witness's fold of the complete fixture. It catches both halves of the R0 sync regression mechanically.

#### R0.2 as landed (this PR) — 2026-12-30

Sync arm of `main.rs` (`cfg(all(backend-sam, not(backend-sam-streaming)))`) rewritten from the flow-control form to the `f05e683` shape (312 old lines → 210 new):

- **Whole word per chunk, no truncation**: `sam_lite::speak()` over `split_whitespace()` chunks; `speak_limited`/`split_for_synthesis` gone from the sync path.
- **Pinned conversion**: `fifo_byte` at every sync site; both `((s >> 8) + 128)` expressions deleted.
- **Stereo kept** (`a3b0afb`): every byte pushed to both channels — a mono push replays stale ring bytes on the right (the baseline row's defect).
- **Per-chunk play sessions**: prime → arm → wait for the feeder's `Starved` stop → teardown → reset, exactly as `f05e683`; this is also where the inter-word gap lives.
- **New for the restoration (a latent `f05e683` flaw "Hello" never exercised)**: each word's push is **padded to a whole number of DMA periods with zero bytes** (silence in the signed FIFO — literally the head of the word gap). Without it, any word shorter than one period (512 samples ≈ 23 ms) makes `take_chunk(…, finished=false)` report `Starved` and `prime` refuse the chunk — the corpus is full of such words.
- **Verdict honesty (sync half of F1, minimal form)**: a failed synthesis, refused prime, or per-chunk timeout prints `FAIL — backend=sam` and sets `COLOR_FAIL`; `PASS` is no longer unconditional on the sync path.
- Log keeps the first-chunk `hash_samples_i16le` witness and now prints the voice speed on the run line.

**ROMs built for the ear** (repo root, untracked):

| ROM | fixture | sha256 |
|---|---|---|
| `tts-r02-sam-hello.gba` | "Hello" | `42cf53d4a9d15ae8aa0c5db5525cb6be7a28a4f066984c7cdf0707682ec33da3` |
| `tts-r02-sam-sentence.gba` | "Call me Ishmael." (`TTS_SAM_TEXT`) | `690390ab3547d4201f4173a1df94f2da5025a5498e550f7261364de49d41b34b` |

Build: `make tts-bench-rom TTS_BACKEND=sam [TTS_SAM_TEXT='…'] TTS_BENCH_ROM=…`. Pre-existing cosmetic noise: the boot scaffold walk still prints its `WARNING ring buffer full` lines before the sync section starts and resets — not part of the sync loop, not fixed here.

**Headless plumbing witnesses (log-only, *not* audio truth):** hello — `first chunk 'Hello' (9242 samples, hash=0x405c91519386e5ab)` **equal to the host pin** → the whole word synthesized at speed 64, content matching batch `speak()`; 19 periods served = 9,728 = padded length; `PASS`. Sentence — 3 chunks played in 3 sessions (`Call` 5,388 / `me` 3,106 / `Ishmael.` 15,213 samples), `PASS`. Word-sum 23,707 vs the whole-sentence pin 23,715 is the word-chunking prosody, expected for this shape.

#### R0.3 baseline re-recorded — 2026-12-30: **PASS on both rows** ✅

Listener verdict, verbatim: *"Both the `hello` and `call me ishmael` ROMs produce intelligible audio with the correct words, with no stereo defects. Both ROMs pass."* Intelligible and complete (sam-hello) ✅; intelligible with the word-gap pauses (sam-sentence: `Call` / `me` / `Ishmael.` as three gap-separated sessions) ✅; both channels carrying the same audio ✅. The baseline is the R0.2 restoration commit; the listened ROMs are `42cf53d4` (hello) / `690390ab` (sentence) above — the committed source additionally carries a rustfmt normalization (line-wrap only) whose rebuild reproduces identical headless witnesses (hash pin `0x405c91519386e5ab`, 19 periods, `PASS`) at artifact sha `a3e6f1eb` for hello.

**Outstanding for R0 close:** ~~R0.4's fold witness~~ — landed 2026-12-30; ~~the three pre-existing reds~~ — **fixed-or-deleted 2026-12-31 (section "R0 close" below). R0 is closed.**

#### R0.4 as landed — the FIFO fold witness (2026-12-30)

Two artifacts, one byte stream, one verdict:

- **The witness (host).** `src/fifo_witness.rs` defines the fold canonically — per `split_whitespace` word: whole-word `speak()` at the baked `current_voice_config()`, crate-pinned `fifo_byte`, zero-pad each word to whole `chunk_samples()` periods, absorb every byte left-channel into one streaming `Fnv1a64` (all three shared with the ROM by import, not by copy). `src/bin/tts-fifo-witness.rs` (`required-features = ["fifo-witness"]`, host-only module) prints it; `make tts-bench-rom` runs it for the exact fixture the ROM will play (`--corpus` or the scalar `TTS_SAM_TEXT`) and injects the value as `TTS_EXPECT_FIFO_FOLD`. Deliberately *not* shared with the ROM's loop: the witness goes fixture→bytes through the engine and the pinned conversion, so a ROM-side drift cannot agree with itself. `build.rs` adds `rerun-if-env-changed` for `TTS_EXPECT_FIFO_FOLD` **and** `TTS_SAM_TEXT` (the latter was a latent staleness bug: `option_env!` without it never rebuilt on fixture change).
- **The fold (ROM).** The sync arm folds the **left-plane bytes the ring accepted** — credit and fold move together at the single push site — and compares against the injected expectation before the verdict: `fold pushed=… expected=… MATCH|MISMATCH`, mismatch sets `FAIL`. Built without the env var, it prints the fold and `no TTS_EXPECT_FIFO_FOLD in this build` (a bare `cargo build` stays possible; the gate lives in `make`).
- **The pins (host).** `tests/tts_fifo_fold_host.rs`: "Hello" = `0x6be2d6f4ff1cb451`, "Call me Ishmael." = `0x0d6917939d329afa` (recorded 2026-12-30; renderer at `751b6a4` parity, speed 64, chunk 512), plus an anti-pin asserting the `c52f6ba` `((s >> 8) + 128)` expression folds to a *different* value. `fifo_witness.rs` unit tests pin the padding rule (padded ≠ unpadded, and the witness equals padded) and the offset-basis-on-empty case. Corpus witness is computed per build; not pinned — corpus text is a generated artifact (observed `0xc84ff684f7366fbc` 2026-12-30, before the over-ring refusal; `0x8e2f549a7cb6fa7d` since — see "over-ring" below).
- **Falsified, as the rules require.** Re-seating `c52f6ba` (`+128` at the ROM conversion): `fold pushed=0x5f66fbf882706651 expected=0x6be2d6f4ff1cb451 MISMATCH` → `FAIL — backend=sam`. Re-seating `810a8a2` (`speak_limited` ≤4096): `MISMATCH` → `FAIL`. Both reverted; clean rebuilds `MATCH` + `PASS` on hello and sentence. The corpus ROM builds with its witness injected (`--corpus` wiring verified); its headless playthrough did not reach its closing verdict until the over-ring fix below — **the corpus ROM had never in fact completed**, and a listener's playthrough a day later found out why.
- **Plumbing notes:** `extern crate alloc` un-gated in `lib.rs` (the `cfg(any(test, target_arch = "arm"))` gate does not fire for a host *bin* linking the lib — the trap the 2026-12-30 host-build fix names); `TTS_HAS_SYNC` uses `findstring`, not `filter`, because make splits function arguments at the first top-level comma and the feature list is comma-joined (a `filter %backend-sam,%` pattern silently matched nothing and skipped the witness for corpus builds — caught by the detection matrix: `sam`/`sam,tts-corpus-text` → yes; both streaming forms, stub, glottis → no).

Gates re-run with this change: `make check` clean; `tts-test` 54 passed / same 3 pre-existing reds; `tts-test-streaming` 7/7; new fold suite 3/3; streaming and stub ROMs still build (else-branch, witness skipped, bin excluded by `required-features`). **The fold suite joined the per-push CI** (landed in the same PR): `ci-fast`'s `fast` job runs the new `make tts-fold-test` target; **widened 2026-12-31** to `--lib --test tts_fifo_fold_host` when the reds below were fixed-or-deleted, so the lib unit tests (the padding-rule legs among them) are per-push gates now.

#### over-ring: the corpus hang a listener found (2026-12-31)

A listener brought up `tts-r04-sam-corpus.gba`: words through `'years'` were clean, then the ROM stopped logging and never resumed (audio silent, no verdict, no crash line). **Not slowness** — headless reproduces the dead stop within two minutes and stays stopped; host synthesis is 266/266 tokens `Ok` in 0.3 s, debug and release, em dashes included.

- **Mechanism (measured, instrumented build).** The sync loop offers the **whole word** into the ring before arming any consumer; the ring is 16,384 bytes per channel. `ago—never` pads to **17,408 bytes** — the first token wider than the ring. `free_samples()` reaches 0 and stays there; the push-retry loop had no timeout and no print, so the ROM spun silently forever. `Ishmael.` had fitted **by 1.2 KiB** — that is the only reason hello and the sentence baseline pass. 19 of 266 corpus tokens exceed the ring (max: `circulation.`, 27,904 padded).
- **Ruled (listener).** The real fix is the streamed concurrent-playback effort (the seam can arm before the ring is full and feed while the consumer drains — and hits the C2.5 #4 `Starved` latch squarely). The sync loop gets a **throwaway-baseline guard**: a word wider than the ring is **refused by name** — the ROM prints `chunk N '<word>' over-ring (B bytes > ring 16384), skipped` and continues. Playing every corpus word audibly is therefore an **F6 witness** job, not this loop's; the sync corpus ROM speaks 247 of 266 tokens and says which 19 it skipped.
- **The refusal is in the fold definition, both sides.** ROM and witness call one shared `tts_bench::word_offered(padded_bytes)` (`lib.rs`, beside the now-shared `RING_SAMPLES`); the witness skips refused words, so the fold stays exactly "the bytes the ring could accept". Pinned host-side: the boundary (exactly 16,384 offered, one more byte refused), `fifo_fold("circulation.") == FNV_OFFSET`, and the corpus ledger — **19** refusals, first `(5, "ago—never")`, fixture fold equals the kept-words fold. The offer-retry loop is additionally bounded: a refusal outliving ~10 s of frames prints `FAIL offer-stuck` — with the guard in place that means a broken ring, and R0's rule is a loop that can only hang is not an assertion.
- **Falsified, both directions.** Pre-fix (kept artifact `tts-r04-sam-corpus.gba`): dead stop after `chunk 4 'years'`, 80+ s of silence, no verdict. Post-fix: `over-ring skipped=19` — exactly the host-pinned ledger — then `fold pushed=0x8e2f549a7cb6fa7d expected=0x8e2f549a7cb6fa7d MATCH` and `PASS — backend=sam` on a 700 s headless leash. Hello is untouched: `over-ring skipped=0`, pinned fold `MATCH`, `PASS`. The fold suite is now 6/6 (`make tts-fold-test`); `tts-test` 54 passed / same 3 pre-existing reds; streaming arm builds clean (the E0133 lines in its build log are pre-existing `pool.rs` edition-2024 **warnings**).
- **By ear, listener-verified (2026-12-31).** The listener played the fixed ROM (`tts-r04b-sam-corpus.gba`) on hardware: **audibly correct throughout — every word not refused is spoken and intelligible**, and the silences land exactly where the 19-word ledger names them. Verdict: "audibly correct throughout aside from the intentionally skipped words… a compelling demo; this satisfies this portion of the baseline." The sync baseline's corpus leg is therefore closed as far as this shape can reach; hearing the 19 refused words spoken remains an F6 requirement of the streaming seam.
- **What this does not change:** the R0.3 recorded baseline (hello + sentence, listener-verified) — those fixtures never contained an over-ring word; and the streaming defects — this guard is the sync shape admitting its ceiling out loud, not a fix for it.

#### R0 close: the three pre-existing reds (2026-12-31) — none a production bug

`make tts-test` had been red on `main` since before the R0 effort (`incremental::tests::test_reset`, `ring_buffer::tests::test_wrap_around`, `voice_config::tests::test_sam_default`). Each got a ruling with the failure read first:

- **`test_wrap_around` — the test was wrong; the ring was right.** Hand-traced: capacity 5, write 3, read 2, write 3 leaves 4 samples (`[3,4,5,6]` with positions straddling the buffer end); `read()` returned 4 and the test asserted 6, next to the author's own `// Note: this test needs adjustment`. Fix: assert the truth. Not deleted — `TtsRingBuffer` is the live feed ring (`backend_sam`, `generic_backend`), and wrap is its reason to exist.
- **`test_reset` — the mock was wrong; the contract is real.** Everything under test was `#[cfg(test)]`: the mock's `reset()` hardcoded a fresh 100-sample utterance while the trait contract — *re-render this utterance from the beginning*, the promise the streaming seam will lean on — is what the test verifies. Fix: the mock remembers its initial state and restores it; assertions unchanged. Production code untouched.
- **`test_sam_default` — deleted, together with `sam_default()` itself.** The function had no callers except its own test, returned speed 64 under a "Standard SAM speed" comment (SAM's standard is 80; the product ships 64), and duplicated `slow_default()`. Coverage exists where it matters: `test_slow_default` and `test_default_config` pin the declared product default (64/100), and every fold/hash pin is recorded at that voice. `slow_default`'s doc now says it is the only declared default and why the trap was removed.

With the arm green (`tts-test` sam: **56 passed / 0 failed**, streaming 7/7, fold suite 6/6, `make check` clean), `make tts-fold-test` was widened to `--lib --test tts_fifo_fold_host` exactly as the exclusion notes directed, and both notes (Makefile target, `ci-fast.yml` header) were retired. **R0 is closed.** What remains in this file's threads is streaming (C2.5/F: F1–F6 with the sharpened F6 requirement — all 266 corpus tokens audible, over-ring words included — plus the new **F0 performance thread, opened 2026-12-31, not started by ruling**), the deferred mono-by-construction ruling, and the RTF/clock decision F0 exists to answer.

#### Follow-up (ruled 2026-12-30, deferred out of R0.2): mono output by construction

The ruling stands — it was ruled right to sequence it after the baseline — and is deferred until R0.3 records it. Shape: producer pushes mono (`push_bytes(&fifo, &[])`, left plane the only live plane); `SndBufs` drops to `{ l0, l1, next }` (frees 1 KiB of dead right slots; the shared `RingFeed`'s right plane stays allocated but is never read — retiring it is shared-crate surgery, out of scope); `feeder`/`prime` call `rearm_dma(lp, lp, &CHAIN)` so both FIFOs read the one slot (both DMA legs read-only — an aliased source is safe); the right channel then cannot play a byte the producer did not synthesize, retiring the stale-plane class for good and superseding `a3b0afb`'s per-push duplication; ring reads go through a new additive `gba-playback` **`take_chunk_mono`** (left plane only, `Full`/`Tail`/`Starved` verdicts and the zero-fill-tail rule shared with the pinned `take_chunk`, unit-pinned identical — not a fork of the logic). Then **C2.5's follow-up ladder (F1–F6) resumes on a working sync reference**, which it needed regardless; the streaming rows in the matrix above are inputs to that work, not R0's problem.

---

## Gaps: What's Implemented vs. What's Needed

### ~~Gap A: Incremental renderer produces wrong bytes~~ — ✅ FIXED (2026-12-30, commit `751b6a4`)

**Root cause**: In `IncrementalSamRenderer::render_next()`, the oscillator phase was updated **unconditionally before** the `speed_counter` decrement. At phoneme boundaries where `speed_counter == 0` causes `pos` to advance, the phase was accumulated with the **old** frame's `f1/f2/f3` values while `process_frames()` uses the **new** frame's. One stale phase step per phoneme boundary compounded into audible divergence.

**Fix applied**: Moved the `self.phase1/2/3 +=` lines from before `speed_counter--` to inside the continue-condition block (right before `return true`), matching `process_frames`' ordering.

**Validation**:
- "Hello": incremental hash matches batch pin `0x405c91519386e5ab` ✅
- "Call me Ishmael.": matches pin `0xd4c401ab8c3a3d6a` ✅
- Diagnostic test: zero divergence across all 9,242 samples ✅
- ROM builds and passes on mGBA (sync path unaffected) ✅
- Corpus test still fails due to Gap D (drain-loop truncation at 128 KiB cap) — separate issue

### ~~Gap B: Corpus hash pin is stale~~ — ✅ FIXED (2026-12-30, PR #361)

**Root cause**: The pin `0xe60c507053ed7f6b` (2,174,028 samples) was recorded with a 4 MiB batch buffer. Commit `ecaeb9c` capped `calculate_buffer_size()` at 128 KiB, truncating batch synthesis to ~129K samples.

**Fix applied**: Updated `test_synthesis_hashes.rs` to pin the current truncated batch output (`0x546d7a6bd506f3ac`, 129,825 samples). Updated `SAMPLE_LEVEL_STREAMING_SPEC.md` with two corpus entries: batch (truncated) and incremental (complete, `0xdeb639b20ad09c84`, 2,174,019 samples).

**Validation**: All 5 `test_synthesis_hashes` tests pass.

### Gap C: Streaming path not wired into the ROM

`main.rs` selects `SamBackend` which calls `sam_lite::speak()` synchronously per chunk — the "generate everything, then play" pattern that produces audible gaps between chunks (known limitation from PR #340). The incremental/streaming infrastructure (`GenericTtsBackend`, `SamIncrementalRenderer`, `backend_sam_incremental.rs`) exists but nothing in the ROM's main loop uses it.

**Needed**: Wire `GenericTtsBackend<SamIncrementalRenderer>` into `main.rs`'s SAM arm so that synthesis and DMA playback run concurrently (Track 1 / issue #319). This is the actual "streamed TTS on ROM" deliverable.

**Design reference**: [`DESIGNS.md`](DESIGNS.md) §10 "Concurrent Playback Architecture" — ring buffer sizing, synthesis granularity, synchronization mechanism. Study the album player's producer/consumer shape (`examples/album_player/src/album_play_main.rs`).

**Prerequisites met**: Gaps A (byte-exactness), B (pins), D (drain loop), E (streaming pattern validated), F (synthesis tests green) — all fixed. Host-side proof is complete.

#### Substeps

Gap C is broken into four focused PRs, each independently reviewable:

- **C1: Wire streaming backend into a feature-gated ROM path (host-testable)**
  - Add a feature-gated alternative main loop using `GenericTtsBackend<SamIncrementalRenderer>` instead of sync `SamBackend`
  - Keep existing sync path as default; streaming path opt-in via feature flag
  - Validate on host that wiring compiles and state machine transitions correctly (feed → render → drain → finished)
  - Mostly plumbing — no IRQ changes, no timing concerns yet

- ~~**C2: Integrate with ROM's DMA playback loop**~~ ✅ Done (PRs #365, #366, #367). Data path proven end-to-end; overlapping synthesis/DMA implemented; RTF instrumented. However, see **C2.5** below for known bugs discovered during audible validation.

- **C2.5: Fix streaming playback bugs and produce an audible sanity-check ROM** ← **unblocked 2026-12-30**: its premise — sync is a working reference — is true again (R0.2/R0.3). R0.4 (fold witness) is the remaining R0 item and lands independently

  C2's structural work is complete (data flows from synthesis through FEED to DMA), but audible testing on mGBA revealed three bugs that must be fixed before C3 validation can proceed:

  #### Known Bugs

  1. ~~**Log spam in `generic_backend.rs` skews all measurements and makes the ROM unusably slow.**~~ ✅ FIXED (2026-12-30)
     The module had ~38 unguarded `agb::println!` calls (added in crash-investigation commit `7a52e55`) that fire on every render iteration — multiple times per sample. Each println costs an mGBA handshake (two MMIO writes + one read at 0x04FFF780) plus per-byte formatted output. During the "Hello" fixture this produces thousands of log lines, causing a long white-screen hang before any audio plays. The C2c RTF measurement (1286‰) includes this overhead and is not representative of true synthesis cost.
     **Root cause**: These were diagnostic scaffolding from a crash investigation, never intended for production. They fired during the priming loop (before audio arms), causing the ROM to grind through hundreds of tiny 3-sample render iterations with expensive MMIO handshakes on each — turning what should be a quick buffer-fill phase into a multi-second white-screen hang.
     **Fix applied**: Removed all ~38 diagnostic println statements from `generic_backend.rs` and eliminated the unused `agb` extern crate declaration. The streaming path now runs silently during priming and synthesis, with no per-iteration overhead.
     **Validation needed**: Re-run RTF measurement after Bug #2 and #3 fixes to get a clean figure unaffected by println overhead.

  2. ~~**DMA feeder ISR never fires during the streaming playback section ("feeder served 0 chunks").**~~ ✅ FIXED (2026-12-30, commit `d2458a9`)
     Samples were pushed to the FEED ring successfully (8,134 samples, underflows=0), but the timer-driven feeder ISR that should drain FEED into DMA buffers never executed during the streaming section. Audio only played from the *sync* fallback path (`#[cfg(feature = "backend-sam")]`) that runs immediately after.
     **Root cause**: `CycleCounter::start()` was called AFTER `arm_audio_chain()`, which clobbered Timer1's interrupt enable bit (bit 7 of control register). Diagnostic instrumentation confirmed: `TIMER1_CTRL=0xFE00` (bit 7 clear = interrupts disabled), `FEEDER_CALLS=0` throughout (ISR never executed).
     **Fix applied**: Removed CycleCounter usage from streaming path entirely to avoid timer conflict. Timer1 interrupts now work correctly without clobbering.
     **Validation**: Test shows `feeder served 3 chunks` (was 0 before), confirming ISR fires and drains FEED → DMA.

  3. ~~**Both `backend-sam-streaming` and `backend-sam` sections execute sequentially.**~~ ✅ FIXED (2026-12-30, commit `d2458a9`)
     Since `backend-sam-streaming` depends on `backend-sam`, both cfg-gated playback sections ran in sequence: streaming first (silent due to bug #2), then sync (plays audio). This meant the user heard the sync path's output regardless of whether streaming worked.
     **Fix applied**: Changed cfg gate from `#[cfg(feature = "backend-sam")]` to `#[cfg(all(feature = "backend-sam", not(feature = "backend-sam-streaming")))]`. Streaming is now mutually exclusive with sync path — when its feature is active, it's the sole playback mechanism.

  4. **Streaming path degrades after a word or two; the ring stops draining.** ← **seam CLOSED by F3a (landed 2026-12-31 — see "F3a as landed")**: the latch and the booked drop are gone in production code, the F2 legs hold them gone, and both streaming ROM fixtures drain to producer-done. The audible criteria (1/2/5) stay open — F0's margin, F3b's numbers, then the listener at C3. (Original history below, kept.)
     Original report: after the ISR fix the streaming path plays, but the output is noise and L/R are
     not synchronized. Later reports refined the symptom: the first word or two carries recognizable
     speech, quality then degrades, and the FEED ring is never drained to empty.

     **PR #369 ("deterministic ring buffer drain tests") was reviewed and closed.** It claimed three
     fixes plus tests; review found one fix real, one that did not do what it claimed, one wrong, and
     tests that broke the existing host gate while testing the wrong component:

     - ✅ **Real, extracted into its own PR**: the scaffold's `feed_text` fed the corpus on streaming
       builds (`backend-sam-streaming` implies `backend-sam`, so the corpus cfg arm matched both), and
       the ROM synthesized corpus speech *before* the streaming section ran. The streaming arms now
       mirror the playback section's own `STREAM_TEXT` selection exactly.
     - ❌ **Not a fix**: "render 100 frames per call to skip the silent preamble" skips nothing — no
       silent sample leaves the pipeline; it only re-paces the renderer. The batch path's
       leading-silence trim (`renderer/mod.rs`, `render`/`render_limited`) is a genuine
       incremental-vs-batch parity gap, but it is benign for concurrent playback (a few silent
       samples at word start) and is not the bug.
     - ❌ **Wrong, must not land**: replacing the pinned FIFO conversion with a hand-rolled
       `((v >> 8) + 128) as u8`. The product conversion is `gba_playback::playback::fifo_byte` =
       `(v >> 8) as u8`, unit-pinned at silence → 0x00 and shared by the working sync path (via
       `convert_frame`) and the album player; GBA FIFO mode is signed 8-bit. An offset-128 stream
       diverges from sync by half scale for identical input. Whatever the ear test heard, it came
       from the renderer re-pacing, not from the offset.
     - **The PR's headline FAIL was a test artifact**: `GenericTtsBackend::pull_frame` may
       legitimately return `Ok(0)` mid-stream (the stop condition is `n == 0 && is_finished()`, as
       `synthesize_to_buffer` shows), and the test's drain loop broke on the first `Ok(0)` and then
       reported "127 samples remained, source never finished" on a healthy source.

     **Where the remaining symptom lives.** Host-side incremental ≡ batch byte-exactness passes on
     all three pins (Gaps A/B/D), so the renderer's *content* is not the suspect — the *seams* are:

     1. `feeder()`'s `Chunk::Starved` branch latches `FINISHED = true` permanently. `take_chunk`
        only reports `Starved` while `finished == false` — so a **single transient starvation**
        (producer mid-word, ring below one chunk: the normal concurrent regime) stops the consumer
        forever and every sample pushed afterwards sits in the ring undrained. That is exactly the
        reported symptom. Correct contract: while the producer is alive, zero-fill, re-arm, count an
        underflow; stop only on producer-done.
     2. The producer's backpressure fallback (`spins > 100` in the streaming bridge) **drops the
        batch** but still counts it in `total_pushed` — silent sample loss recorded as success.
     3. Any re-attempt at the pending/drain rewrite must avoid per-call `Vec` allocation and memmove
        on the producer path (`OutputBuffer::drain()` → `to_vec()`); see Memory Sensitivity below.

     **Impact**: still blocks C3 (criteria 1, 2, 5). The follow-ups below are ordered so each fix
     arrives with the test that would have caught it. **Ruled 2026-12-31:** the seam's contract is
     settled in both directions — starve ⇒ zero-fill, re-arm, count (never stop); full ring ⇒
     suspend/resume the producer (never drop) — F3a below carries the rulings verbatim and is
     world-independent; every *number* (priming/ring sizing, pacing, the underflow threshold, the
     clock at which criterion 5 is judged) is deferred to F3b and waits for F0's measured world.

  #### Requirements for C2.5

  1. **Audible sanity-check ROM**: Produce a ROM (`make tts-bench-rom TTS_BACKEND=sam-streaming`) that plays intelligible speech through the streaming path alone — no sync fallback, no log spam, audible within seconds of boot on mGBA GUI.
  2. **Real-time streaming**: After fixing the above, optimize such that synthesis and playback run concurrently at RTF ≤ 1.0x (criterion 10). The current 1286‰ figure is inflated by log spam; true RTF after cleanup may already be closer to target. If still >1.0x, identify whether the bottleneck is synthesis DSP or the bridge phase (i16→u8 conversion + FEED push) and tune accordingly.
  3. **Clean measurement**: Re-run C2c instrumentation after bug fixes to get a trustworthy RTF figure unaffected by println overhead.

  #### C2.5 follow-ups (ordered; each is its own PR) — R0 closed 2026-12-31; F2/F3a/F1 landed; **F0 CONCLUDED 2027-01-02** (legs 0–5, leg 3's harvest, leg 4's PRs A/A′/B — see their rows); **F4-scout landed 2027-01-02 and re-ordered the ladder: the `drain_ready` freeze fix (see "F4-scout as landed") lands first, then F3b**

  Tests land before or with every fix — a fix PR whose red test is not in the tree first has been
  asserted, not falsified. Sequence:

  - **F0 — SAM performance, so the seam's numbers (F3b) are tuned in the right world** *(opened
    2026-12-31; legs 0, 1, 5, leg 3's division-elimination item and leg 2 (placement) landed —
    see their sections; leg 3's second item (the bit-LUT) died at the harvest and its third
    landed, leg 4's PR A landed 2027-01-01 (reciter 172.2 → 19.0 c/sample — see "F0 leg 4 PR A
    as landed"), leaving conditional PR B as the only unpriced lever on the F0 menu; the LUT
    had priced against the
    post-division, post-leg-2 numbers — write is 130.3 of the 262.0 CORE
    c/output-sample on the landed iwram default arm (placement-invariant —
    those writes hit the EWRAM heap)*. The RTF premise
    (~800 c/s measured vs 761 available at `SamClock`) says 22,050 Hz streaming is structurally
    short *before* seam overhead; F0 buys the margin or proves it cannot be bought, and its
    measured answer is what either dissolves the clock decision or forces it. Evidence for where
    the cost lives (host release, stage-split 2026-12-31, `"circulation."`, 27,893 samples:
    reciter 47.6 %, render 51.8 %, parser 0.6 % of wall) **with the units caveat**: host µs ≠
    GBA cycles/sample — the reciter is per *character* (single-digit ms per word on target, next
    to render's ~22 M cycles for this word), so the renderer's per-sample shape is the RTF
    problem. Candidate levers, each its own A/B:
    0. **Price the fallback before the climb (slower-clock fallback, ear first).** Added by
       amendment 2026-12-31; runs first, because it is minutes of host work and it converts the
       judgment rule's ≥ ~700 branch from an unpriced open-ended decision into a named choice.
       The engine's ~800 c is per sample **produced**, independent of playback rate, while the
       budget is per sample **played** — so a slower chain clock buys headroom directly:
       `SamClock` is `TICKS_PER_SAMPLE = 761` (`examples/tts_bench/src/backend_sam.rs`, a
       bench-local `rate::Clock`, compile-checked), and tps 1024 is exactly 16,384 Hz — 224
       c/sample of slack against the ~800 figure as measured, before any optimization leg runs.
       Two things are recorded now so the branch is not discovered under pressure:
       - **The fallback is clock + a compensating voice retune, not naive slow playback.** The
         voice is designed for ≈22,046 Hz; playing its stream at 16,384 Hz stretches tempo and
         pitch ~1.35×. The fallback profile must scale the formant tables and re-tune the
         glottal-pulse period / speed parameter by the clock ratio.
       - **Decimation is NOT a fallback.** Interpolating a 22,046 Hz stream down to 16,384 Hz
         playback still produces 22,046 input samples per second — zero RTF gain, only quality
         loss. Do not re-raise it.
       - **Voice provenance (user-ruled 2026-12-31, so no future observer misreads this
         thread):** the pinned voice (speed 64 / pitch 100 / mouth·throat 127) is an ad-hoc
         development fixture, not a tuned shipping sound — the end product intends to hand
         listeners pitch/prosody knobs. Clock work and its compensating retune therefore tune
         a placeholder; nothing in F0 claims the shipped product may only sound like this.
       Experiment (host, minutes): render the fixtures and listen — (i) naive 16,384 Hz playback
       (the timbre/pitch story) and (ii) a re-tuned render for the fallback clock (the retune
       changes prosody, so it needs its own ear pass). Record the verdict in this file.
       Accepted → name the fallback (`tps 1024` + retuned voice) and its re-record ledger: all
       three i16 hash pins, both fold pins and the witness are defined at ≈22,046 Hz / speed 64,
       so a clock move re-pins them **in the same PR** — leg 5's no-silent-re-baseline rule,
       applied to pins. Rejected by ear → the branch is dead and the judgment band hardens
       accordingly (the ~600 bar becomes the only way).
    1. **Measure before optimizing** (the F0 gate itself): finer on-target phase probes than the
       one `synth=` total — render core vs reciter vs the i16 conversion vs allocator, printed as
       c/sample in the ROM log. Every leg below is judged by re-measured **synth c/sample on
       target**, never by host timing.
    2. **Placement (the memory bet).** ✅ **LANDED — see "F0 leg 2 as landed"**: the A/B ran
       three arms; the 2027-01-01 product ruling (TTS ⊥ codecs) made **IWRAM the default**
       (`TTS_PLACE ?= iwram`, synth 890.2 → 864.5; ewram keeps −20.7 of that at zero stack
       cost, selectable). Pinning the per-unit drive is a recorded net loss. `SAMPLE_TABLE` (~1.3 KB) is `.rodata` — on GBA that is
       cartridge wait states in the hottest loop in the product — and the renderer's code runs
       from ROM too. Pin the hot tables and `render`/`render_sample(_inner)` per the gotcha-13
       discipline: stated reason, A/B, memory/stack-gate re-run (IWRAM is the stack budget; the
       `FINDINGS-IWRAM-PLACEMENT` lesson cuts both ways — arithmetic-bound loops do *not* benefit,
       which is exactly why leg 1 measures first).
       **Amended 2027-01-04 (PR #385) — the bet is now arm-dependent, because the budget is.**
       `make album-iwram-pins-test` reads the linked images as bytes and guarantees IWRAM content
       per arm: the ULI2 music image must *carry* its pins at declared sizes (TW/WIN/PERM/POST/
       Q3/CLZ6/HOT, the six asm kernels, the decode bodies — they cannot silently fall out, and
       #321's *PRE-stays-out-of-`.iwram`* rule is one of its terms), while the no-codec link — the
       shape `--no-default-features --features backend-stub` rehearses and the TTS-hosted album
       player inherits — is gated to the runtime floor: ≤ 1,024 B placed, **≥ 30 KiB of stack**.
       Measured: ULI2 arm 24,072 B placed / 8,440 B stack; no-codec image 556 B / 31,956 B. So
       "IWRAM is the stack budget" is a fact about the *music* image only; in the
       TTS-replaces-codec product form IWRAM becomes the *abundant* pool and a ~2 KiB pin of the
       hot tables plus render code is trivially affordable. Consequences for this leg: run the
       A/B **three arms** — ROM / `.ewram` / `.iwram` — keep EWRAM-first as the default arm (zero
       stack cost in every image, including a future music+TTS coexistence build) — *(this
       clause SUPERSEDED by the 2027-01-01 product ruling "TTS is mutually exclusive of the
       album audio codecs"; the landed default is `TTS_PLACE ?= iwram`, see "F0 leg 2 as
       landed" — the three-arm A/B, the pricing duty, and the pin-gate obligations below all
       stand)* — let the IWRAM
       arm fire on measurement rather than on scarcity, and report the ROM→EWRAM→IWRAM deltas in
       the landed section — they are what *price* a pin for any image that hosts both. One gate
       duty comes with this: `album-rom-build`'s memory bound is a **ceiling**, and a ceiling
       grades a dropped pin as an improvement (landing falsification: un-pinning `CLZ6` alone
       leaves it green at 24,008 B, and the pin gate reddens exactly that name); so once TTS
       placement lands inside the album crate, the leg re-runs `album-iwram-pins-test` beside the
       probe — and its stub ledger, which forbids `uli`/`flac`/`sam_lite` names in `.iwram` of a
       codec-free image, is the check that a TTS pin stays a *deliberate* act, arm by arm.
    3. **Write path.** The bit-expansion calls `OutputBuffer::write` 16× per sample (2× per bit,
       bounds-checked). Classic SAM trick: expand a byte's 8 bits via a 256-entry LUT of
       two-word values — 16 calls → 2 32-bit stores, per-bit branch gone.
       **Leg 5 pre-emption (2026-12-31): the LUT is no longer this leg's first item.** Disassembly
       shows `OutputBuffer`'s `position / 50` is a runtime `__aeabi_uidiv` call on thumbv4t
       (no `umulhi` ⇒ no magic multiply), executed **per `ary` — per bit-write** — plus 3× per
       render call outside the unit spans (≈ 225 c/output-sample measured). Eliminate the division
       first (incremental sample-position tracking, carry-adds only), re-measure, then price the
       LUT against the smaller remaining `write` term. See "F0 leg 5 as landed".
       **LANDED (this leg's first item): see "F0 leg 3 (first item) as landed" — the LUT pricing
       now reads the post-division numbers (`write` 192.7 → 130.3 c/output-sample).**
       **LUT DEAD (2027-01-01 — this leg's second item, the harvest): the static-table shape is
       falsified for byte-exact output.** The expansion is phase-coupled (0 of 584 reachable
       (family, pattern) pairs phase-free; classes contiguous in `rem` but internally different,
       tail-anchored in only 20), so an exact table is a ≈ 40 KiB per-(pattern, class) content map
       — un-piniable in `.iwram` and out of proportion. The lever stands at `write` = 130.3 and is
       bought **in the loop, not by a lookup**. See "F0 leg 3 (second item) as landed".
       **LANDED (this leg's third item, 2027-01-01): the in-loop shrink landed** — CORE 262.0 →
       248.0, synth 864.5 → 852.8 — **and re-attributed the window by measurement**: `write`
       was never the per-bit work (its window brackets the voiced mixer's `ary(0, ·)`; the bit
       path is `unv` ≈ 13.5 plus an interleaved share of `book`). See "F0 leg 3 (third item) as
       landed".
    4. **Allocation shape.** Per-render `Vec`/`OutputBuffer` churn through agb's allocator, and
       `vec![128; size]` prefills bytes then overwrites every one of them (double-touch).
       Reused slab / no-`Vec` core, per the album player's static-scratch pattern.
       **Refined 2027-01-01 by the leg-4 code survey — see "F0 leg 4 — refined plan": this item is
       PR B, conditional on its own allocator probe row, and is deliberately **not** bundled with
       the reciter item (PR A); the churn that matters is per-*character* rule construction in the
       reciter, not the per-buffer prefill the item text assumed.**
    5. **Kill the i16 round-trip.** Render produces u8; `speak()` widens to an i16 `Vec` (34 KB
       per word) and the push narrows back through `fifo_byte`. The scaffold measured
       `convert ≈ 60 c/sample` — ~8 % of the budget is format churn. A u8-native path, with the
       fold definition updated *in the same PR* — byte-identical streams or the fold pins
       re-record jointly, no silent re-baseline.
    6. **The incremental renderer inherits every win**: the streaming producer is the
       `speak_limited`/incremental path, so F0 legs land on the shared core loop or the F6 number
       lies.
    **What is NOT an F0 lever, recorded so it is not re-raised**: hash-mapping the reciter's rule
    scan (per-character, per-word work; a hash on an in-order core can lose to short scans — if
    the reciter is ever touched, the win is killing its per-call `Vec<char>`/`String` churn, not
    adding a map); parser micro-work (0.6 %); compiler knobs (`opt-level=3` + fat LTO already on).
    *(The reciter entry was **corrected by F0 leg 1's measurement the same day** — amortized at
    corpus length it is 172 c/sample, 15 % of the pipeline, and its churn/scan cost re-opens as a
    sized target; the hash-map caveat survives. See "F0 leg 1 as landed".)*
    **Judgment rule**: F0 closes when a measured on-target synth figure, *after* budgeting seam +
    IRQ headroom (use ~15–20 % of the period — the album player's IRQ-amplification precedent),
    fits under 761 c/sample with real margin — call it **≤ ~600 c/sample**. Under it, the
    clock decision dissolves and F6 runs at `SamClock`; at ≥ ~700, the clock-profile decision
    precedes F6 and F6 names it — never after the fact. **Amended 2026-12-31:** that branch
    names the *priced* fallback of leg 0 — the ear-accepted chain clock + voice retune recorded
    there — not an unpriced admission exercise. The bench's clock is its own `rate::Clock`
    profile, so `SAMPLE-RATE.md`'s admission discipline binds unchanged only where a TTS clock
    enters the **album player's** profile table (the day TTS is hosted in that player); until
    then the discipline is the fallback's checklist, not its gate.
    **Ordering**: F1, F2 and F3a (honesty, host contract, seam contract) are RTF-independent and
    land first — F3a is the PR that turns F2 green, and its contract was ruled 2026-12-31 to hold
    at every RTF, so it carries no number F0 could change. F0 must conclude **before F3b's seam
    numbers are tuned**, because which world we live in changes what the seam is sized for. Within
    F0, leg 0 runs first (minutes; de-risks the judgment band), and its ear verdict — accepted or
    rejected — is recorded in this file before leg 1's probes are built.

#### F0 leg 0 as landed — the priced-fallback harness, ruled by ear (2026-12-31)

**Landed:** `examples/tts_bench/src/clock_fallback.rs` (retune arithmetic, retuned render, WAV
writer, six unit tests) + `src/bin/tts-fallback-experiment.rs` (host-only,
`required-features = ["clock-fallback-experiment"]`, mirroring the `tts-fifo-witness` shape) +
`make tts-fallback-preview`. Per fixture — "Hello", "Call me Ishmael.", and one mid-length corpus
word ("regulating") — it writes three WAVs into `examples/tts_bench/target/fallback-preview/`
(untracked; listening material, never a pin): **control** (`speak()` at the baked voice, 22,046 Hz
— today's sound), **naive** (the same bytes under a 16,384 Hz header — exactly what a clock move
under the current engine sounds like: the plan's (i)), and **retuned** (prepared-frame formant
steps ×1024/761, glottal-pulse period and speed ×761/1024 — the clock ratio itself, 64→48 — the
plan's (ii)). Decimation is deliberately absent; the Makefile comment names why.

- **The renderer core is untouched** — the retune lands between `prepare_frames` and
  `process_frames`. That restraint priced two things, recorded as part of the fallback's cost:
  the sampled-consonant branch consumes two frames per iteration **speed-independently** and its
  ROM step is fixed, so unvoiced segments are unretunable in pitch *and* seconds from outside the
  renderer — the retuned render's whole-word seconds bias is ≈ 0.35 × (unvoiced share), measured
  at **+5.1 %** (hello), **+4.0 %** (sentence), **+0.9 %** (regulating), which is where the 12 %
  witness band's width comes from (an un-retuned render busts it at +34.6 %); and
  `RISING_INFLECTION` (255) folds to 190 under the pitch scale, so a shipping fallback wants a
  sentinel-aware, engine-side variant — the harness's uniform scale is the honest placeholder.
- **Mechanical witnesses** assert per fixture and fail the run when busted: naive stretch = the
  clock ratio to 5 decimals (1.34558), retuned seconds inside the named band, WAV sizes on disk.
  They do **not** gate the verdict — the fallback is accepted or rejected **by the ear**.
- **Fidelity of what moved nothing:** `make tts-fold-test` 6/6; `make tts-test TTS_BACKEND=sam`
  109/109 (the figures F3a recorded); `make check` clean; the sam-hello ROM rebuilt headless —
  pin `0x405c91519386e5ab`, fold `MATCH`, `PASS`. No clock moved, no pin re-pinned: `SamClock`
  ships at 761 tps and no ROM or gate path changed.
- **Ear verdict — control ACCEPTED, naive REJECTED, retuned ACCEPTED (listener,
  2026-12-31).** Verbatim: *"Across all the input text the outcome is the same: control,
  accepted; naive, rejected; retuned, accepted. The 16k is acceptable but noticeably softer /
  less clear than the control. If we can support the control sample rate we should, but if
  it's not feasible the retuned audio is fine."* The softer / less-clear note is part of the
  recorded price; the harness already names the two engine-side debts behind the character
  (the unvoiced path is unretuned outside the renderer; a shipping variant would retune it
  and the inflection sentinel in-engine), and 16,384 Hz caps output at 8,192 Hz Nyquist
  against ≈ 11,023 Hz at `SamClock` — recorded as facts, not as the listener's diagnosis.
  The ruling is a **conditional accept: the fallback is insurance, not replacement.**
  - **Named fallback (accepted):** `tps 1024` (16,384 Hz) + this recipe (formant steps
    ×1024/761, pulse period and speed ×761/1024, uniform u8 scale). The judgment rule's
    ≥ ~700 branch now points at a named, pre-listened profile instead of an unpriced
    decision — exactly what leg 0 existed to buy.
  - **Preference order:** the listener's "if we can support the control sample rate we
    should" binds the ladder — `SamClock` remains the target F0 legs 1–5 serve, and their
    ≤ ~600 c/sample bar is now the bar between the *preferred* sound and an
    ear-approved fallback, not the bar between speech and silence.
  - **Re-record ledger (spent only if a later F0 answer elects the fallback, and then in
    that same PR):** the three i16 hash pins, the two fold pins (hello / sentence), the
    host witness with its corpus fold, and the ROM's injected expectation are all defined
    at ≈ 22,046 Hz / speed 64 — a clock move re-pins them jointly (leg 5's
    no-silent-re-baseline rule, applied to pins). **Nothing is re-pinned by this verdict.**
- **Leg 1's on-target probes are unblocked** — the ordering rule's condition is met (the
  row says accepted), and its judgment band is now priced at both ends.

#### F0 leg 1 as landed — the phase probes measure the ~800 (2026-12-31)

**Landed:** `examples/tts_bench/src/synth_probe.rs` (timer2/timer3 free-running composite —
deliberately *not* `CycleCounter`'s timer0/1, so the probe arm needs no audio chain and the C2c
timer collision is structurally impossible; `Counter` cells main-context-only, thumbv4t has no
atomics) + per-text/per-batch span hooks in `backend_sam_incremental.rs` and `pool.rs` (integer
increments, flushed on renderer drop — no MMIO per call, rule 8) + the probe ROM section in
`main.rs` (`synth-probe` feature ⇒ `backend-sam-streaming`; production seam + modelled consumer
`seam::feeder_period`, audio unarmed) + `make tts-probe [TTS_PROBE_CORPUS=1]`. The section
prints CALIB (on-target rates for widen / fifo_byte / residual shift / internal-ring move),
PHASES (feed / synth / drain / idle / conv / push / consumer, windows around production calls
only), STATS (renderer-path counters), RATES, DERIVED (synth decomposed by named subtraction,
bound printed) and BUDGET; a PREFLIGHT line refuses to proceed if the composite does not
advance, and the run **FAILs by name** if the phase windows explain < 90 % of the walk — the
final build's drift is 0.27 % and the probe's own counter reads are 0.07 % of the total.

**Measured, corpus arm of record** (`Call me Ishmael…`, 2,029,097 samples, 7,877 pulls — every
non-idle pull synthesized, so `drain=0` is the production shape, not a gap):

| phase | c/sample | note |
|---|---:|---|
| **render core** | **≈ 780** | 1.583 G cycles, bound ± 0.8 c/sample — 77 % of the synth span; the target of legs 2–3 |
| front end | 180 | of which **reciter 172**, parse+prepare ≈ 8 |
| widen (u8→i16) | ≈ 46 | calibrated rate × counted samples |
| internal ring (write+read) | 9.3 | `TtsRingBuffer` moves per sample |
| residual shift | 0.18 | *counted*: 3.69 M samples moved — 6.2 per `render_next` call, every call |
| bridge conv (`fifo_byte` ×2 ch) | 74.0 † | bridge push (paced, 256-B batches) 37.1 † |
| consumer (`feeder_period`) | 5.6 | 2,866 c/period, modelled DMA |
| **pipeline total** | **≈ 1,134 †** | vs the 761-c/sample clock — **RTF ≈ 1.49** (synth span alone 1,017 → 1.34) |

**† Denominator correction (F0 leg 5, 2026-12-31):** the leg-1 RATES divided conv/push by
`pushed_bytes/2` while `pushed_bytes` counts one side (bytes == mono samples) — both rates were 2×
inflated: **true conv ≈ 37, push ≈ 18.5**, honest pipeline total ≈ **1,075 c/sample (RTF ≈ 1.41)**.
The probe now divides honestly (`pushed_bytes.max(1)`) and leg 5's arm-of-record (below) supersedes
this table for anything downstream of the seam: conv is **0** on the byte path by construction.

Worst single synth span: **9.55 M cycles = 24.5 periods** (a 256-sample pull — the boot-prefill
shape carrying the first chunk's reciter + renderer construction; an F3b sizing fact). The
one-chunk "Hello" arm agrees (synth 1,025; render core ≈ 757; front-end share inflated by the
single reciter pass, as expected).

**Corrections the instrument forced (each is a claim this file or the code carried):**
1. **The reciter is a lever after all.** The "NOT an F0 lever" ruling reasoned per-word work
   amortizes away; measured at corpus length it is **172 c/sample — 15 % of the pipeline**
   (349 M cycles across 70 chunks, ≈ 5 M/chunk). The hash-map caveat stands (in-order core,
   short scans), but the target re-opens: per-call `Vec<char>`/`String` churn and the rule
   scan's per-character cost are now the second-largest named item after the render core.
2. **"~0 per-call memmove" was wrong.** The residual shift runs on every `render_next`
   (~6 samples moved per call). It is *cheap* (0.18 c/sample) — the claim, not the code, is
   what gets fixed here.
3. **The streaming arm's phase reporting was dead, and leg 1 wired it.** `GenericTtsBackend`
   never implemented `last_pull`/`samples_synthesized`; the trait's `None` default made every
   phase-classified consumer — including the C2c scaffold walk's own synth/drain split — fall
   through to its fallback arm. C2c's `synth=` line was therefore *not* a synthesis rate; the
   leg-1 figures supersede it. (Found because the probe's first corpus run printed `synth=0`
   beside a 9 M-cycle idle bucket — the instrument caught its own subject lying.)

**Resized for the remaining legs.** SamClock (judgment rule ≤ ~600 after 15–20 % headroom) needs
≥ ~400 c/sample bought out of the pipeline; the render core (780) must take most of that — legs
2 (placement of `SAMPLE_TABLE`/hot code) and 3 (the 256-entry bit-expansion LUT, 16 calls → 2
stores) are aimed at it. Leg 5's round-trip is re-sized from the scaffold's ~60 to **≈ 120**
(46 widen + 74 both-channel conv) — worth having but not sufficient. The reciter (172) joins the
menu, sized by leg 4's churn work or its own scan profile. **Allocator churn remains unmeasured**
on the SAM arm: the `FrontEndPool` is not the global allocator there (agb owns it), so the STATS
`frontpool` row reads zero by scope, not by absence — leg 4 instruments its own target.

**Harness facts this leg established (kept, because they cost days to rediscover):**
- `mgba-test-runner` never exits by itself — a PASSing ROM just keeps emulating `loop { commit }`
  until the leash kills it, so every fixed-timeout run *paid its whole timeout after the log was
  complete*. `tts-bench` and `tts-probe` now poll the log and **kill the runner at the first
  PASS/FAIL line** (`TTS_BENCH_LEASH`/`TTS_PROBE_LEASH` are dead-run backstops only): the corpus
  probe walk runs end-to-end in ~9 s and the sync `tts-bench` gate went 300 s → ~5 s.
- The probe's first draft read timer data at textbook `0x0400_0088` — agb drives timers at
  `0x0400_0100 + 4·n` (`gba_audio_hw::regs`); the PREFLIGHT advance-check exists so a wrong map
  fails by name in one line instead of printing a screen of zeros and a `PASS`.
- Gating the boot scaffolding out of probe builds behind a `cfg(not(synth-probe))` block was
  tried and **reverted**: rustfmt re-indents the whole wrapped region (~2,000 diff lines) and the
  scaffold was never the wall-clock cost — the post-verdict emulation was.

**Gates re-run on the final build:** `tts-probe` + corpus arm `PASS`; `tts-bench`
`sam-streaming` and `sam` (fold pin `MATCH` in-ROM) `PASS`; `make tts-test TTS_BACKEND=sam`
(56 lib + suites) and `make tts-fold-test` pass; `make check` clean. (Plain `make tts-test`
with the stub default remains structurally red on `main` — sam-referencing integration tests,
unchanged by this PR.)

#### F0 leg 5 as landed — u8-native bytes end to end, and the gap had a name (2026-12-31/2026-01-01)

**Landed (this PR, on top of legs 0–1):**

- **The round trip is dead.** The producer chain carries FIFO bytes: `IncrementalRenderer::render_next_bytes` (SAM overrides natively; the default falls back through the pinned `fifo_byte`), `TtsSource::pull_frame_fifo` (SAM streaming returns `Some` by construction — losing the byte path FAILs the ROM by name, no silent i16 fallback), and `ByteRing` (new) as `GenericTtsBackend`'s internal ring, 1 byte/sample. The native byte is `x ^ 0x80` for sam-lite's u8 sample `x`, **exhaustively equal** for all 256 inputs to the legacy composite `fifo_byte(((x−128)·256))` (`fifo_byte_composite_is_xor_80`), with a second leg pinning `render_next_bytes` equal to `fifo_byte` over the i16 stream sample-for-sample. The sync path and its pins are untouched (they legitimately run through `speak()`/i16 — that is the pinned canon).
- **Drain-before-finish (a real defect, fixed with a structural leg).** The historical `render_next` checked `is_finished()` first and returned 0, so the residue the last unit leaves in the shared buffer (up to ~200 samples behind a closing consonant) was **dropped at every chunk end**. `drain_ready` offers the buffer's content first and only renders when it is empty; `native_bytes_are_the_legacy_stream_fifo_encoded` asserts the shared buffer is **empty** at stream end — the drop is pinned absent.
- **The probe split three layers deeper** (`book_c`, `pos_advance`, `call`/`fill` windows, wrapper min/max/n). `UnitSpan.samples: u8` — which counted `ary`'s 5 **written** bytes as **appended** samples — is gone: the honest denominator is the raw `position` delta in timetable units (`TIMETABLE[0][0] = 162` ≈ 3.24 appended samples per voiced unit, the write-ahead overlap), snapshotted at unit **exit** so an interleaved consonant's advance lands in the unit that caused it, making **Σ pos_advance == total written position** exact — pinned in sam-lite's probe-parity test. CORE rates now divide by output samples, the same denominator RATES uses. `book_c` measures the unit tail (speed/glottal bookkeeping, phase advance, interleaved sample, pulse restart).
- **Every TTS ROM gate kills at the verdict** (`tts-run-verdict` in the Makefile): `tts-bench`, `tts-bench-hello` and `tts-bench-smoke` share one background+poll+kill recipe — wall time is run time + one poll, and "no verdict line" fails by name. (The two hello/smoke targets had been paying their full 300 s leash even when they passed; `tts-probe` kept its own copy because it also echoes its summary lines.)

**Measured, corpus arm of record** (2,029,097 samples out; renderer produced 2,178,915 — see the F4 row below; 7,878 pulls, every non-idle pull synthesized):

| row | c/output-sample | note |
|---|---:|---|
| synth span | **≈ 1,066** | vs leg 1's inflated 1,134 (honest ≈ 1,075): the conv/widen terms are **gone**; the remainder-vs-honest delta is new probe-window overhead |
| conv / widen | **0.0 / 0** | the leg-5 result, as counters: no conversion exists on the byte path |
| bridge push (paced) | 18.3 | honest denominator (leg-1 printed 37.1 for ≈ the same work + per-sample `fifo_byte`) |
| consumer | 7.4 | 2,865 c/period, modelled DMA |
| **pipeline ≈ 1,091** | | **RTF ≈ 1.44** against 761 — pre-optimization, `SamClock` |
| CORE total (spans) | 382.1 | = mix 135.6 + write 192.7 + book 44.6 + unv≈ 53.7 (unit spans over output samples) |

**The attribution identity, closed.** The DERIVED window (1.586 G) decomposes nested: **spans 54.6 % + wrapper 28.8 % + entry/exit 3.9 % + between-calls 12.5 %**. The wrapper Δ is **uniform** (min 442, mean 761, max ≈ 11 k c/call — a floor, not a tail), and disassembly named its cause: **`__aeabi_uidiv` in the render path** — thumbv4t has no `umulhi`, so a constant `position / 50` cannot become a magic multiply and compiles to the runtime 32-bit divider. Sites: twice per `render_next_bytes` call (`drain_ready`'s two `sample_count()`), once per unit at the bounds check, and **once per `ary` — i.e. per bit-write inside `render_sample`** (`movs r1, #0x32; bl __aeabi_uidiv` at `0x80007ef`, inside `pull_bytes`, which inlines the whole producer). That is ≈ 225 c/output-sample of removable bookkeeping **outside** the spans, plus a division buried inside every `write` and the unvoiced units' cost (hello's single unvoiced unit, ≈ 570 k cycles, is largely hundreds of writes × one division each). **This supersedes the frame_count hypothesis and outranks the 256-entry bit LUT: division-elimination in `OutputBuffer` (track the sample position incrementally — carry-adds, no divide; the TIMETABLE carries are compile-time-derivable) is leg 3's first item**, and legs 2/3's placement/LUT numbers should be read only after it lands.

**Facts the closed ledger surfaced:**

- **F4's gap is now measured by the probe itself**: `adv/50` (renderer appended, ≈ canon + write-ahead — hello 9,245 vs the pinned 9,242) vs `out` (streamed: 8,646; corpus 2,029,097 vs the 2,174,019 incremental pin). The renderer emits the complete canonical stream; the ~600 / ~145 k sample tail dies upstream of `is_finished` in the `GenericTtsBackend`/renderer **drive** — F4's concurrent whole-text witness catches exactly this, and the CORE line prints both numbers.
- **ByteRing wrap**: `% capacity` on this target is the same `__aeabi_uidiv` class; land-time fix is a compare-and-reset. Honest note: CALIB's ring row read **70.5 c/pair before and after** — the small-dividend divide is cheap and that pair's cost is elsewhere — the change stands because the class is proven expensive at `OutputBuffer`'s operands, not because this row moved.
- **synth c/sample barely moved vs the honest leg-1 figure** (1,066–1,092): the conv removal (~83 honest c/sample) is real in the named counters (`conv=0`, `widened=0`), but hello is front-end-dominated and the corpus arm now carries extra probe overhead (the call/fill clock pairs, ≈ 90 c/sample at `c/read`) — F6's quiet-build re-measure is where net wins get booked, per rule 8: the instrument is not the product.
- sam-lite's probe stays **one body** (`render_next_impl<const P, …>`), hardware-blind, byte-identical to shipping `render_next` (parity test), with exactly one exit clock read per unit (4 voiced / 3 unvoiced reads) and `book_c` proven wired at the exits (`saw_advance_after_book`).

**Gates on this tree:** sam-lite 4+12 (incl. the structural Σ-advance leg); `make tts-test TTS_BACKEND=sam` 8/8 suites (lib 64/64 under `synth-probe`); `make tts-fold-test` green; `tts-probe` both arms `PASS`; `tts-bench` `sam` (fold `MATCH`, pin `0x405c91519386e5ab`) and `sam-streaming` (honest `drain:` ledger: `dropped=0`, `ready=0`, `ended=tail`, `drained=yes`, `underflows=7`) `PASS`; `make check` clean.

**Follow-ups opened by this leg** (each is its own change; every one has an owner row at its own entry, so this list is an index, not the record):

1. ~~**`OutputBuffer` division elimination — leg 3's first item**~~ ✅ **LANDED — see "F0 leg 3
   (first item) as landed"** (bought back what the probe had charged the divider: wrapper mean
   761 → 481 c/call, the per-write divide gone; the fold/hash pins guarded byte-identity, the
   Σ-advance leg held to the unit).
2. **F4 witness over the byte path** — the drive tail gap is measured, not hoped for; F4's entry now names `adv/50` vs `out` as its expected first red.
3. **`pull_frame` compat shim's per-call `Vec` scratch** — `GenericTtsBackend::pull_frame` allocates an `out.len()` scratch on every call. It exists for the host contract legs (where it is inert), but the ROM scaffold walk drives it too; the fix is a caller-sized staging buffer or moving the walk to `pull_frame_fifo`. A cost note, not a gate loss.
4. **F6 books the real RTF** — `conv=0`/`widened=0` are counters, not totals: the corpus arm of this leg carries ≈ 90 c/sample of probe-window overhead (call/fill clock pairs) and hello is front-end-dominated, so this leg's synth figures (1,066–1,092) are **not** quotable product numbers — the quiet-build re-measure is where the net win gets booked (rule 8).
5. **Wrapper tail events → F3b sizing fact** — corpus wrapper reads min 442 / mean 761 / **max ≈ 11 k** c/call: the extreme calls are the buffer-full drain shape at batch boundaries, recorded as an F3b input beside the boot-prefill burst, not something to optimize.
6. **sam-lite fmt exposure — recorded, deliberately not followed** — the crate is in no fmt gate and `lib`/`parser`/`reciter` carry pre-existing unformatted files on `main`; this PR formatted only `incremental.rs`. Adding sam-lite to `WORKSPACES` is repo hygiene for whoever wants it, not a TTS follow-up.

#### F0 leg 3 (first item) as landed — the carry-add write head: no divide on the render path (2027-01-01)

**Landed:** `OutputBuffer` (sam-lite `renderer/mod.rs`) now carries its sample count instead of
recomputing it. `position` stays the raw timetable-unit counter (the probe's Σ-advance row reads
it); two new private fields `samples`/`rem` — the carried `position / 50` and `% 50` — move with it
at every site that moves it, from a compile-time companion table `TIMETABLE_QR` (each entry's
whole-sample quotient + sub-sample remainder, const-fn derived from the real `TIMETABLE`). The
carry is **adds and one conditional subtract**: `rem + r < 100` because every remainder is `< 50`
(both properties pinned by test), no loop, no divide. That removes *every* `position / 50` the
engine executed: the `__aeabi_uidiv` per `ary` — **per bit-write** inside `render_sample` — the
bounds check per unit and per `render_next`, the two `sample_count()`s per `drain_ready` wrapper
call, and the batch tails. `position` became **private** (accessor `position()` for diagnostics,
`set_written_samples(n)` for the bench's drain-shift truncation and per-chunk reset — the only two
external writers, both whole-sample): a desync of the triple is not expressible outside the
module. The divisor is untouched — `TIMETABLE` is authored in ×50 units, a power-of-two
retarget would re-author the timing data and re-record every pin for a shift the carry-add makes
moot; and LLVM cannot magic-multiply `/ 50` on this target anyway (Thumb-1 has no `umulhi`, so
constant division expands to the libcall — re-confirmed by compiling `x/50`, `x/32` and a
hand-written u64 magic on the pinned toolchain: libcall / one `lsrs` / **another** libcall,
`__aeabi_lmul`).

**Measured, corpus arm of record (the F0 A/B, same probe, same fixture).** Σ-advance held
*byte-identically* — `units(v/u/skip)=596864/159/0`, `adv_units=108,945,751`, `adv/50=2,178,915`,
`out=2,029,097` unchanged to the unit — while the divided numbers moved:

| row | before | after |
|---|---:|---:|
| CORE total | 382.1 c/out-smp (775.5 M) | **287.2 c/out-smp (582.8 M, −24.9 %)** |
| `write` term | 192.7 | **130.3** |
| unvoiced units | ≈53.7 | **≈18.0** (the per-write divide *was* the unvoiced cost — leg 5's named suspicion, confirmed) |
| wrapper c/call | mean 761 / min 442 | **mean 481 / min 209** |
| synth span (RATES) | 1066.1 c/sample | **890.2 c/sample** (RTF 1.49→1.20 against 761 — pre-leg-2/3/4, still probe-inflated per rule 8) |

`mix` drifted 135.6 → 138.8 — no divide is in that window; recorded as code-layout jitter, not a
win or loss. The probe's own ≥ 90 % window-explanation rule PASSes.

**Falsified.** Re-seated the bug by mutation — carry deleted from `ary`: the new oracle-walk test
fails by name ("quotient diverged at step …"), the debug assertion in `ary` panics the probe-parity
leg, and the fold pins catch the mutated stream on the sam arm (`tts_fifo_fold_host` 5/6 red on the
mutant — the stub-arm run collecting 0 tests re-demonstrated the cfg-gating rule the hard way:
rerun with the gate's own `--features backend-sam`). Reverted; all green.

**Gates on this tree.** sam-lite host 7 lib (three new: qr-table identity + single-subtract bound,
200k-advance `ary` walk against the division oracle with a floor asserting the carry actually
fires, `set_written_samples` triple-sync) + 12 integration; `make tts-test TTS_BACKEND=sam`
**114/114** (the F1 figure); `make tts-fold-test` 6/6; `make check` clean (sam-lite remains fmt
exposed — leg-5 follow-up 6 stands); `make tts-bench TTS_BACKEND=sam`: pin `0x405c91519386e5ab`,
fold `0x6be2d6f4ff1cb451 MATCH`, `PASS`; streaming arm: `drain:` ledger shape unchanged
(`produced=8134 pushed=8134 dropped=0 ended=tail drained=yes`), all seven F1 terms green except
the **ruled** `underflows0` (underflows=8 — correctly still red pre-F0, per F1's own tripwire);
`tts-probe` both arms PASS; `tts-fallback-experiment` builds.

**What this is not:** no placement change (leg 2), no bit-expansion LUT (leg 3's second item —
price it against `write=130.3` now), no allocator/reciter work (leg 4), no number moved anywhere
in the seam, no clock move, sync pins untouched. The pre-existing sam-lite warnings (two unused
imports, dead `get`) are on `main` too — fmt/warning exposure, follow-up 6's call.

#### F0 leg 3 (second item) as landed — the harvest; the LUT is dead, the lever is re-scoped (2027-01-01)

**Ruled by measurement, asked before any LUT code existed.** The design question: is a byte's
eight-window bit expansion **phase-free** — does the composed output (bytes and net advance)
depend only on `(driver, pattern)`, or also on the entry carry state `(rem, old_timetable_index)`
that `ary` inherits from history? If it were, a static 256-entry table could hold the composed
bytes and the plan's "16 calls → 2 32-bit stores" would land. **It is not phase-free, on every
pattern the table actually carries.** The LUT shape is falsified for byte-exact output.

**The witness** is sam-lite's `renderer::expansion_harvest` test: it drives the real
`render_sample_inner` → `write` → `ary` → `TIMETABLE_QR` path — never a re-implementation; an
oracle that duplicates the loop agrees with itself (test-authoring rule 4) — over a
sentinel-filled buffer for every reachable **(driver family, pattern)** pair (the six
`render_sample` call shapes across the 584 distinct patterns their `SAMPLE_TABLE` pages carry)
× 2 entry rows × 50 carry phases: **58,400 expansions, 0.3 s on the host**. The finding is
pinned **as assertions**: a `TIMETABLE`/`SAMPLE_TABLE` re-author that changes the phase
structure reddens named legs, and the sweep is the exhaustive equivalence base for whatever
implementation lands next.

Measured structure of the coupling:

| fact | value | design consequence |
|---|---|---|
| phase-free pairs | **0 / 584** | no static table keyed on (pattern, driver) is exact |
| classes per pair | 3–9, median ≈ 5; `d_samples ∈ {8, 9, 10}` | a phase class is cheap to select, impossible to ignore |
| class partition | contiguous intervals of `rem` per row | the selector is a compare, not a table |
| single-pattern shift trick | tail-anchored in **20 / 584** | classes differ *internally* — which bit receives the carry crossing changes; no shift expresses that |
| per-(pattern, class) content table | ≈ 40 KiB | un-piniable in `.iwram` (that is the stack budget, leg 2); out of proportion for reads that are not the bottleneck (`write` is placement-invariant — leg 2 again) |

The mechanism is visible verbatim in the harvest output (voiced pattern `0x08`): two classes of
one pattern differ `[.. A0, 60, ..]` vs `[.. A0, A0, 60, ..]` — each bit advances 1.08–1.2
samples (`TIMETABLE` 54–60 units against 50), so the sub-sample carry crossing lands on a bit
whose index depends on the entry `rem`. Two facts the sweep pinned on the way, both recorded
because a position-keyed design would have missed them: the expanded pattern is the table
**content** (`SAMPLE_TABLE[idx]`), not the position; and unvoiced `kind = 0..=4` pages overlap
the voiced overlay's page 0.

**What is NOT dead: the lever.** `write` = 130.3 c/output-sample on the landed `iwram` default
arm, placement-invariant. The work is per-bit bookkeeping plus five bounds-checked byte stores
per bit — of which only **1–2 bytes per bit are ever visible**, because the five-byte windows
are contiguous and the next write overwrites the tail. The re-scoped lever, in-loop:

1. **Visible-span stores** — keep each bit's first 1–2 visible bytes; let the next bit's window
   overwrite the rest. The composed span is ≤ 13 B (harvest-pinned; the assertion is the
   slack-pad sizing).
2. **A slack-padded buffer** — that span bound becomes a per-call guarantee, so the per-store
   bounds checks leave the bit path.
3. **A family-specialized carry** — the bit path stops paying the 2D `TIMETABLE_QR` load and the
   generic `ary` boundary it does not need.

Same A/B discipline as the division item: exhaustive equality against the harvest's 58,400
states, Σ-advance held identical on the corpus probe, fold/hash pins unchanged, the win priced
against `write` = 130.3 on the `iwram` arm (the 2 KiB LUT pin this leg was to add — and the
placement question that came with it — simply evaporate with the LUT). **What this corrects:**
the "Classic SAM trick … 2 32-bit stores" text of leg 3 item 3 (annotated there) and every
forward pointer that named the bit-LUT as the next F0 move. No production behaviour changed by
this PR — the harvest is `#[cfg(test)]`; gates on this tree: sam-lite host 8 lib + 12
integration, `make tts-fold-test` 6/6, `renderer/mod.rs` rustfmt-clean.

#### F0 leg 3 (third item) as landed — the in-loop write-path shrink, and the `write` window was the mixer all along (2027-01-01)

**Landed** (sam-lite `renderer/mod.rs` + the drive-side clamp sites in `incremental.rs` and
the bench's `clock_fallback.rs`):

- **`OutputBuffer::write_expansion` — the eight-window bit expansion in one pass.** Bit *k*'
  value is visible exactly on `[s_k, s_{k+1})` — the distance the *next* bit advances — and the
  last bit's 5-byte window is the write-ahead tail nothing overwrites. The loop therefore
  carries `(value, span-start)` one bit and stores the **visible span only** (1–2 bytes/bit at
  the family band), flushing the final window whole. The tiling holds for any advance sequence
  (including zero-advance: the earlier value stores nothing, the later wins — as the overlapping
  full-window stores did before). The `& 15) * 16` rescale hoists out of the bit loop; the
  out-of-range guard path (`write(index1, 128)` → the `& 15` turns 128 into 0 — a reference
  quirk) is preserved verbatim on the generic path.
- **Register-resident carry, derived `position`.** `samples`/`rem`/`old_timetable_index` live
  in locals across the eight bits and write back once. The stored `position` field is **gone**:
  `position()` derives `samples · 50 + rem`, so the per-bit RMW and its `TIMETABLE` load are
  gone from the render path (only `TIMETABLE_QR` is read, once per bit) and a carry desync is
  unrepresentable — the Σ-advance identity holds by construction. The generic `ary` (mixer path)
  keeps the 5-byte window — those five bytes are **distinct** sample values, the window is real
  content — but lost the position RMW, the `TIMETABLE` load and the per-store bounds checks.
- **The slack pad.** `OutputBuffer` allocates `capacity + SLACK` (`SLACK = 4112`, derived in
  code from the worst single unit: ≤ capacity−1 entry + 4105 advance + 5 window — both drives
  check buffer-not-full at every unit boundary, so the entry bound is contractual) and stores
  unconditionally; `pad` bytes are write-only — every reader (`drain`, `get`, `free_space`,
  `render`/`render_limited` clamps, the drive's `+512` check, the bench's `clock_fallback`) now
  keys an explicit `capacity()`, not `buffer.len()`.

**The attribution correction (the probe corrects the plan again — third time).** The plan and
the harvest's landed row both priced this lever as "the per-bit work is `write` = 130.3
c/output-sample". The probe's `write_c` window brackets the **voiced mixer's `ary(0, ·)` call**
(five distinct sample bytes per unit, ~597 k units per corpus ≈ 443 c/unit windowed); the bit
expansion measures in `unv` (13.5) and, interleaved into voiced pulses, in `book` (40.9).
The in-loop shrink was still the right lever — it lands on both write paths — but the sizes
were not what the plan claimed, and the win landed where the window is:

| row (corpus arm, `iwram` default) | leg-2 tree | now |
|---|---:|---:|
| CORE total (spans) | 262.0 | **248.0** |
| `write` (voiced mixer window) | 130.3 | **116.7** |
| `mix` (oscillator, arithmetic floor) | 118.2 | 119.1 (layout jitter) |
| `book` (unit tail) | 40.9 | 40.7 |
| `unv` (the bit expansion, at last named) | 13.5 | **12.1** |
| **synth span** | **864.5** (1135‰ of 761) | **852.8** (1119‰) |

Σ-advance row byte-identical to the unit (`units 596864/159/0`, `adv_units 108,945,751`,
`adv/50 2,178,915`, `out 2,029,097`); probe identity and the ≥ 90 % window rule PASS; hello arm
PASS. The bite for the ladder: the bit path is **~5 %** of CORE, not 50 % — `mix` (119.1,
saturated) and the mixer window (116.7, now store-bound + probe-read-bound, not check-bound)
are the render core's floor; the remaining climb to the ≤ ~600 bar is **leg 4's** menu (reciter
172 + allocator churn) or the priced fallback clock. The judgment rule is unmoved: 852.8 ≥ 761,
`SamClock` still ~12 % short.

**Byte-identity, witnessed twice.** `expansion_matches_legacy_write_loop` drives the preserved
per-bit loop as an oracle over **every `SAMPLE_TABLE` index × six family shapes × entry rows
{driver rows, mixer row 0 (where q = 2/3, not 1)} × 50 entry rems** — buffer bytes, carry pair,
position and exit row equal on every state. The harvest re-runs through the new body with its
pinned assertions unchanged (584 pairs, 0 phase-free, 3–9 classes, `d_samples (8,10)`, span
≤ 13). Fold pins `0x6be2d6f4ff1cb451`/`0x0d6917939d329afa`, hash pin `0x405c91519386e5ab`,
corpus incremental pin `0xdeb639b20ad09c84` — unmoved; sync ROM fold `MATCH` + `PASS`;
streaming `drain:` row shape identical (`produced=8134 … ended=tail drained=yes`) with the
ruled `underflows0` the **only** busted term (`underflows=8`, F1's counted regime).

**Placement canary re-banded** (the placed image is the evidence, re-derived per arm from fresh
builds — one ELF path is shared by both bench targets, last build wins): the **sync** link now
places **5,340 B** of `.iwram` (was 7,456) and the **probe/streaming** link **4,076 B** (was
6,176). Per-symbol, both deltas are one term: `render_sample_inner` **3,812 → 1,684 B** (the
dead 8× five-store unroll is gone; `write_expansion` inlines into it, no separate symbol, so the
pin covers the work). `SAMPLE_TABLE` 1,280 B + `SIN_TABLE` 512 B unchanged; `process_frames`
**still placed on the sync link** (1,280 → 1,264 B, `0x030008c1`) and still legitimately absent
from the probe link, which does not call it. Stack below the BIOS SP: sync **27,172 B** (was
25,056), probe **28,436 B** (was 26,320). The predecessor commit (`41a6588`) re-derives the
leg-2 record symbol-for-symbol (7,456 B; `process_frames` 1,280 B @ `0x03001111`; 3,812 B
`render_sample_inner`), so leg 2's placement clauses hold unchanged on this tree.
*(A first draft of this section recorded "`process_frames` no longer placed" — an audit
artifact: it read the shared `target/…/release/tts-bench` ELF after the probe build had
overwritten the sync link. #387's ruling — artifacts are re-derivable, never archived — names
exactly this trap; the row above is the re-derivation.)*

**Falsified.** Flush-tail mutant (final window clipped 5→4 bytes): harvest **and** the
differential leg redden by name, everything else green. Pad mutant (`SLACK` 4112→64):
`expansion_cannot_escape_the_pad` reddens (and the in-body debug asserts fire); every
equivalence leg stays green — the classes are independent, as designed. Reverted; green.

**What this is not:** no placement attribute added or moved, no drive-pin (leg 2's rule
stands), no clock/seam/number move, no pin re-recorded, no `gba-playback` or bench-loop change;
the `vec![128; size + SLACK]` prefill stays (leg 4's allocation item owns it). `renderer/mod.rs`
/`incremental.rs` carry a rustfmt normalization (attribute wrapping) as at R0.3's precedent.

Gates on this tree: sam-lite host **10 lib + 12 integration** under default and both placement
features (harvest unchanged; two new legs); `make tts-fold-test` **6/6**; `make tts-test
TTS_BACKEND=sam` **114/114**; `make tts-probe TTS_PROBE_CORPUS=1` + hello arm PASS; `make
tts-bench TTS_BACKEND=sam` `PASS`; streaming `underflows0=[FAIL]` alone (the ruled red);
`make check` clean; `tts-fallback-experiment` builds and tests green.

#### F0 leg 2 as landed — the tables are the win, the drive-pin is not, IWRAM is the default arm by product ruling (2027-01-01)

**Landed:** the placement A/B is two sam-lite features — `place-ewram`,
`place-iwram` — forwarded by `tts-bench` as `tts-place-ewram`/`tts-place-iwram`
(`tts-`-scoped at that composition surface: the bench crate already carries
`iwram-hot`, glottis's placement knob, and two bare placement names in one
feature list is the feature-string ambiguity class this repo keeps paying
for) and selected with `make … TTS_PLACE=rom|ewram|iwram`. Anything else **refuses at Makefile parse**
(`$(error TTS_PLACE must be rom, ewram or iwram …)`) — a typo that silently
measures a different arm is the `--features ,dsp-counters` trap this Makefile
already documents, and this knob exists only to tell arms apart. Both features
on at once is a `compile_error!` in sam-lite. `SAMPLE_TABLE` (1,280 B —
measured, the plan's "~1.3 KB") and `SIN_TABLE` (512 B) became **addressed
statics**: a slice-`const` placement attribute would move a *pointer* and leave
the blob in `.rodata` (the ratified `Q3`/`CLZ6` pattern from uli-lite-gba
says so in its own doc comment). Every attribute is
`cfg_attr(target_arch = "arm", …)`, so host builds are attribute-free and the
fold/hash pins witness content **across arms**. `place-iwram` additionally
pins the bit-expansion pair (`render_sample`, `render_sample_inner` — the
latter is naturally out of line at 3,812 B, no `inline(never)` needed), the
`OutputBuffer::write`/`ary` write path, and `process_frames` (the batch loop,
called once per word, with `inline(never)` so the placement exists in the
link).

**Measured — corpus probe arm, two runs per arm, every figure bit-identical
run to run** (the probe is deterministic; the arms differ by 20 cycles, not
by jitter). The run logs are ordinary root-level gate output — ignored, not
archived, re-derived by `make tts-probe TTS_PROBE_CORPUS=1
TTS_PLACE=<arm>`:

| arm | CORE c/out-smp | mix | write | book | unv | **synth c/smp** | ‰ of 761 | `.iwram` placed |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `rom` (pre-leg-2 tree) | 287.2 | 138.8 | 130.3 | 41.5 | 18.0 | **890.2** | 1169 | 556 B |
| `ewram` | 266.4 | 118.2 | 130.2 | 41.5 | 17.9 | **869.5** | 1141 | 556 B |
| **`iwram` (landed default)** | 262.0 | 118.2 | 130.3 | 40.9 | 13.5 | **864.5** | 1135 | 6,176 B |
| `iwram` + drive pinned (**rejected variant**) | 238.8 | 118.0 | 107.8 | 36.3 | 12.9 | **875.5** | 1149 | ~10 KiB |

**What the four rows say.**

- **ROM → EWRAM is most of the win: −20.7 c/sample.** All of it
  is `mix` (138.8 → 118.2): the oscillator reads `SIN_TABLE` 10× per output
  sample, and each read cost ~2 cycles more from cartridge than from EWRAM.
  Zero stack cost — this is the arm a hypothetical coexistence image would
  run, and it stays selectable (`TTS_PLACE=ewram`); the default went one
  further for the reasons in "Default-arm decision" below.
- **EWRAM → IWRAM adds −5.0** (the unvoiced bit path: unv 18.0 → 13.5, the
  bit loop's per-bit table read and code fetch — costs 6,176 B placed), and
  that is the whole remaining placement story. `mix` does **not** improve
  from EWRAM to IWRAM — it is at its arithmetic floor; the
  `FINDINGS-IWRAM-PLACEMENT` lesson (arithmetic-bound loops do not benefit
  from placement) re-confirmed on SAM's hot loop exactly as the leg-2
  amendment anticipated.
- **`write` (≈130.3) does not move under any placement** — those writes land
  in `OutputBuffer`'s heap buffer, which is EWRAM under every arm. Placement
  was never the lever there; the LUT is, and its price stands at 130.2 on the
  new default arm.
- **Pinning the per-unit drive measured a net loss, and the attribute alone
  moved nothing.** The first iwram build carried link_section on
  `render_next_impl` — and `nm` showed no such symbol: fat LTO inlined the
  drive into the unpinned bench caller, so the attribute described a
  placement that was not in the link (the flag string is not the evidence —
  the placed image is). Adding `inline(never)` made the placement real and
  **lost**: the spans got cheaper (write 130.3 → 107.8, CORE 262.0 → 238.8)
  and the calls layer ate more than that outside them — synth 875.5, worse
  than EWRAM tables alone. The drive runs once per **unit** (~3.2 output
  samples, ~600 k calls over the corpus), and each call from the cartridge
  caller into IWRAM is an ABS long-call thunk (the memories are >16 MB apart,
  a plain `bl` cannot reach). Recorded rule: **a body pinned across a memory
  boundary from its caller can lose** — re-open the drive-pin only in a link
  whose caller is pinned too (a TTS-hosted album image), where the call does
  not cross memories.

**Default-arm decision.** At landing the default was `ewram`, following the
2027-01-04 amendment's "keep EWRAM-first" — whose stated reason was zero
stack cost *in every image, including a future music+TTS coexistence build*.
The same day the user retired that premise by product ruling: **"TTS is
mutually exclusive of Album audio codecs."** The coexistence image is not a
target; the product form is the codec-free link, whose IWRAM headroom is
gate-guaranteed (≥ 30 KiB stack, #385), and on it the IWRAM arm's placement
leaves ≥ 25,056 B below the BIOS SP on the bench itself. `TTS_PLACE ?= iwram`
makes the gates and shipping bench ROMs build the measured-best arm (864.5).
Consequences recorded with the ruling: (i) `ewram` and `rom` remain selectable
and remain fold-MATCH-witnessed — a hypothetical future coexistence build must
name `TTS_PLACE=ewram` and re-argue this paragraph; (ii) the bench's `.iwram`
drift canary re-bands from "556 B floor" to the default arm's own numbers —
6,176 B (probe/streaming link) / 7,456 B (sync link, which also places
`process_frames`) — and any movement there is a placement act named in its
PR; (iii) when the `backend-tts` album PR adds its `tts` arm to
`scripts/album_iwram_pins.py`, that arm **requires** SAM's pins as content of
the placed image (as the ULI2 arm requires its pins), and any stay-out rule
(PRE's shape from #321) becomes a per-table decision SAM must declare and
measure, table by table.

**Falsified / witnessed.** Placement must not change content: the sync ROM
fold-MATCHes at **all three arms** (hash pin `0x405c91519386e5ab`, fold
`0x6be2d6f4ff1cb451 MATCH`, `PASS — backend=sam` under rom, ewram and the
landed iwram default either side of the flip), and the probe's Σ-advance row
(`units 596864/159/0`, `adv_units 108,945,751`, `adv/50 2,178,915`,
`out 2,029,097`) is identical across all four arms — to the unit. Placement
took effect where claimed, by `nm` on the placed ELFs:
`SAMPLE_TABLE`/`SIN_TABLE` at `.rodata` addresses on the rom arm,
`0x02000000`/`0x02000500` on ewram, `0x03001610`/`0x03001b10` (+
`render_sample_inner` `0x0300022c`, `process_frames` `0x03001110` in the sync
image) on the landed iwram default — `__iwram_end` 0x03001d20 on the sync
gate's ROM. The three arm ELFs are build output, not archived — each rebuilds
on demand with `make tts-bench-rom TTS_BACKEND=sam TTS_PLACE=<arm>`; the
addresses above are the record. **Drift canary as re-banded by the ruling:** the default arm
reads 6,176 B (probe/streaming) / 7,456 B (sync) placed; `rom`/`ewram` still
read the 556 B floor (`__iwram_end == 0x0300022c`) — both sets are now the
baseline their named arm must hold.

**Gates on this tree** (all at the landed default unless stated).
`make tts-probe TTS_PROBE_CORPUS=1` ×2 per arm, all `PASS`, figures
deterministic; `make tts-bench TTS_BACKEND=sam`: fold MATCH + `PASS` at the
new iwram default (nm-verified placement in the gate's own ELF) and at
ewram/rom; `make tts-fold-test` 6/6; `make tts-test TTS_BACKEND=sam`
**114/114** after the flip; sam-lite host 7 lib + 12 integration under
default *and* under each placement feature; `make check` clean; the guard
refusals fire by name (`TTS_PLACE=nonsense` at make parse, both features at
rustc). `album-iwram-pins-test` is untouched by design — sam-lite is linked
into no album image yet; the amendment's re-run duty binds the PR that places
TTS inside the album crate, where the `tts` arm's pin-content rule (iii) above
comes due.

**What leg 2 is not:** no clock move, no seam number, no LUT (next: leg 3's
second item against `write=130.3` — unchanged by placement, as measured), no
allocator/reciter work (leg 4 — the reciter's 172 c/sample is now the biggest
named term outside the saturated `mix`). The judgment bar is unmoved: 864.5 ≥
761 — `SamClock` is still ~14 % short, and the priced fallback stays
insurance. F0 legs 3–4 own the remaining climb toward ≤ ~600.

#### F0 leg 4 — refined plan (2027-01-01; all three PRs landed 2027-01-01/02 — see their rows)

The last named-lever set on the F0 menu, refined by a code survey at HEAD (`8fda5e1`) **before any
optimization code exists** — the same ask-before-building step that killed the bit-LUT (leg 3's
second item). The leg splits into two focused PRs, the second conditional on its own instrument.

**Survey findings (read from source at HEAD; symbols named instead of line numbers where they
rotate).**

- **The reciter's 172 c/sample is per-character rule construction.** `reciter::find_matching_rule`
  iterates all 392 (403 at HEAD — see the PR-A landed row) `RULES` entries and calls `ReciterRule::new` — two `split_once` parses plus three
  heap `Vec<char>` (prefix/source/suffix) — **before** the first-character filter (`source[0] ==
  character`) can reject the rule. ≈ 1,170 allocations + ≈ 780 parses **per input character**
  (≈ 1.8 M allocations on the 1,507-byte corpus fixture), through agb's allocator on an in-order
  core. The per-call churn in `text_to_phonemes` (the input `Vec<char>`, the `to_ascii_uppercase()`
  String, the trailing `to_owned()`) is once per utterance — same family, small term.
- **`OutputBuffer::new` prefills `vec![128; capacity + SLACK]`** (the double-touch this leg's menu
  item named): 20.5 KiB per construction on the streaming path (one buffer per
  `SamIncrementalRenderer::new`, i.e. per chunk — F1's drain legs read a small number of
  constructions, so its corpus-amortized price is probably small — *probably* is not measured).
  Whether the 128 fill is **load-bearing content** is an open, falsifiable question: leg 3's landing
  says pad bytes are write-only and every reader keys `capacity()`/`sample_count()`; the batch path's
  leading-silence trim and tail padding are separately pinned questions.
- **`GenericTtsBackend::pull_frame` allocates a `vec![0u8; out.len()]` scratch per call** (leg-5
  follow-up 3). The ROM's byte loop drives `pull_frame_fifo`; the shim serves the host contract legs
  and the scaffold walk.
- **Allocator churn on the SAM arm is still unmeasured** (F0 leg 1's scope note: `FrontEndPool` is
  not the global allocator there — agb owns it; the STATS `frontpool` row reads zero by scope, not
  by absence). Nobody has printed the allocator call/byte count on the production walk. That print
  is PR B's first commit, not an assumption.

**PR A — reciter-churn elimination (lands first).** Self-contained in `sam-lite::reciter`:

1. Gate on the raw `&'static str` (`pattern.split_once('(')`, zero allocation) so the first-character
   rejection costs nothing; only surviving candidates materialize a rule.
2. Optional second step: a first-character → rule-slice bucket index built once and reused. It is a
   table keyed on known const data, **not** the runtime hash-map this plan rules out — but it must
   be priced, not presumed: churn elimination first, re-measure, index only if the scan residue
   still costs.
3. Reuse the input `Vec<char>` / output `String` within an utterance; return the `String` (the
   trailing `to_owned()` copy goes).

*A/B*: the existing per-text front-end spans (built by leg 1) are the number — before = **172
reciter c/sample** on the corpus probe arm; judged only by re-measured on-target figures (rule 8).
*Content witness*: the reciter is pure text→phoneme — a new host leg pins
`text_to_phonemes(corpus)` byte-for-byte (recorded from the current code **before** the refactor),
and every existing fold/hash pin runs downstream. *Falsification*: corrupt the gate for one rule
family — the phoneme pin and the fold pins must redden by name.

*Expectation recorded, not a ruling*: churn elimination removes most of the 172; the raw scan
residue remains. Best case synth ≈ 681 c/sample; realistically ≈ 720–760 with residue — plausibly
under the 761 line but above the ≤ ~600 bar, i.e. inside the judgment rule's band between the ≤ ~600
dissolve and the ≥ ~700 clock branch. Per the existing rulings that band is adjudicated by **F3b's
empirical zero-underflow evidence** (F3b owns re-ruling the constant, by name), not by the
heuristic; PR A's landing section must phrase its verdict that way rather than pick a side.

**PR B — allocation shape (conditional; instrument first).** First commit adds the missing
allocator row to the probe for the SAM arm: allocator calls/bytes across the corpus walk on the
production seam (flat log lines — rule 8), reusing leg 5's `book_c`/`call`/`fill` windows shape.
Second commit does only what the row justifies: the prefill question settled by falsification (does
any reader consume unwritten bytes?); buffer reuse only if the construction frequency deserves it;
the `pull_frame` shim retired (caller-sized staging, or the walk moved to `pull_frame_fifo`) — same
claim, "allocation shape on the producer path". **If the row reads ≈ 0, PR B lands as the instrument
plus a recorded term-negligible section. That is a legitimate outcome — and it is the outcome a
bundled PR would have hidden.**

**Amended 2027-01-02 (before the row was written): the row is defined in cycles, not counts.**
F0 judges every number in c/sample against the 761-c clock, and F1's ruled acceptance
(`underflows == 0`) is a **max-cost** property — a calls/bytes row could neither fire nor cancel
commit 2, because an average can read ≈ 0 while a chunk-boundary burst still dips. So the row is
a pair of **timed windows at the known construction sites** — the whole `SamIncrementalRenderer::new`
factory call, and its `OutputBuffer::new(16384)` sub-window (allocation + the 128-prefill) —
printed as sum **and min/max**, amortized c/output-sample beside RATES/CORE and worst-case in
DMA periods. Two clock reads per construction (≈ one per 30 k output samples); rule 8 holds;
the extra pair is priced into the probe's own reads ledger. **Scope limit, stated here rather than
discovered mid-flight:** agb installs its `#[global_allocator]` inside the crate and does not expose
it for a delegating wrapper from the bench, so the row prices the *known* churn the plan lists —
construction cost by direct window, the assembly remainder by named subtraction — and cannot
discover unknown churn the way a true global hook would; the plan's alternative ("counting at the
known construction sites") is therefore the chosen shape, declared as such. The `pull_frame`
scratch sits outside the row's walk by construction (the probe and the streaming hot loop drive
`pull_frame_fifo`; only the boot scaffold drives the shim). The prefill falsification ("is the
128 fill load-bearing content?") runs **independently of whether the row fires** — it is cheap and
its cost of error is caught by the content pins.

**Why not one PR.** F0's own rule ("candidate levers, each its own A/B") and leg 3's precedent
(three PRs: #384/#388/#389) settle it: one claim per verdict. A bundle produces a single synth-span
delta that cannot be attributed between the two levers, two falsification sets inside one verdict,
and books a win for the term whose unbuilt instrument might have ruled it negligible. What
instruments do to plans is on the record three times: leg 1 corrected the "reciter is not a lever"
ruling, the harvest killed the LUT, leg 3's third item re-attributed the `write` window. The
possibility that PR B needs no optimization at all must survive the landing.

**What neither PR moves.** The sync path's `speak()`/`render()` shape wherever it is pinned canon
(content byte-identical through any change — fold `0x6be2d6f4ff1cb451`, hash `0x405c91519386e5ab`
unmoved); the probe's Σ-advance row (byte-identical to the unit on the corpus arm); seam numbers
(F3b's); any clock (leg 0's ruling stands — `SamClock` default, the retuned fallback insurance);
and no runtime hash-map on the rule scan (the caveat survives — the win is churn, not the map).
Gate set per landing: `make tts-test TTS_BACKEND=sam` 114/114; `make tts-fold-test` 6/6;
`make tts-probe` both arms; `make tts-bench` both arms — streaming stays red on `underflows0` alone
(the ruled red; it turns green only after F3b); `make check` clean.

#### F0 leg 4 PR A as landed — the reciter scan stops allocating (2027-01-01)

**Landed** (sam-lite `reciter/mod.rs` + a new bench pin suite):

1. **Content pins first** (they are the refactor's whole safety case — a pure text→phoneme
   function has no other oracle): `examples/tts_bench/tests/tts_phoneme_pins_host.rs` pins
   `text_to_phonemes` (FNV-1a 64 + byte length) for hello `0xb247db71dc81b077` (8 B), sentence
   `0xc662e2e89314352b` (21), the corpus `0xbb448993dc4439df` (1,856) and one arm-picker
   fixture `0x140566c3b6de8f97` (93) chosen to exercise the arms the corpus barely touches —
   multi-char rule sources, the per-character `RULESET_2` path, flag-0 → space substitution,
   an in-word apostrophe — plus a placeholder-catcher leg. All five recorded from `40fa17b`
   **before** any edit, and the suite passed against the pre-refactor code by construction.
2. **The scan, in two priced steps.** Step 1 gated the first-character rejection on the raw
   `&'static str` (`split_once('(')`/`split_once(')')`, zero allocation; malformed patterns keep
   the old silent skip), materializing a `ReciterRule` only for survivors. Re-measured: the
   residual scan was still 53.0 c/sample — 7 % of the clock and then the largest named term
   outside the render core — which is what *fired* step 2 per the refined plan's "price, do not
   presume". Step 2 deletes the per-character 403-rule walk entirely: a **const-built A–Z bucket
   index** (`first_source_char` → `rule_starts`/`rule_order`, ~860 B of `.rodata`, zero stack,
   zero runtime construction) hands each character only its own letter's declaration-ordered
   slice (~15 rules). The equivalence argument is on the code: only A–Z can reach the scan
   (RULESET_2 characters take the `character_rules` branch, flag-0 characters become spaces,
   non-ALPHA_OR_QUOTE is refused first), every source in the table starts with A–Z (asserted),
   and the buckets carry exactly the old candidate set in declaration order, calling the same
   `matches()`. Witnessed directly, not inferred: sam-lite `reciter::scan_equivalence` — an
   in-module oracle preserving the *old* gate loop (materialize-first, an equivalence base that
   shares no loop with the implementation under test) compared at every position of four
   fixtures, plus a partition/order/membership leg that fires by name on a future rule table
   the index cannot represent.
3. **Per-call churn**: upper-casing folded into the padded `Vec<char>` build (one intermediate
   String gone); `character_rules()` hoisted from the loop to **at most once per utterance,
   built lazily on the first `RULESET_2` character** — the old site rebuilt ~44 rules × 3 `Vec`s
   **per digit/punctuation character**, contradicting its own comment, and the lazy build keeps
   the property that a letter-only word pays nothing for it (review nit kept deliberately, it
   is the sync path's common case); the trailing `output[..len-1].to_owned()` became `pop()` +
   move (no second full-size String; every appended byte is ASCII, so `pop` drops the same byte
   the slice cut).

**Measured** — the corpus probe arm of record, A/B against this tree (`40fa17b`), every figure
deterministic and bit-identical run to run; the middle column is step 1 alone, the A/B step 2
read against:

| row | baseline `40fa17b` | step 1 (str-gate) | **step 2 (+ bucket index, landed)** |
|---|---:|---:|---:|
| reciter (`STATS front recite`) | 172.2 c/smp (349,472,049 c) | 53.0 (107,580,924) | **19.0 (38,575,591)** — −89 % |
| synth span (`RATES`) | 852.8 (1119‰) | 733.6 (963‰) | **699.5 (918‰)** |
| hello arm synth | 877.9 | — | 703.7 |
| worst single synth span | 9,127,586 c (24.5 periods) | 3,171,383 | **1,593,843 (4.1 periods)** |

Σ-advance held **byte-identically** at every step (`units 596864/159/0`, `adv_units 108,945,751`,
`adv/50 2,178,915`, `out 2,029,097`); the CORE c/out-sample row is unchanged (248.0; mix 119.1 /
write 116.7 / book 40.7 / unv 12.1) — phonemes identical means the renderer cannot see any of
this. `parse`/`prepare` moved by layout jitter (tens of ppm), no claim.

**Judgment band, stated not chosen.** 699.5 c/sample lands **inside** the recorded band between
the ≤ ~600 dissolve and the ≥ ~700 clock branch — under the 761 line for the first time in F0,
above the bar that would dissolve the clock question, and still carrying probe-window overhead
(rule 8: the quiet-build number is F6's; this is the *same-probe* A/B, which is what F0's own
rule asks for). Per the refined plan this band is adjudicated by **F3b's empirical zero-underflow
evidence**, not by this row, and this PR phrases its verdict that way deliberately. What changed
about the dips themselves: streaming hello `underflows=7` (the F1 regime, unchanged), sentence
**23 → 20**; the gate stays red on `underflows0` **alone** — F1's tripwire (a green before F0
closes is a lying ledger) is not tripped, because nothing reached zero.

**Falsified** (scratch mutants, reverted; the pairing rule — a reciter drift must redden the
phoneme pins *and* the audio folds — holds on every one that changes content):

| mutant | injected | result |
|---|---|---|
| M-A | step-1 gate on the source's **last** char | phoneme pins 3/5 red (hello green — the single-char families intact: exactly the family specificity the leg-picker exists for), fold pins 2/6 red |
| M-B | upper-casing dropped from the hoisted collection | 4/5 + 4/6 red |
| M-C | `pop()` twice (the trailing-drop term is one byte, exactly) | 4/5 + 4/6 red |
| M-D | bucket index built on the source's **last** char | `scan_equivalence` 2/2 red by name, phoneme pins 5/5 red |

A fifth falsification attempt was a **process** one and is recorded because it bit: the first
mutation loop restored `mod.rs` with `git checkout --`, which silently reverted the *uncommitted
refactor* under it — M-B/M-C then "passed" because they had mutated the original file, not the
refactored one. Caught because new pins unexpectedly agreed with mutants; the loop re-ran with
file copies. Rule restated: restore scratch mutants with `cp`, never with git, while work is
uncommitted.

**A rejected variant, recorded because it measured better and still cannot ship.** The review
pass noted a letter-only utterance ("Hello" — zero `RULESET_2` characters) pays ~133 small
allocations for the hoisted `character_rules()` the old lazy call-site skipped, and the lazy
form (`Option<Vec<_>>` built on the first `RULESET_2` character — semantics identical, host
suites green) measured **recite 17.2 c/sample, synth 697.8/697.1** — better than the landed
eager hoist. On the ROM it does not boot: the sync bench gate (`make tts-bench TTS_BACKEND=sam`,
the *default* fixture) died in the boot walk with a **`Double panic`** — the visible message
("memory allocation of 262144 bytes failed", exactly the EWRAM size) is the panic handler's own
failure over a first panic that never printed. Bisected both ways on identical trees: lazy FAILs
twice, eager PASSes twice, and the PASS log's shape is the recorded one (`WARNING ring buffer
full ×3`, the walk's `feed:` row, the hash pin). The two forms are semantically identical at the
source level, which makes this a **boot-margin sensitivity to `text_to_phonemes` codegen**, not a
reciter logic bug — and the honest response is to ship the booted form and open the question, not
to guess at the cliff. **Follow-up opened by this PR (bench-harness scope, not a F0 lever):**
name the walk's first panic (heap free-bytes + `__heap_start` printed from the panic path — the
screen-as-log pattern of `HARDWARE-CRASH.md`) so the next codegen-shaped change finds its cliff
in one run instead of one bisect.

**Gates on this tree.** `make tts-test TTS_BACKEND=sam` **119/0** (lib 61 + the seven suites; the
five phoneme legs are new); sam-lite host **12 lib** (+2 `scan_equivalence`) **+ 12 integration**;
`make tts-fold-test` widened **with** this PR — its cargo line now collects
`--test tts_phoneme_pins_host` beside the fold suite, so the per-push ci-fast leg *names the
reciter* on drift instead of only catching it through the audio fold (review nit; the stub-arm
vacuity lesson from R0.4 applies: a suite that runs nothing goes green — on the stub arm this
target is sam-gated as before); `make tts-probe` both arms PASS (the tables above); `make tts-bench`
sync arm — pin `0x405c91519386e5ab`, fold `0x6be2d6f4ff1cb451 MATCH`, `PASS` — and streaming arm
red on `underflows0` alone (hello `drain:` row shape unchanged: `produced=8134 pushed=8134
dropped=0 … ended=tail drained=yes`); `make check` clean. A fresh-eyes review pass (digest
`/tmp/pi-review-prA.md`) independently re-ran the fold/probe-side host gates, re-verified the
pin suite against a `git archive` of `40fa17b` (5/5 green — "recorded before the edit" is
true), and fuzzed old-vs-new `text_to_phonemes` (30 k strings incl. Unicode/parens/dashes:
identical Ok-strings and Err-classes).

**What this PR is not.** No placement act — the bucket tables are const `.rodata`; the iwram-default
canary re-derives unchanged (sync link 5,340 B placed, probe/streaming 4,076). No clock move, no
seam number moved (`SPIN_LIMIT`, priming, ring sizing stay F3b's). No PR B items: the allocator
row is still un-instrumented, the `vec![128; capacity + SLACK]` prefill and the `pull_frame`
scratch are untouched — and note the reciter result *shrinks* what front-end work PR B could
still claim (19.0 c/sample is what's left of the front end), making its "term negligible"
outcome more plausible, still only by its own row. No hash map — a flat const-built table over
known data is the *priced* scan cut the plan allowed, not the ruled-out runtime map. No fmt
exposure taken: sam-lite stays out of `WORKSPACES` (follow-up 6 stands), and `rules.rs` is
untouched — a direct `rustfmt` run on `reciter/mod.rs` was reverted after it turned out to
follow `mod rules;` and realign the whole table; the file keeps its hand style, only the edited
regions are new.

#### F0 leg 4 PR A′ as landed — the typed rule table and byte ingest (2027-01-01)

The follow-up the PR-A review recorded in `mod.rs`'s header ("derive a **typed const table** …
parsed once at compile time; `find_matching_rule` returns `&'static Rule` and parses/allocates
nothing at runtime, survivors included") — landed. Same scoping as the note: this is the
representation fix, and its performance ceiling was recorded as *not* a clock-branch mover; the
judgment band stays F3b's to adjudicate.

**Landed** (sam-lite `reciter/mod.rs` rewritten, `reciter/oracle.rs` new, `rules.rs` header
note only — **no data line**, re-vendoring stays a clean diff; bench `tts_phoneme_pins_host`
+1 leg):

1. **One const parser, one typed table.** `parse_rule` (first `(` then first `)` split — the only
   legal reading of a vendored pattern) builds every `Rule` at compile time. A rule is a 56-byte
   POD: prefix/source/suffix as inline fixed-window byte segments (12 B windows; longest
   vendored pattern 11 B, pinned by the reconstruction leg), `source_len` precomputed, target a
   `&'static str`. The const-eval constraint the note named is verified on the pinned toolchain:
   a `&str` subslice cannot be built in const (`Index` not const-stable) — a byte-copy into an
   array is, so the rule *carries* its segments instead of a range into the pattern. No runtime
   slicing either.
2. **The bucket scan returns `&'static Rule`.** `RULES_BUCKETED` is the POD table stable-sorted
   by source first character at const time (struct-assignment sort — the declaration order the
   pre-leg-4 oracle compares against is by construction); `rules_for_character` slices it.
   PR A's residue — every bucket candidate materializing two parses and three `Vec<char>` (mean
   15.5, max 59 candidates per character, ≈ 46 allocations/char) — is gone: the scan allocates
   and parses nothing, survivors included.
3. **`CHARACTER_RULES` is `.rodata`.** The `RULESET_2` table (41 entries) is the same PODs in
   declaration order. The per-utterance eager build (~123 small allocations — paid even by a
   letter-only word like the sync bench's "Hello", and the very quantity whose lazy variant
   booted the ROM into the `Double panic` boot-cliff) is gone; there is no allocation on that
   path left for codegen to be sensitive about. The PR-A boot-cliff follow-up (name the walk's
   first panic) stays open on its own merits — this PR neither tests nor closes it.
4. **The text is bytes.** `padded_upper_bytes` maps **one char to one byte** — ASCII upper-cased
   in place, anything else to a single space — which is exactly behaviour-preserving: a
   non-ASCII char was already a flag-0 position (one output space, never a literal match, never
   a flagged context), and a space byte is the same flag-0 position; a 3-byte em dash stays one
   space either way. Matching then runs on `&[u8]` with a 256-entry `FLAGS` table replacing the
   per-neighbour-test 128-arm `match` (which fired several times per candidate rule per input
   char). A naive `text.bytes()` byte-ingest would have multiplied spaces per multi-byte char —
   that is the one way to break the corpus pin without touching a rule, and the new pin leg
   below is where it stays dead.
5. **Malformed vendored rules became compile errors.** The old engine silently skipped patterns
   the walk could not parse and `panic!`ed at match time on a prefix/suffix symbol outside the
   vocabulary. Now the const build refuses either — `cargo check` fails naming the table (an
   out-of-vocabulary `~` in a pattern is falsified below). A *legal* source starting outside A–Z
   is still just unbucketed (reachable by nothing, as before) and the partition leg fires by
   name if the vendored table ever grows one.
6. **The vendored quirks are verbatim**, byte-for-byte: the suffix `'.'` test reads `position`
   not `position + 1`; the suffix `'@'` implements "voiced **or** H"; the `'C'/'S'/'T'` arm of it
   stays `unreachable!()`.

**Measured** — the corpus probe arm of record, A/B against this tree (same binary recipe,
runner stopped at the verdict; every figure deterministic):

| row | baseline (`ee0f4c8`, PR A) | **PR A′ (landed)** |
|---|---:|---:|
| reciter (`STATS front recite`) | 19.0 c/smp (38,575,591 c) | **2.3 (4,720,937)** — −88 % |
| synth span (`RATES`) | 699.5 (918‰) | **682.9 (896‰)** |
| hello arm synth | 703.7 | **676.7** |
| worst single synth span | 1,593,843 c (4.1 periods) | **799,582 c (2.05 periods)** |

Σ-advance held **byte-identically** (`units 596864/159/0`, `adv_units 108,945,751`,
`adv/50 2,178,915`, `out 2,029,097`); the CORE c/out-sample row is unchanged (248.0; mix 119.1 /
write 116.7 / book 40.7 / unv 12.1 — phonemes identical, so the renderer cannot see any of this;
the CORE cycle totals move by tens of ppm, layout jitter, no claim). The band did not change
nature: 682.9 is still above the ≤ ~600 dissolve bar and below the 761-c line, and F3b's
evidence adjudicates it, not this row. **Expectation vs measurement, honestly:** the PR-A note
capped this change at "≤ ~1.2 % of the pipeline" (that pricing covered the scan residue only);
the landed figure is −2.4 % (16.6 of 699.5) because the FLAGS-table neighbour tests, the
zero-allocation `CHARACTER_RULES`, and the byte literal comparisons were worth more than the
note priced. Still probe-inflated per rule 8; the quiet-build number remains F6's.

**Placement and size:** no `#[link_section]` appears in the diff — the tables land where `.rodata`
lands, IWRAM/EWRAM untouched (the leg-2 canaries re-derive unchanged; per leg 2's lesson no
placement bet is taken for the reciter, which is per-character work off the saturated per-sample
loop). The hello bench ROM grew **4,676 B** of cart rodata (244,232 → 248,908, same build
recipe): the bucket table (~23 KB of PODs) against the pattern strings the runtime no longer
references. On the codec-free TTS link that is cart space, not memory, and it is measured here
so the next reader does not re-ask.

**Equivalence witness** (the claim is "only the representation changed"; what pins it):

* the five PR-A phoneme pins and all fold/hash pins unmoved, plus a **sixth leg** — a fixture of
  accented letters, em dash, curly quotes, an in-word apostrophe and a non-BMP char — recorded
  at `ee0f4c8` through the frozen oracle and folded with the repo `Fnv1a64`
  (`0x9613c0df3ee10f28`, 46 B): the byte-ingest mapping, pinned against the corpus's own
  em-dash behaviour on inputs the corpus does not cover;
* `reciter::scan_equivalence` rebuilt around a **frozen oracle**: `reciter/oracle.rs` is the
  pre-migration engine verbatim (`#[cfg(test)]`-only, char input, string parsing, eager
  `character_rules()` — shares no loop with the typed engine, only `rules.rs` and `ReciterError`).
  Legs: the pre-leg-4 walk vs the typed scan at every position of every fixture (both engines'
  own input forms); the bucket partition/order/duplication leg; **per-rule reconstruction** —
  `prefix + "(" + source + ")" + suffix` must equal each vendored pattern, all 444 entries, the
  compile-time conversion pinned one rule at a time; the ingest shape written out by hand;
  fixture-level `text_to_phonemes` equality including errors; and a **landed 5,000-text
  deterministic fuzz** over the full surface (both cases, all `RULESET_2` punctuation, the
  backtick — the one `BadPunctuation` path the flag table exposes — dashes, curly quotes,
  accents, a non-BMP char): Ok strings equal byte-for-byte, Errs equal in kind and index. PR A
  ran its 30k fuzz as review scratch; this is that class, in the tree, against an engine that
  cannot drift with the implementation.
* falsified (scratch mutants, restored with `cp`, tree verified byte-identical after):

| mutant | injected | result |
|---|---|---|
| M-F | source segment loses its last byte (split off-by-one) | 6 sam-lite legs + 6/6 phoneme pins red |
| M-G | ingest stops upper-casing | 5 legs + 5/6 pins red (hello green — already upper: the same family specificity PR A recorded for its M-B) |
| M-H | a digit drops its `NUMERIC` bit in the `FLAGS` table | **fuzz alone** (case 111, `"…1.0…"`): no fold/phoneme fixture anywhere contains a dot-after-digit — the coverage gap is named here because it predates this PR and the fuzz is its first catcher |
| M-I | bucket on the source's **last** char | 5 legs + 6/6 pins red by name (PR A's M-D class, now compile-time-adjacent) |
| M-J | `'~'` (out-of-vocabulary) in a vendored pattern | **`cargo check` fails**: "reciter::RULES entry is malformed or outside the rule symbol vocabulary" |

A process falsification also fired, on the pin suite itself: the sixth pin's first recorded fold
used the standard FNV-1a offset basis from a hand-rolled dump instead of the repo `Fnv1a64`
constant — the new leg went red against its own recording and was re-recorded through the repo
fold. A pin is only as good as the fold that produced it; record folds with the repo helper.

**Gates on this tree.** sam-lite host **16 lib + 12 integration** (the lib count nets +4: two
PR-A legs replaced by six equivalence legs); `make tts-fold-test` green with **6/6 phoneme
pins** (the per-push ci-fast leg now names the reciter through the byte-ingest change); `make
tts-test TTS_BACKEND=sam` **120/0** (PR A recorded 119/0; +1 is the new pin leg); `make
tts-probe` both arms `PASS` (the table above; Σ-advance byte-identical); `make tts-bench
TTS_BACKEND=sam` — pin `0x405c91519386e5ab`, fold `0x6be2d6f4ff1cb451 MATCH`, `PASS`; streaming
arm red on `underflows0` **alone** (hello 8 vs the PR-A 7 — the ruled red, dip shape unchanged
in kind; nothing reached zero, F1's tripwire not tripped); `make check` clean.

**By ear (2027-01-01, the listener, on `make tts-listen-matrix`).** The four-track milestone
matrix — sync and streaming × Hello and smoke — is *the* listening check for a landing like
this (AGENTS.md now says so explicitly; the sentence/corpus/ingest fixtures built during this
PR's prep, including the ingest A/B that folded `0x3da5bb6fba79ba1e MATCH` on both trees, are
extra evidence, not the matrix). Verdict: **the sync arms show no regression; the streaming
arms' audio is not completely intelligible yet** — precisely the ruled regime (C3 owns
intelligibility), not a movement from this PR.

**What this PR is not.** No hash map on the rule scan (the ruled-out shape; a const-built table
over known data is what the plan allowed and PR A priced). No placement act, no clock move, no
seam number moved. No PR B items: the allocator row is still un-instrumented — but the reciter
path now performs zero allocations, so PR B's row measures the *remaining* producer-path churn
(`OutputBuffer` prefill, `pull_frame` scratch), and its "term negligible" outcome got more
plausible again. No data-line change in `rules.rs`. No fmt exposure taken (sam-lite stays out of
`WORKSPACES`; the hand style continues).

**Follow-up opened by this PR's listening fixture (pre-existing, not a reciter defect).**
A word with no speakable content — a lone emoji, a lone curly quote, anything that recites to
only spaces — reaches `renderer::create_transitions`, whose `phonemes.len() - 1` underflows on
the empty phoneme list: debug panics with a subtract overflow, release would wrap into a
bounds-violating walk. **Verified identical on `main` before and after this refactor** (same
panic, same line — the renderer file is untouched by PR A′; the reciter feeds it the
space-only string both engines produce for such words). The sync corpus and every pinned
fixture simply never contained a bare-punctuation word, which is why no gate ever met it.
Owner: the producer path (the sync loop's over-ring refusal already skips words the ring
cannot take — a word with no phonemes is its sibling), or `create_transitions` early-returning
on `< 2` phonemes. Until fixed, the bench fixture rule "every whitespace token must contain a
letter" applies to any new listen text (the ingest ROM's emoji rides inside `“quoted🙂”` for
exactly this reason).

#### F0 leg 4 PR B as landed — the row reads cycles; the cycles say the lever is pinned content (2027-01-02)

**Landed** (`synth_probe.rs`, one cfg-gated clock pair in `backend_sam_incremental.rs`, two print
lines in the probe section — **zero production change**; the streaming/sync/walk paths are
untouched outside `synth-probe` gates):

- The row is the amendment's shape: `note_build_c(total, prefill)` — the whole
  `SamIncrementalRenderer::new` factory call and its `OutputBuffer::new(16384)` sub-window (agb
  allocation + the `vec![128; capacity + SLACK]` fill) — as sum **and min/max**, printed as two
  `ALLOC` lines: counters + `rest` (build − front-end spans − prefill, the assembly share by named
  subtraction), then amortized c/output-sample beside RATES/CORE with the worst build in DMA
  periods. Two clock reads **per construction**; the probe's own reads ledger repriced 3 → 5 per
  build so the instrument still prices itself. Scope limit as amended: agb's `#[global_allocator]`
  is crate-internal and not wrappable from the bench — this is the known-sites instrument,
  declared as such; the previous chunk's ~20.5 KiB **free** lands inside a pull window and is
  therefore not priced by this row (recorded, not claimed away).
- `rest` doubles as the row's own **nesting-consistency leg**: 10,780 c against a 23.7 M-cycle
  window on the corpus arm — mis-nested windows would saturate it to 0 or inflate it. On host,
  `now()` reads 0 and the extremes stay un-entered: the ALLOC terms read *unmeasured*, never a
  fabricated zero-cost (the fold suite passes on host with every ALLOC term at its floor).

**Measured** — corpus arm of record (deterministic: every figure reproduced bit-identically by a
second run), 70 builds over 2,029,097 output samples:

| row | value | reading |
|---|---:|---|
| build sum / min / max | 23,682,610 / 121,785 / 557,653 c | the front end dominates the build (21.27 M of 23.68 M — already booked) |
| prefill sum / min / max | 2,406,125 / 34,256 / 34,933 c | uniform per build — a fixed 20,496-B fill + allocation |
| **rest** | **10,780 c total** | allocator bookkeeping outside the fill: **≈ 0.0 c/sample**, invisible at this resolution |
| amortized | build ≈ 11.6, **prefill ≈ 1.1**, rest ≈ 0.0 c/sample | prefill is **0.14 % of the 761-c clock** (hello arm: 3.9 — one build over 8,646 samples) |
| worst build event | 557,653 c = **1.4 periods** | the first-build class (cold carve + first chunk's front end) — joins the F3b sizing facts beside the wrapper tail and the boot prefill |
| worst prefill alone | 34,933 c = **9.0 % of a period** | the chunk-boundary burst this row exists to see; counted, not optimized |

(The probe's synth-span row reads 679.8 c/sample on this tree against PR A′'s recorded 682.9 —
the reads-ledger reprice plus layout jitter; per rule 8 neither is quotable product arithmetic,
F6's quiet-build re-measure is.)

**The prefill falsification — the plan's open question, answered red-handed.** Run independently
of whether the row fired, as the amendment requires: `vec![128; …]` → `vec![0xA5; …]` (scratch,
restored with `cp` per PR A's process rule — never with git):

| witness | result |
|---|---|
| fold pins (`tts_fifo_fold_host`) | hello + sentence **FAILED** — the sync canon's byte stream moves |
| incremental parity pins | hello + sentence + corpus **FAILED** — the pinned canon consumes the prefill value on **both** paths |
| sam-lite host (16 lib + 12 integration) | **green** — no test asserted the fill (the 128 mention is a harvest doc line; the harvest runs on its own `0xEE` sentinel) |

Mechanism read on the mutated tree: the batch path's leading-silence trim (`renderer/mod.rs`,
"find first non-128 byte") **reads the prefill** — silence detection and buffer fill are the same
value, and the pinned canon depends on that identity. **Verdict: the 128 fill is load-bearing
content, not merely cost.**

**Consequence — commit 2 fires on neither ground, by name.** (i) The row amortizes the removable
work to ≈ 1.1 c/sample with `rest` ≈ 0: the lever is a 34-kcycle fill per chunk boundary, worst 9 %
of one period. (ii) The fill is pinned semantics, so the only content-preserving variant is a
buffer that still gets re-filled with 128 per construction — a reuse that would save only the
alloc/free bookkeeping this row measures at ≈ 0. The `pull_frame` shim stays retired-or-not by its
own row: it is off this walk by construction (the ROM hot loop and the probe drive
`pull_frame_fifo`; only the boot scaffold drives the shim), and leg 5's cost-note stands. **This is
the planned "instrument plus term-negligible" landing**, with the finding the word "negligible"
would otherwise have hidden — and a named input to **F5**: the trim-parity question now has a
pinned consumer of the trim/fill identity, so it is a semantics decision, not a benign omission.

**Falsified.** The mutation above is the row's falsification class — a prefill change reddens the
content pins *while the row stands up as the instrument that can name where the cycles went*. The
row's own floor legs: the host zero-reads (above), and the `rest` nesting identity (corpus 10,780
c; hello 154). No placement, clock or seam number moved; sam-lite is untouched by the landed diff
(the mutation was scratch, restored, `git diff` verified clean against the instrument commit).

**Gates on this tree.** `make tts-probe` both arms `PASS` (corpus drift 0.34 %, ≥ 90 % rule holds,
both `ALLOC` lines print; figures bit-identical across runs); `make tts-test TTS_BACKEND=sam`
**120/0** across the roll-up (lib 61, parity 4, hash pins 5, fold 6, phoneme pins 6, streaming
contracts 11, synthesis 10, witness 17); `make tts-fold-test` 6/6 after restore; `make tts-bench
TTS_BACKEND=sam` pin `0x405c91519386e5ab`, fold `0x6be2d6f4ff1cb451 MATCH`, `PASS`; streaming arm
red on `underflows0` **alone** (`underflows=8`, F1's counted regime — the gate turns green only
after F3b); `make check` clean.

**What this PR is not.** No production-path change (every landed line is `synth-probe`-gated);
no buffer reuse, no `MaybeUninit`, no allocator hook (the scope limit is stated in the amendment,
not worked around); no pin moved; no F3b number touched. With PR B, **F0's named-lever menu is
exhausted**: `mix` at its arithmetic floor, the mixer window store-bound, the reciter at 2.3,
allocation churn measured and then pinned-as-content. The ≤ ~600 bar was not reached at `SamClock`
and the ≥ ~700 branch did not fire either — the ~680 reading sits in the band, and per the ruling
**F3b's zero-underflow evidence adjudicates it**: keep `SamClock` or elect leg 0's named fallback,
declared before F6's measurement, never after.

#### F4-scout as landed — the streaming drive FREEZES at sample 1,158; the wrapper's drain-shift is the defect (2027-01-02)

Built while re-running the Listening Matrix at `8ebcc1f`, to answer "given F0's margin, why is
streaming still unintelligible?". Two instruments, both following the `tts-fallback-preview`
discipline (**listening material and a report — no pin moved, nothing witnessed**):

- `make tts-delivered-preview [TTS_DELIVERED_TEXT=…] [TTS_DELIVERED_CORPUS=1] [TTS_DELIVERED_DIPS=n]`
  — host bin (`tts-delivered-preview`, feature `delivered-preview`) that drives the **real**
  `GenericTtsBackend<SamIncrementalRenderer>` exactly as the ROM's overlap loop does
  (`pull_frame_fifo`, break on `is_finished`), writes `canon.wav` (batch `speak()` through the
  pinned `fifo_byte`), `streamed.wav` (the driven bytes — what the ROM plays **between** its dips,
  because the F1 laws prove the seam delivers those bytes in order and the feeder only *inserts*
  zero periods), and `streamed-dips-N.wav` (N evenly spaced zero periods — a **reconstruction** of
  the ROM's underflow count, positions are not recorded), plus a byte-gap report
  (`src/stream_preview.rs`, 9 unit legs).
- A throwaway layer bisection (scratch test, run then deleted per the rules): raw wrapper vs
  engine-direct vs full backend, each measured against canon.

**Measured (both fixtures, deterministic):**

| fixture | canon | driven | driven == ROM `ring_pushed`? | aligned common prefix | stuck tail | short by |
|---|---:|---:|---|---:|---:|---:|
| hello | 9,242 | 8,646 | **yes — 8,646 exactly** | **1,158 samples** | **7,494 bytes of FIFO `0xD0`** | 599 |
| smoke | 50,136 | 46,903 | **yes — 46,903 exactly** | **1,158 samples** | the rest of the stream | 3,236 |

(3 bytes of leading silence on the driven side — the F5 untrimmed lead, now with a number.
`renderer-synthesized` equals the driven length: the stuck bytes are counted as produced.)

**The freeze is content, and it is inside the bench wrapper.** Bisection: sam-lite
`IncrementalSamRenderer` direct (16 KiB buffer, full-drain) emits canon + the 3-byte lead and
**never sticks**; `SamIncrementalRenderer::render_next_bytes` **alone**, driven at `out.len()` 64
(the `DEFAULT_FRAME_SIZE` `GenericTtsBackend` uses) and at 512 (the ROM's `PULL_BATCH`), reproduces
the freeze at the **same 1,152nd FIFO byte** (1,149 payload + lead); the full backend is
byte-identical to the wrapper. So `GenericTtsBackend` and `ByteRing` are exonerated, and the
mechanism lives in **`drain_ready`** — the per-call `copy_within` residue shift plus
`set_written_samples(available − to_copy)` whole-sample truncation of sam-lite's carried
`(samples, rem)` write cursor (F0 leg 3's sync'd setter — the words "drain-shift truncation" in
its own doc comment name the suspect: sub-sample carry destroyed at every partial drain, the
renderer's write-ahead visible-span stores then smearing one value forward). Its `(n, shifted)`
returns are unused in both callers — compiler-warned on `main`.

**Listener verdict (2027-01-02), on the matrix and the preview WAVs.** Verbatim, then what each
finding establishes:

- The matrix sounds **identical to previous findings**: sync fine, streamed not intelligible.
  The instrument landed without disturbing the baseline.
- *"the streamed-dips\* wav files sound identical to the streamed output ROMs today"* —
  **the host preview stands in for the ROM's audio by ear.** Honest caveat keeping that claim
  narrow: past sample 1,158 the content is a constant byte, so dip *positions* are masked there;
  the match establishes the gap/popping cadence and overall character, not per-period positions.
  The preview is therefore a legitimate emulator-free stand-in for iteration, and the fix PR's
  acceptance-listen is one `--dips` invocation away on the fixed drive.
- *"the canonical wav files sound correct for what the sync output sounds like today, and correct
  in general"* — the canon control is ear-verified against the listener-verified sync baseline.
- *"the streamed.wav files are better than the dips, without popping gaps"* — the dip cost is
  audible **and separable** from the content damage.
- *"the **voiced** outputs seem to be missing altogether in the streamed.wav files in general,
  meaning the noise outputs seem to be timed correctly but not the voiced parts. for example,
  'Hello' just sounds like 'H ... p' with small pop at the end and a small gap of silence in the
  middle. So these dips are part of the problem but not the whole issue."*

**The ear's finding localizes the freeze to the voiced path.** What is audible of "Hello" is
exactly what the byte diff says exists: the unvoiced HH onset — the canon-exact first ~1,158
samples (≈52 ms). The stuck byte `0xD0` is a **DC step**: it plays as a pop, then near-silence
(the speaker moves and holds) — the "small gap of silence in the middle" — and the truncated end
of the run is the second pop. "H … p" is the measured stream, heard. Canon's waveform turns into
its first voiced pulse right where the drive goes DC. Both fixtures share their first word, so
their identical freeze point is **one** observation, not two — but it is the right one: it lands
at the voiced onset, and the unvoiced pages' fixed-step writes are exactly the writes that would
tolerate the drain-shift, while the voiced mixer's overlapping five-byte windows (`ary`'s carry
through `TIMETABLE_QR`, the write-ahead spans leg 3's harvest pinned as entry-`rem`-dependent)
are exactly the writes that would not. It also exonerates the frame timing itself: the noise
segments are *timed* correctly on the drive's own clock. **Stated, not chosen** — the fix PR must
name its mechanism with its own A/B before claiming any of this.

**Why every gate is green anyway (R0's lesson, one layer down).** `native_bytes_are_the_legacy_
stream_fifo_encoded` drives the wrapper against **itself** (i16 shape vs byte shape, both through
the same corrupt `drain_ready`) — it agrees with itself, on both halves of a corrupted stream, for
23 k samples. The fold pins are the **sync** path (per-word `speak()`), the parity pins are
**engine-direct** (absolute-position writes, never shifted). Nothing in the tree ever compared the
wrapper's shifted-buffer output to canon, so the ROM could play 86 % stuck-byte DC with 120/0
green. The delivered-preview gap report is the leg that finally crosses the streams — and it goes
**red on today's `main`**, exactly the falsification-before-fix shape.

**Consequences for the ladder (order changes):**

1. **A fix PR for the wrapper drain-shift lands BEFORE F3b tunes any dip number** — sizing pacing
   against a stream that is 86 % stuck byte tunes nothing. Its red test is this report: a wrapper
   driven at 64/512 must equal the engine-direct stream byte-for-byte (host, no emulator), plus the
   delivered-preview gap flipping to PURE TAIL DROP (the honest residual: the 3-byte F5 lead and
   whatever tail the drive still loses). The fix likely retires `drain_ready`'s shift in favor of
   the engine's own full-drain shape, or makes the truncation carry-safe — the PR decides. The
   listener's voiced finding adds a second leg the byte diff alone would not name: past the freeze
   onset the driven stream must **not** be a constant byte (a voiced-content assertion, red
   against today's wrapper) — the fix's proof is the ear's defect, not merely a byte drift.
2. **The dips are real but secondary.** HEAD ledger (matrix ROMs, runner stopped at verdict):
   hello `underflows=8 served=24 ring_pushed=8646 max_feed_ready=821/16384`; smoke
   `underflows=39 served=130 ring_pushed=46903 max_feed_ready=1072`. The ring never reaches 7 %
   full — the dip story is thin cushion + bursts, and the delivered-timeline maths (hello:
   24 periods played, 16.9 of audio → **33 % of the timeline is zero periods**; smoke 30 %).
   The reconstruction WAVs let the ear weigh that directly against the fixed drive.
3. **A pacing fact for F3b, from the same ledger** (recorded here, changed by nobody): wall c/sample
   implied by `pushed ÷ (served × period_cycles)` is **1,081–1,082 on both fixtures**, against the
   683 c/sample synth span — ~400 c/sample of producer idle is wall-vblank waiting
   (the overlap loop's unconditional `gfx.frame().commit()` per ~512-sample pull, while the feeder
   lives in the Timer1 ISR and needs no cooperation). Today's dips are therefore *pacing shape +
   bursts + the content bug*, not the average RTF the judgment band discusses.
4. **Matrix rebuilt at `8ebcc1f`** (`tts-listen-sam-{hello,smoke}.gba`,
   `tts-listen-sam-streaming-{hello,smoke}.gba`, re-derivable per the #387 rule; the sync pair
   carries its injected fold witness — hello the pinned `0x6be2d6f4ff1cb451`, smoke
   `0x1f3168268ccc19b8`, recorded here, unpinned). Sync remains the listener-verified baseline;
   the streaming pair now has a mechanism to be unintelligible by, so C3's ear still owns nothing
   until item 1 lands.

**Motivation — why both fixes get done, and in this order.** The listener's pass is the empirical
statement of it (the no-dip stream is *still* unintelligible, and the dips are separately heard as
the popping gaps):

- **Voicing (the freeze) first.** Without voiced content the stream is not speech: criteria 6
  (byte-exact), 1 (no glitches), 2 (concurrent speech), 5 (no gaps) and 8 (the ear) are not merely
  failing — they are **unmeasurable**, because every ledger and fold in the tree counts bytes and
  passes on an 86 %-DC waveform. That is what `main` demonstrates: `tts-test` 120/0 across the
  roll-up while the ROM buzzes — a gate set that grades bookkeeping while the waveform rots. Every number
  F3b would tune (dip counts, priming, ring occupancy, the band adjudication) and every F6 figure
  is measured against the wrong waveform until this closes, so no seam tuning is valid work before
  it. The fix is cheap to prove and already has its red: wrapper ≡ engine-direct byte-for-byte,
  plus the voiced-content leg, both host-only, no emulator.
- **The dips second, not optionally.** Criterion 5 ("Ring buffer never starves during normal
  operation", "no unnatural pauses") and the F1 acceptance ruling (`underflows == 0`, user
  2027-01-01, zero not a bound) are the contract; the listener has now heard the breach — the
  dips are the popping gaps, ~33 % (hello) / ~30 % (smoke) of the played timeline is inserted
  silence. "Getting rid of the dips" is a scheduled item, not a hope, because the first lever is
  already priced on the record (item 3: ~400 c/sample of vblank-wait pacing tax, a ring that never
  reaches 7 % full): pace by ring fill instead of the unconditional per-pull `gfx.frame().commit()`
  (the feeder is an ISR and needs no cooperation), and prime deep enough to cover the named
  build/prefill bursts. Even at a frozen stream those numbers are honest ledger facts, and after
  the fix they become actionable.
- **Why the order.** Dips cannot be sized against frozen audio — the dip dynamics under real
  voiced content may differ in shape (bursts land differently when the producer is doing real
  voiced work), while the freeze fix's post-fix re-measure is exactly F3b's input. After the fix,
  `streamed.wav` (dip-free) vs `streamed-dips-N.wav` becomes the acceptance-listen pair for the
  dip work at canon quality — the same two artifacts the listener just compared, with the content
  bug gone.

**What this is not:** no production code changed (the scout is a host feature + host bin);
no pin moved or added (a wrapper≡canon pin lands with the fix PR, recorded from the fixed tree);
no seam number touched; `tts-delivered-preview` is explicitly F4's *scout* — F4 still owes its
concurrent whole-text witness over the byte path and its recorded pins, and this section's
wrapper-freeze leg becomes one of its terms.

  - ~~**F1 — ROM-side verdict honesty.**~~ ✅ **LANDED 2027-01-01 — see "F1 as landed" below.**
    Fold every streaming assertion into the run's PASS/FAIL:
    a sample ledger (`pulled == pushed == consumed + tail`), `dropped == 0`, `underflows` bounded,
    drain completeness. A failing leg must set `COLOR_FAIL` and suppress the `PASS` line the harness
    greps (`^[tts-bench] PASS`). Before this PR the streaming section printed
    `PASS — backend=sam-streaming` unconditionally; #369 demonstrated the consequence — its own
    findings said Test 3 FAIL while the log said PASS and the Make target went green.

#### F4 fix as landed — the drain-shift is retired; the wrapper carries bytes through `drain` (2027-01-02)

**The fix** (branch `fix/tts-drain-ready-freeze`, red-first): `SamIncrementalRenderer` no longer
mutates sam-lite's `OutputBuffer` write head mid-stream. `drain_ready` now refills a wrapper-owned
carry (`pending`/`pending_at`) only through the engine's sanctioned `OutputBuffer::drain()` (the
whole triple reset the drain-and-retry contract prescribes), and `is_finished()` is honest for the
backend above it: **engine finished AND carry spent** — which is the tail fix; `generic_backend`
nulls only an exhausted renderer, and nothing above it changed. `reset()` clears the carry too
(latent recorded, not fixed: `set_written_samples(0)` leaves `old_timetable_index` stale where
`drain()` zeroes it — `reset` is off the streaming path). sam-lite carries a doc-comment edit only;
the sync fold pins are untouched.

**Red-first, byte for byte (the new `tests/tts_wrapper_canon_host.rs`, the one new artifact — the
wrapper≡canon leg of record, driven at 64 and 512 against engine-direct canon):** against pre-fix
`main`, both fixtures diverged at FIFO byte **1,161** (= 1,158 payload + the 3-byte F5 lead — the
scout's aligned-prefix number exactly), the wrapper stuck at **7,494 × 0xD0** from offset 1,152
(hello; 24,198 for smoke) with driven lengths **8,646 / 46,903** — the scout's `ring_pushed` values,
reproduced in a host test with no emulator. Both pull sizes, same byte: the freeze never depended
on the pull size.

**Named mechanism, from its own A/B (scratch, reverted).** Instrumenting the pre-fix loop:
the **first** partial drain of "Hello" already truncates a live `rem = 14` (available 1,157 at
stream byte 0) — the unvoiced pages tolerate the re-anchor, the voiced `ary` write-ahead does not,
and the stall opens at 1,152. Discriminator: keep the `copy_within` shift, **preserve `rem`**
across it — the drive reaches the full **9,245** bytes (canon + lead) and the 7,494-byte run
collapses to 28. So **truncation of the sub-sample carry alone** (the setter's forced `rem = 0`, a
rewind of the head by `rem/50` samples into bytes the write-ahead windows then re-lay over) is the
named cause; whole-sample re-anchoring with the phase intact does not stall. Caveat recorded
honestly: shift-with-preserved-rem is **not lossless** either (residual 28-byte run at the onset —
canon's longest is 16), so only the carry-buffer shape is byte-exact, which is what landed.

**Post-fix gap numbers (`make tts-delivered-preview`).** hello: `driven 9245` = canon `9242` + the
3-byte F5 lead; `common prefix=9242 tail missing=0 interior mismatches=0` —
**`verdict: PURE TAIL DROP` with 0 samples lost**; the −599 tail is gone. smoke: driven **49,475
≡ engine-direct per-chunk canon byte-for-byte** (leg A, both pulls) — zero loss against the
concurrent canon; the preview still prints `INTERIOR DIVERGENCE` past 15,871 against its **batch
`speak()`** control, which is the instrument's own named chunk-seam prosody difference (chunked
drive vs one whole-sentence render), not a loss site — it predates the freeze and the freeze had
been masking it. The F5 3-byte lead stands as the only remaining named gap; trimming it is F5's,
not this PR's. Persisted listening set: `examples/tts_bench/target/delivered-preview/` —
`canon-hello/streamed-hello/streamed-hello-dips-8/streamed-dips-39` (+ the smoke pair under the
plain names).

**Gates.** The four new legs green; `make tts-test TTS_BACKEND=sam` **124/0** (was 120/0; +4 is
this file); `make tts-fold-test` 6/6 (hello pin `0x6be2d6f4ff1cb451` untouched); `make
tts-test-streaming` 11/11; `make check` clean; `make tts-probe-rom` builds — the synth-probe arm
still binds `(n, shifted)`, whose meaning is now "residue in the wrapper's carry" (diagnostic
prints, never pins). The driven folds recorded from the fixed tree: hello `0xff3e513d998587cf`,
smoke `0xdae50b83c04cb055` (recorded facts, not pins — the equivalence leg is the witness).

**Expected drift (record, do not retune):** the fix changes the producer's rhythm (whole-buffer
fills replace one-unit fills), and the stream it produces is real voiced audio for the first time.
The matrix ledger numbers — hello `underflows=8`, smoke `underflows=39`, `ring_pushed` counts, and
the F3b sizing inputs derived from them — are pre-fix facts and **must be re-measured on the fixed
drive before F3b tunes against them**. The streaming gate's ruled-red `underflows0=[FAIL]` term
stays red until F3b buys the dips out; this PR changes no seam, pacing, priming or clock number.

**ROM re-measurement — Milestone A close (2027-01-02, branch `fix/tts-rom-tail-loss`).** The
re-measurement above, and with it the ROM-side tail-loss close that Milestone A was opened for.
**The scout's `ring_pushed=8646` red is pre-fix by name and does not reproduce on the fixed ROM:**
a stale pre-fix `tts-bench.gba` (mtime 2027-01-02 03:34, before the fix's 05:41 commit) run on the
same runner reproduces the planned red exactly (`8646 samples in 35 pulls (1 zero), stopped on:
finished`; `ring_pushed=8646 … underflows=8 served=24`), while a fresh
`make tts-bench TTS_BACKEND=sam-streaming TTS_SAM_TEXT=Hello` ROM reads `9245 samples in 38 pulls
(1 zero)` and a drain ledger `produced=8733 pushed=8733 dropped=0 ring_pushed=9245 consumed=9245
ready=0 underflows=7 served=25 ended=tail drained=yes` — the full driven total (canon 9,242 + the
3-byte F5 lead), the −599 tail gone, every `terms:` law green except the ruled-red `underflows0`
F3b owns; identical across three runner invocations, and a cold rebuild
(`rm -rf target/thumbv4t-gba/release`) produced a byte-identical ROM (`sha256 328b5002…`). The
ROM production-side discriminators the milestone planned (head trace, allocator-churn A/B) were
therefore never needed: the loss was the drain-shift carry truncation named above, not an
overshoot or a heap victim. Smoke streaming on this tree: `produced=48963 pushed=48963
dropped=0 ring_pushed=49475 consumed=49475 underflows=61 served=157` — the ROM delivers the
engine-direct per-chunk canon length the equivalence leg records for smoke; the first walk's
`16384 … stopped on: ring full` row is that walk's own consumerless ring ceiling, not a loss.
**Fresh F3b inputs replacing the pre-fix matrix rows: hello `underflows=7 served=25`, smoke
`underflows=61 served=157`.** The sync arm is unchanged: `TTS_BACKEND=sam` PASSes with `9242
samples, hash=0x405c91519386e5ab` and fold `0x6be2d6f4ff1cb451 MATCH`. Host gates re-ran green on
this check: fold 6/6, `tts-test TTS_BACKEND=sam` 124/0, streaming 11/0, `tts_wrapper_canon_host`
4/4, `make check` clean, and the preview `driven 9245 … tail missing=0` verdict **PURE TAIL DROP
with 0 samples lost**. The remaining named streaming gaps are exactly the ruled-red dips (F3b)
and the 3-byte F5 lead (F5); no ROM-side tail loss remains on either fixture, and this milestone
required no code change.

#### F4 as landed — the concurrent canon becomes a witness (2027-01-02)

**Landed** (five artifacts, one identity):

1. **The witness** — `src/stream_witness.rs`: `stream_fold(text)` drives the
   real `GenericTtsBackend<SamIncrementalRenderer>` (the ROM's construction:
   8,192-B internal ring, bake-time-voice factory, whole text fed at once, the
   splitting is `feed`'s) through `pull_frame_fifo` at the ROM's 512-B cadence
   and absorbs every handed-over byte into one streaming `Fnv1a64`. No word
   split, no period padding, no over-ring refusal — that is the sync canon and
   this is not it (a pin-suite leg asserts the two differ on every fixture
   they should, so a crossed wiring can never read MATCH). Host-only module
   like `fifo_witness`; built under plain `backend-sam` so the per-push gate
   collects it.
2. **The bin** — `tts-fifo-witness --stream [--corpus|text]`: the one-call
   shim for the streaming canon, same stdout contract (one hex line).
3. **The injection** — Makefile `TTS_HAS_STREAM` (true exactly for
   streaming-arm ROM builds, false for `TTS_PROBE=1`, where the streaming
   section is compiled out): run the witness for the ROM's own fixture, inject
   `TTS_EXPECT_STREAM_FOLD`; `build.rs` gains the matching
   `rerun-if-env-changed` (the R0.4 staleness rule, third term).
4. **The ROM leg** — the streaming section folds the bytes its ring
   **accepted**, at both push sites (the F3b prime loop and the paced bridge;
   a `Dropped` batch is not folded and is already a `dropped0` FAIL), and
   compares after the `terms:` line: `fold pushed=… expected=… MATCH|MISMATCH`,
   mismatch sets the reason and reddens the verdict. A build without the
   injection prints the fold and says so, like the sync arm.
5. **The pins** — `tests/tts_stream_fold_host.rs` (7 legs, joined
   `tts-fold-test`, so per-push CI): streaming canon recorded from the fixed
   tree, the fold's **pull-cadence invariance** (64 vs 512 — the property that
   lets the host fold equal the ROM's, whose pushes interleave with a live
   consumer), the sync-canon anti-leg with its tripwire, the hello length
   (9,245 = the batch pin's 9,242 + the named 3-byte F5 lead), and the empty
   stream (offset basis, 0 bytes).

| fixture | streaming fold | bytes | cross-witness at recording |
|---|---|---:|---|
| "Hello" | `0xff3e513d998587cf` | 9,245 | = the F4-fix row's recorded driven fold; = the fresh ROM's `9245 samples in 38 pulls` |
| "Call me Ishmael." | `0x3c6982d533053dc6` | 24,961 | — (the pre-fix 23,272 is dead: it died in the freeze) |
| smoke ("Hello, world! This is a test.") | `0xdae50b83c04cb055` | 49,475 | = the F4-fix row's recorded fold and the Milestone-A `ring_pushed` |
| corpus (2 paragraphs, full concurrent scale) | `0x0a8c4f9497f904f6` | 2,173,842 | ≈ 98.6 s, **all 19 over-ring tokens included** — the F6 audible requirement, witnessed as content already |

The hello/smoke folds being *the same values* the F4 fix recorded as "facts,
not pins" is the witness agreeing with the fixed drive by fold, not by
argument; this PR turns them into pins.

**Measured on target (this tree, runner stopped at verdict).**

| ROM | push-site split | fold leg | terms | verdict |
|---|---|---|---|---|
| streaming hello | 9,245 prime-site, 0 bridge | `MATCH 0xff3e513d998587cf` | 7/7, `underflows=0` | `PASS` |
| streaming smoke | 12,288 prime + 37,187 paced bridge | `MATCH 0xdae50b83c04cb055` | 7/7, `underflows=0` | `PASS` |
| streaming **corpus** | 12,288 prime + 2,161,554 paced bridge, ring fully saturated (`max_feed_ready=16384/16384`) | `MATCH 0x0a8c4f9497f904f6`, `ring_pushed=2173842` (≡ the host witness byte for byte) | 7/7, `underflows=0 served=4245` | `PASS` in ~9 s headless |

Both fold sites are therefore witnessed by the gate pair: hello exercises the
prime-site shape (whole-utterance prime, zero bridge pulls), smoke and the
corpus the paced bridge under a live consumer. The corpus ROM is the first
artifact anywhere to fold the *full* two-paragraph concurrent stream — sync
could only ever fold its 247-word refused-not subset.

**Falsified** (scratch, restored with `cp`, per the PR-A process rule):

| mutant | injected | result |
|---|---|---|
| M1 | prime-site fold drops the last byte of each accepted pull (the *ledger* untouched — the ring still took everything) | **all seven ledger terms stay `[PASS]`**, `fold … MISMATCH`, `FAIL — …: stream fold mismatch` — the fold catches exactly what the bookkeeping structurally cannot see |
| M2 | witness factory drifts (speed 64 → 80) | host pins **4/7 red** (the three canon pins + corpus); cadence and anti-legs stay green by design — they witness properties, not content |

A process falsification fired on the way and is kept because it is the third
instance of the same lesson: the first M2 attempt sed'd for a source shape
rustfmt had already re-wrapped — the mutation **never applied** and the suite
"passed" against its own unmutated subject. Caught by re-grepping for the
mutation instead of believing the run. Rule restated: *prove the mutant is in
the file before believing the mutant's verdict.*

**The no-hand-rolled-conversion term** (F4's first sentence): audited — the
only i16↔u8 expressions in the crate are the `backend_sam_incremental` leg
that *pins* the native `x ^ 0x80` byte against the legacy `fifo_byte`
composite, and the host `clock_fallback` experiment; the bridge converts
nothing (byte-native since F0 leg 5).

**What F4 is not:** the 3-byte F5 lead is inside the pinned canon — the F5 PR
moves these pins **with** the trim decision in the same PR (no silent
re-baseline, the leg that says so is `hello_stream_fold_is_the_pinned_canon`);
the smoke fixture still diverges from a single whole-text batch `speak()` at
chunk seams (named prosody fact — the concurrent canon is the per-chunk
engine-direct stream, byte-for-byte via `tts_wrapper_canon_host`, which F4
now also folds); the RTF of record is still F6's; and the ear still owns
intelligibility at C3 — a MATCH fold over a frozen waveform was exactly what
the pre-scout suite could do, which is why the fold ships beside the
cadence-invariance and constant-run legs, not instead of them. Remaining
ladder: **F5** (trim parity), **F6** (quiet-build RTF; the corpus ROM leg is
now fold-witnessed and dip-free, so F6 measures, it does not discover),
**C3** (the listener, mGBA + cart, criteria 1/2/5/7/8/9/10), **C4**
(suspend/resume), plus the deferred mono-by-construction ruling and the two
named input-shape defects (bare-punctuation word, boot-cliff naming).

**Gates on this tree.** `make tts-fold-test` green with the new suite
(hello+sentence+corpus pins, 0.17 s corpus leg host-side — the per-push bar
is unmoved); `make tts-test TTS_BACKEND=sam` **131/0** (was 124/0, +7); the
three streaming ROMs above `PASS`; sync control ROM `MATCH 0x6be2d6f4ff1cb451`
`PASS` (untouched); `make tts-test-streaming` 11/0; `make tts-probe` hello arm
`PASS` (synth 680 ‰, figures unmoved); `tts-probe-rom` builds on the probe
arm (no injection — the streaming section is compiled out there);
`make check` clean (the new files are rustfmt'd; the crate's fmt script ran
in write mode and the only reflows are in the two new files).

#### F3b as landed — the producer is paced by synthesis; the ring primes to a 3/4 cushion (2027-01-02)

**The cause was the commit cadence, not the engine.** The streaming producer loop ended every
pull with an unconditional `gfx.frame().commit()` (`main.rs`:1707 on `e375fab`), and agb 0.25.0's
`commit` ends in `wait_for_vblank` (`agb-0.25.0/src/display/mod.rs:314-317`) — so the loop's
throughput was one pull per video frame: **256 B × 60 Hz = 15.3 KB/s against the DMA's 22.05 KB/s
drain**, a 30 % structural deficit while RTF 0.50–0.72 left the CPU 28–50 % idle. The pull's
256-B size is `generic_backend::pull_bytes`' own early stop (`total_rendered >= out.len()/2`).
The ring therefore oscillated 0↔256 B (measured `max_feed_ready` 768/917) and every Timer1 IRQ
finding less than a chunk zero-filled and counted. Compounding it, the prime loop primed exactly
one CHUNK (`main.rs`:1582) and `prime()` hands the DMA exactly that chunk (slot A), so the ring
stood at **0 B at arm** — even period 1 had no margin.

**The fix is two lines of shape, no engine, no seam, no pin.** **L1:** delete the unconditional
per-pull commit; the loop is synthesis-paced, and the yields that remain are where the contract
needs them — the `Some(0)` park, the seam's paced push on a full ring (one commit per yield), and
the drain loop. The feeder is the Timer1 ISR and needs no cooperation; the terminal commit loop at
the end of `main` keeps the screen live. **L2:** prime to `PRIME_TARGET = RING_SAMPLES * 3 / 4`
(= 12,288 B = 24 periods ≈ **0.56 s of drain** at 22,046 B/s), with `source.is_finished()` — which
`generic_backend` gates on a fully drained wrapper — breaking the loop so a short stream primes
whole. **K rationale:** 0.56 s of cushion is more than twice the longest production synthesis
burst measured pre-F3b (the per-chunk renderer restart, 4.02 Mc ≈ 0.24 s, smoke), and the
remaining quarter (4,096 B) keeps the priming loop inside the ring at its worst
(12,287 + 512 = 12,799 < 16,384) — the prime-refusal FAIL arm stays a broken-ring witness, never
a steady state. A stream shorter than K (hello, 9,245 B) primes **whole** and arms only once
synthesis has finished: its counted window is empty by construction.

**Ledgers red → green (both fixtures, this tree).** hello: `underflows=7 served=25
max_feed_ready=768` → **`underflows=0 served=18`**, 0 samples pushed in 0 producer pulls (all
9,245 B primed pre-arm), `ended=tail drained=yes`, all seven terms `PASS`, exit 0.
`max_feed_ready=0` on the green run is shape, not regression: that counter is sampled only in the
producer loop, which now runs zero iterations — the drain ledger (`ring_pushed=9245
consumed=9245`) carries the bytes. smoke: `underflows=61 served=157 max_feed_ready=917` →
**`underflows=0 served=96`** (49,475 B = 96.6 periods; the 61 zero-fill padding periods are
exactly what vanished), `max_feed_ready=16,277/16,384`, `dropped=0`, all terms `PASS`, exit 0.
The cross-law is exact on both arms (12,288 + 37,187 = 49,475; 9,245 + 0 = 9,245). Falsifier
checked: `served` fell to the utterance's own period count on both fixtures — the zero is real,
not a ledger artifact. **L1-alone on hello already read `underflows=0 served=18 max_feed_ready=7,709`**
— the startup dips the plan predicted never appeared, because the synthesis-paced producer
(~46 KB/s) outruns the drain before the first IRQ; L2 is still what makes the margin structural
(a whole-utterance prime on short streams, 24 periods of cushion on long ones) rather than a race
renewed every period.

**Honesty of the zero.** `git diff examples/tts_bench/src/seam.rs` is empty at this commit: the
starve arm still zero-fills, re-arms and **counts** (`Starved && !producer_done`), and
starve-after-producer-done is the ruled legitimate chain end. `producer_done` is set only after
every byte this run will produce has been handed over (bridge law `pushed + dropped == produced`
with `dropped = 0`, cross-law exact). hello cannot mask a dip — there is no producer-live window
at all after arm. smoke keeps the counted window open across 37,187/49,475 = 75 % of the stream
after arming with 12,288 B, and its ring reaching 16,277/16,384 proves the paced-push
suspend/resume arm exercised with the give-up (`Dropped`) arm never firing.

**Doc correction (the seam file stays byte-identical by rule).** `seam.rs`:108's
"shortfall regime (hello 7, sentence 23)" was stale twice over: Milestone A re-measured the smoke
fixture at **61**, and F3b closes both to **0**. The correction lives here, not in the seam.
`probe.rs`:478's wrapper-ring comment now reads 8,192 **bytes** (it always was — `ByteRing` counts
bytes), and the verdict comment (`main.rs`, the ruled acceptance term) is past-tense with the
measured reds (7 / 61).

**Gates.** Both ROM fixtures exit 0 with `verdict PASS` shapes above; `make tts-fold-test` 6/0
(sync pins untouched — hello fold `0x6be2d6f4ff1cb451` green); `make tts-test TTS_BACKEND=sam`
**124/0**; `make tts-test-streaming` **11/0** including the loss leg
(`full_ring_dead_consumer_reports_loss_never_books_it`); `make check` clean; `make
tts-delivered-preview` unchanged: driven **9245**, `tail missing=0`, **PURE TAIL DROP**.
No fallback-ladder rung was needed (no residual dip on either fixture; no chunk-boundary
clustering observed). **Per the F0 leg-4 ruling this evidence adjudicates the clock band: zero
underflows at `SamClock` with RTF 0.50–0.72 leaves headroom in the product shape — `SamClock`
stands, the leg-0 fallback stays insurance.** Remaining named streaming gaps after F3b: the
3-byte F5 lead (F5's), and the listener's ear at C3 — this PR buys silence-free timing, not an
intelligibility verdict.

#### F1 as landed — 2027-01-01 (the ruled zero-underflow; the streaming gate lands red on `main`)

**The ruling (user, 2027-01-01, option (c) of three).** `underflows == 0` is an acceptance term,
not a bound: *"I am targeting the performance improvements and I am confident we should get to
zero underflows for these test cases. I am fine with these being red for the time being."* The
alternatives — print-only, or a provisional bound of ~64 — were rejected the same day: a term
outside the verdict is the unconditional PASS wearing a hat, and a bound would let a dipping run
read green when the whole thread exists to say it must not. **F3b owns re-ruling this constant,
by name.** Until then the streaming gate is red by ruling and by record, exactly as F2 landed its
red contract legs.

**The folded terms** (one `terms:` line, then one anchored verdict line): three laws — bridge
(`pushed + dropped == produced`), ring (`pushed == consumed + ready`), cross
(`primed + bridge.pushed == ring_pushed`, the two ledgers meeting at their push sites) — plus
`dropped == 0`, chain-ended (`finished`), drained-and-empty inside the 240-frame leash, and the
ruled `underflows == 0`. Every mid-run `sam-streaming: FAIL …` print folds through a `pass`
accumulator into the single verdict; feed failure and prime refusal now **emit** a verdict line
too — pre-F1 they fell through with none, and the harness paid its whole 300 s leash before
failing as "no verdict line".

**A real dishonesty closed on the way** (live in `main.rs` pre-PR): the "backend lost its native
byte path" arm printed a mid-run FAIL line that does **not** match `tts-run-verdict`'s anchored
regex, `break`-ed, and fell through the drain path to print `PASS`. M-D below witnesses that run
ending `FAIL — backend=sam-streaming: backend lost its native byte path`. The priming loop's
`let _ = push_bytes(...)` likewise became booked bytes, which is what makes the cross-law a fact.

**The red as landed** (`make tts-bench TTS_BACKEND=sam-streaming`): hello — six terms green,
`underflows0` busted (`underflows=7/8` across runs — a counted shortfall regime, not a constant);
sentence — `underflows=23`, its `drain:` row matching the F3a record exactly. Both fixtures are
red on `underflows0` **alone**. `ci-fast` is unaffected (no ROM legs; per-push `tts-fold-test`
6/6). What turns it green is F0's margin and F3b's sizing — and F1's promise is that no dipping
run reads PASS before then.

**Falsified, four ways** (scratch mutations, reverted; logs kept untracked at the repo root):

| mutant | injected | result |
|---|---|---|
| M-A | `producer_done` write deleted (the F3a-era never-ends class) | `ended=[FAIL] drained=[FAIL]` — ring holds 454 B after the leash, underflows climb to 181 — verdict FAIL |
| M-B | `bridge.dropped += 1` (re-seats the C2b booked-loss class) | `bridge=[FAIL] dropped0=[FAIL]`, all else green — verdict FAIL |
| M-C | `primed -= 512` (desyncs the two ledgers) | `cross=[FAIL]` alone — verdict FAIL |
| M-D | first overlap pull returns `None` | all seven terms green, yet `FAIL — … lost its native byte path` — **pre-F1 this run printed `PASS`** |

(A first M1 — shortening the drain leash to 0 — did **not** fire on hello: at RTF ≈ 1.44 the
consumer outruns the producer, so the ring is already empty at producer-done and `drained=yes`
is true. M-A is the honest falsification of the `ended`/`drained` terms — the states they name
reached through a real failure mode, not an injected constant.)

**Fidelity of what F1 must not change.** Sync arm untouched: pin `0x405c91519386e5ab`, fold
`0x6be2d6f4ff1cb451 MATCH`, `PASS — backend=sam`. The `drain:` witness line is printed unchanged
(it stays F3b's input). Host suites: `make tts-test TTS_BACKEND=sam` **114 passed / 0 failed**
(lib 61, parity 4, hash pins 5, fold 6, streaming contracts 11, synthesis 10, witness 17);
`tts-fold-test` 6/6; `make check` clean. The Makefile's Listening-Matrix expectations were
reworded in the same PR: `FAIL … underflows0=[FAIL]` on a streaming ROM is the ruled red, and
`underflows0=[PASS]` **before** F0 closes is now itself a regression signal — a lying ledger,
not an RTF win.

  - **F2 — Host ring-drain contract (`tests/tts_streaming_host.rs`).** ✅ **LANDED
    2026-12-31, red on `main` exactly as ordered — see "F2 as landed" below; F3a is the PR that
    turns the two red legs green.** The deterministic
    ring-drain test, kept from #369's concept but host-side, no emulator: drive the real `RingFeed`
    plus a modelled feeder (`take_chunk`, with the FINISHED-latch behavior spelled as a parameter)
    plus `GenericTtsBackend` over the corpus text. **Both seam directions are exercised on
    purpose**: starve the ring (pause the drain for a synthesis burst) *and* fill it (run the
    producer over a deliberately slowed drain). Assertions, all counter arithmetic over one
    deterministic run:
    - *starve legs* — a transient starve does not stop the consumer; the chain ends only on
      producer-done (`Tail`, then stop); `pushed == consumed` and `ready() == 0` when the run ends;
    - *full-ring legs (ruled 2026-12-31 — "we should unit test this thoroughly")* — a producer
      faster than playback never advances the ring past capacity and nothing is lost: every
      produced sample is offered exactly once (`produced == pushed` over the run); a suspension
      re-offers the **identical** batch — fold-equal streams with and without the suspension, so
      pacing cannot mutate or re-render content; the ring's `pushed` ledger is frozen while
      suspended (rejection writes nothing — `RingFeed`'s all-or-nothing rule is part of the
      contract, not an implementation detail);
    - *loss leg* — with a dead consumer (latch armed), the seam reports the loss by name and the
      ledger fails the run: `dropped > 0` is a FAIL path that exists and fires, never a silent
      advance of `total_pushed`.
    This test fails against today's code (the `Starved` latch; the spin-and-discard that counts
    what it dropped, `main.rs:1623–1648`) — write it red on `main`, F3a is the PR that turns it
    green.

  #### F2 as landed — 2026-12-31 (two legs red on `main` on purpose; F3a turns them green)

  The seam moved out of the ROM into `examples/tts_bench/src/seam.rs` — **placement, not repair**:
  the feeder's one-period decision (`feeder_period`, `Starved → finished` latch included) and the
  paced push (`push_batch_paced`, `SPIN_LIMIT = 100` and the `total_pushed += batch` booking that
  fires even when the push was skipped) live in production code now, the ROM stays the caller, and
  the only new plumbing is the critical-section accessor (`FeedAccess`) and the yield closure (the
  frame commit it always was). `FeederState::producer_done` is declared for F3a's stop condition;
  the ROM does not set it yet, so today's `take_chunk(…, false)` is byte-for-byte the
  pre-extraction call. Fidelity witnesses, all on this tree:

  - headless streaming ROM, pre- vs post-extraction: **identical** log lines — `complete — 8134
    samples pushed in 32 pulls, underflows=0`, `max_feed_ready=7110/16384`, `feeder served 3
    chunks`, `PASS` (the C2.5 #4 symptom itself survives the extraction, as it must);
  - sync arm headless: `first chunk 'Hello' (9242 samples, hash=0x405c91519386e5ab)`,
    `fold pushed=0x6be2d6f4ff1cb451 expected=… MATCH`, `PASS`;
  - `make tts-fold-test` (the per-push CI leg) green; `make tts-test` collects lib 56/0, parity 4,
    hash pins 5, fold 6 — the only reds anywhere are F2's two legs.

  The rig drives the real `RingFeed<16384>`, the real
  `GenericTtsBackend<SamIncrementalRenderer>` at the baked product voice, the pinned `fifo_byte`
  conversion, and a modelled period cadence — no threads, no wall clock, caps fail loudly. The
  content oracle is a fold of the **real** DMA-delivered bytes per `take_chunk` verdict (a starved
  slot's zeros were never pushed and are excluded), which must meet the fold of the renderer's
  stream. Leg status against today's seam:

  | leg | today | contract pinned / red mechanism |
  |---|---|---|
  | `happy_fill_then_drain` | green | ledger and delivered fold close; end on producer-done `Tail` — the rig-honesty witness |
  | `starved_drains_faster_than_fill` | **red** | starve ⇒ zero-fill, re-arm, count; today's latch strands 16,360 samples in the ring and ends the run at the first transient starve |
  | `full_fills_faster_than_drain` | green | full ring ⇒ suspend/resume; "rejection writes nothing" checked per batch at every yield; fold-equal re-offer — today's spin-already-retries happens to satisfy this, F3a must preserve it |
  | `full_ring_dead_consumer_reports_loss_never_books_it` | **red** | loss reported by name, never booked; today the ring holds 16,360 while the ledger books 23,272 — `pushed == produced` is the concealment |

  `make tts-test-streaming` (and `make tts-test`, which rolls up the same file) were red on
  `main` until F3a (a Makefile comment named them; neither is a per-push CI leg) — **F3a
  landed the same day and both files are green.** F3a's scope was fixed by these
  two reds: change `seam::feeder_period`'s starve arm and `seam::push_batch_paced`'s give-up and
  booking to the ruled contract, wire `producer_done` from the producer loop, and turn exactly
  these legs green; the two green legs stayed green — see "F3a as landed".
  - **F3a — The seam contract. Ruled 2026-12-31; world-independent; the PR that turns F2 green. LANDED 2026-12-31 — see "F3a as landed" below.**
    Split out of F3 because no part of this contract reads F0's answer — it is correct at 800
    c/sample on `SamClock`, at ~600 after the optimization legs, and at 800 on leg 0's fallback
    clock; what the world changes is only *how often each branch fires*, and that is F3b's
    business.
    1. **Empty ring, producer alive:** a starved chunk zero-fills the DMA slot, re-arms, and
       counts an underflow; the chain stops only on producer-done. Silence dips are survivable;
       the deadlock (today's `Starved → FINISHED` latch, `main.rs:313`) and stale-byte replay (the
       ring deliberately never zeroes bytes — the R0 right-channel class) are not. **Ruled:** this
       is a tolerated failure mode, never a tuned-for target — avoiding it entirely is F0's job
       ("ideally we would avoid this always, by tuning the synthesis"); making starves comfortable
       here is out of order.
    2. **Full ring: never discard synthesized content — suspend and resume the producer.**
       **Ruled:** the ideal steady state *is* a full ring; the producer pushes until it cannot,
       suspends, resumes when space frees. In the pull model suspension is structurally free
       (stop pulling; the incremental renderer's state is what is preserved), but the seam must
       enforce the semantics: the failed batch is re-offered unchanged, rejection writes nothing,
       and today's spin-then-discard (`main.rs:1623–1648`, which books `total_pushed += batch`
       even when the push was skipped) is **deleted, not tuned**. A batch that still cannot be
       offered after a bounded wait means a dead consumer: report the loss by name and fail the
       run — F1's ledger (`dropped == 0`, `pushed == consumed + tail`) is the verdict. Loss is a
       defect caught, never an escape hatch that keeps synthesis running into a dead end.
    3. **Pacing suspend is pulled forward from C4.** Producer-pacing suspend/resume (the seam's
       own stop-pulling under a full ring) is seam core from here, pinned byte-preserving by F2's
       legs. C4 keeps the listener-facing feature: suspending *playback* mid-word (criterion 3).
    4. Fixed-size staging only: no `Vec` allocation or O(n) memmove on the producer path.
    Falsification: F2 red on `main` lands before this PR; the ROM leg stays the timing witness —
    streaming hello/sentence must drain to producer-done with an honest `underflows=` count on one
    `drain:` line, whatever that count says about RTF.

#### F3a as landed — 2026-12-31 (the PR that turned F2's two reds green)

Exactly the scope the two reds fixed. The F2 extraction had made the seam
production code, so this is a production diff; the red baseline was witnessed
on `main` first (starve leg: 16,360 samples stranded, 400,498 dead periods;
loss leg: ring holds 16,360 while the ledger books 23,272).

**Seam (`src/seam.rs`):**

- `feeder_period`'s `Starved` arm split by `producer_done`. **Alive** → the
  zero-filled slot (the ring's pinned `take_chunk` rule) is handed over as
  `Rearm` and `underflows += 1` — silence, not stale bytes, and nothing is
  consumed so the ledger cannot drift. **Done** → latch the end, `Stop`.
  `Tail` latches the end and records `ended_on_tail` (new field, the `drain:`
  witness). `finished` is now reachable only on producer-done endings; the
  early return reports `Stop`, not the F2-era `Dead` — the variant stays so
  the starve leg keeps pinning `dead_periods == 0`, the latch era witnessed
  absent.
- `push_batch_paced`'s give-up books `dropped` only. The `ledger.pushed += n`
  after a skipped push (the C2b `total_pushed += batch`) is deleted, not
  tuned; `pushed + dropped == produced` is the loss leg's ledger law. The
  re-offer stays the identical batch and rejection still writes nothing (the
  two must-stay-green greens prove it survived). `SPIN_LIMIT` unchanged —
  F3b's number, not this PR's.

**ROM (`main.rs`) — `producer_done` wired in all three producer loops**, because
the one `feeder` ISR is shared: the scaffold walk sets it **before arming**
(its feed completes first — the drained-ring stop its comment always
documented is now spelled, and an un-wired walk would re-arm silence forever);
the **sync arm sets it per word** after the push — this matters: R0's baseline
waits on the session's `finished`, and with padded whole-period words the
producer-done starved end is exactly the stop the baseline recorded, no
mid-word latch and no zero slot handed over; the streaming loop sets it after
the last paced push. The ISR flips the ping-pong only for periods that hand a
slot over. The streaming drain wait became "until the chain ends **and** the
ring is empty, leashed at 240 frames" — a full ring is the steady state now,
so the old fixed 14 frames could tear down with samples still queued, and the
leash keeps R0's rule (a loop that can only hang is not an assertion). One
`drain:` line prints the contract's counters; the producer-side idle tally
renamed `ring_empty_polls` so `underflows` names only the ruled, feeder-side
term.

**Witnesses (all on this tree).** `make tts-test-streaming` **11/11** — the
two reds green, `happy_fill_then_drain` and `full_fills_faster_than_drain`
unchanged; `make tts-test TTS_BACKEND=sam` **109/109** across the seven
suites (lib 56, parity 4, hash pins 5, fold 6, streaming 11, synthesis 10,
witness 17); `make tts-fold-test` 6/6; `make check` clean. ROM legs
(`make tts-bench`, logs kept untracked at the repo root as
`tts-f3a-*.log`):

| fixture | `drain:` row | verdict |
|---|---|---|
| streaming "Hello" | `produced=8134 pushed=8134 dropped=0 ring_pushed=8646 consumed=8646 ready=0 underflows=7 served=23 ended=tail drained=yes` | `PASS` |
| streaming "Call me Ishmael." | `produced=22756 pushed=22756 dropped=0 ring_pushed=23272 consumed=23272 ready=0 underflows=23 served=68 ended=tail drained=yes` | `PASS` |

The latch-era signature — "feeder served 3 chunks", the ring never emptying —
is gone on target. The surviving `underflows` are F0's arithmetic stating
itself (23 over ≈1 s of speech is the net-shortfall-per-second, counted and
survived); the drain line is the F3b input, exactly as falsification demanded
— "whatever that count says about RTF". Fidelity of the shapes F3a must not
change: sync "Hello" — pin `0x405c91519386e5ab`, `19 served`, fold `MATCH`;
sync sentence — three sessions of 5,388 / 3,106 / 15,213 samples (the R0
figures) across the teardown/reset boundary, fold `0x0d6917939d329afa MATCH`,
`PASS`; stub walk — `PASS`, chain ends settled.

**By ear (2026-12-31, the first listener pass on this tree).** The two sync
ROMs (Hello, smoke) "still sound fine" — R0's baseline holds on the F3a
build. Neither concurrent ROM is intelligible yet, but both now **drain to
the end and settle on the blue `PASS`** — the listener's contrast is the
tell: pre-F3a the audio "kept playing but was buggy and never really
finished" for longer texts; that behaviour is gone. Intelligibility is F0's
margin and the C3 listener's verdict, so this is the ladder's expected state,
recorded so a later ear can tell "unchanged" from "regressed". The four-ROM
set is a named target from this PR: **`make tts-listen-matrix`** (the
Listening Matrix — build-only by design, sync is the control, streaming is
the patient; its Makefile comment pins what counts as regression while the
ladder is open).

**What F3a is not** (and the diff shows): no `gba-playback` change (`take_chunk`
already zero-filled, consumed nothing on `Starved`, and refused partial
writes — the ring always had the contract's primitives; the latch was the
deviation), no renderer or conversion change, no number moved (`SPIN_LIMIT`,
priming depth, ring size, any underflow bound — all F3b), no verdict honesty
(the streaming `PASS` is unconditional until F1 folds the ledger in).

**A fact the closed ledger surfaced, for F4:** streamed totals run short of
the whole-text canon — hello delivers 8,646 of the pinned 9,242 samples,
sentence 23,272 of 23,715. The gap is upstream of this seam (the `pushed` /
pulls figures match the latch-era logs exactly; the tail is lost in the
`GenericTtsBackend` / renderer drive before `is_finished`, predating F2).
F4's concurrent whole-text witness (`streaming ≡ speak(text)`) catches it
**by construction** — that is F4's first red waiting; recorded here so F4
does not rediscover it cold, and out of scope here.

  - **F3b — The seam's numbers, tuned in the world F0 measures.** Everything here depends on the
    RTF answer and nothing here is decidable before it: priming depth (today 4,096 samples ≈
    186 ms — enough to carry a first word's reciter burst?), ring sizing, pacing wait granularity
    (a frame commit ≈ 0.7 of a period is coarse), the expected-underflow budget, and the
    **acceptance threshold ruling 1 implies**: at the chosen clock, does the verdict demand
    `underflows == 0` or tolerate a named bound, and is criterion 5 ("no gaps") reachable at
    `SamClock` at all or only at leg 0's fallback clock. Declared before F6's measurement, never
    after.
  - **F4 — Byte-exact FIFO parity leg, against a *concurrent* witness (corrected 2026-12-31). ✅ LANDED 2027-01-02 — see "F4 as landed".**
    No hand-rolled i16→u8 expressions anywhere in the streaming bridge; convert through the pinned
    `fifo_byte`/`convert_frame` pair (byte-identical twins, unit-pinned, shared with the shipped
    playback path). **The sync path's pinned fold is NOT the reference and never can be:** it folds
    a per-word `speak()` stream zero-padded to whole DMA periods (the R0.2/R0.4 witness definition,
    shared via `word_offered`/`fifo_fold`), while streaming renders the **whole text continuously**
    — the two byte streams differ on any multi-word fixture by construction, by the padding alone,
    and even in content (word-sum 23,707 vs the sentence pin's 23,715 — the plan's own recorded
    prosody fact). The parity F4 actually promises is criterion 6's: **streaming engine output ≡
    `speak(text)`** — the identity the i16 hash pins already prove host-side for hello and
    sentence. Shape: a streaming mode of `tts-fifo-witness` — whole-text render through the
    incremental path, pinned `fifo_byte`, one streaming fold, no word split, no padding — injected
    as the ROM's expectation exactly like R0.4's `TTS_EXPECT_FIFO_FOLD`; the ROM folds the
    left-plane bytes the ring accepted, so once F3a's ledger proves `produced == pushed`, the fold
    is over the entire stream by construction. **Corpus scale, host-cheap but with the named
    trap:** 2,174,019 samples ≈ 4.3 MB i16 is nothing to a host, but **batch `speak()` is capped
    at 128 KiB in-crate** (`ecaeb9c`, Gap B — why the corpus batch pin is truncated), so the
    corpus witness must come from the incremental/drain path, the one whose complete output is
    already pinned (`0xdeb639b20ad09c84`), folding as it renders (the FNV fold is streaming;
    nothing need materialize). Lifting the batch cap is not this PR's business. New pins
    (hello, sentence, corpus — streaming canon) are recorded in the same PR that lands the
    witness, no silent re-baseline. **Leg 5 evidence update (2026-12-31): the tail gap is
    measured, it just has no name yet.** The probe's `CORE` line prints `adv/50` (renderer
    appended, ≈ canon + write-ahead — hello 9,245 vs the pinned 9,242) against `out` (streamed —
    8,646; corpus 2,029,097 vs the 2,174,019 pin) on every run: the renderer emits the complete
    canonical stream and the tail dies in the `GenericTtsBackend`/renderer **drive** before
    `is_finished`. F4's witness must run over the **byte path** (`pull_frame_fifo`, one fold site)
    and that drive gap is its expected first red, named. **What this corrects:** F4's earlier claim that "both folds
    and a host witness already exist; this leg is wiring, not new machinery" was true only of the
    sync witness — the concurrent witness is new machinery, one mode.
    **Scout landed 2027-01-02 (`make tts-delivered-preview`) and its first red has a layer and a
    value:** the wrapper `drain_ready` freeze at sample 1,158 (stuck FIFO byte `0xD0`) — see
    "F4-scout as landed"; that fix PR precedes F3b's numbers, and its wrapper≡engine-direct leg
    becomes one of F4's terms.
  - **F5 — Leading-silence trim parity (small, decide once). ✅ RULED 2027-01-02 — the second
    branch: the trim is deliberately absent for streaming.** Landed as this record only: no engine,
    ROM or pin change. The listener accepts the streaming audio as-is ("correct and adequate"), so
    the silent head ("Hello" 3 bytes, sentence 1,247 — see the header's F5 row) stands as part of
    the pinned F4 stream canon. The trim-aware equality this entry suggested for
    `test_incremental_hash_parity` was scoped out of the landing by the ruling; it remains available
    to a future PR should anyone have cause to touch the head, which must move the stream fold pins
    in the same PR regardless.
  - **F6 — Clean RTF, then C3.** With the seams fixed and the ROM quiet (no printlns inside measured
    windows), re-run the C2c instrument for a trustworthy RTF figure and proceed to C3 on hardware.

  **Arithmetic F6 must not rediscover** (pinned in the R0 survey, 2026-12-30; **now F0's problem
  statement**): `SamClock` declares
  761 ticks/sample (≈22,050 Hz at 16.78 MHz — byte-identical at `f05e683`, so no clock drift inside
  the R0 window), while SAM's measured cost is ~800 c/sample (findings: 724–1,500). At this clock the
  consumer is *structurally faster* than the producer before any bridge cost: on continuous speech a
  concurrent run nets a few percent short every second, and F3a's zero-fill-and-re-arm converts the
  latch deadlock into periodic underflow dips — that is the ceiling of seam work alone. RTF ≤ 1.0
  needs the renderer + bridge under 761 c/sample, or a clock-profile decision. Name the choice
  before booking F6, not after its measurement. F0 is that naming made measurable.

  The ring-drain concept survives as F2 (the deterministic contract, host) plus F1 (the ledger line,
  ROM). What does not survive is ROM-only drain testing: the emulator leg costs minutes and its log
  is prose, while the host leg costs milliseconds and asserts counter equality. The ROM leg stays as
  the *timing* witness — real ISR interplay, real cycle budget — judged by the same counters printed
  on one `drain:` line.

- **C3: Validate acceptance criteria on mGBA/hardware**
  - Criteria 1 (no glitches), 2 (concurrent synthesis + playback), 5 (no gaps), 7 (long sequences), 9 (constant memory)
  - Measure RTF on streaming path (criterion 10)
  - Manual audio validation (criterion 8)

- **C4: Suspend/resume API (criterion 3)**
  - Only after C1–C3 are solid; separate feature on top of working streaming path
  - Narrowed 2026-12-31: producer-pacing suspend/resume (full ring ⇒ stop pulling, resume on
    space) moved forward into F3a's seam contract; C4 remains the listener-facing feature —
    suspending *playback* mid-word with state preservation (criterion 3)

### ~~Gap D: Parity test's drain loop bug~~ — ✅ FIXED (2026-12-30, PR #359, commit `51bff7a`)

**Root cause**: The test's `synthesize_incrementally` helper broke out of its render loop when `render_next()` returned false due to the bounds check (buffer nearly full), silently truncating ~510 samples for the corpus.

**Fix applied** (two parts):
1. Added `OutputBuffer::drain()` to sam-lite — collects written samples into a `Vec<u8>` and resets position/old_timetable_index to zero.
2. Rewrote `synthesize_incrementally()`: on `render_next() == false`, checks `is_finished()`; if not finished, drains the buffer and continues.

Also updated the corpus parity test: batch `speak()` is capped at 128 KiB and truncates the corpus, so it cannot serve as a reference for long texts. The test now pins the incremental path's complete output (2,174,019 samples, hash `0xdeb639b20ad09c84`).

**Validation**: All 4 tests pass (Hello, sentence, corpus, diagnostic).

### ~~Gap E: Host streaming pipeline tests fail~~ — ✅ FIXED (2026-12-30, PR #362)

**Root causes** (three):
1. `MockRingBuffer` had the classic full==empty ambiguity (position-only ring buffer can't distinguish 'completely full' from 'empty' when `write_pos` wraps to `read_pos`). Fixed by adding an explicit `filled` counter.
2. Producer threads pushed entire chunks at once; SAM produces more samples per word than the ring capacity (e.g., 'Hello' = 9,242 > 8,192), so `push()` could never succeed. Fixed by pushing in batches that fit within available free space.
3. `chunk_size_vs_ring_capacity` asserted a design constraint that doesn't hold (single words ≤ half ring capacity). Replaced with a batched-push verification test.

**Validation**: All 7 tests pass (previously 3/7).

### ~~Gap F: Host synthesis tests have stale assumptions~~ — ✅ FIXED (2026-12-30, PR #363)

**Root causes** (three):
1. `chunk_size_within_ring_capacity` asserted each word ≤ 4096 samples, but SAM produces more (e.g., 'Hello' = 9,242). Replaced with batched-push verification.
2. `corpus_chunks_fit_in_ring_buffer`: same false per-word constraint. Replaced with batched-push verification.
3. `speed_parameter_affects_duration` asserted slower speed produces MORE samples, but SAM's speed parameter is inverted. Changed to assert different speeds produce different output (>10% ratio) without assuming direction.

**Validation**: All 10 tests pass (previously 7/10).

---

## Acceptance Criteria Status

From [`SAMPLE_LEVEL_STREAMING_SPEC.md`](SAMPLE_LEVEL_STREAMING_SPEC.md):

| # | Criterion | Status | Blocked by |
|---|---|---|---|
| 1 | No glitches in audio | ❌ Untestable | Gap C (no streaming path in ROM) |
| 2 | TTS concurrent with playback | ❌ Not implemented | Gap C |
| 3 | Granular suspend/resume | ❌ Not implemented | After Gaps A–E |
| 4 | Buffer-level concurrency | ✅ Proven (host) | Byte-exact on Hello + sentence |
| 5 | No gaps in audio | ❌ Sync path has artifacts | Gap C |
| 6 | Byte-exact equivalence | ✅ Proven (host + ROM) | All three pins pass; corpus uses incremental's own pin. **Since F4 (2027-01-02) the concurrent byte canon is pinned host-side (`tts_stream_fold_host`) and matched in the ROM's own verdict (`fold … MATCH` on hello/smoke/corpus)** |
| 7 | Arbitrarily long sequences | ⚠️ Proven (host) | Incremental drain produces complete 2.17M-sample output; ROM wiring pending (Gap C) |
| 8 | Manual audio validation | ❌ Blocked | All above |
| 9 | Constant memory footprint | ⚠️ Design is constant; unmeasured | Gap C (need ROM run) |
| 10 | RTF ≤ 1.0x | ⚠️ Unmeasured cleanly — the ~800 c/sample on record is a sync-path figure, mGBA-range and partly println-inflated (test-authoring rule 8); the RTF of record is F6's clean streaming figure | F0 (then F6) |

---

## Recommended Order of Attack

1. ~~**Fix Gap A**~~ ✅ Done (commit `751b6a4`). Phase-update ordering fixed; Hello + sentence parity proven.
2. ~~**Fix Gap D**~~ ✅ Done (PR #359). Drain-and-retry loop fixed; corpus parity proven.
3. ~~**Fix Gap B**~~ ✅ Done (PR #361). Corpus pin re-recorded; spec updated with batch + incremental hashes.
4. ~~**Fix Gap E**~~ ✅ Done (PR #362). Streaming host tests fixed (ring buffer + batched push); all 7 pass.
5. ~~**Fix Gap F**~~ ✅ Done (PR #363). Synthesis host tests fixed; all 10 pass.
6. ~~**C1: Wire streaming backend into feature-gated ROM path**~~ ✅ Done (PR #364). Feature-gated streaming path builds and runs on mGBA.
7. ~~**C2: Integrate with DMA playback loop**~~ ✅ Done (PRs #365, #366, #367). Data path proven; overlapping synthesis/DMA implemented; RTF instrumented.
8. **R0: Restore the audible baseline — CLOSED 2026-12-31.** Baseline ROMs recorded (`f05e683` at `4eccdc10…`; restored build listener-verified, intelligible, gaps, no stereo defects); the fold witness ties the ROM's pushed bytes to the host expectation in the verdict, falsified against both regression classes; the over-ring hang is refused by name and the corpus is listener-verified through every non-refused word; the three pre-existing `tts-test` reds are fixed-or-deleted (sam arm 56/0) and the fold gate covers `--lib` per-push.
9. **C2.5: Fix streaming playback bugs + audible sanity-check ROM** — **unblocked 2026-12-30** (the working sync reference it needed is restored; R0 itself CLOSED 2026-12-31). Bugs #1–#3 fixed; **#4's seam half closed by F3a 2026-12-31** — ladder state, tests-first throughout: **F2 LANDED 2026-12-31** (seam extracted to `src/seam.rs`; contract legs landed red, then turned green); **F3a LANDED 2026-12-31** (the ruled contract in `seam::feeder_period` / `seam::push_batch_paced`, `producer_done` wired in all three ROM producer loops, the `drain:` witness — see "F3a as landed"); **F1 LANDED 2027-01-01** (seven-term verdict led by the ruled zero-underflow term — the streaming ROM gate lands red by ruling, falsified ×4; see "F1 as landed"); **F0 next** (leg 0 first: price the slower-clock fallback — **landed AND ruled 2026-12-31: harness green, ear verdict retuned-ACCEPTED-as-insurance / naive-REJECTED, `SamClock` preferred; F0 legs 1 and 5 have also landed — see their sections — and division-elimination in `OutputBuffer` is the next F0 move — **LANDED 2027-01-01, see "F0 leg 3 (first item) as landed"; **F0 leg 2 (placement) LANDED 2027-01-01 — the A/B ran three arms and the same-day product ruling (TTS ⊥ codecs) made IWRAM the default (`TTS_PLACE ?= iwram`, synth 890.2 → 864.5; ewram keeps −20.7 of that at zero stack cost, selectable; the drive-pin is a recorded net loss); see "F0 leg 2 as landed" for the re-pricing the 2027-01-04 `album-iwram-pins-test` amendment asked for and the consequences the ruling recorded; next F0 moves are leg 3's second item — re-scoped by the 2027-01-01 harvest from the bit-expansion LUT (**DEAD**: the expansion is phase-coupled; see "F0 leg 3 (second item) as landed") to the in-loop write-path shrink at the same `write` 130.3 price (placement-invariant) — and leg 4 (allocator/reciter churn — the reciter's 172 c/sample is now the largest named term outside the saturated `mix`)**); then F3b, F4–F6.
**Leg 3's third item LANDED 2027-01-01** (in-loop write-path shrink; CORE 262.0 → 248.0, synth 864.5 → 852.8; and the `write` window re-attributed by measurement to the voiced mixer — the bit path was ≈ 13.5 all along; see "F0 leg 3 (third item) as landed"). **Next F0 move: leg 4 — refined 2027-01-01 into two PRs** (see "F0 leg 4 — refined plan"): **PR A**
reciter-churn elimination (the 172's substance is per-character rule construction — ≈ 1,170
allocations/char materialized before the first-char filter; its A/B already exists as leg 1's
front-end row), then **conditional PR B** allocation shape (its own probe allocator-row lands
first and may cancel the optimization outright). **PR A LANDED 2027-01-01** — reciter 172.2 →
19.0 c/sample (const bucket index; content pinned pre-refactor, scan equivalence witnessed
in-crate), synth span 852.8 → 699.5 = 918 ‰, inside the judgment band, which F3b's evidence
adjudicates per the ruling; see "F0 leg 4 PR A as landed". **PR A′ LANDED 2027-01-01** — the
typed rule table the PR-A review recorded as its follow-up: one const parser, bucket-sorted POD
table, byte text with a flag table, 0 allocations in the reciter path (reciter 19.0 → 2.3
c/sample, synth 699.5 → 682.9 = 896 ‰; equivalence witnessed against a frozen pre-migration
oracle incl. a landed 5k-text fuzz); see "F0 leg 4 PR A′ as landed". **Next F0 move:
conditional PR B — LANDED 2027-01-02** (the allocator row, re-shaped from counts to timed cycle
windows per the amendment above: prefill ≈ 1.1 c/sample amortized, worst burst 9 % of a period,
and the 128 fill **pinned as content** by falsification — commit 2 fires on neither ground; see
"F0 leg 4 PR B as landed"). **F0's menu is exhausted; the next ladder step is F3b**, whose
zero-underflow evidence adjudicates the ~680 c/sample band — keep `SamClock` or elect leg 0's
named fallback, declared before F6, never after).
9a. **F4-scout → the freeze fix → F3b → F4: LANDED 2027-01-02 → 2027-01-02.** The scout found
the voiced-path freeze (the wrapper's drain-shift truncated the sub-sample write carry); the fix
retired the shift for a wrapper-owned carry (#395, red-first via `tts_wrapper_canon_host`), F3b
paced the producer by synthesis and primed to a 3/4 cushion (`underflows == 0` on hello and
smoke — the ruled term goes green for real), and **F4 landed the concurrent witness** —
`tts-fifo-witness --stream` + `tts_stream_fold_host` pins + the streaming ROM's own
`fold … MATCH` leg (hello/smoke/**full corpus**, all seven terms, `underflows=0`; see "F4 as
landed"). **F5 RULED 2027-01-02 (the trim stays deliberately absent for streaming — record-only,
see that row). Remaining ladder: F6 (quiet-build RTF + the 266-token audible
corpus witness), C3 (the listener, mGBA + cart), C4 (suspend/resume)** — plus the deferred
mono-by-construction ruling and the two named input-shape defects (bare-punctuation word crash,
boot-cliff panic naming).
10. **C3: Validate acceptance criteria on hardware** — criteria 1, 2, 5, 7, 8, 9, 10.
11. **C4: Suspend/resume API** (criterion 3) — after C1–C3 are solid.

**Sequencing rule**: Each substep is a separate PR. C2a must run on mGBA before C2b introduces concurrency. C2b must produce continuous audio before C2c tunes timing.

---

## Pinned FNV-1a Hashes

These pins validate the pipeline against *a* voice, not *the* voice: the speed-64/pitch-100
defaults are development fixtures and the product intends to expose pitch/prosody as user knobs —
see the provenance note in F0's leg 0 before reading any tuning or clock decision as a claim about
how the shipped product must sound.

### Current valid pins (batch `speak()`, speed=64, pitch=100, mouth=127, throat=127)

| Test text | Samples | Duration | Hash | Status |
|---|---|---|---|---|
| "Hello" | 9,242 | 419 ms | `0x405c91519386e5ab` | ✅ Passes |
| "Call me Ishmael." | 23,715 | 1,075 ms | `0xd4c401ab8c3a3d6a` | ✅ Passes |
| Corpus (moby-dick-stub, 1505 bytes) — batch (truncated) | 129,825 | 5.9 s | `0x546d7a6bd506f3ac` | ⚠️ Stale — batch capped at 128 KiB |
| Corpus (moby-dick-stub, 1505 bytes) — incremental (complete) | 2,174,019 | 98.6 s | `0xdeb639b20ad09c84` | ✅ New pin (PR #359) |

### Validation procedure

For each test text:
1. Batch synthesis (reference): `let batch = sam_lite::speak(text, 100, 127, 127, 64)?;`
2. Incremental synthesis: stream through `IncrementalSamRenderer` with same parameters
3. Compute hash: `let hash = hash_samples_i16le(&samples);`
4. Assert: incremental hash == batch hash == pinned value
5. Verify sample count matches expected

These tests must pass before proceeding to ROM integration or manual audio validation.

---

## Memory Sensitivity: Critical Constraint

**The TTS audiobook player will be based on the album player code and must follow its explicit IWRAM management patterns.**

The album player deliberately places ~25.5 KiB in IWRAM through `#[link_section = ".iwram"]` attributes, leaving only ~6.2 KiB for the stack. This is carefully budgeted with memory gates that enforce placement constraints at build time.

**Measured 2027-01-04 (PR #385): that number is a property of the *music* image, not of the link.** A codec-free album-player link (`--no-default-features --features backend-stub`) places **556 B** (the agb/compiler runtime floor) and holds **31,956 B of stack**; a TTS backend replacing the codecs inherits that budget. `make album-iwram-pins-test` (AGENTS.md gate table) now guarantees the property in both directions — the ULI2 pins are *required* at declared sizes in the ULI2 arm (and PRE must stay out of `.iwram`, #321), and the no-codec image is held to ≤ 1,024 B placed / ≥ 30 KiB stack — so neither "the TTS flip broke the music image" nor "the music image taxed the TTS image" can happen quietly. (Note the ceiling-only gap that made this gate necessary: `album-rom-build` bounds `.iwram` from above, so a pin falling out reads greener — the pin gate is what sees it.)

**Implications for TTS implementation:**

1. **Never assume implicit IWRAM placement** - Only compiler runtime (~556 bytes) ends up in .iwram by default
2. **Explicitly declare IWRAM needs** - Use `#[unsafe(link_section = ".iwram")]` for hot paths that benefit from zero-wait-state execution
3. **Budget stack usage carefully** - With ~6 KiB available, every byte counts; avoid large stack arrays
4. **Add memory gates** - Enforce IWRAM/EWRAM budgets at build time to catch regressions early
5. **Measure placement effectiveness** - See `findings/LADDER-PROFILING-MEASUREMENT.md` (the old `FINDINGS-IWRAM-PLACEMENT.md` was consolidated there in `e86c001`): some optimizations show zero benefit from IWRAM placement because they're arithmetic-bound, not memory-bound
6. **Re-derive the stack composite per backend** — `ALBUM_STACK_BUDGET_MIN` (4,608 B) is a *declared composite* whose terms name the ULI2 decode descent (~1,416 B, stack-probe). A TTS album ROM must replace that term with SAM's own **measured** descent before it inherits the gate (SAM's descent is unprobed as of 2027-01-04; port the `stack-probe` SP-minima pattern onto the sam-lite render bodies first), and the pin gate's per-arm bands re-band in the same PR. Never carry ULI2's number into a link that has no ULI2 — in either direction.
7. **ROM flag rules: one selector, own bake, byte evidence.** The TTS album-player ROM must be built the W3.5 way — a single `BACKEND=tts`-shaped selector that picks the **bake arm, the feature set and the output name together** — because an arm built against a foreign bake fails *silently*: it compiles, links, and gc's the wrong regime's pins away (observed 2027-01-04: a ULI2-features link on a FLAC bake reads 556 B of `.iwram`, and the ceiling-only memory gate grades that as an improvement; AGENTS.md gotcha 14). The `backend-tts` PR adds a `tts` arm to `scripts/album_iwram_pins.py` **in the same PR** (no `uli`/`flac` symbols in `.iwram`; pins present only if deliberate; own band), and its Make target bakes its own arm before it builds, as every album target does. The feature-string traps this class has already produced — `backend-sam-streaming` implying `backend-sam` so both playback sections ran (C2.5 #3), the `filter`-vs-`findstring` miss that silently skipped fold-witness injection, host suites collecting **zero tests** under the wrong feature set — share one lesson: a suite that runs nothing goes green, and a flag string is not evidence. Until the TTS album ROM exists, the bench ROM's measured 556 B placed `.iwram` floor is the drift canary for the bench itself: any movement there is a placement act and must be named as one in its PR.

See AGENTS.md §"Memory Sensitivity: TTS/Audiobook Player" for full context.

---

## Direction: SAM First, Glottis Later (RESOLVED)

**Decision (2026-12-27): SAM-style synthesis is the primary path.** Glottis costs ~30,000 cycles per sample on ARM7TDMI (~42× real time at 22 kHz); all memory hypotheses eliminated by measurement. SAM runs at ~800 c/sample — well within real-time budget.

Glottis remains available as a "high fidelity" backend for hosts that can afford it (ESP32-S3 with PSRAM, desktop). Track B (glottis optimization) is **not on the critical path** and should not be started until the SAM streaming path is complete.

The profiling ladder that established this is complete. See [`findings/LADDER-PROFILING-MEASUREMENT.md`](findings/LADDER-PROFILING-MEASUREMENT.md) and the step-by-step findings in `findings/`.

---

## Automated Testing Strategy

Three-layer testing architecture (see [`DESIGNS.md`](DESIGNS.md) §12):

### How to author a usable test (read this before writing one)

Distilled from the review that closed #369, stated generally:

1. **Run where the gate runs; ship nothing the gate cannot compile.** A test nothing builds is not a
   test. This repo's host idiom already exists: integration tests run on the host triple from the
   neutral cwd (`make tts-test-host` / `make tts-test-streaming` — the neutral cwd is required
   because the root `.cargo/config.toml` pins the GBA target and cargo merges config upward). A new
   file in `tests/` that fails `cargo test --manifest-path examples/tts_bench/Cargo.toml --target
   <host> --no-run` reddens the *whole crate's* gate — `cargo test` builds every test target — so
   broken-but-documented tests are worse than absent ones. If it cannot run, delete it; do not ship
   it with a README explaining why it is dead.
2. **Assert against a pinned reference, not a ratio.** "≥10% non-zero samples" is a mood, not an
   oracle. Truth already exists in this repo: the pinned FNV-1a hashes and batch `speak()`. A render
   test should read *incremental equals batch, byte for byte (or hash for hash), fixed text, fixed
   voice params* — pass/fail, no thresholds, no noise floors.
3. **Honour the API contract inside the test loop.** In a streaming seam a zero return is transient
   by design: `pull_frame` → `Ok(0)` means *nothing this instant*, not *finished*. The stop
   condition is `n == 0 && is_finished()`. A drain loop that breaks on the first `Ok(0)` will
   confidently report "never drained" about a perfectly healthy pipeline — which is exactly how
   #369's headline finding was manufactured.
4. **Test the component that failed.** Name the seam first — source/render, ring/bridge, or
   consumer/ISR — and exercise that component. A test titled "ring buffer drain" that never touches
   the ring tests something else. Where the failing component is entangled with hardware, model the
   hardware on the host (a feeder loop over `take_chunk` is a dozen lines of pure logic) and keep
   the ROM leg for what only the ROM can show: real timing, real DMA, real interrupts.
5. **Reconcile counters and feed them to the verdict.** The strongest deterministic signal in a
   streaming pipeline is arithmetic: every sample pushed is consumed exactly once, the ring returns
   to empty, `dropped == 0`. Print the ledger as one line and gate PASS/FAIL on it. A ROM-side
   assertion that cannot change the verdict is instrumentation, not a test, and it rots.
6. **Fail the old code.** A regression test that passes before the fix detects nothing. Write it red
   on `main` first; the fix PR is the one that turns it green. (Same falsification rule the repo
   applies to fixes in `AGENTS.md`/`HARDWARE-CRASH.md`.)
7. **Determinism has inputs, not vibes.** Fixed text, fixed voice config, fixed iteration caps — and
   hitting a cap must fail the test, not print a warning. No wall-clock assertions. Log-parsing
   scripts are diagnostics for humans, never gates for CI.
8. **Do not measure inside what you measure.** printlns within a timed window inflate the figure you
   came to collect (this burned the 1286‰ RTF number once and #369 re-added the spam). Instrument
   outside, print once, keep the log line count flat in the fixture length.
9. **One claim per test.** A loop checking content *and* drain *and* finishedness reports one
   failure as three mysteries. Split the legs; name each leg in its output line.

### Layer 1: Host-Side Synthesis Verification (`tests/tts_synthesis_host.rs`)

Verifies sam-lite produces correct audio **before** building a ROM:
- Deterministic hash pins (same input → same output)
- Chunk size bounds against ring buffer capacity
- Speed parameter effects, audio quality metrics, edge cases

**Run**: `make tts-test-host TTS_BACKEND=sam`  
**Current status**: 10/10 pass (Gap F fixed, PR #363)

### Layer 2: Streaming Pipeline Verification (`tests/tts_streaming_host.rs`)

Verifies the producer/consumer loop without actual GBA hardware:
- Mock ring buffer simulation
- Deadlock detection with timeout
- Concurrent synthesis/playback tests
- Backpressure, sample conversion correctness

**Run**: `make tts-test-streaming TTS_BACKEND=sam`  
**Current status**: 7/7 pass (Gap E fixed, PR #362). F2 above adds the ring-drain contract here.

### Layer 2b: Incremental Hash Parity (`tests/test_incremental_hash_parity.rs`)

Verifies byte-exact equivalence between incremental and batch synthesis:
- Same sample count AND same content (hash equality)
- Against pinned reference hashes

**Run**: `cargo test --test test_incremental_hash_parity`  
**Current status**: 3/3 pass (Gap A fixed, commit `751b6a4`); pins listed under Pinned FNV-1a Hashes

### Layer 3: ROM-Level Audio Verification (planned)

Verifies actual GBA ROM output using instrumented logging and manual listening.

**Rule (F1)**: every ROM-side assertion folds into the run's PASS/FAIL verdict — a log line that
never changes the verdict is a diagnostic, not a test. The ROM leg is the *timing* witness; content
and drain correctness belong in the host legs (Layers 1–2).

---

## Historical Reference (completed work, kept for context)

### Glottis profiling ladder (complete, 2026-12-27)

The six-step ladder established that glottis costs ~30,000 c/sample on ARM7TDMI, arithmetic-bound. All memory hypotheses eliminated. Key findings preserved in:
- [`findings/FINDINGS-PROFILING-STEPS-1-2.md`](findings/FINDINGS-PROFILING-STEPS-1-2.md) — cycle counter validation, withdrawn 0.76× RTF claim
- [`findings/FINDINGS-IWRAM-PLACEMENT.md`](findings/FINDINGS-IWRAM-PLACEMENT.md) — IWRAM placement has zero effect
- [`findings/FINDINGS-STEP5-COMPLETE.md`](findings/FINDINGS-STEP5-COMPLETE.md) — sentence-length sweep
- [`findings/FINDINGS-STEP6-DSP-SPLIT.md`](findings/FINDINGS-STEP6-DSP-SPLIT.md) — float update < 1% of cost
- [`findings/FINDINGS-OUTPUT-BUFFER-BOUND.md`](findings/FINDINGS-OUTPUT-BUFFER-BOUND.md) — memory bound caps sentence length

### SAM backend landing (PR #340, merged 2026-12-28)

`crates/sam-lite/` — no_std, zero deps, i16 output. Reciter + parser ported from rustsam; renderer rewritten with SIN_TABLE. Measured ~724–1,500 c/sample on mGBA. Synchronous playback works; "Hello" fixture plays correctly.

### Host build fix (2026-12-30)

The `tts_bench` host lib was red at HEAD due to:
1. Ungated `agb::println!` calls in `generic_backend.rs` (38 sites, added in `7a52e55`) — agb is arm-only
2. `extern crate alloc` gated on `cfg(any(test, target_arch = "arm"))` which doesn't fire for integration-test builds of the lib (`cfg(test)` is false when the lib is built as a dependency)

Fixed by: ungating `extern crate alloc` in all modules (matching opus_spike's precedent), arm-gating all `agb::println!` call sites, and gating the ARM-only SP-instrumentation asm block.

### OutputBuffer overflow fix (commit `5178824`, 2026-12-29)

Added bounds check to `IncrementalSamRenderer::render_next()` preventing the 57,864-into-16,384 overflow. Added `OutputBuffer` helpers (`sample_count()`, `free_space()`, `is_full()`). Fixed `backend_sam_incremental.rs` position handling (timetable units vs sample count).

---

## Document Organization

**Principles:**
1. **All TTS docs live in `examples/tts_bench/`** — no TTS planning documents at the repo root
2. **Findings and results go in `findings/`** — investigation outcomes, analysis, measurement ladders
3. **Exactly one plan of record**: this file (`TTS_PLAN.md`) consolidates all threads of work
4. **One design document with focused sections**: `DESIGNS.md` holds every design decision and research finding, one section per concept — not ten documents
5. **README.md is a concept document** — what the scaffold is, how to use it, and where to find things; not a planning document
6. **PATCHES.md stays** — vendored code deviations, re-vendoring as a diff against the recorded SHA

---

## References

- **Specification**: [`SAMPLE_LEVEL_STREAMING_SPEC.md`](SAMPLE_LEVEL_STREAMING_SPEC.md) — acceptance criteria, architecture, API, phases
- **Design decisions**: [`DESIGNS.md`](DESIGNS.md) — streaming seam (§1), clocks (§2), backend selection (§3), memory (§4–§5), voice config (§9), concurrent playback (§10)
- **Profiling ladder**: [`findings/LADDER-PROFILING-MEASUREMENT.md`](findings/LADDER-PROFILING-MEASUREMENT.md)
- **SAM measurement**: [`findings/FINDINGS-SAM-MEASUREMENT.md`](findings/FINDINGS-SAM-MEASUREMENT.md)
- **Output buffer bound**: [`findings/FINDINGS-OUTPUT-BUFFER-BOUND.md`](findings/FINDINGS-OUTPUT-BUFFER-BOUND.md)
- **Vendored engine deviations**: [`PATCHES.md`](PATCHES.md)
