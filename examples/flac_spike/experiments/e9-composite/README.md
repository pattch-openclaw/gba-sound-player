# E9 — composite arms: stacked variants vs isolated gains (measured 2026-10-31)

Reappliable patch. **Result: the levers compose additively in absolute cycles**
(LPC's stacked marginal reproduces E4's isolated saving at 99.78 %), and the
stacked arm+i32 arm was the first in-budget FIXED (94.47 % mean / 94.95 %
worst). Additivity to 0.06 % is the standing rule for composing gains here.
Full findings: [`../../../../flac-docs/history.md`](../../../../flac-docs/history.md) → "The E-series".
Apply with `git apply e9-composite.patch` in `examples/flac_spike`.
