#!/usr/bin/env python3
"""Derive the bake's config from an album someone brings (RB-1.3, ALBUM-PLAYER.md §9.2).

`album-generator/generate.sh` calls this. It reads the user's album file
(`<assets>/album.toml`), applies the fallbacks the plan rules, and writes
`examples/album_player/album-generated.toml`: a complete config the bake already
understands. Everything that is not the album's own (art style, clock table, cart size,
layout) is copied from the tracked test album, `examples/album_player/album.toml`.

This is glue. It packs nothing, encodes nothing and emits no geometry, and it states no
sample rate, period or frame count (SAMPLE-RATE.md §1 rule 2): the clock table is copied. Every
limit the bake already enforces (track count, art box, clock, sources, clip windows) is
left to `album_bake.py --check-only`, which `generate.sh` runs on the derived config next,
so there is one copy of each rule. The refusals here are the album file's own:

  album-file-missing   no album file in the assets folder
  album-file-syntax    the file is not valid TOML
  album-file-key       a section or key the album file does not accept (yet)
  album-file-value     a missing or empty title, or a value of the wrong type
  cover-fallback       no [art] cover, and not exactly one cover.png/.jpg/.jpeg in the folder
  no-audio             no [[track]], and no audio file in the folder to fall back to
  title-slug-empty     the title has no ASCII letter or digit, so it names no ROM (and the
                       GBA, which shows the ASCII fold, would show it blank)
  audited-one-track    --audited on a one-track album: the audited image opens on the second
                       track (the test runs' start), so it does not compile for one track

Usage:
  python3 scripts/album_generate.py derive --assets DIR [--backend uli2|flac] [--variant ID] [--audited] [--out PATH]
  python3 scripts/album_generate.py rom-name [--config PATH] [--audited]
  python3 scripts/album_generate.py --self-test     (the helper's own cases; seconds)
  python3 scripts/album_generate.py witness         (end to end through generate.sh; minutes)
"""
from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import tomllib
import wave
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(REPO / "scripts"))
from album_prep import fold  # noqa: E402  (the one ASCII fold in the tree; review item 4)
TEST_ALBUM = REPO / "examples" / "album_player" / "album.toml"
DERIVED = REPO / "examples" / "album_player" / "album-generated.toml"
ALBUM_FILE = "album.toml"
BACKENDS = ("uli2", "flac")

#: What the album file accepts in RB-1, section by section. Each later step that opens an
#: option widens this table; anything not in it is `album-file-key`, never ignored.
ACCEPTED = {
    "album": {"title": str, "artist": str, "year": int},
    "art": {"cover": str},
    "viz": {"streams": list, "cover_pulse": str,
            # The scrolling backdrop (ALBUM-PLAYER.md §8.1 R3): a picture in assets/backgrounds/
            # by name, its two levels and how it moves. The bake judges them (`viz-backdrop-unknown`,
            # `viz-backdrop-invalid`, `backdrop-tiles-over-budget`).
            "backdrop": str, "backdrop_speed": str, "backdrop_pulse": str, "backdrop_motion": str},
    "track": {"file": str, "title": str, "artist": str, "start_sample": int, "end_sample": int},
    # RB-2: the ULI2 encode density in kbit/s, for an album longer than the product density fits.
    # The bake judges it (`uli2-kbps-above-product`, `uli2-kbps-below-floor`); `album_scan.py`
    # offers the highest value that fits.
    "out": {"uli2_kbps": int},
}
DEFAULT_ARTIST = "unknown"  # the test album's spelling
COVER_NAMES = ("cover.png", "cover.jpg", "cover.jpeg")
#: The file-name-order fallback's idea of an audio file. A closed list rather than "whatever
#: ffprobe opens", so the fallback never turns a stray file into a track; the bake's
#: `--check-only` then checks that each one really decodes.
AUDIO_SUFFIXES = (".wav", ".wave", ".flac", ".mp3", ".ogg", ".oga", ".opus", ".m4a", ".aac",
                  ".aif", ".aiff", ".wma")


class Refusal(Exception):
    def __init__(self, rule: str, detail: str) -> None:
        super().__init__(f"{rule}: {detail}")
        self.rule = rule
        self.detail = detail


# --- reading the album file -------------------------------------------------------------


def _check_value(where: str, key: str, value, kind: type) -> None:
    # `bool` is an `int` in Python; a TOML `true` is not a year or a sample index.
    if isinstance(value, bool) or not isinstance(value, kind):
        raise Refusal("album-file-value", f"{where} {key} is {value!r}; it must be a {kind.__name__}")


