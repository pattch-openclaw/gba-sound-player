# E1 — ROM→RAM staging probe (measured 2026-09-22, not integrated)

Reappliable patch for the E1 experiment. **Result: cartridge reads are not the
story** — staging frame bytes into EWRAM before decoding saved 4.72 % (FIXED) /
1.78 % (LPC). Full findings and reading:
[`../../../../flac-docs/history.md`](../../../../flac-docs/history.md) → "The E-series".
Apply with `git apply e1-rom-ram-staging.patch` in `examples/flac_spike`.
