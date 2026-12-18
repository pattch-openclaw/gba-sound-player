# E6 — hot decode code pinned to IWRAM (measured 2026-09-26, ruled out — later refuted in scope)

Reappliable patch. **Result at the time: pinning the hot Rust decode path to
IWRAM is decisively the wrong direction** — FIXED +17.8 %, LPC +9.0 %. Scope
note: E6 pinned a *Rust* path where each instruction carried many cycles of
work; 6a-5b later showed a tight ARM loop is fetched 2.9× faster from IWRAM
(the shipped kernel is IWRAM-resident). Both readings are in
[`../../../../flac-docs/history.md`](../../../../flac-docs/history.md) → "The E-series".
Apply with `git apply e6-iwram-code-pinning.patch` in `examples/flac_spike`.
