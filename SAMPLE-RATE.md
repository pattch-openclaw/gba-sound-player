# Sample-rate configuration — findings, and the caller's stated preferences

**Status: ruled, and the clock half is implemented** — §10 records what landed and what stays
open. This remains a handoff document: it records what the code
does today, and the ruling that opened it, so the work can be picked up in a fresh
conversation without re-deriving either.

- Opened **2026-12-01** by the caller while reviewing **PR #216** (W3.2, branch
  `feat/uli2-w3.2-bake-manifest`, head `97b4384`, base `main` at `33d7f41`). The trigger was
  this sentence in `ALBUM-PLAYER.md` → "W3.2 decision": *"A backend byte names a stream clock.
  `BACKEND_ULI2 = 2` declares 32,768 Hz; `BACKEND_FLAC` and `BACKEND_STUB` declare 16,384 Hz."*
  The caller's objection: **FLAC supports multiple sample rates, and so does ULI2.**
- Index rows that point here: `ALBUM-PLAYER.md` §15 **Q22** (the ruling, in the caller's words);
  `crates/uli-lite/PLAN-OF-RECORD.md` → the W3 ladder's **W3.2 note** (that row's
  backend↔clock table is now under reconsideration).
- **What PR #216 does *not* have to change for this to be decided.** It gates a real ULI2 bake
  and a real manifest reader. If the ruling below lands later, its `stream_clock` table and
  `RateNotProductClock` wording are the parts that move; the ULA2/bake/reader legs stand.

## 1. The ruling (2026-12-01, the caller)

Quoted, because the wording is the decision:

> FLAC supports multiple sample rates, as does ULI2. … I think we should reconsider this decision
> and have a dedicated configuration for sample rate, and not tightly couple codec with sample
> rates this way.

> sample rates should be explicitly configured, not inferred from the codec. Separately, we should
> never assume sample rates or their derived properties such as periods, etc. and instead compute
> them or read them from the configuration. If a sample rate is specified that is not compatible
> with a codec, it can be refused but it should still not be assumed as a property of the codec.
> Finally, we can have defaults for either or any codec, but it shouldn't be the only path for
> setting the sample rate.

As rules, in the form this repo can test against:

1. **Declared, not derived.** The sample rate is its own configuration item. The backend selector
   names a codec; it does not name a clock. A table that maps backend → clock, with no way to
   state a rate independent of the backend, is the thing being removed — it is exactly the shape
   W3.2 added (`meta::stream_clock`, `album_bake.py:BACKEND_CLOCK_HZ`).
2. **Never assume derived properties.** Period cycles, ticks/sample, ring and prefill depth in
   samples, DMA words, the seek-entry spacing, a byte-per-second budget, a frame count, a shift
   count: computed from the declared rate, or read from the container that carries it. A literal
   named for a derived quantity (a bare `262_144`, a `573_440`, a `12_742 B/s`, an
   `N frames = samples/512`) is a bug of this class even when the number is currently right —
   it is the discipline §15's Q18 already asks of a timing bound (*"bounded by this run's measured
   pass and its own producer rate rather than a constant"*, `ALBUM-PLAYER.md:4558`), applied to the
   clock itself.
3. **Incompatibility is a refusal, not an inference.** If a declared rate cannot be served by the
   chosen codec, refuse it with a named rule and a repair ("this encoder builds 32,768 Hz only",
   "this variant's chain needs a rate that divides 2²⁴"). The refusal may quote what the codec
   supports; it must not *supply* the rate. Q14's identity-or-refusal rule survives unchanged —
   it is the model for this shape — what changes is which side of the arrow decides the value.
4. **Defaults are allowed, and are not the only path.** A per-backend default rate is fine and
   probably right for the shipped fixtures; there must also be a way to say the rate explicitly,
   and a path that works with **no** default.

### 1b. The follow-up rulings (2026-12-01, the caller, in the same review)

These answered the four questions §6 was waiting for, so they are stated in the same form.

5. **One clock per album, ROM and build.** There is no runtime sample-rate change, so a manifest
   and the binary that reads it are either at the same clock or they are not. The disagreement is
   therefore **one** rule, stated by profile name — not the two W3.2 had (a manifest
   contradicting itself, and a manifest built for the other arm).
6. **A named clock profile is the declared object; a chain shape is a separate declaration.** A
   profile's name corresponds to a known sample rate (`c16384`, `c32768`) and the number is
   derived from the name on both sides of the seam. A chain — DMA period, decoder frame size,
   lead and prefill depths — states no rate. What a build compiles is a **pair**, and only
   pairings that have been measured are admissible.
7. **A one-element admissible set is the honest answer today.** Both chains admit exactly one
   clock right now. The set is the *shape* of the rule and is documented as able to grow; its
   cardinality is a measurement claim, not a design limit.
8. **No new default mechanism.** Requiring the declaration (`[out] clock`) is sufficient; the
   build side keeps a default profile and that is the whole mechanism.
