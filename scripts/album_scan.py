#!/usr/bin/env python3
"""Scan an album folder into an album file, and the interactive generator around it (RB-2).

`album-generator/generate.sh --scan` and `--interactive` call this. A folder of audio files and a
cover becomes `<folder>/album.toml`, the album file `album_generate.py` already reads, with the
source of every value written beside it as a comment. From then on that file is the album: the
person edits it, and the generator reads nothing else. The interactive loop shows what the GBA will
show (ASCII folds, shortened titles, the cover as drawn, whether the album fits the cart) and bakes
only when asked, through `generate.sh`, so there is still one implementation of "make a ROM".

What the scan decides, and from what (the first source that answers wins):

  title    the `album` tag most tracks share; the folder name (`Artist - Album (1999)`); the folder
  artist   `album_artist`, then the `artist` most tracks share; the folder name
  year     `date`/`year`/`originaldate`; a 4-digit year in the folder name
  order    `disc` then `track` tags, when every track has one and no two collide; otherwise the
           file names in natural order (`2` before `10`). Disagreement is written as a `# check:`
  titles   the `title` tag; else the file name without its leading number
  cover    the one image in the folder; with several, one named cover/front/folder/albumart,
           else the largest; with none, the picture embedded in the first track that has one,
           extracted to `cover-embedded.<ext>`

It encodes nothing and states no rate: the fit estimate and every limit are `album_bake.py`'s.

Usage:
  python3 scripts/album_scan.py scan --assets DIR [--rescan]
  python3 scripts/album_scan.py interactive [--assets DIR] [--backend uli2|flac] [--variant ID]
  python3 scripts/album_scan.py --self-test
"""
from __future__ import annotations

import argparse
import collections
import contextlib
import datetime
import io
import json
import os
import re
import shlex
import shutil
import subprocess
import sys
import tempfile
import tomllib
from dataclasses import dataclass, field
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(REPO / "scripts"))
import album_bake as bake  # noqa: E402  (the limits, the fit estimate, the title box)
import album_generate as gen  # noqa: E402  (the album file's reader and the derived config)
from album_prep import fold, read_tags  # noqa: E402  (the one ASCII fold; the bake's tag reader)

ALBUMS = REPO / "album-generator" / "albums"
GENERATE = REPO / "album-generator" / "generate.sh"
BUILD = Path(os.environ.get("ALBUM_GENERATE_BUILD_DIR", REPO / "album-generator" / "build"))
#: Anything ffmpeg decodes is a cover to the bake (`album_art.decode`); these are the names a scan
#: treats as pictures.
IMAGE_SUFFIXES = (".png", ".jpg", ".jpeg", ".webp", ".bmp", ".gif")
#: Picture names that mean "the front cover", most specific first.
COVER_STEMS = ("cover", "front", "folder", "albumart", "album")
#: Codecs that already threw audio away: re-encoding them to ULI2 loses quality twice.
LOSSY_CODECS = {"mp3", "mp2", "aac", "vorbis", "opus", "wmav1", "wmav2", "ac3", "eac3"}
def encode_wall(seconds: float) -> float:
    """A first encode's wall time on this machine, the bake's own estimate (`encode_estimate`:
    measured CPU per second of audio over the cores the encoder can use)."""
    threads = os.environ.get("ULI2_THREADS", "8")
    return bake.encode_estimate(seconds, int(threads) if threads.isdigit() else 8)
#: A leading track number in a file name: `01 `, `1-03 ` (disc 1, track 3), `A1 ` (vinyl side A).
#: The separator after it is part of the match, so the rest of the name is the title.
FILE_NUMBER = re.compile(
    r"^\s*(?:(?P<disc>\d{1,2})[-.](?P<dtrack>\d{1,3})|(?P<side>[A-Ha-h])(?P<stack>\d{1,2})|(?P<track>\d{1,3}))"
    r"(?!\d)\s*(?:[-._)]\s*)*"
)
YEAR = re.compile(r"(?<!\d)(1[89]\d\d|20\d\d)(?!\d)")
#: The visualiser a scanned album starts with (ruled 2026-12-10): on, no pulse, the pirate backdrop
#: scrolling at its normal speed. Every value is one the bake already accepts (`album_bake.VIZ_*`).
VIZ_DEFAULT = {"streams": ["loud", "beat"], "cover_pulse": "off", "backdrop": "pirate-bg",
               "backdrop_speed": "normal", "backdrop_pulse": "off"}
#: The comment a "visualiser off" choice leaves, so the interactive loop does not ask again.
VIZ_OFF_MARK = "# viz: off"
BACKGROUNDS = REPO / "assets" / "backgrounds"
#: Below this density the menu recommends a split over `[out] uli2_kbps`. It is the lowest density
#: this tree has baked (2026-12-10, 64 kbit/s, host-decoded, never listened to); nothing below it
#: has even been encoded here.
SPLIT_RECOMMEND_KBPS = 64


@dataclass
class Probe:
    path: Path
    duration: float = 0.0
    codec: str = ""
    tags: dict = field(default_factory=dict)
    picture_codec: str = ""  # the codec of an embedded cover, "" for none
    picture_stream: int = -1
    width: int = 0  # for an image: its size
    height: int = 0


def probe(path: Path) -> Probe:
    """One ffprobe call: duration, the audio codec, every tag (format and stream, keys lowercased),
    and an embedded picture if there is one. Works for every container ffmpeg reads."""
    proc = subprocess.run(
        ["ffprobe", "-v", "error", "-show_entries",
         "format=duration:format_tags:stream=index,codec_type,codec_name,width,height:stream_tags"
         ":stream_disposition=attached_pic", "-of", "json", str(path)],
        capture_output=True, text=True,
    )
    result = Probe(path)
    if proc.returncode != 0:
        return result
    data = json.loads(proc.stdout or "{}")
    fmt = data.get("format", {})
    try:
        result.duration = float(fmt.get("duration", 0) or 0)
    except ValueError:
        pass
    tags = {k.lower(): str(v).strip() for k, v in (fmt.get("tags") or {}).items()}
    for stream in data.get("streams", []):
        if stream.get("codec_type") == "audio" and not result.codec:
            result.codec = stream.get("codec_name", "")
            for key, value in (stream.get("tags") or {}).items():
                tags.setdefault(key.lower(), str(value).strip())
        elif stream.get("codec_type") == "video":
            if (stream.get("disposition") or {}).get("attached_pic") and not result.picture_codec:
                result.picture_codec = stream.get("codec_name", "")
                result.picture_stream = int(stream.get("index", -1))
            result.width = int(stream.get("width", 0) or 0)
            result.height = int(stream.get("height", 0) or 0)
    result.tags = {k: v for k, v in tags.items() if v}
    return result


def _tag(tags: dict, *names: str) -> str:
    for name in names:
        if tags.get(name):
            return tags[name]
    return ""


def _number(value: str) -> int | None:
    """`3`, `03`, `3/12` -> 3."""
    match = re.match(r"\s*(\d+)", value or "")
    return int(match.group(1)) if match else None


def _year(value: str) -> int | None:
    match = YEAR.search(value or "")
    return int(match.group(1)) if match else None


def natural_key(name: str) -> list:
    """`2 b` before `10 a`: digit runs compare as numbers, the rest case-insensitively."""
    return [(0, int(part), "") if part.isdigit() else (1, 0, part.casefold())
            for part in re.split(r"(\d+)", name) if part]


def title_from_name(stem: str, artist: str = "") -> str:
    """A file name as a title: the leading track number and its separator dropped, underscores as
    spaces, and an `Artist - ` prefix dropped when it is the album's artist."""
    rest = FILE_NUMBER.sub("", stem, count=1) or stem
    rest = rest.replace("_", " ").strip()
    if artist and rest.casefold().startswith(artist.casefold() + " - "):
        rest = rest[len(artist) + 3:].strip()
    return " ".join(rest.split()) or stem


