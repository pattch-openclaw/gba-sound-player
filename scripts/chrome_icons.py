"""`CHROME-ART-3`: the chrome's item drawings, from the tracked 16 × 16 `.aseprite` sources.

ALBUM-PLAYER.md §11 note (5a), step 3. The four drawings the chrome's items show (`play`, `pause`,
`prev`, `next`) are authored in `assets/sprites/*-icon.aseprite` and declared once, application-wide,
as `[[chrome_icon]]` rows in the layout spec:

    [[chrome_icon]]
    id = "play"
    source = "assets/sprites/play-icon.aseprite"
    roles = ["ink"]

Like a chrome pattern (`chrome_patterns.py`), a drawing's pixels become chrome palette **roles**, never
colours: transparent pixels are the `transparent` role (slot 0, so the band art shows through), and the
source's distinct opaque colours are sorted dark to light and mapped, in that order, onto `roles`. A
count that does not match is `chrome-icon-unmapped`: a merge is declared, never made silently.

**The ids are the drawings `chrome.rs` names, in its order** (`ICON_IDS`). Which item shows which
drawing stays `chrome::icon_for_slot`'s business (identity, not position); this module only says what
each drawing looks like. Every drawing must be one size, a whole number of tiles and a legal GBA object
size, because each item is drawn as **one** object of that size (`_obj_term`), and every item's declared
box must be exactly that size (`item-box-not-drawing`, checked where the boxes are known).

**Tile order is the object's.** A drawing is emitted as `(w / 8) × (h / 8)` tiles in row-major tile
order, which is what a 1D-mapped object reads: tile `t + row * (w / 8) + col`. The BG composite draws
cell `(col, row)` of an item's box with the same tile, so one table serves the sprite, the preview and
the host legs.

**The ring's clear window.** The focus ring (`focus-ring.aseprite`) is drawn on the item's own box, so
a drawing's ink must sit inside the ring's transparent centre or the ring would cover it. That is
measured here (`ink_inside_ring`) and printed in the layout report; the layout self-test asserts it.

**The ring is themed too** (#275). The spec's `[chrome_ring]` table remaps the ring's colours onto roles
the same way (`FocusRing`), names the `stroke` role the indicator is seen by and holds it to the theme's
contrast floor, and emits `layout::CHROME_RING_TILES`. `focus_ring.rs` loads those tiles with the
chrome palette, so a theme change in `chrome.aseprite` re-colours the ring with everything else.
"""

from __future__ import annotations

from pathlib import Path

import sprite_audit
from album_prep import Refusal
from chrome_palette import ChromePalette, contrast_ratio
from chrome_patterns import luminance8

REPO = Path(__file__).resolve().parent.parent

TILE_PX = 8
TILE_BYTES = 32
#: The drawings `chrome.rs` names, in the order its `ICON_*` constants and the emitted table use.
ICON_IDS = ("play", "pause", "prev", "next")
ICON_KEYS = ("id", "source", "roles")
#: The focus ring, whose transparent centre is the window every drawing's ink must stay inside.
RING_SOURCE = "assets/sprites/focus-ring.aseprite"


