#!/usr/bin/env bash
# album-generator/generate.sh — bake an album you bring into a GBA ROM.
#
# Status: SKELETON (RB-1.0, ALBUM-PLAYER.md §9.2; interface per the RB-1.1 rulings of 2026-12-07).
# The arguments are parsed and checked, and then every run exits 2 naming the step that is
# missing. Nothing is derived, baked, built or cleaned yet. The steps that fill this in:
#   RB-1.2  the bake changes this script depends on (fixture-only cover rule, --check-only) — LANDED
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

housekeeping:
  --clean             remove the intermediates a run leaves behind; keep build/
  --clean-all         --clean, and remove build/ too
  --self-test         run the generator's own checks (RB-1.5)
  -h, --help          show this help

status: skeleton. Every run exits 2 until RB-1.3 and RB-1.4 land.
EOF
}

need_value() {
	[ "$2" -ge 2 ] || { echo "generate.sh: $1 needs a value (see --help)" >&2; exit 2; }
}

assets="$here/assets"
backend="uli2"
variant=""
audited=0
clean=""   # the flag as given: --clean or --clean-all
self_test=0

while [ $# -gt 0 ]; do
	case "$1" in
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
[ -d "$assets" ] || { echo "generate.sh: $assets is not a directory" >&2; exit 2; }
album_file="$assets/album.toml"
if [ ! -f "$album_file" ]; then
	echo "generate.sh: $album_file is missing. It names your album; the smallest one is:" >&2
	printf '  [album]\n  title = "My Album"\n' >&2
	exit 2
fi

if [ "$audited" -eq 1 ]; then rom_target="album-rom"; else rom_target="album-player-rom"; fi

echo "generate.sh: album file=$album_file"
echo "  backend=$backend variant='${variant:-spec default}' rom target=$rom_target"
echo "generate.sh: reading the album file and deriving the config is RB-1.3 and has not landed" \
	"(ALBUM-PLAYER.md §9.2)." >&2
echo "  Until it does, bake the test album: make album-rom BACKEND=$backend" >&2
exit 2