def parse_folder(name: str) -> dict:
    """`Artist - Album (1999)`, `Artist - 1999 - Album`, `(1999) Album`, `Album`: what a folder
    name says, keyed `artist`/`title`/`year`."""
    out: dict = {}
    rest = name.replace("_", " ")
    bracketed = re.search(r"[\(\[]\s*(1[89]\d\d|20\d\d)\s*[\)\]]", rest)
    if bracketed:
        out["year"] = int(bracketed.group(1))
        rest = (rest[:bracketed.start()] + rest[bracketed.end():]).strip()
    parts = [p.strip() for p in re.split(r"\s+-\s+", rest) if p.strip()]
    for part in list(parts):
        if re.fullmatch(r"1[89]\d\d|20\d\d", part) and len(parts) > 1:
            out.setdefault("year", int(part))
            parts.remove(part)
    if len(parts) >= 2:
        out["artist"], out["title"] = parts[0], " - ".join(parts[1:])
    elif parts:
        out["title"] = parts[0]
    return out


def _consensus(values: list[str]) -> tuple[str, int]:
    """The most common non-empty value and how many share it."""
    counted = collections.Counter(v for v in values if v)
    if not counted:
        return "", 0
    value, count = counted.most_common(1)[0]
    return value, count


def _minutes(seconds: float) -> str:
    whole = round(seconds)
    return f"{whole // 60}:{whole % 60:02d}"


# --- the scan ----------------------------------------------------------------------------


@dataclass
class Scan:
    album: dict  # title, artist, year: (value, source)
    cover: tuple[str, str] | None  # (file name, source)
    tracks: list[dict]  # file, title, artist?, and comment facts
    checks: list[str]  # what a person should look at; written into the file as `# check:`
    notes: list[str]


def choose_cover(assets: Path, audio: list[Probe]) -> tuple[tuple[str, str] | None, list[str]]:
    images = sorted((p for p in assets.iterdir() if p.is_file() and p.suffix.lower() in IMAGE_SUFFIXES
                     and not p.name.startswith(".")), key=lambda p: natural_key(p.name))
    checks: list[str] = []
    if len(images) == 1:
        found = (images[0].name, "the one image in the folder")
    elif images:
        def rank(p: Path) -> tuple:
            stem = p.stem.casefold()
            named = next((i for i, s in enumerate(COVER_STEMS) if stem == s or stem.startswith(s)),
                         len(COVER_STEMS))
            info = probe(p)
            side = min(info.width, info.height)
            return (named, -side)
        best = min(images, key=rank)
        named = rank(best)[0] < len(COVER_STEMS)
        found = (best.name, f"{'its name' if named else 'the largest'} of {len(images)} images")
        checks.append(f"cover: {len(images)} images in the folder ({', '.join(p.name for p in images)}); "
                      f"chose {best.name}")
    else:
        source = next((p for p in audio if p.picture_codec), None)
        if source is None:
            checks.append("cover: no image in the folder and none embedded in the audio; add one and "
                          "name it in [art] cover")
            return None, checks
        suffix = ".png" if source.picture_codec == "png" else ".jpg"
        out = assets / f"cover-embedded{suffix}"
        proc = subprocess.run(
            ["ffmpeg", "-v", "error", "-y", "-i", str(source.path), "-map", f"0:{source.picture_stream}",
             "-c", "copy", "-frames:v", "1", str(out)],
            capture_output=True, text=True,
        )
        if proc.returncode != 0 or not out.is_file():
            checks.append(f"cover: extracting the picture embedded in {source.path.name} failed "
                          f"({proc.stderr.strip()}); add a cover image")
            return None, checks
        found = (out.name, f"extracted from {source.path.name}'s embedded picture")
    info = probe(assets / found[0])
    if info.width and info.height and info.width != info.height:
        checks.append(f"cover: {found[0]} is {info.width}x{info.height}, not square; the GBA shows its "
                      "centre square")
    return found, checks


def scan_folder(assets: Path) -> Scan:
    files = sorted((p for p in assets.iterdir() if p.is_file() and p.suffix.lower() in gen.AUDIO_SUFFIXES
                    and not p.name.startswith(".")), key=lambda p: natural_key(p.name))
    if not files:
        raise gen.Refusal("no-audio", f"{assets}: no audio file ({', '.join(gen.AUDIO_SUFFIXES)}) to scan")
    probes = [probe(p) for p in files]
    checks: list[str] = []
    notes: list[str] = []
    folder = parse_folder(assets.name)
    n = len(probes)

    # The album's own fields.
    album: dict = {}
    value, count = _consensus([_tag(p.tags, "album") for p in probes])
    if value:
        album["title"] = (value, "tag: album" + ("" if count == n else f" ({count} of {n} tracks)"))
    elif folder.get("title"):
        album["title"] = (folder["title"], "folder name")
    else:
        album["title"] = (assets.name, "folder name")
    value, count = _consensus([_tag(p.tags, "album_artist", "albumartist", "album artist") for p in probes])
    if value:
        album["artist"] = (value, "tag: album_artist")
    else:
        value, count = _consensus([_tag(p.tags, "artist") for p in probes])
        if value and count * 2 > n:
            album["artist"] = (value, "tag: artist" + ("" if count == n else f" ({count} of {n} tracks)"))
        elif value:
            album["artist"] = ("Various Artists", f"no artist is shared by most tracks ({count} of {n} at most)")
        elif folder.get("artist"):
            album["artist"] = (folder["artist"], "folder name")
        else:
            checks.append("artist: no tag and no `Artist - Album` folder name; the generator defaults "
                          f"to {gen.DEFAULT_ARTIST!r}")
    years = [_year(_tag(p.tags, "date", "year", "originaldate", "tdrc", "tyer")) for p in probes]
    year, count = _consensus([str(y) for y in years if y])
    if year:
        album["year"] = (int(year), "tag: date")
    elif folder.get("year"):
        album["year"] = (folder["year"], "folder name")
    if "title" in folder and album["title"][1].startswith("tag") and \
            fold(folder["title"]).casefold() != fold(album["title"][0]).casefold():
        notes.append(f"title: the tags say {album['title'][0]!r}, the folder name {folder['title']!r}; "
                     "the tags win")
    album_artist = album.get("artist", ("", ""))[0]

    # The order.
    numbered = [(_number(_tag(p.tags, "disc", "discnumber")) or 1, _number(_tag(p.tags, "track", "tracknumber")))
                for p in probes]
    by_name = list(range(n))
    have = sum(1 for _, t in numbered if t is not None)
    order, how = by_name, "file names in natural order"
    if have == n:
        if len(set(numbered)) == n:
            order = sorted(range(n), key=lambda i: (numbered[i], natural_key(files[i].name)))
            how = "disc and track tags"
            if order != by_name:
                checks.append("order: the track tags and the file names disagree; the tags were used. "
                              "Check the [[track]] order below")
        else:
            seen = collections.Counter(numbered)
            dup = sorted(f"{d}-{t}" for (d, t), c in seen.items() if c > 1)
            checks.append(f"order: track tags repeat ({', '.join(dup)}); used the file names instead")
    elif have:
        checks.append(f"order: only {have} of {n} tracks have a track tag; used the file names")
    elif not any(FILE_NUMBER.match(p.name) for p in files):
        checks.append("order: no track tags and no numbered file names; the order is alphabetical")
    discs = sorted({d for d, _ in numbered})
    if how.startswith("disc") and len(discs) > 1:
        notes.append(f"discs: {len(discs)} discs, played one after another in one ROM")

    tracks = []
    for i in order:
        p = probes[i]
        title = _tag(p.tags, "title")
        entry = {"file": files[i].name,
                 "title": title or title_from_name(files[i].stem, album_artist),
                 "title_source": "tag" if title else "file name",
                 "seconds": p.duration, "codec": p.codec,
                 "number": numbered[i]}
        artist = _tag(p.tags, "artist")
        if artist and album_artist and artist != album_artist:
            entry["artist"] = artist
        tracks.append(entry)
    if n > bake.MAX_TRACKS:
        checks.append(f"tracks: {n} audio files; a ROM carries at most {bake.MAX_TRACKS}. Remove some, "
                      "or split the album into two folders")
    lossy = sorted({p.codec for p in probes if p.codec in LOSSY_CODECS})
    if lossy:
        notes.append(f"sources: {', '.join(lossy)} is already lossy, so the ROM re-encodes compressed audio; "
                     "a lossless copy (FLAC/WAV) sounds better if you have one")
    cover, cover_checks = choose_cover(assets, probes)
    checks += cover_checks
    return Scan(album, cover, tracks, checks, notes)


