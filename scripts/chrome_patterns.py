"""`CHROME-ART-2`: the chrome's fill patterns and the skins that select them.

ALBUM-PLAYER.md §11 note (5a), step 2. A **pattern** is one 8 × 8 BG tile tiled across a band. Its
pixels are drawn in the chrome palette's **roles** (`chrome_palette.py`), never in colours, so swapping
the palette re-themes every pattern with no re-authoring (ruled 2026-12-09: the fills are patterns, not
pictures). A **skin** names one pattern per fill: the `chrome` band, the `title` band and the `scene`
region's opaque backing. The page fill (the transparent role, i.e. the screen backdrop) is not a
pattern and no skin can change it.

The spec declares the menu once, application-wide, as `[[chrome_pattern]]` rows:

- `source = "assets/sprites/maze.aseprite"` with `roles = [...]`: a tracked 8 × 8 `.aseprite`. Its
  distinct colours are sorted **dark to light** (WCAG 2 relative luminance of the authored 8-bit
  colour) and mapped, in that order, onto the declared roles. A role named twice is a declared merge
  (`rounded-tile`'s navy corners and its shadow both draw `chrome_dark`, ruled 2026-12-09), so the
  source's relief survives the renumbering. `roles` absent, or a count that is not the source's
  distinct-colour count, is `chrome-pattern-unmapped`: a pattern is never merged silently.
- `builtin = "solid" | "checker" | "sparse"` with `roles = [...]`: the procedural fills the chrome drew
  before this step, kept so the default skin reproduces them byte for byte. `solid` takes one role;
  `checker` (a 2 × 2 dither) and `sparse` (one pixel in four, on the diagonal) take `[mark, ground]`.

Every role a pattern draws must be one of the palette's `contrast_surfaces`: a fill is what text and
icons are drawn over, and step 1's floor guarantees the ink reads on exactly those roles. A pattern
that draws any other role is refused as `palette-contrast-below-floor`, the rule it would break.

A variant declares its skins as `[[variant.chrome.skin]]`; the first is its default, which is what an
album gets when its `[layout]` names no `chrome`. An album that names a skin the variant does not
declare is refused as `chrome-skin-unknown`. Only the selected skin's tiles reach `layout.rs`, so the
chrome's BG term does not grow with the menu.
"""

from __future__ import annotations

import re
from pathlib import Path

import sprite_audit
from album_prep import Refusal
from chrome_palette import ChromePalette

REPO = Path(__file__).resolve().parent.parent

TILE_PX = 8
TILE_BYTES = 32
#: The menu's cap across every skin (note (5a)'s price table: "a menu of ≤ 12 patterns across all
#: skins" is the row that fits). Only the selected skin is baked, so this caps authoring, not VRAM.
MENU_CAP = 12
#: The fills a skin names, in the order `layout.rs` emits them. Each is a band id the surface reads
#: (`surface::band_fill`): the two always-shown bands, and the scene region's opaque backing.
FILLS = ("chrome", "title", "scene")
PATTERN_KEYS = ("id", "source", "builtin", "roles")
SKIN_KEYS = ("id",) + FILLS
BUILTINS = {"solid": 1, "checker": 2, "sparse": 2}
PATTERN_ID = re.compile(r"[a-z][a-z0-9_]*\Z")


def luminance8(rgb: tuple[int, int, int]) -> float:
    """WCAG 2 relative luminance of an authored 8-bit colour: the remap's dark-to-light order."""

    def linear(c8: int) -> float:
        c = c8 / 255
        return c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4

    r, g, b = (linear(c) for c in rgb)
    return 0.2126 * r + 0.7152 * g + 0.0722 * b


