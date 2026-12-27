# Vendored engine patches

Every deviation from an upstream source in this crate, with the reason. One
section per vendored engine; re-vendoring is a diff against the recorded SHA,
not a merge.

## glottis-tts

| | |
|---|---|
| Upstream | `rommix0/glottis-tts` (MIT OR Apache-2.0) |
| Pinned commit | `8ab2697f63a5765b41d1f212150cb6905b44602b` (`main`, 2026-12-24, "Leave the builder's folders out of the Android build") |
| Source patches | **three**, all recorded below; none changes the audio produced |
| Vendored at | `vendor/glottis-tts/` — `src/`, `Cargo.toml`, `README.md`, both LICENSE files, and `tts_demo.rs` (the example target, kept for re-vendoring diffs; not built here) |
| Step | 1 of the glottis integration ladder (see [`DESIGNS.md`](DESIGNS.md) §9) |

### Why this commit

HEAD of `main` at vendoring time. It was checked, not assumed: the crate builds
clean for the host (370 unit tests + 2 doctests pass) **and** for
`thumbv4t-gba` with zero source patches (see the build report below), so there
was no "latest commit that isn't broken" to hunt for — HEAD is it.

### Patches applied

**1. `Cargo.toml`: the example/dev-dependency block is commented out.**

The upstream manifest declares `hound = "3.5.1"` as a dev-dependency and an
`[[example]]` target (`tts_demo.rs`) that writes WAV files. This workspace
builds for `thumbv4t-gba`, where a std-dependent example cannot build, and the
example is not needed here (the host witness synthesizes through the seam; it
does not write WAVs). Commenting the block out — rather than deleting it — keeps
re-vendoring a diff against upstream. `tts_demo.rs` itself stays in the tree.

**2. `Cargo.toml`: `[profile.dev] opt-level = 3` dropped.**

Profiles in a non-workspace-root manifest are ignored by cargo; leaving the key
out avoids a warning and changes nothing. (Upstream sets it so `cargo run` on
the example is fast enough to listen to; irrelevant inside this workspace.)

**3. `dsp-counters`: a measurement-only feature adding cycle counters to the synthesis loop.**

Ladder step 6. Adds `src/_counters.rs` (a `DspCounters` struct: samples, frames, observed frame period)
and threads a `&mut DspCounters` through `run_synth`, which is the one place that can see both cost
centres — `engine::sample_fed` computes a `frame` bool gating the float update, so per-sample and
per-frame work are separable at exactly that point.

**Why it is safe to vendor.** It changes no audio. The counters increment alongside the existing work
and nothing reads them except the harness's reporting; with the feature off the field does not exist at
all, so a shipped build carries nothing for it. **Checked rather than asserted**: the pinned output hash
in `tests/tts_witness.rs` passes with the feature both on and off, and glottis's own 370 upstream tests
pass unpatched (374 with the four new counter tests).

**Why only this much.** The counters count *events*, not time — the crate is `no_std` and has no access
to the GBA's timers, so it cannot read a cycle counter itself. What they establish is the frame period
(measured: 31 samples), which bounds what any per-frame explanation could account for. Attributing the
remaining cycles to specific resonators would need per-call-site counters inside `_vtm.rs` — a much
larger patch for a narrower question, and one worth taking only if IWRAM placement and sample-rate
reduction both fail. See [`findings/FINDINGS-STEP6-DSP-SPLIT.md`](findings/FINDINGS-STEP6-DSP-SPLIT.md).

**4. `iwram-hot`: a measurement-only feature placing hot DSP functions in IWRAM.**

Adds `#[cfg_attr(feature = "iwram-hot", unsafe(link_section = ".text_iwram"))]` to five functions:
`fx_res::step`, `Vtm::step`, `cascade`, `parallel`, `radiate`. On the GBA, IWRAM executes with zero wait
states; ROM code pays pipeline stalls on instruction fetch.

**Why it is safe to vendor.** It changes no audio — only where the code lives. The pinned output hash
passes with the feature both on and off. **Result: eliminated by measurement** (2026-12-27): byte-for-byte
identical c/sample figures between baseline and IWRAM builds. The cost is arithmetic-bound, not
memory-bound. See [`findings/FINDINGS-IWRAM-PLACEMENT.md`](findings/FINDINGS-IWRAM-PLACEMENT.md).

**No other source patches.** Beyond the four above, `src/` is byte-for-byte upstream. In particular the two
things that could have needed patching did not:

- **`no_std` + `alloc`**: glottis declares `#![cfg_attr(not(test), no_std)]` and
  uses `alloc::{format, string::String, vec, vec::Vec}` — exactly the shape this
  crate's ROM arm already declares (`extern crate alloc` in `lib.rs`). The front
  end's per-sentence allocations are step 2's subject, not a build blocker.
- **`libm`**: the per-frame float path (`powf/sinf/cosf/expf`) compiles for
  thumbv4t unpatched. Whether its *cost* fits ARM7TDMI is step 6's measurement;
  the research already located it ([`DESIGNS.md`](DESIGNS.md) §6: per-frame,
  every 32 samples, not per-sample).

### Build report (the step-1 gate)

Built with this repo's pinned toolchain (`nightly-2026-09-04`, via
`. .agents/env.sh`), against the checked-in target spec
`targets/thumbv4t-gba.json` with `-Zbuild-std=core,alloc`:

```sh
# host: clean, tests pass
cargo build --release            # ok
cargo test  --release            # 370 passed, 1 ignored; 2 doctests passed

# target: compiles with zero source patches
RUSTFLAGS="-Ctarget-cpu=arm7tdmi" cargo build --release \
  --target /home/pi/gba-sound-player/targets/thumbv4t-gba.json \
  -Zbuild-std=core,alloc -Zjson-target-spec
#    Finished `release` profile [optimized + debuginfo] target(s)
```

Notes on the invocation, for whoever re-runs it:

- The built-in `thumbv4t-none-eabi` triple has no prebuilt core and this repo's
  rule (AGENTS.md) is never to `rustup target add` one; the checked-in
  `.json` spec plus `-Zbuild-std` is the supported path. From *inside* this
  workspace the root `.cargo/config.toml` supplies both, so a plain
  `cargo build --target thumbv4t-gba` from `examples/tts_bench` works once the
  dependency is wired (see below); the explicit flags above are what it takes
  to build the vendored crate standalone, outside the workspace config.
- `-Zjson-target-spec` is needed only when naming the `.json` spec on the
  command line from a directory whose cargo config does not already enable it.

**Gate result: GREEN.** The crate compiles for `thumbv4t-gba` with zero source
patches; the feature wiring (`backend-glottis = ["dep:glottis"]`) lands in the
same PR. No synthesis is claimed — this gate says "builds", not "works"; the
allocator story (step 2) and the bridge (step 3) come next.
