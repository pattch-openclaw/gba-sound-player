//! `stack-probe` — the stack high-water instrument **inside the decode call path**
//! (PV-13, #238; `HARDWARE-CRASH.md` §12/§13). **Measurement-only, never a
//! product image**: like `verify` and the `attrib-*` arms it is off by default,
//! and the sampling code does not exist in a build without the feature.
//!
//! ## What the other instruments cannot see
//!
//! The album app's four sample points (vblank handler, timer1 feeder, post-producer
//! frame, pass tail) all land *after* the decode, so they read ~2 KB "safe" while
//! the decode is descending — and the crash-probe's guard band sits *above*
//! `__iwram_end`, so it proves the stack **reached** the floor but not how far
//! below it the transient descends (§13's 1416 B were only readable by sampling SP
//! *inside* the decode, as a gated one-off). This module is that reading, made
//! permanent: SP is sampled at the top of every out-of-line function on the decode
//! path — after the function's own prologue, so the sample includes its frame —
//! and the per-path minima are what the app prints.
//!
//! ## The instrument's shape
//!
//! The stack only descends at call sites, and every callee that descends deeper is
//! itself sampled at its entry. So the minimum of the per-path minima **is** the
//! deepest SP the sampled functions reach — except inside the hand-written ASM
//! kernels (`asm/*.s`), whose prologues (≤ 68 B: `fft_arm_v4` pushes 9 registers
//! and reserves 32) are not sampled. The reported minimum therefore under-states
//! the true peak by at most that band; the app prints the band beside the number
//! so the margin work (#321) can size against the conservative figure.
//!
//! ## Single writer
//!
//! Decode runs in the main-loop context only — the producer and the boot prefill;
//! the IRQ handlers (vblank, feeder) never decode. So `MIN_SP` has one writer, the
//! same argument `SLOW_HITS` in `decoder.rs` relies on. Volatile reads and writes
//! keep the comparison from being folded away; ARMv4T has no `Processor::AtomicU32`
//! (no `LDREX`/`STREX` on an ARM7TDMI), so the static is accessed through
//! `addr_of!`/`addr_of_mut!` with volatile primitives, exactly as there.
//!
//! ## The sample points
//!
//! | id | name | where |
//!|---|---|---|
//! | [`FRAME`] | `frame` | [`GbaDecoder::decode_frame`](crate::decoder::GbaDecoder::decode_frame) entry — the codec's decode entry |
//! | [`CHAN`] | `chan` | [`dec_chan`](crate::decoder) entry — the per-channel entropy decoder, the deepest Rust frame on the path |
//! | [`EG_SLOW`] | `eg_slow` | the escape slow path under `dec_chan` |
//! | [`HUFF_SLOW`] | `huff_slow` | the long-code search under `dec_chan` |
//!
//! The synthesis kernels (`pre`/`fft`/`ms`/`post`/`ola`) are `#[inline]` wrappers
//! over the ASM kernels on the product path, so they have no frame of their own to
//! sample; their descent is the ASM band above.

/// The decode entry: [`GbaDecoder::decode_frame`](crate::decoder::GbaDecoder::decode_frame).
pub const FRAME: usize = 0;
/// The per-channel entropy decoder (`dec_chan`), called once per channel.
pub const CHAN: usize = 1;
/// The escape slow path (`eg_slow`), under `dec_chan`.
pub const EG_SLOW: usize = 2;
/// The long-code Huffman search (`huff_slow`), under `dec_chan`.
pub const HUFF_SLOW: usize = 3;

/// The number of sample points.
pub const POINTS: usize = 4;

/// The sample-point names, in id order — what the app's print line labels them by.
pub const NAMES: [&str; POINTS] = ["frame", "chan", "eg_slow", "huff_slow"];

/// The lowest SP each path has been seen at. `u32::MAX` = never sampled.
/// One writer: the main-loop context (see the module header).
static mut MIN_SP: [u32; POINTS] = [u32::MAX; POINTS];

/// Record the current SP as a candidate for path `id`'s high-water.
///
/// Call it as the **first statement of a sampled function's body**: the prologue
/// (the frame's `push`es and `sub sp`) has run by then, so the reading includes
/// the frame, and nothing deeper has been called. `#[inline(always)]` is part of
/// the contract — an out-of-line `sample` would read SP one call frame too deep
/// and corrupt the very number it exists to measure.
#[inline(always)]
pub fn sample(id: usize) {
    let sp: u32;
    // SAFETY: reading the stack pointer has no side effects.
    unsafe { core::arch::asm!("mov {}, sp", out(reg) sp) };
    unsafe {
        // SAFETY: single writer (the main-loop context; IRQ handlers never
        // decode), and `id` is one of the constants above at every call site.
        let base = core::ptr::addr_of_mut!(MIN_SP) as *mut u32;
        let slot = base.add(id);
        let cur = core::ptr::read_volatile(slot);
        if sp < cur {
            core::ptr::write_volatile(slot, sp);
        }
    }
}

/// The per-path minima as seen so far; `u32::MAX` = path never sampled.
pub fn minima() -> [u32; POINTS] {
    unsafe {
        // SAFETY: single writer (the main-loop context) and this is called from
        // it too; the reads are volatile so the values are as written.
        let base = core::ptr::addr_of!(MIN_SP) as *const u32;
        let mut out = [0u32; POINTS];
        let mut i = 0;
        while i < POINTS {
            out[i] = core::ptr::read_volatile(base.add(i));
            i += 1;
        }
        out
    }
}