def scan_text(scan: Scan, assets: Path) -> str:
    """The album file, with each value's source as a comment. `album_generate.read_album_file`
    reads it; comments are TOML's, so the file carries no key the build would ignore."""
    v = gen._toml_value
    lines = [
        f"# Album file for album-generator, written by a scan of this folder on {datetime.date.today()}.",
        "# It is yours to edit: from now on the generator reads only this file (`--rescan` writes it",
        "# again, keeping the old one as album.toml.bak). Tracks play in the order listed. The comment",
        "# beside a value says where the scan found it. Delete a `# check:` line once you have checked it.",
    ]
    lines += [f"# check: {c}" for c in scan.checks]
    lines += ["", "[album]"]
    for key in ("title", "artist", "year"):
        if key in scan.album:
            value, source = scan.album[key]
            lines.append(f"{key:<6} = {v(value)}  # {source}")
    if scan.cover is not None:
        lines += ["", "[art]", f"cover = {v(scan.cover[0])}  # {scan.cover[1]}"]
    lines += [""] + viz_lines(VIZ_DEFAULT)
    lines += [
        "",
        "# For an album too long for the cart at ULI2's product density (about 102 kbit/s, ~40 min):",
        "# a lower density in kbit/s. Below the product density the fidelity cost is unmeasured.",
        "# [out]",
        "# uli2_kbps = 80",
    ]
    for track in scan.tracks:
        disc, number = track["number"]
        facts = [_minutes(track["seconds"]), track["codec"] or "?"]
        if number is not None:
            facts.append(f"tag disc {disc} track {number}")
        lines += ["", f"[[track]]  # {' · '.join(facts)}", f"file  = {v(track['file'])}",
                  f"title = {v(track['title'])}  # {track['title_source']}"]
        if "artist" in track:
            lines.append(f"artist = {v(track['artist'])}  # tag: artist (not the album's)")
    return "\n".join(lines) + "\n"


def write_scan(assets: Path, rescan: bool = False) -> tuple[Path, Scan]:
    target = assets / gen.ALBUM_FILE
    if target.exists() and not rescan:
        raise gen.Refusal("album-file-exists",
                          f"{target} exists; it is the album now. Edit it, or scan again with --rescan "
                          "(the old file is kept as album.toml.bak)")
    scan = scan_folder(assets)
    text = scan_text(scan, assets)
    if target.exists():
        shutil.copyfile(target, assets / (gen.ALBUM_FILE + ".bak"))
    tmp = target.with_name(target.name + ".tmp")
    tmp.write_text(text, encoding="utf-8")
    gen.read_album_file(tmp)
    tmp.replace(target)
    return target, scan


def set_kbps(path: Path, kbps: int | None) -> None:
    """Write (or, with None, remove) `[out] uli2_kbps` in an album file, by line, so every comment
    and every other line the person wrote is kept. The result is re-read to prove it."""
    lines = path.read_text(encoding="utf-8").splitlines()
    header = re.compile(r"^\s*\[\s*out\s*\]\s*(#.*)?$")
    start = next((i for i, line in enumerate(lines) if header.match(line)), None)
    if start is None:
        if kbps is not None:
            at = next((i for i, line in enumerate(lines) if re.match(r"^\s*\[\[\s*track\s*\]\]", line)),
                      len(lines))
            lines[at:at] = ["[out]", f"uli2_kbps = {kbps}", ""]
    else:
        end = next((i for i in range(start + 1, len(lines)) if re.match(r"^\s*\[", lines[i])), len(lines))
        key = next((i for i in range(start + 1, end) if re.match(r"^\s*uli2_kbps\s*=", lines[i])), None)
        if key is not None and kbps is None:
            del lines[key]
        elif key is not None:
            lines[key] = f"uli2_kbps = {kbps}"
        elif kbps is not None:
            lines.insert(start + 1, f"uli2_kbps = {kbps}")
    text = "\n".join(lines) + "\n"
    doc = tomllib.loads(text)
    if doc.get("out", {}).get("uli2_kbps") != kbps:
        raise AssertionError(f"set_kbps({kbps}) did not read back")
    path.write_text(text, encoding="utf-8")


# --- the visualiser ----------------------------------------------------------------------

VIZ_COMMENTS = {
    "streams": "the music analysis the visualiser reads (adds a level-meter screen, L/R)",
    "cover_pulse": "the cover brightens on each beat: off, subtle, medium or strong",
    "backdrop": "a scrolling picture behind every screen, from assets/backgrounds/, or \"none\"",
    "backdrop_speed": "still (no scrolling), slow, normal or fast",
    "backdrop_pulse": "the backdrop brightens on each beat: off, subtle, medium or strong",
    "backdrop_motion": "music (follows the loudness) or steady (one even speed)",
}


def viz_lines(viz: dict) -> list[str]:
    v = gen._toml_value
    return ["[viz]  # the visualiser; the interactive generator's [v] changes it"] + [
        f"{key} = {v(value)}  # {VIZ_COMMENTS.get(key, '')}".rstrip(" #") for key, value in viz.items()]


def backgrounds() -> list[str]:
    """The backdrop pictures this tree has: `assets/backgrounds/<name>.aseprite`."""
    return sorted(p.stem for p in BACKGROUNDS.glob("*.aseprite"))


def viz_state(path: Path) -> dict | None | str:
    """The album file's visualiser: its `[viz]` table, None when the person turned it off, or
    "unasked" when the file says neither (an album file from before the question existed)."""
    text = path.read_text(encoding="utf-8")
    doc = tomllib.loads(text)
    if "viz" in doc:
        return doc["viz"]
    if any(line.startswith(VIZ_OFF_MARK) for line in text.splitlines()):
        return None
    return "unasked"


def set_viz(path: Path, viz: dict | None) -> None:
    """Write the visualiser choice into an album file, keeping every other line. The old `[viz]`
    header and the key lines under it go; `None` leaves `VIZ_OFF_MARK` instead. The new block goes
    where the old one was, else before the first `[[track]]`. The result is re-read to prove it."""
    lines = path.read_text(encoding="utf-8").splitlines()
    lines = [line for line in lines if not line.startswith(VIZ_OFF_MARK)]
    header = re.compile(r"^\s*\[\s*viz\s*\]")
    at = next((i for i, line in enumerate(lines) if header.match(line)), None)
    if at is not None:
        end = at + 1
        while end < len(lines) and (re.match(r"^\s*[A-Za-z_]+\s*=", lines[end]) or not lines[end].strip()):
            end += 1
        del lines[at:end]
    else:
        at = next((i for i, line in enumerate(lines) if re.match(r"^\s*\[\[\s*track\s*\]\]", line)), len(lines))
    block = viz_lines(viz) if viz else [f"{VIZ_OFF_MARK} (no music analysis, no backdrop, no pulse); the "
                                        "interactive generator's [v] turns it on"]
    lines[at:at] = block + [""]
    text = "\n".join(lines) + "\n"
    if tomllib.loads(text).get("viz") != (viz or None):
        raise AssertionError("set_viz did not read back")
    path.write_text(text, encoding="utf-8")


