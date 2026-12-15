# Fixture album cover

`bioluminescent.jpeg` (3000×3000) is the cover of the tracked fixture album
(`examples/album_player/album.toml`), a **hand-authored project asset** under
[`LICENSE-ASSETS.md`](../../LICENSE-ASSETS.md) (CC BY-NC-SA 4.0 —
non-commercial, share-alike), copyright (c) 2026 Samuel Sampson. It is **not**
MIT licensed.

It is **tracked** because the bake's art step must be reproducible from a clone:
`scripts/album_art.py` decodes it with ffmpeg, quantises and dithers it, and
writes the generated `ART1` (≈8.8 KB at 128×128) into `examples/album_player/assets/`
(build output, gitignored). The file was stripped 2026-12-15: its embedded
Photoshop preview chain (190 APP1 thumbnail segments) and EXIF/XMP metadata
were removed without recompression — 17,473,190 B → 5,185,584 B, pixels
verified identical through both PIL and ffmpeg — so what is tracked is the
image the tool reads, and nothing else.
