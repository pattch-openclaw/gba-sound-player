# E10 — hybrid ARM-mode Rice codeword loop, three-arm probe (measured 2026-10-30)

Reappliable patch. Whole non-escape Rice partition sample loop hand-written in
ARM mode (tier-1 `ctz8`, De Bruijn 8..=31, word-skip >31, bit-reversed `rev8`
refill), measured ctrl / tab / arm on one image. **Result: the biggest
decoder-side win measured — marginal `arm − tab` −40.08 % FIXED / −11.51 % LPC**
(−715,300 c/frame ≈ −349 c/sample); the ancestor of the shipped
`crates/flac-lite-gba` kernel. Full findings:
[`../../../../flac-docs/history.md`](../../../../flac-docs/history.md) → "The E-series".
Apply with `git apply e10-three-arm-probe.patch` in `examples/flac_spike`.
