# 32,768 Hz by re-spelling, not re-encoding — measured 2026-11-11, not a product asset

Reappliable probe (`python3 probe.py`, needs `flac`; decoder only). It priced
the rate re-spelling behind two records ("the rate question, measured from the
shipped frames" in [`flac-docs/measurements.md`](../../../../flac-docs/measurements.md)
and the uncommon-form row in `format-notes.md`). **Result: the rate is a
spelling** — `0b0000` (rate from STREAMINFO) is 0 B/frame and `0b1101` (exact
Hz, 16-bit field) is 2 B/frame, and both decode to the pinned PCM
`0x54C7B356621B6E15`. What it does *not* answer is the pitch: re-spelling moves
no sample, so the 41 cents from Q14 lives in the resampling that made the
source, and only re-encoding at 32,768 Hz moves it (plan item 7-0, landed
2026-11-13 — the shipped asset now spells `0b1101` + Hz).

Three traps this probe encodes, each of which turns a false pass into a true
one: (1) STREAMINFO must carry the FULL block (2048/2048) even with a 512-sample
tail, or libFLAC reads the stream as variable-blocksize — and **`flac -t` still
exits 0 while warning**, so the probe fails on any warning and pins the PCM;
(2) `flac -d` writes a 44-byte RIFF header whatever the output is named, so
hash the `data` chunk, not the file; (3) the house FNV-1a-64 basis is
`0xCBF43CE95DE684B7` (`crates/gba-playback/src/checksum.rs`), not the textbook one.

Not shippable, by design: `gafp_pack.py` refuses an unmeasured configuration
(32,768 Hz × 2048 × fixed0 has no hardware decode row), and an mGBA pair cannot
fill that key.
