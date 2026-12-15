# `opus_spike` — the Opus perf-gate spike (closed: the answer is no)

The go/no-go measurement vehicle for Opus-in-Rust on the GBA target, opened
2026-09-27 when the FLAC perf gate was failing. **The question is answered and the
answer is no**: patched `opus-rs` soft-float on ARM7TDMI misses the 20 ms packet
budget by **8.4x (SILK speech) to 49x (CELT music)** on the mean (measured
2026-10-10, budget 335,600 c/packet: SILK 2,815,974 c mean = 839 % of real time,
music 16,592,654 c = 4,944 %). Unlike FLAC — over budget but the same order of
magnitude — this is not a constant-factor gap. The project's product codec is
ULI2 ([`../../ULI2.md`](../../ULI2.md)); this spike is kept as a working
instrument and a standing measuring stick, not a plan.

What was built and verified, in one paragraph: `opus-rs` 0.1.34 is the only
pure-Rust Opus decoder that builds for `thumbv4t-none-eabi` (the patch:
`portable_atomic::AtomicU8` in `compat.rs` — see `vendor/opus-rs/PATCHES.md`);
five vendor patches made it *correct* on target (in-place construction; the
CELT stack blow fixed by frame-splitting the cold PLC bridge; the packet-61
divergence traced to the crate's own NEON host paths, so the strict host walk —
not the fast one — is the golden). Both embedded arms decode 501/501 packets
matching the host goldens (`fnv_walk_fold` silk `0x79E9DCEABA485BEE`, music
`0xA781907825AB00AA`); `make opus-test` runs the host witness suite;
`make opus-rom` builds the ROM and the deliberately-red `ctor-probe` link
witness (never run in a gate).

Two harness lessons that generalize (both convicted the harness, not the
decoder): a free-running 32-bit cycle pair that sums past 2^32 turns the wrap
sentinel into an artifact — `soft_reset` before every window; and net the
overhead *after* the observe, not before, or the sentinel arrives netted and the
fold can never fire.

`opus-rs` facts worth keeping: 48 kHz is the format's internal ceiling
(the "higher rates" question is answered by the spec); decoder state is
~178 KB inline without the `heap` feature (a large static for 256 KB EWRAM);
`heap` is hard-coupled to `std` and was decoupled by the vendor patch; there is
no shared rate with the `agb` mixer, so any Opus path owes a resampler.

The dated narrative — the ten status entries from scaffold to the cycle
harness, the constructor-shape probe, the hang mechanism — is the file
`OPUS.md` in git history (deleted 2026-12-16).
