.PHONY: format build rom flac-rom product-play-rom master-pack master-play-rom \
        spike-rom spike-test playback-test \
        overlay-check overlay-test overlay-check-arm overlay-test-arm \
        overlay-objdump overlay-kernel-rom overlay-kernel-test overlay-gates \
        test test-rom flac-test flac-test-wide flac-test-crc flac-test-scan \
        flac-test-rice flac-gates flac-portable-check gafp-check gafp-pack-check \
        product-play-test opus-test opus-rom tts-test tts-fold-test tts-fallback-preview tts-delivered-preview tts-probe tts-probe-rom tts-bench-rom tts-bench tts-listen-matrix uli-test uli-check uli-fixture \
        uli-default-tables uli-mdct-fixture uli-band-rdo-fixture uli-band-rdo-fixture-clean \
        uli-probe uli-plan-diff uli-frame-diff uli-dump-plan uli-train-diff \
        uli-rd-ab uli-accept uli-oracle-check \
        uli-enc-build uli-pin-tool \
        uli-bench-rom uli-bench uli-attrib uli-attrib-subframe uli-frame-ops \
        uli-album-asset uli-album-bench uli-album-bench-rom uli-gate uli-gate-rom uli-gate-fixture uli-gate-fixture-rom uli-play-rom \
        uli-playback-test uli-player uli-player-rom uli-player-speaker uli-player-speaker-rom \
        uli-adversarial-asset uli-cross-asset uli-two-track-asset uli-playback-track-pin uli-player-two-track \
        uli-player-cross uli-player-cross-rom \
        uli-overlay-test uli-kernel-twin \
        album-probe-art album-probe-test album-probe-rom album-probe \
        album-bake album-flac-bake album-clean album-pack-check album-seam-test album-geometry-test album-layout-test album-glyphs-test album-rom album-rom-test album-player-rom album-print-rom album-generate album-generate-interactive album-generate-help album-generate-clean album-generate-check album-test album-card-test album-viz-test album-paint-test album-list-test album-art-check album-viz-check album-sprites-check \
        album-refusal-test album-uli2-bake album-uli2-pack-check album-uli2-seam-test album-uli2-rom-test album-uli2-test album-short-bake album-short-test album-end-bake album-end-test album-seek-test \
        album-preview album-snapshots album-preview-check album-diff-rom \
        clean clean-cache check help toolchain-check target-spec-check

# ===========================================================================
# Build settings
# ===========================================================================
#
# nightly is REQUIRED: `-Zbuild-std` (in .cargo/config.toml) is nightly-only and
# is how `core`/`alloc` get compiled for this Tier-3 target. Never run
# `rustup target add thumbv4t-none-eabi` — no toolchain ships prebuilt core for
# it. See README.md and flac-docs/measurements.md ("Cargo config inheritance").
#
# The channel is pinned in ONE place, rust-toolchain.toml, and read here — it is
# not duplicated as a string. Why the file alone is not enough: `rustup run
# <name>` SELECTS a toolchain and therefore OVERRIDES the pin file, so a channel
# that lived only in the file would not pin `make` at all. The read uses make's
# own file function (the Dockerfile evaluates this same expression, so host and
# image share one *rule* for reading it, not merely one string), and three layers
# close the gaps:
#   - a GNU make version guard, because `$(file <)` needs make 4.2 and Apple
#     still ships 3.81 at /usr/bin/make;
#   - a match-count guard at parse time, because this is a word-pattern match and
#     not a TOML parse — a pin file that yields anything other than exactly one
#     quoted word stops the build rather than silently falling back;
#   - `toolchain-check`, which asks rustup what it resolves *in this tree* and
#     compares it to the instance this build runs. That is the gap a word match
#     cannot see: rustup ignores a commented-out `channel` line and falls back to
#     the ambient default silently, exit 0.
# The `nightly` fallback below is for a MISSING pin file only (partial checkout).
#
# The instance is the instrument: flac-docs/measurements.md compares ROM shas and
# cycle counts across sessions, so changing rust-toolchain.toml is a measured change
# that owes a control build ("The toolchain pin", and history.md's landing record).
# Try a different instance for one command with `make <target>
# TOOLCHAIN=nightly-2026-09-11` — and say so in the record.

RUSTUP ?= rustup
RUST_TOOLCHAIN_FILE := $(dir $(lastword $(MAKEFILE_LIST)))rust-toolchain.toml

ifndef MAKE_VERSION
$(error reading the pinned channel uses make's own file function, $$(file <), which needs GNU make 4.2 or newer. This make is $(MAKE) and reports no MAKE_VERSION, so it is not GNU make. On GNU/Linux the system make is fine. On macOS install GNU make from Homebrew and run gmake, or build in the container with make podman-rom.)
endif
ifneq ($(filter 3.% 4.0 4.1,$(MAKE_VERSION)),)
$(error reading the pinned channel uses make's own file function, $$(file <), which needs GNU make 4.2 or newer — this is GNU make $(MAKE_VERSION). Linux system makes are normally new enough. macOS ships 3.81 at /usr/bin/make: install GNU make from Homebrew and run gmake, or build in the container with make podman-rom.)
endif

# The channel is the one word in the pin file wrapped end-to-end in double
# quotes, so `$(filter "%", …)` selects exactly it and `$(subst)` drops the
# quotes. No sed, no pipeline, no second copy of the string that could drift.
PINNED_QUOTED := $(filter "%", $(file < $(RUST_TOOLCHAIN_FILE)))
PINNED_TOOLCHAIN := $(subst ",,$(PINNED_QUOTED))
TOOLCHAIN ?= $(if $(PINNED_TOOLCHAIN),$(PINNED_TOOLCHAIN),nightly)

ifneq ($(words $(PINNED_QUOTED)),1)
ifneq ($(wildcard $(RUST_TOOLCHAIN_FILE)),)
$(error $(RUST_TOOLCHAIN_FILE) — expected exactly one double-quoted word, the channel, and found $(words $(PINNED_QUOTED))$(if $(PINNED_QUOTED), which were $(PINNED_QUOTED),). Either the channel line is missing or unquoted, or the prose in that file contains a quoted single word. Refusing to build on a moving channel.)
endif
endif

# Invoke the toolchain through rustup when rustup is present: a *plain* cargo on
# PATH (conda, some distro/Homebrew setups) reads `+nightly` as a subcommand and
# dies, and a shadowed shim would silently build a different compiler. With no
# rustup at all, fall back to a cargo that must already BE the pinned nightly
# (override with CARGO= / RUSTC= / TOOLCHAIN=).
HAS_RUSTUP := $(shell command -v $(RUSTUP) >/dev/null 2>&1 && echo 1)
ifeq ($(HAS_RUSTUP),1)
CARGO ?= $(RUSTUP) run $(TOOLCHAIN) cargo
RUSTC ?= $(RUSTUP) run $(TOOLCHAIN) rustc
else
CARGO ?= cargo
RUSTC ?= rustc
endif

# The build target is a **checked-in target spec**, not a built-in triple
# (2026-11-17). `targets/thumbv4t-gba.json` is `rustc --print target-spec-json`
# for `thumbv4t-none-eabi` with exactly one field changed — `frame-pointer`
# `may-omit` instead of `always` — which frees r11 in every Rust function. See
# `targets/README.md` for the provenance, the measured effect and the
# `make target-spec-check` witness.
#
# `TARGET` is the spec's **file stem**, which is what cargo names the output
# directory after: builds land in `target/$(TARGET)/`. `TARGET_SPEC` is the path
# actually passed to `--target`, because cargo only resolves a bare name to
# `<name>.json` in the current directory, and most recipes `cd` first.
TARGET := thumbv4t-gba
TARGET_SPEC := $(abspath targets/$(TARGET).json)
# Second bare-metal triple for the core's portability witness (a build fact, no
# performance claim attached). Override with `SECOND_TARGET=<triple>`. This one
# stays a *built-in* triple on purpose: the witness is that the core builds for
# a target we do not ship, so it must not depend on a spec of ours.
SECOND_TARGET ?= thumbv7em-none-eabi
# Cargo's runner env var is the target name upper-cased with `-` -> `_`:
# CARGO_TARGET_THUMBV4T_GBA_RUNNER.
TARGET_ENV := $(shell echo $(TARGET) | tr 'a-z-' 'A-Z_')
GBA_TEST_RUNNER ?= mgba-test-runner

# Host triple, used to defeat the inherited GBA `[build] target` when a
# host gate runs. Queried through the SAME toolchain the gate builds with, so a
# stray rustc elsewhere on PATH cannot hand us the wrong triple.
HOST_TRIPLE := $(shell $(RUSTC) -vV 2>/dev/null | sed -n 's|host: ||p')

# The section listing the ROM builds print and the memory gate reads: `size -A` (System V format, with
# each section's address). GNU binutils' `size` and LLVM's `llvm-size` take `-A`; macOS's own `size`
# does not. So prefer the pinned toolchain's `llvm-size` (`rustup component add llvm-tools`) when it is
# installed, then `size` on PATH; `SIZE=…` overrides both. `SIZE_CHECK` refuses an incompatible one
# by name, before the gate could read an empty listing.
ifeq ($(origin SIZE),undefined)
SIZE := $(firstword $(wildcard $(shell $(RUSTC) --print sysroot 2>/dev/null)/lib/rustlib/$(HOST_TRIPLE)/bin/llvm-size) size)
endif
SIZE_CHECK = $(SIZE) -A $(1) >/dev/null 2>&1 || { \
	echo "error: '$(SIZE) -A' does not work here; the memory gate needs a GNU- or LLVM-compatible size." >&2; \
	echo "  fix: rustup component add llvm-tools --toolchain $(TOOLCHAIN)" >&2; \
	echo "   or: brew install binutils, then put \"\$$(brew --prefix binutils)/bin\" first on PATH" >&2; \
	echo "   or: make … SIZE=/path/to/a/size/that/takes/-A" >&2; exit 1; }

# Where every host gate runs: a directory OUTSIDE the repo, so cargo's upward
# `.cargo/config.toml` walk finds nothing to inherit. This is not cosmetic — see
# flac-docs/measurements.md, "Cargo config inheritance". The build dir still
# derives from the manifest path, so the container cache volumes apply.
GATE_NEUTRAL_CWD ?= /tmp/gba-sound-player-host-gate

# Is rustfmt installed for the pinned toolchain? `format` degrades to a notice
# rather than failing a build when it is absent: formatting is a convenience
# pre-step to builds and is only ever *gated* by `make check`.
HAS_RUSTFMT := $(shell $(CARGO) fmt --version >/dev/null 2>&1 && echo 1)

# --- container path (the portable build for hosts without this toolchain) -----
# Every bare target runs wherever it is invoked: natively, or inside the image
# when a `podman-<target>` wrapper re-invokes it there. Nothing branches on "am I
# in a container?". NOTE: no `podman-*` target has ever been run in the harness
# that writes most of these records (rootless podman cannot start there) — the
# native path is the witnessed one.
CONTAINER ?= podman
IMAGE ?= gba-builder
# One image serves builds AND tests: it carries nightly + rust-src + rustfmt +
# agb-gbafix + mgba-test-runner, so the containerized path needs no host tooling.
# `builder` is the lighter stage (no emulator); `tester` adds mgba-test-runner.
PODMAN_STAGE ?= builder
# Named volumes for the per-workspace cargo dirs: the project bind mount shadows
# the image's /app/target, so without these every container run rebuilds
# core/alloc and every dependency from scratch. `:Z` is inert on macOS.
CARGO_CACHE   ?= gba-cargo-target
FLAC_CACHE    ?= gba-flac-lite-target
FLACROM_CACHE ?= gba-flac-integration-target
SPIKE_CACHE   ?= gba-flac-spike-target
OPUS_CACHE    ?= gba-opus-spike-target
OVERLAY_CACHE ?= gba-flac-lite-gba-target
OVERLAY_ROM_CACHE ?= gba-overlay-kernel-check-target
CACHE_MOUNTS := -v $(CARGO_CACHE):/app/target:Z \
                -v $(FLAC_CACHE):/app/crates/flac-lite/target:Z \
                -v $(OVERLAY_CACHE):/app/crates/flac-lite-gba/target:Z \
                -v $(FLACROM_CACHE):/app/examples/flac_integration/target:Z \
                -v $(SPIKE_CACHE):/app/examples/flac_spike/target:Z \
                -v $(OPUS_CACHE):/app/examples/opus_spike/target:Z \
                -v $(OVERLAY_ROM_CACHE):/app/examples/overlay-kernel-check/target:Z

# ===========================================================================
# Where things live
# ===========================================================================

ROM := gba-sound-player.gba

# --- the FLAC product path (FLAC.md) -----------------------------------------
# examples/flac_integration is the product crate: the `GAFP` asset, the manifest
# facade over flac-lite's frame walk, the overlay's ARM kernel, and two binaries
# built from one feature table, one lockfile and one set of pins —
#   flac-integration  decode + verify + time (no sound)
#   product-play      decode → convert → ring → sound DMA, and its own judge
FLAC_CRATE_DIR := examples/flac_integration
FLAC_INTEGRATION_MANIFEST := $(abspath examples/flac_integration/Cargo.toml)
FLAC_CRATE_BIN := $(FLAC_CRATE_DIR)/target/$(TARGET)/release/flac-integration
FLAC_ROM := flac-integration.gba
PRODUCT_PLAY_ROM := product-play.gba
PRODUCT_PLAY_BIN := $(FLAC_CRATE_DIR)/target/$(TARGET)/release/product-play
# The master-audio path: a source master is resampled/encoded to the product
# rate, packed into a GAFP asset, and the SAME product-play binary is rebuilt
# against that asset and its generated pin. Both generated files are build
# artifacts (gitignored), so the tracked product asset is never overwritten.
MASTER_ASSET := $(FLAC_CRATE_DIR)/assets/master.gfp
MASTER_PIN := $(FLAC_CRATE_DIR)/src/master_pin.rs
MASTER_PLAY_ROM := master-play.gba

# --- the Album Player's pack step (ALBUM-PLAYER.md §9.0, A3a) ----------------
# The master-audio path generalised to N tracks: `album.toml` is the tracked
# input, and the per-track GAFP blobs, `ALBM1` (the app's manifest) and the
# generated `src/assets.rs` are build output, gitignored the way the master asset
# already is (§2.3). Phase 1 packs; nothing plays audio yet (§11).
ALBUM_CRATE_DIR := examples/album_player
ALBUM_MANIFEST := $(abspath examples/album_player/Cargo.toml)
# One album config for both codecs (W3.5): `album.toml` declares the album once and a clock per codec
# (`[out] clock = { uli2 = …, flac = … }`); the bake's `--backend` picks the arm it produces.
ALBUM ?= examples/album_player/album.toml
ALBUM_ASSETS_DIR := $(ALBUM_CRATE_DIR)/assets
# Path A's tracked sprite sources (ALBUM-UI.md §9's UI-4 note): the `.aseprite`
# files a crate-side `include_aseprite!` names. Tracked at the repo root, like
# `assets/fonts/` and `assets/images/` — NOT under the crate's `assets/`, which
# is gitignored build output (`albm1.bin`, `art1.bin`, `alvz1.bin`, `trackNN.gfp`).
SPRITE_SRC_DIR := assets/sprites
ALBUM_BLOB := $(ALBUM_ASSETS_DIR)/albm1.bin
ALBUM_ASSETS_RS := $(ALBUM_CRATE_DIR)/src/assets.rs
# 2a's second generated module: the layout the selected variant declares
# (§5, §9.0's D9 row). Same class as assets.rs — a fresh clone has neither, and
# `make album-bake` writes both — so it is gitignored, cleaned, and reached
# through the same fmt stub, and `make album-layout-test` is its own gate.
ALBUM_LAYOUT_RS := $(ALBUM_CRATE_DIR)/src/layout.rs
ALBUM_LAYOUT_SPEC := $(ALBUM_CRATE_DIR)/layout_spec.toml
# 2b PR-(1)'s second rendering: the machine-readable layout report, written by the same
# bake from the same derivation as the prose audit (sorted `key=value`). Build output, so
# gitignored and cleaned with the modules; `make album-layout-test` holds it byte-identical
# across two emits and witnesses that comparison negatively.
ALBUM_LAYOUT_REPORT := $(ALBUM_CRATE_DIR)/layout_report.txt
ALBUM_LAYOUT_GATE_LOG := album-layout-test.log
# §5.5a's third generated module: the glyph atlas of the one face the selected variant declares.
# Same class as the two above — gitignored, cleaned, reached through the same fmt stub, written by
# `make album-bake` — and `make album-glyphs-test` is its gate.
#
# It is a SEPARATE emitter rather than another table inside `album_bake.py` (re-ruled at the start
# of PR-2, against §5.5a step 5's wording; the reasoning is recorded there). Two things make the
# split safe rather than a second source of truth, and both are machine-checked, not assumed:
#   - it *imports* the face's numbers from `album_bake` (`FaceMetrics`, `layout_for`), so there is
#     one parser of §5.0's `[face]` block and one rasteriser of the line box, not two; and
#   - the module it writes re-asserts the layout module's face id, raster, line box, tile rows and
#     glyph/atlas counts as Rust `const _: () = assert!` items — so any drift between the two
#   generators is a compile error, which is a claim no Python leg can make.
ALBUM_GLYPHS_RS := $(ALBUM_CRATE_DIR)/src/glyphs.rs
ALBUM_GLYPHS_GATE_LOG := album-glyphs-test.log
# §9.1's `make album-preview`: the surface as pictures, without a cart (2a PR-(3)). The prefix the
# 1x and 4x PNGs and their `.txt` grids are written under.
ALBUM_PREVIEW := album-preview
ALBUM_GATE_LOG := album-pack-check.log
ALBUM_SEAM_GATE_LOG := album-seam-test.log
ALBUM_GEOMETRY_GATE_LOG := album-geometry-test.log
# W3.2's ULI2-arm fixture and its host gates. `album_uli2.toml` is tracked input
# (the only tracked artifact of that album); its blobs and generated modules go to the
# same gitignored paths the flac fixture uses, because there is one crate and one ROM —
# so exactly one arm is baked at a time, and each gate bakes what it reads.
ALBUM_ULI2 := examples/album_player/album_uli2.toml
ALBUM_ULI2_BLOB := $(ALBUM_ASSETS_DIR)/album.uli
ALBUM_ULI2_GATE_LOG := album-uli2-pack-check.log
ALBUM_ULI2_SEAM_GATE_LOG := album-uli2-seam-test.log
ALBUM_REFUSAL_GATE_LOG := album-refusal-test.log
# The playback ROM (PR-3a step iii): the binary cargo writes, and the fixed image
# `agb-gbafix` makes of it. Both are build output — `*.gba` at the root is already
# cleaned by `clean`'s output pass.
ALBUM_ROM_BIN := $(ALBUM_CRATE_DIR)/target/$(TARGET)/release/album-play
ALBUM_ROM := album-player.gba
# **Which backend the product image is built for** (W3.4a) — one artifact, one rule, a flag. `flac` is
# the shipped arm and the default; `uli2` is the same source with the codec, the chain shape and the
# stream clock selected, which is the three-flag combination `src/backend/mod.rs` refuses to guess.
#
# The bake is the *other* half of the selection: one `album.toml` bakes to two different assets
# (16,384 Hz `GAFP` per track vs 32,768 Hz one `ULA2` stream), so `BACKEND` chooses the bake's
# `--backend` too — the ROM and its asset must never be two different backends, which is why this is
# one variable and not two. **ULI2 is the product backend since W3.5 (2026-12-07)**: the bare
# `make album-rom` and every ROM gate build `uli2`; `BACKEND=flac` builds the A/B arm from the same
# `album.toml`.
BACKEND ?= uli2
# **Recursively expanded on purpose** (`=`, not `:=`): a variable read in a recipe sees the value at
# use time, and the first version of this block used a parse-time `ifeq` and silently built the FLAC
# image under a "backend: uli2" banner. These are therefore functions of `$(BACKEND)` evaluated at use
# time, and the two arms are spelled once. A target that needs one arm whatever the command line says
# re-enters make with `BACKEND=<arm>` rather than setting it target-specifically, because a
# prerequisite list (`album-bake`'s tools) is expanded at parse time and cannot see that.
#
# `--no-default-features` on both arms on purpose: each image names its own codec, chain and clock
# flags plus the debug chrome, and nothing else.
# The feature list lives in its own variable because `$(if)` splits its arguments on **commas**: the
# first version inline-truncated this to `--no-default-features --features backend-uli2`, which links
# the ULI2 codec at the FLAC chain and is exactly what `src/backend/mod.rs` refuses — the compile
# error was the guard working, on a Makefile bug rather than a code one.
#
# **The clock is read from the album config, never restated here** (Q22, `SAMPLE-RATE.md` §1). A
# build's clock feature is `clock-<profile>`, and the profile is what `$(1)`'s `[out] clock`
# declares for codec `$(2)`, read through the bake's own parser with the bake's own checks. So
# `album.toml`'s per-codec table is the one place a clock is chosen, and changing it changes the ROM
# and its asset together. A config the bake refuses stops `make` with the reason.
album_clock = $(or $(shell python3 scripts/album_bake.py "$(1)" --backend $(2) --print-clock 2>/dev/null),$(error album_clock: $(1) declares no admissible clock for $(2); run `python3 scripts/album_bake.py $(1) --backend $(2) --print-clock` for the refusal))
album_uli2_features = --no-default-features --features backend-uli2,shape-uli2,clock-$(call album_clock,$(1),uli2),state-word
# The glyph step of a bake (RB-1.2(d)): the atlas for the layout variant **the config selects**,
# read back from the bake (`--print-variant`) rather than left to `album_glyphs.py`'s own default,
# which matches only a config that names no variant. `$(1)` is the config, `$(2)` the bake's
# backend flags, `$(3)` the glyph tool's mode (empty = emit). One recipe text, used by both bakes
# and by `album-pack-check`'s leg, so the leg witnesses the command the bakes run. It fails
# closed: a `--print-variant` refusal stops the step instead of handing the tool an empty name.
album_glyph_step = variant=$$(python3 scripts/album_bake.py "$(1)" $(2) --print-variant) \
	  && python3 scripts/album_glyphs.py --variant "$$variant" $(3)
ALBUM_ULI2_BACKEND_FEATURES = $(call album_uli2_features,$(ALBUM))
# The FLAC arm, named explicitly since the crate's default set became the ULI2 triple (W3.5): the
# codec, the stub (the host suites use it), its ARM Rice kernel and the debug chrome — the old default
# set less `deep-audit` — and the clock `album.toml` declares for `flac`. Targets add their own
# (`deep-audit`, `input-replay`, a script) with a second `--features`, which cargo accumulates.
ALBUM_FLAC_BACKEND_FEATURES = --no-default-features --features backend-flac,backend-stub,arm-kernel,state-word,clock-$(call album_clock,$(ALBUM),flac)
ALBUM_BACKEND_FEATURES = $(if $(filter uli2,$(BACKEND)),$(ALBUM_ULI2_BACKEND_FEATURES),$(ALBUM_FLAC_BACKEND_FEATURES))
ALBUM_BACKEND_ROM = $(if $(filter uli2,$(BACKEND)),$(ALBUM_ROM),album-player-flac.gba)
# How many SKIPPED proof lines the master produces in the gate script. This is the codec's
# **container shape**, not its clock: FLAC packs one blob per distinct source, so tracks 0 and 2 alias
# one blob and the second visit is "same packed blob"; ULI2 is one stream, so tracks 0 and 2 are
# separate windows of it (separate encodes, separate pins). The period and each skipped track's frame
# count are read from the run's own log (`album-test`), not restated here.
ALBUM_BACKEND_SKIPPED_FOLDS = $(if $(filter uli2,$(BACKEND)),2,1)
# The command-line value is validated at parse time (that one *is* known then), so a typo is an error
# rather than a silent fall-through to `flac`.
ifneq ($(filter $(BACKEND),flac uli2),$(BACKEND))
$(error BACKEND=$(BACKEND) is not a backend this tree builds: use flac or uli2)
endif
# W3.4b step 4: the ULI2 image's own producer frame, on the gate script and on the card script.
ALBUM_ULI2_REPLAY_ROM := album-uli2-replay.gba
ALBUM_ULI2_REPLAY_LOG := album-uli2-test.log
ALBUM_ULI2_CARD_ROM := album-uli2-card.gba
ALBUM_ULI2_CARD_LOG := album-uli2-card-test.log
# The producer-frame line the UI decoupling rests on, in percent of the run's own period. The period
# is read from the ROM's log (`input: steady pass … period <N>c`), so the limit follows the clock.
ALBUM_FRAME_LIMIT_PCT := 95
# The unaudited artifact: the same bin built without the `deep-audit` feature. It plays the album but
# does not verify decoded content, which is what takes the ~75 s of CPU out of a run a human sits in
# front of. `*.gba` in `clean-outputs` covers this name — checked, not assumed.
ALBUM_FAST_ROM := album-player-fast.gba
# The hardware differential pair (§13 AP-7a's Quick-Boot question): the same unaudited player built
# with the explicit page fill (default) and with `no-page-fill`, which leaves agb's reserved blank VRAM
# tile in the visible map. Flash both and read which one lights up; see `album-diff-rom`.
ALBUM_DIFF_FILL_ROM := album-player-fill.gba
ALBUM_DIFF_NOFILL_ROM := album-player-nofill.gba
ALBUM_ROM_RUN_LOG := album-rom-run.log
# AP-1's gate arm (PR-3b-iii-B): the same audited bin with `input-replay`'s compiled-in key script,
# because a headless run cannot press a key. Its own image and log, so `album-rom`'s stay untouched.
ALBUM_REPLAY_ROM := album-player-replay.gba
ALBUM_TEST_LOG := album-test.log
ALBUM_CARD_ROM := album-card.gba
ALBUM_CARD_LOG := album-card-test.log
ALBUM_VIZ_ROM := album-viz.gba
ALBUM_VIZ_ROM_LOG := album-viz-rom-test.log
ALBUM_PAINT_ROM := album-paint.gba
ALBUM_PAINT_LOG := album-paint-test.log
ALBUM_LIST_ROM := album-list.gba
ALBUM_LIST_LOG := album-list-test.log
# ALBUM-UI.md §9.3's fixture: the album of sub-second tracks, run on the shipped arm. Its own ROM
# and log names, so no other target's evidence moves.
ALBUM_SHORT := examples/album_player/album_short.toml
ALBUM_SHORT_ROM := album-short.gba
ALBUM_SHORT_LOG := album-short-test.log
# PV-13's gate (#238): the decode path's stack high-water, pinned on the short fixture —
# stack depth does not depend on album length, and the short fixture keeps the gate to a
# minute. `ALBUM_STACK_GUARANTEE_MIN` is the floor the verdict line's `guarantee=` term
# (deepest sampled SP above `__iwram_end`, minus the unsampled ASM kernel band) must hold;
# it is set from the measured high-water, with the hardware budget below it (the cart's
# sampled low-water sits ~360 B deeper than mGBA's — HARDWARE-CRASH.md §12).
ALBUM_STACK_ROM := album-stack-gate.gba
ALBUM_STACK_LOG := album-stack-gate.log
ALBUM_STACK_GUARANTEE_MIN := 1024
# The **build-time** floor for the stack budget (HARDWARE-CRASH.md §14 "The stack-budget gate"):
# `0x03007F00 − __iwram_end` must be at least this, checked on every `album-rom` build from the
# same `size -A` listing the memory gate reads — no emulator, no album-specific term, because the
# stack ceiling is call-graph-bounded and album-invariant (§14: content picks branches, it never
# deepens the descent; the bake writes no `.iwram`). The floor is the declared worst-case stack
# composite, rounded up to a 64 B multiple:
#   2,432  `main`'s frame (measured 2026-12-07, W3.4a)
# + 1,416  the decode descent D below the decode entry (§13/§14, `stack-probe`)
# +   200  IRQ amplification: agb's push + the vblank/feeder handler tails (§14 "IRQ half")
# +    68  the unsampled ASM-kernel band (`album-stack-gate`'s own term)
# +   360  the hardware budget + jitter (§12: the cart's sampled low-water sits ~360 B deeper)
# = 4,476 → 4,608.
# What this gate cannot see — and why the runtime gates stay: placed geometry, not frame sizes.
# A frame that grows inside an already-placed function may not move a section byte; that drift is
# `album-stack-gate`'s (`guarantee ≥ 1,024`, mGBA) and the hog fixture's (the worst composite,
# stated). The two are complementary: this refuses geometry drift before anything runs, on every
# album; those catch depth drift the map cannot.
ALBUM_STACK_BUDGET_MIN := 4608
ALBUM_ART_LOG := album-art-test.log
ALBUM_VIZ_LOG := album-viz-test.log

# --- the core and its overlay -------------------------------------------------
FLAC_CRATE_DIR_MANIFEST := $(abspath crates/flac-lite/Cargo.toml)
OVERLAY_CRATE_DIR := crates/flac-lite-gba
OVERLAY_CRATE_MANIFEST := $(abspath crates/flac-lite-gba/Cargo.toml)
# The overlay is a LIBRARY: no `agb`, so `overlay-check`/`overlay-test` have no
# link step to witness. examples/overlay-kernel-check is the ROM that supplies
# one, and it is the only place in the tree the assembled ARM kernel executes.
OVERLAY_ROM := overlay-kernel-check.gba
OVERLAY_ROM_DIR := examples/overlay-kernel-check
OVERLAY_ROM_MANIFEST := $(abspath examples/overlay-kernel-check/Cargo.toml)
OVERLAY_ROM_BIN := target/$(TARGET)/release/overlay-kernel-check

# --- the measurement instrument ----------------------------------------------
# examples/flac_spike is the `ctrl` arm of every performance record in this
# repository and the calibration anchor for the ledgers. Its feature-gated
# instrument arms (6a-3/6a-5/6a-5b/6a-7) and its 10,512 Hz rate flow are
# ARCHIVED: the sources stay for their records, their Make entrypoints are gone
# (flac-docs/history.md names the runs they produced).
SPIKE_CRATE_DIR := examples/flac_spike
SPIKE_CRATE_MANIFEST := $(abspath examples/flac_spike/Cargo.toml)
SPIKE_ROM := flac-spike.gba
SPIKE_CRATE_BIN := $(SPIKE_CRATE_DIR)/target/$(TARGET)/release/flac-spike

# The playback data path, lifted out of the instrument into a crate of its own
# (ALBUM-PLAYER.md §2.2). The instrument, the product ROM and the album probe
# all depend on it, so its host suite is where the conversion, the ring
# accounting, `truncate()` and the FNV folds are witnessed — once, for every
# consumer.
PLAYBACK_MANIFEST := $(abspath crates/gba-playback/Cargo.toml)

# --- other codec tracks (their own entry points; not FLAC) --------------------
ULI_CRATE_MANIFEST := $(abspath crates/uli-lite/Cargo.toml)
ULI_OVERLAY_MANIFEST := $(abspath crates/uli-lite-gba/Cargo.toml)
# The host-side encoder (crates/uli-enc/). Its own cargo workspace, and a host
# build either way — it never compiles for the GBA, and the GBA never depends on
# it. Its gate is a round-trip through `uli-lite`: the decoder, not the encoder,
# says whether the blob is real.
ULI_ENC_MANIFEST := $(abspath crates/uli-enc/Cargo.toml)
# The acceptance harness is told which binary to compare instead of globbing the target
# tree: with a second host triple built, the lexicographic first is not necessarily
# the one this recipe just built.
ULI_ENC_BIN ?= crates/uli-enc/target/$(HOST_TRIPLE)/release/uli-enc
# The ULI2 pin generator: the Rust decoder's own per-frame int8 FNV fold. It
# replaces the C-decoder-sourced scripts/uli_album_pin.py in the asset path.
ULI_PIN_BIN ?= crates/uli-lite/target/$(HOST_TRIPLE)/release/examples/gen_album_pin
# The album player's per-track content pins for a `uli2` bake: each track re-decoded by the
# reference decoder the way the app plays it, folded with `gba-playback`'s own functions.
ULI_FOLD_BIN ?= crates/uli-playback/target/$(HOST_TRIPLE)/release/examples/gen_track_folds
# The environment a `uli2` bake needs: the three host tools by absolute path (the bake refuses rather
# than guessing cargo's target directory) and the encoder's thread count:
# `ULI2_THREADS` from the environment if set (the name the album docs use), else `ULI_ALBUM_THREADS`.
ALBUM_ULI2_TOOL_ENV = ULI_ENC_BIN=$(abspath $(ULI_ENC_BIN)) ULI_PIN_BIN=$(abspath $(ULI_PIN_BIN)) \
	ULI_FOLD_BIN=$(abspath $(ULI_FOLD_BIN)) ULI2_THREADS=$(or $(ULI2_THREADS),$(ULI_ALBUM_THREADS))
# How many `uli-enc` tests must run for the gate to count as having run anything.
# Raise it when tests are added; the gate refuses to pass below it, so a suite that
# fails to compile, is renamed out of `tests/`, or is filtered away cannot quietly
# vanish from the run. A count, not a per-suite shape check: the binary target and
# the doc-tests legitimately report zero.
ULI_ENC_MIN_TESTS := 89
# The ULI2 measurement vehicle (examples/uli_bench/): prove the corpus pins on the
# measured image, then time full frames through both kernel sets. An mGBA
# measurement; no playback or hardware claim. ULI2's plan, not FLAC's.
ULI_BENCH_DIR := examples/uli_bench
ULI_BENCH_BIN := $(ULI_BENCH_DIR)/target/$(TARGET)/release/uli-bench
ULI_BENCH_ROM := uli-bench.gba
ULI_BENCH_LOG ?= uli-bench.log
OPUS_CRATE_DIR := examples/opus_spike
OPUS_CRATE_MANIFEST := $(abspath examples/opus_spike/Cargo.toml)
OPUS_ROM := opus-spike.gba
OPUS_PROBE_ROM := ctor-probe.gba
OPUS_CRATE_BIN := $(OPUS_CRATE_DIR)/target/$(TARGET)/release/opus-spike

# --- the TTS feasibility measurement vehicle (AUDIOBOOK-PLAYER.md §0) --------
# The scaffold for measuring whether a TTS engine can run in real time on GBA.
# No engine is integrated yet; this is the structure that one will plug into.
TTS_BENCH_DIR := examples/tts_bench
TTS_BENCH_MANIFEST := $(abspath examples/tts_bench/Cargo.toml)
TTS_BENCH_ROM := tts-bench.gba
TTS_BENCH_LOG ?= tts-bench.log
TTS_BENCH_BIN := $(TTS_BENCH_DIR)/target/$(TARGET)/release/tts-bench

# TTS_SAM_TEXT selects which fixture text to synthesize in the SAM backend.
# Default is "Hello" (the pinned audio test). Set to "smoke" for the smoke text.
TTS_SAM_TEXT ?= Hello

# --- the Album Player's Phase 0 probes (ALBUM-PLAYER.md §11, §13 AP-0) -------
# Three throwaway probe ROMs and one host gate, all from examples/album_probe/
# (its own workspace, same pattern). The shared modules are `#[path]` includes of
# flac_integration's geometry and flac_spike's playback/checksum — one
# implementation, two consumers — so nothing in crates/ or the other examples/
# moves for them. The ART1 blob and its pin are TRACKED because they are development
# instruments: this host gate reads those exact bytes, and scripts/album_probe_art.py
# is deterministic and in-tree. ALBUM-PLAYER.md §2.3 sorts assets that way —
# instruments are tracked, per-album and per-ROM artifacts are build output — so
# Phase 1's GAFP blobs, ALBM1 and src/assets.rs are generated and gitignored, the
# way `master-pack` already treats its own (§2.3, §9.0).
ALBUM_PROBE_DIR := examples/album_probe
ALBUM_PROBE_MANIFEST := $(abspath examples/album_probe/Cargo.toml)
ALBUM_PROBE_TARGET_DIR := $(ALBUM_PROBE_DIR)/target/$(TARGET)/release
ALBUM_PROBE_ART := $(ALBUM_PROBE_DIR)/assets/probe_art1.bin
ALBUM_PROBE_ART_PIN := $(ALBUM_PROBE_DIR)/src/art_pin.rs
ALBUM_PROBE_ART_TOOL := scripts/album_probe_art.py

# ===========================================================================
# format / build / baseline ROM
# ===========================================================================
#
# Builds auto-format (all workspaces) so experimental code lands rustfmt-clean;
# `check` is the strict non-writing gate. Builds never depend on tests, and tests
# never reformat — a CI `make test` must not mask drift that `make check` exists
# to fail on.

WORKSPACES := . crates/flac-lite crates/flac-lite-gba crates/gba-playback crates/gba-scene crates/gba-art crates/gba-viz \
              crates/gba-audio-hw \
              examples/flac_spike \
              examples/overlay-kernel-check examples/opus_spike \
              crates/uli-lite crates/uli-lite-gba examples/uli_bench \
              crates/uli-playback examples/uli_player \
              examples/album_probe

# examples/album_player is deliberately NOT in WORKSPACES: its `src/lib.rs`
# declares `pub mod assets;` from a GENERATED, gitignored `src/assets.rs` and
# (from 2a) `pub mod layout;` and (§5.5a) `pub mod glyphs;` from GENERATED modules, all of which
# only `make album-bake` writes, so it cannot be a plain `cargo fmt` / `cargo
# clean` target on a fresh clone — rustfmt resolves `mod` statically and aborts.
# Its fmt coverage comes from the `fmt_with_generated_stub.sh` call below (which
# writes a comment-only stub for each GENERATED=<file> it is given, formats, and
# removes them), and
# its caches are still covered by `clean-caches`, whose WORKSPACE_DIRS is derived
# from the manifests on disk rather than from this list.

# Every cargo workspace root in the tree, derived from the manifests on disk (see
# `clean`). Pruned so a warm `target/`'s vendored manifests are never mistaken for
# workspace roots of their own.
WORKSPACE_DIRS := $(sort $(patsubst %/,%,$(dir $(shell find . \
        \( -path ./target -o -path '*/target' -o -path ./.git \) -prune -o \
        -name Cargo.toml -print 2>/dev/null))))

# flac_integration is formatted through scripts/fmt_with_generated_stub.sh, NOT a
# bare `cargo fmt`: its src/lib.rs declares a feature-gated module from a GENERATED,
# gitignored file (`src/master_pin.rs`, written by `make master-pack`), and rustfmt
# resolves `#[path]` modules statically regardless of `cfg` — so a bare `cargo fmt`
# aborts on every tree where the master asset has never been packed, i.e. a fresh
# clone. The helper writes a parse-only stub when the pin is absent, formats, and
# removes it; a real pin is formatted in place and never removed. It takes the crate
# dir as an argument and never changes the cwd (its own header says why), and it
# exits with rustfmt's status, so `check` stays a real gate.

ifeq ($(HAS_RUSTFMT),1)
format:
	@for d in $(WORKSPACES); do (cd $$d && $(CARGO) fmt) || exit 1; done
	CARGO='$(CARGO)' sh scripts/fmt_with_generated_stub.sh $(FLAC_CRATE_DIR)
	CARGO='$(CARGO)' GENERATED='$(abspath $(ALBUM_ASSETS_RS)):$(abspath $(ALBUM_LAYOUT_RS)):$(abspath $(ALBUM_GLYPHS_RS))' sh scripts/fmt_with_generated_stub.sh $(ALBUM_CRATE_DIR)
else
format:
	@echo "format: skipping — no rustfmt for '$(TOOLCHAIN)' (build continues)."
	@echo "  enable with: rustup component add rustfmt --toolchain $(TOOLCHAIN)"
endif

build: format
	$(CARGO) build --release --target $(TARGET_SPEC)

# Link + fix the baseline ROM. Needs agb-gbafix on PATH (the image installs it;
# natively `cargo install agb-gbafix --version 0.25.0 --locked` — pinned because
# it rewrites the header every recorded ROM sha is computed over).
rom: build
	agb-gbafix target/$(TARGET)/release/gba-sound-player -o $(ROM)
	@echo "ROM built: $(ROM)"

# ===========================================================================
# FLAC — the product path
# ===========================================================================
#
# The happy path, end to end, is two commands:
#
#   make master-pack     INPUT=track.wav     # resample + encode + pack the asset
#   make master-play-rom INPUT=track.wav     # …and build a playable ROM from it
#
# Product geometry (all of it derived from these numbers — see FLAC.md):
# 16,384 Hz, 16-bit stereo, 2048-sample frames, 8-bit FIFO output, one 2^24 Hz
# timer as the sample clock. `gafp_pack.py` refuses anything else, and the ROM
# refuses an asset that declares a rate it does not play at (Q14).

# The decode/verify image: embeds the committed GAFP asset, parses its manifest,
# decodes every frame through the facade with the overlay's ARM kernel, checks
# the pinned PCM, then times a second pass. No sound — that is `product-play-rom`.
# It is also the real LINK witness for the core (what `overlay-check`, an rlib,
# structurally cannot be) and for the `scan` walk the facade is built on.
# `gafp-check` is a prerequisite: no product image is built over a blob that no
# longer matches its generator.
flac-rom: gafp-check format
	cd $(FLAC_CRATE_DIR) && $(CARGO) build --release --target $(TARGET_SPEC)
	agb-gbafix $(FLAC_CRATE_BIN) -o $(FLAC_ROM)
	@echo "FLAC ROM built: $(FLAC_ROM) (manifest facade + ArmRiceKernel; decode-only)"

# The playback image on the committed product asset. It drives
# asset → manifest → Decoder → convert → ring → sound DMA/FIFO at 16,384 Hz,
# counts its own underflows, gates its period audit and its played-form FIFO
# pins, and prints a verdict to the log AND the screen. The image is not gated by
# `make test`: build it, then run it by hand.
product-play-rom: gafp-check format
	cd $(FLAC_CRATE_DIR) && $(CARGO) build --release --target $(TARGET_SPEC) --bin product-play
	agb-gbafix $(PRODUCT_PLAY_BIN) -o $(PRODUCT_PLAY_ROM)
	@echo "product-play ROM built: $(PRODUCT_PLAY_ROM)"
	@echo "  run: timeout -k 5 120 $(GBA_TEST_RUNNER) $(PRODUCT_PLAY_ROM)   and read the [pp-rom] log"
	@echo "  a PASS ends in 'verdict PASSED — screen BLUE' and then loops forever: the"
	@echo "  timeout kills it, so exit 124 IS the passing result. Read the log, not the status."

# Encode an arbitrary source master into a playable GAFP asset at the product
# rate/depth. `--master` is the path for real music: libFLAC chooses
# CONSTANT/FIXED-1..4 from a real signal, so those shapes are accepted without a
# measured product row — LPC is still refused, and 16,384 Hz / 16-bit /
# 2048-sample frames are still enforced. `--emit-pin` writes the pins the ROM
# checks its own embedded blob against.
master-pack: toolchain-check
	@test -n "$(INPUT)" || { echo "usage: make master-pack INPUT=source.wav"; exit 1; }
	python3 scripts/gafp_pack.py --master --emit-pin "$(MASTER_PIN)" "$(INPUT)" "$(MASTER_ASSET)"
	@echo "master-pack done: $(MASTER_ASSET) + $(MASTER_PIN)"

# The same product-play binary built against that master asset. This is the image
# C2 was accepted on (flac-docs/history.md): real audio, 16,384 Hz, both units.
master-play-rom: master-pack format
	cd $(FLAC_CRATE_DIR) && $(CARGO) build --release --target $(TARGET_SPEC) --bin product-play --features master-asset
	agb-gbafix $(PRODUCT_PLAY_BIN) -o $(MASTER_PLAY_ROM)
	@echo "master-play ROM built: $(MASTER_PLAY_ROM)"
	@echo "  run: timeout -k 5 120 $(GBA_TEST_RUNNER) $(MASTER_PLAY_ROM)   (exit 124 = pass)"

# ===========================================================================
# FLAC — gates
# ===========================================================================
#
# Two crates, deliberately separate gates, so a decoder bug is never confused
# with an integration failure:
#
#   flac-test   flac-lite ALONE — the thumbv4t compile gate plus the host suites.
#               No agb, no ROM, no emulator.
#   test-rom    the root ROM's #[test_case] suite in headless mGBA.
#
# The core's non-default configurations each get their own gate because the
# default build does not compile what they cover (`required-features` on the
# suites makes that a checked fact, not a convention). `flac-gates` runs all of
# them plus the combination arms in one command; anything touching
# crates/flac-lite owes it.

# Gate 1 is `cargo check --target $(TARGET_SPEC) -Zbuild-std=core,alloc` run IN-TREE,
# where inheriting the root config is the whole point: it is the gate symphonia
# could never pass, because it keeps `std` out. Gate 2 is the host suite run from
# $(GATE_NEUTRAL_CWD) with --manifest-path, so the root's GBA `target` AND
# `build-std` are never inherited at all (an in-tree override is not durable:
# cargo merges config arrays across layers). Every host gate below takes this
# same shape; copy it, do not re-derive it.
flac-test: toolchain-check
	cd crates/flac-lite && \
	  $(CARGO) check --release --target $(TARGET_SPEC) -Zbuild-std=core,alloc
	@mkdir -p $(GATE_NEUTRAL_CWD)
	cd $(GATE_NEUTRAL_CWD) && \
	  $(CARGO) test --manifest-path $(FLAC_CRATE_DIR_MANIFEST) --target $(HOST_TRIPLE) --features instrument
	@echo "flac-test passed: flac-lite compiles for $(TARGET) and passes host tests"

# The audited i64 reference build (`--no-default-features`, i32-integrator off).
# `flac-test` runs the narrow default, so this is the companion half of the width
# differential: both configurations are pinned to the same external oracle
# (`flac -d` PCM), which is what makes the pair a differential rather than two
# greens earned by the same arithmetic.
flac-test-wide: toolchain-check
	cd crates/flac-lite && \
	  $(CARGO) check --release --target $(TARGET_SPEC) -Zbuild-std=core,alloc --no-default-features
	@mkdir -p $(GATE_NEUTRAL_CWD)
	cd $(GATE_NEUTRAL_CWD) && \
	  $(CARGO) test --manifest-path $(FLAC_CRATE_DIR_MANIFEST) --target $(HOST_TRIPLE) --no-default-features
	@echo "flac-test-wide passed: the i64 reference leg compiles for $(TARGET) and its suite is green"

# Frame CRC verification ON. Verification is OFF in the default build by design
# (release consumes the CRCs unchecked), so this gate is what keeps the OFF
# default honest about the ON arm.
flac-test-crc: toolchain-check
	cd crates/flac-lite && \
	  $(CARGO) check --release --target $(TARGET_SPEC) -Zbuild-std=core,alloc --features crc-check
	@mkdir -p $(GATE_NEUTRAL_CWD)
	cd $(GATE_NEUTRAL_CWD) && \
	  $(CARGO) test --manifest-path $(FLAC_CRATE_DIR_MANIFEST) --target $(HOST_TRIPLE) --features crc-check
	@echo "flac-test-crc passed: CRC verification compiles for $(TARGET) and its witness is green"

# The table-less frame walk ON — the code the product facade is built on, so this
# is the walk's thumbv4t compile plus its layout suite.
flac-test-scan: toolchain-check
	cd crates/flac-lite && \
	  $(CARGO) check --release --target $(TARGET_SPEC) -Zbuild-std=core,alloc --features scan
	@mkdir -p $(GATE_NEUTRAL_CWD)
	cd $(GATE_NEUTRAL_CWD) && \
	  $(CARGO) test --manifest-path $(FLAC_CRATE_DIR_MANIFEST) --target $(HOST_TRIPLE) --features scan,instrument
	@echo "flac-test-scan passed: the frame walk compiles for $(TARGET) and its witness suite is green"

# The portable hybrid Rice kernel ON: the second `RiceKernel` mechanism and the
# two-mechanism differential. It stays a feature (and not the default) because
# the on-target reading declined the flip: +42.6 c/sample against the incumbent.
flac-test-rice: toolchain-check
	cd crates/flac-lite && \
	  $(CARGO) check --release --target $(TARGET_SPEC) -Zbuild-std=core,alloc --features rice-hybrid
	@mkdir -p $(GATE_NEUTRAL_CWD)
	cd $(GATE_NEUTRAL_CWD) && \
	  $(CARGO) test --manifest-path $(FLAC_CRATE_DIR_MANIFEST) --target $(HOST_TRIPLE) --features rice-hybrid
	@echo "flac-test-rice passed: the portable hybrid kernel compiles for $(TARGET) and its differential is green"

# The portability witness: the core compiles for a SECOND bare-metal ARM target.
# A build fact with no performance claim attached — nothing in this tree measures
# a non-GBA target. `scan` and `rice-hybrid` are on deliberately: a feature-gated
# module no gate builds for a second target has an asserted, not measured,
# portability claim. `iwram-pin` stays off — no non-GBA target defines that section.
flac-portable-check: toolchain-check
	cd crates/flac-lite && \
	  $(CARGO) check --release --target $(SECOND_TARGET) -Zbuild-std=core,alloc --features scan,rice-hybrid
	@echo "flac-portable-check passed: flac-lite with the walk and the twin on compiles for $(SECOND_TARGET) (no perf claim)"

# The committed product blob's tripwire: rebuild it in memory and compare byte
# for byte. No encoder needed. Its reason for existing alongside the real packer:
# it reads the *spike's* own committed frames, so it is the only gate that says
# the asset the ROM plays is the asset the instrument measured.
gafp-check: toolchain-check
	python3 scripts/gen_gafp_blob.py --check
	@echo "gafp-check passed: the committed GAFP blob still matches its generator"

# The real packer's gate, three legs: (1) `gafp_pack.py` reproduces the committed
# product blob byte for byte; (2) `gen_gafp_fixtures.py --check` regenerates the
# fixture set AND re-runs the pack-time refusals (real LPC at the product
# profile, an off-target rate, 8-bit), which are C2's guard and therefore
# witnesses in their own right; (3) `gafp_asset_facts.rs` reads all of it back
# through `Manifest` / `scan::Frames` / `Decoder` against the `flac -d` pins.
# This is the only FLAC leg that runs libFLAC: it needs `flac` + `metaflac` on
# PATH, so a red here in an image without them is a missing tool, not a decoder
# regression — check that before bisecting.
gafp-pack-check: toolchain-check
	@command -v flac >/dev/null && command -v metaflac >/dev/null || \
	  { echo "gafp-pack-check needs flac and metaflac on PATH (the reference encoder, decoder and block lister)"; exit 1; }
	@d=$$(mktemp -d /tmp/gafp-pack.XXXXXX); \
	 python3 scripts/frame_vectors.py synth "$$d" >/dev/null && \
	 flac -1 -f -s -l 0 -b 2048 -m -o "$$d/l0_stereo.flac" "$$d/stereo.wav" && \
	 python3 scripts/gafp_pack.py "$$d/l0_stereo.flac" "$$d/l0.gfp" \
	   --expect examples/flac_integration/assets/spike_l0.gfp; \
	 rc=$$?; rm -rf "$$d"; exit $$rc
	python3 scripts/gen_gafp_fixtures.py --check
	@mkdir -p $(GATE_NEUTRAL_CWD)
	cd $(GATE_NEUTRAL_CWD) && \
	  $(CARGO) test --manifest-path $(FLAC_CRATE_DIR_MANIFEST) --target $(HOST_TRIPLE) --features scan,instrument --test gafp_asset_facts
	@echo "gafp-pack-check passed: the packer writes the committed blob byte for byte, the fixtures and their refusals still match their generator, and the crate reads it all back bit-exactly"

# One command for every `crates/flac-lite` configuration. It adds nothing the
# named gates do not witness; the two combination arms at the end are the only
# builds that were not otherwise runnable, and a *combination* is the only way to
# see a second instantiation. Counts move with the tree: they are recorded in
# flac-docs/measurements.md, and a green run's value is its exit status.
# Not parallel-safe by design — `make -j flac-gates` interleaves output.
flac-gates: flac-test flac-test-wide flac-test-crc flac-test-scan flac-test-rice flac-portable-check gafp-check gafp-pack-check
	cd crates/flac-lite && \
	  $(CARGO) check --release --target $(TARGET_SPEC) -Zbuild-std=core,alloc --features crc-check,scan
	@mkdir -p $(GATE_NEUTRAL_CWD)
	cd $(GATE_NEUTRAL_CWD) && \
	  $(CARGO) test --manifest-path $(FLAC_CRATE_DIR_MANIFEST) --target $(HOST_TRIPLE) --features crc-check,scan
	cd crates/flac-lite && \
	  $(CARGO) check --release --target $(TARGET_SPEC) -Zbuild-std=core,alloc --features crc-check,scan,rice-hybrid
	cd $(GATE_NEUTRAL_CWD) && \
	  $(CARGO) test --manifest-path $(FLAC_CRATE_DIR_MANIFEST) --target $(HOST_TRIPLE) --features crc-check,scan,rice-hybrid
	@echo "flac-gates passed: every flac-lite configuration is green (default, wide, crc, scan, rice, both, all three, the second target, and both gafp legs)"

# The product geometry's host model: it replays the shipped manifest's real frame
# lengths through the SAME `RingFeed` and the SAME `geometry` constants the ROM
# compiles (both `#[path]`-shared from src/lib.rs) against a credit-per-period
# clock. This is where flow control, the two tolerances and the ring sizing are
# *justified* rather than asserted — so the geometry's comments are not the only
# witness. It fails closed if the model file is missing: a geometry with no host
# model is a geometry nobody checked.
product-play-test:
	@test $$(find $(FLAC_CRATE_DIR)/tests -name 'product_play_witness.rs' | wc -l) -eq 1 \
	  || { echo "product-play-test: examples/flac_integration/tests/product_play_witness.rs is missing — the host model for this geometry has to exist before the geometry can be claimed"; exit 1; }
	@mkdir -p $(GATE_NEUTRAL_CWD)
	cd $(GATE_NEUTRAL_CWD) && \
	  $(CARGO) test --release --manifest-path $(FLAC_INTEGRATION_MANIFEST) --target $(HOST_TRIPLE) --test product_play_witness
	@echo "product-play-test passed: the product geometry's ring, flow control and sizing are modelled on the host against the shipped manifest"

# ===========================================================================
# FLAC — the GBA overlay and its ARM kernel (crates/flac-lite-gba)
# ===========================================================================
#
# The overlay holds the platform-bound `RiceKernel` realizations, each behind its
# own feature: a default build of it contains no kernel, no asm, no FFI and no
# `unsafe`. Like the core's configurations, a non-default configuration is
# witnessed by its OWN gate — which is also what keeps a green default honest
# about what the default does not contain.
#
# The crate has NO local .cargo/config.toml and must not get one: cargo
# CONCATENATES `target.<triple>.rustflags` across config layers, so a local
# re-declaration links `-Tgba.ld` twice (`region 'ewram' already defined`).

# Compile witnesses. An rlib has no link step, so neither of these claims a codegen
# charge or a link; the link witness is `overlay-kernel-rom` (and, for the product
# configuration, `flac-rom`).
overlay-check: toolchain-check
	cd $(OVERLAY_CRATE_DIR) && \
	  $(CARGO) check --release --target $(TARGET_SPEC) -Zbuild-std=core,alloc
	@echo "overlay-check passed: the overlay AND the core it depends on both type-check for $(TARGET)"

overlay-check-arm: toolchain-check
	cd $(OVERLAY_CRATE_DIR) && \
	  $(CARGO) check --release --target $(TARGET_SPEC) -Zbuild-std=core,alloc --features rice-arm
	@echo "overlay-check-arm passed: rice-arm type-checks for $(TARGET) — asm assembled, FFI and KernelAbi declared"

# Host witnesses. `overlay-test-arm` runs the boundary differential (q = 31, the
# w == 0 handoff, p = 0, both §9.2.7.3 guards, the end-of-stream shapes) — but on
# the host that differential runs a Rust MODEL of the asm. It witnesses the
# contract; the instruction stream is the ROM's and objdump's.
overlay-test: toolchain-check
	@mkdir -p $(GATE_NEUTRAL_CWD)
	cd $(GATE_NEUTRAL_CWD) && \
	  $(CARGO) test --manifest-path $(OVERLAY_CRATE_MANIFEST) --target $(HOST_TRIPLE)
	@echo "overlay-test passed: the overlay's DEFAULT configuration is green (no kernel, asm, FFI or unsafe exists in it)"

overlay-test-arm: toolchain-check
	cd $(OVERLAY_CRATE_DIR) && \
	  $(CARGO) check --release --target $(TARGET_SPEC) -Zbuild-std=core,alloc --features rice-arm
	@mkdir -p $(GATE_NEUTRAL_CWD)
	cd $(GATE_NEUTRAL_CWD) && \
	  $(CARGO) test --manifest-path $(OVERLAY_CRATE_MANIFEST) --target $(HOST_TRIPLE) --features rice-arm
	@echo "overlay-test-arm passed: the rice-arm contract witness is green (the asm itself runs only in the kernel-check ROM)"

# The ELF fact a correctness sweep cannot show: a Thumb build of the same
# algorithm computes the same answers, so ARM mode, the four-byte encodings and
# the `pop {…, lr}` + `bx lr` return are read out of the bytes. Host binutils is
# enough; no arm-none-eabi toolchain needed. Rules and provenance: the script.
overlay-objdump: toolchain-check
	sh scripts/check_arm_kernel_objdump.sh $(OVERLAY_ROM_DIR)/$(OVERLAY_ROM_BIN)
	@echo "overlay-objdump passed: arm_rice_partition is four-byte ARM code with a pop {…, lr} + bx lr return and no LDM-to-PC"

# The device witness: the only place the assembled kernel executes (this host has
# no ARM executor, so mGBA's ARM7TDMI is the oracle). Debug profile on purpose —
# overflow checks and the model's debug_assert domain guard are part of what is
# being witnessed. This is a correctness gate, not a timing one.
overlay-kernel-rom: format
	cd $(OVERLAY_ROM_DIR) && $(CARGO) build --release --target $(TARGET_SPEC)
	agb-gbafix $(OVERLAY_ROM_DIR)/$(OVERLAY_ROM_BIN) -o $(OVERLAY_ROM)
	sh scripts/check_arm_kernel_objdump.sh $(OVERLAY_ROM_DIR)/$(OVERLAY_ROM_BIN)
	@echo "Kernel-check ROM built: $(OVERLAY_ROM) (its own test asserts the tables' .iwram addresses at runtime)"

overlay-kernel-test: toolchain-check
	cd $(OVERLAY_ROM_DIR) && \
	  CARGO_TARGET_$(TARGET_ENV)_RUNNER=$(GBA_TEST_RUNNER) \
	  $(CARGO) test --target $(TARGET_SPEC)
	@echo "overlay-kernel-test passed: the assembled ARM kernel, the model and the core's incumbent agree on the committed corpus and the synthesized boundaries, on mGBA's ARM7TDMI"

# One command for the kernel the product links.
overlay-gates: overlay-check overlay-test overlay-check-arm overlay-test-arm overlay-kernel-rom overlay-kernel-test
	@echo "overlay-gates passed: both overlay configurations compile for $(TARGET), their host contracts are green, and the assembled kernel is witnessed on mGBA's ARM7TDMI"

# ===========================================================================
# FLAC — the measurement instrument (examples/flac_spike)
# ===========================================================================
#
# The host witness over the EXACT embedded clips, then the on-target decode proof
# and the cycle harness. Keep the default arm's bytes honest: cross-session cycle
# records are anchored on this image (flac-docs/measurements.md).

spike-test: toolchain-check
	@mkdir -p $(GATE_NEUTRAL_CWD)
	cd $(GATE_NEUTRAL_CWD) && \
	  $(CARGO) test --manifest-path $(SPIKE_CRATE_MANIFEST) --target $(HOST_TRIPLE)
	@echo "spike-test passed: spike clips decode bit-exactly on the host"

# The lifted playback data path (crates/gba-playback). Fails closed the way
# `album-probe-test` does: a cargo invocation that fails or a log with no
# `test result: ok.` line is reported as the suite not passing, and a green that
# collected (nearly) nothing is refused too — the count is read from the log only
# after the suite has passed. `--lib` on purpose: the whole suite lives in `src/`,
# so exactly one result line exists and the count cannot pick up a doc-test line.
playback-test: toolchain-check
	@mkdir -p $(GATE_NEUTRAL_CWD)
	@cd $(GATE_NEUTRAL_CWD) && \
	  $(CARGO) test --manifest-path $(PLAYBACK_MANIFEST) --target $(HOST_TRIPLE) --lib > $(abspath playback-test.log) 2>&1; \
	  status=$$?; \
	  cat $(abspath playback-test.log); \
	  [ $$status -eq 0 ] && grep -q '^test result: ok\.' $(abspath playback-test.log) \
	    || { echo "playback-test: the library suite did not pass — see playback-test.log"; exit 1; }; \
	  n=$$(sed -n 's/^test result: ok\. \([0-9][0-9]*\) passed.*/\1/p' $(abspath playback-test.log)); \
	  [ -n "$$n" ] && [ "$$n" -ge 25 ] || { echo "playback-test: collected '$$n' tests, needs >= 25 — a green that names nothing is not a green"; exit 1; }
	@echo "playback-test passed: FIFO conversion, ring accounting, truncate()'s ledger, both FNV folds, and §6's one-divide census"

spike-rom: format
	cd $(SPIKE_CRATE_DIR) && $(CARGO) build --release --target $(TARGET_SPEC)
	agb-gbafix $(SPIKE_CRATE_BIN) -o $(SPIKE_ROM)
	@echo "Spike ROM built: $(SPIKE_ROM)"
	@echo "  run: timeout -k 5 280 $(GBA_TEST_RUNNER) $(SPIKE_ROM) | grep -E 'stats:|budget:|verdict'"

# ===========================================================================
# Other codec tracks (see OPUS.md / ULI2.md — not the FLAC path)
# ===========================================================================

opus-rom: format
	cd $(OPUS_CRATE_DIR) && $(CARGO) build --release --target $(TARGET_SPEC)
	agb-gbafix $(OPUS_CRATE_DIR)/target/$(TARGET)/release/opus-spike -o $(OPUS_ROM)
	agb-gbafix $(OPUS_CRATE_DIR)/target/$(TARGET)/release/ctor-probe -o $(OPUS_PROBE_ROM)
	@echo "Opus spike ROM built: $(OPUS_ROM) (+ constructor probe $(OPUS_PROBE_ROM))"
	@echo "  the ctor-probe image is a deliberately-red compile/link witness; never run it in a test gate"

opus-test: toolchain-check
	@mkdir -p $(GATE_NEUTRAL_CWD)
	cd $(GATE_NEUTRAL_CWD) && \
	  $(CARGO) test --manifest-path $(OPUS_CRATE_MANIFEST) --target $(HOST_TRIPLE)
	@echo "opus-test passed: opus spike scaffold pins hold on the host"

# --- TTS feasibility measurement vehicle (AUDIOBOOK-PLAYER.md §0) ------------
# The scaffold for measuring TTS engine feasibility on ARM7TDMI. No engine is
# integrated yet; these targets build/run the stub structure that a future engine
# will plug into.

# TTS_BACKEND selects which engine to build. Default is "stub" (no real engine).
# Future: TTS_BACKEND=glottis builds with --features backend-glottis, etc.
TTS_BACKEND ?= stub
# The feature set, assembled explicitly per case rather than composed. Composition kept getting the
# separator wrong: one draft produced `--features ,dsp-counters`, which silently dropped the backend and
# built a **stub** ROM that still printed "built" while measuring nothing; another space-separated, which
# cargo rejects outright. Explicit branches have no failure mode, and the log's own `backend=` line is
# what caught the first one.
# TTS_IWRAM=1 appends ,iwram-hot to the feature list (places glottis's hot DSP in IWRAM).
ifeq ($(TTS_IWRAM),1)
TTS_IWRAM_feat := ,iwram-hot
else
TTS_IWRAM_feat :=
endif
# TTS_PROBE=1 appends ,synth-probe — the F0 leg-1 diagnostic arm
# (TTS_PLAN.md): a phase-accounting ROM that measures with the audio chain
# unarmed. Reach it through `tts-probe`, not by hand — the feature replaces
# the streaming section's subject of measurement, and no gate or shipped
# artifact ever builds with it.
ifeq ($(TTS_PROBE),1)
TTS_PROBE_feat := ,synth-probe
else
TTS_PROBE_feat :=
endif
# TTS_PLACE selects the F0 leg-2 placement arm (TTS_PLAN.md, leg 2). The
# default is `iwram` by product ruling (2027-01-01, user): **TTS is mutually
# exclusive of the album audio codecs**, so the music+TTS coexistence image
# that the 2027-01-04 amendment held as the reason for EWRAM-first does not
# exist as a target — and on the codec-free link, where the product lives,
# the IWRAM arm's 6,176 B sits inside the gate-guaranteed ≥ 30 KiB stack
# budget (leg 2 measured 864.5 vs 869.5 synth c/sample; "F0 leg 2 as
# landed"). `ewram` keeps leg 2's main win (−20.7 of the −25.7) at zero stack
# cost — the arm a hypothetical coexistence build would select; `rom` is the
# pre-leg-2 tree. Anything else is refused: a typo that silently measures a
# different arm is the same trap as the `--features ,dsp-counters` draft
# above, and this knob exists only to tell the arms apart.
TTS_PLACE ?= iwram
ifeq ($(TTS_PLACE),)
TTS_PLACE_feat :=
else ifeq ($(TTS_PLACE),rom)
TTS_PLACE_feat :=
else ifeq ($(TTS_PLACE),ewram)
TTS_PLACE_feat := ,tts-place-ewram
else ifeq ($(TTS_PLACE),iwram)
TTS_PLACE_feat := ,tts-place-iwram
else
$(error TTS_PLACE must be rom, ewram or iwram — got '$(TTS_PLACE)')
endif
ifeq ($(TTS_BACKEND),stub)
TTS_FEATURES :=
else ifeq ($(TTS_DSP_COUNTERS),1)
# Ladder step 6: the vendored engine's measurement-only cycle counters. Adds a sentence-length sweep
# and a per-sample/per-frame cost split to the log. Changes no audio — the pinned hash holds either way.
TTS_FEATURES := --features backend-$(TTS_BACKEND),dsp-counters$(TTS_IWRAM_feat)$(TTS_PROBE_feat)$(TTS_PLACE_feat)
else
TTS_FEATURES := --features backend-$(TTS_BACKEND)$(TTS_IWRAM_feat)$(TTS_PROBE_feat)$(TTS_PLACE_feat)
endif
# The host witness takes the same arm selection as the ROM build, but spelled
# with --no-default-features so exactly one backend is on (the crate's #303
# guard refuses none and main.rs refuses two engines together).
TTS_TEST_FEATURES := $(if $(filter stub,$(TTS_BACKEND)),,--no-default-features --features backend-$(TTS_BACKEND))

# --- R0.4: the FIFO fold witness (TTS_PLAN.md → "R0.4") ----------------------
# The sync ROM folds the FIFO bytes it accepts and pushes and refuses `PASS`
# unless that fold equals the host-computed witness for the same fixture at the
# same baked voice. The witness runs on the host (never linked into any ROM:
# `required-features` + a host-only module), and its output is injected into
# the ROM build as TTS_EXPECT_FIFO_FOLD. This is the mechanized answer to the
# R0 finding — three days of broken audio with every log saying PASS: the
# `+128` conversion (c52f6ba) and the ≤4,096-sample truncation (810a8a2) both
# change the pushed bytes and therefore this fold.
#
# What the witness synthesizes must be exactly what the ROM will play: the
# corpus feature selects the baked corpus, else the scalar TTS_SAM_TEXT. The
# witness only exists for builds that actually run the sync arm — a streaming
# build compiles that section out, and a stub/glottis build has no SAM loop to
# witness — hence the explicit sync-arm test. `findstring`, not `filter`:
# make splits function arguments at the first top-level comma, so a
# comma-containing filter pattern (`%backend-sam,%`) silently mis-parses — and
# the feature list for a corpus build IS comma-joined. `backend-sam-streaming`
# matches `backend-sam` as a substring, so the inner streaming test excludes it.
TTS_HAS_SYNC := $(if $(findstring backend-sam,$(TTS_FEATURES)),$(if $(findstring streaming,$(TTS_FEATURES)),,yes),)
# F4 — the streaming canon's witness arm (TTS_PLAN.md). The streaming ROM folds
# the bytes its ring accepted (both push sites) and compares against the host
# streaming fold — `tts-fifo-witness --stream` driving the real
# GenericTtsBackend byte path — injected as TTS_EXPECT_STREAM_FOLD. This is
# criterion 6's identity for the concurrent regime, folded into the ROM's own
# verdict (the sync fold above cannot cover it: different canon — per-word
# padding vs one continuous stream — and the streaming section is the artifact
# under test). The `synth-probe` arm is excluded: its streaming section is
# compiled out (the probe replaces it), so there is no fold site to inject into
# and no consumer to pace.
ifeq ($(TTS_PROBE),1)
TTS_HAS_STREAM :=
else
TTS_HAS_STREAM := $(if $(findstring backend-sam-streaming,$(TTS_FEATURES)),yes,)
endif
ifneq (,$(findstring tts-corpus-text,$(TTS_BACKEND)))
TTS_WITNESS_ARGS := --corpus
else
TTS_WITNESS_ARGS := '$(TTS_SAM_TEXT)'
endif

TTS_CORPUS_RS := $(TTS_BENCH_DIR)/src/corpus.rs
# The step-5 sweep corpus, generated the same way by scripts/tts_sweep_bake.py. Both are build
# artifacts of tracked inputs; both are gitignored; and both have to be named in `check`'s GENERATED
# list, because rustfmt resolves a `#[path]` module statically regardless of `cfg` and aborts the whole
# workspace's fmt gate if either file is absent.
TTS_SWEEP_RS := $(TTS_BENCH_DIR)/src/sweep.rs

# The corpus module is generated (ladder step 4): scripts/tts_corpus_bake.py writes
# src/corpus.rs from the tracked assets/moby-dick-stub.txt, and both TTS targets bake
# it first so a stale or missing module is never compiled. `--check` is the tripwire:
# it re-bakes in memory and refuses if the tracked text and the generated module
# disagree, which is what makes "the ROM verified the pin" mean something.
tts-corpus:
	@python3 scripts/tts_corpus_bake.py --check 2>/dev/null || python3 scripts/tts_corpus_bake.py

# The step-5 sweep corpus, baked the same way: random word sets that must be identical on host and
# target. Only needed for a `dsp-counters` build, so it hangs off that feature rather than every TTS
# target — a plain run should not pay for a module it does not link.
tts-sweep:
	@python3 scripts/tts_sweep_bake.py --check 2>/dev/null || python3 scripts/tts_sweep_bake.py

ifeq ($(TTS_DSP_COUNTERS),1)
tts-bench-rom: format tts-corpus tts-sweep
else
tts-bench-rom: format tts-corpus
endif
ifeq ($(TTS_HAS_SYNC),yes)
	@mkdir -p $(GATE_NEUTRAL_CWD)
	fold=$$(cd $(GATE_NEUTRAL_CWD) && $(CARGO) run --quiet --manifest-path $(TTS_BENCH_MANIFEST) --target $(HOST_TRIPLE) --release --bin tts-fifo-witness --features fifo-witness $(TTS_FEATURES) -- $(TTS_WITNESS_ARGS) 2>/dev/null | tail -1); \
	test -n "$$fold" || { echo "tts-bench-rom: the FIFO fold witness produced nothing (fixture synthesizable?)"; exit 1; }; \
	echo "  R0.4 FIFO fold witness: $$fold"; \
	cd $(TTS_BENCH_DIR) && TTS_SAM_TEXT='$(TTS_SAM_TEXT)' TTS_EXPECT_FIFO_FOLD="$$fold" $(CARGO) build --release --target $(TARGET_SPEC) $(TTS_FEATURES)
else ifeq ($(TTS_HAS_STREAM),yes)
	@mkdir -p $(GATE_NEUTRAL_CWD)
	fold=$$(cd $(GATE_NEUTRAL_CWD) && $(CARGO) run --quiet --manifest-path $(TTS_BENCH_MANIFEST) --target $(HOST_TRIPLE) --release --bin tts-fifo-witness --features fifo-witness $(TTS_FEATURES) -- --stream $(TTS_WITNESS_ARGS) 2>/dev/null | tail -1); \
	test -n "$$fold" || { echo "tts-bench-rom: the F4 streaming fold witness produced nothing (fixture synthesizable?)"; exit 1; }; \
	echo "  F4 streaming fold witness: $$fold"; \
	cd $(TTS_BENCH_DIR) && TTS_SAM_TEXT='$(TTS_SAM_TEXT)' TTS_EXPECT_STREAM_FOLD="$$fold" $(CARGO) build --release --target $(TARGET_SPEC) $(TTS_FEATURES)
else
	cd $(TTS_BENCH_DIR) && TTS_SAM_TEXT='$(TTS_SAM_TEXT)' $(CARGO) build --release --target $(TARGET_SPEC) $(TTS_FEATURES)
endif
	agb-gbafix $(TTS_BENCH_BIN) -o $(TTS_BENCH_ROM)
	@echo "TTS bench ROM built: $(TTS_BENCH_ROM) (backend: $(TTS_BACKEND), text: $(TTS_SAM_TEXT))"
	@echo "  run: timeout -k 5 300 $(GBA_TEST_RUNNER) $(TTS_BENCH_ROM) | tee $(TTS_BENCH_LOG)"
	@echo "  judge by the log's '[tts-bench] PASS' line, never by the exit status"

# Build separate ROMs for different fixture texts (SAM backend only).
# These allow testing both the "Hello" fixture and the smoke text without code changes.
# Note: These produce distinctly named output files (tts-bench-hello.gba, tts-bench-smoke.gba)
# alongside the default tts-bench.gba from `make tts-bench`. All can coexist.
tts-bench-hello-rom:
	@$(MAKE) tts-bench-rom TTS_BACKEND=sam TTS_SAM_TEXT=Hello TTS_BENCH_ROM=tts-bench-hello.gba TTS_BENCH_LOG=tts-bench-hello.log

tts-bench-smoke-rom:
	@$(MAKE) tts-bench-rom TTS_BACKEND=sam TTS_SAM_TEXT='Hello, world! This is a test.' TTS_BENCH_ROM=tts-bench-smoke.gba TTS_BENCH_LOG=tts-bench-smoke.log

# Corpus ROM: uses the baked Moby Dick excerpt (1,507 bytes, ~90-105 seconds of speech).
# This tests concurrent playback with realistic, longer prose rather than short fixtures.
tts-bench-corpus-rom:
	@$(MAKE) tts-bench-rom TTS_BACKEND=sam,tts-corpus-text TTS_BENCH_ROM=tts-bench-corpus.gba TTS_BENCH_LOG=tts-bench-corpus.log

# --- Listening Matrix --------------------------------------------------------
# The periodic ear check for the TTS threads: four ROMs, one audio variable
# each — two fixtures ("Hello", the smoke sentence) x two arms (sync, the
# concurrent streaming seam). R0's acceptance rule is that a green log never
# clears an audio path (three days of broken audio once passed green gates),
# so as the F-ladder lands (TTS_PLAN.md) these are the ROMs that get
# listened to. Build-only by design — the ear is the gate; `tts-bench`
# remains the headless ledger. Artifacts land untracked beside the Makefile,
# named arm-fixture; the sync pair carries its R0.4 fold pin in-build, so a
# content drift fails the ROM's own verdict, not just the ear.
#
# What to expect (state 2027-01-02, post-#395 and F4):
# - sam (sync): the listener-verified R0 baseline — every word whole, word
#   gaps, both channels identical. Anything else is a regression.
# - sam-streaming: drains to its end, dip-free — the `terms:` line all
#   [PASS] including the ruled underflows0 (F3b closed the dips: hello and
#   smoke read underflows=0; a dip is now a REGRESSION, not a regime), and
#   since F4 the streaming ROM carries its own content witness: the
#   `fold … MATCH` leg (host streaming canon, TTS_EXPECT_STREAM_FOLD) folds
#   into the verdict, so `FAIL … fold` names a content drift the ledger
#   cannot see. The pair PASSES headless; the ear has NOT yet accepted the
#   streaming audio — intelligibility is C3's verdict on the F6 witness, and
#   an intelligible-sounding log is not one. A mid-text dead ring or audio
#   that never finishes is the C2.5 #4 class coming back — a regression,
#   as it always was.
TTS_LISTEN_SMOKE := Hello, world! This is a test.
tts-listen-matrix:
	@$(MAKE) -s tts-bench-rom TTS_BACKEND=sam TTS_SAM_TEXT=Hello \
	  TTS_BENCH_ROM=tts-listen-sam-hello.gba
	@$(MAKE) -s tts-bench-rom TTS_BACKEND=sam-streaming TTS_SAM_TEXT=Hello \
	  TTS_BENCH_ROM=tts-listen-sam-streaming-hello.gba
	@$(MAKE) -s tts-bench-rom TTS_BACKEND=sam TTS_SAM_TEXT='$(TTS_LISTEN_SMOKE)' \
	  TTS_BENCH_ROM=tts-listen-sam-smoke.gba
	@$(MAKE) -s tts-bench-rom TTS_BACKEND=sam-streaming TTS_SAM_TEXT='$(TTS_LISTEN_SMOKE)' \
	  TTS_BENCH_ROM=tts-listen-sam-streaming-smoke.gba
	@echo "Listening Matrix: 4 ROMs at the repo root — sam / sam-streaming x Hello / smoke. Judge by ear; the log is the ledger, the ear is the verdict."

# Run a TTS ROM **to its verdict**: `mgba-test-runner` never exits by itself
# (a PASSing ROM emulates its final `loop { commit }` until killed), so a
# fixed `timeout` makes even a passing run pay its whole leash — the old
# 300 s here, and a first probe draft once paid 900 s of emulating nothing
# after the log was complete. Background the runner, poll the log, kill at
# the first `[tts-bench] PASS|FAIL` line: wall time = run time + one poll.
# $(3) is the DEAD-RUN backstop only — "no verdict line at all" is the
# failure, never "slow verdict"; the absence of a verdict fails by name.
# $(1) ROM, $(2) log, $(3) leash, $(4) target name.
define tts-run-verdict
	@rm -f $(2); \
	timeout -k 5 $(3) $(GBA_TEST_RUNNER) $(1) > $(2) 2>&1 & \
	runner=$$!; verdict=no; \
	while kill -0 $$runner 2>/dev/null; do \
	  if grep -qE '^\[tts-bench\] (PASS|FAIL)' $(2) 2>/dev/null; then verdict=yes; break; fi; \
	  sleep 0.25; \
	done; \
	kill $$runner 2>/dev/null; sleep 0.2; kill -9 $$runner 2>/dev/null; wait $$runner 2>/dev/null; \
	if [ "$$verdict" = yes ]; then \
	  grep -q '^\[tts-bench\] PASS' $(2) \
	    || { echo "$(4): FAIL verdict — see $(2)"; exit 1; }; \
	else \
	  echo "$(4): run ended with no verdict line — see $(2)"; exit 1; \
	fi; \
	echo "$(4) done: $(2) (runner stopped at the verdict)"
endef

tts-bench-hello: tts-bench-hello-rom
	$(call tts-run-verdict,tts-bench-hello.gba,tts-bench-hello.log,300,tts-bench-hello)

tts-bench-smoke: tts-bench-smoke-rom
	$(call tts-run-verdict,tts-bench-smoke.gba,tts-bench-smoke.log,300,tts-bench-smoke)

# The runner is stopped **at the verdict**, not by its timeout — the
# tts-probe reasoning applies verbatim (this repo's ROMs end in
# `loop { commit }`; the runner never exits by itself, so the old fixed
# `timeout 300` meant every PASSing tts-bench run paid five full minutes of
# emulating nothing). `TTS_BENCH_LEASH` is the dead-run backstop only.
TTS_BENCH_LEASH ?= 300
tts-bench: tts-bench-rom
	$(call tts-run-verdict,$(TTS_BENCH_ROM),$(TTS_BENCH_LOG),$(TTS_BENCH_LEASH),tts-bench)

# --- F0 leg 1: on-target synthesis phase probes (TTS_PLAN.md) -------------------
# The diagnostic ROM walks the production producer seam with a modelled
# consumer (`seam::feeder_period`) and the audio chain **unarmed** — the
# probe's counter is timer2/timer3, so the chain's timer0/1 collision that
# made C2c skip its concurrent measurement cannot happen here by
# construction. Splits cost into feed / synth / drain / conv / push /
# consumer, and decomposes synth into front end + calibrated per-sample
# constituents + the renderer core (CALIB / WALK / PHASES / STATS / RATES /
# DERIVED / BUDGET lines). The PASS line requires the phase windows to
# account for ≥ 90 % of the walk's own total — a probe that cannot explain
# its own sum FAILs by name rather than printing an unexplained figure.
# Diagnostic only: `synth-probe` never enters a gate or a shipped artifact,
# the same discipline as the album player's `stack-probe`.
#
# The runner is stopped **at the verdict**, not by its timeout: this repo's
# ROMs end in `loop { commit }` and `mgba-test-runner` never exits on its own
# (the tts-bench pattern "kills on timeout" means a PASSing run burns the
# full leash — 300 s there, and a first tts-probe draft paid 900 s of
# emulating nothing after the log was already complete). So the runner goes
# to the background, the recipe polls the log, and the first PASS/FAIL line
# kills it — wall time = walk time + one poll. `TTS_PROBE_LEASH` is the
# dead-run backstop only: "no verdict at all", never "slow verdict".
TTS_PROBE_LEASH ?= 240
# `TTS_PROBE_CORPUS=1` walks the baked corpus instead of the scalar fixture —
# the arm that amortizes the per-text front end over real words. The counter
# composite wraps at 2^32 ≈ 257 s of CPU: the corpus walk fits (~1.6e9
# cycles observed), a longer one would print `whole` wrapped, which is why
# the per-span figures, not `whole`, carry any wrap-prone arm.
ifeq ($(TTS_PROBE_CORPUS),1)
TTS_PROBE_BACKEND := sam-streaming,tts-corpus-text
else
TTS_PROBE_BACKEND := sam-streaming
endif
tts-probe-rom:
	@$(MAKE) tts-bench-rom TTS_BACKEND=$(TTS_PROBE_BACKEND) TTS_PROBE=1 \
	  TTS_BENCH_ROM=tts-probe$(if $(filter 1,$(TTS_PROBE_CORPUS)),-corpus).gba \
	  TTS_BENCH_LOG=tts-probe$(if $(filter 1,$(TTS_PROBE_CORPUS)),-corpus).log

tts-probe: tts-probe-rom
	@rm -f tts-probe$(if $(filter 1,$(TTS_PROBE_CORPUS)),-corpus).log; \
	timeout -k 5 $(TTS_PROBE_LEASH) $(GBA_TEST_RUNNER) tts-probe$(if $(filter 1,$(TTS_PROBE_CORPUS)),-corpus).gba > tts-probe$(if $(filter 1,$(TTS_PROBE_CORPUS)),-corpus).log 2>&1 & \
	runner=$$!; verdict=no; \
	while kill -0 $$runner 2>/dev/null; do \
	  if grep -qE '^\[tts-bench\] (PASS|FAIL)' tts-probe$(if $(filter 1,$(TTS_PROBE_CORPUS)),-corpus).log 2>/dev/null; then verdict=yes; break; fi; \
	  sleep 0.25; \
	done; \
	kill $$runner 2>/dev/null; sleep 0.2; kill -9 $$runner 2>/dev/null; wait $$runner 2>/dev/null; \
	grep -E '^\[tts-bench\] (synth-probe|PASS|FAIL)' tts-probe$(if $(filter 1,$(TTS_PROBE_CORPUS)),-corpus).log || true; \
	if [ "$$verdict" = yes ]; then \
	  grep -q '^\[tts-bench\] PASS' tts-probe$(if $(filter 1,$(TTS_PROBE_CORPUS)),-corpus).log \
	    || { echo "tts-probe: FAIL verdict — see tts-probe$(if $(filter 1,$(TTS_PROBE_CORPUS)),-corpus).log"; exit 1; }; \
	else \
	  echo "tts-probe: run ended with no verdict line — see tts-probe$(if $(filter 1,$(TTS_PROBE_CORPUS)),-corpus).log"; exit 1; \
	fi; \
	echo "tts-probe done: tts-probe$(if $(filter 1,$(TTS_PROBE_CORPUS)),-corpus).log (runner stopped at the verdict)"

# TTS_BACKEND selects the arm this target tests (stub by default, like
# tts-bench-rom): `make tts-test TTS_BACKEND=glottis` runs the host witness
# against the vendored engine. The neutral-cwd shape is not cosmetic: run from
# inside the repo, the root config's build-std leaks to the host target and a
# source-built core collides with std's prebuilt one (E0152) — the same hazard
# flac-test's comment names, and the reason every host gate here takes this shape.
tts-test: toolchain-check tts-corpus
	@mkdir -p $(GATE_NEUTRAL_CWD)
	cd $(GATE_NEUTRAL_CWD) && \
	  $(CARGO) test --manifest-path $(TTS_BENCH_MANIFEST) --target $(HOST_TRIPLE) $(TTS_TEST_FEATURES)
	@echo "tts-test passed: TTS bench scaffold pins hold on the host ($(TTS_BACKEND) arm)"

# The R0.4 FIFO fold witness as a per-push host gate (ci-fast; PR #373). This
# is the PR-level signal for the two sync-path regression classes R0 found —
# the `+128` FIFO conversion (c52f6ba) and the `speak_limited` ≤4,096-sample
# truncation (810a8a2) both change the folded byte stream the pins in
# tests/tts_fifo_fold_host.rs fix. Host-only: no emulator, no corpus bake
# beyond `tts-corpus` (the lib path-links corpus.rs unconditionally), suite
# measured 0.5 s cold-run on this host — three small crates dominate.
# Includes `--lib` since 2026-12-31, when the sam arm's three pre-existing
# reds were fixed-or-deleted (TTS_PLAN "R0 close") — the exclusion this
# target once carried is lifted, and the lib unit tests (the fifo_witness
# padding-rule legs among them) are per-push gates now.
# Widened 2027-01-01 with F0 leg 4 PR A: `tts_phoneme_pins_host` joins the
# per-push set. The reciter refactor's whole safety case is its phoneme pins;
# with only the fold suite on the push, a reciter drift still reddens but
# names an audio fold instead of the reciter — and the R0.4 vacuity lesson
# (a suite that runs nothing goes green) is why the pins belong on the gate
# that actually runs them, not on the stub-arm rollup.
tts-fold-test: tts-corpus
	@mkdir -p $(GATE_NEUTRAL_CWD)
	cd $(GATE_NEUTRAL_CWD) && \
	  $(CARGO) test --manifest-path $(TTS_BENCH_MANIFEST) --target $(HOST_TRIPLE) \
	    --no-default-features --features backend-sam --lib --test tts_fifo_fold_host --test tts_phoneme_pins_host --test tts_stream_fold_host
	@echo "tts-fold-test passed: R0.4 FIFO fold pins + F0 leg-4 phoneme pins + F4 streaming canon pins hold on the host"

# F0 leg 0 — price the slower-clock fallback (TTS_PLAN.md, 2026-12-31).
# Runs the retune-arithmetic unit tests, then builds the listener's artifact
# set per fixture: control (22,046 Hz, today's sound), naive (same bytes at a
# 16,384 Hz header — what a clock move sounds like unretuned), and retuned
# (re-rendered at the 1024/761 clock ratio: formant steps x1024/761, pulse
# period and speed x761/1024). The mechanical witnesses (stretch = clock ratio,
# retuned seconds within a named 12 % band — sized by the unvoiced-path
# mechanism, fails an un-retuned render's +34.6 %) print with the artifacts
# and fail
# the run when busted; they do NOT gate the verdict that matters — the
# fallback is accepted or rejected by the LISTENER, whose ruling lands in
# TTS_PLAN.md's leg 0 row before leg 1's probes are built. Artifacts are
# listening material, not pins: untracked under examples/tts_bench/target/
# (kept by `make clean`, dropped by `clean-deep`). Decimation is deliberately
# absent (TTS_PLAN.md leg 0: zero RTF gain, do not re-raise).
tts-fallback-preview: toolchain-check tts-corpus
	@mkdir -p $(GATE_NEUTRAL_CWD)
	cd $(GATE_NEUTRAL_CWD) && \
	  $(CARGO) test --manifest-path $(TTS_BENCH_MANIFEST) --target $(HOST_TRIPLE) \
	    --no-default-features --features clock-fallback-experiment --lib clock_fallback
	cd $(GATE_NEUTRAL_CWD) && \
	  $(CARGO) run --release --manifest-path $(TTS_BENCH_MANIFEST) --target $(HOST_TRIPLE) \
	    --no-default-features --features clock-fallback-experiment \
	    --bin tts-fallback-experiment -- --out $(abspath examples/tts_bench/target/fallback-preview)
	@echo "tts-fallback-preview: WAVs + mechanical witnesses written; the ear verdict goes to TTS_PLAN.md (leg 0)"

# --- F4-scout: the streaming-delivered preview (TTS_PLAN.md) --------------------
# Splits the streaming intelligibility question without an emulator and without
# a pin: `streamed.wav` is the byte stream the ROM plays *between* its dips
# (the same `pull_frame_fifo` drive the ROM drives — its F1 laws prove the
# seam delivers those bytes in order), `streamed-dips-N.wav` reconstructs the
# `drain:` line's underflow count as evenly spaced zero periods, and the gap
# report names the F5 lead-silence difference and the F4 tail drop against the
# batch canon. Listening material, never a pin — the `tts-fallback-preview`
# discipline; F4 lands the witnessed version with recorded pins.
#   make tts-delivered-preview [TTS_DELIVERED_TEXT='…'] [TTS_DELIVERED_CORPUS=1] \
#        [TTS_DELIVERED_DIPS=<underflow count from the ROM's drain: line>]
tts-delivered-preview: toolchain-check tts-corpus
	@mkdir -p $(GATE_NEUTRAL_CWD)
	cd $(GATE_NEUTRAL_CWD) && \
	  $(CARGO) test --manifest-path $(TTS_BENCH_MANIFEST) --target $(HOST_TRIPLE) \
	    --no-default-features --features delivered-preview --lib stream_preview
	cd $(GATE_NEUTRAL_CWD) && \
	  $(CARGO) run --release --manifest-path $(TTS_BENCH_MANIFEST) --target $(HOST_TRIPLE) \
	    --no-default-features --features delivered-preview \
	    --bin tts-delivered-preview -- --out $(abspath examples/tts_bench/target/delivered-preview) \
	    $(if $(TTS_DELIVERED_CORPUS),--corpus,'$(or $(TTS_DELIVERED_TEXT),Hello)') \
	    --dips $(or $(TTS_DELIVERED_DIPS),0)
	@echo "tts-delivered-preview: WAVs + gap report written; this is F4's scout, not its witness"

# Layer 1: Host-side synthesis verification (DESIGNS.md §12)
# Tests sam-lite produces correct audio before building a ROM
tts-test-host: toolchain-check
	@mkdir -p $(GATE_NEUTRAL_CWD)
	cd $(GATE_NEUTRAL_CWD) && \
	  $(CARGO) test --manifest-path $(TTS_BENCH_MANIFEST) --target $(HOST_TRIPLE) \
	    --features backend-sam --test tts_synthesis_host
	@echo "tts-test-host passed: synthesis verification complete"

# Layer 2: Streaming pipeline verification (DESIGNS.md §12)
# Tests producer/consumer loop without actual GBA hardware
#
# **Green since F3a (TTS_PLAN.md — this is the PR that turned them green).**
# The four seam-contract legs in `tests/tts_streaming_host.rs` drive the
# production seam (`src/seam.rs`); two of them —
# `starved_drains_faster_than_fill` (the `Starved → finished` latch) and
# `full_ring_dead_consumer_reports_loss_never_books_it` (the paced push
# dropped a batch and booked it) — landed deliberately red at F2 (2026-12-31)
# and F3a turned them green by changing the seam's semantics (starve ⇒
# zero-fill, re-arm, count; full ring ⇒ suspend/resume, never drop; loss
# reported by name, never booked). Keep falsification working in both
# directions: a contract leg that goes red now says *production drifted* —
# fix the seam, never the leg. This target is not a per-push CI leg
# (`ci-fast` runs `tts-fold-test` only); `make tts-test` rolls up the same
# file.
tts-test-streaming: toolchain-check
	@mkdir -p $(GATE_NEUTRAL_CWD)
	cd $(GATE_NEUTRAL_CWD) && \
	  $(CARGO) test --manifest-path $(TTS_BENCH_MANIFEST) --target $(HOST_TRIPLE) \
	    --features backend-sam --test tts_streaming_host
	@echo "tts-test-streaming passed: streaming pipeline verification complete"

uli-test: toolchain-check
	cd crates/uli-lite && \
	  $(CARGO) check --release --target $(TARGET_SPEC) -Zbuild-std=core,alloc
	@mkdir -p $(GATE_NEUTRAL_CWD)
	cd $(GATE_NEUTRAL_CWD) && \
	  $(CARGO) test --manifest-path $(ULI_CRATE_MANIFEST) --target $(HOST_TRIPLE)
	# The encoder's own suite, which S1's exit gate requires (PLAN-OF-RECORD.md).
	# It was added to `uli-check`'s fmt list and to nothing else, so the round-trip
	# — the one thing S1 exists to provide — ran only when someone remembered to.
	# Same neutral-cwd shape as every host-only workspace above: `crates/uli-enc`
	# is its own cargo workspace, but cargo discovers the root `.cargo/config.toml`
	# from the *cwd*, so building in place inherits the GBA target and `build-std`
	# and fails with ~150 errors that say nothing about the code.
	# Count the suites that actually reported a result, and refuse to pass below the
	# expected number. A `cargo test` whose test binaries fail to *build* can still
	# read as green through a pipe or a grep, which is how a broken S3 suite looked
	# fine twice: the difference between "nothing failed" and "something ran" has to
	# be asserted, not inferred from silence.
	@out=$$(cd $(GATE_NEUTRAL_CWD) && \
	  $(CARGO) test --manifest-path $(ULI_ENC_MANIFEST) --target $(HOST_TRIPLE) 2>&1); \
	status=$$?; \
	printf '%s\n' "$$out" | grep -E 'test result|^error' | sed 's/^/  /'; \
	if [ $$status -ne 0 ]; then echo "uli-enc test run failed (exit $$status)"; exit 1; fi; \
	suites=$$(printf '%s\n' "$$out" | grep -c 'test result: ok'); \
	failed=$$(printf '%s\n' "$$out" | grep -c 'test result: FAILED'); \
	if [ "$$failed" != 0 ]; then echo "uli-enc: $$failed suite(s) FAILED"; exit 1; fi; \
	total=$$(printf '%s\n' "$$out" | sed -n 's/.*test result: ok\. \([0-9]*\) passed.*/\1/p' | awk '{t+=$$1} END {print t+0}'); \
	total=$${total:-0}; \
	if [ "$$total" -lt $(ULI_ENC_MIN_TESTS) ]; then \
	  echo "uli-enc: $$total tests ran, expected >= $(ULI_ENC_MIN_TESTS)"; \
	  echo "  a suite that fails to compile reports nothing, and nothing is not green"; exit 1; fi; \
	echo "  uli-enc: $$suites suites, $$total tests, all passing"
	@echo "uli-test passed: uli-lite compiles for $(TARGET) and is bit-exact on the host corpus; uli-enc round-trips through it"

# Regenerate the reference's default tables blob — the byte-exactness witness the
# encoder's `to_blob` is pinned to. Off-tree by design: this is the only ULI2
# target that compiles anything from `gba-audio`, it is never a prerequisite of a
# gate, and E-R1's prohibition is on the dependency, not on the oracle (the same
# posture as `uli-album-asset`). Run it when the length model moves, read the diff,
# and let `uli-test` be the thing that decides whether the new bytes are right.
uli-default-tables:
	GBA_AUDIO=$(GBA_AUDIO) scripts/gen_uli_default_tables.sh

# The forward-MDCT golden: the reference's `mdct_frame` coefficients for the
# committed test album. Same posture as `uli-default-tables` — oracle off-tree,
# bytes in the tree, no gate builds C.
uli-mdct-fixture:
	GBA_AUDIO=$(GBA_AUDIO) python3 scripts/gen_uli_mdct_fixture.py
	@echo
# The band_rdo differential: 2400 frozen (coefficients, class, step) -> (magnitudes,
# bits, distortion) cases from the reference, so a dropped guard or a re-ordered
# comparison in the quantiser's inner loop shows up as a failing test instead of as a
# whisper in the bitstream. Same off-tree posture as the two goldens above.
uli-band-rdo-fixture:
	GBA_AUDIO=$(GBA_AUDIO) python3 scripts/gen_uli_band_rdo_fixture.py

# S8-5 item 1's fixture: the same 2,400 `band_rdo` cases from the same C, compiled with the
# oracle of record's flags (`-ffp-contract=off -march=armv8-a`). It is a *second* file on
# purpose — `band_rdo.txt` is a pin recording what the pre-S8-4b (fusing) oracle answered,
# and `tests/quant.rs` compares against this one bitwise. Never make the default target
# produce this file or this one produce the default's (inventory row 18).
uli-band-rdo-fixture-clean:
	GBA_AUDIO=$(GBA_AUDIO) python3 scripts/gen_uli_band_rdo_fixture.py --clean

# S8-1's frozen-plan probe: the reference's own `frame_code` and `band_rdo` driven at a
# held-still (g, ms, tables), so our coding can be compared at the level where a difference
# is a cause instead of a byte count. Self-checking before it is trusted: it must reproduce
# all 2400 frozen band_rdo cases byte for byte. Deliberately NOT on any gate's path — it
# compiles the off-tree reference's C, which E-R1 keeps out of `uli-test`; the posture is
# `uli-band-rdo-fixture`'s. Run it bare for the gate, or with --coef/--g/--ms/--tables for a
# measurement: PLAN-OF-RECORD.md -> S8-1, and the script's docstring for the formats.
uli-probe:
	@test -f $(GBA_AUDIO)/encoder/enc_core.c || \
	  { echo "uli-probe: no reference encoder source at $(GBA_AUDIO)/encoder (set GBA_AUDIO=)"; exit 1; }
	GBA_AUDIO=$(GBA_AUDIO) python3 scripts/uli_probe.py --self-check

# S8-5's frozen-plan differential: the same corpus, the same held-still (g, ms, tables), our
# frame coding against the reference's — P1 from both sides (`scripts/uli_frame_diff.py`,
# which pairs `uli_enc::frozen` with `scripts/uli_probe.py`). Deliberately NOT on any gate's
# path: it compiles the off-tree reference's C. The default corpus is the committed 4-frame
# coefficient golden, so it runs without an album; pass ULI_FRAME_DIFF_ARGS= for others.
# **It exits 0 since 2026-11-25 (S8-5 items 1-3)**: bits, stream, cycles, the nine counters and
# `D` all agree on 24 of 24 codings. It exited 2 with findings from S8-1 until then, and it
# will exit 2 again the moment a divergence opens — that is what it is for.
ULI_FRAME_DIFF_ARGS ?= --coef $(abspath crates/uli-enc/tests/fixtures/mdct_ref_coef.f32)
uli-frame-diff: toolchain-check
	@test -f $(GBA_AUDIO)/encoder/enc_core.c || \
	  { echo "uli-frame-diff: no reference encoder source at $(GBA_AUDIO)/encoder (set GBA_AUDIO=)"; exit 1; }
	@mkdir -p $(GATE_NEUTRAL_CWD)
	cd $(GATE_NEUTRAL_CWD) && \
	  $(CARGO) build --release --manifest-path $(ULI_ENC_MANIFEST) --target $(HOST_TRIPLE) --bins
	GBA_AUDIO=$(GBA_AUDIO) python3 scripts/uli_frame_diff.py \
	  --ours $(dir $(ULI_ENC_BIN))frame-dump $(ULI_FRAME_DIFF_ARGS)

# S8-2's P2: a patched local build of the reference with `--dump-plan`, which writes the
# per-frame plan the reference *chose* for both passes (the pass-1 plan is the trainer's
# input and is not in the blob), plus the per-class counts `tables_from_stats` consumed.
# The patch is generated into a temp dir at run time, so no C enters this tree; the gate
# is that the dumped shipped plan equals the plan recovered from that run's own blob.
# The default cell is S8-4's generated `fast` cell (no corpus); pass
# ULI_DUMP_PLAN_ARGS="--album A --tracks T --out B --budget N --cap P --threads N" for a
# measurement. Deliberately NOT on any gate's path: it builds the off-tree reference.
ULI_DUMP_PLAN_ARGS ?=
ULI_PLAN_DUMP ?= crates/uli-lite/target/$(HOST_TRIPLE)/release/examples/plan_dump
uli-dump-plan: toolchain-check
	@test -f $(GBA_AUDIO)/encoder/uli_enc.c || \
	  { echo "uli-dump-plan: no reference encoder source at $(GBA_AUDIO)/encoder (set GBA_AUDIO=)"; exit 1; }
	@mkdir -p $(GATE_NEUTRAL_CWD)
	cd $(GATE_NEUTRAL_CWD) && \
	  $(CARGO) build --release --manifest-path $(ULI_CRATE_MANIFEST) --target $(HOST_TRIPLE) --example plan_dump
	GBA_AUDIO=$(GBA_AUDIO) python3 scripts/uli_dump_plan.py \
	  --plan-dump $(abspath $(ULI_PLAN_DUMP)) $(ULI_DUMP_PLAN_ARGS)

# S8-6: the trainer, fed the reference's own pass-1 plan. P2's dump supplies the four
# train rounds' stats (which build the initial tables) and the retrain stats; `train-dump`
# rebuilds the initial tables, checks `train::build` on the dumped retrain stats, then codes
# the pass-1 plan every second frame through `train::collect_frames` and checks the final
# table region. Gate: the blob's 5,212-byte table region, `dq` included, byte for byte, and
# the integer stats counts exact. `--work-dir` keeps the cell/blob/dump for inspection.
# Deliberately NOT on any gate's path: it builds and runs the off-tree reference.
ULI_TRAIN_DUMP_BIN ?= crates/uli-enc/target/$(HOST_TRIPLE)/release/train-dump
ULI_TRAIN_DIFF_DIR ?= $(GATE_NEUTRAL_CWD)/uli-train-diff
uli-train-diff: toolchain-check
	@test -f $(GBA_AUDIO)/encoder/uli_enc.c || \
	  { echo "uli-train-diff: no reference encoder source at $(GBA_AUDIO)/encoder (set GBA_AUDIO=)"; exit 1; }
	@mkdir -p $(GATE_NEUTRAL_CWD)
	cd $(GATE_NEUTRAL_CWD) && \
	  $(CARGO) build --release --manifest-path $(ULI_ENC_MANIFEST) --target $(HOST_TRIPLE) --bins && \
	  $(CARGO) build --release --manifest-path $(ULI_CRATE_MANIFEST) --target $(HOST_TRIPLE) --example plan_dump
	rm -rf $(ULI_TRAIN_DIFF_DIR)
	GBA_AUDIO=$(GBA_AUDIO) python3 scripts/uli_dump_plan.py \
	  --work-dir $(ULI_TRAIN_DIFF_DIR) \
	  --plan-dump $(abspath $(ULI_PLAN_DUMP)) \
	  --train-dump $(abspath $(ULI_TRAIN_DUMP_BIN))

# S8-3's plan/table diff: between two blobs, *which* table field and *which* frame's step
# differ — the question S7 can only answer at region granularity. Needs no reference build
# (it reads the container), so it works on ours against the oracle's or ours against ours.
# Exit 2 = the blobs differ, 0 = identical, 1 = usage/parse error — uli_accept.py's
# convention, so `make uli-plan-diff A=... B=...` fails loudly on a difference.
# Usage: make uli-plan-diff A=ours.uli B=ref.uli [ENTRIES=8]
uli-plan-diff: toolchain-check
	@test -n "$(A)" -a -n "$(B)" || { echo "uli-plan-diff: pass A=<blob> B=<blob>"; exit 1; }
	@mkdir -p $(GATE_NEUTRAL_CWD)
	cd $(GATE_NEUTRAL_CWD) && \
	  $(CARGO) run --release --manifest-path $(ULI_CRATE_MANIFEST) --target $(HOST_TRIPLE) \
	    --example plan_diff -- $(abspath $(A)) $(abspath $(B)) --entries $(or $(ENTRIES),8)

# S3's acceptance harness: our --rd encoder against the reference's, same PCM, same
# budgets: bytes, fit, kbit/s, SNR, chosen g. Exits nonzero if any row overshoots.
# Deliberately NOT on any gate's path: it needs the off-tree reference binary, and
# E-R1 keeps that off `make uli-test`. Run it when the search changes and record the
# distillation in PLAN-OF-RECORD.md -> S3.
ULI_RD_ALBUM ?= $(ULI_BENCH_DIR)/assets/album.f32
ULI_RD_TRACKS ?= $(ULI_BENCH_DIR)/assets/tracks.tsv
ULI_RD_BUDGETS ?= 400000,120000,40000
# The S7 matrix's corpus. An env var of the same name is imported by make and so wins
# over the `?=`, and an explicit `make uli-accept ULI_ACCEPT_ASSETS=...` wins outright.
ULI_ACCEPT_ASSETS ?= $(ULI_BENCH_DIR)/assets
uli-rd-ab:
	@test -f $(ULI_RD_ALBUM) || { echo "uli-rd-ab: no album at $(ULI_RD_ALBUM) (set ULI_RD_ALBUM=)"; exit 1; }
	@test -x $(GBA_AUDIO)/build/uli_enc || \
	  { echo "uli-rd-ab: no reference encoder"; \
	    echo "  this target compares against the off-tree oracle and needs GBA_AUDIO set to"; \
	    echo "  a gba-audio checkout with its encoder built (make -C GBA_AUDIO/encoder);"; \
	    echo "  GBA_AUDIO is currently '$(or $(GBA_AUDIO),<unset>)'"; exit 1; }
	@mkdir -p $(GATE_NEUTRAL_CWD)
	cd $(GATE_NEUTRAL_CWD) && \
	  $(CARGO) build --release --manifest-path $(ULI_ENC_MANIFEST) --target $(HOST_TRIPLE) --bins
	GBA_AUDIO=$(GBA_AUDIO) python3 scripts/uli_rd_ab.py \
	  --album $(ULI_RD_ALBUM) --tracks $(ULI_RD_TRACKS) --budgets $(ULI_RD_BUDGETS)
	@echo "now: cd $(GATE_NEUTRAL_CWD) && $(CARGO) test --manifest-path $(ULI_ENC_MANIFEST) --target $(HOST_TRIPLE)"

# S7's acceptance matrix: our --rd encoder and the reference on identical PCM and the
# same flags, across four cells and one oracle-only `--dacw 1` row. Per cell: MATCH or
# DIFF, both blobs' SHA-256 and size, the two header cycle fields, the oracle's codec
# proxy, our mean and worst time-domain SNR, and the searched g range. A DIFF is
# localised to a container region, and a stream DIFF to its first disagreeing seek
# entry. Exits 2 on DIFF, 1 on a harness error.
#
# Deliberately NOT on any gate's path: it runs the off-tree reference binary, and E-R1
# keeps that dependency out of `make uli-test`. It is a host measurement run — take it
# when the search or the container changes, and record the verdict in
# PLAN-OF-RECORD.md -> S7. The corpus defaults to examples/uli_bench/assets; pass
# ULI_ACCEPT_ASSETS= when it lives elsewhere. `ULI_ACCEPT_ONLY=fast` runs one cell (the
# S8 progress signal) and needs no corpus at all. Populate the default corpus with
# `make uli-album-asset` (biomaster/off-default), `make uli-cross-asset` (cross60) or
# `make uli-adversarial-asset` (the fourth slot replaces cross60 when present); see
# ULI2.md -> "The measurement corpus".
ULI_ACCEPT_ONLY ?=
uli-accept:
	@test -x $(GBA_AUDIO)/build/uli_enc || \
	  { echo "uli-accept: no reference encoder"; \
	    echo "  this target compares against the off-tree oracle and needs GBA_AUDIO set to"; \
	    echo "  a gba-audio checkout with its encoder built (make -C GBA_AUDIO/encoder);"; \
	    echo "  GBA_AUDIO is currently '$(or $(GBA_AUDIO),<unset>)'"; exit 1; }
	@mkdir -p $(GATE_NEUTRAL_CWD)
	cd $(GATE_NEUTRAL_CWD) && \
	  $(CARGO) build --release --manifest-path $(ULI_ENC_MANIFEST) --target $(HOST_TRIPLE) --bins
	GBA_AUDIO=$(GBA_AUDIO) ULI_ACCEPT_ASSETS="$(ULI_ACCEPT_ASSETS)" \
	  python3 scripts/uli_accept.py --ours $(ULI_ENC_BIN) \
	    $(if $(ULI_ACCEPT_ONLY),--only $(ULI_ACCEPT_ONLY))

# S8's oracle-shape instrument (inventory row 15): the reference binary's identity, the
# flags its Makefile claims, and its fused-multiply map, function by function. Byte
# exactness is a claim about *this binary*, and the two recorded builds differ:
#
#   clean   (the oracle of record since 2026-11-25, S8-4b) — built with
#           `-ffp-contract=off -march=armv8-a`, sha256 1991ee6c…, **zero** fused sites.
#   native  (the pre-S8-4b binary) — `-O2 -march=native` with GCC's default
#           `-ffp-contract=fast`: 35 fused sites, 13 on the decision path (frame_code,
#           band_rdo, curves_compute, allocate), where our non-fusing Rust cannot match by
#           construction. Kept as a named profile so a tree that still has it can be told
#           what it is.
#
# Exits 2 when the binary is not the expected one, or when a `clean` build still fuses on
# the decision path. Deliberately NOT on any gate's path: it reads an off-tree binary.
ULI_ORACLE_EXPECT ?= clean
uli-oracle-check:
	@test -x $(GBA_AUDIO)/build/uli_enc || \
	  { echo "uli-oracle-check: no reference encoder"; \
	    echo "  this target compares against the off-tree oracle and needs GBA_AUDIO set to"; \
	    echo "  a gba-audio checkout with its encoder built (make -C GBA_AUDIO/encoder);"; \
	    echo "  GBA_AUDIO is currently '$(or $(GBA_AUDIO),<unset>)'"; exit 1; }
	GBA_AUDIO=$(GBA_AUDIO) python3 scripts/check_uli_oracle.py --expect $(ULI_ORACLE_EXPECT)

uli-check: toolchain-check
	cd crates/uli-lite && $(CARGO) fmt --check
	cd crates/uli-lite-gba && $(CARGO) fmt --check
	cd crates/uli-enc && $(CARGO) fmt --check
	cd $(ULI_BENCH_DIR) && $(CARGO) fmt --check

uli-bench-rom: format
	cd $(ULI_BENCH_DIR) && $(CARGO) build --release --target $(TARGET_SPEC)
	agb-gbafix $(ULI_BENCH_BIN) -o $(ULI_BENCH_ROM)
	@echo "ULI2 bench ROM built: $(ULI_BENCH_ROM)"

# Run it headlessly and keep the log. The ROM prints the runner's exit sentinel
# after its verdict, so this returns in seconds; the timeout is a leash for a hung
# image, not the normal path. The gate is the log's PASS/FAIL and the numbers in it,
# NOT the exit status (contrast the FLAC playback ROMs, which loop forever on a pass).
uli-bench: uli-bench-rom
	timeout -k 5 300 $(GBA_TEST_RUNNER) $(ULI_BENCH_ROM) 2>&1 | tee $(ULI_BENCH_LOG) || true
	@grep -q '^\[uli-bench\] PASS' $(ULI_BENCH_LOG) || { echo "uli-bench: harness/pin failure — see $(ULI_BENCH_LOG)"; exit 1; }
	@echo "uli-bench done: $(ULI_BENCH_LOG)"

# --- PR E: the album-length corpus (a witness, never a gate input) -----------
#
# RECORD.md "PR E" needs a corpus large enough to be a worst-case
# witness. It is the *tracked* reference master at the **product
# configuration** — 32,768 Hz, hop 512, `--cap 74`, budget scaled to the
# product's ~102 kbit/s — because density, not duration, is what the tail
# measures, and because the reference album's own 43-minute blob does not fit a
# 32 MiB cart beside this instrument (33,729,148 B against 33,554,432 B).
#
# Everything this target generates is build output (ALBUM-PLAYER.md §2.3's
# division): `examples/uli_bench/assets/` and `src/album_pin.rs` are gitignored,
# the tracked input is the WAV, and the pin is generated by the Rust decoder
# (`crates/uli-lite/examples/gen_album_pin.rs`). The source preparation is the
# in-repo `scripts/uli_prep.py` (copied from the sibling's `prep.py`, with the
# resampler in `scripts/uli_resample.py`); it needs ffmpeg and numpy/scipy, not
# the `gba-audio` checkout.
#
# The default master is `assets/sound/bioluminescent.wav` (96 kHz / 24-bit,
# 258.6 s). The 32,768 Hz / 8-bit WAV beside it is a listening derivative, **not**
# this target's input: `scripts/uli_prep.py` resamples the 96 kHz master to 32,768 Hz and
# writes `album.f32` + `tracks.tsv`, which `make uli-accept`'s `biomaster` and
# `off-default` cells encode. The bench/gate arms use the resulting
# `biomaster.uli` and its generated pin. `ULI_ALBUM_WAV` points the same recipe at
# another master. Full recipe and the other corpora: ULI2.md -> "The measurement
# corpus — how examples/uli_bench/assets is generated and used".
#
# `scripts/uli_prep.py` needs numpy and scipy (the local FFT resampler), which a
# bare system python often lacks (PEP 668). Point `ULI_ALBUM_PY` at a venv:
#   python3 -m venv /tmp/uli-venv && /tmp/uli-venv/bin/pip install numpy scipy soundfile
#   make uli-album-asset ULI_ALBUM_PY=/tmp/uli-venv/bin/python3
# Optional off-tree oracle. No build or asset target needs it; set it only for the
# byte-exactness/probe/fixture instruments.
GBA_AUDIO ?=
ULI_ALBUM_WAV ?= $(abspath assets/sound/bioluminescent.wav)
ULI_ALBUM_DIR := $(ULI_BENCH_DIR)/assets
ULI_ALBUM_BLOB := $(ULI_ALBUM_DIR)/biomaster.uli
ULI_ALBUM_PIN := $(ULI_BENCH_DIR)/src/album_pin.rs
ULI_ALBUM_BENCH_ROM := uli-album-bench.gba
ULI_ALBUM_BENCH_LOG ?= uli-album-bench.log
# The reference album's budget (33,292,288 B) over its 2,612.815 s is 12,742 B/s;
# scaled to this master's 258.61 s, so the stream lands at the product's rate.
ULI_ALBUM_BUDGET ?= 3294000
# Which corpus the bench/gate arms measure. `album-corpus` is PR E's master,
# `adversarial-corpus` is E3-a's synthetic density set, `cross-corpus` is E3-b's
# 12-track album. All three are generated, gitignored assets.
#
# W2 (`crates/uli-lite/PLAN-OF-RECORD.md` -> "The four
# threads") switched these asset targets from the off-tree oracle to
# `crates/uli-enc` and the Rust pin generator. The C tools remain only as the
# optional `make uli-accept` / `make uli-oracle-check` oracle; no asset target
# invokes them.
ULI_CORPUS_FEATURE ?= album-corpus
ULI_ALBUM_THREADS ?= 8
ULI_ALBUM_PY ?= python3

# Host builds used by the asset path. Both run from the neutral cwd for the
# same reason every host-only workspace does: the root `.cargo/config.toml`
# targets thumbv4t, and cargo merges config upward.
uli-enc-build:
	@mkdir -p $(GATE_NEUTRAL_CWD)
	cd $(GATE_NEUTRAL_CWD) && \
	  $(CARGO) build --release --manifest-path $(ULI_ENC_MANIFEST) --target $(HOST_TRIPLE) --bins

uli-pin-tool:
	@mkdir -p $(GATE_NEUTRAL_CWD)
	cd $(GATE_NEUTRAL_CWD) && \
	  $(CARGO) build --release --manifest-path $(ULI_CRATE_MANIFEST) --target $(HOST_TRIPLE) \
	    --example gen_album_pin
	cd $(GATE_NEUTRAL_CWD) && \
	  $(CARGO) build --release --manifest-path $(abspath crates/uli-playback/Cargo.toml) \
	    --target $(HOST_TRIPLE) --example gen_track_folds

uli-album-asset: uli-enc-build uli-pin-tool
	@test -f $(ULI_ALBUM_WAV) || { echo "uli-album-asset: missing $(ULI_ALBUM_WAV)"; exit 1; }
	mkdir -p $(ULI_ALBUM_DIR)
	$(ULI_ALBUM_PY) scripts/uli_prep.py $(ULI_ALBUM_WAV) --out $(ULI_ALBUM_DIR)
	$(ULI_ENC_BIN) --album $(ULI_ALBUM_DIR)/album.f32 \
	  --tracks $(ULI_ALBUM_DIR)/tracks.tsv --out $(ULI_ALBUM_BLOB) \
	  --rd --budget $(ULI_ALBUM_BUDGET) --cap 74 --threads $(ULI_ALBUM_THREADS)
	$(ULI_PIN_BIN) $(ULI_ALBUM_BLOB) $(ULI_ALBUM_PIN)
	@echo "uli-album-asset: $(ULI_ALBUM_BLOB) and $(ULI_ALBUM_PIN) (both gitignored)"

uli-album-bench-rom: format
	cd $(ULI_BENCH_DIR) && $(CARGO) build --release --target $(TARGET_SPEC) --features $(ULI_CORPUS_FEATURE)
	agb-gbafix $(ULI_BENCH_BIN) -o $(ULI_ALBUM_BENCH_ROM)
	@echo "ULI2 album-corpus bench ROM built: $(ULI_ALBUM_BENCH_ROM)"

# The tail witness: worst frame **with its index**, mean, min, sum, on the album
# corpus, decoded by the product build. Gate on PASS; the numbers are in the log.
uli-album-bench: uli-album-bench-rom
	timeout -k 5 600 $(GBA_TEST_RUNNER) $(ULI_ALBUM_BENCH_ROM) 2>&1 | tee $(ULI_ALBUM_BENCH_LOG) || true
	@grep -q '^\[uli-bench\] PASS' $(ULI_ALBUM_BENCH_LOG) \
	  || { echo "uli-album-bench: harness/pin failure — see $(ULI_ALBUM_BENCH_LOG)"; exit 1; }
	@grep -E '^\[uli-bench\] (corpus|decode frames|frame prod8 |prod8 pin )' $(ULI_ALBUM_BENCH_LOG) || true
	@echo "uli-album-bench done: $(ULI_ALBUM_BENCH_LOG)"

# PR E's second deliverable: the **gate total** — decode + convert + IRQ + DMA in
# one window, with the shipping `RingFeed` and the real sound timebase (timer0 =
# one sample, timer1 = one 512-sample feeder period, DMA1/2 on the FIFOs). The
# arm is `src/gate.rs`; `uli-album-bench` is the decode wall on the same corpus,
# so the pair separates "decode" from "decode + output stage" in one image.
#
# The default arm is the **player model**: it hashes nothing in the paced loop
# (a player does not), drains the ring before stopping, and therefore runs for
# exactly the album's length. `--features gate-hash` is the attribution arm that
# verifies in-loop instead: +~5,000 cycles/frame on the windows *and* 12 s of
# starvation, because in a paced pass untimed producer work is not free.
#
# The verdict gates on the pins and on the counter's integrity, **not** on
# underruns: a starved period is the finding this arm exists to produce.
ULI_GATE_ROM := uli-gate.gba
ULI_GATE_LOG ?= uli-gate.log
uli-gate-rom: format
	cd $(ULI_BENCH_DIR) && $(CARGO) build --release --target $(TARGET_SPEC) --features gate,$(ULI_CORPUS_FEATURE)
	agb-gbafix $(ULI_BENCH_BIN) -o $(ULI_GATE_ROM)
	@echo "ULI2 gate-total ROM built: $(ULI_GATE_ROM)"

# The same gate arm on the **129-frame fixture**: a ~30 s hardware run whose
# audio is the synthetic fixture (two-tone stereo, a silent gap, a noisy band,
# high-frequency clicks) rather than music. It is the cheapest witness that the
# whole chain — timer0/1, DMA1/2 on the FIFOs, the feeder IRQ, the ring — works on
# silicon, and the fixture is C-pinned on both outputs, so a blue screen is a real
# pass. Use it before flashing the 3.7 MB album build.
# The **audio-only** ROM: one paced playback pass over the album corpus and
# nothing else, so its runtime is the album's own length (~4.3 min) and the only
# outputs are sound and a screen colour. This is the image to flash for a manual
# listen; every number still comes from `uli-gate`.
ULI_PLAY_ROM := uli-play.gba
uli-play-rom: format
	cd $(ULI_BENCH_DIR) && $(CARGO) build --release --target $(TARGET_SPEC) --features play-only
	agb-gbafix $(ULI_BENCH_BIN) -o $(ULI_PLAY_ROM)
	@echo "ULI2 audio-only ROM built: $(ULI_PLAY_ROM)"
	@stat -c '  %s bytes' $(ULI_PLAY_ROM)

ULI_GATE_FIXTURE_ROM := uli-gate-fixture.gba
uli-gate-fixture-rom: format
	cd $(ULI_BENCH_DIR) && $(CARGO) build --release --target $(TARGET_SPEC) --features gate
	agb-gbafix $(ULI_BENCH_BIN) -o $(ULI_GATE_FIXTURE_ROM)
	@echo "ULI2 gate-total ROM (fixture corpus) built: $(ULI_GATE_FIXTURE_ROM)"

uli-gate-fixture: uli-gate-fixture-rom
	timeout -k 5 180 $(GBA_TEST_RUNNER) $(ULI_GATE_FIXTURE_ROM) 2>&1 | tee uli-gate-fixture.log || true
	@grep -q '^\[uli-bench\] PASS' uli-gate-fixture.log \
	  || { echo "uli-gate-fixture: harness/pin failure — see uli-gate-fixture.log"; exit 1; }
	@grep -E '^\[uli-bench\] (corpus|decode frames|frame prod8 |frame gate |gate feeder|gate pin)' uli-gate-fixture.log || true

uli-gate: uli-gate-rom
	timeout -k 5 900 $(GBA_TEST_RUNNER) $(ULI_GATE_ROM) 2>&1 | tee $(ULI_GATE_LOG) || true
	@grep -q '^\[uli-bench\] PASS' $(ULI_GATE_LOG) \
	  || { echo "uli-gate: harness/pin failure — see $(ULI_GATE_LOG)"; exit 1; }
	@grep -E '^\[uli-bench\] (corpus|decode frames|frame prod8 |frame gate |gate feeder|gate pin|calib)' $(ULI_GATE_LOG) || true
	@echo "uli-gate done: $(ULI_GATE_LOG)"

# --- PR D: the product player (ULI2.md Phase 2, RECORD.md "PR D") -----
#
# `examples/uli_player` is one paced decode-and-play loop over the
# `uli-playback` seam: the 32,768 Hz timer/DMA/FIFO chain, a live text UI read
# from the ULA2 track table, and the underrun/period ledger U5 is gated on.
# The headphone build ships stereo untouched; `--features speaker` decodes full
# stereo and folds to mono in the output stage (both are measured).
ULI_PLAYER_DIR := examples/uli_player
ULI_PLAYER_BIN := $(ULI_PLAYER_DIR)/target/$(TARGET)/release/uli-player
ULI_PLAYER_ROM := uli-player.gba
ULI_PLAYER_SPK_ROM := uli-player-speaker.gba
ULI_PLAYER_LOG ?= uli-player.log
ULI_PLAYER_SPK_LOG ?= uli-player-speaker.log

uli-player-rom: format
	cd $(ULI_PLAYER_DIR) && $(CARGO) build --release --target $(TARGET_SPEC)
	agb-gbafix $(ULI_PLAYER_BIN) -o $(ULI_PLAYER_ROM)
	@echo "ULI2 player ROM (headphone profile) built: $(ULI_PLAYER_ROM)"

uli-player-speaker-rom: format
	cd $(ULI_PLAYER_DIR) && $(CARGO) build --release --target $(TARGET_SPEC) --features speaker
	agb-gbafix $(ULI_PLAYER_BIN) -o $(ULI_PLAYER_SPK_ROM)
	@echo "ULI2 player ROM (speaker profile, folded) built: $(ULI_PLAYER_SPK_ROM)"

# A playback ROM loops forever once it passes, so the runner is leashed and the
# verdict is read from the log: PASS requires zero underruns, a clean period
# audit and a worst frame inside the period.
uli-player: uli-player-rom
	timeout -k 5 900 $(GBA_TEST_RUNNER) $(ULI_PLAYER_ROM) 2>&1 | tee $(ULI_PLAYER_LOG) || true
	@grep -q '^\[uli-player\] PASS' $(ULI_PLAYER_LOG) \
	  || { echo "uli-player: not a pass — see $(ULI_PLAYER_LOG)"; exit 1; }
	@grep -E '^\[uli-player\] (profile|played frames|feeder)' $(ULI_PLAYER_LOG) || true
	@echo "uli-player done: $(ULI_PLAYER_LOG)"

uli-player-speaker: uli-player-speaker-rom
	timeout -k 5 900 $(GBA_TEST_RUNNER) $(ULI_PLAYER_SPK_ROM) 2>&1 | tee $(ULI_PLAYER_SPK_LOG) || true
	@grep -q '^\[uli-player\] PASS' $(ULI_PLAYER_SPK_LOG) \
	  || { echo "uli-player-speaker: not a pass — see $(ULI_PLAYER_SPK_LOG)"; exit 1; }
	@grep -E '^\[uli-player\] (profile|played frames|feeder)' $(ULI_PLAYER_SPK_LOG) || true
	@echo "uli-player-speaker done: $(ULI_PLAYER_SPK_LOG)"

# The seam's own host suite (crates/uli-playback): frame-for-frame pins against
# the C reference, the two speaker folds, and the ring ledger's classification.
ULI_PLAYBACK_MANIFEST := $(abspath crates/uli-playback/Cargo.toml)
uli-playback-test: toolchain-check
	@mkdir -p $(GATE_NEUTRAL_CWD)
	@cd $(GATE_NEUTRAL_CWD) && \
	  $(CARGO) test --manifest-path $(ULI_PLAYBACK_MANIFEST) --target $(HOST_TRIPLE) \
	    > $(abspath uli-playback-test.log) 2>&1; \
	  status=$$?; cat $(abspath uli-playback-test.log); [ $$status -eq 0 ] \
	    || { echo "uli-playback-test: the seam suite did not pass — see uli-playback-test.log"; exit 1; }
	@echo "uli-playback-test passed: seam transparency, fold-down, ring ledger"

# --- PR E's E3: the two pre-hardware corpora, and PR D's witnesses -------------
#
# E3-a: the **adversarial density set** — synthetic content chosen to carry the
# quad-heavy class the real master does not produce. Offline, no network, ten
# seconds, and the pin is generated by the bit-exact Rust decoder like every other corpus's.
ULI_ADV_DIR := $(ULI_BENCH_DIR)/assets
ULI_ADV_BLOB := $(ULI_ADV_DIR)/adv.uli
ULI_ADV_PIN := $(ULI_BENCH_DIR)/src/album_pin_adv.rs
# 10 s at the product's 12,742 B/s.
ULI_ADV_BUDGET ?= 127500

uli-adversarial-asset: uli-enc-build uli-pin-tool
	mkdir -p $(ULI_ADV_DIR)
	$(ULI_ALBUM_PY) scripts/gen_adversarial_corpus.py $(ULI_ADV_DIR)/adv 10
	$(ULI_ENC_BIN) --album $(ULI_ADV_DIR)/adv/album.f32 \
	  --tracks $(ULI_ADV_DIR)/adv/tracks.tsv --out $(ULI_ADV_BLOB) \
	  --rd --budget $(ULI_ADV_BUDGET) --cap 74 --threads 4
	$(ULI_PIN_BIN) $(ULI_ADV_BLOB) $(ULI_ADV_PIN)
	@echo "uli-adversarial-asset: $(ULI_ADV_BLOB) and $(ULI_ADV_PIN) (both gitignored)"

# E3-b: the **12-track CC-licensed measurement album** — 43.5 minutes, 167,222
# frames, fetched from the Internet Archive with the recipe in
# `scripts/data/uli_cross_tracklist.json` (`scripts/uli_cross_album.py`). No blob
# is committed; the download cache lives outside the tree by default.
ULI_CROSS_DIR := $(ULI_BENCH_DIR)/assets/cross
ULI_CROSS_BLOB := $(ULI_CROSS_DIR)/cross.uli
ULI_CROSS_PIN := $(ULI_BENCH_DIR)/src/album_pin_cross.rs
# 32 MiB less the ~448 KB this instrument's image needs; the reference record
# used 33,292,288, which does not fit beside the instrument (174,716 B over).
ULI_CROSS_BUDGET ?= 33100000
ULI_CROSS_CACHE ?= /tmp/uli-cross-src

uli-cross-asset: uli-enc-build uli-pin-tool
	mkdir -p $(ULI_CROSS_DIR)
	$(ULI_ALBUM_PY) scripts/uli_cross_album.py scripts/data/uli_cross_tracklist.json \
	  $(ULI_CROSS_DIR) --cache $(ULI_CROSS_CACHE)
	$(ULI_ENC_BIN) --album $(ULI_CROSS_DIR)/album.f32 \
	  --tracks $(ULI_CROSS_DIR)/tracks.tsv --out $(ULI_CROSS_BLOB) \
	  --rd --budget $(ULI_CROSS_BUDGET) --cap 74 --threads $(ULI_ALBUM_THREADS)
	$(ULI_PIN_BIN) $(ULI_CROSS_BLOB) $(ULI_CROSS_PIN)
	@echo "uli-cross-asset: $(ULI_CROSS_BLOB) and $(ULI_CROSS_PIN) (both gitignored)"

# PR D's seek witness: every track's `seek_track` reproduces the continuous
# stream, including the `skip` of a track that does not start on a frame boundary.
ULI_TWO_BLOB := $(ULI_BENCH_DIR)/assets/biotwo.uli
uli-two-track-asset: uli-enc-build uli-pin-tool
	mkdir -p $(ULI_BENCH_DIR)/assets/two
	$(ULI_ALBUM_PY) scripts/uli_prep.py $(ULI_ALBUM_WAV) $(ULI_ALBUM_WAV) \
	  --out $(ULI_BENCH_DIR)/assets/two
	$(ULI_ENC_BIN) --album $(ULI_BENCH_DIR)/assets/two/album.f32 \
	  --tracks $(ULI_BENCH_DIR)/assets/two/tracks.tsv --out $(ULI_TWO_BLOB) \
	  --rd --budget 6588000 --cap 74 --threads $(ULI_ALBUM_THREADS)
	$(ULI_PIN_BIN) $(ULI_TWO_BLOB) $(ULI_BENCH_DIR)/src/album_pin_two.rs
	@echo "uli-two-track-asset: $(ULI_TWO_BLOB) (gitignored)"

uli-playback-track-pin:
	@test -f $(ULI_TWO_BLOB) || { echo "uli-playback-track-pin: run make uli-two-track-asset first"; exit 1; }
	@mkdir -p $(GATE_NEUTRAL_CWD)
	cd $(GATE_NEUTRAL_CWD) && \
	  $(CARGO) run --manifest-path $(ULI_PLAYBACK_MANIFEST) --target $(HOST_TRIPLE) \
	    --example track_seek_pin -- $(abspath $(ULI_TWO_BLOB))

# The **full-length album** build: E3-b's twelve tracks (43.5 min, 167,222 frames,
# 33,088,280 B) inside one ROM. This is the only image that tests the cartridge's
# real capacity rather than its stated one — 33.4 MB of a 32 MiB cart, ~160 KB of
# headroom — and it is meant to be run once on hardware, read off the final
# screen (frames, worst/mean, periods, underruns, tails).
uli-player-cross-rom: format
	cd $(ULI_PLAYER_DIR) && $(CARGO) build --release --target $(TARGET_SPEC) --features cross-corpus
	agb-gbafix $(ULI_PLAYER_BIN) -o uli-player-cross.gba
	@echo "ULI2 player ROM (full-length album) built: uli-player-cross.gba"
	@stat -c '  %s bytes of a 33554432-byte cart' uli-player-cross.gba

uli-player-cross: uli-player-cross-rom
	timeout -k 5 1200 $(GBA_TEST_RUNNER) uli-player-cross.gba > uli-player-cross.log 2>&1 || true
	@grep -q '^\[uli-player\] PASS' uli-player-cross.log \
	  || { echo "uli-player-cross: not a pass — see uli-player-cross.log"; exit 1; }
	@grep -E '^\[uli-player\] (profile|played frames|ui redraws|feeder)' uli-player-cross.log || true

# The player exercising a real track change: two tracks, and a deterministic skip
# partway through track 1 (the runner has no input script).
uli-player-two-track:
	cd $(ULI_PLAYER_DIR) && $(CARGO) build --release --target $(TARGET_SPEC) --features two-track,autoskip
	agb-gbafix $(ULI_PLAYER_BIN) -o uli-player-two-track.gba
	timeout -k 5 900 $(GBA_TEST_RUNNER) uli-player-two-track.gba > uli-player-two-track.log 2>&1 || true
	@grep -q '^\[uli-player\] PASS' uli-player-two-track.log \
	  || { echo "uli-player-two-track: not a pass — see uli-player-two-track.log"; exit 1; }
	@grep -E '^\[uli-player\] (played frames|ui redraws|feeder)' uli-player-two-track.log || true

# --- ULI2 by-difference attribution (RECORD.md, critical path Step 0) ---
#
# Each arm rebuilds the bench with exactly one part of the product frame changed —
# removed, or (the `*2` arms) called a second time — and dumps the per-frame window
# (`--features attrib-dump`), so the frame can be attributed by difference at a
# *given* frame index rather than only in the mean.
# The REMOVAL arms are TIMING-ONLY: the album pins fail by construction in every
# one of them, so this target does NOT gate on the log's PASS. Read the `frame
# prod8` line and the `pfc` rows, never the pin verdict. `attrib-dump` costs a
# constant +16 cycles per window in this image (control 274,214 vs the product
# 274,198) — deltas are unaffected; quote absolutes from the product arm.
#
# The `*2` arms are the exception and are strictly better: they call a stage a
# **second time** instead of removing it, so they are BIT-EXACT and their pins
# PASS. `pre2`, `post2` and `entropy2` are one call each; `fft2` is `pre`+`fft`,
# because a second `fft` needs its input restored (`fft` is in place). So read
# `fft = delta(fft2) - delta(pre2)`. These are the arms the kernel table is built
# from — the removal arms are contaminated by the downstream data change, measured
# at 1.61x for `pre` at the densest frame.
ULI_ATTRIB_ARMS := control synth pre pre2 fft fft2 post post2 ola ms entropy entropy2 synth-entropy

# --- Sub-frame entropy attribution (Step 0b) --------------------------------
#
# The entropy/dequant path owns 69% of the worst frame's distance to the C shape,
# so it is attributed one level down before its rewrite: `attrib-entropy-{reader,
# nolut,nodequant,nowrite}` remove one layer each (`attrib-count` adds the
# `huff_slow` hit counter). Same method and same caveats as `uli-attrib`: these
# are TIMING-ONLY images whose pins fail by construction, and `attrib-dump` costs
# a constant +16 cycles per window. Quote `frame prod8` / `pfc`, never the pins.
ULI_SUBFRAME_ARMS := s-base s-reader s-nolut s-nodequant s-nowrite s-count
uli-attrib-subframe: toolchain-check
	@for arm in $(ULI_SUBFRAME_ARMS); do \
	  case $$arm in \
	    s-base) feats="attrib-dump,attrib-synth,attrib-entropy" ;; \
	    s-reader) feats="attrib-dump,attrib-synth,attrib-entropy-reader" ;; \
	    s-count) feats="attrib-dump,attrib-synth,attrib-count" ;; \
	    *) feats="attrib-dump,attrib-synth,attrib-entropy-$${arm#s-}" ;; \
	  esac; \
	  echo "uli-attrib-subframe: $$arm ($$feats)"; \
	  ( cd $(ULI_BENCH_DIR) && $(CARGO) build --release --target $(TARGET_SPEC) --features "$$feats" ) || exit 1; \
	  agb-gbafix $(ULI_BENCH_BIN) -o uli-subframe-$$arm.gba || exit 1; \
	  timeout -k 5 300 $(GBA_TEST_RUNNER) uli-subframe-$$arm.gba > uli-subframe-$$arm.log 2>&1 || true; \
	  grep -E '^\[uli-bench\] frame prod8' uli-subframe-$$arm.log || exit 1; \
	  grep -E '^\[uli-bench\] (attrib|prod8 slow_hits)' uli-subframe-$$arm.log || true; \
	done
	@echo "uli-attrib-subframe done: uli-subframe-<arm>.log (timing-only arms; pins fail by design)"
uli-attrib: toolchain-check
	@for arm in $(ULI_ATTRIB_ARMS); do \
	  feats="attrib-dump"; \
	  case $$arm in \
	    control) : ;; \
	    synth-entropy) feats="attrib-dump,attrib-synth,attrib-entropy" ;; \
	    *) feats="attrib-dump,attrib-$$arm" ;; \
	  esac; \
	  echo "uli-attrib: $$arm ($$feats)"; \
	  ( cd $(ULI_BENCH_DIR) && $(CARGO) build --release --target $(TARGET_SPEC) --features "$$feats" ) || exit 1; \
	  agb-gbafix $(ULI_BENCH_BIN) -o uli-attrib-$$arm.gba || exit 1; \
	  timeout -k 5 300 $(GBA_TEST_RUNNER) uli-attrib-$$arm.gba > uli-attrib-$$arm.log 2>&1 || true; \
	  grep -E '^\[uli-bench\] frame prod8' uli-attrib-$$arm.log || exit 1; \
	done
	@echo "uli-attrib done: uli-attrib-<arm>.log (timing-only arms; pins fail by design)"

# --- The on-target asm KERNEL twin (a real gate, added with FFT v5) ----------
#
# The bench's `ovl twin ... fftasm=` line lives behind the bench's `asm-fft`
# feature, so `make uli-bench` — which builds without it — reported
# `fftasm=true` vacuously while the product decoder was in fact calling the asm
# kernel. The album pins were the only witness. This target builds the image
# that actually runs the twin, and gates on it.
#
# It fits because the twiddle-table placement arm (`tw-iwram-arm`, 2,016 B of
# `.iwram`) is off by default: with it on, this build measured 30,284 B of a
# 30,320 B region and had no room for the 828 B stack.
ULI_FFT_TWIN_LOG := uli-kernel-twin.log
uli-kernel-twin: toolchain-check
	cd $(ULI_BENCH_DIR) && $(CARGO) build --release --target $(TARGET_SPEC) --features asm-fft,asm-pre,asm-ola,asm-post,asm-ms
	agb-gbafix $(ULI_BENCH_BIN) -o uli-kernel-twin.gba
	timeout -k 5 300 $(GBA_TEST_RUNNER) uli-kernel-twin.gba > $(ULI_FFT_TWIN_LOG) 2>&1 || true
	@grep -E '^\[uli-bench\] asmfft5 ' $(ULI_FFT_TWIN_LOG) || { echo "uli-fft-twin: no asmfft5 arm in the log"; exit 1; }
	@grep -q 'ovl twin .* fftasm=true preasm=true olaasm=true msasm=true postasm=true \[PASS\]' $(ULI_FFT_TWIN_LOG) || { echo "uli-kernel-twin: an asm kernel twin failed — see $(ULI_FFT_TWIN_LOG)"; exit 1; }
	@echo "uli-kernel-twin passed: the asm FFTs (v1..v5), the asm pre-twiddle, the asm post-twiddle, the asm overlap-add and the asm M/S transform are bit-exact on the ARM7TDMI"

# The overlay's host twin: the ARM-mode, unchecked kernels must be bit-exact with
# uli-lite's portable reference. This is what licenses the bench's overlay arm to be
# called a realisation of the same arithmetic.
uli-overlay-test: toolchain-check
	@mkdir -p $(GATE_NEUTRAL_CWD)
	cd $(GATE_NEUTRAL_CWD) && \
	  $(CARGO) test --manifest-path $(ULI_OVERLAY_MANIFEST) --target $(HOST_TRIPLE)
	cd $(GATE_NEUTRAL_CWD) && \
	  $(CARGO) test --manifest-path $(ULI_OVERLAY_MANIFEST) --target $(HOST_TRIPLE) --features verify
	@echo "uli-overlay-test passed: overlay kernels and the full decoder are bit-exact with the portable reference, in both the product and the verify build"

# Per-frame operation counts from the portable decoder (host). The entropy
# attribution's instrument: symbol counts are a bitstream property, so they need
# no emulator build and no `verify` image. Pair the rows with a timed arm from
# `make uli-attrib`. Frames may be named: `make uli-frame-ops FRAMES="98 72"`.
ULI_FRAME_OPS_ALBUM ?= $(abspath crates/uli-lite/tests/fixtures/uli2_tiny.uli)
uli-frame-ops: toolchain-check
	@mkdir -p $(GATE_NEUTRAL_CWD)
	cd $(GATE_NEUTRAL_CWD) && \
	  $(CARGO) run --manifest-path $(ULI_CRATE_MANIFEST) --target $(HOST_TRIPLE) --example frame_ops -- \
	    $(ULI_FRAME_OPS_ALBUM) $(FRAMES)

# Regenerate the committed expected-vector file. This WRITES a fixture, so it is
# a maintenance command and never part of `make test`.
uli-fixture: toolchain-check
	@mkdir -p $(GATE_NEUTRAL_CWD)
	cd $(GATE_NEUTRAL_CWD) && \
	  $(CARGO) run --manifest-path $(ULI_CRATE_MANIFEST) --target $(HOST_TRIPLE) --example gen_expected -- \
	    $(abspath crates/uli-lite/tests/fixtures/uli2_tiny.uli) \
	    $(abspath crates/uli-lite/tests/fixtures/uli2_tiny_expected.txt)

# ===========================================================================
# Album Player — Phase 0 (AP-0): probes only, never gate inputs
# ===========================================================================
#
# The point of AP-0 is to replace ALBUM-PLAYER.md §10's target percentages with
# measurements, so the artifact is a log: three throwaway probe ROMs (UI, art,
# skip), one host gate, and the logs the ROM leg leaves behind. A probe is a
# witness, never a gate input (the ctor-probe rule): nothing here is wired into
# `flac-check` or `test`, and `album-check` (AP-0…AP-9) does not exist yet.

# Regenerate the tracked ART1 blob + pin, then audit the tool itself. Writes
# tracked files, so this is a maintenance command and never part of `make test`.
album-probe-art: toolchain-check
	python3 $(ALBUM_PROBE_ART_TOOL) --out $(ALBUM_PROBE_ART) --pin $(ALBUM_PROBE_ART_PIN)
	python3 $(ALBUM_PROBE_ART_TOOL) --self-test

# The AP-0 host gate: the ART1 round-trip and every refusal ART1.md names, §6's
# exactness with the one tagged bake-time divide, the session clock's invariants,
# and the ring's rules at both clocks. Three legs fail closed: a missing suite is
# refused; a cargo invocation that fails or a log with no `test result: ok.` line
# is reported as the suite not passing (whatever the log's tail says); and a green
# that collected (nearly) nothing is refused too — the count is read from the log
# only once the suite has passed, because a suite that names no test is not a green.
album-probe-test: toolchain-check
	@test $$(find $(ALBUM_PROBE_DIR)/tests -name 'album_probe_host.rs' | wc -l) -eq 1 \
	  || { echo "album-probe-test: $(ALBUM_PROBE_DIR)/tests/album_probe_host.rs is missing — the AP-0 host half has to exist before the probes can be believed"; exit 1; }
	@mkdir -p $(GATE_NEUTRAL_CWD)
	@cd $(GATE_NEUTRAL_CWD) && \
	  $(CARGO) test --release --manifest-path $(ALBUM_PROBE_MANIFEST) --target $(HOST_TRIPLE) --test album_probe_host > $(abspath album-probe-test.log) 2>&1; \
	  status=$$?; \
	  cat $(abspath album-probe-test.log); \
	  [ $$status -eq 0 ] && grep -q '^test result: ok\.' $(abspath album-probe-test.log) \
	    || { echo "album-probe-test: the host suite did not pass — see album-probe-test.log"; exit 1; }; \
	  n=$$(sed -n 's/^test result: ok\. \([0-9][0-9]*\) passed.*/\1/p' $(abspath album-probe-test.log)); \
	  [ -n "$$n" ] && [ "$$n" -gt 40 ] || { echo "album-probe-test: collected '$$n' tests, needs > 40 — a green that names nothing is not a green"; exit 1; }
	@tracked=$$(sha256sum $(ALBUM_PROBE_ART) | cut -d' ' -f1); \
	  tmp=$$(mktemp -d); \
	  python3 $(ALBUM_PROBE_ART_TOOL) --out $$tmp/probe_art1.bin --pin $$tmp/art_pin.rs >/dev/null \
	    || { rm -rf $$tmp; exit 1; }; \
	  regenerated=$$(sha256sum $$tmp/probe_art1.bin | cut -d' ' -f1); \
	  rm -rf $$tmp; \
	  [ "$$tracked" = "$$regenerated" ] || { echo "album-probe-test: the art tool is not deterministic — tracked $$tracked vs regenerated $$regenerated"; exit 1; }
	@echo "album-probe-test passed: ART1 round-trip + every refusal, §6 exactness, the session clock, both clocks' geometry, and a byte-identical regeneration"

# The five probe images. `cargo build` in the standalone workspace builds the
# library and every [[bin]] (ui-probe, art-probe, skip-probe, and 2b PR-(2)'s
# render-probe and present-probe), then each raw image
# is header-fixed for the cartridge — the uli-bench shape. Run one with
# `timeout -k 5 300 $(GBA_TEST_RUNNER) album-probe-<name>.gba` and read the
# `[album-probe]` lines. Each image prints its verdict, its `Tests finished
# successfully` sentinel, and then loops forever on the verdict colour: the runner
# returns as soon as it sees the sentinel, and a run that never printed one ends at
# the leash (124). So the log is the verdict — `make album-probe` greps it and does
# not trust an exit status — and the ROMs loop rather than return. Section sizes are
# printed because AP-0 has to record .text/.iwram/.bss for each probe, not estimate
# them.
album-probe-rom: format
	cd $(ALBUM_PROBE_DIR) && $(CARGO) build --release --target $(TARGET_SPEC) --features probe-roms
	agb-gbafix $(ALBUM_PROBE_TARGET_DIR)/ui-probe -o album-probe-ui.gba
	agb-gbafix $(ALBUM_PROBE_TARGET_DIR)/art-probe -o album-probe-art.gba
	agb-gbafix $(ALBUM_PROBE_TARGET_DIR)/skip-probe -o album-probe-skip.gba
	agb-gbafix $(ALBUM_PROBE_TARGET_DIR)/render-probe -o album-probe-render.gba
	agb-gbafix $(ALBUM_PROBE_TARGET_DIR)/present-probe -o album-probe-present.gba
	@ls -l album-probe-ui.gba album-probe-art.gba album-probe-skip.gba \
	       album-probe-render.gba album-probe-present.gba
	@$(call SIZE_CHECK,$(ALBUM_PROBE_TARGET_DIR)/ui-probe)
	@$(SIZE) -A $(ALBUM_PROBE_TARGET_DIR)/ui-probe $(ALBUM_PROBE_TARGET_DIR)/art-probe \
	          $(ALBUM_PROBE_TARGET_DIR)/skip-probe $(ALBUM_PROBE_TARGET_DIR)/render-probe \
	          $(ALBUM_PROBE_TARGET_DIR)/present-probe | grep -E '^(File|\.text|\.iwram|\.bss|\.rodata)'
	@echo "  run: timeout -k 5 300 $(GBA_TEST_RUNNER) album-probe-<ui|art|skip|render|present>.gba"
	@echo "  the verdict is the log's '[album-probe] PASS' line, never the exit status"

# Run all five headless and keep one log each. The gate is the log, not the exit
# status (the uli-bench model): the PASS line names the measurement, and the
# sentinel proves the run reached its end rather than a timeout. A log that ends
# at the leash is a FAIL even if it printed a stale PASS earlier. From 2b PR-(2)
# the render and presentation logs are also checked for their named legs: a PASS
# that dropped a leg still fails here.
album-probe: album-probe-rom
	@for probe in ui art skip render present; do \
	  timeout -k 5 300 $(GBA_TEST_RUNNER) album-probe-$$probe.gba > album-probe-$$probe.log 2>&1 || true; \
	  grep -q '^\[album-probe\] PASS' album-probe-$$probe.log \
	    || { echo "album-probe: album-probe-$$probe.gba printed no PASS verdict — see album-probe-$$probe.log"; exit 1; }; \
	  grep -q '^Tests finished successfully' album-probe-$$probe.log \
	    || { echo "album-probe: album-probe-$$probe.gba never reached the exit sentinel (a timeout, not a pass) — see album-probe-$$probe.log"; exit 1; }; \
	done
	@# 2b PR-(2): the render probe's legs are named, not just a PASS. A log that
	@# printed PASS and dropped a leg still fails here.
	@for line in 'render pool audio=disarmed' 'render l1_unchanged_run' 'render l2_region_600' \
	             'render l3_set_priority' 'render l3_landed' 'render hidden_scene'; do \
	  grep -q "\[album-probe\] $$line" album-probe-render.log \
	    || { echo "album-probe: the render log does not carry '$$line' — AP-3b's legs are not all in it"; exit 1; }; \
	done
	@d=$$(sed -n 's/^\[album-probe\] render pool audio=disarmed refs=[0-9]* distinct=\([0-9][0-9]*\).*/\1/p' album-probe-render.log); \
	  [ -n "$$d" ] && [ "$$d" -gt 0 ] && [ "$$d" -le 512 ] \
	    || { echo "album-probe: the pool leg read distinct='$$d', needs 1..512 — the stand-up did not allocate, or it overflowed the regular pool"; exit 1; }; \
	  grep -Eq '^\[album-probe\] render pool audio=disarmed refs=[0-9]+ distinct=[0-9]+ shared=[1-9][0-9]* max_refs=[2-9][0-9]* ' album-probe-render.log \
	    || { echo "album-probe: the pool leg shows no shared slot with two or more references — a total-only pass is the silent per-cell fallback"; exit 1; }; \
	  grep -q '^\[album-probe\] render hidden_scene .* resolves=yes' album-probe-render.log \
	    || { echo "album-probe: the hidden scene's map/tile data moved — the residency risk §5.1 names"; exit 1; }
	@# AP-3c: arm A committed at its declared cadence, B and C never committed,
	@# and the VBlank path actually presented. The comparison numbers are printed
	@# for the reader; these are the mechanical claims.
	@grep -Eq '^\[album-probe\] present arm=A .* commits=[1-9][0-9]*$$' album-probe-present.log \
	  || { echo "album-probe: arm A never committed — the control arm measured nothing"; exit 1; }
	@grep -Eq '^\[album-probe\] present arm=B .* commit_sum=0 due=[0-9]+ commits=0$$' album-probe-present.log \
	  || { echo "album-probe: arm B committed — the OBJ arm is not commit-free"; exit 1; }
	@grep -Eq '^\[album-probe\] present arm=C .* commit_sum=0 due=[0-9]+ commits=0$$' album-probe-present.log \
	  || { echo "album-probe: arm C committed — the 60 Hz arm is not commit-free"; exit 1; }
	@grep -Eq '^\[album-probe\] present vblank arm=B frames=[1-9][0-9]* dmas=[1-9][0-9]* ' album-probe-present.log \
	  || { echo "album-probe: arm B's VBlank path presented no frame — the OAM DMA never ran"; exit 1; }
	@grep -Eq '^\[album-probe\] present vblank arm=C frames=[1-9][0-9]* dmas=[1-9][0-9]* ' album-probe-present.log \
	  || { echo "album-probe: arm C's VBlank path presented no frame"; exit 1; }
	@# AP-3c arm D: the frame-paced BG control. The rows are named, and the two
	@# columns that carry its claims must be non-zero: the whole-map copy the
	@# (1,*) rows isolate against the (0,3) floor, and the handler's cost for the
	@# same transfer. A log that printed PASS without them measured nothing.
	@for line in 'present paced cells=0 maps=3' 'present paced cells=1 maps=1' \
	             'present paced cells=1 maps=3' 'present paced cells=120 maps=1' \
	             'present map_vblank ' 'present compare_bg '; do \
	  grep -q "\[album-probe\] $$line" album-probe-present.log \
	    || { echo "album-probe: the present log does not carry '$$line' — AP-3c arm D's legs are not all in it"; exit 1; }; \
	done
	@grep -Eq '^\[album-probe\] present compare_bg clean_floor/frame=[0-9]+ one_map/frame=[0-9]+ map_copy_one=[1-9][0-9]* map_copy_three=[1-9][0-9]* handler/frame=[1-9][0-9]* handler/max=[1-9][0-9]* vblank_budget=[1-9][0-9]* video_period=[1-9][0-9]* over_video_rows=[0-9]+ starved_rows=[0-9]+ rows=[0-9]+$$' album-probe-present.log \
	  || { echo "album-probe: arm D's comparison row shows no map copy, no handler cost, or is truncated — the control leg did not measure"; exit 1; }
	@echo "album-probe done: album-probe-{ui,art,skip}.log hold the AP-0 tables; "
	@echo "  album-probe-{render,present}.log hold 2b PR-(2)'s legs and arms"


# ===========================================================================
# Album Player — Phase 1 (A3a): the pack step, and the four refusals
# ===========================================================================
#
# Nothing here plays audio. This is §9.0's "the bake step is a verdict" at its
# Phase-1 scope: `album.toml` (tracked) → one `GAFP` blob per distinct source →
# `ALBM1` (the app's manifest) → the generated `src/assets.rs`. The gate is
# named `album-pack-check` on purpose — `album-bake-check` is AP-5/Phase 3's
# budget-and-art gate (§9.1), not this one.

# Bake the tracked fixture (or ALBUM=your.toml). A maintenance command: it
# writes generated, gitignored files, so it is never part of `make test`.
#
# It writes THREE generated modules now: `album_bake.py` writes the blobs, `ALBM1` and
# `src/assets.rs` + `src/layout.rs`, and `album_glyphs.py` writes `src/glyphs.rs`. The atlas runs
# after the layout on purpose (§5.5a step 5): it resolves the face through the variant the bake just
# selected, so `make album-bake ALBUM=<config>` gives one variant to both emitters and the pair
# cannot be baked against different selections.
#
# **One rule for both codecs** ("one artifact, one rule", PLAN-OF-RECORD "After the switchover"):
# `BACKEND` selects the arm the bake produces (`--backend`), the same selector every ROM target reads,
# so the ROM and its asset cannot be two different codecs. The ULI2 encoder tools are prerequisites
# only on that arm. A target that needs one arm whatever `BACKEND` says runs
# `$(MAKE) album-bake BACKEND=<arm>` in its recipe, because a prerequisite list cannot set a variable.
album-bake: toolchain-check format $(if $(filter uli2,$(BACKEND)),uli-enc-build uli-pin-tool)
	@test -f "$(ALBUM)" || { echo "album-bake: $(ALBUM) does not exist — pass ALBUM=<config> or check the tracked fixture is present"; exit 1; }
	$(if $(filter uli2,$(BACKEND)),$(ALBUM_ULI2_TOOL_ENV)) python3 scripts/album_bake.py "$(ALBUM)" --backend $(BACKEND)
	$(call album_glyph_step,$(ALBUM),--backend $(BACKEND),)

# The FLAC-arm bake, for targets whose host suites are FLAC-chain-only whatever `BACKEND` says
# (`album-seam-test`, `album-layout-test`). Not a target: a recipe line.
ALBUM_FLAC_BAKE = $(MAKE) --no-print-directory album-bake BACKEND=flac

# The Phase-1 pack gate. Five legs, all fail-closed:
#   1. the inputs a clone must have (the tracked config, the host suite) and the
#      tools the bake shells to (flac, metaflac, ffmpeg, python3) are checked by
#      name, so a missing dependency is one line instead of a traceback;
#   2. bake once, then bake again and compare the asset directory's whole
#      listing and every generated byte — §9.0's determinism leg, "pack twice,
#      compare bytes", the thing that makes "generated" mean "regenerable";
#      the listing half is what catches a stale or leftover blob. The comparison
#      is also witnessed *negatively*: one flipped byte in a copy must be
#      reported, so a leg that has only ever passed is not mistaken for proof;
#   3. the bake's own `--self-test` drives all four refusals with no repo state;
#   4. the host suite runs from $(GATE_NEUTRAL_CWD) with --manifest-path and an
#      explicit --target, the flac-test shape, so the root's GBA `target` and
#      `build-std` are never inherited;
#   5. a green that collected (nearly) nothing is refused: the count is read from
#      the log only after the suite passed.
#
# Note on the third generated module: `src/glyphs.rs` is NOT compared here, because this target
# calls `scripts/album_bake.py` directly, twice, and that emitter does not write the atlas — a copy
# taken around a run that never writes the file is a `cmp` of a file against itself, which is the
# exact vacuity the layout leg below was rewritten to avoid. The atlas's own reproducibility leg is
# `album-glyphs-test`.
#
# Note on the two generated modules: both `assets.rs` and `layout.rs` are snapshotted into
# `$$first` BEFORE the second bake runs, on purpose. A copy taken after it would be the second
# run's own bytes, and `cmp` of a file against itself is green whatever the bake does — the
# layout leg was written that way for one revision and reported a determinism it never
# measured. Both are compared run-1 against run-2, and each comparison is witnessed negatively.
album-pack-check: toolchain-check album-refusal-test
	@test -f "$(ALBUM)" || { echo "album-pack-check: $(ALBUM) is missing — the tracked config is this gate's input"; exit 1; }
	@test $$(find $(ALBUM_CRATE_DIR)/tests -name 'album_pack_host.rs' | wc -l) -eq 1 \
	  || { echo "album-pack-check: $(ALBUM_CRATE_DIR)/tests/album_pack_host.rs is missing — the ALBM1 host half has to exist before a blob can be believed"; exit 1; }
	@for tool in flac metaflac ffmpeg python3; do \
	  command -v $$tool >/dev/null 2>&1 \
	    || { echo "album-pack-check: '$$tool' is not on PATH — the bake (or its host gate) shells to it"; exit 1; }; \
	done
	python3 scripts/album_bake.py "$(ALBUM)" --backend flac
	@first=$$(mktemp -d); \
	  cp -r $(ALBUM_ASSETS_DIR) $$first/assets || exit 1; \
	  cp $(ALBUM_ASSETS_RS) $$first/assets.rs || exit 1; \
	  cp $(ALBUM_LAYOUT_RS) $$first/layout.rs || { echo "album-pack-check: $(ALBUM_LAYOUT_RS) is missing — the bake writes the layout module next to the pin module, and a pack gate that cannot see it cannot call it reproducible"; rm -rf $$first; exit 1; }; \
	  ls $(ALBUM_ASSETS_DIR) > $$first/assets.list || exit 1; \
	  python3 scripts/album_bake.py "$(ALBUM)" --backend flac >/dev/null || { rm -rf $$first; exit 1; }; \
	  ls $(ALBUM_ASSETS_DIR) > $$first/assets.after.list || exit 1; \
	  cmp -s $$first/assets.list $$first/assets.after.list \
	    || { echo "album-pack-check: the bake is not deterministic — the asset directories differ:"; \
	         echo "  first:  $$(tr '\n' ' ' < $$first/assets.list)"; \
	         echo "  second: $$(tr '\n' ' ' < $$first/assets.after.list)"; rm -rf $$first; exit 1; }; \
	  for f in $$first/assets/*; do \
	    cmp -s "$$f" "$(ALBUM_ASSETS_DIR)/$$(basename $$f)" \
	      || { echo "album-pack-check: the bake is not deterministic — $$(basename $$f) differs between two runs"; rm -rf $$first; exit 1; }; \
	  done; \
	  cmp -s $$first/assets.rs $(ALBUM_ASSETS_RS) \
	    || { echo "album-pack-check: the bake is not deterministic — src/assets.rs differs between two runs"; rm -rf $$first; exit 1; }; \
	  cmp -s $$first/layout.rs $(ALBUM_LAYOUT_RS) \
	    || { echo "album-pack-check: the bake is not deterministic — src/layout.rs differs between two runs of the same album.toml"; rm -rf $$first; exit 1; }; \
	  cp $$first/assets.rs $$first/assets.mutant.rs; \
	  python3 -c 'import sys; p = sys.argv[1]; d = bytearray(open(p, "rb").read()); d[0] ^= 0xFF; open(p, "wb").write(d)' $$first/assets.mutant.rs; \
	  cmp -s $$first/assets.mutant.rs $(ALBUM_ASSETS_RS) \
	    && { echo "album-pack-check: the determinism comparison passed two files that differ by one byte — the byte leg is not witnessing anything"; rm -rf $$first; exit 1; } \
	    || echo "  determinism leg: one flipped byte is reported as a difference (negative control)"; \
	  cp $$first/layout.rs $$first/layout.mutant.rs; \
	  python3 -c 'import sys; p = sys.argv[1]; d = bytearray(open(p, "rb").read()); d[0] ^= 0xFF; open(p, "wb").write(d)' $$first/layout.mutant.rs; \
	  cmp -s $$first/layout.mutant.rs $(ALBUM_LAYOUT_RS) \
	    && { echo "album-pack-check: the layout comparison passed two files that differ by one byte — that leg is not witnessing anything"; rm -rf $$first; exit 1; } \
	    || echo "  layout determinism leg: one flipped byte is reported as a difference (negative control)"; \
	  rm -rf $$first
	@test ! -f $(ALBUM_ULI2_BLOB) \
	  || { echo "album-pack-check: a flac bake left the other arm's ULA2 stream behind — one manifest names one asset shape, and a blob no entry addresses is R11's stale-blob defect one layer down"; exit 1; }
	@echo "  arm leg: no ULA2 stream survives a flac bake (the bake deletes the other arm's blob)"
	@# RB-1.2(d)'s leg: the bake's glyph step reaches the glyph tool with the variant the CONFIG
	@# names. Variant A has no derivable atlas today (pitch-not-tileable), so a config naming A must
	@# be refused by the step; the old flag-less command printed the default variant's atlas for it
	@# and passed, which is the silent mismatch the step exists to prevent. Print mode: nothing is
	@# written. The tracked test albums must also declare `fixture = true` (RB-1.2(a)).
	@probe=$$(mktemp -d)/album.toml; \
	  cp $(ALBUM) $$probe && printf '\n[layout]\nvariant = "A"\n' >> $$probe; \
	  out=$$( $(call album_glyph_step,$$probe,--backend flac,--print) 2>&1 ) \
	    && { echo "album-pack-check: the glyph step accepted a config naming variant A — the atlas is not following the config's variant"; rm -rf $$(dirname $$probe); exit 1; }; \
	  echo "$$out" | grep -q 'pitch-not-tileable' \
	    || { echo "album-pack-check: the glyph step refused variant A for an unexpected reason: $$out"; rm -rf $$(dirname $$probe); exit 1; }; \
	  python3 scripts/album_glyphs.py --print >/dev/null 2>&1 \
	    || { echo "album-pack-check: the flag-less glyph command fails on the default variant, so the control below says nothing"; rm -rf $$(dirname $$probe); exit 1; }; \
	  $(call album_glyph_step,$(ALBUM),--backend flac,--print) >/dev/null \
	    || { echo "album-pack-check: the glyph step refused the tracked album's own variant"; rm -rf $$(dirname $$probe); exit 1; }; \
	  rm -rf $$(dirname $$probe)
	@echo "  variant leg: the glyph step follows [layout] variant (A is refused by name; the flag-less command would have printed B's atlas)"
	@for f in $(ALBUM) $(ALBUM_ULI2); do \
	  python3 -c 'import sys, tomllib; d = tomllib.load(open(sys.argv[1], "rb")); sys.exit(0 if d.get("album", {}).get("fixture") is True else 1)' $$f \
	    || { echo "album-pack-check: $$f is a test album and must declare [album] fixture = true (RB-1.2(a)), or its untracked cover would be accepted"; exit 1; }; \
	done
	@echo "  fixture leg: both tracked test albums declare [album] fixture = true"
	python3 scripts/album_bake.py --self-test
	python3 scripts/album_generate.py --self-test
	@mkdir -p $(GATE_NEUTRAL_CWD)
	@cd $(GATE_NEUTRAL_CWD) && \
	  $(CARGO) test --release --manifest-path $(ALBUM_MANIFEST) --target $(HOST_TRIPLE) $(ALBUM_FLAC_BACKEND_FEATURES) --test album_pack_host > $(abspath $(ALBUM_GATE_LOG)) 2>&1; \
	  status=$$?; \
	  cat $(abspath $(ALBUM_GATE_LOG)); \
	  [ $$status -eq 0 ] && grep -q '^test result: ok\.' $(abspath $(ALBUM_GATE_LOG)) \
	    || { echo "album-pack-check: the host suite did not pass — see $(ALBUM_GATE_LOG)"; exit 1; }; \
	  n=$$(sed -n 's/^test result: ok\. \([0-9][0-9]*\) passed.*/\1/p' $(abspath $(ALBUM_GATE_LOG))); \
	  [ -n "$$n" ] && [ "$$n" -ge 51 ] || { echo "album-pack-check: collected '$$n' tests, needs >= 51 — a green that names nothing is not a green (the flac-arm suite collects 56 since W3.2 added the per-entry selector cross-check and moved the arm-independent register tests to `album-refusal-test`; five may vanish before this floor speaks, the same margin the 48 → 50 raise used)"; exit 1; }
	@echo "album-pack-check passed: the four §9.0 Phase-1 refusals fired — (a) a clock that is missing,"
	@echo "  unknown, or not measured for this chain (Q22), (b) frames outside the encode profile"
	@echo "  (inherited from gafp_pack.py), (c) ALBM1 n_samples vs the"
	@echo "  container's total_samples, (d) the writer's output re-read through meta.rs — plus two bakes"
	@echo "  byte-identical and the ALBM1 host suite green."

# Q22's geometry gate: this host binary pairs the ULI2 **chain** with the `c32768` **clock**, and
# both declarations are pinned. It needs no ULI2 bake and no backend module; those are W3.2/W3.3.
#
# W3.3 adds the **fourth term**, and it belongs here because this is the gate whose subject is "which
# combinations may be compiled at all". `src/backend/mod.rs`'s `codec_admits` asks the selected
# backend's codec whether it names this chain's clock and frame size — `crates/uli-lite`'s declared
# profile set and `crates/flac-lite`'s `EncodeProfile::{allowed_sample_rates_hz, allowed_blocksizes}`,
# both queries about a configuration someone else declared, neither a supplier of one (Q22 §10). A
# build that links a ULI2 decoder to a 2,048-sample chain, or a FLAC decoder to a 512-sample chain,
# is the same defect one layer up as the half-pair legs, and it gets the same treatment: a compile
# error that names the rule, witnessed negatively, and its absence treated as a failure.
#
# All the geometry legs now run with `--no-default-features --features backend-stub,…`; the two new
# legs are the exception because they are *about* which codec is linked. The first of them starts from
# the default feature set — a default FLAC ROM build with `backend-uli2` added, which is the mistake
# someone actually makes. A geometry leg that linked a codec would be testing two rules at once, and
# the error that arrived first would belong to whichever of the two someone happened not to change.
# The triple is then compiled twice: once for the host, and once for $(TARGET). The second is not
# decoration. The half of `src/backend/uli2.rs` a ROM actually runs — `GbaDecoder`, the `.ewram`
# code tables and the `.iwram` class/hot statics, one decoder state per image — exists only under
# `cfg(target_arch = "arm")`, and every other album gate is host-only, so without that leg the entire
# product path of the backend is code nothing has ever compiled and W3.4 discovers it at link time.
# `--lib` only, deliberately: the ROM main is red on `main` (`Input::note_pass_cycles`, from
# `18c0dab0`), and making `album-rom` green — with a gate that builds the bin — is W3.4 step 0 in
# `crates/uli-lite/PLAN-OF-RECORD.md`, recorded there rather than sprung inside a pairing gate.
album-geometry-test: album-bake toolchain-check
	@test $$(find $(ALBUM_CRATE_DIR)/tests -name 'album_geometry_host.rs' | wc -l) -eq 1 \
	  || { echo "album-geometry-test: $(ALBUM_CRATE_DIR)/tests/album_geometry_host.rs is missing"; exit 1; }
	@mkdir -p $(GATE_NEUTRAL_CWD)
	@for half in clock-c32768 shape-uli2; do \
	  out=$$(cd $(GATE_NEUTRAL_CWD) && $(CARGO) check --manifest-path $(ALBUM_MANIFEST) \
	    --target $(HOST_TRIPLE) --no-default-features --features backend-stub,$$half --lib 2>&1); \
	  if echo "$$out" | grep -q '^error'; then \
	    echo "$$out" | grep -q 'never been measured at' \
	      || { echo "album-geometry-test: --features backend-stub,$$half does not link, but not for the pairing rule — that is a different breakage"; exit 1; }; \
	    echo "  chain/clock pairing leg: --features backend-stub,$$half alone does not link, and says why (an unmeasured pairing is a build error, not a runtime surprise)"; \
	  else \
	    echo "album-geometry-test: --features backend-stub,$$half links — a chain at a clock nothing measured it got through, which is the Q22 defect"; exit 1; \
	  fi; \
	done
	@for pair in "--no-default-features --features backend-uli2" "--no-default-features --features backend-flac,shape-uli2,clock-c32768"; do \
	  out=$$(cd $(GATE_NEUTRAL_CWD) && $(CARGO) check --manifest-path $(ALBUM_MANIFEST) \
	    --target $(HOST_TRIPLE) $$pair --lib 2>&1); \
	  if echo "$$out" | grep -q '^error'; then \
	    echo "$$out" | grep -q 'does not name this chain' \
	      || { echo "album-geometry-test: $$pair does not link, but not for the backend/chain pairing rule — that is a different breakage"; exit 1; }; \
	    echo "  backend/chain pairing leg: $$pair does not link, and names the codec's admitted set as the term that refused it"; \
	  else \
	    echo "album-geometry-test: $$pair links — a backend paired with a chain its own codec does not name got through, which is the Q22 defect"; exit 1; \
	  fi; \
	done
	@out=$$(cd $(GATE_NEUTRAL_CWD) && $(CARGO) check --manifest-path $(ALBUM_MANIFEST) \
	    --target $(HOST_TRIPLE) --no-default-features --features backend-stub,clock-c16384,clock-c32768 --lib 2>&1); \
	  echo "$$out" | grep -q 'two clock features are selected' \
	    || { echo "album-geometry-test: --features clock-c16384,clock-c32768 did not fail with the one-clock rule — a build with two clocks must not link"; exit 1; }; \
	  echo "  one-clock leg: two clock features at once do not link, and say why (SAMPLE-RATE.md §1 rule 5)"
	@cd $(GATE_NEUTRAL_CWD) && \
	  $(CARGO) check --manifest-path $(ALBUM_MANIFEST) --target $(HOST_TRIPLE) \
	    --no-default-features --features backend-uli2,shape-uli2,clock-c32768 --lib \
	    > $(GATE_NEUTRAL_CWD)/uli2-triple-check.log 2>&1 \
	    || { cat $(GATE_NEUTRAL_CWD)/uli2-triple-check.log; echo "album-geometry-test: the ULI2 triple (--no-default-features --features backend-uli2,shape-uli2,clock-c32768) does not link — W3.4 builds a ROM from exactly that combination, so a tree that cannot compile it has no ULI2 arm to integrate"; exit 1; }
	@echo "  backend/chain pairing leg: the triple links, which is the configuration the two refusals above are refusing a part of"
	@cd $(ALBUM_CRATE_DIR) && \
	  $(CARGO) check --release --target $(TARGET_SPEC) \
	    --no-default-features --features backend-uli2,shape-uli2,clock-c32768 --lib \
	    > $(GATE_NEUTRAL_CWD)/uli2-arm-check.log 2>&1 \
	    || { cat $(GATE_NEUTRAL_CWD)/uli2-arm-check.log; echo "album-geometry-test: the ULI2 triple does not compile for $(TARGET) — the host leg above only proves the portable arm of the backend, and the product decoder, its statics and their section placement are the half a ROM actually runs"; exit 1; }
	@echo "  backend/chain pairing leg: the triple compiles for $(TARGET) too, so the ARM arm of the backend (GbaDecoder, the .ewram/.iwram statics) is not an uncompiled half"
#	…then the **codec-separation leg** (#321's first cut, HARDWARE-CRASH.md §14): the PRE→`.ewram`
#	placement is a `uli-lite-gba` feature, and the stack crash it buys headroom for was only ever
#	observed on the ULI2 arm — the FLAC arm never linked `uli-lite-gba` at all, so no placement
#	change inside that crate can touch it. Both directions are asserted, because a one-directional
#	negative leg passes vacuously if the dependency were ever dropped from *both* arms: the FLAC
#	graph must contain no `uli-lite-gba`, and the ULI2 (default) graph must contain it.
#	**`--target $(TARGET_SPEC)` is load-bearing, not decoration**: `uli-lite-gba` and
#	`flac-lite-gba` are `[target.'cfg(target_arch = "arm")'.dependencies]`, and a `cargo tree`
#	resolved for the host hides both unconditionally — a host-tree leg passes in both directions
#	for the wrong reason (found by falsification: injecting `dep:uli-lite-gba` into `arm-kernel`
#	left the host-tree leg green). The claim is about the ROM's graph, so the tree is the ROM's.
#	The triple is the builtin `thumbv4t-none-eabi`, not `$(TARGET_SPEC)`: the JSON spec needs
#	`-Zjson-target-spec` (which the neutral cwd's cargo does not inherit from the repo config),
#	and `cargo tree` resolves the graph without compiling — the builtin triple carries the same
#	`cfg(target_arch = "arm")` answer the JSON spec's arm half does.
	@cd $(GATE_NEUTRAL_CWD) && \
	  $(CARGO) tree --manifest-path $(ALBUM_MANIFEST) --target thumbv4t-none-eabi $(ALBUM_FLAC_BACKEND_FEATURES) \
	    > $(GATE_NEUTRAL_CWD)/flac-tree.log 2>&1 \
	    || { cat $(GATE_NEUTRAL_CWD)/flac-tree.log; echo "album-geometry-test: cargo tree failed for the FLAC arm — the codec-separation leg cannot be witnessed"; exit 1; }; \
	  if grep -q 'uli-lite-gba' $(GATE_NEUTRAL_CWD)/flac-tree.log; then \
	    echo "album-geometry-test: the FLAC arm's graph links uli-lite-gba — #321's PRE→.ewram placement (a uli-lite-gba feature) is ULI2-only: the FLAC arm never observed the stack crash and must not inherit a placement change. Keep uli-lite-gba optional behind backend-uli2 (examples/album_player/Cargo.toml)"; exit 1; \
	  fi; \
	  echo "  codec-separation leg: the FLAC arm's graph contains no uli-lite-gba, so PRE→.ewram (#321) cannot touch the FLAC arm's .iwram"
	@cd $(GATE_NEUTRAL_CWD) && \
	  $(CARGO) tree --manifest-path $(ALBUM_MANIFEST) --target thumbv4t-none-eabi \
	    > $(GATE_NEUTRAL_CWD)/uli2-tree.log 2>&1 \
	    || { cat $(GATE_NEUTRAL_CWD)/uli2-tree.log; echo "album-geometry-test: cargo tree failed for the ULI2 arm — the codec-separation leg cannot be witnessed"; exit 1; }; \
	  grep -q 'uli-lite-gba' $(GATE_NEUTRAL_CWD)/uli2-tree.log \
	    || { echo "album-geometry-test: the ULI2 arm's graph no longer contains uli-lite-gba — the negative leg above would pass vacuously, and the product codec itself is missing"; exit 1; }; \
	  echo "  codec-separation leg: the ULI2 arm's graph does contain uli-lite-gba, so the absence above is the arm split, not a dropped dependency"
# …and the **ROM binary itself**, for both production shapes (issue #224). Every other album
# gate compiles `--lib` or a host `--test`, and the only targets that built `--bin album-play`
# (`album-rom`, `album-test`, `album-card-test`) need mGBA, so they sit outside the loop after a
# routine edit. That is how `Input::note_pass_cycles` read three `input-replay`-only fields from an
# ungated method for a week — `make album-rom` was red and nothing said so — and how the bin's
# backend selection kept keying on `backend-flac` alone after a third arm existed. Two `cargo
# check`s on the GBA target, no ROM linked, no emulator: the cheapest gate in this tree per bug it
# would have caught. Three arms since W3.5: the default set (now the ULI2 product triple), the FLAC
# A/B arm named explicitly, and the bare ULI2 triple.
	@for arm in "" "$(ALBUM_FLAC_BACKEND_FEATURES)" "--no-default-features --features backend-uli2,shape-uli2,clock-c32768"; do \
	  label=$${arm:-default}; \
	  (cd $(ALBUM_CRATE_DIR) && \
	    $(CARGO) check --release --target $(TARGET_SPEC) $$arm --bin album-play \
	      > $(GATE_NEUTRAL_CWD)/album-bin-check.log 2>&1) \
	    || { cat $(GATE_NEUTRAL_CWD)/album-bin-check.log; echo "album-geometry-test: --bin album-play does not compile for $(TARGET) with features [$$label] — a configuration whose library links and whose ROM does not is the #224 class, and nothing else in this tree builds the bin"; exit 1; }; \
	  echo "  bin leg: --bin album-play compiles for $(TARGET) with features [$$label]"; \
	done
	@cd $(GATE_NEUTRAL_CWD) && \
	  $(CARGO) test --release --manifest-path $(ALBUM_MANIFEST) --target $(HOST_TRIPLE) \
	    --no-default-features --features backend-stub,shape-uli2,clock-c32768 --test album_geometry_host > $(abspath $(ALBUM_GEOMETRY_GATE_LOG)) 2>&1; \
	  status=$$?; \
	  cat $(abspath $(ALBUM_GEOMETRY_GATE_LOG)); \
	  [ $$status -eq 0 ] && grep -q '^test result: ok\.' $(abspath $(ALBUM_GEOMETRY_GATE_LOG)) \
	    || { echo "album-geometry-test: the host suite did not pass — see $(ALBUM_GEOMETRY_GATE_LOG)"; exit 1; }; \
	  n=$$(sed -n 's/^test result: ok\. \([0-9][0-9]*\) passed.*/\1/p' $(abspath $(ALBUM_GEOMETRY_GATE_LOG))); \
	  [ -n "$$n" ] && [ "$$n" -ge 6 ] || { echo "album-geometry-test: collected '$$n' tests, needs >= 6"; exit 1; }
	@echo "album-geometry-test passed: the ULI2 chain paired with the c32768 profile is selected host-side,"
	@echo "  both declarations are pinned, no chain names a clock it has not been measured at, the manifest"
	@echo "  clock follows the selected profile, and the rate contract is identity-or-refusal. A backend whose"
	@echo "  codec does not name the chain is refused the same way, in both directions; the triple that does"
	@echo "  agree is the one W3.4 will build, compiled for the host AND for $(TARGET)."

# W3.2's refusal register: the `Refusal` messages and the backend-selector ↔ stream-clock
# table, in a suite no geometry arm gates out. The two pack suites are arm-gated on purpose
# (`album_pack_host.rs` restates a 16,384 Hz fixture, `album_uli2_pack_host.rs` a 32,768 Hz
# one), so a fact that is true of neither arm — a variant with no message, a selector byte
# with no clock — would otherwise be checked by whichever suite someone happened to run.
# Both pack gates depend on this one, so it cannot be skipped by running one arm.
album-refusal-test: toolchain-check
	@test $$(find $(ALBUM_CRATE_DIR)/tests -name 'album_refusal_register_host.rs' | wc -l) -eq 1 \
	  || { echo "album-refusal-test: $(ALBUM_CRATE_DIR)/tests/album_refusal_register_host.rs is missing"; exit 1; }
	@mkdir -p $(GATE_NEUTRAL_CWD)
	@cd $(GATE_NEUTRAL_CWD) && \
	  $(CARGO) test --release --manifest-path $(ALBUM_MANIFEST) --target $(HOST_TRIPLE) \
	    --test album_refusal_register_host > $(abspath $(ALBUM_REFUSAL_GATE_LOG)) 2>&1; \
	  status=$$?; \
	  cat $(abspath $(ALBUM_REFUSAL_GATE_LOG)); \
	  [ $$status -eq 0 ] && grep -q '^test result: ok\.' $(abspath $(ALBUM_REFUSAL_GATE_LOG)) \
	    || { echo "album-refusal-test: the host suite did not pass — see $(abspath $(ALBUM_REFUSAL_GATE_LOG))"; exit 1; }; \
	  n=$$(sed -n 's/^test result: ok\. \([0-9][0-9]*\) passed.*/\1/p' $(abspath $(ALBUM_REFUSAL_GATE_LOG))); \
	  [ -n "$$n" ] && [ "$$n" -ge 4 ] || { echo "album-refusal-test: collected '$$n' tests, needs >= 4 — a green that names nothing is not a green"; exit 1; }
	@echo "album-refusal-test passed: every Refusal variant says which rule fired, no backend selector or"
	@echo "  geometry arm supplies a clock, the clock profiles and chain shapes are each one declaration and"
	@echo "  every chain names only clocks it is measured at, and the clock refusal names the profile and both"
	@echo "  repairs (re-bake for this profile, or build the ROM for that one)."

# Q22's bake: the ULI2 chain's fixture through `scripts/uli_prep.py` and `crates/uli-enc`
# instead of `scripts/gafp_pack.py`, producing `ALBM1` whose backend byte is 2, whose declared
# clock is the `c32768` profile, and whose asset region is ONE `ULA2` stream — plus
# `assets/album.uli`, the same bytes as a file, which is what the pin tool is run over.
#
# The two tools are passed by absolute path. The bake refuses without them rather than
# guessing cargo's host-triple target directory: an encoder found by guessing is an encoder
# whose provenance is a guess, and the decode pins are a claim about a specific build.
album-uli2-bake: toolchain-check format uli-enc-build uli-pin-tool
	@test -f "$(ALBUM_ULI2)" || { echo "album-uli2-bake: $(ALBUM_ULI2) does not exist — check the tracked ULI2 fixture is present"; exit 1; }
	$(ALBUM_ULI2_TOOL_ENV) python3 scripts/album_bake.py "$(ALBUM_ULI2)"
	$(call album_glyph_step,$(ALBUM_ULI2),,)

# W3.2's ULI2 pack gate, the sibling of `album-pack-check`. Same five legs, with two
# differences that are the whole point of the target:
#   - the encode half is `uli-enc`, so the determinism leg is a claim about a codec run
#     (`--rd`'s search is deterministic given the same input), not only about a packer;
#   - the host half runs with `--no-default-features --features backend-uli2,shape-uli2,clock-c32768`.
#     Since W3.3 that is not a choice the gate makes: a default-featured build of this crate links the
#     FLAC arm, and `src/backend/mod.rs` refuses a FLAC arm at a ULI2 chain at compile time. The suite
#     never decodes — it reads a manifest and a container — but it is compiled inside a crate that has
#     now picked a clock, a shape and a codec, and the triple it picks is the one a ULI2 ROM would ship.
# The register gate is a prerequisite, so running one arm still checks the register.
album-uli2-pack-check: toolchain-check album-refusal-test
	@test -f "$(ALBUM_ULI2)" || { echo "album-uli2-pack-check: $(ALBUM_ULI2) is missing — the tracked ULI2 fixture config is this gate's input"; exit 1; }
	@test $$(find $(ALBUM_CRATE_DIR)/tests -name 'album_uli2_pack_host.rs' | wc -l) -eq 1 \
	  || { echo "album-uli2-pack-check: $(ALBUM_CRATE_DIR)/tests/album_uli2_pack_host.rs is missing — the ULI2 host half has to exist before a ULA2 region can be believed"; exit 1; }
	@for tool in python3 flac metaflac ffmpeg; do command -v $$tool >/dev/null 2>&1 \
	  || { echo "album-uli2-pack-check: '$$tool' is not on PATH — the bake (or its host gate) shells to it"; exit 1; }; done
	@ALBUM_ULI2_NO_CACHE=1 $(MAKE) --no-print-directory album-uli2-bake
	@first=$$(mktemp -d); \
	  cp $(ALBUM_BLOB) $$first/albm1.bin || { echo "album-uli2-pack-check: $(ALBUM_BLOB) is missing — the bake writes the manifest first"; rm -rf $$first; exit 1; }; \
	  cp $(ALBUM_ULI2_BLOB) $$first/album.uli || { echo "album-uli2-pack-check: $(ALBUM_ULI2_BLOB) is missing — a uli2 bake writes one ULA2 stream, and this gate cannot call an album packed without it"; rm -rf $$first; exit 1; }; \
	  cp $(ALBUM_ASSETS_RS) $$first/assets.rs || { echo "album-uli2-pack-check: $(ALBUM_ASSETS_RS) is missing"; rm -rf $$first; exit 1; }; \
	  cp $(ALBUM_LAYOUT_RS) $$first/layout.rs || { echo "album-uli2-pack-check: $(ALBUM_LAYOUT_RS) is missing"; rm -rf $$first; exit 1; }; \
	  ALBUM_ULI2_NO_CACHE=1 $(MAKE) --no-print-directory album-uli2-bake; \
	  cmp -s $$first/albm1.bin $(ALBUM_BLOB) \
	    || { echo "album-uli2-pack-check: the bake is not deterministic — albm1.bin differs between two runs"; rm -rf $$first; exit 1; }; \
	  cmp -s $$first/album.uli $(ALBUM_ULI2_BLOB) \
	    || { echo "album-uli2-pack-check: the encode is not deterministic — album.uli differs between two runs of the same album_uli2.toml"; rm -rf $$first; exit 1; }; \
	  cmp -s $$first/assets.rs $(ALBUM_ASSETS_RS) \
	    || { echo "album-uli2-pack-check: the bake is not deterministic — src/assets.rs differs between two runs"; rm -rf $$first; exit 1; }; \
	  cmp -s $$first/layout.rs $(ALBUM_LAYOUT_RS) \
	    || { echo "album-uli2-pack-check: the bake is not deterministic — src/layout.rs differs between two runs"; rm -rf $$first; exit 1; }; \
	  ls $(ALBUM_ASSETS_DIR)/*.gfp >/dev/null 2>&1 \
	    && { echo "album-uli2-pack-check: a uli2 bake left a .gfp blob behind — one ULA2 stream and the flac arm's per-track blobs cannot share a region, and a leftover file next to a manifest that does not name it is R11's stale-blob defect one layer down"; rm -rf $$first; exit 1; } \
	    || echo "  arm leg: no per-track .gfp survives a uli2 bake (the bake deletes the other arm's blobs)"; \
	  cp $$first/assets.rs $$first/assets.mutant.rs; \
	  python3 -c 'import sys; p = sys.argv[1]; d = bytearray(open(p, "rb").read()); d[0] ^= 0xFF; open(p, "wb").write(d)' $$first/assets.mutant.rs; \
	  cmp -s $$first/assets.mutant.rs $(ALBUM_ASSETS_RS) \
	    && { echo "album-uli2-pack-check: the determinism comparison passed two files that differ by one byte — the byte leg is not witnessing anything"; rm -rf $$first; exit 1; } \
	    || echo "  determinism leg: one flipped byte is reported as a difference (negative control)"; \
	  rm -rf $$first
	python3 scripts/album_bake.py --self-test
	@mkdir -p $(GATE_NEUTRAL_CWD)
	@cd $(GATE_NEUTRAL_CWD) && \
	  $(CARGO) test --release --manifest-path $(ALBUM_MANIFEST) --target $(HOST_TRIPLE) \
	    --no-default-features --features backend-uli2,shape-uli2,clock-c32768 --test album_uli2_pack_host > $(abspath $(ALBUM_ULI2_GATE_LOG)) 2>&1; \
	  status=$$?; \
	  cat $(abspath $(ALBUM_ULI2_GATE_LOG)); \
	  [ $$status -eq 0 ] && grep -q '^test result: ok\.' $(abspath $(ALBUM_ULI2_GATE_LOG)) \
	    || { echo "album-uli2-pack-check: the host suite did not pass — see $(abspath $(ALBUM_ULI2_GATE_LOG))"; exit 1; }; \
	  n=$$(sed -n 's/^test result: ok\. \([0-9][0-9]*\) passed.*/\1/p' $(abspath $(ALBUM_ULI2_GATE_LOG))); \
	  [ -n "$$n" ] && [ "$$n" -ge 12 ] || { echo "album-uli2-pack-check: collected '$$n' tests, needs >= 12 — a green that names nothing is not a green"; exit 1; }
	@echo "album-uli2-pack-check passed: the ULI2 fixture baked to one ULA2 stream; its ALBM1 parses under"
	@echo "  the coherent triple (backend-uli2 + shape-uli2 + clock-c32768) at the c32768 profile; the"
	@echo "  container's header and track table agree with the manifest on every"
	@echo "  boundary; the GAFP-only fields are reserved at zero and the ULA2 decode pins are the container's"
	@echo "  own frame count; both cross-arm mismatches are refused by name; two bakes byte-identical."

# W3.3's ULI2 seam gate: the app's own seam — `pcm::PcmSource` through `src/backend/uli2.rs` — driven
# over the baked ULI2 fixture. This is the target that makes the ULI2 arm a *backend* rather than a
# container reader, and it is deliberately not folded into `album-uli2-pack-check`.
#
# What the pack gate proves stops at bytes: an `ALBM1` that parses, a `ULA2` header and track table
# that agree with it, generated pins that restate both. It constructs no source and decodes nothing,
# and it says so in its own text ("this is not the playback leg — W3.3's adapter is what turns these
# bytes into sound"). What `album_uli2_seam_host.rs` adds is the middle of the app:
#
#   1. the arm opens the fixture and reports the **manifest's** clock — four sources (manifest,
#      generated module, clock profile, chain) agreeing on one declared name, and `uli-lite`'s own
#      `sample_rate` reaching no caller (Q22 §10 run, not restated);
#   2. the track table, the titles and the album metadata the application sees are `ALBM1`'s, while
#      the `ULA2` container's own table is cross-checked beside it — the crossing W3.3 makes legal,
#      and the one a stale `album.uli` next to a fresh `albm1.bin` would be caught by;
#   3. every track occupies a whole number of stream periods, so the arm's position bookkeeping is
#      exact — and the rule is enforced on both sides, not assumed: `scripts/album_bake.py` pads each
#      track to a period (`pad_to_period`, inert when the track is already aligned, which is why the
#      fixture's bytes and decode pins did not move), `check_ula2_agreement` refuses a container whose
#      boundary or hop is not that period, and `uli2::track_occupies_whole_periods` refuses one at play
#      time. The new leg doctors the baked container's own track table — track 0 shortened by 100
#      samples so it ends mid-period, track 1 moved 100 samples so it starts mid-period, every count
#      the arm cross-checks left consistent — and requires both to be refused by name while the
#      untouched third track still plays. That is the case the whole-frame seam would otherwise ship:
#      the tail of a mid-frame track is the *next* track's opening audio, played once at the boundary
#      and again after the re-seek. The gapless cost of choosing this is written down, not hidden
#      (ALBUM-PLAYER.md §"W3.3 decision");
#   4. one frame is the **chain's** frame, and a short buffer is `BufferTooSmall`, not a short period;
#   5. for all three windows in play order — including a seek into a middle track and a rewind to a
#      window already played — the samples handed to the application are, sample for sample, the ones
#      `uli-playback` over the portable reference decoder produces from the same bytes. That is the
#      only claim W3.3 adds to a path that was already measured, and it is checked at sample scale;
#   6. every sample has a zero low byte, i.e. it is a widened codec byte, which is what makes the
#      int8 path exact against `gba-playback`'s `fifo_byte` rather than approximately equal;
#   7. a track ends at its declared length and keeps answering `Ok(0)`; a rewind replays it byte for
#      byte; `reset_decoder_state` restarts the current track exactly as the FLAC arm's cold start
#      does (§4.4), and `start_sample` is `Unsupported(Seek)` — Q5's deferral, named;
#   8. the cost row the producer reports is U4's means plus the image's own worst producer frame
#      (236,544 c, `album-uli2-test`; W3.4b step 4) *at this chain's derived period* — the
#      test computes 646 / 765 / 902 permille from the recorded cycle counts and
#      `geometry::PERIOD_CYCLES`, so a row that drifted from the clock it is priced against fails;
#   9. the whole-stream decode fold is computed here, by decoding 3,073 frames, and equals the
#      generated `ULI2_DECODE_PINS` — so the pin is shown to be a property of these bytes and this
#      decoder, host-side, before any ROM is asked to fold it (W3.5's hardware leg reuses the same
#      fold, unchanged).
#
# Twelve legs, and the count is the list above: a suite that collected fewer is missing one of them,
# not running them faster.
#
# Which decoder: `uli-lite`'s portable bit-exact reference, because a host build of this crate has no
# GBA core to run — the same choice `src/backend/uli2.rs` makes on a host, and the reason this gate
# is a claim about the **adapter**, not about the product decoder. `crates/uli-lite-gba`'s
# `tests/product_twin.rs` is the file that claims the product decoder and the reference agree frame
# for frame, and `examples/uli_bench` measures the product decoder end to end; neither is re-claimed
# here, and no ROM claim is made here (W3.4/W3.5). A cross-check against the `native` reference
# encoder is a third-party check the S8 line already did once (PLAN-OF-RECORD, 2026-11-14:
# "third-party-checked end to end"); it is not folded into this gate, because adding `uli-enc` to the
# comparison would make the gate's runtime someone else's encoder search rather than this arm's.
#
# The bake is a prerequisite rather than the pack gate: this suite needs the ULI2 assets and their
# pins, and re-running the encode twice (the determinism legs) proves nothing about a decoder.
album-uli2-seam-test: album-uli2-bake toolchain-check
	@test $$(find $(ALBUM_CRATE_DIR)/tests -name 'album_uli2_seam_host.rs' | wc -l) -eq 1 \
	  || { echo "album-uli2-seam-test: $(ALBUM_CRATE_DIR)/tests/album_uli2_seam_host.rs is missing — a ULI2 backend with no host half is a module nobody has run"; exit 1; }
	@test -f $(ALBUM_ULI2_BLOB) \
	  || { echo "album-uli2-seam-test: $(ALBUM_ULI2_BLOB) is missing — this suite drives the baked ULI2 album, and the prerequisite bake did not write it"; exit 1; }
	@mkdir -p $(GATE_NEUTRAL_CWD)
	@cd $(GATE_NEUTRAL_CWD) && \
	  $(CARGO) test --release --manifest-path $(ALBUM_MANIFEST) --target $(HOST_TRIPLE) \
	    --no-default-features --features backend-uli2,shape-uli2,clock-c32768 \
	    --test album_uli2_seam_host > $(abspath $(ALBUM_ULI2_SEAM_GATE_LOG)) 2>&1; \
	  status=$$?; \
	  cat $(abspath $(ALBUM_ULI2_SEAM_GATE_LOG)); \
	  [ $$status -eq 0 ] && grep -q '^test result: ok\.' $(abspath $(ALBUM_ULI2_SEAM_GATE_LOG)) \
	    || { echo "album-uli2-seam-test: the host suite did not pass — see $(ALBUM_ULI2_SEAM_GATE_LOG)"; exit 1; }; \
	  n=$$(sed -n 's/^test result: ok\. \([0-9][0-9]*\) passed.*/\1/p' $(abspath $(ALBUM_ULI2_SEAM_GATE_LOG))); \
	  [ -n "$$n" ] && [ "$$n" -ge 12 ] || { echo "album-uli2-seam-test: collected '$$n' tests, needs >= 12 — the twelve claims above are individually load-bearing, so a suite that collected fewer is missing one of them, not running them faster"; exit 1; }
	@echo "album-uli2-seam-test passed: the ULI2 arm satisfies the app's own PcmSource over the baked album;"
	@echo "  the clock it reports is the manifest's, not the codec's; the app's metadata and timeline come from"
	@echo "  ALBM1 while the container's own table is cross-checked against it; every track occupies whole"
	@echo "  periods (padded by the bake, refused by the arm if it is not), and a doctored mid-period"
	@echo "  boundary is refused by name while an untouched track still starts; a short buffer is refused"
	@echo "  rather than half-filled; all"
	@echo "  three windows in play order are sample-for-sample what the reference decoder produces, every"
	@echo "  sample a widened codec byte; a track ends at its declared length, a rewind replays it, a cold"
	@echo "  start restarts it as the FLAC arm's does, and intra-track seek is refused by name; the cost row"
	@echo "  is the U4 gate total at this chain's derived period; and the whole-stream fold the pin records is"
	@echo "  reproduced here by decoding. Host-side, on the portable reference decoder: no hardware claim, and"
	@echo "  the product-decoder twin is crates/uli-lite-gba's own test."

# The app seam's host gate (PR-3a steps ii and iii-A, extended by PR-3b-i): the derived geometry
# pinned to the shipped FLAC figures, the manifest/pin cross-check for every track, both backend arms
# through `PcmSource`, the FLAC arm decoding the fixture's track to its committed `fnv_pcm` pin, and
# the ROM's whole path for that track (`pull_frame` -> i32 -> `convert_frame` -> `fold_bytes`)
# reproducing the bake's `fnv_fifo_l` / `fnv_fifo_r` — the sample-scale proof the ROM step rests on.
#
# PR-3b-i adds the two halves that have nothing to do with audio being improved: the **input seam**
# (edges, two-frame debounce, the autorepeat's exact first-repeat/interval frames, §5.3's control map,
# the BIOS chord being absent by design, and the REPLAY script landing each entry on its own frame and
# no adjacent one) and the **session clock's map** (§4.4's three invariants plus the saturating
# `committed - LEAD_SAMPLES`). Those tests are host tests of the same machine the ROM drives; the
# REPLAY script is replayed at the keys layer because `mgba-test-runner` cannot press a key, so a
# green here is never evidence that a physical press reaches a cartridge (§13 AP-1, AP-7).
#
# PR-3b-ii-B2a adds the **hand-off gain and the pause contract**: a model that drives the real
# `RingFeed`, the real `HandOffGain` and the real `Transport` through scripted pause/resume commands,
# asserting in periods and samples that a fade is monotone to zero and back, that it never touches the
# ring, that a pause freezes the session clock and the ring head, that a resume drops or repeats no
# sample, that three scripted pauses book no underflow, and that a frozen ring refuses a push.
#
# PR-3b-fix1 adds the **post-gain stream witness**, which is the transport's own: the model records
# every byte handed to `rearm_dma` after the gain, and asserts that across a pause/resume the stream is
# the source's, contiguous, differing only inside the two declared ramp windows (and the all-zero
# play-out period the freeze cuts), and that the chunk carrying the ramp is *served* — played out —
# before the freeze. That test fails if the deferral is removed; the ROM's `pcm`/`fifo` folds are a
# decoder/content witness (a cold re-decode) and cannot see any of it, so they are never cited here
# for the transport.
#
# PR-3b-ii-B2b adds **§4.4's skip**: the same machine through `begin_reprime` + `truncate()` + the
# cover, read the way the ROM's wire watch reads it — `to_new = prime + 1` at every prime the probe
# swept (2/4/8/16 → 3/5/9/17 periods), `old = 0` and `underflow_delta = 0` across five skips at a
# nearly-full queue, no starved period inside the truncate window (with the bare truncate shown to book
# one), whole-chunk cover pushes, §4.4's three position invariants across a skip, and the two waits the
# skip log reports: the track's own `head_silence` and the frame loop's `take_to_handoff_bound`. The
# verdict-words leg covers every string the screen can draw (`PASSED`, `FAILED <TERM>` for each of
# `text::TERMS`, and each with the `PAUSED` suffix).
#
# The #160 review round adds **§4.4's pause leg**, which had been recorded and never bounded: the model's
# own pause continuation is now held to `pause_to_freeze_bound` rather than to the literal 4 it capped itself
# with, and a second witness drives `tick()` at the cadence of a 1/2/3/8-period pass and reads the leg as
# `max(pass, FADE_PERIODS)` — the later of the deferral's floor and the main loop's turn — inside that bound.
# The pass term is the measured quantity, so the bound moves with the machine instead of against it (R13), and
# the equality test is what shows that term is load-bearing rather than slack.
#
# Same shape as `album-pack-check`: neutral cwd, explicit host target, a log, and a collected-test
# floor — a green that names nothing is not a green. The second leg is the stub-only build, which is
# what makes "a stub image links no codec at all" an observed fact rather than a claim about one test
# binary compiled with the default features.
#
# Since W3.5 the default features are the ULI2 triple, and `album_seam_host` is the **FLAC chain's**
# seam suite (`#![cfg(not(shape-uli2/clock-c32768))]`; the ULI2 chain's is `album-uli2-seam-test`).
# So it names the FLAC arm and bakes `album.toml --backend flac` first, rather than collecting zero tests under
# the default set. `album_ui_host` is codec-agnostic and runs under the default (product) features.
album-seam-test: toolchain-check
	$(ALBUM_FLAC_BAKE)
	@test $$(find $(ALBUM_CRATE_DIR)/tests -name 'album_seam_host.rs' | wc -l) -eq 1 \
	  || { echo "album-seam-test: $(ALBUM_CRATE_DIR)/tests/album_seam_host.rs is missing — the seam's host half has to exist before a backend arm can be believed"; exit 1; }
	@mkdir -p $(GATE_NEUTRAL_CWD)
	@cd $(GATE_NEUTRAL_CWD) && \
	  $(CARGO) test --release --manifest-path $(ALBUM_MANIFEST) --target $(HOST_TRIPLE) $(ALBUM_FLAC_BACKEND_FEATURES) --test album_seam_host > $(abspath $(ALBUM_SEAM_GATE_LOG)) 2>&1; \
	  status=$$?; \
	  cat $(abspath $(ALBUM_SEAM_GATE_LOG)); \
	  [ $$status -eq 0 ] && grep -q '^test result: ok\.' $(abspath $(ALBUM_SEAM_GATE_LOG)) \
	    || { echo "album-seam-test: the host suite did not pass — see $(ALBUM_SEAM_GATE_LOG)"; exit 1; }; \
	  n=$$(sed -n 's/^test result: ok\. \([0-9][0-9]*\) passed.*/\1/p' $(abspath $(ALBUM_SEAM_GATE_LOG))); \
	  [ -n "$$n" ] && [ "$$n" -ge 70 ] || { echo "album-seam-test: collected '$$n' tests, needs >= 70 — a green that names nothing is not a green (`BOOT` added the key held through the prompt (F13) and the transport that refuses every verb until its arm (F11))"; exit 1; }
	@cd $(GATE_NEUTRAL_CWD) && \
	  $(CARGO) test --release --manifest-path $(ALBUM_MANIFEST) --target $(HOST_TRIPLE) --test album_ui_host >> $(abspath $(ALBUM_SEAM_GATE_LOG)) 2>&1; \
	  status=$$?; \
	  [ $$status -eq 0 ] \
	    || { tail -n 40 $(abspath $(ALBUM_SEAM_GATE_LOG)); echo "album-seam-test: ui.rs's focus-model legs (album_ui_host) did not pass — see $(abspath $(ALBUM_SEAM_GATE_LOG))"; exit 1; }; \
	  u=$$(sed -n 's/^test result: ok\. \([0-9][0-9]*\) passed.*/\1/p' $(abspath $(ALBUM_SEAM_GATE_LOG)) | tail -1); \
	  [ -n "$$u" ] && [ "$$u" -ge 23 ] || { echo "album-seam-test: collected '$$u' focus-model tests, needs >= 23 — the ring, one owner, state survival, the transfer axis, the zero state, the cycle walking the declared ring with the boot screen out of it, the map, the verb table, the declared interaction fields including all four enter policies, the pane's kind read from the declared focus, the boot screen's refusal of every action but Start (§7.2, F10) and Select's backdrop toggle (§8.1 R3) are the whole of what ALBUM-UI.md §1-§3 can be witnessed against"; exit 1; }
	@cd $(GATE_NEUTRAL_CWD) && \
	  $(CARGO) build --release --manifest-path $(ALBUM_MANIFEST) --target $(HOST_TRIPLE) \
	    --no-default-features --features backend-stub >> $(abspath $(ALBUM_SEAM_GATE_LOG)) 2>&1 \
	    || { cat $(abspath $(ALBUM_SEAM_GATE_LOG)); echo "album-seam-test: the stub-only build failed — a stub image must link no codec at all (--no-default-features --features backend-stub)"; exit 1; }
	@echo "album-seam-test passed: the derived geometry matches the shipped FLAC figures, the manifest"
	@echo "  and its generated pins agree for every track, both backend arms satisfy PcmSource, the shipped"
	@echo "  track decodes to its fnv_pcm pin on the host, its FIFO bytes fold to the bake's fnv_fifo_l/fnv_fifo_r"
	@echo "  as the ROM will push them, a stub-only build links no decoder, the input seam's edges/debounce/"
	@echo "  autorepeat/control-map/chord rules hold and the REPLAY script lands on its own frames, the"
	@echo "  focus model's own legs hold (ALBUM-UI.md §1-§2, UI-1d: the chrome ring wraps, one action has one"
	@echo "  owner, both panes remember their positions, Up is the transfer axis and a scene's edge is its"
	@echo "  own, R8's zero state ignores everything but Start and the cycle, and §2.1's map is §5.3's table"
	@echo "  plus the precedence order), the"
	@echo "  painted position obeys §4.4's three invariants with a saturating lead, the hand-off gain"
	@echo "  and §4.4's pause contract hold: a fade is monotone to silence and back, applied to the DMA slot"
	@echo "  and never the ring, and a pause/resume keeps the position exact with no underflow, and §4.4's"
	@echo "  skip lands the new track at prime+1 periods with no stale audio and no underflow, with the"
	@echo "  hand-off's waits split into the track's own lead-in and the frame loop's bounded share, and a"
	@echo "  track's end advances through the same hand-off minus the truncate while the album's last track"
	@echo "  stops and starts nothing. The deferral is witnessed on the post-gain stream: the ramped chunk is"
	@echo "  served (played out) before the freeze, and across a pause/resume the bytes handed to rearm_dma are"
	@echo "  the source's own, contiguous, with only the two declared ramp windows differing. PR-3c's starved"
	@echo "  resume is tested on the host because no ROM arm this repo has measured has ever needed it: the press"
	@echo "  is routed by what the ring answers (its verdict compared against take_chunk at every boundary depth),"
	@echo "  a ring that cannot prime refills to PREFILL_SAMPLES in PREFILL_FRAMES passes with no period served,"
	@echo "  no clock movement and no dropped sample, its stream still the source's byte for byte, a ring that"
	@echo "  can prime pays nothing for that branch, and the wait holds inside resume_to_audio_bound at four pass"
	@echo "  lengths while the state that feeds the ring is kept apart from the state a pass may be timed on."

# The layout generator's own gate (2a PR-1: §11's 2a row, §9.0's register, D9). `album-layout-gen`
# is a step inside `scripts/album_bake.py` and `make album-bake` already runs it, so this target
# exists to make its *test* reachable by name — it is host-only, needs no audio and no ROM, and it
# is deliberately not a prerequisite of `album-rom`: a ROM build gets the layout through the bake,
# and this is the half that says the generator answers for its own numbers. Three legs:
#   1. the tracked spec exists exactly once, so the gate cannot be green against a spec that went
#      missing or was duplicated (the same shape as the two host gates' input legs);
#   2. `--layout-self-test` exits 0 AND the log names what it proved: every §9.0 register row fired
#      by id (9 of 9), no failed summary line, and a floor on the reproduction legs — because an
#      exit status alone would be satisfied by a run that measured nothing. Each leg of that run
#      prints where its expected number comes from (`plan` / `spec` / `arithmetic`), which is what
#      D9 asks for; a leg whose two sides are the same path is not evidence. From 2b PR-(1) it
#      also requires the two budget rows re-homed from Phase 3 (`over-budget`, `over-track-count`)
#      to fire by id, each with its negative direction;
#   3. the generated module is byte-reproducible, the same way `album-pack-check` holds assets.rs:
#      emit twice, compare, and witness the comparison negatively with one flipped byte;
#   4. the Rust half — the three claims a Python tool cannot make: that `meta::parse` refuses a
#      manifest whose grid is not the one the generated module declares (the boot backstop, run
#      against the real baked blob), that the fixture's titles are measured against the declared
#      box from the generated advance table rather than counted, that none of them is drawn with
#      §5.5's elision marker at that box while a synthetic over-long string is (both measurement
#      paths, agreeing on the same strings), and that the two generated modules name one variant
#      (`assets::LAYOUT_VARIANT` ↔ `layout::LAYOUT_ID`) — the staleness a
#      compiling build cannot see, and the one `assets.rs`'s own comment promises a host test
#      asserts. The filters are named so a leg that vanished from the suite fails here rather than
#      passing for lack of a `--filter` match;
#   5. from 2b PR-(1), the machine-readable report is the spec's second rendering and is held to the
#      same rule as `layout.rs`: `--emit-report` twice must produce identical bytes, the comparison
#      is witnessed negatively with one flipped byte, and the report must actually carry the
#      per-scene `kind`/`resident` fields, the resident-set split, a labelled cycle term and the ROM
#      verdict — a deterministic file that omitted them would pass a byte comparison and say nothing.
# Since W3.5 the bar/title/variant legs it filters out of `album_pack_host` are the FLAC suite's
# (that suite is FLAC-chain-gated), so this target bakes and builds the FLAC A/B arm for them. The
# layout itself is codec-independent: both arms bake the same `album.toml`.
album-layout-test: toolchain-check
	$(ALBUM_FLAC_BAKE)
	@test $$(find $(ALBUM_CRATE_DIR) -maxdepth 1 -name 'layout_spec.toml' | wc -l) -eq 1 \
	  || { echo "album-layout-test: $(ALBUM_LAYOUT_SPEC) is missing or duplicated — one tracked layout spec, or this gate is measuring nothing"; exit 1; }
	@command -v python3 >/dev/null 2>&1 \
	  || { echo "album-layout-test: 'python3' is not on PATH — the generator and its self-test are host tools"; exit 1; }
	@mkdir -p $(GATE_NEUTRAL_CWD)
	@cd $(GATE_NEUTRAL_CWD) && python3 $(abspath scripts/album_bake.py) --layout-self-test > $(abspath $(ALBUM_LAYOUT_GATE_LOG)) 2>&1; \
	  status=$$?; \
	  tail -n 25 $(abspath $(ALBUM_LAYOUT_GATE_LOG)); \
	  [ $$status -eq 0 ] \
	    || { echo "album-layout-test: the layout self-test refused — see $(ALBUM_LAYOUT_GATE_LOG)"; exit 1; }; \
	  grep -q '^  register rows fired: 30 of 30$$' $(abspath $(ALBUM_LAYOUT_GATE_LOG)) \
	    || { echo "album-layout-test: §9.0's register did not fire all of its rows by id (2a's nine + ALBUM-UI.md §6's ten interaction rows + BOOT's scene-registry row + note (5) ruling 4's two OBJ-reservation rows + CHROME-ART-2's skin and pattern rows + CHROME-OBJ step (d)'s two offset rows + CHROME-ART-3's item-box and icon-mapping rows) — see $(ALBUM_LAYOUT_GATE_LOG)"; exit 1; }; \
	  grep -q '^  budget rows fired: 2 of 2$$' $(abspath $(ALBUM_LAYOUT_GATE_LOG)) \
	    || { echo "album-layout-test: the two budget rows 2b PR-(1) re-homed (over-budget, over-track-count) did not both fire by id — see $(ALBUM_LAYOUT_GATE_LOG)"; exit 1; }; \
	  grep -q '^  scene schema legs fired: 4 of 4$$' $(abspath $(ALBUM_LAYOUT_GATE_LOG)) \
	    || { echo "album-layout-test: the per-scene kind/resident schema did not refuse its four wrong specs (unknown kind, missing resident, the retired count, a bad shares_image) — see $(ALBUM_LAYOUT_GATE_LOG)"; exit 1; }; \
	  grep -q '^  chrome palette legs fired: 6 of 6$$' $(abspath $(ALBUM_LAYOUT_GATE_LOG)) \
	    || { echo "album-layout-test: CHROME-ART-1's palette refusals (unreadable, roles x2, contrast floor, slot 0) and its quantisation warning did not all fire by id — see $(ALBUM_LAYOUT_GATE_LOG)"; exit 1; }; \
	  grep -q '^  chrome pattern legs passed: 8 of 8$$' $(abspath $(ALBUM_LAYOUT_GATE_LOG)) \
	    || { echo "album-layout-test: CHROME-ART-2's pattern legs (five spec refusals, both variants' default skin byte-identical to the pre-skin fills, rounded-tile's ruled remap) did not all hold — see $(ALBUM_LAYOUT_GATE_LOG)"; exit 1; }; \
	  grep -q '^  chrome icon legs passed: 6 of 6$$' $(abspath $(ALBUM_LAYOUT_GATE_LOG)) \
	    || { echo "album-layout-test: CHROME-ART-3's icon legs (a missing drawing refused, every ink pixel inside the focus ring's clear window, the four drawings distinct) and #275's themed-ring legs (stroke below the floor, a skin fill outside the ring's over, unmapped ring colours) did not all hold — see $(ALBUM_LAYOUT_GATE_LOG)"; exit 1; }; \
	  ! grep -q 'SELF-TEST FAILED' $(abspath $(ALBUM_LAYOUT_GATE_LOG)) \
	    || { echo "album-layout-test: a reproduction leg failed — see $(ALBUM_LAYOUT_GATE_LOG)"; exit 1; }; \
	  n=$$(grep -c '  ok   <-' $(abspath $(ALBUM_LAYOUT_GATE_LOG))); \
	  [ "$$n" -ge 126 ] || { echo "album-layout-test: '$$n' legs passed, needs >= 126 — a green that names nothing is not a green (2b PR-(3) raised the floor with the shares_image leg)"; exit 1; }
	@first=$$(mktemp -d); \
	  python3 scripts/album_bake.py --emit-layout >/dev/null || { rm -rf $$first; exit 1; }; \
	  cp $(ALBUM_LAYOUT_RS) $$first/layout.rs || { rm -rf $$first; exit 1; }; \
	  python3 scripts/album_bake.py --emit-layout >/dev/null || { rm -rf $$first; exit 1; }; \
	  cmp -s $$first/layout.rs $(ALBUM_LAYOUT_RS) \
	    || { echo "album-layout-test: the generated src/layout.rs differs between two runs — it is not reproducible"; rm -rf $$first; exit 1; }; \
	  cp $$first/layout.rs $$first/layout.mutant.rs; \
	  python3 -c 'import sys; p = sys.argv[1]; d = bytearray(open(p, "rb").read()); d[0] ^= 0xFF; open(p, "wb").write(d)' $$first/layout.mutant.rs; \
	  cmp -s $$first/layout.mutant.rs $(ALBUM_LAYOUT_RS) \
	    && { echo "album-layout-test: the layout comparison passed two files that differ by one byte — the byte leg is not witnessing anything"; rm -rf $$first; exit 1; } \
	    || echo "  layout reproducibility leg: one flipped byte is reported as a difference (negative control)"; \
	  rm -rf $$first
	@first=$$(mktemp -d); \
	  python3 scripts/album_bake.py --emit-report $$first/report-1.txt >/dev/null \
	    || { echo "album-layout-test: --emit-report failed"; rm -rf $$first; exit 1; }; \
	  python3 scripts/album_bake.py --emit-report $$first/report-2.txt >/dev/null \
	    || { rm -rf $$first; exit 1; }; \
	  cmp -s $$first/report-1.txt $$first/report-2.txt \
	    || { echo "album-layout-test: the layout report differs between two emits — the spec -> report pipeline is not deterministic"; rm -rf $$first; exit 1; }; \
	  for key in 'schema=album-layout-report/1' 'scene_art_kind=art' 'scene_blank_resident=true' \
	             'pool_scene_resident=0' 'pool_scene_projection=271' 'scene_meter_kind=viz' 'cycles_bar_cell_tag=measured' \
	             'cycles_scene_switch_tag=measured' 'render_probe_at=2b PR-(2)' \
	             'render_l4_max_refs=45' 'scene_title_card_shares_image=art' \
	             'rom_verdict=not computed'; do \
	    grep -qF "$$key" $$first/report-1.txt \
	      || { echo "album-layout-test: the report does not carry '$$key' — the machine-readable half is not saying what it must (per-scene kind/resident, the resident-set split, a labelled cycle term, the ROM verdict)"; rm -rf $$first; exit 1; }; \
	  done; \
	  cp $$first/report-1.txt $$first/report.mutant.txt; \
	  python3 -c 'import sys; p = sys.argv[1]; d = bytearray(open(p, "rb").read()); d[0] ^= 0xFF; open(p, "wb").write(d)' $$first/report.mutant.txt; \
	  cmp -s $$first/report.mutant.txt $$first/report-1.txt \
	    && { echo "album-layout-test: the report comparison passed two files that differ by one byte — that leg is not witnessing anything"; rm -rf $$first; exit 1; } \
	    || echo "  layout report reproducibility leg: one flipped byte is reported as a difference (negative control)"; \
	  rm -rf $$first
	@mkdir -p $(GATE_NEUTRAL_CWD)
	@cd $(GATE_NEUTRAL_CWD) && \
	  $(CARGO) test --release --manifest-path $(ALBUM_MANIFEST) --target $(HOST_TRIPLE) $(ALBUM_FLAC_BACKEND_FEATURES) --test album_pack_host -- bar >> $(abspath $(ALBUM_LAYOUT_GATE_LOG)) 2>&1; \
	  status=$$?; \
	  [ $$status -eq 0 ] && grep -q '^test result: ok\.' $(abspath $(ALBUM_LAYOUT_GATE_LOG)) \
	    || { tail -n 40 $(abspath $(ALBUM_LAYOUT_GATE_LOG)); echo "album-layout-test: the bar-grid host legs did not pass — see $(ALBUM_LAYOUT_GATE_LOG)"; exit 1; }; \
	  n=$$(sed -n 's/^test result: ok\. \([0-9][0-9]*\) passed.*/\1/p' $(abspath $(ALBUM_LAYOUT_GATE_LOG)) | tail -1); \
	  [ -n "$$n" ] && [ "$$n" -ge 4 ] || { echo "album-layout-test: collected '$$n' bar-grid tests, needs >= 4 — the boot backstop's legs are not in the suite any more"; exit 1; }
	@cd $(GATE_NEUTRAL_CWD) && \
	  $(CARGO) test --release --manifest-path $(ALBUM_MANIFEST) --target $(HOST_TRIPLE) $(ALBUM_FLAC_BACKEND_FEATURES) --test album_pack_host -- title >> $(abspath $(ALBUM_LAYOUT_GATE_LOG)) 2>&1; \
	  status=$$?; \
	  [ $$status -eq 0 ] \
	    || { tail -n 40 $(abspath $(ALBUM_LAYOUT_GATE_LOG)); echo "album-layout-test: the measured-title host legs did not pass — see $(ALBUM_LAYOUT_GATE_LOG)"; exit 1; }; \
	  m=$$(sed -n 's/^test result: ok\. \([0-9][0-9]*\) passed.*/\1/p' $(abspath $(ALBUM_LAYOUT_GATE_LOG)) | tail -1); \
	  [ -n "$$m" ] && [ "$$m" -ge 4 ] || { echo "album-layout-test: collected '$$m' title tests, needs >= 4 — a filter that matched nothing is a green that names nothing"; exit 1; }
	@cd $(GATE_NEUTRAL_CWD) && \
	  $(CARGO) test --release --manifest-path $(ALBUM_MANIFEST) --target $(HOST_TRIPLE) $(ALBUM_FLAC_BACKEND_FEATURES) --test album_pack_host -- variant >> $(abspath $(ALBUM_LAYOUT_GATE_LOG)) 2>&1; \
	  status=$$?; \
	  [ $$status -eq 0 ] \
	    || { tail -n 40 $(abspath $(ALBUM_LAYOUT_GATE_LOG)); echo "album-layout-test: the pinned-variant host leg did not pass — see $(ALBUM_LAYOUT_GATE_LOG)"; exit 1; }; \
	  v=$$(sed -n 's/^test result: ok\. \([0-9][0-9]*\) passed.*/\1/p' $(abspath $(ALBUM_LAYOUT_GATE_LOG)) | tail -1); \
	  [ -n "$$v" ] && [ "$$v" -ge 1 ] || { echo "album-layout-test: collected '$$v' variant-agreement tests, needs >= 1 — the generated assets.rs names this leg in its own `LAYOUT_VARIANT` comment, so it may not vanish quietly"; exit 1; }
	@cd $(GATE_NEUTRAL_CWD) && \
	  $(CARGO) test --release --manifest-path $(ALBUM_MANIFEST) --target $(HOST_TRIPLE) --test album_surface_host >> $(abspath $(ALBUM_LAYOUT_GATE_LOG)) 2>&1; \
	  status=$$?; \
	  [ $$status -eq 0 ] \
	    || { tail -n 60 $(abspath $(ALBUM_LAYOUT_GATE_LOG)); echo "album-layout-test: the surface's host legs did not pass — see $(ALBUM_LAYOUT_GATE_LOG)"; exit 1; }; \
	  s=$$(sed -n 's/^test result: ok\. \([0-9][0-9]*\) passed.*/\1/p' $(abspath $(ALBUM_LAYOUT_GATE_LOG)) | tail -1); \
	  [ -n "$$s" ] && [ "$$s" -ge 50 ] || { echo "album-layout-test: collected '$$s' surface tests, needs >= 50 — the boot frame, the redraw rule, the clock, the bar, the line cut, the tile indices, the tiles, the palettes, the selected skin's fills (CHROME-ART-2), the two rectangles, the bar-cell conversion, the bar's three §9.3 legs — follows the song and is full at the end of its track, at most one move per displayed second at every stride and length, and the uncapped control that names the defect the cap exists to stop (ALBUM-UI.md §9.3), the icon packing, the source-aware composite, the batch's overflow count, the page fill, the layered fall-through, the focus ring's placement leg (ALBUM-UI.md §4.2 option C, UI-4: a 16x16 OBJ centred on the item's cell, with no map cells for the indicator), the list scene drawing its own window through the generic text row with marks placed by kind (ALBUM-UI.md §5.2), the boot screen painting the card composition plus a prompt that fits its declared box (§6.1, §7.2), and the boot prompt drawing the play triangle with no pause bar anywhere on the frame (§7.2's inert chrome) are the whole of what 2a draws, and the chrome's OBJ index plan is six more legs (§11 note (5), ruling 4b): every hot cell owns exactly one OAM entry and the entries are the derived count, nothing outside a declared box owns one, an element's object heights add up to its declared pitch, every OBJ tile the plan reserves comes from a table that already exists, and the atlas is the top of OBJ tile memory where the loader's allocator cannot reach, and the chrome's OBJ palette bank is the top of OBJ palette memory with exactly one bank because every block indexes the same role table; and CHROME-OBJ's presentation module is five more (§11 note (5), ladder step (b)): every chrome write a run makes lands on an OAM entry in the chrome's range and none stays on the map, the composite through the OBJ path is the composite through the map pixel for pixel, a glyph column is one 8x16 object whose lower half is the next atlas tile with its attributes encoding the plan, the shadow is sparse and a blank column hides its object, and the boot upload is the plan's three tile blocks verbatim; and step (d)'s one: a declared dy_px moves a bar cell's object and not its cell, entry or tile, and keeps it inside its band (the composite leg holds the moved drawing pixel for pixel)"; exit 1; }
	@echo "album-layout-test passed: §9.0's nine fireable 2a refusals each fired by id on a spec written"
	@echo "  to be wrong about it, the measured face/interaction geometry reproduces from the tracked files"
	@echo "  with every expected number labelled by its source, the declared bar grid reaches the ALBM1 header"
	@echo "  and the generated module and the three agree (and disagree by name when they do not), the two"
	@echo "  generated modules name one variant, and none of the four retired character-count names survives"
	@echo "  in the product or in its tests (the verdict line's measured \`text::COLUMNS = 30\` is a different"
	@echo "  bound, and §5.5 says so). Every declared face is tracked with its licence, and src/layout.rs is"
	@echo "  byte-identical across two runs, the comparison witnessed negatively. The surface's own legs read"
	@echo "  the map writes a frame produces: the boot frame is the declared band stack with the title, the"
	@echo "  clock, the state word and the control drawings in their slots (the start slot's play/pause"
	@echo "  pair swapped on a state change, and its two silhouettes read with colour removed); a still frame writes nothing"
	@echo "  and a track change writes one element; the clock bumps on whole seconds and restarts on a new visit; every"
	@echo "  bar fill position draws its own pixel count; a painted sample position converts to a bar cell;"
	@echo "  the icon tiles pack left-pixel-low-nibble; the composite reads the tileset a write names; a"
	@echo "  full batch reports its drops; the page fill covers every visible cell; the text layer falls"
	@echo "  through to the band art; and no drawn line is longer than its box. The focus indicator is a"
	@echo "  16x16 OBJ from UI-4 (ALBUM-UI.md §4.2 option C): the host leg pins the placement rule (the"
	@echo "  item's cell moved 4 px up and left, on the screen for every slot) and asserts that a focus"
	@echo "  move writes no map cells, because the ring is not on the map. From 2b PR-(1) the scene"
	@echo "  schema is echoed as per-scene kind/resident/own-tile terms, the pool audit is a resident-set"
	@echo "  walk (resident + projection, so a scene landing moves a term and changes no total), the two"
	@echo "  re-homed cart verdicts fire by id, and the machine-readable report is byte-identical across"
	@echo "  two emits."
	@echo "  See $(ALBUM_LAYOUT_GATE_LOG) for the legs and their sources."

# The glyph atlas's own gate (§5.5a PR-2: its steps 2-5, and the §9.0 register rows this tool adds).
# Deliberately a target of its own rather than more legs inside `album-layout-test`, and the reason
# is §9.0's own rule — a gate's critical path may not run through a tool it has not built. The
# layout gate's inputs are all in-tree TOML and its own emitter; nothing there needs fontTools, and
# adding a font dependency to it would make a layout refusal cost a font install. The atlas is a
# second emitter over the same tracked face, so what it has to prove is not that the face resolves
# (the layout gate proves that) but that the atlas and the layout table cannot drift. Four legs:
#   1. the inputs are present and single: exactly one tracked `layout_spec.toml` (the atlas resolves
#      the face through `album_bake.layout_for`, so that file is this gate's input too), and
#      python3 with fontTools importable — reported by name, as everywhere else here;
#   2. `--self-test` exits 0 AND says what it proved: the leg count is read out of the log and
#      floored, no line may report FAIL, and the summary must report zero failures — an exit status
#      alone would be satisfied by a run that measured nothing. Four of this tool's refusal ids are
#      fired on fixture specs written to be wrong about them (a variant reaching for a second face in
#      a static atlas; a raster off the tile grid; a contour that does not fit its cell; a bitmap
#      face with no outlines to scanline); a fifth, `atlas-ink-not-matching-outline`, is the tool's
#      own bug path and is printed as named-but-not-fired rather than hidden. The elision half of
#      §5.5 is legged here too, on the things only this tool can see: that the px path (`measure`,
#      summing the slots the pixels come from) and the font-unit path (`album_bake.FaceMetrics`) are
#      one number on this face because every advance lands on the pixel grid; that the case table it
#      writes into the module fits, is maximal, is labelled with the declared element each box belongs
#      to, and actually reaches the box of the element that draws titles rather than only the widest
#      text box in the variant; that a wider declared box never draws a shorter line, scanned 1 px at
#      a time down to the point where the bake would refuse the box instead; and that no box this
#      variant declares is that narrow.
#   3. `--check` passes against the module `make album-bake` just wrote (§5.5a step 5's named
#      check), and the module is byte-reproducible across two emits — copied BEFORE the second
#      emit, compared after it, and witnessed negatively with one flipped byte;
#   4. the Rust half, which no Python leg can make: the generated module COMPILES for the host, so
#      its `const _: () = assert!` items run in the compiler — the atlas's own invariants (every
#      slot index in range, the atlas length equal to cells × tiles-per-row × 8 words, the declared
#      codepoints strictly increasing, the blank sentinel exactly at U+0020) and the six it restates
#      from `src/layout.rs` (`FACES[0]`'s id and raster, `LINE_PX`, `TILE_ROWS`, `OUTLINED_GLYPHS`,
#      `ATLAS_TILES`), plus the four text elements' pitch-vs-line-box check. A generator that
#      changed the face, the cut or the line box and left the other module behind is a build
#      failure, not a review finding. The ARM half of the module (`vram::tile_set`, the
#      `TileSet::new` static-lifetime contract) is compiled by `album-rom`, where agb is in scope.
#   5. the module's OWN suite runs, filtered to `glyphs::` with a floor on the count. The filter is
#      what the floor is for: the generator writes `#[cfg(test)] mod tests` into the artifact,
#      twelve of them, and a filter that matched none of them is green (§9.0's rule). They check the
#      module's API, which is what a caller in surface.rs will rely on: that the fixture the 4bpp
#      bit order is read through really is asymmetric (its mirror must NOT match), that no two
#      glyphs share a cell, that the blank sentinel is agb's and that only space uses it, that a
#      character outside the cut is a `None` and a count rather than a zero-width drawing, that
#      `measure` and `tilemap_px` are different numbers for a proportional face, and — the §5.5
#      half — that `elide` cuts exactly where `album_bake.FaceMetrics.elide` said it would on every
#      pinned case (three real boxes: the title element's, the widest and the narrowest text box in
#      the variant), that the cut is at the last whole glyph that fits rather than an earlier one,
#      that the marker is three periods this cut carries and not a U+2026 this cut does not, that no
#      declared box produces the degenerate answer, and that `fit` keeps "unwritten" and "overflows"
#      two separate numbers.
ALBUM_GLYPHS_TEST_FLOOR ?= 10
album-glyphs-test: toolchain-check album-bake
	@test $$(find $(ALBUM_CRATE_DIR) -maxdepth 1 -name 'layout_spec.toml' | wc -l) -eq 1 \
	  || { echo "album-glyphs-test: $(ALBUM_LAYOUT_SPEC) is missing or duplicated — the atlas resolves its face through the same tracked spec, so this gate is measuring nothing without it"; exit 1; }
	@command -v python3 >/dev/null 2>&1 \
	  || { echo "album-glyphs-test: 'python3' is not on PATH — the atlas generator and its self-test are host tools"; exit 1; }
	@python3 -c 'import fontTools' >/dev/null 2>&1 \
	  || { echo "album-glyphs-test: fontTools is not importable — §5.5a step 1, and the generator reads the tracked .ttf through it"; exit 1; }
	@mkdir -p $(GATE_NEUTRAL_CWD)
	@cd $(GATE_NEUTRAL_CWD) && python3 $(abspath scripts/album_glyphs.py) --self-test > $(abspath $(ALBUM_GLYPHS_GATE_LOG)) 2>&1; \
	  status=$$?; \
	  tail -n 30 $(abspath $(ALBUM_GLYPHS_GATE_LOG)); \
	  [ $$status -eq 0 ] \
	    || { echo "album-glyphs-test: the atlas generator's self-test refused — see $(ALBUM_GLYPHS_GATE_LOG)"; exit 1; }; \
	  ! grep -q 'FAIL' $(abspath $(ALBUM_GLYPHS_GATE_LOG)) \
	    || { echo "album-glyphs-test: a self-test leg reported FAIL — see $(ALBUM_GLYPHS_GATE_LOG)"; exit 1; }; \
	  n=$$(sed -n 's/^legs: \([0-9][0-9]*\), failures: 0$$/\1/p' $(abspath $(ALBUM_GLYPHS_GATE_LOG)) | tail -1); \
	  [ -n "$$n" ] && [ "$$n" -ge 30 ] \
	    || { echo "album-glyphs-test: '$$n' legs passed, needs >= 30 — a green that names nothing is not a green"; exit 1; }
	@cd $(GATE_NEUTRAL_CWD) && python3 $(abspath scripts/album_glyphs.py) --check >> $(abspath $(ALBUM_GLYPHS_GATE_LOG)) 2>&1 \
	  || { tail -n 20 $(abspath $(ALBUM_GLYPHS_GATE_LOG)); echo "album-glyphs-test: $(ALBUM_GLYPHS_RS) is not what this tree derives from its tracked face — §5.5a step 5's check"; exit 1; }
	@first=$$(mktemp -d); \
	  python3 scripts/album_glyphs.py --emit >/dev/null || { rm -rf $$first; exit 1; }; \
	  cp $(ALBUM_GLYPHS_RS) $$first/glyphs.rs || { rm -rf $$first; exit 1; }; \
	  python3 scripts/album_glyphs.py --emit >/dev/null || { rm -rf $$first; exit 1; }; \
	  cmp -s $$first/glyphs.rs $(ALBUM_GLYPHS_RS) \
	    || { echo "album-glyphs-test: the generated src/glyphs.rs differs between two runs — it is not reproducible"; rm -rf $$first; exit 1; }; \
	  cp $$first/glyphs.rs $$first/glyphs.mutant.rs; \
	  python3 -c 'import sys; p = sys.argv[1]; d = bytearray(open(p, "rb").read()); d[0] ^= 0xFF; open(p, "wb").write(d)' $$first/glyphs.mutant.rs; \
	  cmp -s $$first/glyphs.mutant.rs $(ALBUM_GLYPHS_RS) \
	    && { echo "album-glyphs-test: the atlas comparison passed two files that differ by one byte — the byte leg is not witnessing anything"; rm -rf $$first; exit 1; } \
	    || echo "  atlas reproducibility leg: one flipped byte is reported as a difference (negative control)"; \
	  rm -rf $$first
	@cd $(GATE_NEUTRAL_CWD) && $(CARGO) build --release --manifest-path $(ALBUM_MANIFEST) --target $(HOST_TRIPLE) >> $(abspath $(ALBUM_GLYPHS_GATE_LOG)) 2>&1; \
	  status=$$?; \
	  [ $$status -eq 0 ] \
	    || { tail -n 40 $(abspath $(ALBUM_GLYPHS_GATE_LOG)); echo "album-glyphs-test: the generated atlas does not compile for the host, so its const asserts against src/layout.rs never ran — see $(ALBUM_GLYPHS_GATE_LOG)"; exit 1; } \
	    || echo "  cross-module const asserts: compiled, against the src/layout.rs this bake wrote"
	@cd $(GATE_NEUTRAL_CWD) && $(CARGO) test --release --manifest-path $(ALBUM_MANIFEST) --target $(HOST_TRIPLE) --lib -- glyphs:: >> $(abspath $(ALBUM_GLYPHS_GATE_LOG)) 2>&1; \
	  status=$$?; \
	  [ $$status -eq 0 ] \
	    || { tail -n 40 $(abspath $(ALBUM_GLYPHS_GATE_LOG)); echo "album-glyphs-test: the generated atlas's own suite failed — see $(ALBUM_GLYPHS_GATE_LOG)"; exit 1; }; \
	  n=$$(grep -c '^test glyphs::tests::' $(abspath $(ALBUM_GLYPHS_GATE_LOG)) 2>/dev/null || echo 0); \
	  [ "$$n" -ge $(ALBUM_GLYPHS_TEST_FLOOR) ] \
	    || { echo "album-glyphs-test: $$n tests from src/glyphs.rs ran, needs >= $(ALBUM_GLYPHS_TEST_FLOOR) — the filter matched nothing"; exit 1; }; \
	  echo "  the module's own suite: $$n tests, floor $(ALBUM_GLYPHS_TEST_FLOOR) — the bit-order fixture proved asymmetric, one cell per glyph, agb's blank tile, no slot outside the cut, measure against tilemap_px, and §5.5's elide cut where the bake's own elide cut"
	@echo "album-glyphs-test passed: the atlas generator's self-test is green, and the log names every leg it"
	@echo "  ran with the source of its expected number — the fontTools preamble, the scanline raster against a"
	@echo "  hand-computed square at a scale no float would agree with, the 8×8 bit order both ends of the wire"
	@echo "  read, the 4bpp word assembly, the even-odd/non-zero fill rules measured to agree on the tracked cut,"
	@echo "  the pool term as max/present/absent, and four of §9.0's register ids fired on specs written to be"
	@echo "  wrong about them. src/glyphs.rs is byte-identical across two emits, the comparison witnessed"
	@echo "  negatively, and it matches what this tree's tracked face derives. The module compiles, which is"
	@echo "  where its counts are tied to src/layout.rs's: one face id, one raster, one line box, one outlined"
	@echo "  count, or the build fails. The module's own tests then run: the fixture the 4bpp bit"
	@echo "  order is read through is named, and proved asymmetric by the mirror of it failing to match; and"
	@echo "  §5.5's elision cuts where the bake's Python copy of the rule said, at the last whole glyph,"
	@echo "  with a marker this cut carries. No cycle figure is claimed by this gate: the atlas's cost is"
	@echo "  the 6,016 bytes of tile data its own length asserts, and a draw cost would be a measurement"
	@echo "  of a draw path that PR-(3) has not written yet."
	@echo "  See $(ALBUM_GLYPHS_GATE_LOG) for the legs and their sources."

# The playback ROM (PR-3a step iii): `ALBM1` + the packed blobs → the app's own chain at 16,384 Hz.
# It boots, verifies its own album (§D-C), plays track 1 end to end through the shipped feeder, and
# prints its `[album-rom]` ledger; like every playback ROM here it ends in `loop {}`.
#
# `album-bake` is a **prerequisite on purpose** (R11, §2.3(4)): a build must not be able to skip the
# pack step and link yesterday's blob, so a stale `albm1.bin`/`assets.rs` cannot reach an image.
# Run it and read the log: `timeout -k 5 600 $(GBA_TEST_RUNNER) $(ALBUM_ROM) > $(ALBUM_ROM_RUN_LOG)`,
# and remember that exit 124 IS the passing result (the ROM reached its `loop {}`). The old 240 s
# was a guess with no recorded headroom — a 30 s clip plus a full cold re-decode and two folds — and
# is now 600 s. The ROM times itself in **CPU cycles** (`gba_audio_hw::CycleCounter`, read before
# the audio chain arms and printed as `boot: parse=…c open=…c gate=…c prefill=…c total=…c`), so the
# image can say what a human waited for; ÷ 16,777,216 is seconds on any GBA. The 600 s leash is a
# backstop for the post-verdict `loop {}`, not a budget line.
#
# This is the **audited** artifact and the one AP-1 runs: the default features include `deep-audit`,
# which is the post-audio content proof (~817,429,485 c) plus the full asset fold (~439,233,721 c) =
# ~75 s of CPU. That is the price of a gate artifact. `make album-player-rom` drops the flag when
# what you want is something to sit in front of, and its verdict line says the terms were SKIPPED.
# `make album-rom` — **the** product image, for the selected backend (`BACKEND=uli2|flac`, default
# uli2): the bake, the build and the memory gate, one rule for both codecs.
album-rom: album-bake album-rom-build

# **The build half, parameterised by `$(BACKEND)`** (W3.4a), shared by `album-rom` and
# `album-rom-test`. It carries the **memory gate** on both arms, because every product build should
# answer it, not one test target: `.iwram` <= 32,768 B and EWRAM sections <= 262,144 B, measured from
# `size -A` by the *address* each section is placed at rather than by its name (AGENTS.md gotcha 13).
# The ULI2 arm puts ~100 KiB of Huffman tables in EWRAM and `HotState` in IWRAM, so a link that overruns
# either is a build failure here, not something a cartridge session discovers.
album-rom-build: toolchain-check
	cd $(ALBUM_CRATE_DIR) && $(CARGO) build --release --target $(TARGET_SPEC) \
	  $(ALBUM_BACKEND_FEATURES) --features deep-audit --bin album-play
	agb-gbafix $(ALBUM_ROM_BIN) -o $(ALBUM_BACKEND_ROM)
	@ls -l $(ALBUM_BACKEND_ROM)
	@$(call SIZE_CHECK,$(ALBUM_ROM_BIN))
	@$(SIZE) -A $(ALBUM_ROM_BIN) | grep -E '^(File|\.text|\.iwram|\.ewram|\.bss)'
	@iwram=$$($(SIZE) -A $(ALBUM_ROM_BIN) | awk '$$3 >= 50331648 && $$3 < 50364416 { n += $$2 } END { print n + 0 }'); \
	ewram=$$($(SIZE) -A $(ALBUM_ROM_BIN) | awk '$$3 >= 33554432 && $$3 < 33816576 { n += $$2 } END { print n + 0 }'); \
	iwram_end=$$($(SIZE) -A $(ALBUM_ROM_BIN) | awk '$$3 >= 50331648 && $$3 < 50364416 { e = $$3 + $$2; if (e > m) m = e } END { print (m > 0 ? m : 50331648) }'); \
	budget=$$((50364160 - iwram_end)); \
	echo "  memory gate: iwram=$$iwram / 32768 B · ewram=$$ewram / 262144 B · stack budget=$$budget B (floor 0x$$(printf '%08X' $$iwram_end), SP 0x03007F00)"; \
	[ "$$iwram" -le 32768 ] || { echo "album-rom: .iwram is $$iwram B of 32,768 — the codec's hot state does not fit beside the app; this is the memory gate, not a warning"; exit 1; }; \
	[ "$$ewram" -le 262144 ] || { echo "album-rom: EWRAM sections are $$ewram B of 262,144 — the tables and the ring do not fit; this is the memory gate, not a warning"; exit 1; }; \
	[ "$$budget" -ge $(ALBUM_STACK_BUDGET_MIN) ] || { echo "album-rom: the stack budget is $$budget B, below the declared worst-case stack of $(ALBUM_STACK_BUDGET_MIN) B (main frame + decode descent + IRQ amplification + unsampled band + hardware budget; HARDWARE-CRASH.md §14) — placed .iwram has grown into the stack's room, and the crash this gate's floor exists to prevent is the one that arrives on hardware, not here; shrink the placed region (the #321 pattern: move a table to .ewram) or re-derive the floor from a fresh stack-probe measurement — never lower the floor to fit"; exit 1; }
	@echo "  backend: $(BACKEND)"
	@echo "  run: timeout -k 5 600 $(GBA_TEST_RUNNER) $(ALBUM_BACKEND_ROM) > $(ALBUM_ROM_RUN_LOG) 2>&1"
	@echo "  judge by the log, never by the exit status. A Start-gated image with no scripted key ends"
	@echo "  at its boot prompt and prints no verdict: that is the product's behaviour, not a failure. A"
	@echo "  run that reaches 'verdict PASSED' then loops forever, so the timeout's exit 124 IS the pass."

# **`album-iwram-pins-test` — the ULI2 IWRAM-pin guarantee, read from the placed image (2027-01-04).**
# `album-rom-build` bounds `.iwram` with a **ceiling**, and a ceiling cannot see content leaving:
# un-pin a table, drop `HotState` back to `.bss`, or flip the `ewram-tables` arm and the memory gate
# reads smaller and *greener* while the product frame silently pays cartridge wait states. A TTS-
# hosted image is exactly the build where such a flip is *intended* for one arm and a defect for the
# other, so the property is now asserted per arm as bytes, from `nm -S` on the linked ELF
# (`scripts/album_iwram_pins.py`):
#
#   uli2 — every ULI2 pin present at its declared size (TW/WIN/PERM/POST/Q3/CLZ6/HOT), all six asm
#          kernels (sum banded), the decode bodies present, and **#321's rule in force**: PRE must
#          NOT be in `.iwram` (its reappearance re-seats the stack-headroom crash);
#   flac — no ULI2 symbol in `.iwram` at all (the codec-separation claim read as bytes, not as a
#          compile success), and the arm-kernel image's own four ratified tables at exact sizes;
#   stub — the no-codec shape a TTS backend inherits: nothing in `.iwram` but the 556 B agb/compiler
#          runtime floor and the 4 B app clock commit, ≤ 1,024 B placed, ≥ 30 KiB of stack. This is
#          the TTS IWRAM budget *as a gate*: a ULI2 pin leaking into a codec-free link fails by name.
#
# Measured on this tree (release, lto): uli2 24,072 B / stack 8,440 B · flac 2,040 B / 30,472 B ·
# stub 556 B / 31,956 B. The band is a backstop; the per-symbol size checks are the teeth — any
# single named pin dropping trips the gate even inside the band.
#
# **Not a per-push ci-fast leg**: it links three ROM-shaped bins plus two bakes (minutes), where the
# ci-fast bar is ≤ 2 min wall (2026-12-27 ruling); PRs carry it manually with the other long runs.
# Falsified at landing, each firing by name then reverted: CLZ6 un-pinned → `uli2` FAILs
# `pin missing … 7decoder4CLZ6`; the `stub` ledger run against the *uli2* image → FAILs naming
# `uli_lite` symbols; the `flac` ledger against the same image → FAILs the separation rule. The
# script's `--self-test` (4 hermetic legs, no ELF) covers the pass/fail logic itself.
# A trap this gate exists to make loud, found while falsifying it: an arm built against the OTHER
# arm's bake gc's the codec's pins away (the generated assets reference nothing) — a ULI2-features
# link on a FLAC bake reads exactly 556 B. `album-rom-build`'s ceiling would call that an improvement;
# here it is a wall of `pin missing` lines. Hence: bake, then build, then inspect, per arm, in order.
album-iwram-pins-test: toolchain-check
	@command -v python3 >/dev/null 2>&1 \
	  || { echo "album-iwram-pins-test: 'python3' is not on PATH — the inspector is a host tool"; exit 1; }
	@test -f $(abspath scripts/album_iwram_pins.py) \
	  || { echo "album-iwram-pins-test: scripts/album_iwram_pins.py is missing"; exit 1; }
	python3 $(abspath scripts/album_iwram_pins.py) --self-test
	@mkdir -p $(GATE_NEUTRAL_CWD)
	@# Arms build in order, one bake at a time (gotcha 14: both bakes write the same generated files).
	$(MAKE) --no-print-directory album-bake BACKEND=uli2
	cd $(ALBUM_CRATE_DIR) && $(CARGO) build --release --target $(TARGET_SPEC) \
	  $(ALBUM_ULI2_BACKEND_FEATURES) --bin album-play
	cp $(ALBUM_ROM_BIN) $(GATE_NEUTRAL_CWD)/album-play.iwram-uli2
	python3 $(abspath scripts/album_iwram_pins.py) --arm uli2 --elf $(GATE_NEUTRAL_CWD)/album-play.iwram-uli2
	cd $(ALBUM_CRATE_DIR) && $(CARGO) build --release --target $(TARGET_SPEC) \
	  --no-default-features --features backend-stub --bin album-play
	cp $(ALBUM_ROM_BIN) $(GATE_NEUTRAL_CWD)/album-play.iwram-stub
	python3 $(abspath scripts/album_iwram_pins.py) --arm stub --elf $(GATE_NEUTRAL_CWD)/album-play.iwram-stub
	$(ALBUM_FLAC_BAKE)
	cd $(ALBUM_CRATE_DIR) && $(CARGO) build --release --target $(TARGET_SPEC) \
	  $(ALBUM_FLAC_BACKEND_FEATURES) --bin album-play
	cp $(ALBUM_ROM_BIN) $(GATE_NEUTRAL_CWD)/album-play.iwram-flac
	python3 $(abspath scripts/album_iwram_pins.py) --arm flac --elf $(GATE_NEUTRAL_CWD)/album-play.iwram-flac
	@echo "album-iwram-pins-test: PASS — the ULI2 image carries every ULI2 pin at size, neither music image"
	@echo "  carries the other codec, PRE stays out of IWRAM (#321), and the codec-free image holds only"
	@echo "  the runtime floor — the IWRAM a TTS-backed album player is built on (stack >= 30 KiB)."

# **The product image's own gate, on either arm** (`make album-rom-test [BACKEND=flac]`). It was
# W3.4a's `album-uli2-rom-test` (issue #224's successor; claim 2 re-targeted by `BOOT`, ALBUM-UI.md §9),
# made codec-generic by the "one artifact, one rule" pass. Three claims, none of which another target
# makes:
#
#   1. `make album-rom` produces a fixed `.gba` for the selected backend: the selector, the bake and the
#      feature set, together or not at all;
#   2. the **memory gate** holds (it is `album-rom-build`'s, so every product build answers it);
#   3. the image **boots under mGBA to its boot prompt, in the zero state, and refuses to begin the
#      album without a press**. This build carries no `input-replay` and no human, so the prompt *is*
#      the headless run's end state: the row must read `transport=IDLE periods=0 focus=none
#      icon=play`, and no `prefilled`/`feed:`/`verdict` line may appear at all. That is §7.1's
#      placement C proved on the product artifact rather than the gate arm: an accepted album that has
#      decoded nothing. An unpressed playthrough is a run the product does not perform, so the
#      playthrough claims (feed, `underflows=0`, the period audit, the producer frame) are `album-test`'s
#      on the same arm.
#
# The image is the product album's and carries `deep-audit` like every `album-rom` image. The proofs run
# after the audio, so a headless run that stops at the prompt never reaches them; `album-test` owns them.
ALBUM_ROM_TEST_LOG = album-rom-test-$(BACKEND).log
album-rom-test: album-bake album-rom-build
	@status=0; \
	  timeout -k 5 300 $(GBA_TEST_RUNNER) $(ALBUM_BACKEND_ROM) > $(ALBUM_ROM_TEST_LOG) 2>&1 || status=$$?; \
	  grep -E '^\[album-rom\] (surface:|input:|boot:|scene:|feed:|verdict)' $(ALBUM_ROM_TEST_LOG) | head -8 | sed 's/^/  /'; \
	  if grep -q 'FAIL the stack does not fit above .iwram' $(ALBUM_ROM_TEST_LOG); then \
	    grep 'FAIL the stack does not fit' $(ALBUM_ROM_TEST_LOG) | sed 's/^/  /'; \
	    echo "album-rom-test [$(BACKEND)]: BLOCKED — the image's frame does not fit in the IWRAM the arm leaves."; \
	    echo "  The BIOS puts SP at 0x03007F00, so .iwram's 26,120 B (Huffman tables stay in EWRAM; HotState,"; \
	    echo "  ClassTables and the codec's ARM kernels are in IWRAM) leaves 6,392 B. The frame is 2,432 B (2026-12-07), and the boot's open goes ~1,960 B below it"; \
	    echo "  (cold residents as .ewram statics, one borrowed source with no decode scratch, .bss seek and"; \
	    echo "  int16 scratch). An overrun jumps back to entry, so this line may be the SECOND entry's: measure"; \
	    echo "  the depth under main with a canary before changing placement; see PLAN-OF-RECORD.md W3.4a."; \
	    exit 1; \
	  fi; \
	  grep -q '^\[album-rom\] boot: screen=boot cells=[0-9][0-9]* transport=IDLE periods=0 focus=none icon=play' $(ALBUM_ROM_TEST_LOG) \
	    || { echo "album-rom-test [$(BACKEND)]: the image did not reach its boot prompt in the zero state — see $(ALBUM_ROM_TEST_LOG)"; exit 1; }; \
	  grep -q '^\[album-rom\] input: HARDWARE (REG_KEYINPUT)' $(ALBUM_ROM_TEST_LOG) \
	    || { echo "album-rom-test [$(BACKEND)]: this arm is the unpressed one — if it carries a scripted key machine, what ran is not the headless claim"; exit 1; }; \
	  if grep -qE '^\[album-rom\] (prefilled|feed:|verdict)' $(ALBUM_ROM_TEST_LOG); then \
	    grep -E '^\[album-rom\] (prefilled|feed:|verdict)' $(ALBUM_ROM_TEST_LOG) | sed 's/^/  /'; \
	    echo "album-rom-test [$(BACKEND)]: the unpressed run decoded audio. The prompt sits after the gate and"; \
	    echo "  before the prefill (ALBUM-UI.md §7.1 placement C), so a headless boot stops at the prompt; the"; \
	    echo "  playthrough claims are album-test's, on the same arm."; \
	    exit 1; \
	  fi
	@echo "album-rom-test passed [$(BACKEND)]: the product image builds fixed, the memory gate holds, and the"
	@echo "  headless image stops at its boot prompt in the zero state — IDLE, no period served, no focus,"
	@echo "  the play triangle — and decodes nothing before a press, so placement C holds on the product"
	@echo "  artifact. The playthrough claims (feed, underflows, the period audit) are album-test's."

# **Renamed targets ("one artifact, one rule", 2026-12-07).** Each old name still works: it runs the
# new rule and prints one line naming it, so commands in the UI environment and in older notes keep
# working. A later PR removes these once ALBUM-UI.md, ALBUM-PLAYER.md and AGENTS.md use the new names.
album-flac-bake:
	@echo "album-flac-bake: renamed — running 'make album-bake BACKEND=flac' (one rule for both codecs)"
	@$(MAKE) --no-print-directory album-bake BACKEND=flac
album-uli2-rom-test:
	@echo "album-uli2-rom-test: renamed — running 'make album-rom-test BACKEND=uli2' (one rule for both codecs)"
	@$(MAKE) --no-print-directory album-rom-test BACKEND=uli2

# **W3.4b step 4: the ULI2 image measures its own producer frame** (`crates/uli-lite/PLAN-OF-RECORD.md`
# → "W3.4b: the output form"). Until this target, the 95 % rule on this arm was a statement about the
# U4 bench (226,152 c), which calls `decode_frame` directly and bypasses the app's seam — so the int16
# round trip that cost ~101,000 c per frame was never on a gated path. This builds the ULI2 triple with
# `input-replay` (not `deep-audit`: the arm's `pcm`/`fifo` pins are W3.4c's and the `uli2` bake reserves
# them as zeros) and runs it twice: the default gate script, and `replay-script-card`, so a scene paint
# runs with live audio at this arm's period. Each run must book `underflows=0`, `coalesced=0 late=0`,
# and print a `producer frame worst` at or under 95 % of the period the run prints, and the verdict must
# read PASSED. Its pin terms are SKIPPED on this build (W3.4c); the ledger term was ungated until the
# paint reader stopped serving the pre-seam install frame (`Paint::new`, W3.4b, 2026-12-07).
#
# **Classified as the ULI2 codec fixture's instrument, not a product gate** ("one artifact, one rule",
# 2026-12-07). It bakes `album_uli2.toml`, not the product album, so it sits with
# `album-uli2-bake`/`-pack-check`/`-seam-test`. It stays because its gate-script run is the row of
# record `FrameCostModel::ULI2` cites (236,544 c). The product image's playthrough gate is
# `album-test`, which builds ULI2 by default.
define ALBUM_ULI2_REPLAY_RUN
	cd $(ALBUM_CRATE_DIR) && $(CARGO) build --release --target $(TARGET_SPEC) --bin album-play \
	  $(call album_uli2_features,$(ALBUM_ULI2)),$(1)
	agb-gbafix $(ALBUM_ROM_BIN) -o $(2)
	@status=0; \
	  timeout -k 5 600 $(GBA_TEST_RUNNER) $(2) > $(3) 2>&1 || status=$$?; \
	  echo "album-uli2-test [$(1)]: runner exit $$status (124 is the leash, the pass path)"; \
	  period=$$(sed -n 's/^\[album-rom\] input: steady pass .*period \([0-9][0-9]*\)c.*/\1/p' $(3) | head -1); \
	  [ -n "$$period" ] \
	    || { echo "album-uli2-test [$(1)]: no period on the 'input: steady pass' line — the limit is a share of the run's own period, so it cannot be checked"; exit 1; }; \
	  limit=$$((period * $(ALBUM_FRAME_LIMIT_PCT) / 100)); \
	  grep -E '^\[album-rom\] (verdict|audit:|feed:|input: steady pass)' $(3) | sed 's/^/  /'; \
	  grep -q 'feed: .*underflows=0' $(3) \
	    || { echo "album-uli2-test [$(1)]: the ring underflowed — see $(3)"; exit 1; }; \
	  grep -q 'audit: .*coalesced=0 late=0' $(3) \
	    || { echo "album-uli2-test [$(1)]: the period audit is not clean (coalesced/late) — see $(3)"; exit 1; }; \
	  worst=$$(sed -n 's/^\[album-rom\] input: steady pass .*producer frame worst=\([0-9][0-9]*\)c.*/\1/p' $(3)); \
	  [ -n "$$worst" ] \
	    || { echo "album-uli2-test [$(1)]: no 'producer frame worst' line — the replay instrument did not report"; exit 1; }; \
	  echo "  producer frame worst = $$worst c of the run's $$period c period ($$((worst * 1000 / period)) permille; limit $$limit = $(ALBUM_FRAME_LIMIT_PCT) %)"; \
	  [ "$$worst" -le "$$limit" ] \
	    || { echo "album-uli2-test [$(1)]: the producer frame is over $(ALBUM_FRAME_LIMIT_PCT) % of the run's period — stop and attribute it before changing anything"; exit 1; }; \
	  grep -q '^\[album-rom\] verdict PASSED' $(3) \
	    || { echo "album-uli2-test [$(1)]: no 'verdict PASSED' line — see $(3)"; exit 1; }
endef

album-uli2-test: album-uli2-bake toolchain-check
	$(call ALBUM_ULI2_REPLAY_RUN,input-replay,$(ALBUM_ULI2_REPLAY_ROM),$(ALBUM_ULI2_REPLAY_LOG))
	$(call ALBUM_ULI2_REPLAY_RUN,replay-script-card,$(ALBUM_ULI2_CARD_ROM),$(ALBUM_ULI2_CARD_LOG))
	@echo "album-uli2-test passed: the ULI2 image, through the app's own seam in its planar form, books zero"
	@echo "  underflows, a clean period audit and 'verdict PASSED' on the gate and card scripts, with its"
	@echo "  producer frame inside $(ALBUM_FRAME_LIMIT_PCT) % of the run's own period (read from its log)."

# The bake of §9.3's short-track fixture. The same ULI2 arm as `album-uli2-bake`, six windows that
# add up to under seven seconds of audio, so the encode is seconds rather than minutes and the
# encode cache makes a re-run free. It writes the SAME generated paths as the other two configs
# (one crate, one ROM, one set of `src/{assets,layout,glyphs}.rs`), so every other album target
# bakes its own arm first — gotcha 14.
album-short-bake: toolchain-check format uli-enc-build uli-pin-tool
	@test -f "$(ALBUM_SHORT)" || { echo "album-short-bake: $(ALBUM_SHORT) does not exist — the tracked short-track fixture is part of this tree"; exit 1; }
	$(ALBUM_ULI2_TOOL_ENV) python3 scripts/album_bake.py "$(ALBUM_SHORT)"
	$(call album_glyph_step,$(ALBUM_SHORT),,)

# **§9.3's gate: the short album, played straight through, on the shipped arm.** The target did not
# exist when the defect was found, and its absence *is* the finding: every track in every other
# tracked album is ≥ 8 s, and a bar's change rate is `BAR_CELLS / length` — inversely proportional
# to the thing no fixture varied. A fixture of long tracks cannot produce the load at all.
#
# The leg is `replay-script-a`, whose only press is the `Start` that begins the run (since `BOOT` an
# unpressed run ends at the prompt, so "no input" means no input *after* the run begins). It also
# names `product-start`, which no other gate arm does: the arms start at track 1 because track 0 of
# the product album is the 4.3-minute master, and a scripted traversal should not pay for it. This
# fixture's track 0 is its three-second control, and an album whose first track is never played is
# not a fixture — so the target starts where the product starts. Three claims, each naming its own
# failure:
#   * the album completes — `verdict PASSED`, `end=ALBUM_END`;
#   * the ring never starves — `underflows=0`. Before the cap this is where the fixture fails, and
#     §9.3's bisect says exactly how often per track length;
#   * the bar follows the song and is **full at the end of its track** — `ends_short=0` and `fills=3`,
#     read from the ROM's `bar:` row. Three of the fixture's six visits are of a track with a second in
#     them (3 s, 2 s, 1 s) and none of them is the closing track, so three completions is the fixture's
#     own count; the other three are §9.3 clause 4's accepted empty bar, whose clock reads 0:00 for the
#     same reason. (An album's **closing** track publishes no end frame at all — the drain ends with the
#     ring — which is why the ≥ 1 s tracks are ordered away from the end. Recorded in ALBUM-UI.md §9.3.)
#   * the published bar cell never moved more than **once per displayed second** — `max_per_second` ≤ 1,
#     again from the ROM's own row, because on target the cap is a rate and a rate is what gets checked.
#     `moves=3` exactly is the anti-freeze companion: one move per *interior* second of the tracks that
#     have them (3 s → 2, 2 s → 1, 1 s → 0), so a bar that froze at zero is a red gate too.
#     `final_cell=` is printed and not bounded — with the fixture closing on a 2 s track it is the end of
#     the grid, but the completion claim above is the one the target holds.
# `CHROME-OBJ` (ALBUM-PLAYER.md §5.7, §11 note (5)): the run's `obj: present` row, read by every ROM
# gate that plays the album. A chrome change reaches the screen through the OBJ range the vblank
# handler presents, so: at least one pass changed the chrome and took no commit (`chrome_only`), the
# handler presented a changed range (`presents`), nothing fell back to the foreground map (`bg=0`),
# the shadow is the derived entry term × 8 B, and the chrome no longer drives the commit count — what
# still commits (focus moves, scene paints) is fewer passes than the chrome-only ones. `deferred=` is
# printed, not bounded: it is ruling 2's witness for whether a per-frame consumer needs a second buffer.
# $(1) = the log, $(2) = the target's name.
album_obj_check = grep -Eq '^\[album-rom\] obj: present chrome_only=[1-9][0-9]* commits=[0-9]+ presents=[1-9][0-9]* deferred=[0-9]+ republishes=[1-9][0-9]* batches=[0-9]+ entries=[0-9]+ max_entries=[0-9]+ shown=[1-9][0-9]* bg=0 shadow=[0-9]+B range=[0-9]+\.\.[0-9]+ \[PASS\]$$' $(1) \
	    || { echo "$(2): the 'obj: present' row is missing, not [PASS], or shows a chrome write left on the map (bg!=0), no chrome-only pass, or no present — CHROME-OBJ's path did not carry the chrome; see $(1)"; exit 1; }; \
	  ochrome=$$(sed -n 's/^\[album-rom\] obj: present chrome_only=\([0-9][0-9]*\) .*/\1/p' $(1)); \
	  ocommits=$$(sed -n 's/^\[album-rom\] obj: present chrome_only=[0-9]* commits=\([0-9][0-9]*\) .*/\1/p' $(1)); \
	  oshadow=$$(sed -n 's/^\[album-rom\] obj: present .* shadow=\([0-9][0-9]*\)B .*/\1/p' $(1)); \
	  oentries=$$(sed -n 's/^\[album-rom\] obj: focus .* chrome derived [0-9]*\/\([0-9][0-9]*\) of ceiling.*/\1/p' $(1)); \
	  [ -n "$$oentries" ] && [ "$$oshadow" -eq $$((oentries * 8)) ] \
	    || { echo "$(2): the OBJ shadow is $$oshadow B, not the derived entry term ($$oentries) × 8 B (§11 note (5), ruling 2)"; exit 1; }; \
	  [ "$$ocommits" -lt "$$ochrome" ] \
	    || { echo "$(2): $$ocommits commits against $$ochrome chrome-only passes — the chrome is still driving the commit count"; exit 1; }; \
	  sed -n 's/^\[album-rom\] obj: present /  obj: present /p' $(1)

album-short-test: album-short-bake toolchain-check
	cd $(ALBUM_CRATE_DIR) && $(CARGO) build --release --target $(TARGET_SPEC) --bin album-play \
	  $(call album_uli2_features,$(ALBUM_SHORT)),replay-script-a,product-start
	agb-gbafix $(ALBUM_ROM_BIN) -o $(ALBUM_SHORT_ROM)
	@status=0; \
	  timeout -k 5 240 $(GBA_TEST_RUNNER) $(ALBUM_SHORT_ROM) > $(ALBUM_SHORT_LOG) 2>&1 || status=$$?; \
	  [ $$status -eq 124 ] \
	    && echo "album-short-test: the runner ended at the leash (exit 124), which is the pass path" \
	    || echo "album-short-test: the runner exited $$status; the log is still the verdict"; \
	  grep -q '^\[album-rom\] verdict PASSED' $(ALBUM_SHORT_LOG) \
	    || { echo "album-short-test: no 'verdict PASSED' line — see $(ALBUM_SHORT_LOG)"; exit 1; }; \
	  grep -q '^\[album-rom\] traversal: .* end=ALBUM_END' $(ALBUM_SHORT_LOG) \
	    || { echo "album-short-test: the short album did not reach end=ALBUM_END"; exit 1; }; \
	  grep -q 'feed: .*underflows=0' $(ALBUM_SHORT_LOG) \
	    || { echo "album-short-test: the ring underflowed on the short album — §9.3's defect is still live, see $(ALBUM_SHORT_LOG)"; exit 1; }; \
	  sed -n 's/^.*\(feed: .*\)/  \1/p' $(ALBUM_SHORT_LOG) | head -1; \
	  grep -q '^\[album-rom\] bar: ' $(ALBUM_SHORT_LOG) \
	    || { echo "album-short-test: no 'bar:' row — §9.3's witness did not run"; exit 1; }; \
	  sed -n 's/^\[album-rom\] bar: /  bar: /p' $(ALBUM_SHORT_LOG); \
	  mps=$$(sed -n 's/^\[album-rom\] bar: .* max_per_second=\([0-9][0-9]*\).*/\1/p' $(ALBUM_SHORT_LOG)); \
	  [ -n "$$mps" ] || { echo "album-short-test: the 'bar:' row carries no max_per_second — see $(ALBUM_SHORT_LOG)"; exit 1; }; \
	  [ "$$mps" -le 1 ] \
	    || { echo "album-short-test: one displayed second carried $$mps bar moves — ALBUM-UI.md §9.3 caps the published cell at one per second"; exit 1; }; \
	  es=$$(sed -n 's/^\[album-rom\] bar: .* ends_short=\([0-9][0-9]*\).*/\1/p' $(ALBUM_SHORT_LOG)); \
	  [ -n "$$es" ] || { echo "album-short-test: the 'bar:' row carries no ends_short — the 'full at the end' witness did not run"; exit 1; }; \
	  [ "$$es" -eq 0 ] \
	    || { echo "album-short-test: $$es visits of a track of a second or more ended short of the end of the bar — the bar tracks the song and is full when the track ends (§9.3)"; exit 1; }; \
	  fills=$$(sed -n 's/^\[album-rom\] bar: .* fills=\([0-9][0-9]*\).*/\1/p' $(ALBUM_SHORT_LOG)); \
	  [ "$$fills" = 3 ] \
	    || { echo "album-short-test: fills='$$fills', needs exactly 3 — the fixture has three non-final visits of a track with a second in it (3 s, 2 s, 1 s) and each must end with the bar at its end cell"; exit 1; }; \
	  moves=$$(sed -n 's/^\[album-rom\] bar: moves=\([0-9][0-9]*\).*/\1/p' $(ALBUM_SHORT_LOG)); \
	  [ "$$moves" = 3 ] \
	    || { echo "album-short-test: moves='$$moves', needs exactly 3 — one move per interior displayed second (3 s → 2, 2 s → 1, 1 s → 0); a bar that never moves has not met §9.3 clause 1's other half"; exit 1; }; \
	  grep -q '^\[album-rom\] traversal: visits=6 ' $(ALBUM_SHORT_LOG) \
	    || { echo "album-short-test: the run did not visit all six tracks of the fixture — check 'product-start', which is what makes track 0 playable"; exit 1; }; \
	  $(call album_obj_check,$(ALBUM_SHORT_LOG),album-short-test)
	@echo "album-short-test passed: six tracks of three seconds or less played to the album's end with zero"
	@echo "  underflows; the bar followed the song and ended full on each of the three visits long enough"
	@echo "  to have a displayed second, and moved at most once per second doing it (§9.3, both claims)."

# **PV-13's gate (#238): the decode path's stack high-water, pinned on every change.** The crash is
# hardware-only and the guard band proves only that the stack *reached* `__iwram_end`; this gate
# measures how much margin the decode path actually keeps, so a change that deepens a frame goes red
# here instead of on a cart (HARDWARE-CRASH.md §12/§13). The fixture is the short album with
# `replay-script-a` + `product-start` (the same shape as `album-short-test`: stack depth does not
# depend on album length, and the short fixture keeps the gate to a minute) — with `stack-probe` and
# nothing else diagnostic: no `crash-probe`, no `deep-audit`, the lightest build that plays.
#
# The verdict line carries the per-path minima (the four decode paths plus the two IRQ handler
# entries — `vblank=`, `feeder=`, #321's first piece), the deepest sampled SP, the floor, and
# `guarantee=` — the deepest sampled margin minus the unsampled hand-written-kernel band (`band=68`,
# the ASM prologues the sampler cannot see) — plus `transient=`, the sampled high-water across all six
# slots (the conservative composite of the fatal total; the unsampled handler tails are priced in
# HARDWARE-CRASH.md §14's geometry table, not folded in here). The gate bounds `guarantee` by
# `ALBUM_STACK_GUARANTEE_MIN`,
# set from the measured high-water with the hardware budget below it (the cart's sampled low-water
# sits ~360 B deeper than mGBA's — HARDWARE-CRASH.md §12). A `never` on any path is the content's
# fact, not a failure: a sparse album may never take the escapes, and the §14 worst-case fixture is
# what will.
album-stack-gate: album-short-bake toolchain-check
	cd $(ALBUM_CRATE_DIR) && $(CARGO) build --release --target $(TARGET_SPEC) --bin album-play \
	  $(call album_uli2_features,$(ALBUM_SHORT)),replay-script-a,product-start,stack-probe
	agb-gbafix $(ALBUM_ROM_BIN) -o $(ALBUM_STACK_ROM)
	@status=0; \
	  timeout -k 5 240 $(GBA_TEST_RUNNER) $(ALBUM_STACK_ROM) > $(ALBUM_STACK_LOG) 2>&1 || status=$$?; \
	  [ $$status -eq 124 ] \
	    && echo "album-stack-gate: the runner ended at the leash (exit 124), which is the pass path" \
	    || echo "album-stack-gate: the runner exited $$status; the log is still the verdict"; \
	  grep -q '^\[album-rom\] stack: when=prefill ' $(ALBUM_STACK_LOG) \
	    || { echo "album-stack-gate: no 'stack: when=prefill' line — the instrument did not run; see $(ALBUM_STACK_LOG)"; exit 1; }; \
	  grep -q '^\[album-rom\] stack: when=verdict ' $(ALBUM_STACK_LOG) \
	    || { echo "album-stack-gate: no 'stack: when=verdict' line — the run did not reach its verdict; see $(ALBUM_STACK_LOG)"; exit 1; }; \
	  gmin=$$(sed -n 's/^\[album-rom\] stack: when=verdict .* guarantee=\(-\?[0-9][0-9]*\)$$/\1/p' $(ALBUM_STACK_LOG)); \
	  [ -n "$$gmin" ] || { echo "album-stack-gate: the verdict stack line carries no guarantee= — see $(ALBUM_STACK_LOG)"; exit 1; }; \
	  [ "$$gmin" -ge $(ALBUM_STACK_GUARANTEE_MIN) ] \
	    || { echo "album-stack-gate: the decode path's guaranteed margin is $$gmin B, below $(ALBUM_STACK_GUARANTEE_MIN) B — a frame deepened past the budget (PV-13, #238; HARDWARE-CRASH.md §12); see $(ALBUM_STACK_LOG)"; exit 1; }; \
	  sed -n 's/^\[album-rom\] stack: /  stack: /p' $(ALBUM_STACK_LOG)
	@echo "album-stack-gate passed: the decode path's stack high-water is printed after prefill and at the verdict,"
	@echo "  and the verdict's guarantee= holds $$(sed -n 's/^\[album-rom\] stack: when=verdict .* guarantee=\(-\?[0-9][0-9]*\)$$/\1/p' $(ALBUM_STACK_LOG)) B above the budget (PV-13, #238)."

# **`END`'s witness (ALBUM-UI.md §7.5, V1-U12): a listener's ROM comes back to the boot screen.** The
# fixture is the short album with the two things a listener's album has and the test album's do not:
# `[play] at_end = "restart"` and a backdrop to toggle. It is derived from the tracked
# `album_short.toml` beside it (a bake writes beside its config), never tracked, so the short album stays the one
# source. `replay-script-end` presses Start, Right (the chrome takes the focus) and Select (the
# backdrop is hidden), lets the album end, and presses Start again at the second prompt; the second
# session ends on the verdict, so the run terminates. The legs:
#   * two sessions, and the session's `boot:` row both times reads the zero state from the transport,
#     the feeder and the model (`transport=IDLE periods=0 focus=none icon=play`);
#   * the first end was logged, not shown (`end: session=1 verdict PASSED`), and the second ends PASSED;
#   * both sessions reach `end=ALBUM_END` over all six tracks with `underflows=0` and a clean audit;
#   * the same heap address at both prompts (`heap_probe`) and the same five producer buffer
#     addresses in both sessions (`heap: session=`): the session left no block behind, and the
#     buffers, which are allocated after everything else the session puts on the heap, did not move;
#   * the backdrop is still hidden in session 2 (`shown=false backdrop_toggles=1`): the listener's
#     Select survived the restart.
ALBUM_END_CONFIG := examples/album_player/album-end.toml
ALBUM_END_ROM := album-end.gba
ALBUM_END_LOG := album-end-test.log
album-end-bake: toolchain-check format uli-enc-build uli-pin-tool
	@test -f "$(ALBUM_SHORT)" || { echo "album-end-bake: $(ALBUM_SHORT) does not exist"; exit 1; }
	@mkdir -p $(dir $(ALBUM_END_CONFIG))
	@sed 's/^at_end = "verdict"$$/at_end = "restart"/' $(ALBUM_SHORT) > $(ALBUM_END_CONFIG)
	@printf '\n[viz]\nstreams = ["loud", "beat"]\nbackdrop = "pirate-bg"\n' >> $(ALBUM_END_CONFIG)
	@grep -q '^at_end = "restart"$$' $(ALBUM_END_CONFIG) \
	  || { echo "album-end-bake: $(ALBUM_SHORT) no longer declares at_end = \"verdict\", so the derived fixture does not restart"; exit 1; }
	$(ALBUM_ULI2_TOOL_ENV) python3 scripts/album_bake.py "$(ALBUM_END_CONFIG)"
	$(call album_glyph_step,$(ALBUM_END_CONFIG),,)

album-end-test: album-end-bake toolchain-check
	cd $(ALBUM_CRATE_DIR) && $(CARGO) build --release --target $(TARGET_SPEC) --bin album-play \
	  $(call album_uli2_features,$(ALBUM_END_CONFIG)),replay-script-end,product-start
	agb-gbafix $(ALBUM_ROM_BIN) -o $(ALBUM_END_ROM)
	@status=0; \
	  timeout -k 5 240 $(GBA_TEST_RUNNER) $(ALBUM_END_ROM) > $(ALBUM_END_LOG) 2>&1 || status=$$?; \
	  [ $$status -eq 124 ] \
	    && echo "album-end-test: the runner ended at the leash (exit 124), which is the pass path" \
	    || echo "album-end-test: the runner exited $$status; the log is still the verdict"; \
	  log=$(ALBUM_END_LOG); \
	  grep -q '^\[album-rom\] FAIL' $$log \
	    && { grep '^\[album-rom\] FAIL' $$log; echo "album-end-test: a FAIL line — see $$log"; exit 1; } || true; \
	  n=$$(grep -c '^\[album-rom\] session: n=[12] at_end=restart heap=' $$log); \
	  [ "$$n" = 2 ] || { echo "album-end-test: $$n session rows, needs 2 — the album did not come back to the prompt (see $$log)"; exit 1; }; \
	  heaps=$$(sed -n 's/^\[album-rom\] session: n=[12] at_end=restart heap=\(0x[0-9A-F]*\).*/\1/p' $$log | sort -u | wc -l); \
	  [ "$$heaps" = 1 ] || { echo "album-end-test: the heap probe moved between sessions — a session left a block behind (see $$log)"; exit 1; }; \
	  bufs=$$(grep -c '^\[album-rom\] heap: session=[12] producer=' $$log); \
	  [ "$$bufs" = 2 ] || { echo "album-end-test: $$bufs producer buffer rows, needs 2 (see $$log)"; exit 1; }; \
	  layouts=$$(sed -n 's/^\[album-rom\] heap: session=[12] producer=\([0-9a-fx,]*\)$$/\1/p' $$log | sort -u | wc -l); \
	  [ "$$layouts" = 1 ] || { echo "album-end-test: the producer's buffers moved between sessions — the heap did not come back to its first layout (see $$log)"; exit 1; }; \
	  zero=$$(grep -c '^\[album-rom\] boot: screen=boot cells=[0-9]* transport=IDLE periods=0 focus=none icon=play ' $$log); \
	  [ "$$zero" = 2 ] || { echo "album-end-test: $$zero prompts read the zero state, needs 2 — the restart did not return to the unstarted state (see $$log)"; exit 1; }; \
	  grep -q '^\[album-rom\] end: session=1 verdict PASSED .*back to the boot screen' $$log \
	    || { echo "album-end-test: session 1 did not end by logging its verdict and restarting (see $$log)"; exit 1; }; \
	  grep -q '^\[album-rom\] verdict PASSED' $$log \
	    || { echo "album-end-test: the second session did not end on 'verdict PASSED' (see $$log)"; exit 1; }; \
	  ends=$$(grep -c '^\[album-rom\] traversal: visits=6 .*end=ALBUM_END' $$log); \
	  [ "$$ends" = 2 ] || { echo "album-end-test: $$ends sessions played all six tracks to end=ALBUM_END, needs 2"; exit 1; }; \
	  feeds=$$(grep -c '^\[album-rom\] feed: pushed=.* underflows=0 ' $$log); \
	  [ "$$feeds" = 2 ] || { echo "album-end-test: $$feeds sessions with underflows=0, needs 2"; exit 1; }; \
	  audits=$$(grep -c 'audit: .*coalesced=0 late=0' $$log); \
	  [ "$$audits" = 2 ] || { echo "album-end-test: $$audits sessions with a clean period audit, needs 2"; exit 1; }; \
	  grep '^\[album-rom\] viz: on ' $$log | tail -1 | grep -q ' shown=false backdrop_toggles=1$$' \
	    || { echo "album-end-test: the backdrop the listener hid in session 1 was not still hidden in session 2 (see $$log)"; exit 1; }; \
	  grep '^\[album-rom\] session: ' $$log | sed 's/^\[album-rom\] /  /'; \
	  grep '^\[album-rom\] heap: ' $$log | sed 's/^\[album-rom\] /  /'; \
	  grep '^\[album-rom\] end: ' $$log | sed 's/^\[album-rom\] /  /'
	@echo "album-end-test passed: the album ended, the cart came back to PRESS START with no focus and the"
	@echo "  backdrop as the listener left it, and a second session played to the end as cleanly as the first,"
	@echo "  with no heap growth (ALBUM-UI.md §7.5, V1-U12)."

# **`PAUSED-SEEK`'s witness (ALBUM-UI.md §4.5, U14/U16, F14; V1-U7): track presses while paused.** The
# short album (`album_short.toml`, verdict mode) with `replay-script-seek` and `deep-audit`, so the
# content proof covers what the retargets played. Two pause pairs: `previous` ×2 and `next` ×2 while
# paused on track 0, then `next` ×5 onto the 10 ms track. The legs:
#   * the nine presses, in order, each read the displayed track and visit and chose by the playing
#     rules: 0 → 5 (the playing visit is under 2 s, so back one, wrapping), 5 → 4 (the displayed visit
#     is 0:00, so back one more), 4 → 5 → 0 (`next`, wrapping), then 0 → 1 → 2 → 3 → 4 → 5; every row
#     reads `visit=0 state=Paused`, the screen's position after the press, with the transport unmoved;
#   * each pair resumed onto its target (`pause-seek` rows: `track 0→0`, a restart, and `track 0→5`) by the refill
#     route, on the sample the freeze stopped on (`dropped=0`), inside its resume bound, `[PASS]`;
#   * the visits are track 0, track 0 from 0:00, and track 5, each starting where the last ended, and
#     the 10 ms track (shorter than the prefill's depth) armed and played: `end=ALBUM_END`;
#   * `verdict PASSED`, with the content proof, `underflows=0`, and the hand-off ledger matched.
ALBUM_SEEK_ROM := album-seek.gba
ALBUM_SEEK_LOG := album-seek-test.log
album-seek-test: album-short-bake toolchain-check
	cd $(ALBUM_CRATE_DIR) && $(CARGO) build --release --target $(TARGET_SPEC) --bin album-play \
	  $(call album_uli2_features,$(ALBUM_SHORT)),deep-audit,replay-script-seek,product-start
	agb-gbafix $(ALBUM_ROM_BIN) -o $(ALBUM_SEEK_ROM)
	@status=0; \
	  timeout -k 5 240 $(GBA_TEST_RUNNER) $(ALBUM_SEEK_ROM) > $(ALBUM_SEEK_LOG) 2>&1 || status=$$?; \
	  [ $$status -eq 124 ] \
	    && echo "album-seek-test: the runner ended at the leash (exit 124), which is the pass path" \
	    || echo "album-seek-test: the runner exited $$status; the log is still the verdict"; \
	  log=$(ALBUM_SEEK_LOG); \
	  grep -q '^\[album-rom\] FAIL' $$log \
	    && { grep '^\[album-rom\] FAIL' $$log; echo "album-seek-test: a FAIL line — see $$log"; exit 1; } || true; \
	  grep -q '^\[album-rom\] verdict PASSED' $$log \
	    || { echo "album-seek-test: no 'verdict PASSED' line — see $$log"; exit 1; }; \
	  chosen=$$(sed -n 's/^\[album-rom\] paused-seek: press=[0-9]* frame=[0-9]* read track=\([0-9]*\) visit=[0-9]* → track=\([0-9]*\) visit=0 state=Paused$$/\1>\2/p' $$log | tr '\n' ' '); \
	  [ "$$chosen" = "0>5 5>4 4>5 5>0 0>1 1>2 2>3 3>4 4>5 " ] \
	    || { echo "album-seek-test: the paused presses chose '$$chosen', not '0>5 5>4 4>5 5>0 0>1 1>2 2>3 3>4 4>5' (§4.5: the playing rules, read against the displayed track and visit)"; exit 1; }; \
	  read2=$$(sed -n 's/^\[album-rom\] paused-seek: press=2 .* read track=5 visit=\([0-9]*\) .*/\1/p' $$log); \
	  [ "$$read2" = 0 ] \
	    || { echo "album-seek-test: the second previous did not read the displayed 0:00 (visit='$$read2') — property (ii) is gone"; exit 1; }; \
	  grep -q '^\[album-rom\] pause: pairs=2 toggles=4 ignored=0 refills=0 seeks=9 applied=2 .*\[PASS\]$$' $$log \
	    || { echo "album-seek-test: the pause summary is not 'pairs=2 … seeks=9 applied=2 [PASS]' — see $$log"; exit 1; }; \
	  grep -q '^\[album-rom\] pause 1: .* dropped=0 primable=no .*\[PASS\]$$' $$log \
	    && grep -q '^\[album-rom\] pause-seek 1: track 0→0 presses=4 truncated=[0-9]* route=refill$$' $$log \
	    || { echo "album-seek-test: pair 1 did not resume onto track 0 by the refill route on its frozen sample"; exit 1; }; \
	  grep -q '^\[album-rom\] pause 2: .* dropped=0 primable=no .*\[PASS\]$$' $$log \
	    && grep -q '^\[album-rom\] pause-seek 2: track 0→5 presses=5 truncated=[0-9]* route=refill$$' $$log \
	    || { echo "album-seek-test: pair 2 did not resume onto track 5 by the refill route on its frozen sample"; exit 1; }; \
	  tracks=$$(sed -n 's/^\[album-rom\] feed: visit=[0-9]* track=\([0-9]*\) .*/\1/p' $$log | tr '\n' ' '); \
	  [ "$$tracks" = "0 0 5 " ] \
	    || { echo "album-seek-test: the visits were tracks '$$tracks', not '0 0 5' — a resume did not apply its target"; exit 1; }; \
	  grep -q '^\[album-rom\] traversal: visits=3 last_track=5 end=ALBUM_END$$' $$log \
	    || { echo "album-seek-test: the run did not end on the 10 ms track's album end"; exit 1; }; \
	  grep -q '^\[album-rom\] feed: pushed=.* underflows=0 .*\[MATCH\]$$' $$log \
	    || { echo "album-seek-test: the ring ledger did not match, or the ring underflowed"; exit 1; }; \
	  grep -q '^\[album-rom\] handoffs: .*\[MATCH\]$$' $$log \
	    || { echo "album-seek-test: the hand-off ledger did not match"; exit 1; }; \
	  grep -q '^\[album-rom\] verdict PASSED .*pcm=true, fifo=true' $$log \
	    || { echo "album-seek-test: the content proof did not run or did not match"; exit 1; }; \
	  grep -E '^\[album-rom\] (pause|paused-seek|traversal)' $$log | sed 's/^\[album-rom\] /  /'
	@echo "album-seek-test passed: track presses while paused moved the screen and not the transport, two"
	@echo "  previous presses went back two tracks, each resume played its target from 0:00 by the refill"
	@echo "  route (a 10 ms track included), and the content proof matched (ALBUM-UI.md §4.5, V1-U7)."

# 2b PR-(3)'s card arm: the gate script plus three `R` edges that walk
# blank -> art -> list -> title_card (`LIST` put the list into the cycle), so the card's paint
# path runs with live audio: a scene-map write into the region background, its own commit, and
# the chrome untouched. The list entry is a real 480-cell window paint on the same pass path the
# card uses, which is why the target now witnesses two scene shapes, not one.
# The assertions are deliberately few and each names its own failure: the verdict line
# aggregates the audio/transport terms, the `scene:` line is the action, and the feed line
# proves the paint did not starve the ring. The card's geometry and opaqueness are the host
# gate's (`tests/album_surface_host.rs`); this target is the runtime witness that the
# `Select` path is wired, not a second geometry gate.
album-card-test: toolchain-check album-bake
	cd $(ALBUM_CRATE_DIR) && $(CARGO) build --release --target $(TARGET_SPEC) --bin album-play \
	  $(ALBUM_BACKEND_FEATURES) --features "input-replay deep-audit replay-script-card"
	agb-gbafix $(ALBUM_ROM_BIN) -o $(ALBUM_CARD_ROM)
	@status=0; \
	  timeout -k 5 180 $(GBA_TEST_RUNNER) $(ALBUM_CARD_ROM) > $(ALBUM_CARD_LOG) 2>&1 || status=$$?; \
	  [ $$status -eq 124 ] \
	    && echo "album-card-test: the runner ended at the leash (exit 124), which is the pass path" \
	    || echo "album-card-test: the runner exited $$status; the log is still the verdict"; \
	  grep -q '^\[album-rom\] verdict PASSED' $(ALBUM_CARD_LOG) \
	    || { echo "album-card-test: no 'verdict PASSED' line — see $(ALBUM_CARD_LOG)"; exit 1; }; \
	  grep -q '^\[album-rom\] scene: last=title_card changes=3 implemented=6 declared=6' $(ALBUM_CARD_LOG) \
	    || { echo "album-card-test: the three R edges did not reach the title card — the post-drain scene summary is missing, names another scene, or does not count the six scenes the spec declares (BOOT put the boot screen in the registry and out of the ring)"; exit 1; }; \
	  grep -q 'feed: .*underflows=0' $(ALBUM_CARD_LOG) \
	    || { echo "album-card-test: the ring booked an underflow across the card's paint — see $(ALBUM_CARD_LOG)"; exit 1; }; \
	  grep -q 'card=declared' $(ALBUM_CARD_LOG) \
	    || { echo "album-card-test: the boot line does not say the card is declared — this build is not the one the test names"; exit 1; }; \
	  cmixed=$$(sed -n 's/^\[album-rom\] paint: .* mixed_over=\([0-9][0-9]*\) .*/\1/p' $(ALBUM_CARD_LOG)); \
	  cwait=$$(sed -n 's/^\[album-rom\] paint: .* wait_max=\([0-9][0-9]*\) .*/\1/p' $(ALBUM_CARD_LOG)); \
	  ccells=$$(sed -n 's/^\[album-rom\] paint: .* max_cells=\([0-9][0-9]*\) .*/\1/p' $(ALBUM_CARD_LOG)); \
	  [ -n "$$cmixed" ] && [ "$$cmixed" -eq 0 ] \
	    || { echo "album-card-test: ACT-1 failed — a pass carried a producer frame and more than the cell budget (mixed_over='$$cmixed')"; exit 1; }; \
	  [ -n "$$cwait" ] && [ "$$cwait" -le 20 ] \
	    || { echo "album-card-test: ACT-2 failed — a pending paint waited '$$cwait' video frames, past the 20-frame deadline"; exit 1; }; \
	  [ -n "$$ccells" ] && [ "$$ccells" -ge 1 ] \
	    || { echo "album-card-test: the paint line names no painted cells — the card did not go through the budget path"; exit 1; }; \
	  $(call album_obj_check,$(ALBUM_CARD_LOG),album-card-test)
	@echo "album-card-test passed: the R edges painted the title card, the verdict holds, the ring never underflowed, and ACT-1/ACT-2 hold"

# `VIZ`'s runtime witness (AP-6, ALBUM-PLAYER.md §8): the card arm's walk plus one more `R`, onto the
# meter scene, so the rest of the gate script — the focus walk, the skips, the second pause — runs with
# the meter drawn, the cover pulse armed and the vblank handler presenting the visualiser's shadow
# every frame. The terms are AP-6's: the audio ledger clean (`underflows=0`, `coalesced=0 late=0`), the
# vblank handler inside its grace with the present in its bracket, the steady pass inside its bound,
# and on ULI2 the producer frame inside 95 % of the period this run prints (never a typed number; the
# FLAC chain's decode frame spans several periods, so that arm is judged by the steady-pass bound, as
# `album-test BACKEND=flac` judges it), the paint budget's ACT-1/ACT-2, and the `viz:` row
# saying the reactors ran: a reading every frame, onsets kicked, the meter moved. In an album with a
# backdrop (§8.1 R3) the script also presses `Select` twice, and the row must end `shown=true
# backdrop_toggles=2`: the picture was hidden and came back. Needs an album with
# `[viz]` (the product album opts in); an album without it prints `viz: off` and this target refuses.
album-viz-test: toolchain-check album-bake
	cd $(ALBUM_CRATE_DIR) && $(CARGO) build --release --target $(TARGET_SPEC) --bin album-play \
	  $(ALBUM_BACKEND_FEATURES) --features "input-replay deep-audit replay-script-viz"
	agb-gbafix $(ALBUM_ROM_BIN) -o $(ALBUM_VIZ_ROM)
	@status=0; \
	  timeout -k 5 180 $(GBA_TEST_RUNNER) $(ALBUM_VIZ_ROM) > $(ALBUM_VIZ_ROM_LOG) 2>&1 || status=$$?; \
	  [ $$status -eq 124 ] \
	    && echo "album-viz-test: the runner ended at the leash (exit 124), which is the pass path" \
	    || echo "album-viz-test: the runner exited $$status; the log is still the verdict"; \
	  log=$(ALBUM_VIZ_ROM_LOG); \
	  grep -q '^\[album-rom\] verdict PASSED' $$log \
	    || { echo "album-viz-test: no 'verdict PASSED' line — see $$log"; exit 1; }; \
	  grep -q '^\[album-rom\] scene: last=meter changes=4 implemented=6 declared=6' $$log \
	    || { echo "album-viz-test: the four R edges did not reach the meter — the album has no [viz], or the ring changed"; exit 1; }; \
	  grep -q 'feed: .*underflows=0' $$log \
	    || { echo "album-viz-test: the ring booked an underflow with the visualiser live — see $$log"; exit 1; }; \
	  grep -q '^\[album-rom\] audit: .*coalesced=0 late=0' $$log \
	    || { echo "album-viz-test: a period was coalesced or re-armed late with the visualiser live — see $$log"; exit 1; }; \
	  grep -q '^\[album-rom\] input: vblank ISR worst=.*\[PASS\]' $$log \
	    || { echo "album-viz-test: the vblank handler (keypad + the viz present) broke its grace — see $$log"; exit 1; }; \
	  period=$$(sed -n 's/^\[album-rom\] input: steady pass .*period \([0-9][0-9]*\)c.*/\1/p' $$log); \
	  frame=$$(sed -n 's/^\[album-rom\] input: steady pass .*producer frame worst=\([0-9][0-9]*\)c.*/\1/p' $$log); \
	  grep -q '^\[album-rom\] input: steady pass .*\[PASS\]' $$log \
	    || { echo "album-viz-test: the steady pass broke its bound with the visualiser live — see $$log"; exit 1; }; \
	  if [ "$(BACKEND)" = uli2 ]; then \
	    [ -n "$$period" ] && [ -n "$$frame" ] && [ $$((frame * 100)) -le $$((period * $(ALBUM_FRAME_LIMIT_PCT))) ] \
	      || { echo "album-viz-test: producer frame worst '$$frame' c is over $(ALBUM_FRAME_LIMIT_PCT) % of the '$$period' c period"; exit 1; }; \
	  fi; \
	  vmixed=$$(sed -n 's/^\[album-rom\] paint: .* mixed_over=\([0-9][0-9]*\) .*/\1/p' $$log); \
	  vwait=$$(sed -n 's/^\[album-rom\] paint: .* wait_max=\([0-9][0-9]*\) .*/\1/p' $$log); \
	  [ "$$vmixed" = 0 ] && [ -n "$$vwait" ] && [ "$$vwait" -le 20 ] \
	    || { echo "album-viz-test: ACT-1/ACT-2 failed with the meter's entry (mixed_over='$$vmixed' wait_max='$$vwait')"; exit 1; }; \
	  vizline=$$(grep '^\[album-rom\] viz: on ' $$log) \
	    || { echo "album-viz-test: no 'viz: on' row — the blob was refused or the album has no [viz]"; exit 1; }; \
	  num() { echo "$$vizline" | sed -n "s/.* $$1=\([0-9][0-9]*\).*/\1/p"; }; \
	  updates=$$(num updates); onsets=$$(num onsets); kicks=$$(num kicks); presents=$$(num presents); level=$$(num max_level); \
	  vf=$$(sed -n 's/^\[album-rom\] paint: .* video_frames=\([0-9][0-9]*\) .*/\1/p' $$log); \
	  [ -n "$$presents" ] && [ -n "$$vf" ] && [ $$((presents * 100)) -ge $$((vf * 95)) ] \
	    || { echo "album-viz-test: the handler presented '$$presents' of '$$vf' video frames — the motion is not presented once a frame"; exit 1; }; \
	  if [ "$(BACKEND)" = uli2 ]; then \
	    [ -n "$$updates" ] && [ $$((updates * 100)) -ge $$((vf * 95)) ] \
	      || { echo "album-viz-test: the reactor read '$$updates' of '$$vf' video frames — ULI2's sub-frame producer should leave a reading every frame"; exit 1; }; \
	  fi; \
	  [ "$$onsets" -gt 0 ] && [ "$$kicks" -gt 0 ] && [ "$$presents" -gt 0 ] && [ "$$level" -ge 8 ] \
	    || { echo "album-viz-test: the reactors did not react (onsets=$$onsets kicks=$$kicks presents=$$presents max_level=$$level)"; exit 1; }; \
	  vupd=$$(num update_worst); vper=$$(num period); vpre=$$(num preempted); vupds=$$(num updates); \
	  [ -n "$$vupd" ] && [ -n "$$vper" ] && [ "$$vupd" -gt 0 ] && [ $$((vupd * 100)) -le $$((vper * 2)) ] \
	    || { echo "album-viz-test: the visualiser's per-frame main-loop share update_worst='$$vupd' c is missing or over 2 % of the '$$vper' c period"; exit 1; }; \
	  [ -n "$$vpre" ] && [ $$((vpre * 100)) -le $$((vupds * 5)) ] \
	    || { echo "album-viz-test: preempted='$$vpre' of '$$vupds' updates: over 5 % were interrupted, so update_worst no longer covers the run"; exit 1; }; \
	  if ! echo "$$vizline" | grep -q ' backdrop=none '; then \
	    echo "$$vizline" | grep -q ' shown=true backdrop_toggles=2$$' \
	      || { echo "album-viz-test: the script's two Select presses did not hide and bring back the backdrop (want 'shown=true backdrop_toggles=2')"; exit 1; }; \
	  fi; \
	  echo "  $$vizline"; \
	  grep '^\[album-rom\] input: \(vblank\|steady\)' $$log | sed 's/^/  /'; \
	  $(call album_obj_check,$$log,album-viz-test)
	@echo "album-viz-test passed: the meter was reached and drawn, the reactors ran every frame from VBlank, and the audio ledger, the handler's grace, the producer frame, the visualiser's own per-frame share and the paint budget all held"

# UI-5's ACT-3: the gate script plus one `Select` edge **immediately after a skip**, so the entry is
# painted on the shallowest ring this app can present — the truncate has left the ring at its
# `SKIP_PRIME_CHUNKS` re-prime, below `PREFILL_SAMPLES`, and the producer has not refilled it yet.
# That is the one product risk `ALBUM-UI.md` §9.2 names. `spread>0` is the witness that the entry was
# carried across passes under the cell budget instead of painted whole; `underflows=0` is that it did
# not starve the audio. Its siblings are ACT-1/ACT-2/ACT-4 on the `paint:` line `album-test` and
# `album-card-test` already read.
# **Two arms since W3.5.** On ULI2 (the default) this script's `R` after a skip waits a few frames
# and the ring is healthy again before ACT-3's 20-frame deadline: a ULI2 producer frame is ~0.84 video
# frames against FLAC's ~3.7, so the refill outruns the deadline (measured 2026-12-07: `paint_passes=1
# max_cells=736 wait_max=11 spread=0 forced=0`, `underflows=0`). That is the rule working, and it is what
# the ULI2 leg asserts. The shallow-ring **spread** path is codec-agnostic code that this script
# reaches only on the FLAC arm, so a ULI2 run finishes by running the FLAC leg too, and the witness is
# kept rather than dropped.
album-paint-test: toolchain-check album-bake
	cd $(ALBUM_CRATE_DIR) && $(CARGO) build --release --target $(TARGET_SPEC) --bin album-play \
	  $(ALBUM_BACKEND_FEATURES) --features "input-replay deep-audit replay-script-act3"
	agb-gbafix $(ALBUM_ROM_BIN) -o $(ALBUM_PAINT_ROM)
	@status=0; \
	  timeout -k 5 240 $(GBA_TEST_RUNNER) $(ALBUM_PAINT_ROM) > $(ALBUM_PAINT_LOG) 2>&1 || status=$$?; \
	  [ $$status -eq 124 ] \
	    && echo "album-paint-test: the runner ended at the leash (exit 124), which is the pass path" \
	    || echo "album-paint-test: the runner exited $$status; the log is still the verdict"; \
	  grep -q '^\[album-rom\] verdict PASSED' $(ALBUM_PAINT_LOG) \
	    || { echo "album-paint-test: no 'verdict PASSED' line — see $(ALBUM_PAINT_LOG)"; exit 1; }; \
	  grep -q 'feed: .*underflows=0' $(ALBUM_PAINT_LOG) \
	    || { echo "album-paint-test: the ring booked an underflow across the shallow-ring paint — ACT-3's audio half failed"; exit 1; }; \
	  pspread=$$(sed -n 's/^\[album-rom\] paint: .* spread=\([0-9][0-9]*\) .*/\1/p' $(ALBUM_PAINT_LOG)); \
	  if [ "$(BACKEND)" = uli2 ]; then \
	    ppasses=$$(sed -n 's/^\[album-rom\] paint: .* paint_passes=\([0-9][0-9]*\) .*/\1/p' $(ALBUM_PAINT_LOG)); \
	    pforced=$$(sed -n 's/^\[album-rom\] paint: .* forced=\([0-9][0-9]*\) .*/\1/p' $(ALBUM_PAINT_LOG)); \
	    [ -n "$$ppasses" ] && [ "$$ppasses" -ge 1 ] && [ "$$pspread" = 0 ] && [ "$$pforced" = 0 ] \
	      || { echo "album-paint-test: the ULI2 arm's ACT-3 outcome changed — expected the entry deferred and painted whole on a healthy ring (paint_passes>=1 spread=0 forced=0), got paint_passes='$$ppasses' spread='$$pspread' forced='$$pforced'"; exit 1; }; \
	    echo "album-paint-test [uli2]: the entry after the skip was deferred until the ring was healthy again and painted whole inside the deadline (spread=0 forced=0) — ULI2's short producer frames refill the ring before ACT-3's deadline, so the spread path is witnessed on the FLAC arm below"; \
	  else \
	    [ -n "$$pspread" ] && [ "$$pspread" -ge 1 ] \
	      || { echo "album-paint-test: ACT-3 failed — spread='$$pspread', the shallow-ring entry painted whole instead of spreading under the cell budget"; exit 1; }; \
	  fi; \
	  pmixed=$$(sed -n 's/^\[album-rom\] paint: .* mixed_over=\([0-9][0-9]*\) .*/\1/p' $(ALBUM_PAINT_LOG)); \
	  [ -n "$$pmixed" ] && [ "$$pmixed" -eq 0 ] \
	    || { echo "album-paint-test: ACT-1 failed on this arm — a pass carried a producer frame and more than the cell budget (mixed_over='$$pmixed')"; exit 1; }; \
	  pwait=$$(sed -n 's/^\[album-rom\] paint: .* wait_max=\([0-9][0-9]*\) .*/\1/p' $(ALBUM_PAINT_LOG)); \
	  [ -n "$$pwait" ] && [ "$$pwait" -le 20 ] \
	    || { echo "album-paint-test: ACT-2 failed — a pending paint waited '$$pwait' video frames, past the 20-frame deadline"; exit 1; }; \
	  grep -q '^\[album-rom\] paint: .* \[PASS\]$$' $(ALBUM_PAINT_LOG) \
	    || { echo "album-paint-test: the paint line is not [PASS] — see $(ALBUM_PAINT_LOG)"; exit 1; }
	@if [ "$(BACKEND)" = uli2 ]; then $(MAKE) --no-print-directory album-paint-test BACKEND=flac; fi
	@echo "album-paint-test passed [$(BACKEND)]: ACT-1/ACT-2 hold and the ring never underflowed; ACT-3's spread under the cell budget is witnessed on the FLAC arm"

# LIST's runtime witness: the scene pane and the track list. The script walks the cycle to the list
# (blank -> art -> list), transfers the focus in with `Up` or `Down` (the cold entry focuses the
# **first** row, `enter = "first"`), moves three rows to the short final track and activates it. The assertions are the
# scene summary (`last=list`), the skip row the activation produced (`→track 3`, content_at=5), a
# real list window on the paint line (`max_cells` >= one window, `mixed_over=0`), and the audio
# ledger (`underflows=0`, `end=ALBUM_END`). The host model's F3/F7/F12 legs are `album_ui_host`'s.
album-list-test: toolchain-check album-bake
	cd $(ALBUM_CRATE_DIR) && $(CARGO) build --release --target $(TARGET_SPEC) --bin album-play \
	  $(ALBUM_BACKEND_FEATURES) --features "input-replay deep-audit replay-script-list"
	agb-gbafix $(ALBUM_ROM_BIN) -o $(ALBUM_LIST_ROM)
	@status=0; \
	  timeout -k 5 240 $(GBA_TEST_RUNNER) $(ALBUM_LIST_ROM) > $(ALBUM_LIST_LOG) 2>&1 || status=$$?; \
	  [ $$status -eq 124 ] \
	    && echo "album-list-test: the runner ended at the leash (exit 124), which is the pass path" \
	    || echo "album-list-test: the runner exited $$status; the log is still the verdict"; \
	  grep -q '^\[album-rom\] verdict PASSED' $(ALBUM_LIST_LOG) \
	    || { echo "album-list-test: no 'verdict PASSED' line — see $(ALBUM_LIST_LOG)"; exit 1; }; \
	  grep -q '^\[album-rom\] scene: last=list changes=2 implemented=6 declared=6' $(ALBUM_LIST_LOG) \
	    || { echo "album-list-test: the scene summary does not name the list with the registry's six implemented scenes — the cycle or the pane did not reach it"; exit 1; }; \
	  grep -q 'feed: .*underflows=0' $(ALBUM_LIST_LOG) \
	    || { echo "album-list-test: the ring booked an underflow across the list's paint — see $(ALBUM_LIST_LOG)"; exit 1; }; \
	  grep -q '^\[album-rom\] skip: →track 3 (from 1) content_at=5 periods' $(ALBUM_LIST_LOG) \
	    || { echo "album-list-test: the row activation did not retarget the transport to track 3 (the short final track) through the skip hand-off"; exit 1; }; \
	  grep -q '^\[album-rom\] traversal: .* end=ALBUM_END' $(ALBUM_LIST_LOG) \
	    || { echo "album-list-test: the run did not reach end=ALBUM_END after the list's retarget"; exit 1; }; \
	  lpassed=$$(sed -n 's/^\[album-rom\] paint: .* paint_passes=\([0-9][0-9]*\) .*/\1/p' $(ALBUM_LIST_LOG)); \
	  lcells=$$(sed -n 's/^\[album-rom\] paint: .* max_cells=\([0-9][0-9]*\) .*/\1/p' $(ALBUM_LIST_LOG)); \
	  lmixed=$$(sed -n 's/^\[album-rom\] paint: .* mixed_over=\([0-9][0-9]*\) .*/\1/p' $(ALBUM_LIST_LOG)); \
	  [ -n "$$lpassed" ] && [ "$$lpassed" -ge 1 ] \
	    || { echo "album-list-test: the paint line shows no list window (paint_passes='$$lpassed')"; exit 1; }; \
	  [ -n "$$lcells" ] && [ "$$lcells" -ge 480 ] \
	    || { echo "album-list-test: max_cells='$$lcells' is under one list window (480 cells) — the list did not paint"; exit 1; }; \
	  [ -n "$$lmixed" ] && [ "$$lmixed" -eq 0 ] \
	    || { echo "album-list-test: ACT-1 failed — a pass carried a producer frame and more than the cell budget (mixed_over='$$lmixed')"; exit 1; }; \
	  grep -q '^\[album-rom\] paint: .* \[PASS\]$$' $(ALBUM_LIST_LOG) \
	    || { echo "album-list-test: the paint line is not [PASS] — see $(ALBUM_LIST_LOG)"; exit 1; }
	@echo "album-list-test passed: the cycle reached the list, Up transferred the focus, the cursor moved to the short final track, A retargeted the transport, and the ring never underflowed"

# The same ROM, built without `deep-audit`: a **player** artifact, not a gate artifact. It plays the
# album and runs every always-on witness (the ALBM1 structure fold, the per-track tripwires, the pin
# cross-check, the FLAC boot gate, the live period audit) but skips the cold re-decode's pcm/fifo
# folds and the asset-region fold — ~75 s of CPU that is right for `album-rom` and wrong for a cart
# a human is watching. It says so twice rather than looking like a pass: a `[album-rom] NOTE` line at
# boot, and `pcm=SKIPPED, fifo=SKIPPED, assets=SKIPPED — built without deep-audit` in the verdict.
# `album-bake` stays a prerequisite for the same R11 reason as `album-rom`.
# 2b PR-(4)'s art gate (AP-4). Three instruments, each named:
#   * the tool's own self-test (box/off-palette/palette-cap/round-trip/determinism);
#   * two direct runs over the tracked cover, byte-identical — the bake's determinism leg
#     covers the album path, this covers the tool in isolation;
#   * the host suite over the *generated* blob through `gba-art`'s shipping parser and the
#     paint plan, which is the round-trip and allocation leg (`tests/album_art_host.rs`).
# A box smaller than the variant's ceiling is exercised as a tool run, because Decision B's
# selection term is what that run would feed the bake.
album-art-check: toolchain-check album-bake
	@python3 scripts/album_art.py --self-test
	@tmp=$$(mktemp -d); \
	  python3 scripts/album_art.py --cover assets/images/bioluminescent.jpeg --box 128x128 \
	    --out $$tmp/a.bin >/dev/null || { rm -rf $$tmp; exit 1; }; \
	  python3 scripts/album_art.py --cover assets/images/bioluminescent.jpeg --box 128x128 \
	    --out $$tmp/b.bin >/dev/null || { rm -rf $$tmp; exit 1; }; \
	  cmp -s $$tmp/a.bin $$tmp/b.bin \
	    || { echo "album-art-check: two runs of album_art.py differ — the art is not reproducible"; rm -rf $$tmp; exit 1; }; \
	  python3 scripts/album_art.py --cover assets/images/bioluminescent.jpeg --box 96x96 \
	    --out $$tmp/small.bin >/dev/null \
	    || { echo "album-art-check: a 96x96 box (Decision B's selection case) was refused by the tool"; rm -rf $$tmp; exit 1; }; \
	  rm -rf $$tmp
	@mkdir -p $(GATE_NEUTRAL_CWD)
	@cd $(GATE_NEUTRAL_CWD) && \
	  $(CARGO) test --release --manifest-path $(ALBUM_MANIFEST) --target $(HOST_TRIPLE) \
	    --test album_art_host > $(abspath $(ALBUM_ART_LOG)) 2>&1; \
	  status=$$?; \
	  [ $$status -eq 0 ] && grep -q '^test result: ok\.' $(abspath album-art-test.log) \
	    || { tail -n 30 $(abspath album-art-test.log); echo "album-art-check: the ART1 host legs did not pass — see $(ALBUM_ART_LOG)"; exit 1; }; \
	  n=$$(sed -n 's/^test result: ok\. \([0-9][0-9]*\) passed.*/\1/p' $(abspath album-art-test.log) | tail -1); \
	  [ -n "$$n" ] && [ "$$n" -ge 2 ] \
	    || { echo "album-art-check: collected '$$n' ART1 tests, needs >= 2"; exit 1; }
	@echo "album-art-check passed: the tool self-tests, two runs agree, a 96x96 box is legal, and the generated blob re-reads through gba-art"

# ALVZ1's gate (ALBUM-PLAYER.md §8): the visualiser timeline the bake writes when an album asks for
# `[viz] streams`. Four instruments, each named:
#   * the tool's own self-test (synthetic clicks and tones: layout, levels, release, onsets,
#     refractory, refusals, determinism);
#   * the reader's unit tests (`crates/gba-viz`), written against README.md, not against the writer;
#   * a second bake of the same album: alvz1.bin must be byte-identical (the real path, not a fixture);
#   * the host suite over the *generated* blob through the shipping reader, held to the manifest's
#     clock and album length (`tests/album_viz_host.rs`).
# The test album opts in. An album without `[viz]` bakes no analysis and an empty blob, which the
# host suite also accepts. This is the data half of VIZ; the on-screen half is AP-6's `album-viz-test`.
album-viz-check: toolchain-check album-bake
	@python3 scripts/album_viz.py --self-test
	@python3 scripts/album_backdrop.py --self-test
	@python3 scripts/tile_merge.py --self-test
	@mkdir -p $(GATE_NEUTRAL_CWD)
	@cd $(GATE_NEUTRAL_CWD) && \
	  $(CARGO) test --release --manifest-path $(abspath crates/gba-viz/Cargo.toml) --target $(HOST_TRIPLE) -q \
	    || { echo "album-viz-check: the gba-viz reader's unit tests failed"; exit 1; }
	@tmp=$$(mktemp -d); cp $(ALBUM_CRATE_DIR)/assets/alvz1.bin $$tmp/first.bin; \
	  $(MAKE) --no-print-directory album-bake > $$tmp/rebake.log 2>&1 \
	    || { tail -n 20 $$tmp/rebake.log; echo "album-viz-check: the second bake failed"; rm -rf $$tmp; exit 1; }; \
	  cmp -s $$tmp/first.bin $(ALBUM_CRATE_DIR)/assets/alvz1.bin \
	    || { echo "album-viz-check: two bakes wrote different alvz1.bin — the analysis is not reproducible"; rm -rf $$tmp; exit 1; }; \
	  rm -rf $$tmp
	@cd $(GATE_NEUTRAL_CWD) && \
	  $(CARGO) test --release --manifest-path $(ALBUM_MANIFEST) --target $(HOST_TRIPLE) \
	    --test album_viz_host > $(abspath $(ALBUM_VIZ_LOG)) 2>&1; \
	  status=$$?; \
	  [ $$status -eq 0 ] && grep -q '^test result: ok\.' $(abspath $(ALBUM_VIZ_LOG)) \
	    || { tail -n 30 $(abspath $(ALBUM_VIZ_LOG)); echo "album-viz-check: the ALVZ1 host legs did not pass — see $(ALBUM_VIZ_LOG)"; exit 1; }; \
	  n=$$(sed -n 's/^test result: ok\. \([0-9][0-9]*\) passed.*/\1/p' $(abspath $(ALBUM_VIZ_LOG)) | tail -1); \
	  [ -n "$$n" ] && [ "$$n" -ge 24 ] \
	    || { echo "album-viz-check: collected '$$n' ALVZ1 tests, needs >= 24 (6 ALVZ1 legs + 18 VIZ legs: the feed, the meter scene, the pulse, the dispatch, the ring, the style and the backdrop's map, music motion, steady motion, flash and Select toggle)"; exit 1; }
	@echo "album-viz-check passed: the tool self-tests (and the backdrop's and tile_merge's), the reader's unit tests pass, two bakes agree, and the generated blob re-reads through gba-viz and agrees with ALBM1, and the VIZ feed, meter scene, pulse, dispatch, ring and backdrop legs pass"

# --- sprites: the `include_aseprite!` audit (Path A's safety net) -------------
#
# Path A hands the tracked `.aseprite` to `agb_image_converter` at compile time,
# so every rule it enforces is a BUILD PANIC: `TooManyColoursInSprite`, `The
# sprite size (x, y) is invalid`, `DoesNotFitError`, a duplicate tag's `pub
# static`, or an unresolved path's `Aseprite file should exist`.
# `scripts/sprite_audit.py` is those same rules as a verdict beside the file:
# sizes, the 15-opaque + transparent bank limit, 5-bit truncation collisions,
# partial alpha (which agb turns into holes), tag identity and range, and the OBJ
# tile/bank sum the set spends against §5.1's 1,024-tile / 16-bank pools (AP-6's
# ceiling).
#
# `--scan` resolves each call site's path exactly as agb does (CARGO_MANIFEST_DIR,
# then one level up), which is why a repo-root `assets/sprites/` is reachable
# only as `../../assets/...` from this crate — the footgun the check exists for.
#
# Zero sources is not a failure: the crate has no `include_aseprite!` yet, and
# the target says so rather than claiming a green it did not measure.
album-sprites-check:
	@python3 scripts/sprite_audit.py --self-test
	@python3 scripts/sprite_audit.py --scan $(ALBUM_CRATE_DIR) --bg-spec $(ALBUM_LAYOUT_SPEC) $(SPRITE_SRC_DIR)

# The human artifact, and the **only** build that names `product-start`: it opens on the record's
# first track (track 0). The gate arms keep track 1, whose 4.3-minute master would make a scripted
# traversal pay for nothing (the `START_TRACK` doc explains the split).
album-player-rom: album-bake
	cd $(ALBUM_CRATE_DIR) && $(CARGO) build --release --target $(TARGET_SPEC) --bin album-play \
	  $(ALBUM_BACKEND_FEATURES) --features product-start
	agb-gbafix $(ALBUM_ROM_BIN) -o $(ALBUM_FAST_ROM)
	@ls -l $(ALBUM_FAST_ROM)
	@$(call SIZE_CHECK,$(ALBUM_ROM_BIN))
	@$(SIZE) -A $(ALBUM_ROM_BIN) | grep -E '^(File|\.text|\.iwram|\.bss)'
	@echo "  run: timeout -k 5 600 $(GBA_TEST_RUNNER) $(ALBUM_FAST_ROM) 2>&1 | grep '^\[album-rom\]'"
	@echo "  this build does not verify decoded content: pcm/fifo/assets are SKIPPED, by design."

# The `crash-probe` cart artifact (HARDWARE-CRASH.md §6, experiment E4): the product image plus the
# hardware diagnostic — stack guard, stack high-water, 1 Hz state HUD — and `stack-probe` (PV-13,
# #238), the decode path's own high-water sampling: the four probe points land after the decode, so
# without it the run's deepest decode moment is only witnessed as a guard touch, never measured
# (§12/§13). Never a product: both features are off in every shipped and gated artifact, and this is
# the only target that names them (besides `album-stack-gate`, which builds `stack-probe` alone).
# Distinct from `album-probe-rom` (the five-image `examples/album_probe` spike family). On a cart the
# screen is the only log; on mGBA every reading is also mirrored to `agb::println!`, which is where
# the instrument proves itself before it goes to hardware.
album-crash-probe-rom: album-bake
	cd $(ALBUM_CRATE_DIR) && $(CARGO) build --release --target $(TARGET_SPEC) --bin album-play \
	  $(ALBUM_BACKEND_FEATURES) --features product-start,crash-probe,stack-probe
	agb-gbafix $(ALBUM_ROM_BIN) -o album-crash-probe.gba
	@ls -l album-crash-probe.gba
	@$(call SIZE_CHECK,$(ALBUM_ROM_BIN))
	@echo "  run: timeout -k 5 600 $(GBA_TEST_RUNNER) album-crash-probe.gba 2>&1 | grep -E '^\[album-rom\] (probe|stack|entry)'"
	@echo "  on a cart the screen is the only log; on mGBA the probe:/stack: lines are the channel."

# **§14 Fixture B — the hardware hog** (HARDWARE-CRASH.md §13/§14; #238, #321): the fixture that
# states the crash's worst case instead of hoping for it, so every #321 margin-work iteration is one
# bounded pass, not a playthrough of a 49-minute album. The hog (§13's measured breach, 3,456 B,
# `src/album_play_main/stack_hog.rs::BYTES`) is held live across the ULI2 decode in
# `Producer::next_frame_planar` — the one per-frame decode chokepoint — seating the decode entry at
# or below `__iwram_end` so every decode path breaches on the first frame, whatever the content:
# the pre-fix build must die within seconds on any audio, silence included, and the post-fix
# build's recovered budget is what makes it pass. The fixture is the short album with
# `replay-script-a` + `product-start` (the `album-stack-gate` shape: the breach is hog-driven and
# content-independent, and the short fixture keeps the loop to a minute) plus both diagnostics —
# `crash-probe` for the cart's screen-as-log, `stack-probe` for the per-path minima beside it.
# Never a product: both fixture features are off in every shipped and gated artifact.
ALBUM_STACK_HOG_ROM := album-stack-hog.gba
ALBUM_STACK_HOG_LOG := album-stack-hog.log

album-stack-hog-rom: album-short-bake
	cd $(ALBUM_CRATE_DIR) && $(CARGO) build --release --target $(TARGET_SPEC) --bin album-play \
	  $(call album_uli2_features,$(ALBUM_SHORT)),replay-script-a,product-start,crash-probe,stack-probe,stack-hog
	agb-gbafix $(ALBUM_ROM_BIN) -o $(ALBUM_STACK_HOG_ROM)
	@ls -l $(ALBUM_STACK_HOG_ROM)
	@echo "  the mGBA witness is 'make album-stack-hog-test'; on a cart the screen is the log."
	@echo "  calibrated once (§14): the pre-fix build died within seconds (the 'hog:' line seats it;"
	@echo "  cart-confirmed 2026-12-26, #328); #321's first cut (PRE → .ewram) landed 2026-12-27, so the"
	@echo "  fixture now survives — the gate guards the fix, and a revert re-seats the breach."

# The fixture's mGBA leg — now the fix's guard, not the breach's witness. The fixture is unchanged
# (the same 3,456 B seat, calibrated to die pre-fix on both machines, #328); what changed is the
# floor under it: #321's first cut (PRE to `.ewram`, the `ewram-tables` arm) lifted `__iwram_end`
# by 2,048 B, so the seat that breached by 60 B now sits clear of it and the seated decode path
# reaches its verdict. The gate asserts the post-fix shape: (1) the `hog:` line seats the decode
# entry **above** `__iwram_end` (`margin > 0`) — the recovered budget is real; (2) the run **reaches
# its verdict** — the seated path survived, §14's post-fix pass. A revert of the stack-headroom arm
# re-seats the breach (margin <= 0, dead run) and reddens this. The seat is never re-sized to suit:
# `BYTES` stays at §13's measured 3,456 B, so a green run here is the fix's doing, not a smaller hog.
album-stack-hog-test: album-stack-hog-rom toolchain-check
	@status=0; \
	  timeout -k 5 120 $(GBA_TEST_RUNNER) $(ALBUM_STACK_HOG_ROM) > $(ALBUM_STACK_HOG_LOG) 2>&1 || status=$$?; \
	  echo "album-stack-hog-test: the runner exited $$status (124 = the leash; a surviving run loops past it, so the log's verdict is the witness)"; \
	  grep -q '^\[album-rom\] hog: seat=' $(ALBUM_STACK_HOG_LOG) \
	    || { echo "album-stack-hog-test: no 'hog:' line — the fixture did not run; see $(ALBUM_STACK_HOG_LOG)"; exit 1; }; \
	  marg=$$(sed -n 's/^\[album-rom\] hog: .* margin=\(-\?[0-9][0-9]*\) .*/\1/p' $(ALBUM_STACK_HOG_LOG) | head -1); \
	  [ -n "$$marg" ] \
	    || { echo "album-stack-hog-test: the 'hog:' line carries no margin= — see $(ALBUM_STACK_HOG_LOG)"; exit 1; }; \
	  [ "$$marg" -gt 0 ] \
	    || { echo "album-stack-hog-test: the decode entry is seated $$marg B at or below __iwram_end — the stack-headroom arm (#321, PRE to .ewram) did not lift the floor above the hog's 3,456 B seat, so the fixture still breaches; the recovered budget is not real; see $(ALBUM_STACK_HOG_LOG)"; exit 1; }; \
	  if ! grep -q 'verdict PASSED' $(ALBUM_STACK_HOG_LOG); then \
	    echo "album-stack-hog-test: the seated hog did NOT reach its verdict — the run died in the decode window; the recovered budget is not enough for the seated decode path to survive (§14's post-fix pass is unmet); see $(ALBUM_STACK_HOG_LOG)"; exit 1; \
	  fi; \
	  grep '^\[album-rom\] FAIL' $(ALBUM_STACK_HOG_LOG) | head -3 || true; \
	  sed -n 's/^\[album-rom\] hog: /  hog: /p' $(ALBUM_STACK_HOG_LOG)
	@echo "album-stack-hog-test passed: the fixture's unchanged 3,456 B seat now sits above __iwram_end and"
	@echo "  the seated decode path reaches its verdict — §13's mechanism, fixed. #321's first cut (PRE to"
	@echo "  .ewram) bought back 2,048 B of .iwram, lifting the floor above the seat that breached by 60 B"
	@echo "  before the fix (#328's cart calibration). A revert of that arm re-seats the breach and reddens this."

# Which file the two album images are written to, for a caller that copies one (the album generator,
# RB-1.4): `make -s album-print-rom [AUDITED=1] [BACKEND=…]` prints `album-rom`'s name under AUDITED=1
# and `album-player-rom`'s otherwise. It builds nothing; it exists so the names live only here.
album-print-rom:
	@echo $(if $(filter 1,$(AUDITED)),$(ALBUM_BACKEND_ROM),$(ALBUM_FAST_ROM))

# **The album generator** (RB-1, ALBUM-PLAYER.md §9.2; album-generator/ALBUM-BAKE.md): an album you
# bring, from album-generator/assets/ (or ALBUM_GENERATE_ASSETS=<dir>), to
# album-generator/build/<slug>.gba. These targets only call the script, so the script stays the one
# entry point; it derives a config and runs `album-player-rom` / `album-rom` itself.
#   make album-generate [BACKEND=flac] [AUDITED=1] [VARIANT=<id>] [ALBUM_GENERATE_ASSETS=<dir>]
#   make album-generate-clean [CLEAN_ALL=1]   intermediates; CLEAN_ALL=1 also removes build/
#   make album-generate-check                 the generator's self-test and its end-to-end witness:
#     the tracked test album, brought as an album file, bakes ALBM1/assets.rs/art1.bin/alvz1.bin/album.uli
#     byte-for-byte like `make album-bake`; plus the build, --clean, the defaults and the named
#     negatives. A few minutes; it re-bakes the test album last and never touches build/ or assets/.
ALBUM_GENERATE_ASSETS ?= album-generator/assets
album-generate:
	album-generator/generate.sh --assets "$(ALBUM_GENERATE_ASSETS)" --backend $(BACKEND) \
	  $(if $(filter 1,$(AUDITED)),--audited) $(if $(VARIANT),--variant $(VARIANT))

# RB-2: the interactive generator over album-generator/albums/<folder>/ (one folder per album). It
# scans a folder into its album.toml when there is none, shows what the GBA will show and whether it
# fits, and bakes on request through generate.sh. ALBUM_NAME=<folder> skips the folder list.
#   make album-generate-interactive [ALBUM_NAME=<folder>] [BACKEND=flac]
album-generate-interactive:
	album-generator/generate.sh --interactive --backend $(BACKEND) \
	  $(if $(ALBUM_NAME),--album "$(ALBUM_NAME)") $(if $(VARIANT),--variant $(VARIANT))

album-generate-help:
	@album-generator/generate.sh help

album-generate-clean:
	album-generator/generate.sh $(if $(filter 1,$(CLEAN_ALL)),--clean-all,--clean)

album-generate-check:
	album-generator/generate.sh --self-test

# The hardware differential pair for the page-fill hypothesis (ALBUM-PLAYER.md §5.2's note; §13 AP-7a).
# `album-player-fill.gba` is the fast player with the explicit transparent page fill over every visible
# cell of the three backgrounds; `album-player-nofill.gba` is the same source built with
# `no-page-fill`, which leaves agb's reserved blank VRAM tile in the visible map. On mGBA both look the
# same (mGBA initialises VRAM to zero); on a Quick-Boot loader that does not, only the fill build is
# guaranteed to show the intended art instead of whatever VRAM held. Flash both; the one that boots
# tells you whether the page fill was the hardware difference. Neither image is a gate artifact.
album-diff-rom: album-bake
	cd $(ALBUM_CRATE_DIR) && $(CARGO) build --release --target $(TARGET_SPEC) --bin album-play \
	  $(ALBUM_BACKEND_FEATURES)
	agb-gbafix $(ALBUM_ROM_BIN) -o $(ALBUM_DIFF_FILL_ROM)
	cd $(ALBUM_CRATE_DIR) && $(CARGO) build --release --target $(TARGET_SPEC) --bin album-play \
	  $(ALBUM_BACKEND_FEATURES) --features no-page-fill
	agb-gbafix $(ALBUM_ROM_BIN) -o $(ALBUM_DIFF_NOFILL_ROM)
	@ls -l $(ALBUM_DIFF_FILL_ROM) $(ALBUM_DIFF_NOFILL_ROM)
	@echo "  flash BOTH: $(ALBUM_DIFF_FILL_ROM) has the explicit page fill (the fix);"
	@echo "  $(ALBUM_DIFF_NOFILL_ROM) omits it (the old reserved-blank-tile behaviour)."
	@echo "  If only the fill image shows the surface, the loader did not initialise VRAM."

# AP-1's gate (PR-3b-iii-B): the album plays **through** its tracks — two or more visits, every skip,
# every pause, and every track-end advance — and the run's own log is the verdict.
#
# The audited `album-rom` is a HARDWARE build, and a headless run cannot press a key, so the only
# image that can witness a skip, a pause or an advance is the REPLAY arm: the same ROM with
# `input-replay`'s compiled-in key script. It is built WITH `deep-audit` (named explicitly, so a
# change to the crate's default features cannot silently turn this gate into an unaudited one): the
# content proofs are part of the verdict here, not an optional extra.
#
# The verdict is the LOG, never the exit status. A PASS prints its verdict and then loops forever, so
# the leash is what ends the run and **exit 124 IS this gate's pass path** — the run's first
# assertion says so out loud. The leash has real headroom: the measured time-to-verdict for this arm
# is **17.2 s** (18.3 s on the run before it) against 120 s, ~7x slack for a slower host.
#
# The fixture starts on track 1 (`START_TRACK`): track 0 is the 4.3-minute master, and starting there
# would make this run ~1.8x longer for the same proof. The ROM prints `start_track=1` at boot so the
# choice is never read as the album's own start.
#
# Every assertion is a named failure rather than a bare grep, and `content_at=5 periods (expected 5)`
# is `SKIP_PRIME_CHUNKS + 1` = 4 + 1, the cover's depth — written here as the gate's own arithmetic
# instead of read back from the run it is gating. The log's `advance:` rows carry the boundary gap:
# 4 of its periods are the `SKIP_PRIME_CHUNKS` design constant, the rest is counted, so it is
# **derived**, not measured — the echo says so and no comment here calls it measured.
#
# The rows and the latency terms are read, not only the summaries (PR-3b-fix2): every `pause:` row
# must show `gain=0` at the freeze and `dropped=0` across the pause, every latency leg in the
# `input:`/`latency:` lines and in the skip rows is compared with its bound, the ISR bracket must be
# under the 16-sample grace, and the set of `proof track N:` lines is compared with the set of
# `feed: … track=N` visits — a visited track with no proof row, or a proof row for a track nobody
# visited, fails. Each is its own named assertion, so a doctored log names the term it doctored.
#
# **Capacity is a print constraint, not a verdict (R13).** The gate compares a printed row count with
# the census line's `printed=`, never with `occurred=`: a long interactive session can cross more
# visits/skips/boundaries than the log holds, and the rows it kept are each their own witness. The
# three census lines (`visits:`, `skips:`, `advances:`) are required to be present.
#
# **`dropped=0 (ring empty at mark)` is a pass, a bare `dropped=0` is not.** A press taken on the pass
# where a visit's audio has already drained truncates an empty ring and legitimately drops nothing;
# the ROM records that it *performed* the truncate and prints the ring-empty annotation, so the gate
# can tell that from a missing truncate. A track-end advance still requires plain `dropped=0`.
#
# **The pass bound is this run's own measurement, in cycles, and it is a *steady*-pass bound.** The
# `input: steady pass worst=` line's bound is checked here to equal the run's worst producer frame +
# one period (573,440) + the margin (280,896), and the skip summary's `take→hand-off<=` to equal this
# run's measured pass in periods plus one. The old fixed 3-period / 6-frame ceilings were emulator
# measurements (R3) and are gone.
#
# **Two pass lines, because one number cannot answer both questions (2026-12-01, ALBUM-UI.md §9.1).**
# `input: pass worst=` is every pass, scene entries included: it is the wait a press can sit behind
# and the quantity the skip bound is derived from, so it is never narrowed. `input: steady pass
# worst=` excludes the passes that painted a scene entry, because the bound's model is one producer
# frame + one period of flow control + one vblank of frame service and a 480-cell region fill is none
# of those — `album-card-test` reported a scene pass 704 c past a bound it had no term for, while
# every steady pass in that run was under 1.22 M c. `input: event passes=`/`worst=` is printed so the
# excluded class is visible and countable, and `ALBUM-PLAYER.md` §10.6 is where its own bound lands.
#
# **`BOOT`'s legs are here, because the boot path is AP-1's path** (2026-12-07, ALBUM-UI.md §7). The gate
# script now presses `Select` at the prompt and `Start` two frames later, so every run reaches the album
# through the ruled flow, and four things are read off the log: the prompt is the zero state
# (`transport=IDLE periods=0 focus=none` — a screen that says PRESS START with a period already served is
# a run that began before the press); the non-`Start` press is refused **and counted** (`refused=1`, the
# model's own counter) while the panes do not move (`scene: … changes=0`); the stage ledger puts the
# prompt and the wait after `gate` and before `prefill`, which is placement C — validate the album before
# the prompt, decode no audio before it; and the player's own boot work (`total − wait`, the listener's
# wait subtracted because it is not the cart's) fits AP-1's 1.5 s ceiling. That last comparison is the one
# the AP-1 row has asked for since 2026-11-20 and never had: the number was printed and nothing read it.
album-test: toolchain-check album-bake
	cd $(ALBUM_CRATE_DIR) && $(CARGO) build --release --target $(TARGET_SPEC) --bin album-play $(ALBUM_BACKEND_FEATURES) --features "input-replay deep-audit"
	agb-gbafix $(ALBUM_ROM_BIN) -o $(ALBUM_REPLAY_ROM)
	@status=0; \
	  timeout -k 5 120 $(GBA_TEST_RUNNER) $(ALBUM_REPLAY_ROM) > $(ALBUM_TEST_LOG) 2>&1 || status=$$?; \
	  [ $$status -eq 124 ] \
	    && echo "album-test: the runner ended at the leash (exit 124), which is the pass path — a PASS loops forever" \
	    || echo "album-test: the runner exited $$status, not 124; the log is still the verdict (a refused boot exits early)"; \
	  grep -q '^\[album-rom\] verdict PASSED' $(ALBUM_TEST_LOG) \
	    || { echo "album-test: no 'verdict PASSED' line — the run did not finish, or a gated term failed; see $(ALBUM_TEST_LOG)"; exit 1; }; \
	  grep -q 'ledger=true, audit=true, handoffs=true, pause=true, skip=true, advance=true, cadence=true, isr=true, reaction=true, pcm=true, fifo=true, assets=true' $(ALBUM_TEST_LOG) \
	    || { echo "album-test: a gated verdict term is not true — the verdict line names it; see $(ALBUM_TEST_LOG)"; exit 1; }; \
	  grep -q 'built without deep-audit' $(ALBUM_TEST_LOG) \
	    && { echo "album-test: the gate arm was built without deep-audit — its content proofs were SKIPPED, not passed"; exit 1; } || true; \
	  grep -q '^\[album-rom\] boot: screen=boot cells=[0-9][0-9]* transport=IDLE periods=0 focus=none icon=play' $(ALBUM_TEST_LOG) \
	    || { echo "album-test: there is no BOOT prompt line, or the prompt is not the zero state it claims — a screen that says PRESS START with the transport already IDLE-less, or with a period already served, or with a focus, or showing pause bars where the chrome should promise that a press starts audio, is a run that began before the press (ALBUM-UI.md §7.2)"; exit 1; }; \
	  grep -q '^\[album-rom\] boot: started frames=[0-9][0-9]* refused=1 ' $(ALBUM_TEST_LOG) \
	    || { echo "album-test: the boot screen did not report accepting Start with the script's one non-Start press refused and counted — F10's refusal count is the model's own, so a 0 here means either the press never arrived or nothing counted it"; exit 1; }; \
	  grep -q '^\[album-rom\] boot: surface=.*gate=.*prompt=.*wait=.*prefill=.*total=' $(ALBUM_TEST_LOG) \
	    || { echo "album-test: the boot stage ledger does not put the prompt and the wait after the gate and before the prefill — the ruled placement (ALBUM-UI.md §7.1, option C) is not what this image does: the album must be validated before the prompt, and no audio decoded before it"; exit 1; }; \
	  totalc=$$(sed -n 's/^\[album-rom\] boot: .*total=\([0-9][0-9]*\)c$$/\1/p' $(ALBUM_TEST_LOG)); \
	  waitc=$$(sed -n 's/^\[album-rom\] boot: .*wait=\([0-9][0-9]*\)c.*$$/\1/p' $(ALBUM_TEST_LOG)); \
	  [ -n "$$totalc" ] && [ -n "$$waitc" ] \
	    || { echo "album-test: the boot ledger does not print its total= and wait= terms — AP-1's 1.5 s ceiling cannot be read off a log that withholds them"; exit 1; }; \
	  cartc=$$((totalc - waitc)); \
	  [ "$$cartc" -le 25170000 ] \
	    || { echo "album-test: the player's own boot work is $$cartc c, over AP-1's 1.5 s ceiling at 16.78 MHz (25,170,000 c) — the listener's wait is subtracted because it is not the cart's, so what is measured here is prompt-visible-plus-arm: the term this row has printed since 2026-11-20 and never compared against anything"; exit 1; }; \
	  grep -q '^\[album-rom\] scene: last=blank changes=0 implemented=6 declared=6' $(ALBUM_TEST_LOG) \
	    || { echo "album-test: the press the boot screen refused still moved the panes (changes is not 0), or the scene registry is not the six scenes the spec declares — the run's own post-drain scene summary names both"; exit 1; }; \
	  grep -q 'feed: .*underflows=0' $(ALBUM_TEST_LOG) \
	    || { echo "album-test: the ring booked an underflow — the feed line's underflows= is not 0"; exit 1; }; \
	  grep -q 'audit: hw_periods=[0-9]* coalesced=0 late=0' $(ALBUM_TEST_LOG) \
	    || { echo "album-test: the period audit refuses the run — coalesced or late is not 0"; exit 1; }; \
	  visits=$$(sed -n 's/.*traversal: visits=\([0-9][0-9]*\) .*/\1/p' $(ALBUM_TEST_LOG)); \
	  [ -n "$$visits" ] && [ "$$visits" -ge 2 ] \
	    || { echo "album-test: traversal read '$$visits' visits, needs >= 2 — a one-track run never reached a boundary"; exit 1; }; \
	  vprint=$$(sed -n 's/^\[album-rom\] visits: occurred=[0-9][0-9]* printed=\([0-9][0-9]*\) .*/\1/p' $(ALBUM_TEST_LOG)); \
	  [ -n "$$vprint" ] \
	    || { echo "album-test: the visits census line is missing — the print log's depth is not a verdict and the run must say occurred= vs printed="; exit 1; }; \
	  grep -q '^\[album-rom\] traversal: .* end=ALBUM_END' $(ALBUM_TEST_LOG) \
	    || { echo "album-test: the traversal did not reach end=ALBUM_END — it wrapped or stopped early"; exit 1; }; \
	  skips=$$(sed -n 's/.*skip: skips=\([0-9][0-9]*\) .*/\1/p' $(ALBUM_TEST_LOG)); \
	  [ -n "$$skips" ] && [ "$$skips" -ge 1 ] \
	    || { echo "album-test: skip: skips=$$skips, needs >= 1 — the REPLAY script's skips did not run"; exit 1; }; \
	  grep -q '^\[album-rom\] skip: skips=[1-9][0-9]* .*expected_content_at=5 .*\[PASS\]' $(ALBUM_TEST_LOG) \
	    || { echo "album-test: the skip summary is not [PASS] (or expected_content_at is not 5 = SKIP_PRIME_CHUNKS + 1)"; exit 1; }; \
	  soccurred=$$(sed -n 's/^\[album-rom\] skips: occurred=\([0-9][0-9]*\) .*/\1/p' $(ALBUM_TEST_LOG)); \
	  sprinted=$$(sed -n 's/^\[album-rom\] skips: occurred=[0-9][0-9]* printed=\([0-9][0-9]*\) .*/\1/p' $(ALBUM_TEST_LOG)); \
	  [ -n "$$soccurred" ] && [ -n "$$sprinted" ] && [ "$$soccurred" -eq "$$skips" ] \
	    || { echo "album-test: the skips census (occurred='$$soccurred', printed='$$sprinted') disagrees with skips=$$skips — every skip must be counted even when its row does not fit"; exit 1; }; \
	  rows=$$(grep -c '^\[album-rom\] skip: →track' $(ALBUM_TEST_LOG) || true); \
	  [ "$$rows" -eq "$$sprinted" ] \
	    || { echo "album-test: $$rows skip rows for printed=$$sprinted (skips=$$skips occurred) — the log is truncated or a printed row is missing"; exit 1; }; \
	  bad=$$(grep '^\[album-rom\] skip: →track' $(ALBUM_TEST_LOG) | grep -Evc 'content_at=5 periods \(expected 5\) old=0 .*underflow_delta=0 .*take→hand-off=[0-9][0-9]* periods \(bound [0-9][0-9]*\) .*dropped=(0 \(ring empty at mark\)|[1-9][0-9]*)' || true); \
	  [ "$$bad" -eq 0 ] \
	    || { echo "album-test: $$bad skip row(s) with content_at != 5, stale audio (old != 0), an underflow delta, no take->hand-off number with its bound, or a bare dropped=0 — 0 is legal only with the ring-empty annotation, because the gate is that the hand-off performed its truncate"; exit 1; }; \
	  bad=$$(grep '^\[album-rom\] skip: →track' $(ALBUM_TEST_LOG) | grep -vc '\[PASS\]' || true); \
	  [ "$$bad" -eq 0 ] \
	    || { echo "album-test: $$bad skip row(s) are not [PASS]"; exit 1; }; \
	  pairs=$$(sed -n 's/.*pause: pairs=\([0-9][0-9]*\) .*/\1/p' $(ALBUM_TEST_LOG)); \
	  [ -n "$$pairs" ] && [ "$$pairs" -ge 1 ] \
	    || { echo "album-test: pause: pairs=$$pairs, needs >= 1 — the pause half of the script did not run"; exit 1; }; \
	  grep -Eq '^\[album-rom\] pause: pairs=[1-9][0-9]* toggles=[0-9][0-9]* ignored=[0-9][0-9]* refills=[0-9][0-9]* seeks=[0-9][0-9]* applied=[0-9][0-9]* limit=[0-9][0-9]* bound=[0-9][0-9]* resume bound=([0-9][0-9]*|not measured on this arm) \[PASS\]$$' $(ALBUM_TEST_LOG) \
	    || { echo "album-test: the pause summary is not [PASS], or is missing the refills=/resume bound= terms PR-3c prints — an image whose ledger cannot say whether a resume had to wait is not a PR-3c image"; exit 1; }; \
	  refills=$$(sed -n 's/.*pause: pairs=[0-9][0-9]* toggles=[0-9][0-9]* ignored=[0-9][0-9]* refills=\([0-9][0-9]*\) .*/\1/p' $(ALBUM_TEST_LOG)); \
	  seeked=$$(grep -c '^\[album-rom\] pause-seek [0-9]*: track .* route=refill$$' $(ALBUM_TEST_LOG) || true); \
	  short=$$(( $$(grep -c '^\[album-rom\] pause [0-9].*primable=no' $(ALBUM_TEST_LOG) || true) - seeked )); \
	  [ -n "$$refills" ] && [ "$$refills" -eq "$$short" ] \
	    || { echo "album-test: the pause summary counts $$refills starved resume(s) while $$short row(s) print primable=no — the count and the rows have to be one story, because a branch this ledger never prints is not a branch that never happened"; exit 1; }; \
	  grep -Eq '^\[album-rom\] pause: .* seeks=1 applied=1 ' $(ALBUM_TEST_LOG) && [ "$$seeked" = 1 ] \
	    || { echo "album-test: the gate script presses next once while paused (A at 620, before the Start at 650), so the pause summary must read seeks=1 applied=1 with one 'pause-seek' row — PAUSED-SEEK (ALBUM-UI.md §4.5, F14) did not apply it"; exit 1; }; \
	  prow=$$(grep -c '^\[album-rom\] pause [0-9]' $(ALBUM_TEST_LOG) || true); \
	  [ "$$prow" -eq "$$pairs" ] \
	    || { echo "album-test: $$prow pause row(s) for pairs=$$pairs — a pair printed no row, or a row is not a pair"; exit 1; }; \
	  bad=$$(grep '^\[album-rom\] pause [0-9]' $(ALBUM_TEST_LOG) | grep -Evc 'action→freeze=[0-9][0-9]* periods \(bound [0-9][0-9]*\) gain=0 committed=[0-9][0-9]* ; resume@frame=[0-9][0-9]* committed=[0-9][0-9]* dropped=0 (primable=yes resume→arm=0 frames|primable=no resume→arm=[0-9][0-9]* frames) \(bound ([0-9][0-9]*|not measured on this arm)\) \[PASS\]$$' || true); \
	  [ "$$bad" -eq 0 ] \
	    || { echo "album-test: $$bad pause row(s) did not reach gain=0 before the freeze, booked dropped!=0 across the pause, or did not print its primable= and resume→arm= pair against a bound — the row, not only the summary, is read here"; exit 1; }; \
	  detect=$$(sed -n 's/.*detect_latency max=\([0-9][0-9]*\) frames.*/\1/p' $(ALBUM_TEST_LOG)); \
	  [ -n "$$detect" ] && [ "$$detect" -le 1 ] \
	    || { echo "album-test: detect_latency max='$$detect' frames, must be <= 1 (DEBOUNCE_FRAMES - 1) — the press->detect leg is outside its bound or the line is missing"; exit 1; }; \
	  take=$$(sed -n 's/.*take_latency max=\([0-9][0-9]*\) frames.*/\1/p' $(ALBUM_TEST_LOG)); \
	  tbound=$$(sed -n 's/.*take_latency max=[0-9][0-9]* frames (bound \([0-9][0-9]*\) = this run.s worst main-loop pass by latch).*/\1/p' $(ALBUM_TEST_LOG)); \
	  [ -n "$$take" ] && [ -n "$$tbound" ] \
	    || { echo "album-test: the take_latency line is missing a number (max='$$take', bound='$$tbound') — the ISR->take leg is not measured"; exit 1; }; \
	  [ "$$take" -le "$$tbound" ] \
	    || { echo "album-test: take_latency max=$$take frames is past its bound of $$tbound (the run's own worst main-loop pass by latch) — a press waited more than one pass"; exit 1; }; \
	  pworst=$$(sed -n 's/.*input: pass worst=\([0-9][0-9]*\)c .*/\1/p' $(ALBUM_TEST_LOG)); \
	  psteady=$$(sed -n 's/.*input: steady pass worst=\([0-9][0-9]*\)c .*/\1/p' $(ALBUM_TEST_LOG)); \
	  pevent=$$(sed -n 's/.*input: event passes=\([0-9][0-9]*\) .*/\1/p' $(ALBUM_TEST_LOG)); \
	  pframe=$$(sed -n 's/.*producer frame worst=\([0-9][0-9]*\)c .*/\1/p' $(ALBUM_TEST_LOG)); \
	  pbound=$$(sed -n 's/.*bound=\([0-9][0-9]*\)c .*/\1/p' $(ALBUM_TEST_LOG)); \
	  pperiod=$$(sed -n 's/^\[album-rom\] input: steady pass .*period \([0-9][0-9]*\)c.*/\1/p' $(ALBUM_TEST_LOG) | head -1); \
	  [ -n "$$pworst" ] && [ -n "$$psteady" ] && [ -n "$$pevent" ] && [ -n "$$pframe" ] && [ -n "$$pbound" ] && [ -n "$$pperiod" ] \
	    || { echo "album-test: the pass-bound lines are missing a number (pass='$$pworst', steady='$$psteady', events='$$pevent', frame='$$pframe', bound='$$pbound', period='$$pperiod') — the emulator-derived ceiling must be replaced by a measured one, not dropped, and the event class must be printed rather than silently excluded"; exit 1; }; \
	  arate=$$(sed -n 's/^\[album-rom\] album: .*, rate \([0-9][0-9]*\) Hz,.*/\1/p' $(ALBUM_TEST_LOG) | head -1); \
	  aticks=$$(sed -n 's/^\[album-rom\] armed: \([0-9][0-9]*\) ticks\/sample x [0-9][0-9]* samples = [0-9][0-9]* cycles\/period.*/\1/p' $(ALBUM_TEST_LOG) | head -1); \
	  achunk=$$(sed -n 's/^\[album-rom\] armed: [0-9][0-9]* ticks\/sample x \([0-9][0-9]*\) samples = [0-9][0-9]* cycles\/period.*/\1/p' $(ALBUM_TEST_LOG) | head -1); \
	  [ -n "$$arate" ] && [ -n "$$aticks" ] && [ -n "$$achunk" ] \
	    || { echo "album-test: the album rate or the armed period is not printed (rate='$$arate', ticks='$$aticks', chunk='$$achunk') — the period cannot be derived from the run"; exit 1; }; \
	  [ $$((aticks * arate)) -eq 16777216 ] && [ "$$pperiod" -eq $$((aticks * achunk)) ] \
	    || { echo "album-test: the period $$pperiod c is not the album's own rate ($$arate Hz → $$aticks ticks/sample at the 2^24 Hz CPU clock) × the chain's $$achunk-sample chunk — the bound is priced at a period this album does not play"; exit 1; }; \
	  [ "$$pperiod" -eq $$((pbound - pframe - 280896)) ] \
	    || { echo "album-test: the steady pass bound $$pbound c is not this run's own producer frame $$pframe c + its printed period ($$pperiod c) + the margin (280896, one video frame) — a bound with an emulator constant in it is exactly what R13 removed"; exit 1; }; \
	  [ "$$psteady" -le "$$pbound" ] \
	    || { echo "album-test: the worst *steady* pass $$psteady c is past its own measured bound $$pbound c"; exit 1; }; \
	  [ "$$pworst" -ge "$$psteady" ] \
	    || { echo "album-test: the all-passes worst $$pworst c is below the steady worst $$psteady c — the split is not measuring what it says (every steady pass is a pass)"; exit 1; }; \
	  ppush=$$(sed -n 's/^\[album-rom\] paint: passes=[0-9][0-9]* pushes=\([0-9][0-9]*\) .*/\1/p' $(ALBUM_TEST_LOG)); \
	  pframes=$$(sed -n 's/^\[album-rom\] paint: .* video_frames=\([0-9][0-9]*\) .*/\1/p' $(ALBUM_TEST_LOG)); \
	  pmixed=$$(sed -n 's/^\[album-rom\] paint: .* mixed_over=\([0-9][0-9]*\) .*/\1/p' $(ALBUM_TEST_LOG)); \
	  pwait=$$(sed -n 's/^\[album-rom\] paint: .* wait_max=\([0-9][0-9]*\) .*/\1/p' $(ALBUM_TEST_LOG)); \
	  pbundle=$$(sed -n 's/^\[album-rom\] paint: .* budget=\([0-9][0-9]*\) .*/\1/p' $(ALBUM_TEST_LOG)); \
	  [ -n "$$ppush" ] && [ "$$ppush" -ge 1 ] && [ -n "$$pframes" ] && [ "$$pframes" -ge 1 ] \
	    || { echo "album-test: ACT-4's idle duty cycle is not printed (pushes='$$ppush', video_frames='$$pframes')"; exit 1; }; \
	  [ -n "$$pmixed" ] && [ "$$pmixed" -eq 0 ] \
	    || { echo "album-test: ACT-1 failed — a pass carried a producer frame and more than the cell budget (mixed_over='$$pmixed')"; exit 1; }; \
	  [ -n "$$pwait" ] && [ "$$pwait" -le 20 ] \
	    || { echo "album-test: ACT-2 failed — a pending paint waited '$$pwait' video frames, past the 20-frame deadline"; exit 1; }; \
	  [ -n "$$pbundle" ] && [ "$$pbundle" -eq 570 ] \
	    || { echo "album-test: the printed paint budget is '$$pbundle', not 570 (surface::PAINT_CELLS_PER_PASS) — the line is not the budget this gate names"; exit 1; }; \
	  pp=$$(( (pworst + pperiod - 1) / pperiod )); [ "$$pp" -ge 1 ] || pp=1; \
	  sbound=$$(sed -n 's/^\[album-rom\] skip: skips=[0-9][0-9]* .*take→hand-off<=\([0-9][0-9]*\) periods.*/\1/p' $(ALBUM_TEST_LOG)); \
	  [ -n "$$sbound" ] && [ "$$sbound" -eq $$((pp + 1)) ] \
	    || { echo "album-test: the skip bound $$sbound periods is not this run's measured pass ($$pp periods) + 1 — a fixed bound is the emulator gate this round removed"; exit 1; }; \
	  bnd=$$(sed -n 's/.*action@next-period max=\([0-9][0-9]*\) frames.*/\1/p' $(ALBUM_TEST_LOG)); \
	  [ -n "$$bnd" ] && [ "$$bnd" -le 3 ] \
	    || { echo "album-test: action@next-period max='$$bnd' frames, must be <= 3 (one period is 2.04 video frames)"; exit 1; }; \
	  bad=$$(grep '^\[album-rom\] skip: →track' $(ALBUM_TEST_LOG) | grep -Evc 'take→hand-off=[0-9][0-9]* periods \(bound [0-9][0-9]*\)' || true); \
	  [ "$$bad" -eq 0 ] \
	    || { echo "album-test: $$bad skip row(s) whose row does not carry both its take->hand-off and the run's own bound"; exit 1; }; \
	  isr=$$(sed -n 's/.*vblank ISR worst=\([0-9][0-9]*\) samples.*/\1/p' $(ALBUM_TEST_LOG)); \
	  [ -n "$$isr" ] && [ "$$isr" -lt 16 ] \
	    || { echo "album-test: the ISR line's worst='$$isr' samples, must be < 16 (the 16-sample re-arm grace) — a handler that long delays the feeder past the DMA's reload"; exit 1; }; \
	  grep -q '^\[album-rom\] input: vblank ISR worst=[0-9][0-9]* samples = [0-9][0-9]*c over [0-9][0-9]* frames (grace limit 16 samples) \[PASS\]' $(ALBUM_TEST_LOG) \
	    || { echo "album-test: the ISR bracket line is missing or not [PASS] against its 16-sample grace"; exit 1; }; \
	  visited=$$(sed -n 's/^\[album-rom\] feed: visit=[0-9][0-9]* track=\([0-9][0-9]*\) .*/\1/p' $(ALBUM_TEST_LOG) | sort -n -u | tr '\n' ' '); \
	  proved=$$(sed -n 's/^\[album-rom\] proof track \([0-9][0-9]*\): .*/\1/p' $(ALBUM_TEST_LOG) | sort -n -u | tr '\n' ' '); \
	  [ -n "$$visited" ] && [ "$$visited" = "$$proved" ] \
	    || { echo "album-test: the proof's track set '$$proved' != the visited set '$$visited' — a visited track has no proof row (MATCH, an aliased blob, or the named SKIPPED) or a never-visited track has one"; exit 1; }; \
	  vrows=$$(grep -c '^\[album-rom\] feed: visit=' $(ALBUM_TEST_LOG) || true); \
	  [ "$$vrows" -eq "$$vprint" ] \
	    || { echo "album-test: $$vrows feed visit row(s) for printed=$$vprint (visits=$$visits occurred) — a printed visit is missing from the ledger the proof's track set is compared with"; exit 1; }; \
	  advances=$$(sed -n 's/.*advance: advances=\([0-9][0-9]*\) .*/\1/p' $(ALBUM_TEST_LOG)); \
	  [ -n "$$advances" ] && [ "$$advances" -ge 1 ] \
	    || { echo "album-test: advance: advances=$$advances, needs >= 1 — the album never crossed a track boundary"; exit 1; }; \
	  aprint=$$(sed -n 's/^\[album-rom\] advances: occurred=[0-9][0-9]* printed=\([0-9][0-9]*\) .*/\1/p' $(ALBUM_TEST_LOG)); \
	  arows=$$(grep -c '^\[album-rom\] advance: →track' $(ALBUM_TEST_LOG) || true); \
	  [ -n "$$aprint" ] && [ "$$arows" -eq "$$aprint" ] \
	    || { echo "album-test: $$arows advance rows for printed=$$aprint (advances=$$advances occurred) — a printed boundary has no row"; exit 1; }; \
	  bad=$$(grep '^\[album-rom\] advance: →track' $(ALBUM_TEST_LOG) | grep -Evc 'content_at=5 periods old=0 .*underflow_delta=0 .*dropped=0 ' || true); \
	  [ "$$bad" -eq 0 ] \
	    || { echo "album-test: $$bad advance row(s) with content_at != 5 (= SKIP_PRIME_CHUNKS + 1), stale audio (old != 0), an underflow delta, or a truncate (dropped != 0 — a drained ring has nothing to drop)"; exit 1; }; \
	  bad=$$(grep '^\[album-rom\] advance: →track' $(ALBUM_TEST_LOG) | grep -vc '\[PASS\]' || true); \
	  [ "$$bad" -eq 0 ] \
	    || { echo "album-test: $$bad advance row(s) are not [PASS]"; exit 1; }; \
	  grep -q 'pcm_fnv=.*\[MATCH\]' $(ALBUM_TEST_LOG) && grep -q 'fifo L=.*\[MATCH\]' $(ALBUM_TEST_LOG) \
	    && grep -q 'audit: assets=[0-9]*c \[MATCH\]' $(ALBUM_TEST_LOG) \
	    || { echo "album-test: a content proof is not MATCH (pcm, fifo or the asset fold)"; exit 1; }; \
	  bad=$$(grep '^\[album-rom\] proof' $(ALBUM_TEST_LOG) | grep -v '\[MATCH\]\|same packed blob\|redecode=\|^\[album-rom\] proof: tracks folded=' | grep -vc 'SKIPPED — [0-9][0-9]* frames is past the audited fold' || true); \
	  [ "$$bad" -eq 0 ] \
	    || { echo "album-test: $$bad proof line(s) are neither MATCH, an aliased blob, nor the named track-2 fold cap"; exit 1; }; \
	  skipped=$$(grep -c 'SKIPPED' $(ALBUM_TEST_LOG) || true); \
	  [ "$$skipped" -eq $(ALBUM_BACKEND_SKIPPED_FOLDS) ] \
	    || { echo "album-test: the log holds $$skipped SKIPPED line(s), expected exactly $(ALBUM_BACKEND_SKIPPED_FOLDS) (the master's fold cap) — a leg was skipped, not passed"; exit 1; }; \
	  for t in $(if $(filter uli2,$(BACKEND)),2 0,2); do \
	    line=$$(grep "^\[album-rom\] proof track $$t: SKIPPED — [0-9][0-9]* frames is past the audited fold's cap" $(ALBUM_TEST_LOG) | head -1); \
	    [ -n "$$line" ] \
	      || { echo "album-test: a permitted SKIPPED is not the master's fold-cap leg (track $$t) — a new leg is passing unnoticed"; exit 1; }; \
	    sframes=$$(echo "$$line" | sed -n 's/.*SKIPPED — \([0-9][0-9]*\) frames is past.*/\1/p'); \
	    scap=$$(echo "$$line" | sed -n 's/.*time budget (\([0-9][0-9]*\) per track.*/\1/p'); \
	    [ -n "$$sframes" ] && [ -n "$$scap" ] && [ "$$sframes" -gt "$$scap" ] \
	      || { echo "album-test: track $$t's SKIPPED line does not show its frames ('$$sframes') past its own printed cap ('$$scap') — a skip must be justified by the run's numbers, not by a constant in this gate"; exit 1; }; \
	  done; \
	  n=$$(grep -c '^\[album-rom\]' $(ALBUM_TEST_LOG) || true); \
	  [ "$$n" -ge 60 ] \
	    || { echo "album-test: the log holds $$n '[album-rom]' lines, needs >= 60 — an empty or truncated log is not a pass"; exit 1; }; \
	  $(call album_obj_check,$(ALBUM_TEST_LOG),album-test)
	@grep -E '^\[album-rom\] (traversal|visits: |skip: skips|skips: |pause: pairs|pause [0-9]|advance: |advances: |input: edges|input: pass|input: take_latency|latency: |input: vblank ISR)' $(ALBUM_TEST_LOG)
	@echo "album-test passed: the album played through to its end with every gated term true — underflows=0,"
	@echo "  coalesced=0, late=0, every skip's cover 5 periods with old=0 (the weaker witness: at zero gain"
	@echo "  a stale chunk would also read 0) and the performed truncate as its own witness (dropped=0 is legal only"
	@echo "  with the ring-empty annotation), every track-end advance at SKIP_PRIME_CHUNKS+1 with old=0, dropped=0 and"
	@echo "  underflow_delta=0, every content proof MATCH (the only"
	@echo "  SKIPPED leg is the track-2 fold cap, named in the gate), and the proof's track set equal to the visited set."
	@echo "  Every pause ROW is read, not only its summary: gain=0 at the freeze, dropped=0 across the pause, and the"
	@echo "  action->freeze leg inside pause_to_freeze_bound — the deferral's own periods, one period of boundary"
	@echo "  alignment, and one main-loop pass, because a pause is frozen by the loop rather than by the period ISR."
	@echo "  PR-3c's half of the row is read as well: primable=yes|no on every row, refills= in the summary, and the"
	@echo "  two cross-checked against each other — a branch this ledger never prints is not a branch that never"
	@echo "  happened. Each row's resume→arm is held against resume_to_audio_bound (the prefill's own decode at this"
	@echo "  run's measured pass price), and a direct arm — primable=yes — is required to take zero frames for it. On"
	@echo "  the legs recorded so far no resume has needed the refill, and refills=0 is how the gate says that out loud."
	@echo "  The first two were arms of a clock-delta tautology: they showed the chain had stopped, not that no sample"
	@echo "  was lost at the wire, and the leg they left with no bound at all is bounded by this run's own measurement."
	@echo "  Every latency leg is read and inside its bound: press->detect <= 1 frame, detect->take <= the run's own"
	@echo "  worst main-loop pass (by latch), action@next-period <= 3 frames, the pass bound = this run's measured"
	@echo "  producer frame + one period + one vblank, a skip's take->hand-off <= this run's measured pass + 1 period,"
	@echo "  a pause's action->freeze <= that bound + FADE_PERIODS, and the ISR bracket < 16 samples of the audio"
	@echo "  clock. Printed-row counts are checked against the census"
	@echo "  lines' printed=, not against occurred= — the log's depth is not a verdict (R13). The advance rows"
	@echo "  above carry the derived track-boundary gap (4 of its periods are the SKIP_PRIME_CHUNKS constant; the rest is"
	@echo "  counted). BOOT is on the path here: the prompt was the zero state (IDLE, no period served, no focus), the"
	@echo "  script's one non-Start press at the prompt was refused and counted (refused=1) with the panes unmoved"
	@echo "  (changes=0), the stage ledger put the prompt after the gate and before the prefill (placement C), and the"
	@echo "  player's own boot work — total minus the listener's wait — is inside AP-1's 1.5 s ceiling, the comparison"
	@echo "  this row has printed a number for and never made. Verdict: $(ALBUM_TEST_LOG)"

# ===========================================================================
# Aggregates
# ===========================================================================

# The ROM's own #[test_case] suite. KNOWN STATE, not this run's bug: the root
# crate currently COLLECTS ZERO CASES and exits 0, so a green `test-rom` is
# evidence that build → link → boot works, nothing more. (The repo's first ROM
# suite with assertions in it is `make overlay-kernel-test`.)
test-rom: toolchain-check
	CARGO_TARGET_$(TARGET_ENV)_RUNNER=$(GBA_TEST_RUNNER) \
	  $(CARGO) test --target $(TARGET_SPEC)

test: test-rom flac-test uli-test uli-overlay-test
	@echo "test passed: ROM suite + flac-lite isolation gates + uli-lite host corpus + uli-lite-gba twin"

# Everything a FLAC-track change owes. `flac-gates` is the core, `overlay-gates`
# is the kernel, `product-play-test` is the geometry the playback claim stands on,
# `playback-test` is the lifted ring/conversion suite (§2.2), and `spike-test` is
# the instrument.
flac-check: flac-gates overlay-gates product-play-test playback-test spike-test
	@echo "flac-check passed: core configurations, overlay/kernel witnesses, product geometry, playback data path, instrument"

# ===========================================================================
# Environment aliases
# ===========================================================================
#
# `native-<target>` says "build <target> on this host" out loud; `podman-<target>`
# re-invokes the same bare target inside the image, which carries the whole
# toolchain (nightly + rust-src + rustfmt + agb-gbafix + mgba-test-runner) so the
# host needs nothing. Both produce the same artifact; nothing here branches on
# which environment it is in.
# The two containerized suites that need the emulator get the `tester` stage.
podman-test podman-test-rom: PODMAN_STAGE := tester

native-%: %
	@echo "native-$*: done"

podman-%:
	$(CONTAINER) build --target $(PODMAN_STAGE) -t $(IMAGE)-$(PODMAN_STAGE) .
	$(CONTAINER) run --rm $(CACHE_MOUNTS) -v "$(PWD):/app:Z" -w /app $(IMAGE)-$(PODMAN_STAGE) make $*
	@echo "podman-$*: done in $(CONTAINER) ($(PODMAN_STAGE) stage)"

# ===========================================================================
# Housekeeping
# ===========================================================================

# Clean, in two depths, because the two things a build leaves behind have
# completely different prices:
#
#   * build OUTPUTS — ROMs, saves, generated assets, run logs, `__pycache__`. Cheap
#     to reproduce, and the thing you actually mean by "tidy the tree".
#   * compiler CACHES — the fifteen workspaces' `target/` dirs, ~4.5 GB here. Not
#     free to lose: the Tier-3 target has no prebuilt `core`, so every one of them
#     re-runs `-Zbuild-std`. Measured on this host for the full verified set
#     (`check` + seven ROMs + `flac-check`): 135 s cold against 22 s warm.
#
# So `clean` takes the outputs and keeps the caches, and `clean-deep` (or
# `make clean DEEP=1`) takes both. Splitting them is also what makes the two
# hand-written lists this target used to be unnecessary:
#
#  1. **Workspaces are discovered, not listed.** The old `clean` named six crate
#     directories while the tree held fifteen workspaces, so nine `target/` dirs
#     survived a "clean" (~2 GB of the 4.5). That is the failure `.gitignore`
#     argues about for ROM names — "a rule that has to be extended for each new
#     build is a rule that will be missed" — so the list comes from the manifests
#     on disk. `cargo clean` in a workspace *member* resolves to its root's target
#     dir, so a member in this list is a harmless no-op, not a second clean.
#  2. **ROMs and saves go by pattern.** Name lists are exactly what left the
#     retired instruments' images (`flac-spike-6a7.gba`, `flac-rate-*.gba`,
#     `arm-kernels.gba`, `e5-fetch.gba`, …) in the repository root after a "clean".
#     No `.gba`/`.sav` is tracked (`.gitignore` says why), so removing them all
#     cannot destroy source.
#
# Nothing here touches tracked generator output — `examples/flac_spike/assets/*.bin`
# and `src/assets.rs`, the committed `GAFP` blob, the test fixtures — which the
# build reads as input and regenerates only through their own generators. The Album
# Player's assets are the other class, not this one: they belong to whichever album
# was built, so they are generated from a tracked fixture config and gitignored
# (ALBUM-PLAYER.md §2.3) — `albm1.bin`, `assets/*.gfp` and `src/assets.rs` are
# removed below, and `album.toml` stays because it is tracked source.
clean: clean-outputs
	@if [ -n "$(DEEP)" ]; then \
	  echo "clean: DEEP is set — dropping every workspace's target/ as well"; \
	  $(MAKE) -s clean-caches; \
	else \
	  echo "clean: build outputs removed, compile caches KEPT (~4.5 GB here)."; \
	  echo "       full rebuild cost if you do want them gone: 'make clean-deep'"; \
	fi

# The outputs: every ROM and emulator save, the generated master asset + its pin
# (regenerate with `make master-pack INPUT=…`), the archived 10,512 Hz rate flow's
# staged clips and modules, the ULI2 harness's per-run log (`make uli-bench` rewrites
# it; the numbers that matter live in ULI2.md), and python's bytecode caches.
clean-outputs: album-clean
	rm -f *.gba *.sav
	@rm -f $(MASTER_ASSET) $(MASTER_PIN)
	@rm -f $(SPIKE_CRATE_DIR)/src/rate_assets.rs $(SPIKE_CRATE_DIR)/src/rate_pcm.rs
	@rm -f $(SPIKE_CRATE_DIR)/assets/rate_*.bin
	@rm -f uli-bench*.log uli-attrib*.log
	@rm -f album-probe*.log album-art-test.log album-viz-test.log album-viz-rom-test.log
	@rm -f $(ALBUM_GATE_LOG) $(ALBUM_SEAM_GATE_LOG) $(ALBUM_LAYOUT_GATE_LOG) $(ALBUM_GLYPHS_GATE_LOG) $(ALBUM_ULI2_GATE_LOG) $(ALBUM_REFUSAL_GATE_LOG) $(ALBUM_ROM_RUN_LOG) $(ALBUM_TEST_LOG) $(ALBUM_CARD_LOG) $(ALBUM_ART_LOG) $(ALBUM_SHORT_LOG)
	@rm -f $(ALBUM_PREVIEW)-*.png $(ALBUM_PREVIEW)-*.png.txt
	@find . -name __pycache__ -type d -not -path './.git/*' -prune -exec rm -rf {} + 2>/dev/null || true

# What an album bake and build leave behind, and nothing else (RB-1.2, ALBUM-PLAYER.md §9.2): the
# bake's generated assets and modules, the album generator's derived config, and the album ROMs.
# `make clean` runs it; `album-generator/generate.sh --clean` will call it so the list of generated
# paths lives in one place. It keeps the ULI2 encode cache, which is keyed by content and shared
# with the test albums (`make clean-deep` drops it), and it never touches `album-generator/build/`.
# After it, the crate does not compile until the next bake, exactly as after `make clean`.
album-clean:
	@rm -f $(ALBUM_BLOB) $(ALBUM_ULI2_BLOB) $(ALBUM_ASSETS_DIR)/art1.bin $(ALBUM_ASSETS_DIR)/alvz1.bin $(ALBUM_ASSETS_DIR)/*.gfp
	@rm -f $(ALBUM_ASSETS_RS) $(ALBUM_LAYOUT_RS) $(ALBUM_LAYOUT_REPORT) $(ALBUM_GLYPHS_RS)
	@rm -f $(ALBUM_CRATE_DIR)/album-generated.toml $(ALBUM_CRATE_DIR)/album-end.toml
	@rm -f album-*.gba
	@echo "album-clean: the album bake's generated files, the derived config and the album ROMs are removed"

# The caches: the fifteen workspaces' `target/` dirs, discovered from the tree.
clean-caches:
	@for d in $(WORKSPACE_DIRS); do (cd $$d && $(CARGO) clean) || exit 1; done

clean-deep: clean-outputs clean-caches
	@echo "clean-deep: outputs AND every workspace's target/ are gone; the next build"
	@echo "            pays the -Zbuild-std core/alloc compile again (135 s / 4.5 GB here)."

# Drop the container build-cache volumes. Safe: they are pure build caches, so
# the next container run rebuilds slowly once and repopulates them. Does NOT
# touch ./target.
clean-cache:
	-$(CONTAINER) volume rm $(CARGO_CACHE) $(FLAC_CACHE) $(FLACROM_CACHE) $(SPIKE_CACHE) $(OPUS_CACHE) $(OVERLAY_CACHE) $(OVERLAY_ROM_CACHE) 2>/dev/null || true
	@echo "container build-cache volumes removed."

# **CI's fast set** (`.github/workflows/ci-fast.yml`): the format gate plus the portable
# cores' host tests — uli-lite, uli-enc, flac-lite — and nothing else. Deliberately excludes
# every album/ROM gate: those bake (minutes, uncached), link for thumbv4t (build-std), or run
# mGBA, and not every change in this repo touches the album project. What runs on push is the
# set that finishes in minutes on a cold runner (measured 2026-12-27: fmt 2 s; the three host
# suites ~2 min warm here, a few minutes cold on CI — dominated by uli-enc's compile).
# Suite counts are pinned as floors in the uli-test idiom: a test binary that fails to *build*
# can read as green through a pipe, so "something ran" is asserted, not inferred from silence.
# Floors measured 2026-12-27: uli-lite 4, uli-enc 18, flac-lite 9.
# CI_FAST_SKIP=<name> omits a crate from the loop (the per-push workflow
# sets CI_FAST_SKIP=uli-enc: its compile alone measured 86–135 s across
# three cold runner runs and busts the 1–2 min CI bar by itself; the suite
# runs in the nightly leg instead). Unset = run all three.
ci-fast: check
	@mkdir -p $(GATE_NEUTRAL_CWD)
	@for spec in "uli-lite:$(ULI_CRATE_MANIFEST):4" "uli-enc:$(ULI_ENC_MANIFEST):18" "flac-lite:$(FLAC_CRATE_DIR_MANIFEST):9"; do \
	  name=$${spec%%:*}; rest=$${spec#*:}; manifest=$${rest%:*}; floor=$${rest##*:}; \
	  if [ "$$CI_FAST_SKIP" = "$$name" ]; then echo "  $$name: skipped (CI_FAST_SKIP)"; continue; fi; \
	  out=$$(cd $(GATE_NEUTRAL_CWD) && \
	    $(CARGO) test --manifest-path $$manifest --target $(HOST_TRIPLE) 2>&1); \
	  status=$$?; \
	  printf '%s\n' "$$out" | grep -E 'test result|^error' | sed 's/^/  /' | head -6; \
	  [ $$status -eq 0 ] || { echo "ci-fast: $$name's test run failed (exit $$status)"; exit 1; }; \
	  suites=$$(printf '%s\n' "$$out" | grep -c 'test result: ok'); \
	  failed=$$(printf '%s\n' "$$out" | grep -c 'test result: FAILED'); \
	  [ "$$failed" = 0 ] || { echo "ci-fast: $$name: $$failed suite(s) FAILED"; exit 1; }; \
	  [ "$$suites" -ge "$$floor" ] || { echo "ci-fast: $$name reported $$suites suite(s), floor $$floor — a build that collects nothing must not read as green"; exit 1; }; \
	  echo "  $$name: $$suites suite(s) ok (floor $$floor)"; \
	done
	@echo "ci-fast passed: all workspaces rustfmt-clean; the selected host suites all reported (see the per-crate lines above for any CI_FAST_SKIP)."
	@echo "  The album/ROM gates are NOT in this set by design — run them locally (or add a slow workflow) when a change touches them."

check:
	@for d in $(WORKSPACES); do (cd $$d && $(CARGO) fmt --check) || exit 1; done
	CARGO='$(CARGO)' sh scripts/fmt_with_generated_stub.sh $(FLAC_CRATE_DIR) --check
	CARGO='$(CARGO)' GENERATED='$(abspath $(ALBUM_ASSETS_RS)):$(abspath $(ALBUM_LAYOUT_RS)):$(abspath $(ALBUM_GLYPHS_RS))' sh scripts/fmt_with_generated_stub.sh $(ALBUM_CRATE_DIR) --check
	CARGO='$(CARGO)' GENERATED='$(abspath $(TTS_CORPUS_RS)):$(abspath $(TTS_SWEEP_RS))' sh scripts/fmt_with_generated_stub.sh $(TTS_BENCH_DIR) --check
	@echo "check: all workspaces rustfmt-clean"

# The target spec is an *instrument*, so it gets a witness like the toolchain pin
# does. `targets/$(TARGET).json` must stay a byte-for-byte copy of the pinned
# toolchain's own `--print target-spec-json` output for `thumbv4t-none-eabi`
# except for the fields listed here; anything else drifting means a toolchain
# move changed the ABI, the data layout or the linker flavour underneath us and
# the spec is now lying about the target it claims to be.
#
# This does NOT run as a build pre-step: it costs a rustc invocation, and a
# stale-but-consistent spec still builds a consistent (if unintended) target.
# Run it when the pin moves — `make check` covers formatting, this covers the
# target. See `targets/README.md`.
SPEC_ALLOWED_DIFFS := frame-pointer
TARGET_SPEC_CHECK := scripts/check_target_spec.py
target-spec-check: toolchain-check
	@mkdir -p $(GATE_NEUTRAL_CWD)
	@$(RUSTC) --print target-spec-json -Z unstable-options --target thumbv4t-none-eabi \
	  > $(GATE_NEUTRAL_CWD)/builtin-$(TARGET).json 2>/dev/null \
	  || { echo "target-spec-check: the pinned rustc cannot dump the built-in spec"; exit 1; }
	python3 $(TARGET_SPEC_CHECK) $(GATE_NEUTRAL_CWD)/builtin-$(TARGET).json \
	  targets/$(TARGET).json --allow-diff $(SPEC_ALLOWED_DIFFS)
	@echo "target-spec-check passed: targets/$(TARGET).json differs from the pinned built-in spec only in [$(SPEC_ALLOWED_DIFFS)]"

# Fail early and legibly when the pinned toolchain is not reachable, instead of
# half-running a gate (e.g. `--target ''` when the host triple cannot be probed).
# The second half is the one this file cannot answer for itself: is the instance
# this build runs ALSO the one rustup hands to a bare cargo, an editor or
# rust-analyzer in this tree? Two instruments in one tree is the exact failure the
# pin exists to prevent, so it is checked by asking rustup, not by pattern-guessing
# at the pin file's format.
toolchain-check:
	@$(RUSTC) -V >/dev/null 2>&1 || { \
	  echo "error: cannot run '$(RUSTC)'. This build needs rustup + the '$(TOOLCHAIN)' toolchain:"; \
	  echo "  rustup toolchain install $(TOOLCHAIN)"; \
	  echo "  rustup component add rust-src rustfmt --toolchain $(TOOLCHAIN)"; \
	  echo "(no rustup at all? override: make $(MAKECMDGOALS) CARGO=cargo RUSTC=rustc)"; \
	  exit 1; }
	@test -n "$(HOST_TRIPLE)" || { \
	  echo "error: could not read the host triple from '$(RUSTC) -vV'"; exit 1; }
ifeq ($(HAS_RUSTUP),1)
ifneq ($(wildcard $(RUST_TOOLCHAIN_FILE)),)
ifeq ($(TOOLCHAIN),$(PINNED_TOOLCHAIN))
	@bld=$$($(RUSTC) -V 2>/dev/null); \
	actfull=$$($(RUSTUP) show active-toolchain 2>/dev/null | head -1); \
	act=$${actfull%% *}; got=$$($(RUSTUP) run "$$act" rustc -V 2>/dev/null); \
	if [ -n "$$act" ] && [ -n "$$got" ] && [ "$$bld" != "$$got" ]; then \
	  echo "error: this build runs '$$bld' (from $(TOOLCHAIN), read out of $(RUST_TOOLCHAIN_FILE)),"; \
	  echo "  but rustup resolves this tree to '$$act', which runs '$$got'."; \
	  echo "  rustup is not taking a channel from the pin file — a commented-out or mis-sectioned channel line makes it fall back to the ambient default silently; a RUSTUP_TOOLCHAIN environment override does the same."; \
	  echo "  fix the tree, not the build: the instance cargo and your editor see must be the string that builds the ROM."; \
	  exit 1; \
	fi
else
	@echo "notice: TOOLCHAIN=$(TOOLCHAIN) overrides the pinned instance ($(PINNED_TOOLCHAIN)); this build is not the instrument $(notdir $(RUST_TOOLCHAIN_FILE)) declares, so the rustup cross-check is skipped. Say so in the record."
endif
endif
endif

help:
	@echo "gba-sound-player — build targets"
	@echo ""
	@echo "  Album player — the product. One rule per artifact; BACKEND=uli2 (default) or BACKEND=flac"
	@echo "  (the A/B arm of the same album.toml) selects the codec, its bake and its clock together:"
	@echo "    album-bake           album.toml -> assets/ + src/assets.rs, layout.rs, glyphs.rs for BACKEND"
	@echo "    album-rom            -> $(ALBUM_ROM) (FLAC: album-player-flac.gba): bake, the audited build"
	@echo "                         and the memory gate"
	@echo "    album-rom-test       album-rom, then a headless boot to its prompt in the zero state"
	@echo "    album-player-rom     -> $(ALBUM_FAST_ROM): the same image without deep-audit, to sit in front of"
	@echo "    album-test           AP-1's playthrough gate: the replay script to the album's end, every term"
	@echo "                         read from $(ALBUM_TEST_LOG); exit 124 from the runner is the pass path"
	@echo "  Album generator (an album you bring; album-generator/ALBUM-BAKE.md):"
	@echo "    album-generate       album-generator/assets/ -> album-generator/build/<slug>.gba"
	@echo "    album-generate-interactive  scan an album folder in album-generator/albums/, review it, bake (ALBUM_NAME=<folder>)"
	@echo "    album-generate-help  where album folders go and how to use the generator"
	@echo "                         [BACKEND=flac] [AUDITED=1] [VARIANT=<id>] [ALBUM_GENERATE_ASSETS=<dir>]"
	@echo "    album-generate-clean the run's intermediates (CLEAN_ALL=1 also removes build/)"
	@echo "    album-generate-check the generator's self-test + end-to-end witness (a few minutes)"
	@echo "  Album player — gates: album-card-test, album-viz-test, album-paint-test, album-list-test (ROM, on BACKEND);"
	@echo "    album-pack-check, album-seam-test, album-layout-test (host, the FLAC chain's suites),"
	@echo "    album-geometry-test, album-glyphs-test, album-art-check, album-viz-check, album-sprites-check,"
	@echo "    album-refusal-test, album-preview-check (host). Details further down."
	@echo "  Album player — instruments: album-diff-rom, album-preview, album-snapshots, album-probe*;"
	@echo "    the ULI2 codec fixture: album-uli2-bake, album-uli2-pack-check, album-uli2-seam-test,"
	@echo "    album-uli2-test (its producer-frame run is the row of record for FrameCostModel::ULI2)."
	@echo "  Renamed, still working: album-flac-bake -> album-bake BACKEND=flac;"
	@echo "    album-uli2-rom-test -> album-rom-test BACKEND=uli2."
	@echo ""
	@echo "  Baseline ROM:          native-rom | podman-rom   -> $(ROM)"
	@echo ""
	@echo "  FLAC happy path (16,384 Hz, FIXED/16-bit/2048-sample frames):"
	@echo "    make master-pack     INPUT=track.wav     -> $(MASTER_ASSET) + generated pin"
	@echo "    make master-play-rom INPUT=track.wav     -> $(MASTER_PLAY_ROM) (playable)"
	@echo "    make native-product-play-rom               -> $(PRODUCT_PLAY_ROM) (committed asset)"
	@echo "    make native-flac-rom                       -> $(FLAC_ROM) (decode/verify only)"
	@echo "  A playback ROM's run ends in loop {}: with mgba-test-runner, exit 124 IS the pass."
	@echo ""
	@echo "  FLAC gates:"
	@echo "    flac-check           EVERYTHING a FLAC change owes (the five below)"
	@echo "    flac-gates           every crates/flac-lite configuration + gafp-check + gafp-pack-check"
	@echo "    overlay-gates        crates/flac-lite-gba + the ARM kernel's mGBA witness"
	@echo "    product-play-test    the product geometry's host model"
	@echo "    playback-test        the playback data path's host suite (ring, truncate, FNV folds)"
	@echo "    spike-test           the instrument's host witness (bit-exact vs flac -d)"
	@echo "    (individually: flac-test, flac-test-wide/-crc/-scan/-rice, flac-portable-check,"
	@echo "     gafp-check, gafp-pack-check, overlay-check/-test/-check-arm/-test-arm,"
	@echo "     overlay-objdump, overlay-kernel-rom, overlay-kernel-test)"
	@echo ""
	@echo "  Other tracks:"
	@echo "    ULI2 (ULI2.md — the repository's product codec). CI-shaped gates, cheapest first:"
	@echo "      uli-check            rustfmt on the four ULI2 workspaces"
	@echo "      uli-test             the core is bit-exact on the host corpus (U2), and"
	@echo "                           uli-enc's blob round-trips through it"
	@echo "      uli-default-tables   regenerate the reference default-tables golden"
	@echo "      uli-mdct-fixture     regenerate the reference forward-MDCT coefficients"
	@echo "      uli-band-rdo-fixture regenerate the reference band_rdo differential"
	@echo "      uli-rd-ab            S3 gate: ours vs the reference, same PCM and budgets"
	@echo "      uli-accept           S7 matrix: four cells + a --dacw 1 row; MATCH, or DIFF"
	@echo "                           localised to a container region (needs the off-tree oracle)"
	@echo "      uli-dump-plan        S8-2: the reference's own pass-1/pass-2 plan and counts;"
	@echo "                           the dumped shipped plan must equal the plan decoded from its blob"
	@echo "      uli-train-diff       S8-6: the trainer on that pass-1 plan; the table region"
	@echo "                           must equal the reference blob's, dq included"
	@echo "      uli-overlay-test     product path vs the portable reference, both builds, + premise"
	@echo "      uli-fixture          regenerate the committed expected-vector file"
	@echo "      uli-bench            build + run + read PASS: 129-frame cycle/witness image"
	@echo "      uli-kernel-twin      the asm kernels are bit-exact on the ARM7TDMI"
	@echo "      uli-gate-fixture     the gate total on the fixture (~2 s); uli-gate is the album (~2 min)"
	@echo "    uli-playback-test      the ring/feeder host suite of the player chain the album ships"
	@echo "    ULI2 album-scale witnesses (need ffmpeg + the venv python; assets are"
	@echo "      gitignored build output): uli-album-asset, uli-adversarial-asset, uli-cross-asset,"
	@echo "      uli-two-track-asset, uli-playback-track-pin; then uli-album-bench (the tail),"
	@echo "      uli-gate (the gate total: decode + convert + IRQ + DMA)."
	@echo "      ULI_CORPUS_FEATURE= selects the corpus for the bench/gate."
	@echo "    Opus (OPUS.md): native-opus-rom, opus-test"
	@echo "    TTS (AUDIOBOOK-PLAYER.md §0): tts-test, tts-bench-rom, tts-bench (scaffold; no engine yet)"
	@echo "    Album Player gates in detail (ALBUM-PLAYER.md §9.0 A3a, §4.2b; the product targets are at the top):"
	@echo "      album-pack-check (two byte-identical bakes, the four refusals, the ALBM1 host gate),"
	@echo "      album-seam-test (the seam's host gate: derived geometry vs the shipped figures, both"
	@echo "      backend arms, the FLAC arm's fnv_pcm and fnv_fifo_l/fnv_fifo_r pins, and a stub-only"
	@echo "      build with no decoder linked),"
	@echo "      album-geometry-test (Q22: the ULI2 chain at the c32768 profile, both declarations pinned),"
	@echo "      album-art-check (2b PR-(4): the art tool's self-test, two byte-identical runs,"
	@echo "      and the generated ART1 re-read through crates/gba-art — AP-4's host half),"
	@echo "      album-viz-check (ALVZ1: the viz tool's self-test, the gba-viz reader's unit tests, two"
	@echo "      byte-identical bakes, and the generated blob re-read and held to ALBM1 — §8's data half — plus the VIZ reactor, meter and ring legs),"
	@echo "      album-viz-test (AP-6: the card walk plus one R onto the meter scene; the gate script then"
	@echo "      runs with the meter and the reactors live; audio ledger, handler grace, 95 %),"
	@echo "      album-sprites-check (Path A's safety net: every .aseprite an include_aseprite! names,"
	@echo "      unpacked and checked against agb's own refusals — sizes, the 15+transparent bank limit,"
	@echo "      5-bit truncation, partial alpha, tag identity/range — plus the OBJ tile/bank sum),"
	@echo "      album-card-test (2b PR-(3): the gate script plus one Select edge — the title"
	@echo "      card's paint path under live audio, with the run's whole verdict still asserted),"
	@echo "      album-layout-test (2a's layout gate: the generator's own self-test with §9.0's nine"
	@echo "      fireable refusals fired by id and the [meta] pool guard asked at its own error case, the"
	@echo "      generated src/layout.rs byte-identical across two emits, and the Rust half — meta.rs's"
	@echo "      boot backstop, the measured title legs and the elision legs, and the two generated modules naming one variant;"
	@echo "      host-only, and not a prerequisite of album-rom, which gets its layout through album-bake),"
	@echo "      album-glyphs-test (§5.5a's atlas gate: the generator's own self-test, four of §9.0's tool-"
	@echo "      local refusal ids fired by name — a second face in a static atlas, an off-grid raster, a"
	@echo "      contour outside its cell, a bitmap face — the generated src/glyphs.rs byte-identical across two"
	@echo "      emits and matching this tree's tracked face, the module compiling so its const asserts tie"
	@echo "      it to src/layout.rs (one face, one raster, one line box, one outlined count), and the module's"
	@echo "      own floored suite, which is where §5.5's one-line elision is checked against the bake's copy of"
	@echo "      the rule; host-only, and not"
	@echo "      a prerequisite of album-rom, which gets its atlas through album-bake),"
	@echo "    Album Player instruments in detail:"
	@echo "      album-diff-rom -> $(ALBUM_DIFF_FILL_ROM) + $(ALBUM_DIFF_NOFILL_ROM) (the same player with and"
	@echo "      without the explicit page fill; a hardware A/B for a Quick-Boot loader that leaves VRAM"
	@echo "      uninitialised. Flash both; neither is a gate artifact),"
	@echo "      album-preview -> $(ALBUM_PREVIEW)-1x.png + -4x.png (the surface composited on the host: band"
	@echo "      stack, title, clock, bar, the blank region and the five slots' control drawings (the"
	@echo "      start slot showing its play/pause pair), from the same Write"
	@echo "      list the ROM's map gets. An instrument for §5.6's human witness, not a gate),"
	@echo "      and the same again as a 30x20 character grid in the .txt beside each."
	@echo ""
	@echo "  Instruments (measurement and listening images: not the product, not exit gates):"
	@echo "    native-spike-rom -> $(SPIKE_ROM) (the FLAC measurement instrument; spike-test is its witness)"
	@echo "    ULI2 player images: uli-player (headphone), uli-player-speaker (folded), uli-play-rom"
	@echo "      (audio-only listen image), uli-player-cross, uli-player-two-track"
	@echo "    ULI2 attribution (pins fail by design; read the timed window, never the verdict):"
	@echo "      uli-attrib, uli-attrib-subframe, uli-frame-ops"
	@echo "    Album Player, Phase 0 probes (AP-0; nothing here is wired into flac-check or test):"
	@echo "      album-probe-rom (five probe ROMs: AP-0's three + 2b PR-(2)'s render/presentation bins),"
	@echo "      album-probe (run all five headless; PASS and the named legs read from each log),"
	@echo "      album-probe-art (regenerate the tracked ART1 blob + pin), album-probe-test (AP-0's host gate)"
	@echo "  Tests/format:  test (test-rom + flac-test + uli-test), test-rom, check, format"
	@echo "  Housekeeping:  clean (outputs only; caches kept), clean-deep (+ every"
	@echo "                 workspace's target/), clean-cache (container volumes),"
	@echo "                 album-clean (the album bake's generated files and ROMs only),"
	@echo "                 toolchain-check, help"
	@echo ""
	@echo "  Any target above also runs as podman-<target> (in the image; needs a"
	@echo "  container runtime) and native-<target> (this host). Builds run 'format'"
	@echo "  first and never gate on tests; tests never reformat; only 'check' fails"
	@echo "  on formatting."
	@echo ""
	@echo "  Toolchain: $(TOOLCHAIN) via $(RUSTC)"
	@echo "  Container: $(CONTAINER)  image: $(IMAGE)  Host triple: $(HOST_TRIPLE)"

# §9.1's `make album-preview LAYOUT=… TITLE=…`: one variant's surface, composited on the host at 1x
# and 4x, as PNG plus the 30x20 character grid beside each.
#
# **Why it exists now, in this phase** (2a PR-(3)): §5.6 makes the legibility witness a person, and
# the first hardware run of this phase found a bug a picture would have shown in a second — every
# glyph lost its bottom tile row, and the map sent glyph indices to the chrome tileset, so the screen
# held correct positions with garbage glyphs. Neither was visible in a log. This target renders the
# same `Write` list the ROM's map gets, from the same tiles and the same palette table, so a layout
# mistake costs a host run rather than a flashing session.
#
# It is an *instrument*, not a witness: §5.6's rule is judged on a real screen by a colourblind
# reader, and AP-3's host snapshot remains the geometry leg. What it shares with the ROM is the code
# that decides the cells, so a picture that is wrong here is wrong on hardware for the same reason.
#
album-preview: album-bake
	@cd $(GATE_NEUTRAL_CWD) && $(CARGO) run --quiet --release --manifest-path $(ALBUM_MANIFEST) \
	  --target $(HOST_TRIPLE) --bin album-preview -- $(abspath $(ALBUM_PREVIEW))
	@ls -l $(abspath $(ALBUM_PREVIEW))-1x.png $(abspath $(ALBUM_PREVIEW))-4x.png
	@echo "  look: 1x is the screen as a person sees it (240x160); 4x is the same frame for judging"
	@echo "  a glyph. The .txt beside each is the map, one character per cell. Not tracked, not gated."
	@echo "  The tracked set a reviewer can see in the diff is $(SNAPSHOT_DIR) (make album-snapshots)."

# §9.1's tracked previews, and their gate (2026-12-01).
#
# **Why these are inventory rather than build output.** §2.3's rule is that a *per-album* asset is
# generated and never committed — the ROM, the packs, `layout.rs`. A preview is not that: it is the
# instrument's answer for one declared variant, made from tracked inputs only (the spec, the face, the
# chrome art), so a change to it means a change to *declared geometry or drawing* — exactly the class a
# golden image should catch. That is the same reasoning the tracked `gfp` fixtures and the tracked face
# carry, and the reason the 4x files stay out of the tree: they are for a person's eyes, not a diff.
#
# One snapshot per state the instrument can show, at **1x**, beside the character grid the same run
# writes. The PNG is what a reviewer looks at; the grid is what a diff can read (a changed cell is one
# character, not a byte offset in a binary). Both are compared byte-for-byte by
# `make album-preview-check`, which regenerates into a temp directory and also refuses a snapshot set
# that is not the one the states list declares — a picture added without the gate seeing it would be a
# green that names nothing.
SNAPSHOT_DIR := $(ALBUM_CRATE_DIR)/tests/snapshots
# `boot` is the album's own bake (its variant's default skin). `boot-<skin>` is the same frame drawn
# with another declared chrome skin (CHROME-ART-2, ALBUM-PLAYER.md §11 note (5a)): one per skin the
# product variant declares beyond its default.
SNAPSHOT_STATES := boot boot-tile

# One state's render into directory `$(1)`. A `boot-<skin>` state re-emits `layout.rs` for the album's
# variant with that skin, renders, and puts the album's own `layout.rs` back whatever happened, so the
# tree is left as `album-bake` wrote it.
album_snapshot_state = skin=$${state\#boot}; skin=$${skin\#-}; keep=$$(mktemp); \
	  cp $(abspath $(ALBUM_LAYOUT_RS)) $$keep || exit 1; \
	  if [ -n "$$skin" ]; then \
	    variant=$$(python3 scripts/album_bake.py "$(ALBUM)" --print-variant) \
	      && python3 scripts/album_bake.py --emit-layout --variant "$$variant" --chrome "$$skin" >/dev/null \
	      || { rm -f $$keep; exit 1; }; \
	  fi; \
	  ( cd $(GATE_NEUTRAL_CWD) && $(CARGO) run --quiet --release \
	      --manifest-path $(ALBUM_MANIFEST) --target $(HOST_TRIPLE) --bin album-preview -- \
	      $(1)/$$state ); status=$$?; \
	  cmp -s $$keep $(abspath $(ALBUM_LAYOUT_RS)) || cp $$keep $(abspath $(ALBUM_LAYOUT_RS)); rm -f $$keep

album-snapshots: album-bake
	@mkdir -p $(abspath $(SNAPSHOT_DIR))
	@for state in $(SNAPSHOT_STATES); do \
	  $(call album_snapshot_state,$(abspath $(SNAPSHOT_DIR))); [ $$status -eq 0 ] || exit 1; \
	done
	@rm -f $(abspath $(SNAPSHOT_DIR))/*-4x.png $(abspath $(SNAPSHOT_DIR))/*-4x.png.txt
	@ls -l $(abspath $(SNAPSHOT_DIR))

# The screendiff gate: the tracked snapshots must be the ones this tree generates.
album-preview-check: album-bake
	@tmp=$$(mktemp -d); \
	  for state in $(SNAPSHOT_STATES); do \
	    $(call album_snapshot_state,$$tmp); \
	    [ $$status -eq 0 ] || { echo "album-preview-check: the instrument failed on $$state"; rm -rf $$tmp; exit 1; }; \
	  done; \
	  tracked=$$(ls $(abspath $(SNAPSHOT_DIR))/*-1x.png $(abspath $(SNAPSHOT_DIR))/*-1x.png.txt 2>/dev/null | wc -l); \
	  fresh=$$(ls $$tmp/*-1x.png $$tmp/*-1x.png.txt 2>/dev/null | wc -l); \
	  [ "$$tracked" -eq "$$fresh" ] && [ "$$tracked" -gt 0 ] \
	    || { echo "album-preview-check: the tracked set ($$tracked files) is not the generated set ($$fresh) — a snapshot was added or removed without the states list in the Makefile"; rm -rf $$tmp; exit 1; }; \
	  bad=0; \
	  for f in $(abspath $(SNAPSHOT_DIR))/*-1x.png $(abspath $(SNAPSHOT_DIR))/*-1x.png.txt; do \
	    cmp -s "$$f" "$$tmp/$${f##*/}" || { echo "album-preview-check: $${f##*/} differs from what this tree draws"; bad=1; }; \
	  done; \
	  [ $$bad -eq 0 ] \
	    || { echo "album-preview-check: the picture moved. If that is intended, run 'make album-snapshots' and commit"; rm -rf $$tmp; exit 1; }; \
	  cp $(abspath $(SNAPSHOT_DIR))/boot-1x.png $$tmp/mutant.png; \
	  python3 -c 'import sys; p = sys.argv[1]; d = bytearray(open(p, "rb").read()); d[len(d) // 2] ^= 0xFF; open(p, "wb").write(d)' $$tmp/mutant.png; \
	  cmp -s $$tmp/mutant.png "$$tmp/boot-1x.png" \
	    && { echo "album-preview-check: the comparison passed two files that differ by one byte — that leg is not witnessing anything"; rm -rf $$tmp; exit 1; } \
	    || echo "  byte leg: one flipped byte in a snapshot is reported as a difference (negative control)"; \
	  rm -rf $$tmp
	@echo "album-preview-check passed: the tracked 1x previews and their character grids are byte-identical"
	@echo "  to what this tree generates for the declared states, and the comparison is witnessed negatively."
