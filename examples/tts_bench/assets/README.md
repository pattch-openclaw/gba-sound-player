# TTS benchmark corpus

The text every TTS engine is measured on. Two files, and the distinction between
them is the whole point of this directory.

| File | Role |
|---|---|
| `moby-dick.txt` | The **source**: the complete novel, for extracting new excerpts. Not benchmarked directly — it is 1.2 MB. |
| `moby-dick-stub.txt` | The **corpus of record**: the first two paragraphs of chapter 1. This is what engines are measured on. |

## `moby-dick-stub.txt` — the canonical benchmark text

The first two paragraphs of chapter 1, taken verbatim from `moby-dick.txt`:

- 266 words, 1,497 characters (1,507 bytes UTF-8), 2 paragraphs
- roughly **90–105 seconds** of speech at a normal pace (~2.5–3 words/s)
- public domain, so it can be embedded and redistributed without restriction

Two properties are why this excerpt rather than a synthetic string:

1. **Ordinary prose of ordinary length.** Benchmarking needs text with real rhythm
   and word-length distribution; a repeated or formulaic string lets an engine take
   shortcuts that would not appear on real input.
2. **Non-ASCII punctuation.** The text contains em dash (U+2014) and curly apostrophe
   (U+2019). An engine's text front-end has to handle them — transliterate, expand,
   or reject — and a corpus without them would hide whichever behaviour it has. That
   is a result worth measuring, not an inconvenience.

At ~90–105 s of audio this excerpt is also long enough to be a meaningful run: at
16,384 Hz it is on the order of 1.5 M samples, so a synthesis pass exercises sustained
behaviour rather than a warm start.

**Changing this file changes every number this crate reports.** If you edit it, the
RTF figures measured against the old text are no longer comparable.

## `moby-dick.txt` — the source

The complete Project Gutenberg edition of *Moby Dick; Or, The Whale* (1.2 MB, 22,331
lines). Kept so a different or longer excerpt can be cut without re-fetching, and so
the stub's provenance is checkable: the stub is a verbatim prefix of the novel body
from "Call me Ishmael" onward, modulo line wrapping.

**Provenance.** Herman Melville, *Moby Dick; Or, The Whale* (1851) — public domain on
the expiry of copyright in the US and essentially everywhere else. The file as vendored
here is a Project Gutenberg edition and carries Gutenberg's own header and licence
text in its first ~28 KB, ahead of chapter 1; that front matter travels with the file,
so extraction has to start at the text rather than at byte 0.

This is an **imported** asset, not a hand-authored one: it is outside the scope of
[`LICENSE-ASSETS.md`](../../../LICENSE-ASSETS.md), which covers the audio and art this
project wrote.

Two different terms apply to two different parts of the file, and conflating them is
the mistake worth avoiding:

- **Melville's text** is public domain — copyright expired in 1901-era terms and has
  long since lapsed everywhere it matters. The stub cut from it inherits that status.
- **The Gutenberg front matter** (header, licence text, footer) *does* carry terms: PG
  distributes its files under a licence governing redistribution of *their* edition,
  and their trademark is restricted. That applies to the front matter, not to Melville.

So the accurate claim is "the text is public domain; the vendored file carries PG's
front matter with it", not "carries no licence". The cleanest resolution — which the bake
step should take anyway, since it has to normalize the encoding — is to **strip the front
matter and vendor only the body**, leaving a file with no third-party terms attached.
Until then, this file is kept as-is for provenance: the stub's verbatim relationship to
the source is checkable against it.

## Baking this into a ROM

The corpus is currently linked with `include_str!` in `src/main.rs`, which is enough
to prove the bytes reach the image. It is **not** yet a measurement pipeline: there is
no normalization step and no checksum pin, so nothing proves the host witness and the
ROM synthesized the same text.

The intended shape follows what `examples/album_player` does for its album blob —
a host-side bake producing a generated module, with the source asset tracked and the
generated output gitignored:

1. **Bake** (host): read `moby-dick-stub.txt`, normalize to the one encoding the
   engine accepts, emit a generated `src/corpus.rs` carrying the text plus its FNV-1a 64 pin.
2. **Embed**: the ROM links that module, so a missing or stale corpus is a compile error.
3. **Verify on target**: fold the linked text through the same checksum and compare to
   the pin *before* synthesizing — otherwise "host and ROM agree" can be true of two
   different corpora.
4. **Synthesize**: the verified text goes through `TtsSource` unchanged.

Step 3 is the one that makes a benchmark trustworthy; the checksum module this crate
reuses from `crates/gba-playback` already supplies the fold.

Until that exists, `src/main.rs` synthesizes a short smoke string and reports the
linked corpus length without measuring it.
