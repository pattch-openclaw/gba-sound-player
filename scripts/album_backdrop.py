#!/usr/bin/env python3
"""The scrolling backdrop's bake step (`ALBUM-PLAYER.md` §8.1, R3): an authored picture into tiles.

`[viz] backdrop = "<name>"` names `assets/backgrounds/<name>.aseprite`. This module reads it,
checks it is a picture the BG3 layer can show, and turns it into the three things the ROM loads:

- the **tiles**: every distinct 8x8 tile, flips folded (the map flips a tile for free), as 4bpp;
- the **map**: one entry per cell of the 32-column map across the region's rows, naming a tile and
  its flips;
- the **palette**: one bank of up to 15 colours (entry 0 is the transparent slot and never drawn).

It deduplicates and nothing else. A picture over the tile budget is refused, not simplified: making
it smaller is an authoring step (`scripts/tile_merge.py`, run by hand), so the source stays the
drawing that ships. The budget itself is the album's pool sum, which `album_bake.py` checks
(`backdrop-tiles-over-budget`); this module reports the count.

Refusals, by name:
- `viz-backdrop-unknown`: no file of that name in `assets/backgrounds/`;
- `viz-backdrop-invalid`: not one frame, one layer, indexed; not 256 px wide (the map's 32 columns,
  so it wraps) and exactly the region's height; a transparent pixel (the backdrop is the region's
  opaque backing); more than 15 colours, counted after the GBA's 5-bit truncation.
"""

from __future__ import annotations

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import sprite_audit  # noqa: E402

REPO = Path(__file__).resolve().parent.parent
BACKGROUNDS = REPO / "assets" / "backgrounds"
TILE = 8
MAP_COLS = 32
WIDTH_PX = MAP_COLS * TILE
COLOURS_MAX = 15
#: A map entry: the tile index in the low 10 bits, then horizontal and vertical flip.
HFLIP = 1 << 10
VFLIP = 1 << 11


class Refusal(Exception):
    def __init__(self, rule: str, detail: str) -> None:
        super().__init__(f"{rule}: {detail}")
        self.rule = rule
        self.detail = detail


def path_for(name: str) -> Path:
    return BACKGROUNDS / f"{name}.aseprite"


def names() -> list[str]:
    return sorted(p.stem for p in BACKGROUNDS.glob("*.aseprite"))


def _flips(t: tuple[int, ...]) -> list[tuple[tuple[int, ...], int]]:
    rows = [t[i * TILE:(i + 1) * TILE] for i in range(TILE)]
    return [
        (t, 0),
        (tuple(v for r in rows for v in r[::-1]), HFLIP),
        (tuple(v for r in rows[::-1] for v in r), VFLIP),
        (tuple(v for r in rows[::-1] for v in r[::-1]), HFLIP | VFLIP),
    ]


