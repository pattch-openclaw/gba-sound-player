# Album folders

Put one folder per album here: its audio files and a cover image, e.g.

```
albums/
  Harbour Lights - Night Swim (2019)/
    01 Shoreline.flac
    02 Undertow.flac
    cover.jpg
```

Then run `make album-generate-interactive` (or `../generate.sh -i`) from the repository root. The
first run scans the folder into `album.toml` beside the audio. Edit that file if anything is wrong:
it is the album from then on. [`../README.md`](../README.md) walks through it, and
[`../ALBUM-BAKE.md`](../ALBUM-BAKE.md) has every option and limit.

Everything here except this README is gitignored: your music never enters the tree.