def ask_viz(current: dict | None | str, ask=None) -> dict | None:
    """The visualiser questions. Each default is the album's current choice, else `VIZ_DEFAULT`;
    pressing Enter keeps it. Returns the `[viz]` table to write, or None for off."""
    ask = ask or _ask
    base = dict(VIZ_DEFAULT) if not isinstance(current, dict) else {
        "cover_pulse": current.get("cover_pulse", "off"),
        "backdrop": current.get("backdrop", "none"),
        "backdrop_speed": current.get("backdrop_speed", "normal"),
        "backdrop_pulse": current.get("backdrop_pulse", "off")}
    on_default = current is not None

    def choose(prompt: str, options: list[str], default: str) -> str:
        while True:
            answer = ask(f"{prompt} [{'/'.join(options)}] ({default}): ").strip().lower() or default
            if answer in options:
                return answer
            print(f"  {answer!r} is not one of {', '.join(options)}")

    print("Visualiser: the player analyses the music once at bake time. That adds a level-meter screen "
          "(L/R), lets the cover and backdrop pulse on the beat, and lets the backdrop move with the music.")
    if choose("Visualiser on?", ["y", "n"], "y" if on_default else "n") == "n":
        return None
    pulse = choose("Pulse on the beat (cover and backdrop)?", list(bake.VIZ_PULSES),
                   base["cover_pulse"] if base["cover_pulse"] != "off" else base["backdrop_pulse"])
    pictures = backgrounds()
    backdrop = choose("Backdrop picture?", pictures + ["none"],
                      base["backdrop"] if base["backdrop"] in pictures + ["none"] else "none")
    viz = {"streams": ["loud", "beat"], "cover_pulse": pulse}
    if backdrop != "none":
        scrolling = base["backdrop_speed"] != "still"
        scroll = choose("Scroll the backdrop?", ["y", "n"], "y" if scrolling else "n")
        speed = base["backdrop_speed"] if scrolling else "normal"
        viz.update({"backdrop": backdrop, "backdrop_speed": speed if scroll == "y" else "still",
                    "backdrop_pulse": pulse})
        if isinstance(current, dict) and "backdrop_motion" in current:
            viz["backdrop_motion"] = current["backdrop_motion"]
    return viz


def viz_summary(config) -> str:
    if not config.viz_streams:
        return "viz: off (no analysis, no level meter, no pulse, no backdrop) — [v] to change"
    parts = [f"pulse {config.viz_cover_pulse}"]
    if config.viz_backdrop:
        moving = ("not scrolling" if config.viz_backdrop_speed == "still"
                  else f"scrolling ({config.viz_backdrop_speed}, {config.viz_backdrop_motion})")
        parts.append(f"backdrop {config.viz_backdrop}, {moving}")
    else:
        parts.append("no backdrop")
    return f"viz: on — {'; '.join(parts)}; level meter on L/R"


# --- the split ---------------------------------------------------------------------------


def plan_parts(lengths: list[int], fits, cuts: set[int]) -> list[tuple[int, int]] | None:
    """Contiguous parts of the track list: the fewest, then the most even (the longest part as short
    as it can be). `fits(i, j)` says whether tracks i..j-1 make one ROM; `cuts` are the indices a
    part may start at (0 and len are always allowed). None when no cut set makes every part fit,
    e.g. one track longer than a cart."""
    n = len(lengths)
    allowed = sorted(set(cuts) | {0, n})
    prefix = [0]
    for length in lengths:
        prefix.append(prefix[-1] + length)
    # best[j] = (parts, longest part, start of the last part) for tracks 0..j-1.
    best: dict[int, tuple[int, int, int]] = {0: (0, 0, -1)}
    for j in allowed[1:]:
        options = [(best[i][0] + 1, max(best[i][1], prefix[j] - prefix[i]), i)
                   for i in allowed if i < j and i in best and fits(i, j)]
        if options:
            best[j] = min(options)
    if n not in best:
        return None
    parts, j = [], n
    while j > 0:
        i = best[j][2]
        parts.append((i, j))
        j = i
    return parts[::-1]


def split_for(config, facts, samples: list[int], discs: list[int]) -> list[tuple[int, int]] | None:
    """The split the menu offers: every part fits the cart at the **product** density (the one
    density whose sound is measured) and carries at most `MAX_TRACKS`. Disc boundaries are used
    when cutting only there needs no more ROMs than cutting anywhere."""
    def fits(i: int, j: int) -> bool:
        return j - i <= bake.MAX_TRACKS and bake.fit_estimate(config, facts, samples[i:j])["product_fits"]

    anywhere = plan_parts(samples, fits, set(range(len(samples))))
    if anywhere is None:
        return None
    by_disc = plan_parts(samples, fits, {i for i in range(1, len(discs)) if discs[i] != discs[i - 1]})
    return by_disc if by_disc is not None and len(by_disc) == len(anywhere) else anywhere


def split_lines(parts, samples: list[int], rate_hz: int, discs: list[int], recommended: bool) -> list[str]:
    if parts is None:
        return ["split: not possible at track boundaries (a single track is longer than a cart at the "
                "product density)"]
    on_discs = len(set(discs)) > 1 and all(i == 0 or discs[i] != discs[i - 1] for i, _ in parts)
    spans = ", ".join(f"tracks {i + 1}-{j} ({_minutes(sum(samples[i:j]) / rate_hz)})" for i, j in parts)
    lines = [f"split: {len(parts)} ROMs at the product density"
             + (", cut at disc boundaries" if on_discs else "") + f": {spans}"]
    if recommended:
        lines.append(f"split: recommended — the density that fits one ROM is below {SPLIT_RECOMMEND_KBPS} "
                     "kbit/s, which nothing here has baked")
    return lines


def part_folder(assets: Path, index: int, count: int) -> Path:
    return assets.parent / f"{assets.name} ({index} of {count})"


def write_split(assets: Path, parts: list[tuple[int, int]], replace: bool = False) -> list[Path]:
    """One album folder per part, beside the original: `<folder> (1 of 3)/album.toml`, each naming
    the original's audio and cover by relative path (nothing is copied). The album file is the
    original's as it stands, so a person's edits carry over. Each part's title gains `(i of n)`,
    which also gives each ROM its own name. `[out] uli2_kbps` is not carried: a part fits at the
    product density by construction."""
    album_file = assets / gen.ALBUM_FILE
    doc = gen.read_album_file(album_file)
    config, _ = gen.derive(assets)
    tracks = config["track"]
    count = len(parts)
    folders = [part_folder(assets, i + 1, count) for i in range(count)]
    taken = [f for f in folders if (f / gen.ALBUM_FILE).exists()]
    if taken and not replace:
        raise gen.Refusal("split-exists", f"{taken[0]} already holds an album file; replace it explicitly")
    v = gen._toml_value
    for index, ((start, end), folder) in enumerate(zip(parts, folders), 1):
        folder.mkdir(exist_ok=True)
        rel = lambda path: os.path.relpath(path, folder)  # noqa: E731
        album = dict(doc["album"])
        album["title"] = f"{album['title']} ({index} of {count})"
        lines = [
            f"# Part {index} of {count} of {assets.name}: its tracks {start + 1}-{end}, written by the",
            f"# album generator's split on {datetime.date.today()} from {album_file.name} there. The audio",
            "# and cover stay in that folder; the paths below point at them. Yours to edit.",
            "", "[album]",
        ]
        lines += [f"{k:<6} = {v(val)}" for k, val in album.items()]
        lines += ["", "[art]", f"cover = {v(rel(config['art']['cover']))}"]
        if doc.get("viz"):
            lines += ["", "[viz]"] + [f"{k} = {v(val)}" for k, val in doc["viz"].items()]
        for track in tracks[start:end]:
            lines += ["", "[[track]]"]
            lines += [f"{k} = {v(rel(val) if k == 'file' else val)}" for k, val in track.items()]
        target = folder / gen.ALBUM_FILE
        tmp = target.with_name(target.name + ".tmp")
        tmp.write_text("\n".join(lines) + "\n", encoding="utf-8")
        gen.read_album_file(tmp)
        tmp.replace(target)
    return folders


