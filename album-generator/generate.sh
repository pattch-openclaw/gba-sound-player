#!/usr/bin/env bash
# album-generator/generate.sh — bake an album you bring into a GBA ROM.
#
# Status (2026-12-07): SKELETON (RB-1.0, ALBUM-PLAYER.md §9.2). The arguments are parsed and
# checked, and then every run exits 2 naming the step that is missing. Nothing is derived, baked
# or built yet. The steps that fill this in are RB-1.2 (derive the config), RB-1.3 (run the bake
# and the ROM target) and RB-1.4 (the make targets and the self-test).
#
# This script is glue: it will derive a config and call the existing make targets. It must never
# pack, encode or emit geometry itself, and it must never state a sample rate, period or frame
# count (SAMPLE-RATE.md §10h); the clock comes from the tracked album.toml.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo="$(cd "$here/.." && pwd)"

usage() {
	cat <<EOF
usage: album-generator/generate.sh [options]

Bake the album in album-generator/assets/ (a cover, 1..32 audio files, an optional tracks.tsv)
into a GBA ROM. See album-generator/ALBUM-BAKE.md.

options:
  --assets DIR        where the album's inputs are (default: album-generator/assets)
  --backend ARM       uli2 (default, the product codec) or flac (the A/B arm)
  --audited           build the audited image (make album-rom) instead of album-player-rom
  --copy-cover        place an untracked cover under assets/images/ (planned; Q23, RB-β)
  --self-test         run the generator's own checks (planned; RB-1.4)
  -h, --help          show this help

status: skeleton (RB-1.0). Every run exits 2 until RB-1.2 and RB-1.3 land.
EOF
}

assets="$here/assets"
backend="uli2"
audited=0
copy_cover=0
self_test=0

while [ $# -gt 0 ]; do
	case "$1" in
	--assets)
		[ $# -ge 2 ] || { echo "generate.sh: --assets needs a directory" >&2; exit 2; }
		assets="$2"
		shift 2
		;;
	--backend)
		[ $# -ge 2 ] || { echo "generate.sh: --backend needs uli2 or flac" >&2; exit 2; }
		backend="$2"
		shift 2
		;;
	--audited) audited=1; shift ;;
	--copy-cover) copy_cover=1; shift ;;
	--self-test) self_test=1; shift ;;
	-h | --help) usage; exit 0 ;;
	*)
		echo "generate.sh: unknown argument '$1' (see --help)" >&2
		exit 2
		;;
	esac
done

case "$backend" in
uli2 | flac) ;;
*)
	echo "generate.sh: --backend '$backend' is not a codec this tree builds; use uli2 or flac" >&2
	exit 2
	;;
esac

[ -d "$assets" ] || { echo "generate.sh: $assets is not a directory" >&2; exit 2; }

if [ "$audited" -eq 1 ]; then rom_target="album-rom"; else rom_target="album-player-rom"; fi

echo "generate.sh: assets=$assets backend=$backend rom target=$rom_target" \
	"copy-cover=$copy_cover self-test=$self_test (repo: $repo)"
if [ "$self_test" -eq 1 ]; then
	echo "generate.sh: --self-test is RB-1.4 and has not landed (ALBUM-PLAYER.md §9.2)" >&2
else
	echo "generate.sh: deriving the config is RB-1.2 and has not landed (ALBUM-PLAYER.md §9.2)." >&2
	echo "  Until it does, bake the tracked fixture: make album-rom BACKEND=$backend" >&2
fi
exit 2