9. **The FLAC chain's period is a known defect, not a fact to defend.** `chunk_samples = 560`
   comes from `agb`'s `Frequency::buffer_size` table for 32,768 Hz while that chain plays at
   16,384 Hz. Stating the goal of deriving a period from the declared clock and opening an issue
   for it (**#218**) is what was asked for here, not a re-derivation inside this change.

## 2. What the code does today (measured 2026-12-01, at `97b4384`)

No single source of truth exists. As rate constants, 16,384 Hz appears in **five code sites**
(`album_prep.py:43`, `gafp_pack.py:349`, `flac-lite/src/format.rs:551`, `album_player/src/geometry.rs:152`,
`flac_integration/src/geometry.rs:72`) plus a shift form; 32,768 Hz in **a dozen** (the `ULA2`
format constant, `geometry.rs`, `album_bake.py`, and eight asset/bench scripts and ROM players)
plus a shift form and a cycles form (`262_144`). The tables below are grouped by who decides and
who merely assumes.

### 2a. Where the coupling is *decided* (the small set)

> **Status of these rows:** they are what §10 replaces. They are kept as measured at `97b4384`,
> because the table's point is the *shape* of the coupling — a reader comparing it against the
> current tree should find nothing at those names.

| site | what it decides |
|---|---|
| `examples/album_player/src/geometry.rs:152,185` | `FLAC_RATE_HZ = 16_384`, `ULI2_RATE_HZ = 32_768` — the two arms |
| `examples/album_player/src/geometry.rs:216-246` | `ACTIVE`/`RATE_HZ`/`RATE_LOG2`/`PERIOD_CYCLES` chosen by `#[cfg(feature = "geometry-uli2")]` — the clock is a **build flag keyed on the codec** |
| `examples/album_player/src/meta.rs:434-446` | `stream_clock()`: selector byte → arm clock (the W3.2 table) |
| `examples/album_player/src/meta.rs:48,53` | `PRODUCT_RATE_HZ = geometry::RATE_HZ`, plus `rate == 1 << RATE_LOG2` |
| `scripts/album_bake.py:135,143-146,351,366-373,983-990` | `ULI2_CLOCK_HZ`, `BACKEND_CLOCK_HZ`, `[out] rate_hz` defaulting to the product clock then required to equal the backend's clock, and the same table inside `audit_blob` |
| `crates/uli-lite/src/format.rs:8` | `RATE: u32 = 32_768` — "the format's **fixed** sample rate" |
| `crates/flac-lite/src/format.rs:551,555` | `PRODUCT_SAMPLE_RATE_HZ = 16_384` and `DEFAULT_PROFILE.allowed_sample_rates_hz = [that]` — a *profile*, which is the honest form of this claim |
| `examples/flac_integration/src/geometry.rs:72` | `PLAYBACK_RATE_HZ = 16_384` — the shipped product path, a second copy of the same decision in another crate |

### 2b. Where a rate is *assumed* (the long tail — this is what "never assume" targets)

| layer | sites |
|---|---|
| app compile-time pins | `examples/album_player/src/geometry.rs:296,300,310,314,325,344-346` (each arm's rate, `period_cycles == 573_440 / 262_144`, exactness, identity-only mapping) |
| ULI2 container | `crates/uli-lite/src/album.rs:149` refuses `sample_rate != RATE \|\| hop != M` — the header **carries** the rate at offset 8 and then rejects every value but one, so the field is decorative; `format.rs:29` `SEEK_INTERVAL = 256` documented as "4 seconds at 32,768 Hz" (a time expressed in frames) |
| ULI2 encoder | `crates/uli-enc/src/resample.rs:31,55-59` (any input rate → `RATE`, no output-rate flag); `container.rs:108` stamps `RATE`; `bin/uli-enc.rs:166,203,208,302` (durations, kbit/s); `rd.rs:79` `CYCLE_PERIOD = 262_144` and `:667` (`--cap` as a % of it); `plan.rs:22` `DEFAULT_BUDGET = 33_292_288` B (a byte total for one fixed album length at that clock) |
| product path | `examples/flac_integration/src/geometry.rs:81` `TICKS_PER_SAMPLE`, `:292-300,307,309,345`; `product_play_main.rs:1118-1137` re-checks it at boot |
| playback arithmetic | `crates/gba-playback/src/nodiv.rs:53,55,61,81,99` — the clock as two named shifts, with the 16 k form as the unqualified default (`label_at`, `seconds_at`) |
| ROM players | `examples/uli_player/src/main.rs:87,180,291` (`PERIOD = M`, timer reload), `:407` `samples / 32_768`; `examples/uli_bench/src/gate.rs:79` `PERIODS_PER_SEC = 32_768 / PERIOD_SAMPLES`, `main.rs:276,1799` |
| asset tools | `scripts/uli_prep.py:36` `FS = 32768`; `scripts/uli_album_pin.py:88-89,144`; `scripts/gen_adversarial_corpus.py:24`; `scripts/gen_uli_fast_cell.py:38`; `scripts/uli_accept.py:436`; `scripts/measure_warmup_semantics.py:154-160`; `scripts/uli_resample.py:29` (filter spec at 32,768); `scripts/album_prep.py:43` and the ffmpeg `-ar` path `:189-266`; `scripts/gafp_pack.py:349,492,502,527,535` (`--rate` default 16,384, profile verdict) |
| bake cost math | `scripts/album_bake.py:162` `ULI2_BYTES_PER_SECOND = 12_742`, `:633` budget from it, `:192-194` `ULI2_PERIOD_CYCLES`, `:1700` a packed container's rate compared to `PRODUCT_CLOCK_HZ` rather than to the declared rate, `:6415,6428,6495` self-test config synthesis and its `rate_hz = 32768` probe |
| Make surface | `Makefile:999,1034` (the 12,742 B/s derivation), `:1070,1214,1236,1249` fixed byte budgets |
| tests that restate clocks | `examples/album_player/tests/album_refusal_register_host.rs:24,33,51,162`; `album_pack_host.rs:65,168,176,684,725,731`; `album_uli2_pack_host.rs:55,112,120,132-138,228,411`; `album_geometry_host.rs:15,47,56,63,70`; `album_seam_host.rs:74-92,137,168-180,484,1820,3219`; `crates/flac-lite/tests/gafp_asset_facts.rs:1259`; `examples/flac_integration/tests/product_play_witness.rs:1623-1627` |
| fixtures | `examples/album_player/album.toml:51` (`rate_hz = 16384`), `examples/album_player/album_uli2.toml:55` (`rate_hz = 32768`) |

### 2c. Prose that states the coupling

`ALBUM-PLAYER.md` → "W3.2 decision" (the sentence that opened this), §9.0's
`backend-clock / rate-not-this-build / track-backend / ula2-agreement` row, §9.1's gate row;
`ULI2.md` → the 2026-11-28 log entry; `crates/uli-lite/PLAN-OF-RECORD.md` → W3.1/W3.2 rows;
`crates/flac-lite/README.md:186-188` ("the rate field is a validity check, and it is asked
first" … "names exactly one admissible rate"); `FLAC.md:96-101` and `flac-docs/history.md:129`
(the measured pitch cost of a rate mismatch); `flac-docs/format-notes.md:98`.

## 3. Three different claims are stacked under one word

Naming them is the whole design problem, and it is why "just read it from the config" is not
one change:

1. **The play clock** — what the timer and the ring are built for. Genuinely a configuration
   item, already parameterised: `ChainGeometry::derive(rate_hz, chunk_samples, frame_samples,
   lead_ms, prefill_ms)` (`geometry.rs:102-131`) takes the rate as an argument, and
   `album_seam_host.rs:172` (`a_second_rate_derives_the_same_formulas`) already exercises it at
   a rate no backend uses. The **arms** are the fixed part, not the derivation.
2. **The encoder's build configuration** — `crates/uli-enc` produces a 32,768 Hz / 512-hop
   stream; its cost model (`rd.rs:79`) and default budget (`plan.rs:22`) are stated at that
   clock. A profile is the right shape for this claim (`EncodeProfile.allowed_sample_rates_hz`
   already is one). This is the codec track's to widen, not the app's to assume.
3. **The container's format rule** — `ULA2` carries a rate field and refuses every value but one
   (`album.rs:149`), and its spectral geometry is the frame size (`BANDW 16 × NBANDS 32 = M 512`).
   So today, for ULI2, the rate *is* a property of the format. Either the field is honoured or
   the format has more than one configuration; both are codec-track decisions the app cannot
   decide by itself.

For FLAC the situation is the mirror image and worth keeping in view when the design is argued:
`Manifest::parse` reads the rate and refuses only zero (`format.rs:306,333`), the frame decoder
is rate-agnostic, the packer writes the **stream's own rate** into the header
(`scripts/gafp_pack.py:1105`), and the cost rows are keyed to structure and not to rate
(`scripts/gafp_pack.py:198-213` — "the declared rate is a **validity check**, asked separately in
`profile_verdict`", while "what costs what it costs is the block size, the predictor and the
residual walk"). **The FLAC path is already mostly rate-declared; what is fixed is the profile and
the player's clock.**

## 4. What is already rate-free (so the change is smaller than the tail suggests)

- `ALBM1` carries a real rate field (`album_bake.py:851` writes it; `meta.rs:628` reads it and
  `:512` exposes it as `Manifest::rate_hz`).
- `GAFP` carries a real rate field, and its reader honours it.
- The bake already *reads* both containers' rate fields and cross-checks them — `album_bake.py:443`
  (GAFP, offset 10), `:549` (ULA2), `:569` (container vs config). "Read it from the container"
  is half-implemented on the host side; it is the decoder (`album.rs:149`) that refuses the value.
- `PcmSource::rate_hz()` (`pcm.rs:191`) is per-source, and `backend/flac.rs:95-96` returns the
  manifest's value — the runtime seam already passes a clock.
- `ChainGeometry::derive` is rate-generic and `const`; ring/prefill/DMA/period all follow.
- Bar/progress arithmetic is in samples and reciprocals, not seconds — `meta.rs:23-25` checks
  `recip == floor(2³² × N / n)` with no divide at all — so it is rate-free.

## 5. Constraints and prior rulings the change must answer (do not re-litigate; cite)

- **Q14 / plan item 7-0** (`examples/flac_integration/src/geometry.rs:229-300`,
  `FLAC.md:96-101`): a stream is encoded at the rate it is played at. The rate mapping is now
  `RATE_BRIDGE: Option<(u32,u32)> = None`, and the bridge that used to exist mapped 32,000 →
  16,384. The failure mode it excluded is measured and quoted: a 32,000 Hz asset on a 32,768 Hz
  clock is **1.024× fast, 41.06 cents**, and *"every digest in this repository is blind to it,
  because the samples are the same bytes"*. Any multi-rate design must keep that failure
  impossible: if a declared rate ever reaches a timer that is a different number, the pitch error
  is invisible to every digest the repo has.
- **Exactness.** `MIXER_TICK_HZ % RATE_HZ == 0` (`geometry.rs:326`,
  `flac_integration/src/geometry.rs:309`) and `RATE_HZ == 1 << RATE_LOG2` (`geometry.rs:325`,
  `meta.rs:53`) are the no-divide design; `nodiv` is shift-based. So "any rate" is really "any
  rate that divides 2²⁴ exactly", and that must be a *stated refusal with the reason*, not a
  hidden filter.
- **The hardware menu.** The repo's own record says agb 0.25 can *play* 10,512 / 18,157 /
  32,768 Hz (`flac_integration/src/geometry.rs:268-275`, and `scripts/gen_rate_assets.sh:36-46`
  gates that domain). Playability and exactness are different sets; both belong in refusals.
- **ULI2's measured everything.** Every cost figure in `crates/uli-lite/RECORD.md` (73–86 % of a
  262,144-cycle period), the 12,742 B/s density, and the acceptance matrix are at 32,768 Hz /
  hop 512. A different ULI2 configuration invalidates those numbers for that configuration; it
  does not inherit them.
- **Derived ratios change with the clock.** `PERIOD_CYCLES / VIDEO_PERIOD_CYCLES` is 2.04 on the
  FLAC arm (573,440 / 280,896 — `album_seam_host.rs:1820`, `album_play_main.rs:681`) and **0.93**
  at 32,768 Hz with a 512-sample period (262,144 / 280,896): a feeder period shorter than a video
  frame. Where the repo already derives it (`album_play_main.rs:705`, which computes
  `MAX_BOUNDARY_FRAMES` rather than stating it) the change is automatic; where it states it
  (`album_seam_host.rs:1822`, `const PERIOD_FRAMES: u32 = 2`) it is a clock assumption, and every
  skip/redraw/slice budget in `ALBUM-PLAYER.md` §10.2 and §7 is priced per period — those numbers
  must be re-taken per clock, never copied.
- **§9.0a, the configuration model** (`ALBUM-PLAYER.md:3181`): `album.toml` is the per-album
  master and already owns `backend`/`out`; "albums select names, never numbers" is about
  *variant geometry*, and a per-album clock key is consistent with that model as written. A rate
  key belongs to the album scope; the chain geometry belongs to the build. Which is which is the
  first question below.

## 6. Questions for the caller (these are rulings, not engineering)

**Answered 2026-12-01** — the answers are §1b's rules 5–8. What they chose is build-scope and
named: one clock per ROM, declared by profile name in the album config, the chain shape a
separate declaration, only measured pairs admissible, and no default mechanism beyond the build's
own default profile.

1. **Scope of the declaration.** Is the clock an album-scope field (`[out] rate_hz` honoured all
   the way into the generated chain geometry), or a build-scope selection (a named chain profile
   the ROM is compiled against, which the manifest then must match)? The current design is
   build-scope with a validity check; the ruling reads like album-scope. Both are defensible;
   the difference is whether one built ROM can play an album at another rate at all — today the
   answer is no, deliberately (`RateNotThisBuildClock`).
2. **Named profiles vs a free number.** If a rate is declared, is a *named* chain profile
   (`clock = "32k"`, in the `layout_spec.toml` sense of §9.0a) the declared object, with Hz as
   its data? That would keep the compile-time pins meaningful while making the set declared
   rather than codec-derived.
3. **Does ULI2 gain a second configuration?** That is the codec track's answer (format constants,
   trained tables, MDCT shape, seek spacing, cost model). If the answer is "one configuration
   only, for now", the honest shape is a declared profile with a one-element rate set — i.e. the
   FLAC profile's shape — and the app must read the container's rate rather than the codec's
   constant.
4. **What the defaults are**, per backend, and what "no default" looks like (a required key?).

## 7. A sequence that keeps every step gated (a proposal, not a ruling)

1. Make the declared rate the only authority in the **bake**: one `[out] rate_hz` (or a named
   profile) read once, no `BACKEND_CLOCK_HZ`; each backend exposes an *admissible set* (a
   profile), and anything outside it is a named refusal. Defaults become defaults of that profile
   rather than of the backend.
2. Remove the derived literals from the bake and the reader: `ULI2_BYTES_PER_SECOND`,
   `ULI2_PERIOD_CYCLES`, frame-count arithmetic, seek spacing — computed from the declared rate
   and the container's own hop, and printed as computed so the number is checkable.
3. Honour the container's rate field in `uli-lite` (read and validate against the decoder's
   profile, rather than comparing to `format::RATE`), so the field stops being decorative.
4. Make the **build** select a chain profile rather than a codec feature: `geometry::ACTIVE`
   derived from the profile the bake wrote (the generated module already carries
   `assets::RATE_HZ`), with the compile-time pins restated against that declared profile. Keep
   the exactness and playability refusals in prose and tests, with their reasons.
5. Replace the clock-restating test literals with the same computation the product uses, and keep
   arm-independent facts in the arm-independent suite (`album-refusal-test`).

Each step is separately gated by `album-pack-check`, `album-uli2-pack-check`, `album-refusal-test`,
`album-seam-test`, `album-geometry-test`, `product-play-test` — and a clock change on the product
path owes its own re-measurement (§5), not a re-used figure.

## 8. Traps on the way

- **Do not delete a coupling without naming the replacement.** "The rate comes from the config"
  still needs one place where a value is *decided*; otherwise a refusal loses its repair and the
  two rate refusals (`RateNotProductClock` / `RateNotThisBuildClock`) collapse into a vague one.
- **A decorative field is worse than an absent one.** `ULA2`'s rate field and `GAFP`'s both exist;
  one is honoured, one is refused against a constant. That inconsistency is the seed of this
  whole thread.
- **A default is not a derivation.** `out.get("rate_hz", PRODUCT_CLOCK_HZ)` (`album_bake.py:351`)
  is a default; `BACKEND_CLOCK_HZ[backend]` is a derivation. Rule 4 permits the first and forbids
  the second as the only path.
- **Numbers named for a derived quantity are the defect, not the value.** `262_144`, `573_440`,
  `12_742`, and any frame count written as `samples / 512` — the real rule is `samples / hop + 1`,
  because frame 0 is the decoder's preroll (the ULI2 pack suite found exactly that: its first
  version said 3,072 and the container said 3,073). Each of these constants will outlive the clock
  it happens to be right for.