def read_album_file(path: Path) -> dict:
    """The album file, validated against `ACCEPTED`. Nothing is defaulted here."""
    if not path.is_file():
        raise Refusal(
            "album-file-missing",
            f"{path} does not exist. It names your album; the smallest one is:\n"
            '  [album]\n  title = "My Album"\n'
            "See album-generator/assets/README.md for a complete example, or let the generator "
            "write one from the folder's files and tags: generate.sh --scan (or --interactive).",
        )
    try:
        doc = tomllib.loads(path.read_text(encoding="utf-8"))
    except (tomllib.TOMLDecodeError, UnicodeDecodeError) as exc:
        raise Refusal("album-file-syntax", f"{path}: {exc}") from exc

    unknown = [key for key in doc if key not in ACCEPTED]
    if unknown:
        raise Refusal(
            "album-file-key",
            f"{path}: section(s) {', '.join(unknown)} are not accepted. The album file takes "
            "[album], [art], [viz], [out] and [[track]] (album-generator/assets/README.md); other "
            "options are opened step by step, and a setting the build would ignore is refused, not "
            "dropped.",
        )
    for section in ("album", "art", "viz", "out"):
        if section in doc and not isinstance(doc[section], dict):
            raise Refusal("album-file-value", f"{path}: [{section}] must be a table")
    if "track" in doc and (
        not isinstance(doc["track"], list) or not all(isinstance(t, dict) for t in doc["track"])
    ):
        raise Refusal("album-file-value", f"{path}: tracks are written as [[track]] tables")

    tables = [("[album]", doc.get("album", {}), ACCEPTED["album"]),
              ("[art]", doc.get("art", {}), ACCEPTED["art"]),
              ("[viz]", doc.get("viz", {}), ACCEPTED["viz"]),
              ("[out]", doc.get("out", {}), ACCEPTED["out"])]
    tables += [(f"[[track]] #{i + 1}", t, ACCEPTED["track"]) for i, t in enumerate(doc.get("track", []))]
    for where, table, accepted in tables:
        extra = [key for key in table if key not in accepted]
        if extra:
            raise Refusal(
                "album-file-key",
                f"{path}: {where} does not accept {', '.join(extra)}; it takes "
                f"{', '.join(accepted)}",
            )
        for key, value in table.items():
            _check_value(f"{path}: {where}", key, value, accepted[key])

    title = doc.get("album", {}).get("title")
    if title is None or not title.strip():
        raise Refusal(
            "album-file-value",
            f"{path}: [album] title is required (and names the ROM). The generator never "
            "invents a title.",
        )
    for index, track in enumerate(doc.get("track", [])):
        if not str(track.get("file", "")).strip():
            raise Refusal("album-file-value", f"{path}: [[track]] #{index + 1} has no file")
    return doc


# --- the fallbacks ----------------------------------------------------------------------


def _absolute(assets: Path, name: str) -> str:
    # Absolute and normalised, but symlinks are kept: a linked file's name is the one the user
    # gave it, and the bake's title fallback reads the file name.
    return os.path.abspath(assets / name)


def resolve_cover(assets: Path, doc: dict) -> tuple[str, str]:
    """The cover's absolute path and the sentence that says how it was chosen."""
    named = doc.get("art", {}).get("cover")
    if named is not None:
        return _absolute(assets, named), f"cover: {named} (from [art] cover)"
    found = sorted(p.name for p in assets.iterdir() if p.is_file() and p.name.lower() in COVER_NAMES)
    if len(found) != 1:
        raise Refusal(
            "cover-fallback",
            f"{assets}: the album file has no [art] cover, and the folder holds "
            f"{len(found)} of {', '.join(COVER_NAMES)} ({', '.join(found) or 'none'}). "
            "Name the cover in [art] cover, or keep exactly one of those files.",
        )
    return _absolute(assets, found[0]), f"cover: {found[0]} (no [art] cover; the one cover.* in the folder)"


def resolve_tracks(assets: Path, doc: dict) -> tuple[list[dict], list[str]]:
    """The tracks in play order, with absolute paths, and the sentences that say how."""
    listed = doc.get("track")
    if listed:
        tracks = [{**t, "file": _absolute(assets, t["file"])} for t in listed]
        notes = [f"tracks: {len(tracks)} from [[track]], in the order listed"]
    else:
        files = sorted(
            (p for p in assets.iterdir() if p.is_file() and p.suffix.lower() in AUDIO_SUFFIXES),
            key=lambda p: (p.name.casefold(), p.name),
        )
        if not files:
            raise Refusal(
                "no-audio",
                f"{assets}: the album file has no [[track]], and the folder holds no audio file "
                f"({', '.join(AUDIO_SUFFIXES)}) to use in its place",
            )
        tracks = [{"file": os.path.abspath(p)} for p in files]
        notes = [f"tracks: {len(tracks)} audio file(s) in file-name order (no [[track]] in the album file):"]
        notes += [f"  {i + 1}. {p.name}" for i, p in enumerate(files)]
    untitled = sum(1 for t in tracks if "title" not in t)
    if untitled:
        notes.append(
            f"titles: {untitled} track(s) name no title; the bake takes each from the file's "
            "tags, else from its file name"
        )
    return tracks, notes


# --- the derived config -----------------------------------------------------------------


def slug(title: str) -> str:
    """The ROM's file-name stem (RB-1.4, review item 4): the bake's own ASCII fold of the title,
    lowercased, each run of characters outside [a-z0-9] turned into one `-`, trimmed."""
    return re.sub(r"[^a-z0-9]+", "-", fold(title).lower()).strip("-")


def checked_slug(title: str) -> str:
    stem = slug(title)
    if not stem:
        raise Refusal(
            "title-slug-empty",
            f"[album] title {title!r} has no ASCII letter or digit, so it names no ROM file. The "
            "GBA shows titles in their ASCII fold (ALBUM-PLAYER.md §5.5), so it would also show this "
            "one blank. Give a title with at least one ASCII letter or digit.",
        )
    return stem


def rom_name(config: dict, audited: bool) -> str:
    """`<slug>[-flac][-audited].gba` — ULI2 is the default codec and has no suffix."""
    name = checked_slug(config["album"]["title"])
    if config["out"]["backend"] == "flac":
        name += "-flac"
    if audited:
        name += "-audited"
    return name + ".gba"


