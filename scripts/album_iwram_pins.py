#!/usr/bin/env python3
"""The ULI2 IWRAM-pin guarantee, read from the *placed* image.

Why this gate exists: `album-rom-build` bounds `.iwram` with a **ceiling**
(<= 32,768 B by placed address, gotcha 13), and a ceiling cannot see content
*leaving*. If a refactor, a cfg edit or a feature flip silently un-pinned a
ULI2 table or dropped `HotState` back to `.bss`, the memory gate would read
smaller and greener while the product frame got slower on cartridge wait
states — and a future TTS-backed image is exactly the build where such a flip
would be *intended* for one arm and a defect for the other. This script reads
`nm -S --defined-only` for the linked ELF and asserts, per backend arm, both
directions:

  uli2  every ULI2 pin is present in `.iwram` with its exact declared size
        (data), nonzero size (hand-written kernels), and present at all (the
        decode bodies and the app's HOT/CLASS) — plus the #321 rule that PRE
        is NOT in `.iwram` (the stack-headroom arm), and the placed band;
  flac  no ULI2 symbol in `.iwram` at all (the codec-separation claim read as
        bytes, not as a compile success), the FLAC kernels present, the band;
  stub  no codec symbol of any kind in `.iwram`, only the agb/compiler
        runtime floor — this is the image shape a TTS backend inherits, so
        its ceiling is the TTS IWRAM budget stated as a gate.

Exit 0 on PASS, 2 on any named failure. One ledger line per arm.
Run --self-test for the hermetic legs (synthetic symbol lists, no ELF).
"""

import argparse
import re
import subprocess
import shutil
import sys

IWRAM_BASE = 0x03000000
BIOS_SP = 0x03007F00
STACK_BUDGET_MIN = 4608  # ALBUM_STACK_BUDGET_MIN (HARDWARE-CRASH.md §14)

# Symbols that are in `.iwram` in EVERY image and name no codec: the compiler
# runtime and agb's interrupt machinery. Measured 556 B on every arm of this
# tree; it is the floor a codec-free image cannot go below.
RUNTIME_PREFIXES = ("__aeabi_", "__agbabi_", "__iwram_", "__bios_")
RUNTIME_EXACT = {"InterruptHandler", "agb_rs__program_counter"}

# --- pin specs -------------------------------------------------------------
# Substring matches run against the (mangled) symbol name; the mangled crate
# hash sits mid-name, so a suffix like `6tables2TW` is stable across builds.
ULI2_EXACT_DATA = {
    # tables left in .iwram by the `ewram-tables` default (uli-lite-gba)
    "6tables2TW": 2016,      # FFT twiddles — the measured hot table
    "6tables3WIN": 2048,
    "6tables4PERM": 512,
    "6tables4POST": 2048,
    "7decoder2Q3": 81,
    "7decoder4CLZ6": 64,
    "4uli23HOT": 8192,       # the app's HotState (backend/uli2.rs)
}
ULI2_KERNELS = [  # hand-written asm (asm/*.s): present, nonzero, summed in band
    "uli_ms_arm", "uli_fft_arm", "uli_ola_s8", "uli_ola_s16",
    "uli_pre_arm", "uli_post_arm",
]
ULI2_KERNEL_SUM = (512, 2048)
ULI2_CODE = [  # pinned Rust bodies: presence + nonzero (compiler drift allowed)
    "10GbaDecoder12decode_frame",
    "8dec_chan", "7eg_slow", "9huff_slow",
    "12uli_lite_gba3ola",
    "4uli25CLASS",
]
# FLAC pins as the arm-kernel image actually carries them (measured
# 2027-01-04): the core's LEADING_ONES (bits.rs) plus the overlay's three
# rice-arm tables. The core's CTZ8/REV8/BRUIJN_INDEX are absent by gc — the
# ARM kernel replaces the Rust hybrid path, so nothing references them; the
# gba module path qualifies the required names so a future core-side pin
# cannot satisfy the overlay's leg by accident.
FLAC_EXACT_DATA = {
    "12LEADING_ONES": 256,
    "8rice_arm12BRUIJN_INDEX": 32,
    "8rice_arm4CTZ8": 256,
    "8rice_arm4REV8": 256,
}

# Mangled tokens that name a codec. Presence of any of these in .iwram is the
# absence-check failure; `6tables3PRE` is #321's separate rule (PRE belongs in
# .ewram — its reappearance in .iwram re-seat the stack-headroom crash).
ULI_TOKENS = ["uli_lite", "uli_playback", "uli_ms_arm", "uli_fft_arm",
              "uli_ola_s", "uli_pre_arm", "uli_post_arm"]
FLAC_TOKENS = ["flac_lite", "10flac_lite_gba"]
PRE_TOKEN = "6tables3PRE"

# Placed-region bands, measured on this tree (dated, and set around the
# measurement so codegen drift cannot trip them while any *named* drop can):
#   uli2 24,072 B   flac 2,040 B   stub 556 B   (2027-01-04, release, lto)
BANDS = {
    "uli2": (24072 - 2048, 24072 + 2048),
    "flac": (2040 - 1024, 2040 + 2048),
    "stub": (0, 1024),  # the TTS-shape ceiling: runtime floor + nothing else
}