## 9. State of the tree at handoff

- Branch `feat/uli2-w3.2-bake-manifest` (this document is committed here); PR #216 open against
  `main`, and the review comment that opened Q22 is about the rule marked "Reopened" in
  `ALBUM-PLAYER.md`.
- As of this writing the flac arm is the one whose assets are in the tree: `make album-pack-check`
  exit 0 (55 + 4 tests), after `make album-uli2-pack-check` exit 0 (13 + 4, 448 s),
  `album-seam-test` 68, `album-geometry-test` 6, `make check` clean from both arms. **§10 supersedes
  that row** — it carries the 2026-12-01 numbers for the same gates after the clock split.
  `examples/album_player/assets/` holds one arm's output at a time (skill gotcha 12), so re-bake
  before measuring anything.
- A fresh session starts the same way as any other here: `. .agents/env.sh && make toolchain-check`
  (AGENTS.md). Nothing in this document requires a code change to be true; the doc and the three
  index rows pointing at it are the whole change.
- No code in *that* PR was changed in response to the ruling; only this document and the index rows
  that point to it. The code change the ruling asked for is §10, and it is a separate commit.

---

## 10. What landed on 2026-12-01 (the clock half of Q22)

§2 is the tree at `97b4384`. This section is the map of the change that answers the review point
("A backend byte names a stream clock"), written so a reader can find each rule by file name
instead of re-deriving it. Two things are deliberately **not** here: a second ULI2 configuration,
and the rest of §2b's assumed-rate tail. Both are listed under "Still open" below.

