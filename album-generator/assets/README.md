# album-generator/assets/ — put your album here

This folder is where an album you bring goes: **bring your own assets**. Nothing in it is tracked
except this README (`.gitignore` keeps it that way), so your audio and cover never enter the
repository by accident, and they never need to.

What goes here (see [`../ALBUM-BAKE.md`](../ALBUM-BAKE.md) for the limits and what is refused):

| file | required | what it is |
|---|---|---|
| `cover.png` / `cover.jpg` / `cover.jpeg` | yes | the cover image; anything ffmpeg decodes |
| `*.wav` (or anything ffmpeg decodes) | yes, 1..32 | the tracks' audio |
| `tracks.tsv` | no | `file ⇥ title`, optionally `⇥ start_sample ⇥ end_sample` for a clip, in the source's own rate |

With no `tracks.tsv`, play order is filename order and each title is the filename's stem. The
generator prints that decision rather than inventing metadata silently.

The album's title is not a file here: pass it as `--title`, which also names the ROM in `../build/`.

**Status:** placeholder. `../generate.sh` does not read this folder yet (RB-1.3,
`ALBUM-PLAYER.md` §9.2).