def derive(assets: Path, backend: str = "uli2", variant: str = "",
           audited: bool = False, verdict: bool = False) -> tuple[dict, list[str]]:
    """The full config for the bake, and the decisions to print."""
    if backend not in BACKENDS:
        raise Refusal("backend", f"--backend {backend!r}; this tree builds {', '.join(BACKENDS)}")
    album_file = assets / ALBUM_FILE
    doc = read_album_file(album_file)
    test = tomllib.loads(TEST_ALBUM.read_text(encoding="utf-8"))

    album = doc["album"]
    meta = {"title": album["title"], "artist": album.get("artist", DEFAULT_ARTIST)}
    checked_slug(meta["title"])  # refused here, before any check or build, not after the encode
    if "year" in album:
        meta["year"] = album["year"]
    # Copied, never written: the art style and the codec settings are the test album's, with
    # only the cover replaced. `fixture` is never copied — a generated album is not a test album.
    art = {k: v for k, v in test["art"].items() if k != "cover"}
    cover, cover_note = resolve_cover(assets, doc)
    art = {"cover": cover, **art}
    out = {k: v for k, v in test["out"].items() if k not in ("rom", "uli2_kbps")}
    out["backend"] = backend
    # The density is the album's own choice, never copied: absent, the product density.
    if "uli2_kbps" in doc.get("out", {}):
        out["uli2_kbps"] = doc["out"]["uli2_kbps"]
    tracks, track_notes = resolve_tracks(assets, doc)
    if audited and len(tracks) < 2:
        # `make album-rom` builds without `product-start`, so its image opens on track index 1
        # (`START_TRACK` in album_play_main.rs) and a one-track album fails to compile after the
        # encode, as an index out of bounds. Refused here instead, by name and before any work.
        raise Refusal(
            "audited-one-track",
            "--audited builds the test runs' image, which opens on the album's second track, so it "
            "needs at least two tracks. Build this album without --audited (the player image opens "
            "on the first track).",
        )

    config = {"album": meta, "art": art, "out": out}
    layout = dict(test.get("layout", {}))
    if variant:
        layout["variant"] = variant
    if layout:
        config["layout"] = layout
    # The visualiser timeline is the album's own choice, never copied from the test album: an album
    # file without [viz] bakes no analysis and no ALVZ1 bytes (ALBUM-PLAYER.md §8). Every key the
    # album file wrote is carried, so the bake judges the style keys by its own rules (a pulse with no
    # streams, the backdrop keys) and the user sees the bake's named refusal.
    viz = doc.get("viz", {})
    streams = viz.get("streams", [])
    if streams or set(viz) - {"streams"}:
        config["viz"] = dict(viz)
    # `END` (ALBUM-UI.md §7.5): a listener's ROM returns to the boot screen when the record ends.
    # The PASSED/FAILED verdict is asked for (`--verdict`), and the audited image always ends on it,
    # because a `deep-audit` build refuses `restart`. Written either way, so the derived config says
    # which end the ROM has.
    at_end = "verdict" if (verdict or audited) else "restart"
    config["play"] = {"at_end": at_end}
    config["track"] = tracks

    notes = [f"album: {meta['title']!r} by {meta['artist']!r}"
             + (f", {meta['year']}" if "year" in meta else ", no year")
             + ("" if "artist" in album else " (artist defaulted)")]
    notes += [cover_note]
    if "uli2_kbps" in out:
        notes.append(f"density: [out] uli2_kbps = {out['uli2_kbps']} kbit/s on the ULI2 arm (below the "
                     "product density; its fidelity cost is unmeasured)"
                     + ("; the FLAC arm is lossless and reads nothing from it" if backend == "flac" else ""))
    notes.append(f"viz: {'+'.join(streams)} (from [viz])" if streams
                 else "viz: none (no [viz] streams: no analysis, no ALVZ1 bytes)")
    notes.append("end: back to the PRESS START screen when the album ends" if at_end == "restart"
                 else "end: the PASSED/FAILED verdict screen when the album ends"
                 + (" (--audited)" if audited and not verdict else " (--verdict)"))
    notes += track_notes
    return config, notes


def _toml_key(key: str) -> str:
    return key if re.fullmatch(r"[A-Za-z0-9_-]+", key) else json.dumps(key, ensure_ascii=False)


def _toml_value(value) -> str:
    # JSON's string escapes are a subset of TOML basic-string escapes, so json.dumps writes a
    # valid TOML string for any title, path or artist, including quotes, backslashes and
    # non-ASCII text. `write_config` re-reads what it wrote to prove it.
    if isinstance(value, bool):
        return "true" if value else "false"
    if isinstance(value, (int, str)):
        return json.dumps(value, ensure_ascii=False)
    if isinstance(value, dict):
        return "{ " + ", ".join(f"{_toml_key(k)} = {_toml_value(v)}" for k, v in value.items()) + " }"
    if isinstance(value, list):
        return "[" + ", ".join(_toml_value(v) for v in value) + "]"
    raise TypeError(f"no TOML form for {value!r}")


def to_toml(config: dict, source: Path) -> str:
    lines = [
        "# GENERATED by album-generator (scripts/album_generate.py) — do not edit.",
        f"# From {source}. Everything that is not the album's own is copied from",
        "# examples/album_player/album.toml. Removed by `make album-clean`; never tracked.",
        "",
    ]
    for section in ("album", "art", "out", "layout", "viz", "play"):
        if section in config:
            lines.append(f"[{section}]")
            lines += [f"{_toml_key(k)} = {_toml_value(v)}" for k, v in config[section].items()]
            lines.append("")
    for track in config["track"]:
        lines.append("[[track]]")
        lines += [f"{_toml_key(k)} = {_toml_value(v)}" for k, v in track.items()]
        lines.append("")
    return "\n".join(lines)