### 10a. Four vocabularies, and which one owns what

| layer | where it is declared | what it states | what it must never do |
|---|---|---|---|
| **Stream clock** (a play rate) | `examples/album_player/src/clock_profiles.rs` — `C16384` = `c16384` → 16,384 Hz, `C32768` = `c32768` → 32,768 Hz; `ALL`, `DEFAULT`, `by_name`, `ACTIVE` | a **name** and the rate it names; `log2()`, `ticks_per_sample()` derived from that rate | be chosen by a codec; be spelled as a bare number in a config |
| **Chain shape** (a DMA/decoder contract) | `examples/album_player/src/geometry.rs` — `FLAC_SHAPE`, `ULI2_SHAPE` (`name`, `chunk_samples`, `frame_samples`, `lead_ms`, `prefill_ms`, `admissible_clocks`) | periods, frame size, lead and prefill depths, **and the clocks it has been measured at** — `&'static [&ClockProfile]` | state or imply a rate; admit a name that `clock_profiles::ALL` doesn't declare |
| **A build** | the pair: `ACTIVE_SHAPE` (`shape-uli2`, default FLAC) × `clock_profiles::ACTIVE` (`clock-c32768`, default `c16384`) | which shape is compiled at which clock — `ACTIVE_SHAPE.at(clock_profiles::ACTIVE)` | compile an unmeasured pair: `ChainShape::admits` is a `const` assert, so it fails to link |
| **Codec format profile** | `crates/uli-lite/src/format.rs` — `FormatProfile { name, sample_rate_hz, hop, seek_interval_frames }`, `DEFAULT_PROFILE` (`uli2-32768x512`), `PROFILES` | what *this codec build* decodes, and `describes(rate, hop)` for the check against a container | be the source of a container's rate field; be read as a claim that no other configuration is possible |
| **Container field** | `ULA2` header (`album.rs`), `ALBM1` header (`meta.rs`), `GAFP` header | the rate the bytes were made at — **read**, echoed in a refusal, compared with the declaring side | be validated against a codec constant, or be inferred from a backend byte |

