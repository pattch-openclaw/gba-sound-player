#!/usr/bin/env bash
# album-generator/generate.sh — bake an album you bring into a GBA ROM.
#
# Status: RB-1 complete (ALBUM-PLAYER.md §9.2; interface per the RB-1.1 rulings of 2026-12-07).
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
usage: album-generator/generate.sh [options]
       album-generator/generate.sh --clean | --clean-all

Bake the album in album-generator/assets/ (album.toml, a cover, 1..32 audio files) into
album-generator/build/<title-slug>.gba. See album-generator/ALBUM-BAKE.md.

The album itself — title, artist, year, cover and the tracks in play order — is described by
<assets>/album.toml ([album] title is required). A full example: album-generator/assets/README.md.

album:
  --assets DIR        where the album's inputs are (default: album-generator/assets)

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
  -h, --help          show this help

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
backend="uli2"
variant=""
audited=0
verdict=0
clean=""   # the flag as given: --clean or --clean-all
self_test=0
check_only=0

while [ $# -gt 0 ]; do
	case "$1" in
	--assets) need_value "$1" $#; assets="$2"; shift 2 ;;
	--backend) need_value "$1" $#; backend="$2"; shift 2 ;;
	--variant) need_value "$1" $#; variant="$2"; shift 2 ;;
	--audited) audited=1; shift ;;
	--verdict) verdict=1; shift ;;
	--check-only | --dry-run) check_only=1; shift ;;
	--clean | --clean-all) clean="$1"; shift ;;
	--self-test) self_test=1; shift ;;
	-h | --help) usage; exit 0 ;;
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
[ -d "$assets" ] || { echo "generate.sh: $assets is not a directory" >&2; exit 2; }
assets="$(cd "$assets" && pwd)"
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
	python3 scripts/album_generate.py witness
	exit 0
fi

# Derive the config (RB-1.3). The helper reads the album file, applies the fallbacks, copies
# [art]/[out]/[layout] from the tracked album.toml and prints every decision it made.
if [ "$audited" -eq 1 ]; then audited_flag="--audited"; else audited_flag=""; fi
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
echo "generate.sh: make $rom_target BACKEND=$backend ALBUM=${derived#"$repo"/}"
rm -f "$made"
make --no-print-directory "$rom_target" ALBUM="$derived" BACKEND="$backend"
[ -f "$made" ] || { echo "generate.sh: make $rom_target finished but $made is missing" >&2; exit 1; }

mkdir -p "$build"
cp "$made" "$build/$name"

echo
echo "generate.sh: built ${build#"$repo"/}/$name ($(wc -c < "$build/$name") bytes, $backend)"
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
