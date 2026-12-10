#!/usr/bin/env python3
"""`sprite_audit.py` — a dry run of what `include_aseprite!` will do, before it panics.

Path A (ALBUM-UI.md §9's UI-4 note) hands the sprite to `agb_image_converter` at
compile time: the proc macro reads the `.aseprite`, derives a palette from the
pixels, and generates `static`s. Everything it refuses is a **build panic**, which
is a worse failure than a refusal printed beside the file that caused it:

| agb failure                                          | where it comes from                        |
|-------------------------------------------------------|--------------------------------------------|
| `Aseprite file should exist`                          | `loader/aseprite.rs`                       |
| `No or unrecognised image extension`                  | `loader.rs::generate_from_file`            |
| `The sprite size (x, y) is invalid`                   | `sprite/common.rs::valid_sprite_size`      |
| `Frame size ... evenly divisible by target size`      | the `WxH "file"` split form                |
| `TooManyColoursInSprite`                              | `sprite/common.rs::Sprite::palette`        |
| `Can have at most 16 colours in a single palette`     | `palette16.rs::Palette16::add_colour`      |
| `Cannot have over 256 colours`                        | `palette16.rs::Palette16Optimiser`         |
| `DoesNotFitError` (more than 16 palettes)             | `palette16.rs::optimise_palettes`          |
| duplicate tag name -> duplicate `pub static`          | `sprite/regular.rs::ToTokens`              |
| runtime sprite VRAM / palette exhausted               | `sprite_allocator/{sprite,palette}.rs`     |

This tool is a **verdict, not a converter**: it never writes a sprite. It reads
the same file agb will read, mirrors the same rules (sizes, 5-bit colour
truncation, `alpha != 255` is transparent, tiles per frame), and prints one report
per source plus the OBJ budget the set spends. It reads both palette forms a
current Aseprite can emit — the pre-1.0 `0x0004`/`0x0011` chunks and the 1.0+
`0x2019` — because Aseprite 1.3 writes only `0x0004` for a small sprite and
`asefile` happily reads it. `--scan` also resolves every
`include_aseprite!` path from the crate that will compile it, using agb's own rule
(`CARGO_MANIFEST_DIR`, then one level up) — the `../..` footgun a repo-root
`assets/` directory creates.

    python3 scripts/sprite_audit.py --self-test
    python3 scripts/sprite_audit.py --scan examples/album_player
    python3 scripts/sprite_audit.py assets/sprites/focus-ring.aseprite
    python3 scripts/sprite_audit.py --strict --json assets/sprites/*.aseprite

Exit: 0 clean (or warnings without `--strict`), 1 a refusal, 2 the tool could not
start. Stdlib only (`struct`, `zlib`, `argparse`, `json`), like
`album_probe_art.py`: the gate may not depend on an image library or on Aseprite
being installed.
"""
from __future__ import annotations

import argparse
import json
import re
import struct
import sys
import tempfile
import zlib
from dataclasses import dataclass, field
from pathlib import Path

# --- the hardware / converter constants, named where they are enforced ------

TILE = 8
TILE_BYTES_4BPP = 32
OBJ_TILES_TOTAL = 1024          # sprite_allocator/sprite.rs: TILE_SPRITE + 1024*8*4
OBJ_BANKS_TOTAL = 16
PALETTE_ENTRIES = 16
MAX_OPAQUE_PER_SPRITE = PALETTE_ENTRIES - 1   # entry 0 is the transparent colour
MAX_COLOURS_PER_CALL = 256                    # Palette16Optimiser's union ceiling

# agb_image_converter/src/sprite/common.rs::valid_sprite_size, verbatim.
GBA_SIZES = frozenset({
    (8, 8), (16, 16), (32, 32), (64, 64),
    (16, 8), (32, 8), (32, 16), (64, 32),
    (8, 16), (8, 32), (16, 32), (32, 64),
})


def is_transparent(rgba: tuple[int, int, int, int]) -> bool:
    """agb_image_converter/src/colour.rs::is_transparent: `alpha != 255`."""
    return rgba[3] != 255


def to_rgb15(rgb: tuple[int, int, int]) -> int:
    """agb_image_converter/src/colour.rs::to_rgb15, verbatim."""
    r, g, b = rgb
    return ((r >> 3) & 31) | (((g >> 3) & 31) << 5) | (((b >> 3) & 31) << 10)


# --- the format -------------------------------------------------------------

HEADER_SIZE = 128
FRAME_HEADER_SIZE = 16
CHUNK_HEADER_SIZE = 6

CHUNK_OLD_PALETTE = 0x0004
CHUNK_OLD_PALETTE_11 = 0x0011
CHUNK_LAYER = 0x2004
CHUNK_CEL = 0x2005
CHUNK_TAGS = 0x2018
CHUNK_PALETTE = 0x2019
CHUNK_USER_DATA = 0x2020

DEPTH_RGBA = 32
DEPTH_GRAYSCALE = 16
DEPTH_INDEXED = 8

LAYER_VISIBLE = 0x0001
LAYER_BACKGROUND = 0x0008


class Refuse(Exception):
    """The file cannot become a sprite; the build would panic."""


class Unreadable(Exception):
    """This tool cannot read the file (a tool gap, not an art refusal)."""


class Reader:
    def __init__(self, data: bytes, pos: int = 0):
        self.data = data
        self.pos = pos

    def take(self, n: int) -> bytes:
        if n < 0 or self.pos + n > len(self.data):
            raise Unreadable(
                f"truncated at {self.pos}: wanted {n} bytes, "
                f"{len(self.data) - self.pos} left"
            )
        out = self.data[self.pos:self.pos + n]
        self.pos += n
        return out

    def u8(self) -> int:
        return self.take(1)[0]

    def u16(self) -> int:
        return struct.unpack("<H", self.take(2))[0]

    def i16(self) -> int:
        return struct.unpack("<h", self.take(2))[0]

    def u32(self) -> int:
        return struct.unpack("<I", self.take(4))[0]

    def string(self) -> str:
        return self.take(self.u16()).decode("utf-8", "replace")