def write_config(config: dict, path: Path, source: Path) -> None:
    text = to_toml(config, source)
    if tomllib.loads(text) != config:
        raise AssertionError("the derived config does not read back as what was derived")
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_name(path.name + ".tmp")
    tmp.write_text(text, encoding="utf-8")
    tmp.replace(path)


def run_derive(assets: Path, backend: str, variant: str, out: Path, audited: bool = False,
               verdict: bool = False) -> int:
    assets = Path(os.path.abspath(assets))
    if not assets.is_dir():
        raise Refusal("album-file-missing", f"{assets} is not a directory")
    config, notes = derive(assets, backend, variant, audited, verdict)
    write_config(config, out, assets / ALBUM_FILE)
    print(f"album_generate: {assets / ALBUM_FILE}")
    for note in notes:
        print(f"  {note}")
    shown = out.relative_to(REPO) if out.is_relative_to(REPO) else out
    print(f"album_generate: wrote {shown} ({backend} backend"
          + (f", layout variant {variant}" if variant else "") + ")")
    return 0


# --- self-test --------------------------------------------------------------------------


def _wav(path: Path, frames: int, rate: int = 48000) -> None:
    with wave.open(str(path), "wb") as w:
        w.setnchannels(2)
        w.setsampwidth(2)
        w.setframerate(rate)
        w.writeframes(bytes(frames * 4))


def _readme_example() -> str:
    """The complete example in album-generator/assets/README.md, so the docs are tested."""
    text = (REPO / "album-generator" / "assets" / "README.md").read_text(encoding="utf-8")
    section = text.split("## A complete example", 1)[1]
    return re.search(r"```toml\n(.*?)```", section, re.S).group(1)


def _check_only(config: Path, backend: str) -> subprocess.CompletedProcess:
    return subprocess.run(
        [sys.executable, str(REPO / "scripts" / "album_bake.py"), str(config), "--backend", backend,
         "--check-only"],
        capture_output=True, text=True,
    )