The two admissible sets are one element each today (`FLAC_SHAPE` → `c16384`, `ULI2_SHAPE` →
`c32768`), per ruling 7: the rule is "only measured pairings", and the measurement set is what it
is. Growing it is a measurement, not an edit to a list — which is why the list is a list.

### 10b. Refusals, both sides, by name

| id | side | fires when | the repair the message names |
|---|---|---|---|
| `clock-missing` | bake | no `[out] clock` | declare a profile — the bake defaults nothing |
| `clock-unknown` | bake | `[out] clock` names no declared profile | the profile table names what exists |
| `clock-not-admissible` | bake | the declared clock exists but that chain never measured it | change the clock, or change the chain — the pairing table (`BACKEND_CLOCK_PROFILES`) names what is measured |
| `clock-rate-key` | bake | `[out] rate_hz` used as a clock declaration | say the name, not the number |
| (compile-time) | build | a shape paired with a clock it doesn't admit | *"...a chain shape with a clock that shape has never been measured at; the shape names the clocks it is admissible at, and `clock_profiles::ALL` names the clocks that exist"* |
| (compile-time, codec) | build | the selected **backend's codec** does not name this chain's clock and frame size — Q22's fourth term, added by W3.3 | *"this build links a backend whose codec does not name this chain: the clock profile, the chain shape and the codec's own admitted set are three separate declarations … the repair is to change one of the three flags, not to make any of them supply the others"* |
| `RateNotThisBuildProfile` | ROM, at parse | a manifest at a clock this binary doesn't play | re-bake for this profile, or build for that one — never a silent rate change |
| `BadBackend` | ROM, at parse | a backend byte outside the codec vocabulary | codec identity only — a backend byte is no longer able to produce a clock refusal |