# --- the summary -------------------------------------------------------------------------


@dataclass
class Summary:
    lines: list[str]
    ok: bool  # every check passed: the album can be baked as it stands
    fit: dict | None  # the ULI2 fit estimate, when one was computed
    preview: Path | None


def summarize(assets: Path, backend: str, variant: str = "") -> Summary:
    """What the GBA will show and whether the album can be baked, from the album file as it stands.

    The verdict is `album_bake.check_only`'s on the derived config, so there is one copy of each
    rule; the rest is read from the same config with the bake's own functions (the fold, the title
    box, the fit estimate)."""
    lines: list[str] = []
    album_file = assets / gen.ALBUM_FILE
    checks = [line[len("# check:"):].strip() for line in album_file.read_text(encoding="utf-8").splitlines()
              if line.startswith("# check:")] if album_file.is_file() else []
    try:
        config_doc, notes = gen.derive(assets, backend, variant)
    except gen.Refusal as exc:
        return Summary([f"refused — {exc.rule}: {exc.detail}"], False, None, None)
    work = Path(tempfile.mkdtemp(prefix="album-scan-"))
    try:
        derived = work / "album-generated.toml"
        gen.write_config(config_doc, derived, album_file)
        slug = gen.slug(config_doc["album"]["title"])
        preview = BUILD / f"{slug}-cover-preview.png"
        verdict = io.StringIO()
        refusal = None
        try:
            with contextlib.redirect_stdout(verdict):
                bake.check_only(derived, backend, preview)
        except bake.Refusal as exc:
            refusal = exc
        try:
            body, fit = _details(derived, backend, config_doc, work)
        except bake.Refusal as exc:
            body, fit = [f"(details unavailable: {exc.rule})"], None
    finally:
        shutil.rmtree(work, ignore_errors=True)
    rom = gen.rom_name(config_doc, False)
    lines += body
    lines.append(f"ROM: {BUILD.relative_to(REPO) if BUILD.is_relative_to(REPO) else BUILD}/{rom}")
    if preview.is_file():
        lines.append(f"cover preview (as the GBA draws it): {preview}")
    for check in checks:
        lines.append(f"check: {check}")
    if refusal is not None:
        lines.append(f"refused — {refusal.rule}: {refusal.detail}")
    return Summary(lines, refusal is None, fit, preview if preview.is_file() else None)


def _details(derived: Path, backend: str, config_doc: dict, work: Path) -> tuple[list[str], dict | None]:
    config = bake.Config(derived, backend)
    _spec, _variant, facts = bake.layout_for(config.layout_variant, chrome_skin=config.layout_chrome)
    bake.prepare_art(config, facts, work / "art")
    album = config_doc["album"]
    lines = []

    def shown(text: str) -> str:
        folded = fold(text)
        return f"{folded!r}" + (f"  (ASCII for {text!r})" if folded != " ".join(text.split()) else "")

    head = f"{shown(album['title'])} by {shown(album.get('artist', gen.DEFAULT_ARTIST))}"
    lines.append(head + (f", {album['year']}" if "year" in album else ", no year"))
    samples = [bake.estimate_track_samples(t, config.rate_hz) for t in config.tracks]
    codecs = {}
    shortened = 0
    width = max(len(str(len(config.tracks))), 2)
    for track, n in zip(config.tracks, samples):
        source = track.source()
        tags = read_tags(source) if track.title is None or track.artist is None else {}
        title = track.title if track.title is not None else tags.get("title", source.stem)
        folded = fold(title)
        rendered, whole = facts.title_render(folded)
        codecs.setdefault(str(source), probe(source).codec)
        row = f"  {track.index + 1:>{width}}. {folded:<34} {_minutes(n / config.rate_hz):>6}  {source.name}"
        lines.append(row)
        if folded != " ".join(title.split()):
            lines.append(f"  {'':>{width}}  ASCII for {title!r}")
        if not whole:
            shortened += 1
            lines.append(f"  {'':>{width}}  shortened on screen to {rendered!r}")
        artist = track.artist if track.artist is not None else None
        if artist:
            lines.append(f"  {'':>{width}}  artist {shown(artist)}")
    if shortened:
        lines.append(f"titles: {shortened} shortened to fit the title box (printed, never refused)")
    lossy = sorted({c for c in codecs.values() if c in LOSSY_CODECS})
    if lossy:
        lines.append(f"sources: {', '.join(lossy)} is lossy; the ROM re-encodes compressed audio")
    lines.append(viz_summary(config))
    fit = None
    seconds = sum(samples) / config.rate_hz
    if backend == "uli2":
        fit = bake.fit_estimate(config, facts, samples)
        lines += bake.fit_lines(fit)
        if not fit["product_fits"]:
            discs = [_number(_tag(probe(t.source()).tags, "disc", "discnumber")) or 1 for t in config.tracks]
            fit["split"] = parts = split_for(config, facts, samples, discs)
            fit["split_recommended"] = fit["fit_kbps"] is None or fit["fit_kbps"] < SPLIT_RECOMMEND_KBPS
            lines += split_lines(parts, samples, config.rate_hz, discs, fit["split_recommended"])
        lines.append(f"encode: about {_minutes(encode_wall(seconds))} the first time "
                     f"(ULI2, on this machine's {os.cpu_count()} cores); a repeat of the same audio reads the cache")
    else:
        lines.append(f"codec: FLAC, lossless; its size is known only after the pack. It fits far less "
                     f"audio than ULI2 (about {bake.R2_MINUTES_PER_CART:g} minutes of music on a 32 MiB "
                     "cart was measured), so ULI2 is the default")
    return lines, fit


# --- the interactive loop ----------------------------------------------------------------


def _ask(prompt: str) -> str:
    try:
        return input(prompt).strip()
    except EOFError:
        return "q"


def pick_folder() -> Path | None:
    folders = sorted((p for p in ALBUMS.iterdir() if p.is_dir() and not p.name.startswith(".")),
                     key=lambda p: natural_key(p.name)) if ALBUMS.is_dir() else []
    if not folders:
        print(f"album_scan: no album folders in {ALBUMS.relative_to(REPO)}/. Put one folder per album "
              "there (audio files and a cover), or pass --assets DIR.")
        return None
    print(f"Album folders in {ALBUMS.relative_to(REPO)}/:")
    names = {f.name for f in folders}
    for i, folder in enumerate(folders, 1):
        state = "album.toml" if (folder / gen.ALBUM_FILE).is_file() else "not scanned"
        split = next((n for n in range(2, 33) if f"{folder.name} (1 of {n})" in names), None)
        if split:
            state += f"; split into the {split} parts below"
        print(f"  {i}. {folder.name}  ({state})")
    answer = _ask("Which album? [number, q to quit] ")
    if answer.isdigit() and 1 <= int(answer) <= len(folders):
        return folders[int(answer) - 1]
    return None


def _edit(path: Path) -> None:
    editor = os.environ.get("VISUAL") or os.environ.get("EDITOR")
    command = shlex.split(editor) if editor else [next((e for e in ("nano", "vim", "vi") if shutil.which(e)), "vi")]
    subprocess.run(command + [str(path)])