# App state pinned in EVERY arm, codec-neutral: the 4 B position-clock commit.
# Not a codec pin, so the stub arm's runtime-only rule must not trip on it.
ALLOWED_APP = ("8position5clock9COMMITTED",)


def is_runtime(name):
    return name.startswith(RUNTIME_PREFIXES) or name in RUNTIME_EXACT


def parse_nm(output):
    """[(addr, size, name)] for size-bearing defined symbols."""
    syms = []
    for line in output.splitlines():
        toks = line.split()
        if len(toks) == 4 and re.fullmatch(r"[0-9a-f]{8}", toks[0]) \
                and re.fullmatch(r"[0-9a-f]{1,16}", toks[1]):
            syms.append((int(toks[0], 16), int(toks[1], 16), toks[3]))
    return syms


def iwram_symbols(syms):
    return [(a, s, n) for (a, s, n) in syms
            if IWRAM_BASE <= a < IWRAM_BASE + 0x8000]


def check_arm(arm, iw_syms, iw_end):
    fails = []
    names = {n: s for (_a, s, n) in iw_syms}

    def find(sub):
        return [(n, s) for n, s in names.items() if sub in n]

    def need(sub, exact=None, why=""):
        hits = find(sub)
        if not hits:
            fails.append(f"pin missing from .iwram: {sub} {why}".strip())
            return
        name, size = hits[0]
        if exact is not None:
            for (n2, s2) in hits:  # CTZ8/REV8/BRUIJN_INDEX exist in both
                if s2 != exact:    # flac crates; every instance must match
                    fails.append(f"pin size changed: {n2} {s2} != {exact} "
                                 f"(a table edit is a deliberate act; "
                                 f"re-band it in the same PR)")

    def forbid(tokens, why):
        for tok in tokens:
            for name in names:
                if tok in name:
                    fails.append(f"forbidden symbol in .iwram: {name} ({why})")

    def kernels(names_list, band):
        total, got = 0, 0
        for k in names_list:
            hits = find(k)
            if hits and hits[0][1] > 0:
                got += 1
                total += hits[0][1]
        want = len(names_list)
        if got != want:
            fails.append(f"kernels in .iwram: {got}/{want}")
        elif not (band[0] <= total <= band[1]):
            fails.append(f"kernel sum {total} outside band {band}")
        return f"kernels={got}/{want}({total})"

    placed = iw_end - IWRAM_BASE
    stack = BIOS_SP - iw_end
    band = BANDS[arm]

    kernel_row = "kernels=-"
    if arm == "uli2":
        for sub, exact in ULI2_EXACT_DATA.items():
            need(sub, exact, why=f"(declared {exact} B)")
        kernel_row = kernels(ULI2_KERNELS, ULI2_KERNEL_SUM)
        for sub in ULI2_CODE:
            need(sub, why="(decode path left IWRAM: every call pays "
                          "cartridge wait states)")
        forbid([PRE_TOKEN], why="#321: PRE belongs in .ewram — its "
                                "reappearance re-seats the stack crash")
        forbid(["sam_lite", "tts_bench"], why="a TTS symbol joined the "
                                              "music image")
    elif arm == "flac":
        forbid(ULI_TOKENS, why="the FLAC arm names no ULI2 — the "
                               "codec-separation claim read as bytes")
        forbid([PRE_TOKEN], why="#321")
        forbid(["sam_lite", "tts_bench"], why="a TTS symbol joined the "
                                              "music image")
        for sub, exact in FLAC_EXACT_DATA.items():
            need(sub, exact, why=f"(declared {exact} B)")
    elif arm == "stub":
        forbid(ULI_TOKENS, why="the no-codec arm must link no ULI2 — this "
                               "is the image shape a TTS backend inherits")
        forbid(FLAC_TOKENS, why="the no-codec arm must link no FLAC")
        forbid(["sam_lite", "tts_bench"], why="TTS itself belongs in its "
                                              "own gate; this leg is the "
                                              "no-codec budget, not the "
                                              "TTS budget")
        strays = [n for (_a, s, n) in iw_syms
                  if not is_runtime(n)
                  and not any(a in n for a in ALLOWED_APP)]
        if strays:
            fails.append("non-runtime symbols in the no-codec image: "
                         + ", ".join(strays[:4])
                         + ("…" if len(strays) > 4 else ""))

    if not (band[0] <= placed <= band[1]):
        fails.append(f"placed {placed} B outside band [{band[0]}, {band[1]}]")
    if placed > 32768:
        fails.append("iwram over the 32,768 B ceiling (album-rom's own "
                     "gate should already have refused this link)")
    if stack < STACK_BUDGET_MIN:
        fails.append(f"stack budget {stack} < {STACK_BUDGET_MIN} "
                     "(ALBUM_STACK_BUDGET_MIN)")

    row = (f"iwram-pins: arm={arm} end=0x{iw_end:08x} placed={placed} "
           f"stack={stack} {kernel_row} pins={len(names)}")
    if fails:
        for f in fails:
            print(f"iwram-pins: arm={arm} FAIL {f}")
        print(row + " [FAIL]")
        return 2
    print(row + " [PASS]")
    return 0


