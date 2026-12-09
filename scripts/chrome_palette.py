"""`CHROME-ART-1`: the chrome palette, read from a tracked `.aseprite` and emitted into `layout.rs`.

ALBUM-PLAYER.md §11 note (5a). The layout spec's `[chrome_palette]` table declares the **roles**: an
ordered list of slot names, slot `i` being palette index `i`. The tracked source
(`assets/palettes/chrome.aseprite`) holds the **values**: an indexed sprite whose palette has one entry
per role, in role order, each entry named after its role. A theme is therefore a change of values in
Aseprite, and the code never names a colour: it names a role and reads its slot from the generated
module.

What this step checks, each by its own id:

- `chrome-palette-unreadable`: the source is missing, is not an Aseprite file, or has no palette;
- `chrome-palette-roles`: the palette does not hold exactly one entry per declared role, or an entry's
  name is not the role at its slot (a reordered palette is the defect this catches: the colours would
  silently swap jobs);
- `palette-contrast-below-floor`: a declared surface role is too close to the ink role to read text
  over it (the WCAG 2 contrast ratio on the colour the GBA displays, against `contrast_floor`). This
  is the "themed sensibly" rule (ruled 2026-12-09): any theme may choose any colours that pass;
- `chrome-palette-quantised` is a **warning**, never a refusal (ruled 2026-12-07): an 8-bit value
  that is not on the GBA's 5-bit grid is rounded (`(v + 4) >> 3`, clamped to 31) and reported.

Slot 0 is the hardware's transparent index: a tile pixel of value 0 shows the layer behind it. Its
*value* is still read in exactly one place, bank 0 slot 0, which is the screen's backdrop colour
where every layer is transparent. So the role table must start with `transparent`, and the generated
bank carries slot 0's value as that backdrop. Slots past the declared roles repeat slot 0's value,
which is what an undeclared entry showed before this step.
"""

from __future__ import annotations

import re
from pathlib import Path

import sprite_audit
from album_prep import Refusal

REPO = Path(__file__).resolve().parent.parent

#: A palette bank: 16 entries of `Rgb15`.
BANK_ENTRIES = 16
#: Slot 0's role, fixed by the hardware (see the module doc).
TRANSPARENT_ROLE = "transparent"
ROLE_ID = re.compile(r"[a-z][a-z0-9_]*\Z")
KEYS = ("source", "roles", "contrast_ink", "contrast_surfaces", "contrast_floor")


def quantise(value: int) -> int:
    """One 8-bit channel to the 5-bit grid: round to nearest, clamped (`CHROME-ART-1`'s rule)."""
    return min(31, (value + 4) >> 3)


def expand(five: int) -> int:
    """A 5-bit channel as the screen shows it in 8 bits: `preview::palette_rgb`'s expansion."""
    return (five << 3) | (five >> 2)


def rgb15(r5: int, g5: int, b5: int) -> int:
    return r5 | (g5 << 5) | (b5 << 10)


def channels(value: int) -> tuple[int, int, int]:
    return value & 0x1F, (value >> 5) & 0x1F, (value >> 10) & 0x1F


def relative_luminance(value: int) -> float:
    """WCAG 2's relative luminance of an `Rgb15`, on the 8-bit colour it displays as."""

    def linear(c8: int) -> float:
        c = c8 / 255
        return c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4

    r, g, b = (linear(expand(c)) for c in channels(value))
    return 0.2126 * r + 0.7152 * g + 0.0722 * b


def contrast_ratio(a: int, b: int) -> float:
    """WCAG 2's contrast ratio between two `Rgb15` values: 1.0 (identical) to 21.0."""
    la, lb = relative_luminance(a), relative_luminance(b)
    hi, lo = max(la, lb), min(la, lb)
    return (hi + 0.05) / (lo + 0.05)


