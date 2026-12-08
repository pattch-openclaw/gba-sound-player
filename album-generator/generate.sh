#!/usr/bin/env bash
# album-generator/generate.sh — bake an album you bring into a GBA ROM.
#
# Status: SKELETON (RB-1.0, ALBUM-PLAYER.md §9.2; interface per the RB-1.1 rulings of 2026-12-07).
# The arguments are parsed and checked, and then every run exits 2 naming the step that is
# missing. Nothing is derived, baked, built or cleaned yet. The steps that fill this in:
#   RB-1.2  the bake changes this script depends on (fixture-only cover rule, --check-only)
#   RB-1.3  derive examples/album_player/album-generated.toml and run album_bake.py --check-only
#   RB-1.4  one make call for the codec, the copy to build/<slug>.gba, --clean / --clean-all
#   RB-1.5  the make targets and --self-test
#
# This script is glue: it will derive a config and call the existing make targets. It must never
# pack, encode or emit geometry itself, and it must never state a sample rate, period or frame
# count (SAMPLE-RATE.md §10h); the clock table is copied from the tracked album.toml.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

usage() {
	cat <<EOF
usage: album-generator/generate.sh --title TITLE [options]
       album-generator/generate.sh --clean | --clean-all

Bake the album in album-generator/assets/ (a cover, 1..32 audio files, an optional tracks.tsv)
into album-generator/build/<title-slug>.gba. See album-generator/ALBUM-BAKE.md.

album:
  --title TITLE       the album title (required); also names the ROM
  --artist ARTIST     the album artist
  --year YEAR         the album year
  --assets DIR        where the album's inputs are (default: album-generator/assets)

build:
  --backend ARM       uli2 (default, the target codec) or flac
  --variant ID        a layout variant the layout spec declares (default: the spec's own)
  --audited           build the audited image (make album-rom) instead of album-player-rom

housekeeping:
  --clean             remove the intermediates a run leaves behind; keep build/
  --clean-all         --clean, and remove build/ too
  --self-test         run the generator's own checks (RB-1.5)
  -h, --help          show this help

status: skeleton. Every run exits 2 until RB-1.2 to RB-1.4 land.
EOF
}

need_value() {
	[ "$2" -ge 2 ] || { echo "generate.sh: $1 needs a value (see --help)" >&2; exit 2; }
}

assets="$here/assets"
title=""
artist=""
year=""
backend="uli2"
variant=""
audited=0
clean=""   # the flag as given: --clean or --clean-all
self_test=0

while [ $# -gt 0 ]; do
	case "$1" in
	--title) need_value "$1" $#; title="$2"; shift 2 ;;
	--artist) need_value "$1" $#; artist="$2"; shift 2 ;;
	--year) need_value "$1" $#; year="$2"; shift 2 ;;
	--assets) need_value "$1" $#; assets="$2"; shift 2 ;;
	--backend) need_value "$1" $#; backend="$2"; shift 2 ;;
	--variant) need_value "$1" $#; variant="$2"; shift 2 ;;
	--audited) audited=1; shift ;;
	--clean | --clean-all) clean="$1"; shift ;;
	--self-test) self_test=1; shift ;;
	-h | --help) usage; exit 0 ;;
	*)
		echo "generate.sh: unknown argument '$1' (see --help)" >&2
		exit 2
		;;
	esac
done

if [ -n "$clean" ]; then
	echo "generate.sh: $clean is RB-1.4 and has not landed (ALBUM-PLAYER.md §9.2)" >&2
	exit 2
fi
if [ "$self_test" -eq 1 ]; then
	echo "generate.sh: --self-test is RB-1.5 and has not landed (ALBUM-PLAYER.md §9.2)" >&2
	exit 2
fi

case "$backend" in
uli2 | flac) ;;
*)
	echo "generate.sh: --backend '$backend' is not a codec this tree builds; use uli2 or flac" >&2
	exit 2
	;;
esac
[ -n "$title" ] || { echo "generate.sh: --title is required; it names the album and its ROM" >&2; exit 2; }
[ -d "$assets" ] || { echo "generate.sh: $assets is not a directory" >&2; exit 2; }

if [ "$audited" -eq 1 ]; then rom_target="album-rom"; else rom_target="album-player-rom"; fi

echo "generate.sh: title='$title' artist='$artist' year='$year' assets=$assets"
echo "  backend=$backend variant='${variant:-spec default}' rom target=$rom_target"
echo "generate.sh: deriving the config is RB-1.3 and has not landed (ALBUM-PLAYER.md §9.2)." >&2
echo "  Until it does, bake the test album: make album-rom BACKEND=$backend" >&2
exit 2