def interactive(assets: Path | None, backend: str, variant: str) -> int:
    if not sys.stdin.isatty():
        print("album_scan: --interactive needs a terminal; use --scan and then generate.sh", file=sys.stderr)
        return 2
    if assets is None:
        assets = pick_folder()
        if assets is None:
            return 2
    assets = Path(os.path.abspath(assets))
    album_file = assets / gen.ALBUM_FILE
    scanned = False
    if not album_file.is_file():
        print(f"Scanning {assets.name} ...")
        _, scan = write_scan(assets)
        print(f"Wrote {album_file}")
        for note in scan.notes:
            print(f"  {note}")
        scanned = True
    # The visualiser is asked once per album: right after a scan (with the defaults the scan wrote
    # preselected), and for an album file that records no choice either way.
    state = viz_state(album_file)
    if scanned or state == "unasked":
        print()
        set_viz(album_file, ask_viz(state))
    while True:
        print()
        print(f"== {assets.name} — {backend.upper()} ==")
        summary = summarize(assets, backend, variant)
        for line in summary.lines:
            print(line)
        print()
        choices = []
        parts = (summary.fit or {}).get("split") if backend == "uli2" else None
        split_choice = f"[s]plit into {len(parts)} ROMs at full quality" if parts else ""
        if parts and summary.fit.get("split_recommended"):
            choices.append(split_choice + " (recommended)")
        if summary.ok:
            choices.append("[b]ake")
        choices += ["[e]dit album.toml", "[v]isualiser", "[r]escan the folder"]
        if backend == "uli2":
            choices.append("[k] set the ULI2 bitrate")
        if parts and not summary.fit.get("split_recommended"):
            choices.append(split_choice)
        choices += [f"[c]odec: use {'FLAC' if backend == 'uli2' else 'ULI2'}", "[q]uit"]
        answer = _ask(", ".join(choices) + "? ").lower()[:1]
        if answer == "b" and summary.ok:
            command = [str(GENERATE), "--assets", str(assets), "--backend", backend]
            if variant:
                command += ["--variant", variant]
            print("$ " + " ".join(shlex.quote(c) for c in command))
            return subprocess.run(command).returncode
        if answer == "e":
            _edit(album_file)
        elif answer == "r":
            if _ask("Scan the folder again and replace album.toml (kept as album.toml.bak)? [y/N] ").lower() == "y":
                kept = viz_state(album_file)
                _, scan = write_scan(assets, rescan=True)
                if kept != "unasked":
                    set_viz(album_file, kept)  # a rescan reads the folder again, not the visualiser choice
                for note in scan.notes:
                    print(f"  {note}")
        elif answer == "k" and backend == "uli2":
            fit = summary.fit
            suggest = fit["fit_kbps"] if fit and not fit["product_fits"] else None
            print(f"ULI2's product density is {bake.ULI2_BYTES_PER_SECOND * 8 / 1000:.1f} kbit/s, the only one "
                  "whose sound has been measured. A lower one fits more minutes on the cart; how much quality "
                  "it costs has not been measured, so listen to the ROM before you share it.")
            hint = f", {suggest} fits this album" if suggest else ""
            raw = _ask(f"kbit/s ({bake.ULI2_KBPS_FLOOR}..{bake.ULI2_BYTES_PER_SECOND // bake.ULI2_KBPS_BYTES}"
                       f"{hint}; empty for the product density): ")
            if raw == "":
                set_kbps(album_file, None)
            elif raw.isdigit():
                set_kbps(album_file, int(raw))
            else:
                print(f"{raw!r} is not a whole number of kbit/s")
        elif answer == "v":
            set_viz(album_file, ask_viz(viz_state(album_file)))
        elif answer == "s" and parts:
            code = split_interactive(assets, parts, variant)
            if code is not None:
                return code
        elif answer == "c":
            backend = "flac" if backend == "uli2" else "uli2"
        elif answer == "q":
            return 0


def split_interactive(assets: Path, parts: list[tuple[int, int]], variant: str) -> int | None:
    """Write the part folders, show that each one fits, and offer to bake them all. None returns
    to the menu (the person declined)."""
    folders = [part_folder(assets, i + 1, len(parts)) for i in range(len(parts))]
    print("This writes, beside this folder:")
    for folder, (i, j) in zip(folders, parts):
        print(f"  {folder.name}/album.toml   tracks {i + 1}-{j}")
    print("Each points at this folder's audio and cover; nothing is copied. This folder's album.toml "
          "is not changed.")
    if _ask("Write them? [y/N] ").lower() != "y":
        return None
    replace = False
    if any((f / gen.ALBUM_FILE).exists() for f in folders):
        replace = _ask("Some of those folders already hold an album file. Replace them? [y/N] ").lower() == "y"
        if not replace:
            return None
    write_split(assets, parts, replace=replace)
    seconds = 0.0
    for folder in folders:
        summary = summarize(folder, "uli2", variant)
        verdict = next((line for line in summary.lines if line.startswith("fit:")), "fit: ?")
        print(f"  {folder.name}: {'ok' if summary.ok else 'REFUSED'} — {verdict[5:]}")
        if not summary.ok:
            print("    " + summary.lines[-1])
            return 1
        if summary.fit:
            seconds += summary.fit["seconds"]
    answer = _ask(f"Bake all {len(folders)} now, one after another (about "
                  f"{_minutes(encode_wall(seconds))} of encoding the first time)? [y/N] ")
    if answer.lower() != "y":
        print("Each part is now an album folder of its own: pick it from the list, or run")
        print(f"  album-generator/generate.sh --album {shlex.quote(folders[0].name)}")
        return 0
    for index, folder in enumerate(folders, 1):
        command = [str(GENERATE), "--assets", str(folder), "--backend", "uli2"]
        if variant:
            command += ["--variant", variant]
        print(f"\n=== part {index} of {len(folders)}: {folder.name} ===")
        print("$ " + " ".join(shlex.quote(c) for c in command))
        code = subprocess.run(command).returncode
        if code != 0:
            print(f"album_scan: {folder.name} failed (exit {code}); the parts after it were not baked")
            return code
    return 0


# --- self-test ---------------------------------------------------------------------------


def _tone(path: Path, seconds: float = 0.2, **tags: str) -> None:
    """A short tagged file in whatever format its suffix names, made by ffmpeg."""
    meta = []
    for key, value in tags.items():
        meta += ["-metadata", f"{key}={value}"]
    proc = subprocess.run(
        ["ffmpeg", "-v", "error", "-y", "-f", "lavfi", "-i", f"sine=frequency=440:duration={seconds}",
         "-ac", "2", *meta, str(path)],
        capture_output=True, text=True,
    )
    assert proc.returncode == 0, f"ffmpeg {path.name}: {proc.stderr}"


