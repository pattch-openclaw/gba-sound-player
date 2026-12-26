# Findings: The Front-End Pool as Global Allocator

**Date**: 2026-12-26  
**Status**: Investigated, not implemented (blocked by Rust's one-global-allocator rule)  
**Related**: [`TTS_PLAN.md`](../TTS_PLAN.md) Track 2, [`DESIGNS.md`](../DESIGNS.md) §4/§9, issue #319

## The Question

The 125x RTF figure (1.56 billion cycles for one sentence ≈ 93 seconds) is flagged as "reported, not trusted" and points at allocation pressure: the bridge's output `Vec` grows to ~96 KB through agb's `BlockAllocator` over EWRAM. The front-end pool (a bump allocator over a fixed 96 KiB region) exists but was not installed as the global allocator — agb already declares one, and Rust allows one per program.

The hypothesis: agb's block allocator is slow for this workload (per-sentence allocation bursts with bulk frees), and switching to a bump allocator would drop the RTF dramatically.

## The Proposed Approach

Declare the pool as `#[global_allocator]` in `tts_bench`'s crate root (`lib.rs`), overriding agb's allocator for the whole binary:

```rust
#[cfg(all(target_arch = "arm", feature = "backend-glottis"))]
#[global_allocator]
static GLOBAL_ALLOC: crate::pool::PoolAllocator<'static> =
    crate::pool::PoolAllocator::new(&crate::backend_glottis::FRONT_END_POOL);
```

The idea: `tts_bench` is the binary crate, and the linker picks the first `#[global_allocator]` it sees — so this would override agb's allocator without patching vendored glottis code.

## What Happened

**The build failed with:**

```
error: the `#[global_allocator]` in agb conflicts with global allocator in: tts_bench
```

Rust does not allow two global allocators in the same program, even if one is in a library (`agb`) and one is in the binary crate (`tts_bench`). The linker rejects this at link time.

This is not a "first one wins" situation — Rust enforces exactly one `#[global_allocator]` per program, period. The error is explicit: "conflicts with global allocator in: tts_bench".

## Why This Doesn't Work

agb 0.25.0 declares its allocator in `agb_alloc/mod.rs:38`:

```rust
#[global_allocator]
static GLOBAL_ALLOC: BlockAllocator = unsafe {
    BlockAllocator::new(StartEnd {
        start: data_end,
        end: || EWRAM_END,
    })
};
```

This is a module of the `agb` crate, which `tts_bench` depends on. When both crates are linked, Rust sees two global allocators and refuses to build.

The only ways to override agb's allocator would be:

1. **Patch agb** to remove its `#[global_allocator]` declaration — invasive, requires vendoring agb or maintaining a patch.
2. **Use a scoped allocator** — glottis uses `alloc::vec!` directly, so this would mean patching vendored glottis code (PATCHES.md exists to avoid that).
3. **Replace agb entirely** — not feasible; agb provides the ROM entry point, timers, and hardware access.

None of these are cheap or clean.

## What This Means for the Investigation

The allocation-pressure hypothesis **cannot be tested by swapping the global allocator**. The pool exists, is host-tested, and records the sentence lifetime (`reset()` between sentences), but glottis's actual allocations on the ROM arm go through agb's `BlockAllocator` over EWRAM.

To test the hypothesis, we would need to:

1. **Measure agb's allocator overhead directly** — instrument the bridge to count allocations and measure their cost, or replace agb's allocator with a counting wrapper.
2. **Patch glottis to use a scoped allocator** — invasive, requires vendored patches.
3. **Accept that allocation pressure is not the bottleneck** — if the 125x figure is real DSP cost, the MBROLA fallback becomes live again.

## The Memory Profile (Unchanged)

The pool lives in EWRAM (default placement for a 96 KiB static), which is correct per [`DESIGNS.md`](../DESIGNS.md) §5:
- The pool is **not hot-path per-sample** — it's touched during `Utterance::build_in` (a per-sentence burst), then released before synthesis.
- 96 KiB is too large for IWRAM (32 KiB total, shared with the stack). Putting it in IWRAM would starve the stack.
- EWRAM's slowness is "unambiguously worth paying" here because the access pattern is per-sentence, not per-sample.

But this PR does not change where the pool lives — it changes **whether glottis's allocations actually use it**. And the answer is: they cannot, because Rust allows only one global allocator per program.

## Next Steps

Given that the allocator swap is blocked, the options are:

1. **Verify the cycle counter** — add a witness that measures a known-cost operation (e.g. a tight loop of N iterations) and compares the measured cycles to the expected cycles. If the counter is wrong, fixing it is cheaper than chasing allocation pressure.

2. **Measure agb's allocator overhead directly** — instrument the bridge to count allocations and measure their cost, or replace agb's allocator with a counting wrapper (still requires patching, but only agb's, not glottis's).

3. **Accept the 125x figure as real DSP cost** — if the counter is correct and allocation is not the bottleneck, then glottis may genuinely be too slow for GBA, and the MBROLA fallback becomes live again.

4. **Proceed to issue #319 anyway** — the flowing producer/consumer path is needed regardless of whether the RTF figure is real or an artifact. If synthesis is genuinely slow, the flowing path makes the problem audible (more than a ring's worth plays); if it's fast, the flowing path is still the right shape for sustained playback.

## Conclusion

The proposed approach (override agb's global allocator by declaring the pool in `tts_bench`'s crate root) **does not work** because Rust enforces exactly one global allocator per program. The allocation-pressure hypothesis cannot be tested this way.

The investigation should pivot to verifying the cycle counter or measuring agb's allocator overhead directly, rather than trying to swap the allocator. Alternatively, accept that the 125x figure may be real and proceed accordingly.
