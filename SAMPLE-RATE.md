# Sample-rate configuration — the clock ruling (Q22)

**Ruled 2026-12-01 and implemented (the clock half, same day; W3.3's fourth term 2026-12-02;
one-config/every-reader restatement 2026-12-07 as `#245`).** This file is the spec of what the
code does and the roadmap for a new clock. The deliberation that produced it, the line-by-line
inventory of assumed-rate sites at `97b4384`, and the dated gate rows are in git history.

Opened by the caller while reviewing PR #216 ("A backend byte names a stream clock"). The
ruling, in the caller's words: sample rates are **explicitly configured, never inferred from
the codec**; derived properties (periods, ticks, ring depths, byte budgets, frame counts) are
**computed or read from configuration, never assumed**; an incompatible rate is a **named
refusal**, not an inference; defaults are allowed but are never the only path.

## 1. The rules, as the code enforces them

1. **Declared, not derived.** `[out] clock` names a clock profile; the backend selector names a
   codec and supplies no clock. `meta::stream_clock` and `album_bake.py::BACKEND_CLOCK_HZ`
   (the backend→clock tables) were deleted with this ruling.
2. **Never assume a derived property.** A literal named for a derived quantity — a bare
   `262_144`, `573_440`, `12_742 B/s`, `samples/512` — is a bug of this class even when the
   number is currently right. `samples / hop + 1`, because frame 0 is the decoder's preroll.
   Since `#245`: the build reads its clock from the config (`album_bake.py --print-clock`
   drives the `clock-<name>` feature), `album-test` reads the period from the ROM's own
   `input:` line, the encoders get `--rate` from the bake, and geometry's cross-profile
   asserts walk `clock_profiles::ALL`.
3. **Incompatibility is a refusal with a named repair** (see the table in §2), never a
   supplied value. A queryable predicate — `admits_stream(rate, frame) -> bool` on both
   codecs — can never hand a caller a rate; that is why it replaced the supplier functions.
4. **Defaults exist and are not the only path.** The two product clocks (`uli2 → c32768`,
   `flac → c16384`) are the codecs' *defaults*, declared per codec in `album.toml`; the bake
   itself defaults nothing (`clock-missing`).
5. **One clock per album, ROM and build.** No runtime rate change; a manifest and its binary
   either agree (`RateNotThisBuildProfile`) or the ROM refuses at parse.
6. **A named clock profile is the declared object; a chain shape is a separate declaration.**
   What a build compiles is the pair, and only *measured* pairs are admissible
   (`ChainShape::admits` is a `const` assert — an unmeasured pair fails to link).
7. **A one-element admissible set is the honest answer today.** The set is the *shape* of the
   rule; joining a pair to it is a measurement (§4), not an edit.
8. **No new default mechanism.** Requiring `[out] clock` is sufficient; the build's default
   profile is the whole mechanism.
9. **The FLAC chain's period is a known defect, not a fact to defend.**
   `FLAC_SHAPE.chunk_samples = 560` is `agb`'s `Frequency::buffer_size` for 32,768 Hz on a
   chain that plays at 16,384. Tracked as issue **#218**; deriving the period from the
   declared clock must happen before any new FLAC clock is measured.

## 2. The five vocabularies, and the refusals

| layer | where it lives | states | never does |
|---|---|---|---|
| **Stream clock** | `examples/album_player/src/clock_profiles.rs` (`c16384`, `c32768`; `ALL`, `by_name`, `ACTIVE`) | a name, its rate, `log2()`, `ticks_per_sample()` | be chosen by a codec; be spelled as a bare number in a config |
| **Chain shape** | `examples/album_player/src/geometry.rs` (`FLAC_SHAPE`, `ULI2_SHAPE`: `chunk_samples`, `frame_samples`, `lead_ms`, `prefill_ms`, `admissible_clocks`) | the DMA/decoder contract, and the clocks it has been **measured at** | state or imply a rate |
| **A build** | the pair `ACTIVE_SHAPE × clock_profiles::ACTIVE` (features `shape-uli2`, `clock-c32768`) | which shape at which clock | compile an unmeasured pair — fails to link |
| **Codec format profile** | `uli_lite::format::DEFAULT_PROFILE` (`uli2-32768x512`), `flac_lite::format::EncodeProfile` | what this codec build decodes; `admits_stream(rate, frame)` | supply a rate; claim no other configuration is possible |
| **Container field** | `ULA2`, `ALBM1`, `GAFP` headers | the rate the bytes were made at — read, echoed in refusals | be validated against a codec constant, or inferred from a backend byte |

A buildable configuration is the intersection of four declarations: the clock profiles, the
chain's admissible set, the codec's admitted set (`backend/mod.rs` asserts `admits_stream` as
a `const`), and the chain's hardware rules. `make album-geometry-test` witnesses it negatively
in both directions (a ULI2 codec at the FLAC chain; the FLAC codec at the ULI2 chain — each
fails to link, naming the rule) and requires the coherent triple
(`backend-uli2,shape-uli2,clock-c32768`) to link.

