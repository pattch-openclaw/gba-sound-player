# E2a — bit-reader refill-accumulator probe (measured 2026-09-24, not integrated)

Reappliable patch. **Result: the accumulator reader did not collapse the FIXED
arm** (mean −3.14 %), and LPC got deterministically 1.41 % slower — but the
reader *implementation* was later adopted and fixed a regression. Full findings:
[`../../../../flac-docs/history.md`](../../../../flac-docs/history.md) → "The E-series".
Apply with `git apply e2a-bit-reader-accumulator.patch` in `examples/flac_spike`.
