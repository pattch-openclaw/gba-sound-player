# Findings: rustsam audit — suitability as a GBA backend

**Date**: 2026-12-27
**Status**: Audited. Not suitable as-is; porting recommended.
**Source**: https://github.com/thedjinn/rustsam (cloned 2026-12-27)

## What rustsam is

A bug-for-bug Rust reimplementation of the C64 Software Automatic Mouth (SAM), based on the SamJs
reference. Three-stage pipeline:

1. **reciter** (`src/reciter/`, ~1000 lines): text → phoneme string via ~30 character-level rules
2. **parser** (`src/parser/`, ~970 lines): phoneme string → `Vec<Phoneme>` with lengths and stress
3. **renderer** (`src/renderer/`, ~1380 lines + 1900 lines of tests): phonemes → u8 samples via
   formant synthesis with pre-computed sample tables

Total: ~5,300 lines of library code (excluding tests).

## Why it's not suitable as-is

### 1. Not no_std

- Uses `std::collections::HashMap` in the reciter (rule lookup)
- Uses `once_cell::sync::Lazy` for static rule tables
- Uses `std::error::Error`, `std::fmt::Display` for error types
- Uses `String`, `Vec`, `format!` throughout
- The renderer uses `Vec<u8>` for output buffers

Making it no_std would require:
- Replacing `HashMap` with a sorted array + binary search, or a perfect hash
- Replacing `once_cell::Lazy` with `const` initialization or a manual init pattern
- Replacing `std::error::Error` with a custom error enum (no trait)
- Keeping `alloc::string::String` and `alloc::vec::Vec` (fine, we have alloc)

This is *doable* but non-trivial — the reciter's rule matching is the hardest part.

### 2. Output format is u8, not i16

The renderer produces `Vec<u8>` samples (unsigned, 8-bit). The example scales them to u16 for rodio:
```rust
output.into_iter().map(|sample| sample as u16 * 256)
```

Our `TtsSource` trait expects `i16` mono samples. A conversion layer would be needed, but more
importantly: **u8 at 22 kHz is the C64's original format**. The quality ceiling is 8-bit. For an
audiobook player this may be acceptable (SAM's charm is partly its lo-fi character), but it's a
conscious tradeoff vs glottis's 16-bit output.

### 3. Sample rate is fixed at 22,050 Hz by the table structure

The renderer's `TIMETABLE` and frame processing are tuned for 22,050 Hz (the comment says
`176.4 = 22050 / 125`). Changing the sample rate would require re-deriving the timetable or
resampling. The user's suggestion of 16 kHz or 32 kHz would need work here.

However: **we can probably get away with 22 kHz**. At ~70–500 c/sample (estimated), even 22 kHz
is real-time on ARM7TDMI. The sample rate question is moot if the engine is fast enough at its
native rate.

### 4. The renderer is table-driven, not filter-driven

Unlike glottis (which runs actual biquad resonators per sample), rustsam's renderer uses
**pre-computed sample tables** (`SAMPLE_TABLE`, ~240 lines of hex data) indexed by phoneme and
formant position. This is closer to the original C64 implementation, which stored waveform
snapshots rather than computing filters in real time.

Implications:
- **Pros**: very cheap per sample (table lookup + interpolation, no MAC operations). Likely well
  under 1,000 c/sample on ARM7TDMI.
- **Cons**: fixed waveforms, less flexible than a filter-based approach. Voice presets would need
  separate tables or runtime table modification. Quality is "SAM-authentic" rather than "modern
  formant synthesis."

### 5. Dependencies

- `once_cell` (runtime): replaceable with const init or manual lazy
- `rodio` (dev only): not needed for the library
- No other external dependencies

## What IS suitable about rustsam

- **The algorithm is correct.** It's a bug-for-bug port of a well-tested reference (SamJs). The T2P
  rules and phoneme parsing are validated against the original.
- **The code is readable.** ~5,300 lines total, clear module structure, no unsafe.
- **The T2P and parser stages are nearly portable.** They use `Vec`, `String`, and `HashMap` — all
  available in `alloc` except `HashMap`. The reciter's rule matching could use a sorted array or
  a simple match statement (the rules are only ~30).
- **The renderer's tables are data, not code.** They can be copied verbatim into a no_std crate.

## Recommendation: port, don't vendor

Rather than patching rustsam for no_std (which touches every module), **write a minimal SAM backend
from scratch** using rustsam as a reference:

1. **Copy the tables** from `src/renderer/mod.rs` verbatim (SAMPLE_TABLE, TIMETABLE,
   AMPLITUDE_RESCALE_TABLE, STRESS_PITCH_TABLE, FREQUENCY_DATA). These are data, ~500 lines of hex.

2. **Port the reciter** (~30 rules). Replace `HashMap<char, Vec<ReciterRule>>` with a sorted array
   or a match-on-char. The rule logic is simple string matching; no HashMap needed.

3. **Port the parser** (~970 lines). Mostly straightforward: replace `Vec` with `alloc::vec::Vec`,
   keep the phoneme table as a const array.

4. **Write a new renderer** that produces i16 samples at whatever rate we choose, using the same
   table-driven approach but outputting signed 16-bit instead of unsigned 8-bit. Or: keep u8 output
   and widen to i16 in the bridge (trivial).

5. **Wire into `TtsSource`** behind a `backend-sam` feature flag. The existing seam, harness, and
   cycle counter work unchanged.

Expected effort: ~2–3 days for a working prototype (tables + reciter + parser + minimal renderer +
bridge). The renderer is the only genuinely new code; everything else is adaptation.

## Alternative: use rustsam's renderer directly with a no_std shim

If the port effort is too high, a lighter path:
- Fork rustsam into `vendor/rustsam/`
- Add `#![no_std]` + `extern crate alloc` to lib.rs
- Replace `HashMap` in reciter with a const lookup (the rules are static; a sorted array works)
- Replace `once_cell::Lazy` with a `static` initialized on first use (or const-eval if possible)
- Keep everything else as-is
- Add a bridge that converts u8 output to i16

This is ~200 lines of changes across 3 files. Faster than a full port but carries rustsam's
structural decisions (u8 output, fixed sample rate, table-driven renderer).

## Sample rate note

The user suggested 16 kHz or 32 kHz might work. Analysis:
- **22 kHz is fine** if the engine is real-time at that rate (likely, given the table-driven approach)
- **16 kHz** would reduce cost proportionally (~30% fewer samples) but requires re-deriving TIMETABLE
- **32 kHz** would increase cost and quality; also requires re-deriving TIMETABLE
- The C64 original ran at ~7,860 Hz (Atari 2600) or ~22 kHz (some ports). Parlante likely uses
  22 kHz given the GBA's DMA capabilities.

**Recommendation**: start at 22 kHz (rustsam's native rate). If cost is under budget, no change
needed. If we want lower power consumption, 16 kHz is a valid option but requires table work.