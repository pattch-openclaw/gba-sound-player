# The tracked preview set (ALBUM-UI.md §9.1; `make album-snapshots`)

One **1x** render of the surface per state the instrument can show, beside the character grid the
same run writes. These are committed because they are *not* build output in §2.3's sense: they are
made from tracked inputs only — the layout spec, the face, the chrome art — so a change to one of
them means a change to something declared. A reviewer can see the screen in the diff, and the gate
below refuses a picture that this tree no longer draws.

| state | what it is |
|---|---|
| `boot-1x.png` | the zero state: the boot frame, **no focus and no indicator** (R8) — the screen the ROM shows |

**Why one state and not four.** Until UI-4 the set also carried `focus-previous`, `focus-play_pause`
and `focus-next`, drawn with the caret tile under the focused item. The indicator is an **OBJ** now,
and this composite draws BG cells only — it cannot draw a sprite (§10 C19) — so keeping those states
would emit three files byte-identical to `boot`. The placement rule is pinned by
`album_surface_host`'s `focus_sprite_xy` leg, and the picture of a focused screen is the ROM's (and
the cartridge's: `ALBUM-PLAYER.md`'s AP-7a leg (5)).

Each PNG's grid is the file beside it (`<name>-1x.png.txt`), one character per cell: `=` band fill,
`<`/`B`/`>` the three items, `_` the region, digits and letters the text. **The grid is what a diff
reads**; the PNG is what a person looks at.

## Refresh, and the gate

```sh
make album-snapshots        # regenerate these files, then review `git diff` and commit
make album-preview-check    # the gate: regenerate into a temp dir and compare byte-for-byte
```

`album-preview-check` also refuses a set that is not the one the Makefile's `SNAPSHOT_STATES` list
declares (a picture added or removed without the gate seeing it), and carries a negative control — one
flipped byte in a copy must be reported as a difference, or the comparison is not witnessing anything.

## Why 1x and not 4x

The 4x renders are 2.4 MB each and exist for a person to judge a glyph; they are deleted by
`make album-snapshots` and stay out of the tree. If the 1x set ever looks too heavy in git, the fix is
the encoder rather than the resolution: `preview.rs` writes PNGs with *stored* (uncompressed) deflate,
so a 240×160 RGBA frame is 153,838 B where an 8-bit indexed one would be ~38 KB and a 4-bit indexed
one ~19 KB. That is a change to the instrument, not to this directory.
