#!/usr/bin/env python3
"""Reduce an indexed `.aseprite` picture to a tile budget by merging near-identical 8x8 tiles.

An authoring aid for backdrops (`ALBUM-PLAYER.md` §8.1, R3), run by hand and never by the bake:
the bake reads the file this writes, and only deduplicates it. The result is a picture the artist
looks at and commits, the same as any other edit to the drawing.

It is deliberately dumb. It knows nothing about what a picture shows; it compares palette indices.

1. Cut the picture into 8x8 tiles, in raster order. Tiles equal up to a horizontal or vertical flip
   are one tile, because the GBA's map can flip a tile for free.
2. Decide which tiles may change. By default every tile may. With `--texture-colours K`, only a
   tile drawn entirely in the picture's K most-used colours may; every other tile is kept exact.
   (For the pirate backdrop, K = 3 is the sky, the sea and the wave streaks, so the ship is kept.)
3. Greedy merge: while the distinct-tile count is over `--budget`, drop the one mergeable tile
   whose loss adds the fewest changed pixels, each cell it drew moving to its nearest remaining
   mergeable tile (fewest differing pixels, any flip). Ties go to the tile seen first.
4. Redraw each moved cell with its replacement, in the flip nearest the original, and write the
   pixels back into the file's one cel. The palette, the layer and every other chunk are untouched.

The same input and budget give the same output, byte for byte. It reports the tile counts and how
many pixels changed, so the cost of the merge is a number beside the picture.

Limits, refused by name rather than guessed at: one frame, one layer, indexed colour, a size that
is a whole number of tiles, and the cel covering the whole canvas.

    python3 scripts/tile_merge.py assets/backgrounds/pirate-bg.aseprite --budget 34 --texture-colours 3
    python3 scripts/tile_merge.py IN.aseprite --budget 34 --texture-colours 3 -o OUT.aseprite --preview out.png
    python3 scripts/tile_merge.py --self-test
"""

from __future__ import annotations

import argparse
import struct
import sys
import tempfile
import zlib
from collections import Counter
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import sprite_audit  # noqa: E402

TILE = 8
CHUNK_CEL = 0x2005
#: A cel chunk's body before its pixels: layer, x, y, opacity, type, z-index + reserved (16 B),
#: then width and height (4 B).
CEL_HEADER = 16
CEL_DIMS = 4


class Refusal(Exception):
    pass


Tile = tuple[int, ...]


def orientations(t: Tile) -> list[Tile]:
    """`t` as drawn, flipped horizontally, vertically, and both: the four the map can show."""
    rows = [t[i * TILE:(i + 1) * TILE] for i in range(TILE)]
    h = tuple(v for r in rows for v in r[::-1])
    v = tuple(v for r in rows[::-1] for v in r)
    hv = tuple(v for r in rows[::-1] for v in r[::-1])
    return [t, h, v, hv]


def canonical(t: Tile) -> Tile:
    return min(orientations(t))


def distance(a: Tile, b: Tile) -> int:
    """Pixels that differ between `a` and the nearest orientation of `b`."""
    return min(sum(x != y for x, y in zip(a, o)) for o in orientations(b))


def nearest_orientation(target: Tile, rep: Tile) -> Tile:
    best, best_d = rep, None
    for o in orientations(rep):
        d = sum(x != y for x, y in zip(target, o))
        if best_d is None or d < best_d:
            best, best_d = o, d
    return best


def read_indexed(path: Path) -> tuple[int, int, list[int]]:
    """The canvas as palette indices, refusing anything this tool cannot write back faithfully."""
    s = sprite_audit.read_aseprite(path)
    if s.depth != sprite_audit.DEPTH_INDEXED:
        raise Refusal(f"{path}: colour depth {s.depth} is not indexed (8)")
    if s.num_frames != 1 or len(s.layers) != 1:
        raise Refusal(f"{path}: {s.num_frames} frame(s) and {len(s.layers)} layer(s); flatten to one of each")
    if s.width % TILE or s.height % TILE:
        raise Refusal(f"{path}: {s.width}x{s.height} is not a whole number of {TILE}x{TILE} tiles")
    cel = s.cels.get((0, 0))
    if cel is None or cel.kind not in (0, 2) or (cel.x, cel.y, cel.width, cel.height) != (0, 0, s.width, s.height):
        raise Refusal(f"{path}: the one cel must be an image covering the whole canvas")
    return s.width, s.height, list(cel.data[: s.width * s.height])