def self_test() -> int:
    failures = 0
    legs = 0

    def check(name: str, fn) -> None:
        nonlocal failures, legs
        legs += 1
        try:
            fn()
        except (Refusal, AssertionError, OSError, subprocess.SubprocessError) as exc:
            failures += 1
            print(f"FAIL {name}: {exc}")
        else:
            print(f"PASS {name}")

    tracked_cover = REPO / "assets" / "images" / "bioluminescent.jpeg"
    test = tomllib.loads(TEST_ALBUM.read_text(encoding="utf-8"))

    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)

        def readme_example_derives_and_passes_the_bake_checks() -> None:
            # The README's complete example, with stand-in files of the names it uses: the
            # config derives, keeps the play order, titles, artist and clip windows, and then
            # passes the bake's own pre-encode checks on both codecs.
            assets = root / "readme"
            assets.mkdir()
            (assets / ALBUM_FILE).write_text(_readme_example(), encoding="utf-8")
            shutil.copyfile(tracked_cover, assets / "night-swim-cover.jpg")
            _wav(assets / "01 Shoreline.wav", 48000)
            _wav(assets / "live-session.wav", 5_280_000)  # 110 s at 48 kHz: both clips fit
            _wav(root / "undertow.wav", 48000)
            proc = subprocess.run(["flac", "-s", "-f", str(root / "undertow.wav"), "-o",
                                   str(assets / "02 Undertow.flac")], capture_output=True, text=True)
            assert proc.returncode == 0, f"flac: {proc.stderr}"
            for backend in BACKENDS:
                out = root / f"readme-{backend}.toml"
                config, notes = derive(assets, backend)
                write_config(config, out, assets / ALBUM_FILE)
                assert config["album"] == {"title": "Night Swim", "artist": "Harbour Lights", "year": 2026}
                assert [Path(t["file"]).name for t in config["track"]] == [
                    "01 Shoreline.wav", "02 Undertow.flac", "live-session.wav", "live-session.wav"]
                assert config["track"][1]["artist"] == "Harbour Lights feat. Mara"
                assert (config["track"][2]["start_sample"], config["track"][2]["end_sample"]) == (480000, 2400000)
                assert all(Path(t["file"]).is_absolute() for t in config["track"])
                assert config["art"]["cover"] == os.path.abspath(assets / "night-swim-cover.jpg")
                assert config["out"]["backend"] == backend
                result = _check_only(out, backend)
                assert result.returncode == 0, f"--check-only ({backend}) refused: {result.stderr.strip()}"
            print("  the README's example derives, and passes --check-only on uli2 and flac")

        def copied_settings_are_the_test_albums() -> None:
            # Art style and codec settings are copied, the cover is replaced, and the test
            # album's `fixture` never reaches a generated config.
            assets = root / "copied"
            assets.mkdir()
            (assets / ALBUM_FILE).write_text('[album]\ntitle = "T"\n', encoding="utf-8")
            shutil.copyfile(tracked_cover, assets / "cover.jpg")
            _wav(assets / "a.wav", 4800)
            config, _ = derive(assets)
            expected_art = {k: v for k, v in test["art"].items() if k != "cover"}
            assert {k: v for k, v in config["art"].items() if k != "cover"} == expected_art
            assert config["out"]["clock"] == test["out"]["clock"], "the clock table is copied"
            assert "fixture" not in config["album"], "a generated album must not claim to be a test album"
            assert "rom" not in config["out"]
            assert "layout" not in config, "no [layout] unless the test album or --variant names one"
            # [viz] is the album's own choice: the test album opts in, and that is never copied.
            assert "viz" not in config, "an album file without [viz] must bake no analysis"
            # `END`: a listener's album restarts; --verdict and --audited end on the verdict. The test
            # album's own [play] is never copied.
            assert config["play"] == {"at_end": "restart"}, "a generated album returns to the boot screen"
            assert derive(assets, verdict=True)[0]["play"] == {"at_end": "verdict"}, "--verdict asks for it"
            assert derive(assets, audited=False, verdict=False)[0]["play"]["at_end"] == "restart"
            out = root / "copied.toml"
            write_config(config, out, assets / ALBUM_FILE)
            assert "[viz]" not in out.read_text(encoding="utf-8")
            (assets / ALBUM_FILE).write_text('[album]\ntitle = "T"\n\n[viz]\nstreams = ["beat"]\n', encoding="utf-8")
            config, notes = derive(assets)
            assert config["viz"] == {"streams": ["beat"]}, config.get("viz")
            assert any(note.startswith("viz: beat") for note in notes), notes
            write_config(config, out, assets / ALBUM_FILE)
            assert tomllib.loads(out.read_text(encoding="utf-8"))["viz"] == {"streams": ["beat"]}
            # The style keys are carried as written, so the bake judges them (§8.1): the cover pulse
            # by its levels, the backdrop by its picture's name and the pool budget.
            for text, want in (
                ('[viz]\nstreams = ["beat"]\ncover_pulse = "subtle"',
                 {"streams": ["beat"], "cover_pulse": "subtle"}),
                ('[viz]\nbackdrop = "stars"', {"backdrop": "stars"}),
            ):
                (assets / ALBUM_FILE).write_text(f'[album]\ntitle = "T"\n\n{text}\n', encoding="utf-8")
                config, _ = derive(assets)
                assert config.get("viz") == want, (text, config.get("viz"))
            (assets / ALBUM_FILE).write_text('[album]\ntitle = "T"\n\n[viz]\nstyle = "bar"\n', encoding="utf-8")
            try:
                derive(assets)
            except Refusal as exc:
                assert exc.rule == "album-file-key", exc.rule
            else:
                raise AssertionError("[viz] style was accepted")
            (assets / ALBUM_FILE).write_text('[album]\ntitle = "T"\n', encoding="utf-8")
            config, _ = derive(assets, "flac", "A")
            assert config["out"]["backend"] == "flac"
            assert config["layout"] == {"variant": "A"}
            # RB-1.4: the audited image opens on track index 1, so one track is refused by name
            # (measured: it otherwise fails to compile after the encode), and two are accepted.
            try:
                derive(assets, audited=True)
            except Refusal as exc:
                assert exc.rule == "audited-one-track", exc.rule
            else:
                raise AssertionError("--audited accepted a one-track album")
            _wav(assets / "b.wav", 4800)
            assert len(derive(assets, audited=True)[0]["track"]) == 2

        def defaults_and_fallbacks() -> None:
            # A title-only file: artist "unknown", no year, the one cover.* in the folder, and
            # every audio file in file-name order (case-insensitive), each decision printed.
            assets = root / "fallback"
            assets.mkdir()
            (assets / ALBUM_FILE).write_text('[album]\ntitle = "Only A Title"\n', encoding="utf-8")
            shutil.copyfile(tracked_cover, assets / "cover.jpeg")
            for name in ("b side.wav", "A side.wav", "notes.txt"):
                _wav(assets / name, 4800) if name.endswith(".wav") else (assets / name).write_text("x")
            _wav(root / "elsewhere.wav", 4800)
            (assets / "c linked.wav").symlink_to(root / "elsewhere.wav")
            config, notes = derive(assets)
            assert config["album"] == {"title": "Only A Title", "artist": "unknown"}, config["album"]
            assert Path(config["art"]["cover"]).name == "cover.jpeg"
            assert [Path(t["file"]).name for t in config["track"]] == ["A side.wav", "b side.wav", "c linked.wav"], \
                "file-name order, case-insensitive; a symlink keeps its own name (the title fallback reads it)"
            assert any("file-name order" in n for n in notes) and any("cover.* in the folder" in n for n in notes)
            assert any("artist defaulted" in n for n in notes)
            out = root / "fallback.toml"
            write_config(config, out, assets / ALBUM_FILE)
            result = _check_only(out, "uli2")
            assert result.returncode == 0, f"--check-only refused: {result.stderr.strip()}"

        def text_survives_the_round_trip() -> None:
            # Titles and file names with quotes, backslashes, spaces and non-ASCII text are
            # written as valid TOML and read back unchanged (`write_config` asserts it too).
            assets = root / "text"
            assets.mkdir()
            title = 'Say "Hi" \\ Ünïcødé — 日本'
            (assets / ALBUM_FILE).write_text(
                f'[album]\ntitle = {json.dumps(title, ensure_ascii=False)}\n'
                '[art]\ncover = "c.jpg"\n'
                '[[track]]\nfile = "it\'s \\"q\\".wav"\ntitle = "tab\\there"\n',
                encoding="utf-8",
            )
            out = root / "text.toml"
            config, _ = derive(assets)
            write_config(config, out, assets / ALBUM_FILE)
            back = tomllib.loads(out.read_text(encoding="utf-8"))
            assert back["album"]["title"] == title
            assert Path(back["track"][0]["file"]).name == 'it\'s "q".wav'
            assert back["track"][0]["title"] == "tab\there"

        def refusals_by_name() -> None:
            cases = [
                # (album file text or None, extra files, rule)
                (None, (), "album-file-missing"),
                ("[album\ntitle = 1", (), "album-file-syntax"),
                ('[album]\nartist = "x"\n', (), "album-file-value"),
                ('[album]\ntitle = "  "\n', (), "album-file-value"),
                ('[album]\ntitle = "T"\nyear = "2026"\n', (), "album-file-value"),
                ('[album]\ntitle = "T"\nyear = true\n', (), "album-file-value"),
                ('[album]\ntitle = "T"\nfixture = true\n', (), "album-file-key"),
                ('[album]\ntitle = "T"\n[viz]\nx = 1\n', (), "album-file-key"),
                ('[album]\ntitle = "T"\n[art]\ncover = "c.jpg"\ndither = "bayer4"\n', (), "album-file-key"),
                ('[album]\ntitle = "T"\n[out]\nbackend = "flac"\n', (), "album-file-key"),
                ('[album]\ntitle = "T"\n[out]\nuli2_kbps = 80.5\n', (), "album-file-value"),
                ('[album]\ntitle = "T"\n[[track]]\nfile = "a.wav"\ngain = 2\n', (), "album-file-key"),
                ('[album]\ntitle = "T"\n[[track]]\ntitle = "no file"\n', (), "album-file-value"),
                ('[album]\ntitle = "T"\n[[track]]\nfile = "a.wav"\nstart_sample = 1.5\nend_sample = 9\n',
                 (), "album-file-value"),
                ('[album]\ntitle = "T"\n', ("a.wav",), "cover-fallback"),
                ('[album]\ntitle = "T"\n', ("cover.png", "cover.jpg", "a.wav"), "cover-fallback"),
                ('[album]\ntitle = "T"\n', ("cover.png",), "no-audio"),
            ]
            for index, (text, files, rule) in enumerate(cases):
                assets = root / "refuse" / str(index)
                assets.mkdir(parents=True)
                if text is not None:
                    (assets / ALBUM_FILE).write_text(text, encoding="utf-8")
                for name in files:
                    (assets / name).write_bytes(b"")
                try:
                    derive(assets)
                except Refusal as exc:
                    assert exc.rule == rule, f"case {index}: expected {rule!r}, got {exc.rule!r} ({exc.detail})"
                    print(f"  refused — {exc.rule}: {exc.detail.splitlines()[0]}")
                else:
                    raise AssertionError(f"case {index} ({rule}) was accepted")

        check("the README's complete example derives and passes --check-only on both codecs",
              readme_example_derives_and_passes_the_bake_checks)
        check("art style and codec settings are copied; fixture never is", copied_settings_are_the_test_albums)
        check("a title-only file: the defaults and both fallbacks, printed", defaults_and_fallbacks)
        check("quotes, backslashes and non-ASCII text survive the TOML round trip", text_survives_the_round_trip)
        check("each album-file refusal fires by name", refusals_by_name)

        def rom_names() -> None:
            # RB-1.4: the slug is the bake's fold, lowercased, runs of anything else -> one `-`.
            cases = {
                "Night Swim": "night-swim",
                "Tide Pool — Live": "tide-pool-live",
                "Ünïcødé  (Deluxe!)": "unicde-deluxe",
                '  Say "Hi" \\ 2026  ': "say-hi-2026",
                "日本の夜 Vol. 2": "vol-2",
            }
            for title, stem in cases.items():
                assert slug(title) == stem, f"{title!r} -> {slug(title)!r}, expected {stem!r}"
            base = {"album": {"title": "Night Swim"}, "out": {"backend": "uli2"}}
            flac = {"album": {"title": "Night Swim"}, "out": {"backend": "flac"}}
            assert rom_name(base, False) == "night-swim.gba"
            assert rom_name(base, True) == "night-swim-audited.gba"
            assert rom_name(flac, False) == "night-swim-flac.gba"
            assert rom_name(flac, True) == "night-swim-flac-audited.gba"
            for title in ("日本の夜", "—", "!!!"):
                try:
                    slug_config = {"album": {"title": title}, "out": {"backend": "uli2"}}
                    rom_name(slug_config, False)
                except Refusal as exc:
                    assert exc.rule == "title-slug-empty", exc.rule
                else:
                    raise AssertionError(f"{title!r} was given a ROM name")
            # ... and `derive` refuses it before anything else runs.
            assets = root / "slug"
            assets.mkdir()
            (assets / ALBUM_FILE).write_text('[album]\ntitle = "日本の夜"\n', encoding="utf-8")
            try:
                derive(assets)
            except Refusal as exc:
                assert exc.rule == "title-slug-empty", exc.rule
            else:
                raise AssertionError("derive accepted a title with no slug")
            print("  e.g. 'Tide Pool — Live' -> tide-pool-live.gba; '日本の夜' is refused (title-slug-empty)")

        check("the ROM's name is the title's slug, with the codec and audited suffixes", rom_names)

    print(f"legs: {legs}, failures: {failures}")
    return 1 if failures else 0