def parse_boundary(output, name):
    """Address of a sizeless marker symbol like `03005e08 T __iwram_end`."""
    for line in output.splitlines():
        toks = line.split()
        if len(toks) == 3 and toks[2] == name \
                and re.fullmatch(r"[0-9a-f]{8}", toks[0]):
            return int(toks[0], 16)
    return None


def run_nm(elf, nm):
    out = subprocess.run([nm, "-S", "--defined-only", elf],
                         capture_output=True, text=True)
    if out.returncode != 0:
        sys.exit(f"nm failed on {elf}: {out.stderr.strip()}")
    return out.stdout


def find_nm():
    for cand in ("llvm-nm", "nm"):
        p = shutil.which(cand)
        if p:
            return p
    sys.exit("no nm/llvm-nm on PATH (override with --nm)")


def self_test():
    """Synthetic legs: the checks must pass a complete image and name the
    drop when one is missing. No ELF, no toolchain."""
    full = [
        (0x03000000, 64, "__aeabi_memcpy"),
        (0x0300022c, 68, "uli_ms_arm"),
        (0x03000270, 780, "uli_fft_arm_v5"),
        (0x0300057c, 160, "uli_ola_s8"),
        (0x0300061c, 160, "uli_ola_s16"),
        (0x030006bc, 76, "uli_pre_arm"),
        (0x03000708, 84, "uli_post_arm"),
        (0x03000894, 1508, "x12uli_lite_gba7decoderNtB5_10GbaDecoder12decode_frame"),
        (0x03000e78, 788, "y7decoder7eg_slow"),
        (0x0300118c, 3820, "y7decoder8dec_chan"),
        (0x03002078, 208, "y7decoder9huff_slow"),
        (0x0300075c, 312, "z12uli_lite_gba3ola"),
        (0x0300214c, 8192, "w7backend4uli23HOT"),
        (0x0300414c, 560, "w7backend4uli25CLASS"),
        (0x0300437c, 81, "y7decoder2Q3"),
        (0x030043cd, 64, "y7decoder4CLZ6"),
        (0x03004410, 2016, "y6tables2TW"),
        (0x03004bf0, 2048, "y6tables3WIN"),
        (0x030053f0, 512, "y6tables4PERM"),
        (0x030055f0, 2048, "y6tables4POST"),
    ]
    end = 0x03005E08  # placed 24,072 — inside the uli2 band
    legs = []

    import io
    from contextlib import redirect_stdout

    def run(arm, syms, iw_end):
        buf = io.StringIO()
        with redirect_stdout(buf):
            code = check_arm(arm, iwram_symbols(syms), iw_end)
        return code, buf.getvalue()

    code, out = run("uli2", full, end)
    legs.append(("uli2 complete image passes", code == 0, out))

    dropped = [s for s in full if "4uli23HOT" not in s[2]]
    code, out = run("uli2", dropped, end - 8192)
    legs.append(("uli2 drops HotState by name",
                 code == 2 and "pin missing" in out and "4uli23HOT" in out, out))

    mutated = full + [(0x03005f00, 2048, "y6tables3PRE")]
    code, out = run("uli2", mutated, end + 2048)
    legs.append(("uli2 refuses PRE back in IWRAM (#321)",
                 code == 2 and "PRE" in out, out))

    code, out = run("stub", full, end)
    legs.append(("stub refuses a codec-carrying image",
                 code == 2 and "uli_lite" in out, out))

    failed = 0
    for name, ok, out in legs:
        print(f"self-test: {name} [{'PASS' if ok else 'FAIL'}]")
        if not ok:
            failed += 1
            print(out)
    return 1 if failed else 0


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--arm", choices=sorted(BANDS))
    ap.add_argument("--elf")
    ap.add_argument("--nm", default=None)
    ap.add_argument("--self-test", action="store_true")
    ap.add_argument("--dump", action="store_true",
                    help="print the classified .iwram symbol table (banding aid)")
    args = ap.parse_args()

    if args.self_test:
        sys.exit(self_test())
    if not args.arm or not args.elf:
        ap.error("--arm and --elf are required (or --self-test)")

    nm = args.nm or find_nm()
    raw = run_nm(args.elf, nm)
    syms = parse_nm(raw)
    iw = iwram_symbols(syms)
    iw_end = parse_boundary(raw, "__iwram_end")
    if iw_end is None:
        sys.exit("no __iwram_end symbol — is this a GBA album-play image?")

    if args.dump:
        for (a, s, n) in sorted(iw):
            print(f"  {a:08x} {s:6d} {'runtime' if is_runtime(n) else 'PIN   '} {n}")
    sys.exit(check_arm(args.arm, iw, iw_end))


if __name__ == "__main__":
    main()