def pack_tile(grid: list[int], width: int, tx: int, ty: int) -> bytes:
    """The 8 × 8 tile at tile `(tx, ty)` of a `width`-pixel-wide grid, 4bpp, left pixel low nibble."""
    out = bytearray(TILE_BYTES)
    for y in range(TILE_PX):
        for x in range(TILE_PX):
            value = grid[(ty * TILE_PX + y) * width + tx * TILE_PX + x]
            out[y * 4 + x // 2] |= value if x % 2 == 0 else value << 4
    return bytes(out)


def unpack_tiles(tiles: list[bytes], width: int, height: int) -> list[int]:
    """The inverse of the packing: the drawing the hardware reads back out of the object's tiles."""
    cols = width // TILE_PX
    grid = [0] * (width * height)
    for index, tile in enumerate(tiles):
        ty, tx = divmod(index, cols)
        for y in range(TILE_PX):
            for x in range(TILE_PX):
                byte = tile[y * 4 + x // 2]
                grid[(ty * TILE_PX + y) * width + tx * TILE_PX + x] = byte & 0x0F if x % 2 == 0 else byte >> 4
    return grid


class Remapped:
    """One tracked `.aseprite` drawing with its colours remapped onto chrome palette roles.

    Transparent pixels become the `transparent` role (slot 0); the distinct opaque colours, sorted dark
    to light, map in that order onto `roles`. A count that does not match is `chrome-icon-unmapped`. The
    tiles are row-major, which is what a 1D-mapped object reads."""

    def __init__(self, source: object, roles: object, palette: ChromePalette, here: str, what: str) -> None:
        self.source = source
        if not isinstance(self.source, str) or not self.source:
            raise Refusal("spec", f"{here}: source is a repo-relative path to an .aseprite")
        if not (isinstance(roles, list) and roles and all(isinstance(r, str) for r in roles)):
            raise Refusal("spec", f"{here}: roles is a non-empty list of chrome palette roles, dark to light")
        spec = palette.spec
        for role in roles:
            if role not in spec.roles:
                raise Refusal("spec", f"{here}: role {role!r} is not declared by [chrome_palette]")
        try:
            sprite = sprite_audit.read_aseprite(REPO / self.source)
            pixels = sprite_audit.frame_rgba(sprite, 0)
        except (sprite_audit.Unreadable, sprite_audit.Refuse, OSError) as exc:
            raise Refusal("spec", f"{here}: {self.source} is not a readable .aseprite: {exc}") from exc
        self.width, self.height = sprite.width, sprite.height
        if (self.width, self.height) not in sprite_audit.GBA_SIZES:
            raise Refusal(
                "spec",
                f"{here}: {self.source} is {self.width}x{self.height}, not a GBA object size; {what} is "
                "one object",
            )
        opaque = [(p[0], p[1], p[2]) for p in pixels if not sprite_audit.is_transparent(p)]
        # Dark to light; the authored RGB breaks a tie, so the order never depends on set iteration.
        self.colours = sorted(set(opaque), key=lambda c: (luminance8(c), c))
        if len(roles) != len(self.colours):
            raise Refusal(
                "chrome-icon-unmapped",
                f"{here}: {self.source} has {len(self.colours)} distinct opaque colour(s) and {what} maps "
                f"{len(roles)} role(s); declare one role per colour, dark to light, naming a role twice to "
                "merge two colours (a merge is declared, never silent)",
            )
        self.roles = roles
        self.remap = list(zip(self.colours, roles))
        to_slot = {colour: spec.slot(role) for colour, role in self.remap}
        self.transparent = spec.slot("transparent")
        self.grid = [
            self.transparent if sprite_audit.is_transparent(p) else to_slot[(p[0], p[1], p[2])] for p in pixels
        ]
        cols, rows = self.width // TILE_PX, self.height // TILE_PX
        self.tiles = [pack_tile(self.grid, self.width, tx, ty) for ty in range(rows) for tx in range(cols)]
        # The survival leg: the bytes the object reads draw exactly the remapped drawing.
        if unpack_tiles(self.tiles, self.width, self.height) != self.grid:
            raise AssertionError(f"{here}: the packed tiles do not read back as the remapped drawing")
        self.ink = sum(1 for v in self.grid if v != self.transparent)

    def describe(self) -> str:
        pairs = ", ".join(f"({r}, {g}, {b})->{role}" for (r, g, b), role in self.remap)
        return f"{self.source} {self.width}x{self.height} [{pairs}] ink={self.ink}"


class Icon(Remapped):
    """One `[[chrome_icon]]`: its source, the remap it applied, and its tiles in object order."""

    def __init__(self, doc: object, index: int, palette: ChromePalette, where: str) -> None:
        here = f"{where} [[chrome_icon]] #{index}"
        if not isinstance(doc, dict):
            raise Refusal("spec", f"{here}: an icon is a table")
        unknown = sorted(set(doc) - set(ICON_KEYS))
        if unknown:
            raise Refusal("spec", f"{here}: unknown key(s) {', '.join(unknown)}")
        self.id = doc.get("id")
        if self.id not in ICON_IDS:
            raise Refusal("spec", f"{here}: id {self.id!r} is not one of the drawings chrome.rs names ({', '.join(ICON_IDS)})")
        here = f"{where} [[chrome_icon]] {self.id}"
        super().__init__(doc.get("source"), doc.get("roles"), palette, here, "an item's drawing")


RING_KEYS = ("source", "roles", "stroke", "over")


class FocusRing(Remapped):
    """The spec's `[chrome_ring]`: the focus indicator, themed like the rest of the chrome (#275).

    Until this table the ring's colours came from `focus-ring.aseprite`'s own palette through
    `include_aseprite!`, so editing the theme did not touch them and no rule covered them. Now its
    pixels are roles like every other chrome drawing, the ROM loads it with the chrome palette, and
    `stroke` names the role that carries the indicator. `over` names the roles the ring is drawn over
    (the chrome band's fills; each must be a contrast surface), and the stroke is held to the theme's
    contrast floor against each of them (`palette-contrast-below-floor`), the same rule as the ink.
    Which roles a skin's chrome band really draws is checked against `over` where the skins are known
    (`LayoutSpec`), so a skin cannot put the ring on a surface its contrast was not judged against.
    """

    def __init__(self, doc: object, palette: ChromePalette, where: str) -> None:
        here = f"{where} [chrome_ring]"
        if not isinstance(doc, dict):
            raise Refusal("spec", f"{here}: the ring is a table")
        unknown = sorted(set(doc) - set(RING_KEYS))
        if unknown:
            raise Refusal("spec", f"{here}: unknown key(s) {', '.join(unknown)}")
        super().__init__(doc.get("source"), doc.get("roles"), palette, here, "the focus ring")
        spec = palette.spec
        self.stroke = doc.get("stroke")
        if self.stroke not in self.roles:
            raise Refusal(
                "spec",
                f"{here}: stroke {self.stroke!r} is not one of the ring's roles ({', '.join(self.roles)}); "
                "the stroke is the role the indicator is seen by",
            )
        self.over = doc.get("over")
        if not (isinstance(self.over, list) and self.over and all(r in spec.surfaces for r in self.over)):
            raise Refusal(
                "spec",
                f"{here}: over is a non-empty list of the roles the ring is drawn over, each one of "
                f"[chrome_palette]'s contrast_surfaces ({', '.join(spec.surfaces)})",
            )
        self.contrasts: list[tuple[str, float]] = []
        value = palette.values[spec.slot(self.stroke)]
        for surface in self.over:
            ratio = contrast_ratio(value, palette.values[spec.slot(surface)])
            self.contrasts.append((surface, ratio))
            if ratio < spec.floor:
                raise Refusal(
                    "palette-contrast-below-floor",
                    f"{here}: the ring's stroke {self.stroke} on {surface} is {ratio:.2f}:1, below the "
                    f"declared floor {spec.floor:g}:1; the focus indicator would not read on the chrome "
                    "(§5.6)",
                )
        self.window = clear_window(self.grid, self.width, self.height, self.transparent, self.source)

    def rust_lines(self) -> list[str]:
        out = [
            "",
            "// --- the focus ring, themed (#275, ALBUM-PLAYER.md §11 note (5a)) -----------------------------",
            "",
            "/// The ring's tracked source; its pixels are chrome palette roles (the remap is in the layout",
            "/// report), and the ROM loads it with `CHROME_PALETTE`.",
            f"pub const CHROME_RING_SOURCE: &str = \"{self.source}\";",
            f"pub const CHROME_RING_PX_W: u32 = {self.width};",
            f"pub const CHROME_RING_PX_H: u32 = {self.height};",
            "/// The roles the ring draws, dark to light, and the one it is seen by (held to the contrast floor).",
            f"pub const CHROME_RING_ROLES: [&str; {len(self.roles)}] = [{', '.join(f'\"{r}\"' for r in self.roles)}];",
            f"pub const CHROME_RING_STROKE: &str = \"{self.stroke}\";",
            "/// The ring's tiles, row-major (what a 1D-mapped object reads).",
            f"pub const CHROME_RING_TILES: [[u8; {TILE_BYTES}]; {len(self.tiles)}] = [",
        ]
        for tile in self.tiles:
            out.append("    [" + ", ".join(f"0x{b:02X}" for b in tile) + "],")
        out.append("];")
        return out

    def report_lines(self) -> list[str]:
        w, h, x0, y0, x1, y1 = self.window
        lines = [
            f"chrome_ring={self.describe()} stroke={self.stroke} over={','.join(self.over)}",
            f"chrome_ring_clear_window=x{x0}..{x1} y{y0}..{y1}",
        ]
        for surface, ratio in self.contrasts:
            lines.append(f"chrome_ring_contrast_{self.stroke}_on_{surface}={ratio:.2f}")
        return lines


def ring_window() -> tuple[int, int, int, int, int, int]:
    """The default ring's window, read from `RING_SOURCE`, for a spec that declares no `[chrome_ring]`."""
    sprite = sprite_audit.read_aseprite(REPO / RING_SOURCE)
    pixels = sprite_audit.frame_rgba(sprite, 0)
    grid = [0 if sprite_audit.is_transparent(p) else 1 for p in pixels]
    return clear_window(grid, sprite.width, sprite.height, 0, RING_SOURCE)


def clear_window(grid: list[int], w: int, h: int, transparent: int, source: str) -> tuple[int, int, int, int, int, int]:
    """The ring's size and the bounding box of its transparent centre: `(w, h, x0, y0, x1, y1)`.

    The centre is the transparent region enclosed by the stroke: the transparent pixels not reachable
    from the sprite's edge (the ring's rounded corners are transparent but outside)."""
    clear = [v == transparent for v in grid]
    outside = [False] * (w * h)
    stack = [(x, y) for x in range(w) for y in (0, h - 1)] + [(x, y) for y in range(h) for x in (0, w - 1)]
    while stack:
        x, y = stack.pop()
        if not (0 <= x < w and 0 <= y < h) or outside[y * w + x] or not clear[y * w + x]:
            continue
        outside[y * w + x] = True
        stack.extend(((x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)))
    inside = [(x, y) for y in range(h) for x in range(w) if clear[y * w + x] and not outside[y * w + x]]
    if not inside:
        raise Refusal("spec", f"{source}: the ring has no transparent centre")
    xs = [x for x, _ in inside]
    ys = [y for _, y in inside]
    return (w, h, min(xs), min(ys), max(xs), max(ys))


class IconSet:
    """The spec's `[[chrome_icon]]` rows: exactly the drawings `chrome.rs` names, one size."""

    def __init__(self, doc: object, palette: ChromePalette, where: str, ring: FocusRing | None = None) -> None:
        rows = doc or []
        if not isinstance(rows, list):
            raise Refusal("spec", f"{where}: [[chrome_icon]] is an array of tables")
        icons = [Icon(row, i, palette, where) for i, row in enumerate(rows)]
        by_id = {icon.id: icon for icon in icons}
        if len(by_id) != len(icons) or set(by_id) != set(ICON_IDS):
            raise Refusal(
                "spec",
                f"{where}: [[chrome_icon]] declares {', '.join(i.id for i in icons) or 'nothing'}; it must "
                f"declare each of {', '.join(ICON_IDS)} once (the drawings chrome.rs names)",
            )
        self.icons = [by_id[i] for i in ICON_IDS]
        sizes = {(icon.width, icon.height) for icon in self.icons}
        if len(sizes) != 1:
            raise Refusal(
                "spec",
                f"{where}: the [[chrome_icon]] drawings are not one size ({', '.join(f'{i.id} {i.width}x{i.height}' for i in self.icons)}); "
                "every item is one object of one declared box",
            )
        self.width, self.height = sizes.pop()
        self.tiles_each = (self.width // TILE_PX) * (self.height // TILE_PX)
        self.tile_count = self.tiles_each * len(self.icons)
        self.ring = ring.window if ring is not None else ring_window()
        rw, rh, x0, y0, x1, y1 = self.ring
        transparent = palette.spec.slot("transparent")
        self.ink_total = sum(icon.ink for icon in self.icons)
        self.ink_inside = 0
        if (rw, rh) == (self.width, self.height):
            for icon in self.icons:
                for i, v in enumerate(icon.grid):
                    y, x = divmod(i, self.width)
                    if v != transparent and x0 <= x <= x1 and y0 <= y <= y1:
                        self.ink_inside += 1

    def rust_lines(self) -> list[str]:
        out = [
            "",
            "// --- the chrome's item drawings (CHROME-ART-3, ALBUM-PLAYER.md §11 note (5a)) --------------------",
            "",
            "/// The drawings `chrome.rs` names, in the order of `CHROME_ICON_TILES`.",
            f"pub const CHROME_ICON_IDS: [&str; {len(self.icons)}] = [{', '.join(f'\"{i.id}\"' for i in self.icons)}];",
            "/// One drawing's size in pixels: every item is one object of this size.",
            f"pub const CHROME_ICON_PX_W: u32 = {self.width};",
            f"pub const CHROME_ICON_PX_H: u32 = {self.height};",
            "/// Tiles per drawing, in row-major tile order (what a 1D-mapped object reads).",
            f"pub const CHROME_ICON_TILES_EACH: usize = {self.tiles_each};",
            "/// Every drawing's tiles, drawing after drawing: pixel values are chrome palette roles (the remap",
            "/// is in the layout report).",
            f"pub const CHROME_ICON_TILES: [[u8; {TILE_BYTES}]; {self.tile_count}] = [",
        ]
        for icon in self.icons:
            out.append(f"    // {icon.id}: {icon.describe()}")
            for tile in icon.tiles:
                out.append("    [" + ", ".join(f"0x{b:02X}" for b in tile) + "],")
        out.append("];")
        return out

    def report_lines(self) -> list[str]:
        rw, rh, x0, y0, x1, y1 = self.ring
        lines = [f"chrome_icon_{icon.id}={icon.describe()}" for icon in self.icons]
        lines.append(f"chrome_icons={len(self.icons)} size={self.width}x{self.height} tiles={self.tile_count}")
        lines.append(
            f"chrome_icons_ink_inside_ring={self.ink_inside}/{self.ink_total} "
            f"(ring {rw}x{rh}, clear window x{x0}..{x1} y{y0}..{y1})"
        )
        return lines
