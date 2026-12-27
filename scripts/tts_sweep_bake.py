#!/usr/bin/env python3
"""Bake the step-5 sentence-length sweep corpus into a generated Rust module.

# Why this is baked and not computed on target

The sweep measures cycles-per-sample against word count, with a *random* word set at each
trial. That randomization has to be identical on host and target or the two halves of the
effort measure different texts — the same reason `tts_corpus_bake.py` exists for the main
corpus. So the picks are made here, once, from the tracked corpus, and emitted as literals
with an FNV-1a pin the ROM verifies before synthesizing anything.

The selection is a **deterministic LCG**, not a library RNG: no `rand` dependency on target,
and the same seed always yields the same sweep. That matters more than cryptographic quality
here — we want reproducibility, and a fixed seed makes a bad trial re-runnable rather than
lost.

# What the sweep is for, and what it is not

Step 5's first attempt compared two hand-written sentences and found cycles-per-sample rising
~20% from 1 to 9 words. But those two texts differ in *content* as well as length — different
phones, different vowels, different resonator targets — so the rise may be a content effect
rather than a length effect. This sweep controls for that: several random word sets at each
count, so the variance across trials is measurable and a length trend can be told apart from
it.

**It bounds by trials per count, not by total samples.** Bounding by samples would give the
short counts many trials and the long counts few — backwards for measuring a length effect,
since a 20-word sentence costs ~10x a 1-word one. The cost is stated in the plan rather than
discovered mid-run: at step 4's measured rate, [1,5,10,20] x 3 trials is roughly 25 minutes of
synthesis on hardware.

# Counts chosen, and why the expensive ones are absent

`[1, 5, 10, 20]`. The 30–60 range is where `MAX_WORDS_PER_SENTENCE` actually bites, but a
single 60-word point costs ~16 minutes of synthesis — more than this whole sweep — so it earns
its place only once the cheaper range says the trend is worth extending.

Usage:
    python3 scripts/tts_sweep_bake.py [--check] [--out PATH]

Exit status: 0 on a written or verified module; 1 on a mismatch or missing input.
"""

import argparse
import os
import re
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.dirname(HERE)
CORPUS_TXT = os.path.join(REPO, "examples", "tts_bench", "assets", "moby-dick-stub.txt")
DEFAULT_OUT = os.path.join(REPO, "examples", "tts_bench", "src", "sweep.rs")

# FNV-1a 64, mirroring crates/gba-playback/src/checksum.rs exactly — the same function as
# tts_corpus_bake.py and scripts/frame_vectors.py. A pin that does not meet the crate's other
# pins is worse than no pin; this repo has been burned by two implementations of one hash.
FNV_OFFSET = 0xCBF43CE95DE684B7
FNV_PRIME = 0x100000001B3
MASK64 = 0xFFFFFFFFFFFFFFFF

# The sweep grid: word counts, and how many random trials at each.
COUNTS = [1, 5, 10, 20]
TRIALS = 3

# A fixed seed. Chosen once and recorded here so a re-bake reproduces the same sweep; changing
# it changes every text and invalidates any figure quoted from an earlier run.
SEED = 0x57735EED


def _format_in_memory(module: str) -> str:
    """Format a module's text the way the bake writes it, without touching the real file.

    `cargo fmt` formats the whole crate and ignores a stray probe file that no module declaration
    points at, so it cannot be used here — measured: it returned the raw text unchanged and the
    tripwire reported a mismatch on every run. What *does* work is rustfmt on the file itself with
    `--emit stdout`, which needs no crate context for a file this simple (no `#[path]` resolution,
    just struct-literal layout).

    Returns the raw text if rustfmt cannot be run: the tripwire then compares unformatted against
    formatted and reports a mismatch, which is the honest outcome when the formatter is unavailable
    rather than a silent pass.
    """
    via_rustup = _rustfmt_via_rustup()
    if via_rustup:
        # Prefer the pinned toolchain: formatting must match what cargo builds with.
        rustfmt = via_rustup
    else:
        plain = _which("rustfmt")
        if not plain:
            return module
        rustfmt = [plain]
    try:
        r = subprocess.run(
            rustfmt + ["--edition", "2021", "--emit", "stdout", "-"],
            input=module,
            capture_output=True,
            text=True,
            check=True,
        )
        return r.stdout
    except (OSError, subprocess.CalledProcessError):
        return module


