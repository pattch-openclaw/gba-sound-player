#!/usr/bin/env python3
"""Bake an album: config → per-track `GAFP` blobs → `ALBM1` → `src/assets.rs`.

The driver, never a second packer (ALBUM-PLAYER.md §9.0's tool table). Every
byte of audio is `scripts/gafp_pack.py`'s: this tool resolves the track list,
prepares each source into the product profile, shells to the packer with
`--master --emit-pin`, reads the packed container's own header back, and writes
the manifest the app reads. A non-zero exit from the packer is this tool's
refusal, with the child's message forwarded verbatim — the encode-profile guard
is *inherited*, not reimplemented.

Phase 1 (A3a) does exactly that and nothing else. The four refusals §9.0 names
are the whole verdict set, and they fire before any write lands:

  (a) a clock that is not declared, not a declared profile, or not a clock the chosen
      chain has been measured at (Q22 — the clock is declared, never derived from the
      backend);
  (b) frames outside the encode profile — inherited from `gafp_pack.py`, which
      refuses LPC at the product block size and closes its own audit before it
      writes;
  (c) `ALBM1`'s `n_samples` disagreeing with the packed container's
      `total_samples` (§4.3 rule 1: the manifest is authoritative, so the two
      files are cross-checked and a disagreement is a build failure);
  (d) the writer's own output re-read through the shipping reader
      (§4.3's `audit_blob` rule — `audit_blob` below is meta.rs's rule list at
      byte level, and the host gate parses the finished blob through meta.rs
      itself).

Phase 3 grows the same file: budget arithmetic, minutes-per-cart, `[art]`/`[viz]`
sections and the remaining §9 verdicts. It is never rewritten.

W3.2 adds the second backend, and the same driver shape holds: for
`backend = "uli2"` the child is `crates/uli-enc` (through `scripts/uli_prep.py`,
the repo's own source preparer) instead of `scripts/gafp_pack.py`, and *one* `ULA2`
album stream takes the place of N per-track blobs — W3.1's asset decision
(§4.3's W3.1 note). Refusal (b) then belongs to that encoder, and (c) is held
against the ULA2 container's own track table instead of a GAFP header. Neither path
makes an encode decision here: this tool owns the manifest, not the codec.

    make album-bake                      bake the tracked fixture
    make album-pack-check                bake twice + the four refusals + the host gate
    python3 scripts/album_bake.py --self-test
"""

from __future__ import annotations

import argparse
import hashlib
import io
import json
import math
import os
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import threading
import time
import tomllib
import tokenize
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import album_backdrop  # §8.1 R3: an authored picture into BG3 tiles, a map and a bank
import album_prep
import album_viz  # numpy is imported inside its functions, so an album without [viz] never loads it
import chrome_palette  # CHROME-ART-1: the spec's [chrome_palette] roles + the tracked .aseprite values
import chrome_patterns  # CHROME-ART-2: the [[chrome_pattern]] menu and the variants' skins
import chrome_icons  # CHROME-ART-3: the [[chrome_icon]] item drawings, baked into the chrome's OBJ atlas
from album_prep import (
    PRODUCT_CLOCK_HZ,
    Refusal,
    extract,
    fold,
    normalise,
    probe,
    read_tags,
)

# §5.5's fit verdict and §9.0's face rows read a declared face's own tables, so
# the tool that refuses `pitch-not-tileable` has to be able to open a .ttf. The
# import is guarded rather than required: §9.0's `face-not-resolvable` row says
# what an unresolvable face means, and that answer is better than a traceback in
# the middle of a bake. `pyftsubset` (the same package) is what makes §5.5a's cut.
try:
    from fontTools.ttLib import TTFont
except ImportError:  # pragma: no cover - the refusal says this out loud
    TTFont = None

REPO = Path(__file__).resolve().parent.parent
GAFP_PACK = REPO / "scripts" / "gafp_pack.py"
ALBUM_ART = REPO / "scripts" / "album_art.py"
DEFAULT_ALBUM = REPO / "examples" / "album_player" / "album.toml"

# --- ALBM1, pinned here and in src/meta.rs ----------------------------------
#
# Both files are written against ALBUM-PLAYER.md §4.3 independently; this half is
# the writer, and its job is to refuse rather than to be accommodating.
MAGIC = b"ALBM"
GAFP_MAGIC = b"GAFP"
VERSION = 2
HEADER_BYTES = 64
TRACK_BYTES = 40
MAX_TRACKS = 32
POOL_LIMIT = 0x1_0000
#: §6's bar grid is a number the *layout variant* declares — §6: "the choice
#: belongs to the layout variant … The bake computes the reciprocal from the
#: variant's declared width and cell count". It is not a constant of this file
#: any more: the bake reads it out of the variant it is baking for and passes it
#: to the reciprocal, the writer and the audit, so a variant that shipped a
#: 20-cell grid cannot get a 32-cell reciprocal written into its manifest. That
#: is the disagreement §9.0's 2a row `bar-cells-disagree` names, and the reason
#: the host's own check and the pack's reciprocal are two halves of one
#: invariant rather than two numbers.
#:
#: `BAR_CELLS_REGISTERED` survives only for §6's worked example and 2c's sampled
#: invariants, which were measured on the 32-cell grid. The arithmetic does not
#: care what the width is — that invariance *is* 2a's claim, which is why the
#: counts 2c samples (an argument about the number of samples) do not move with
#: the grid — so `--self-test` exercises both grids and says which is which.
BAR_CELLS_REGISTERED = 32
#: v2's two fold offsets: 44 is FNV over `table ‖ pool` (verified at boot), 60 is
#: FNV over the asset region (verified by the post-audio audit). 54..60 stay
#: reserved, so the header stays the documented 64 B.
STRUCTURE_FNV_AT = 44
ASSETS_FNV_AT = 60
#: The bounded content tripwire's spans, in bytes: the first 32 KiB and the last
#: 4 KiB of each track's blob. `src/meta.rs`'s `BOOT_PREFIX_BYTES` /
#: `BOOT_SUFFIX_BYTES` are the same pair, restated here because the writer and the
#: reader are written against §4.3 independently.
CONTENT_PREFIX_BYTES = 32 * 1024
CONTENT_SUFFIX_BYTES = 4 * 1024
ULI2_MAGIC = b"ULA2"

# --- the clock vocabulary, and which chains are measured at each clock --------

#: The clock profiles a config may declare, by name. These are the two profiles
#: `src/clock_profiles.rs` declares, restated because this tool cannot read Rust: the
#: names are what `[[out]] clock` takes and what `assets::CLOCK_PROFILE` carries, and
#: both pack gates compare the emitted name against the rate beside it, so a name and a
#: number cannot drift apart here (`the_generated_module_names_the_clock_it_baked_for`,
#: and the `clock-missing` / `clock-unknown` legs below). A **name** is what the config
#: speaks, because "16k" is ambiguous and a bare number invites the very inference Q22
#: forbids — the number is derived from the name, exactly as it is on the ROM side.
CLOCK_PROFILES = {"c16384": PRODUCT_CLOCK_HZ, "c32768": 32_768}
BACKENDS = {"stub": 0, "flac": 1, "uli2": 2}
BACKEND_BY_BYTE = {value: name for name, value in BACKENDS.items()}

#: The clock profiles each backend's **chain** has been measured at — the bake-side twin
#: of `ChainShape::admissible_clocks` in `src/geometry.rs`, and the same rule stated in
#: the other direction: the config refuses a pairing here, the build refuses it at compile
#: time. A decoder's rate capability is a constraint on the declaration and never a source
#: of one (Q22), which is why this table holds *sets* rather than one clock per backend —
#: and why each set has one member today: every ring, prefill, skip and slice figure in
#: `ALBUM-PLAYER.md` §7 and §10.2 is priced per period, so a new pairing is a
#: re-measurement. The set, not the member, is the shape of the rule.
BACKEND_CLOCK_PROFILES = {
    "stub": ("c16384",),
    "flac": ("c16384",),
    "uli2": ("c32768",),
}

# --- the ULI2 encode knobs (the encoder's contract, not the manifest's) --------

#: The product density, in the unit the encoder's `--budget` takes: bytes per second
#: of audio. `Makefile`'s `ULI_ALBUM_BUDGET` derives that figure once and for all —
#: "the reference album's budget (33,292,288 B) over its 2,612.815 s is 12,742 B/s",
#: scaled to whatever is being encoded — and every S8 acceptance cell was measured at
#: it. `ULA2`'s budget is for the **whole album** and the encoder spends it across
#: frames, so the bake states a density and derives the budget: an album of any length
#: then encodes at the product's rate rather than at a byte count that would mean
#: something different per album. (An earlier draft of this line carried `102_000` and
#: fed it to a bytes-per-second division: 816 kbit/s, eight times the product's
#: density, and the encode then saturated on the cycle cap instead of the budget. Same
#: figure as the asset recipe, in the asset recipe's unit, is the fix.)
ULI2_BYTES_PER_SECOND = 12_742
#: `[out] uli2_kbps` (RB-2, 2026-12-10): an album may ask for a **lower** density than the
#: product's, so a longer album fits the cart. Absent, the product density above is used and the
#: bake is byte-for-byte what it was. The bounds are not fidelity measurements (none exists below
#: the product density, `ULI2.md` "Capacity"), they are the edges of what the key may ask:
#: - the ceiling is the product density, because the hardware producer frame (90 % of the period,
#:   `make album-test`) was measured there, and more bits mean more coefficients to decode;
#: - the floor is a sanity bound, so a typo (`8` for `80`) is refused rather than encoded.
ULI2_KBPS_FLOOR = 32
#: The encode budget's unit is bytes; the key's is kbit/s (1,000 bits), as an encoder's is.
ULI2_KBPS_BYTES = 1000 // 8
#: The decode-cost ceiling the encoder's cycle model must stay under, as a
#: percentage of one playback period (`ULI2.md` U3; every S8 acceptance cell runs
#: `--cap 74`). It is an *estimate* the encoder reports, and this tool prints it —
#: the hardware measurement is W3.5's, not the bake's.
ULI2_CAP_PCT = 74
#: The one `ULA2` blob's name under the crate's generated `assets/` dir. Generated,
#: gitignored, and re-baked by the same command that writes `albm1.bin`.
ULI2_BLOB_NAME = "album.uli"

# --- ULA2, read back (never written by this tool) -----------------------------
#
#: Offsets as `crates/uli-lite/src/{format,album}.rs` parse them: an 88-byte album
#: header, then 24-byte track entries. The bake reads only what `ALBM1` records or
#: cross-checks — the same discipline as `read_container` for `GAFP`.
ULA2_HEADER_BYTES = 88
ULA2_TRACK_BYTES = 24
ULA2_RATE_AT = 8
ULA2_N_FRAMES_AT = 16
ULA2_N_SAMPLES_AT = 20
ULA2_N_TRACKS_AT = 24
ULA2_TRACKS_OFF_AT = 28
ULA2_EST_MAX_CYCLES_AT = 68
ULA2_EST_MEAN_CYCLES_AT = 72
ULA2_TRACK_START_AT = 0
ULA2_TRACK_SAMPLES_AT = 4
ULA2_HOP_AT = 12
#: The track entry's `skip` — the samples at the head of the preroll frame the format asks the
#: reader to drop because this track does not start on a frame boundary (`crates/uli-lite/src/album.rs`
#: reads it at entry offset 18, and `crates/uli-enc/src/plan.rs` writes it as `start_sample % hop`).
#: The app's chain never uses it: [`ULI2_CHUNK_SAMPLES`] padding makes every boundary a period, so a
#: non-zero `skip` in a baked album is a bug and `src/backend/uli2.rs` refuses it by name. Read it as
#: a **u16** (`_half`, as `album.rs`'s `u16_at` does): a `_word` here swallows the following
#: `title_off` and every boundary looks mid-period.
ULA2_TRACK_SKIP_AT = 18
#: One playback period for the ULI2 chain at the clock it is measured at, derived the way
#: `src/geometry.rs` derives it (`chunk_samples × MIXER_TICK_HZ / rate_hz`, and the chain
#: declares a 512-sample chunk): the denominator the encoder's cycle estimate is a
#: percentage *of*. Printed for the census, never written into the manifest.
MIXER_TICK_HZ = 16_777_216
ULI2_CHUNK_SAMPLES = 512
ULI2_PERIOD_CYCLES = ULI2_CHUNK_SAMPLES * (MIXER_TICK_HZ // CLOCK_PROFILES["c32768"])

FNV_OFFSET = 0x811C9DC5
FNV_PRIME = 0x01000193
MASK32 = 0xFFFFFFFF

#: R2's measured real-music bitrate on a 32 MiB cart (§14), the number the
#: census is quoted against. A comment, not a gate: Phase 3 compares for real.
R2_MINUTES_PER_CART = 12.3


class TrackConfig:
    """One `[[track]]`: its source, its optional window, its text."""
    def __init__(self, spec: dict, index: int) -> None:
        self.index = index
        self.file = str(spec.get("file", "")).strip()
        self.title = spec.get("title")
        self.artist = spec.get("artist")
        self.start_sample = spec.get("start_sample")
        self.end_sample = spec.get("end_sample")
        if not self.file:
            raise Refusal("config", f"[[track]] #{index} has no `file`")
        window = (self.start_sample, self.end_sample)
        if (window[0] is None) != (window[1] is None):
            raise Refusal(
                "config",
                f"[[track]] #{index} carries only one of start_sample/end_sample; a clip needs both",
            )
        if self.start_sample is not None:
            if not isinstance(self.start_sample, int) or not isinstance(self.end_sample, int):
                raise Refusal("config", f"[[track]] #{index}: start_sample/end_sample are integers")
            if self.end_sample <= self.start_sample:
                raise Refusal(
                    "config",
                    f"[[track]] #{index}: end_sample {self.end_sample} is not after start_sample {self.start_sample}",
                )

    def source(self) -> Path:
        """The source path, repo-root-relative like every other fixture path."""
        path = Path(self.file)
        return path if path.is_absolute() else REPO / path

    def window(self) -> tuple[int | None, int | None]:
        return (self.start_sample, self.end_sample)


def config_int(path: Path, field: str, value) -> int:
    """A config number that has to be an integer TOML value, refused by name.

    `int()` on a TOML float truncates silently, and on a string raises
    `ValueError` from somewhere in the reader; either way the message names
    Python's type instead of the config line that is wrong.
    """
    if isinstance(value, bool) or not isinstance(value, int):
        raise Refusal("config", f"{path}: {field} is {value!r}, an integer is required")
    return value


#: `[play] at_end`'s values (ALBUM-UI.md §7.5, `END`). The first is the default.
AT_END_VALUES = ("restart", "verdict")

#: `[viz]`'s fields (ALBUM-PLAYER.md §8.1). `cover_pulse` is `viz::Pulse` in the ROM, by name.
VIZ_KEYS = ("streams", "cover_pulse")
VIZ_PULSES = ("off", "subtle", "medium", "strong")
#: The scrolling backdrop's fields (§8.1 R3). `backdrop` names a picture in `assets/backgrounds/`
#: (`"none"`, the default, is no backdrop); the other two are named levels, `viz::Speed` and
#: `viz::Pulse` in the ROM, and only mean something with a backdrop.
VIZ_BACKDROP_KEYS = ("backdrop", "backdrop_speed", "backdrop_pulse", "backdrop_motion")
VIZ_SPEEDS = ("still", "slow", "normal", "fast")
#: How the backdrop moves (`viz::Motion`): `music` drifts at a speed `loud` sets and jolts on each
#: beat (R3 as first built); `steady` scrolls at one fixed rate while playing and a slower one while
#: not, both whole pixels per whole frames, so every step is the same size.
VIZ_MOTIONS = ("music", "steady")


def check_viz_streams(streams: list[str]) -> list[str]:
    """`[viz] streams`, validated by `album_viz.py`'s own rules and re-raised as the bake's refusal."""
    try:
        return album_viz.check_streams(streams)
    except album_viz.Refusal as exc:
        raise Refusal(exc.rule, exc.detail) from exc


def prepare_viz(config: "Config", sources: list[tuple[Path, int]]) -> dict | None:
    """The album's ALVZ1, or `None` when `[viz]` asked for nothing (and then nothing is analysed).

    `sources` are the prepared tracks in play order with the `n_samples` ALBM1 gives each, so the
    timeline is the manifest's own. The analysis is `album_viz.py`'s; this function owns only
    whether it runs.
    """
    if not config.viz_streams:
        return None
    try:
        album_viz.tick_shift_for(config.rate_hz)
        blob, report = album_viz.build(sources, config.rate_hz, config.viz_streams)
    except album_viz.Refusal as exc:
        raise Refusal(exc.rule, exc.detail) from exc
    return {
        "blob": blob,
        "bytes": len(blob),
        "sha256": hashlib.sha256(blob).hexdigest(),
        "streams": report["streams"],
        "n_ticks": report["n_ticks"],
        "tick_shift": report["tick_shift"],
        "album_samples": report["album_samples"],
        "report": album_viz.describe(report),
    }


class Config:
    """The `[album]` / `[[track]]` / `[out]` / `[layout]` / `[art]` / `[viz]` subset, as the bake reads it.

    `backend`, when given, selects the codec this bake produces and overrides `[out] backend`,
    which names the album's default. One `album.toml` serves every codec: the album is declared
    once, and only the clock is per codec (`[out] clock = { uli2 = "c32768", flac = "c16384" }`).
    """
    def __init__(self, path: Path, backend: str | None = None) -> None:
        self.path = path
        with open(path, "rb") as handle:
            try:
                doc = tomllib.load(handle)
            except tomllib.TOMLDecodeError as exc:
                raise Refusal("config", f"{path}: {exc}") from exc
        unknown = sorted(set(doc) - {"album", "track", "out", "layout", "art", "viz", "play"})
        if unknown:
            # D2: the bake reads these sections and no others. Ignoring the rest would make
            # `album.toml` a config that lies about what it controls. `[ui]` and `[game]` are
            # still refused here; `[viz]` is parsed since ALVZ1 (ALBUM-PLAYER.md §8).
            raise Refusal(
                "config-section",
                f"{path}: section(s) {', '.join(unknown)} are not part of Phase 1's "
                "[album]/[[track]]/[out] subset. §9.0 grows this file in Phase 3; "
                "until then a section the bake silently ignored is a config that lies.",
            )
        album = doc.get("album") or {}
        out = doc.get("out") or {}
        layout = doc.get("layout") or {}

        # §5.0, in one field: the config *selects* a variant and never produces
        # geometry. Anything else in this section would be an ad-hoc geometry
        # knob, which is the thing §5.0's band re-rule exists to forbid, so the
        # section has exactly one key and an unknown one is refused by name.
        for key in sorted(set(layout) - {"variant", "chrome"}):
            raise Refusal(
                "config",
                f"{path}: [layout] {key} is not a field of that section; `variant` and `chrome` are the "
                "only ones (§5.0: geometry is declared in layout_spec.toml, and album.toml selects)",
            )
        self.layout_variant = str(layout.get("variant") or "").strip()
        # CHROME-ART-2: which of the variant's declared skins to draw; absent = the variant's first.
        # Resolved against the spec in `layout_for` (`chrome-skin-unknown`), like `variant` is.
        chrome = layout.get("chrome", "")
        if not isinstance(chrome, str):
            raise Refusal("config", f"{path}: [layout] chrome is a skin id (a string)")
        self.layout_chrome = chrome.strip()

        # 2b PR-(4): the album's art data. The allow-list is the §9 example's keys; a
        # key the bake does not implement is refused rather than ignored, and the two
        # modes that are *legal in §7 but not this phase's* (`cover+breathe`, 8bpp)
        # are refused by name so a config cannot silently get a different picture.
        self.art = None
        art = doc.get("art") or {}
        if art:
            allowed = {"cover", "mode", "box", "palette_max", "bit_depth", "bleed", "dither"}
            extra = sorted(set(art) - allowed)
            if extra:
                raise Refusal("config", f"{path}: [art] {', '.join(extra)} is not a field of that section")
            mode = str(art.get("mode", "cover"))
            if mode == "cover+breathe":
                raise Refusal(
                    "config",
                    f"{path}: [art] mode cover+breathe is a per-frame palette cycle (§7) and lands with "
                    "the visualiser's cadence (Phase 4/AP-6), not 2b's event-paced surface",
                )
            if mode not in ("cover", "none"):
                raise Refusal("config", f"{path}: [art] mode {mode!r} is not one of none, cover")
            cover = str(art.get("cover", ""))
            if mode == "cover" and not cover:
                raise Refusal("config", f"{path}: [art] cover is required when mode = cover")
            palette_max = config_int(path, "[art] palette_max", art.get("palette_max", 15))
            if not 1 <= palette_max <= 15:
                raise Refusal("config", f"{path}: [art] palette_max {palette_max} is outside 1..=15")
            bit_depth = config_int(path, "[art] bit_depth", art.get("bit_depth", 4))
            if bit_depth != 4:
                raise Refusal(
                    "config",
                    f"{path}: [art] bit_depth {bit_depth} is the 8bpp alternative §7 rules a side-by-side "
                    "judged on a screen; this phase writes 4bpp only",
                )
            bleed = art.get("bleed", False)
            if not isinstance(bleed, bool):
                raise Refusal("config", f"{path}: [art] bleed must be a boolean")
            dither = str(art.get("dither", "bayer2"))
            if dither not in ("bayer2", "bayer4"):
                raise Refusal("config", f"{path}: [art] dither {dither!r} is not bayer2 or bayer4")
            box = str(art.get("box", "128x128"))
            try:
                box_w, box_h = (int(part) for part in box.lower().split("x", 1))
            except ValueError:
                raise Refusal("config", f"{path}: [art] box {box!r} is not WxH")
            self.art = {
                "mode": mode, "cover": cover, "palette_max": palette_max,
                "dither": dither, "bleed": bleed, "box_w": box_w, "box_h": box_h,
            }

        # ALVZ1 (ALBUM-PLAYER.md §8): the visualiser's timeline is opt-in. `[viz]` absent, or
        # `streams = []`, means no analysis runs and the album ships an empty blob, so an album that
        # does not want a visualiser pays no bake time and no cart bytes. Anything else in the
        # section is refused rather than ignored.
        viz = doc.get("viz") or {}
        for key in sorted(set(viz) - set(VIZ_KEYS) - set(VIZ_BACKDROP_KEYS)):
            raise Refusal("config", f"{path}: [viz] {key} is not a field of that section; "
                                    f"the fields are {', '.join(VIZ_KEYS + VIZ_BACKDROP_KEYS)}")
        streams = viz.get("streams", [])
        if not isinstance(streams, list) or not all(isinstance(s, str) for s in streams):
            raise Refusal("config", f"{path}: [viz] streams is a list of names, e.g. [\"loud\", \"beat\"]")
        self.viz_streams = check_viz_streams(streams)
        # §8.1 R3: the scrolling backdrop, the album's choice and off unless named. The picture is
        # read and checked by `prepare_backdrop` (it needs the variant's region); here only the
        # names: a level the ROM has no name for, or a level for a backdrop the album did not ask
        # for, is refused rather than ignored.
        backdrop = viz.get("backdrop", "none")
        if not isinstance(backdrop, str) or not backdrop:
            raise Refusal("viz-backdrop-unknown", f"{path}: [viz] backdrop is a picture's name, or \"none\"")
        speed = viz.get("backdrop_speed", "normal")
        backdrop_pulse = viz.get("backdrop_pulse", "off")
        if speed not in VIZ_SPEEDS:
            raise Refusal("viz-backdrop-unknown",
                          f"{path}: [viz] backdrop_speed {speed!r} is not one of {', '.join(VIZ_SPEEDS)}")
        if backdrop_pulse not in VIZ_PULSES:
            raise Refusal("viz-backdrop-unknown",
                          f"{path}: [viz] backdrop_pulse {backdrop_pulse!r} is not one of {', '.join(VIZ_PULSES)}")
        motion = viz.get("backdrop_motion", "music")
        if motion not in VIZ_MOTIONS:
            raise Refusal("viz-backdrop-unknown",
                          f"{path}: [viz] backdrop_motion {motion!r} is not one of {', '.join(VIZ_MOTIONS)}")
        if backdrop == "none":
            for key in ("backdrop_speed", "backdrop_pulse", "backdrop_motion"):
                if key in viz:
                    raise Refusal("viz-backdrop-unknown",
                                  f"{path}: [viz] {key} with no backdrop: name one with backdrop = \"<name>\" "
                                  "(a picture in assets/backgrounds/), or leave the key out")
        else:
            if not self.viz_streams:
                raise Refusal("viz-style-without-streams",
                              f"{path}: [viz] backdrop = {backdrop!r} with no streams: its drift follows "
                              "\"loud\". Add streams = [\"loud\", \"beat\"], or leave backdrop out")
            if backdrop_pulse != "off" and "beat" not in self.viz_streams:
                raise Refusal("viz-style-needs-beat",
                              f"{path}: [viz] backdrop_pulse = {backdrop_pulse!r} pulses on each beat, and "
                              f"streams {self.viz_streams} has no \"beat\"")
        self.viz_backdrop = None if backdrop == "none" else backdrop
        self.viz_backdrop_speed = speed
        self.viz_backdrop_pulse = backdrop_pulse
        self.viz_backdrop_motion = motion
        # §8.1 R1: the cover pulse, the album's choice. Off unless named.
        cover_pulse = viz.get("cover_pulse", "off")
        if cover_pulse not in VIZ_PULSES:
            raise Refusal("viz-style-unknown",
                          f"{path}: [viz] cover_pulse {cover_pulse!r} is not one of {', '.join(VIZ_PULSES)}")
        if cover_pulse != "off" and not self.viz_streams:
            raise Refusal("viz-style-without-streams",
                          f"{path}: [viz] cover_pulse = {cover_pulse!r} with no streams: nothing would drive "
                          "it. Add streams = [\"loud\", \"beat\"], or leave cover_pulse out")
        if cover_pulse != "off" and "beat" not in self.viz_streams:
            raise Refusal("viz-style-needs-beat",
                          f"{path}: [viz] cover_pulse = {cover_pulse!r} pulses on each beat, and streams "
                          f"{self.viz_streams} has no \"beat\"")
        self.viz_cover_pulse = cover_pulse

        self.title = str(album.get("title", ""))
        self.artist = str(album.get("artist", ""))
        self.year = config_int(path, "[album] year", album.get("year", 0))
        if not self.title:
            raise Refusal("config", f"{path}: [album] title is required")
        if not 0 <= self.year <= 0xFFFF:
            raise Refusal("config", f"{path}: [album] year {self.year} does not fit ALBM1's u16")
        # RB-1.2(a), ruled 2026-12-07 (ALBUM-PLAYER.md §9.2 RB-β, Q23): a **test album** declares
        # `fixture = true`, and only a test album must have tracked sources — its provenance is what
        # lets a clone re-run the gates. A generated album brings its own assets, which are never
        # tracked, so the default is false and `prepare_art` accepts any cover that exists.
        fixture = album.get("fixture", False)
        if not isinstance(fixture, bool):
            raise Refusal("config", f"{path}: [album] fixture is true or false, not {fixture!r}")
        self.fixture = fixture

        # `END` (ALBUM-UI.md §7.5, ruled 2026-12-10): what the ROM does when the record ends.
        # `restart` (the default) returns a listener to the boot screen; `verdict` is the gate
        # ROMs' PASSED/FAILED screen, and the tracked test albums declare it.
        play = doc.get("play") or {}
        if not isinstance(play, dict):
            raise Refusal("config", f"{path}: [play] is a table")
        unknown_play = sorted(set(play) - {"at_end"})
        if unknown_play:
            raise Refusal("config", f"{path}: [play] key(s) {', '.join(unknown_play)} are not read; "
                          "the table has one key, at_end")
        self.at_end = play.get("at_end", "restart")
        if self.at_end not in AT_END_VALUES:
            raise Refusal("play-at-end-unknown",
                          f"{path}: [play] at_end {self.at_end!r} is not one of {', '.join(AT_END_VALUES)} "
                          "(restart returns to the boot screen; verdict shows PASSED/FAILED)")

        # RB-1.2(b), RB-γ: `[out] rom` was read and then dropped, and since W3.5 one config writes a
        # different ROM per codec, so no single string could be true. The artifact's name is the
        # build's (the Makefile's, or the generator's `build/<slug>.gba`). The key is refused by name
        # rather than ignored, because an ignored key is a config that lies about its artifact.
        if "rom" in out:
            raise Refusal(
                "out-rom-key",
                f"{path}: [out] rom is not a config key. The ROM's name is the build's: the "
                "Makefile's for the test albums, album-generator/build/<slug>.gba for a generated "
                "album. Delete the line (ALBUM-PLAYER.md §9.2, RB-γ).",
            )
        declared_backend = str(out.get("backend", "flac"))
        self.backend = backend or declared_backend
        clock_decl = out.get("clock", "")
        self.cart_bytes = config_int(path, "[out] cart_bytes", out.get("cart_bytes", 33554432))
        # `[out] uli2_kbps`: the ULI2 encode density, checked whichever arm is baked (a typo in
        # the arm this bake does not build still fails, as the clock table's entries do). The
        # FLAC arm is lossless and has no density, so it reads nothing from it.
        self.uli2_kbps: int | None = None
        self.uli2_bytes_per_second = ULI2_BYTES_PER_SECOND
        if "uli2_kbps" in out:
            kbps = config_int(path, "[out] uli2_kbps", out["uli2_kbps"])
            product_kbps = ULI2_BYTES_PER_SECOND * 8 / 1000
            if kbps * ULI2_KBPS_BYTES > ULI2_BYTES_PER_SECOND:
                raise Refusal(
                    "uli2-kbps-above-product",
                    f"{path}: [out] uli2_kbps = {kbps} is above the product density "
                    f"({product_kbps:.1f} kbit/s). The ULI2 decoder's per-frame cost on the GBA was "
                    "measured at the product density; more bits than that is unmeasured CPU. Delete "
                    "the line to encode at the product density.",
                )
            if kbps < ULI2_KBPS_FLOOR:
                raise Refusal(
                    "uli2-kbps-below-floor",
                    f"{path}: [out] uli2_kbps = {kbps} is below {ULI2_KBPS_FLOOR} kbit/s. The key "
                    "is in kbit/s (the product is about 102); a value this low is refused as a "
                    "probable typo.",
                )
            self.uli2_kbps = kbps
            self.uli2_bytes_per_second = kbps * ULI2_KBPS_BYTES

        if self.backend not in BACKENDS:
            raise Refusal(
                "backend",
                f"{path}: backend {self.backend!r}, known selectors are "
                f"{sorted(BACKENDS)} (§4.2b: one backend per ROM, chosen at build time)",
            )
        if self.backend == "stub":
            raise Refusal(
                "backend",
                f"{path}: backend {self.backend!r} has no bytes to pack; the stub arm is "
                "the app's synthetic source, not something a bake produces (§4.2b)",
            )

        # Q22: the clock is **declared**, and there is no default for it here (rule 4).
        # `clock-missing` is the refusal that makes that true rather than a comment: a
        # bake that quietly produced a 16,384 Hz album for a config that never named one
        # would put this tool back in the position `SAMPLE-RATE.md` §1 rule 3 describes —
        # supplying the rate rather than recording one.
        if "rate_hz" in out:
            raise Refusal(
                "clock-rate-key",
                f"{path}: [out] rate_hz is not a config key. Declare the clock by name — "
                f"[out] clock = \"c16384\" or \"c32768\". A bare number is what let a clock be "
                "inferred from a backend in the first place (Q22).",
            )
        # The clock is declared in one of two shapes, and both are a declaration:
        #   clock = "c32768"                              — the clock of `[out] backend` only;
        #   clock = { uli2 = "c32768", flac = "c16384" }  — one clock per codec the album bakes for.
        # The table is what lets one `album.toml` serve both arms (W3.5) without a codec
        # supplying its own rate: each entry is named in the file, and a codec with no entry
        # is `clock-missing`, exactly as a config with no clock at all.
        if isinstance(clock_decl, dict):
            clocks = {str(codec): str(name) for codec, name in clock_decl.items()}
        elif clock_decl:
            clocks = {declared_backend: str(clock_decl)}
        else:
            clocks = {}
        for codec in clocks:
            if codec not in BACKENDS or codec == "stub":
                raise Refusal(
                    "backend",
                    f"{path}: [out] clock names a clock for {codec!r}, which is not a codec a "
                    f"bake produces ({sorted(set(BACKENDS) - {'stub'})})",
                )
        if not clocks:
            raise Refusal(
                "clock-missing",
                f"{path}: [out] clock is required. The clock is not derived from the "
                f"{self.backend!r} backend, and this tool does not default one; the album "
                "declares it by name.",
            )
        if self.backend not in clocks:
            raise Refusal(
                "clock-missing",
                f"{path}: [out] clock declares {sorted(clocks)} and this bake selects "
                f"{self.backend!r}. The clock is not derived from the backend; declare one per "
                f"codec, e.g. [out] clock = {{ {self.backend} = \"…\" }} (Q22).",
            )
        # Every entry is checked, not only the selected one, so a typo in the arm this bake
        # does not build still fails on the bake that does.
        for codec, name in clocks.items():
            if name not in CLOCK_PROFILES:
                raise Refusal(
                    "clock-unknown",
                    f"{path}: clock {name!r} ({codec}) is not a declared profile "
                    f"({sorted(CLOCK_PROFILES)}). A rate no part of the product was measured at is "
                    "not something a config line can invent (Q22).",
                )
            if name not in BACKEND_CLOCK_PROFILES[codec]:
                # The pairing refusal: a clock that exists, named by a chain that has never
                # been run at it. Nothing here supplies what it *should* have been.
                raise Refusal(
                    "clock-not-admissible",
                    f"{path}: clock {name!r} ({CLOCK_PROFILES[name]} Hz) is a declared "
                    f"profile, but the {codec!r} chain is measured at "
                    f"{list(BACKEND_CLOCK_PROFILES[codec])}. Ring, prefill, skip and slice "
                    "figures are priced per period, so a new pairing is a measurement, not a "
                    "configuration (Q22, `src/geometry.rs::ChainShape::admissible_clocks`).",
                )
        self.clock = clocks[self.backend]
        self.rate_hz = CLOCK_PROFILES[self.clock]

        tracks = doc.get("track") or []
        if not 1 <= len(tracks) <= MAX_TRACKS:
            # §9.0's `over-track-count` row, re-homed to this tool by 2b PR-(1). It was
            # `track-count` in Phase 1 — the refusal existed, the register row had no
            # owner — and the re-homing is where it gets its register name. The ceiling is
            # ALBM1's own u8 track count, not a taste call: §4.3's header carries it.
            raise Refusal(
                "over-track-count",
                f"{path}: {len(tracks)} tracks, ALBM1 carries 1..{MAX_TRACKS} (§9.0's over-track-count, "
                "re-homed from Phase 3 by 2b PR-(1): a manifest that cannot name its tracks is not a "
                "budget verdict, it is a writer that will truncate)",
            )
        self.tracks = [TrackConfig(spec, index) for index, spec in enumerate(tracks)]


# --- the child: gafp_pack.py ------------------------------------------------


def pack_track(wav: Path, gfp: Path, pin: Path, index: int, rate_hz: int = PRODUCT_CLOCK_HZ) -> str:
    """Ask the shipped packer for one blob and its pin; forward any refusal.

    `rate_hz` is the album's declared clock, passed as `--rate` so the packer is told the stream's
    rate rather than falling back on its own default; the packer refuses a rate its profile was not
    measured at.

    Never `--allow-lpc`, `--allow-unmeasured` or `--allow-over-budget`: a
    relaxation here would be the bake quietly widening the product profile, and
    the point of driving the packer is that this tool owns no encode decision.

    The child prints profile refusals to stdout and usage failures to
    stderr; `stderr or stdout` is `gafp_pack.py`'s own `run()` idiom, so the
    forwarded detail is always the child's message and never a summary of it.
    """
    cmd = [
        sys.executable,
        str(GAFP_PACK),
        "--master",
        "--emit-pin",
        str(pin),
        "--rate",
        str(rate_hz),
        str(wav),
        str(gfp),
    ]
    proc = subprocess.run(cmd, capture_output=True, text=True)
    if proc.returncode != 0:
        detail = (proc.stderr or proc.stdout).strip()
        raise Refusal(
            "encode-profile",
            f"gafp_pack.py refused track {index} (exit {proc.returncode}): {detail}",
        )
    return proc.stdout


def read_container(path: Path) -> dict:
    """The packed `GAFP` container's own header — re-read, never remembered.

    `ALBM1` records `rate_hz`, `frames`, `max_fixed_order` and the track's
    length from THIS header (§4.3 rule 1: the cross-check is between two files,
    not between the writer and itself).
    """
    data = path.read_bytes()
    if len(data) < 26:
        raise Refusal("container", f"{path}: {len(data)} bytes is shorter than a GAFP header")
    if data[0:4] != GAFP_MAGIC:
        raise Refusal("container", f"{path}: magic is {data[0:4]!r}, not GAFP")
    # Only the four fields ALBM1 records are read back: the rest of GAFP's
    # header (channels, depth, block size) is the packer's own contract, and
    # this tool re-stating it would be a second opinion, not a cross-check.
    return {
        "rate_hz": struct.unpack_from("<I", data, 10)[0],
        "total_samples": struct.unpack_from("<Q", data, 14)[0],
        "frames": struct.unpack_from("<H", data, 22)[0],
        "max_fixed_order": data[7],
    }


def check_sample_agreement(index: int, prepared_samples: int, container: dict) -> None:
    """Refusal (c): §4.3 rule 1, between the prepared source and the container."""
    if container["total_samples"] != prepared_samples:
        raise Refusal(
            "manifest-samples",
            f"track {index}: the prepared source has {prepared_samples} samples, the packed "
            f"container reports {container['total_samples']} — §4.3 rule 1 refuses on "
            "disagreement rather than letting the manifest and the blob drift",
        )


# --- the other child: the ULI2 encoder (W3.2) --------------------------------
#
#: The two host binaries the ULI2 path drives are cargo build outputs. They are
#: *resolved*, never copied into the tree, and the paths come from the same
#: variables the ULI asset targets use — the Makefile knows the host triple, this
#: file does not, and a Python guess at a `target/` directory is how a bake ends up
#: reading a stale binary from another build.
ULI_PREP = REPO / "scripts" / "uli_prep.py"


def uli2_tools() -> tuple[Path, Path, Path]:
    """The encoder, the pin generator and the per-track fold tool, refused by name if not built.

    Same posture as `pack_track`: a missing or failing child is this tool's refusal
    with the child's own words, not a silent fallback to another encoder.
    """
    enc = os.environ.get("ULI_ENC_BIN", "").strip()
    pin = os.environ.get("ULI_PIN_BIN", "").strip()
    fold = os.environ.get("ULI_FOLD_BIN", "").strip()
    if not enc or not pin or not fold:
        raise Refusal(
            "uli2-tool",
            "ULI2 bake needs ULI_ENC_BIN, ULI_PIN_BIN and ULI_FOLD_BIN in the environment — "
            "`make uli-enc-build uli-pin-tool` builds all three and `make album-uli2-bake` "
            "passes them (the paths are cargo outputs under a host-triple target dir, "
            "which this tool deliberately does not guess)",
        )
    resolved = {}
    for name, value in (("ULI_ENC_BIN", enc), ("ULI_PIN_BIN", pin), ("ULI_FOLD_BIN", fold)):
        # The Makefile's values are repo-relative (that is where it runs); a bake run
        # from elsewhere should still find them, and a missing one is still a named
        # refusal rather than a path guess.
        path = Path(value)
        if not path.is_absolute():
            path = REPO / path
        if not path.is_file():
            raise Refusal(
                "uli2-tool",
                f"{name} = {value} is not a file — run `make uli-enc-build uli-pin-tool` first",
            )
        resolved[name] = path
    return resolved["ULI_ENC_BIN"], resolved["ULI_PIN_BIN"], resolved["ULI_FOLD_BIN"]


#: The encoder's CPU time per second of album audio, for the encode's progress bar: the bar is
#: "CPU the encoder has used / CPU this album should need", read from outside the process, so the
#: encoder, the prep scripts and the encode cache's key are untouched. CPU time (not wall time)
#: is what makes it machine-neutral: more cores spend it faster, and the ETA follows. Measured
#: 2026-12-11 on a 2-minute clip of the tracked album at the product density, uncached, 4 vCPUs:
#: 301 s of CPU for 120 s of audio (2.51), 94 s of wall time (0.79 s a second of audio).
ULI2_ENCODE_CPU_PER_AUDIO_SECOND = 2.5
#: The same run kept 3.2 of its 4 cores busy (301 / 94), when the training pass was still
#: single-threaded; it is parallel since `perf(uli-enc)`, so this share is now a cautious one.
#: The up-front estimate assumes it of min(cores, threads).
ULI2_ENCODE_CORE_SHARE = 0.8


def encode_estimate(audio_seconds: float, threads: int) -> float:
    """Wall seconds a first encode should take on this machine: the measured CPU per second of
    audio over the cores the encoder can keep busy. An estimate; the live bar measures the real one."""
    cores = min(os.cpu_count() or 1, max(1, threads))
    return audio_seconds * ULI2_ENCODE_CPU_PER_AUDIO_SECOND / (cores * ULI2_ENCODE_CORE_SHARE)
#: How often the live status line is redrawn, and how often a non-terminal log gets a line.
PROGRESS_TICK_S = 1.0
PROGRESS_LOG_EVERY_S = 60.0


def _clock(seconds: float) -> str:
    whole = max(0, int(seconds))
    hours, rest = divmod(whole, 3600)
    return f"{hours}:{rest // 60:02d}:{rest % 60:02d}" if hours else f"{rest // 60}:{rest % 60:02d}"


def _cpu_seconds(pid: int) -> float | None:
    """A running process's CPU time so far, all threads: `/proc` on Linux, `ps` elsewhere (macOS)."""
    try:
        fields = Path(f"/proc/{pid}/stat").read_text().rsplit(")", 1)[1].split()
        return (int(fields[11]) + int(fields[12])) / os.sysconf("SC_CLK_TCK")
    except (OSError, IndexError, ValueError):
        pass
    try:
        out = subprocess.run(["ps", "-o", "time=", "-p", str(pid)], capture_output=True, text=True).stdout.strip()
    except OSError:
        return None
    if not out:
        return None
    days, _, clock = out.rpartition("-")
    seconds = 0.0
    for part in clock.split(":"):
        seconds = seconds * 60 + float(part)
    return seconds + (int(days) * 86400 if days else 0)


class _Status:
    """One live status line under a long child process. On a terminal it is redrawn in place every
    `PROGRESS_TICK_S`; into a log it is a plain line every `PROGRESS_LOG_EVERY_S`. It only ever
    *adds* lines: the child's own report is printed after it exits, exactly as before."""

    def __init__(self, what: str, describe) -> None:
        self.what = what
        self.describe = describe  # (pid, elapsed seconds) -> the status text
        self.tty = sys.stdout.isatty()
        self.stop = threading.Event()
        self.shown = False

    def run(self, proc: subprocess.Popen) -> None:
        start = time.monotonic()
        last_log = start
        while not self.stop.wait(PROGRESS_TICK_S):
            elapsed = time.monotonic() - start
            text = self.describe(proc.pid, elapsed)
            if self.tty:
                width = shutil.get_terminal_size((100, 20)).columns - 1
                sys.stdout.write("\r\033[K" + f"  {self.what}: {text}"[:width])
                sys.stdout.flush()
                self.shown = True
            elif time.monotonic() - last_log >= PROGRESS_LOG_EVERY_S:
                last_log = time.monotonic()
                print(f"album_bake: progress: {self.what}: {text}", flush=True)

    def clear(self) -> None:
        self.stop.set()
        if self.shown:
            sys.stdout.write("\r\033[K")
            sys.stdout.flush()


def _bar(fraction: float, width: int = 24) -> str:
    filled = int(round(max(0.0, min(1.0, fraction)) * width))
    return "[" + "#" * filled + "-" * (width - filled) + "]"


def encode_status(audio_seconds: float):
    """The encode's status: a bar from the encoder's CPU time against what this album should need,
    and an ETA from the rate it is being spent at. Held below 100 % until the encoder exits, since
    the expected figure is an average, not a promise."""
    expected = max(1.0, audio_seconds * ULI2_ENCODE_CPU_PER_AUDIO_SECOND)

    def describe(pid: int, elapsed: float) -> str:
        cpu = _cpu_seconds(pid)
        if cpu is None:
            return f"encoding · {_clock(elapsed)} elapsed"
        fraction = min(cpu / expected, 0.99)
        text = f"{_bar(fraction)} {fraction * 100:3.0f}% · {_clock(elapsed)} elapsed"
        if elapsed >= 20 and cpu > 0:
            left = (expected - cpu) / (cpu / elapsed)
            text += f" · about {_clock(left)} left" if left > 0 else " · finishing"
        else:
            text += " · estimating time left"
        return text
    return describe


def prep_status(prep_dir: Path, n_tracks: int):
    """Resampling's status: `uli_prep.py` saves one `prep_tmp/NN.npy` per finished track."""
    seen = [0]

    def describe(_pid: int, elapsed: float) -> str:
        done = len(list((prep_dir / "prep_tmp").glob("*.npy"))) if (prep_dir / "prep_tmp").is_dir() else 0
        seen[0] = max(seen[0], done)
        if seen[0] >= n_tracks:
            return f"{_bar(1.0)} {n_tracks}/{n_tracks} tracks · joining them · {_clock(elapsed)} elapsed"
        return f"{_bar(seen[0] / max(1, n_tracks))} {seen[0]}/{n_tracks} tracks · {_clock(elapsed)} elapsed"
    return describe


def elapsed_status(doing: str):
    return lambda _pid, elapsed: f"{doing} · {_clock(elapsed)} elapsed"


def _forward(cmd: list[str], what: str, status=None) -> str:
    """Run a child, echo its report indented, and turn a non-zero exit into a refusal. With
    `status`, a live status line shows while it runs (`_Status`); the report is unchanged."""
    proc = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    ticker = None
    if status is not None:
        line = _Status(what, status)
        ticker = threading.Thread(target=line.run, args=(proc,), daemon=True)
        ticker.start()
    try:
        stdout, stderr = proc.communicate()
    finally:
        if ticker is not None:
            line.clear()
            ticker.join()
    proc = subprocess.CompletedProcess(cmd, proc.returncode, stdout, stderr)
    detail = (proc.stdout or "") + (proc.stderr or "")
    for line in detail.splitlines():
        if line.strip():
            print(f"  {what}: {line}")
    if proc.returncode != 0:
        raise Refusal(
            "uli2-encode",
            f"{what} exited {proc.returncode}: "
            f"{(proc.stderr or proc.stdout).strip() or 'no output'}",
        )
    return detail


def read_ula2_album(path: Path) -> dict:
    """The finished `ULA2` album's own header and track table — re-read, never remembered.

    `ULI2_MAGIC` and the offsets are `crates/uli-lite/src/{format,album}.rs`'s, and
    the decoder refuses this blob too if it is malformed; reading it here is the
    bake's half of §4.3 rule 1 (the cross-check is between two files, never between
    the writer and itself). Only what `ALBM1` records or cross-checks is read back.
    """
    data = path.read_bytes()
    if len(data) < ULA2_HEADER_BYTES:
        raise Refusal(
            "container",
            f"{path}: {len(data)} bytes is shorter than a {ULA2_HEADER_BYTES}-byte ULA2 album header",
        )
    if data[0:4] != ULI2_MAGIC:
        raise Refusal("container", f"{path}: magic is {data[0:4]!r}, not ULA2")
    n_tracks = _word(data, ULA2_N_TRACKS_AT)
    tracks_off = _word(data, ULA2_TRACKS_OFF_AT)
    if tracks_off + n_tracks * ULA2_TRACK_BYTES > len(data):
        raise Refusal(
            "container",
            f"{path}: {n_tracks} track entries at {tracks_off} are not inside {len(data)} bytes",
        )
    entries = [
        (_word(data, tracks_off + i * ULA2_TRACK_BYTES + ULA2_TRACK_START_AT),
         _word(data, tracks_off + i * ULA2_TRACK_BYTES + ULA2_TRACK_SAMPLES_AT),
         _half(data, tracks_off + i * ULA2_TRACK_BYTES + ULA2_TRACK_SKIP_AT))
        for i in range(n_tracks)
    ]
    return {
        "rate_hz": _word(data, ULA2_RATE_AT),
        "hop": _word(data, ULA2_HOP_AT),
        "n_frames": _word(data, ULA2_N_FRAMES_AT),
        "total_samples": _word(data, ULA2_N_SAMPLES_AT),
        "n_tracks": n_tracks,
        "tracks": entries,
        "est_max_cycles": _word(data, ULA2_EST_MAX_CYCLES_AT),
        "est_mean_cycles": _word(data, ULA2_EST_MEAN_CYCLES_AT),
        "bytes": len(data),
    }


def check_ula2_agreement(config: Config, prepared: list[int], ula2: dict) -> None:
    """Refusal (c) for the one-stream backend: the container's table vs the prepared sources.

    `ULI2.md`'s corpus rule and §4.3 rule 1 are the same discipline in two
    documents: the track boundaries are what the *config* asked for, the prepared
    WAVs are an independent statement of each length, and the container's own track
    table is a third. All three have to say one thing, or the manifest is a story
    about an album the blob does not contain. The prepared lengths are the **padded**
    ones (`pad_to_period`), so what the config asked for is honoured as its audio plus a
    printed amount of trailing silence — and that same padding is what the whole-period
    check below can then hold the container to.
    """
    if ula2["rate_hz"] != config.rate_hz:
        raise Refusal(
            "rate",
            f"the ULA2 container declares {ula2['rate_hz']} Hz, the config declares "
            f"{config.rate_hz} Hz for backend {config.backend!r} (Q14)",
        )
    if ula2["hop"] != ULI2_CHUNK_SAMPLES:
        raise Refusal(
            "hop",
            f"the ULA2 container encodes a {ula2['hop']}-sample frame, this chain's period is "
            f"{ULI2_CHUNK_SAMPLES} samples (`ULI2_CHUNK_SAMPLES`, the number `pad_to_period` pads "
            f"against and `src/geometry.rs` declares for the `uli2` shape) — a whole-period boundary "
            f"is only whole-period if those two are one number",
        )
    if ula2["n_tracks"] != len(config.tracks):
        raise Refusal(
            "track-timeline",
            f"the ULA2 container names {ula2['n_tracks']} tracks, the config names "
            f"{len(config.tracks)} — the prepared album is not the album asked for",
        )
    if sum(prepared) != ula2["total_samples"]:
        raise Refusal(
            "manifest-samples",
            f"the prepared sources are {sum(prepared)} samples, the ULA2 container reports "
            f"{ula2['total_samples']} — §4.3 rule 1 refuses on disagreement rather than "
            "letting the manifest and the blob drift",
        )
    cursor = 0
    for index, want in enumerate(prepared):
        got_start, got_len, got_skip = ula2["tracks"][index]
        if (got_start, got_len) != (cursor, want):
            raise Refusal(
                "manifest-samples",
                f"track {index}: the ULA2 track table says {got_start}+{got_len} samples, the "
                f"prepared source is {cursor}+{want} — one stream is not one album unless its "
                "boundaries are the ones the config asked for",
            )
        # The rule `pad_to_period` exists to establish, checked on the container rather than assumed
        # from the padding: the app's chain plays whole periods and `src/backend/uli2.rs` refuses a
        # track that does not begin and end on one. A bake that produced a mid-period boundary has a
        # broken pad, and that belongs here rather than at the first `start_track` on hardware.
        if (got_skip or got_start % ULI2_CHUNK_SAMPLES
                or (got_start + got_len) % ULI2_CHUNK_SAMPLES):
            raise Refusal(
                "track-timeline",
                f"track {index}: start {got_start} + {got_len} samples is not a whole number of the "
                f"{ULI2_CHUNK_SAMPLES}-sample periods this chain plays (skip={got_skip}) — the "
                f"padding did not hold, so the app would refuse this track at play time",
            )
        cursor += want


def uli2_budget(total_samples: int, bytes_per_second: int, rate_hz: int) -> int:
    """The whole album's `--budget`: the density scaled to the padded album. The encoder's written
    stream (container included) never exceeds it, which is what makes `fit_estimate` an upper bound
    on the audio term rather than a guess."""
    return max(1, total_samples * bytes_per_second // rate_hz)


#: ALBM1's bytes outside the audio region (header, track table, titles): known only after the pack,
#: so the pre-encode estimate allows this much. Measured 328 B on the 4-track test album
#: (2026-12-10: `albm1.bin` 7,353,448 B against `album.uli` 7,353,120 B); 32 tracks of long titles
#: stay well inside it.
ALBM1_METADATA_ALLOWANCE = 16 * 1024


def estimate_track_samples(track: "TrackConfig", rate_hz: int) -> int:
    """A track's length at the stream clock, before it is prepared: the source's duration as ffprobe
    reports it (a clip's window from the source's header), padded to whole ULI2 periods as the bake
    pads it. An estimate: the resampler may land a few samples either side."""
    source = track.source()
    start, end = track.window()
    if start is not None:
        seconds = (end - start) / album_prep.probe(source)["rate"]
    else:
        proc = subprocess.run(
            ["ffprobe", "-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0", str(source)],
            capture_output=True, text=True,
        )
        try:
            seconds = float(proc.stdout.strip())
        except ValueError as exc:
            raise Refusal("source", f"track {track.index}: ffprobe reports no duration for {source}") from exc
    samples = round(seconds * rate_hz)
    return samples + (-samples) % ULI2_CHUNK_SAMPLES


def fit_estimate(config: "Config", facts: "VariantFacts", track_samples: list[int]) -> dict:
    """RB-2: will the album fit the cart, asked before the encode (minutes) instead of after it.

    The same addends as `rom_budget`, with the two that need the encoded album replaced by bounds:
    the audio by the encoder's budget (its stream never exceeds it) and ALBM1's metadata by
    `ALBM1_METADATA_ALLOWANCE`. The art term is the one `prepare_art` selected on `facts`, and the
    visualiser blob's size is `album_viz.blob_bytes`, exact. Also: the highest whole kbit/s at which
    the album fits, capped at the product density, for a caller that offers `[out] uli2_kbps`.
    ULI2 only: a FLAC album's size depends on the audio, and the bake refuses it after the pack.
    """
    total_samples = sum(track_samples)
    seconds = total_samples / config.rate_hz
    audio = uli2_budget(total_samples, config.uli2_bytes_per_second, config.rate_hz)
    art = facts.pool_image * ART_TILE_BYTES
    viz = album_viz.blob_bytes(total_samples, config.rate_hz, config.viz_streams) if config.viz_streams else 0
    fixed = CODE_RESERVE_BYTES + ALBM1_METADATA_ALLOWANCE + art + viz
    total = fixed + audio
    room = config.cart_bytes - fixed
    fit_density = room * config.rate_hz // total_samples if total_samples else ULI2_BYTES_PER_SECOND
    fit_kbps = min(fit_density, ULI2_BYTES_PER_SECOND) // ULI2_KBPS_BYTES
    return {
        "seconds": seconds,
        "samples": total_samples,
        "bytes_per_second": config.uli2_bytes_per_second,
        "kbps": config.uli2_kbps,
        "audio_bytes": audio,
        "fixed_bytes": fixed,
        "total_bytes": total,
        "cart_bytes": config.cart_bytes,
        "fits": total <= config.cart_bytes,
        # None: no density the key may ask for fits (the album needs below the floor; split it).
        "fit_kbps": fit_kbps if fit_kbps >= ULI2_KBPS_FLOOR else None,
        "product_fits": fit_density >= ULI2_BYTES_PER_SECOND,
    }


def fit_lines(est: dict) -> list[str]:
    mib = 1024 * 1024
    minutes, secs = divmod(round(est["seconds"]), 60)
    density = f"{est['bytes_per_second'] * 8 / 1000:.1f} kbit/s" + (
        " (product)" if est["kbps"] is None else " ([out] uli2_kbps)")
    lines = [f"fit: {minutes}:{secs:02d} of audio at {density} -> about "
             f"{est['total_bytes'] / mib:.1f} of {est['cart_bytes'] / mib:.0f} MiB "
             + ("(fits)" if est["fits"] else "(DOES NOT FIT)")]
    if not est["fits"] or est["kbps"] is not None:
        if est["fit_kbps"] is None:
            lines.append(f"fit: no density from {ULI2_KBPS_FLOOR} kbit/s up fits this album; split it "
                         "across two ROMs")
        elif est["product_fits"]:
            lines.append("fit: the product density fits; [out] uli2_kbps can be removed")
        else:
            lines.append(f"fit: [out] uli2_kbps = {est['fit_kbps']} is the highest whole kbit/s that fits "
                         "(below the product density: the fidelity cost is unmeasured)")
    return lines


def pad_to_period(src: Path, dst: Path, period: int) -> tuple[int, int]:
    """Append silence so one track occupies a whole number of playback periods.

    **Why the silence lives here and not in the ROM.** The app's chain hands the DMA one frame per
    producer frame and reports position in album samples (§4.2 rule 1), so a track that begins or ends
    mid-frame cannot be played exactly: whole periods either carry the *next* track's opening samples
    at this track's end (and the next `start_track` re-seeks and plays them again) or open on silence.
    `ULA2` supports mid-frame boundaries — `uli_prep.py` joins the album gaplessly and the track table
    carries `skip` — so the choice has to be made somewhere, and the cheap place is the asset: pad
    once at bake time and the ROM carries no boundary arithmetic at all. The cost is up to
    `period - 1` samples (15.6 ms at 32,768 Hz) of appended silence per track, which is what makes
    a true crossfade unrepresentable through this path; `ALBUM-PLAYER.md` §"W3.3 decision" keeps that
    open as the deficiency it is rather than calling it a fix.

    Returns `(raw_samples, padded_samples)`; `dst` is a byte-for-byte copy of `src` when the length is
    already a whole number of periods, which is why padding an aligned album leaves its blob and its
    decode pins unchanged.
    """
    import wave

    with wave.open(str(src), "rb") as w:
        params = w.getparams()
        frames = w.readframes(params.nframes)
    raw = params.nframes
    pad = (-raw) % period
    if pad:
        # One frame is `nchannels × sampwidth` bytes; zeros at that width are silence for the signed
        # PCM the resampler produced, whatever the channel count.
        frames += b"\x00" * (pad * params.nchannels * params.sampwidth)
        params = params._replace(nframes=raw + pad)
    with wave.open(str(dst), "wb") as w:
        w.setparams(params)
        w.writeframes(frames)
    return raw, raw + pad


#: Where encoded `ULA2` streams are kept between bakes, keyed by everything that decides their
#: bytes. Under the album crate's `target/`, which `make clean` keeps and `make clean-deep` drops.
ULI2_CACHE_DIR = REPO / "examples" / "album_player" / "target" / "uli2-encode-cache"


def uli2_cache_key(entries: list[dict], enc: Path, budget: int, threads: str, rate_hz: int) -> str:
    """The encode cache's key: a sha256 over every input that decides the encoded bytes.

    That is the padded source files' bytes and their titles/artists in play order (the
    tracklist `uli_prep.py` reads), the two prep scripts' source, the encoder binary's bytes,
    the declared stream rate (`uli_prep.py --rate`) and the knobs (`--budget`, `--cap`,
    `--threads`). `uli-enc --rd` is deterministic given
    these, which is what `album-uli2-pack-check`'s determinism leg measures (with the cache
    off), so a hit returns the bytes an encode would have written.
    """
    digest = hashlib.sha256()
    digest.update(b"album_bake uli2 encode cache v1\0")
    for entry in entries:
        digest.update(json.dumps([entry["title"], entry["artist"]]).encode("utf-8") + b"\0")
        digest.update(hashlib.sha256(Path(entry["file"]).read_bytes()).digest())
    for path in (ULI_PREP, REPO / "scripts" / "uli_resample.py", enc):
        digest.update(path.name.encode("utf-8") + b"\0")
        digest.update(hashlib.sha256(path.read_bytes()).digest())
    digest.update(f"rate={rate_hz} budget={budget} cap={ULI2_CAP_PCT} threads={threads}".encode("utf-8"))
    return digest.hexdigest()


def uli2_cache_path(key: str) -> Path | None:
    """The cache file for `key`, or `None` when `ALBUM_ULI2_NO_CACHE` is set (a determinism
    measurement must encode twice, not read its first answer back)."""
    if os.environ.get("ALBUM_ULI2_NO_CACHE", "").strip() not in ("", "0"):
        return None
    return ULI2_CACHE_DIR / f"{key}.uli"


def read_track_folds(report: str) -> list[dict]:
    """Parse `gen_track_folds`'s `track <i> frames <n> samples <n> fnv_pcm <hex> fifo_l <hex>
    fifo_r <hex>` lines, in track order, refusing anything else by name."""
    folds: list[dict] = []
    for line in report.splitlines():
        words = line.split()
        if not words or words[0] != "track":
            continue
        if len(words) != 12 or words[2::2] != ["frames", "samples", "fnv_pcm", "fifo_l", "fifo_r"]:
            raise Refusal("uli2-encode", f"gen_track_folds: unexpected line {line!r}")
        if int(words[1]) != len(folds):
            raise Refusal("uli2-encode", f"gen_track_folds: track {words[1]} out of order")
        folds.append({
            "frames": int(words[3]),
            "samples": int(words[5]),
            "FNV_PCM": int(words[7], 16),
            "FNV_FIFO_L": int(words[9], 16),
            "FNV_FIFO_R": int(words[11], 16),
        })
    return folds


def encode_uli2_album(config: Config, wavs: list[Path], titles: list[tuple[str, str]],
                      work: Path) -> tuple[bytes, dict, dict]:
    """One `ULA2` album stream for the whole album (W3.1's asset decision).

    The children are the product's own: `scripts/uli_prep.py` (resample to the
    declared clock's rate, `--rate`, stereo and join the tracks gaplessly, writing the boundary table) and
    `crates/uli-enc` (`--rd --budget … --cap …`, the same knobs every S8 acceptance
    cell runs). The budget is derived from [`ULI2_BYTES_PER_SECOND`] so the album is
    encoded at the product's *density* whatever its length.

    Each track is padded to a whole number of [`ULI2_CHUNK_SAMPLES`]-sample periods first
    ([`pad_to_period`]), so every boundary in the container the app reads is a period boundary and
    `skip` is zero everywhere. The padded files are what the encoder is fed and what
    [`check_ula2_agreement`] holds the container to, so the three statements of a boundary stay three
    independent readers of *one* number — the config's window, padded — and the pad is printed rather
    than hidden.

    `titles` are the config's names as written, not §5.5's fold: the strings inside
    `ULA2` are the container's own and nothing reads them — `ALBM1` is the
    album-structural thing the UI reads (§4.3 rule 1), and it carries the folded
    text. Passing the raw names keeps the container from inventing its own from a
    file name.

    Returns the blob bytes, the re-read container facts, and the generated pin
    module's facts (`N_FRAMES` / `EXPECTED_INT8`), the latter cross-checked against
    the container's own frame count before anything is written.
    """
    enc, pin_tool, fold_tool = uli2_tools()
    prep_dir = work / "uli2"
    prep_dir.mkdir(parents=True, exist_ok=True)
    total_samples = 0
    raw_samples = 0
    entries = []
    prepared: list[int] = []
    for spec, wav, (title, artist) in zip(config.tracks, wavs, titles):
        padded_wav = prep_dir / f"track{spec.index:02d}.pad.wav"
        before, after = pad_to_period(wav, padded_wav, ULI2_CHUNK_SAMPLES)
        raw_samples += before
        total_samples += after
        prepared.append(after)
        entries.append({
            "file": str(padded_wav),
            "title": title or f"track {spec.index}",
            "artist": artist or "",
        })
    density = config.uli2_bytes_per_second
    budget = uli2_budget(total_samples, density, config.rate_hz)
    list_path = prep_dir / "tracklist.json"
    list_path.write_text(json.dumps(entries) + "\n", encoding="utf-8")

    print(
        f"album_bake: uli2: {len(entries)} tracks, {dec(total_samples)} samples at "
        f"{config.rate_hz} Hz ({config.clock}: the declared clock, not a rate this tool picks); "
        f"budget {dec(budget)} B "
        f"({density} B/s = {density * 8 / 1000:.1f} kbit/s, "
        + ("the product density" if config.uli2_kbps is None
           else "[out] uli2_kbps, below the product density; its fidelity cost is unmeasured")
        + f", scaled to this album), cap {ULI2_CAP_PCT}%"
    )
    print(
        f"album_bake: uli2: each track padded to a whole {ULI2_CHUNK_SAMPLES}-sample period "
        f"(+{dec(total_samples - raw_samples)} samples of silence over {dec(raw_samples)} of audio) "
        f"so no boundary is mid-period — the app's chain plays whole periods and refuses one that "
        f"is not (src/backend/uli2.rs); a crossfade cannot be baked through this path"
    )
    blob_path = prep_dir / "album.uli"
    threads = os.environ.get("ULI2_THREADS", "8")
    cache_key = uli2_cache_key(entries, enc, budget, threads, config.rate_hz)
    cached = uli2_cache_path(cache_key)
    if cached is not None and cached.is_file():
        shutil.copyfile(cached, blob_path)
        print(
            f"album_bake: uli2: encode cache hit {cache_key[:16]} ({cached}) — the same padded "
            f"sources, prep scripts, encoder binary and knobs as a previous encode; set "
            f"ALBUM_ULI2_NO_CACHE=1 to re-encode"
        )
    else:
        audio_seconds = total_samples / config.rate_hz
        print(f"album_bake: uli2: no cached encode for this audio; resampling, then encoding "
              f"{_clock(audio_seconds)} of audio (the long step: about "
              f"{_clock(encode_estimate(audio_seconds, int(threads)))} on this machine's "
              f"{os.cpu_count()} cores)", flush=True)
        _forward([sys.executable, str(ULI_PREP), "--tracklist", str(list_path),
                  "--root", str(REPO), "--out", str(prep_dir),
                  "--rate", str(config.rate_hz)], "uli_prep",
                 status=prep_status(prep_dir, len(entries)))
        encode_start = time.monotonic()
        encode_cpu = [0.0]
        describe = encode_status(audio_seconds)

        def watched(pid: int, elapsed: float) -> str:
            encode_cpu[0] = _cpu_seconds(pid) or encode_cpu[0]
            return describe(pid, elapsed)
        _forward([str(enc), "--album", str(prep_dir / "album.f32"),
                  "--tracks", str(prep_dir / "tracks.tsv"), "--out", str(blob_path),
                  "--rd", "--budget", str(budget), "--cap", str(ULI2_CAP_PCT),
                  "--threads", threads], "uli-enc", status=watched)
        took = time.monotonic() - encode_start
        print(f"album_bake: uli2: encoded {_clock(audio_seconds)} of audio in {_clock(took)} "
              f"({took / audio_seconds:.2f} s a second of audio"
              + (f"; about {encode_cpu[0]:.0f} s of CPU, {encode_cpu[0] / audio_seconds:.2f} a second"
                 if encode_cpu[0] else "") + ")", flush=True)
        if cached is not None:
            cached.parent.mkdir(parents=True, exist_ok=True)
            partial = cached.with_suffix(".partial")
            shutil.copyfile(blob_path, partial)
            partial.replace(cached)

    ula2 = read_ula2_album(blob_path)
    check_ula2_agreement(config, prepared, ula2)

    # The pin is the *decoder's* answer, generated by the portable Rust decoder that
    # ships in `uli-lite` — not a fold this tool could compute itself. `uli_bench`
    # folds the same per-frame int8 hashes on the ROM, which is what makes the
    # number comparable across the seam (and what W3.3's parity leg will re-use).
    pin_path = prep_dir / "album_pin.rs"
    _forward([str(pin_tool), str(blob_path), str(pin_path)], "gen_album_pin",
             status=elapsed_status("decoding the whole album to pin its output"))
    pin = read_gen_consts(pin_path, {"N_FRAMES", "EXPECTED_INT8"})
    if pin["N_FRAMES"] != ula2["n_frames"]:
        raise Refusal(
            "manifest-samples",
            f"the decoder's pin module says {pin['N_FRAMES']} frames, the container says "
            f"{ula2['n_frames']}",
        )
    # The per-track content pins the ROM's `deep-audit` proof compares against: each track
    # re-decoded the way the app plays it (seek, preroll, whole frames to `end_of_track`),
    # widened `<< 8` and folded with `gba-playback`'s own functions. Generated by the portable
    # reference decoder, so a ROM that matches them decoded these bytes as the reference does.
    folds = read_track_folds(_forward([str(fold_tool), str(blob_path)], "gen_track_folds",
                                      status=elapsed_status("decoding each track as the player plays it")))
    if len(folds) != len(prepared):
        raise Refusal(
            "manifest-samples",
            f"the fold tool reports {len(folds)} tracks, the album declares {len(prepared)}",
        )
    for index, (fold, n_samples) in enumerate(zip(folds, prepared)):
        if fold["samples"] != n_samples:
            raise Refusal(
                "manifest-samples",
                f"track {index}: the fold tool decoded {fold['samples']} samples, the padded "
                f"source has {n_samples}",
            )
    pin["TRACK_FOLDS"] = folds
    print(
        f"album_bake: uli2: {dec(ula2['n_frames'])} frames, {blob_path.name} "
        f"{dec(ula2['bytes'])} B; est. cycles mean {dec(ula2['est_mean_cycles'])} "
        f"max {dec(ula2['est_max_cycles'])} of {dec(ULI2_PERIOD_CYCLES)} per period "
        f"(the encoder's model, not a hardware measurement — that is W3.5)"
    )
    return blob_path.read_bytes(), ula2, pin


# --- §6: the reciprocal, and the four bake-time assertions ------------------


def bar_recip(n_samples: int, bar_cells: int) -> int:
    """`floor(2^32 × bar_cells / n_samples)` — the host's one divide.

    The grid is the variant's declared cell count (§6), not a constant here, and
    it has **no default**: §6's rule is that a grid is never assumed, so every
    caller names the grid it means (`BAR_CELLS_REGISTERED` is passed explicitly
    at §6's worked example and at the Phase-1 fixture legs, which are the two
    places that are about the retired 32-cell grid on purpose).

    Refuses a track at or below that many samples: at exactly the declared count
    the quotient is 2^32, one past ALBM1's `u32` recip field, and below it larger
    still, so such a track is not one the manifest can describe (and
    `struct.pack_into` would raise a bare `struct.error` instead of a refusal).
    """
    if n_samples <= bar_cells:
        raise Refusal(
            "bar-reciprocal",
            f"{n_samples} samples is at most this variant's {bar_cells} bar cells "
            f"(§6's floor is {BAR_CELLS_FLOOR} cells), so floor(2^32 × {bar_cells} / {n_samples}) "
            "does not fit ALBM1's u32 recip field",
        )
    return (bar_cells << 32) // n_samples


def assert_bar_reciprocal(index: int, n_samples: int, recip: int,
                         bar_cells: int) -> None:
    """The four §6 properties plus the exact-floor inequality, over sampled positions.

    §6 names them as "the bake-time assertions, not hopes": monotonic in
    position, never reaching the grid's cell count, landing on one less than it at the last
    sample, and within one cell of the exact quotient — checked over 1,000..2.6 M
    samples, which is the range the spec states them for, plus the track's own
    endpoints.
    """
    target = bar_cells << 32
    if not (recip * n_samples <= target < (recip + 1) * n_samples):
        raise Refusal(
            "bar-reciprocal",
            f"track {index}: recip {recip:#x} is not floor(2^32 × {bar_cells} / {n_samples})",
        )
    positions = _bar_positions(n_samples)
    previous = 0
    for pos in positions:
        cell = (pos * recip) >> 32
        exact = (pos * bar_cells) // n_samples  # host divide: this is the check
        if cell >= bar_cells:
            raise Refusal("bar-reciprocal", f"track {index}: cell {cell} at pos {pos} reaches the bar")
        if cell < previous:
            raise Refusal(
                "bar-reciprocal",
                f"track {index}: cell went backwards at pos {pos} ({previous} -> {cell})",
            )
        if abs(cell - exact) > 1:
            raise Refusal(
                "bar-reciprocal",
                f"track {index}: cell {cell} at pos {pos} is more than 1 from the exact {exact}",
            )
        previous = cell
    if ((n_samples - 1) * recip) >> 32 != bar_cells - 1:
        raise Refusal(
            "bar-reciprocal",
            f"track {index}: the last sample lands on cell {((n_samples - 1) * recip) >> 32}, "
            f"not {bar_cells - 1}",
        )


def _bar_positions(n_samples: int) -> list[int]:
    """The positions the four properties are checked at: boundaries + ~4,096 samples."""
    last = n_samples - 1
    positions = {0, 1, 2, n_samples // 2, last - 2, last - 1, last}
    low, high = 1_000, min(2_600_000, last)
    if high > low:
        step = max(1, (high - low) // 4_096)
        positions.update(range(low, high, step))
    return sorted(pos for pos in positions if 0 <= pos <= last)


# --- the manifest -----------------------------------------------------------


def build_pool(strings: list[str]) -> tuple[bytes, list[int]]:
    """Concatenate NUL-terminated ASCII strings, 4-byte padded, sharing duplicates.

    Returns the pool bytes and one offset per input string (the same list order),
    so an entry's `title`/`artist` field is written from what was validated.
    """
    pool = bytearray()
    seen: dict[str, int] = {}
    offsets: list[int] = []
    for text in strings:
        if not text.isascii():
            raise Refusal("title-ascii", f"pool string {text!r} is not ASCII after the fold")
        if text in seen:
            offsets.append(seen[text])
            continue
        offset = len(pool)
        if offset >= POOL_LIMIT:
            raise Refusal("pool", f"the string pool reached {offset} bytes, the limit is {POOL_LIMIT}")
        seen[text] = offset
        pool += text.encode("ascii") + b"\x00"
        offsets.append(offset)
    while len(pool) % 4:
        pool.append(0)
    if len(pool) >= POOL_LIMIT:
        raise Refusal("pool", f"the padded string pool is {len(pool)} bytes, the limit is {POOL_LIMIT}")
    return bytes(pool), offsets


def build_albm1(
    album_title: str,
    album_artist: str,
    year: int,
    backend: int,
    tracks: list[dict],
    asset_bytes: bytes,
    bar_cells: int,
    rate_hz: int = PRODUCT_CLOCK_HZ,
) -> bytes:
    """Assemble the manifest: header ‖ track table ‖ string pool ‖ asset region."""
    strings = [album_title, album_artist]
    for track in tracks:
        strings.extend((track["title"], track["artist"]))
    pool, offsets = build_pool(strings)
    album_title_off, album_artist_off = offsets[0], offsets[1]
    offsets = offsets[2:]

    n_tracks = len(tracks)
    track_off = HEADER_BYTES
    track_len = n_tracks * TRACK_BYTES
    pool_off = track_off + track_len
    pool_len = len(pool)
    asset_off = pool_off + pool_len
    asset_len = len(asset_bytes)
    album_samples = sum(track["n_samples"] for track in tracks)

    table = bytearray(track_len)
    cursor = 0
    for index, track in enumerate(tracks):
        at = index * TRACK_BYTES
        title_off, artist_off = offsets[index * 2], offsets[index * 2 + 1]
        if cursor != track["start_sample"]:
            # Never silent: a config-derived timeline that disagrees with the
            # running sum is a writer bug, and the reader would refuse it.
            raise Refusal(
                "track-timeline",
                f"track {index} starts at {track['start_sample']}, the running sum is {cursor}",
            )
        cursor += track["n_samples"]
        struct.pack_into("<I", table, at, track["start_sample"])
        struct.pack_into("<I", table, at + 4, track["n_samples"])
        struct.pack_into("<I", table, at + 8, track["recip"])
        struct.pack_into("<I", table, at + 12, track["asset_off"])
        struct.pack_into("<I", table, at + 16, track["asset_len"])
        struct.pack_into("<I", table, at + 20, track["frames"])
        struct.pack_into("<H", table, at + 24, title_off)
        struct.pack_into("<H", table, at + 26, artist_off)
        table[at + 28] = track["backend"]
        table[at + 29] = track["max_fixed_order"]
        struct.pack_into("<H", table, at + 30, track["cost_ceiling_permille"])
        struct.pack_into("<I", table, at + 32, track["fnv"])
        # 36..40 reserved, already zero.

    if cursor != album_samples:
        raise Refusal("track-timeline", f"the tracks sum to {cursor}, the album to {album_samples}")

    blob = bytearray(asset_off + asset_len)
    blob[0:4] = MAGIC
    blob[4] = VERSION
    blob[5] = n_tracks
    blob[6] = backend
    blob[7] = 0
    struct.pack_into("<I", blob, 8, rate_hz)
    struct.pack_into("<I", blob, 12, bar_cells)
    struct.pack_into("<I", blob, 16, album_samples)
    struct.pack_into("<I", blob, 20, track_off)
    struct.pack_into("<I", blob, 24, track_len)
    struct.pack_into("<I", blob, 28, pool_off)
    struct.pack_into("<I", blob, 32, pool_len)
    struct.pack_into("<I", blob, 36, asset_off)
    struct.pack_into("<I", blob, 40, asset_len)
    struct.pack_into("<I", blob, STRUCTURE_FNV_AT, fnv1a32_parts(table, pool))
    struct.pack_into("<H", blob, 48, album_title_off)
    struct.pack_into("<H", blob, 50, album_artist_off)
    struct.pack_into("<H", blob, 52, year)
    struct.pack_into("<I", blob, ASSETS_FNV_AT, fnv1a32_parts(asset_bytes))
    blob[track_off:pool_off] = table
    blob[pool_off:asset_off] = pool
    blob[asset_off:] = asset_bytes
    return bytes(blob)


def fnv1a32_parts(*parts: bytes) -> int:
    """FNV-1a/32 over concatenated spans — the fold `meta.rs` re-verifies."""
    value = FNV_OFFSET
    for part in parts:
        for byte in part:
            value ^= byte
            value = (value * FNV_PRIME) & MASK32
    return value


def content_pins(blob: bytes) -> tuple[int, int]:
    """The bounded content tripwire's two pins: the first 32 KiB and last 4 KiB.

    `meta::prefix_fnv` / `meta::suffix_fnv` fold the same spans, and the ROM
    compares them with these pins at boot (`backend::verify_pins`). A byte in the
    middle of the blob is deliberately outside both spans: that is the whole point
    of the bound, and the full fold that still covers it is `ASSETS_FNV_AT`'s,
    verified after the audio.
    """
    prefix = fnv1a32_parts(blob[:CONTENT_PREFIX_BYTES])
    suffix = fnv1a32_parts(blob[max(0, len(blob) - CONTENT_SUFFIX_BYTES):])
    return prefix, suffix


def _overwrite(offset: int, value: bytes):
    def apply(bad: bytearray) -> None:
        bad[offset : offset + len(value)] = value

    return apply


def _xor(offset: int, mask: int):
    def apply(bad: bytearray) -> None:
        bad[offset] ^= mask

    return apply


def _pad_pool(bad: bytearray) -> None:
    # The pool's trailing pad byte, after the last NUL.
    bad[_word(bad, 36) - 1] = ord("Z")


#: The drift gate's **one** source (§9.0's self-audit re-read): each named mutation
#: `--self-test` feeds to `audit_blob`, and the names travel into `src/assets.rs`,
#: so the host suite
#: (`refuses_every_mutation_the_bake_self_test_feeds_to_audit_blob`) applies this
#: same list to the shipping `meta::parse` instead of transcribing it a second
#: time. A rule one side drops and the other keeps is then a test failure, not a
#: silent divergence.
#
#: The list is a function of the clock this bake declares, because the realistic wrong
#: rate is **another declared profile's** clock — 32,768 Hz in a `c16384` manifest,
#: 16,384 Hz in a `c32768` one. One hard-coded number would have turned the second
#: case's mutation into a no-op.
def audit_mutations(rate_hz: int, backend_byte: int):
    """The named set of defects this build's manifest is probed with.

    Both arguments are what the bake wrote: its own clock, and its own selector byte.
    A probe that used the same clock for both would be probing nothing, and the list of
    names is emitted into `src/assets.rs` and applied byte-for-byte by the host gate, so
    the pair has to be the pair this bake wrote.
    """
    other_hz = next(hz for hz in CLOCK_PROFILES.values() if hz != rate_hz)
    other_backend = BACKENDS["flac"] if backend_byte != BACKENDS["flac"] else BACKENDS["uli2"]
    return {
        "magic": _overwrite(0, b"X"),
        "version": _overwrite(4, b"\x03"),
        "n_tracks": _overwrite(5, b"\x00"),
        "reserved byte 7": _overwrite(7, b"\x01"),
        "rate": _overwrite(8, struct.pack("<I", other_hz)),
        "bar_cells": _overwrite(12, b"\x40\x00\x00\x00"),
        # Track 0's own selector byte, set to the codec this album is *not*.
        "track backend": _overwrite(HEADER_BYTES + 28, bytes([other_backend])),
        "structure checksum": _xor(STRUCTURE_FNV_AT, 0xFF),
        "assets checksum": _xor(ASSETS_FNV_AT, 0xFF),
        "pool padding": _pad_pool,
    }


#: The defaults, for `--self-test` — which builds a synthetic `flac` manifest.
#: A real bake emits `audit_mutations(config.rate_hz, …)`, the list for its own arm.
AUDIT_MUTATIONS = audit_mutations(PRODUCT_CLOCK_HZ, BACKENDS["flac"])


def audit_blob(blob: bytes, bar_cells: int) -> list[str]:
    """Re-read the finished manifest byte for byte, exactly as meta.rs will.

    Nothing here trusts `build_albm1`: every field is read from the bytes, every
    length is derived from the header's own counts, and the checksum is checked
    last. A problem list is a refusal — "a blob is not accepted because it was
    written" (§4.3). The shipping reader is the other half of this rule: the
    host gate parses this same blob through `meta::parse`.
    """
    bad: list[str] = []
    if len(blob) < HEADER_BYTES:
        return [f"length {len(blob)} is shorter than the {HEADER_BYTES}-byte header"]
    if blob[0:4] != MAGIC:
        bad.append(f"magic {blob[0:4]!r}")
    version, n_tracks, backend = blob[4], blob[5], blob[6]
    if blob[7] != 0:
        bad.append(f"reserved byte 7 is {blob[7]}")
    for offset in range(54, ASSETS_FNV_AT):
        if blob[offset] != 0:
            bad.append(f"reserved byte {offset} is {blob[offset]}")
            break
    if version != VERSION:
        bad.append(f"version {version}")
    if not 1 <= n_tracks <= MAX_TRACKS:
        bad.append(f"n_tracks {n_tracks}")
    if backend not in BACKENDS.values():
        bad.append(f"backend {backend}")
    rate_hz = _word(blob, 8)
    # A clock and a codec byte are separate fields and neither one is checked alone: the
    # pair has to be a pair the product was measured at, which is the same rule the
    # reader states (`meta::Refusal::RateNotThisBuildProfile`) and the same set the
    # config refused (`clock-not-admissible`). A blob naming an unknown selector has no
    # chain to pair with, so the `backend` problem above is the one that gets reported.
    admissible = [
        CLOCK_PROFILES[name]
        for name in BACKEND_CLOCK_PROFILES.get(BACKEND_BY_BYTE.get(backend, ""), ())
    ]
    if admissible and rate_hz not in admissible:
        bad.append(f"rate {rate_hz}, the declared backend's chain is measured at {admissible}")
    if _word(blob, 12) != bar_cells:
        bad.append(f"bar_cells {_word(blob, 12)}")

    track_off = _word(blob, 20)
    track_len = _word(blob, 24)
    pool_off = _word(blob, 28)
    pool_len = _word(blob, 32)
    asset_off = _word(blob, 36)
    asset_len = _word(blob, 40)
    stored_fnv = _word(blob, STRUCTURE_FNV_AT)
    stored_assets_fnv = _word(blob, ASSETS_FNV_AT)
    if track_off != HEADER_BYTES or pool_off != track_off + track_len or asset_off != pool_off + pool_len:
        bad.append("sections are not header ‖ table ‖ pool ‖ assets")
    if any(value % 4 for value in (track_off, track_len, pool_off, pool_len, asset_off)):
        bad.append("a section offset or length is not 4-byte aligned")
    if track_len != n_tracks * TRACK_BYTES:
        bad.append(f"track table is {track_len} bytes for {n_tracks} tracks")
    if pool_len >= POOL_LIMIT:
        bad.append(f"string pool is {pool_len} bytes")
    if asset_off + asset_len != len(blob):
        bad.append(f"{len(blob)} bytes, the header derives {asset_off + asset_len}")
        return bad

    tracks = blob[track_off : track_off + track_len]
    pool = blob[pool_off : pool_off + pool_len]
    assets = blob[asset_off : asset_off + asset_len]
    album_samples = _word(blob, 16)
    album_title_off, album_artist_off = _half(blob, 48), _half(blob, 50)

    cursor = 0
    for index in range(n_tracks):
        at = index * TRACK_BYTES
        entry = tracks[at : at + TRACK_BYTES]
        for offset in range(36, TRACK_BYTES):
            if entry[offset] != 0:
                bad.append(f"track {index} reserved byte {offset} is {entry[offset]}")
                break
        # One codec per ROM (§4.2b). The per-entry selector byte exists so a row is
        # self-describing, not so rows may disagree — and with two selectors in the
        # world, a row naming the other one is a row from a different album. Same
        # rule, same name on both sides: `meta::Refusal::TrackBackendMismatch`.
        if entry[28] != backend:
            bad.append(
                f"track {index} declares backend {entry[28]}, the album declares {backend}"
            )
        # `max_fixed_order` (byte 29) is a GAFP sub-block fact. ULA2 declares no
        # FIXED predictor, so for that selector the field is unused, and an unused
        # field is a reserved one — the same rule `meta.rs` applies, which is what
        # stops one byte meaning two different things in one layout.
        if backend == BACKENDS["uli2"] and entry[29] != 0:
            bad.append(
                f"track {index} max_fixed_order {entry[29]}, the uli2 backend has no FIXED predictor"
            )
        start, length = _word(entry, 0), _word(entry, 4)
        if length == 0 or start != cursor or start + length > album_samples:
            bad.append(f"track {index} covers {start}+{length} of {album_samples}")
        cursor = start + length
        offset, size = _word(entry, 12), _word(entry, 16)
        if size == 0 or offset + size > asset_len:
            bad.append(f"track {index} addresses {offset}+{size} of {asset_len}")
        recip = _word(entry, 8)
        if not (recip * length <= bar_cells << 32 < (recip + 1) * length):
            bad.append(f"track {index} recip {recip:#x}, not floor(2^32 × {bar_cells} / {length})")
        for field, offset in (("title", _half(entry, 24)), ("artist", _half(entry, 26))):
            bad.extend(f"track {index} {field}: {problem}" for problem in _string_problem(pool, offset))
    if cursor != album_samples:
        bad.append(f"the tracks sum to {cursor}, the album declares {album_samples}")

    for name, offset in (("album title", album_title_off), ("album artist", album_artist_off)):
        bad.extend(f"{name}: {problem}" for problem in _string_problem(pool, offset))

    # Padding: every byte belongs to a NUL-terminated string, and a non-empty
    # string has to be one an entry points at — that is how a non-zero padding
    # byte is caught even when it happens to be ASCII.
    referenced = {album_title_off, album_artist_off}
    for index in range(n_tracks):
        entry = tracks[index * TRACK_BYTES : (index + 1) * TRACK_BYTES]
        referenced.update((_half(entry, 24), _half(entry, 26)))
    at = 0
    while at < pool_len:
        start = at
        while at < pool_len and pool[at] != 0:
            at += 1
        if at == pool_len:
            bad.append(f"pool string at {start} is not NUL-terminated")
            break
        if at > start and start not in referenced:
            bad.append(f"pool byte {start} is non-zero padding ({pool[start]:#04x})")
        at += 1

    computed = fnv1a32_parts(tracks, pool)
    if stored_fnv != computed:
        bad.append(f"structure checksum {stored_fnv:#010x}, table+pool hash to {computed:#010x}")
    computed_assets = fnv1a32_parts(assets)
    if stored_assets_fnv != computed_assets:
        bad.append(
            f"asset checksum {stored_assets_fnv:#010x}, the asset region hashes to {computed_assets:#010x}"
        )
    return bad


def _word(bytes_: bytes, offset: int) -> int:
    return struct.unpack_from("<I", bytes_, offset)[0]


def _half(bytes_: bytes, offset: int) -> int:
    return struct.unpack_from("<H", bytes_, offset)[0]


def _string_problem(pool: bytes, offset: int) -> list[str]:
    if offset >= len(pool):
        return [f"offset {offset} is outside the {len(pool)}-byte pool"]
    rest = pool[offset:]
    end = rest.find(b"\x00")
    if end < 0:
        return [f"offset {offset} is not NUL-terminated"]
    for index, byte in enumerate(rest[:end]):
        if byte >= 0x80:
            return [f"byte {offset + index} is {byte:#04x}, strings are ASCII"]
    return []


# --- generated Rust ---------------------------------------------------------


def read_gen_consts(path: Path, required: set[str]) -> dict:
    """A generated Rust pin module, read as facts (never re-derived).

    The values are what the tool that wrote the file measured on the blob it was
    given, so a pin module is a third file the bake cross-checks rather than a
    second writer with opinions.
    """
    facts: dict[str, int] = {}
    for line in path.read_text().splitlines():
        line = line.strip()
        if not line.startswith("pub const ") or "=" not in line:
            continue
        name = line[len("pub const ") : line.index(":")].strip()
        value = line.split("=", 1)[1].strip().rstrip(";").strip()
        facts[name] = int(value, 0)
    missing = required - set(facts)
    if missing:
        raise Refusal("pin", f"{path}: generated pin module is missing {sorted(missing)}")
    return facts


def read_pin_module(path: Path) -> dict:
    """The child's `--emit-pin` module, read as facts (never re-derived).

    The values are what `gafp_pack.py` measured on the blob it wrote, so the pin
    module is the third file the bake cross-checks rather than a second writer
    with opinions: FRAMES/SAMPLES are held to the container header it just read.
    """
    return read_gen_consts(path, {
        "FRAMES", "SAMPLES", "FNV_PCM", "FNV_FIFO_L", "FNV_FIFO_R", "MAX_FIXED_ORDER",
    })


def assets_rs(config: Config, tracks: list[dict], album_samples: int,
              facts: "VariantFacts", longest_title: tuple[float, str],
              art: dict | None = None, viz: dict | None = None, backdrop: dict | None = None) -> str:
    """The generated pin module. Deterministic text: no timestamp, no abs path.

    It carries the album-side half of §5.5's fit verdict — the box lives on the
    `layout::` side — so that a host test can compare a pixel width against a
    pixel box rather than a character count against a character constant.
    """
    # The probe set belongs to the arm being baked: its "other clock" and "other
    # selector byte" are the bytes the host gate writes into this blob. A list carried
    # over from the other arm would probe a defect this build cannot have — and miss
    # the one it can.
    AUDITED = audit_mutations(config.rate_hz, BACKENDS[config.backend])
    if facts.title_element is not None:
        fit_note = (
            f"/// Measured at {facts.title_element.face}, the face variant "
            f"{facts.variant.id} declares for element {facts.title_element.id}; the box that\n"
            f"/// element declares is {facts.title_element.w} px, generated into `src/layout.rs`. Two\n"
            "/// halves of one verdict, one per side of the seam, and the host suite is what\n"
            "/// compares them. Pixels, never characters: the character-count boxes this replaces\n"
            "/// (`album_prep.title_fits`, `album_prep.TITLE_BOX_MAX`, `meta::MAX_TITLE`) are gone."
        )
    else:
        fit_note = (
            f"/// Variant {facts.variant.id} declares no text line in a title band, so it declares no\n"
            "/// box, and this measurement is 0 by definition rather than by omission: §5.0's A\n"
            "/// carries its title band as art. Said in the module instead of assumed by a test."
        )
    pins = []
    # Which witness fields the backend this album was baked with can actually produce.
    # A `uli2` album has no `GAFP` sub-block to fold, so those fields are emitted as
    # declared zeros with the reason next to them — the alternative (omitting them,
    # or filling them with a fold of the container's bytes) would make one field mean
    # two different things depending on a byte in a header, which is how the manifest
    # stops being self-describing.
    gafp_witness = config.backend != "uli2"
    for position, track in enumerate(tracks):
        if gafp_witness:
            witness = [
                f'        blob_sha256: "{track["blob_sha256"]}",',
                f"        fnv_pcm: {hex64(track['pin']['FNV_PCM'])},",
                f"        fnv_fifo_l: {hex64(track['pin']['FNV_FIFO_L'])},",
                f"        fnv_fifo_r: {hex64(track['pin']['FNV_FIFO_R'])},",
                f"        prefix_fnv: {hex32(track['prefix_fnv'])},",
                f"        suffix_fnv: {hex32(track['suffix_fnv'])},",
                f"        max_fixed_order: {track['pin']['MAX_FIXED_ORDER']},",
            ]
        else:
            # Indexed by play position, not by the (possibly aliased) cache entry: two tracks
            # with the same source window are two encodes at two stream positions, and their
            # decoded bytes need not agree.
            fold = track["pin"]["TRACK_FOLDS"][position]
            witness = [
                f'        blob_sha256: "{track["blob_sha256"]}",',
                "        // `uli2`: the reference decoder's fold of this track as the app plays it",
                "        // (`gen_track_folds`: seek, preroll, whole frames, int8 `<< 8`). There is no",
                "        // `GAFP` sub-block, so there is no FIXED order; the stream-wide decoder pair",
                "        // is [`ULI2_DECODE_PINS`].",
                f"        fnv_pcm: {hex64(fold['FNV_PCM'])},",
                f"        fnv_fifo_l: {hex64(fold['FNV_FIFO_L'])},",
                f"        fnv_fifo_r: {hex64(fold['FNV_FIFO_R'])},",
                f"        prefix_fnv: {hex32(track['prefix_fnv'])},",
                f"        suffix_fnv: {hex32(track['suffix_fnv'])},",
                "        max_fixed_order: 0,",
            ]
        pins.append(
            "\n".join(
                [
                    "    TrackPin {",
                    f"        frames: {track['frames']},",
                    f"        samples: {dec(track['n_samples'])},",
                    f"        start_sample: {dec(track['start_sample'])},",
                    f"        n_samples: {dec(track['n_samples'])},",
                    f"        recip: {hex32(track['recip'])},",
                    f"        asset_off: {dec(track['asset_off'])},",
                    f"        asset_len: {dec(track['asset_len'])},",
                    *witness,
                    "    },",
                ]
            )
        )
        if config.backend == "uli2":
            uli2_pins = f'''/// The `ULA2` witnesses, one pair per track in play order.
///
/// `N_FRAMES` is the container's own frame count — of the whole stream, because a
/// `uli2` album *is* one stream: there is no per-track frame count to invent, and the
/// decoder's work per period is a frame of that stream regardless of which track's
/// samples it lands in. `EXPECTED_INT8` is the fold `uli-lite`'s portable decoder
/// computes over the decoded output (FNV-1a 32 over the little-endian per-frame `int8`
/// hashes, in frame order, frame 0 being the preroll), generated by
/// `crates/uli-lite/examples/gen_album_pin` off the encoded bytes — the same instrument
/// `uli_bench` folds on the ROM, which is what makes the pair a seam leg rather than a
/// checksum of the container: a ROM that decoded different samples would fold a
/// different value ([`crate::geometry`]'s ULI2 arm is the shape that decides, and
/// W3.3 is the leg that folds it live).
pub const ULI2_DECODE_PINS: [[u32; 2]; {len(tracks)}] = [
{chr(10).join(line for index, track in enumerate(tracks) for line in (
    f"    // track {index} — {track['title']!r}. One stream, so this is the stream's pair",
    "    // whatever track is playing; the entries differ only in which samples of it they do.",
    f"    [{track['pin']['N_FRAMES']}, {track['pin']['EXPECTED_INT8']:#010x}],",
))}
];

'''
        else:
            uli2_pins = ""

    if viz is None:
        viz_streams, viz_bytes, viz_sha, viz_ticks, viz_shift = "", 0, "", 0, 0
    else:
        viz_streams = ", ".join(f'"{name}"' for name in viz["streams"])
        viz_bytes, viz_sha, viz_ticks, viz_shift = viz["bytes"], viz["sha256"], viz["n_ticks"], viz["tick_shift"]
    viz_consts = f'''/// ALVZ1, the visualiser's timeline (ALBUM-PLAYER.md §8, `crates/gba-viz/README.md`), generated by
/// `scripts/album_viz.py` when the config asks for `[viz] streams`. Always included: an album without
/// `[viz]` ships an empty blob and `HAS_VIZ = false`, and the bake ran no analysis for it. The host
/// gate re-reads a non-empty blob through `gba_viz` and holds it to `RATE_HZ` and `TOTAL_SAMPLES`.
pub const HAS_VIZ: bool = {str(viz is not None).lower()};
pub const ALVZ1: &[u8] = include_bytes!("../assets/alvz1.bin");
pub const VIZ_STREAMS: &[&str] = &[{viz_streams}];
pub const VIZ_TICKS: u32 = {dec(viz_ticks)};
pub const VIZ_TICK_SHIFT: u32 = {viz_shift};
/// `[viz] cover_pulse`, `backdrop_speed`, `backdrop_pulse` and `backdrop_motion`, the album's choices
/// (ALBUM-PLAYER.md §8.1 R1, R3); the pulses are `off` unless named, the motion is `music` unless
/// named, and the speed and motion mean nothing without a backdrop.
pub const VIZ_STYLE: crate::viz::Style = crate::viz::Style {{
    cover_pulse: crate::viz::Pulse::{config.viz_cover_pulse.capitalize()},
    backdrop_speed: crate::viz::Speed::{config.viz_backdrop_speed.capitalize()},
    backdrop_pulse: crate::viz::Pulse::{config.viz_backdrop_pulse.capitalize()},
    backdrop_motion: crate::viz::Motion::{config.viz_backdrop_motion.capitalize()},
}};
pub const ALVZ1_BYTES: usize = {dec(viz_bytes)};
pub const ALVZ1_SHA256: &str = "{viz_sha}";
'''
    viz_consts += backdrop_rs(backdrop)
    if art is None:
        art_consts = f'''/// 2b PR-(4): no art in this album (`[art]` absent or `mode = "none"`). The art
/// scene draws nothing and the card has no picture; the variant's ceiling still bounds
/// `POOL_IMAGE` because there is no selection to lower it.
pub const HAS_ART: bool = false;
pub const ART1: &[u8] = &[];
pub const ART_BOX_PX_W: u32 = 0;
pub const ART_BOX_PX_H: u32 = 0;
pub const ART_TILES: u32 = 0;
pub const ART_PALETTE_BANKS: u32 = 0;
pub const ART1_BYTES: usize = 0;
pub const ART1_SHA256: &str = "";
pub const POOL_IMAGE: u32 = {facts.pool_image};
pub const POOL_DISTINCT: u32 = {facts.pool_distinct};
const _: () = assert!(
    POOL_DISTINCT
        == POOL_IMAGE
            + crate::layout::POOL_TEXT_DISTINCT
            + crate::layout::POOL_CHROME_DECLARED
            + crate::layout::POOL_VIZ
            + crate::layout::BAR_PATTERN_TILES
            + POOL_BACKDROP,
    "the album pool audit does not add up"
);
const _: () = assert!(
    POOL_DISTINCT <= crate::layout::TILE_BUDGET,
    "the album pool exceeds tile_budget"
);
const _: () = assert!(
    POOL_IMAGE <= crate::layout::IMAGE_TILES_MAX,
    "the selected image exceeds image_tiles"
);
'''
    else:
        art_consts = f'''/// 2b PR-(4): the album's cover as the selected `[art] box`. `assets/art1.bin` is
/// generated by `scripts/album_art.py`; the host gate re-reads it through `gba_art::art1` and
/// checks these fields against the blob, and the compile-time asserts below are the album's own
/// budget (Decision B: the image term is the box this album ships, not the variant's ceiling).
pub const HAS_ART: bool = true;
pub const ART1: &[u8] = include_bytes!("../assets/art1.bin");
pub const ART_BOX_PX_W: u32 = {art["w"]};
pub const ART_BOX_PX_H: u32 = {art["h"]};
pub const ART_TILES: u32 = {art["tiles"]};
pub const ART_PALETTE_BANKS: u32 = {art["banks"]};
pub const ART1_BYTES: usize = {art["bytes"]};
pub const ART1_SHA256: &str = "{art["sha256"]}";
pub const POOL_IMAGE: u32 = {facts.pool_image};
pub const POOL_DISTINCT: u32 = {facts.pool_distinct};
const _: () = assert!(
    POOL_DISTINCT
        == POOL_IMAGE
            + crate::layout::POOL_TEXT_DISTINCT
            + crate::layout::POOL_CHROME_DECLARED
            + crate::layout::POOL_VIZ
            + crate::layout::BAR_PATTERN_TILES
            + POOL_BACKDROP,
    "the album pool audit does not add up"
);
const _: () = assert!(
    POOL_DISTINCT <= crate::layout::TILE_BUDGET,
    "the album pool exceeds tile_budget"
);
const _: () = assert!(
    POOL_IMAGE <= crate::layout::IMAGE_TILES_MAX,
    "the selected image exceeds image_tiles"
);
'''

    return f'''//! Generated by `scripts/album_bake.py` — do not edit.
//!
//! The packed album this crate reads: `assets/albm1.bin` (ALBM1, the manifest
//! §4.3 makes authoritative) plus the per-track pins the bake read back from the
//! encoded bytes behind it. `make album-bake` rewrites this file;
//! `make album-pack-check` bakes twice and compares bytes, which is the evidence
//! these are *generated* rather than "whatever is lying around" (§2.3, §9.0).
//!
//! The asset region behind the manifest depends on [`BACKEND`]: a `flac` album is one
//! `GAFP` blob per track (aliased tracks share one), a `uli2` album is ONE `ULA2`
//! stream that every track addresses by a sample range inside it (W3.1's asset
//! decision, §4.3's W3.1 note). The manifest's shape is the same either way —
//! `(offset, len)` per track plus the timeline — and which one it is, is the header's
//! backend byte, never an inference from the sizes.
//!
//! Nothing here is tracked and nothing here is hand-edited. A fresh clone has no
//! `assets/albm1.bin`, so this module only exists after a bake — `make check`
//! formats the crate through `scripts/fmt_with_generated_stub.sh`'s GENERATED
//! override, and `include_bytes!` makes a missing blob a compile error naming
//! the path rather than a runtime default.

/// The manifest, `assets/albm1.bin` (ALBM1 v{VERSION}).
///
/// **An aligned static, not a bare `include_bytes!`** (W3.4a). `include_bytes!` gives alignment 1,
/// whatever the container says, and the ULI2 product decoder loads the `ULA2` stream inside this
/// bundle with halfword reads (`uli_lite_gba::GbaDecoder` checks that once at open and refuses with
/// `Error::UnalignedStream`). [`crate::aligned::Aligned`] makes the bundle 8-aligned and the region
/// sits at a 4-aligned offset — the bake refuses any other, and the container's `stream_off` is even
/// by its own parse rule — so the stream is halfword-aligned whatever the linker does with byte
/// arrays. The FLAC arm is unaffected: same bytes, same `ALBUM1`.
static ALBUM1_BLOB: crate::aligned::Aligned<{{ include_bytes!("../assets/albm1.bin").len() }}> =
    crate::aligned::Aligned(*include_bytes!("../assets/albm1.bin"));

/// The manifest bytes, [`ALBUM1_BLOB`]'s contents.
pub static ALBUM1: &[u8] = &ALBUM1_BLOB.0;

/// Tracks in the album (`ALBM1`'s header `n_tracks`).
pub const N_TRACKS: u32 = {len(tracks)};

/// The clock profile this album was baked for — `[out] clock`, a **name**, because the
/// rate is derived from it rather than typed in (`scripts/album_bake.py::CLOCK_PROFILES`
/// is this string's table, and `clock_profiles::by_name` is the ROM's).
///
/// Q22: a sample rate is a declared property, not a consequence of [`BACKEND`]. A build
/// selects its own clock with a `clock-*` feature, and `meta::parse` refuses a manifest
/// whose rate is not that build's clock — by profile name, not by "the clock that backend
/// would want".
pub const CLOCK_PROFILE: &str = "{config.clock}";

/// The stream clock every track is encoded and read at: [`CLOCK_PROFILE`]'s rate, from
/// the config's declaration. `meta::parse` refuses a manifest whose rate is not this
/// build's declared profile.
pub const RATE_HZ: u32 = {config.rate_hz};

/// `[out] backend`: the **codec** byte. It names a decoder and nothing else — not a
/// clock (Q22); `meta::parse` validates it as codec vocabulary and never asks it what
/// rate it implies.
pub const BACKEND: &str = "{config.backend}";

/// Album length in samples at [`RATE_HZ`].
pub const TOTAL_SAMPLES: u32 = {dec(album_samples)};

/// `[album]` title, ASCII-folded at bake time (§5.5).
pub const ALBUM_TITLE: &str = {rust_str(config.title)};

/// `[album]` artist, ASCII-folded at bake time (§5.5).
pub const ALBUM_ARTIST: &str = {rust_str(config.artist)};

/// `[album]` year (`0` when the config carries none).
pub const YEAR: u16 = {config.year};

/// `[play] at_end` (`END`, ALBUM-UI.md §7.5): `true` when the record's natural end returns the
/// player to the boot screen (`restart`, the default), `false` when it ends on the PASSED/FAILED
/// verdict (`verdict`, the gate ROMs' and test albums'). A `deep-audit` build refuses `true`.
pub const AT_END_RESTART: bool = {str(config.at_end == "restart").lower()};

/// The layout variant this ROM's geometry comes from. `layout::LAYOUT_ID` is the
/// same string from the other generator, and
/// `tests/album_pack_host.rs`'s `the_pinned_album_and_the_generated_module_name_one_layout_variant`
/// asserts the two agree (`make album-layout-test` runs that leg by name): a manifest that names
/// one variant and a module that names another is exactly the staleness R11 describes, and a build
/// that compiles cannot see it. What that leg cannot see either, because `ALBM1`'s header carries
/// no variant field, is a module regenerated for a different variant declaring the same grid —
/// §11's D9 says so, and §6 is where a spec digest would be ruled.
pub const LAYOUT_VARIANT: &str = "{facts.variant.id}";

{art_consts}
{viz_consts}
{fit_note}
pub const TITLE_LONGEST: &str = {rust_str(longest_title[1])};
pub const TITLE_LONGEST_PX: u32 = {round(longest_title[0])};

/// What a track's packed blob must say, as the bake read it back.
///
/// The shape is the same for both backends because `ALBM1`'s track entry is the same
/// for both (§4.3). What differs is where a backend's values come from. For a `uli2`
/// album the three content folds are the portable reference decoder's fold of each
/// track as the app plays it (`gen_track_folds`), `frames` is the whole stream's count
/// (one `ULA2` stream addresses every track; the app derives a track's frame count from
/// its samples), and `max_fixed_order` is reserved (zero: `ULA2` has no FIXED
/// sub-block). A field that means nothing for the baked backend says so in the emitted
/// text rather than being filled with something that happens to be the same width.
#[derive(Debug, Clone, Copy)]
pub struct TrackPin {{
    /// Frames in the packed blob (the container's own count).
    pub frames: u32,
    /// Interchannel samples per channel in the blob (`total_samples`).
    pub samples: u64,
    /// Album position of the track's first sample.
    pub start_sample: u32,
    /// Samples in the track.
    pub n_samples: u32,
    /// §6's progress reciprocal, `floor(2^32 × {facts.variant.bar_cells} / n_samples)` — the grid
    /// variant {facts.variant.id} declares, generated into `src/layout.rs` as `BAR_CELLS`.
    pub recip: u32,
    /// Offset of the blob inside `ALBM1`'s asset region.
    pub asset_off: u32,
    /// Length of the blob.
    pub asset_len: u32,
    /// sha256 of the packed blob — the Q15 witness (track index → blob sha256).
    pub blob_sha256: &'static str,
    /// FNV-1a/64 over the reference PCM (`flac -d`).
    pub fnv_pcm: u64,
    /// Left channel's 8-bit FIFO bytes, in stream order (played-form witness).
    pub fnv_fifo_l: u64,
    /// Right channel's 8-bit FIFO bytes, in stream order (played-form witness).
    pub fnv_fifo_r: u64,
    /// FNV-1a/32 over the blob's first 32 KiB — the boot content tripwire's prefix
    /// half (`meta::prefix_fnv`). A boot may read only this much per track.
    pub prefix_fnv: u32,
    /// FNV-1a/32 over the blob's last 4 KiB — the tripwire's suffix half
    /// (`meta::suffix_fnv`).
    pub suffix_fnv: u32,
    /// Highest FIXED predictor order the packer recorded.
    pub max_fixed_order: u8,
}}

/// One entry per track, in play order.
pub const TRACKS: [TrackPin; {len(tracks)}] = [
{chr(10).join(pins)}
];

{uli2_pins}/// The named mutations `scripts/album_bake.py --self-test` feeds to its own audit,
/// in the order it applies them — this arm's list: the `rate` probe names the other
/// arm's clock, the `track backend` probe names the other arm's selector byte. The
/// host suite for this arm (`tests/album_pack_host.rs`, or
/// `tests/album_uli2_pack_host.rs` when `backend = "uli2"`) applies the same list to
/// `meta::parse`, so a rule the Python audit still applies and the reader no longer
/// applies — or the reverse — is a test failure rather than a silent divergence.
pub const AUDITED_MUTATIONS: [&str; {len(AUDITED)}] = [
{chr(10).join(f'    {rust_str(name)},' for name in AUDITED)}
];
'''


def dec(value: int) -> str:
    return f"{value:_}"


def hex32(value: int) -> str:
    return f"0x{value:08x}"


def hex64(value: int) -> str:
    return f"0x{value:016x}"


def rust_str(text: str) -> str:
    escaped = text.replace("\\", "\\\\").replace('"', '\\"')
    return f'"{escaped}"'


# --- the bake ---------------------------------------------------------------


def _relative(path: Path) -> str:
    """A repo-relative path for a log line, without ever failing on one that is not."""
    return str(path.relative_to(REPO)) if path.is_relative_to(REPO) else str(path)


def write_atomic(path: Path, data: bytes) -> None:
    """Write `path` through `path.tmp`, so a reader never sees a half file."""
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_name(path.name + ".tmp")
    tmp.write_bytes(data)
    os.replace(tmp, path)


def backdrop_rs(backdrop: dict | None) -> str:
    """`assets.rs`'s backdrop half (§8.1 R3): the tiles, the map over the region's rows and the bank.

    Always emitted, so the ROM's code has one shape: an album without a backdrop gets
    `HAS_BACKDROP = false`, one blank tile and an empty map, and draws nothing on BG3.
    """
    if backdrop is None:
        tiles, words, entries, palette, rows, name = 0, [0] * 8, [], [0] * 16, 0, ""
    else:
        tiles, words, entries = backdrop["tiles"], backdrop["words"], backdrop["map"]
        palette, rows, name = backdrop["palette"], backdrop["rows"], backdrop["name"]
    def array(items: list[str], per_line: int) -> str:
        # rustfmt's own layout for a long array of short literals: as many to a 100-column line
        # as fit, so the generated module is fmt-clean (`make check`) without running rustfmt.
        if not items:
            return "[]"
        lines = ("    " + ", ".join(items[i:i + per_line]) + "," for i in range(0, len(items), per_line))
        return "[\n" + "\n".join(lines) + "\n]"

    words_rs = array([f"0x{w:08x}" for w in words], 8)
    map_rs = array([f"0x{e:04x}" for e in entries], 12)
    palette_rs = array([f"0x{c:04x}" for c in palette], 12)
    return f'''/// `[viz] backdrop` (ALBUM-PLAYER.md §8.1 R3): the authored picture behind every scene, generated by
/// `scripts/album_backdrop.py` from `assets/backgrounds/{name or "<name>"}.aseprite`. Tiles are flip-folded
/// 4bpp (low nibble the left pixel); a map entry is a tile index in bits 0–9, then H and V flip.
pub const HAS_BACKDROP: bool = {str(backdrop is not None).lower()};
pub const BACKDROP_NAME: &str = "{name}";
/// Distinct tiles, which is this album's backdrop term in the pool audit.
pub const POOL_BACKDROP: u32 = {tiles};
/// The map's rows: the region's, or 0 without a backdrop. Its columns are always the map's 32.
pub const BACKDROP_ROWS: u32 = {rows};
pub static BACKDROP_WORDS: [u32; {len(words)}] = {words_rs};
pub const BACKDROP_MAP: [u16; {len(entries)}] = {map_rs};
pub const BACKDROP_PALETTE: [u16; 16] = {palette_rs};
'''


def prepare_backdrop(config: Config, facts: "VariantFacts") -> dict | None:
    """The album's backdrop (`[viz] backdrop`), checked and in the pool sum; `None` when it has none.

    Runs after `prepare_art`, so the cover's term is already selected and the budget question is
    asked of the album as it will ship.
    """
    if config.viz_backdrop is None:
        return None
    try:
        backdrop = album_backdrop.load(config.viz_backdrop, facts.region[1])
    except album_backdrop.Refusal as exc:
        raise Refusal(exc.rule, exc.detail) from exc
    if config.fixture and not git_tracked(backdrop["path"]):
        raise Refusal("viz-backdrop-unknown",
                      f"[viz] backdrop {backdrop['path']} is not tracked in git, and this config is a test album "
                      "([album] fixture = true)")
    facts.select_backdrop(config.viz_backdrop, backdrop["tiles"])
    return backdrop


def prepare_art(config: Config, facts: "VariantFacts", assets_dir: Path) -> dict | None:
    """Generate the album's ART1 from `[art]`, and move the image term to the selection.

    2b PR-(4): the box is the first album-side *geometry-adjacent* key, so it is validated
    against the variant's derived list here (the `art-box-not-derived` row, whose validator
    was 2a's and whose key is 2b's). The tool is the one that owns the pixels; this function
    owns only "which box, which mode, and does the selected term fit".
    """
    art = config.art
    if art is None or art["mode"] == "none":
        return None
    cover = Path(art["cover"])
    if not cover.is_absolute():
        cover = REPO / cover
    if not cover.exists():
        raise Refusal("art-source", f"[art] cover {cover} does not exist")
    # Only a test album (`[album] fixture = true`) must track its cover: AP-4's reproduction claim
    # is about the gates, which a clone must be able to re-run. A generated album brings its own
    # assets and never tracks them (RB-β, ALBUM-PLAYER.md §9.2).
    if config.fixture and not git_tracked(cover):
        raise Refusal(
            "art-source",
            f"[art] cover {cover} is not tracked in git, and this config is a test album "
            "([album] fixture = true) — AP-4's reproduction claim is about a source anyone who "
            "clones the tree can re-run, exactly as §5.5's face rule is",
        )
    if art["bleed"]:
        width, height = 240, 160
    else:
        width, height = art["box_w"], art["box_h"]
        if width % 8 or height % 8 or width != height:
            raise Refusal(
                "art-box-not-derived",
                f"[art] box {width}x{height} is not a square multiple of 8; the derived boxes are "
                + ", ".join(f"{b.side * 8}x{b.side * 8}" for b in facts.art_boxes),
            )
        side = width // 8
        if side not in [box.side for box in facts.art_boxes]:
            raise Refusal(
                "art-box-not-derived",
                f"[art] box {width}x{height} is not one the selected variant {facts.variant.id} derives; "
                f"the legal boxes are 8..{facts.art_ceiling.width_px if facts.art_ceiling else 0} px in 8 px steps",
            )
    tiles = (width // 8) * (height // 8)
    facts.select_image(tiles)
    assets_dir.mkdir(parents=True, exist_ok=True)
    out = assets_dir / "art1.bin"
    cmd = [
        sys.executable, str(ALBUM_ART),
        "--cover", str(cover),
        "--box", f"{width}x{height}",
        "--dither", art["dither"],
        "--palette-max", str(art["palette_max"]),
        "--out", str(out),
    ]
    if art["bleed"]:
        cmd.append("--bleed")
    proc = subprocess.run(cmd, capture_output=True, text=True)
    if proc.returncode != 0:
        raise Refusal(
            "art",
            (proc.stderr or proc.stdout).strip() or f"album_art.py exited {proc.returncode}",
        )
    blob = out.read_bytes()
    return {
        "w": width,
        "h": height,
        "tiles": tiles,
        "banks": 1,
        "bytes": len(blob),
        "sha256": hashlib.sha256(blob).hexdigest(),
        "report": (proc.stdout or "").strip(),
    }


def prepare_track(
    track: TrackConfig, work: Path, cache: dict, rate_hz: int
) -> tuple[Path, int]:
    """One track's product-profile WAV, prepared once per (source, window).

    The prepared file is not an intermediate the album keeps: it is the bake's
    independent statement of the track's length — the number both a packed `GAFP`
    container's `total_samples` and a `ULA2` track entry's `(start, len)` are held
    to (§4.3 rule 1). `rate_hz` is the *backend's* stream clock, because "the
    product profile" means the profile of the backend being baked (Q14): a ULI2
    source prepared at 16,384 Hz would be resampled twice before it reached the
    encoder, and the second resample would be the one nobody documented.
    """
    source = track.source()
    if not source.exists():
        raise Refusal("source", f"track {track.index}: {source} does not exist")
    key = (str(source), *track.window())
    if key not in cache:
        wav = work / f"track{track.index:02d}.wav"
        start, end = track.window()
        if start is None:
            normalise(source, wav, rate_hz)
        else:
            extract(source, start, end, wav, rate_hz)
        cache[key] = (wav, album_prep.frames(wav))
    return cache[key]


def check_source(track: TrackConfig) -> str:
    """The pre-encode checks on one track's source, by the rules the bake itself applies.

    A whole-file track goes straight to ffmpeg (`album_prep.normalise`), so the check is that
    ffprobe finds an audio stream in it. A clip is cut at sample indices in the source's own
    rate, which `album_prep.extract` reads from the header (`probe`, `frames`): those accept
    `.wav` and `.flac` only, so a clip of anything else is refused here exactly as it would be
    mid-bake, and the window is checked against the source's own length.
    """
    source = track.source()
    if not source.exists():
        raise Refusal("source", f"track {track.index}: {source} does not exist")
    start, end = track.window()
    if start is not None:
        album_prep.probe(source)
        available = album_prep.frames(source)
        if end > available:
            raise Refusal(
                "clip window",
                f"track {track.index}: {source.name}: end_sample {end} is past the source's {available} samples",
            )
        return f"clip {start}..{end} of {available} samples"
    proc = subprocess.run(
        ["ffprobe", "-v", "error", "-select_streams", "a:0", "-show_entries", "stream=codec_name",
         "-of", "csv=p=0", str(source)],
        capture_output=True, text=True,
    )
    codec = proc.stdout.strip()
    if proc.returncode != 0 or not codec:
        raise Refusal(
            "source",
            f"track {track.index}: {source} has no audio stream ffmpeg can decode"
            + (f" ({proc.stderr.strip()})" if proc.stderr.strip() else ""),
        )
    return f"whole file, {codec}"


def check_only(config_path: Path, backend: str | None = None, art_preview: Path | None = None) -> int:
    """RB-1.2(c), `--check-only` / `--dry-run`: every refusal that needs no encoded audio.

    The config (track count, clock, `[art]` keys, `[out] rom`), the layout and the variant it
    selects, that variant's glyph atlas (RB-1.3), the art — generated into a temporary directory, so the box, palette and cover rules
    run for real — and each track's source. Nothing is written to the crate, so a run that is
    refused here costs seconds rather than an encode (ALBUM-PLAYER.md §9.2, item 6). The one
    limit left is `over-budget`, because the cart total depends on the encoded size.
    """
    config = Config(config_path, backend)
    _spec, variant, facts = layout_for(config.layout_variant, chrome_skin=config.layout_chrome)
    # The glyph atlas is the bake's next step after this one (`album_glyph_step`), and a variant
    # the layout spec declares can still have no derivable atlas (variant A: `pitch-not-tileable`).
    # Print mode writes nothing and takes a tenth of a second (RB-1.3).
    glyphs = subprocess.run(
        [sys.executable, str(REPO / "scripts" / "album_glyphs.py"), "--variant", variant.id, "--print"],
        capture_output=True, text=True,
    )
    if glyphs.returncode != 0:
        reason = (glyphs.stderr.strip() or glyphs.stdout.strip()).splitlines()[-1:] or ["(no message)"]
        raise Refusal("glyphs", f"layout variant {variant.id} has no glyph atlas: {reason[0]}")
    with tempfile.TemporaryDirectory() as tmp:
        art_meta = prepare_art(config, facts, Path(tmp))
        if art_preview is not None and art_meta is not None:
            import album_art  # Pillow, only when a preview is asked for
            album_art.write_preview((Path(tmp) / "art1.bin").read_bytes(), art_preview)
    backdrop_meta = prepare_backdrop(config, facts)
    shown = config_path.relative_to(REPO) if config_path.is_relative_to(REPO) else config_path
    print(f"album_bake --check-only: {shown}")
    print(f"  {len(config.tracks)} tracks, {config.backend} backend at clock {config.clock}, "
          f"layout variant {variant.id}, fixture={str(config.fixture).lower()}")
    if art_meta is None:
        print("  art: none")
    else:
        print(f"  art: {art_meta['w']}x{art_meta['h']} = {art_meta['tiles']} tiles")
    if config.viz_streams:
        try:
            shift = album_viz.tick_shift_for(config.rate_hz)
        except album_viz.Refusal as exc:
            raise Refusal(exc.rule, exc.detail) from exc
        print(f"  viz: {'+'.join(config.viz_streams)}, ticks of {1 << shift} samples (analysed after the encode); "
              f"cover pulse {config.viz_cover_pulse}")
    else:
        print("  viz: none ([viz] absent or empty: no analysis, no ALVZ1 bytes)")
    if backdrop_meta is None:
        print("  backdrop: none")
    else:
        print(f"  backdrop: {backdrop_meta['name']} = {backdrop_meta['tiles']} tiles, speed "
              f"{config.viz_backdrop_speed}, motion {config.viz_backdrop_motion}, pulse "
              f"{config.viz_backdrop_pulse}; BG pool "
              f"{facts.pool_distinct} of {facts.variant.tile_budget}")
    for track in config.tracks:
        print(f"  track {track.index}: {check_source(track)} — {track.source()}")
    if art_preview is not None and art_meta is not None:
        print(f"  art preview: {art_preview} (the cover as the GBA draws it, 2x)")
    if config.backend != "uli2":
        print("album_bake --check-only: PASS. Not checked: over-budget (a FLAC album's size depends on "
              "its audio; the bake refuses it after the pack).")
        return 0
    # RB-2: the cart total, estimated from the encoder's budget, so an album that cannot fit is
    # refused in seconds rather than after an encode of minutes. The estimate is an upper bound
    # (`fit_estimate`), so it is its own rule: the bake's `over-budget` still judges the real bytes.
    est = fit_estimate(config, facts, [estimate_track_samples(t, config.rate_hz) for t in config.tracks])
    for line in fit_lines(est):
        print(f"  {line}")
    if not est["fits"]:
        hint = (f"set [out] uli2_kbps = {est['fit_kbps']} (fidelity below the product density is "
                "unmeasured), or split the album" if est["fit_kbps"] is not None
                else "split the album across two ROMs")
        raise Refusal(
            "over-budget-estimate",
            f"the album's estimated cart total {est['total_bytes']} B (code reserve, the encoder's "
            f"budget of {est['audio_bytes']} B, art, viz and a {ALBM1_METADATA_ALLOWANCE} B metadata "
            f"allowance) is over the declared cart {est['cart_bytes']} B: {hint}",
        )
    print("album_bake --check-only: PASS. over-budget is estimated above; the bake judges the "
          "encoded bytes after the encode.")
    return 0


def bake(config_path: Path, backend: str | None = None) -> int:
    config = Config(config_path, backend)
    crate_dir = config_path.parent
    assets_dir = crate_dir / "assets"
    assets_rs_path = crate_dir / "src" / "assets.rs"
    layout_rs_path = crate_dir / "src" / "layout.rs"
    # 2b PR-(1)'s second rendering: the same derivation as sorted `key=value`. Build
    # output like the two generated modules, written by the same bake, and never tracked
    # (§2.3's rule: a report is regenerated, not committed). It sits beside the tracked
    # spec rather than in `src/` because nothing links it.
    report_path = crate_dir / "layout_report.txt"

    # `album-layout-gen` (§9.0's owner of nine register rows) runs here, on
    # purpose before any audio is touched: §6's reciprocal is computed against the
    # selected variant's declared cell count, so resolving the layout after the
    # packing would mean writing a manifest whose bar arithmetic describes a grid
    # the ROM has no way to draw. Nothing about this is a separate build step —
    # §5.0's step 5 and §11's PR-(1) row are explicit that `make album-bake` is
    # what runs the generator.
    spec, variant, facts = layout_for(config.layout_variant, chrome_skin=config.layout_chrome)
    # 2b PR-(4): the album's cover is generated *after* the layout is resolved (the box is
    # checked against the variant it derives) and *before* anything is written, so a refused
    # box never leaves a stale ART1 or a module whose pool term disagrees with the image.
    art_meta = prepare_art(config, facts, assets_dir)
    if art_meta is None:
        # `assets.rs` always includes the blob (the `AlignedArt` static needs a file even at
        # length 0), so a no-art album gets an empty one rather than a conditional include.
        assets_dir.mkdir(parents=True, exist_ok=True)
        write_atomic(assets_dir / "art1.bin", b"")
    # §8.1 R3: after the cover, so the budget is asked of the album as it ships; before the encode,
    # so an album whose backdrop does not fit is refused in a second rather than after minutes.
    backdrop_meta = prepare_backdrop(config, facts)
    longest_title: tuple[float, str] = (0.0, "")

    print(f"album_bake: {config_path.relative_to(REPO) if config_path.is_relative_to(REPO) else config_path}")
    print(
        f"album_bake: {len(config.tracks)} tracks, {config.backend} backend "
        f"({'one ULA2 album stream' if config.backend == 'uli2' else 'one GAFP blob per track'}), "
        f"{dec(config.rate_hz)} Hz stereo, cart {dec(config.cart_bytes)} B"
    )
    print(
        f"album_bake: layout: variant {variant.id} from "
        f"{DEFAULT_LAYOUT_SPEC.relative_to(REPO)}, bar grid {facts.variant.bar_cells} cells of "
        f"{facts.bar_cell_px} px = {facts.bar_px} px, region {facts.region[0]}x{facts.region[1]} tiles, "
        f"tile_budget {variant.tile_budget} — the grid every reciprocal below is computed for (§6)"
    )

    if art_meta is not None:
        print(f"album_bake: art: {art_meta['w']}x{art_meta['h']} = {art_meta['tiles']} tiles, "
              f"{art_meta['bytes']} B, sha256 {art_meta['sha256'][:16]}… (the pool term is the selection, "
              "not the variant's ceiling — Decision B, 2b PR-(4))")
        for line in art_meta["report"].splitlines():
            print("  " + line)

    work = Path(tempfile.mkdtemp(prefix="album-bake-"))
    try:
        prepared_cache: dict[tuple[str, int | None, int | None], tuple[Path, int]] = {}
        packed_cache: dict[str, dict] = {}
        tags_cache: dict[str, dict] = {}
        asset_region = bytearray()
        tracks: list[dict] = []
        viz_sources: list[tuple[Path, int]] = []
        cursor = 0

        # W3.1's asset shape: a `uli2` album is ONE continuous `ULA2` stream, so the
        # encode is one call for the whole album and it happens *before* the track
        # loop. The loop then addresses those bytes per track, and each track's
        # boundary is cross-checked against the container's own track table — the
        # same three-way agreement (config / prepared source / container) the per-blob
        # path does. `flac` packs one blob per track inside the loop, unchanged.
        uli2_shared: dict | None = None
        if config.backend == "uli2":
            for track in config.tracks:
                prepare_track(track, work, prepared_cache, config.rate_hz)
            wavs = [prepared_cache[(str(t.source()), *t.window())][0] for t in config.tracks]
            blob, ula2, uli_pin = encode_uli2_album(
                config,
                wavs,
                [(t.title or "", t.artist or "") for t in config.tracks],
                work,
            )
            prefix_fnv, suffix_fnv = content_pins(blob)
            uli2_shared = {
                # The blob-level facts. `frames` is the album stream's frame count
                # because that is the blob these tracks draw from; there is no
                # per-track frame count in a single stream, and inventing one here
                # would be the app doing the backend's geometry for it.
                "frames": ula2["n_frames"],
                "max_fixed_order": 0,
                "pin": uli_pin,
                "blob_sha256": hashlib.sha256(blob).hexdigest(),
                "fnv": fnv1a32_parts(blob),
                "prefix_fnv": prefix_fnv,
                "suffix_fnv": suffix_fnv,
                "asset_off": 0,
                "asset_len": len(blob),
            }
            asset_region += blob

        for track in config.tracks:
            wav, prepared_samples = prepare_track(track, work, prepared_cache, config.rate_hz)
            if prepared_samples == 0:
                raise Refusal("manifest-samples", f"track {track.index}: the prepared source is empty")
            digest = hashlib.sha256(wav.read_bytes()).hexdigest()

            if digest in packed_cache:
                entry = packed_cache[digest]
                print(
                    f"album_bake: track {track.index}: same source bytes as track "
                    f"{entry['index']} (sha256 {digest[:12]}) — one blob, aliased"
                )
            elif uli2_shared is not None:
                # Every track of a one-stream album addresses the same bytes; the fact
                # that differs per track is its range inside them, and that range is
                # the container's own statement, already held to the config and to the
                # prepared source above.
                n_samples = ula2["tracks"][track.index][1]
                recip = bar_recip(n_samples, facts.variant.bar_cells)
                assert_bar_reciprocal(track.index, n_samples, recip, facts.variant.bar_cells)
                entry = dict(
                    uli2_shared, index=track.index, recip=recip, n_samples=n_samples
                )
                packed_cache[digest] = entry
            else:
                gfp = work / f"track{track.index:02d}.gfp"
                pin = work / f"track{track.index:02d}_pin.rs"
                pack_track(wav, gfp, pin, track.index, config.rate_hz)
                container = read_container(gfp)
                # Refusal (c): the two files' own headers must agree.
                check_sample_agreement(track.index, prepared_samples, container)
                if container["rate_hz"] != config.rate_hz:
                    raise Refusal(
                        "rate",
                        f"track {track.index}: the packed container declares {container['rate_hz']} Hz, "
                        f"not the clock this album declares ({config.clock}, {config.rate_hz} Hz)",
                    )
                recip = bar_recip(container["total_samples"], facts.variant.bar_cells)
                assert_bar_reciprocal(track.index, container["total_samples"], recip,
                                      facts.variant.bar_cells)
                blob = gfp.read_bytes()
                prefix_fnv, suffix_fnv = content_pins(blob)
                entry = {
                    "index": track.index,
                    "n_samples": container["total_samples"],
                    "frames": container["frames"],
                    "max_fixed_order": container["max_fixed_order"],
                    "recip": recip,
                    "pin": read_pin_module(pin),
                    "blob_sha256": hashlib.sha256(blob).hexdigest(),
                    "fnv": fnv1a32_parts(blob),
                    "prefix_fnv": prefix_fnv,
                    "suffix_fnv": suffix_fnv,
                    "asset_off": len(asset_region),
                    "asset_len": len(blob),
                    "blob": blob,
                }
                if entry["pin"]["SAMPLES"] != container["total_samples"]:
                    raise Refusal(
                        "manifest-samples",
                        f"track {track.index}: the pin module's SAMPLES "
                        f"{entry['pin']['SAMPLES']} disagrees with the container's "
                        f"{container['total_samples']}",
                    )
                if entry["pin"]["FRAMES"] != container["frames"]:
                    raise Refusal(
                        "manifest-samples",
                        f"track {track.index}: the pin module's FRAMES {entry['pin']['FRAMES']} "
                        f"disagrees with the container's {container['frames']}",
                    )
                if entry["pin"]["MAX_FIXED_ORDER"] != container["max_fixed_order"]:
                    raise Refusal(
                        "manifest-samples",
                        f"track {track.index}: the pin module's MAX_FIXED_ORDER "
                        f"{entry['pin']['MAX_FIXED_ORDER']} disagrees with the container's "
                        f"{container['max_fixed_order']}",
                    )
                packed_cache[digest] = entry
                asset_region += blob

            # The tags belong to the *source*, not the prepared clip: two tracks that
            # window the same file must not disagree about its title. (`prepare_track`
            # is the one that says whether the source exists.)
            source = track.source()
            if str(source) not in tags_cache:
                tags_cache[str(source)] = read_tags(source)
            tags = tags_cache[str(source)] if track.title is None or track.artist is None else {}
            title = fold(track.title if track.title is not None else tags["title"])
            artist = fold(track.artist if track.artist is not None else tags["artist"])
            if not title:
                raise Refusal("title", f"track {track.index}: the folded title is empty")
            # §5.5's fit verdict, measured: the box is the width the selected
            # variant declares for the element that draws titles, and the width
            # is the folded string's advance sum at the face that element names.
            # The character-count box this replaces (`album_prep.title_fits`,
            # `TITLE_BOX_MAX`) is gone — D9's discharge says a count of
            # characters is not a box.
            #
            # What happens when a title is longer than the box is §5.5's rule, and
            # since 2a PR-(2) both halves of it exist. The over-long title is
            # elided to the last whole glyph that fits plus `...`, and the note in
            # the log says what will actually be drawn; that stays printed rather
            # than refused, exactly as §5.5 rules, because shortening somebody's
            # album title is an album decision and a person should see it in the
            # build output rather than be told to go change the file. The case
            # that *is* refused is the one elision cannot serve — a box that will
            # not hold the marker at all — and that is §9.0's `title-fit`, a spec
            # describing a box too small to render any title. `keep=0` because what
            # 2a's title band draws is the bare title: `meta.rs` stores the folded
            # name with no number prefixed, so the "never cut the track number"
            # half of the rule belongs to whichever scene composes `NN · Title`
            # (2b's list), and it passes that prefix's length here.
            fits, width, unwritten, box_px = facts.title_fit(title)
            rendered, whole = facts.title_render(title)
            if not fits:
                print(
                    f"album_bake: note: track {track.index} title {title!r} measures {width:.0f} px at "
                    f"{facts.title_element.face}'s declared raster, over the {box_px} px the "
                    f"{facts.variant.id} variant declares for element {facts.title_element.id}"
                    + (f"; no glyph for {unwritten!r}" if unwritten else "")
                    + (f" — §5.5's one-line elision draws {rendered!r} instead" if not whole else "")
                )
            longest_title = max(longest_title, (width, title))
            tracks.append(
                {
                    "start_sample": cursor,
                    "n_samples": entry["n_samples"],
                    "recip": entry["recip"],
                    "asset_off": entry["asset_off"],
                    "asset_len": entry["asset_len"],
                    "frames": entry["frames"],
                    "max_fixed_order": entry["max_fixed_order"],
                    "backend": BACKENDS[config.backend],
                    "cost_ceiling_permille": 0,
                    "title": title,
                    "artist": artist,
                    "fnv": entry["fnv"],
                    "prefix_fnv": entry["prefix_fnv"],
                    "suffix_fnv": entry["suffix_fnv"],
                    "blob_sha256": entry["blob_sha256"],
                    "pin": entry["pin"],
                }
            )
            cursor += entry["n_samples"]
            # ALVZ1's timeline is ALBM1's: each prepared track at the length the manifest gives it
            # (the ULI2 arm pads to whole periods, and album_viz pads the PCM to match).
            viz_sources.append((wav, entry["n_samples"]))

        album_title = fold(config.title)
        album_artist = fold(config.artist)
        # The same rule, and the same path, for the two strings the config declares
        # rather than the tracks: they are drawn in the same element (§5.0's element
        # table has one text span for the album's name), so they get the same verdict
        # and the same elision. `longest_title` is the widest *unelided* string the
        # album asked for, which is what the report's line is about.
        for what, text in (("[album] title", album_title), ("[album] artist", album_artist)):
            if not text:
                continue
            fits, width, unwritten, box_px = facts.title_fit(text)
            rendered, whole = facts.title_render(text)
            if not fits:
                print(
                    f"album_bake: note: {what} {text!r} measures {width:.0f} px at "
                    f"{facts.title_element.face}'s declared raster, over the {box_px} px the "
                    f"{facts.variant.id} variant declares for element {facts.title_element.id}"
                    + (f"; no glyph for {unwritten!r}" if unwritten else "")
                    + (f" — §5.5's one-line elision draws {rendered!r} instead" if not whole else "")
                )
            longest_title = max(longest_title, (width, text))
        if not album_title:
            raise Refusal("title", "[album] title folds to nothing")
        blob = build_albm1(
            album_title,
            album_artist,
            config.year,
            BACKENDS[config.backend],
            tracks,
            bytes(asset_region),
            bar_cells=facts.variant.bar_cells,
            rate_hz=config.rate_hz,
        )

        # Refusal (d): the writer's output, re-read structurally, before any
        # write lands. The host gate re-reads it through the shipping meta.rs.
        problems = audit_blob(blob, facts.variant.bar_cells)
        if problems:
            raise Refusal("audit", "; ".join(problems))

        packed_names = (
            set() if config.backend == "uli2"
            else {f"track{entry['index']:02d}.gfp" for entry in packed_cache.values()}
        )
        # 2b PR-(1)'s cart verdict, asked before the artifacts land: the code reserve is
        # reserved *before* the encoder sizes the audio (§10.1), so the only honest moment
        # to say "this album does not fit" is after the manifest's size is known and before
        # a byte is written. `over-budget` and `over-track-count` are this tool's now
        # (§9.0's register row, re-homed from Phase 3 by the same PR).
        viz_meta = prepare_viz(config, viz_sources)
        if viz_meta is not None:
            print(f"album_bake: viz: {viz_meta['report']}")
            readers = [scene.name for scene in facts.variant.scenes if scene.kind == "viz"]
            pulse = f"cover pulse ({config.viz_cover_pulse})"
            if readers:
                print(f"album_bake: viz: read by the {', '.join(readers)} scene and the {pulse} (VIZ, "
                      f"ALBUM-PLAYER.md §8.1); its {viz_meta['bytes']} B are priced in the cart budget below")
            else:
                print(f"album_bake: viz: note — variant {facts.variant.id} declares no `viz` scene, so only the "
                      f"{pulse} reads ALVZ1; its {viz_meta['bytes']} B are priced below")
        budget = rom_budget(facts, albm1_bytes=len(blob), audio_bytes=len(asset_region),
                            cart_bytes=config.cart_bytes,
                            viz_bytes=0 if viz_meta is None else viz_meta["bytes"])
        if config.backend == "uli2":
            # One blob, one name (W3.1's shape). It is build output like every other
            # byte here, and it is the file the two-bake leg of the pack gate compares
            # byte for byte — an encoder that is not deterministic is a product defect,
            # not a bake detail.
            write_atomic(assets_dir / ULI2_BLOB_NAME, bytes(asset_region))
        else:
            for entry in packed_cache.values():
                write_atomic(assets_dir / f"track{entry['index']:02d}.gfp", entry["blob"])
        write_atomic(assets_dir / "albm1.bin", blob)
        # Always written, like art1.bin: `assets.rs` includes it unconditionally, and an album
        # without `[viz]` gets an empty file — which is also what clears a previous bake's blob.
        write_atomic(assets_dir / "alvz1.bin", b"" if viz_meta is None else viz_meta["blob"])
        # Generated in the same pass, from the same derivation, as the manifest:
        # there is deliberately no window in which a tree carries a manifest whose
        # reciprocals were computed for one grid next to a module that declares
        # another. §9.0's `bar-cells-disagree` row is about the pair, and §6 names
        # the pair; `meta.rs`'s boot refusal stays as the backstop for a module
        # that went stale by some route this tool does not control (R11).
        write_atomic(layout_rs_path, layout_rs_text(facts).encode("utf-8"))
        layout_facts = read_layout_module(layout_rs_path)
        assert_bar_grid_agrees(
            facts.variant.bar_cells,
            bar_albm1_value(blob),
            int(layout_facts["BAR_CELLS"]),
            f"{_relative(DEFAULT_LAYOUT_SPEC)} variant {facts.variant.id}",
        )
        if layout_facts["LAYOUT_ID"] != facts.variant.id:
            raise Refusal(
                "audit",
                f"{_relative(layout_rs_path)} declares variant {layout_facts['LAYOUT_ID']!r}, this bake selected "
                f"{facts.variant.id!r} — the module that would compile is not the one this manifest was "
                "written for (§5.0)",
            )
        write_atomic(assets_rs_path, assets_rs(config, tracks, cursor, facts, longest_title, art_meta, viz_meta,
                                               backdrop_meta).encode("utf-8"))
        write_atomic(report_path, report_text(spec, [facts], budget=budget,
                                              budget_variant=facts.id).encode("utf-8"))
        # A track that left the config leaves its blob behind otherwise, and the
        # determinism leg would then be comparing a directory that carries a
        # track the manifest no longer names. `assets/` is generated (§2.3), so
        # this deletes only bytes a previous bake of this tool wrote. The other
        # backend's shape is included: switching an album from `flac` to `uli2`
        # (or back) must not leave a stale blob in the directory that the next
        # bake's file list will still show.
        for stale in sorted(assets_dir.glob("track*.gfp")):
            if stale.name not in packed_names:
                stale.unlink()
                print(f"album_bake: removed stale {stale.name} — no track in the config addresses it")
        if config.backend != "uli2" and (assets_dir / ULI2_BLOB_NAME).exists():
            (assets_dir / ULI2_BLOB_NAME).unlink()
            print(f"album_bake: removed stale {ULI2_BLOB_NAME} — this album's backend is {config.backend!r}")

        print(
            f"album_bake: layout audit — {_relative(DEFAULT_LAYOUT_SPEC)} declares "
            f"{', '.join(v.id for v in spec.variants)}, this album selected {facts.variant.id} "
            "(§5.0's generator runs inside this bake; the numbers below are derived from the spec and the "
            "tracked face files, and none of them is a constant in this file)"
        )
        for line in facts.lines(gate=variant.product):
            print(line)
        if not variant.product:
            print(
                f"  note: the selected variant is not product-eligible by its own `product` field; this ROM is "
                "an instrument, and §13's AP-3 would report it skipped with that reason (a fact about the "
                "config, not a refusal — §5.0's field exists so the choice is stated, not assumed)"
            )
        for other in spec.variants:
            if other.id == variant.id:
                continue
            try:
                other_facts = derive_variant(spec, other)
            except Refusal as exc:
                print(f"  variant {other.id}: not derivable — {exc.rule}: {exc.detail}")
                continue
            for line in other_facts.lines(gate=other.product):
                print(line)
        if longest_title[1]:
            box = facts.title_element.w if facts.title_element else 0
            print(
                f"  title fit (§5.5, measured at the declared face, never counted in characters): longest "
                f"folded string {longest_title[1]!r} = {longest_title[0]:.0f} px against a "
                f"{box} px box"
                + ("" if box else " — this variant declares no title text element, so it declares no box")
                + "; an over-long title is printed as a note, not refused (§5.5), and one-line elision "
                "belongs to the text module (2a PR-2), which is what makes any title renderable"
            )
        print(
            f"album_bake: layout: wrote {_relative(layout_rs_path)} "
            f"({len(layout_rs_text(facts).splitlines())} lines, untracked build output — §9.0's duty (i): "
            ".gitignore and `make clean` both name it) and {_relative(report_path)} (the same "
            "derivation as sorted key=value; `make album-layout-test` holds it byte-identical across two runs)"
        )
        print_census(config, tracks, bytes(asset_region), cursor, assets_dir, assets_rs_path)
        return 0
    finally:
        shutil.rmtree(work, ignore_errors=True)


def print_census(
    config: Config,
    tracks: list[dict],
    asset_bytes: bytes,
    album_samples: int,
    assets_dir: Path,
    assets_rs_path: Path,
) -> None:
    """The Q16 contribution: per-track cost of carriage, honestly labelled.

    These are asset-level means, not a worst-frame decode row — Q16 is the codec
    track's to close, and §10.2b says so. What the app can hand across is what a
    real pack of real music actually cost.
    """
    seconds_total = album_samples / config.rate_hz
    print("album_bake: Q16 census (asset-level mean, not a worst-frame decode row)")
    one_stream = len({track["asset_off"] for track in tracks}) == 1
    for index, track in enumerate(tracks):
        seconds = track["n_samples"] / config.rate_hz
        if one_stream:
            # Every track addresses the same bytes, so a per-track "kbit/s" would be
            # the album's rate divided by the track's length — a number about the
            # address, not about the cost. The range is the honest per-track fact.
            print(
                f"  track {index}: "
                f"{track['title']!r} "
                f"{dec(track['n_samples'])} samples, bytes "
                f"{dec(track['asset_off'])}..{dec(track['asset_off'] + track['asset_len'])} "
                f"of one stream, recip 0x{track['recip']:08x}"
            )
            continue
        kbit_s = track["asset_len"] * 8 / seconds / 1000 if seconds else 0.0
        print(
            f"  track {index}: "
            f"{track['title']!r} "
            f"{dec(track['n_samples'])} samples, {dec(track['asset_len'])} B, "
            f"{kbit_s:.1f} kbit/s, recip 0x{track['recip']:08x}, "
            f"sha256 {track['blob_sha256'][:12]}"
        )
    # Q15 says report the asset region as it is ("11.8 MB of a 32 MiB cart"), and
    # the minutes-per-cart figure as a *duration-weighted* mean so aliasing — a
    # fixture device, not a codec property — cannot make the cart look bigger
    # than it is. Both numbers are printed, labelled, for the same reason.
    # Bytes actually encoded, for the cart figure. With one blob per track the
    # duration-weighted sum counts a played blob per play, which is the formula the
    # R2 record's ~12.3 min figure came from — it stays. A one-stream album has one
    # blob for the whole album, so its cost is the region, once.
    encoded_bytes = len(asset_bytes) if one_stream else sum(track["asset_len"] for track in tracks)
    mean_kbit_s = encoded_bytes * 8 / seconds_total / 1000 if seconds_total else 0.0
    minutes_per_cart = (
        config.cart_bytes / (mean_kbit_s * 1000 / 8) / 60 if mean_kbit_s else 0.0
    )
    blobs = len({track["asset_off"] for track in tracks})
    print(
        f"  totals: {dec(len(asset_bytes))} B in the asset region of "
        f"{dec(config.cart_bytes)} B cart ({100 * len(asset_bytes) / config.cart_bytes:.1f}%), "
        f"{blobs} blob(s), {seconds_total / 60:.2f} album minutes"
    )
    print(
        f"  {mean_kbit_s:.1f} kbit/s duration-weighted asset-level mean => "
        f"~{minutes_per_cart:.1f} min/cart "
        f"(R2 measured ~{R2_MINUTES_PER_CART} min of real music; the region is "
        f"{'smaller than' if len(asset_bytes) < encoded_bytes else 'equal to'} the sum of the "
        f"tracks because "
        + (
            "every track addresses the same stream, and the region is the stream once"
            if one_stream
            else "an aliased pair shares one blob"
        )
        + ")"
    )
    print(f"album_bake: wrote {assets_dir}/albm1.bin, {blobs} blob(s), {assets_rs_path}")


# --- album-layout-gen: the tracked spec, the derived facts, the refusals ------
#
# §5.0's generator, and it lives inside this file on purpose: `make album-bake`
# is already the step that turns a tracked config into generated Rust, and §5.0's
# step 5 is the second half of that same step. A separate build target would put
# a second tool on a phase's critical path (§11's rule), and §11's 2a PR-1 row
# asks for it in these words: "`album-layout-gen` inside the existing
# `scripts/album_bake.py` (no new build target for it)".
#
# What it owns, because every one of these is a *derived* number and the plan
# spends a corrective (D9) on the cost of transcribing one:
#   * the band table and the region, from tile rows (§5.0);
#   * the legal art-box list, and the pool term taken at that list's ceiling — at
#     2a there is no album-side box to read, so the ceiling is what gets audited
#     (§7, §9.0's row);
#   * every fit box, from the declared element's box and the declared face's real
#     advance widths — never a character count (§5.5);
#   * the text-row counts, as `floor(element_height / row_px)`: a text-row count
#     is a *consequence* of a pitch, and §11's D9 records the doubled arithmetic
#     that follows from quoting one instead;
#   * the bar grid, fed *back* into the reciprocal arithmetic above so a variant's
#     cell count and the pack's reciprocals cannot drift apart (§6);
#   * the tile-pool audit per variant, with **both bounds** printed (§5.1).
#
# And §9.0's nine refusals 2a owns, each asserted by `id` by `--layout-self-test`
# on a spec written to be wrong about it. Seven read nothing but the spec and the
# tracked face files; `bar-cells-disagree` also reads the manifest, which is the
# whole point of that row; `title-fit` reads a *box* the spec declares, which is the
# whole point of its row (§5.5's elision is what turns an over-long title into a note,
# so the only title case left that is a build failure is a box too small to render one).

DEFAULT_LAYOUT_SPEC = REPO / "examples/album_player/layout_spec.toml"
DEFAULT_LAYOUT_RS = REPO / "examples/album_player/src" / "layout.rs"

#: §6's floor, quoted from the section. Its ceiling is arithmetic rather than
#: taste — `bar_recip` fits a `u32` while `bar_cells < n_samples`, which no real
#: track is near — and that ceiling is checked where the sample counts are known
#: (`bar_recip`, below). What this tool adds is one derived condition, for the
#: reason §6's own no-divide rule gives: a cell must be a whole number of pixels
#: inside the box the variant declares, or drawing the bar from a cell count needs
#: a divide in the UI path.
BAR_CELLS_FLOOR = 16

#: §9.0's register, the rows whose tool this is. Held as data so `--layout-self-
#: test` can assert each one fires, and so a refusal can quote the condition it
#: refused instead of paraphrasing it.
#: AP-6's hardware pools (ALBUM-PLAYER.md §5.1, read out of agb 0.25.0): OBJ tile data
#: is 1,024 4bpp tiles (32 KiB at 0x0601_0000), OAM is 128 entries, VPAL is 16 banks,
#: and the hardware draws at most 64 objects on one scanline. A variant's `obj_*`
#: fields are a *budget* against these, not a second copy of them.
OBJ_TILES_POOL = 1024
OBJ_ENTRIES_POOL = 128
OBJ_BANKS_POOL = 16
OBJ_PER_LINE_POOL = 64
#: Entries in one OBJ palette bank. A 4bpp object addresses a 16-entry palette, so this is the
#: hardware's width, not a knob — and it is the reason "how many OBJ palette banks does the chrome
#: need" is a derivation (§11's note (5), ruling 4b) and not a number the variant types.
OBJ_PALETTE_ENTRIES = 16

LAYOUT_REGISTER = (
    ("layout-variant-unknown", "`album.toml`'s `[layout] variant` names something the spec does not declare"),
    ("bands-not-tiling", "the band table does not tile exactly the declared screen rows, or a declared box falls outside its region"),
    ("pitch-not-tileable", "an element's row_px is not a whole number of tile rows or is below the declared face's line box at its declared raster, or that raster is neither a design size nor a whole multiple of one"),
    ("face-not-resolvable", "a declared face is not a tracked asset, or its licence rows are absent"),
    ("image-tiles-over-budget", "the resident-set pool sum — every declared scene's own tiles (resident, plus a projection for scenes not yet built) + the shared text term + authored chrome art — exceeds the declared tile_budget, or the declared resident set is above §5.1's layer cap"),
    ("scene-minimum", "a scene's own declared minimum cannot be met at the declared geometry"),
    ("bar-cells-out-of-range", "declared bar_cells is below §6's floor, or is not a whole number of pixels per cell in the box the variant declares. The third §6 range condition — a track so short its reciprocal would not fit the pack's u32 — is refused at the track, not at the grid, and so by the Phase-1 id `bar-reciprocal` (§9.0's `bar-cells-out-of-range` row says the same)"),
    ("bar-cells-disagree", "declared bar_cells is not the grid the ALBM1 reciprocals were computed for, or not the value in layout.rs"),
    ("item-order-not-slot-order", "the declared item order is not the left-to-right order of the slots the items name, so the ring would move backwards"),
    ("item-outside-band", "an item's cell leaves the art element it sits in"),
    ("item-overlaps-item", "two items occupy one tile: two indicators R6 cannot draw"),
    ("item-box-not-drawing", "an item's declared box is not the size of the [[chrome_icon]] drawings: an item is one object the size of its drawing, and the ring is drawn on the box (CHROME-ART-3, ALBUM-PLAYER.md §11 note (5a))"),
    ("item-activate-unknown", "an item's `activate` is outside the transport's closed vocabulary"),
    ("focus-indicator-over-budget", "the focus indicator's declared tiles push the chrome term past what `chrome_art_tiles` declares"),
    ("obj-pool-over-run", "a declared OBJ term is above the hardware pool it is a budget against (1,024 tiles / 128 entries / 16 banks / 64 per line)"),
    ("obj-over-budget", "the resident focus sprite plus the §5.7 chrome reservation exceed the variant's declared OBJ budget"),
    ("obj-term-over-ceiling", "the OBJ chrome term derived from the declared boxes and art is above the variant's declared OBJ ceiling (§11's note (5), ruling 4: an album whose geometry and art do not fit is a bake refusal)"),
    ("obj-line-over-ceiling", "the objects the derived chrome term puts on one scanline exceed the declared obj_per_line"),
    ("offset-on-bg-element", "an element the chrome does not draw as OBJ declares a dy_px — a map cell sits on the 8 px grid, so the offset would be silently ignored (§11's note (5), ladder step (d))"),
    ("offset-leaves-band", "an element's dy_px draws it outside its own band — a sprite is not clipped to a band, so it would draw over the next one"),
    ("scene-items-not-derived", "a scene declares an item count, which is runtime data from ALBM1, not a spec constant"),
    ("scene-focus-items-but-fill", "a scene whose kind has no item set declares `focus = \"items\"`"),
    ("scene-enter-not-a-policy", "a scene's `enter` is outside the four declared policies"),
    ("scene-cycle-not-a-bool", "`cycle` is not a boolean"),
    ("scene-ring-empty", "no scene is in the `L`/`R` ring, so every scene but the starting one is unreachable"),
    ("scene-boot-and-cycled", "the start screen — the first scene in the registry, the one the ROM opens on — "
     "declares `cycle = true` and so is reachable with `L`/`R`; or it is the only scene declared, so the "
     "registry's ring is empty and nothing else is reachable (ALBUM-UI.md §7.2, U15)"),
    ("title-fit", "a title the one-line elision still cannot render: the box the variant declares for the element that draws titles is narrower than the protected prefix plus the ellipsis marker at the declared face and raster (§5.5, D9). An over-long title on a box that is merely small is elided and printed as a note, so the input this row refuses is a box, not a string — which is why its leg narrows a box"),
    ("chrome-skin-unknown", "`album.toml`'s `[layout] chrome` names a skin the selected variant does not declare (CHROME-ART-2, ALBUM-PLAYER.md §11 note (5a))"),
    ("chrome-pattern-unmapped", "a chrome pattern does not declare one role per distinct colour of its source (or per mark of its builtin): a merge must be declared, never made silently"),
    ("chrome-icon-unmapped", "a [[chrome_icon]] does not declare one role per distinct opaque colour of its source: a merge must be declared, never made silently (CHROME-ART-3)"),
)

#: §9.0's two cart-budget rows, **re-homed from Phase 3 by 2b PR-(1)** (§11's 2b note:
#: "a generator that cannot say 'this album does not fit' is not a budget tool"). They
#: are a separate register because their inputs are an album and a track list, not
#: `layout_spec.toml` — and because the 2a register's count (nine) is a claim §13's
#: AP-3 row makes and this one must not silently inflate. `over-track-count` is the
#: Phase-1 `track-count` refusal under its §9.0 name: the row always existed, the
#: register is what had it unowned.
BUDGET_REGISTER = (
    ("over-budget", "code reserve (§10.1's 512 KiB) + ALBM1 (with its audio asset region inside it) + the art term exceeds the declared cart"),
    ("over-track-count", "more tracks than ALBM1 can carry (more than 32), refused at the config before a byte is packed"),
)

#: The tenth row of the same register, listed so it is never counted: 2a builds
#: the validator and the derived list, 2b ships the `[art]` key it reads (D2 keeps
#: that whole section a named refusal through 2a). It is reported named-and-
#: skipped, in the idiom AP-3 uses for a non-product variant — "rather than
#: claiming nine" (§13's AP-3 row, §9.0's note under its register).
ART_ROW_NOT_FIREABLE_YET = (
    "art-box-not-derived",
    "[art] box is not one the selected variant derives",
    "2a owns the derived list and the validator; the value this refusal reads lives in "
    "album.toml's [art], which D2 keeps a `config-section` refusal through 2a",
)

#: Element kinds the spec may declare. Anything else is a spec error: §5.0's
#: element table is small on purpose, so a kind not in it is a typo.
ELEMENT_KINDS = ("text", "art", "bar")
#: §5.2's scene table as a **closed vocabulary** (2b PR-(1), ALBUM-PLAYER.md §11's
#: 2b note). A scene's `kind` is how its tile terms are derived, and it is declared
#: rather than read off the scene's name: the audit sums a *resident set*, so a
#: name-keyed rule ("a scene called `art` holds an image") would make a second
#: album's scene set a code change instead of a config one. The terms below are the
#: scene's *own* tiles — what it adds to the variant:
#:   * `fill`      — nothing: a flat region fill is the shared region-backing tile,
#:                   already counted in the chrome term;
#:   * `text`      — nothing: glyphs come from the variant's one shared atlas (§5.5a's
#:                   one face per variant), which is a variant term and not a scene's;
#:   * `art`       — the image term at the variant's derived ceiling (no album-side box
#:                   exists until `[art]` lands in 2b, §5.0);
#:   * `composite` — the sum of the image terms of the art elements it declares, and
#:                   the shared atlas if it declares text;
#:   * `viz`       — the meter's segment tiles (`VIZ_TILES`, ALBUM-PLAYER.md §8.1). Counted
#:                   once however many viz scenes a variant declares, because they share one set.
SCENE_KINDS = ("fill", "text", "art", "composite", "viz")
#: `examples/album_player/src/ui/scene/meter.rs`'s `TILE_COUNT`: the meter's 15 segments.
#: The ROM asserts `viz::TILE_COUNT == layout::POOL_VIZ`, so the two cannot drift.
VIZ_TILES = 15
#: ALBUM-UI.md §1.2's closed activation vocabulary. An item's `activate` is one of
#: these and nothing else: the verbs are the transport's, and a typo would be a
#: dead item rather than a build failure (`item-activate-unknown`).
ITEM_ACTIONS = ("track_prev", "transport_toggle", "track_next")
#: ALBUM-UI.md §3's scene interaction fields. `focus` is required and is checked
#: for agreement with `kind` (a flat fill has no items; a text scene is made of
#: them); `enter` and `edge` only mean anything to a scene that can hold focus, so
#: they default and are refused outside their vocabularies; `cycle` defaults to
#: true and is the only thing that keeps a boot screen out of the `L`/`R` ring.
SCENE_FOCUS = ("items", "none")
SCENE_ENTER = ("now_playing", "first", "last", "remembered")
SCENE_EDGE = ("exit_to_chrome", "wrap")
ATLAS_MODES = ("static", "per-cell")
PALETTE_ROLES = ("text", "chrome", "art", "viz", "game")

#: §10.1's cart budget, re-homed to this tool by 2b PR-(1) (§9.0's register row:
#: "a generator that cannot say 'this album does not fit' is not a budget tool").
#: The code reserve is what §10.1 reserves *before* the encoder sizes audio: every ROM byte that
#: is not ALBM1, ART1 or ALVZ1 (code, the IWRAM/EWRAM load images, glyphs, layout, chrome).
#: It was 256 KiB until 2026-12-11, when a 45-minute album that passed `over-budget` failed to
#: link 91,684 B past the cart. Measured that day as ROM size − (albm1 + art1 + alvz1) on the
#: tracked album: 420,053 B for the audited image (`make album-rom`) and 414,069 B
#: for the listener image `generate.sh` builds. 512 KiB keeps 104–110 KB of margin for per-album
#: glyphs and art and for code growth; the linker is still the final word.
#: A 4 bpp tile is 32 B, which is what prices an art box until `album_art.py` exists.
CODE_RESERVE_BYTES = 512 * 1024
ART_TILE_BYTES = 32
REPORT_SCHEMA = "album-layout-report/1"

#: 2b PR-(2)'s measured coefficients: the render probe's live-audio legs, from
#: `examples/album_probe/src/bin/render_probe.rs` (AP-3b's L1-L4), run headless on
#: mGBA with the tree's usual arm (WAITCNT 4/2) on 2026-11-25. The bin prints sums,
#: counts, minima and maxima; the means below are derived on the host, which is the
#: rule the ROM follows (§6 keeps a divide off the measured path).
#:
#: These are **mGBA numbers**. §13 AP-3b says the hardware leg for each is AP-7's,
#: and this file keeps that distinction rather than upgrading an emulator reading to
#: a law: every term below names which row it came from, and the report's
#: `[measurement render]` block carries the raw folds so a later run can disagree
#: with these numbers visibly instead of silently.
MEASURED_RENDER_AT = (
    "2b PR-(2) render probe (AP-3b L1-L4), mGBA headless, WAITCNT 4/2, audio live, "
    "2026-11-25; means derived host-side from the bin's fold sums and counts"
)
#: L1, one changed bar cell (8x8) — the element row §10.2 prices as 1-2 tiles.
MEASURED_BAR_CELL_LIVE = 489
#: L1, one clock digit: two tile rows at the 16 px pitch.
MEASURED_CLOCK_DIGIT_LIVE = 963
#: L1, one cell re-shown with the `(tileset, index)` it already holds. The plan
#: expected "near-free" (agb's early-out); the measurement says 83% of a changed
#: cell, because `set_tile_at_pos` adds and removes a reference *before* it compares
#: the map entries (`regular_background.rs:360-378`). The saving is the map write
#: and the dirty mark, not the allocator churn.
MEASURED_UNCHANGED_CELL_LIVE = 407
#: L2, a whole 600-cell region repaint (30x20), mean of eight windows.
MEASURED_REGION_600_LIVE = 550_437
#: L2's per-cell figure: the coefficient the arithmetic terms below use.
MEASURED_REGION_PER_CELL_LIVE = 917
#: L3, the priority store itself: `set_priority` is two stores and a field write.
MEASURED_SET_PRIORITY_WRITE_LIVE = 73
#: L3, the whole switch: set_priority + show + commit with both scenes resident.
#: The commit is the price (mean 212,102 c, max 280,360 c — one video period's halt
#: is the worst case, and §5.1's "tens of cycles" was right about the *write* only).
MEASURED_SCENE_SWITCH_LIVE = 212_386
#: L4: the stand-up of art (256) + atlas (188) + icons (16), 856 cell references.
MEASURED_POOL_DISTINCT = 460
MEASURED_POOL_REFS = 856
MEASURED_POOL_SHARED = 189
MEASURED_POOL_MAX_REFS = 45
MEASURED_POOL_SLOTS = 512

#: The per-tile coefficient the *arithmetic* terms (title line, the declared
#: region) multiply by. It is L2's per-cell figure, not AP-0's 1,242: the probe
#: measured the app's own repaint shape, and the difference is the allocator's
#: dedupe on repeated tiles rather than a correction to AP-0's upload leg.
CYCLE_PER_TILE_LIVE = MEASURED_REGION_PER_CELL_LIVE
CYCLE_COEFFICIENT_SOURCE = (
    "2b PR-(2) render probe L2: 600-cell region repaint, live audio, "
    f"{MEASURED_REGION_600_LIVE} c / 600 cells = {MEASURED_REGION_PER_CELL_LIVE} c per cell "
    "(mean of 8 windows); the arithmetic terms below multiply by it, and the terms the "
    "probe measured directly are tagged measured instead"
)


def git_tracked(path: Path) -> bool:
    """Is this path tracked in git? (§5.5's face rule, and the only way to ask it.)

    A face that is *present* but untracked is exactly the state that matters: a
    clone of this tree has no such file, and a fit or pool leg that depends on a
    file only one machine has is that machine's gate, not the plan's.
    `git ls-files --error-unmatch` is the question, not a proxy for it.
    """
    try:
        rel = path.resolve().relative_to(REPO)
    except ValueError:
        return False
    proc = subprocess.run(
        ["git", "-C", str(REPO), "ls-files", "--error-unmatch", str(rel)],
        capture_output=True,
    )
    return proc.returncode == 0


def ceil_div(value: int, by: int) -> int:
    return -(-value // by)


def _checked(doc: dict, allowed: tuple[str, ...], where: str) -> dict:
    """Unknown keys are refused, never ignored.

    The same reasoning as `config-section`: a spec key this generator silently
    ignores is a spec that lies about what it controls, and a typo in `row_px`
    would otherwise become a default nobody wrote.
    """
    unknown = sorted(set(doc) - set(allowed))
    if unknown:
        raise Refusal(
            "spec",
            f"{where}: unknown key(s) {', '.join(unknown)}; this spec declares {', '.join(allowed)}",
        )
    return doc


def _int(doc: dict, field: str, where: str, minimum: int | None = None) -> int:
    value = doc.get(field)
    if isinstance(value, bool) or not isinstance(value, int):
        raise Refusal("spec", f"{where}: {field} is required and must be an integer")
    if minimum is not None and value < minimum:
        raise Refusal("spec", f"{where}: {field} {value} is below {minimum}")
    return value


class FaceSpec:
    """One `[[face]]`: a tracked cut, the raster it is declared at, its licence rows."""

    KEYS = ("id", "file", "raster", "product_face", "licence", "parent")

    def __init__(self, doc: dict, index: int) -> None:
        _checked(doc, self.KEYS, f"[[face]] #{index}")
        self.index = index
        self.id = str(doc.get("id", ""))
        self.file = str(doc.get("file", ""))
        self.raster = doc.get("raster")
        self.product_face = doc.get("product_face")
        self.licence = list(doc.get("licence", []))
        self.parent = str(doc.get("parent", ""))
        for field in ("id", "file", "licence"):
            if not getattr(self, field):
                raise Refusal("spec", f"[[face]] #{index}: `{field}` is required (§5.5: a tracked cut, and its licence rows)")
        if not isinstance(self.raster, int) or isinstance(self.raster, bool) or self.raster <= 0:
            raise Refusal("spec", f"[[face]] {self.id or index}: raster must be a positive pixel size")
        if not isinstance(self.product_face, bool):
            raise Refusal("spec", f"[[face]] {self.id}: product_face must be a boolean (§5.5's ruling is a property of the asset, not of a variant's wish)")
        if not self.file.endswith(".ttf"):
            raise Refusal("spec", f"[[face]] {self.id}: {self.file} is not a .ttf")

    def path(self) -> Path:
        path = Path(self.file)
        return path if path.is_absolute() else REPO / path

    def licence_paths(self) -> list[Path]:
        out = []
        for name in self.licence:
            path = Path(name)
            out.append(path if path.is_absolute() else REPO / path)
        return out


#: §5.5's one-line elision marker, and §5.5a's reason it is three periods rather than
#: U+2026: a real ellipsis is a glyph the atlas has to carry, which is one more glyph ×
#: two tile rows = 190 tiles and a distinct-pool cap of 190, moving §5.1's 444/488 to
#: 446/490. Three periods cost three advances and no table entry, so every number in
#: §5.1's tables stays exactly as printed. The marker travels into the generated text
#: module as `ELLIPSIS`; the leg in `--layout-self-test` compares the two.
ELLIPSIS = "..."


class FaceMetrics:
    """What a declared face's own tables say at a declared raster.

    Every number here comes out of the file the spec names — §9.0's `pitch-not-
    tileable` row says the tool reads "the tracked face's line metrics", and §5.1
    is emphatic that the refusal "cites the declared face's metrics rather than a
    range of allowed numbers". Nothing is transcribed from ALBUM-PLAYER.md, which
    is exactly why this can disagree with the document, and did not.
    """

    def __init__(self, face: FaceSpec, tile_px: int) -> None:
        self.face = face
        self.path = face.path()
        self.raster = face.raster
        self.tile_px = tile_px
        if not self.path.exists():
            raise Refusal(
                "face-not-resolvable",
                f"[[face]] {face.id}: {face.file} does not exist, so the declared face cannot be read "
                "(§5.5a's step 1 is the `pyftsubset` cut that makes it exist)",
            )
        if not git_tracked(self.path):
            raise Refusal(
                "face-not-resolvable",
                f"[[face]] {face.id}: {face.file} is present but not tracked in git, so a clone of this tree "
                "cannot read it — and a variant whose face resolves only on one machine is a gate that passed "
                "on that machine (§5.5, §13's AP-3 rule about what a green says it did not look at)",
            )
        missing = [
            str(path.relative_to(REPO))
            for path in face.licence_paths()
            if not path.exists() or not git_tracked(path)
        ]
        if missing:
            raise Refusal(
                "face-not-resolvable",
                f"[[face]] {face.id}: licence rows absent or untracked: {', '.join(missing)} (§5.5's licence rows)",
            )
        if TTFont is None:
            # "A declared face is not a tracked asset" is the row's condition, and
            # without a reader *no* face in the spec is resolvable. The honest
            # answer is that row, not a traceback in the middle of a bake.
            raise Refusal(
                "face-not-resolvable",
                f"[[face]] {face.id}: fontTools is not importable, so no declared face can be read here "
                "(`pip install fonttools`) — the metrics are what §9.0's face rows cite",
            )
        self._measure()

    def _measure(self) -> None:
        font = TTFont(str(self.path))
        upem = self.upem = font["head"].unitsPerEm
        cmap = font.getBestCmap()
        glyph = font["glyf"]
        hmtx = font["hmtx"]
        head = font["hhea"]
        self.ascender, self.descender, self.line_gap = head.ascender, head.descender, head.lineGap
        self.mapped = sorted(cmap)
        self.mapped_count = len(self.mapped)
        raster = self.raster

        def on_grid(value: int) -> bool:
            """Does this many font units land on a whole pixel at this raster?

            Integer arithmetic, on purpose: neither 4/800 nor 5/1000 is exactly
            representable in binary floating point, so a float-epsilon test calls a
            landable advance off the grid. That is how the first version of this
            method reported 95 off-grid codepoints where §5.1's table says 94 —
            a discrepancy that was in the tool, not in the table.
            """
            return (int(value) * raster) % upem == 0

        # `design_px`: the smallest pixel size at which this face is entirely on
        # the pixel grid — its design size, derived rather than read out of a
        # filename. Every coordinate and advance in the cut is an integer multiple
        # of `g`, and scaled by raster/upem it stays integral exactly when
        # upem/gcd(g, upem) divides the raster, which is the statement §5.5's rule
        # ("a design size or a whole multiple of one") makes about a pixel font.
        # The measured counts below are what make it a measurement rather than a
        # formula agreeing with itself.
        values: set[int] = set()
        outlined = 0
        for code in self.mapped:
            name = cmap[code]
            values.add(int(hmtx[name][0]))
            contoured = glyph[name]
            if not contoured.numberOfContours:
                continue
            outlined += 1
            coordinates = contoured.getCoordinates(glyph)[0]
            values.update(int(x) for (x, _) in coordinates)
            values.update(int(y) for (_, y) in coordinates)
        shared = 0
        for value in values:
            shared = math.gcd(shared, abs(value))
        self.design_px = upem // math.gcd(shared or upem, upem)
        self.outlined = outlined

        # Which glyphs are off the grid at the declared raster, in both senses
        # §5.1's grid column separates, and the advance table its capacity column
        # comes from. `off_grid_outlined` counts the ones whose *ink* lands between
        # the tile grid's lines — that is the "94 of 94" column; `off_grid` also
        # counts a glyph whose ink is fine but whose advance is fractional, which is
        # a real defect at half scale (a 2.5 px space) and is why a *declared*
        # raster is held to the stricter of the two rather than to the one that
        # matches a table's denominator.
        self.advance_units: dict[str, int] = {}
        self.advances: dict[str, float] = {}
        printable_units: list[int] = []
        off_grid_ink = 0
        off_grid_any = 0
        tallest_ink_units = 0
        for code in self.mapped:
            name = cmap[code]
            units = int(hmtx[name][0])
            char = chr(code)
            self.advance_units[char] = units
            self.advances[char] = units * raster / upem
            ink_off = False
            contoured = glyph[name]
            if contoured.numberOfContours:
                coordinates = contoured.getCoordinates(glyph)[0]
                ys = [y for (_, y) in coordinates]
                tallest_ink_units = max(tallest_ink_units, max(ys) - min(ys))
                ink_off = any(not on_grid(x) or not on_grid(y) for (x, y) in coordinates)
            if ink_off:
                off_grid_ink += 1
            if ink_off or not on_grid(units):
                off_grid_any += 1
            if 0x21 <= code <= 0x7E:
                printable_units.append(units)
        self.off_grid = off_grid_any
        self.off_grid_outlined = off_grid_ink
        self.grid_aligned = off_grid_any == 0
        self.printable = len(printable_units)
        mean_units = sum(printable_units) / len(printable_units) if printable_units else 0.0
        self.avg_advance_px = mean_units * raster / upem
        self.max_advance_units = max(printable_units) if printable_units else 0
        self.max_advance_px = self.max_advance_units * raster / upem
        self.ink_px = tallest_ink_units * raster / upem
        # §5.1's "chars in a 240 px line" column: a pessimistic full-width capacity
        # figure, floor of a line edge to edge across the screen, never a floor on
        # what a list with margins and a duration column can show.
        self.cells_in_240px = math.floor(240 / self.avg_advance_px) if self.avg_advance_px else 0

        # The line box, from the face's own `hhea` triple in integer units at the
        # declared raster: ceil of (ascender - descender + lineGap) x raster / upem.
        # This is the number §5.1's table is — 16 px for `ark10` at 10, 12 px for
        # `fusion8` at 8, 13 px for `ark10` at 8 (a figure no rounding rule in prose
        # produced: it is ceil(12.8)) — and it is the arithmetic behind §5.0's "the
        # title band's 2 rows = 16 px is a floor, not a taste call", because the
        # smallest line box either tracked face produces at any legal raster is two
        # tile rows.
        height = (self.ascender - self.descender + self.line_gap) * raster
        self.line_box_px = ceil_div(height, upem)
        self.min_row_px = self.tile_px * ceil_div(self.line_box_px, self.tile_px)
        self.tile_rows_per_line = ceil_div(self.line_box_px, self.tile_px)

    def measure_text(self, text: str) -> tuple[int, str]:
        """The width a string occupies, in the file's own units, and what has no glyph.

        Units, not pixels: §5.5's fit verdict is then an integer comparison against
        a box, with no rounding step between measuring a string and deciding whether
        it fits in it.
        """
        total = 0
        missing = ""
        for char in text:
            units = self.advance_units.get(char)
            if units is None:
                missing += char
            else:
                total += units
        return total, missing

    def width_px(self, text: str) -> tuple[float, str]:
        """The same width in pixels, for a log line a person reads."""
        units, missing = self.measure_text(text)
        return units * self.raster / self.upem, missing

    def fits(self, text: str, box_px: int) -> tuple[bool, float, str]:
        """§5.5's fit verdict: a measured pixel width compared to a declared box.

        Never a count of characters, and never a float comparison: the same
        inequality as `width_px(text) <= box_px`, done before the division.
        """
        units, missing = self.measure_text(text)
        return units * self.raster <= box_px * self.upem, units * self.raster / self.upem, missing

    def fits_units(self, units: int, box_px: int) -> bool:
        """The same verdict with the measuring already done.

        `elide` needs it per candidate cut, and a cut is a prefix of a string it has
        already measured — so the inequality lives here once and both callers use it.
        """
        return units * self.raster <= box_px * self.upem

    def elide(self, text: str, box_px: int, keep: int = 0) -> str:
        """§5.5's one-line elision: `text` as it can be drawn inside `box_px`, never wrapped.

        The rule as §5.5 states it: *"measure, and if it does not fit, cut at the last whole
        glyph that fits plus an ellipsis; **the track number is never cut**, because `NN ·` is
        the part a listener uses to ask for the song"*. `keep` is that sentence as a number:
        the count of leading code points that may not be cut. A caller drawing a bare title —
        which is all 2a's title band draws — passes 0; a list row drawing `NN · Title` passes
        the length of its prefix. Cutting at a code-point boundary is not a simplification:
        cutting mid-glyph is what "the last whole glyph that fits" rules out.

        Returns `""` when not even `keep` code points plus the marker fit the box. That is not
        an album's fault, and it is the one condition §9.0's `title-fit` row refuses: a box
        narrower than the ellipsis at the declared face and raster cannot render any title at
        all, elided or not.

        Code points the face has no glyph for are left in place at width zero, as
        `measure_text` counts them: eliding is a decision about width, and §5.5 keeps "no
        glyph" a separate verdict. `fits` still reports them.
        """
        chars = list(text)
        # Prefix sums of the advances, so each candidate cut costs one addition. The empty
        # prefix is index 0 and `cut[n]` is the width of the first n code points.
        cut = [0]
        for char in chars:
            cut.append(cut[-1] + self.advance_units.get(char, 0))
        if self.fits_units(cut[-1], box_px):
            return text
        keep = max(0, min(keep, len(chars)))
        marker = sum(self.advance_units.get(char, 0) for char in ELLIPSIS)
        if not self.fits_units(cut[keep] + marker, box_px):
            return ""
        # `cut[n]` is a prefix sum from 0, so for any n >= keep it already includes the
        # protected prefix: the width of "prefix + the first n code points + marker" is one
        # addition, and the first n from the top that fits is "the last whole glyph that
        # fits plus an ellipsis".
        for n in range(len(chars), keep - 1, -1):
            if self.fits_units(cut[n] + marker, box_px):
                return "".join(chars[:n]) + ELLIPSIS
        return "".join(chars[:keep]) + ELLIPSIS


class BandSpec:
    KEYS = ("id", "rows", "always")

    def __init__(self, doc: dict, where: str) -> None:
        _checked(doc, self.KEYS, where)
        self.id = str(doc.get("id", ""))
        if not self.id:
            raise Refusal("spec", f"{where}: id is required")
        self.rows = _int(doc, "rows", f"[[band]] {self.id}", 1)
        always = doc.get("always")
        if not isinstance(always, bool):
            raise Refusal("spec", f"{where}: always must be a boolean (§5.0: what is always shown is declared)")
        self.always = always
        # Filled in by the derivation, bottom-up: the always-shown bands are the
        # bottom of the screen and the region is everything above them (§5.0's
        # figure: region, then title band, then chrome at y=144).
        self.screen_row = 0


class SceneSpec:
    KEYS = ("name", "phase", "band", "kind", "resident", "min_visible_rows", "min_boxes", "shares_image",
            "focus", "enter", "edge", "cycle")

    def __init__(self, doc: dict, where: str) -> None:
        # ALBUM-UI.md §6/G8's row is checked *before* the unknown-key check, because the
        # key it refuses is by construction not one of `KEYS`: the message has to name the
        # temptation ("a count on a scene") rather than report a typo.
        for forbidden in ("items", "item_count", "n_items", "rows"):
            if forbidden in doc:
                raise Refusal(
                    "scene-items-not-derived",
                    f"{where}: a scene may not declare {forbidden!r} — a scene's item count is runtime "
                    "data derived from ALBM1 (`n_tracks`) and the window geometry, so a declared number "
                    "would be wrong for every album but one (ALBUM-UI.md §6, G8)",
                )
        _checked(doc, self.KEYS, where)
        self.name = str(doc.get("name", ""))
        self.phase = str(doc.get("phase", ""))
        self.band = str(doc.get("band", ""))
        if not self.name or not self.band or not self.phase:
            raise Refusal("spec", f"{where}: name, phase and band are required (§5.2's scene registry; `phase` is which phase builds it)")
        # 2b PR-(1): the two fields that turn §5.2's scene table into something the
        # audit can sum. Both are required, because a default would be the count-shaped
        # assumption this PR exists to remove: a scene with no declared kind has no
        # derivable tile term, and silence about residency is how a scene's tiles get
        # discovered at run time instead of refused at bake time (R14).
        self.kind = str(doc.get("kind", ""))
        if self.kind not in SCENE_KINDS:
            raise Refusal(
                "spec",
                f"{where}: kind {self.kind!r} is not one of {', '.join(SCENE_KINDS)} — §5.2's scene "
                "vocabulary is closed, because the resident-set audit derives a scene's tile term from "
                "this field (ALBUM-PLAYER.md §11's 2b PR-(1))",
            )
        resident = doc.get("resident")
        if not isinstance(resident, bool):
            raise Refusal(
                "spec",
                f"{where}: resident must be a boolean. §5.1's residency is per scene: a count cannot say "
                "*which* scene holds tiles, and the audit sums the scenes a ROM actually keeps resident",
            )
        self.resident = resident
        # 2b PR-(3): a scene that draws *another scene's* image (the title card's cover
        # vs the art scene's). Declaring it is what keeps the projection sum from
        # counting one tracked asset twice; the validation lives in `_scenes`, where
        # the named scene's derived box list is available.
        self.shares_image = str(doc.get("shares_image", ""))
        # ALBUM-UI.md §3/§6: the interaction half of a scene. `focus` is required,
        # because "can this scene ever hold the focus" is what decides whether `Up`
        # hands it one (R4's empty set) — and because it is the field that makes the
        # two consistency refusals possible: a flat fill with items, or a text scene
        # with none, is a declaration that is a lie.
        # Which kinds *can* have a derived item set. `text` gets one from ALBM1 + the window;
        # the other kinds draw no rows, so a claim of items is unbacked today. Kept as a fact
        # beside `kind` rather than inline in the rule, so adding a kind that carries items is
        # one edit and the rule follows.
        self.has_item_set = self.kind == "text"
        self.focus = str(doc.get("focus", ""))
        if self.focus not in SCENE_FOCUS:
            raise Refusal(
                "spec",
                f"{where}: focus {self.focus!r} is not one of {', '.join(SCENE_FOCUS)} — §3's scene "
                "contract: a scene either has items a thumb can reach or it has none, and the shell "
                "reads this field to decide whether `Up` hands the focus over",
            )
        self.enter = str(doc.get("enter", "first"))
        if self.enter not in SCENE_ENTER:
            raise Refusal(
                "scene-enter-not-a-policy",
                f"{where}: enter {self.enter!r} is not one of {', '.join(SCENE_ENTER)} — this is the "
                "policy `enter()` receives (ALBUM-UI.md §1.6), so a typo would be a scene that cannot "
                "say where it enters",
            )
        self.edge = str(doc.get("edge", "exit_to_chrome"))
        if self.edge not in SCENE_EDGE:
            raise Refusal(
                "spec",
                f"{where}: edge {self.edge!r} is not one of {', '.join(SCENE_EDGE)} — a scene's edge "
                "behaviour is declared per scene (ALBUM-UI.md §1.3 R4), because the list exits to the "
                "chrome while a grid would wrap",
            )
        # §4.1/§6's one consistency rule, and it is a *lie-detector*, not a taste rule.
        #
        # **`focus = "none"` is legal on any scene** (2026-11-28 review): it is a configurable
        # field, and a scene that does not want the focus — a credits panel, a lyrics page, an
        # information screen that happens to be `kind = "text"` — is a design decision, not a spec
        # error. Refusing to *build* it would be the bake making that decision, which is exactly
        # what a declared field exists to avoid. The runtime side already says the same thing:
        # `items() == 0` means `Up` never hands the pane over (§1.4), and losing focus is "a
        # notification, not a veto" (R5).
        #
        # What *is* refused is the opposite claim: a scene whose kind derives no item geometry
        # still saying `focus = "items"`. Nothing declares the items such a scene would walk, so
        # the claim is one no audit and no `items()` can make true (ALBUM-UI.md §3, G8).
        if not self.has_item_set and self.focus == "items":
            raise Refusal(
                "scene-focus-items-but-fill",
                f"{where}: kind = {self.kind!r} declares focus = \"items\" — a scene's item set has to be "
                "derivable from something, and this kind derives none (the rows of a text scene are "
                "ALBM1's track count and the window geometry), so the declaration cannot be made true "
                "by any `items()` (ALBUM-UI.md §3, §6)",
            )
        cycle = doc.get("cycle", True)
        if not isinstance(cycle, bool):
            raise Refusal(
                "scene-cycle-not-a-bool",
                f"{where}: cycle must be a boolean — it is the only thing keeping a boot screen out of "
                "the `L`/`R` ring (ALBUM-UI.md §1.5, U15), so \"mostly\" is not an answer",
            )
        self.cycle = cycle
        self.min_visible_rows = None
        self.min_boxes = None
        for field in ("min_visible_rows", "min_boxes"):
            if doc.get(field) is not None:
                value = _int(doc, field, f"[[scene]] {self.name}", 0)
                setattr(self, field, value)


class ElementSpec:
    KEYS = ("id", "kind", "band", "scene", "x0", "y0", "x1", "y1", "face", "row_px", "banks", "dy_px")

    def __init__(self, doc: dict, where: str) -> None:
        _checked(doc, self.KEYS, where)
        # A declared vertical pixel offset (`CHROME-OBJ` ladder step (d), ALBUM-PLAYER.md §11 note
        # (5)): the element's cells, its `Write` plan and its OAM entries are unchanged, and only the
        # y its objects are drawn at moves. Only an OBJ element can take one — a BG cell sits on the
        # 8 px grid — so the derivation refuses it anywhere else (`offset-on-bg-element`) rather than
        # ignoring it, and refuses an offset that moves the drawing out of its band
        # (`offset-leaves-band`).
        self.dy_px = _int(doc, "dy_px", f"[[element]] {doc.get('id', '')}") if "dy_px" in doc else 0
        self.id = str(doc.get("id", ""))
        self.band = str(doc.get("band", ""))
        if not self.id or not self.band:
            raise Refusal("spec", f"{where}: id and band are required")
        where = f"[[element]] {self.id}"
        self.kind = str(doc.get("kind", ""))
        if self.kind not in ELEMENT_KINDS:
            raise Refusal("spec", f"{where}: kind {self.kind!r} is not one of {', '.join(ELEMENT_KINDS)}")
        self.scene = str(doc.get("scene", ""))
        self.face = str(doc.get("face", ""))
        self.row_px = doc.get("row_px", 0)
        if self.row_px is None:
            self.row_px = 0
        self.row_px = _int(doc, "row_px", where, 0) if doc.get("row_px") is not None else 0
        if self.kind == "text" and self.row_px <= 0:
            raise Refusal("spec", f"{where}: a text element needs row_px in pixels — the pitch is declared and the row count is derived (§5.0, §11's D9)")
        self.banks = list(doc.get("banks", []))
        if not all(isinstance(bank, int) and not isinstance(bank, bool) and 0 <= bank <= 15 for bank in self.banks):
            raise Refusal("spec", f"{where}: banks are palette bank indices 0..15 (§5.4)")
        for field in ("x0", "y0", "x1", "y1"):
            setattr(self, field, _int(doc, field, where))
        if self.x1 < self.x0 or self.y1 < self.y0:
            raise Refusal("spec", f"{where}: x1/y1 come before x0/y0")
        if self.kind != "text" and self.row_px:
            raise Refusal("spec", f"{where}: a {self.kind} element declares no pitch — row_px belongs to text")
        if self.kind == "text" and not self.face:
            raise Refusal("spec", f"{where}: a text element names no face; the face is a per-element declared field (Q19, §5.5)")

    def tiles(self) -> tuple[int, int, int, int]:
        """x, y, cols, rows — tile coordinates, band-local, as declared."""
        return (self.x0, self.y0, self.x1 - self.x0 + 1, self.y1 - self.y0 + 1)


class ItemSpec:
    """One `[[variant.item]]` — the chrome's focusable thing (ALBUM-UI.md §1.2).

    An item is an **action**, not a button: `id` is its identity (what the ring is
    made of), `activate` is the verb its activation performs, and `slot`/`x0..y1`
    are where its drawn state lives. The old `[[variant.control]]` keyed on the
    *button*, which is why it could not say "this is the `next` item" apart from
    "this is where the Right icon sits" (ALBUM-UI.md G3, C13).
    """

    KEYS = ("id", "band", "slot", "x0", "y0", "x1", "y1", "activate")

    def __init__(self, doc: dict, where: str) -> None:
        _checked(doc, self.KEYS, where)
        self.id = str(doc.get("id", ""))
        self.band = str(doc.get("band", ""))
        self.slot = str(doc.get("slot", ""))
        self.activate = str(doc.get("activate", ""))
        if not self.id or not self.band or not self.slot:
            raise Refusal("spec", f"{where}: id, band and slot are required (§1.2: an item's identity, its drawn position, and the element that holds it)")
        if self.activate not in ITEM_ACTIONS:
            raise Refusal(
                "item-activate-unknown",
                f"{where}: activate {self.activate!r} is not one of {', '.join(ITEM_ACTIONS)} — §1.2's "
                "vocabulary is the transport's, and an item naming a verb nothing implements would be a "
                "dead item rather than a build failure",
            )
        for field in ("x0", "y0", "x1", "y1"):
            setattr(self, field, _int(doc, field, f"[[item]] {self.id}"))
        if self.x1 < self.x0 or self.y1 < self.y0:
            raise Refusal("spec", f"[[item]] {self.id}: x1/y1 are the box's last cell, so they are not left of or above x0/y0")
        # CHROME-ART-3: an item's box is the box its drawing occupies (one object), and since the
        # 16 x 16 drawings that is 2 x 2 tiles. The size is checked against the drawings where both are
        # known (`item-box-not-drawing`, `VariantFacts._items`), not assumed here.
        self.wt = self.x1 - self.x0 + 1
        self.ht = self.y1 - self.y0 + 1

    def cells(self) -> set[tuple[int, int]]:
        return {(x, y) for x in range(self.x0, self.x1 + 1) for y in range(self.y0, self.y1 + 1)}


class PaletteSpec:
    KEYS = ("role", "banks")

    def __init__(self, doc: dict, where: str) -> None:
        _checked(doc, self.KEYS, where)
        self.role = str(doc.get("role", ""))
        if self.role not in PALETTE_ROLES:
            raise Refusal("spec", f"{where}: role {self.role!r} is not one of {', '.join(PALETTE_ROLES)} (§5.4's allocation)")
        self.banks = list(doc.get("banks", []))
        if not self.banks or not all(isinstance(bank, int) and not isinstance(bank, bool) and 0 <= bank <= 15 for bank in self.banks):
            raise Refusal("spec", f"{where}: banks is a non-empty list of palette bank indices 0..15")


class VariantSpec:
    """One `[[variant]]`: §5.0's two mock rows, written as fields instead of prose."""

    KEYS = (
        "id", "product", "tile_budget", "image_tiles", "bar_cells",
        "chrome_art_tiles", "focus_art_tiles", "glyph_atlas", "band", "scene", "element",
        "obj_tiles", "obj_entries", "obj_vpal_banks", "obj_per_line",
        "obj_chrome_tiles", "obj_chrome_entries", "obj_chrome_banks",
        "obj_focus_tiles", "obj_focus_entries", "obj_focus_banks",
        "item", "palette", "chrome",
    )

    def __init__(self, doc: dict, index: int) -> None:
        _checked(doc, self.KEYS, f"[[variant]] #{index}")
        self.id = str(doc.get("id", ""))
        if not self.id:
            raise Refusal("spec", f"[[variant]] #{index}: id is required")
        where = f"[[variant]] {self.id}"
        product = doc.get("product")
        if not isinstance(product, bool):
            raise Refusal("spec", f"{where}: product must be a boolean (§5.0's field: which variant a ROM ships and which is an instrument — AP-3's snapshot rule reads it)")
        self.product = product
        for field in ("tile_budget", "image_tiles", "bar_cells", "chrome_art_tiles"):
            setattr(self, field, _int(doc, field, where, 0))
        # ALBUM-UI.md §4.2/§6 (G6): the focus indicator's authored tiles. Declared so
        # the pool audit can see them, 0 until the tileset has them — a term the audit
        # cannot see is the unaudited tile this field exists to prevent, and a tile the
        # tileset does not have would be a pool claim about nothing.
        self.focus_art_tiles = _int(doc, "focus_art_tiles", where, 0)
        # AP-6's OBJ-side ceiling (§5.1, §13 AP-6): the variant's budget against the
        # separate 32 KiB pool, the chrome's §5.7 reservation as a *projection* (`CHROME-OBJ`
        # has not landed), and the focus ring as a resident. Declared so a later viz or
        # the chrome migration can be summed against something, and so a term above the
        # hardware pool is a bake refusal rather than a run-time `Ran out of …` panic.
        # Optional on a probe variant (the interaction table builds one without an OBJ
        # budget); a product variant declares them, and both shipped variants here do.
        for field in ("obj_tiles", "obj_entries", "obj_vpal_banks", "obj_per_line",
                      "obj_chrome_tiles", "obj_chrome_entries", "obj_chrome_banks",
                      "obj_focus_tiles", "obj_focus_entries", "obj_focus_banks"):
            value = doc.get(field, 0)
            if isinstance(value, bool) or not isinstance(value, int) or value < 0:
                raise Refusal("spec", f"{where}: {field} must be a non-negative integer")
            setattr(self, field, value)
        for field, pool in (("obj_tiles", OBJ_TILES_POOL),
                            ("obj_entries", OBJ_ENTRIES_POOL),
                            ("obj_vpal_banks", OBJ_BANKS_POOL),
                            ("obj_per_line", OBJ_PER_LINE_POOL)):
            value = getattr(self, field)
            if value > pool:
                raise Refusal(
                    "obj-pool-over-run",
                    f"{where}: {field} = {value} exceeds the hardware pool of {pool} "
                    "(§5.1's separate OBJ pool / OAM / VPAL)",
                )
        resident_tiles = self.obj_focus_tiles
        resident_entries = self.obj_focus_entries
        resident_banks = self.obj_focus_banks
        for kind, tiles, entries, banks in (
            ("focus", resident_tiles, resident_entries, resident_banks),
            ("chrome", self.obj_chrome_tiles, self.obj_chrome_entries, self.obj_chrome_banks),
        ):
            if tiles > self.obj_tiles or entries > self.obj_entries or banks > self.obj_vpal_banks:
                raise Refusal(
                    "obj-over-budget",
                    f"{where}: the {kind} term needs {tiles} tiles / {entries} entries / "
                    f"{banks} banks, above this variant's declared OBJ budget of "
                    f"{self.obj_tiles} / {self.obj_entries} / {self.obj_vpal_banks}",
                )
        if resident_tiles + self.obj_chrome_tiles > self.obj_tiles or \
                resident_entries + self.obj_chrome_entries > self.obj_entries or \
                resident_banks + self.obj_chrome_banks > self.obj_vpal_banks:
            raise Refusal(
                "obj-over-budget",
                f"{where}: focus + chrome OBJ terms sum to "
                f"{resident_tiles + self.obj_chrome_tiles} tiles / "
                f"{resident_entries + self.obj_chrome_entries} entries / "
                f"{resident_banks + self.obj_chrome_banks} banks, above the declared budget of "
                f"{self.obj_tiles} / {self.obj_entries} / {self.obj_vpal_banks}",
            )
        self.glyph_atlas = str(doc.get("glyph_atlas", ""))
        if self.glyph_atlas not in ATLAS_MODES:
            raise Refusal("spec", f"{where}: glyph_atlas must be one of {', '.join(ATLAS_MODES)} — §5.1's two bounds are these two builds, and the audit reads which one is claimed")
        self.bands = [BandSpec(item, f"{where} [[band]] #{i}") for i, item in enumerate(doc.get("band") or [])]
        self.scenes = [SceneSpec(item, f"{where} [[scene]] #{i}") for i, item in enumerate(doc.get("scene") or [])]
        # 2b PR-(1): residency is declared per scene (`SceneSpec.resident`) and the
        # count is *derived*. The old `resident_scenes = N` field was the count-shaped
        # assumption the ladder names: it could not say which scene was resident, so
        # the audit had to assume one scene's terms and could not be walked. This
        # attribute survives as the derived count because §5.1's hardware cap is a
        # limit on the number of content layers, and `layout.rs` carries it as
        # `RESIDENT_SCENES` for the compile-time assert.
        self.resident_scenes = sum(1 for scene in self.scenes if scene.resident)
        # ALBUM-UI.md §1.5/§6, and it is a *registry* rule rather than a scene rule — which is why it
        # has an id of its own (2026-11-28 review: one id per defect, or a leg can pass for the wrong
        # reason). `L`/`R` are the only way a scene changes, so if no scene is in the ring then every
        # scene but the starting one is **unreachable** — content a thumb cannot get to. That is not a
        # preference and not a property of any one scene; `cycle = false` is legal and useful for a
        # scene (the boot screen's shape, U15), it is only illegal as the *whole* registry.
        #
        # Two narrowings, both so the rule cannot refuse a valid spec:
        #   * a variant with **one** scene is exempt, because there is nothing to be unreachable —
        #     `cycle = false` there is vacuous, not harmful;
        #   * the rule asks whether the ring is *empty*, not whether any scene is out of it, which is
        #     the case the boot scene is heading for (one `cycle = false` beside three `true`).
        if len(self.scenes) > 1 and not any(scene.cycle for scene in self.scenes):
            raise Refusal(
                "scene-ring-empty",
                f"{where}: all {len(self.scenes)} scenes declare cycle = false, so the L/R ring is empty "
                "and every scene but the starting one is unreachable — `cycle = false` is a scene's "
                "decision (the boot screen's, ALBUM-UI.md U15); making it the whole registry is a "
                "registry whose content no thumb can reach",
            )
        # ALBUM-UI.md §7.2 / U15: the **start screen is a declared scene**, and it is the first
        # entry in the registry — §5.0's "start with this one", which is the only thing that says
        # what the ROM paints before anyone presses anything. It is out of the `L`/`R` ring by
        # declaration (`cycle = false`), because reaching it with a shoulder mid-album would put a
        # `PRESS START` prompt over a playing album, and the alternative the plan rejected (a prompt
        # span conditioned on boot state inside `title_card`) is exactly the two-state composite this
        # avoids. A variant that declares no boot scene at all cannot answer what its ROM shows for
        # the ~2 ms before the first frame of anything else, so it is refused here rather than
        # defaulted by the tool.
        self.boot_scene = self.scenes[0] if self.scenes else None
        if self.boot_scene is not None and self.boot_scene.cycle:
            raise Refusal(
                "scene-boot-and-cycled",
                f"{where} [[scene]] {self.boot_scene.name}: the first scene in the registry is the one the "
                "ROM opens on, and it declares cycle = true — the start screen would be reachable with "
                "L/R, which is the prompt-over-a-playing-album case U15 exists to prevent. Declare "
                "cycle = false on it (ALBUM-UI.md §7.2)",
            )
        if self.boot_scene is not None and not any(scene.cycle for scene in self.scenes):
            raise Refusal(
                "scene-boot-and-cycled",
                f"{where} [[scene]] {self.boot_scene.name}: the start screen is the only scene declared, so "
                "the L/R ring is empty and no other scene is reachable — a boot screen is a screen in "
                "front of a registry, not the whole of one (ALBUM-UI.md §7.2, U15)",
            )
        if self.boot_scene is not None and self.boot_scene.focus == "items":
            raise Refusal(
                "scene-boot-and-cycled",
                f"{where} [[scene]] {self.boot_scene.name}: the start screen declares focus = \"items\". It "
                "is the one screen that answers no action but `Start` (ALBUM-UI.md §7.2: every other edge "
                "is discarded, and no focus indicator may be drawn while `Unstarted`), so it has no focus "
                "to hold — declare focus = \"none\"",
            )
        self.elements = [ElementSpec(item, f"{where} [[element]] #{i}") for i, item in enumerate(doc.get("element") or [])]
        self.item_list = [ItemSpec(item, f"{where} [[item]] #{i}") for i, item in enumerate(doc.get("item") or [])]
        self.palettes = [PaletteSpec(item, f"{where} [[palette]] #{i}") for i, item in enumerate(doc.get("palette") or [])]
        # CHROME-ART-2 (ALBUM-PLAYER.md §11 note (5a)): the skins this variant offers, first = default.
        # Their pattern names are checked against the spec's menu in `LayoutSpec`, which owns it.
        self.skins = chrome_patterns.parse_skins(doc.get("chrome"), where)
        for field, items, key in (
            ("band", self.bands, "id"), ("scene", self.scenes, "name"), ("element", self.elements, "id"),
            ("item", self.item_list, "id"), ("palette", self.palettes, "role"),
        ):
            names = [getattr(item, key) for item in items]
            if len(set(names)) != len(names):
                raise Refusal("spec", f"{where}: duplicate [[{field}]] entry")
        if not self.bands:
            raise Refusal("spec", f"{where}: at least one [[band]] — §5.0's band table is the layout, and the thing generated at compile time is a band table with a slot")


class LayoutSpec:
    """The tracked spec, parsed and self-consistent (§5.0)."""

    KEYS = ("meta", "face", "variant", "chrome_palette", "chrome_pattern", "chrome_icon", "chrome_ring")
    META_KEYS = ("screen_tiles", "map_tiles", "tile_px", "pool_slots", "resident_scene_max")

    def __init__(self, path: Path) -> None:
        self.path = path
        try:
            with open(path, "rb") as handle:
                doc = tomllib.load(handle)
        except (OSError, tomllib.TOMLDecodeError) as exc:
            raise Refusal("spec", f"{path}: {exc}") from exc
        _checked(doc, self.KEYS, str(path))
        meta = _checked(doc.get("meta") or {}, self.META_KEYS, f"{path}: [meta]")
        if not meta:
            raise Refusal("spec", f"{path}: [meta] is required — the hardware facts the spec is checked against")
        for field in self.META_KEYS:
            value = meta.get(field)
            if field.endswith("tiles"):
                if not (isinstance(value, list) and len(value) == 2
                        and all(isinstance(n, int) and not isinstance(n, bool) and n > 0 for n in value)):
                    raise Refusal("spec", f"{path}: [meta] {field} is a pair of positive tile counts")
                setattr(self, field, (value[0], value[1]))
            else:
                setattr(self, field, _int(meta, field, f"{path}: [meta]", 1))
        if self.map_tiles[0] < self.screen_tiles[0] or self.map_tiles[1] < self.screen_tiles[1]:
            raise Refusal("spec", f"{path}: [meta] map_tiles is smaller than screen_tiles — the map is the hardware's, the screen is the visible part of it")
        if self.pool_slots > 512:
            # agb 0.25's regular pool is 512 4bpp slots and the affine pool is a
            # *different* 510 with a fallback path between them (§5.1). A spec
            # naming 1,024 is reading the two as one pool, which is the error
            # §5.1's rewrite exists to prevent — so the bound is the larger of the
            # two real pools, not a number above both of them. Under 512 is a
            # smaller claim, not a wrong one; `album-layout-test` asks this guard at
            # 512, 256 and 1,024 because a refusal nothing fires is not a guard.
            raise Refusal("spec", f"{path}: [meta] pool_slots {self.pool_slots} is not a pool agb 0.25 hands out (§5.1: 512 regular, 510 affine, two pools — 1,024 is those two read as one, which is the mistake this row refuses)")
        # CHROME-ART-1 (ALBUM-PLAYER.md §11 note (5a)): the chrome's palette roles, and the tracked
        # .aseprite whose palette gives each role its value. Application-wide, like the faces: a
        # per-variant or per-album choice of palette is CHROME-ART-2's skin, not this table.
        self.chrome_palette = chrome_palette.load(doc.get("chrome_palette"), str(path))
        # CHROME-ART-2: the fill patterns every skin chooses from, remapped onto the roles above.
        self.chrome_patterns = chrome_patterns.PatternMenu(doc.get("chrome_pattern"), self.chrome_palette, str(path))
        # CHROME-ART-3: the item drawings, from the tracked 16 x 16 .aseprite sources, remapped onto the
        # same roles. Optional at the spec level (a measurement spec draws no items); a variant that
        # declares items needs them (`VariantFacts._items`).
        # #275: the focus ring, themed like the rest of the chrome. Read first, because its clear
        # window is what the drawings' ink is measured against.
        self.chrome_ring = (
            chrome_icons.FocusRing(doc.get("chrome_ring"), self.chrome_palette, str(path))
            if doc.get("chrome_ring") is not None
            else None
        )
        self.chrome_icons = (
            chrome_icons.IconSet(doc.get("chrome_icon"), self.chrome_palette, str(path), self.chrome_ring)
            if doc.get("chrome_icon") is not None
            else None
        )
        self.faces = [FaceSpec(item, index) for index, item in enumerate(doc.get("face") or [])]
        self.variants = [VariantSpec(item, index) for index, item in enumerate(doc.get("variant") or [])]
        if not self.variants:
            raise Refusal("spec", f"{path}: no [[variant]] declared — a layout spec with no variant is a description of nothing")
        if len({variant.id for variant in self.variants}) != len(self.variants):
            raise Refusal("spec", f"{path}: duplicate [[variant]] id")
        for variant in self.variants:
            where = f"{path}: [[variant]] {variant.id}"
            self.chrome_patterns.check_skins(variant.skins, where)
            # A variant that prices chrome art draws the four fills, so it must say which patterns they
            # are; the measurement variants (`chrome_art_tiles = 0`) draw none and declare none.
            if variant.chrome_art_tiles > 0 and not variant.skins:
                raise Refusal(
                    "spec",
                    f"{where}: chrome_art_tiles = {variant.chrome_art_tiles} prices the chrome's fills, and "
                    "the variant declares no [[variant.chrome.skin]] to say which patterns they are",
                )
            # #275: the ring is drawn on the items, and every item sits in a band whose fill the skin
            # chooses. The ring's stroke was judged only against `[chrome_ring] over`, so a skin whose
            # fill under an item draws another role would put the ring on an unjudged surface.
            ring = self.chrome_ring
            if ring is not None:
                item_bands = {item.band for item in variant.item_list}
                for skin in variant.skins:
                    for band in sorted(item_bands & set(skin.fills)):
                        pattern = self.chrome_patterns.by_id[skin.fills[band]]
                        unjudged = sorted(set(pattern.roles) - set(ring.over))
                        if unjudged:
                            raise Refusal(
                                "palette-contrast-below-floor",
                                f"{where} [[variant.chrome.skin]] {skin.id}: the {band} band's fill "
                                f"{pattern.id} draws {', '.join(unjudged)}, which [chrome_ring] over does not "
                                f"list ({', '.join(ring.over)}), so the focus ring's stroke {ring.stroke} was "
                                "never held to the contrast floor on it (§5.6)",
                            )
        if len({face.id for face in self.faces}) != len(self.faces):
            raise Refusal("spec", f"{path}: duplicate [[face]] id")

    def face(self, face_id: str) -> FaceSpec:
        for face in self.faces:
            if face.id == face_id:
                return face
        raise Refusal("spec", f"{self.path}: [[face]] {face_id} is not declared by this spec")

    def variant(self, variant_id: str) -> VariantSpec:
        for variant in self.variants:
            if variant.id == variant_id:
                return variant
        raise Refusal(
            "layout-variant-unknown",
            f"variant {variant_id!r} is not declared by {self.path.relative_to(REPO) if self.path.is_relative_to(REPO) else self.path}; "
            f"this spec declares {', '.join(variant.id for variant in self.variants)} (§5.0: config selects a "
            "variant, it never produces runtime geometry)",
        )

    def measures(self, variant: VariantSpec, tile_px: int) -> dict[str, FaceMetrics]:
        """The faces this variant's text elements declare, read once each."""
        out: dict[str, FaceMetrics] = {}
        for element in variant.elements:
            if element.kind != "text":
                continue
            face = self.face(element.face)
            if face.id not in out:
                out[face.id] = FaceMetrics(face, tile_px)
        return out


class DerivedElement:
    """An element with its geometry resolved: tiles as declared, pixels as drawn."""

    def __init__(self, spec: ElementSpec, band: BandSpec, tile_px: int) -> None:
        self.spec = spec
        self.band = band
        self.kind = spec.kind
        self.id = spec.id
        self.scene = spec.scene
        self.face = spec.face
        self.row_px = spec.row_px
        self.banks = list(spec.banks)
        self.xt, self.yt, self.wt, self.ht = spec.tiles()
        self.x = self.xt * tile_px
        self.y = (band.screen_row + spec.y0) * tile_px
        self.w = self.wt * tile_px
        self.h = self.ht * tile_px
        # The declared offset of the element's *objects*; `y` stays the box's cell row, which is
        # what the `Write` plan addresses. Checked in `_obj_term`, which is where "is this an OBJ
        # element" is known.
        self.dy_px = spec.dy_px
        self.line_box_px = 0
        self.text_rows = 0
        self.cells_per_row = 0
        self.max_chars = 0
        self.metrics: FaceMetrics | None = None


class ArtBox:
    """One derived legal art box, in tiles and pixels, with where it lands."""

    def __init__(self, side: int, element: DerivedElement, tile_px: int) -> None:
        self.side = side
        self.tiles = side * side
        self.width_px = self.height_px = side * tile_px
        # Centring inside the element's own box. An odd remainder is a four-pixel
        # off-centre, which is what §7's note about no square being perfectly
        # tile-centred in a 17-row region is saying; a fit report prints pixels
        # rather than describing them.
        spare_x, spare_y = element.wt - side, element.ht - side
        self.x_off = (spare_x // 2) * tile_px
        self.y_off = (spare_y // 2) * tile_px
        self.off_centre_x = (spare_x % 2) * (tile_px // 2)
        self.off_centre_y = (spare_y % 2) * (tile_px // 2)

    def __str__(self) -> str:
        return f"{self.width_px}x{self.height_px} ({self.tiles} tiles)"


class SceneTerm:
    """One scene's own tile term, derived from its declared kind (2b PR-(1)).

    "Own" is the word that carries the arithmetic: the band backdrops and the glyph
    atlas belong to the *variant*, shared by every scene that draws over or from them,
    so pricing them per scene would charge one 188-tile atlas twice the moment a second
    text scene was declared. A scene owns only what its kind adds — an image at the
    variant's derived ceiling for `art`, the art elements it declares for `composite`,
    and nothing for `fill`/`text` (the region backing tile and the atlas are the
    variant's shared terms, counted once).

    `audited_as` is the second half of the schema: a declared scene that is not resident
    is still *audited*, as a projection. The budget is the variant's, so landing a scene
    moves its term from `projection` to `resident` and changes no total — which is the
    property that lets 2b's scenes land one PR at a time without re-opening the budget
    (and the reason the audit is not "only what is resident today").
    """

    def __init__(self, scene: SceneSpec, own_tiles: int, terms: dict[str, int], shares_atlas: bool) -> None:
        self.scene = scene
        self.name = scene.name
        self.kind = scene.kind
        self.resident = scene.resident
        self.own_tiles = own_tiles
        self.terms = terms
        self.shares_atlas = shares_atlas

    @property
    def audited_as(self) -> str:
        if self.scene.shares_image:
            return f"shared({self.scene.shares_image})"
        return "resident" if self.resident else "projection"

    def __str__(self) -> str:
        detail = " + ".join(f"{name} {tiles}" for name, tiles in self.terms.items()) or "no own tiles"
        return f"{self.name} [{self.kind}] {detail} = {self.own_tiles}, audited as {self.audited_as}"


class VariantFacts:
    """Everything derived about one variant, and the pool audit its sum gets."""

    def __init__(self, spec: LayoutSpec, variant: VariantSpec) -> None:
        self.spec = spec
        self.variant = variant
        # CHROME-ART-2: the skin `layout.rs` draws. The variant's first unless `layout_for` was
        # given the album's `[layout] chrome`.
        self.skin = variant.skins[0] if variant.skins else None
        self.tile_px = spec.tile_px
        self.id = variant.id
        self.product = variant.product
        self.bands = {band.id: band for band in variant.bands}
        self.region_band: BandSpec | None = None
        self.region: tuple[int, int, int, int] = (0, 0, 0, 0)  # cols, rows, px, px
        self.elements: list[DerivedElement] = []
        self.item_slots: list[ItemSpec] = []
        self.face_metrics: dict[str, FaceMetrics] = {}
        self.art_boxes: list[ArtBox] = []
        self.art_ceiling: ArtBox | None = None
        self.art_element: DerivedElement | None = None
        self.bar_element: DerivedElement | None = None
        self.bar_px = 0
        self.bar_cell_px = 0
        self.bar_pattern_tiles = 0
        self.title_element: DerivedElement | None = None
        self.text_upper = 0
        self.text_distinct = 0
        self.atlas_tiles = 0
        self.chrome_derived = 0
        self.pool_image = 0
        # §8.1 R3: the album's backdrop tiles, 0 unless `[viz] backdrop` names one (`select_backdrop`).
        self.pool_backdrop = 0
        self.pool_distinct = 0
        self.pool_upper = 0
        self.scene_terms: list[SceneTerm] = []
        # ALBUM-PLAYER.md §11's note (5), ruling 4: the chrome's OBJ reservation, derived.
        self.obj_entries = 0
        self.obj_tiles = 0
        self.obj_line_max = 0
        self.obj_line_rows: list[str] = []
        # OBJ palette. Two separate numbers, and conflating them is the mistake ruling 4b fixes:
        # the BG *bank ids* the hot cells name (a BG-map fact — one generated table has been loaded
        # into more than one of them since CHROME-ART-1), and the OBJ palette banks the chrome's own
        # objects need, which the index plan derives from the palette's width.
        self.obj_bg_bank_ids = 0
        self.obj_banks_needed = 0
        self.obj_bank_base = 0
        self.obj_bank_summary = ""
        self.obj_glyph_tiles = 0
        self.obj_icon_tiles = 0
        self.obj_bar_tiles = 0
        self.resident_own = 0
        self.projection_own = 0
        self.audited_own = 0
        self.notes: list[str] = []
        self._bands()
        self._resolve_faces()
        self._elements()
        self._bar()
        self._art()
        self._scene_terms()
        self._scenes()
        self._items()
        self._pool()
        self._obj_term()

    # -- the derivation, in the order the register reads top to bottom --------

    def _bands(self) -> None:
        variant = self.variant
        total = sum(band.rows for band in variant.bands)
        if total != self.spec.screen_tiles[1]:
            raise Refusal(
                "bands-not-tiling",
                f"[[variant]] {variant.id}: the [[band]] rows sum to {total} tile rows; [meta] screen_tiles says "
                f"{self.spec.screen_tiles[1]}. §5.0's band table *is* the screen, and the region is what is "
                "left over — which is why a row count in this spec is a tile row and never a text row",
            )
        swappable = [band for band in variant.bands if not band.always]
        if len(swappable) != 1:
            raise Refusal(
                "spec",
                f"[[variant]] {variant.id}: exactly one band may carry `always = false`, because that band *is* "
                f"the scene region §5.0's rectangle rule hands to a scene — this spec names {len(swappable)}",
            )
        row = self.spec.screen_tiles[1]
        for band in variant.bands:
            row -= band.rows
            band.screen_row = row
        region = swappable[0]
        self.region_band = region
        self.region = (
            self.spec.screen_tiles[0], region.rows,
            self.spec.screen_tiles[0] * self.tile_px, region.rows * self.tile_px,
        )
        for scene in variant.scenes:
            band = self.bands.get(scene.band)
            if band is None:
                raise Refusal("spec", f"[[scene]] {scene.name}: band {scene.band!r} is not declared by [[variant]] {variant.id}")
            if band.always:
                raise Refusal(
                    "spec",
                    f"[[scene]] {scene.name}: a scene is drawn in a band it can be swapped out of. §5.0's "
                    "enforcement is that a scene is one function receiving a region and nothing else, so it "
                    "cannot be handed the chrome it was never given",
                )

    def _resolve_faces(self) -> None:
        self.face_metrics = self.spec.measures(self.variant, self.tile_px)
        for face_id, metrics in self.face_metrics.items():
            if metrics.design_px and metrics.raster % metrics.design_px:
                raise Refusal(
                    "pitch-not-tileable",
                    f"[[face]] {face_id}: raster {metrics.raster} px is not a whole multiple of the design size "
                    f"this file measures ({metrics.design_px} px, from the gcd of its own coordinates) — at "
                    f"{metrics.raster} px, {metrics.off_grid_outlined} of {metrics.outlined} glyphs that carry ink "
                    f"land off the pixel grid (and {metrics.off_grid} of {metrics.mapped_count} mapped codepoints "
                    "counting a fractional advance too), so the atlas would be a resampling rather than a "
                    "rasterisation (§5.5's rule, "
                    "and §5.1's last table row is the cautionary tale: a half-scale raster fits the pool and "
                    "puts every glyph off-grid)",
                )
            if not metrics.grid_aligned:
                raise Refusal(
                    "pitch-not-tileable",
                    f"[[face]] {face_id}: at {metrics.raster} px, {metrics.off_grid} of {metrics.mapped_count} "
                    "mapped codepoints are off the pixel grid in ink or advance "
                    f"({metrics.off_grid_outlined} of them in ink) — not tileable at that size, and nothing in "
                    "the pool arithmetic objects to it, which is why this is a face rule and not a pool rule (§5.1)",
                )

    def _elements(self) -> None:
        variant = self.variant
        banks_by_role: dict[str, set[int]] = {}
        for palette in variant.palettes:
            if palette.role in banks_by_role:
                raise Refusal("spec", f"[[variant]] {variant.id}: [[palette]] {palette.role} is declared twice")
            overlap = set(palette.banks) & set().union(*banks_by_role.values() or [set()])
            if overlap:
                raise Refusal("spec", f"[[variant]] {variant.id}: banks {sorted(overlap)} appear in two [[palette]] roles (§5.4's allocation is a partition of 16 banks)")
            banks_by_role[palette.role] = set(palette.banks)
        allocated = set().union(*banks_by_role.values()) if banks_by_role else set()
        screen_cols, screen_rows = self.spec.screen_tiles
        seen: set[str] = set()
        for spec in variant.elements:
            band = self.bands.get(spec.band)
            if band is None:
                raise Refusal("spec", f"[[element]] {spec.id}: band {spec.band!r} is not declared by [[variant]] {variant.id}")
            element = DerivedElement(spec, band, self.tile_px)
            problems = []
            if element.xt + element.wt > screen_cols:
                problems.append(f"columns {element.xt}..{element.xt + element.wt - 1} against {screen_cols}")
            if element.yt + element.ht > band.rows:
                problems.append(f"rows {element.yt}..{element.yt + element.ht - 1} against band {band.id}'s {band.rows}")
            if element.y + element.h > screen_rows * self.tile_px:
                problems.append("past the bottom of the screen")
            if problems:
                raise Refusal(
                    "bands-not-tiling",
                    f"[[variant]] {variant.id} [[element]] {spec.id}: the declared box falls outside its region"
                    " — " + "; ".join(problems) + " (§9.0's row, second half: the same row that checks the bands tiles 20 rows)",
                )
            if spec.banks and not set(spec.banks) <= allocated:
                raise Refusal(
                    "spec",
                    f"[[variant]] {variant.id} [[element]] {spec.id}: banks {sorted(set(spec.banks) - allocated)} "
                    "are outside this variant's declared [[palette]] allocation (§5.4). §9.0 gives the palette "
                    "refusals to 2b, where they are about real images; this is a spec contradicting itself",
                )
            if spec.scene:
                if spec.scene not in {scene.name for scene in variant.scenes}:
                    raise Refusal("spec", f"[[element]] {spec.id}: scene {spec.scene!r} is not registered by [[variant]] {variant.id}")
                owner = next(scene for scene in variant.scenes if scene.name == spec.scene)
                if self.bands[owner.band] is not band:
                    raise Refusal("spec", f"[[element]] {spec.id}: its band disagrees with the band [[scene]] {spec.scene} names")
            elif any(scene.name == spec.scene for scene in variant.scenes):
                pass
            if spec.id in seen:
                raise Refusal("spec", f"[[variant]] {variant.id}: duplicate element id {spec.id}")
            seen.add(spec.id)
            if element.kind == "text":
                metrics = self.face_metrics.get(element.face)
                if metrics is None:  # unreachable: `measures` covers every text element
                    raise Refusal("spec", f"[[element]] {spec.id}: its face was not read")
                if element.row_px % self.tile_px:
                    raise Refusal(
                        "pitch-not-tileable",
                        f"[[variant]] {variant.id} [[element]] {spec.id}: row_px {element.row_px} is not a whole "
                        f"number of {self.tile_px} px tile rows. agb allocates tiles; a pitch between two of them "
                        "is a text row that cannot be drawn, and §5.0's first correction to its own table is "
                        "exactly this confusion",
                    )
                if element.row_px < metrics.line_box_px:
                    raise Refusal(
                        "pitch-not-tileable",
                        f"[[variant]] {variant.id} [[element]] {spec.id}: row_px {element.row_px} px is below the "
                        f"line box the declared face measures at its declared raster ({metrics.line_box_px} px, "
                        f"from hhea ascender {metrics.ascender} / descender {metrics.descender} at "
                        f"{metrics.raster} px, upem {metrics.upem}). The smallest legal pitch for this face here "
                        f"is {metrics.min_row_px} px — §5.0's title-band floor is this arithmetic, cited against "
                        "the face as §9.0's row requires",
                    )
                element.metrics = metrics
                element.line_box_px = metrics.line_box_px
                # A row count is a *consequence* (§11's D9). `cells_per_row` is the
                # pessimistic full-width figure §5.1's table computes from the mean
                # advance; a fit verdict uses the maximum, and the max-advance span
                # below is the conservative character figure a snapshot prints — the
                # refusal itself measures pixels.
                element.text_rows = element.h // element.row_px
                if metrics.avg_advance_px:
                    element.cells_per_row = math.floor(element.w / metrics.avg_advance_px)
                if metrics.max_advance_px:
                    element.max_chars = math.floor(element.w / metrics.max_advance_px)
            self.elements.append(element)
        if variant.product:
            for face_id, metrics in self.face_metrics.items():
                if not metrics.face.product_face:
                    raise Refusal(
                        "spec",
                        f"[[variant]] {variant.id} is `product = true` and declares [[face]] {face_id}, which "
                        "declares itself *not* a product face (§5.5's ruling that the shipped 8 px cut is an "
                        "instrument and verdict face). The register names no row for this because it is the spec "
                        "contradicting its own flag, and §13's AP-3 rule is about *omitting* a variant, not "
                        "about a variant claiming two things at once",
                    )
        # The title band is the always-shown band adjacent to the region (above
        # the chrome, below the region: §5.0's figure). A variant whose title band
        # carries no text line — §5.0's A — has no fit box, and this says so.
        chrome = self._chrome_band()
        title_bands = [band for band in variant.bands if band.always and band is not chrome]
        self.title_element = next(
            (element for element in reversed(self.elements) if element.kind == "text" and element.band in title_bands),
            None,
        )

    def _chrome_band(self) -> BandSpec | None:
        always = [band for band in self.variant.bands if band.always]
        return max(always, key=lambda band: band.screen_row) if always else None

    def _bar(self) -> None:
        variant = self.variant
        bars = [element for element in self.elements if element.kind == "bar"]
        if len(bars) > 1:
            raise Refusal("spec", f"[[variant]] {variant.id}: {len(bars)} bar elements — the bar is one widget in one band (§6)")
        if not bars:
            self.notes.append("this variant declares no bar element, so there is no progress geometry to derive")
            return
        element = bars[0]
        self.bar_element = element
        self.bar_px = element.w
        cells = variant.bar_cells
        if cells < BAR_CELLS_FLOOR:
            raise Refusal(
                "bar-cells-out-of-range",
                f"[[variant]] {variant.id} declares bar_cells {cells}, below §6's floor of {BAR_CELLS_FLOOR} "
                + (f"cells ({100.0 / cells:.1f}% of the track per ±1 cell)" if cells else "cells (no grid at all)")
                + ". The floor is a floor because the honest cost of a short bar is precision, not pixels",
            )
        if self.bar_px % cells:
            raise Refusal(
                "bar-cells-out-of-range",
                f"[[variant]] {variant.id}: bar_cells {cells} does not divide the {self.bar_px} px the "
                f"[[element]] {element.id} box declares ({self.bar_px / cells:.3f} px per cell). A cell that is "
                "not a whole pixel turns a cell count into a divide when it is drawn, and §6's AP-2 leg refuses "
                "a divide in the playback and UI path. Pick a cell count that divides the declared box, or widen "
                "the box — the reciprocal arithmetic itself is happy with either",
            )
        self.bar_cell_px = self.bar_px // cells
        self.bar_pattern_tiles = self._pattern_tiles()

    def _pattern_tiles(self) -> int:
        """§6's "partial-fill pattern tiles", derived instead of estimated.

        A cell is `bar_cell_px` wide, so the fill boundary can only land on those
        steps inside a tile: the distinct partial tiles are exactly the reachable
        residues, plus the fully-filled tile a track at 100% needs. §6 estimated
        "~5"; this counts.
        """
        if not self.bar_cell_px:
            return 0
        reachable = {(cell * self.bar_cell_px) % self.tile_px for cell in range(self.variant.bar_cells + 1)}
        return len(reachable) + 1

    def _art(self) -> None:
        """§7's legal box list, derived: every square this variant can draw."""
        sharing = {scene.name for scene in self.variant.scenes if scene.shares_image}
        for element in self.elements:
            if element.kind != "art" or not element.scene:
                continue
            if element.scene in sharing:
                # Not the variant's box list: this element draws the image another
                # scene already derives, and `_scenes` checks it against that list.
                continue
            self.art_element = element
            side = min(element.wt, element.ht, math.isqrt(self.variant.image_tiles))
            if side < 1:
                self.notes.append(
                    f"element {element.id}: image_tiles {self.variant.image_tiles} and the element's "
                    f"{element.wt}x{element.ht} tile box derive no legal box at all"
                )
                continue
            self.art_boxes = [ArtBox(s, element, self.tile_px) for s in range(1, side + 1)]
            self.art_ceiling = self.art_boxes[-1]
            declared_square = math.isqrt(self.variant.image_tiles) ** 2
            if declared_square != self.variant.image_tiles:
                self.notes.append(
                    f"[[variant]] {self.variant.id}: image_tiles {self.variant.image_tiles} is not a square; the largest "
                    f"box it can express is {declared_square} tiles ({declared_square ** 0.5:.0f}²), so "
                    f"{self.variant.image_tiles - declared_square} declared tiles buy nothing"
                )
            room = math.isqrt(min(element.wt, element.ht)) ** 2
            if self.variant.image_tiles < room:
                self.notes.append(
                    f"the region would physically hold a {math.isqrt(room)}x{math.isqrt(room)} box ({room} "
                    f"tiles); it is the declared image_tiles {self.variant.image_tiles} that stops it, which is "
                    "the distinction §5.0 draws between scene_region and image_tiles"
                )

    def _scenes(self) -> None:
        # 2b PR-(3): `shares_image` names another scene whose *same tracked image* this
        # one draws. Two checks, both facts about the spec: the named scene has an art
        # element to share, and this scene's box is no larger than the box that scene
        # derives — otherwise the sharing would under-count a genuinely bigger image.
        by_name = {scene.name: scene for scene in self.variant.scenes}
        for scene in self.variant.scenes:
            if not scene.shares_image:
                continue
            target = by_name.get(scene.shares_image)
            if target is None or target.name == scene.name:
                raise Refusal(
                    "spec",
                    f"[[variant]] {self.variant.id} [[scene]] {scene.name}: shares_image "
                    f"{scene.shares_image!r} names no other scene of this variant. The field is a "
                    "claim that two scenes draw one image, and a claim needs a subject",
                )
            own = [e for e in self.elements if e.scene == scene.name and e.kind == "art"]
            theirs = [e for e in self.elements if e.scene == target.name and e.kind == "art"]
            if not own:
                raise Refusal(
                    "spec",
                    f"[[variant]] {self.variant.id} [[scene]] {scene.name}: shares_image is declared "
                    "and the scene has no art element — there is nothing to share, and the scene's "
                    "own tile term would be 0 for a reason nobody wrote down",
                )
            if not theirs:
                raise Refusal(
                    "spec",
                    f"[[variant]] {self.variant.id} [[scene]] {scene.name}: shares_image names "
                    f"{target.name}, which declares no art element — an image shared with nothing",
                )
            own_side = min(own[0].wt, own[0].ht)
            their_side = min(theirs[0].wt, theirs[0].ht, math.isqrt(self.variant.image_tiles))
            if own_side < 1 or own_side > their_side:
                raise Refusal(
                    "art-box-not-derived",
                    f"[[variant]] {self.variant.id} [[scene]] {scene.name}: its art box is "
                    f"{own_side}x{own_side} tiles and {target.name}'s derived ceiling is "
                    f"{their_side}x{their_side} — a shared image cannot be larger than the image it "
                    "shares, and this is the box validator §11's PR-(3) hands the card",
                )

        for scene in self.variant.scenes:
            if scene.min_visible_rows is not None:
                rows = [element.text_rows for element in self.elements if element.scene == scene.name and element.kind == "text"]
                if not rows:
                    self.notes.append(
                        f"scene-minimum / {scene.name}: min_visible_rows {scene.min_visible_rows} is declared, "
                        f"but this variant declares no text element for that scene — named and skipped, because "
                        f"inventing a span for a scene another phase ({scene.phase}) owns would be arithmetic "
                        "nobody asked for (§5.2's minima are per scene, so the answer here is that there is no geometry yet)"
                    )
                    continue
                if max(rows) < scene.min_visible_rows:
                    raise Refusal(
                        "scene-minimum",
                        f"[[variant]] {self.variant.id} [[scene]] {scene.name}: min_visible_rows {scene.min_visible_rows}, "
                        f"but the declared geometry holds {max(rows)} text rows at the declared pitch. §5.2's own "
                        "row's number, not a global one, and a list under it has stopped being a list",
                    )
            if scene.min_boxes is not None:
                owned = [element for element in self.elements if element.scene == scene.name and element.kind == "art"]
                if not owned:
                    self.notes.append(
                        f"scene-minimum / {scene.name}: min_boxes {scene.min_boxes} is declared and no art element "
                        "of this variant addresses that scene (named and skipped, §5.2)"
                    )
                    continue
                if len(self.art_boxes) < scene.min_boxes:
                    largest = self.art_ceiling.width_px if self.art_ceiling else 0
                    raise Refusal(
                        "scene-minimum",
                        f"[[variant]] {self.variant.id} [[scene]] {scene.name}: min_boxes {scene.min_boxes} and this "
                        f"variant derives {len(self.art_boxes)} legal box(es); the largest is {largest} px. "
                        f"image_tiles {self.variant.image_tiles} is what bounds it, not the region",
                    )

    def _scene_terms(self) -> None:
        """The resident-set walk: one own-tile term per declared scene (2b PR-(1)).

        Each scene's term comes from its declared `kind` and the elements it owns — never
        from its name, and never from a count. §5.1's residency ruling holds *every* scene
        the variant may show at once, so the audit's job is to sum that set; the projection
        half keeps a declared-but-not-yet-built scene in the sum, because a budget that
        only counted today's scenes would let the next one's tiles be discovered at run
        time, which is R14's panic.
        """
        for scene in self.variant.scenes:
            elements = [element for element in self.elements if element.scene == scene.name]
            terms: dict[str, int] = {}
            if scene.kind in ("art", "composite") and not scene.shares_image:
                image = 0
                for element in elements:
                    if element.kind != "art":
                        continue
                    side = min(element.wt, element.ht, math.isqrt(self.variant.image_tiles))
                    image += max(side, 0) ** 2
                if not elements and scene.kind == "art":
                    self.notes.append(
                        f"scene {scene.name}: kind `art` but it declares no art element, so its own tile "
                        "term is 0 — the image term is only ever a box the scene can actually draw"
                    )
                if image:
                    terms["image"] = image
            # `fill`: 0 — the flat fill is the region backing tile, already in the chrome
            # term. `text`: 0 — glyphs are the variant's shared atlas, one face per variant
            # (§5.5a), and counting it per scene would double it.
            # `viz`: the authored set, on the first viz scene only (the set is shared).
            if scene.kind == "viz" and not any("viz" in t.terms for t in self.scene_terms):
                terms["viz"] = VIZ_TILES
            self.scene_terms.append(
                SceneTerm(scene, sum(terms.values()), terms,
                          shares_atlas=any(element.kind == "text" for element in elements))
            )

    def _items(self) -> None:
        """ALBUM-UI.md §1.2/§4.1/§6: the chrome's focusable items and their rules.

        Replaces `_controls` (C13): a control was keyed on a *button*, which is why
        the old table could not distinguish "this is the `next` item" from "this is
        where the Right icon sits". The rules below are the ones §6's refusal table
        names, and each exists because the thing it refuses is a layout a gate could
        not otherwise see:

        * the item's cell sits inside the art element it names (`item-outside-band`),
          because the art is authored against these rectangles;
        * the **declared order is the slot order** (`item-order-not-slot-order`),
          because a ring that moves backwards is what the button-derived row did (G1);
        * no two items share a cell (`item-overlaps-item`), because two items on one
          cell is two indicators R6 cannot draw;
        * `activate` is in the transport's closed vocabulary (`item-activate-unknown`);
        * at least one item, because a chrome with no items is a pane that can never
          take the focus and a ring with nothing in it.
        """
        slots = {element.id: element for element in self.elements if element.kind == "art"}
        for item in self.variant.item_list:
            target = slots.get(item.slot)
            if target is None:
                raise Refusal(
                    "spec",
                    f"[[variant]] {self.variant.id} [[item]] {item.id}: slot {item.slot!r} names no art element "
                    "of this variant (§4.1: the item's drawn cell lives in a declared art box, so the art can "
                    "be authored against it)",
                )
            if target.band.id != item.band:
                raise Refusal("spec", f"[[item]] {item.id}: band {item.band!r} disagrees with its slot's band {target.band.id}")
            if (item.x0 < target.xt or item.x1 > target.xt + target.wt - 1
                    or item.y0 < target.yt or item.y1 > target.yt + target.ht - 1):
                raise Refusal(
                    "item-outside-band",
                    f"[[variant]] {self.variant.id} [[item]] {item.id}: its cell leaves the art element "
                    f"{target.id} it sits in — an item drawn outside the box the art is authored against "
                    "is an item whose drawing has no owner (ALBUM-UI.md §6)",
                )
            self.item_slots.append(item)
        # `chrome_art_tiles = 0` is the measurement variants' declaration that they price no
        # chrome at all (§5.1's per-row probe specs): a variant that claims a chrome term must
        # declare what is in it, and one that claims none is pricing two other terms and is the
        # business of §5.1's table, not of §4.1's ring.
        if self.variant.chrome_art_tiles > 0 and not self.item_slots:
            raise Refusal(
                "spec",
                f"[[variant]] {self.variant.id}: no [[item]] rows — the chrome's ring would have nothing "
                "in it, and R2's wrap has no items to wrap (ALBUM-UI.md §1.3)",
            )
        # The declared order *is* the ring's order, and it must agree with the geometry.
        xs = [item.x0 for item in self.item_slots]
        if xs != sorted(xs):
            names = ", ".join(f"{item.id}@{item.x0}" for item in self.item_slots)
            raise Refusal(
                "item-order-not-slot-order",
                f"[[variant]] {self.variant.id}: the declared item order ({names}) is not the "
                "left-to-right order of the slots those items name — a ring read off a row in that "
                "order moves backwards, and the drawn row would disagree with the ring (ALBUM-UI.md "
                "§4.1, G4)",
            )
        seen: set[tuple[int, int]] = set()
        for item in self.item_slots:
            shared = sorted(item.cells() & seen)
            if shared:
                raise Refusal(
                    "item-overlaps-item",
                    f"[[variant]] {self.variant.id} [[item]] {item.id}: another item already occupies "
                    f"tile {shared[0]} — two items on one cell is two indicators R6 cannot draw",
                )
            seen.update(item.cells())
        # CHROME-ART-3: each item is drawn as one object the size of the declared drawings, so its
        # box must be exactly that size. A box of another size would draw the object over cells the
        # item does not own (or leave cells it does own undrawn), and the ring, which is drawn on the
        # box, would no longer frame the drawing.
        icons = self.spec.chrome_icons
        if self.item_slots and icons is None and self.variant.chrome_art_tiles > 0:
            raise Refusal(
                "spec",
                f"[[variant]] {self.variant.id}: the variant declares items and the spec declares no "
                "[[chrome_icon]] drawings for them (CHROME-ART-3)",
            )
        if icons is not None:
            for item in self.item_slots:
                if (item.wt * self.tile_px, item.ht * self.tile_px) != (icons.width, icons.height):
                    raise Refusal(
                        "item-box-not-drawing",
                        f"[[variant]] {self.variant.id} [[item]] {item.id}: its box is {item.wt}x{item.ht} "
                        f"tiles ({item.wt * self.tile_px}x{item.ht * self.tile_px} px) and the [[chrome_icon]] "
                        f"drawings are {icons.width}x{icons.height} px — an item is one object the size of its "
                        "drawing, and the ring is drawn on the box (ALBUM-PLAYER.md §11 note (5a), step 3)",
                    )

    def select_image(self, tiles: int) -> None:
        """Move the image term from the variant's ceiling to the album's selected box.

        2b PR-(4)/Decision B: the *album* is what ships a box, so the budget the ROM
        asserts against is the box it actually draws. `layout.rs` keeps the variant's
        ceiling terms (`POOL_UPPER`); the selected term and the `POOL_DISTINCT` sum live
        in the album-scoped `assets.rs`, so a variant's geometry module stays
        album-independent and AP-3's snapshots keep comparing like with like.
        """
        if tiles > self.variant.image_tiles:
            raise Refusal(
                "image-tiles-over-budget",
                f"[[variant]] {self.variant.id}: the selected art box needs {tiles} tiles, above the "
                f"declared image_tiles {self.variant.image_tiles}",
            )
        self.pool_image = tiles
        for term in self.scene_terms:
            if "image" in term.terms:
                term.terms["image"] = tiles
                term.own_tiles = sum(term.terms.values())
        self.resident_own = sum(term.own_tiles for term in self.scene_terms if term.resident)
        self.projection_own = sum(term.own_tiles for term in self.scene_terms if not term.resident)
        self.audited_own = self.resident_own + self.projection_own
        self.pool_distinct = (
            self.audited_own + self.text_distinct + self.variant.chrome_art_tiles + self.bar_pattern_tiles
            + self.pool_backdrop
        )

    def select_backdrop(self, name: str, tiles: int) -> None:
        """Add the album's backdrop to the pool sum, or refuse the album (§8.1 R3).

        A backdrop is the most expensive thing an album can ask the BG pool for, and it is
        album-scoped like the cover, so it is checked against the same `tile_budget` with
        everything else the album selected already in the sum. Over it, the album does not bake:
        the remedy is a smaller cover box, a simpler picture (`scripts/tile_merge.py`) or no
        backdrop, and which of those is the album's choice, not the bake's.
        """
        before = self.pool_distinct - self.pool_backdrop
        if before + tiles > self.variant.tile_budget:
            raise Refusal(
                "backdrop-tiles-over-budget",
                f"[viz] backdrop {name!r} needs {tiles} BG tiles, and the album's pool already holds "
                f"{before} of the variant's tile_budget {self.variant.tile_budget} (cover {self.pool_image}, "
                f"text {self.text_distinct}, chrome {self.variant.chrome_art_tiles}, bar "
                f"{self.bar_pattern_tiles}, scenes' own {self.audited_own - self.pool_image}): "
                f"{before + tiles} > {self.variant.tile_budget}. Use a smaller [art] box, a simpler picture "
                "(scripts/tile_merge.py), or no backdrop",
            )
        self.pool_backdrop = tiles
        self.pool_distinct = before + tiles

    def _pool(self) -> None:
        variant = self.variant
        # The image term at the variant's derived ceiling: at 2a there is no
        # album-side box to read, so this is the honest term (§9.0's row).
        self.pool_image = self.art_ceiling.tiles if self.art_ceiling else 0
        used: dict[str, int] = {}
        for element in self.elements:
            if element.kind != "text" or element.metrics is None:
                continue
            self.text_upper += element.text_rows * element.cells_per_row * element.metrics.tile_rows_per_line
            used[element.face] = max(used.get(element.face, 0), element.metrics.tile_rows_per_line)
        # The distinct bound is the atlas: every glyph in the declared cut times the
        # tile rows its line box spans. §5.1's table quotes 188 for a 94-glyph cut
        # at a 16 px line box; that number is derived here from the file, which is
        # how §5.1's own instruction not to quote a glyph count anywhere is obeyed.
        self.atlas_tiles = sum(
            self.face_metrics[face_id].outlined * tile_rows
            for face_id, tile_rows in used.items()
        )
        self.text_distinct = self.atlas_tiles
        # The declared chrome count is what the audit uses (it is the enumerated
        # number a reviewer argued with); the derived count is printed beside it, so
        # a disagreement is visible rather than assumed away. **The item drawings are
        # not in it since CHROME-ART-3** (ALBUM-PLAYER.md §11 note (5a), step 3): they
        # are OBJ entries drawn from the chrome's OBJ atlas (`_obj_term`'s icon term),
        # never placed on a BG map, and agb copies a BG tile into VRAM only when a map
        # cell names it — so a BG term that counted them would price slots nothing
        # spends. `chrome.rs` asserts that every item owns an OBJ entry, which is what
        # keeps an item drawing off the BG path this term no longer pays for.
        # ALBUM-UI.md §4.2/§6 (G6): the indicator's authored tiles are a term of their
        # own. Declared rather than assumed, so the pool audit sees them — and refused
        # when the variant's own `chrome_art_tiles` does not account for them
        # (`focus-indicator-over-budget`), which is the arithmetic R14's panic would
        # otherwise be the first to notice.
        self.chrome_derived = len(variant.bands) + 1 + variant.focus_art_tiles
        if 0 < variant.chrome_art_tiles < self.chrome_derived:
            raise Refusal(
                "focus-indicator-over-budget",
                f"[[variant]] {variant.id}: chrome_art_tiles declares {variant.chrome_art_tiles} but the "
                f"derived chrome term is {self.chrome_derived} ({len(variant.bands)} band backdrops + 1 "
                f"region backing + {variant.focus_art_tiles} focus indicator; the item drawings are OBJ) — "
                "the indicator has to be in the declared term or it is an unaudited tile (ALBUM-UI.md §6, G6)",
            )
        # 2b PR-(1)'s resident-set walk. The scene terms are the only addend that is
        # per scene; the atlas, the chrome art and the bar's pattern tiles are the
        # variant's shared tiles and are counted once, because they are shared by
        # whichever scenes draw over them (a second text scene must not buy a second
        # 188-tile atlas). `resident + projection` is the audited set: a scene that has
        # not landed yet is still priced, and landing it moves the term and changes no
        # total — the property that lets 2b land its scenes one PR at a time.
        self.resident_own = sum(term.own_tiles for term in self.scene_terms if term.resident)
        self.projection_own = sum(term.own_tiles for term in self.scene_terms if not term.resident)
        self.audited_own = self.resident_own + self.projection_own
        self.pool_distinct = self.audited_own + self.text_distinct + variant.chrome_art_tiles + self.bar_pattern_tiles
        self.pool_upper = self.audited_own + self.text_upper + variant.chrome_art_tiles + self.bar_pattern_tiles
        if variant.resident_scenes > self.spec.resident_scene_max:
            resident = ", ".join(term.name for term in self.scene_terms if term.resident) or "none"
            raise Refusal(
                "image-tiles-over-budget",
                f"[[variant]] {variant.id} declares {variant.resident_scenes} resident scene(s) ({resident}) "
                f"by their per-scene `resident` flags, above the cap of {self.spec.resident_scene_max} this "
                "spec's own [meta] states: Mode 0 has four layers and one of them belongs to the chrome "
                "permanently, so the cap is a hardware fact and not a preference (§5.0, §5.1). Residency is "
                "one of that row's two terms, and it is now a declared set rather than a count",
            )
        if self.pool_distinct > variant.tile_budget:
            raise Refusal(
                "image-tiles-over-budget",
                f"[[variant]] {variant.id}: the distinct pool sum {self.pool_distinct} exceeds the declared "
                f"tile_budget {variant.tile_budget} — scenes resident {self.resident_own} + projection "
                f"{self.projection_own} (the audited set, {self.audited_own}), shared text {self.text_distinct} "
                "at the distinct bound, chrome "
                f"{variant.chrome_art_tiles} declared plus {self.bar_pattern_tiles} bar pattern tiles. "
                "This is the bound a build cannot buy back (§5.1): the upper bound is printed too, and both "
                "are in the report. The per-scene terms are in the walk above, so a scene that cannot be "
                "held is named rather than summed into a total",
            )
        if self.pool_upper > variant.tile_budget and variant.glyph_atlas != "static":
            raise Refusal(
                "image-tiles-over-budget",
                f"[[variant]] {variant.id}: the upper pool sum {self.pool_upper} exceeds tile_budget "
                f"{variant.tile_budget}, and this variant declares glyph_atlas = {variant.glyph_atlas!r}. The "
                "upper bound is exactly what a per-cell renderer allocates — §5.1: 8 rows × 44 cells × 2 tile "
                "rows = 704 slots against 512, before a single art tile, and the six-row fallback does not "
                "rescue it either",
            )

    # -- the OBJ reservation (ALBUM-PLAYER.md §5.7, §11's note (5) ruling 4) --

    def _obj_term(self) -> None:
        """The chrome's OBJ term, built from the declared boxes and art.

        Ruling 4 asks for the OBJ side of the budget to be built the way the BG term is
        built. Until now `obj_chrome_entries = 56` / `obj_chrome_tiles = 206` were typed
        by hand and `obj-over-budget` audited *that copy*, so no declared geometry
        produced them and a re-layout could orphan them with every gate green — the same
        defect class as the old `resident_scenes = N` count, which is why residency was
        made derived in 2b PR-(1).

        **What is in the hot set is a declaration, not a list of names.** An element or
        item belongs to the chrome's OBJ set when it lives in an **always-shown band**
        (§5.0's `always = true`: the chrome and the title band) — those are precisely the
        bands whose content changes while audio is playing, and the scene region's elements
        stay BG by §5.7 ("the list, title card and art stay BG"). Three exclusions:

        * an `art` element is a **container**, not a drawing: `keyart` holds the items'
          boxes and the band backdrops, and what moves there is one object per item, which
          the `[[variant.item]]` rows already declare (`item-outside-band` keeps them
          inside this box). Counting the box as well would double-count it.
        * the band backdrops and the region backing are BG fills. They stay BG, so they
          are not duplicated into OBJ VRAM (that is what `chrome_derived` counts for the
          shared BG pool, and it is deliberately a different number from this one).
        * the glyph term is the atlas of the faces the **chrome's own** text elements
          name. A face only a scene draws never reaches OBJ, and a chrome with no text at
          all has no glyph term.

        **Object shape comes from the declared pitch.** A text element's `row_px` is its
        line pitch in pixels, so `row_px / tile_px` is the tile rows one glyph occupies:
        at the two shipped faces that is 2, which is exactly an 8×16 object — one object
        per character column, not per cell. At a 1-row pitch it is an 8×8 object per
        cell; at a larger pitch a glyph needs ⌈rows/2⌉ objects, the last one 8×8. A `bar`
        element is one 8×8 object per cell of its box, and an item is **one object the size
        of its box** (16×16 since CHROME-ART-3: the box is checked against the drawing,
        `item-box-not-drawing`). That is the shape §5.7 states as "8×16 per text column, 8×8 per
        icon or bar cell", turned back into an arithmetic rule so a changed box moves the
        number.

        **Tiles: the duplication, not the pool.** BG and OBJ tile data are separate
        address ranges, so the chrome's own tiles have to exist in OBJ VRAM. The term is
        the glyphs its faces can draw (a chrome that prints an arbitrary title needs the
        whole cut of every face it names, so within a face it is not a subset; across faces
        it is only the ones the chrome itself names), every tile of every `[[chrome_icon]]`
        drawing (four 16×16 drawings, 16 tiles), and the bar's derived pattern tiles. It does *not* include the band backdrops or the
        focus ring (the ring is `obj_focus_*`, already OBJ).

        **Per line, because that is the shared cap.** Two boxes on the same scanline
        spend the same per-line budget even when their columns never touch, so the count
        is per (band, row) over the objects' vertical spans — an 8×16 object covers two
        rows. The figure §5.7 carried as prose ("at most 26 on a line") is what this
        derives; where the derivation says more, the derivation wins and the prose is the
        thing that was wrong.

        **The bank term stays declared, and says why.** OBJ palette memory is a separate
        16-bank space, and the chrome's elements name two BG banks (text and chrome art).
        Whether those become one VPAL bank (a merged 16-colour palette — a palette
        decision, and `CHROME-ART`'s to make) or two is not arithmetic the geometry
        answers, so `obj_chrome_banks` stays a declared ceiling while the number of banks
        the chrome *names* is derived and printed beside it. Entries, tiles and the line
        term are refusals; this one is a printed gap.

        **The same walk also assigns indices** (note (5) ruling 4b). A count says the hot
        set fits; a renderer needs to know *which* OAM entry a given cell owns and *which*
        OBJ tile a given glyph is. Both are arithmetic the declared boxes already answer, so
        the walk records them beside the counts instead of leaving them to be written by
        hand in application source — which is where they would drift from the boxes exactly
        as the hand-typed `obj_chrome_entries = 56` drifted:

        * **OAM entries.** Each hot element owns a contiguous range, handed out in the order
          this walk visits them, and every hot element's range is disjoint from the next by
          construction. Inside an element the address is `(glyph row, column, part)` at the
          element's own `row_stride = wt × objects-per-glyph`; items are one entry each and
          are handed out after the elements, in declared item order. `Element` and
          `ItemSlot` carry the range, and the generated module asserts that the ranges are
          disjoint, that an element's span is its own box at its own shape, and that the
          sum of the spans plus one entry per item *is* `OBJ_CHROME_ENTRIES` — so the count
          and the plan cannot disagree.
        * **OBJ tiles.** The chrome's OBJ atlas is a verbatim copy of bytes that already
          exist: the glyph atlas of the faces the chrome names, then the item drawings, then
          the bar's pattern tiles. It is placed at the **top** of OBJ tile memory
          (`OBJ_TILE_BASE = OBJ_TILES_BUDGET − OBJ_CHROME_TILES`) because agb's own sprite
          allocator is a bump allocator over the same region that allocates *upward* from
          `0x0601_0000` (`display/object/sprites/sprite_allocator/sprite.rs:17-20`), and the
          focus ring is the only asset loaded through it. A fixed high base is what makes
          the two users of one pool unable to meet, and `OBJ_TILE_BASE >= OBJ_FOCUS_TILES`
          is that claim as a `const` assert: an app that later loads more sprites through
          agb meets the assert before it meets the atlas.

        The mapping is one add per block (`surface::obj_tile_for_glyph` and friends take an
        atlas index the BG path already computes), so no second index table is introduced
        and the glyph atlas stays one copy of one table.
        """
        variant = self.variant
        tile_px = self.tile_px
        entries = 0
        # Screen pixel line -> objects covering it. **Pixel lines, not tile rows** (ladder step
        # (d)): an element may declare `dy_px`, and an object drawn 4 px up covers the lines it
        # really covers — half of one tile row and half of the next — so counting by tile row would
        # charge it to lines it never touches and miss the ones it does. With no offset the two
        # counts are the same number, because every object starts on a tile row.
        per_line: dict[int, int] = {}

        def cover(band_id: str, row: int, span: int, columns: int, dy_px: int = 0) -> None:
            band = self.bands[band_id]
            top = band.screen_row * tile_px
            bottom = top + band.rows * tile_px
            first = (band.screen_row + row) * tile_px + dy_px
            for y in range(first, first + span * tile_px):
                if top <= y < bottom:
                    per_line[y] = per_line.get(y, 0) + columns

        # The offset rule, checked before anything is counted: only an element whose cells are
        # OBJ can be drawn off the 8 px grid, and its drawing must stay inside its own band (a bar
        # moved into the chrome band would draw over the items, and a sprite is not clipped to a
        # band the way a map cell is placed in one).
        for element in self.elements:
            if element.dy_px == 0:
                continue
            if not element.band.always or element.kind not in ("text", "bar"):
                raise Refusal(
                    "offset-on-bg-element",
                    f"[[element]] {element.id}: dy_px = {element.dy_px} on an element the chrome does "
                    f"not draw as OBJ (band {element.band.id!r}, kind {element.kind!r}). A map cell "
                    "sits on the 8 px grid, so the offset would be ignored; only the always-shown "
                    "bands' text and bar elements are sprites (§11's note (5), ladder step (d))",
                )
            band_top = element.band.screen_row * tile_px
            band_bottom = band_top + element.band.rows * tile_px
            top = element.y + element.dy_px
            if top < band_top or top + element.h > band_bottom:
                raise Refusal(
                    "offset-leaves-band",
                    f"[[element]] {element.id}: dy_px = {element.dy_px} draws it at y {top}..{top + element.h - 1}, "
                    f"outside its band {element.band.id!r} (y {band_top}..{band_bottom - 1}). A sprite is not "
                    "clipped to a band, so the offset would draw over the band beside it",
                )

        hot: list[str] = []
        # Ruling 4b: the OAM entry ranges, keyed by element id, from the same walk. The
        # handout starts **after** the slots the focus ring owns: agb's managed object path
        # keeps slot 0 (`obj_focus_entries`) and the app may only write the rest, so the plan
        # says which slots it is allowed to use rather than shifting by one somewhere and
        # hoping nothing collided.
        self.obj_entry_first = variant.obj_focus_entries
        cursor = variant.obj_focus_entries
        self.obj_entry_plan: dict[str, dict[str, int]] = {}
        for element in self.elements:
            if not element.band.always or element.kind == "art":
                continue
            if element.kind == "text":
                rows_per_glyph = max(1, element.row_px // tile_px)
                glyphs = element.ht // rows_per_glyph
                per_glyph = -(-rows_per_glyph // 2)  # 8×16 covers a pair of tile rows
                count = element.wt * glyphs * per_glyph
                start = element.yt
                for g in range(glyphs):
                    span = min(2 * per_glyph, rows_per_glyph)
                    cover(element.band.id, start + g * rows_per_glyph, span, element.wt, element.dy_px)
            elif element.kind == "bar":
                count = element.wt * element.ht
                glyphs, per_glyph, rows_per_glyph = element.ht, 1, 1
                cover(element.band.id, element.yt, element.ht, element.wt, element.dy_px)
            else:
                continue
            self.obj_entry_plan[element.id] = {
                "start": cursor,
                "rows": glyphs,
                "per_glyph": per_glyph,
                "row_stride": element.wt * per_glyph,
                "span": count,
                "rows_per_glyph": rows_per_glyph,
            }
            entries += count
            cursor += count
            hot.append(f"{element.id} {element.wt}×{element.ht} → {count}")
        # Items take their entries after the elements, in declared item order — the same
        # order `surface::item_drawings` and the ring walk use, so "the entry for item i"
        # is one lookup in a table the spec already orders.
        self.obj_item_plan: dict[str, dict[str, int]] = {}
        for item in self.item_slots:
            self.obj_item_plan[item.id] = {"entry": cursor}
            entries += 1
            cursor += 1
            # One object the size of the box: it covers every pixel line of the box's rows.
            cover(item.band, item.y0, item.ht, 1)
            hot.append(f"item {item.id} {item.wt}×{item.ht} → 1")
        self.obj_entry_last = cursor
        line_max = max(per_line.values(), default=0)
        # The worst lines, as runs of consecutive pixel lines with one count, worst first:
        # `y132..139 30` reads as eight lines carrying thirty objects each.
        runs: list[tuple[int, int, int]] = []
        for y in sorted(per_line):
            n = per_line[y]
            if runs and runs[-1][1] == y - 1 and runs[-1][2] == n:
                runs[-1] = (runs[-1][0], y, n)
            else:
                runs.append((y, y, n))
        self.obj_line_rows = [
            f"y{a}..{b} {n}" for a, b, n in sorted(runs, key=lambda r: (-r[2], r[0])) if n
        ]

        transport_pair = sum(1 for item in self.item_slots if item.activate == "transport_toggle")
        # The glyph term is the atlas **the chrome's own faces** need, not the variant's:
        # the chrome prints an arbitrary title, so within a face it is every ink-carrying
        # glyph of the cut, but a face only used by a scene stays BG-only. `atlas_tiles`
        # is the shared BG pool's term and counts every face the variant draws; this one
        # walks the same faces restricted to the always-shown bands, and is the same
        # number whenever the chrome and the list share a face (which both shipped
        # variants do) and a smaller one when they do not.
        chrome_faces: dict[str, int] = {}
        for element in self.elements:
            if element.band.always and element.kind == "text" and element.metrics is not None:
                chrome_faces[element.face] = max(
                    chrome_faces.get(element.face, 0), element.metrics.tile_rows_per_line
                )
        self.obj_chrome_faces = chrome_faces
        self.obj_glyph_tiles = sum(
            self.face_metrics[face_id].outlined * tile_rows for face_id, tile_rows in chrome_faces.items()
        )
        # CHROME-ART-3: every tile of every declared drawing. The play/pause item shows two of them, so
        # this is the drawing count (items + that pair) times the tiles in one drawing.
        icons = self.spec.chrome_icons
        tiles_each = icons.tiles_each if icons is not None else 1
        self.obj_icon_tiles = (len(self.item_slots) + transport_pair) * tiles_each if self.item_slots else 0
        if icons is not None and self.item_slots and self.obj_icon_tiles != icons.tile_count:
            raise AssertionError(
                f"[[variant]] {variant.id}: {len(self.item_slots)} items + {transport_pair} pair need "
                f"{self.obj_icon_tiles} drawing tiles and the spec's [[chrome_icon]] rows are {icons.tile_count}"
            )
        self.obj_bar_tiles = self.bar_pattern_tiles
        self.obj_entries = entries
        self.obj_tiles = self.obj_glyph_tiles + self.obj_icon_tiles + self.obj_bar_tiles
        self.obj_line_max = line_max
        # The palettes the chrome *names*: its text elements declare one, and an item's
        # drawing is authored art in the palette of the box it sits in. Two banks in BG
        # terms; OBJ has a separate 16-bank space, so whether that becomes one merged
        # VPAL bank is the palette decision this term deliberately does not make.
        named = {
            bank
            for element in self.elements
            if element.band.always and element.kind != "art"
            for bank in element.banks
        }
        slots = {element.id: element for element in self.elements if element.kind == "art"}
        for item in self.item_slots:
            target = slots.get(item.slot)
            if target is not None:
                named.update(target.banks)
        self.obj_bg_bank_ids = len(named)

        if entries > variant.obj_chrome_entries or self.obj_tiles > variant.obj_chrome_tiles:
            raise Refusal(
                "obj-term-over-ceiling",
                f"[[variant]] {variant.id}: the OBJ chrome term derived from the declared boxes is "
                f"{self.obj_tiles} tiles / {entries} entries, above the declared ceiling of "
                f"{variant.obj_chrome_tiles} / {variant.obj_chrome_entries}. Derived from: "
                f"{'; '.join(hot)}; tiles = {self.obj_glyph_tiles} glyph atlas + "
                f"{self.obj_icon_tiles} item drawings + {self.obj_bar_tiles} bar patterns. "
                "Raise the ceiling to what the layout now asks for, or shrink a box (§11's note (5), "
                "ruling 4: an album whose geometry and art do not fit is a bake refusal, not a run)",
            )
        if line_max > variant.obj_per_line:
            raise Refusal(
                "obj-line-over-ceiling",
                f"[[variant]] {variant.id}: the chrome's OBJ entries put {line_max} objects on one "
                f"scanline, above the declared obj_per_line {variant.obj_per_line} "
                f"(worst rows: {', '.join(self.obj_line_rows[:4])}). Per-line is the budget two boxes "
                "share without touching (§5.7), so this is a layout refusal, not a preference",
            )
        self._obj_index_plan()

    def _obj_index_plan(self) -> None:
        """Where the chrome's OBJ tiles sit, once the term is known to fit (ruling 4b).

        Three blocks, in this order: the glyph atlas of every face the chrome's own text
        elements name, then the item drawings, then the bar's pattern tiles. They are
        *copies* — the bytes already exist for the BG path (`glyphs::GLYPHS_WORDS` and
        `chrome::TILES`) — and the copy is verbatim, so the runtime mapping from an index
        the drawing path already computes to an OBJ index is one add. That is only true
        because a block is contiguous and whole; this is where that is decided.

        The atlas goes at the **top** of OBJ tile memory. agb's own sprite allocator is a
        bump allocator over `0x0601_0000 .. +1024 tiles` that hands out from the low end
        (`display/object/sprites/sprite_allocator/sprite.rs:17-20`), and the focus ring is
        the only asset the app loads through it; a base fixed by the *derived* term, not by
        what agb happened to allocate, is what keeps the two users of one pool apart. The
        generated module asserts `OBJ_TILE_BASE >= OBJ_FOCUS_TILES`, so an app that later
        loads more sprites through agb meets a compile error before it meets the atlas.
        """
        base = self.variant.obj_tiles - self.obj_tiles
        self.obj_tile_base = base
        blocks: list[tuple[str, int, int]] = []
        cursor = base
        for face_id, tile_rows in self.obj_chrome_faces.items():
            tiles = self.face_metrics[face_id].outlined * tile_rows
            blocks.append((face_id, cursor, tiles))
            cursor += tiles
        self.obj_glyph_blocks = blocks
        self.obj_glyph_base = base
        self.obj_icon_base = cursor
        cursor += self.obj_icon_tiles
        self.obj_bar_base = cursor
        cursor += self.obj_bar_tiles
        # The three blocks *are* the term: a block that came from a different sum than
        # `obj_tiles` would put the atlas past the end of itself. That is asserted in the
        # generated module, where a ROM build sees it (`obj_blocks_are_the_term`), rather
        # than as a Python branch no fixture can reach.
        #
        # The two summaries are what the report prints: the resolved ranges, so a reviewer can
        # read the plan the ROM will get out of the bake report instead of reconstructing it from a
        # generated module.
        self.obj_entry_summary = f"{self.obj_entry_first}..{self.obj_entry_last} of " + " ".join(
            f"{element_id}:{plan['start']}+{plan['rows']}x{plan['row_stride']}"
            f"x{plan['per_glyph']}"
            for element_id, plan in self.obj_entry_plan.items()
        )
        self.obj_tile_summary = (
            f"glyph {self.obj_glyph_base}+{self.obj_glyph_tiles} "
            f"icons {self.obj_icon_base}+{self.obj_icon_tiles} "
            f"bar {self.obj_bar_base}+{self.obj_bar_tiles} "
            f"= {self.obj_tiles} at the top of {self.variant.obj_tiles}"
        )
        # OBJ palette banks, placed by the same rule as the tile blocks. agb's sprite **palette**
        # allocator scans 0..16 and takes the first free index
        # (`display/object/sprites/sprite_allocator/palette.rs:81-95`), and the focus indicator's
        # bank is allocated through it (`include_aseprite!` derives it from the ring's own pixels),
        # so a bank the app writes itself has to come from the **top** of OBJ palette memory or the
        # two owners meet exactly the way the tile blocks would have.
        #
        # How many banks the chrome needs is arithmetic, not a declared guess: one 4bpp bank holds
        # `OBJ_PALETTE_ENTRIES` colours, and every block above is a verbatim copy of BG bytes whose
        # index space is the single `[chrome_palette]` table. So the count is that table's role count
        # over the bank width, rounded up — 1 for any palette the bake accepts, since the palette
        # rule refuses more than 16 roles. The variant's `obj_chrome_banks` stays the ceiling this
        # is checked against; it is not a knob.
        roles = len(self.spec.chrome_palette.spec.roles)
        self.obj_banks_needed = -(-roles // OBJ_PALETTE_ENTRIES)
        self.obj_bank_base = self.variant.obj_vpal_banks - self.variant.obj_chrome_banks
        self.obj_bank_summary = (
            f"bank {self.obj_bank_base}+{self.variant.obj_chrome_banks} "
            f"of {self.variant.obj_vpal_banks} (chrome needs {self.obj_banks_needed} "
            f"for {roles} roles); bg bank ids named {self.obj_bg_bank_ids}"
        )

    # -- printed, and generated ---------------------------------------------

    def title_fit(self, text: str) -> tuple[bool, float, str, int]:
        """(fits, width in px, unwritten characters, the box in px), measured.

        D9's discharge says this is the only kind of title box in this build: a
        box is a pixel width the variant declares, and a verdict is a string
        measured against it with the face's own advance widths. When a variant
        declares no title text element — a title band carried as art, as §5.0's A
        does — there is no box to measure against, and the answer says that
        (`box_px` 0, `fits` vacuously true) rather than borrowing a face and
        inventing a limit.
        """
        if self.title_element is None or self.title_element.metrics is None:
            return True, 0.0, "", 0
        fits, width, missing = self.title_element.metrics.fits(text, self.title_element.w)
        return fits, width, missing, self.title_element.w

    def title_render(self, text: str, keep: int = 0) -> tuple[str, bool]:
        """(the string the text module will be handed, whether that is `text` whole).

        §5.5's other half, and the half PR-1 left unpaid: an over-long title is not drawn
        overflowing and is not refused, it is *elided* — cut at the last whole glyph that
        fits plus `ELLIPSIS`, with `keep` leading code points protected (§5.5: "the track
        number is never cut"). The measuring is the same `FaceMetrics` path `title_fit`
        uses, so the box the bake decides on and the box the device measures are one path
        in two languages, and the atlas module's own suite is what pins that they agree.

        Refuses with §9.0's `title-fit` id in the one case elision cannot serve: a box that
        will not hold the protected prefix plus the marker at all. That is a spec describing
        a box too small to render any title, so it is a build failure and not an album's
        problem — which is exactly why it is the case the register's row names, and why an
        over-long title on a sane box stays a note in the log (§5.5: an album decision).
        """
        if self.title_element is None or self.title_element.metrics is None:
            return text, True
        rendered = self.title_element.metrics.elide(text, self.title_element.w, keep)
        if not rendered:
            raise Refusal(
                "title-fit",
                f"element {self.title_element.id} of [[variant]] {self.variant.id} declares a "
                f"{self.title_element.w} px box, and at {self.title_element.face}'s declared raster not "
                f"even the {keep} protected leading code points plus the {len(ELLIPSIS)}-code-point "
                f"elision marker {ELLIPSIS!r} fit it. §5.5's one-line rule has nothing to render at "
                "this width, elided or not — a box narrower than the ellipsis is a spec error, not a "
                "long title (a long title is elided and printed as a note; see the row of §9.0 this "
                "refusal is)",
            )
        return rendered, rendered == text

    def face_lines(self) -> list[str]:
        lines = []
        for face_id, metrics in self.face_metrics.items():
            lines.append(
                f"    face {face_id}: {metrics.face.file} at {metrics.raster} px"
                f" | design size {metrics.design_px} px ({metrics.raster // max(metrics.design_px, 1)}x),"
                f" {metrics.mapped_count} mapped codepoints / {metrics.outlined} outlined / {metrics.printable} printable"
                f" | grid at this raster: {'all on-grid' if metrics.grid_aligned else f'{metrics.off_grid_outlined}/{metrics.outlined} ink off, {metrics.off_grid}/{metrics.mapped_count} counting advances'}"
                f" | line box {metrics.line_box_px} px (hhea {metrics.ascender}/{metrics.descender} upem {metrics.upem})"
                f" -> smallest legal pitch {metrics.min_row_px} px = {metrics.tile_rows_per_line} tile rows"
                f" | tallest ink {metrics.ink_px:.1f} px"
                f" | advance max {metrics.max_advance_px:g} px, mean {metrics.avg_advance_px:.4f} px printable"
                f" -> {metrics.cells_in_240px} chars in a 240 px line"
                " (§5.1's table: every one of those numbers is read from the file, not copied from the document)"
            )
        return lines

    def lines(self, gate: bool) -> list[str]:
        variant = self.variant
        out = [
            f"layout {variant.id}: product={str(variant.product).lower()}"
            + (", fit and pool arithmetic gated" if gate else ", not product-eligible: printed in full, and a product gate reports it skipped with this reason"),
        ]
        out += self.face_lines()
        out.append(
            f"  bands (§5.0, bottom-up): screen {self.spec.screen_tiles[0]}x{self.spec.screen_tiles[1]} tiles"
            f" = {self.spec.screen_tiles[0] * self.tile_px}"
            f"x{self.spec.screen_tiles[1] * self.tile_px} px, tile {self.tile_px} px,"
            f" map {self.spec.map_tiles[0]}x{self.spec.map_tiles[1]} ({self.spec.map_tiles[0] - self.spec.screen_tiles[0]} columns and "
            f"{self.spec.map_tiles[1] - self.spec.screen_tiles[1]} rows off-screen), regular pool {self.spec.pool_slots} slots"
        )
        for band in variant.bands:
            role = "region (swappable)" if band is self.region_band else "always shown"
            out.append(
                f"    band {band.id}: {band.rows} tile rows at screen row {band.screen_row} (y={band.screen_row * self.tile_px} px) [{role}]"
            )
        out.append(
            f"    region: {self.region[0]}x{self.region[1]} tiles = {self.region[2]}x{self.region[3]} px"
            f" = {self.region[1]} tile rows; one scene at a time, and a scene is given this rectangle and nothing else"
        )
        for element in self.elements:
            out.append(
                f"  element {element.id} [{element.kind}] {element.w}x{element.h} px"
                f" at screen ({element.x},{element.y}) = band {element.band.id} local"
                f" ({element.xt},{element.yt})..({element.xt + element.wt - 1},{element.yt + element.ht - 1})"
                + (f" scene {element.scene}" if element.scene else "")
                + (f" banks {element.banks}" if element.banks else "")
            )
            if element.kind == "text" and element.metrics is not None:
                out.append(
                    f"    {element.text_rows} text rows = {element.h} px / {element.row_px} px pitch (derived: a row count is a consequence),"
                    f" {element.cells_per_row} cells/row at the mean advance {element.metrics.avg_advance_px:.2f} px;"
                    f" a fit verdict measures the folded string against {element.w} px, never a character count (§5.5)"
                )
        if self.art_boxes:
            ceiling = self.art_ceiling
            shown = [box for box in self.art_boxes if box.side % max(1, math.ceil(len(self.art_boxes) / 8)) == 0]
            out.append(
                "  derived art boxes (§7's legal list): "
                + ", ".join(f"{box.width_px}x{box.height_px}" for box in shown)
                + f" … ({len(self.art_boxes)} boxes from 1x1 to {ceiling.width_px}x{ceiling.height_px};"
                f" the ceiling is {ceiling.tiles} tiles of a declared image_tiles {variant.image_tiles})"
            )
            out.append(
                f"    centring at the ceiling: +{ceiling.x_off} px x, +{ceiling.y_off} px y inside the element,"
                f" off-centre by {ceiling.off_centre_x} px x and {ceiling.off_centre_y} px y"
                " — these are the real pixel offsets §7 asks a fit report to print"
            )
        if self.bar_element is not None:
            out.append(
                f"  bar: {variant.bar_cells} cells across {self.bar_px} px = {self.bar_cell_px} px per cell;"
                f" ±1 cell is {100.0 / variant.bar_cells:.2f}% of the track (§6 prints that percentage beside the geometry that produced it);"
                f" {self.bar_pattern_tiles} partial-fill pattern tiles derived, not estimated"
            )
        if self.title_element is not None:
            element = self.title_element
            out.append(
                f"  fit box (derived, §5.5): element {element.id} is {element.w} px wide; at {element.face}'s maximum advance"
                f" {element.metrics.max_advance_px:g} px a conservative span is {element.max_chars} characters,"
                " and the fit leg itself measures pixels. No character-count box is a constant in this build (D9)"
            )
        else:
            out.append(
                "  fit box: this variant declares no text line in a title band, so §5.5's fit box does not exist for it"
                " — said rather than assumed (§5.0's A carries a text-free title band)"
            )
        out.append(
            f"  pool audit at the variant's own ceiling, both bounds (§5.1, R14): scenes resident "
            f"{self.resident_own} + projection {self.projection_own} (the audited set, {self.audited_own})"
            f" + shared text distinct {self.text_distinct} / upper {self.text_upper}"
            f" + chrome {variant.chrome_art_tiles} declared ({self.chrome_derived} derived:"
            f" {len(variant.bands)} band backdrops + 1 region backing; the {len(self.item_slots)} item "
            f"drawings are OBJ, in the OBJ term)"
            f" + bar pattern {self.bar_pattern_tiles}  =>  distinct {self.pool_distinct}, upper {self.pool_upper}"
            f"  against tile_budget {variant.tile_budget} of a {self.spec.pool_slots}-slot regular pool"
        )
        out.append(
            "    the scene addend is walked, not assumed (§11's 2b PR-(1)): a scene's own tiles are its "
            "declared kind — `art` is the image at the derived ceiling, `composite` the art elements it "
            "declares, `fill` and `text` own nothing because the region backing tile and the glyph atlas "
            "are the variant's shared terms. The audit is resident + projection on purpose: the budget "
            "belongs to the variant, so a scene landing moves its term between those two columns and "
            "changes no total — which is what lets 2b's scenes land one PR at a time"
        )
        if self.pool_upper > variant.tile_budget and variant.glyph_atlas == "static":
            out.append(
                f"    FLAG, not a refusal: the upper bound {self.pool_upper} is over the budget and this variant declares"
                " the static glyph atlas, which is the build that makes the distinct bound real (§5.1: that row"
                " flags the atlas variant rather than refusing it). The margin is not what it looks like:"
                f" {variant.tile_budget - self.pool_distinct} slots remain, and a second scene's tiles and the chrome's"
                " art come out of those"
            )
        for term in self.scene_terms:
            mine = [element.id for element in self.elements if element.scene == term.name]
            out.append(
                f"  scene {term.name} (phase {term.scene.phase}, band {term.scene.band}, kind {term.kind}, "
                f"resident={str(term.resident).lower()}): own tiles {term.own_tiles}"
                f" ({' + '.join(f'{name} {tiles}' for name, tiles in term.terms.items()) or 'none: shared'}),"
                f" audited as {term.audited_as}"
                + (", shares the variant's glyph atlas" if term.shares_atlas else "")
                + f": {' '.join(mine) or 'no element declared at this phase'}"
            )
        phases = sorted({scene.phase for scene in variant.scenes})
        resident_names = ", ".join(term.name for term in self.scene_terms if term.resident) or "none"
        projection_names = ", ".join(term.name for term in self.scene_terms if not term.resident) or "none"
        out.append(
            f"  residency: {variant.resident_scenes} scene(s) declared resident ({resident_names}) by their "
            f"`resident` flags, hardware cap {self.spec.resident_scene_max} (one of four layers belongs to the "
            f"chrome); the declared scene set also projects {projection_names}, and the pool audit prices both "
            "(resident + projection). The scenes this spec registers span phases "
            f"{', '.join(phases)} — {len(variant.scenes)} scenes, and §5.1's four residency options differ by "
            "two orders of magnitude so the *option* is what a report names"
        )
        for note in self.notes:
            out.append(f"  note: {note}")
        return out


def derive_variant(spec: LayoutSpec, variant: VariantSpec) -> VariantFacts:
    return VariantFacts(spec, variant)


def select_variant(config_variant: str, spec: LayoutSpec) -> VariantSpec:
    """§5.0: the config names a variant; it never produces geometry."""
    return spec.variant(config_variant)


def product_variants(spec: LayoutSpec) -> list[VariantSpec]:
    """§5.0's `product` field: the variants that may be shipped at all."""
    return [variant for variant in spec.variants if variant.product]


def layout_for(config_variant: str,
               spec_path: Path = DEFAULT_LAYOUT_SPEC,
               chrome_skin: str = "") -> tuple[LayoutSpec, VariantSpec, VariantFacts]:
    """The spec, the variant this album selects, and everything it derives.

    This is the bake's first act, before a single sample is packed. §6's
    reciprocal is computed against the selected variant's declared cell count, so
    a layout resolved *after* the packing is a manifest whose numbers describe a
    different grid than the ROM draws — and §6's whole point is that the bar and
    the clock never disagree.
    """
    spec = LayoutSpec(spec_path)
    # CHROME-ART-1's one warning: a palette value off the 5-bit grid is rounded, never refused.
    for warning in spec.chrome_palette.warnings:
        print(f"warning: {warning}", file=sys.stderr)
    if config_variant:
        variant = spec.variant(config_variant)
    else:
        # `[layout] variant` absent is not "no layout": which variant ships is a
        # field of the spec (§5.0), and if exactly one variant declares itself
        # product-eligible then there is nothing for the config to add. Two or
        # zero is the spec being ambiguous about what a ROM ships, which is a
        # spec error, not a default.
        eligible = product_variants(spec)
        if len(eligible) != 1:
            raise Refusal(
                "spec",
                f"{spec_path}: [layout] variant is absent and this spec declares {len(eligible)} "
                "product-eligible variant(s); §5.0's `product` field says which variants may ship, so "
                "either the spec names exactly one or the config names one",
            )
        variant = eligible[0]
    facts = derive_variant(spec, variant)
    # CHROME-ART-2: the album's `[layout] chrome`, or the variant's first skin.
    facts.skin = chrome_patterns.select(variant.skins, chrome_skin, f"[[variant]] {variant.id}")
    return spec, variant, facts


def read_layout_module(path: Path) -> dict[str, object]:
    """A generated `layout.rs` on disk, read back as facts rather than trusted."""
    return read_layout_module_text(path.read_text(), str(path))


def read_layout_module_text(text: str, where: str) -> dict[str, object]:
    """A generated `layout.rs`, read back as facts rather than trusted.

    The same reason `read_pin_module` exists: the tool checks the file it wrote.
    Only the two numbers that reach the manifest and the ROM's own refusal are
    read — the bar grid and the variant id — because those are the two a stale
    or half-written module could get wrong without anything else noticing.
    """
    facts: dict[str, object] = {}
    for line in text.splitlines():
        line = line.strip()
        if not line.startswith("pub const ") or "=" not in line:
            continue
        name = line[len("pub const ") : line.index(":")].strip()
        value = line.split("=", 1)[1].strip().rstrip(";").strip()
        if value.startswith('"') and value.endswith('"'):
            facts[name] = value[1:-1]
            continue
        try:
            facts[name] = int(value, 0)
        except ValueError:
            continue
    missing = {"BAR_CELLS", "LAYOUT_ID"} - set(facts)
    if missing:
        raise Refusal(
            "audit",
            f"{where}: the generated layout module declares no {sorted(missing)}, so the agreement "
            "check has nothing to compare (§9.0's `bar-cells-disagree` row)",
        )
    return facts


def read_advance_table(text: str, face_id: str, where: str) -> dict[int, int]:
    """A generated `ADVANCES_<FACE>` table, read back as `{codepoint: font units}`.

The generated module carries the face's advance widths so the *Rust* side can measure a
    string instead of counting characters (D9 item 2, §5.5). That table is written from this
    tool's own `hmtx` read, so a leg that compared it with itself would prove nothing: the
    point of reading it back here is that the bytes a Rom links are the bytes this tool
    measured, and a transcription slip between the two is exactly the sort of thing a
    review cannot see in a 700-line generated file.
    """
    ident = "ADVANCES_" + "".join(c if c.isalnum() else "_" for c in face_id).upper()
    marker = f"pub const {ident}:"
    start = text.find(marker)
    if start < 0:
        raise Refusal(
            "audit",
            f"{where}: the generated module declares no {ident}, so a fit verdict on the device "
            "would have to count characters (§5.5, D9 item 2)",
        )
    body_start = text.find("= [", start)
    body_end = text.find("];", body_start)
    if body_start < 0 or body_end < 0:
        raise Refusal("audit", f"{where}: {ident} has no `= [ … ];` body to read")
    table: dict[int, int] = {}
    for point, units in re.findall(r"\(\s*(0x[0-9a-fA-F]+|\d+)\s*,\s*(\d+)\s*\)", text[body_start:body_end]):
        table[int(point, 0)] = int(units)
    if not table:
        raise Refusal("audit", f"{where}: {ident} parsed to no entries")
    return table


def measure_from_table(table: dict[int, int], text: str, raster: int, upem: int,
                       box_px: int) -> tuple[bool, float, str]:
    """The same verdict as `FontMetrics.fits`, computed from a read-back table.

The arithmetic is the *Rust* side's, restated: units summed over mapped characters,
    `units*raster <= box*upem` for the verdict, and unmapped characters named rather than
    silently zero-width. Deliberately not `FontMetrics.fits` with another argument — that
    would be one path twice.
    """
    units = 0
    missing = ""
    for char in text:
        width = table.get(ord(char))
        if width is None:
            missing += char
        else:
            units += width
    return units * raster <= box_px * upem, units * raster / upem, missing


def assert_bar_grid_agrees(declared: int, pack: int, layout: int, context: str) -> None:
    """§9.0's `bar-cells-disagree`, on the bake side.

    Three artifacts have to carry one number: the spec's declared cell count, the
    grid `ALBM1`'s reciprocals were computed for, and the value in the generated
    `layout.rs` the ROM compiles. This is the check that aims at the spec;
    `meta.rs`'s boot-time refusal is kept as well, because it is the only thing
    that catches a stale generated module linked against yesterday's manifest (R11's
    staleness failure, invisible to every host test — §6 rules that both stay).
    """
    if not (declared == pack == layout):
        raise Refusal(
            "bar-cells-disagree",
            f"bar_cells: {context} declares {declared}, the ALBM1 header carries {pack}, the generated "
            f"layout module says {layout}. §6: a ROM would draw a bar out of reciprocals computed for a "
            "different grid — the three must agree, and this is the cheapest guard on the one place where a "
            "layout number reaches a decoder's arithmetic",
        )


def bar_albm1_value(blob: bytes) -> int:
    """The grid the pack's own reciprocals were written against (header word 12)."""
    return _word(blob, 12)


def numbers_block(facts: VariantFacts) -> list[str]:
    """The arithmetic as a sorted `key=value` block — §13's machine-readable form.

    This is what a snapshot holds: numbers, not prose. A reviewer diffing it sees
    exactly which value moved, and the file does not churn because a sentence in
    the report changed. §13's AP-3 rule that a report's "machine-readable form is
    the point" is why this exists alongside the prose report rather than instead
    of it.
    """
    variant = facts.variant
    ceiling = facts.art_ceiling
    rows: list[str] = [
        f"variant={facts.id}",
        f"product={str(facts.product).lower()}",
        f"tile_px={facts.tile_px}",
        f"screen_tiles={facts.spec.screen_tiles[0]}x{facts.spec.screen_tiles[1]}",
        f"map_tiles={facts.spec.map_tiles[0]}x{facts.spec.map_tiles[1]}",
        f"pool_slots={facts.spec.pool_slots}",
        f"bands_bottom_up=" + ",".join(
            f"{band.id}:{band.screen_row}:{band.rows}:{'always' if band.always else 'swappable'}"
            for band in facts.variant.bands
        ),
        f"region_band={facts.region_band.id}",
        f"region_tiles={facts.region[0]}x{facts.region[1]}",
        f"region_px={facts.region[2]}x{facts.region[3]}",
        f"atlas_mode={variant.glyph_atlas}",
        f"image_tiles_declared={variant.image_tiles}",
        f"art_element={facts.art_element.id if facts.art_element else 'none'}",
        f"art_max_side_tiles={max((box.side for box in facts.art_boxes), default=0)}",
        f"art_boxes_derived={len(facts.art_boxes)}",
        f"art_ceiling_tiles={facts.pool_image}",
        f"art_ceiling_px={ceiling.width_px if ceiling else 0}",
        f"art_ceiling_off_centre_px={ceiling.off_centre_x if ceiling else 0},{ceiling.off_centre_y if ceiling else 0}",
        f"bar_element={facts.bar_element.id if facts.bar_element else 'none'}",
        f"bar_cells={variant.bar_cells}",
        f"bar_px={facts.bar_px}",
        f"bar_cell_px={facts.bar_cell_px}",
        f"bar_pattern_tiles={facts.bar_pattern_tiles}",
        f"bar_precision_permyriad={round(1_000_000 / variant.bar_cells) if variant.bar_cells else 0}",
        f"pool_image={facts.pool_image}",
        f"pool_scene_resident={facts.resident_own}",
        f"pool_scene_projection={facts.projection_own}",
        f"pool_scene_audited={facts.audited_own}",
        f"pool_text_distinct={facts.text_distinct}",
        f"pool_text_upper={facts.text_upper}",
        f"pool_chrome_declared={variant.chrome_art_tiles}",
        f"pool_chrome_derived={facts.chrome_derived}",
        f"pool_distinct={facts.pool_distinct}",
        f"pool_upper={facts.pool_upper}",
        f"tile_budget={variant.tile_budget}",
        f"obj_tiles_budget={variant.obj_tiles}",
        f"obj_entries_budget={variant.obj_entries}",
        f"obj_banks_budget={variant.obj_vpal_banks}",
        f"obj_per_line_budget={variant.obj_per_line}",
        f"obj_chrome={variant.obj_chrome_tiles}/{variant.obj_chrome_entries}/{variant.obj_chrome_banks}",
        f"obj_chrome_derived={facts.obj_tiles}/{facts.obj_entries}/{facts.obj_line_max}",
        f"obj_chrome_derived_parts=glyph {facts.obj_glyph_tiles} + icons {facts.obj_icon_tiles} "
        f"+ bar {facts.obj_bar_tiles}",
        f"obj_chrome_bg_bank_ids={facts.obj_bg_bank_ids}",
        f"obj_entry_plan={facts.obj_entry_summary}",
        f"obj_tile_blocks={facts.obj_tile_summary}",
        f"obj_palette_bank={facts.obj_bank_summary}",
        f"obj_focus={variant.obj_focus_tiles}/{variant.obj_focus_entries}/{variant.obj_focus_banks}",
        f"pool_upper_over_budget={'true' if facts.pool_upper > variant.tile_budget else 'false'}",
        f"resident_scenes={variant.resident_scenes}",
        f"resident_scene_max={facts.spec.resident_scene_max}",
        f"scenes_declared={len(variant.scenes)}",
        f"scene_phases={','.join(sorted({scene.phase for scene in variant.scenes}))}",
        f"item_slots={len(facts.item_slots)}",
        f"title_fit_box={'absent' if facts.title_element is None else str(facts.title_element.w)}",
    ]
    if facts.title_element is not None:
        rows.append(f"title_fit_element={facts.title_element.id}")
        rows.append(f"title_fit_max_chars={facts.title_element.max_chars}")
    for face_id, metrics in facts.face_metrics.items():
        rows += [
            f"face_{face_id}_file={metrics.face.file}",
            f"face_{face_id}_raster={metrics.raster}",
            f"face_{face_id}_upem={metrics.upem}",
            f"face_{face_id}_design_px={metrics.design_px}",
            f"face_{face_id}_mapped_codepoints={metrics.mapped_count}",
            f"face_{face_id}_outlined_glyphs={metrics.outlined}",
            f"face_{face_id}_printable={metrics.printable}",
            f"face_{face_id}_off_grid_at_declared_raster={metrics.off_grid}",
            f"face_{face_id}_off_grid_ink_at_declared_raster={metrics.off_grid_outlined}",
            f"face_{face_id}_line_box_px={metrics.line_box_px}",
            f"face_{face_id}_min_row_px={metrics.min_row_px}",
            f"face_{face_id}_tile_rows_per_line={metrics.tile_rows_per_line}",
            f"face_{face_id}_atlas_tiles={metrics.outlined * metrics.tile_rows_per_line}",
            f"face_{face_id}_tallest_ink_permyriad={round(metrics.ink_px * 10_000)}",
            f"face_{face_id}_max_advance_permyriad={round(metrics.max_advance_px * 10_000)}",
            f"face_{face_id}_mean_advance_permyriad={round(metrics.avg_advance_px * 10_000)}",
            f"face_{face_id}_chars_in_240px={metrics.cells_in_240px}",
        ]
    for element in facts.elements:
        rows += [
            f"element_{element.id}_kind={element.kind}",
            f"element_{element.id}_band={element.band.id}",
            f"element_{element.id}_scene={element.scene or 'none'}",
            f"element_{element.id}_tiles={element.wt}x{element.ht}@{element.xt},{element.yt}",
            f"element_{element.id}_px={element.w}x{element.h}@{element.x},{element.y}",
        ]
        if element.kind == "text":
            rows += [
                f"element_{element.id}_face={element.face}",
                f"element_{element.id}_row_px={element.row_px}",
                f"element_{element.id}_text_rows={element.text_rows}",
                f"element_{element.id}_cells_per_row={element.cells_per_row}",
                f"element_{element.id}_text_tile_upper={element.text_rows * element.cells_per_row * element.metrics.tile_rows_per_line}",
                f"element_{element.id}_fit_px={element.w}",
                f"element_{element.id}_max_chars_at_max_advance={element.max_chars}",
            ]
    for scene in variant.scenes:
        rows.append(f"scene_{scene.name}_phase={scene.phase}")
        rows.append(f"scene_{scene.name}_band={scene.band}")
        rows.append(f"scene_{scene.name}_kind={scene.kind}")
        rows.append(f"scene_{scene.name}_resident={str(scene.resident).lower()}")
        # ALBUM-UI.md §3/§6: the interaction half of the schema, printed rather than
        # emitted as constants nothing reads yet — `LIST` is the first consumer, and a
        # generated field with no reader is the dead constant the plan refuses. The
        # report is what makes the declaration auditable in the meantime.
        rows.append(f"scene_{scene.name}_focus={scene.focus}")
        rows.append(f"scene_{scene.name}_enter={scene.enter}")
        rows.append(f"scene_{scene.name}_edge={scene.edge}")
        rows.append(f"scene_{scene.name}_cycle={str(scene.cycle).lower()}")
        if scene.min_visible_rows is not None:
            rows.append(f"scene_{scene.name}_min_visible_rows={scene.min_visible_rows}")
        if scene.min_boxes is not None:
            rows.append(f"scene_{scene.name}_min_boxes={scene.min_boxes}")
        if scene.shares_image:
            rows.append(f"scene_{scene.name}_shares_image={scene.shares_image}")
    for term in facts.scene_terms:
        rows.append(f"scene_{term.name}_own_tiles={term.own_tiles}")
        rows.append(f"scene_{term.name}_audited_as={term.audited_as}")
        rows.append(f"scene_{term.name}_shares_glyph_atlas={str(term.shares_atlas).lower()}")
        for name, tiles in term.terms.items():
            rows.append(f"scene_{term.name}_term_{name}={tiles}")
    for item in facts.item_slots:
        rows.append(f"item_{item.id}_slot={item.slot}@{item.x0},{item.y0}+{item.wt}x{item.ht}")
    return sorted(rows)


def measurement_block() -> list[str]:
    """2b PR-(2): the render probe's raw folds, in the report rather than in prose.

    A coefficient without its measurement is a number somebody chose; the point of
    AP-3b was that the plan's UI figures stopped being arithmetic on AP-0's upload
    leg. Putting the folds here (not only in the probe's README) is what lets a
    reader of *the* machine-readable artifact see which terms are measured, on what
    instrument, and with what spread — and lets a later hardware run disagree with
    them visibly.
    """
    return [
        "schema=album-layout-measurement/1",
        "render_probe_bin=examples/album_probe/src/bin/render_probe.rs",
        f"render_probe_at={MEASURED_RENDER_AT}",
        f"render_l1_bar_cell_live_cycles={MEASURED_BAR_CELL_LIVE}",
        "render_l1_bar_cell_live_spread=min 480 / max 741 over 60 folds",
        f"render_l1_clock_digit_live_cycles={MEASURED_CLOCK_DIGIT_LIVE}",
        "render_l1_clock_digit_live_cells=2 (two tile rows at the 16 px pitch)",
        f"render_l1_unchanged_cell_live_cycles={MEASURED_UNCHANGED_CELL_LIVE}",
        "render_l1_unchanged_live_note=83% of a changed cell: the early-out saves the map write, "
        "not the add/remove reference pair — 'near-free' was the plan's expectation, not the answer",
        f"render_l2_region_600_live_cycles={MEASURED_REGION_600_LIVE}",
        "render_l2_region_600_live_spread=min 536,080 / max 556,701 over 8 windows",
        f"render_l2_per_cell_live_cycles={MEASURED_REGION_PER_CELL_LIVE}",
        f"render_l3_set_priority_live_cycles={MEASURED_SET_PRIORITY_WRITE_LIVE}",
        f"render_l3_switch_live_cycles={MEASURED_SCENE_SWITCH_LIVE}",
        "render_l3_switch_live_spread=set_priority 73 c + show/commit mean 212,102 c, max 280,360 c",
        f"render_l4_refs={MEASURED_POOL_REFS}",
        f"render_l4_distinct={MEASURED_POOL_DISTINCT}",
        f"render_l4_shared={MEASURED_POOL_SHARED}",
        f"render_l4_max_refs={MEASURED_POOL_MAX_REFS}",
        f"render_l4_pool_slots={MEASURED_POOL_SLOTS}",
        "render_l4_note=refs are cell references read from the maps, distinct are live VRAM slots, "
        "and max_refs > 1 is what a shared atlas looks like; a per-cell fallback shows distinct == refs",
    ]


def cycles_block(facts: VariantFacts) -> list[str]:
    """The report's cost estimate, with each term's measurement named.

    2b PR-(2) flipped the terms AP-3b's render bin measured from `arithmetic` to
    `measured`: a changed bar cell, a changed clock digit, and the scene switch. The
    title line and the declared region stay `arithmetic` on a *measured* per-cell
    coefficient, because the bin measured a 600-cell window rather than those
    elements — arithmetic on a measured coefficient is still arithmetic, and the tag
    says which one a term is.
    """
    rows = [
        f"cycles_coefficient_per_tile={CYCLE_PER_TILE_LIVE}",
        f"cycles_coefficient_source={CYCLE_COEFFICIENT_SOURCE}",
        f"cycles_measured_at={MEASURED_RENDER_AT}",
    ]

    def measured(what: str, cycles: int, cells: int, source: str) -> None:
        rows.append(f"cycles_{what}_cycles={cycles}")
        rows.append(f"cycles_{what}_cells={cells}")
        rows.append(f"cycles_{what}_tag=measured")
        rows.append(f"cycles_{what}_source={source}")

    def term(what: str, tiles: int, source: str) -> None:
        rows.append(f"cycles_{what}_tiles={tiles}")
        rows.append(f"cycles_{what}_cycles={tiles * CYCLE_PER_TILE_LIVE}")
        rows.append(f"cycles_{what}_tag=arithmetic")
        rows.append(f"cycles_{what}_source={source}")

    # One changed bar cell: L1 measures one cell, and 1-2 is the declared worst case
    # for a cell that straddles a tile boundary (§10.2's bar row).
    measured("bar_cell", MEASURED_BAR_CELL_LIVE if facts.bar_element is not None else 0,
             1 if facts.bar_element is not None else 0,
             "render probe L1, one changed 8x8 cell, live audio; §10.2's bar row, whose "
             f"declared worst case is 2 tiles for a straddling cell (element "
             f"{facts.bar_element.id if facts.bar_element else 'none'})")
    # One changed clock digit: L1 measures the two tile rows the 16 px line box spans.
    clock = next((element for element in facts.elements if element.kind == "text" and element.id == "clock"), None)
    measured("clock_digit", MEASURED_CLOCK_DIGIT_LIVE if clock is not None else 0,
             2 if clock is not None else 0,
             "render probe L1, the digit's two tile rows, live audio; §10.2's clock row")
    # A title line on a track change: the element's whole box, because the fill cost is
    # the element's cells and not the string's length (§10.2's title row, re-cut at the
    # product pitch). Not measured by L1/L2 at this size, so arithmetic on L2's
    # per-cell coefficient rather than a measured term pretending to be one.
    title_tiles = facts.title_element.wt * facts.title_element.ht if facts.title_element is not None else 0
    term("title_line", title_tiles,
         "§10.2's title row: the declared element's cell count, not a character count, "
         "multiplied by L2's measured per-cell coefficient")
    # A whole scene-region change: the region's visible cells (§10.2's partial-map row,
    # whose 600-cell figure is its rounded version; this is the declared rectangle).
    term("region_repaint", facts.region[0] * facts.region[1],
         "§10.2's partial-map row: the declared region's visible cells multiplied by L2's "
         "measured per-cell coefficient; L2's 600-cell window total is in [measurement render]")
    # The switch: measured, and named as a switch rather than as the priority write.
    measured("scene_switch", MEASURED_SCENE_SWITCH_LIVE, 2,
             "render probe L3, `set_priority` + show + commit with both scenes resident, "
             f"live audio; the priority store itself is {MEASURED_SET_PRIORITY_WRITE_LIVE} c, "
             "so the commit is the price — an event cost paid where the audio is re-primed")
    return rows


def rom_budget(facts: VariantFacts, *, albm1_bytes: int | None, audio_bytes: int | None,
               cart_bytes: int | None, viz_bytes: int = 0) -> dict[str, int | str | None]:
    """§10.1's cart addends, and the two budget verdicts re-homed by 2b PR-(1).

    `over-budget` is `code + ALBM1 + art + viz`, where ALBM1 already carries the packed audio
    region. Art is priced at the image term in 4 bpp tiles (32 B each); viz is the ALVZ1 blob's
    size, 0 for an album without `[viz]`. A standalone report (`--emit-report`) has no album, so
    ALBM1 and the audio term are `None` and the total is **not computed** — the honest answer, and
    the reason the bake is what refuses.
    """
    art_bytes = facts.pool_image * ART_TILE_BYTES
    total = None if albm1_bytes is None else CODE_RESERVE_BYTES + albm1_bytes + art_bytes + viz_bytes
    if total is not None and cart_bytes is not None and total > cart_bytes:
        raise Refusal(
            "over-budget",
            f"[[variant]] {facts.id}: code reserve {CODE_RESERVE_BYTES} B + ALBM1 {albm1_bytes} B "
            f"(audio assets {audio_bytes} B are inside it) + art {art_bytes} B + viz {viz_bytes} B "
            f"= {total} B, over the "
            f"declared cart {cart_bytes} B. §10.1 reserves the code before the encoder sizes the audio, "
            "so a code growth can never silently eat samples; this is the verdict that says the album "
            "does not fit (2b PR-(1) re-homed it from Phase 3, §9.0's register row)",
        )
    return {
        "code_reserve_bytes": CODE_RESERVE_BYTES,
        "albm1_bytes": albm1_bytes,
        "audio_assets_bytes": audio_bytes,
        "art_bytes": art_bytes,
        "art_tile_bytes": ART_TILE_BYTES,
        "viz_bytes": None if albm1_bytes is None else viz_bytes,
        "total_bytes": total,
        "cart_bytes": cart_bytes,
        "verdict": "not computed" if total is None else ("fits" if cart_bytes is None or total <= cart_bytes else "over"),
    }


def budget_block(budget: dict[str, int | str | None] | None) -> list[str]:
    if budget is None:
        return [
            "rom_code_reserve_bytes=not computed",
            "rom_albm1_bytes=not computed",
            "rom_audio_assets_bytes=not computed",
            "rom_art_bytes=not computed",
            "rom_viz_bytes=not computed",
            "rom_total_bytes=not computed",
            "rom_cart_bytes=not computed",
            "rom_verdict=not computed (no album in this invocation; the bake is what refuses over-budget)",
        ]
    return [f"rom_{key}={budget[key]}" for key in (
        "code_reserve_bytes", "albm1_bytes", "audio_assets_bytes", "art_bytes", "art_tile_bytes",
        "viz_bytes", "total_bytes", "cart_bytes", "verdict",
    )]


def report_text(spec: LayoutSpec, facts_list: list[VariantFacts],
                budget: dict[str, int | str | None] | None = None,
                budget_variant: str = "",
                skipped: list[tuple[str, str]] | None = None) -> str:
    """One derivation, two renderings — the prose (`VariantFacts.lines`) and this block.

    2b PR-(1): the artifact this phase has to leave behind is the spec -> `layout.rs` ->
    report pipeline. The report is deliberately the sorted `key=value` form §13 calls the
    machine-readable one, so a reviewer diffs numbers rather than sentences and the file
    does not churn when prose changes. Two runs of the same spec must produce identical
    bytes (`make album-layout-test` holds that), so nothing here can carry a timestamp or
    an absolute path.
    """
    lines = [
        f"schema={REPORT_SCHEMA}",
        f"spec={_relative(spec.path)}",
        "generated_by=album-layout-gen (scripts/album_bake.py)",
        f"hardware_screen_tiles={spec.screen_tiles[0]}x{spec.screen_tiles[1]}",
        f"hardware_map_tiles={spec.map_tiles[0]}x{spec.map_tiles[1]}",
        f"hardware_tile_px={spec.tile_px}",
        f"hardware_pool_slots={spec.pool_slots}",
        f"hardware_resident_scene_max={spec.resident_scene_max}",
        f"layout_code_reserve_bytes={CODE_RESERVE_BYTES}",
        "layout_source=ALBUM-PLAYER.md §10.1 (the code reserve is 512 KiB); §5.1/R14 for the pool terms",
    ]
    lines.append("")
    lines.append("[chrome palette]")
    lines.extend(spec.chrome_palette.report_lines())
    lines.append("")
    lines.append("[chrome patterns]")
    lines.extend(chrome_patterns.report_lines(spec.chrome_patterns, [(v.id, v.skins) for v in spec.variants]))
    if spec.chrome_icons is not None:
        lines.append("")
        lines.append("[chrome icons]")
        lines.extend(spec.chrome_icons.report_lines())
    if spec.chrome_ring is not None:
        lines.append("")
        lines.append("[chrome ring]")
        lines.extend(spec.chrome_ring.report_lines())
    lines.append("")
    lines.append("[measurement render]")
    lines.extend(measurement_block())
    for facts in facts_list:
        lines.append("")
        lines.append(f"[variant {facts.id}]")
        lines.extend(numbers_block(facts))
        lines.extend(cycles_block(facts))
        lines.extend(budget_block(budget if facts.id == budget_variant else None))
    # A variant the generator refused is *named in the report*, not silently absent
    # (§13's AP-3 rule: a green says what it did not look at). No numbers are emitted
    # for it, because there are none to emit.
    for variant_id, refusal in skipped or []:
        lines.append("")
        lines.append(f"[variant {variant_id}]")
        lines.append("derivable=false")
        lines.append(f"refusal={refusal}")
    return "\n".join(lines) + "\n"


def _rs(value: object) -> str:
    return str(value)


#: The Rust spelling of "this element / item owns no OAM entry", matching the generated
#: `layout::OBJ_ENTRY_NONE`. Kept as one string so the emitted sentinel and the emitted
#: constant cannot drift into two different numbers.
OBJ_ENTRY_PLAN_SENTINEL = "u32::MAX"


def layout_rs_text(facts: VariantFacts) -> str:
    """The generated module: a band table with a slot in it, and the derived facts.

    §5.0's conclusion, in Rust: *the thing generated at compile time is a band
    table with a slot in it for a scene*. The const asserts re-check in the
    compiler what the generator checked in Python, because §6's reasoning about
    why both the boot refusal and the bake check stay applies most sharply here —
    a stale generated module linked against yesterday's manifest is invisible to
    every host test, and this module is where a generated number reaches the ROM
    (R11's staleness rule).
    """
    variant, spec = facts.variant, facts.spec
    spec_rel = spec.path.relative_to(REPO) if spec.path.is_relative_to(REPO) else spec.path
    ceiling = facts.art_ceiling
    out: list[str] = []
    add = out.append
    add("//! Generated by `scripts/album_bake.py`: by `make album-bake` for the variant `album.toml`")
    add("//! selects, or by `--emit-layout` for a named one (the variant-B snapshot leg of")
    add("//! `make album-layout-test` uses that, so variant A's arithmetic is pinned without inventing an")
    add("//! A-shaped album). Not tracked, not hand-edited (§5.0, and §2.3's rule about generated items).")
    add(f"//! Source: {spec_rel} [[variant]] {variant.id}, plus the tracked .ttf files that section's")
    add("//! [[face]] rows name. Nothing in this file is transcribed from ALBUM-PLAYER.md: §5.0's band")
    add("//! table, §5.1's line metrics and pool arithmetic, §5.5's fit boxes, §6's bar grid and §7's legal")
    add("//! box list are all derived here from a tracked spec and the fonts' own tables.")
    add("//!")
    add("//! Why every count in it is derived: §11's D9 records what happens when one is not. The text-row")
    add("//! counts below are `element height / declared pitch`, the art ceiling is `min(region, region,")
    add("//! image_tiles)` and not the 240x128 §5.0 originally wrote down, and no fit box anywhere is a")
    add("//! character count. Where a number from the plan is quoted at all, it is labelled as a floor next")
    add("//! to the derived value it is not (`BAR_CELLS_FLOOR` beside `BAR_CELLS`), because the same")
    add("//! conflation is what D9 is about.")
    add("//!")
    add("//! The const asserts re-check, in the compiler, what the generator checked before writing this.")
    add("//! That is deliberate: §6 keeps the boot-time check *and* the bake check because a stale generated")
    add("//! module is invisible to host tests that read only the manifest, and §11's R11 makes the same")
    add("//! point about a green that cannot see a stale generated file.")
    add("")
    add("/// Tile geometry, from `[meta]`: every other number here is in these units (§5.0).")
    add(f"pub const TILE_PX: u32 = {_rs(facts.tile_px)};")
    add(f"pub const SCREEN_COLS: u32 = {_rs(spec.screen_tiles[0])};")
    add(f"pub const SCREEN_ROWS: u32 = {_rs(spec.screen_tiles[1])};")
    add(f"pub const MAP_COLS: u32 = {_rs(spec.map_tiles[0])};")
    add(f"pub const MAP_ROWS: u32 = {_rs(spec.map_tiles[1])};")
    add("/// The regular 4bpp pool. The affine pool is a *different* 510 with a fallback path between the")
    add("/// two, so a sum that would fit 1,024 is not evidence about this one (§5.1).")
    add(f"pub const POOL_SLOTS: u32 = {_rs(spec.pool_slots)};")
    add("/// Mode 0 has four layers and one belongs to the chrome permanently, so this is a hardware fact")
    add("/// rather than a preference (§5.0).")
    add(f"pub const RESIDENT_SCENE_MAX: u32 = {_rs(spec.resident_scene_max)};")
    add("")
    add("/// Which variant this module is, and whether it is the product's (§5.0's `product` field).")
    add("/// Stated for the boot log's attribution, and nothing more: `ALBM1`'s header carries no")
    add("/// variant field, so `meta::parse` never reads these two. What it does compare is the grid")
    add("/// below — `BAR_CELLS` against the manifest's `bar_cells` — and that single comparison is")
    add("/// the whole of the stale-module backstop (§6, §9.0's `bar-cells-disagree` row).")
    add(f'pub const LAYOUT_ID: &str = "{variant.id}";')
    add(f"pub const LAYOUT_PRODUCT: bool = {str(variant.product).lower()};")
    add(f"pub const TILE_BUDGET: u32 = {_rs(variant.tile_budget)};")
    add(f"pub const IMAGE_TILES_MAX: u32 = {_rs(variant.image_tiles)};")
    add(f'pub const GLYPH_ATLAS: &str = "{variant.glyph_atlas}";')
    add(f"pub const RESIDENT_SCENES: u32 = {_rs(variant.resident_scenes)};")
    add("")
    add("/// The declared scene registry (§5.2), in the spec's order — which is also the order")
    add("/// a `Select` cycle walks, so the order is a field and not a comment in a match arm.")
    add("/// `phase` is the phase that builds it: a declared scene with no implementation yet is")
    add("/// still listed, and the app's own table is a *filtered* view of this one (2b PR-(3):")
    add("/// a host leg proves every implemented scene exists here and keeps this relative order).")
    add("///")
    add("/// The interaction fields are emitted from `LIST` on: a scene's `focus` decides whether `Up`")
    add("/// hands it the focus, `enter` is what a cold entry uses, and `edge` is where a step past its")
    add("/// last row goes. They were declared and refused from UI-0, and printed in the report; the")
    add("/// app reads them here rather than repeating the policy in `ui/scene/` (D9: one rule, one copy).")
    add("pub struct SceneDecl {")
    add("    pub id: &'static str,")
    add("    pub kind: &'static str,")
    add("    pub phase: &'static str,")
    add("    pub resident: bool,")
    add("    pub shares_image: &'static str,")
    add("    pub focus: &'static str,")
    add("    pub enter: &'static str,")
    add("    pub edge: &'static str,")
    add("    pub cycle: bool,")
    add("}")
    add(f"pub const SCENES: [SceneDecl; {len(variant.scenes)}] = [")
    for scene in variant.scenes:
        add("    SceneDecl {")
        add(f'        id: "{scene.name}",')
        add(f'        kind: "{scene.kind}",')
        add(f'        phase: "{scene.phase}",')
        add(f"        resident: {str(scene.resident).lower()},")
        add(f'        shares_image: "{scene.shares_image}",')
        add(f'        focus: "{scene.focus}",')
        add(f'        enter: "{scene.enter}",')
        add(f'        edge: "{scene.edge}",')
        add(f"        cycle: {str(scene.cycle).lower()},")
        add("    },")
    add("];")
    add("")
    add("/// The boot screen's index into [`SCENES`] (`BOOT`, ALBUM-UI.md §7.2, U15): the **first")
    add("/// declared scene**, which is what the ROM paints before any press and what `L`/`R` never")
    add("/// reaches. The bake refuses a variant whose first scene is in the ring, whose start screen is")
    add("/// the only scene, or whose start screen claims a focus, so the runtime reads this index and")
    add("/// asserts the `cycle = false` half rather than deciding which scene opens.")
    add(f"pub const SCENE_BOOT: usize = 0;")
    add("")
    add("/// The progress bar's geometry (§6). `BAR_CELLS_FLOOR` is the plan's floor, quoted beside the")
    add("/// variant's derived grid so the two cannot be conflated; D9's point is exactly that conflation.")
    add("/// The declared grid comes from the box of `BAR_ELEMENT` divided into cells of whole pixels, and")
    add("/// `BAR_PATTERN_TILES` counts §6's partial-fill pattern tiles from the reachable fill residues")
    add("/// rather than estimating them.")
    add(f"pub const BAR_CELLS_FLOOR: u32 = {_rs(BAR_CELLS_FLOOR)};")
    add(f"pub const BAR_CELLS: u32 = {_rs(variant.bar_cells)};")
    add(f"pub const BAR_PX: u32 = {_rs(facts.bar_px)};")
    add(f"pub const BAR_CELL_PX: u32 = {_rs(facts.bar_cell_px)};")
    add(f"pub const BAR_PATTERN_TILES: u32 = {_rs(facts.bar_pattern_tiles)};")
    add(f'pub const BAR_ELEMENT: &str = "{facts.bar_element.id if facts.bar_element else ""}";')
    add("")
    add("/// The variant's shared pool terms, at its derived **ceiling** (§5.1, R14). The image term")
    add("/// and the audited sum are album-scoped (2b PR-(4)'s Decision B: the album selects the box),")
    add("/// so they are generated into `assets.rs`; this module stays a function of the spec alone.")
    add(f"pub const POOL_TEXT_DISTINCT: u32 = {_rs(facts.text_distinct)};")
    add(f"pub const POOL_TEXT_UPPER: u32 = {_rs(facts.text_upper)};")
    add(f"pub const POOL_CHROME_DECLARED: u32 = {_rs(variant.chrome_art_tiles)};")
    add(f"pub const POOL_CHROME_DERIVED: u32 = {_rs(facts.chrome_derived)};")
    add("/// The `viz` kind's tiles (§8.1): the meter's segments, once per variant that declares a viz")
    add("/// scene. `viz::TILE_COUNT` is asserted equal to it.")
    add(f"pub const POOL_VIZ: u32 = {_rs(sum(t.terms.get('viz', 0) for t in facts.scene_terms))};")
    add(f"pub const POOL_UPPER: u32 = {_rs(facts.pool_upper)};")
    add("")
    add("/// AP-6's OBJ-side terms (ALBUM-PLAYER.md §5.1, §13): the variant's budget against the")
    add("/// separate 32 KiB OBJ pool, and the focus ring as a resident. The **chrome** term below is")
    add("/// DERIVED from the declared boxes and art (note (5) ruling 4): entries from every element")
    add("/// and item in an always-shown band at the object shape its declared pitch implies, tiles as")
    add("/// the glyph atlas + item drawings + bar patterns, and `OBJ_CHROME_LINE_MAX` as the worst")
    add("/// scanline those objects put there. The `_CEILING` pair is the spec's declared limit, kept")
    add("/// so the gap between what a layout asks for and what the variant is willing to spend is a")
    add("/// number a reviewer can read; the bake refuses a term above it (`obj-term-over-ceiling`), and")
    add("/// these asserts are the same claim a second time, from the side a ROM build would see. The")
    add("/// **OBJ palette bank count is derived too** (ruling 4b, below): `obj_chrome_banks` is a ceiling")
    add("/// on a number the palette's width decides. `OBJ_CHROME_BG_BANK_IDS` is a different thing — the")
    add("/// BG map bank ids the hot cells name, which is a BG fact and not an OBJ need: one generated")
    add("/// table is loaded into more than one of them (CHROME-ART-1).")
    add(f"pub const OBJ_TILES_BUDGET: u32 = {_rs(variant.obj_tiles)};")
    add(f"pub const OBJ_ENTRIES_BUDGET: u32 = {_rs(variant.obj_entries)};")
    add(f"pub const OBJ_BANKS_BUDGET: u32 = {_rs(variant.obj_vpal_banks)};")
    add(f"pub const OBJ_PER_LINE_BUDGET: u32 = {_rs(variant.obj_per_line)};")
    add(f"pub const OBJ_CHROME_TILES: u32 = {_rs(facts.obj_tiles)};")
    add(f"pub const OBJ_CHROME_ENTRIES: u32 = {_rs(facts.obj_entries)};")
    add(f"pub const OBJ_CHROME_LINE_MAX: u32 = {_rs(facts.obj_line_max)};")
    add(f"pub const OBJ_CHROME_BANKS: u32 = {_rs(variant.obj_chrome_banks)};")
    add(f"pub const OBJ_CHROME_BG_BANK_IDS: u32 = {_rs(facts.obj_bg_bank_ids)};")
    add(f"pub const OBJ_CHROME_TILES_CEILING: u32 = {_rs(variant.obj_chrome_tiles)};")
    add(f"pub const OBJ_CHROME_ENTRIES_CEILING: u32 = {_rs(variant.obj_chrome_entries)};")
    add(f"pub const OBJ_GLYPH_TILES: u32 = {_rs(facts.obj_glyph_tiles)};")
    add(f"pub const OBJ_ICON_TILES: u32 = {_rs(facts.obj_icon_tiles)};")
    add(f"pub const OBJ_BAR_TILES: u32 = {_rs(facts.obj_bar_tiles)};")
    add("const _: () = assert!(OBJ_CHROME_TILES <= OBJ_CHROME_TILES_CEILING, \"the derived OBJ chrome tile term exceeds the declared ceiling\");")
    add("const _: () = assert!(OBJ_CHROME_ENTRIES <= OBJ_CHROME_ENTRIES_CEILING, \"the derived OBJ chrome entry term exceeds the declared ceiling\");")
    add("const _: () = assert!(OBJ_CHROME_LINE_MAX <= OBJ_PER_LINE_BUDGET, \"the derived per-line OBJ term exceeds the declared per-line ceiling\");")
    add(f"pub const OBJ_FOCUS_TILES: u32 = {_rs(variant.obj_focus_tiles)};")
    add(f"pub const OBJ_FOCUS_ENTRIES: u32 = {_rs(variant.obj_focus_entries)};")
    add(f"pub const OBJ_FOCUS_BANKS: u32 = {_rs(variant.obj_focus_banks)};")
    add("")
    add("/// The chrome's OBJ **index plan** (§11's note (5), ruling 4b). The terms above say the hot set")
    add("/// fits the pool; these say which OAM entry a given cell owns and which OBJ tile a given glyph")
    add("/// is. They are emitted for the same reason the counts are derived: a renderer that numbers its")
    add("/// own entries is a second copy of the layout, and the last hand-typed OBJ number drifted from")
    add("/// the boxes without any gate noticing.")
    add("///")
    add("/// **Entries.** Each hot element owns a contiguous range, handed out in this file's element order;")
    add("/// an item is one entry, after the elements, in declared item order. A cell addresses its entry as")
    add("/// `start + row * obj_entry_row_stride + column * obj_entry_per_glyph + part`, and the ranges are")
    add("/// disjoint, in order, and sum to `OBJ_CHROME_ENTRIES` — asserted below, so the plan and the count")
    add("/// cannot disagree.")
    add("///")
    add("/// **Tiles.** Three contiguous blocks — the glyph atlas of every face the chrome's own text names,")
    add("/// then the item drawings, then the bar's pattern tiles — copied verbatim from bytes the BG path")
    add("/// already has (`glyphs::GLYPHS_WORDS`, `chrome::TILES`). Because a block is whole, the runtime")
    add("/// mapping from an atlas index to an OBJ index is one add: there is no second index table.")
    add("///")
    add("/// **Palette banks.** The blocks are verbatim copies, so their colour indexes are the chrome's own")
    add("/// role slots (`CHROME_ROLE_*`) — which means the OBJ side does not need a palette of its own, only")
    add("/// a bank whose contents are `CHROME_PALETTE`. `OBJ_BANKS_NEEDED` is that count and it is arithmetic:")
    add("/// a 4bpp object addresses a 16-entry bank, and the chrome declares exactly one palette table, whose")
    add("/// role count the palette rule caps at 16. So one bank is exactly enough for any layout the bake")
    add("/// accepts, and `obj_chrome_banks` is the ceiling that claim is checked against, not a knob.")
    add("///")
    add("/// **Why the top of the pool.** agb's own sprite allocator is a bump allocator over OBJ tile")
    add("/// memory that allocates *upward* from `0x0601_0000`")
    add("/// (`display/object/sprites/sprite_allocator/sprite.rs:17-20`), and the focus ring is the only")
    add("/// asset the app loads through it. A base derived from the app's own term, not from what agb")
    add("/// happened to allocate, keeps the two apart; `OBJ_TILE_BASE >= OBJ_FOCUS_TILES` is that claim as")
    add("/// a compile error, so an app that later loads more sprites through agb meets the assert before it")
    add("/// meets the atlas.")
    add("pub const OBJ_ENTRY_NONE: u32 = u32::MAX;")
    add("/// The first OAM entry the app may write: agb's managed object path keeps the slots the focus")
    add("/// indicator owns, so the plan hands out from here rather than from 0.")
    add(f"pub const OBJ_ENTRY_FIRST: u32 = {facts.obj_entry_first};")
    add("/// One past the last entry the plan hands out: `OBJ_ENTRY_FIRST + OBJ_CHROME_ENTRIES` by the")
    add("/// assert below, and the end of the range any OAM shadow is sized from.")
    add(f"pub const OBJ_ENTRY_LIMIT: u32 = {facts.obj_entry_last};")
    add(f"pub const OBJ_TILE_BASE: u32 = {facts.obj_tile_base};")
    add(f"pub const OBJ_GLYPH_BASE: u32 = {facts.obj_glyph_base};")
    add("/// `(face id, first OBJ tile, tiles)`, one row per face the chrome's text elements name. The")
    add("/// drawing path has one atlas today — `glyphs.rs` names one face — which is why `OBJ_GLYPH_BASE`")
    add("/// is the first row; a second chrome face grows this table, not a rule.")
    add(f"pub const OBJ_GLYPH_BLOCKS: [(&str, u32, u32); {len(facts.obj_glyph_blocks)}] = [")
    for face_id, base, tiles in facts.obj_glyph_blocks:
        add(f'    ("{face_id}", {base}, {tiles}),')
    add("];")
    add(f"pub const OBJ_ICON_BASE: u32 = {facts.obj_icon_base};")
    add(f"pub const OBJ_BAR_BASE: u32 = {facts.obj_bar_base};")
    add("const fn obj_blocks_are_the_term() -> bool {")
    add("    let mut tiles = 0u32;")
    add("    let mut i = 0;")
    add("    while i < OBJ_GLYPH_BLOCKS.len() {")
    add("        if OBJ_GLYPH_BLOCKS[i].0.is_empty() || OBJ_GLYPH_BLOCKS[i].2 == 0 {")
    add("            return false;")
    add("        }")
    add("        if OBJ_GLYPH_BLOCKS[i].1 != OBJ_GLYPH_BASE + tiles {")
    add("            return false;")
    add("        }")
    add("        tiles += OBJ_GLYPH_BLOCKS[i].2;")
    add("        i += 1;")
    add("    }")
    add("    tiles == OBJ_GLYPH_TILES")
    add("        && OBJ_ICON_BASE == OBJ_GLYPH_BASE + OBJ_GLYPH_TILES")
    add("        && OBJ_BAR_BASE == OBJ_ICON_BASE + OBJ_ICON_TILES")
    add("        && OBJ_GLYPH_TILES + OBJ_ICON_TILES + OBJ_BAR_TILES == OBJ_CHROME_TILES")
    add("        && OBJ_TILE_BASE + OBJ_CHROME_TILES <= OBJ_TILES_BUDGET")
    add("        && OBJ_TILE_BASE >= OBJ_FOCUS_TILES")
    add("}")
    add("const _: () = assert!(")
    add("    obj_blocks_are_the_term(),")
    add("    \"the chrome's OBJ tile blocks are not the derived term, do not fit OBJ tile memory, or meet agb's sprite allocator\"")
    add(");")
    add("/// The first OBJ palette bank the chrome's objects own: the top of OBJ palette memory, for the")
    add("/// same reason the tile atlas is at the top of OBJ tile memory. agb's sprite **palette** allocator")
    add("/// takes the first free bank scanning 0..16")
    add("/// (`display/object/sprites/sprite_allocator/palette.rs:81-95`), and the focus indicator's palette")
    add("/// is allocated through it (`include_aseprite!` derives it from the ring's own pixels), so the")
    add("/// ring's bank is a low index — bank 0 today. `OBJ_BANK_BASE >= OBJ_FOCUS_BANKS` is the claim that")
    add("/// the two owners cannot meet, and it is a compile error rather than a reading of what agb")
    add("/// happened to allocate.")
    add(f"pub const OBJ_BANK_BASE: u32 = {facts.obj_bank_base};")
    add("/// Colours in one 4bpp palette bank — the unit the count below is measured in. The chrome's")
    add("/// blocks index the `[chrome_palette]` role table, so the banks it needs are that table's length")
    add("/// in banks; the `const fn` below refuses a plan that says otherwise.")
    add(f"pub const OBJ_PALETTE_ENTRIES: u32 = {OBJ_PALETTE_ENTRIES};")
    add("/// Banks the chrome's objects need: the chrome palette's role count over the 16 entries a 4bpp")
    add("/// bank holds, rounded up. 1 for every palette the bake accepts.")
    add(f"pub const OBJ_BANKS_NEEDED: u32 = {facts.obj_banks_needed};")
    add("const fn obj_banks_are_out_of_the_loaders_reach() -> bool {")
    add("    OBJ_BANKS_NEEDED >= 1")
    add("        && OBJ_BANKS_NEEDED <= OBJ_CHROME_BANKS")
    add("        && OBJ_BANK_BASE + OBJ_CHROME_BANKS <= OBJ_BANKS_BUDGET")
    add("        && OBJ_BANK_BASE >= OBJ_FOCUS_BANKS")
    add("        && OBJ_BANKS_NEEDED * OBJ_PALETTE_ENTRIES >= CHROME_PALETTE_ROLES.len() as u32")
    add("}")
    add("const _: () = assert!(")
    add("    obj_banks_are_out_of_the_loaders_reach(),")
    add("    \"the chrome's OBJ palette bank is not placed above agb's palette allocator, or the chrome palette does not fit the banks this variant declares\"")
    add(");")
    add("")
    add("/// One band of §5.0's band table. `rows` is tile rows: the spec's unit, because agb allocates")
    add("/// tiles and §5.0's first correction to its own table is that a text-row count and a tile-row")
    add("/// count are different numbers. No text-row count is stored anywhere here, for the same reason.")
    add("pub struct Band {")
    add("    pub id: &'static str,")
    add("    /// First screen row of this band from the top. The bands are generated bottom-up because")
    add("    /// that is how §5.0's figure is drawn: region, then title band, then chrome at the bottom.")
    add("    pub screen_row: u32,")
    add("    pub rows: u32,")
    add("    pub px_y: u32,")
    add("    pub px_h: u32,")
    add("    pub always: bool,")
    add("}")
    add(f"pub const BANDS: [Band; {len(variant.bands)}] = [")
    for band in variant.bands:
        add("    Band {")
        add(f'        id: "{band.id}",')
        add(f"        screen_row: {band.screen_row},")
        add(f"        rows: {band.rows},")
        add(f"        px_y: {band.screen_row * facts.tile_px},")
        add(f"        px_h: {band.rows * facts.tile_px},")
        add(f"        always: {str(band.always).lower()},")
        add("    },")
    add("];")
    add("/// Bands tile the screen exactly. §5.0's first refusal (`bands-not-tiling`) is about this sum.")
    add("pub const fn band_rows_total() -> u32 {")
    add("    let mut total = 0;")
    add("    let mut i = 0;")
    add("    while i < BANDS.len() {")
    add("        total += BANDS[i].rows;")
    add("        i += 1;")
    add("    }")
    add("    total")
    add("}")
    add("")
    add("/// The scene region: the one rectangle a scene is given, and nothing else (§5.0). The scene")
    add("/// registry's `draw(region)` boundary *is* the enforcement, which is why the region is a generated")
    add("/// constant rather than something a scene asks the screen for.")
    add("pub struct Region {")
    add("    pub band: &'static str,")
    add("    pub cols: u32,")
    add("    pub rows: u32,")
    add("    pub px_w: u32,")
    add("    pub px_h: u32,")
    add("}")
    add("pub const REGION: Region = Region {")
    add(f'    band: "{facts.region_band.id}",')
    add(f"    cols: {facts.region[0]},")
    add(f"    rows: {facts.region[1]},")
    add(f"    px_w: {facts.region[2]},")
    add(f"    px_h: {facts.region[3]},")
    add("};")
    add("pub const fn region_is_inside_screen() -> bool {")
    add("    REGION.cols <= SCREEN_COLS && REGION.rows <= SCREEN_ROWS")
    add("        && REGION.px_w == REGION.cols * TILE_PX")
    add("        && REGION.px_h == REGION.rows * TILE_PX")
    add("}")
    add("")
    add("/// A declared face and what its own tables say at its declared raster (§5.1, §5.5). The line box")
    add("/// is the number §5.0's title-band floor rests on and §5.1's pool arithmetic is built on, read out")
    add("/// of the .ttf rather than copied from the plan — which is why §9.0's `pitch-not-tileable` row can")
    add("/// cite the declared face's metrics instead of a range of allowed numbers.")
    add("pub struct Face {")
    add("    pub id: &'static str,")
    add("    pub file: &'static str,")
    add("    pub raster: u32,")
    add("    /// The smallest pixel size at which this file is entirely on the pixel grid, derived from the")
    add("    /// gcd of its own coordinates. §5.5's rule is that a declared raster must be this or a whole")
    add("    /// multiple of it; the counts below are what make that a measurement rather than a formula.")
    add("    pub design_px: u32,")
    add("    pub upem: u32,")
    add("    pub outlined_glyphs: u32,")
    add("    pub mapped_codepoints: u32,")
    add("    pub line_box_px: u32,")
    add("    pub min_row_px: u32,")
    add("    pub tile_rows_per_line: u32,")
    add("    /// The distinct bound's text term for this face: every outlined glyph times the tile rows its")
    add("    /// line box spans (§5.1's `distinct cap` column, from the cut that actually exists).")
    add("    pub atlas_tiles: u32,")
    add("    /// Advances in ten-thousandths of a pixel, so a fit verdict on the device stays integer")
    add("    /// arithmetic. The mean is what §5.1's `chars in a line` column is computed from; the maximum")
    add("    /// is what a conservative span is computed from. Neither is what the fit verdict itself uses:")
    add("    /// that measures the string, in pixels, against a box (§5.5).")
    add("    pub max_advance_permyriad: u32,")
    add("    pub mean_advance_permyriad: u32,")
    add("    /// Every mapped code point's advance width, in this face's own font units, as")
    add("    /// `(codepoint, units)` sorted by codepoint. This is the table §5.5's fit verdict")
    add("    /// measures a string with: a verdict computed from a mean or a maximum advance is")
    add("    /// a bound, not a measurement, and D9 item 2 is about the difference. Read from the")
    add("    /// same .ttf `hmtx` table the bake read, so the two cannot drift.")
    add("    pub advances: &'static [(u32, u16)],")
    add("}")
    # One table per face, named from the face id so the module is readable and a
    # duplicate id is a compile error rather than a silent last-wins.
    for face_id, metrics in facts.face_metrics.items():
        ident = "ADVANCES_" + "".join(c if c.isalnum() else "_" for c in face_id).upper()
        units = sorted(metrics.advance_units.items(), key=lambda kv: ord(kv[0]))
        add(f"/// `{face_id}`'s advances, from `{metrics.face.file}`'s `hmtx` and `head.unitsPerEm` {metrics.upem}.")
        add(f"pub const {ident}: [(u32, u16); {len(units)}] = [")
        row: list[str] = []
        for char, value in units:
            row.append(f"(0x{ord(char):02x}, {value}),")
            if len(row) == 8:
                add("    " + " ".join(row))
                row = []
        if row:
            add("    " + " ".join(row))
        add("];")
        add("")
    add(f"pub const FACES: [Face; {len(facts.face_metrics)}] = [")
    for face_id, metrics in facts.face_metrics.items():
        ident = "ADVANCES_" + "".join(c if c.isalnum() else "_" for c in face_id).upper()
        add("    Face {")
        add(f'        id: "{face_id}",')
        add(f'        file: "{metrics.face.file}",')
        add(f"        raster: {metrics.raster},")
        add(f"        design_px: {metrics.design_px},")
        add(f"        upem: {metrics.upem},")
        add(f"        outlined_glyphs: {metrics.outlined},")
        add(f"        mapped_codepoints: {metrics.mapped_count},")
        add(f"        line_box_px: {metrics.line_box_px},")
        add(f"        min_row_px: {metrics.min_row_px},")
        add(f"        tile_rows_per_line: {metrics.tile_rows_per_line},")
        add(f"        atlas_tiles: {metrics.outlined * metrics.tile_rows_per_line},")
        add(f"        max_advance_permyriad: {round(metrics.max_advance_px * 10_000)},")
        add(f"        mean_advance_permyriad: {round(metrics.avg_advance_px * 10_000)},")
        add(f"        advances: &{ident},")
        add("    },")
    add("];")
    add("")
    add("/// §5.5's fit verdict for one string against one declared box, measured rather than counted.")
    add("pub struct Fit {")
    add("    /// The string's width in pixels, for a report line. Truncating: the verdict below is the")
    add("    /// inequality, done before any division.")
    add("    pub width_px: u32,")
    add("    /// Whether the string fits the box it was measured against: `units × raster ≤ box × upem`,")
    add("    /// the same inequality `scripts/album_bake.py`'s `FontMetrics::fits` uses, so the host gate")
    add("    /// and the bake cannot disagree about a verdict.")
    add("    pub inside_box: bool,")
    add("    /// Code points this face has no glyph for. §5.5 keeps this verdict separate from width:")
    add("    /// an unwritten character is not an elision, and a title that renders partly blank is a")
    add("    /// different failure from a title that overflows.")
    add("    pub unwritten: usize,")
    add("}")
    add("")
    add("impl Face {")
    add("    /// The advance width of `ch` in this face's own font units, or `None` when the face has no")
    add("    /// glyph for it. A linear scan over a 95-entry table: this is a measurement path, never the")
    add("    /// paint path, and §6's ban on divides is why the paint path carries a reciprocal instead.")
    add("    pub fn advance_units(&self, ch: char) -> Option<u32> {")
    add("        let code = ch as u32;")
    add("        for &(point, units) in self.advances {")
    add("            if point == code {")
    add("                return Some(units as u32);")
    add("            }")
    add("        }")
    add("        None")
    add("    }")
    add("")
    add("    /// §5.5's fit verdict: measure `text` from this face's own advances and compare it with a")
    add("    /// declared box in pixels. Never a count of characters, and never a float comparison.")
    add("    pub fn measure(&self, text: &str, box_px: u32) -> Fit {")
    add("        let mut units: u32 = 0;")
    add("        let mut unwritten = 0usize;")
    add("        for ch in text.chars() {")
    add("            match self.advance_units(ch) {")
    add("                Some(width) => units += width,")
    add("                None => unwritten += 1,")
    add("            }")
    add("        }")
    add("        Fit {")
    add("            // A divide for the reported width only: the verdict below is the same inequality")
    add("            // without one, and this function is called from the host gates, not from a repaint.")
    add("            width_px: units * self.raster / self.upem,")
    add("            inside_box: units * self.raster <= box_px * self.upem,")
    add("            unwritten,")
    add("        }")
    add("    }")
    add("}")
    add("")
    add("/// One element of the layout: a box owned by a band or by a scene (§5.0's second correction — a")
    add("/// chrome element's geometry belongs to the band, not to a scene). Coordinates are as declared")
    add("/// (tiles, band-local) *and* resolved (pixels, screen-absolute), because the drawing path needs one")
    add("/// and a fit report needs the other.")
    add("pub struct Element {")
    add("    pub id: &'static str,")
    add('    pub kind: &\'static str, // "text" | "art" | "bar" (§5.0\'s element table)')
    add("    pub band: &'static str,")
    add('    pub scene: &\'static str, // "" for a band-owned element: chrome, title band')
    add('    pub face: &\'static str, // "" when the element draws no text')
    add("    pub xt: u32,")
    add("    pub yt: u32,")
    add("    pub wt: u32,")
    add("    pub ht: u32,")
    add("    pub x: u32,")
    add("    pub y: u32,")
    add("    pub w: u32,")
    add("    pub h: u32,")
    add("    /// The declared pitch, and the declared face's own line box: a pitch below the line box is")
    add("    /// `pitch-not-tileable`, and the line box is not a constant this file could have made up.")
    add("    pub row_px: u32,")
    add("    pub line_box_px: u32,")
    add("    /// Derived: `h / row_px`. §11's D9 is why this is a generated consequence rather than a")
    add("    /// number anyone writes down: quoting it turns one screen into three.")
    add("    /// Derived from the declared pitch: `h / row_px`, the cells a row holds at the declared")
    add("    /// face's mean advance, and the conservative span at its maximum advance. The fit verdict")
    add("    /// itself is none of these: it measures the folded string in pixels against `w` (§5.5).")
    add("    pub text_rows: u32,")
    add("    pub cells_per_row: u32,")
    add("    pub max_chars: u32,")
    add("    /// §5.4's allocation: which banks this element may use, from the spec's [[palette] role rows.")
    add("    pub banks: &'static [u8],")
    add("    /// CHROME-OBJ's OAM entry range (§11's note (5), ruling 4b): the entries this element owns in")
    add("    /// the chrome's hot set, and how a cell inside its box addresses one —")
    add("    /// `obj_entry_start + row * obj_entry_row_stride + column * obj_entry_per_glyph + part`.")
    add("    /// `obj_entry_rows` is the element's own row count in the unit the objects are drawn at: glyph")
    add("    /// rows for text (`h / row_px`), cell rows for a bar. `obj_rows_per_glyph` is the declared pitch")
    add("    /// in tile rows (`row_px / TILE_PX`; 1 for a bar cell), which is what sets an object's height:")
    add("    /// `surface::obj_object_height_px` turns a (pitch, part) pair into 16 or 8 exactly the way")
    add("    /// `_obj_term` counted them, so the plan cannot describe a different layout than the count")
    add("    /// does. An element outside an always-shown band, and an art container, owns nothing:")
    add("    /// `obj_entry_start == OBJ_ENTRY_NONE` and the rest zero.")
    add("    pub obj_entry_start: u32,")
    add("    pub obj_entry_rows: u32,")
    add("    pub obj_entry_per_glyph: u32,")
    add("    pub obj_entry_row_stride: u32,")
    add("    pub obj_rows_per_glyph: u32,")
    add("    /// The declared vertical offset of this element's **objects**, in pixels (`dy_px`, ladder step")
    add("    /// (d)): `y` is still the box's cell row, which the `Write` plan addresses, and only the y an")
    add("    /// object is drawn at moves. Non-zero only on an OBJ element, and only inside its band — the")
    add("    /// bake refuses either otherwise (`offset-on-bg-element`, `offset-leaves-band`).")
    add("    pub dy_px: i32,")
    add("}")
    add(f"pub const ELEMENTS: [Element; {len(facts.elements)}] = [")
    for element in facts.elements:
        add("    Element {")
        add(f'        id: "{element.id}",')
        add(f'        kind: "{element.kind}",')
        add(f'        band: "{element.band.id}",')
        add(f'        scene: "{element.scene}",')
        add(f'        face: "{element.face}",')
        for field in ("xt", "yt", "wt", "ht", "x", "y", "w", "h", "row_px"):
            add(f"        {field}: {getattr(element, field)},")
        add(f"        line_box_px: {element.line_box_px},")
        add(f"        text_rows: {element.text_rows},")
        add(f"        cells_per_row: {element.cells_per_row},")
        add(f"        max_chars: {element.max_chars},")
        add(f"        banks: &{element.banks},")
        plan = facts.obj_entry_plan.get(element.id)
        if plan is None:
            add(f"        obj_entry_start: {OBJ_ENTRY_PLAN_SENTINEL},")
            for field in ("obj_entry_rows", "obj_entry_per_glyph", "obj_entry_row_stride", "obj_rows_per_glyph"):
                add(f"        {field}: 0,")
        else:
            add(f"        obj_entry_start: {plan['start']},")
            add(f"        obj_entry_rows: {plan['rows']},")
            add(f"        obj_entry_per_glyph: {plan['per_glyph']},")
            add(f"        obj_entry_row_stride: {plan['row_stride']},")
            add(f"        obj_rows_per_glyph: {plan['rows_per_glyph']},")
        add(f"        dy_px: {element.dy_px},")
        add("    },")
    add("];")
    add("/// Look a generated rectangle up by the name the spec uses. A scene or a renderer asks for a box")
    add("/// by name; nothing here hard-codes an index, which is the difference between a band table with a")
    add("/// slot in it and a layout hard-coded in application source (§5.0).")
    add("pub fn element(id: &str) -> Option<&'static Element> {")
    add("    let mut i = 0;")
    add("    while i < ELEMENTS.len() {")
    add("        if ELEMENTS[i].id == id {")
    add("            return Some(&ELEMENTS[i]);")
    add("        }")
    add("        i += 1;")
    add("    }")
    add("    None")
    add("}")
    add("pub fn band(id: &str) -> Option<&'static Band> {")
    add("    let mut i = 0;")
    add("    while i < BANDS.len() {")
    add("        if BANDS[i].id == id {")
    add("            return Some(&BANDS[i]);")
    add("        }")
    add("        i += 1;")
    add("    }")
    add("    None")
    add("}")
    add("pub fn face(id: &str) -> Option<&'static Face> {")
    add("    let mut i = 0;")
    add("    while i < FACES.len() {")
    add("        if FACES[i].id == id {")
    add("            return Some(&FACES[i]);")
    add("        }")
    add("        i += 1;")
    add("    }")
    add("    None")
    add("}")
    add("/// Integer square root, because the art ceiling is a derived fact and this file re-checks the")
    add("/// derivation rather than trusting it (§7: the validator rejects a declared box it cannot name, so")
    add("/// the list has to be reproducible here, not only in Python).")
    add("const fn isqrt(value: u32) -> u32 {")
    add("    let mut root = 0;")
    add("    while (root + 1) * (root + 1) <= value {")
    add("        root += 1;")
    add("    }")
    add("    root")
    add("}")
    add("const fn element_rows_are_derived() -> bool {")
    add("    let mut i = 0;")
    add("    while i < ELEMENTS.len() {")
    add("        let e = &ELEMENTS[i];")
    add("        if e.x + e.w > SCREEN_COLS * TILE_PX || e.y + e.h > SCREEN_ROWS * TILE_PX {")
    add("            return false;")
    add("        }")
    add("        if e.row_px % TILE_PX != 0 || (e.row_px != 0 && e.row_px < e.line_box_px) {")
    add("            return false;")
    add("        }")
    add("        if e.row_px != 0 && e.text_rows * e.row_px > e.h {")
    add("            return false;")
    add("        }")
    add("        i += 1;")
    add("    }")
    add("    true")
    add("}")
    add("")
    if facts.art_element is not None:
        art = facts.art_element
        max_side = max(box.side for box in facts.art_boxes)
        add("/// §7's legal box list, as a derived rule rather than a list of transcribed numbers: every")
        add("/// square this variant can actually draw. §9.0's `art-box-not-derived` row is 2b's refusal, on")
        add("/// a value `[art] box` will carry; 2a owns this list and the validator, so what follows is the")
        add("/// function that refusal calls, plus its ceiling and the centring offsets §7 says a fit report")
        add("/// has to print in real pixels (which is also why §5.0's 120x120 in a 136 px region is a")
        add("/// 4 px off-centre rather than a mismatch, and why `Q7`'s art-box question is a decision 2b")
        add("/// makes against this list rather than a number this file fixes).")
        add("pub struct ArtBox {")
        add("    pub side_tiles: u32,")
        add("    pub tiles: u32,")
        add("    pub px: u32,")
        add("    pub offset_x_px: u32,")
        add("    pub offset_y_px: u32,")
        add("    pub off_centre_x_px: u32,")
        add("    pub off_centre_y_px: u32,")
        add("}")
        add(f"pub const ART_ELEMENT: &str = \"{art.id}\";")
        add(f"pub const ART_ELEMENT_INDEX: usize = {facts.elements.index(art)};")
        add(f"pub const ART_MAX_SIDE: u32 = {max_side};")
        add(f"pub const ART_CEILING: ArtBox = ArtBox {{")
        add(f"    side_tiles: {ceiling.side},")
        add(f"    tiles: {ceiling.tiles},")
        add(f"    px: {ceiling.width_px},")
        add(f"    offset_x_px: {ceiling.x_off},")
        add(f"    offset_y_px: {ceiling.y_off},")
        add(f"    off_centre_x_px: {ceiling.off_centre_x},")
        add(f"    off_centre_y_px: {ceiling.off_centre_y},")
        add("};")
        add("pub const fn art_box_is_legal(side_tiles: u32) -> bool {")
        add("    side_tiles >= 1 && side_tiles <= ART_MAX_SIDE")
        add("}")
        add("/// Where a box of that side is centred inside the element's own tile box, and how far off")
        add("/// centre it ends up: in pixels, because §5.0's note that no square is perfectly")
        add("/// tile-centred in a 17-row region is only actionable in pixels.")
        add("pub const fn art_offset_x_px(side_tiles: u32) -> u32 {")
        add("    if side_tiles > ELEMENTS[ART_ELEMENT_INDEX].wt {")
        add("        0")
        add("    } else {")
        add("        ((ELEMENTS[ART_ELEMENT_INDEX].wt - side_tiles) / 2) * TILE_PX")
        add("    }")
        add("}")
        add("pub const fn art_off_centre_x_px(side_tiles: u32) -> u32 {")
        add("    if side_tiles > ELEMENTS[ART_ELEMENT_INDEX].wt {")
        add("        0")
        add("    } else {")
        add("        ((ELEMENTS[ART_ELEMENT_INDEX].wt - side_tiles) % 2) * (TILE_PX / 2)")
        add("    }")
        add("}")
        add("const fn art_ceiling_is_derived() -> bool {")
        add("    let e = &ELEMENTS[ART_ELEMENT_INDEX];")
        add("    let room = if e.wt < e.ht { e.wt } else { e.ht };")
        add("    let budget = isqrt(IMAGE_TILES_MAX);")
        add("    let limit = if room < budget { room } else { budget };")
        add("    ART_MAX_SIDE == limit && ART_CEILING.tiles == limit * limit")
        add("        && ART_CEILING.px <= REGION.px_w && ART_CEILING.px <= REGION.px_h")
        add("        && ART_CEILING.tiles <= IMAGE_TILES_MAX")
        add("}")
    else:
        add("/// No element of this variant draws scene art, so §7's box list is empty and")
        add("/// `art-box-not-derived` has nothing to validate against yet. Said rather than assumed.")
        add("pub const ART_MAX_SIDE: u32 = 0;")
        add("pub const fn art_box_is_legal(_side_tiles: u32) -> bool {")
        add("    false")
        add("}")
    add("")
    add("/// The chrome's focusable items (ALBUM-UI.md §1.2, §4.1): declared, not assumed by the art,")
    add("/// each one box the size of its drawing (one object), so the authored keyart is made against them. The `id` is an *action*,")
    add("/// never a button; `activate` is the verb the item performs (§6's closed vocabulary).")
    add("pub struct ItemSlot {")
    add("    pub id: &'static str,")
    add("    pub band: &'static str,")
    add("    pub element: &'static str,")
    add("    pub activate: &'static str,")
    add("    pub xt: u32,")
    add("    pub yt: u32,")
    add("    pub px_x: u32,")
    add("    pub px_y: u32,")
    add("    /// The item's box in tiles: the size of its drawing (CHROME-ART-3, `item-box-not-drawing`).")
    add("    pub wt: u32,")
    add("    pub ht: u32,")
    add("    /// CHROME-OBJ's index plan (§11's note (5), ruling 4b): the OAM entry this item's drawing")
    add("    /// owns. Items take their entries after the elements, in this file's item order — the order")
    add("    /// the item ring walks. The item's *tile* is not planned here: the icon block is a verbatim")
    add("    /// copy of `chrome::TILES`'s icon run, so `chrome::icon_for_slot` stays the one authority on")
    add("    /// which drawing an item gets, and `surface::obj_tile_for_icon` only moves it into OBJ memory.")
    add("    pub obj_entry: u32,")
    add("}")
    add(f"pub const ITEM_SLOTS: [ItemSlot; {len(facts.item_slots)}] = [")
    for item in facts.item_slots:
        band = facts.bands[item.band]
        add("    ItemSlot {")
        add(f'        id: "{item.id}",')
        add(f'        band: "{item.band}",')
        add(f'        element: "{item.slot}",')
        add(f'        activate: "{item.activate}",')
        add(f"        xt: {item.x0},")
        add(f"        yt: {item.y0},")
        add(f"        px_x: {item.x0 * facts.tile_px},")
        add(f"        px_y: {(band.screen_row + item.y0) * facts.tile_px},")
        add(f"        wt: {item.wt},")
        add(f"        ht: {item.ht},")
        plan = facts.obj_item_plan.get(item.id)
        add(f"        obj_entry: {plan['entry'] if plan else OBJ_ENTRY_PLAN_SENTINEL},")
        add("    },")
    add("];")
    add("const fn item_slots_are_inside_screen() -> bool {")
    add("    let mut i = 0;")
    add("    while i < ITEM_SLOTS.len() {")
    add("        let c = &ITEM_SLOTS[i];")
    add("        if (c.xt + c.wt) * TILE_PX > SCREEN_COLS * TILE_PX {")
    add("            return false;")
    add("        }")
    add("        if c.px_y + c.ht * TILE_PX > SCREEN_ROWS * TILE_PX {")
    add("            return false;")
    add("        }")
    add("        i += 1;")
    add("    }")
    add("    true")
    add("}")
    add("")
    add("// The self-checks. Each one is something the generator already refused to derive past; keeping it")
    add("// here costs nothing when the module is fresh and catches the one case no host test can see: this")
    add("// file, unchanged, linked against a manifest baked from a different spec (§6's reasoning about why")
    add("// the boot-time bar check *and* the bake-time check both stay; §11's R11 about staleness).")
    add("const _: () = assert!(band_rows_total() == SCREEN_ROWS, \"bands do not tile the screen\");")
    add("const _: () = assert!(region_is_inside_screen(), \"the region is not inside the screen\");")
    add("const _: () = assert!(element_rows_are_derived(), \"a pitch is not tileable or a box is off-screen\");")
    add("const _: () = assert!(item_slots_are_inside_screen(), \"an item cell is off-screen\");")
    add("/// The OAM entry plan and the entry count are the same derivation (§11's note (5), ruling 4b):")
    add("/// every range is handed out in element order with no gap and no overlap, an element's span is its")
    add("/// own box at the object shape its declared pitch implies, the items follow contiguously in this")
    add("/// file's item order, and the whole comes to `OBJ_CHROME_ENTRIES` — the number the ceiling is")
    add("/// checked against. A plan that disagrees with the count is a build error, not a run.")
    add("const fn obj_entry_ranges_are_the_hot_set() -> bool {")
    add("    let mut cursor = OBJ_ENTRY_FIRST;")
    add("    let mut i = 0;")
    add("    while i < ELEMENTS.len() {")
    add("        let e = &ELEMENTS[i];")
    add("        if e.obj_entry_start == OBJ_ENTRY_NONE {")
    add("            if e.obj_entry_rows != 0")
    add("                || e.obj_entry_per_glyph != 0")
    add("                || e.obj_entry_row_stride != 0")
    add("                || e.obj_rows_per_glyph != 0")
    add("            {")
    add("                return false;")
    add("            }")
    add("        } else {")
    add("            if e.obj_entry_start != cursor {")
    add("                return false;")
    add("            }")
    add("            if e.obj_entry_per_glyph == 0")
    add("                || e.obj_entry_row_stride != e.wt * e.obj_entry_per_glyph")
    add("            {")
    add("                return false;")
    add("            }")
    add("            // The shape rule, from `_obj_term`: a glyph row `obj_rows_per_glyph` tile rows tall is")
    add("            // ⌈rows/2⌉ objects, each 16 px tall except a last one of 8. Pinning the pitch to the")
    add("            // declared `row_px`, and `per_glyph` to the pitch, is what keeps the entry plan and the")
    add("            // per-line cover in one layout rather than two that happen to total the same.")
    add("            if e.row_px > 0 && e.obj_rows_per_glyph * TILE_PX != e.row_px {")
    add("                return false;")
    add("            }")
    add("            if e.row_px == 0 && e.obj_rows_per_glyph != 1 {")
    add("                return false;")
    add("            }")
    add("            if e.obj_entry_per_glyph * 2 < e.obj_rows_per_glyph")
    add("                || (e.obj_entry_per_glyph - 1) * 2 >= e.obj_rows_per_glyph")
    add("            {")
    add("                return false;")
    add("            }")
    add("            // Rows are the box at the pitch: `h / row_px` where there is one, the tile rows of a")
    add("            // bar's own box where there is not (`row_px == 0` is \"draws no text\").")
    add("            if e.row_px > 0 && e.obj_entry_rows * e.row_px != e.h {")
    add("                return false;")
    add("            }")
    add("            if e.row_px == 0 && e.obj_entry_rows != e.ht {")
    add("                return false;")
    add("            }")
    add("            cursor += e.obj_entry_rows * e.obj_entry_row_stride;")
    add("        }")
    add("        i += 1;")
    add("    }")
    add("    let mut j = 0;")
    add("    while j < ITEM_SLOTS.len() {")
    add("        if ITEM_SLOTS[j].obj_entry != cursor + j as u32 {")
    add("            return false;")
    add("        }")
    add("        j += 1;")
    add("    }")
    add("    cursor + ITEM_SLOTS.len() as u32 == OBJ_CHROME_ENTRIES + OBJ_ENTRY_FIRST")
    add("        && OBJ_ENTRY_FIRST + OBJ_CHROME_ENTRIES <= OBJ_ENTRIES_BUDGET")
    add("}")
    add("const _: () = assert!(")
    add("    obj_entry_ranges_are_the_hot_set(),")
    add("    \"the OAM entry plan is not the derived entry term: ranges overlap, gap, or describe a box at another shape\"")
    add(");")
    add("const _: () = assert!(TILE_BUDGET <= POOL_SLOTS, \"a declared budget exceeds the pool agb has\");")
    add("const _: () = assert!(RESIDENT_SCENES <= RESIDENT_SCENE_MAX, \"more scenes than the hardware has\");")
    add("const _: () = assert!(")
    add("    BAR_CELLS == 0")
    add("        || (BAR_CELLS >= BAR_CELLS_FLOOR")
    add("            && BAR_PX == BAR_CELLS * BAR_CELL_PX")
    add("            && BAR_PX % BAR_CELLS == 0),")
    add("    \"the declared bar grid is below §6's floor, or its cells are not whole pixels\"")
    add(");")
    if facts.art_element is not None:
        add("const _: () = assert!(art_ceiling_is_derived(), \"the art ceiling is not the derived value\");")
    add("")
    add("/// §5.4's allocation as the spec declares it, for anything that draws: a bank this names is in")
    add("/// one role only. 2b's palette refusals (`palette-bank-out-of-allocation`, `palette-role-collision`,")
    add("/// `palette-role-unavailable`) read real images and belong to that phase; this is the part 2a can")
    add("/// state without an image, and it is generated rather than re-typed so the two cannot drift.")
    add("pub struct PaletteRole {")
    add("    pub role: &'static str,")
    add("    pub banks: &'static [u8],")
    add("}")
    add(f"pub const PALETTE: [PaletteRole; {len(variant.palettes)}] = [")
    for palette in variant.palettes:
        add("    PaletteRole {")
        add(f'        role: "{palette.role}",')
        add(f"        banks: &{palette.banks},")
        add("    },")
    add("];")
    add("pub const fn palette_banks_total() -> usize {")
    add("    let mut total = 0;")
    add("    let mut i = 0;")
    add("    while i < PALETTE.len() {")
    add("        total += PALETTE[i].banks.len();")
    add("        i += 1;")
    add("    }")
    add("    total")
    add("}")
    add("const _: () = assert!(palette_banks_total() <= 16, \"§5.4's allocation exceeds 16 banks\");")
    out.extend(spec.chrome_palette.rust_lines())
    if facts.skin is not None:
        out.extend(chrome_patterns.rust_lines(spec.chrome_patterns, variant.skins, facts.skin))
    if spec.chrome_icons is not None:
        out.extend(spec.chrome_icons.rust_lines())
    if spec.chrome_ring is not None:
        out.extend(spec.chrome_ring.rust_lines())
    add("")
    return "\n".join(out) + "\n"


# --- the register's legs: `--layout-self-test` --------------------------------

#: A tracked face this repo already has, for the fixtures: an untracked or absent
#: file would fire `face-not-resolvable` for every leg and prove nothing.
FIXTURE_FACE_FILE = "assets/fonts/fusion-pixel-8px-proportional-latin-ascii.ttf"

#: The product's palette table, for every fixture spec: `[chrome_palette]` is required, and the
#: tracked source is the one real palette the legs below have to read.
FIXTURE_CHROME_PALETTE = """
[chrome_palette]
source = "assets/palettes/chrome.aseprite"
roles = ["transparent", "ink", "ink_dim", "accent", "chrome_dark", "chrome_mid", "chrome_light", "bar_track"]
contrast_ink = "ink"
contrast_surfaces = ["chrome_dark", "chrome_mid", "chrome_light", "bar_track"]
contrast_floor = 4.5

[[chrome_pattern]]
id = "solid_light"
builtin = "solid"
roles = ["chrome_light"]

[[chrome_pattern]]
id = "checker_mid"
builtin = "checker"
roles = ["chrome_mid", "chrome_dark"]

[[chrome_pattern]]
id = "sparse_light"
builtin = "sparse"
roles = ["chrome_light", "chrome_dark"]

[[chrome_pattern]]
id = "rounded"
source = "assets/sprites/rounded-tile.aseprite"
roles = ["chrome_dark", "chrome_dark", "chrome_mid", "chrome_light"]

[[chrome_icon]]
id = "play"
source = "assets/sprites/play-icon.aseprite"
roles = ["ink"]

[[chrome_icon]]
id = "pause"
source = "assets/sprites/pause-icon.aseprite"
roles = ["ink"]

[[chrome_icon]]
id = "prev"
source = "assets/sprites/prev-icon.aseprite"
roles = ["ink"]

[[chrome_icon]]
id = "next"
source = "assets/sprites/next-icon.aseprite"
roles = ["ink"]

[chrome_ring]
source = "assets/sprites/focus-ring.aseprite"
roles = ["chrome_dark", "ink_dim", "accent"]
stroke = "accent"
over = ["chrome_dark", "chrome_mid", "chrome_light"]
"""

#: Fixture variant F's skins (CHROME-ART-2): a line of its own so a leg can remove it whole.
FIXTURE_SKINS_LINE = (
    'chrome = {skin=[{id="dither", chrome="checker_mid", title="sparse_light", scene="solid_light"}, '
    '{id="tile", chrome="checker_mid", title="rounded", scene="solid_light"}]}\n'
)

FIXTURE_BASE = """
[meta]
screen_tiles = [30, 20]
map_tiles = [32, 32]
tile_px = 8
pool_slots = 512
resident_scene_max = 3
""" + FIXTURE_CHROME_PALETTE + """
[[face]]
id = "fixture"
file = "assets/fonts/fusion-pixel-8px-proportional-latin-ascii.ttf"
raster = 8
product_face = true
licence = ["assets/fonts/fusion-pixel-OFL.txt", "assets/fonts/fusion-pixel-LICENSES"]

[[variant]]
id = "F"
product = true
tile_budget = 512
image_tiles = 196
bar_cells = 20
chrome_art_tiles = 4
focus_art_tiles = 0
glyph_atlas = "static"
obj_tiles = 1024
obj_entries = 128
obj_vpal_banks = 16
obj_per_line = 64
obj_chrome_tiles = 218
obj_chrome_entries = 56
obj_chrome_banks = 1
obj_focus_tiles = 4
obj_focus_entries = 1
obj_focus_banks = 1
band = [{id="chrome", rows=2, always=true}, {id="title", rows=2, always=true}, {id="scene", rows=16, always=false}]
palette = [{role="text", banks=[0]}, {role="chrome", banks=[1]}, {role="art", banks=[3]}, {role="viz", banks=[4]}, {role="game", banks=[5]}]
""" + FIXTURE_SKINS_LINE + """scene = [{name="boot", phase="2b", band="scene", kind="composite", resident=false, focus="none", cycle=false}, {name="art", phase="2b", band="scene", kind="art", resident=true, min_boxes=1, focus="none"}, {name="list", phase="2b", band="scene", kind="text", resident=true, min_visible_rows=4, focus="items", enter="now_playing", edge="exit_to_chrome"}, {name="title_card", phase="2b", band="scene", kind="composite", resident=false, shares_image="art", focus="none"}]
element = [
  {id="clock", kind="text", band="chrome", x0=0, y0=0, x1=11, y1=1, face="fixture", row_px=16, banks=[0]},
  {id="keyart", kind="art", band="chrome", x0=20, y0=0, x1=29, y1=1, banks=[1]},
  {id="title_text", kind="text", band="title", x0=0, y0=0, x1=19, y1=1, face="fixture", row_px=16, banks=[0]},
  {id="bar", kind="bar", band="title", x0=20, y0=1, x1=29, y1=1},
  {id="art", kind="art", band="scene", scene="art", x0=0, y0=0, x1=29, y1=15, banks=[3]},
  {id="list", kind="text", band="scene", scene="list", x0=0, y0=0, x1=29, y1=15, face="fixture", row_px=16, banks=[0]},
  {id="card_art", kind="art", band="scene", scene="title_card", x0=0, y0=0, x1=9, y1=9, banks=[3]},
]
item = [
  {id="previous", band="chrome", slot="keyart", x0=21, y0=0, x1=22, y1=1, activate="track_prev"},
  {id="play_pause", band="chrome", slot="keyart", x0=24, y0=0, x1=25, y1=1, activate="transport_toggle"},
  {id="next", band="chrome", slot="keyart", x0=27, y0=0, x1=28, y1=1, activate="track_next"},
]
""".strip()

#: Each leg is (register id, how it is exercised, mutations). The point of
#: generating a spec per leg is §9.0's requirement that the tool's own error
#: paths be *asserted*: every leg names its refusal id, and the run says out loud
#: which of them it watched fire.
FIXTURE_LEGS = (
    ("bands-not-tiling", "a band's rows no longer tile the screen", ("rows=16, always=false", "rows=15, always=false")),
    ("bands-not-tiling", "an element box reaches past its region", ('x1=29, y1=15, face="fixture"', 'x1=30, y1=15, face="fixture"')),
    ("pitch-not-tileable", "a pitch that is not a whole number of tile rows", ('x1=29, y1=15, face="fixture", row_px=16', 'x1=29, y1=15, face="fixture", row_px=12')),
    ("pitch-not-tileable", "a pitch a whole number of rows but below the face's line box", ('x1=29, y1=15, face="fixture", row_px=16', 'x1=29, y1=15, face="fixture", row_px=8')),
    ("pitch-not-tileable", "a declared raster that is not a multiple of the file's design size", ("raster = 8", "raster = 4")),
    ("face-not-resolvable", "a declared face file that does not exist", ("fusion-pixel-8px-proportional-latin-ascii", "no-such-face-at-all")),
    ("face-not-resolvable", "a declared face that is present but not tracked in git", ("fusion-pixel-8px-proportional-latin-ascii", "layout-self-test-untracked")),
    ("face-not-resolvable", "a licence row that is absent", ('licence = ["assets/fonts/fusion-pixel-OFL.txt", "assets/fonts/fusion-pixel-LICENSES"]', 'licence = ["assets/fonts/not-a-licence.txt"]')),
    ("image-tiles-over-budget", "the distinct pool sum over the declared budget", ("tile_budget = 512", "tile_budget = 300")),
    ("image-tiles-over-budget", "the upper pool sum over budget for a per-cell atlas", ('glyph_atlas = "static"', 'glyph_atlas = "per-cell"')),
    ("image-tiles-over-budget", "more resident scenes than the cap the spec states", ("resident_scene_max = 3", "resident_scene_max = 1")),
    ("scene-minimum", "a scene's own row minimum above what the geometry holds", ("min_visible_rows=4", "min_visible_rows=9")),
    ("scene-minimum", "a scene's own box minimum above the derived list", ("min_boxes=1", "min_boxes=99")),
    ("bar-cells-out-of-range", "a declared grid below §6's floor", ("bar_cells = 20", "bar_cells = 8")),
    ("bar-cells-out-of-range", "a grid that does not divide the declared box into whole pixels", ("bar_cells = 20", "bar_cells = 30")),
    # --- ALBUM-UI.md §6's interaction rows (UI-0) ---------------------------------
    ("item-order-not-slot-order", "the declared item order is not the slots' left-to-right order",
     ('{id="previous", band="chrome", slot="keyart", x0=21, y0=0, x1=22, y1=1, activate="track_prev"}',
      '{id="previous", band="chrome", slot="keyart", x0=27, y0=0, x1=28, y1=1, activate="track_prev"}')),
    ("item-outside-band", "an item's box leaves the art element it sits in",
     ('{id="next", band="chrome", slot="keyart", x0=27, y0=0, x1=28, y1=1',
      '{id="next", band="chrome", slot="keyart", x0=29, y0=0, x1=30, y1=1')),
    ("item-overlaps-item", "two items' boxes share a tile",
     ('{id="next", band="chrome", slot="keyart", x0=27, y0=0, x1=28, y1=1',
      '{id="next", band="chrome", slot="keyart", x0=25, y0=0, x1=26, y1=1')),
    # CHROME-ART-3: an item is one object the size of its drawing.
    ("item-box-not-drawing", "an item box one tile wide under a 16x16 drawing",
     ('{id="previous", band="chrome", slot="keyart", x0=21, y0=0, x1=22, y1=1, activate="track_prev"}',
      '{id="previous", band="chrome", slot="keyart", x0=21, y0=0, x1=21, y1=1, activate="track_prev"}')),
    ("item-activate-unknown", "an activate verb outside the transport's vocabulary",
     ('activate="track_next"', 'activate="track_sideways"')),
    ("focus-indicator-over-budget", "the indicator's tiles are not in the declared chrome term",
     ("focus_art_tiles = 0", "focus_art_tiles = 2")),
    ("obj-pool-over-run", "an OBJ budget above the hardware pool",
     ("obj_tiles = 1024", "obj_tiles = 2048")),
    ("obj-over-budget", "focus + chrome OBJ terms above the declared budget",
     ("obj_tiles = 1024", "obj_tiles = 100")),
    # ALBUM-PLAYER.md §11's note (5), ruling 4: the OBJ reservation is derived from the
    # declared boxes, and the refusal is what makes an over-booked pool a build failure
    # rather than a run-time `Ran out of objects`. Each leg moves the *ceiling* under a
    # derived term, so the derived arithmetic itself is what is being asserted.
    ("obj-term-over-ceiling", "the derived entry term is above the declared ceiling",
     ("obj_chrome_entries = 56", "obj_chrome_entries = 44")),
    ("obj-term-over-ceiling", "the derived tile duplication is above the declared ceiling",
     ("obj_chrome_tiles = 218", "obj_chrome_tiles = 8")),
    ("obj-line-over-ceiling", "the derived chrome term exceeds the declared per-line ceiling",
     ("obj_per_line = 64", "obj_per_line = 29")),
    # Ladder step (d): a declared pixel offset is an OBJ-only property, and it may not move a
    # drawing out of its band.
    ("offset-on-bg-element", "a dy_px on the list, a scene element drawn on BG",
     ('scene="list", x0=0, y0=0, x1=29, y1=15, face="fixture", row_px=16, banks=[0]}',
      'scene="list", x0=0, y0=0, x1=29, y1=15, face="fixture", row_px=16, banks=[0], dy_px=-4}')),
    ("offset-leaves-band", "a dy_px that lifts the bar above its band",
     ('band="title", x0=20, y0=1, x1=29, y1=1}', 'band="title", x0=20, y0=1, x1=29, y1=1, dy_px=-12}')),
    ("scene-items-not-derived", "a scene declaring an item count",
     ('{name="list", phase="2b", band="scene", kind="text", resident=true, min_visible_rows=4',
      '{name="list", phase="2b", band="scene", kind="text", resident=true, min_visible_rows=4, item_count=8')),
    ("scene-focus-items-but-fill", "a scene kind with no item set declaring focus = items",
     ('kind="art", resident=true, min_boxes=1, focus="none"',
      'kind="art", resident=true, min_boxes=1, focus="items"')),
    ("scene-enter-not-a-policy", "an enter policy outside the four declared ones",
     ('enter="now_playing"', 'enter="remembered_first"')),
    ("scene-ring-empty", "no scene is in the L/R ring",
     [('kind="art", resident=true, min_boxes=1, focus="none"',
       'kind="art", resident=true, min_boxes=1, focus="none", cycle=false'),
      ('kind="text", resident=true, min_visible_rows=4, focus="items"',
       'kind="text", resident=true, min_visible_rows=4, focus="items", cycle=false'),
      ('shares_image="art", focus="none"',
       'shares_image="art", focus="none", cycle=false')]),
    ("scene-cycle-not-a-bool", "a non-boolean cycle flag",
     ('resident=true, min_visible_rows=4, focus="items", enter="now_playing", edge="exit_to_chrome"',
      'resident=true, min_visible_rows=4, focus="items", enter="now_playing", edge="exit_to_chrome", cycle="yes"')),
    # --- BOOT: the start screen is a declared scene, out of the ring (ALBUM-UI.md §7.2) -----
    ("scene-boot-and-cycled", "the first scene in the registry — the one the ROM opens on — is in the L/R ring",
     ('kind="composite", resident=false, focus="none", cycle=false',
      'kind="composite", resident=false, focus="none"')),
    ("scene-boot-and-cycled", "the start screen is the only scene declared, so the ring is empty",
     [(', {name="art", phase="2b", band="scene", kind="art", resident=true, min_boxes=1, focus="none"}', ''),
      (', {name="list", phase="2b", band="scene", kind="text", resident=true, min_visible_rows=4, focus="items", enter="now_playing", edge="exit_to_chrome"}', ''),
      (', {name="title_card", phase="2b", band="scene", kind="composite", resident=false, shares_image="art", focus="none"}', ''),
      ('  {id="art", kind="art", band="scene", scene="art", x0=0, y0=0, x1=29, y1=15, banks=[3]},\n', ''),
      ('  {id="list", kind="text", band="scene", scene="list", x0=0, y0=0, x1=29, y1=15, face="fixture", row_px=16, banks=[0]},\n', ''),
      ('  {id="card_art", kind="art", band="scene", scene="title_card", x0=0, y0=0, x1=9, y1=9, banks=[3]},\n', '')]),
    ("scene-boot-and-cycled", "the start screen claims a focus, while it answers no action but `Start`",
     ('name="boot", phase="2b", band="scene", kind="composite", resident=false, focus="none", cycle=false',
      'name="boot", phase="2b", band="scene", kind="text", resident=false, min_visible_rows=1, focus="items", cycle=false')),
    ("chrome-pattern-unmapped", "rounded-tile's four colours mapped onto three roles, no merge declared",
     ('roles = ["chrome_dark", "chrome_dark", "chrome_mid", "chrome_light"]',
      'roles = ["chrome_dark", "chrome_mid", "chrome_light"]')),
    ("chrome-icon-unmapped", "the play drawing's one colour mapped onto two roles",
     ('source = "assets/sprites/play-icon.aseprite"\nroles = ["ink"]',
      'source = "assets/sprites/play-icon.aseprite"\nroles = ["ink", "ink_dim"]')),
)

#: The §9.0 row this tool cannot reach from the fixture's own geometry, so its leg
#: mutates a box: the title element of the fixture variant narrowed to a single tile
#: column (8 px), which is narrower than the three-period marker at that face at that
#: raster (12 px, measured in the leg). Held as data for the same reason the other legs
#: are: `_fixture_text` refuses to apply a mutation whose left side has gone missing from
#: the fixture, so a stale leg is an assertion rather than a silent no-op.
TITLE_BOX_ONE_COLUMN = (
    'band="title", x0=0, y0=0, x1=19, y1=1, face="fixture"',
    'band="title", x0=0, y0=0, x1=0, y1=1, face="fixture"',
)

#: §5.1's measured table, transcribed from ALBUM-PLAYER.md and re-measured here from the
#: font files themselves. The document says of that table that its numbers "were recomputed
#: from the files, in one pass, with the method stated, and every derived number in this
#: section follows from that one table" — so what *this* tool answers for the same face at
#: the same raster is a check on both sides at once: if the plan's table and the generator
#: disagree, one of them is wrong, and neither is allowed to assume which. The columns are
#: the document's, in the document's order. `grid` is the ink count the document's
#: "grid-aligned?" cell prints ("no — 94 of 94" → 94), or None where the cell says yes.
MEASURED_FACE_TABLE = (
    # face, raster, the document's label, grid, line box, min row_px, ink, mean advance,
    #   cells in a 240 px line, slots per text row (upper bound, distinct cap)
    ("fusion8", 4, "0.5×", 94, 6, 8, 4.0, 2.28, 105, 105, 94),
    ("fusion8", 8, "1× (design size)", None, 12, 16, 8.0, 4.56, 52, 104, 188),
    ("fusion8", 12, "1.5×", 94, 18, 24, 12.0, 6.85, 35, 105, 282),
    ("fusion8", 16, "2×", None, 24, 24, 16.0, 9.13, 26, 78, 282),
    ("ark10", 5, "0.5×", 94, 8, 8, 4.5, 2.72, 88, 88, 94),
    ("ark10", 8, "0.8×", 94, 13, 16, 7.2, 4.35, 55, 110, 188),
    ("ark10", 10, "1× (design size)", None, 16, 16, 9.0, 5.44, 44, 88, 188),
    ("ark10", 12, "1.2×", 94, 20, 24, 10.8, 6.52, 36, 108, 282),
    ("ark10", 16, "1.6×", 94, 26, 32, 14.4, 8.70, 27, 108, 376),
    ("ark10", 20, "2×", None, 32, 32, 18.0, 10.87, 22, 88, 376),
)

#: §5.1's second table: the same faces at the pitch each row declares, in a 128 px region,
#: against a 512-slot regular pool. These rows are *exercised*, not transcribed: each row
#: becomes a probe spec — bands that tile 20 rows, one text element at the row's `row_px`,
#: an art element whose derived ceiling is the 128×128 = 256 tiles the table's first column
#: adds — and this tool derives it. The table's ✔/✘ is the same question
#: `image-tiles-over-budget` asks, so the marks come out as raise/no-raise rather than as
#: transcription. The document's second art term (160×120 = 300 tiles) is priced against
#: the text term this tool derived, because 300 is not a box any variant derives: it is not
#: a square, and §7's boxes are squares — the column is an illustration, and saying so is
#: part of reproducing it.
INTERACTION_TABLE = (
    # face, raster, row_px, rows in a 128 px region, text upper bound, text distinct cap,
    #   with a 128×128 (256) art term: (total at the distinct bound, fits 512?, total at
    #   the upper bound or None where the document prints none), same for a 160×120 (300)
    ("fusion8", 8, 16, 8, 832, 188, (444, True, 1088), (488, True, 1132)),
    ("ark10", 10, 16, 8, 704, 188, (444, True, 960), (488, True, 1004)),
    ("fusion8", 16, 24, 5, 390, 282, (538, False, None), (582, False, None)),
    ("ark10", 20, 32, 4, 352, 376, (632, False, None), (676, False, None)),
    ("fusion8", 4, 8, 16, 1680, 94, (350, True, None), (394, True, None)),
)

#: §9.0's D9 half, stated as an executable claim: a number that appears in more than one
#: artifact must be generated from one source. These are the strings that would mean a
#: character-count or fixed-grid box is still owning something; the search is over code, so
#: prose about the old number does not count. The names come from D9 ("geometry is stated
#: three times in the tree") as the three copies this PR removes, and the rule they are
#: removed by is §5.5's: "every text element's fit box now comes from the variant's declared
#: *span* (a pixel width — §5.0) and the face's real metrics". Quoted by section, because a
#: leg that invents its own source sentence is worse than one that cites no sentence at all.
BANNED_CHARACTER_BOX = ("TITLE_BOX_MAX", "def title_fits", "MAX_TITLE", "chars().count() <= 28")
#
# What this leg does NOT prove, stated here so nobody reads it as a wider claim: it is a
# grep for four retired *names*, so it answers "did the 28-character box come back?" and
# nothing else. One character-count bound is live in product code and stays live by
# decision: `examples/album_player/src/text.rs:65`'s `COLUMNS = 30`, the verdict line, which
# is 30 columns of the instrument face's 8 px cell = the whole 240 px row — a measured cell
# width, not a box that stands in for one, and witnessed by `album_seam_host.rs:811-831`.
# §5.5's ruling retires the *fit* box made of characters; converting the verdict line to the
# same measured fit is 2a PR-(2)'s, with `measure`/`fit`.
# Split by whose code it is. A library that owns a character box and a host test that
# re-establishes one are two different pieces of work, so the legs stay separate and each
# failure names one of them.
BANNED_SEARCH_PRODUCT = (
    "scripts/album_bake.py", "scripts/album_prep.py", "scripts/album_pack.py",
    "examples/album_player/src", "crates/gba-playback/src",
)
BANNED_SEARCH_TESTS = ("examples/album_player/tests",)


def _blank_python(src: str) -> str:
    """`src` with string literals and comments blanked, line numbers preserved."""
    python_comment = re.compile(r"#.*$")
    any_quote = re.compile(r"'(?:[^'\\]|\\.)*'" r'|"(?:[^"\\]|\\.)*"')
    lines = src.splitlines()
    try:
        toks = list(tokenize.generate_tokens(io.StringIO(src).readline))
    except (tokenize.TokenError, IndentationError, SyntaxError):
        return "\n".join(any_quote.sub("", python_comment.sub("", ln)) for ln in lines)
    grid = [list(ln) for ln in lines]
    text_tokens = {tokenize.STRING, tokenize.COMMENT}
    for name in ("FSTRING_START", "FSTRING_MIDDLE", "FSTRING_END"):
        code = getattr(tokenize, name, None)
        if code is not None:
            text_tokens.add(code)
    for tok in toks:
        if tok.type not in text_tokens:
            continue
        for row in range(tok.start[0], tok.end[0] + 1):
            cols = grid[row - 1]
            lo = tok.start[1] if row == tok.start[0] else 0
            hi = tok.end[1] if row == tok.end[0] else len(cols)
            for col in range(min(lo, len(cols)), min(hi, len(cols))):
                cols[col] = " "
    return "\n".join("".join(row) for row in grid)


def _blank_rust(src: str) -> str:
    """`src` with comments (line and block) and string literals removed, line numbers kept."""
    out: list[str] = []
    in_block = False
    for line in src.splitlines():
        keep: list[str] = []
        i = 0
        if in_block:
            end = line.find("*/")
            if end < 0:
                out.append("")
                continue
            in_block, i = False, end + 2
        while i < len(line):
            if line.startswith("//", i):
                break
            if line.startswith("/*", i):
                end = line.find("*/", i + 2)
                in_block = end < 0
                i = len(line) if in_block else end + 2
                continue
            if line[i] == '"':
                j = i + 1
                while j < len(line) and line[j] != '"':
                    j += 2 if line[j] == "\\" else 1
                i = j + 1
                continue
            keep.append(line[i])
            i += 1
        out.append("".join(keep))
    return "\n".join(out)


def _banned_box_hits(paths: tuple[str, ...]) -> list[str]:
    """Where a retired character-count box is *used*, not mentioned: `path:line: hit`.

    The ban is on code that owns a fit. The sentences that retire the old number — this
    tool's own tuple of banned strings, the wording of the leg that greps for them, the
    generated module's doc comment that says those names are gone — name it without using
    it, and a grep that reported those would be quoting itself. So literals and comments
    are blanked first (Python through the tokenizer, so a triple-quoted block is blanked
    whole; Rust through a scanner for `//`, `/* */` and `"…"`), and each matching line is
    reported once with every pattern it matched.
    """
    hits: list[str] = []
    for rel in paths:
        target = REPO / rel
        if target.is_file():
            found = [target]
        elif target.is_dir():
            found = sorted(list(target.rglob("*.rs")) + list(target.rglob("*.py")))
        else:
            continue
        for path in found:
            text = path.read_text(encoding="utf-8", errors="replace")
            code = _blank_python(text) if path.suffix == ".py" else _blank_rust(text)
            for no, line in enumerate(code.splitlines(), 1):
                matched = [banned for banned in BANNED_CHARACTER_BOX if banned in line]
                if matched:
                    hits.append(
                        f"{path.relative_to(REPO)}:{no}: {', '.join(matched)} in {line.strip()[:110]}"
                    )
    return hits


def _probe_spec_text(face: FaceSpec, raster: int, row_px: int) -> str:
    """A one-face, one-pitch variant, written in the syntax the real spec uses.

    §5.1's interaction table is a claim about what a face at a pitch *costs*, so the way
    to reproduce it is to build that variant and let this tool's own budget gate answer,
    not to read its totals off the table. The probe is stripped to exactly the two terms
    the table's column adds:

      * the list element's box is **128 px tall** (16 tile rows), because that is the
        region the table's column names — "text rows in a 128 px region" — and it is also
        §5.0's region figure. A probe measured against a taller region would be measuring
        something the table does not claim, and the row counts would not be comparable;
      * no bar element and `chrome_art_tiles = 0`, so the sum this tool compares to the
        table's ✔/✘ is image + text and nothing the table does not price. `bar_cells` is
        still declared: a variant with no bar is a shape the plan does not describe, and
        the field would then be the only kind nothing in this run exercises.

    The scene set mirrors the real spec's (`boot` first, then `art` and `list`, both 2b, plus the 2a
    `blank`) including `min_visible_rows`, because §5.2's scene minimums are part of what a variant
    has to survive before it ever reaches the budget gate — and because the start-screen rule
    (`scene-boot-and-cycled`, ALBUM-UI.md §7.2) is a rule about *every* variant, a measurement probe
    included: a variant that cannot say what its ROM shows before a press cannot boot.

    `product_face = false` on the probe face, deliberately. The generator refuses a product
    face at a raster that is not a whole multiple of the file's design size — which is a
    rule the plan endorses (§5.1's "reducing or adding in between is ruled out") and one a
    register row above already watches fire. But the table's rows include such rasters (its
    0.5× rows are there to price what happens if someone insists), so a probe that claimed
    product eligibility would be refused before it could be measured, and the refusal would
    be about the wrong thing.
    """
    parent_line = f'parent = "{face.parent}"\n' if face.parent else ""
    region_rows = 20 - 2
    licence = ", ".join(f'"{row}"' for row in face.licence)
    return f"""[meta]
screen_tiles = [30, 20]
map_tiles = [32, 32]
tile_px = 8
pool_slots = 512
resident_scene_max = 3
{FIXTURE_CHROME_PALETTE}
[[face]]
id = "probe"
file = "{face.file}"
raster = {raster}
product_face = false           # a measurement of a raster the product may not use — see above
licence = [{licence}]
{parent_line}
[[variant]]
id = "P"
product = false
tile_budget = 512
image_tiles = 256            # 128x128: the first term of every row of the table
bar_cells = 16               # declared, unused — see the comment above
chrome_art_tiles = 0         # no chrome term: the sum is the two terms the table prices
focus_art_tiles = 0         # and no indicator term, for the same reason
glyph_atlas = "static"

[[variant.palette]]
role = "text"
banks = [0]
[[variant.palette]]
role = "chrome"
banks = [1, 2]
[[variant.palette]]
role = "art"
banks = [3, 4, 5, 6]
[[variant.palette]]
role = "viz"
banks = [7, 8, 9, 10]
[[variant.palette]]
role = "game"
banks = [11, 12, 13, 14, 15]

[[variant.band]]
id = "chrome"
rows = 2
always = true
[[variant.band]]
id = "scene"
rows = {region_rows}
always = false

[[variant.scene]]
name = "boot"
phase = "2b"
band = "scene"
kind = "composite"
resident = false
focus = "none"
cycle = false

[[variant.scene]]
name = "art"
phase = "2b"
band = "scene"
kind = "art"
resident = false
min_boxes = 1
focus = "none"
[[variant.scene]]
name = "list"
phase = "2b"
band = "scene"
kind = "text"
resident = false
min_visible_rows = 4
focus = "items"
[[variant.scene]]
name = "blank"
phase = "2a"
band = "scene"
kind = "fill"
resident = true
focus = "none"

[[variant.element]]
id = "art"
kind = "art"
scene = "art"
band = "scene"
x0 = 0
y0 = 0
x1 = 29
y1 = {region_rows - 1}

[[variant.element]]
id = "list"
kind = "text"
scene = "list"
band = "scene"
x0 = 0
y0 = 0
x1 = 29
y1 = 15                      # 16 tile rows = 128 px: the region the column names
face = "probe"
row_px = {row_px}
"""


def subset_reproduces(face: FaceSpec) -> tuple[bool, str]:
    """Re-run the face's cut from its declared parent and compare bytes.

    §5.5a's step 1 is a `pyftsubset` cut of a tracked parent, so the tracked file
    is build output that was checked in — and build output that cannot be rebuilt
    is a file whose provenance nobody can argue with. The codepoints re-subset
    with are the ones the tracked cut itself maps, so the leg assumes nothing about
    what an "ASCII cut" means; the flags are the ones `assets/fonts/README.md`
    records, because a subsetter's output is only reproducible under the flags that
    made it.
    """
    if TTFont is None:
        return False, "fontTools is not importable"
    parent = Path(face.parent) if Path(face.parent).is_absolute() else REPO / Path(face.parent)
    cut = face.path()
    codepoints = sorted(c for c in TTFont(str(cut)).getBestCmap() if c)
    unicodes = ",".join(f"U+{code:04X}" for code in codepoints)
    with tempfile.TemporaryDirectory(prefix="album-layout-subset-") as tmpdir:
        rebuilt = Path(tmpdir) / "rebuilt.ttf"
        proc = subprocess.run(
            ["pyftsubset", str(parent), f"--unicodes={unicodes}", f"--output-file={rebuilt}",
             "--layout-features=", "--no-hinting", "--desubroutinize"],
            capture_output=True, text=True,
        )
        if proc.returncode:
            detail = (proc.stderr.strip().splitlines() or ["pyftsubset failed"])[-1]
            return False, detail[:120]
        tracked_sha = hashlib.sha256(cut.read_bytes()).hexdigest()
        rebuilt_sha = hashlib.sha256(rebuilt.read_bytes()).hexdigest()
    return tracked_sha == rebuilt_sha, f"tracked {tracked_sha[:12]}, rebuilt {rebuilt_sha[:12]}"


def _fixture_text(mutations: tuple[str, str] | None) -> str:
    if mutations is None:
        return FIXTURE_BASE
    # A leg is `(old, new)` for the one-edit rules, or a list of them when the thing being broken
    # is a property of the *registry* rather than of one declaration — `scene-ring-empty` has to take
    # every scene out of the ring, and three edits expressed as one is how a leg stops matching the
    # rule it claims to exercise (2026-11-28 review).
    pairs = [mutations] if isinstance(mutations[0], str) else list(mutations)
    text = FIXTURE_BASE
    for old, new in pairs:
        if old not in text:
            raise AssertionError(f"fixture leg is stale: {old!r} is not in the fixture spec")
        text = text.replace(old, new, 1)
    return text


def _write_spec(directory: Path, text: str, name: str = "layout_fixture.toml") -> Path:
    path = directory / name
    path.write_text(text + "\n")
    return path


def layout_self_test() -> int:
    """`--layout-self-test`: the register's legs, asserted by id (§9.0).

    AP-3's bake-leg rule, applied to this phase: each of §9.0's nine refusals is
    watched to fire, by id, on a spec written to be wrong about it — not that an
    error of some kind came out. Two of those rows need inputs 2a does not have
    yet, and §13's own rule is to name them and say why rather than let a count
    be a claim.
    """
    failures: list[str] = []
    print("album-layout-self-test: §9.0's register, legs asserted by id")
    print(f"  {'refusal id':28}  {'exercised by':58}  outcome")
    fired: set[str] = set()

    with tempfile.TemporaryDirectory(prefix="album-layout-self-test-") as tmpdir:
        tmp = Path(tmpdir)
        # The untracked-face leg needs a real file that git does not know about.
        untracked = REPO / "assets/fonts/layout-self-test-untracked.ttf"
        shutil.copy2(REPO / FIXTURE_FACE_FILE, untracked)
        try:
            for refusal_id, how, mutations in FIXTURE_LEGS:
                try:
                    # The *parse* is inside the try too: a rule that lives in a spec
                    # reader (`item-activate-unknown`, the scene's interaction fields) has
                    # to be assertable by id like a derivation rule, and constructing the
                    # spec outside the try made every parse-time refusal unobservable here.
                    fixture = LayoutSpec(_write_spec(tmp, _fixture_text(mutations)))
                    derive_variant(fixture, fixture.variants[0])
                    note = "DID NOT FIRE"
                    failures.append(f"{refusal_id}: {how} — no refusal at all")
                except Refusal as exc:
                    if exc.rule != refusal_id:
                        note = f"WRONG REFUSAL ({exc.rule})"
                        failures.append(f"{refusal_id}: {how} — got {exc.rule}: {exc.detail}")
                    else:
                        note = "fired ✓"
                        fired.add(refusal_id)
                print(f"  {refusal_id:28}  {how:58}  {note}")
        finally:
            untracked.unlink(missing_ok=True)

    # The two legs that are calls rather than specs.
    spec = LayoutSpec(DEFAULT_LAYOUT_SPEC)
    # The one register row whose input is a *box* rather than a spec-wide structural
    # fault: `title-fit`, reached by narrowing a declared title element to one tile column
    # and asking for a title. Note what is *not* in this list — a long title on a real
    # variant, which is elided and printed (§5.5: an album decision); the legs for that are
    # in the reproduction section below, where the negative direction of this row is
    # asserted too.
    def title_box_narrower_than_the_marker() -> None:
        with tempfile.TemporaryDirectory(prefix="album-title-fit-") as d:
            tiny = LayoutSpec(_write_spec(Path(d), _fixture_text(TITLE_BOX_ONE_COLUMN),
                                         "title-fit.toml"))
        derive_variant(tiny, tiny.variants[0]).title_render("a title of any length at all")

    for refusal_id, how, call in (
        ("layout-variant-unknown", "asking for a variant the spec does not declare", lambda: spec.variant("Z")),
        ("bar-cells-disagree", "three artifacts carrying three different cell counts", lambda: assert_bar_grid_agrees(20, 32, 20, "the fixture's [layout]")),
        ("title-fit", "a title element one tile column wide: no rendering, elided or not", title_box_narrower_than_the_marker),
        ("chrome-skin-unknown", "an album asking for a skin the variant does not declare",
         lambda: chrome_patterns.select(spec.variants[0].skins, "no_such_skin", "the product spec")),
    ):
        try:
            call()
            note = "DID NOT FIRE"
            failures.append(f"{refusal_id}: {how} — no refusal at all")
        except Refusal as exc:
            if exc.rule != refusal_id:
                note = f"WRONG REFUSAL ({exc.rule})"
                failures.append(f"{refusal_id}: {how} — got {exc.rule}: {exc.detail}")
            else:
                note = "fired ✓"
                fired.add(refusal_id)
        print(f"  {refusal_id:28}  {how:58}  {note}")

    # --- the negative direction of the focus rule (2026-11-28 review) ---------------
    #
    # `focus = "none"` is *legal on any scene*: a scene that does not want the focus is a design
    # decision (a credits panel, a lyrics page, an information screen that happens to be text), and
    # a config field the bake refuses to build is a field that cannot be configured. The rule that
    # survives is the opposite claim — `focus = "items"` on a kind that derives no item set — and it
    # keeps its own leg above. This is that row's negative control, and it has to be asserted rather
    # than assumed: without it, reintroducing the old rule would pass every leg in this file.
    try:
        with tempfile.TemporaryDirectory(prefix="album-focus-negative-") as neg_dir:
            un_focusable = LayoutSpec(_write_spec(
                Path(neg_dir),
                _fixture_text(('kind="text", resident=true, min_visible_rows=4, focus="items"',
                               'kind="text", resident=true, min_visible_rows=4, focus="none"')),
                "text-without-focus.toml",
            ))
            derive_variant(un_focusable, un_focusable.variants[0])
        note = "derives ✓"
    except Refusal as exc:
        note = f"REFUSED ({exc.rule})"
        failures.append(
            f"a text scene that declares focus = \"none\" was refused ({exc.rule}): a scene that does "
            "not want the focus is a design decision, not a spec error"
        )
    print(f"  {'focus, negative':28}  {'a text scene that declares focus = none':58}  {note}")

    # The other half of that pair, and the reason the ring rule is narrow: **one** scene out of the
    # ring is exactly what the boot scene is going to look like (`cycle = false` beside three
    # `true`), so the refusal must ask whether the ring is *empty*, not whether some scene is out of
    # it. Asserted, because "the rule is narrow" is otherwise just a comment.
    try:
        with tempfile.TemporaryDirectory(prefix="album-ring-negative-") as neg_dir:
            boot_shaped = LayoutSpec(_write_spec(
                Path(neg_dir),
                _fixture_text([
                    ('kind="art", resident=true, min_boxes=1, focus="none"',
                     'kind="art", resident=true, min_boxes=1, focus="none", cycle=false'),
                    ('shares_image="art", focus="none"',
                     'shares_image="art", focus="none", cycle=false'),
                ]),
                "ring-not-empty.toml",
            ))
            derive_variant(boot_shaped, boot_shaped.variants[0])
        note = "derives ✓"
    except Refusal as exc:
        note = f"REFUSED ({exc.rule})"
        failures.append(
            f"two of three scenes out of the ring was refused ({exc.rule}): the rule has to ask "
            "whether the ring is empty, not whether a scene is out of it"
        )
    print(f"  {'ring, negative':28}  {'two scenes out of the ring, one in it':58}  {note}")

    missing = [row[0] for row in LAYOUT_REGISTER if row[0] not in fired]
    print(f"  register rows fired: {len(fired)} of {len(LAYOUT_REGISTER)}")
    for row in missing:
        print(f"  {row:28}  DID NOT FIRE — this tool's own error path is unproven")
        failures.append(f"{row}: never exercised")
    print(f"  named and skipped (not counted, §9.0's note under its register):")
    print(f"    {ART_ROW_NOT_FIREABLE_YET[0]}: {ART_ROW_NOT_FIREABLE_YET[1]}")
    print(f"      why not fired here: {ART_ROW_NOT_FIREABLE_YET[2]}")

    # -- the two budget rows 2b PR-(1) re-homed from Phase 3 ---------------------
    #
    # Call legs rather than spec mutations, because neither input is a field of
    # `layout_spec.toml`: `over-budget` reads an album's ALBM1 bytes and the cart size,
    # and `over-track-count` reads the track list. Both directions are checked — the
    # refusal fires by name, and the same arithmetic at a cart wide enough does not —
    # because a row that refused every album would satisfy the first direction and mean
    # nothing.
    budget_fired: set[str] = set()
    facts_a = derive_variant(spec, spec.variants[0])

    def cart_budget_overflow() -> None:
        rom_budget(facts_a, albm1_bytes=400 * 1024, audio_bytes=380 * 1024, cart_bytes=512 * 1024)

    def cart_budget_fits() -> dict:
        return rom_budget(facts_a, albm1_bytes=200 * 1024, audio_bytes=180 * 1024,
                          cart_bytes=4 * 1024 * 1024)

    def track_ceiling_refused() -> None:
        text = _write_config(budget_tmp / "tracks" / "album.toml").read_text()
        stanzas = "\n".join(
            f'[[track]]\nfile = "assets/sound/track{i:02d}.wav"\ntitle = "T{i}"\n'
            for i in range(MAX_TRACKS)
        )
        path = budget_tmp / "tracks" / "album.toml"
        path.write_text(text + "\n" + stanzas)
        Config(path)

    def track_ceiling_fits() -> None:
        Config(_write_config(budget_tmp / "tracks-ok" / "album.toml"))

    budget_tmp = Path(tempfile.mkdtemp(prefix="album-budget-legs-"))

    for refusal_id, how, call in (
        ("over-budget", f"code reserve + ALBM1 400 KiB (audio inside it) on a 512 KiB cart at variant {facts_a.id}",
         cart_budget_overflow),
        ("over-track-count", f"{MAX_TRACKS + 1} tracks in one config (ALBM1 carries {MAX_TRACKS})",
         track_ceiling_refused),
    ):
        try:
            call()
            note = "DID NOT FIRE"
            failures.append(f"{refusal_id}: {how} — no refusal at all")
        except Refusal as exc:
            if exc.rule != refusal_id:
                note = f"WRONG REFUSAL ({exc.rule})"
                failures.append(f"{refusal_id}: {how} — got {exc.rule}: {exc.detail}")
            else:
                note = "fired ✓"
                budget_fired.add(refusal_id)
        print(f"  {refusal_id:28}  {how:58}  {note}")
    budget_missing = [row[0] for row in BUDGET_REGISTER if row[0] not in budget_fired]
    print(f"  budget rows fired: {len(budget_fired)} of {len(BUDGET_REGISTER)}")
    for row in budget_missing:
        print(f"  {row:28}  DID NOT FIRE — this tool's own error path is unproven")
        failures.append(f"{row}: never exercised")
    # The negative directions, so neither row is satisfied by a tool that refuses
    # everything: total is exactly the three addends, and a legal cart does not refuse.
    fits = cart_budget_fits()
    print(f"  {'over-budget, negative':28}  {'a 4 MiB cart holds a 200 KiB ALBM1':58}  "
          f"{'no refusal' if fits['verdict'] == 'fits' else 'FAIL'}")
    if fits["verdict"] != "fits":
        failures.append("over-budget: a cart wider than the addends was still refused")
    try:
        track_ceiling_fits()
        note = "no refusal"
    except Refusal as exc:
        note = f"WRONG REFUSAL ({exc.rule})"
        failures.append(f"over-track-count negative: a legal track list was refused ({exc.rule})")
    print(f"  {'over-track-count, negative':28}  {'a one-track config':58}  {note}")

    # The scene schema itself, self-tested: the two new fields are required, the kind
    # vocabulary is closed, and the retired count is no longer a key. The live spec is the
    # negative control for all of this — it derives — so a tool that refused every scene
    # would fail the register and reproduction legs above.
    schema_fired = 0
    for how, mutation in (
        ("a scene kind outside §5.2's closed vocabulary",
         ('name="art", phase="2b", band="scene", kind="art"',
          'name="art", phase="2b", band="scene", kind="mosaic"')),
        ("a scene that declares no `resident` flag",
         ("resident=true, min_boxes=1", "min_boxes=1")),
        ("the retired variant-level `resident_scenes` count",
         ("tile_budget = 512", "tile_budget = 512\nresident_scenes = 1")),
        ("a scene sharing an image with a scene that does not exist",
         ('shares_image="art"', 'shares_image="no_such_scene"')),
    ):
        try:
            fixture = LayoutSpec(_write_spec(budget_tmp, _fixture_text(mutation), "schema.toml"))
            derive_variant(fixture, fixture.variants[0])
            note = "DID NOT FIRE"
            failures.append(f"scene schema: {how} — no refusal at all")
        except Refusal as exc:
            if exc.rule != "spec":
                note = f"WRONG REFUSAL ({exc.rule})"
                failures.append(f"scene schema: {how} — got {exc.rule}: {exc.detail}")
            else:
                note = "fired ✓"
                schema_fired += 1
        print(f"  {'scene schema':28}  {how:58}  {note}")
    print(f"  scene schema legs fired: {schema_fired} of 4")
    if schema_fired != 4:
        failures.append("scene schema: a required field or the closed kind vocabulary is not asserted")

    # CHROME-ART-1: the chrome palette's refusals and its one warning, each by id. The live spec is
    # the negative control again (it derives, with no warning). The off-grid source is the tracked
    # palette with one channel byte moved off the 5-bit grid, so it differs from a passing file by
    # exactly the thing the warning is about.
    tracked_palette = REPO / "assets/palettes/chrome.aseprite"
    off_grid = budget_tmp / "off-grid.aseprite"
    raw = tracked_palette.read_bytes()
    dark = b"\x01\x00\x18\x18\x18\xff"  # the 0x2019 entry for chrome_dark: named, (24, 24, 24, 255)
    if raw.count(dark) != 1:
        failures.append("chrome palette: the tracked source's chrome_dark entry is not where the off-grid leg expects it")
    off_grid.write_bytes(raw.replace(dark, b"\x01\x00\x19\x18\x18\xff"))
    palette_fired = 0
    palette_legs = (
        ("a source that does not exist", "chrome-palette-unreadable",
         ('source = "assets/palettes/chrome.aseprite"', 'source = "assets/palettes/no-such.aseprite"')),
        ("a role the palette has no entry for", "chrome-palette-roles",
         ('"chrome_light", "bar_track"]', '"chrome_light", "bar_track", "badge"]')),
        ("two roles declared in the other order", "chrome-palette-roles",
         ('"chrome_dark", "chrome_mid", "chrome_light", "bar_track"]\ncontrast_ink',
          '"chrome_mid", "chrome_dark", "chrome_light", "bar_track"]\ncontrast_ink')),
        ("a floor the declared greys do not reach", "palette-contrast-below-floor",
         ("contrast_floor = 4.5", "contrast_floor = 21")),
        ("slot 0 given a role other than transparent", "spec",
         ('roles = ["transparent", "ink"', 'roles = ["backdrop", "ink"')),
    )
    for how, rule, mutation in palette_legs:
        try:
            LayoutSpec(_write_spec(budget_tmp, _fixture_text(mutation), "palette.toml"))
            note = "DID NOT FIRE"
            failures.append(f"chrome palette: {how} — no refusal at all")
        except Refusal as exc:
            if exc.rule != rule:
                note = f"WRONG REFUSAL ({exc.rule})"
                failures.append(f"chrome palette: {how} — expected {rule}, got {exc.rule}: {exc.detail}")
            else:
                note = f"{rule} ✓"
                palette_fired += 1
        print(f"  {'chrome palette':28}  {how:58}  {note}")
    quantised = LayoutSpec(_write_spec(
        budget_tmp,
        _fixture_text(('source = "assets/palettes/chrome.aseprite"', f'source = "{off_grid}"')),
        "palette.toml",
    )).chrome_palette
    if len(quantised.warnings) == 1 and "chrome-palette-quantised" in quantised.warnings[0] \
            and quantised.values[4] == chrome_palette.rgb15(3, 3, 3):
        note = "chrome-palette-quantised ✓ (warned, not refused)"
        palette_fired += 1
    else:
        note = f"WRONG ({quantised.warnings})"
        failures.append(f"chrome palette: an off-grid value did not warn exactly once: {quantised.warnings}")
    print(f"  {'chrome palette':28}  {'a value off the 5-bit grid':58}  {note}")
    live_palette = LayoutSpec(DEFAULT_LAYOUT_SPEC).chrome_palette
    if live_palette.warnings:
        failures.append(f"chrome palette: the tracked palette warns: {live_palette.warnings}")
    print(f"  chrome palette legs fired: {palette_fired} of {len(palette_legs) + 1}")
    if palette_fired != len(palette_legs) + 1:
        failures.append("chrome palette: a CHROME-ART-1 refusal or its warning did not fire by id")

    # -- CHROME-ART-2: the pattern menu and the skins (ALBUM-PLAYER.md §11 note (5a)) ------------
    #
    # The two register rows (`chrome-pattern-unmapped`, `chrome-skin-unknown`) are counted above; these
    # are the spec-shape refusals around them, and the claims that make the step safe to land: the
    # default skin draws the pre-skin chrome byte for byte, and the ruled remap is the one applied.
    pattern_ok = 0
    over_cap = "\n".join(
        f'[[chrome_pattern]]\nid = "extra_{i}"\nbuiltin = "solid"\nroles = ["chrome_dark"]\n'
        for i in range(chrome_patterns.MENU_CAP)
    )
    pattern_legs = (
        ("a builtin given the wrong number of roles", "chrome-pattern-unmapped",
         ('builtin = "checker"\nroles = ["chrome_mid", "chrome_dark"]', 'builtin = "checker"\nroles = ["chrome_mid"]')),
        ("a pattern drawing a role the contrast floor does not cover", "palette-contrast-below-floor",
         ('builtin = "solid"\nroles = ["chrome_light"]', 'builtin = "solid"\nroles = ["accent"]')),
        ("a skin naming a pattern the menu does not declare", "spec",
         ('title="rounded"', 'title="no_such_pattern"')),
        ("a menu past its cap", "spec",
         ('id = "rounded"', over_cap + '\n[[chrome_pattern]]\nid = "rounded"')),
        ("a variant pricing chrome art with no skin", "spec",
         (FIXTURE_SKINS_LINE, "")),
    )
    for how, rule, mutation in pattern_legs:
        text = _fixture_text(mutation)
        try:
            LayoutSpec(_write_spec(budget_tmp, text, "pattern.toml"))
            note = "DID NOT FIRE"
            failures.append(f"chrome pattern: {how} — no refusal at all")
        except Refusal as exc:
            if exc.rule != rule:
                note = f"WRONG REFUSAL ({exc.rule})"
                failures.append(f"chrome pattern: {how} — expected {rule}, got {exc.rule}: {exc.detail}")
            else:
                note = f"{rule} ✓"
                pattern_ok += 1
        print(f"  {'chrome pattern':28}  {how:58}  {note}")
    live = LayoutSpec(DEFAULT_LAYOUT_SPEC)
    # The pre-skin fills, written out as bytes rather than re-derived by the builtins: a second path.
    # Roles 4/5/6 are chrome_dark/mid/light; the low nibble is a pair's left pixel.
    pre_skin = {
        "chrome": bytes(([0x45] * 4 + [0x54] * 4) * 4),
        "title": bytes(([0x46, 0x44, 0x46, 0x44] + [0x64, 0x44, 0x64, 0x44]
                        + [0x44, 0x46, 0x44, 0x46] + [0x44, 0x64, 0x44, 0x64]) * 2),
        "scene": bytes([0x66] * 32),
    }
    for variant in live.variants:
        if not variant.skins:
            continue
        default = variant.skins[0]
        drawn = {fill: live.chrome_patterns.by_id[default.fills[fill]].tile for fill in chrome_patterns.FILLS}
        same = all(drawn[fill] == pre_skin[fill] for fill in chrome_patterns.FILLS)
        if same:
            pattern_ok += 1
        else:
            failures.append(f"chrome pattern: variant {variant.id}'s default skin {default.id} is not the pre-skin chrome")
        print(f"  {'chrome pattern':28}  {f'variant {variant.id} default skin = the pre-skin fills':58}  "
              f"{'byte-identical ✓' if same else 'DIFFERS'}")
    rounded = live.chrome_patterns.by_id.get("rounded")
    ruled = [((34, 32, 52), "chrome_dark"), ((69, 40, 60), "chrome_dark"),
             ((50, 60, 57), "chrome_mid"), ((89, 86, 82), "chrome_light")]
    if rounded is not None and rounded.remap == ruled and rounded.distinct == 3:
        pattern_ok += 1
        note = "as ruled ✓ (4 colours, 3 roles)"
    else:
        note = f"WRONG ({None if rounded is None else rounded.remap})"
        failures.append(f"chrome pattern: rounded-tile's remap is not the 2026-12-09 ruling: {note}")
    print(f"  {'chrome pattern':28}  {'rounded-tile remapped dark to light':58}  {note}")
    pattern_total = len(pattern_legs) + sum(1 for v in live.variants if v.skins) + 1
    print(f"  chrome pattern legs passed: {pattern_ok} of {pattern_total}")
    if pattern_ok != pattern_total:
        failures.append("chrome pattern: a CHROME-ART-2 leg did not hold")

    # CHROME-ART-3: the item drawings. The register row (`chrome-icon-unmapped`) is counted above;
    # these are the spec-shape refusal around it and the claims the step rests on: the ring is drawn
    # on the item's box, so every drawing's ink is inside the ring's clear window, and the drawings
    # differ in shape (§5.6: the play/pause pair is the state signal with no word on).
    icon_ok = 0
    icon_shape_legs = (
        ("a [[chrome_icon]] set missing a drawing chrome.rs names", "spec",
         ('[[chrome_icon]]\nid = "next"\nsource = "assets/sprites/next-icon.aseprite"\nroles = ["ink"]\n', "")),
        # #275: the themed ring. Its stroke is held to the floor on what it is drawn over, a skin may
        # not put it on anything else, and its colours are mapped like an icon's.
        ("the ring's stroke on a role below the contrast floor", "palette-contrast-below-floor",
         ('stroke = "accent"', 'stroke = "ink_dim"')),
        ("a skin whose chrome fill draws a role the ring's `over` omits", "palette-contrast-below-floor",
         ('over = ["chrome_dark", "chrome_mid", "chrome_light"]', 'over = ["chrome_dark", "chrome_light"]')),
        ("the ring's three colours mapped onto two roles", "chrome-icon-unmapped",
         ('roles = ["chrome_dark", "ink_dim", "accent"]', 'roles = ["chrome_dark", "accent"]')),
    )
    for how, rule, mutation in icon_shape_legs:
        try:
            LayoutSpec(_write_spec(budget_tmp, _fixture_text(mutation), "icon.toml"))
            note = "DID NOT FIRE"
            failures.append(f"chrome icon: {how} — no refusal at all")
        except Refusal as exc:
            if exc.rule != rule:
                note = f"WRONG REFUSAL ({exc.rule})"
                failures.append(f"chrome icon: {how} — expected {rule}, got {exc.rule}: {exc.detail}")
            else:
                note = f"{rule} ✓"
                icon_ok += 1
        print(f"  {'chrome icon':28}  {how:58}  {note}")
    icons = live.chrome_icons
    ring_fits = (
        icons is not None
        and icons.ring[:2] == (icons.width, icons.height)
        and icons.ink_total > 0
        and icons.ink_inside == icons.ink_total
    )
    if ring_fits:
        icon_ok += 1
        note = f"{icons.ink_inside} of {icons.ink_total} ✓"
    else:
        note = "NO" if icons is None else f"{icons.ink_inside} of {icons.ink_total}, ring {icons.ring}"
        failures.append(f"chrome icon: a drawing's ink is outside the focus ring's clear window ({note})")
    print(f"  {'chrome icon':28}  {'every ink pixel inside the ring clear window':58}  {note}")
    grids = [] if icons is None else [tuple(icon.grid) for icon in icons.icons]
    distinct = len(grids) == len(chrome_icons.ICON_IDS) and len(set(grids)) == len(grids)
    if distinct:
        icon_ok += 1
    else:
        failures.append("chrome icon: two item drawings are the same picture")
    print(f"  {'chrome icon':28}  {'the four drawings differ in shape':58}  {'✓' if distinct else 'SAME'}")
    icon_total = len(icon_shape_legs) + 2
    print(f"  chrome icon legs passed: {icon_ok} of {icon_total}")
    if icon_ok != icon_total:
        failures.append("chrome icon: a CHROME-ART-3 leg did not hold")
    shutil.rmtree(budget_tmp, ignore_errors=True)

    # -- the reproduction legs: this tool must reproduce the plan's arithmetic -------
    #
    # Every row prints where its expected number comes from, because that is the question
    # D9 asks. `plan` = a figure ALBUM-PLAYER.md prints. `spec` = a box or field
    # layout_spec.toml declares, for which the plan prints no figure at all — and those
    # rows compute the expected value a *second* way, from the raw spec rather than from
    # the derived object, so the comparison still runs through two paths instead of one
    # path twice. A leg that agrees with itself is not evidence.
    legs = 0

    def leg(what: str, doc_cell: str, got_cell: str, ok: bool, source: str) -> None:
        nonlocal legs
        legs += 1
        print(f"  {what:56} {doc_cell:>15}  {got_cell:>15}  {'ok' if ok else 'FAIL'}   <- {source}")
        if not ok:
            failures.append(f"{what}: expected {doc_cell} ({source}), this tool derives {got_cell}")

    def note(what: str, got_cell: str, why: str) -> None:
        print(f"  {what:56} {'-':>15}  {got_cell:>15}  .      <- {why}")

    def face_at(face_id: str, raster: int) -> FaceSpec:
        """The same declared face, asked at another raster.

        §5.1's tables ask about sizes the spec does not declare, and the answer has to
        come from the outlines at that size — so the face is rebuilt with a different
        `raster` and everything else copied verbatim, `product_face` included: nothing about
        the measurement should depend on which field the spec happened to carry. Whether the
        probe that uses the rebuilt face claims product eligibility is the probe's business,
        and `_probe_spec_text` says why it does not.
        """
        face = faces[face_id]
        if face.raster == raster:
            return face
        return FaceSpec(
            {
                "id": face.id, "file": face.file, "raster": raster,
                "product_face": face.product_face, "licence": list(face.licence),
                "parent": face.parent,
            },
            face.index,
        )

    def agree(what: str, fn) -> bool:
        """True when `fn` refuses nothing — the negative direction of a register row.

        Used only where the point is that a correct triple does *not* get refused. The
        positive direction is the register leg above, which is what makes this one mean
        anything rather than a tautology.
        """
        try:
            fn()
            return True
        except Refusal:
            return False

    def nodiv_grid_constant() -> int | None:
        """The bar grid `crates/gba-playback/src/nodiv.rs` still owns as a constant.

        D9 item 1 says this must stop being a source: the grid belongs to the selected
        variant, and a shared crate that carries one becomes the thing a manifest is
        validated against by accident. Reading the file rather than knowing the answer is
        the point — a leg that cannot tell whether the constant is gone is not a leg.

        So the read is *not* guarded: an unreadable `nodiv.rs` raises and the self-test
        dies with a traceback naming the file, which is honest. A `try/except OSError`
        here returned `None`, and `None` is the value that says "no constant, leg green" —
        the one way this check could pass without looking.
        """
        source = (REPO / "crates/gba-playback/src/nodiv.rs").read_text()
        for line in source.splitlines():
            if "pub const BAR_CELLS" in line and "=" in line:
                try:
                    return int(line.split("=", 1)[1].split(";")[0].replace("u32", "").strip(), 0)
                except ValueError:
                    continue
        return None

    def list_element_of(facts: VariantFacts):
        """The variant's track-list text element, found by what it is for.

        Looking it up by id would be a name, not a role; the role is what §5.1's column
        describes ("text rows in a 128 px region"). A variant with no list element is
        `None` here and its legs say so.
        """
        for scene in facts.variant.scenes:
            if scene.name != "list":
                continue
            for element in facts.elements:
                if element.kind == "text" and element.scene == scene.name:
                    return element
        return None

    print()
    print("reproduction legs: the plan's arithmetic, re-derived from the files")
    print(f"  {'what':56} {'ALBUM-PLAYER.md':>15}  {'derived':>15}  verdict   <- the expected number's source")

    faces = {face.id: face for face in spec.faces}
    facts_by_variant = {variant.id: derive_variant(spec, variant) for variant in spec.variants}

    # §5.1's measured table. The plan says of it that its numbers "were recomputed from
    # the files, in one pass, with the method stated, and every derived number in this
    # section follows from that one table" — so re-measuring them here checks both sides
    # at once: if the table and the generator disagree, one of them is wrong, and neither
    # gets to assume which. (One of them was: the first draft of these legs expected
    # variant A's list at the ark face's capacities and the tool answered with the fusion
    # face's. The spec was right, the legs were wrong, and the legs are what changed.)
    print()
    print("  §5.1's measured table, read from the .ttf outlines and hhea rather than from the table")
    for face_id, raster, label, grid, line_box, min_row, ink, avg, cells, upper, cap in MEASURED_FACE_TABLE:
        metrics = FaceMetrics(face_at(face_id, raster), spec.tile_px)
        want = (line_box, min_row, ink, avg, cells, upper, cap)
        got = (
            metrics.line_box_px, metrics.min_row_px, round(metrics.ink_px, 1),
            round(metrics.avg_advance_px, 2), metrics.cells_in_240px,
            metrics.cells_in_240px * metrics.tile_rows_per_line,
            metrics.outlined * metrics.tile_rows_per_line,
        )
        names = ("line box", "min row_px", "tallest ink", "mean advance", "cells in 240 px",
                 "slots per text row (upper)", "slots per text row (cap)")
        bad = [name for name, a, b in zip(names, want, got) if a != b]
        grid_ok = (grid is None and metrics.off_grid_outlined == 0) or (
            grid is not None and metrics.off_grid_outlined == grid)
        leg(f"{Path(faces[face_id].file).name} @ {raster} px ({label})",
            "/".join(str(x) for x in want), "/".join(str(x) for x in got),
            not bad and grid_ok,
            "plan §5.1's measured table; its “grid-aligned?” cell prints an ink count, “94 of 94”"
            + (f"; off by: {', '.join(bad)}" if bad else "")
            + ("" if grid_ok else f"; grid: the plan prints {grid}, this tool finds {metrics.off_grid_outlined} of {metrics.outlined} ink-carrying glyphs off-grid"))
        note(f"    …the advance half of the same question at {raster} px",
             f"{metrics.off_grid}/{metrics.mapped_count}",
             "not a column of the plan's table. This tool also refuses a fractional *advance* at a "
             "declared raster, which an ink count cannot see: a space carries no ink, so §5.1's 94-of-94 "
             "denominator is outlined glyphs and the declared-raster check has to use the mapped count")

    # §5.1's interaction table, exercised as specs rather than transcribed: every row
    # becomes a probe variant carrying that face at that pitch in a 128 px region, and the
    # plan's ✔/✘ marks come out of this tool's own `image-tiles-over-budget` gate asked at
    # a 512-slot budget — the same refusal the register rows above watch fire.
    print()
    with tempfile.TemporaryDirectory(prefix="album-layout-probes-") as tmpdir:
        tmp = Path(tmpdir)

        def derive_probe(path: Path) -> tuple[VariantFacts | None, str]:
            """Derive a probe, and say which refusal it raised instead, if any.

            The table's terms are budget-independent (rows come from a box, the atlas term
            from a face); only its ✔/✘ column is a question about a budget. So a probe is
            derived twice: at a budget wide enough to see every term, and at the plan's 512
            to ask the plan's question. Answering both with one derive would mean the rows
            that the plan marks ✘ could not be measured at all — and reproducing only the
            rows that pass is how a table like this gets rubber-stamped.
            """
            probe_spec = LayoutSpec(path)
            try:
                return derive_variant(probe_spec, probe_spec.variants[0]), ""
            except Refusal as exc:
                return None, exc.rule

        print()
        print("  §5.1's [meta] pool guard, asked at the values it exists for")

        def probe_meta_pool(pool: int) -> str:
            """`[meta] pool_slots = <pool>` as the spec parser answers it: accepted, or refused."""
            try:
                LayoutSpec(_write_spec(tmp, _fixture_text(("pool_slots = 512", f"pool_slots = {pool}")),
                                       f"meta-pool-{pool}.toml"))
            except Refusal as exc:
                return f"refused: {exc.rule}"
            return "accepted"

        # §5.1's two pools, asked at the values the guard exists for. A refusal nothing
        # fires is not a guard, and this one had no leg at all: the case its own comment
        # names (1,024 — the two pools counted as one) sat on the wrong side of a `>`.
        for pool, expect in ((512, "accepted"), (256, "accepted"), (1024, "refused: spec")):
            got = probe_meta_pool(pool)
            leg(f"[meta] pool_slots = {pool} against §5.1's two pools", expect, got, got == expect,
                "plan §5.1: agb 0.25's regular pool is 512 4bpp slots and the affine pool is a "
                "*different* 510, so 512 is the largest number a spec may claim for the pool this "
                "app draws from and anything below it is a smaller claim, not a wrong one. 1,024 is "
                "the two read as one — the error §5.1's rewrite exists to prevent — and it reaches "
                "`POOL_SLOTS` in the generated module and the audit line that prints the pool, so it "
                "has to refuse here")

        print()
        print("  §5.1's interaction table: each row becomes a probe spec this tool derives")
        for face_id, raster, row_px, rows, upper, cap, art256, art300 in INTERACTION_TABLE:
            name = f"{face_id} @ {raster} px, pitch {row_px}"
            measured = FaceMetrics(face_at(face_id, raster), spec.tile_px)
            text = _probe_spec_text(face_at(face_id, raster), raster, row_px)
            wide_text = text.replace("tile_budget = 512", "tile_budget = 4096")
            facts, fired_wide = derive_probe(
                _write_spec(tmp, wide_text, f"probe-{face_id}-{raster}-{row_px}-wide.toml"))
            element = list_element_of(facts) if facts else None
            built = facts is not None and element is not None
            if built:
                rows_got = element.text_rows
                upper_got, cap_got, art_got = facts.text_upper, facts.text_distinct, facts.pool_image
                terms_src = (f"derived through a probe variant carrying that face at that pitch: the row count "
                             f"comes from the 128 px box the plan's column names, the per-row cell count from "
                             f"the face's advances, and both tile terms from the plan's own definitions of the "
                             f"two bounds (R14's distinction, priced both ways)")
            else:
                # This row cannot be built at all: the generator refuses a declared face raster
                # that is not a whole multiple of the file's design size. That is not the leg
                # failing — it is the row's own conclusion, and the plan says so in the row
                # itself ("a half-scale raster fits the pool and puts every glyph off-grid"). The
                # numbers are still checkable: they are arithmetic on the measurements this tool
                # printed for that face at that size above, which is how the plan got them too.
                rows_got = 128 // row_px
                upper_got = rows_got * measured.cells_in_240px * measured.tile_rows_per_line
                cap_got = measured.outlined * measured.tile_rows_per_line
                art_got = (128 // spec.tile_px) ** 2
                terms_src = (f"not built: the generator refuses a face raster that is not a whole multiple of "
                             f"the design size this file measures ({measured.design_px} px) — §5.5's rule, and "
                             f"this row's own conclusion. Its terms are arithmetic on the measurements printed "
                             f"above for that face at that size: rows from a 128 px box (128 // {row_px}), "
                             f"cells from the mean advance ({measured.cells_in_240px} in 240 px), the atlas "
                             f"term from the ink-carrying glyph count ({measured.outlined} x "
                             f"{measured.tile_rows_per_line} tile rows)")
            leg(f"{name}: rows in 128 px, then its two tile terms",
                f"{rows} / {upper} / {cap}", f"{rows_got} / {upper_got} / {cap_got}",
                (rows_got, upper_got, cap_got) == (rows, upper, cap), terms_src)
            leg(f"{name}: the 128x128 art term that column adds", "256", str(art_got), art_got == 256,
                ("the probe declares a 16x16-tile box and the image term is taken at the *derived* largest "
                 "square (§7, §5.0's `image_tiles` ceiling): 16x16 = 256, the plan's figure for that column "
                 "reached as a derivation" if built else
                 f"arithmetic on the plan's own region figure at this spec's tile size: 128 px / "
                 f"{spec.tile_px} px = {128 // spec.tile_px} tiles a side, squared = 256. Not reached through "
                 "a variant, because this row's raster is refused before any variant exists"))
            total, fits, _ = art256
            if built:
                # NB: `fired` is the register's set of refusal ids and this loop must not
                # rebind it — an earlier cut named the local `fired`, which turned the
                # summary's `len(fired)` into the length of one id string.
                at512_facts, fired_rule = derive_probe(
                    _write_spec(tmp, text, f"probe-{face_id}-{raster}-at-512.toml"))
                shown = (at512_facts or facts).pool_distinct
                verdict = not fired_rule
                sum_src = ("plan §5.1's mark for that row, derived as raise/no-raise at "
                           "`image-tiles-over-budget` — the gate its ✔/✘ column is asking about, not a "
                           "transcription of the column") + (f" (fired: {fired_rule})" if fired_rule else "")
            else:
                shown = cap_got + art_got
                verdict = shown <= 512
                sum_src = ("arithmetic on the two terms above, asked at the plan's 512. The budget gate never "
                           "sees this variant, because its raster is refused first — which is the point of the "
                           "row, and what the register row above watches fire")
            leg(f"{name}: the sum at a 512-slot budget",
                f"{total} {'Y' if fits else 'N'}", f"{shown} {'Y' if verdict else 'N'}",
                shown == total and verdict == fits, sum_src)
            if not built:
                leg(f"{name}: can this row be built as a variant at all?",
                    "no — the plan rules it out for the product", f"refused: {fired_wide}",
                    fired_wide == "pitch-not-tileable",
                    "§5.5's rule on declared rasters, which this tool enforces and the plan endorses; the "
                    "table prices the row anyway because its whole purpose is to show that a half-scale raster "
                    "is cheap on tiles and ruinous on ink")
            total2, fits2, _ = art300
            leg(f"{name}: the same text term at the plan's second art term (160x120)",
                f"{total2} {'Y' if fits2 else 'N'}",
                f"{cap + 300} {'Y' if cap + 300 <= 512 else 'N'}",
                cap + 300 == total2 and (cap + 300 <= 512) == fits2,
                "priced against this tool's derived text term, not derived end to end: 300 tiles is not a "
                "box any variant derives — 160x120 is not a square and §7's boxes are squares — so that "
                "column is an illustration, and the honest leg is the arithmetic that joins it")
            leg(f"{name}: is a 160x120 box reachable as a derived box?",
                "illustration", "no: not a square", math.isqrt(300) ** 2 != 300,
                "arithmetic on the plan's own figure: it derives squares (§7), so the 300-tile term cannot "
                "come from a variant, and the row above has to say which half of it it derived")
            if art256[2] is not None:
                # The plan's parenthetical: the same variant measured at the *upper* bound —
                # one allocation per character cell, which is what today's renderer does — is
                # the thing §5.1's warning is about. Derived by re-declaring the probe with
                # `glyph_atlas = "per-cell"`, at a budget wide enough to read the number off.
                per_cell_text = wide_text.replace('glyph_atlas = "static"', 'glyph_atlas = "per-cell"')
                wide_facts, fired_wide_pc = derive_probe(
                    _write_spec(tmp, per_cell_text, f"probe-{face_id}-{raster}-per-cell-wide.toml"))
                leg(f"{name}: the same probe measured at the upper bound",
                    f"upper {art256[2]} N", f"{wide_facts.pool_upper} {'N' if wide_facts.pool_upper > 512 else 'Y'}",
                    wide_facts.pool_upper == art256[2] and wide_facts.pool_upper > 512,
                    f"plan §5.1's “(upper {art256[2]:,}) ×” for that row — measured at the bound its own "
                    "warning names (`RegularBackgroundTextRenderer`, one allocation per character cell)")
                tight = LayoutSpec(_write_spec(
                    tmp, text.replace('glyph_atlas = "static"', 'glyph_atlas = "per-cell"'),
                    f"probe-{face_id}-{raster}-per-cell-at-512.toml"))
                try:
                    derive_variant(tight, tight.variants[0])
                    refused = False
                except Refusal as exc:
                    refused = exc.rule == "image-tiles-over-budget"
                leg(f"{name}: that upper bound at 512 is refused, and says which bound",
                    "N", "image-tiles-over-budget" if refused else "did not fire", refused,
                    "plan §5.1's “flags the atlas variant rather than refusing it”, which is why the "
                    "refusal names the bound it is complaining about — see the register row above")

    # The two declared variants, against §5.0's mock rows and §5.1's measured columns.
    for variant_id, facts in facts_by_variant.items():
        variant = spec.variant(variant_id)
        a_variant = variant_id == "A"
        element = list_element_of(facts)
        print()
        print(f"  variant {variant_id}: what the spec declares, against the plan's rows for it")
        region_rows = variant.bands[-1].rows
        leg(f"variant {variant_id}: scene region",
            f"{spec.screen_tiles[0] * spec.tile_px}x{region_rows * spec.tile_px} px",
            f"{facts.region[2]}x{facts.region[3]} px",
            facts.region == (spec.screen_tiles[0], region_rows, spec.screen_tiles[0] * spec.tile_px,
                             region_rows * spec.tile_px)
            and region_rows == (17 if a_variant else 16) and variant.bands[-1].id == "scene",
            f"plan §5.0's {variant_id} row: a {region_rows}-row scene region. The rows are the plan's; "
            "the pixels are this tool's multiplication, which is what §5.0's own comment does")
        leg(f"variant {variant_id}: the declared band stack tiles the screen",
            str(spec.screen_tiles[1]), str(sum(band.rows for band in variant.bands)),
            sum(band.rows for band in variant.bands) == spec.screen_tiles[1],
            "`bands-not-tiling`'s own question asked of the declared stack; the plan describes the stack "
            "row by row and never prints its sum, so the sum is derived here")
        side = 15 if a_variant else 16
        leg(f"variant {variant_id}: the largest art box this variant may draw",
            f"{side * 8} px / {side * side} tiles",
            f"{facts.art_ceiling.width_px if facts.art_ceiling else 0} px / "
            f"{facts.art_ceiling.tiles if facts.art_ceiling else 0} tiles",
            facts.art_ceiling is not None and facts.art_ceiling.side == side
            and facts.art_ceiling.tiles == side * side and facts.pool_image == side * side,
            f"plan §5.0's {variant_id} row. The declared `image_tiles` {variant.image_tiles} is what stops "
            f"the {variant.bands[-1].rows}-row region from holding a bigger square — §5.0's own "
            "scene_region != image_tiles distinction, and the reason the spec's comment says “what stops "
            "both is the pool”")
        leg(f"variant {variant_id}: every legal art box is derived, not hand-listed",
            f"{side} boxes, 1..{side} tiles a side", f"{len(facts.art_boxes)} boxes",
            len(facts.art_boxes) == side and facts.art_boxes[-1] is facts.art_ceiling,
            "§7: the box list is derived from the region and the budget; 2a draws one placeholder at the "
            "largest size that survives every album, and 2b's projection is printed, not claimed")
        list_cells, list_upper = (52, 832) if a_variant else (44, 704)
        face_used = element.metrics.face.file if element else "none"
        leg(f"variant {variant_id}: cells per row in the list",
            str(list_cells), str(element.cells_per_row if element else 0),
            element is not None and element.cells_per_row == list_cells,
            f"plan §5.1's measured row for the face this variant declares its list in: "
            f"{Path(face_used).name if element else 'no list element'}")
        leg(f"variant {variant_id}: text rows in its list region", "8",
            str(element.text_rows if element else 0),
            element is not None and element.text_rows == 8,
            f"plan §5.1's interaction table (“text rows in a 128 px region | 8 rows”). This variant's "
            f"region is {facts.region[3]} px and its list element spans {element.h if element else 0} px "
            f"of it, which at the declared {element.row_px if element else 0} px pitch floors to the same "
            "8 rows: the plan's 128 px figure and this variant's taller region meet at 8, and neither "
            "number is copied into the other")
        list_own_upper = (element.text_rows * element.cells_per_row * element.metrics.tile_rows_per_line
                          if element else 0)
        leg(f"variant {variant_id}: both pool terms for that list element",
            f"upper {list_upper} / cap 188", f"upper {list_own_upper} / cap {facts.text_distinct}",
            list_own_upper == list_upper and facts.text_distinct == 188,
            "plan §5.1's two columns for the face this variant draws its text in: the upper bound (one "
            "allocation per character cell) and the atlas cap (“≤ 188”, the ink-carrying glyphs of the cut "
            "times the tile rows a line box spans). The two are different numbers by R14's argument, so "
            "they are computed by two different paths here — cells x rows x tile-rows, and glyph count x "
            "tile-rows")
        note(f"variant {variant_id}: the same sum across every text element in the variant",
             f"upper {facts.text_upper} / atlas {facts.atlas_tiles}",
             "not the plan's figure and not a disagreement with it: §5.1's columns are per face and per "
             "element, while a variant's total is the sum over all of its text elements — the clock and the "
             "key labels are text too. §5.0's mock row prices that second thing, and it is the number the "
             "budget gate actually compares; printing both is what keeps the two from being confused for "
             "each other")
        if a_variant:
            leg("variant A: title-fit box", "none (art/bar)", "none",
                facts.title_element is None,
                "plan §5.0's A row: a title band carrying no text line. The absence is the thing to "
                "assert — with no declared box this tool must say there is no box rather than borrow a face")
        else:
            box_px = (facts.title_element.spec.x1 - facts.title_element.spec.x0 + 1) * spec.tile_px
            leg("variant B: the title-fit box's width, from the raw declared element",
                f"{box_px} px", f"{facts.title_element.w} px", facts.title_element.w == box_px,
                "spec: B's [[element]] title_text (x0=0..x1=19 = 20 columns), whose comment cites §5.5. "
                "The plan prints no figure for this width on purpose — D9's point is that the box is "
                "declared and measured against, not quoted. §5.0's B mock priced an 80x16 px glyph box, "
                "which is the box the *current* 2a text module draws; this variant declares a 160 px one, "
                "and the fit rule is the same measurement at either width")
            max_advance = facts.title_element.metrics.max_advance_px
            # The measurement itself has no figure in the plan to compare against — that is
            # the point of D9 item 2 — so the leg that is a *check* is the one that tests it
            # against the bound the plan does print: §5.1's tallest-advance column is an upper
            # bound per glyph, so a measured width must never exceed chars x max_advance. If a
            # per-glyph sum ever exceeds the per-glyph maximum, one of the two is wrong.
            for probe_text in ("Bioluminescent", "Bioluminescent Overdriven",
                                "An unreasonably long album title that will not fit anywhere"):
                fits_it, width_px, unwritten, box = facts.title_fit(probe_text)
                bound_px = len(probe_text) * max_advance
                leg(f"variant B: measured width of {probe_text!r} against the plan's per-glyph bound",
                    f"<= {bound_px:.1f} px", f"{width_px:.1f} px", width_px <= bound_px,
                    f"arithmetic on plan §5.1's tallest-advance column ({max_advance} px) times the "
                    f"{len(probe_text)} code points of that title — a bound, not the string's width. The "
                    "plan itself warns that a mean advance is not a capacity bound, so this is the honest "
                    "two-path check: a per-glyph sum that beat the per-glyph maximum would be a measurement bug")
                leg(f"variant B: does {probe_text!r} fit the declared {box} px box?",
                    "measured, not counted", f"{width_px:.1f} px {'fits' if fits_it else 'does not fit'}",
                    fits_it is (width_px <= box) and box == box_px,
                    f"no plan figure for this string, so the leg tests the rule rather than a number: fit "
                    f"is the sum of {Path(facts.title_element.metrics.face.file).name}'s advances against "
                    f"the declared box, and {len(probe_text)} characters is not a measurement of anything. "
                    "The bake prints a title that does not fit rather than refusing it (§5.5: an album "
                    "decision, not a build failure); a host test is what asserts a shipped album fits")
                # The third value `title_fit` returns is *unmapped code points*, not elided
                # ones, so no leg here may call it elision: §5.5's elision happens at draw
                # time in the text module and is a host-test claim. What this layer can
                # check is the precondition under which `unwritten` would stay empty — that
                # the face's cmap covers the title — and it checks it by two paths, because
                # an all-passing probe set proves nothing on its own.
                direct_units, direct_missing = facts.title_element.metrics.measure_text(probe_text)
                leg(f"variant B: every code point of {probe_text!r} is mapped by the title face",
                    "0 unwritten", f"{len(direct_missing)} unwritten",
                    direct_missing == "" and unwritten == direct_missing,
                    f"spec/measurement: {len(set(probe_text))} distinct code points in that title, asked "
                    "of the declared title face twice — once through `title_fit`'s own path ("
                    "`fits` -> `measure_text`) and once through `measure_text` directly, so a glyph missing "
                    "from the cmap would show as a disagreement between the paths before it showed as a "
                    "blank box. The ark ASCII cut this variant declares is what makes the answer yes; a "
                    "title outside it is not elided here, it is unwritten, and the leg below is the "
                    "negative control that keeps this one from being a tautology")
            unmapped_probe = "\u266b Albums"
            _, probe_missing = facts.title_element.metrics.measure_text(unmapped_probe)
            leg("variant B: a code point outside the cmap is reported, not silently zero-width",
                "\u266b unwritten", f"{probe_missing!r} unwritten",
                probe_missing == "\u266b",
                "arithmetic on the same measurement path: a glyph the face does not carry contributes "
                    "nothing to the width and *is* named in the return value, which is what makes the "
                    "mapping leg above a check rather than a pass-by-default. §5.5 keeps the verdict "
                    "about width separate from the verdict about glyphs for exactly this reason")
            # The device's own measurement path, read back out of the generated module: the table
            # written into `src/layout.rs` must produce the *same* verdict as the Python metrics it
            # was generated from, for a string that fits and one that does not. Without this leg the
            # Rust side's `Face::measure` is only ever exercised by a test that shares its table.
            module_text = layout_rs_text(facts)
            title_face_id = facts.title_element.face
            metrics = facts.title_element.metrics
            table = read_advance_table(module_text, title_face_id, "the generated title face")
            for probe, box in (("Bioluminescent 1", facts.title_element.w),
                               ("An unreasonably long album title that will not fit anywhere",
                                facts.title_element.w)):
                rust_fits, rust_px, rust_missing = measure_from_table(
                    table, probe, metrics.raster, metrics.upem, box)
                bake_fits, bake_px, bake_missing = metrics.fits(probe, box)
                leg(f"variant B: the generated advance table reproduces {probe!r}'s verdict",
                    f"{bake_px:.1f} px {'fits' if bake_fits else 'overflows'}",
                    f"{rust_px:.1f} px {'fits' if rust_fits else 'overflows'}",
                    (rust_fits, round(rust_px, 4), rust_missing) == (bake_fits, round(bake_px, 4), bake_missing),
                    "two paths for one verdict: the left number comes from `FontMetrics.fits` (the "
                    f"tracked .ttf's `hmtx`), the right from the {len(table)}-entry table the generator "
                    "wrote into `src/layout.rs`, parsed back out of that file and summed with the "
                    "device's own inequality (`units × raster ≤ box × upem`). This is what makes "
                    "D9's replacement real: the ROM measures the title, it does not count characters. "
                    "The two probes straddle the declared box — a shipped title that fits and one that "
                    "does not — because a leg whose both halves answer `fits` is satisfied by a "
                    "measurement that always returns true, which is the failure a one-sided leg "
                    "would be")
            leg("variant B: the read-back table covers exactly the face's mapped code points",
                f"{metrics.mapped_count} mapped", f"{len(table)} entries",
                len(table) == metrics.mapped_count
                and set(table) == {ord(c) for c in metrics.advance_units},
                "spec/measurement: the generated table is not allowed to grow or lose a code point "
                "between the font and the device — a missing entry would show as `unwritten` at "
                "runtime and a spurious one would be a glyph this face does not have, and both are "
                "invisible in a generated file a reviewer reads past")

            # -- §5.5's one-line elision, measured against that same declared box -------
            #
            # PR-1 deliberately left this half unpaid (its own comment here said so), so these
            # legs are 2a PR-(2)'s. The rule is stated in §5.5 with two parts — "cut at the last
            # whole glyph that fits plus an ellipsis", and "the track number is never cut" — and
            # each gets a leg that could actually fail. The first is checked by *maximality*, not
            # by the result fitting: an elision that cut two glyphs early also fits its box, and a
            # leg that only checks that would be satisfied by it. The second is checked by asking
            # for a protected prefix and reading it back out of the answer.
            box_px = facts.title_element.w
            over_long = ("Bioluminescent Overdriven: An Unreasonably Long Album Title That "
                         "Will Not Fit This Box")
            renders_whole, whole_short = facts.title_render("Bioluminescent")
            leg("variant B: a title that fits is returned whole, marker untouched",
                "'Bioluminescent' unchanged", f"{'unchanged' if whole_short else 'elided'}",
                renders_whole == "Bioluminescent" and whole_short,
                f"arithmetic on the declared {box_px} px box: that title measures "
                f"{metrics.width_px(renders_whole)[0]:.0f} px, which is inside it, so the elision "
                "must be the identity on it. The fixture's shipped titles are all in this class, "
                "which is why the over-long probe below is synthetic — §13's AP-3 row calls that "
                "out for this row (`title-fit is 2a's box with 2b's fixture`)")
            rendered, whole = facts.title_render(over_long)
            cut_units = metrics.measure_text(rendered)[0]
            leg("variant B: the over-long title comes back elided, and the elided string fits",
                f"<= {box_px} px", f"{metrics.width_px(rendered)[0]:.0f} px", rendered.endswith(ELLIPSIS)
                and metrics.fits_units(cut_units, box_px) and not whole,
                f"arithmetic on the same measurement path: {over_long!r} measures "
                f"{metrics.width_px(over_long)[0]:.0f} px against a {box_px} px box, and the elided "
                "rendering must come in under it with the marker appended — the box is the declared "
                "one (§5.0's element span), not a limit this tool invented (D9's whole point)")
            prefix = rendered[:-len(ELLIPSIS)]
            one_more = prefix + over_long[len(prefix)] + ELLIPSIS
            leg("variant B: the cut is at the last whole glyph that fits, not an earlier one",
                "one more glyph must not fit", f"+{over_long[len(prefix)]!r} -> "
                f"{metrics.width_px(one_more)[0]:.0f} px", not metrics.fits_units(
                    metrics.measure_text(one_more)[0], box_px),
                "the maximality half of §5.5's sentence, checked by measuring the string that the "
                "rule must have rejected: the same cut with one more glyph of the original added. "
                "A leg that only checked that the answer fits is satisfied by an elision that gave "
                "up early; this one is not")
            marker_units = [metrics.advance_units.get(c) for c in ELLIPSIS]
            leg("variant B: the marker is three ASCII periods, and this face carries every one of them",
                "'...' all mapped", f"{ELLIPSIS!r} advances {marker_units}",
                ELLIPSIS == "..." and all(u is not None for u in marker_units),
                "plan §5.5a, which rules this marker rather than U+2026 because a real ellipsis is "
                "a glyph the atlas has to carry: +1 glyph x 2 tile rows = 190 tiles and a distinct "
                "pool cap of 190, moving §5.1's 444/488 to 446/490. Measured here for a second "
                f"reason that figure does not cover: {Path(metrics.face.file).name} has no U+2026 in "
                "its cmap at all, so a real ellipsis at this title face would be *unwritten* as well "
                "as expensive — the leg below is that measurement")
            _, ellipsis_missing = metrics.measure_text("\u2026")
            leg("variant B: the real ellipsis would not draw at this face even if it were paid for",
                "\u2026 unwritten", f"{ellipsis_missing!r} unwritten", ellipsis_missing == "\u2026",
                "arithmetic on the read-back of the same cmap the device is given: the declared "
                "title face is a latin-ASCII cut, and U+2026 is outside it. §5.5a's argument for "
                "three periods is stated in tiles; this is the same answer in glyphs, from the file "
                "rather than from the argument — and the reason the marker must never be written as "
                "a single character in a source file, a config, or a generated string")
            keep = 5
            numbered = f"01 - {over_long}"
            renders_numbered, _ = facts.title_render(numbered, keep=keep)
            leg("variant B: the protected prefix survives the cut (§5.5: the track number is never cut)",
                f"first {keep} code points kept", f"{renders_numbered[:keep]!r} kept",
                renders_numbered.startswith(numbered[:keep]) and renders_numbered.endswith(ELLIPSIS)
                and len(renders_numbered) < len(numbered)
                and metrics.fits_units(metrics.measure_text(renders_numbered)[0], box_px),
                "§5.5's sentence verbatim — \u201cthe track number is never cut, because `NN \u00b7` is the "
                "part a listener uses to ask for the song\u201d — exercised as a `keep` argument, which is "
                "what that sentence becomes in code. 2a's title band passes 0, because `meta.rs` "
                "stores the folded name with no number on it; the scene that composes a numbered row "
                "(2b's list) passes its own prefix length, and this is the leg that says the "
                "mechanism is there for it to use")
            leg("variant B: the separator §5.5's example uses is not a glyph this title face carries",
                "\u00b7 unwritten", f"{metrics.measure_text('\u00b7')[1]!r} unwritten",
                metrics.measure_text("\u00b7")[1] == "\u00b7",
                "a fact about the row above, not a bug in it: §5.5 names `NN \u00b7` with a middle dot, and "
                f"{Path(metrics.face.file).name}'s latin-ASCII cut does not carry U+00B7 (its cmap "
                "stops at U+007E). A scene that composes a numbered row must therefore use an ASCII "
                "separator or name a face that carries the dot; the prefix leg above uses `-` for "
                "exactly that reason. 2b owns the choice, and this leg is what stops it being made "
                "by accident — an unwritten separator draws nothing and changes no width")
            never_refused = agree("a 4,000-character title at B's declared box",
                                  lambda: facts.title_render("x" * 4000))
            leg("variant B: no title, however long, is a refusal at a box this variant really declares",
                "elided, never refused", "elided" if never_refused else "refused", never_refused,
                "the negative direction of §9.0's `title-fit` row: the refusal's input is a box, not "
                "a string, and the register leg that fires it narrows a box to one tile column. "
                "Without this leg the register row would be satisfied by a tool that refuses every "
                "title it has never seen")
        bar_box_px = ((facts.bar_element.spec.x1 - facts.bar_element.spec.x0 + 1) * spec.tile_px
                      if facts.bar_element else 0)
        if a_variant:
            leg("variant A: bar grid as declared vs §6's starting default",
                "18 / 72 px / 4 px", f"{variant.bar_cells} / {bar_box_px} px / {facts.bar_cell_px} px",
                variant.bar_cells == 18 and bar_box_px == 72 and facts.bar_cell_px == 4,
                "plan §6, which names 18 cells in 72 px as A's starting default; the 72 px is what A's "
                "title band element spans")
        else:
            leg("variant B: bar grid from the declared box",
                f"{bar_box_px} px / {variant.bar_cells} cells",
                f"{facts.bar_cell_px} px per cell",
                facts.bar_element is not None and facts.bar_px == bar_box_px
                and bar_box_px == 80 and facts.bar_px % variant.bar_cells == 0 and facts.bar_cell_px == 1,
                "spec: B's [[element]] bar box (x0=20..x1=29 of the title band's lower row = 10 columns = "
                "80 px) and `bar_cells = 80`. The plan quotes no cell count for B — it quotes the floor "
                "and A's default — so this row's expected value comes from the raw element and the "
                "generator's rule that a cell must be a whole pixel. That rule is what turned this "
                "field over: the spec used to say 30 against the same 80 px box and was refused")
        leg(f"variant {variant_id}: bar grid at or above §6's floor", ">= 16", str(variant.bar_cells),
            variant.bar_cells >= BAR_CELLS_FLOOR,
            "plan §6's floor of 16 cells, whose stated reason is precision rather than pixels "
            "(6.2% of the track per +-1 cell)")
        # Two paths for the pattern-tile count. `_pattern_tiles` takes the reachable
        # residues of a cell step modulo the tile; this renders the bar at every fill
        # position and collects the partial tiles that actually appear in a row of them.
        # They agree only if the residue argument describes what gets drawn.
        rendered = set()
        for filled in range(variant.bar_cells + 1):
            for start in range(0, facts.bar_px, spec.tile_px):
                lit = max(0, min(spec.tile_px, filled * facts.bar_cell_px - start))
                if 0 < lit < spec.tile_px:
                    rendered.add("#" * lit + "." * (spec.tile_px - lit))
        leg(f"variant {variant_id}: partial-fill pattern tiles, counted two ways",
            f"{len(rendered)} partial + empty + full", f"{facts.bar_pattern_tiles} derived",
            facts.bar_pattern_tiles == len(rendered) + 2,
            "arithmetic: a row of the bar rendered cell by cell can only show the partial fills its own "
            f"cell step can produce, so the distinct tiles are the partials that appear ({len(rendered)}) "
            "plus the empty and full tiles any bar needs. Counted twice on purpose — a count taken from "
            "the same residues the generator reports would be one path agreeing with itself")
        if a_variant:
            leg("variant A: §6's pattern-tile figure, as the document now states it",
                "3 (2 residues + the full tile)", str(facts.bar_pattern_tiles),
                facts.bar_pattern_tiles == 3,
                "plan §6 as corrected on 2026-11-20: it now states the rule — the residues a cell step "
                "reaches inside an 8 px tile, plus the full tile — and the figure that rule gives for A's "
                "4 px cells, in place of the earlier “~5 extra pattern tiles”. That correction *is* the "
                "disagreement this leg used to record: the estimate was a guess at “a handful”, and a 4 px "
                "step reaches only two interior offsets in an 8 px tile, so the document moved to the "
                "derived figure the way §5.1's table carries its method — not this row keeping a rounder "
                "number alive")
        else:
            note(f"variant {variant_id}: pattern tiles at 1 px cells", str(facts.bar_pattern_tiles),
                 "no plan figure for B, and none needed: 1 px cells make every residue inside an 8 px tile "
                 "reachable, so the same rule gives 8 + 1. Printed to show the derivation runs on both "
                 "grids, not only on the one the plan priced")
        leg(f"variant {variant_id}: the chrome term, declared and derived",
            f"declared {variant.chrome_art_tiles}", f"derived {facts.chrome_derived}",
            facts.chrome_derived == variant.chrome_art_tiles,
            "two paths for one number: the spec declares `chrome_art_tiles` with its enumeration in a "
            "comment (§5.1's band backdrops + the region's opaque backing + §5.3's key slots, plus the "
            "start slot's play/pause pair), and the generator counts the same things from the declared "
            "bands, item cells and the play/pause pair")
        leg(f"variant {variant_id}: §4.1's chrome items",
            "3 items, in ring order", f"{len(variant.item_list)} declared, {len(facts.item_slots)} inside their slots",
            len(variant.item_list) == 3 and len(facts.item_slots) == 3
            and [item.id for item in variant.item_list] == ["previous", "play_pause", "next"],
            "ALBUM-UI.md §4.1 (ruled 2026-11-28): the ring is exactly `previous`, `play_pause`, `next`. "
            "Each item's cell must land inside a declared art element, which is what the second number "
            "counts; it is also the second path for the chrome term above")

    # --- the bar grid's flow: declared -> reciprocals -> ALBM1 -> generated module ---
    print()
    print("  the bar grid's whole flow (D9 item 1): one declared number, three artifacts that must carry it")
    n_samples = 1_966_080
    for variant_id, facts in facts_by_variant.items():
        variant = spec.variant(variant_id)
        cells = variant.bar_cells
        recip = bar_recip(n_samples, cells)
        leg(f"variant {variant_id}: reciprocal for a 120 s track fits a u32",
            "yes", str(recip), 0 <= recip < 2**32,
            f"arithmetic on the declared grid: ({cells} << 32) // {n_samples} — 120 s at the product rate, "
            "an arithmetic stand-in for a real album's track. The reciprocal is a property of a grid *and* "
            "a length, which is why it is per track and the grid is declared once (§6)")
        blob = build_albm1(
            "Bioluminescent", "unknown", 2026, 1,
            [{
                "start_sample": 0, "n_samples": n_samples, "recip": recip, "asset_off": 0,
                "asset_len": 0, "frames": 0, "max_fixed_order": 2, "backend": 1,
                "cost_ceiling_permille": 0, "title": "Self Test 1", "artist": "unknown",
                "fnv": fnv1a32_parts(b""),
            }],
            b"", bar_cells=cells,
        )
        carried = bar_albm1_value(blob)
        module = read_layout_module_text(layout_rs_text(facts), f"generated module for variant {variant_id}")
        leg(f"variant {variant_id}: the ALBM1 header carries the declared grid",
            str(cells), str(carried), carried == cells,
            "declared -> `build_albm1(..., bar_cells=)` -> the u32 at header offset 12 -> read back out of "
            "the bytes, which is the only way the pack half of `bar-cells-disagree` can be checked here")
        leg(f"variant {variant_id}: the generated src/layout.rs declares the same grid",
            str(cells), str(module["BAR_CELLS"]), int(module["BAR_CELLS"]) == cells,
            "the same declared number as it reaches the generated Rust module — and the module is read back, "
            "because a file this tool wrote itself is exactly the sort of thing it should not trust")
        leg(f"variant {variant_id}: declared / pack / module agree",
            "agree", "agree",
            agree(f"assert_bar_grid_agrees({cells}, {carried}, {module['BAR_CELLS']})",
                  lambda cells=cells, carried=carried, module=module: assert_bar_grid_agrees(
                      cells, carried, int(module["BAR_CELLS"]), f"variant {variant_id}")),
            "`bar-cells-disagree` in the negative — the three-way check passes on the real spec. The "
            "negative control that makes that mean anything is the register row above, where three "
            "different numbers do get refused by name")
        if variant_id != "A":
            owned = nodiv_grid_constant()
            leg("the shared crate must not own a bar grid as a constant",
                "no such constant", f"nodiv.rs declares BAR_CELLS = {owned}" if owned is not None else "none",
                owned is None,
                "D9 item 1, stated where it can actually be checked. `crates/gba-playback/src/nodiv.rs` "
                "carried `BAR_CELLS = 32` until 2a PR-1, and `meta::parse` validated a manifest against it; "
                "the grids this spec declares are 18 and 80, so that constant was only ever a third "
                "opinion. It is gone and the boot check compares a manifest against the generated module "
                "instead — this leg is the guard that keeps it gone, and §6 keeps the boot check as the "
                "hardware backstop, so it stays")
            leg("and neither artifact this tool writes carries the old value",
                "not 32", str(carried), carried != 32 and int(module["BAR_CELLS"]) != 32,
                "the same claim about the two artifacts under test: 80 is B's grid, and nothing in this "
                "build should be able to produce 32 by default")
        if variant_id == "A":
            leg("the fine grid's worked example still computes with the grid as an input",
                "32-cell example", "grid-parameterised",
                bar_recip(12_582_912, 32) == (32 << 32) // 12_582_912
                and bar_recip(12_582_912, 80) == (80 << 32) // 12_582_912,
                "not a quoted figure: the same function answers for any declared grid, so a reader can "
                "re-run §6's arithmetic at 32 cells without that grid being anybody's product choice")
        for n, want_refused in ((1, True), (cells, True), (cells + 1, False)):
            # `bar_recip` refuses at that boundary instead of returning a value past u32, so
            # the thing this leg can observe is the refusal *by id* — the arithmetic form
            # (`>= 2**32`) is unreachable code below the guard, and a leg written on it would
            # be checking a branch that never runs.
            try:
                bar_recip(n, cells)
            except Refusal as exc:
                rule = exc.rule
            else:
                rule = None
            leg(f"variant {variant_id}: {n} sample(s) against a {cells}-cell grid",
                "refused by id" if want_refused else "packs",
                rule or "packs",
                rule == "bar-reciprocal" if want_refused else rule is None,
                "arithmetic: at exactly {c} samples floor(2^32 x {c} / n) is 2^32, one past ALBM1's u32 "
                "recip field, and below that larger still — so a track no longer than the grid cannot be "
                "given a reciprocal at all, and `build_albm1` would raise a bare `struct.error` instead. "
                "Not a plan figure: a consequence of grids this fine (1 px cells), and the reason the "
                "reciprocal is refused before the bytes are written rather than caught at boot".format(c=cells))

    # --- where a character-count box must no longer be ----------------------------
    print()
    print("  D9 item 2: no character-count box may own a fit — in the product, or in its tests")
    hits = _banned_box_hits(BANNED_SEARCH_PRODUCT)
    leg("none of the four retired character-count names survives in the product's own code",
        "none", f"{len(hits)} hit(s)", not hits,
        "§5.5's ruling, quoted: “every text element's fit box now comes from the variant's declared "
        "*span* (a pixel width — §5.0) and the face's real metrics, and the bake tool still prints any "
        "title that will not fit its box”. D9 is the record of the three copies that rule removed — this "
        "file's old prose, the `chars().count() <= 28` host guard, and `TITLE_BOX_MAX = 28`. Searched over "
        "`scripts/` and the two `src/` trees with literals and comments blanked first: the sentences that "
        "retire the old name — this tool's own list of banned strings, the generated module's doc comment "
        "saying those names are gone — would otherwise each count as a hit, and a grep that reports its "
        "own wording is quoting itself")
    for hit in hits:
        print(f"      {hit}")
    test_hits = _banned_box_hits(BANNED_SEARCH_TESTS)
    leg("and the host tests do not re-establish one either",
        "none", f"{len(test_hits)} hit(s)", not test_hits,
        "the same strings, looked for in `examples/album_player/tests`: a test asserting "
        "`chars().count() <= 28` puts the retired box back as the thing a build is checked against, "
        "which is how a number meant to die becomes load-bearing again. D9 item 2's copy of the number "
        "was exactly this test's guard; the fixture's title test now sits on the measured side — the "
        "declared box in the generated layout module, against the declared face's advances — and this "
        "leg is the guard that it stays there")
    for hit in test_hits:
        print(f"      {hit}")

    # --- the faces themselves: provenance, not folklore ---------------------------
    print()
    print("  every metric above came from a file: the declared faces have to be tracked and reproducible")
    for face in spec.faces:
        tracked = git_tracked(face.path())
        leg(f"{Path(face.file).name}: tracked in git", "yes", "yes" if tracked else "no", tracked,
            "§9.0's `face-not-resolvable` row: the question is `git ls-files --error-unmatch`, not a proxy "
            "for it. A face that exists only on this machine is a build artifact that escaped, and this "
            "tree has been bitten by exactly that once")
        for lic in face.licence_paths():
            lic_tracked = git_tracked(lic)
            leg(f"{Path(face.file).name}: licence {lic.relative_to(REPO)}", "yes",
                "yes" if lic_tracked else "no", lic_tracked,
                "§5.5's licence rows: a face may not be used without the licence it ships with, and the "
                "spec's `licence` rows are the only place that says where it came from")
        if face.parent:
            parent = Path(face.parent) if Path(face.parent).is_absolute() else REPO / Path(face.parent)
            parent_tracked = git_tracked(parent)
            leg(f"{Path(face.file).name}: declared parent {Path(face.parent).name} is tracked",
                "yes", "yes" if parent_tracked else "no", parent_tracked,
                "the `parent` row is a claim about provenance, so it has to be checkable by anyone who "
                "clones the tree")
            if parent_tracked:
                same, detail = subset_reproduces(face)
                leg(f"{Path(face.file).name}: regenerable from that parent",
                    "byte-identical", "byte-identical" if same else f"differs ({detail})", same,
                    "§5.5a's step 1 is a `pyftsubset` cut of a tracked parent. The codepoints re-subset "
                    "with are the ones the tracked cut itself maps, so nothing about the command is "
                    "assumed; if the bytes did not match, the tracked file would be a file whose "
                    "provenance nobody can check")
            else:
                note(f"{Path(face.file).name}: no parent to check", "skipped",
                     "the declared parent is not tracked, so the cut's provenance is a claim in a README "
                     "rather than something this tool can re-run")
        else:
            note(f"{Path(face.file).name}: declared as the tracked asset itself", "no parent row",
                 "the spec says so out loud: this cut came from an upstream release, and the tree does not "
                 "carry a parent file to re-run the subset against. That is also why §5.5 rules it "
                 "non-product: its chain of provenance stops at a download")

    # --- 2b PR-(2): the measured terms are in the report, and said out loud ---------
    #
    # The render probe measured L1-L4; this leg is the pipeline's promise that the
    # numbers arrived and are labelled as measurements rather than as arithmetic
    # that happens to look precise. It reads the *rendered report*, not the
    # constants, because a constant nobody emits is not a report.
    print()
    print("  2b PR-(2): AP-3b's measured terms are in the report, tagged and sourced")
    report = report_text(spec, list(facts_by_variant.values()))
    leg("the report carries a [measurement render] block",
        "present", "present" if "[measurement render]" in report else "absent",
        "[measurement render]" in report,
        "2b PR-(2): the folds a coefficient came from belong in the machine-readable artifact, "
        "not only in the probe's README")
    leg("that block names the instrument and the date",
        "render_probe_at=", "render_probe_at=" if "render_probe_at=" in report else "absent",
        "render_probe_at=" in report,
        "an un-attributed cycle number is the thing §5.1's measured table exists to avoid; the "
        "probe's README and this line have to say mGBA vs the cart")
    leg("the bar-cell term is `measured`, not `arithmetic`",
        "measured", "measured" if "cycles_bar_cell_tag=measured" in report else "arithmetic",
        "cycles_bar_cell_tag=measured" in report,
        "AP-3b L1 measured one changed bar cell at the app's cadence; PR-(2) is where that tag "
        "flips (`cycles_block`'s docstring said so before the measurement existed)")
    leg("the clock-digit term is `measured` too",
        "measured", "measured" if "cycles_clock_digit_tag=measured" in report else "arithmetic",
        "cycles_clock_digit_tag=measured" in report,
        "AP-3b L1's two-tile-row leg; the clock is the element R1b's hardware defect was about, so "
        "it is not left as an estimate")
    leg("the scene switch is measured, and no longer an excluded term",
        "measured / absent",
        ("measured / absent"
         if "cycles_scene_switch_tag=measured" in report
         and "cycles_excluded_scene_switch_term" not in report
         else "still excluded"),
        "cycles_scene_switch_tag=measured" in report
        and "cycles_excluded_scene_switch_term" not in report,
        "AP-3b L3: the priority store is 73 c and the commit is ~212,000 c — an event price, not "
        "the 'tens of cycles' §5.1 assumed. Keeping the excluded line beside the measured one "
        "would let two answers stand at once")
    leg("the pool leg's shared-slot evidence is in the report",
        f"max_refs>{1}", f"max_refs={MEASURED_POOL_MAX_REFS}",
        MEASURED_POOL_MAX_REFS > 1 and MEASURED_POOL_DISTINCT <= MEASURED_POOL_SLOTS,
        "AP-3b L4: refs are cell references and distinct are live slots; a per-cell fallback reads "
        "distinct == refs, which is the failure mode a total-only check cannot see")
    leg("the measured pool stand-up fits the 512-slot regular pool",
        f"<={MEASURED_POOL_SLOTS}", str(MEASURED_POOL_DISTINCT),
        MEASURED_POOL_DISTINCT <= MEASURED_POOL_SLOTS,
        "art 256 + atlas 188 + icons 16 = 460, read back from the maps by the ROM rather than "
        "summed here; R14's panic is what an over-fill would find instead")
    leg("the coefficient the arithmetic terms use is L2's, not AP-0's upload leg",
        "L2 per-cell", f"{CYCLE_PER_TILE_LIVE} c",
        CYCLE_PER_TILE_LIVE == MEASURED_REGION_PER_CELL_LIVE,
        "the title-line and region terms multiply by it; the probe measured the app's repaint "
        "shape, and the arithmetic terms say so in their own `_source` line")

    # --- 2b PR-(4), Decision B: the album's box is the audited image term -----------------
    print()
    print("  2b PR-(4): selecting a smaller album box lowers the audited pool term")
    selected = derive_variant(spec, spec.variants[0])
    ceiling = selected.art_ceiling.tiles if selected.art_ceiling else 0
    before = selected.pool_distinct
    selected.select_image(144)  # 96x96 = 12x12 tiles
    leg("a 96x96 box moves the image term off the ceiling and the sum with it",
        f"{before - (ceiling - 144)}", f"{selected.pool_distinct}",
        selected.pool_distinct == before - (ceiling - 144),
        "Decision B (2b PR-(4)): the image term is the selected box, and `assets.rs` carries "
        "the selected `POOL_IMAGE`/`POOL_DISTINCT` while `layout.rs` keeps the variant's ceiling "
        "(`POOL_UPPER`), so a variant module stays album-independent")

    # --- §8.1 R3: the backdrop is a term in the same album pool, and past the budget it refuses ---
    print()
    print("  §8.1 R3: the backdrop joins the album pool sum, and an album it does not fit is refused")
    product = next(v for v in spec.variants if v.product)
    fits = derive_variant(spec, product)
    fits.select_image(fits.art_ceiling.tiles if fits.art_ceiling else 0)
    base = fits.pool_distinct
    pirate = album_backdrop.load("pirate-bg", fits.region[1])
    fits.select_backdrop("pirate-bg", pirate["tiles"])
    leg("pirate-bg at the largest cover box fits the product variant's pool",
        f"<={product.tile_budget}", f"{fits.pool_distinct} = {base} + {pirate['tiles']}",
        fits.pool_distinct == base + pirate["tiles"] <= product.tile_budget,
        "the test album's own sum: cover 256 + text 188 + chrome 4 + meter 15 + bar 9 + backdrop 34; "
        "the margin is the 6 slots left (2 before CHROME-ART-3 took the item drawings out of the BG "
        "chrome term), which is why the refusal below exists")
    over = derive_variant(spec, product)
    over.select_image(over.art_ceiling.tiles if over.art_ceiling else 0)
    spare = product.tile_budget - over.pool_distinct
    try:
        over.select_backdrop("one-too-many", spare + 1)
        refused = ""
    except Refusal as exc:
        refused = exc.rule
    leg("a backdrop one tile past the budget is refused by name",
        "backdrop-tiles-over-budget", refused or "accepted",
        refused == "backdrop-tiles-over-budget" and over.pool_backdrop == 0,
        "the album does not bake; the remedy (a smaller box, a simpler picture, no backdrop) is the "
        "album's choice")

    print()
    if failures:
        print(f"SELF-TEST FAILED: {len(failures)} leg(s)")
        for failure in failures:
            print(f"  {failure}")
        return 1
    print(f"SELF-TEST PASS: {len(fired)} refusal ids watched fire, {legs} reproduction legs agree, and "
          "the arithmetic this tool runs is the arithmetic the plan prints.")
    print("  note: `meta::parse`'s boot-time bar check is the same row's other half and is asserted in")
    print("  Rust — `make album-layout-test` runs this and that together, because a Python tool cannot")
    print("  exercise a ROM that has to refuse (§6, §9.0).")
    return 0
# --- self-test --------------------------------------------------------------


def _write_config(
    path: Path, *, clock: str | None = "c16384", year: str = "2026", sections: str = "",
    out_extra: str = "", album_extra: str = "", track_extra: str = "",
    track_file: str = "assets/sound/bioluminescent.wav",
) -> Path:
    path.parent.mkdir(parents=True, exist_ok=True)
    clock_line = f'clock      = "{clock}"\n' if clock is not None else ""
    path.write_text(
        f"""{sections}
[album]
title  = "Self Test"
artist = "album_bake"
year   = {year}
{album_extra}
[out]
backend    = "flac"
{clock_line}{out_extra}cart_bytes = 33554432

[[track]]
file  = "{track_file}"
title = "Self Test 1"
{track_extra}""",
        encoding="utf-8",
    )
    return path


def _test_wav(path: Path, seconds: float = 1.0) -> Path:
    """A deterministic product-profile WAV: 16,384 Hz, stereo, 16-bit.

    Three simultaneous tones, not one: a single sine is cheap enough for libFLAC
    to encode with a short FIXED predictor, and this file exists to be an input
    only an LPC frame can carry (the self-test's refusal (b) needs one).
    """
    import math
    import wave

    frames = int(seconds * PRODUCT_CLOCK_HZ)
    samples = bytearray()
    for index in range(frames):
        t = index / PRODUCT_CLOCK_HZ
        value = int(
            9_000 * math.sin(2 * math.pi * 220.0 * t)
            + 6_000 * math.sin(2 * math.pi * 331.0 * t + 1.1)
            + 4_000 * math.sin(2 * math.pi * 587.0 * t + 2.2)
        )
        samples += struct.pack("<hh", value, value)
    with wave.open(str(path), "wb") as handle:
        handle.setnchannels(2)
        handle.setsampwidth(2)
        handle.setframerate(PRODUCT_CLOCK_HZ)
        handle.writeframes(bytes(samples))
    return path


def _fake_albm1_assets() -> tuple[bytes, bytes]:
    """Two tracks' worth of arbitrary blob bytes, for the audit round trip.

    The audit is about `ALBM1`'s structure; what a backend's container says is
    the adapter's business in Phase 3, so these bytes only have to be distinct.
    """
    return b"GAFP-fake-blob-0", b"GAFP-fake-blob-1"


def self_test() -> int:
    """Exercise all four refusals and the audit, with no repo state required."""
    failures = 0

    def check(name: str, fn) -> None:
        nonlocal failures
        try:
            fn()
        except (Refusal, AssertionError) as exc:
            failures += 1
            print(f"FAIL {name}: {exc}")
        else:
            print(f"PASS {name}")

    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)

        def clock_must_be_declared() -> None:
            # Q22 rule 4, made real: a config that names no clock is refused rather than
            # quietly baked at the default. This is the leg that keeps "defaults are
            # allowed" from meaning "the tool supplies the rate".
            album = _write_config(root / "clock" / "album.toml", clock=None)
            try:
                bake(album)
            except Refusal as exc:
                assert exc.rule == "clock-missing", f"expected 'clock-missing', got {exc.rule!r}"
                print(f"  refused — {exc.rule}: {exc.detail}")
            else:
                raise AssertionError("a config with no [out] clock was accepted")
            assert not (root / "clock" / "assets").exists(), "a refused bake wrote assets"
            assert not (root / "clock" / "src").exists(), "a refused bake wrote a pin module"

        def undeclared_clock_profile_refused() -> None:
            album = _write_config(root / "profile" / "album.toml", clock="c44100")
            try:
                bake(album)
            except Refusal as exc:
                assert exc.rule == "clock-unknown", f"expected 'clock-unknown', got {exc.rule!r}"
                print(f"  refused — {exc.rule}: {exc.detail}")
            else:
                raise AssertionError("a clock no profile declares was accepted")

        def clock_not_admissible_refused() -> None:
            # The pairing refusal: a declared profile, a chain that has never run at it.
            # Note what the message does not do — it does not substitute the clock it
            # thinks was meant (Q22 rule 5).
            album = _write_config(root / "pairing" / "album.toml", clock="c32768")
            try:
                bake(album)
            except Refusal as exc:
                assert exc.rule == "clock-not-admissible", (
                    f"expected 'clock-not-admissible', got {exc.rule!r}"
                )
                print(f"  refused — {exc.rule}: {exc.detail}")
            else:
                raise AssertionError("a chain at an unmeasured clock was accepted")

        def per_codec_clock_table() -> None:
            # W3.5: one album.toml, both codecs. The table names each codec's clock, `--backend`
            # selects which one a bake produces, and a codec the table does not name is refused
            # exactly as a config with no clock is — the table is a declaration, not a default.
            table = 'clock      = { uli2 = "c32768", flac = "c16384" }\n'
            album = _write_config(root / "table" / "album.toml", clock=None, out_extra=table)
            assert Config(album).clock == "c16384", "[out] backend = flac selects the flac entry"
            assert Config(album, "uli2").clock == "c32768", "--backend uli2 selects the uli2 entry"
            assert Config(album, "uli2").backend == "uli2", "--backend overrides [out] backend"
            cases = [
                # (out lines, --backend, rule)
                ('clock      = { flac = "c16384" }\n', "uli2", "clock-missing"),
                ('clock      = "c16384"\n', "uli2", "clock-missing"),
                ('clock      = { uli2 = "c16384", flac = "c16384" }\n', None, "clock-not-admissible"),
                ('clock      = { uli2 = "c44100", flac = "c16384" }\n', None, "clock-unknown"),
                ('clock      = { opus = "c32768", flac = "c16384" }\n', None, "backend"),
            ]
            for index, (line, backend, rule) in enumerate(cases):
                album = _write_config(root / "table" / f"{index}" / "album.toml", clock=None, out_extra=line)
                try:
                    Config(album, backend)
                except Refusal as exc:
                    assert exc.rule == rule, f"{line.strip()} --backend {backend}: expected {rule!r}, got {exc.rule!r}"
                    print(f"  refused — {exc.rule}: {exc.detail}")
                else:
                    raise AssertionError(f"{line.strip()} --backend {backend} was accepted")

        def uli2_density_is_bounded_and_estimated() -> None:
            # RB-2: `[out] uli2_kbps` lowers the ULI2 encode density. Absent, the product density
            # (the bake is byte-for-byte what it was); above it or below the floor, refused by name.
            table = 'clock      = { uli2 = "c32768", flac = "c16384" }\n'
            album = _write_config(root / "kbps" / "album.toml", clock=None, out_extra=table)
            plain = Config(album, "uli2")
            assert plain.uli2_kbps is None and plain.uli2_bytes_per_second == ULI2_BYTES_PER_SECOND
            album = _write_config(root / "kbps" / "80" / "album.toml", clock=None,
                                  out_extra=table + "uli2_kbps  = 80\n")
            lowered = Config(album, "uli2")
            assert lowered.uli2_bytes_per_second == 10_000, lowered.uli2_bytes_per_second
            assert Config(album, "flac").uli2_kbps == 80, "the FLAC arm checks the key and reads nothing from it"
            for line, rule in (("uli2_kbps  = 102\n", "uli2-kbps-above-product"),
                               ("uli2_kbps  = 31\n", "uli2-kbps-below-floor"),
                               ("uli2_kbps  = 80.5\n", "config")):
                album = _write_config(root / "kbps" / rule / "album.toml", clock=None, out_extra=table + line)
                try:
                    Config(album, "uli2")
                except Refusal as exc:
                    assert exc.rule == rule, f"{line.strip()}: expected {rule!r}, got {exc.rule!r}"
                    print(f"  refused — {exc.rule}: {exc.detail.split(': ', 1)[-1][:90]}")
                else:
                    raise AssertionError(f"{line.strip()} was accepted")
            # The estimate's arithmetic: the encoder's budget for the album, and the highest whole
            # kbit/s that fits is one that `fit_estimate` itself then says fits.
            _spec, _variant, facts = layout_for(lowered.layout_variant, chrome_skin=lowered.layout_chrome)
            hour = [lowered.rate_hz * 3600]
            est = fit_estimate(plain, facts, hour)
            assert est["audio_bytes"] == uli2_budget(hour[0], ULI2_BYTES_PER_SECOND, plain.rate_hz)
            assert not est["fits"] and not est["product_fits"] and est["fit_kbps"] is not None, est
            plain.uli2_bytes_per_second = est["fit_kbps"] * ULI2_KBPS_BYTES
            assert fit_estimate(plain, facts, hour)["fits"], "the offered density does not fit"
            plain.uli2_bytes_per_second = (est["fit_kbps"] + 1) * ULI2_KBPS_BYTES
            assert not fit_estimate(plain, facts, hour)["fits"], "a higher density than offered also fits"
            assert fit_estimate(plain, facts, [lowered.rate_hz * 4 * 3600])["fit_kbps"] is None, \
                "four hours fits at no density the key accepts"
            print(f"  an hour of audio: {est['total_bytes']} B at the product density; uli2_kbps = "
                  f"{est['fit_kbps']} is the highest that fits")

        def rate_hz_key_refused() -> None:
            album = _write_config(
                root / "ratekey" / "album.toml", out_extra="rate_hz    = 16384\n"
            )
            try:
                bake(album)
            except Refusal as exc:
                assert exc.rule == "clock-rate-key", f"expected 'clock-rate-key', got {exc.rule!r}"
                print(f"  refused — {exc.rule}: {exc.detail}")
            else:
                raise AssertionError("[out] rate_hz was accepted as a clock declaration")

        def play_at_end_is_declared() -> None:
            # `END` (ALBUM-UI.md §7.5): `restart` unless the config asks for the verdict, and any
            # other value or key is refused by name rather than read as the default.
            plain = _write_config(root / "atend" / "plain" / "album.toml")
            assert Config(plain).at_end == "restart", "an album with no [play] restarts"
            verdict = _write_config(root / "atend" / "verdict" / "album.toml",
                                    sections='[play]\nat_end = "verdict"\n')
            assert Config(verdict).at_end == "verdict", "[play] at_end = \"verdict\" is read"
            cases = [
                ('[play]\nat_end = "repeat"\n', "play-at-end-unknown"),
                ('[play]\nat_end = "verdict"\nloop = true\n', "config"),
            ]
            for index, (section, rule) in enumerate(cases):
                album = _write_config(root / "atend" / f"{index}" / "album.toml", sections=section)
                try:
                    Config(album)
                except Refusal as exc:
                    assert exc.rule == rule, f"{section.strip()!r}: expected {rule!r}, got {exc.rule!r}"
                    print(f"  refused — {exc.rule}: {exc.detail}")
                else:
                    raise AssertionError(f"{section.strip()!r} was accepted")

        def out_rom_key_refused() -> None:
            # RB-1.2(b), RB-γ: one config writes a different ROM per codec, so `[out] rom` cannot be
            # true; it is refused by name rather than read and dropped.
            album = _write_config(root / "romkey" / "album.toml", out_extra='rom        = "x.gba"\n')
            try:
                Config(album)
            except Refusal as exc:
                assert exc.rule == "out-rom-key", f"expected 'out-rom-key', got {exc.rule!r}"
                print(f"  refused — {exc.rule}: {exc.detail}")
            else:
                raise AssertionError("[out] rom was accepted")

        def cover_tracking_is_a_fixture_rule() -> None:
            # RB-1.2(a), RB-β: an untracked cover is refused for a test album and accepted for any
            # other. The cover here is a copy of the tracked one in a temporary directory, so it
            # is a real image that git does not track.
            cover = root / "cover" / "cover.jpeg"
            cover.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(REPO / "assets" / "images" / "bioluminescent.jpeg", cover)
            assert not git_tracked(cover), "the scratch cover must be untracked for this leg to mean anything"
            art = (
                f'[art]\ncover = "{cover}"\nmode = "cover"\nbox = "128x128"\npalette_max = 15\n'
                'bit_depth = 4\nbleed = false\ndither = "bayer2"\n'
            )
            fixture = _write_config(root / "cover" / "fixture" / "album.toml", sections=art,
                                    album_extra="fixture = true\n")
            try:
                check_only(fixture)
            except Refusal as exc:
                assert exc.rule == "art-source", f"expected 'art-source', got {exc.rule!r}"
                print(f"  refused for a test album — {exc.rule}: {exc.detail}")
            else:
                raise AssertionError("a test album's untracked cover was accepted")
            generated = _write_config(root / "cover" / "generated" / "album.toml", sections=art)
            assert check_only(generated) == 0, "a generated album's untracked cover was refused"
            assert not Config(generated).fixture, "fixture defaults to false"
            print("  accepted for a generated album (no `fixture`): bring your own assets")
            bad = _write_config(root / "cover" / "bad" / "album.toml", album_extra='fixture = "yes"\n')
            try:
                Config(bad)
            except Refusal as exc:
                assert exc.rule == "config", exc.rule
                print(f"  refused — {exc.rule}: {exc.detail}")
            else:
                raise AssertionError('[album] fixture = "yes" was accepted')

        def check_only_writes_nothing_and_checks_sources() -> None:
            # RB-1.2(c): every pre-encode refusal, with nothing written beside the config.
            base = root / "check"
            good = _write_config(base / "good" / "album.toml")
            assert check_only(good) == 0, "the tracked source should pass --check-only"
            for leftover in ("assets", "src", "layout_report.txt"):
                assert not (base / "good" / leftover).exists(), f"--check-only wrote {leftover}"
            garbage = base / "garbage.mp3"
            garbage.write_text("not audio\n", encoding="utf-8")
            clip = 'start_sample = 0\nend_sample   = 48000\n'
            cases = [
                # (track file, track lines, rule)
                (str(base / "missing.wav"), "", "source"),
                (str(garbage), "", "source"),
                (str(garbage), clip, "unreadable source"),
                ("assets/sound/bioluminescent.wav", 'start_sample = 0\nend_sample   = 999999999\n', "clip window"),
            ]
            for index, (track_file, extra, rule) in enumerate(cases):
                album = _write_config(base / f"{index}" / "album.toml", track_file=track_file, track_extra=extra)
                try:
                    check_only(album)
                except Refusal as exc:
                    assert exc.rule == rule, f"case {index}: expected {rule!r}, got {exc.rule!r}"
                    print(f"  refused — {exc.rule}: {exc.detail}")
                else:
                    raise AssertionError(f"case {index} ({rule}) was accepted by --check-only")

        def print_variant_follows_the_config() -> None:
            # RB-1.2(d): `--print-variant` is what the bake's glyph step reads, so it must name the
            # config's variant when there is one and the spec's default when there is not.
            default_id = layout_for("")[1].id
            others = [v for v in ("A", "B") if v != default_id]
            plain = _write_config(root / "variant" / "plain" / "album.toml")
            named = _write_config(root / "variant" / "named" / "album.toml",
                                  sections=f'[layout]\nvariant = "{others[0]}"\n')
            for album, expected in ((plain, default_id), (named, others[0])):
                buffer = io.StringIO()
                previous, sys.stdout = sys.stdout, buffer
                try:
                    status = main([str(album), "--print-variant"])
                finally:
                    sys.stdout = previous
                printed = buffer.getvalue().strip()
                assert status == 0 and printed == expected, f"{album}: printed {printed!r}, expected {expected!r}"
            print(f"  default {default_id}; a config naming {others[0]} prints {others[0]}")
            # RB-1.3: `--check-only` runs the glyph step's own derivation for the config's variant,
            # before the art, so a variant with no atlas is refused before any work and whatever
            # the art box says (the generator's `--variant` reaches it here first).
            try:
                check_only(named)
            except Refusal as exc:
                assert exc.rule == "glyphs" and "pitch-not-tileable" in exc.detail, f"{exc.rule}: {exc.detail}"
                print(f"  --check-only on {others[0]}: refused — {exc.rule}: {exc.detail}")
            else:
                raise AssertionError(f"--check-only accepted variant {others[0]}, which has no atlas")

        def unknown_section_refused() -> None:
            album = _write_config(root / "section" / "album.toml", sections="[ui]\ntheme = \"x\"")
            try:
                bake(album)
            except Refusal as exc:
                assert exc.rule == "config-section", exc.rule
                assert "Phase 3" in exc.detail, exc.detail
                print(f"  refused — {exc.rule}: {exc.detail}")
            else:
                raise AssertionError("[ui] was silently ignored")

        def viz_section_is_opt_in_and_refuses_by_name() -> None:
            # ALVZ1: `[viz]` absent and `streams = []` both mean "no analysis"; a reserved stream, an
            # unknown one and a key the section does not have are refused before any audio is read.
            plain = Config(_write_config(root / "viz-none" / "album.toml"))
            assert plain.viz_streams == [], plain.viz_streams
            empty = Config(_write_config(root / "viz-empty" / "album.toml", sections="[viz]\nstreams = []"))
            assert empty.viz_streams == [], empty.viz_streams
            both = Config(_write_config(root / "viz-both" / "album.toml",
                                        sections='[viz]\nstreams = ["beat", "loud"]'))
            assert both.viz_streams == ["loud", "beat"], both.viz_streams
            # §8.1 R1: the cover pulse is off unless named, and every level is accepted by name.
            assert both.viz_cover_pulse == "off", both.viz_cover_pulse
            for level in VIZ_PULSES:
                chosen = Config(_write_config(root / f"viz-pulse-{level}" / "album.toml",
                                              sections=f'[viz]\nstreams = ["loud", "beat"]\ncover_pulse = "{level}"'))
                assert chosen.viz_cover_pulse == level, (level, chosen.viz_cover_pulse)
            # §8.1 R3: `backdrop = "none"` asks for nothing and is accepted; a named one is read with its
            # levels, and the levels default to `normal` / `off`.
            none = Config(_write_config(root / "viz-backdrop-none" / "album.toml",
                                        sections='[viz]\nstreams = ["loud", "beat"]\nbackdrop = "none"'))
            assert none.viz_backdrop is None, none.viz_backdrop
            named = Config(_write_config(root / "viz-backdrop-named" / "album.toml",
                                         sections='[viz]\nstreams = ["loud", "beat"]\nbackdrop = "pirate-bg"'))
            assert (named.viz_backdrop, named.viz_backdrop_speed, named.viz_backdrop_pulse,
                    named.viz_backdrop_motion) == ("pirate-bg", "normal", "off", "music"), named.viz_backdrop
            for motion in VIZ_MOTIONS:
                chosen = Config(_write_config(root / f"viz-motion-{motion}" / "album.toml",
                                              sections='[viz]\nstreams = ["loud", "beat"]\nbackdrop = "pirate-bg"\n'
                                              f'backdrop_motion = "{motion}"'))
                assert chosen.viz_backdrop_motion == motion, (motion, chosen.viz_backdrop_motion)
            for name, sections, rule in (
                ("reserved", '[viz]\nstreams = ["bands"]', "viz-stream-not-built"),
                ("unknown", '[viz]\nstreams = ["sparkle"]', "viz-stream-unknown"),
                ("extra key", '[viz]\nstreams = []\nstyle = "bar"', "config"),
                ("not a list", '[viz]\nstreams = "loud"', "config"),
                ("pulse level", '[viz]\nstreams = ["loud", "beat"]\ncover_pulse = "loud"', "viz-style-unknown"),
                ("pulse alone", '[viz]\ncover_pulse = "subtle"', "viz-style-without-streams"),
                ("pulse no beat", '[viz]\nstreams = ["loud"]\ncover_pulse = "subtle"', "viz-style-needs-beat"),
                ("backdrop speed alone", '[viz]\nstreams = ["loud", "beat"]\nbackdrop_speed = "slow"',
                 "viz-backdrop-unknown"),
                ("backdrop pulse alone", '[viz]\nstreams = ["loud", "beat"]\nbackdrop_pulse = "subtle"',
                 "viz-backdrop-unknown"),
                ("backdrop speed level", '[viz]\nstreams = ["loud", "beat"]\nbackdrop = "pirate-bg"\n'
                 'backdrop_speed = "warp"', "viz-backdrop-unknown"),
                ("backdrop pulse level", '[viz]\nstreams = ["loud", "beat"]\nbackdrop = "pirate-bg"\n'
                 'backdrop_pulse = "loud"', "viz-backdrop-unknown"),
                ("backdrop motion alone", '[viz]\nstreams = ["loud", "beat"]\nbackdrop_motion = "steady"',
                 "viz-backdrop-unknown"),
                ("backdrop motion level", '[viz]\nstreams = ["loud", "beat"]\nbackdrop = "pirate-bg"\n'
                 'backdrop_motion = "smooth"', "viz-backdrop-unknown"),
                ("backdrop no streams", '[viz]\nbackdrop = "pirate-bg"', "viz-style-without-streams"),
                ("backdrop pulse no beat", '[viz]\nstreams = ["loud"]\nbackdrop = "pirate-bg"\n'
                 'backdrop_pulse = "subtle"', "viz-style-needs-beat"),
            ):
                try:
                    Config(_write_config(root / f"viz-{name.replace(' ', '-')}" / "album.toml", sections=sections))
                except Refusal as exc:
                    assert exc.rule == rule, f"{name}: {exc.rule}"
                    print(f"  [viz] {name}: refused — {exc.rule}")
                else:
                    raise AssertionError(f"[viz] {name} was accepted")

        def lpc_refused_by_the_child() -> None:
            wav = _test_wav(root / "lpc.wav")
            flac = root / "lpc.flac"
            proc = subprocess.run(
                ["flac", "-1", "-f", "-s", "-l", "8", "-b", "2048", "-m", str(wav), "-o", str(flac)],
                capture_output=True,
                text=True,
            )
            assert proc.returncode == 0, f"flac -l 8 failed: {proc.stderr}"
            gfp = root / "lpc.gfp"
            try:
                pack_track(flac, gfp, root / "lpc_pin.rs", 0)
            except Refusal as exc:
                assert exc.rule == "encode-profile", exc.rule
                assert "LPC" in exc.detail, exc.detail
                print(f"  refused — {exc.rule}: {exc.detail}")
            else:
                raise AssertionError("an LPC blob was accepted in master mode")
            assert not gfp.exists(), "a refused track wrote a blob"

        def sample_disagreement_refused() -> None:
            wav = _test_wav(root / "agree.wav", seconds=0.5)
            gfp = root / "agree.gfp"
            pack_track(wav, gfp, root / "agree_pin.rs", 0)
            container = read_container(gfp)
            prepared = album_prep.frames(wav)
            check_sample_agreement(0, prepared, container)
            data = bytearray(gfp.read_bytes())
            struct.pack_into("<Q", data, 14, container["total_samples"] - 2048)
            patched = root / "patched.gfp"
            patched.write_bytes(bytes(data))
            try:
                check_sample_agreement(0, prepared, read_container(patched))
            except Refusal as exc:
                assert exc.rule == "manifest-samples", exc.rule
                print(f"  refused — {exc.rule}: {exc.detail}")
            else:
                raise AssertionError("a container missing 2,048 samples was accepted")

        def tiny_track_refused() -> None:
            # §6's reciprocal is a u32 field: 32 samples would need 2^32, and
            # `struct.pack_into` would raise a bare struct.error instead of a
            # refusal.
            try:
                bar_recip(n_samples=BAR_CELLS_REGISTERED, bar_cells=BAR_CELLS_REGISTERED)
            except Refusal as exc:
                assert exc.rule == "bar-reciprocal", exc.rule
                print(f"  refused — {exc.rule}: {exc.detail}")
            else:
                raise AssertionError(f"a {BAR_CELLS_REGISTERED}-sample track got a u32-overflowing recip")

        def non_integer_config_refused() -> None:
            album = _write_config(root / "integer" / "album.toml", year="2026.5")
            try:
                bake(album)
            except Refusal as exc:
                assert exc.rule == "config", exc.rule
                assert "year" in exc.detail, exc.detail
                print(f"  refused — {exc.rule}: {exc.detail}")
            else:
                raise AssertionError("a TOML float year was truncated into ALBM1's u16")

        def audit_round_trip() -> None:
            first, second = _fake_albm1_assets()
            tracks = [
                {
                    "start_sample": 0,
                    "n_samples": 4_237_112,
                    "recip": bar_recip(4_237_112, BAR_CELLS_REGISTERED),
                    "asset_off": 0,
                    "asset_len": len(first),
                    "frames": 2_068,
                    "max_fixed_order": 2,
                    "backend": 1,
                    "cost_ceiling_permille": 0,
                    "title": "Self Test 1",
                    "artist": "",
                    "fnv": fnv1a32_parts(first),
                },
                {
                    "start_sample": 4_237_112,
                    "n_samples": 491_520,
                    "recip": bar_recip(491_520, BAR_CELLS_REGISTERED),
                    "asset_off": len(first),
                    "asset_len": len(second),
                    "frames": 240,
                    "max_fixed_order": 3,
                    "backend": 1,
                    "cost_ceiling_permille": 0,
                    "title": "Self Test Clip",
                    "artist": "",
                    "fnv": fnv1a32_parts(second),
                },
            ]
            blob = build_albm1("Self Test", "album_bake", 2026, 1, tracks, first + second,
                               bar_cells=BAR_CELLS_REGISTERED)
            problems = audit_blob(blob, BAR_CELLS_REGISTERED)
            assert not problems, problems
            # Every mutation is refused by the same structural rule the reader
            # applies; the shipping parser is driven by the host gate, which
            # parses the blob a real bake wrote and applies this same named set
            # (`refuses_every_mutation_the_bake_self_test_feeds_to_audit_blob`,
            # fed from the list `assets_rs` emits), so the two cannot drift.
            for name, mutate in AUDIT_MUTATIONS.items():
                bad = bytearray(blob)
                mutate(bad)
                problems = audit_blob(bytes(bad), BAR_CELLS_REGISTERED)
                assert problems, f"an audited mutation ({name}) was accepted"
            print(f"  audit: round trip ok, {len(AUDIT_MUTATIONS)} mutations refused")

        def content_tripwire_is_bounded() -> None:
            # `blob` is longer than prefix + suffix, so the middle byte is in
            # neither span: that is the property the boot path relies on.
            blob = bytes(range(256)) * 512
            prefix, suffix = content_pins(blob)
            assert prefix == fnv1a32_parts(blob[:CONTENT_PREFIX_BYTES])
            assert suffix == fnv1a32_parts(blob[-CONTENT_SUFFIX_BYTES:])
            middle = bytearray(blob)
            middle[len(blob) // 2] ^= 0xFF
            assert content_pins(bytes(middle)) == (prefix, suffix), (
                "a byte outside both spans moved a content pin — the tripwire is not bounded"
            )
            for at in (0, len(blob) - 1):
                edge = bytearray(blob)
                edge[at] ^= 0xFF
                assert content_pins(bytes(edge)) != (prefix, suffix), at
            print("  bounded — the content pins cover only the first 32 KiB and last 4 KiB")

        def pad_to_period_holds_every_boundary_on_a_period() -> None:
            # W3.3's asset-side half of the whole-period rule (`src/backend/uli2.rs` refuses a track
            # that does not begin and end on a period, because the chain hands the DMA one frame per
            # producer frame and the session clock counts those samples). Three things have to be
            # true of the pad, and only the third is invisible in a fixture: minimal, silent, and a
            # **byte-for-byte no-op on an aligned track** — which is why padding the ULI2 fixture
            # leaves its 611,432-byte stream and its `int8` decode pin exactly as recorded.
            import wave

            for seconds, want_pad in ((1.0, 0), (0.1, 512 - int(0.1 * PRODUCT_CLOCK_HZ) % 512)):
                tag = f"{seconds:0.1f}"
                src = _test_wav(root / f"pad-{tag}.wav", seconds=seconds)
                dst = root / f"pad-{tag}.out.wav"
                raw, padded = pad_to_period(src, dst, ULI2_CHUNK_SAMPLES)
                assert raw == album_prep.frames(src), f"{tag}: the pad moved the raw count"
                assert padded == raw + want_pad, f"{tag}: pad is {padded - raw}, wanted {want_pad}"
                assert padded % ULI2_CHUNK_SAMPLES == 0, f"{tag}: {padded} is not whole periods"
                assert album_prep.frames(dst) == padded, f"{tag}: the file is not the padded length"
                with wave.open(str(dst), "rb") as handle:
                    step = handle.getnchannels() * handle.getsampwidth()
                    body = handle.readframes(padded)
                with wave.open(str(src), "rb") as handle:
                    src_body = handle.readframes(raw)
                assert src_body == body[: raw * step], f"{tag}: the audio moved"
                assert body[raw * step:] == b"\x00" * (len(body) - raw * step), (
                    f"{tag}: the pad is not silence"
                )
                if want_pad == 0:
                    assert dst.read_bytes() == src.read_bytes(), (
                        f"{tag}: an aligned track was rewritten — padding an aligned album must be inert"
                    )
            print(
                f"  padded — 16,384 samples untouched, 1,638 raised to 2,048 with "
                f"{512 - int(0.1 * PRODUCT_CLOCK_HZ) % 512} silent frames; every boundary a whole "
                f"{ULI2_CHUNK_SAMPLES}-sample period"
            )

        def riff_walk_is_bounded_by_the_declared_size() -> None:            # A RIFF header that lies about the container's length. The `LIST`
            # below is one the reader does find when the header is honest (the
            # positive control), so the negative case is about the bound and not
            # about a malformed fixture.
            value = b"Hidden Title\x00"
            sub = b"INAM" + struct.pack("<I", len(value)) + value
            if len(sub) & 1:
                sub += b"\x00"
            body = b"INFO" + sub
            chunk = b"LIST" + struct.pack("<I", len(body)) + body
            data = _test_wav(root / "riff.wav", seconds=0.1).read_bytes()

            honest = bytearray(data + chunk)
            struct.pack_into("<I", honest, 4, len(honest) - 8)
            (root / "honest.wav").write_bytes(bytes(honest))
            tags = album_prep.read_tags(root / "honest.wav")
            assert tags["title"] == "Hidden Title", tags

            # The same file, with the container declared to end before its
            # `LIST`: the chunk is outside this RIFF, so the title is the stem.
            liar = bytearray(data + chunk)
            struct.pack_into("<I", liar, 4, len(data) - 8)
            (root / "liar.wav").write_bytes(bytes(liar))
            tags = album_prep.read_tags(root / "liar.wav")
            assert tags["title"] == "liar", f"a chunk past the declared end was read: {tags}"
            print("  bounded — a LIST after the declared end is not read")

            # A `LIST` whose declared body runs past the end of the file: the
            # read is clamped to what remains, so it neither raises nor invents
            # a value from bytes that are not there.
            truncated = bytearray(data + chunk[: 8 + 6])
            struct.pack_into("<I", truncated, 4, len(truncated) - 8)
            (root / "short.wav").write_bytes(bytes(truncated))
            tags = album_prep.read_tags(root / "short.wav")
            assert tags["title"] == "short", f"a truncated LIST produced {tags}"
            print("  bounded — a LIST body past the end of the file is clamped")

        # (b) needs the flac CLI; (c)/(d) need the shipped packer.
        check("(a) a clock that is missing, unknown, or unmeasured is refused", clock_must_be_declared)
        check("(a) an undeclared clock profile refused", undeclared_clock_profile_refused)
        check("(a) a declared clock the chain is not measured at refused", clock_not_admissible_refused)
        check("(a) [out] rate_hz refused: the clock is a name, not a number", rate_hz_key_refused)
        check("(a) one album, a clock per codec: --backend selects, an unnamed codec is refused", per_codec_clock_table)
        check("RB-2 [out] uli2_kbps: bounded, and the pre-encode fit estimate offers what fits",
              uli2_density_is_bounded_and_estimated)
        check("RB-1.2(b) [out] rom refused by name", out_rom_key_refused)
        check("END [play] at_end: restart by default, verdict on request, anything else refused", play_at_end_is_declared)
        check("RB-1.2(a) an untracked cover: refused for a test album, accepted otherwise",
              cover_tracking_is_a_fixture_rule)
        check("RB-1.2(c) --check-only checks every source and writes nothing",
              check_only_writes_nothing_and_checks_sources)
        check("RB-1.2(d) --print-variant names the config's variant; --check-only refuses an atlas-less one (RB-1.3)", print_variant_follows_the_config)
        check("D2 unknown section refused by name", unknown_section_refused)
        check("ALVZ1: [viz] is opt-in, and its refusals fire by name", viz_section_is_opt_in_and_refuses_by_name)
        check("(b) LPC blob refused by the real gafp_pack.py", lpc_refused_by_the_child)
        check("(c) container total_samples -2,048 refused", sample_disagreement_refused)
        check("(d) audit re-reads the writer's own output", audit_round_trip)
        check("a track at the 32-cell bar refused (u32 recip)", tiny_track_refused)
        check("a non-integer config value refused by name", non_integer_config_refused)
        check("RIFF tag walk clamped to min(declared, remaining)", riff_walk_is_bounded_by_the_declared_size)
        check("content tripwire pins cover only the bounded spans", content_tripwire_is_bounded)
        check(
            "each uli2 track is padded to a whole playback period, inertly when it is aligned",
            pad_to_period_holds_every_boundary_on_a_period,
        )

    if failures:
        print(f"album_bake self-test: {failures} failure(s)")
        return 1
    print("album_bake self-test: PASS")
    return 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Bake an album: GAFP blobs + ALBM1 + assets.rs, and generate layout.rs (§5.0)."
    )
    parser.add_argument("album", nargs="?", default=str(DEFAULT_ALBUM), help="album.toml to bake")
    parser.add_argument("--backend", default="", choices=["", "flac", "uli2"],
                        help="the codec to bake (default: the album's [out] backend); one album.toml serves both")
    parser.add_argument("--self-test", action="store_true", help="exercise the four refusals and the audit")
    # `album-layout-gen` is a step inside this tool, not a build target of its own
    # (§11's PR-(1) row: "no new build target for it — `make album-bake` already
    # runs it"). These are the ways its own output is reached for a *test* rather
    # than for a ROM: `make album-layout-test` uses them, and `make album-bake`
    # never has to.
    parser.add_argument("--layout-self-test", action="store_true",
                      help="assert §9.0's register rows by id, and re-measure the tracked faces (§13's AP-3 bake leg)")
    parser.add_argument("--print-layout", action="store_true",
                      help="derive and print the audit for every variant the spec declares; write nothing")
    parser.add_argument("--emit-layout", action="store_true",
                      help="write src/layout.rs only; the numbers stay derived from the spec")
    parser.add_argument("--emit-report", default="", metavar="PATH",
                      help="write the machine-readable layout report (2b PR-(1)); '-' writes stdout. "
                           "No album is read, so the ROM addends say 'not computed' — the bake is where "
                           "`over-budget` is asked")
    parser.add_argument("--layout-only", action="store_true", help=argparse.SUPPRESS)
    parser.add_argument("--variant", default="", help="ask for a variant other than [layout]'s (a test instrument)")
    parser.add_argument("--chrome", default="", help="with --emit-layout: a chrome skin other than the variant's "
                                                     "first (`make album-snapshots` draws one per skin)")
    parser.add_argument("--spec", default=str(DEFAULT_LAYOUT_SPEC), help="the layout spec to read (a test instrument)")
    parser.add_argument("--print-clock", action="store_true",
                        help="print the clock profile name the album declares for --backend (or [out] backend) "
                             "after the same checks a bake makes, and write nothing; the Makefile builds "
                             "`clock-<name>` from it so the ROM's clock is read from the config, not restated")
    parser.add_argument("--print-variant", action="store_true",
                        help="print the layout variant the album selects ([layout] variant, or the spec's "
                             "default) after resolving it, and write nothing; `make album-bake` passes it "
                             "to album_glyphs.py so the atlas is generated for the variant the bake used")
    parser.add_argument("--check-only", "--dry-run", dest="check_only", action="store_true",
                        help="run every refusal that does not need encoded audio — the config, the "
                             "layout, the art (into a temporary directory), and each source — then exit "
                             "without writing anything; over-budget is estimated (ULI2) from the "
                             "encoder's budget, and judged for real only by the bake")
    parser.add_argument("--art-preview", type=Path, default=None,
                        help="with --check-only: write the cover as the GBA draws it to this PNG")
    args = parser.parse_args(argv)
    try:
        if args.print_clock:
            print(Config(Path(args.album).resolve(), args.backend or None).clock)
            return 0
        if args.print_variant:
            config = Config(Path(args.album).resolve(), args.backend or None)
            print(layout_for(config.layout_variant, chrome_skin=config.layout_chrome)[1].id)
            return 0
        if args.check_only:
            return check_only(Path(args.album).resolve(), args.backend or None, args.art_preview)
        if args.self_test:
            return self_test()
        if args.layout_self_test:
            return layout_self_test()
        if args.print_layout or args.emit_layout or args.emit_report:
            spec_path = Path(args.spec).resolve()
            spec = LayoutSpec(spec_path)
            if args.print_layout:
                print(
                    f"album-layout-gen: {_relative(spec_path)} declares every variant; "
                    "a product gate reports a non-product one as skipped with its reason (§13's AP-3 rule)"
                )
                for variant in spec.variants:
                    try:
                        derived = derive_variant(spec, variant)
                    except Refusal as exc:
                        print(f"  variant {variant.id}: not derivable — {exc.rule}: {exc.detail}")
                        continue
                    for line in derived.lines(gate=variant.product):
                        print(line)
            if args.emit_layout:
                facts = layout_for(args.variant, spec_path, args.chrome)[2]
                write_atomic(DEFAULT_LAYOUT_RS, layout_rs_text(facts).encode("utf-8"))
                print(f"album-layout-gen: wrote {_relative(DEFAULT_LAYOUT_RS)}")
            if args.emit_report:
                # Every declared variant, in declaration order, and a variant that cannot
                # be derived is *named* rather than silently dropped (AP-3's rule) — the
                # report is the spec's artifact, not one album's.
                facts_list: list[VariantFacts] = []
                skipped: list[tuple[str, str]] = []
                for variant in spec.variants:
                    try:
                        facts_list.append(derive_variant(spec, variant))
                    except Refusal as exc:
                        print(f"album-layout-gen: variant {variant.id} not derivable — {exc.rule}: {exc.detail}")
                        skipped.append((variant.id, exc.rule))
                text = report_text(spec, facts_list, skipped=skipped)
                if args.emit_report == "-":
                    sys.stdout.write(text)
                else:
                    write_atomic(Path(args.emit_report), text.encode("utf-8"))
                    print(f"album-layout-gen: wrote {args.emit_report}")
            return 0
        return bake(Path(args.album).resolve(), args.backend or None)
    except Refusal as exc:
        print(f"album_bake: refused — {exc.rule}: {exc.detail}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