`meta::stream_clock`, `RateNotProductClock`, `RateNotThisBuildClock` and the `[out] rate_hz` key are
gone: they were the same rule written twice because a backend byte could *supply* a second clock,
and ruling 5 removes that second clock. `ali2`-style self-contradiction
The self-contradicting manifest the old `backend-clock` row caught did not lose its refusal — it
moved to where the declaration is made, which is the only place a contradiction can be caught
before any bytes exist.

### 10c. What did not move

- `format::RATE`, `format::M`, `format::SEEK_INTERVAL` are still the names every measured figure is
  written against — they are now *projections* of `DEFAULT_PROFILE` rather than independent
  literals, with `BANDW * NBANDS == M` asserted so the projection can't drift from its own
  arithmetic. `uli-accept ULI_ACCEPT_ONLY=fast` byte-identical and `uli-frame-diff` identical on all
  24 frozen codings after the change; `make uli-test` green.
- Every product figure the geometry gate pins is unchanged: FLAC at `c16384` still derives
  `ticks_per_sample = 1024`, `period_cycles = 573440`, `ring_chunks = 36`, `prefill_chunks = 16`;
  ULI2 at `c32768` still `512 / 262144 / 16 / 8`. The chain shapes carry the same numbers as the old
  arm constants — they were already written in samples and ms, so the shape split moved **no
  arithmetic at all**.
- Asset bytes: re-baking `album.toml` after the change left `albm1.bin`, `art1.bin` and every
  `trackNN.gfp` byte-identical by SHA-256; the ULI2 bake still produces the same
  611,432 B / 3,073-frame stream as the 2026-11-28 record. Only `src/assets.rs` changed, and only by
  gaining `CLOCK_PROFILE` next to the same `RATE_HZ`.

### 10e. The fourth term: the codec is asked, not relied on (W3.3, 2026-12-02)