# --- the end-to-end witness (RB-1.5) ----------------------------------------------------

GENERATE = REPO / "album-generator" / "generate.sh"
CRATE = REPO / "examples" / "album_player"
#: What the generator must bake byte-for-byte like the tracked test album (review item 7): the
#: manifest, the generated module, the cover's tiles, the visualiser timeline and, on the ULI2 arm,
#: the `ULA2` stream.
WITNESS_FILES = ("assets/albm1.bin", "src/assets.rs", "assets/art1.bin", "assets/album.uli", "assets/alvz1.bin")


def _fixture_album_file(cover_name: str) -> str:
    """An album file that reproduces the tracked test album from inputs this tree tracks: its
    title, artist and year, a cover file, and its four tracks with their titles and windows."""
    test = tomllib.loads(TEST_ALBUM.read_text(encoding="utf-8"))
    album = {k: v for k, v in test["album"].items() if k in ACCEPTED["album"]}
    lines = ["[album]"] + [f"{_toml_key(k)} = {_toml_value(v)}" for k, v in album.items()]
    lines += ["", "[art]", f"cover = {_toml_value(cover_name)}"]
    if "viz" in test:
        lines += ["", "[viz]"] + [f"{_toml_key(k)} = {_toml_value(v)}"
                                  for k, v in test["viz"].items() if k in ACCEPTED["viz"]]
    for track in test["track"]:
        entry = {k: v for k, v in track.items() if k in ACCEPTED["track"]}
        entry["file"] = os.path.abspath(REPO / entry["file"])
        lines += ["", "[[track]]"] + [f"{_toml_key(k)} = {_toml_value(v)}" for k, v in entry.items()]
    return "\n".join(lines) + "\n"