def load(name: str, region_rows: int, path: Path | None = None) -> dict:
    """The backdrop `name` for a region `region_rows` tiles tall, or a refusal."""
    path = path or path_for(name)
    if not path.exists():
        known = ", ".join(names()) or "none"
        raise Refusal("viz-backdrop-unknown",
                      f"[viz] backdrop {name!r}: no {path.name} in assets/backgrounds/ (there: {known})")
    where = f"[viz] backdrop {name!r} ({path.name})"
    try:
        s = sprite_audit.read_aseprite(path)
    except (sprite_audit.Refuse, sprite_audit.Unreadable) as exc:
        raise Refusal("viz-backdrop-invalid", f"{where}: {exc}") from exc
    height_px = region_rows * TILE
    if s.depth != sprite_audit.DEPTH_INDEXED or s.num_frames != 1 or len(s.layers) != 1:
        raise Refusal("viz-backdrop-invalid",
                      f"{where}: must be indexed colour, one frame, one layer "
                      f"(it is depth {s.depth}, {s.num_frames} frame(s), {len(s.layers)} layer(s))")
    if (s.width, s.height) != (WIDTH_PX, height_px):
        raise Refusal("viz-backdrop-invalid",
                      f"{where}: is {s.width}x{s.height}; a backdrop is {WIDTH_PX} px wide (the map's "
                      f"{MAP_COLS} columns, so it wraps) and {height_px} px tall (this variant's region)")
    rgba = sprite_audit.frame_rgba(s, 0)
    if any(p[3] != 255 for p in rgba):
        raise Refusal("viz-backdrop-invalid",
                      f"{where}: has transparent or partly transparent pixels; it is the region's backing, "
                      "so every pixel is drawn")
    colours = sorted({sprite_audit.to_rgb15(p[:3]) for p in rgba})
    if len(colours) > COLOURS_MAX:
        raise Refusal("viz-backdrop-invalid",
                      f"{where}: {len(colours)} colours after 5-bit truncation; one bank holds {COLOURS_MAX}")
    value = {c: i + 1 for i, c in enumerate(colours)}  # entry 0 stays the transparent slot
    px = [value[sprite_audit.to_rgb15(p[:3])] for p in rgba]
    tiles: list[tuple[int, ...]] = []
    index: dict[tuple[int, ...], tuple[int, int]] = {}
    entries: list[int] = []
    for ty in range(region_rows):
        for tx in range(MAP_COLS):
            t = tuple(px[(ty * TILE + y) * WIDTH_PX + tx * TILE + x] for y in range(TILE) for x in range(TILE))
            if t not in index:
                tiles.append(t)
                n = len(tiles) - 1
                for oriented, flip in _flips(t):
                    index.setdefault(oriented, (n, flip))
            n, flip = index[t]
            entries.append(n | flip)
    words = []
    for t in tiles:
        for y in range(TILE):
            word = 0
            for x in range(TILE):
                word |= t[y * TILE + x] << (4 * x)  # low nibble is the left pixel
            words.append(word)
    palette = [0] + colours + [0] * (COLOURS_MAX - len(colours))
    return {
        "name": name,
        "path": path,
        "rows": region_rows,
        "tiles": len(tiles),
        "words": words,
        "map": entries,
        "palette": palette,
        "colours": len(colours),
    }


def render(backdrop: dict) -> list[int]:
    """The picture back from the tiles, map and palette, as RGB15 per pixel: the decode the ROM does."""
    tiles = [backdrop["words"][i * TILE:(i + 1) * TILE] for i in range(backdrop["tiles"])]
    out = [0] * (WIDTH_PX * backdrop["rows"] * TILE)
    for cell, entry in enumerate(backdrop["map"]):
        ty, tx = divmod(cell, MAP_COLS)
        rows = tiles[entry & 0x3FF]
        for y in range(TILE):
            sy = TILE - 1 - y if entry & VFLIP else y
            for x in range(TILE):
                sx = TILE - 1 - x if entry & HFLIP else x
                v = (rows[sy] >> (4 * sx)) & 0xF
                out[(ty * TILE + y) * WIDTH_PX + tx * TILE + x] = backdrop["palette"][v]
    return out


def self_test() -> int:
    failures = 0

    def leg(name: str, ok: bool) -> None:
        nonlocal failures
        print(f"  {'ok  ' if ok else 'FAIL'} {name}")
        failures += not ok

    for name in names():
        b = load(name, 16)
        s = sprite_audit.read_aseprite(path_for(name))
        source = [sprite_audit.to_rgb15(p[:3]) for p in sprite_audit.frame_rgba(s, 0)]
        leg(f"{name}: tiles + map + palette redraw the source exactly ({b['tiles']} tiles, "
            f"{b['colours']} colours)", render(b) == source)
        leg(f"{name}: every map entry names a tile that exists", all((e & 0x3FF) < b["tiles"] for e in b["map"]))
    for rule, call in (
        ("viz-backdrop-unknown", lambda: load("no-such-picture", 16)),
        ("viz-backdrop-invalid", lambda: load(names()[0], 17)),  # variant A's 17-row region
    ):
        try:
            call()
            leg(f"{rule} fires", False)
        except Refusal as exc:
            leg(f"{rule} fires: {exc.detail[:70]}…", exc.rule == rule)
    print(f"album_backdrop self-test: {'PASS' if not failures else f'{failures} FAILED'}")
    return 1 if failures else 0


if __name__ == "__main__":
    if sys.argv[1:] == ["--self-test"]:
        sys.exit(self_test())
    for name in sys.argv[1:] or names():
        b = load(name, 16)
        print(f"{name}: {b['tiles']} tiles (flips folded), {b['colours']} colours, {len(b['map'])} map cells")
