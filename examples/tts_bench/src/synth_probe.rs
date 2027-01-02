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

use sam_lite::renderer::incremental::{SpanPath, UnitSpan};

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
    /// Samples handed out through the **native byte** path (F0 leg 5): no
    /// widen, no `fifo_byte` — the renderer's `x ^ 0x80` bytes.
    pub bytes_out: u32,
    /// F0 leg 2 target split: sam-lite core spans, summed over every probed
    /// unit (see `sam_lite`'s `render_next_probed` for the boundaries).
    pub core_total_c: u32,
    pub core_mix_c: u32,
    pub core_write_c: u32,
    pub core_book_c: u32,
    pub voiced_units: u32,
    pub unvoiced_units: u32,
    /// Summed `pos_advance` over probed units: the renderer's **appended**
    /// output in timetable units (50 per sample) — the honest core-rate
    /// denominator (writes ≠ samples: the leg-5 recorded error).
    pub core_pos_units: u32,
    /// Cycles inside `render_next_bytes` (its own entry→exit, clock reads
    /// included): splits an attribution gap into *inside the wrapper* vs
    /// *between calls*. Compared against the unit spans in the CORE identity.
    pub call_c: u32,
    /// Cycles inside `fill_output_buffer` (the `render_next_probed` call plus
    /// its own clock pair): the inside-call gap split further into
    /// `fill − spans` (render_next entry guards/exit glue beyond the spans)
    /// vs `call − fill` (the drain wrapper).
    pub fill_c: u32,
    /// Wrapper span (`call − fill`) extremes: a uniform per-call cost reads
    /// min≈max≈mean; a heavy tail (buffer-full drains, big copy_within, a
    /// rare slow path) reads min≪max. Distribution decides whether the
    /// wrapper needs optimization or an explanation of one event class.
    pub wrap_min_c: u32,
    pub wrap_max_c: u32,
    pub wrap_n: u32,
    /// Probed calls that rendered nothing (finished / buffer-full): the
    /// per-call clock-read overhead denominator's honest companion.
    pub skipped_units: u32,
    /// F0 leg 4 PR B (TTS_PLAN.md): the **construction** window of
    /// `SamIncrementalRenderer::new` (whole front end included — subtracted
    /// at print time) and its `OutputBuffer::new(16384)` sub-window (the
    /// allocation + 128-prefill), as sums *and* extremes. The sum amortizes
    /// to c/sample beside every other F0 number; the max is the chunk-
    /// boundary burst in periods — F1's zero-underflow acceptance is a
    /// max-cost property, so the row carries both, per the PR B amendment.
    pub build_c: u32,
    pub build_min_c: u32,
    pub build_max_c: u32,
    pub prefill_c: u32,
    pub prefill_min_c: u32,
    pub prefill_max_c: u32,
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
static BYTES_OUT: Counter = Counter::new();
static CORE_TOTAL_C: Counter = Counter::new();
static CORE_MIX_C: Counter = Counter::new();
static CORE_WRITE_C: Counter = Counter::new();
static CORE_BOOK_C: Counter = Counter::new();
static VOICED_UNITS: Counter = Counter::new();
static UNVOICED_UNITS: Counter = Counter::new();
static CORE_POS_UNITS: Counter = Counter::new();
static CALL_C: Counter = Counter::new();
static FILL_C: Counter = Counter::new();
/// Wrapper-span extremes (`call − fill` per call): a uniform per-call cost
/// reads min≈max; a heavy tail reads min≪max. Same main-context invariant
/// as `Counter`.
static WRAP_EXT: Extremum = Extremum::new();
static WRAP_N: Counter = Counter::new();
static SKIPPED_UNITS: Counter = Counter::new();
/// F0 leg 4 PR B: construction-window sums and extremes, one note per
/// renderer built. Zero-length observations (a host run, whose `now()` is
/// pinned to 0) never enter an `Extremum` — the row reads *unmeasured*,
/// never "builds cost 0 cycles".
static BUILD_C: Counter = Counter::new();
static BUILD_EXT: Extremum = Extremum::new();
static PREFILL_C: Counter = Counter::new();
static PREFILL_EXT: Extremum = Extremum::new();

/// A min/max pair over u32 observations, stored like `Counter` (a `Cell` on
/// ARM where only the main context touches it, atomics on host tests).
pub struct Extremum {
    #[cfg(target_arch = "arm")]
    lo: core::cell::Cell<u32>,
    #[cfg(target_arch = "arm")]
    hi: core::cell::Cell<u32>,
    #[cfg(not(target_arch = "arm"))]
    lo: AtomicU32,
    #[cfg(not(target_arch = "arm"))]
    hi: AtomicU32,
}

// SAFETY: same main-context-only invariant as `Counter` — no IRQ path reads
// or writes the probe.
unsafe impl Sync for Extremum {}

