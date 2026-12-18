# E2b — run-length-table Rice quotient count (measured 2026-10-13, **landed**)

Reappliable patch. **Result: the biggest decoder-side win of the early menu** —
FIXED marginal **−19.2 %** same-image (217.4 % → 170.2 % of budget), LPC −9.6 %.
This is the `rice_quotient` landing (`e455dba`); the shipped core carries its
shape. Full findings:
[`../../../../flac-docs/history.md`](../../../../flac-docs/history.md) → "The E-series".
Apply with `git apply e2b-rice-quotient-table.patch` in `examples/flac_spike`.
