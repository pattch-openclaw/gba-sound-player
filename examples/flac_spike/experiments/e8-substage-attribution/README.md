# E8 — sub-stage attribution (measured 2026-10-12, a measurement, not a variant)

Reappliable patch. **Result: FIXED's cost center named** — the Rice per-sample
loop carries 94.6 % of the instrumented gross (unary 56.2 % + rest 38.5 %);
LPC's is the i64 integrator at 49.5 %. This is what pointed E2b/E4 at the wins.
Full findings: [`../../../../flac-docs/history.md`](../../../../flac-docs/history.md) → "The E-series".
Apply with `git apply e8-substage-attribution.patch` in `examples/flac_spike`.
