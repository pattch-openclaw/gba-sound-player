#!/usr/bin/env bash
# album-generator/generate.sh — bake an album you bring into a GBA ROM.
#
# Status: RB-1 complete (ALBUM-PLAYER.md §9.2; interface per the RB-1.1 rulings of 2026-12-07).
# RB-2 (2026-12-10) added album folders (--album), the scan (--scan) and the interactive loop
# (--interactive), all in scripts/album_scan.py; this script stays the one way a ROM is built.
# It derives the config, checks it, bakes and builds the ROM with one make call and copies it to
# build/<slug>.gba. The steps that built it:
#   RB-1.2  the bake changes this script depends on (fixture-only cover rule, --check-only)
#   RB-1.3  derive examples/album_player/album-generated.toml and run album_bake.py --check-only
#   RB-1.4  one make call for the codec, the copy to build/<slug>.gba, --clean / --clean-all
#   RB-1.5  --check-only, --self-test, and make album-generate / -clean / -check
#
# This script is glue: it derives a config and calls the existing make targets. It must never
# pack, encode or emit geometry itself, and it must never state a sample rate, period or frame
# count (SAMPLE-RATE.md §10h); the clock table is copied from the tracked album.toml.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

usage() {
	cat <<EOF
album-generator/generate.sh — turn a folder of music into a Game Boy Advance ROM

usage: album-generator/generate.sh [options]
       album-generator/generate.sh help | -h | --help

WHERE THINGS GO
  album-generator/albums/<Artist - Album (Year)>/   one folder per album: its audio files
                                                    (FLAC, WAV, MP3, …, up to 32) and a cover image
  album-generator/albums/<…>/album.toml             the album, written by the scan; yours to edit
  album-generator/build/<title>.gba                 the ROMs (and <title>-cover-preview.png)

QUICK START
  album-generator/generate.sh -i                 pick a folder, review it, bake it (recommended)
  make album-generate-interactive                the same, through make

  album-generator/generate.sh --album "Artist - Album (2019)" --scan
                                                 write that folder's album.toml and stop
  album-generator/generate.sh --album "Artist - Album (2019)"
                                                 build it, no questions asked

The interactive screen shows each title as the GBA shows it, the cover as drawn, and whether
the album fits the 32 MiB cart. It asks once per album about the visualiser (default: on, no
pulse, the pirate-bg backdrop scrolling). From there: [b]ake, [e]dit album.toml, [v]isualiser,
[r]escan, [k] lower the ULI2 bitrate, [s]plit an album too long for one cart into several,
[c] switch codec, [q]uit.
Details: album-generator/README.md and album-generator/ALBUM-BAKE.md.

album:
  --assets DIR        an album folder anywhere (default: album-generator/assets, the RB-1 place
                      for a hand-written album.toml)
  --album NAME        the folder album-generator/albums/NAME (one folder per album)
  --scan              write <assets>/album.toml from the folder's files and tags, then stop.
                      Each value's source is a comment beside it; edit it, then build
  --rescan            --scan, replacing an existing album.toml (kept as album.toml.bak)
  -i, --interactive   scan if there is no album.toml, show what the GBA will show (titles,
                      cover, whether it fits the cart), and edit, set the ULI2 bitrate,
                      switch codec or bake on request. Without --assets/--album it lists
                      album-generator/albums/ to choose from

build:
  --backend ARM       uli2 (default, the target codec) or flac
  --variant ID        a layout variant the layout spec declares (default: the spec's own)
  --audited           build the audited image (make album-rom) instead of album-player-rom
  --verdict           end on the PASSED/FAILED verdict screen instead of returning to
                      PRESS START when the album ends (--audited implies it)
  --check-only        derive the config and run every pre-encode check, then stop (no bake,
                      no build; under a second)

housekeeping:
  --clean             remove the intermediates a run leaves behind; keep build/
  --clean-all         --clean, and remove build/ too
  --self-test         run the generator's own checks (a few minutes; rebakes the test album)
  help, -h, --help    show this help

environment:
  ALBUM_GENERATE_BUILD_DIR   where ROMs go and what --clean-all removes (default:
                             album-generator/build). The self-test points it at a scratch folder.

Run one album build at a time: the bake writes one set of generated files in the crate.
EOF
}

need_value() {
	[ "$2" -ge 2 ] || { echo "generate.sh: $1 needs a value (see --help)" >&2; exit 2; }
}

assets="$here/assets"
assets_given=0
scan=""   # --scan or --rescan
interactive=0
backend="uli2"
variant=""
audited=0
verdict=0
clean=""   # the flag as given: --clean or --clean-all
self_test=0
check_only=0

while [ $# -gt 0 ]; do
	case "$1" in
	--assets) need_value "$1" $#; assets="$2"; assets_given=1; shift 2 ;;
	--album) need_value "$1" $#; assets="$here/albums/$2"; assets_given=1; shift 2 ;;
	--scan | --rescan) scan="$1"; shift ;;
	-i | --interactive) interactive=1; shift ;;
	--backend) need_value "$1" $#; backend="$2"; shift 2 ;;
	--variant) need_value "$1" $#; variant="$2"; shift 2 ;;
	--audited) audited=1; shift ;;
	--verdict) verdict=1; shift ;;
	--check-only | --dry-run) check_only=1; shift ;;
	--clean | --clean-all) clean="$1"; shift ;;
	--self-test) self_test=1; shift ;;
	-h | --help | help) usage; exit 0 ;;
	*)
		echo "generate.sh: unknown argument '$1' (see --help)" >&2
		exit 2
		;;
	esac