def pack(grid: list[int]) -> bytes:
    """64 pixel values, row-major, as a 4bpp tile: the left pixel of a pair is the low nibble."""
    out = bytearray(TILE_BYTES)
    for i, value in enumerate(grid):
        y, x = divmod(i, TILE_PX)
        out[y * 4 + x // 2] |= value if x % 2 == 0 else value << 4
    return bytes(out)


def unpack(tile: bytes) -> list[int]:
    """The inverse of `pack`: what the hardware reads back out of the tile."""
    grid = []
    for y in range(TILE_PX):
        for x in range(TILE_PX):
            byte = tile[y * 4 + x // 2]
            grid.append(byte & 0xF if x % 2 == 0 else byte >> 4)
    return grid


def bbox(grid: list[int], value: int) -> tuple[int, int, int, int] | None:
    cells = [divmod(i, TILE_PX) for i, v in enumerate(grid) if v == value]
    if not cells:
        return None
    ys, xs = [c[0] for c in cells], [c[1] for c in cells]
    return min(xs), min(ys), max(xs), max(ys)


class Pattern:
    """One `[[chrome_pattern]]`: its declared mapping, its tile, and the remap it applied."""

    def __init__(self, doc: object, index: int, palette: ChromePalette, where: str) -> None:
        here = f"{where} [[chrome_pattern]] #{index}"
        if not isinstance(doc, dict):
            raise Refusal("spec", f"{here}: a pattern is a table")
        unknown = sorted(set(doc) - set(PATTERN_KEYS))
        if unknown:
            raise Refusal("spec", f"{here}: unknown key(s) {', '.join(unknown)}")
        self.id = doc.get("id")
        if not isinstance(self.id, str) or not PATTERN_ID.match(self.id):
            raise Refusal("spec", f"{here}: id is a lower_snake_case name")
        here = f"{where} [[chrome_pattern]] {self.id}"
        self.source = doc.get("source")
        self.builtin = doc.get("builtin")
        if (self.source is None) == (self.builtin is None):
            raise Refusal("spec", f"{here}: declare exactly one of source (a tracked .aseprite) or builtin")
        roles = doc.get("roles")
        if roles is not None and not (isinstance(roles, list) and roles and all(isinstance(r, str) for r in roles)):
            raise Refusal("spec", f"{here}: roles is a non-empty list of chrome palette roles, dark to light")
        spec = palette.spec
        for role in roles or []:
            if role not in spec.roles:
                raise Refusal("spec", f"{here}: role {role!r} is not declared by [chrome_palette]")
            if role not in spec.surfaces:
                raise Refusal(
                    "palette-contrast-below-floor",
                    f"{here}: role {role!r} is not one of [chrome_palette]'s contrast_surfaces "
                    f"({', '.join(spec.surfaces)}); a fill is drawn under text and icons, and only "
                    f"those roles are held to the {spec.floor:g}:1 floor against {spec.ink}",
                )
        if self.builtin is not None:
            self._builtin(here, roles, spec.slot)
        else:
            self._source(here, roles, spec.slot)
        self.tile = pack(self.grid)
        # The survival leg (note (5a)): the bytes the ROM uploads, read back, draw the declared roles
        # where the source drew the colours they map from. Same distinct-role count as the mapping, and
        # each role covering the same pixels (so the same bounding box) as its source colours.
        back = unpack(self.tile)
        if back != self.grid:
            raise AssertionError(f"{here}: the packed tile does not read back as the remapped drawing")
        self.distinct = len(set(back))
        if self.distinct != len(set(self.roles)):
            raise AssertionError(f"{here}: {self.distinct} distinct roles drawn, {len(set(self.roles))} declared")
        for role in set(self.roles):
            slot = spec.slot(role)
            want = [i for i, s in enumerate(self.expected) if s == slot]
            got = [i for i, v in enumerate(back) if v == slot]
            if want != got or bbox(back, slot) is None:
                raise AssertionError(f"{here}: role {role} does not cover the pixels its source colours did")

    def _builtin(self, here: str, roles: list[str] | None, slot) -> None:
        if self.builtin not in BUILTINS:
            raise Refusal("spec", f"{here}: builtin {self.builtin!r} is not one of {', '.join(BUILTINS)}")
        want = BUILTINS[self.builtin]
        if roles is None or len(roles) != want:
            raise Refusal(
                "chrome-pattern-unmapped",
                f"{here}: builtin {self.builtin} draws {want} role(s) and declares "
                f"{0 if roles is None else len(roles)}",
            )
        self.roles = roles
        slots = [slot(r) for r in roles]
        grid = []
        for y in range(TILE_PX):
            for x in range(TILE_PX):
                if self.builtin == "solid":
                    grid.append(slots[0])
                elif self.builtin == "checker":
                    grid.append(slots[0] if (x + y) % 2 == 0 else slots[1])
                else:
                    grid.append(slots[0] if x % 4 == y % 4 else slots[1])
        self.grid = grid
        self.expected = grid
        self.colours: list[tuple[int, int, int]] = []
        self.remap: list[tuple[tuple[int, int, int], str]] = []

    def _source(self, here: str, roles: list[str] | None, slot) -> None:
        if not isinstance(self.source, str) or not self.source:
            raise Refusal("spec", f"{here}: source is a repo-relative path to an .aseprite")
        try:
            sprite = sprite_audit.read_aseprite(REPO / self.source)
            pixels = sprite_audit.frame_rgba(sprite, 0)
        except (sprite_audit.Unreadable, sprite_audit.Refuse, OSError) as exc:
            raise Refusal("spec", f"{here}: {self.source} is not a readable .aseprite: {exc}") from exc
        if (sprite.width, sprite.height) != (TILE_PX, TILE_PX):
            raise Refusal("spec", f"{here}: {self.source} is {sprite.width}x{sprite.height}; a pattern is one 8x8 tile")
        if any(sprite_audit.is_transparent(p) for p in pixels):
            raise Refusal(
                "spec",
                f"{here}: {self.source} has transparent pixels; a band fill is opaque (a hole would show "
                "the page, which is not a role the skin chose)",
            )
        rgb = [(p[0], p[1], p[2]) for p in pixels]
        # Dark to light; the authored RGB breaks a tie, so the order never depends on set iteration.
        self.colours = sorted(set(rgb), key=lambda c: (luminance8(c), c))
        if roles is None or len(roles) != len(self.colours):
            raise Refusal(
                "chrome-pattern-unmapped",
                f"{here}: {self.source} has {len(self.colours)} distinct colour(s) and the pattern maps "
                f"{0 if roles is None else len(roles)} role(s); declare one role per colour, dark to light, "
                "naming a role twice to merge two colours (a merge is declared, never silent)",
            )
        self.roles = roles
        self.remap = list(zip(self.colours, roles))
        to_slot = {colour: slot(role) for colour, role in self.remap}
        self.grid = [to_slot[c] for c in rgb]
        self.expected = self.grid

    def describe(self) -> str:
        if self.builtin is not None:
            return f"builtin {self.builtin} [{', '.join(self.roles)}]"
        pairs = ", ".join(f"({r}, {g}, {b})->{role}" for (r, g, b), role in self.remap)
        return f"{self.source} [{pairs}]"


class Skin:
    """One `[[variant.chrome.skin]]`: a pattern id per fill."""

    def __init__(self, doc: object, where: str) -> None:
        if not isinstance(doc, dict):
            raise Refusal("spec", f"{where}: a skin is a table")
        unknown = sorted(set(doc) - set(SKIN_KEYS))
        missing = [key for key in SKIN_KEYS if key not in doc]
        if unknown or missing:
            raise Refusal(
                "spec",
                f"{where}: a skin declares exactly {', '.join(SKIN_KEYS)}"
                + (f"; unknown {', '.join(unknown)}" if unknown else "")
                + (f"; missing {', '.join(missing)}" if missing else ""),
            )
        if not all(isinstance(doc[key], str) for key in SKIN_KEYS):
            raise Refusal("spec", f"{where}: a skin's id and pattern names are strings")
        self.id: str = doc["id"]
        self.fills: dict[str, str] = {fill: doc[fill] for fill in FILLS}


def parse_skins(doc: object, where: str) -> list[Skin]:
    """A variant's `chrome` table: `skin` is the only key, a list of skins; the first is the default."""
    if doc is None:
        return []
    if not isinstance(doc, dict) or set(doc) - {"skin"}:
        raise Refusal("spec", f"{where}: [variant.chrome] holds `skin` and nothing else")
    rows = doc.get("skin") or []
    if not isinstance(rows, list):
        raise Refusal("spec", f"{where}: [[variant.chrome.skin]] is an array of tables")
    skins = [Skin(row, f"{where} [[variant.chrome.skin]] #{i}") for i, row in enumerate(rows)]
    if len({s.id for s in skins}) != len(skins):
        raise Refusal("spec", f"{where}: duplicate [[variant.chrome.skin]] id")
    return skins


class PatternMenu:
    """The spec's `[[chrome_pattern]]` rows, read and remapped."""

    def __init__(self, doc: object, palette: ChromePalette, where: str) -> None:
        rows = doc or []
        if not isinstance(rows, list):
            raise Refusal("spec", f"{where}: [[chrome_pattern]] is an array of tables")
        if len(rows) > MENU_CAP:
            raise Refusal(
                "spec",
                f"{where}: {len(rows)} [[chrome_pattern]] rows; the menu is capped at {MENU_CAP} across "
                "every skin (ALBUM-PLAYER.md §11 note (5a)'s price table)",
            )
        self.patterns = [Pattern(row, i, palette, where) for i, row in enumerate(rows)]
        self.by_id = {p.id: p for p in self.patterns}
        if len(self.by_id) != len(self.patterns):
            raise Refusal("spec", f"{where}: duplicate [[chrome_pattern]] id")

    def check_skins(self, skins: list[Skin], where: str) -> None:
        for skin in skins:
            for fill, pattern in skin.fills.items():
                if pattern not in self.by_id:
                    raise Refusal(
                        "spec",
                        f"{where} [[variant.chrome.skin]] {skin.id}: {fill} = {pattern!r} is not a "
                        f"declared [[chrome_pattern]] ({', '.join(self.by_id) or 'none declared'})",
                    )


def select(skins: list[Skin], skin_id: str, where: str) -> Skin:
    """The skin an album selects: the named one, or the variant's first when it names none."""
    if not skin_id:
        if not skins:
            raise Refusal("spec", f"{where}: the variant declares no [[variant.chrome.skin]]")
        return skins[0]
    for skin in skins:
        if skin.id == skin_id:
            return skin
    raise Refusal(
        "chrome-skin-unknown",
        f"[layout] chrome = {skin_id!r} is not a skin {where} declares "
        f"({', '.join(s.id for s in skins) or 'none'}); a skin is declared in layout_spec.toml and "
        "selected by the album, never generated per album",
    )


def _strs(items) -> str:
    return ", ".join(f'"{item}"' for item in items)


def rust_lines(menu: PatternMenu, skins: list[Skin], skin: Skin) -> list[str]:
    out = [
        "",
        "// --- the chrome skin (CHROME-ART-2, ALBUM-PLAYER.md §11 note (5a)) ------------------------------",
        "",
        "/// The skin this album selected (`[layout] chrome`, or the variant's first), and every skin the",
        "/// variant declares, first = default.",
        f"pub const CHROME_SKIN: &str = \"{skin.id}\";",
        f"pub const CHROME_SKINS: [&str; {len(skins)}] = [{_strs(s.id for s in skins)}];",
        "/// The fills a skin names, in the order of `CHROME_FILL_TILES`.",
        f"pub const CHROME_FILLS: [&str; {len(FILLS)}] = [{_strs(FILLS)}];",
        "/// The pattern each fill draws.",
        f"pub const CHROME_FILL_PATTERNS: [&str; {len(FILLS)}] = [{_strs(skin.fills[f] for f in FILLS)}];",
        "/// Each fill's 4bpp tile: pixel values are chrome palette roles (the remap is in the layout report).",
        f"pub const CHROME_FILL_TILES: [[u8; {TILE_BYTES}]; {len(FILLS)}] = [",
    ]
    for fill in FILLS:
        pattern = menu.by_id[skin.fills[fill]]
        out.append(f"    // {fill}: {pattern.id}, {pattern.describe()}")
        out.append("    [" + ", ".join(f"0x{b:02X}" for b in pattern.tile) + "],")
    out.append("];")
    out.append("/// Distinct roles each fill draws, as its declared mapping names them (the survival leg's count).")
    distinct = ", ".join(str(menu.by_id[skin.fills[f]].distinct) for f in FILLS)
    out.append(f"pub const CHROME_FILL_DISTINCT: [u8; {len(FILLS)}] = [{distinct}];")
    return out


def report_lines(menu: PatternMenu, variants: list[tuple[str, list[Skin]]]) -> list[str]:
    """The menu with each remap it applied, and every variant's skins (first = default)."""
    lines = [f"chrome_pattern_menu={len(menu.patterns)} cap={MENU_CAP}"]
    for pattern in menu.patterns:
        lines.append(f"chrome_pattern_{pattern.id}={pattern.describe()} distinct={pattern.distinct}")
    for variant_id, skins in variants:
        for skin in skins:
            fills = " ".join(f"{fill}={skin.fills[fill]}" for fill in FILLS)
            lines.append(f"chrome_skin_{variant_id}_{skin.id}={fills}")
    return lines