def cells_of(w: int, h: int, px: list[int]) -> list[Tile]:
    out = []
    for ty in range(h // TILE):
        for tx in range(w // TILE):
            out.append(tuple(px[(ty * TILE + y) * w + tx * TILE + x] for y in range(TILE) for x in range(TILE)))
    return out


def merge(w: int, h: int, px: list[int], budget: int, texture_colours: int | None) -> tuple[list[int], dict]:
    """The merged canvas and a report. Pure: same inputs, same outputs."""
    cells = cells_of(w, h, px)
    keys = [canonical(c) for c in cells]
    uses = Counter(keys)
    order = list(dict.fromkeys(keys))  # distinct tiles, first appearance first
    if texture_colours is None:
        texture = None
    else:
        ranked = sorted(Counter(px).items(), key=lambda kv: (-kv[1], kv[0]))
        texture = {index for index, _ in ranked[:texture_colours]}
    mergeable = [t for t in order if texture is None or set(t) <= texture]
    exact = [t for t in order if not (texture is None or set(t) <= texture)]
    report = {"cells": len(cells), "distinct": len(order), "exact": len(exact), "mergeable": len(mergeable)}
    if len(exact) > budget:
        raise Refusal(f"{len(exact)} tiles may not be merged, which is already over the budget of {budget}")
    target = budget - len(exact)
    n = len(mergeable)
    dist = [[distance(a, b) for b in mergeable] for a in mergeable]
    weight = [uses[t] for t in mergeable]
    # Each tile's candidates, nearest first (ties to the tile seen first). A tile is always drawn by
    # its nearest surviving candidate, so when that one is dropped the next survivor in this list is
    # where it goes.
    pref = [sorted(range(n), key=lambda o, i=i: (dist[i][o], o)) for i in range(n)]
    alive = [True] * n
    assign = list(range(n))  # mergeable tile -> the representative drawing it
    count = n

    def next_alive(i: int, without: int) -> int:
        return next(o for o in pref[i] if alive[o] and o != without)

    while count > max(target, 1):
        best_r, best_cost, best_moves = None, None, None
        for r in range(n):
            if not alive[r]:
                continue
            cost, moves = 0, {}
            for i in range(n):
                if assign[i] == r:
                    to = next_alive(i, r)
                    cost += weight[i] * (dist[i][to] - dist[i][r])
                    moves[i] = to
            if best_cost is None or cost < best_cost:
                best_r, best_cost, best_moves = r, cost, moves
        alive[best_r] = False
        count -= 1
        for i, to in best_moves.items():
            assign[i] = to
    if count > target:
        raise Refusal(f"the budget of {budget} leaves {target} for {n} mergeable tile(s); at least one must stay")
    replace = {mergeable[i]: mergeable[assign[i]] for i in range(n)}
    out = list(px)
    changed = 0
    for idx, (cell, key) in enumerate(zip(cells, keys)):
        rep = replace.get(key, key)
        if rep == key:
            continue
        drawn = nearest_orientation(cell, rep)
        ty, tx = divmod(idx, w // TILE)
        for y in range(TILE):
            for x in range(TILE):
                v = drawn[y * TILE + x]
                at = (ty * TILE + y) * w + tx * TILE + x
                changed += out[at] != v
                out[at] = v
    after = {canonical(c) for c in cells_of(w, h, out)}
    report.update({"after": len(after), "changed_px": changed, "budget": budget})
    return out, report


def write_indexed(src: Path, dst: Path, px: list[int]) -> None:
    """`src` with its one cel's pixels replaced by `px`, every other byte carried over."""
    data = bytearray(src.read_bytes())
    out = bytearray(data[:128])
    pos = 128
    (frame_bytes,) = struct.unpack_from("<I", data, pos)
    frame = data[pos:pos + frame_bytes]
    chunks = bytearray()
    cpos = 16
    while cpos < len(frame):
        size, kind = struct.unpack_from("<IH", frame, cpos)
        chunk = frame[cpos:cpos + size]
        if kind == CHUNK_CEL:
            body = chunk[6:]
            (cel_type,) = struct.unpack_from("<H", body, 7)
            head = bytearray(body[:CEL_HEADER + CEL_DIMS])
            struct.pack_into("<H", head, 7, 2)  # always written compressed
            pixels = bytes(px) if cel_type in (0, 2) else None
            if pixels is None:
                raise Refusal(f"{src}: cel type {cel_type} cannot be rewritten")
            body = bytes(head) + zlib.compress(pixels, 9)
            chunk = struct.pack("<IH", len(body) + 6, kind) + body
        chunks += chunk
        cpos += size
    header = bytearray(frame[:16])
    struct.pack_into("<I", header, 0, 16 + len(chunks))
    out += header + chunks + data[pos + frame_bytes:]
    struct.pack_into("<I", out, 0, len(out))
    dst.write_bytes(bytes(out))


def preview(path: Path, w: int, h: int, px: list[int], palette: list, scale: int = 3) -> None:
    from PIL import Image

    im = Image.new("RGB", (w, h))
    im.putdata([tuple(palette[i][:3]) for i in px])
    im.resize((w * scale, h * scale), Image.NEAREST).save(path)


def self_test() -> int:
    failures = 0

    def leg(name: str, ok: bool) -> None:
        nonlocal failures
        print(f"  {'ok  ' if ok else 'FAIL'} {name}")
        failures += not ok

    # A 32x8 strip of four tiles: two identical up to a flip, one a near copy, one distinct.
    a = [1 if x < 4 else 0 for y in range(8) for x in range(8)]
    a_flipped = [1 if x >= 4 else 0 for y in range(8) for x in range(8)]
    near = list(a)
    near[0] = 2
    other = [3] * 64
    tiles = [a, a_flipped, near, other]
    px = [tiles[x // 8][y * 8 + x % 8] for y in range(8) for x in range(32)]
    out, rep = merge(32, 8, px, budget=3, texture_colours=None)
    leg("flips fold before any merge (4 cells, 3 distinct)", rep["distinct"] == 3 and out == px)
    out, rep = merge(32, 8, px, budget=2, texture_colours=None)
    leg("the near copy merges into its neighbour, one pixel changed", rep["after"] == 2 and rep["changed_px"] == 1)
    out2, rep2 = merge(32, 8, px, budget=2, texture_colours=None)
    leg("the same input gives the same output", out == out2 and rep == rep2)
    try:
        merge(32, 8, px, budget=2, texture_colours=2)
        leg("tiles outside the texture colours are kept, so a too-small budget is refused", False)
    except Refusal:
        leg("tiles outside the texture colours are kept, so a too-small budget is refused", True)
    with tempfile.TemporaryDirectory() as tmp:
        src = Path(__file__).resolve().parent.parent / "assets/backgrounds/pirate-bg.aseprite"
        if src.exists():
            w, h, pxs = read_indexed(src)
            dst = Path(tmp) / "same.aseprite"
            write_indexed(src, dst, pxs)
            w2, h2, px2 = read_indexed(dst)
            leg("a write-back of unchanged pixels re-reads as the same picture", (w, h, pxs) == (w2, h2, px2))
            s1, s2 = sprite_audit.read_aseprite(src), sprite_audit.read_aseprite(dst)
            leg("the palette and the layer survive the write-back", s1.palette == s2.palette
                and [l.name for l in s1.layers] == [l.name for l in s2.layers])
    print(f"tile_merge self-test: {'PASS' if not failures else f'{failures} FAILED'}")
    return 1 if failures else 0


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("input", nargs="?", type=Path)
    ap.add_argument("--budget", type=int, help="distinct tiles (flips folded) the result may use")
    ap.add_argument("--texture-colours", type=int, metavar="K",
                    help="only tiles drawn entirely in the K most-used colours may change")
    ap.add_argument("-o", "--output", type=Path, help="where to write (default: in place)")
    ap.add_argument("--preview", type=Path, help="also write a 3x PNG of the result")
    ap.add_argument("--dry-run", action="store_true", help="report, write nothing")
    ap.add_argument("--self-test", action="store_true")
    args = ap.parse_args()
    if args.self_test:
        return self_test()
    if args.input is None or args.budget is None:
        ap.error("an input and --budget are required")
    try:
        w, h, px = read_indexed(args.input)
        out, rep = merge(w, h, px, args.budget, args.texture_colours)
    except (Refusal, sprite_audit.Refuse, sprite_audit.Unreadable) as exc:
        print(f"tile_merge: refused: {exc}", file=sys.stderr)
        return 2
    print(f"{args.input}: {rep['cells']} cells, {rep['distinct']} distinct tiles (flips folded): "
          f"{rep['exact']} kept exact, {rep['mergeable']} mergeable")
    print(f"  budget {rep['budget']}: {rep['after']} distinct after the merge, {rep['changed_px']} pixels changed")
    if args.preview:
        preview(args.preview, w, h, out, sprite_audit.read_aseprite(args.input).palette)
    if not args.dry_run:
        dst = args.output or args.input
        write_indexed(args.input, dst, out)
        print(f"  wrote {dst}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