§10a's table has five rows and no row for the codec's *answer* to a configuration question, which
is why the defect this section records was invisible: until W3.3 there was only one codec in the
app, so "the codec at this chain" could not be wrong. Adding a second backend made it expressible,
and the mistake is a one-line feature change (`--features backend-uli2` on a tree whose chain is
still FLAC's, or `--features backend-flac` on a tree whose chain is the ULI2 one).

Two things were needed, and neither is a rate supplier:

- **A queryable set.** `uli_lite::format::admits_stream(sample_rate_hz, frame_samples) -> bool` is a
  `const fn` walking `PROFILES` with the same `FormatProfile::describes` the container check uses;
  `flac_lite::format::EncodeProfile::admits_stream(&self, …)` is the same predicate over
  `allowed_sample_rates_hz` × `allowed_blocksizes`. Both take two numbers and return a bool. No
  signature of that shape can hand a caller a rate, which is the property ruling 3 asks for and the
  reason `meta::stream_clock`/`BACKEND_CLOCK_HZ` had to go: they answered "what rate?" as well as
  "is this allowed?". Each crate holds its pair-wise query to its own manifest check with a grid
  test (rate × block size, five by four, comparing the two answers) rather than a table of expected
  results, so the two entry points cannot drift apart.
- **An assertion, not a selection.** `examples/album_player/src/backend/mod.rs` dispatches
  `codec_admits(clock_profiles::ACTIVE, geometry::FRAME_SAMPLES)` to the selected arm and asserts it
  as a `const _: ()`. Nothing consults the codec to *choose* the clock or the frame: those are
  `clock_profiles::ACTIVE` and `geometry::ACTIVE_SHAPE`, selected by their own features, and the
  codec is the fourth declaration that has to agree with them. `backend-stub` answers `true` and
  says why — it has no decoder, so it makes no claim, and the pairing is still `geometry`'s to
  refuse.

So a buildable configuration is the intersection of four declarations: the declared clock profiles,
the chain shape's admissible set, the codec's admitted set, and the hardware/playability rules the
chain already encodes. `make album-geometry-test` witnesses it negatively in **both** directions
(`--features backend-uli2` alone → the ULI2 codec at the FLAC chain; `--features
backend-flac,shape-uli2,clock-c32768` → the FLAC codec at the ULI2 chain), requires each failure to
name the rule, and requires the coherent triple (`backend-uli2,shape-uli2,clock-c32768`) to link,
because that is the combination W3.4 builds a ROM from — `--lib` only, and see §10g's note on the red
ROM main.

**What this does not do.** The admitted sets are unchanged and still one member each: this is a
refusal added around them, not a second configuration. §10f's tail and issue #218 are untouched, and
no ROM is built from the triple yet (W3.4).

### 10f. Still open, deliberately

- **§2b's tail, outside the album player.** `examples/flac_integration/src/product_play_main.rs` and
  `examples/uli_player/src/main.rs` (standalone players, not the album app), the `agb` mixer table
  under `make album-rom BACKEND=flac`, and every density/cycle figure in `RECORD.md`/`rd.rs`. §3's
  "the container already knows" test still fails at those sites. *Updated 2026-12-07 (§10h):* the
  album player's own sites are closed. `runtime.rs` no longer exists, and `scripts/uli_prep.py` now
  takes `--rate` from the bake.
- **Issue #218** — *derive the playback period from the declared clock*. `FLAC_SHAPE.chunk_samples =
  560` is `agb`'s `Frequency::buffer_size` for **32,768 Hz** on a chain that plays at 16,384. Ruling
  9 said stating the goal plus an issue is what was wanted; the number is kept, documented at its
  definition, and the defect is tracked off this change.
- **A second configuration for either chain.** `ChainShape::at()` already derives a well-formed
  geometry for unmeasured pairs (the geometry gate proves it and asserts the result *differs* from
  the measured one rather than pinning accidental numbers), but no pair joins an `admissible_clocks`
  set until it has been measured on hardware.

### 10g. Measured, 2026-12-01, this host

`make check` clean (both feature configurations) · bake `--self-test` PASS incl. the four clock legs ·
`make album-refusal-test` 6 · `make album-pack-check` **exit 0**, 56 + 6, all asset hashes unchanged ·
`make album-geometry-test` 8, incl. the two half-pair negative controls · `make album-seam-test` 68 ·
`make album-uli2-pack-check` **exit 0**, 6 + 13 under `--features shape-uli2,clock-c32768`, same
`ULA2` bytes as before · `make uli-test`, `uli-accept ULI_ACCEPT_ONLY=fast`, `uli-frame-diff`
unchanged. The skill's "What green looks like" carries the dated row.

**Measured 2026-12-02, this host (W3.3, §10e above).** `make album-uli2-bake` → the same 611,432 B
stream and 3,073-frame pin as 2026-11-28 (`int8=93cf196e`); `make album-uli2-seam-test` **exit 0, 12**
(the new arm's host leg, no corpus, no oracle); `make album-uli2-pack-check` **exit 0, 6 + 13** now
under `--no-default-features --features backend-uli2,shape-uli2,clock-c32768`;
`make album-geometry-test` **exit 0, 8** with the two new backend/chain negative controls and the
coherent-triple leg; `make album-seam-test` **69 + 12 + stub-only** (floor 68; the 12 are `album_ui_host`,
joined to that gate by UI-1d-a), `make album-pack-check` **exit 0,
56 + 6**, `make uli-test`, `make flac-test`, `make check` unchanged and green. The two codec-side
additions are covered where they live: `crates/uli-lite`'s `format_profile.rs` grew
`the_set_is_queryable_without_a_stream_and_supplies_nothing` (5 tests total) and `crates/flac-lite`'s
format module grew `the_profile_answers_a_configuration_question_exactly_as_it_answers_the_manifest_one`
(152 lib tests total). The cost row the new arm reports is U4's recorded gate total, re-derived in
the test from `geometry::PERIOD_CYCLES` rather than typed as a percentage.

**Re-measured 2026-12-03 on the merge of `main` past #217/#219/#221/#222** (the focus model, the
tracked previews, UI-4). The only file W3.3 and that batch both changed is the `Makefile`, and only
in its target list — `album-uli2-seam-test` beside `album-snapshots`/`album-preview-check`, resolved
as a union. Every gate above re-ran green on the merged tree with the same `611,432 B` /
3,073-frame / `int8=93cf196e` bake. Two counts move with the merge, and the numbers in this section
are the merged tree's: `album-seam-test` now runs a second suite (`album_ui_host`, 12 legs, joined to
that gate by UI-1d-a), and `album-pack-check` collects **56** (its floor message still says 55).

**Also recorded here because it is a build-state fact, not a codec fact:** `make album-rom` was
**red** on `main` from 2026-12-01 to 2026-12-04 — `Input::note_pass_cycles` read three
`#[cfg(feature = "input-replay")]` fields from an ungated method, and no album gate built the bin
(only `--lib`/`--test`), so the library linked while the ROM main did not. Closed as
`W3.4 step 0` (issue #224) in two landings: the ungated `input-replay` split was fixed on `main` by
`043b95a` (2026-12-03, from #223's branch), and the two halves that only a build at the ULI2 chain could
find — `MAX_BOUNDARY_FRAMES` pinned per shape, and `open_source` keying on any codec rather than
`backend-flac` alone — landed with the gate in #226, which compiles `--bin album-play` on the GBA target
for the default features **and** the ULI2 triple. "The coherent triple links" above
is now a claim about the bin as well as the library.

### 10h. W3.5: one config, and every downstream reader takes the clock from it (2026-12-07)

The caller's restatement, 2026-12-07: the per-codec clocks are **defaults**, and a ULI2 album at
16,384 Hz or a FLAC album at a faster clock are legitimate configurations that have not been
measured. New rates are not a target now, but **every mechanism must be written with a changing clock
in mind**: a clock-derived value is read from the config or computed downstream, never restated.
What that changed, in the PR that made ULI2 the product codec (#245):

- **One `album.toml` for both codecs.** `[out] clock` may be a per-codec table,
  `{ uli2 = "c32768", flac = "c16384" }`, documented inline as the codecs' defaults. `[out] backend`
  names the default codec, and `album_bake.py --backend` selects the arm. A selected codec with no
  entry is `clock-missing`, and every entry is checked whichever arm is baked.
- **The build reads the clock from the config.** One Cargo feature per profile, `clock-<name>`
  (`clock-c16384` is new; two at once is a compile error). The Makefile builds it from
  `album_bake.py --print-clock`, which runs the bake's own parser and checks. So the ROM's clock and
  its asset's clock come from the same line of `album.toml`, and no recipe names a clock for the
  product album. The ULI2 fixture gates and the geometry gate's pairing legs still spell
  `clock-c32768`, because their test files are compiled for exactly that pairing.
- **Gates read the period from the run.** `album-test` reads the period from the ROM's own
  `input: steady pass … period <N>c` line. It checks that period against the `album:` line's rate and
  the `armed:` line's `ticks/sample × samples` (the only constant is the 2²⁴ Hz CPU clock), and
  `album-uli2-test`'s 95 % limit is a share of that period. Each SKIPPED proof leg is justified by its
  own printed frames and cap, not by a frame count in the Makefile.
- **The encoders are told the rate.** The bake passes the declared rate as `uli_prep.py --rate` and
  `gafp_pack.py --rate`. Each refuses a rate its codec was not measured at, rather than resampling to
  the one it knows. The ULI2 encode cache key includes the rate.
- **Generalized asserts.** `geometry`'s "the other profile is refused" asserts walk
  `clock_profiles::ALL` instead of naming the other rate.

What is left is §10f's deliberate refusals: the one-member admissible sets in the bake, the chain
shapes and the two codecs. §11 is what it would take to grow each.

## 11. Roadmap: what a different clock would take, per codec (recorded 2026-12-07)

Neither is planned. This section exists so the work is scoped before anyone needs it, and so "the
clock is configurable" is not mistaken for "any clock will play". Both directions share the same
**mechanical** steps, because the mechanism is clock-agnostic since §10h:

1. Add the profile, if it is new, to `clock_profiles::ALL`, the bake's `CLOCK_PROFILES` and a
   `clock-<name>` feature.
2. Admit the pairing in three places: the chain shape's `admissible_clocks`, the bake's
   `BACKEND_CLOCK_PROFILES`, and the codec's own set (`uli_lite::format::PROFILES` /
   flac-lite's `allowed_sample_rates_hz`, plus `uli_prep.py`'s `ENCODER_RATES`).
3. Change the album's `[out] clock` entry. The build, the bake and the gates follow it.
4. Measure: `album-test` and `album-uli2-test` on both scripts, the memory gate, then hardware on two
   units. Record the new producer-frame row; `FrameCostModel` is a per-profile measurement and
   carries nothing over.

What differs is the codec work behind step 2.

### 11a. ULI2 at 16,384 Hz

The chain cost is the easy part: the same 512-sample frame spans twice as many CPU cycles (a 524,288 c
period instead of 262,144), so decode cost per period falls to about half. The work is in the codec:

- **The transform and bands.** `hop = 512` at 16,384 Hz is a 31 ms frame, twice the time span. The
  band partition (`NBANDS × BANDW = M`) and the trained tables were fitted to a 32 kHz spectrum whose
  top half is now gone. Either keep `M = 512` and re-fit the band edges and tables to 0–8 kHz, or halve
  `M` to keep the time resolution. Each is a codec-track decision with its own listening tests.
- **Seek and the container.** `seek_interval_frames = 256` becomes 8 s instead of 4 s. The
  `ULA2` header already carries the rate, and the reader checks it against a declared profile.
- **The encoder.** `crates/uli-enc`'s cost model, rate-distortion settings and the product density
  (`ULI2_BYTES_PER_SECOND`, 12,742 B/s) were all measured at 32 kHz. At half the samples per second
  the same density is twice the bits per sample, so the density should be re-chosen, not inherited.
- **Every recorded figure.** `RECORD.md`, the S7/S8 acceptance cells and the frame-diff codings are
  at 32,768 Hz. A second profile needs its own acceptance corpus and oracle comparison, or an
  explicit ruling that byte-exactness against the reference is only claimed at the default profile.
- **Why one would:** lower CPU (more UI headroom) and a smaller cart per minute, at an 8 kHz audio
  bandwidth.

### 11b. FLAC at a different clock

FLAC the format allows any rate. What restricts it is this project's measured profile and chain:

- **The chain period (issue #218).** `FLAC_SHAPE.chunk_samples = 560` is `agb`'s buffer size for
  32,768 Hz on a chain that plays at 16,384. At a new clock the period should be derived from the
  clock (ruling 9) before anything is measured, or every figure inherits the defect.
- **The decode budget.** FLAC's decode cost is per sample, so doubling the clock to 32,768 Hz roughly
  doubles the share of CPU it needs. The recorded worst frame is about 36 % of the CPU at 16,384 Hz, so
  about 72 % at 32,768 Hz before any UI. That is an estimate, not a measurement. It is the reason a
  faster FLAC clock is gated on making the decoder faster first. `gafp_pack.py` budgets every frame
  against `PRODUCT_CLOCK_HZ` and refuses a rate it has not measured, which is where that work would
  start.
- **The packer's profile.** flac-lite's `EncodeProfile` (`allowed_sample_rates_hz`, block sizes,
  `MEASURED_DECODE`) and `gafp_pack.py`'s cost table are 16,384 Hz rows. A new clock is new rows,
  measured on the target.
- **Why one would:** audio bandwidth of 16 kHz instead of 8 kHz, which is the main audible limitation
  of the current FLAC arm.