| refusal id | side | fires when |
|---|---|---|
| `clock-missing` | bake | no `[out] clock` |
| `clock-unknown` | bake | the name is not a declared profile |
| `clock-not-admissible` | bake | the clock exists but that chain never measured it |
| `clock-rate-key` | bake | `[out] rate_hz` used as a clock declaration — say the name, not the number |
| `RateNotThisBuildProfile` | ROM, at parse | a manifest at a clock this binary doesn't play (repair: re-bake, or build the other arm) |
| (compile-time) | build | shape × clock, or codec × chain, not a measured pairing |

## 3. Prior rulings the clock design must not re-litigate

- **Q14 / the pitch ruling** (`flac-docs/history.md`): a stream is encoded at the rate it is
  played at. A 32,000 Hz asset on the 32,768 Hz clock is 1.024× fast, 41.06 cents — and
  **every digest in this repository is blind to it, because the samples are the same bytes**.
  Any multi-rate design keeps that failure impossible by construction.
- **Exactness.** `MIXER_TICK_HZ % RATE_HZ == 0` and `RATE_HZ == 1 << RATE_LOG2` are the
  no-divide design (`nodiv` is shift-based). "Any rate" is really "any rate that divides 2²⁴
  exactly", stated as a refusal with its reason.
- **Derived ratios change with the clock.** `PERIOD_CYCLES / VIDEO_PERIOD_CYCLES` is 2.04 at
  `c16384` and 0.93 at `c32768` (a feeder period shorter than a video frame). Every skip,
  redraw and slice budget in `ALBUM-PLAYER.md` §10 is priced per period and must be re-taken
  per clock, never copied.
- **Every recorded ULI2 figure is at 32,768 Hz / hop 512** (the percentages in
  `ULI2.md` → "Measured facts of record", the density, the acceptance matrix). A different
  configuration inherits none of them.

## 4. Roadmap: what a different clock would take

Neither direction is planned. The mechanism is clock-agnostic since `#245`; the shared
mechanical steps are:

1. Add the profile to `clock_profiles::ALL`, the bake's `CLOCK_PROFILES`, and a `clock-<name>`
   feature.
2. Admit the pairing in three places: the chain shape's `admissible_clocks`, the bake's
   `BACKEND_CLOCK_PROFILES`, and the codec's own set (`uli_lite::format::PROFILES` /
   flac-lite's `allowed_sample_rates_hz`, plus `uli_prep.py`'s `ENCODER_RATES`).
3. Change the album's `[out] clock` entry; the build, bake and gates follow it.
4. Measure: `album-test` / `album-uli2-test` on both scripts, the memory gate, hardware on two
   units. `FrameCostModel` is a per-profile measurement and carries nothing over.

What differs is the codec work behind step 2.

**ULI2 at 16,384 Hz.** The chain cost is the easy part (a 512-sample frame spans a 524,288-cycle
period; decode share roughly halves). The work is the codec: `hop = 512` at 16 kHz is a 31 ms
frame — the band partition (`NBANDS × BANDW = M`) and trained tables were fitted to a 32 kHz
spectrum, so re-fit the band edges or halve `M`; `seek_interval_frames = 256` becomes 8 s not 4;
the encoder's cost model and the product density (12,742 B/s) were measured at 32 kHz and
re-chosen, not inherited; a second profile needs its own acceptance corpus or an explicit
ruling that byte-exactness is claimed only at the default. *Why one would:* lower CPU, smaller
cart per minute, at 8 kHz audio bandwidth.

**FLAC at a different clock.** FLAC the format allows any rate; this project's measured profile
and chain do not. First fix #218 (derive the period from the clock), else every figure inherits
the defect. FLAC's decode cost is per sample: the recorded worst frame is ~36 % of the CPU at
16,384 Hz, so ~72 % at 32,768 Hz before any UI — an estimate, and the reason a faster FLAC
clock is gated on decoder speed first. `EncodeProfile` and `gafp_pack.py`'s cost table are
16,384 Hz rows; a new clock is new rows, measured on target. *Why one would:* 16 kHz audio
bandwidth — the main audible limitation of the FLAC arm.

## 5. Deliberately still open

- The one-member admissible sets, and the standalone players (`examples/flac_integration`,
  `examples/uli_player`) and `agb` mixer-table sites that still assume a clock — the album
  player's own sites are closed.
- Issue **#218** (derive the FLAC chain period from the declared clock).
- No pair joins an `admissible_clocks` set until it has been measured on hardware;
  `ChainShape::at()` already derives a well-formed geometry for unmeasured pairs (the geometry
  gate proves the result *differs* from the measured one rather than pinning accidental
  numbers).