def self_test() -> int:
    failures = 0
    legs = 0

    def check(name: str, fn) -> None:
        nonlocal failures, legs
        legs += 1
        try:
            fn()
        except (gen.Refusal, bake.Refusal, AssertionError, OSError, subprocess.SubprocessError) as exc:
            failures += 1
            print(f"FAIL {name}: {exc}")
        else:
            print(f"PASS {name}")

    tracked_cover = REPO / "assets" / "images" / "bioluminescent.jpeg"
    global BUILD
    saved_build = BUILD
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        # The summaries write cover previews; a self-test must never write into the person's build/.
        BUILD = root / "build"

        def tags_decide_and_disagreement_is_flagged() -> None:
            assets = root / "Wrong Folder - Wrong Title (1980)"
            assets.mkdir()
            shutil.copyfile(tracked_cover, assets / "front.jpg")
            shutil.copyfile(tracked_cover, assets / "back.jpg")
            common = {"album": "Night Swim", "album_artist": "Harbour Lights", "date": "2019-05-01"}
            _tone(assets / "a.flac", title="Undertow", track="2", **common)
            _tone(assets / "b.flac", title="Shoreline", track="1/2", **common, artist="Harbour Lights")
            _tone(assets / "c.flac", title="Björk Cover", track="3", **common, artist="Mara")
            target, scan = write_scan(assets)
            doc = gen.read_album_file(target)
            assert doc["album"] == {"title": "Night Swim", "artist": "Harbour Lights", "year": 2019}, doc["album"]
            assert [t["file"] for t in doc["track"]] == ["b.flac", "a.flac", "c.flac"], doc["track"]
            assert [t["title"] for t in doc["track"]] == ["Shoreline", "Undertow", "Björk Cover"]
            assert doc["track"][2]["artist"] == "Mara" and "artist" not in doc["track"][0]
            assert doc["art"]["cover"] == "front.jpg", doc["art"]
            assert any(c.startswith("order:") for c in scan.checks), scan.checks
            assert any(c.startswith("cover: 2 images") for c in scan.checks), scan.checks
            assert "# check: order:" in target.read_text(encoding="utf-8")
            try:
                write_scan(assets)
            except gen.Refusal as exc:
                assert exc.rule == "album-file-exists", exc.rule
            else:
                raise AssertionError("a second scan overwrote the album file")
            write_scan(assets, rescan=True)
            assert (assets / "album.toml.bak").is_file(), "--rescan kept no backup"
            summary = summarize(assets, "uli2")
            text = "\n".join(summary.lines)
            assert summary.ok, text
            assert "ASCII for 'Björk Cover'" in text, text
            assert "fit:" in text and "(fits)" in text, text
            assert summary.preview is not None and summary.preview.is_file()
            summary.preview.unlink()
            print("  tags order the tracks; the disagreement and the cover choice are `# check:` lines")

        def names_decide_without_tags() -> None:
            assets = root / "Harbour Lights - Tide Pool [2021]"
            assets.mkdir()
            shutil.copyfile(tracked_cover, assets / "whatever.jpeg")
            for name in ("10 - Last.wav", "2_Second.wav", "1 First.wav"):
                _tone(assets / name)
            _, scan = write_scan(assets)
            assert {k: v[0] for k, v in scan.album.items()} == {
                "title": "Tide Pool", "artist": "Harbour Lights", "year": 2021}, scan.album
            assert [t["file"] for t in scan.tracks] == ["1 First.wav", "2_Second.wav", "10 - Last.wav"]
            assert [t["title"] for t in scan.tracks] == ["First", "Second", "Last"]
            assert scan.cover == ("whatever.jpeg", "the one image in the folder"), scan.cover
            assert not any(c.startswith("order") for c in scan.checks), scan.checks
            print("  folder name, natural order and number-stripped titles")

        def embedded_cover_and_lossy_note() -> None:
            assets = root / "Embedded"
            assets.mkdir()
            plain = root / "plain.flac"
            _tone(plain, title="One", track="1")
            # The tracked cover is ~17 MB, over FLAC's 16 MiB picture block (ffmpeg drops it), so a
            # small copy is embedded.
            small = root / "small.jpg"
            proc = subprocess.run(["ffmpeg", "-v", "error", "-y", "-i", str(tracked_cover), "-vf", "scale=300:300",
                                   str(small)], capture_output=True, text=True)
            assert proc.returncode == 0, proc.stderr
            proc = subprocess.run(
                ["ffmpeg", "-v", "error", "-y", "-i", str(plain), "-i", str(small), "-map", "0",
                 "-map", "1", "-c", "copy", "-disposition:v", "attached_pic", str(assets / "01 One.flac")],
                capture_output=True, text=True)
            assert proc.returncode == 0, proc.stderr
            _tone(assets / "02 Two.m4a", title="Two", track="2")
            _, scan = write_scan(assets)
            assert scan.cover is not None and scan.cover[0] == "cover-embedded.jpg", scan.cover
            assert (assets / "cover-embedded.jpg").is_file()
            assert any("aac is already lossy" in n for n in scan.notes), scan.notes
            assert "artist" not in scan.album and any(c.startswith("artist:") for c in scan.checks)
            print("  an embedded picture is extracted; a lossy source is named")

        def kbps_edit_keeps_the_file() -> None:
            path = root / "k.toml"
            path.write_text('# mine\n[album]\ntitle = "T"  # kept\n\n[[track]]\nfile = "a.wav"\n', encoding="utf-8")
            set_kbps(path, 80)
            assert tomllib.loads(path.read_text())["out"] == {"uli2_kbps": 80}
            set_kbps(path, 64)
            assert tomllib.loads(path.read_text())["out"] == {"uli2_kbps": 64}
            set_kbps(path, None)
            text = path.read_text()
            assert "uli2_kbps" not in text and "# mine" in text and "# kept" in text, text
            gen.read_album_file(path)

        def density_reaches_the_bake_and_is_judged() -> None:
            assets = root / "Density"
            assets.mkdir()
            shutil.copyfile(tracked_cover, assets / "cover.jpg")
            _tone(assets / "01 a.wav", title="a")
            write_scan(assets)
            set_kbps(assets / gen.ALBUM_FILE, 80)
            config, notes = gen.derive(assets)
            assert config["out"]["uli2_kbps"] == 80 and any("uli2_kbps = 80" in n for n in notes)
            summary = summarize(assets, "uli2")
            assert summary.ok and summary.fit["bytes_per_second"] == 80 * bake.ULI2_KBPS_BYTES, summary.lines
            assert summary.fit["product_fits"], "a 0.2 s album fits at the product density"
            for kbps, rule in ((102, "uli2-kbps-above-product"), (8, "uli2-kbps-below-floor")):
                set_kbps(assets / gen.ALBUM_FILE, kbps)
                summary = summarize(assets, "uli2")
                assert not summary.ok and rule in summary.lines[-1], summary.lines
            print("  [out] uli2_kbps reaches the bake's config, and its bounds refuse by name")

        check("tags decide title, artist, year and order; disagreement is a `# check:`",
              tags_decide_and_disagreement_is_flagged)
        check("without tags: the folder name and the file names, in natural order", names_decide_without_tags)
        check("an embedded cover is extracted; lossy sources are named", embedded_cover_and_lossy_note)
        check("setting the bitrate edits one line and keeps the rest", kbps_edit_keeps_the_file)
        check("the density reaches the bake and its bounds refuse by name", density_reaches_the_bake_and_is_judged)

        def split_plans_fewest_then_even_and_prefers_discs() -> None:
            # The planner is arithmetic on lengths, so a 2-hour album needs no audio: the config and
            # layout are a real one-track album's, and the lengths are stated.
            assets = root / "Plan"
            assets.mkdir()
            shutil.copyfile(tracked_cover, assets / "cover.jpg")
            _tone(assets / "01 a.wav")
            write_scan(assets)
            derived = root / "plan.toml"
            gen.write_config(gen.derive(assets)[0], derived, assets / gen.ALBUM_FILE)
            config = bake.Config(derived, "uli2")
            facts = bake.layout_for(config.layout_variant, chrome_skin=config.layout_chrome)[2]
            bake.prepare_art(config, facts, root / "plan-art")
            minute = config.rate_hz * 60
            # 120 minutes in six 20-minute tracks: three ROMs of 40 minutes.
            assert split_for(config, facts, [20 * minute] * 6, [1] * 6) == [(0, 2), (2, 4), (4, 6)]
            # 100 minutes in 5-minute tracks: three ROMs either way, so the disc cuts (20/40/40) win
            # over the more even 35/35/30.
            lengths, discs = [5 * minute] * 20, [1] * 4 + [2] * 8 + [3] * 8
            even = split_for(config, facts, lengths, [1] * 20)
            assert max(j - i for i, j in even) == 7, even
            assert split_for(config, facts, lengths, discs) == [(0, 4), (4, 12), (12, 20)]
            # A disc cut that needs a fourth ROM is not taken: 30/50/40 does not fit, so it cuts anywhere.
            assert len(split_for(config, facts, [10 * minute] * 12, [1] * 3 + [2] * 5 + [3] * 4)) == 3
            # The track count is a limit too: 40 one-minute tracks fit by size but not in one ROM.
            assert split_for(config, facts, [minute] * 40, [1] * 40) == [(0, 20), (20, 40)]
            assert split_for(config, facts, [50 * minute], [1]) is None, "one track over a cart has no split"
            # And the summary recommends it below the threshold: two hours fits one ROM only at 36.
            est = bake.fit_estimate(config, facts, [120 * minute])
            assert est["fit_kbps"] < SPLIT_RECOMMEND_KBPS
            print(f"  120 min: {len(split_for(config, facts, [20 * minute] * 6, [1] * 6))} ROMs at the product "
                  f"density, or one at {est['fit_kbps']} kbit/s")

        def split_folders_point_at_the_original() -> None:
            assets = root / "Harbour Lights - Two Halves"
            assets.mkdir()
            shutil.copyfile(tracked_cover, assets / "folder.jpg")
            for i in (1, 2, 3):
                _tone(assets / f"0{i} t{i}.flac", title=f"T{i}", track=str(i), artist="Harbour Lights")
            write_scan(assets)
            set_kbps(assets / gen.ALBUM_FILE, 50)
            folders = write_split(assets, [(0, 2), (2, 3)])
            assert [f.name for f in folders] == ["Harbour Lights - Two Halves (1 of 2)",
                                                 "Harbour Lights - Two Halves (2 of 2)"]
            first = gen.read_album_file(folders[0] / gen.ALBUM_FILE)
            assert first["album"]["title"] == "Two Halves (1 of 2)", first["album"]
            assert "out" not in first, "a part fits at the product density; uli2_kbps is not carried"
            assert [t["title"] for t in first["track"]] == ["T1", "T2"]
            assert first["track"][0]["file"] == "../Harbour Lights - Two Halves/01 t1.flac", first["track"][0]
            config, _ = gen.derive(folders[1])
            assert [Path(t["file"]).name for t in config["track"]] == ["03 t3.flac"]
            assert Path(config["art"]["cover"]) == assets / "folder.jpg"
            assert gen.rom_name(config, False) == "two-halves-2-of-2.gba"
            for folder in folders:
                summary = summarize(folder, "uli2")
                assert summary.ok, summary.lines
                summary.preview and summary.preview.unlink()
            try:
                write_split(assets, [(0, 2), (2, 3)])
            except gen.Refusal as exc:
                assert exc.rule == "split-exists", exc.rule
            else:
                raise AssertionError("a second split overwrote the parts")
            write_split(assets, [(0, 1), (1, 3)], replace=True)
            assert len(gen.read_album_file(folders[0] / gen.ALBUM_FILE)["track"]) == 1
            print("  two part folders, each naming the original's audio and cover; ROMs two-halves-1-of-2, -2-of-2")

        def viz_is_asked_with_defaults_and_written() -> None:
            assets = root / "Viz"
            assets.mkdir()
            shutil.copyfile(tracked_cover, assets / "cover.jpg")
            _tone(assets / "01 a.wav")
            target, _ = write_scan(assets)
            assert viz_state(target) == VIZ_DEFAULT, "a scan writes the default visualiser"
            summary = summarize(assets, "uli2")
            assert summary.ok, summary.lines
            assert any("viz: on — pulse off; backdrop pirate-bg, scrolling (normal, music)" in line
                       for line in summary.lines), summary.lines

            def answers(*given: str):
                it = iter(given)
                return lambda _prompt: next(it)

            assert ask_viz(VIZ_DEFAULT, answers("", "", "", "")) == VIZ_DEFAULT, "Enter keeps the defaults"
            assert ask_viz("unasked", answers("", "", "", "")) == VIZ_DEFAULT
            set_viz(target, ask_viz(VIZ_DEFAULT, answers("n")))
            text = target.read_text(encoding="utf-8")
            assert viz_state(target) is None and VIZ_OFF_MARK in text and "[viz]" not in text, text
            assert "# uli2_kbps = 80" in text, "set_viz keeps the other comments"
            assert "viz" not in gen.derive(assets)[0]
            assert "viz: off" in " ".join(summarize(assets, "uli2").lines)
            # From off, Enter means off; a yes asks the rest, with the defaults offered again.
            assert ask_viz(None, answers("")) is None
            set_viz(target, ask_viz(None, answers("y", "medium", "none")))
            assert viz_state(target) == {"streams": ["loud", "beat"], "cover_pulse": "medium"}
            assert VIZ_OFF_MARK not in target.read_text(encoding="utf-8")
            summary = summarize(assets, "uli2")
            assert summary.ok and "viz: on — pulse medium; no backdrop; level meter on L/R" in summary.lines
            set_viz(target, ask_viz(viz_state(target), answers("", "", "pirate-bg", "n")))
            want = {"streams": ["loud", "beat"], "cover_pulse": "medium", "backdrop": "pirate-bg",
                    "backdrop_speed": "still", "backdrop_pulse": "medium"}
            assert viz_state(target) == want, viz_state(target)
            summary = summarize(assets, "uli2")
            assert summary.ok and any("backdrop pirate-bg, not scrolling" in line for line in summary.lines)
            # An album file from before the question records nothing either way: it is asked.
            set_viz(target, VIZ_DEFAULT)
            block = set(viz_lines(VIZ_DEFAULT))
            target.write_text("\n".join(line for line in target.read_text(encoding="utf-8").splitlines()
                                        if line not in block) + "\n", encoding="utf-8")
            assert viz_state(target) == "unasked", target.read_text(encoding="utf-8")
            print("  defaults on/off/pirate-bg/scrolling; off is remembered; every answer the bake accepts")

        check("the visualiser: asked with its defaults, written, remembered, accepted by the bake",
              viz_is_asked_with_defaults_and_written)
        check("the split: fewest ROMs, then the most even, disc cuts when they cost no ROM",
              split_plans_fewest_then_even_and_prefers_discs)
        check("split folders point at the original's audio and cover, and bake-check clean",
              split_folders_point_at_the_original)

        def parse_cases() -> None:
            cases = {
                "Artist - Album (1999)": {"artist": "Artist", "title": "Album", "year": 1999},
                "Artist - 1999 - Album": {"artist": "Artist", "title": "Album", "year": 1999},
                "(2001) Album": {"title": "Album", "year": 2001},
                "Just An Album": {"title": "Just An Album"},
                "A - B - C": {"artist": "A", "title": "B - C"},
            }
            for name, want in cases.items():
                assert parse_folder(name) == want, f"{name!r} -> {parse_folder(name)}"
            titles = {"01 - Song": "Song", "1-03 Song": "Song", "A1 Song": "Song", "03. Song": "Song",
                      "1999": "1999", "Song": "Song", "02 Artist - Song": "Song"}
            for stem, want in titles.items():
                assert title_from_name(stem, "Artist") == want, f"{stem!r} -> {title_from_name(stem, 'Artist')!r}"

        check("folder names and file names parse", parse_cases)

    BUILD = saved_build
    print(f"legs: {legs}, failures: {failures}")
    return 1 if failures else 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Scan an album folder into an album file (RB-2).")
    parser.add_argument("--self-test", action="store_true")
    sub = parser.add_subparsers(dest="command")
    s = sub.add_parser("scan", help="write <assets>/album.toml from the folder's files and tags")
    s.add_argument("--assets", type=Path, required=True)
    s.add_argument("--rescan", action="store_true", help="replace an existing album.toml (kept as .bak)")
    i = sub.add_parser("interactive", help="scan if needed, show the album, and bake on request")
    i.add_argument("--assets", type=Path, default=None, help="default: choose from album-generator/albums/")
    i.add_argument("--backend", default="uli2", choices=gen.BACKENDS)
    i.add_argument("--variant", default="")
    args = parser.parse_args(argv)
    try:
        if args.self_test:
            return self_test()
        if args.command == "scan":
            target, scan = write_scan(Path(os.path.abspath(args.assets)), args.rescan)
            print(f"album_scan: wrote {target}")
            for line in scan.notes + [f"check: {c}" for c in scan.checks]:
                print(f"  {line}")
            print("  Edit it if anything is wrong, then build with album-generator/generate.sh --assets "
                  f"{shlex.quote(str(args.assets))}")
            return 0
        if args.command == "interactive":
            return interactive(args.assets, args.backend, args.variant)
        parser.print_help()
        return 2
    except (gen.Refusal, bake.Refusal) as exc:
        print(f"album_scan: refused — {exc.rule}: {exc.detail}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