@dataclass
class Layer:
    flags: int
    kind: int
    name: str
    blend: int
    opacity: int

    @property
    def visible(self) -> bool:
        return bool(self.flags & LAYER_VISIBLE)

    @property
    def background(self) -> bool:
        return bool(self.flags & LAYER_BACKGROUND)


@dataclass
class Cel:
    layer: int
    x: int
    y: int
    opacity: int
    kind: int
    width: int = 0
    height: int = 0
    data: bytes = b""
    linked_frame: int = 0


@dataclass
class Tag:
    name: str
    from_frame: int
    to_frame: int
    direction: int


@dataclass
class Aseprite:
    path: Path
    width: int
    height: int
    depth: int
    transparent_index: int
    num_frames: int
    layers: list[Layer] = field(default_factory=list)
    cels: dict[tuple[int, int], Cel] = field(default_factory=dict)
    palette: list[tuple[int, int, int, int]] = field(default_factory=list)
    # The 0x2019 chunk's per-entry names (flag bit 0), parallel to `palette`; `None` where an entry has
    # none or the palette came from an old chunk. `chrome_palette.py` reads them as role ids.
    palette_names: list[str | None] = field(default_factory=list)
    tags: list[Tag] = field(default_factory=list)
    frame_times: list[int] = field(default_factory=list)


def read_aseprite(path: Path) -> Aseprite:
    try:
        data = path.read_bytes()
    except OSError as exc:
        raise Unreadable(f"cannot read {path}: {exc.strerror}") from exc
    r = Reader(data)
    r.u32()  # file size; asefile ignores it
    if r.u16() != 0xA5E0:
        raise Unreadable("not an Aseprite file (header magic != 0xA5E0)")
    num_frames = r.u16()
    width = r.u16()
    height = r.u16()
    depth = r.u16()
    if depth not in (DEPTH_RGBA, DEPTH_GRAYSCALE, DEPTH_INDEXED):
        raise Unreadable(f"unsupported colour depth {depth}")
    r.u32()   # flags
    r.u16()   # speed
    r.u32()
    r.u32()
    transparent_index = r.u8()
    r.u8()
    r.u16()
    r.u16()
    pixel_w = r.u8()
    pixel_h = r.u8()
    r.i16(); r.i16()
    r.u16(); r.u16()
    r.take(84)
    if pixel_w and pixel_h and (pixel_w, pixel_h) != (1, 1):
        raise Refuse(
            "pixel aspect ratio is not 1:1 — asefile refuses the file "
            "(`Only pixel width:height ratio of 1:1 supported`)"
        )

    sprite = Aseprite(
        path=path, width=width, height=height, depth=depth,
        transparent_index=transparent_index, num_frames=num_frames,
    )

    for frame_id in range(num_frames):
        frame_bytes = r.u32()
        if r.u16() != 0xF1FA:
            raise Unreadable(f"frame {frame_id}: magic != 0xF1FA")
        old_chunks = r.u16()
        sprite.frame_times.append(r.u16())
        r.u16()
        new_chunks = r.u32()
        count = new_chunks or old_chunks
        consumed = FRAME_HEADER_SIZE
        for _ in range(count):
            if consumed >= frame_bytes:
                break
            size = r.u32()
            kind = r.u16()
            body = r.take(size - CHUNK_HEADER_SIZE)
            consumed += size
            _parse_chunk(sprite, frame_id, kind, body)
    return sprite


def _parse_chunk(sprite: Aseprite, frame_id: int, kind: int, body: bytes) -> None:
    if kind == CHUNK_LAYER:
        _parse_layer(sprite, body)
    elif kind == CHUNK_CEL:
        _parse_cel(sprite, frame_id, body)
    elif kind == CHUNK_PALETTE:
        _parse_palette(sprite, body)
    elif kind == CHUNK_TAGS:
        _parse_tags(sprite, body, frame_id)
    elif kind in (CHUNK_OLD_PALETTE, CHUNK_OLD_PALETTE_11):
        # A current Aseprite still writes the pre-1.0 chunk (0x0004) *instead of*
        # 0x2019 when it can, and `asefile` reads it — so refusing it would refuse
        # a file agb builds. asefile's rule is `only if no palette yet`; a later
        # 0x2019 unconditionally overwrites (parse.rs::OldPalette04).
        if not sprite.palette:
            sprite.palette = _parse_old_palette(body, six_bit=(kind == CHUNK_OLD_PALETTE_11))
    # every other chunk (user data, colour profile, external files, slices,
    # tilesets) is skippable by construction: the size is in the header.


def _parse_layer(sprite: Aseprite, body: bytes) -> None:
    r = Reader(body)
    flags = r.u16()
    kind = r.u16()
    r.u16()            # child level
    r.u16(); r.u16()   # default width/height
    blend = r.u16()
    opacity = r.u8()
    r.u8(); r.u16()
    sprite.layers.append(Layer(flags, kind, r.string(), blend, opacity))


def _parse_cel(sprite: Aseprite, frame_id: int, body: bytes) -> None:
    r = Reader(body)
    layer = r.u16()
    x = r.i16()
    y = r.i16()
    opacity = r.u8()
    kind = r.u16()
    r.take(7)  # z-index (1.3) + reserved — 7 bytes in 1.2 and 1.3 alike
    cel = Cel(layer=layer, x=x, y=y, opacity=opacity, kind=kind)
    if kind in (0, 2):
        cel.width = r.u16()
        cel.height = r.u16()
        if kind == 0:
            cel.data = r.take(len(body) - r.pos)
        else:
            try:
                cel.data = zlib.decompress(r.take(len(body) - r.pos))
            except zlib.error as exc:
                raise Unreadable(f"frame {frame_id}: compressed cel: {exc}") from exc
    elif kind == 1:
        cel.linked_frame = r.u16()
    elif kind == 3:
        raise Refuse(
            "tilemap cel — asefile composites it but this tool does not read it; "
            "flatten the sprite to an image layer"
        )
    else:
        raise Refuse(f"unknown cel type {kind}")
    sprite.cels[(frame_id, layer)] = cel