done

repo="$(cd "$here/.." && pwd)"
build="${ALBUM_GENERATE_BUILD_DIR:-$here/build}"

if [ -n "$clean" ]; then
	# The intermediates are one list, `make album-clean`: the bake's generated files, the derived
	# config and the Makefile-named album ROMs. It keeps the ULI2 encode cache, which is keyed by
	# content and shared with the test albums. --clean keeps build/, the run's product.
	make --no-print-directory -C "$repo" album-clean
	if [ "$clean" = "--clean-all" ]; then
		rm -rf "$build"
		echo "generate.sh: removed ${build#"$repo"/}"
	else
		echo "generate.sh: kept ${build#"$repo"/}"
	fi
	exit 0
fi

case "$backend" in
uli2 | flac) ;;
*)
	echo "generate.sh: --backend '$backend' is not a codec this tree builds; use uli2 or flac" >&2
	exit 2
	;;
esac
if [ "$interactive" -eq 0 ] || [ "$assets_given" -eq 1 ]; then
	[ -d "$assets" ] || { echo "generate.sh: $assets is not a directory" >&2; exit 2; }
	assets="$(cd "$assets" && pwd)"
fi
derived="$repo/examples/album_player/album-generated.toml"

# The environment (review item 6): every make target needs the pinned toolchain and the venv
# Python on PATH, so a missing tool is a named failure before any work.
cd "$repo"
if [ -f .agents/env.sh ]; then
	set +u
	# shellcheck source=/dev/null
	. .agents/env.sh >/dev/null
	set -u
fi
if ! make --no-print-directory toolchain-check >/dev/null 2>&1; then
	echo "generate.sh: the toolchain check failed; run 'make toolchain-check' to see what is missing" >&2
	echo "  (AGENTS.md, 'Reproduce the toolchain from scratch', sets it up)" >&2
	exit 2
fi

if [ "$audited" -eq 1 ]; then rom_target="album-rom"; else rom_target="album-player-rom"; fi

# Unbuffered, so a refusal (stderr) lands after the lines that led to it when the output is piped.
export PYTHONUNBUFFERED=1

if [ "$self_test" -eq 1 ]; then
	# The helper's own cases (seconds), then the end-to-end witness (ALBUM-PLAYER.md §9.2, review
	# item 7), which drives this script and the bake. Both are in Python so their assertions are
	# plain; neither touches the real build/ or assets/.
	python3 scripts/album_generate.py --self-test
	python3 scripts/album_scan.py --self-test
	python3 scripts/album_generate.py witness
	exit 0
fi

# RB-2: the folder scan and the interactive loop. Both write only <assets>/album.toml; the
# interactive loop bakes by running this script again without --interactive, so the path below
# stays the one way a ROM is made.
if [ -n "$scan" ]; then
	exec python3 scripts/album_scan.py scan --assets "$assets" $([ "$scan" = "--rescan" ] && echo --rescan)
