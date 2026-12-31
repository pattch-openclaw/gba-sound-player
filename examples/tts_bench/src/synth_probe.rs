//! F0 leg 1 — on-target synthesis phase probes (`TTS_PLAN.md`, opened 2026-12-31).
//!
//! The RTF judgment rule (≤ ~600 c/sample keeps `SamClock`; ≥ ~700 elects the
//! leg-0 fallback) is decided by *where the ~800 c/sample lives*, and one
//! `synth=` total cannot say. This module is the instrument that splits it:
//! per-phase cycle accumulators and per-path counters, read by the
//! `synth-probe` ROM section and printed as flat `CALIB/WALK/PHASES/RATES/
//! DERIVED` lines.
//!
//! **Diagnostic builds only.** The feature `synth-probe` gates everything;
//! no shipped and no gated artifact carries any of this code, exactly like the
//! album player's `stack-probe` (`HARDWARE-CRASH.md` §14).
//!
//! ## The instrument
//!
//! A free-running 32-bit cycle counter on **timer2 (low half, `/1`) cascading
//! into timer3 (high half)** — deliberately not
//! [`CycleCounter`](gba_audio_hw::CycleCounter), which borrows timer0/1, the
//! audio chain's pair. That collision is the whole reason C2c skipped its
//! concurrent measurement and the reason this arm measures with the chain
//! **unarmed**: the probe walk drives the real producer seam with a modelled
//! consumer (`seam::feeder_period`) and never touches timers 0/1, so the audio
//! IRQ cannot misattribute its own cycles into a synthesis window. The vblank
//! IRQ still fires (frame commits work as normal) and its microseconds land in
//! whatever span was open — the same exposure every existing figure on record
//! carries, and why the judgment rule budgets seam + IRQ headroom *separately*
//! rather than asking this instrument to name it.
//!
//! The 32-bit composite wraps every 2^32 / 16.78 MHz ≈ 257 s of CPU — the same
//! exposure as `CycleCounter`'s existing corpus figures. The probe's fixture
//! of record is the short one ("Hello" ≈ 1 s of walk); the corpus arm prints
//! totals that are honest only modulo 2^32, and its per-span folds flag wraps
//! through `SynthCost::has_wrap` rather than pretending.
//!
//! ## Rule 8 discipline (do not measure inside what you measure)
//!
//! Counter reads happen only at **phase boundaries**: per text (reciter,
//! parse, prepare — 3 spans a run), per pull, and per bridge batch. Nothing
//! reads the counter per sample. The per-sample constituents the plan asks for
//! (widen, the residual shift, the internal ring moves, the FIFO conversion)
//! are NOT span-measured inside the renderer — they are *calibrated on target*
//! in tight loops over the exact production shapes, and the derived figures
//! the walk prints subtract those calibrated rates from spans measured around
//! them. Every derived number is labelled `≈` and bounded: the bound is the
//! probe's own read cost (`read_c × reads`, printed) plus what the calib reps'
//! spread shows. The renderer-path counters (`render_next` calls, samples,
//! widened, shifted) are per-instance integer increments with **no MMIO**,
//! flushed to these globals when the renderer drops.

#[cfg(target_arch = "arm")]
use core::cell::Cell;
#[cfg(not(target_arch = "arm"))]
use core::sync::atomic::{AtomicU32, Ordering};

/// A u32 counter that exists on both sides of this module's compile.
///
/// **ARM:** thumbv4t has no atomics at all (the same reason the ROM's `FEED`
/// static is `Mutex<RefCell<…>>`), so this is a plain `Cell` declared `Sync`
/// under an explicit invariant: **every access is main-context**. The probe's
/// producers — renderer hooks, allocator notes, the walk itself — all run on
/// the main thread, and no interrupt handler reads or writes a counter; the
/// probe section never arms the audio chain, and the vblank handler touches
/// none of this. **Host:** atomics, because `cargo test` runs the legs on
/// parallel threads.
pub struct Counter {
    #[cfg(target_arch = "arm")]
    v: Cell<u32>,
    #[cfg(not(target_arch = "arm"))]
    v: AtomicU32,
}

