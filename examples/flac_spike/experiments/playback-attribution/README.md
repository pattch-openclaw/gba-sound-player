# Playback attribution probe — live-producer sub-stage map (measured 2026-10-22)

Reappliable patch for the live-producer attribution on the rate-play ROM: one
image, producer loop partitioned wait / decode / convert / push-CS, IRQ-live.
**Result: decode alone is 103.0 % of the 194.8 ms frame budget on the live path
(1,643 c/sample, +39 % over the rate ROM's recorded IME-off 1,180 c/s).** The
+39 % claim was later convicted by `feeder-off-control` as a stale comparator.
Findings: [`../../../../flac-docs/history.md`](../../../../flac-docs/history.md).
`run1.log`/`run2.log` here are the `cmp`-identical pair from the recorded run.