class ChromePaletteSpec:
    """The layout spec's `[chrome_palette]` table: the roles, the source and the contrast rule."""

    def __init__(self, doc: object, where: str) -> None:
        if not isinstance(doc, dict) or not doc:
            raise Refusal(
                "spec",
                f"{where}: [chrome_palette] is required: the chrome's role table and the tracked "
                "palette that gives each role its colour (ALBUM-PLAYER.md §11 note (5a), CHROME-ART-1)",
            )
        unknown = sorted(set(doc) - set(KEYS))
        if unknown:
            raise Refusal("spec", f"{where}: [chrome_palette] has unknown key(s) {', '.join(unknown)}")
        self.source = doc.get("source")
        if not isinstance(self.source, str) or not self.source:
            raise Refusal("spec", f"{where}: [chrome_palette] source is a repo-relative path to an .aseprite")
        roles = doc.get("roles")
        if not (isinstance(roles, list) and roles and all(isinstance(r, str) for r in roles)):
            raise Refusal("spec", f"{where}: [chrome_palette] roles is a non-empty list of role ids")
        bad = [r for r in roles if not ROLE_ID.match(r)]
        if bad:
            raise Refusal("spec", f"{where}: [chrome_palette] role id(s) {bad} are not lower_snake_case")
        if len(set(roles)) != len(roles):
            raise Refusal("spec", f"{where}: [chrome_palette] roles has a duplicate")
        if len(roles) > BANK_ENTRIES:
            raise Refusal("spec", f"{where}: [chrome_palette] declares {len(roles)} roles; a bank has {BANK_ENTRIES} entries")
        if roles[0] != TRANSPARENT_ROLE:
            raise Refusal(
                "spec",
                f"{where}: [chrome_palette] slot 0 is {roles[0]!r}; it is the hardware's transparent "
                f"index, so its role is {TRANSPARENT_ROLE!r} (its value is bank 0's screen backdrop)",
            )
        self.roles: list[str] = roles
        self.ink = doc.get("contrast_ink")
        if self.ink not in roles or self.ink == TRANSPARENT_ROLE:
            raise Refusal("spec", f"{where}: [chrome_palette] contrast_ink {self.ink!r} is not a declared, opaque role")
        surfaces = doc.get("contrast_surfaces")
        if not (isinstance(surfaces, list) and surfaces
                and all(isinstance(s, str) and s in roles and s not in (TRANSPARENT_ROLE, self.ink) for s in surfaces)
                and len(set(surfaces)) == len(surfaces)):
            raise Refusal(
                "spec",
                f"{where}: [chrome_palette] contrast_surfaces is a non-empty list of distinct declared "
                "roles, neither the ink nor transparent",
            )
        self.surfaces: list[str] = surfaces
        floor = doc.get("contrast_floor")
        if isinstance(floor, bool) or not isinstance(floor, (int, float)) or not 1.0 < floor <= 21.0:
            raise Refusal("spec", f"{where}: [chrome_palette] contrast_floor is a WCAG ratio in (1, 21]")
        self.floor = float(floor)

    def slot(self, role: str) -> int:
        return self.roles.index(role)