// SAFETY: the main-context-only invariant above. An IRQ path must never be
// given a counter; none is.
unsafe impl Sync for Counter {}

impl Counter {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            #[cfg(target_arch = "arm")]
            v: Cell::new(0),
            #[cfg(not(target_arch = "arm"))]
            v: AtomicU32::new(0),
        }
    }

    fn add(&self, x: u32) {
        #[cfg(target_arch = "arm")]
        self.v.set(self.v.get().saturating_add(x));
        #[cfg(not(target_arch = "arm"))]
        self.v.fetch_add(x, Ordering::Relaxed);
    }

    fn get(&self) -> u32 {
        #[cfg(target_arch = "arm")]
        {
            self.v.get()
        }
        #[cfg(not(target_arch = "arm"))]
        {
            self.v.load(Ordering::Relaxed)
        }
    }

    fn zero(&self) {
        #[cfg(target_arch = "arm")]
        self.v.set(0);
        #[cfg(not(target_arch = "arm"))]
        self.v.store(0, Ordering::Relaxed);
    }
}

/// One counter reading. On host (feature on, e.g. unit tests) there is no
/// timer: reads return 0 so deltas are 0 and every probe figure reads as
/// unmeasured rather than lying.
#[must_use]
pub fn now() -> u32 {
    #[cfg(target_arch = "arm")]
    {
        read_composite()
    }
    #[cfg(not(target_arch = "arm"))]
    0
}

/// A span opened at `now()`.
#[derive(Clone, Copy)]
pub struct Span(u32);

/// Cycles between two raw `now()` readings (mod 2^32, widened). For spans
/// opened inline where the `Span` type would need three temporaries.
#[must_use]
pub fn delta(a: u32, b: u32) -> u32 {
    b.wrapping_sub(a)
}

impl Span {
    #[must_use]
    pub fn open() -> Self {
        Self(now())
    }

    /// Cycles since `open`, wrapping-subtract mod 2^32 widened to u64. Spans
    /// here are per-text or per-batch — never long enough to wrap 2^32 (the
    /// corpus walk's *totals* can; the whole-window figure says so by name).
    #[must_use]
    pub fn elapsed(&self) -> u64 {
        u64::from(now().wrapping_sub(self.0))
    }
}

/// Start the timer2/timer3 pair. Sound must not be enabled and the audio
/// chain must never be armed in this build (the probe section enforces that
/// by construction — it is the only consumer of timers here).
#[cfg(target_arch = "arm")]
pub fn start(timers: &mut agb::timer::AllTimers<'_>) {
    use agb::timer::Divider;
    timers.timer2.set_enabled(false);
    timers.timer3.set_enabled(false);
    // Reload 0 while disabled writes the reload *and* reloads the counter:
    // the composite starts at 0 (the CycleCounter idiom, `set_overflow_amount`,
    // not a raw poke).
    timers
        .timer2
        .set_divider(Divider::Divider1)
        .set_interrupt(false)
        .set_overflow_amount(0);
    timers
        .timer3
        .set_cascade(true)
        .set_interrupt(false)
        .set_overflow_amount(0);
    timers.timer2.set_enabled(true);
    timers.timer3.set_enabled(true);
}

/// GBA timer data registers. **Not the textbook map**: agb drives its timers
/// at `0x0400_0100 + 4·n` (agb `timer.rs`'s own arithmetic, mirrored by
/// `gba_audio_hw::regs::REG_TM2_DATA = 0x0400_0108` — the working audio
/// chain's period witness). A first draft here read `0x0400_0088/0x0400_008C`
/// — `SOUNDBIAS` and the sound FIFO region — and every figure printed as
/// silence and garbage; that is what this comment exists to prevent.
#[cfg(target_arch = "arm")]
const TM2_DATA: *const u16 = 0x0400_0108 as *const u16;
#[cfg(target_arch = "arm")]
const TM3_DATA: *const u16 = 0x0400_010C as *const u16;

