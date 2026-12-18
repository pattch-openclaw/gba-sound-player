# E4 — i32 intermediates probe (measured 2026-09-23, **landed, guarded**)

Reappliable patch. **Result: the LPC arm's cost was half software 64-bit
math** — i64→i32 in the hot-path intermediates cut LPC mean **−46.90 %**; FIXED
moved only 3.74 %. Safety is profile-bound: holds to precision 13, **fails at
15** — hence the guarded i32 default with the i64 escape leg. Full findings:
[`../../../../flac-docs/history.md`](../../../../flac-docs/history.md) → "The E-series".
Apply with `git apply e4-i32-intermediates.patch` in `examples/flac_spike`.