impl Extremum {
    pub const fn new() -> Self {
        Self {
            lo: {
                #[cfg(target_arch = "arm")]
                {
                    core::cell::Cell::new(u32::MAX)
                }
                #[cfg(not(target_arch = "arm"))]
                {
                    AtomicU32::new(u32::MAX)
                }
            },
            hi: {
                #[cfg(target_arch = "arm")]
                {
                    core::cell::Cell::new(0)
                }
                #[cfg(not(target_arch = "arm"))]
                {
                    AtomicU32::new(0)
                }
            },
        }
    }

    fn note(&self, v: u32) {
        #[cfg(target_arch = "arm")]
        {
            if v < self.lo.get() {
                self.lo.set(v);
            }
            if v > self.hi.get() {
                self.hi.set(v);
            }
        }
        #[cfg(not(target_arch = "arm"))]
        {
            self.lo.fetch_min(v, Ordering::Relaxed);
            self.hi.fetch_max(v, Ordering::Relaxed);
        }
    }

    fn lo(&self) -> u32 {
        #[cfg(target_arch = "arm")]
        {
            self.lo.get()
        }
        #[cfg(not(target_arch = "arm"))]
        {
            self.lo.load(Ordering::Relaxed)
        }
    }

    fn hi(&self) -> u32 {
        #[cfg(target_arch = "arm")]
        {
            self.hi.get()
        }
        #[cfg(not(target_arch = "arm"))]
        {
            self.hi.load(Ordering::Relaxed)
        }
    }

    fn zero(&self) {
        #[cfg(target_arch = "arm")]
        {
            self.lo.set(u32::MAX);
            self.hi.set(0);
        }
        #[cfg(not(target_arch = "arm"))]
        {
            self.lo.store(u32::MAX, Ordering::Relaxed);
            self.hi.store(0, Ordering::Relaxed);
        }
    }
}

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

/// Record one `SamIncrementalRenderer::new` construction: `total` is the
/// entry→exit window of the whole factory call (front-end spans included —
/// the printed row subtracts them by named subtraction, DERIVED's shape),
/// `prefill` is the `OutputBuffer::new` sub-window inside it (allocation +
/// the `vec![128; capacity + SLACK]` fill). Two clock reads **per
/// construction** (≈ one per 30 k output samples on the corpus arm) —
/// nothing per call or per sample, so rule 8 holds.
///
/// Scope honesty (the PR B amendment, TTS_PLAN.md): agb installs its
/// `#[global_allocator]` inside the crate and it is not wrappable from the
/// bench, so this row prices the **known** construction sites of the SAM
/// production walk — it cannot discover unknown churn. What it can do is
/// price the churn the plan says is "probably small" and settle whether
/// PR B's commit 2 fires, in cycles on the same 761-c clock every other F0
/// number is judged on.
pub fn note_build_c(total: u32, prefill: u32) {
    add(&BUILD_C, total);
    add(&PREFILL_C, prefill);
    if total > 0 {
        BUILD_EXT.note(total);
        PREFILL_EXT.note(prefill);
    }
}

/// Per-renderer-instance accumulators — plain fields, **no MMIO and no atomic
/// traffic per call** (rule 8); flushed once into the globals on drop.
#[derive(Debug, Default, Clone, Copy)]
pub struct RendererStats {
    pub render_calls: u32,
    pub rendered_samples: u32,
    pub widened_samples: u32,
    pub shifted_samples: u32,
    pub bytes_out: u32,
    /// One-call memory for the wrapper span (`call − fill` pairing); never
    /// read across calls, so its staleness on a fill-less call is inert.
    last_fill_c: u32,
    pub core_total_c: u32,
    pub core_mix_c: u32,
    pub core_write_c: u32,
    pub core_book_c: u32,
    pub voiced_units: u32,
    pub unvoiced_units: u32,
    pub core_pos_units: u32,
    pub call_c: u32,
    pub fill_c: u32,
    pub wrap_min_c: u32,
    pub wrap_max_c: u32,
    pub wrap_n: u32,
    pub skipped_units: u32,
}

impl RendererStats {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            render_calls: 0,
            rendered_samples: 0,
            widened_samples: 0,
            shifted_samples: 0,
            bytes_out: 0,
            last_fill_c: 0,
            core_total_c: 0,
            core_mix_c: 0,
            core_write_c: 0,
            core_book_c: 0,
            voiced_units: 0,
            unvoiced_units: 0,
            core_pos_units: 0,
            call_c: 0,
            fill_c: 0,
            wrap_min_c: u32::MAX,
            wrap_max_c: 0,
            wrap_n: 0,
            skipped_units: 0,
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

    /// One native-byte `render_next_bytes` call (F0 leg 5): zero conversion,
    /// so `bytes_out` replaces `widened` as the round-trip counter.
    pub fn note_bytes(&mut self, out: usize, shifted: usize) {
        self.render_calls = self.render_calls.saturating_add(1);
        self.rendered_samples = self.rendered_samples.saturating_add(out as u32);
        self.bytes_out = self.bytes_out.saturating_add(out as u32);
        self.shifted_samples = self.shifted_samples.saturating_add(shifted as u32);
    }