/// The 32-bit composite, stabilising re-read (the `CycleCounter` rule: low,
/// high, low; retry on wrap-tear; bounded at four attempts, last value wins).
#[cfg(target_arch = "arm")]
fn read_composite() -> u32 {
    for _ in 0..4 {
        // SAFETY: fixed GBA timer data registers; the probe owns both halves
        // (the audio chain is unarmed in this build).
        let low1 = unsafe { core::ptr::read_volatile(TM2_DATA) };
        let high = unsafe { core::ptr::read_volatile(TM3_DATA) };
        let low = unsafe { core::ptr::read_volatile(TM2_DATA) };
        if low >= low1 {
            return (u32::from(high) << 16) | u32::from(low);
        }
    }
    // SAFETY: as above; the bounded fallback mirrors CycleCounter's.
    let high = unsafe { core::ptr::read_volatile(TM3_DATA) };
    let low = unsafe { core::ptr::read_volatile(TM2_DATA) };
    (u32::from(high) << 16) | u32::from(low)
}

/// Counters this module accumulates. All saturating u32: per-text front-end
/// phases and per-run counts cannot approach 2^32 at any admissible fixture,
/// and saturation reads as broken instead of silently wrapping.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Snapshot {
    /// `text_to_phonemes` cycles, summed over every renderer build.
    pub reciter_cyc: u32,
    /// `parse_phonemes` cycles.
    pub parse_cyc: u32,
    /// `prepare_frames` cycles.
    pub prepare_cyc: u32,
    /// Renderer instances built (= text chunks synthesized).
    pub renderers_built: u32,
    /// `IncrementalRenderer::render_next` calls across all instances.
    pub render_calls: u32,
    /// Samples handed out by `render_next` (renderer side).
    pub rendered_samples: u32,
    /// Samples passed through the u8→i16 widening loop.
    pub widened_samples: u32,
    /// Residual samples the per-call memmove shifted (the F3a no-memmove
    /// rule says this is ~0 on the production batch sizes — this counts it,
    /// it does not assume it).
    pub shifted_samples: u32,
    /// Pool allocator calls (alloc side). **Scope honesty:** the
    /// `FrontEndPool` is the global allocator only on the arm that installs
    /// it (glottis); the SAM arm allocates through agb's own global
    /// allocator, which nothing here wraps — a zeros row there is the scope,
    /// not an absence of churn. Hooking that (or counting at the known
    /// construction sites) is F0 leg 4's problem, named in the plan.
    pub pool_allocs: u32,
    /// Pool allocator bytes handed out.
    pub pool_bytes: u32,
}

static RECITER_CYC: Counter = Counter::new();
static PARSE_CYC: Counter = Counter::new();
static PREPARE_CYC: Counter = Counter::new();
static RENDERERS_BUILT: Counter = Counter::new();
static RENDER_CALLS: Counter = Counter::new();
static RENDERED_SAMPLES: Counter = Counter::new();
static WIDENED_SAMPLES: Counter = Counter::new();
static SHIFTED_SAMPLES: Counter = Counter::new();
static POOL_ALLOCS: Counter = Counter::new();
static POOL_BYTES: Counter = Counter::new();

fn add(slot: &Counter, v: u32) {
    slot.add(v);
}

/// Record one front-end span (called from the `synth-probe` hooks in
/// `backend_sam_incremental`; on host the spans are 0 by construction).
pub fn note_front_end(reciter: u32, parse: u32, prepare: u32) {
    add(&RECITER_CYC, reciter);
    add(&PARSE_CYC, parse);
    add(&PREPARE_CYC, prepare);
    add(&RENDERERS_BUILT, 1);
}