def _parse_palette(sprite: Aseprite, body: bytes) -> None:
    r = Reader(body)
    r.u32()  # total entries
    first = r.u32()
    last = r.u32()
    r.take(8)
    if last < first:
        raise Unreadable(f"palette indices first={first} last={last}")
    entries: dict[int, tuple[int, int, int, int]] = {}
    names: dict[int, str] = {}
    for i in range(last - first + 1):
        flags = r.u16()
        entries[first + i] = (r.u8(), r.u8(), r.u8(), r.u8())
        if flags & 1:
            names[first + i] = r.string()
    sprite.palette = [entries.get(i, (0, 0, 0, 0)) for i in range(max(entries) + 1)]
    sprite.palette_names = [names.get(i) for i in range(max(entries) + 1)]


def _scale_6bit(value: int) -> int:
    """asefile/palette.rs::scale_6bit_to_8bit: 0->0, 63->255, leaning outward."""
    return value << 2 | value >> 4


def _parse_old_palette(body: bytes, *, six_bit: bool) -> list[tuple[int, int, int, int]]:
    """asefile/palette.rs::parse_old_chunk_04 / _11, verbatim in shape.

    Packets: `skip` bytes (running), then a count byte (0 means 256), then RGB
    triples for indices `skip .. skip + count`. 0x0011 stores 6-bit channels.
    """
    r = Reader(body)
    packets = r.u16()
    entries: dict[int, tuple[int, int, int, int]] = {}
    skip = 0
    for _ in range(packets):
        skip += r.u8()
        count = r.u8()
        if count == 0:
            count = 256
        count += skip
        for index in range(skip, count):
            red, green, blue = r.u8(), r.u8(), r.u8()
            if six_bit:
                red, green, blue = _scale_6bit(red), _scale_6bit(green), _scale_6bit(blue)
            entries[index] = (red, green, blue, 255)
        skip = count
    return [entries.get(i, (0, 0, 0, 0)) for i in range(max(entries) + 1)]


def _parse_tags(sprite: Aseprite, body: bytes, frame_id: int) -> None:
    if frame_id != 0:
        return  # asefile ignores tags outside frame 0
    r = Reader(body)
    count = r.u16()
    r.take(8)
    for _ in range(count):
        from_frame = r.u16()
        to_frame = r.u16()
        direction = r.u8()
        r.u16()   # repeat count
        r.take(6)
        r.u32()   # tag colour
        sprite.tags.append(Tag(r.string(), from_frame, to_frame, direction))


# --- compositing, exactly what `frame().image()` hands the converter ---------

def _pixels_of(sprite: Aseprite, cel: Cel, layer: Layer) -> list[tuple[int, int, int, int]]:
    count = cel.width * cel.height
    if sprite.depth == DEPTH_RGBA:
        if len(cel.data) < count * 4:
            raise Unreadable("RGBA cel is short")
        return [tuple(cel.data[i * 4:i * 4 + 4]) for i in range(count)]  # type: ignore[misc]
    if sprite.depth == DEPTH_GRAYSCALE:
        if len(cel.data) < count * 2:
            raise Unreadable("grayscale cel is short")
        out = []
        for i in range(count):
            v, a = cel.data[i * 2], cel.data[i * 2 + 1]
            out.append((v, v, v, a))
        return out
    if len(cel.data) < count:
        raise Unreadable("indexed cel is short")
    out = []
    for i in range(count):
        index = cel.data[i]
        if index >= len(sprite.palette):
            raise Unreadable(f"palette index {index} outside {len(sprite.palette)} entries")
        red, green, blue, alpha = sprite.palette[index]
        if index == sprite.transparent_index and not layer.background:
            alpha = 0
        out.append((red, green, blue, alpha))
    return out