class ChromePalette:
    """The roles with their values: the source read, quantised and checked."""

    def __init__(self, spec: ChromePaletteSpec) -> None:
        self.spec = spec
        path = REPO / spec.source
        try:
            sprite = sprite_audit.read_aseprite(path)
        except (sprite_audit.Unreadable, sprite_audit.Refuse) as exc:
            raise Refusal("chrome-palette-unreadable", f"{spec.source}: {exc}") from exc
        if not sprite.palette:
            raise Refusal("chrome-palette-unreadable", f"{spec.source}: the file has no palette")
        if len(sprite.palette) != len(spec.roles):
            raise Refusal(
                "chrome-palette-roles",
                f"{spec.source}: the palette has {len(sprite.palette)} entries and the spec declares "
                f"{len(spec.roles)} roles ({', '.join(spec.roles)}); one entry per role, in role order",
            )
        names = sprite.palette_names or [None] * len(sprite.palette)
        for slot, (role, name) in enumerate(zip(spec.roles, names)):
            if name is not None and name != role:
                raise Refusal(
                    "chrome-palette-roles",
                    f"{spec.source}: palette entry {slot} is named {name!r} but slot {slot}'s role is "
                    f"{role!r}: a reordered palette would give every colour another role's job",
                )
        self.warnings: list[str] = []
        self.values: list[int] = []
        for slot, (role, (r, g, b, _a)) in enumerate(zip(spec.roles, sprite.palette)):
            five = (quantise(r), quantise(g), quantise(b))
            moved = [(c8, c5) for c8, c5 in zip((r, g, b), five) if c5 << 3 != c8]
            if moved:
                self.warnings.append(
                    f"chrome-palette-quantised: {spec.source} slot {slot} ({role}) "
                    f"({r}, {g}, {b}) is off the 5-bit grid; it displays as "
                    f"({five[0] << 3}, {five[1] << 3}, {five[2] << 3})"
                )
            self.values.append(rgb15(*five))
        ink = self.values[spec.slot(spec.ink)]
        self.contrasts: list[tuple[str, float]] = []
        for role in spec.surfaces:
            ratio = contrast_ratio(ink, self.values[spec.slot(role)])
            self.contrasts.append((role, ratio))
            if ratio < spec.floor:
                raise Refusal(
                    "palette-contrast-below-floor",
                    f"{spec.source}: {spec.ink} on {role} is {ratio:.2f}:1, below the declared floor "
                    f"{spec.floor:g}:1; text and the bar drawn in {spec.ink} would not read on it",
                )

    @property
    def bank(self) -> list[int]:
        """The 16-entry bank: the declared slots, then slot 0's value (the backdrop) to the end."""
        return self.values + [self.values[0]] * (BANK_ENTRIES - len(self.values))

    def rust_lines(self) -> list[str]:
        spec = self.spec
        out = [
            "",
            "// --- the chrome palette (CHROME-ART-1, ALBUM-PLAYER.md §11 note (5a)) ---------------------------",
            "",
            "/// The tracked palette source: one entry per role, in role order, named after its role.",
            f"pub const CHROME_PALETTE_SOURCE: &str = \"{spec.source}\";",
            "/// The declared roles, slot `i` being palette index `i`. Slot 0 is the hardware's transparent index;",
            "/// its value is read only as bank 0's screen backdrop.",
            f"pub const CHROME_PALETTE_ROLES: [&str; {len(spec.roles)}] = [",
        ]
        out += [f"    \"{role}\"," for role in spec.roles]
        out.append("];")
        out.append("/// The bank, as `Rgb15` words: the declared slots, then slot 0's value to entry 15.")
        out.append(f"pub const CHROME_PALETTE: [u16; {BANK_ENTRIES}] = [")
        for slot, value in enumerate(self.bank):
            role = spec.roles[slot] if slot < len(spec.roles) else "(undeclared: slot 0's value)"
            r5, g5, b5 = channels(value)
            out.append(f"    0x{value:04X}, // {slot:2}: {role} ({r5}, {g5}, {b5})")
        out.append("];")
        out.append("/// Each role's slot, by name: a tile pixel's value. Renaming a role in the spec breaks every")
        out.append("/// reader of the old name at compile time, which is the point.")
        for slot, role in enumerate(spec.roles):
            out.append(f"pub const CHROME_ROLE_{role.upper()}: u8 = {slot};")
        out.append("/// The contrast rule: every surface role against the ink role, at or above the floor (WCAG 2).")
        out.append(f"pub const CHROME_CONTRAST_INK: u8 = {spec.slot(spec.ink)};")
        surfaces = ", ".join(str(spec.slot(role)) for role in spec.surfaces)
        out.append(f"pub const CHROME_CONTRAST_SURFACES: [u8; {len(spec.surfaces)}] = [{surfaces}];")
        out.append(f"pub const CHROME_CONTRAST_FLOOR_CENTI: u32 = {round(spec.floor * 100)};")
        out.append("/// Values the bake moved onto the 5-bit grid (`chrome-palette-quantised`, a warning).")
        out.append(f"pub const CHROME_PALETTE_QUANTISED: u32 = {len(self.warnings)};")
        return out

    def report_lines(self) -> list[str]:
        spec = self.spec
        lines = [
            f"chrome_palette_source={spec.source}",
            f"chrome_palette_roles={len(spec.roles)}",
            f"chrome_palette_quantised={len(self.warnings)}",
            f"chrome_palette_contrast_floor={spec.floor:g}",
        ]
        for slot, role in enumerate(spec.roles):
            lines.append(f"chrome_palette_slot_{slot}={role}:0x{self.values[slot]:04X}")
        for role, ratio in self.contrasts:
            lines.append(f"chrome_palette_contrast_{spec.ink}_on_{role}={ratio:.2f}")
        return lines


def load(doc: object, where: str) -> ChromePalette:
    """Parse a spec's `[chrome_palette]` and read its source: the one entry point the bake calls."""
    return ChromePalette(ChromePaletteSpec(doc, where))