def _rustfmt_via_rustup() -> list[str] | None:
    """`rustup run <pinned> rustfmt`, or None if that cannot be resolved."""
    rustup = _which("rustup")
    toolchain = os.environ.get("RUSTUP_TOOLCHAIN") or _pinned_toolchain()
    if rustup and toolchain:
        return [rustup, "run", toolchain, "rustfmt"]
    return None


def _which(name: str) -> str | None:
    """An executable named `name`, found on PATH or in ~/.cargo/bin.

    Both are needed: a harness shell does not carry `~/.cargo/bin` on PATH, so a bare lookup fails
    for tools that are installed — which is how an earlier draft of this function came to report
    "rustfmt unavailable" while rustfmt sat right there.
    """
    for d in os.get_exec_path():
        cand = os.path.join(d, name)
        if os.access(cand, os.X_OK):
            return cand
    home = os.path.expanduser(f"~/.cargo/bin/{name}")
    return home if os.access(home, os.X_OK) else None


def _cargo_fmt_cmd() -> list[str]:
    """How to invoke `cargo fmt` for this repo's pinned toolchain.

    The toolchain is pinned in `rust-toolchain.toml`, so formatting must match what cargo builds with
    rather than whatever a bare `cargo` happens to be. `rustup` and `cargo` are looked up the same way
    `_which` finds them, because a harness shell does not carry `~/.cargo/bin` on PATH.

    Falls back to an unpinned `cargo` if no toolchain resolves: the module is still correct, only
    possibly unformatted, and the caller warns rather than failing a bake over cosmetics.
    """
    cargo = _which("cargo") or "cargo"
    rustup = _which("rustup")
    toolchain = os.environ.get("RUSTUP_TOOLCHAIN") or _pinned_toolchain()

    if rustup and toolchain:
        return [rustup, "run", toolchain, "cargo"]
    return [cargo]


def _pinned_toolchain() -> str | None:
    """The channel rust-toolchain.toml pins, so formatting matches what cargo builds with."""
    path = os.path.join(REPO, "rust-toolchain.toml")
    try:
        text = open(path, encoding="utf-8").read()
    except OSError:
        return None
    m = re.search(r'channel\s*=\s*"([^"]+)"', text)
    return m.group(1) if m else None


def fnv1a64(data: bytes) -> int:
    h = FNV_OFFSET
    for byte in data:
        h ^= byte
        h = (h * FNV_PRIME) & MASK64
    return h


def load_words() -> list[str]:
    """The tracked corpus, reduced to words the engine will speak as words.

    Punctuation is stripped rather than escaped: an em dash would otherwise join two words
    into one token ("agonever"), which changes what is measured without changing the word
    count. Words shorter than two characters carry no phones worth measuring.
    """
    text = open(CORPUS_TXT, encoding="utf-8").read()
    # Dashes are separators here, not joiners — see the docstring above.
    text = text.replace("\u2014", " ").replace("\u2013", " ").replace("\n", " ")
    out = []
    for raw in text.split():
        w = re.sub(r"[^A-Za-z']", "", raw).lower()
        if len(w) >= 2:
            out.append(w)
    if len(out) < max(COUNTS) * TRIALS:
        raise SystemExit(
            f"corpus yields only {len(out)} words; the sweep needs at least "
            f"{max(COUNTS) * TRIALS}"
        )
    return out


def pick(words: list[str], n: int, state: int) -> tuple[list[str], int]:
    """Draw `n` words with a 32-bit LCG (numerical recipes' constants).

    Sampling is *without* replacement within one trial — a sentence repeating "the the the"
    would measure something else — but trials may overlap, which is fine: the point is that
    each trial is an independent draw, not that the sets are disjoint.
    """
    out = []
    pool = list(words)
    for _ in range(n):
        # xorshift32
        state ^= (state << 13) & 0xFFFFFFFF
        state ^= state >> 17
        state ^= (state << 5) & 0xFFFFFFFF
        state &= 0xFFFFFFFF
        idx = state % len(pool)
        out.append(pool.pop(idx))
    return out, state


