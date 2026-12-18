# E7 — `-Cforce-frame-pointers` flag-flip probe (result: **inert**)

Reappliable patch. **Result: byte-identical ROM with and without** —
thumbv4t-none-eabi forces frame pointers via its target spec, so the flag is
inert. The lever that *does* work is the checked-in target spec
(`targets/README.md`, `frame-pointer: may-omit`). Full entry:
[`../../../../flac-docs/history.md`](../../../../flac-docs/history.md) → "The E-series".
Apply with `git apply e7-frame-pointer-flag.patch` in `examples/flac_spike`.