def witness() -> int:
    """`generate.sh --self-test`'s end-to-end half: the generator is glue, not a second path.

    It runs the real script and the real make targets. ROMs go to a scratch folder
    (`ALBUM_GENERATE_BUILD_DIR`), so the user's `build/` and `assets/` are never touched. It
    finishes by re-baking the tracked test album, so the crate is left as a gate expects it.
    """
    failures = 0
    legs = 0
    env = dict(os.environ, PYTHONUNBUFFERED="1")
    # A caller's make variables (e.g. `make album-generate-check ALBUM=…`) must not reach the
    # bakes this witness runs: each names its own ALBUM and BACKEND.
    env.pop("MAKEFLAGS", None)
    env.pop("MFLAGS", None)

    def run(args: list[str], log: Path) -> subprocess.CompletedProcess:
        proc = subprocess.run(args, cwd=REPO, env=env, capture_output=True, text=True)
        log.write_text(proc.stdout + proc.stderr, encoding="utf-8")
        return proc

    def tail(proc: subprocess.CompletedProcess) -> str:
        return "\n    ".join((proc.stdout + proc.stderr).strip().splitlines()[-6:])

    def check(name: str, fn) -> None:
        nonlocal failures, legs
        legs += 1
        try:
            fn()
        except (Refusal, AssertionError, OSError, subprocess.SubprocessError) as exc:
            failures += 1
            print(f"FAIL {name}: {exc}")
        else:
            print(f"PASS {name}")

    tracked_cover = REPO / tomllib.loads(TEST_ALBUM.read_text(encoding="utf-8"))["art"]["cover"]
    make = ["make", "--no-print-directory"]
    bake_tracked = make + ["album-bake", f"ALBUM={TEST_ALBUM.relative_to(REPO)}", "BACKEND=uli2"]

    with tempfile.TemporaryDirectory(prefix="album-generate-witness-") as tmp:
        root = Path(tmp)
        build = root / "build"
        env["ALBUM_GENERATE_BUILD_DIR"] = str(build)

        def byte_identical_build_and_clean() -> None:
            # 1. The reference: a bake of the tracked album.toml on the ULI2 arm.
            proc = run(bake_tracked, root / "bake-tracked.log")
            assert proc.returncode == 0, f"make album-bake (tracked) failed:\n    {tail(proc)}"
            ref = root / "ref"
            for rel in WITNESS_FILES:
                (ref / rel).parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(CRATE / rel, ref / rel)
            # 2. The same album, brought: an album file and a copied (untracked) cover.
            assets = root / "fixture"
            assets.mkdir()
            shutil.copyfile(tracked_cover, assets / "cover.jpg")
            (assets / ALBUM_FILE).write_text(_fixture_album_file("cover.jpg"), encoding="utf-8")
            # `--verdict`: the tracked album declares `[play] at_end = "verdict"`, and `assets.rs`
            # carries it, so only a verdict build reproduces it byte for byte.
            proc = run([str(GENERATE), "--assets", str(assets), "--verdict"], root / "generate.log")
            assert proc.returncode == 0, f"generate.sh failed:\n    {tail(proc)}"
            for rel in WITNESS_FILES:
                assert (CRATE / rel).read_bytes() == (ref / rel).read_bytes(), \
                    f"{rel} differs from the tracked album's bake: the generator is not glue"
            rom = build / "bioluminescent.gba"
            assert rom.is_file() and rom.stat().st_size > 0, f"{rom} was not written"
            print(f"  {', '.join(WITNESS_FILES)}: byte-identical to the tracked album's bake")
            print(f"  ROM: build/{rom.name} ({rom.stat().st_size} bytes)")
            # 3. --clean removes the intermediates and keeps the build folder; --clean-all removes it.
            proc = run([str(GENERATE), "--clean"], root / "clean.log")
            assert proc.returncode == 0, f"--clean failed:\n    {tail(proc)}"
            assert not DERIVED.exists(), "--clean left the derived config"
            for rel in WITNESS_FILES:
                assert not (CRATE / rel).exists(), f"--clean left {rel}"
            assert rom.is_file(), "--clean removed the ROM; it must keep build/"
            proc = run([str(GENERATE), "--clean-all"], root / "clean-all.log")
            assert proc.returncode == 0, f"--clean-all failed:\n    {tail(proc)}"
            assert not build.exists(), "--clean-all left the build folder"
            print("  --clean kept build/; --clean-all removed it")

        def defaults_through_check_only() -> None:
            # A title-only album file beside a cover.jpg (untracked: the relaxed rule, proved from
            # the generator's side) and two audio files: the defaults and both fallbacks.
            assets = root / "defaults"
            assets.mkdir()
            (assets / ALBUM_FILE).write_text('[album]\ntitle = "Only A Title"\n', encoding="utf-8")
            shutil.copyfile(tracked_cover, assets / "cover.jpg")
            _wav(assets / "b second.wav", 4800)
            _wav(assets / "A first.wav", 4800)
            proc = run([str(GENERATE), "--assets", str(assets), "--check-only"], root / "defaults.log")
            out = proc.stdout + proc.stderr
            assert proc.returncode == 0, f"--check-only refused the defaults album:\n    {tail(proc)}"
            config = tomllib.loads(DERIVED.read_text(encoding="utf-8"))
            assert config["album"] == {"title": "Only A Title", "artist": "unknown"}, config["album"]
            assert Path(config["art"]["cover"]).name == "cover.jpg"
            assert [Path(t["file"]).name for t in config["track"]] == ["A first.wav", "b second.wav"]
            for printed in ("artist defaulted", "the one cover.* in the folder", "file-name order",
                            "nothing was baked or built"):
                assert printed in out, f"the run did not print {printed!r}"
            DERIVED.unlink()

        def negatives_through_check_only() -> None:
            cases = [
                ("no album file", None, 1, "album-file-missing"),
                ("no title", '[album]\nartist = "Someone"\n', 1, "album-file-value"),
                ("a key RB-1 does not accept", '[album]\ntitle = "T"\nfixture = true\n', 1, "album-file-key"),
                ("a 33rd track", '[album]\ntitle = "T"\n', 33, "over-track-count"),
            ]
            for name, text, n_audio, rule in cases:
                assets = root / "neg" / re.sub(r"\W+", "-", name)
                assets.mkdir(parents=True)
                shutil.copyfile(tracked_cover, assets / "cover.jpg")
                for i in range(n_audio):
                    _wav(assets / f"{i:02d}.wav", 480)
                if text is not None:
                    (assets / ALBUM_FILE).write_text(text, encoding="utf-8")
                proc = run([str(GENERATE), "--assets", str(assets), "--check-only"], assets / "run.log")
                out = proc.stdout + proc.stderr
                assert proc.returncode != 0, f"{name}: accepted"
                assert rule in out, f"{name}: expected {rule!r}, got:\n    {tail(proc)}"
                print(f"  {name}: refused — {rule}")
            DERIVED.unlink(missing_ok=True)

        check("the generator bakes the tracked test album byte-for-byte, builds, and cleans",
              byte_identical_build_and_clean)
        check("--check-only: the defaults and fallbacks, with an untracked cover accepted",
              defaults_through_check_only)
        check("--check-only: the named negatives", negatives_through_check_only)

        # Leave the crate as a gate expects it: the tracked test album, baked.
        proc = run(bake_tracked, root / "rebake.log")
        if proc.returncode != 0:
            failures += 1
            print(f"FAIL re-baking the tracked test album afterwards:\n    {tail(proc)}")

    print(f"witness legs: {legs}, failures: {failures}")
    return 1 if failures else 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Derive the bake's config from an album you bring (RB-1.3).")
    parser.add_argument("--self-test", action="store_true")
    sub = parser.add_subparsers(dest="command")
    d = sub.add_parser("derive", help="write the derived config from <assets>/album.toml")
    d.add_argument("--assets", type=Path, required=True)
    d.add_argument("--backend", default="uli2", choices=BACKENDS)
    d.add_argument("--variant", default="")
    d.add_argument("--audited", action="store_true", help="the audited image will be built (needs two tracks)")
    d.add_argument("--verdict", action="store_true",
                   help="end on the PASSED/FAILED verdict instead of returning to the boot screen")
    d.add_argument("--out", type=Path, default=DERIVED)
    r = sub.add_parser("rom-name", help="print the ROM's file name in build/ for the derived config")
    r.add_argument("--config", type=Path, default=DERIVED)
    r.add_argument("--audited", action="store_true")
    sub.add_parser("witness", help="the end-to-end witness generate.sh --self-test runs (minutes)")
    args = parser.parse_args(argv)
    try:
        if args.self_test:
            return self_test()
        if args.command == "derive":
            return run_derive(args.assets, args.backend, args.variant, args.out.resolve(), args.audited,
                              args.verdict)
        if args.command == "rom-name":
            config = tomllib.loads(args.config.read_text(encoding="utf-8"))
            print(rom_name(config, args.audited))
            return 0
        if args.command == "witness":
            return witness()
        parser.print_help()
        return 2
    except Refusal as exc:
        print(f"album_generate: refused — {exc.rule}: {exc.detail}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