def emit(words: list[str]) -> str:
    state = SEED
    rows = []
    for count in COUNTS:
        for t in range(TRIALS):
            picked, state = pick(words, count, state)
            rows.append((count, t + 1, " ".join(picked)))

    # One pin over every text in order, so a single constant proves the whole sweep.
    blob = "\n".join(r[2] for r in rows).encode("utf-8")
    pin = fnv1a64(blob)

    lines = [
        "// @generated by scripts/tts_sweep_bake.py — do not edit.",
        "//",
        "// The step-5 sentence-length sweep corpus: fixed word counts, several random word",
        "// sets at each, selected deterministically from the tracked Moby Dick stub so host and",
        "// target synthesize identical texts. See the script's docstring for why it is baked.",
        "",
        "#[allow(dead_code)]",
        "pub struct SweepRow {",
        "    /// Words in this trial's text.",
        "    pub words: u32,",
        "    /// Which random draw at that count (1-based).",
        "    pub trial: u32,",
        "    /// The text to synthesize.",
        "    pub text: &'static str,",
        "}",
        "",
        f"/// FNV-1a 64 over every sweep text, in order. The ROM verifies this before measuring.",
        f"pub const SWEEP_PIN: u64 = 0x{pin:016x};",
        "",
        f"/// Seed the bake used. Recorded so a re-bake is reproducible; changing it changes every text.",
        f"pub const SWEEP_SEED: u32 = 0x{SEED:08x};",
        "",
        "pub const SWEEP_ROWS: &[SweepRow] = &[",
    ]
    for count, trial, text in rows:
        # Emitted pre-split because that is what `cargo fmt` produces for a struct literal this long,
        # and rustfmt run standalone does *not* reproduce it — it leaves the one-liner, which then
        # fails `make check`. Emitting the target layout removes the formatter from the loop entirely.
        lines.append("    SweepRow {")
        lines.append(f"        words: {count},")
        lines.append(f"        trial: {trial},")
        lines.append(f'        text: "{text}",')
        lines.append("    },")
    lines.append("];")
    lines.append("")
    return "\n".join(lines)


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--check", action="store_true", help="compare with the existing module")
    ap.add_argument("--out", default=DEFAULT_OUT)
    args = ap.parse_args()

    words = load_words()
    module = emit(words)

    if args.check:
        if not os.path.exists(args.out):
            print(f"missing {args.out}; run the bake", file=sys.stderr)
            return 1
        # Compared raw against raw: the module is emitted in `cargo fmt`'s layout already (see
        # `emit`), so no formatter runs at bake time and there is nothing to reconcile. An earlier
        # draft ran one and compared its output, which disagreed with what `cargo fmt` does to a
        # struct literal this long — rustfmt standalone leaves the one-liner, cargo fmt splits it —
        # and the tripwire then reported a mismatch on every run. A tripwire that always fires is
        # noise, and noise in a tripwire means the real divergence goes unseen.
        existing = open(args.out, encoding="utf-8").read()
        if existing != module:
            print(
                "MISMATCH: the tracked corpus and the generated sweep module disagree.\n"
                "Re-bake with: python3 scripts/tts_sweep_bake.py",
                file=sys.stderr,
            )
            return 1
        print("sweep module matches the tracked corpus")
        return 0

    os.makedirs(os.path.dirname(args.out), exist_ok=True)
    with open(args.out, "w", encoding="utf-8") as f:
        f.write(module)

    # Format what we just wrote. The module is a build artifact that `make check` still has to be
    # able to format — rustfmt resolves `#[path]` declarations statically regardless of `cfg`, so an
    # unformatted or absent file breaks the whole workspace's fmt gate, not just this one. Running
    # rustfmt here means a fresh clone that bakes gets a clean tree rather than a red `make check`.
    # `rustup run <toolchain>` rather than a bare `rustfmt`: this repo pins its toolchain in
    # rust-toolchain.toml and the harness shell does not persist PATH between commands, so a bare
    # name is not reliably on PATH. The pinned channel is read from the same file cargo reads.
    # `cargo fmt` on the crate, not a bare `rustfmt` on the file: the two disagree. rustfmt resolves
    # this module's `#[path]` declaration only when the crate is loaded, and formats struct literals
    # differently without it — measured: bare rustfmt leaves `SweepRow { words: 1, trial: 1, ... }` on
    # one line where cargo fmt splits it across five, so a bake formatted with the former failed
    # `make check` every time. Formatting the way the gate does is the only version that agrees.
    try:
        subprocess.run(
            _cargo_fmt_cmd() + ["fmt"],
            cwd=os.path.join(REPO, "examples", "tts_bench"),
            check=True,
            capture_output=True,
        )
    except (OSError, subprocess.CalledProcessError):
        # Not fatal: the module is correct, only possibly unformatted. Say so rather than failing a
        # bake over cosmetics.
        print(
            "warning: rustfmt unavailable; the generated module may not be fmt-clean",
            file=sys.stderr,
        )
    n = len(COUNTS) * TRIALS
    print(f"wrote {args.out}: {n} rows ({', '.join(str(c) for c in COUNTS)} words x {TRIALS})")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