/// Per-renderer-instance accumulators — plain fields, **no MMIO and no atomic
/// traffic per call** (rule 8); flushed once into the globals on drop.
#[derive(Debug, Default, Clone, Copy)]
pub struct RendererStats {
    pub render_calls: u32,
    pub rendered_samples: u32,
    pub widened_samples: u32,
    pub shifted_samples: u32,
}

impl RendererStats {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            render_calls: 0,
            rendered_samples: 0,
            widened_samples: 0,
            shifted_samples: 0,
        }
    }

    /// One `render_next` call handed out `widened` samples, having moved
    /// `shifted` residual bytes forward in the output buffer.
    pub fn note_call(&mut self, widened: usize, shifted: usize) {
        self.render_calls = self.render_calls.saturating_add(1);
        self.rendered_samples = self.rendered_samples.saturating_add(widened as u32);
        self.widened_samples = self.widened_samples.saturating_add(widened as u32);
        self.shifted_samples = self.shifted_samples.saturating_add(shifted as u32);
    }

    pub fn flush(&self) {
        add(&RENDER_CALLS, self.render_calls);
        add(&RENDERED_SAMPLES, self.rendered_samples);
        add(&WIDENED_SAMPLES, self.widened_samples);
        add(&SHIFTED_SAMPLES, self.shifted_samples);
    }
}

/// Allocator notes (from `pool.rs`).
pub fn note_alloc(size: usize) {
    add(&POOL_ALLOCS, 1);
    add(&POOL_BYTES, size.min(u32::MAX as usize) as u32);
}

#[must_use]
pub fn snapshot() -> Snapshot {
    Snapshot {
        reciter_cyc: RECITER_CYC.get(),
        parse_cyc: PARSE_CYC.get(),
        prepare_cyc: PREPARE_CYC.get(),
        renderers_built: RENDERERS_BUILT.get(),
        render_calls: RENDER_CALLS.get(),
        rendered_samples: RENDERED_SAMPLES.get(),
        widened_samples: WIDENED_SAMPLES.get(),
        shifted_samples: SHIFTED_SAMPLES.get(),
        pool_allocs: POOL_ALLOCS.get(),
        pool_bytes: POOL_BYTES.get(),
    }
}

/// Zero every counter (the probe section opens with this, so a second run of
/// the walk inside one boot cannot mix ledgers).
pub fn reset() {
    for slot in [
        &RECITER_CYC,
        &PARSE_CYC,
        &PREPARE_CYC,
        &RENDERERS_BUILT,
        &RENDER_CALLS,
        &RENDERED_SAMPLES,
        &WIDENED_SAMPLES,
        &SHIFTED_SAMPLES,
        &POOL_ALLOCS,
        &POOL_BYTES,
    ] {
        slot.zero();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_reads_are_zero_by_construction() {
        // On host there is no timer: `now()` must read 0 so deltas are 0 —
        // "unmeasured", never a fake elapsed.
        assert_eq!(now(), 0);
        let s = Span::open();
        assert_eq!(s.elapsed(), 0);
    }

    #[test]
    fn renderer_stats_accumulate_and_flush_once() {
        reset();
        let mut st = RendererStats::new();
        st.note_call(5, 0);
        st.note_call(3, 2);
        // Nothing is in the globals until the instance flushes.
        let before = snapshot();
        assert_eq!(before.render_calls, 0);
        st.flush();
        let after = snapshot();
        assert_eq!(after.render_calls - before.render_calls, 2);
        assert_eq!(after.rendered_samples - before.rendered_samples, 8);
        assert_eq!(after.shifted_samples - before.shifted_samples, 2);
        assert_eq!(after.widened_samples - before.widened_samples, 8);
    }

    #[test]
    fn reset_zeroes_every_counter() {
        note_front_end(11, 22, 33);
        note_alloc(4096);
        assert_ne!(snapshot(), Snapshot::default());
        reset();
        assert_eq!(snapshot(), Snapshot::default());
    }
}