fi
if [ "$interactive" -eq 1 ]; then
	if [ "$audited" -eq 1 ] || [ "$verdict" -eq 1 ] || [ "$check_only" -eq 1 ]; then
		echo "generate.sh: --interactive builds the player image; drop --audited/--verdict/--check-only" >&2
		exit 2
	fi
	pick=()
	[ "$assets_given" -eq 1 ] && pick=(--assets "$assets")
	exec python3 scripts/album_scan.py interactive ${pick[@]+"${pick[@]}"} \
		--backend "$backend" ${variant:+--variant "$variant"}
fi

# Derive the config (RB-1.3). The helper reads the album file, applies the fallbacks, copies
# [art]/[out]/[layout] from the tracked album.toml and prints every decision it made.
if [ "$audited" -eq 1 ]; then audited_flag="--audited"; else audited_flag=""; fi
SECONDS=0  # bash's own clock, for the total printed at the end
if [ "$check_only" -eq 1 ]; then steps=1; else steps=3; fi
echo "generate.sh: step 1 of $steps: checking the album (seconds; nothing is encoded yet)"
python3 scripts/album_generate.py derive --assets "$assets" --backend "$backend" \
	${variant:+--variant "$variant"} ${audited_flag:+"$audited_flag"} \
	$([ "$verdict" -eq 1 ] && echo --verdict) --out "$derived"

# Every limit the bake can check before encoding, on the derived config, writing nothing.
python3 scripts/album_bake.py "$derived" --backend "$backend" --check-only
if [ "$check_only" -eq 1 ]; then
	echo "generate.sh: --check-only: the album checks out; nothing was baked or built."
	exit 0
fi

# The names: the file make writes (asked of the Makefile, never restated here) and the one in build/.
if [ "$audited" -eq 1 ]; then
	made="$repo/$(make -s --no-print-directory album-print-rom BACKEND="$backend" AUDITED=1)"
	name="$(python3 scripts/album_generate.py rom-name --config "$derived" --audited)"
else
	made="$repo/$(make -s --no-print-directory album-print-rom BACKEND="$backend")"
	name="$(python3 scripts/album_generate.py rom-name --config "$derived")"
fi

# One make call bakes and builds (both targets depend on album-bake). There is one implementation
# of "make a ROM" (ALBUM-PLAYER.md §12.1); this script only chooses which.
echo
echo "generate.sh: step 2 of 3: baking the audio and building the ROM. New audio is encoded first,"
echo "  the long step, with a progress bar; audio encoded before is read from the cache in seconds."
echo "generate.sh: make $rom_target BACKEND=$backend ALBUM=${derived#"$repo"/}"
rm -f "$made"
make --no-print-directory "$rom_target" ALBUM="$derived" BACKEND="$backend"
[ -f "$made" ] || { echo "generate.sh: make $rom_target finished but $made is missing" >&2; exit 1; }

echo "generate.sh: step 3 of 3: copying the ROM to ${build#"$repo"/}/"
mkdir -p "$build"
cp "$made" "$build/$name"

echo
echo "generate.sh: built ${build#"$repo"/}/$name ($(wc -c < "$build/$name") bytes, $backend)"
printf 'generate.sh: done in %d:%02d\n' $((SECONDS / 60)) $((SECONDS % 60))
if [ "$audited" -eq 1 ]; then
	echo "  This is the audited image. It checks the decoded audio against the bake's reference only"
	echo "  while it plays: run it to the end in mGBA and read the log for 'verdict PASSED'. It opens"
	echo "  on the album's second track, as the test runs do. Build without --audited to get the ROM to play."
else
	echo "  This is the player image. It opens on the first track and does not check the decoded audio"
	echo "  on the device (its pcm/fifo/assets checks print SKIPPED, by design); the bake checked every"
	echo "  limit before encoding. --audited builds the image that proves the decode."
	if [ "$verdict" -eq 1 ]; then
		echo "  When the album ends it shows the PASSED/FAILED verdict screen (--verdict)."
	else
		echo "  When the album ends it returns to the PRESS START screen; --verdict ends on PASSED/FAILED instead."
	fi
fi
echo "  Remove the intermediates with: album-generator/generate.sh --clean (keeps build/)"