    /// One entry→exit window around a `render_next_bytes` call (its own
    /// clock reads included): the inside/between split of the synth window.
    pub fn note_call_c(&mut self, c: u32) {
        self.call_c = self.call_c.saturating_add(c);
    }

    /// One entry→exit window around the `render_next_probed` call inside
    /// `fill_output_buffer`: the further split of the inside-call gap.
    pub fn note_fill_c(&mut self, c: u32) {
        self.fill_c = self.fill_c.saturating_add(c);
        self.last_fill_c = c;
    }

    /// The wrapper span of one call (`call − fill`), extreme-tracked.
    /// Call right after `note_call_c`, same instance, one call per fill.
    pub fn note_wrap_c(&mut self, c: u32) {
        let wrap = c.saturating_sub(self.last_fill_c);
        self.last_fill_c = 0;
        self.wrap_min_c = self.wrap_min_c.min(wrap);
        self.wrap_max_c = self.wrap_max_c.max(wrap);
        self.wrap_n = self.wrap_n.saturating_add(1);
    }

    /// One probed sam-lite unit: integer adds only — the spans arrive
    /// already measured by the caller's clock closure.
    pub fn note_unit(&mut self, span: UnitSpan) {
        self.core_total_c = self.core_total_c.saturating_add(span.total_c);
        self.core_mix_c = self.core_mix_c.saturating_add(span.mix_c);
        self.core_write_c = self.core_write_c.saturating_add(span.write_c);
        self.core_book_c = self.core_book_c.saturating_add(span.book_c);
        self.core_pos_units = self.core_pos_units.saturating_add(span.pos_advance);
        match span.path {
            SpanPath::Voiced => self.voiced_units = self.voiced_units.saturating_add(1),
            SpanPath::Unvoiced => self.unvoiced_units = self.unvoiced_units.saturating_add(1),
            SpanPath::None => self.skipped_units = self.skipped_units.saturating_add(1),
        }
    }

    pub fn flush(&self) {
        add(&RENDER_CALLS, self.render_calls);
        add(&RENDERED_SAMPLES, self.rendered_samples);
        add(&WIDENED_SAMPLES, self.widened_samples);
        add(&SHIFTED_SAMPLES, self.shifted_samples);
        add(&BYTES_OUT, self.bytes_out);
        add(&CORE_TOTAL_C, self.core_total_c);
        add(&CORE_MIX_C, self.core_mix_c);
        add(&CORE_WRITE_C, self.core_write_c);
        add(&CORE_BOOK_C, self.core_book_c);
        add(&VOICED_UNITS, self.voiced_units);
        add(&UNVOICED_UNITS, self.unvoiced_units);
        add(&CORE_POS_UNITS, self.core_pos_units);
        add(&CALL_C, self.call_c);
        add(&FILL_C, self.fill_c);
        if self.wrap_n > 0 {
            WRAP_EXT.note(self.wrap_min_c);
            WRAP_EXT.note(self.wrap_max_c);
            add(&WRAP_N, self.wrap_n);
        }
        add(&SKIPPED_UNITS, self.skipped_units);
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
        bytes_out: BYTES_OUT.get(),
        core_total_c: CORE_TOTAL_C.get(),
        core_mix_c: CORE_MIX_C.get(),
        core_write_c: CORE_WRITE_C.get(),
        core_book_c: CORE_BOOK_C.get(),
        voiced_units: VOICED_UNITS.get(),
        unvoiced_units: UNVOICED_UNITS.get(),
        core_pos_units: CORE_POS_UNITS.get(),
        call_c: CALL_C.get(),
        fill_c: FILL_C.get(),
        // No wrapper spans yet reads 0 (the `Snapshot::default()` floor the
        // reset test pins), not the `u32::MAX` sentinel.
        wrap_min_c: if WRAP_N.get() > 0 { WRAP_EXT.lo() } else { 0 },
        wrap_max_c: WRAP_EXT.hi(),
        wrap_n: WRAP_N.get(),
        skipped_units: SKIPPED_UNITS.get(),
        build_c: BUILD_C.get(),
        build_min_c: if BUILD_C.get() > 0 { BUILD_EXT.lo() } else { 0 },
        build_max_c: BUILD_EXT.hi(),
        prefill_c: PREFILL_C.get(),
        prefill_min_c: if PREFILL_C.get() > 0 {
            PREFILL_EXT.lo()
        } else {
            0
        },
        prefill_max_c: PREFILL_EXT.hi(),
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
        &BYTES_OUT,
        &CORE_TOTAL_C,
        &CORE_MIX_C,
        &CORE_WRITE_C,
        &CORE_BOOK_C,
        &VOICED_UNITS,
        &UNVOICED_UNITS,
        &CORE_POS_UNITS,
        &CALL_C,
        &FILL_C,
        &WRAP_N,
        &SKIPPED_UNITS,
        &BUILD_C,
        &PREFILL_C,
    ] {
        slot.zero();
    }
    WRAP_EXT.zero();
    BUILD_EXT.zero();
    PREFILL_EXT.zero();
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
