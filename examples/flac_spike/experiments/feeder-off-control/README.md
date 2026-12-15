# Feeder-off control probe — A/B/C arms on the rate-play ROM (measured 2026-10-26)

Reappliable patch: split the decode path's claimed +39 % live penalty into
handler CPU, sound-DMA bus contention, and everything else — three arms, one
image, one variable (sound activity). **Result: the live path costs ≈ +1.5 %
(≈ 3 ms/frame), not +39 % — the +39 % was a stale comparator, and the bisect in
the `rom-*.log` rows convicts the E2b `rice_quotient` landing (`e455dba`,
+37.96 % decode).** Full findings:
[`../../../../flac-docs/history.md`](../../../../flac-docs/history.md).
The committed logs are the evidence table: `rom-e6577e0` reproduces the
recorded baseline exactly; `rom-e455dba` +37.96 %; `rom-1ee3033` the LEADING_ONES
pin (+0.85 % recovery); `rom-current` identical to `1ee3033` by construction.