def _over(dst: tuple[int, int, int, int], src: tuple[int, int, int, int],
          opacity: int) -> tuple[int, int, int, int]:
    if opacity < 255:
        src = (src[0], src[1], src[2], (src[3] * opacity) // 255)
    sa, da = src[3], dst[3]
    if sa == 0:
        return dst
    out_a = sa + (da * (255 - sa)) // 255
    if out_a == 0:
        return (0, 0, 0, 0)
    out = tuple((src[i] * sa + dst[i] * da * (255 - sa) // 255) // out_a for i in range(3))
    return (out[0], out[1], out[2], out_a)


def frame_rgba(sprite: Aseprite, frame_id: int) -> list[tuple[int, int, int, int]]:
    canvas = [(0, 0, 0, 0)] * (sprite.width * sprite.height)
    for layer_index, layer in enumerate(sprite.layers):
        if not layer.visible:
            continue
        cel = sprite.cels.get((frame_id, layer_index))
        if cel is None:
            continue
        if cel.kind == 1:
            source = sprite.cels.get((cel.linked_frame, layer_index))
            if source is None:
                raise Unreadable(f"linked cel -> empty frame {cel.linked_frame}")
            cel = source
        if layer.blend != 0:
            raise Refuse(
                f"layer {layer.name!r} uses blend mode {layer.blend}; asefile would "
                "composite it and this tool would not — use Normal"
            )
        pixels = _pixels_of(sprite, cel, layer)
        opacity = (cel.opacity * layer.opacity) // 255
        for row in range(cel.height):
            y = cel.y + row
            if not (0 <= y < sprite.height):
                continue
            for col in range(cel.width):
                x = cel.x + col
                if not (0 <= x < sprite.width):
                    continue
                i = y * sprite.width + x
                canvas[i] = _over(canvas[i], pixels[row * cel.width + col], opacity)
    return canvas


# --- the audit ---------------------------------------------------------------

@dataclass
class Finding:
    severity: str   # "refuse" | "warn" | "note"
    ident: str
    message: str


@dataclass
class SpriteReport:
    path: Path
    width: int
    height: int
    frames: int
    sizes_ok: bool
    tiles: int
    colours: int
    partial_alpha: int
    collisions: list[tuple[tuple[int, int, int], tuple[int, int, int]]]
    palettes: list[frozenset[int]]
    tags: list[Tag]
    findings: list[Finding]
    art: list[str]
    # `obj` (an `include_aseprite!` sprite, priced against the OBJ pool and agb's palette allocator),
    # `bg` (a BG tile the bake emits, such as a CHROME-ART-2 chrome pattern; it spends a BG slot and no
    # OBJ tile or bank), or `chrome-obj` (a CHROME-ART-3 item drawing the bake emits into the chrome's
    # own OBJ atlas: it spends OBJ tiles, but its colours are remapped onto the chrome palette's roles,
    # so it spends no bank of its own and needs no tag).
    role: str = "obj"


def spec_sources(spec: Path) -> dict[Path, str]:
    """The sources a layout spec reads, with the role each plays: `[[chrome_pattern]]` rows are BG
    tiles (`bg`), `[[chrome_icon]]` rows are item drawings in the chrome's OBJ atlas (`chrome-obj`).
    Neither is read by an `include_aseprite!` call."""
    import tomllib  # stdlib since 3.11; imported here so the audit itself stays importable on older hosts

    with open(spec, "rb") as handle:
        doc = tomllib.load(handle)
    repo = spec.resolve()
    while repo != repo.parent and not (repo / ".git").exists():
        repo = repo.parent
    roles: dict[Path, str] = {}
    for table, role in (("chrome_pattern", "bg"), ("chrome_icon", "chrome-obj")):
        for row in doc.get(table, []):
            if "source" in row:
                roles[(repo / row["source"]).resolve()] = role
    # #275: the focus ring, baked with role pixels and loaded by `focus_ring.rs` with the chrome palette.
    ring = doc.get("chrome_ring")
    if isinstance(ring, dict) and "source" in ring:
        roles[(repo / ring["source"]).resolve()] = "chrome-ring"
    return roles


def _failed(path: Path, ident: str, message: str) -> SpriteReport:
    return SpriteReport(
        path=path, width=0, height=0, frames=0, sizes_ok=False, tiles=0, colours=0,
        partial_alpha=0, collisions=[], palettes=[], tags=[],
        findings=[Finding("refuse", ident, message)], art=[],
    )


def _ascii(sprite: Aseprite, pixels: list[tuple[int, int, int, int]],
           limit: int = 64) -> list[str]:
    if sprite.width > limit or sprite.height > limit:
        return [f"({sprite.width}x{sprite.height}, too large to print)"]
    rows = []
    for y in range(sprite.height):
        row = []
        for x in range(sprite.width):
            a = pixels[y * sprite.width + x][3]
            row.append("." if a == 0 else ("+" if a != 255 else "#"))
        rows.append("".join(row))
    return rows


def audit(path: Path, role: str = "obj") -> SpriteReport:
    try:
        sprite = read_aseprite(path)
    except Refuse as exc:
        return _failed(path, "sprite-unreadable", str(exc))
    except Unreadable as exc:
        return _failed(path, "sprite-unreadable", f"not readable: {exc}")

    findings: list[Finding] = []
    sizes_ok = (sprite.width, sprite.height) in GBA_SIZES
    if not sizes_ok:
        findings.append(Finding(
            "refuse", "sprite-size-invalid",
            f"{sprite.width}x{sprite.height} is not a GBA sprite size — agb panics "
            "`The sprite size (x, y) is invalid`; legal: "
            + ", ".join(f"{w}x{h}" for w, h in sorted(GBA_SIZES)),
        ))
    if sprite.num_frames == 0:
        findings.append(Finding("refuse", "sprite-no-frames", "the file has no frames"))

    palettes: list[frozenset[int]] = []
    colours = partial = tiles = 0
    collisions: list[tuple[tuple[int, int, int], tuple[int, int, int]]] = []
    art: list[str] = []

    for frame_id in range(sprite.num_frames):
        try:
            pixels = frame_rgba(sprite, frame_id)
        except Refuse as exc:
            findings.append(Finding("refuse", "sprite-frame-unreadable",
                                    f"frame {frame_id}: {exc}"))
            break
        except Unreadable as exc:
            findings.append(Finding("refuse", "sprite-unreadable",
                                    f"frame {frame_id}: {exc}"))
            break
        partial += sum(1 for p in pixels if 0 < p[3] < 255)
        opaque = {(p[0], p[1], p[2]) for p in pixels if not is_transparent(p)}
        by15: dict[int, tuple[int, int, int]] = {}
        for rgb in sorted(opaque):
            value = to_rgb15(rgb)
            if value in by15 and by15[value] != rgb:
                collisions.append((by15[value], rgb))
            else:
                by15.setdefault(value, rgb)
        colours = max(colours, len(opaque))
        if len(opaque) > MAX_OPAQUE_PER_SPRITE:
            findings.append(Finding(
                "refuse", "sprite-palette-over-16",
                f"frame {frame_id} uses {len(opaque)} opaque colours; a 4bpp bank is "
                f"{MAX_OPAQUE_PER_SPRITE} + transparent — agb panics "
                "`TooManyColoursInSprite`",
            ))
        palettes.append(frozenset(by15))
        if sizes_ok:
            tiles += (sprite.width // TILE) * (sprite.height // TILE)
        if frame_id == 0:
            art = _ascii(sprite, pixels)

    if partial:
        findings.append(Finding(
            "warn", "sprite-alpha-partial",
            f"{partial} pixel(s) have 0 < alpha < 255; agb treats every alpha != 255 "
            "as transparent, so these become holes (not a blend)",
        ))
    for a, b in collisions:
        findings.append(Finding(
            "warn", "sprite-rgb15-collision",
            f"{a} and {b} both become {to_rgb15(a):#06x} after 5-bit truncation — "
            "identical on screen, and one wasted palette entry",
        ))
    if role in ("bg", "chrome-obj", "chrome-ring"):
        pass  # no `include_aseprite!` call: tags generate nothing; the bake reads the pixels itself
    elif not sprite.tags:
        findings.append(Finding(
            "refuse", "sprite-tag-missing",
            "no tags: `include_aseprite!` emits a `Tag` per *tag*, so a file with none "
            "generates no symbol and the sprite is unreachable",
        ))
    else:
        seen: dict[str, str] = {}
        for tag in sprite.tags:
            ident = tag.name.upper().replace(" ", "_").replace("-", "_")
            if ident in seen:
                findings.append(Finding(
                    "refuse", "sprite-tag-duplicate",
                    f"tags {seen[ident]!r} and {tag.name!r} both generate `{ident}` — "
                    "a duplicate `pub static` is a compile error",
                ))
            seen[ident] = tag.name
            if tag.to_frame >= sprite.num_frames:
                findings.append(Finding(
                    "refuse", "sprite-tag-range",
                    f"tag {tag.name!r} ends at frame {tag.to_frame + 1} but the file has "
                    f"{sprite.num_frames} — the generated `Tag` would index past `SPRITES`",
                ))
            if tag.direction not in (0, 1, 2):
                findings.append(Finding(
                    "refuse", "sprite-tag-direction",
                    f"tag {tag.name!r} has loop direction {tag.direction}; agb panics "
                    "`Invalid direction, this is a bug in image converter or agb`",
                ))

    if role != "bg" and tiles > OBJ_TILES_TOTAL:
        findings.append(Finding(
            "refuse", "sprite-obj-tiles-over-pool",
            f"{tiles} tiles exceeds the whole OBJ pool ({OBJ_TILES_TOTAL}); agb panics "
            "`should be able to allocate sprite buffer` at load",
        ))

    return SpriteReport(
        path=path, width=sprite.width, height=sprite.height, frames=sprite.num_frames,
        sizes_ok=sizes_ok, tiles=tiles, colours=colours, partial_alpha=partial,
        collisions=collisions, palettes=palettes, tags=sprite.tags,
        findings=findings, art=art, role=role,
    )


def greedy_banks(palettes: list[frozenset[int]]) -> int:
    """A superset packing of the same shape as agb's — an estimate, not the authority.

    `Palette16Optimiser` packs each sprite palette into a <=16-colour covering
    palette and refuses above 16 (`pagination_packing::overload_and_remove`). This
    greedy version is an upper bound; the build's own panic is the authority.
    """
    groups: list[set[int]] = []
    for palette in sorted(palettes, key=len, reverse=True):
        for group in groups:
            if len(group | palette) <= PALETTE_ENTRIES:
                group |= palette
                break
        else:
            groups.append(set(palette))
    return len(groups)


def report_lines(reports: list[SpriteReport], strict: bool) -> tuple[list[str], int]:
    lines: list[str] = []
    refusals = warnings = tiles = ring_banks = 0
    palettes: list[frozenset[int]] = []
    union: set[int] = set()

    for report in reports:
        lines.append(str(report.path))
        if report.width:
            size = f"{report.width}x{report.height}"
            lines.append(
                f"  frame 0  {size}  {'legal' if report.sizes_ok else 'INVALID'}  "
                f"{report.tiles} tile(s), {report.colours} colour(s) + transparent"
            )
            lines.append(f"  frames   {report.frames} (each frame is one sprite)")
            tags = ", ".join(
                f"{t.name} ({t.from_frame + 1}..{t.to_frame + 1})" for t in report.tags
            )
            lines.append(f"  tags     {tags or 'NONE'}")
            if report.role == "bg":
                lines.append(
                    f"  bg       {report.tiles} BG slot(s), 0 OBJ tiles: a chrome pattern the bake "
                    "emits, priced in the BG pool's chrome term"
                )
            elif report.role == "chrome-obj":
                lines.append(
                    f"  obj      {report.tiles} of {OBJ_TILES_TOTAL} tiles, 0 banks: an item drawing "
                    "the bake emits into the chrome's OBJ atlas (the derived OBJ term), in the chrome's "
                    "palette bank"
                )
            elif report.role == "chrome-ring":
                lines.append(
                    f"  obj      {report.tiles} of {OBJ_TILES_TOTAL} tiles, 1 bank: the focus ring, baked "
                    "with role pixels and loaded through agb's allocator with the chrome palette (#275)"
                )
            else:
                lines.append(
                    f"  obj      {report.tiles} of {OBJ_TILES_TOTAL} tiles "
                    f"({100.0 * report.tiles / OBJ_TILES_TOTAL:.1f}%)"
                )
            if report.art:
                lines.append("  art")
                lines.extend(f"    {row}" for row in report.art)
        for finding in report.findings:
            if finding.severity == "refuse":
                refusals += 1
                lines.append(f"  REFUSE  {finding.ident}: {finding.message}")
            elif finding.severity == "warn":
                warnings += 1
                lines.append(f"  WARN    {finding.ident}: {finding.message}")
            else:
                lines.append(f"  note    {finding.ident}: {finding.message}")
        if report.role == "bg":
            # Its colours become palette roles at the bake (CHROME-ART-2), so it spends no OBJ tile,
            # no OBJ bank and no entry in the sprite set's colour union.
            lines.append("")
            continue
        tiles += report.tiles
        if report.role == "chrome-obj":
            # Its tiles are OBJ tiles, but its colours become palette roles at the bake (CHROME-ART-3),
            # so it joins neither agb's bank packing nor the colour union.
            lines.append("")
            continue
        if report.role == "chrome-ring":
            # Its colours are roles too (#275); the one bank agb allocates for it holds the chrome
            # palette, so it is counted as one bank and joins no colour union.
            ring_banks += 1
            lines.append("")
            continue
        palettes.extend(report.palettes)
        for palette in report.palettes:
            union |= palette
        lines.append("")

    banks = (greedy_banks(palettes) if palettes else 0) + ring_banks
    if len(union) > MAX_COLOURS_PER_CALL:
        refusals += 1
        lines.append(
            f"REFUSE  sprite-union-over-256: {len(union)} distinct colours across the "
            "set; `Palette16Optimiser` panics `Cannot have over 256 colours`"
        )
    if banks > OBJ_BANKS_TOTAL:
        refusals += 1
        lines.append(
            f"REFUSE  sprite-banks-over-16: ~{banks} banks (greedy estimate); agb "
            f"refuses `DoesNotFitError` above {OBJ_BANKS_TOTAL}"
        )
    lines.append(
        f"summary: {len(reports)} source(s), {tiles} OBJ tile(s) "
        f"({tiles * TILE_BYTES_4BPP} B) of {OBJ_TILES_TOTAL}, "
        f"{banks} palette bank(s) (greedy) of {OBJ_BANKS_TOTAL}, "
        f"{len(union)} distinct colour(s)"
    )
    if refusals:
        lines.append(f"verdict: REFUSED ({refusals})")
    elif warnings and strict:
        lines.append(f"verdict: REFUSED (--strict: {warnings} warning(s))")
        return lines, 1
    elif warnings:
        lines.append(f"verdict: OK with {warnings} warning(s)")
    else:
        lines.append("verdict: OK")
    return lines, (1 if refusals else 0)


# --- call-site resolution, agb's own rule ------------------------------------

INCLUDE_RE = re.compile(r"include_aseprite(?:_256)?!\s*\((.*?)\)", re.S)
STRING_RE = re.compile(r'"((?:[^"\\]|\\.)*)"')


def call_site_sources(crate_dir: Path) -> tuple[list[Path], list[Finding]]:
    """Every path an `include_aseprite!` call names, resolved as agb resolves it."""
    paths: list[Path] = []
    findings: list[Finding] = []
    for source in sorted(crate_dir.rglob("*.rs")):
        if "target" in source.parts:
            continue
        text = source.read_text(encoding="utf-8", errors="replace")
        for match in INCLUDE_RE.finditer(text):
            for literal in STRING_RE.findall(match.group(1)):
                if literal.startswith("$OUT_DIR"):
                    findings.append(Finding(
                        "note", "sprite-out-dir",
                        f"{source}: {literal} — generated at build time, not audited here",
                    ))
                    continue
                candidate = Path(literal)
                if candidate.is_absolute():
                    resolved = candidate
                else:
                    here = crate_dir / candidate
                    resolved = here if here.exists() else crate_dir.parent / candidate
                if resolved.exists():
                    paths.append(resolved)
                else:
                    findings.append(Finding(
                        "refuse", "sprite-path-unresolved",
                        f"{source}: {literal!r} does not resolve from {crate_dir} "
                        "(agb: CARGO_MANIFEST_DIR, then one level up) — the build would "
                        "panic `Aseprite file should exist`",
                    ))
    return paths, findings


# --- the self-test -----------------------------------------------------------

def _build_fixture(tmp: Path, *, width: int = 16, height: int = 16, colours: int = 2,
                   tag: bool = True, partial: bool = False, tag_name: str = "ring",
                   extra_tag: bool = False, indexed: bool = False,
                   blend: int = 0, palette_chunks: str = "2019") -> Path:
    """Write a minimal, valid `.aseprite`: one visible RGBA/image layer, one raw cel."""
    if indexed:
        # entry 0 is the transparent index; entries 1.. are ink.
        palette = [(0, 0, 0, 0)]
        palette += [((i * 8) % 256, (i * 16) % 256, (i * 24) % 256, 255)
                    for i in range(1, colours)]
        pixels = bytearray()
        for y in range(height):
            for x in range(width):
                border = x in (0, width - 1) or y in (0, height - 1)
                pixels.append(((x + y) % max(1, colours - 1)) + 1 if border else 0)
        cel_pixels = bytes(pixels)
    else:
        palette = [((i * 8) % 256, (i * 16) % 256, (i * 24) % 256) for i in range(colours)]
        pixels = bytearray()
        for y in range(height):
            for x in range(width):
                border = x in (0, width - 1) or y in (0, height - 1)
                rgb = palette[(x + y) % max(1, colours)]
                pixels += bytes((rgb[0], rgb[1], rgb[2], 200 if partial else 255)) \
                    if border else b"\x00\x00\x00\x00"
        cel_pixels = bytes(pixels)

    cel = struct.pack("<HhhBH", 0, 0, 0, 255, 0) + b"\x00" * 7
    cel += struct.pack("<HH", width, height) + cel_pixels
    chunks = struct.pack("<IH", 6 + len(cel), CHUNK_CEL) + cel

    layer = struct.pack("<HHHHHH", LAYER_VISIBLE, 0, 0, width, height, blend)
    layer += bytes((255, 0)) + struct.pack("<H", 0)
    name = b"Layer 1"
    layer += struct.pack("<H", len(name)) + name
    chunks = struct.pack("<IH", 6 + len(layer), CHUNK_LAYER) + layer + chunks

    if indexed:
        if "04" in palette_chunks:
            body = struct.pack("<HBB", 1, 0, len(palette))
            for red, green, blue, _a in palette:
                body += bytes((red, green, blue))
            chunks += struct.pack("<IH", 6 + len(body), CHUNK_OLD_PALETTE) + body
        if "11" in palette_chunks:
            body = struct.pack("<HBB", 1, 0, len(palette))
            for red, green, blue, _a in palette:
                body += bytes((red >> 2, green >> 2, blue >> 2))
            chunks += struct.pack("<IH", 6 + len(body), CHUNK_OLD_PALETTE_11) + body
        if "2019" in palette_chunks:
            body = struct.pack("<III", len(palette), 0, len(palette) - 1) + b"\x00" * 8
            for rgba in palette:
                body += struct.pack("<HBBBB", 0, *rgba)
            chunks += struct.pack("<IH", 6 + len(body), CHUNK_PALETTE) + body

    if tag:
        names = [tag_name] + ([tag_name] if extra_tag else [])
        body = struct.pack("<H", len(names)) + b"\x00" * 8
        for n in names:
            raw = n.encode()
            body += struct.pack("<HHBH", 0, 0, 0, 0) + b"\x00" * 6 + struct.pack("<I", 0)
            body += struct.pack("<H", len(raw)) + raw
        chunks += struct.pack("<IH", 6 + len(body), CHUNK_TAGS) + body

    frame = struct.pack("<IHHHHI", FRAME_HEADER_SIZE + len(chunks), 0xF1FA,
                        len(chunks), 100, 0, len(chunks))
    frame += chunks
    header = struct.pack("<IHHHH", HEADER_SIZE + len(frame), 0xA5E0, 1, width, height)
    header += struct.pack("<H", DEPTH_INDEXED if indexed else DEPTH_RGBA)
    header += struct.pack("<I", 0)
    header += struct.pack("<H", 100) + struct.pack("<I", 0) + struct.pack("<I", 0)
    header += bytes((0, 0)) + struct.pack("<H", 0) + struct.pack("<H", 0)
    header += bytes((1, 1)) + struct.pack("<hhHH", 0, 0, 1, 1) + b"\x00" * 84
    assert len(header) == HEADER_SIZE, len(header)
    path = tmp / f"fixture{'-indexed' if indexed else ''}.aseprite"
    path.write_bytes(header + frame)
    return path


def self_test() -> int:
    legs = 0
    failures = 0

    def leg(name: str, ok: bool, detail: object = "") -> None:
        nonlocal legs, failures
        legs += 1
        if ok:
            print(f"  ok   <- {name}")
        else:
            failures += 1
            print(f"  FAIL <- {name}{(': ' + str(detail)) if detail else ''}")

    with tempfile.TemporaryDirectory() as raw:
        tmp = Path(raw)

        report = audit(_build_fixture(tmp))
        leg("a legal 16x16 two-colour sprite is accepted",
            not [f for f in report.findings if f.severity == "refuse"], report.findings)
        leg("16x16 costs four tiles", report.tiles == 4, report.tiles)
        leg("the art unpacks to 16 rows of 16 pixels",
            len(report.art) == 16 and all(len(row) == 16 for row in report.art))
        leg("the border reads as a ring", report.art[0].count("#") == 16
            and report.art[8].count("#") == 2)

        report = audit(_build_fixture(tmp, indexed=True))
        leg("an indexed sprite reads its palette",
            not [f for f in report.findings if f.severity == "refuse"], report.findings)
        leg("index 0 of an indexed sprite is transparent",
            report.art[8].count(".") == 14, report.art[8])

        # CHROME-ART-2: a BG source (a chrome pattern) is audited but spends no OBJ budget, and
        # needs no tag because no `include_aseprite!` call reads it. The same file as `obj` is refused.
        (tmp / "bg").mkdir()
        untagged = _build_fixture(tmp / "bg", width=8, height=8, tag=False)
        as_bg = audit(untagged, "bg")
        leg("a bg source needs no tag",
            not [f for f in as_bg.findings if f.severity == "refuse"], as_bg.findings)
        bg_lines, bg_status = report_lines([as_bg], strict=False)
        leg("a bg source spends no OBJ tile or bank",
            bg_status == 0 and any("0 OBJ tile(s)" in line and "0 palette bank(s)" in line
                                   for line in bg_lines), bg_lines[-2:])
        as_obj = audit(untagged)
        leg("the same untagged file as an obj source is refused",
            any(f.ident == "sprite-tag-missing" for f in as_obj.findings), as_obj.findings)
        # CHROME-ART-3: an item drawing the bake emits needs no tag and spends OBJ tiles, but no bank.
        as_icon = audit(untagged, "chrome-obj")
        icon_lines, icon_status = report_lines([as_icon], strict=False)
        leg("a chrome-obj source needs no tag, spends its OBJ tiles and no bank",
            icon_status == 0 and any("1 OBJ tile(s)" in line and "0 palette bank(s)" in line
                                     for line in icon_lines), icon_lines[-2:])
        # #275: the themed ring needs no tag, spends its tiles, and one bank (the chrome palette).
        as_ring = audit(untagged, "chrome-ring")
        ring_lines, ring_status = report_lines([as_ring], strict=False)
        leg("a chrome-ring source needs no tag, spends its OBJ tiles and one bank",
            ring_status == 0 and any("1 OBJ tile(s)" in line and "1 palette bank(s)" in line
                                     for line in ring_lines), ring_lines[-2:])

        for chunks_form in ("04", "11", "04+2019"):
            report = audit(_build_fixture(tmp, indexed=True, palette_chunks=chunks_form))
            leg(f"an indexed sprite with palette chunk(s) {chunks_form} is accepted",
                not [f for f in report.findings if f.severity == "refuse"],
                report.findings)
        leg("0x0011's 6-bit channels scale like asefile (0->0, 63->255)",
            _scale_6bit(0) == 0 and _scale_6bit(63) == 255, (_scale_6bit(0), _scale_6bit(63)))

        report = audit(_build_fixture(tmp, width=20, height=20))
        leg("a 20x20 frame is refused by id",
            any(f.ident == "sprite-size-invalid" for f in report.findings))

        report = audit(_build_fixture(tmp, width=8, height=8))
        leg("an 8x8 frame is legal and costs one tile", report.tiles == 1, report.tiles)

        report = audit(_build_fixture(tmp, colours=17))
        leg("17 opaque colours are refused by id",
            any(f.ident == "sprite-palette-over-16" for f in report.findings))

        report = audit(_build_fixture(tmp, colours=15))
        leg("15 opaque colours + transparent fill a bank exactly",
            not any(f.ident == "sprite-palette-over-16" for f in report.findings),
            report.findings)
        report = audit(_build_fixture(tmp, colours=16))
        leg("16 opaque colours leave no room for transparent, so they are refused",
            any(f.ident == "sprite-palette-over-16" for f in report.findings))

        report = audit(_build_fixture(tmp, tag=False))
        leg("a file with no tag is refused by id",
            any(f.ident == "sprite-tag-missing" for f in report.findings))

        report = audit(_build_fixture(tmp, extra_tag=True))
        leg("two tags that uppercase to one symbol are refused",
            any(f.ident == "sprite-tag-duplicate" for f in report.findings))

        report = audit(_build_fixture(tmp, partial=True))
        leg("partial alpha warns and does not refuse",
            any(f.ident == "sprite-alpha-partial" for f in report.findings)
            and not [f for f in report.findings if f.severity == "refuse"])

        report = audit(_build_fixture(tmp, colours=3))
        leg("a one-palette set needs one bank",
            greedy_banks(report.palettes) == 1, greedy_banks(report.palettes))

        lines, status = report_lines([report], strict=False)
        leg("a clean report exits zero", status == 0, status)
        leg("the report names the OBJ budget", any("OBJ tile(s)" in x for x in lines))
        _, strict_status = report_lines([audit(_build_fixture(tmp, partial=True))], True)
        leg("--strict turns a warning into a refusal", strict_status == 1, strict_status)

        report = audit(_build_fixture(tmp, blend=1))
        leg("a non-Normal blend mode is refused, not silently mis-composited",
            any(f.ident == "sprite-frame-unreadable" for f in report.findings),
            report.findings)

        (tmp / "not-aseprite.bin").write_bytes(b"\x00" * 32)
        report = audit(tmp / "not-aseprite.bin")
        leg("a non-Aseprite file is refused, not crashed",
            any(f.ident == "sprite-unreadable" for f in report.findings))

        crate = tmp / "crate"
        (crate / "src").mkdir(parents=True)
        (crate / "src" / "lib.rs").write_text(
            'include_aseprite!(mod art, "assets/sprites/missing.aseprite");\n')
        found, findings = call_site_sources(crate)
        leg("an unresolved include path is refused by id",
            not found and any(f.ident == "sprite-path-unresolved" for f in findings))

        (crate / "assets" / "sprites").mkdir(parents=True)
        _build_fixture(crate / "assets" / "sprites")
        (crate / "src" / "lib.rs").write_text(
            'include_aseprite!(mod art, "assets/sprites/fixture.aseprite");\n')
        found, findings = call_site_sources(crate)
        leg("a resolvable include path is found and audited", len(found) == 1, found)

        # the real repo shape: crate under examples/, source under the root assets/
        repo = tmp / "repo"
        nested = repo / "examples" / "album_player"
        (nested / "src").mkdir(parents=True)
        (repo / "assets" / "sprites").mkdir(parents=True)
        _build_fixture(repo / "assets" / "sprites")
        (nested / "src" / "lib.rs").write_text(
            'include_aseprite!(mod art, "../../assets/sprites/fixture.aseprite");\n')
        found, findings = call_site_sources(nested)
        leg("a two-level-up path resolves (the repo-root assets/ case)",
            len(found) == 1 and not findings, found or findings)

    print(f"legs: {legs}, failures: {failures}")
    return 0 if failures == 0 else 1


# --- the CLI -----------------------------------------------------------------

def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("paths", nargs="*", type=Path,
                        help="tracked .aseprite sources to audit")
    parser.add_argument("--scan", type=Path, metavar="CRATE_DIR",
                        help="audit every file an include_aseprite! call site names")
    parser.add_argument("--strict", action="store_true",
                        help="treat warnings as refusals")
    parser.add_argument("--json", action="store_true", help="machine-readable output")
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument("--bg-spec", type=Path, metavar="LAYOUT_SPEC",
                        help="a layout spec whose [[chrome_pattern]] sources are BG tiles: audited, "
                             "but priced as BG slots rather than OBJ tiles")
    args = parser.parse_args(argv)

    if args.self_test:
        return self_test()

    paths = list(args.paths)
    scan_findings: list[Finding] = []
    if args.scan is not None:
        if not (args.scan / "Cargo.toml").exists():
            print(f"sprite_audit: {args.scan} is not a crate directory", file=sys.stderr)
            return 2
        scanned, scan_findings = call_site_sources(args.scan)
        paths.extend(scanned)

    # A directory argument means "every tracked source here": the gate should
    # audit an unreferenced sprite too, not only the ones a call site names.
    expanded: list[Path] = []
    for path in paths:
        if path.is_dir():
            found = sorted(path.glob("*.aseprite"))
            if not found:
                print(f"sprite_audit: {path} holds no .aseprite sources")
            expanded.extend(found)
        elif not path.exists():
            if path.suffix == ".aseprite":
                expanded.append(path)   # audit() refuses it: the build would panic
            else:
                print(f"sprite_audit: {path} does not exist — no sprite sources there")
        else:
            expanded.append(path)

    unique: list[Path] = []
    seen: set[Path] = set()
    for path in expanded:
        resolved = path.resolve()
        if resolved not in seen:
            seen.add(resolved)
            unique.append(path)

    if not unique:
        if args.scan is not None and not scan_findings:
            print(f"sprite_audit: no include_aseprite! call sites under {args.scan} "
                  "— nothing to audit yet")
            return 0
        if not scan_findings:
            print("sprite_audit: no sources — pass paths or --scan CRATE_DIR",
                  file=sys.stderr)
            return 2

    roles = spec_sources(args.bg_spec) if args.bg_spec is not None else {}
    reports = [audit(path, roles.get(path.resolve(), "obj")) for path in unique]
    if args.scan is not None:
        wired = {p.resolve() for p in scanned}
        for report in reports:
            if report.role == "bg":
                report.findings.append(Finding(
                    "note", "sprite-bg-pattern",
                    f"read by the bake as a [[chrome_pattern]] in {args.bg_spec}: a BG tile, not a sprite",
                ))
            elif report.role == "chrome-obj":
                report.findings.append(Finding(
                    "note", "sprite-chrome-icon",
                    f"read by the bake as a [[chrome_icon]] in {args.bg_spec}: OBJ tiles in the chrome's "
                    "atlas, not an include_aseprite! sprite",
                ))
            elif report.role == "chrome-ring":
                report.findings.append(Finding(
                    "note", "sprite-chrome-ring",
                    f"read by the bake as [chrome_ring] in {args.bg_spec}: the focus ring in role pixels, "
                    "loaded with the chrome palette, not an include_aseprite! sprite",
                ))
            elif report.path.resolve() not in wired:
                report.findings.append(Finding(
                    "note", "sprite-unreferenced",
                    "no include_aseprite! names this file yet — audited, but not drawn",
                ))
    lines, status = report_lines(reports, args.strict)

    for finding in scan_findings:
        if finding.severity == "refuse":
            status = 1
            lines.append(f"REFUSE  {finding.ident}: {finding.message}")
        else:
            lines.append(f"note    {finding.ident}: {finding.message}")

    if args.json:
        print(json.dumps({
            "sources": [{
                "path": str(r.path),
                "width": r.width,
                "height": r.height,
                "frames": r.frames,
                "tiles": r.tiles,
                "colours": r.colours,
                "tags": [t.name for t in r.tags],
                "role": r.role,
                "findings": [{"severity": f.severity, "id": f.ident,
                              "message": f.message} for f in r.findings],
            } for r in reports],
            "scan_findings": [{"severity": f.severity, "id": f.ident,
                               "message": f.message} for f in scan_findings],
        }, indent=2))
    else:
        for line in lines:
            print(line)
    return status


if __name__ == "__main__":
    raise SystemExit(main())
