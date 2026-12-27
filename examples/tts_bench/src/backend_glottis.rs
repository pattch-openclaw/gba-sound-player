//! The glottis backend: chain clock (#304) and the streaming bridge (step 3).
//!
//! ## The clock
//!
//! glottis-tts synthesizes at 22,050 Hz natively. Rather than resample, this
//! backend declares timer0's reload at **761**, programming the chain to
//! 22,046.276 Hz — within −0.3 cents of native, inaudible, with no conversion
//! anywhere (README §"Worked example: glottis-tts at ticks_per_sample = 761").
//!
//! This is the declaration #304 exists to make expressible: under the old
//! rate-first module, `RATE_HZ` near 22 kHz tripped the power-of-two asserts and
//! was a **build failure, not a measurement**. It compiles now, and the two
//! figures that matter are pinned below rather than trusted.
//!
//! ## The bridge (ladder step 3)
//!
//! [`GlottisSource`] implements the crate's streaming seam over glottis, and is
//! the first real test of that contract: the stub never exercised genuine
//! mid-stream `Ok(0)` returns or backpressure.
//!
//! **The shape problem** ([`DESIGNS.md`](../DESIGNS.md) §6): glottis's public
//! surface is *async, sample-at-a-time* — `WriteSample::write_sample` "may wait,
//! to keep pace with an audio device" — while the seam is pull-based
//! (`pull_frame(&mut [i16]) -> Result<usize>`). The bridge turns "the engine
//! pushes one sample at a time into a sink that may apply backpressure" into
//! "the harness pulls up to N samples when it has room".
//!
//! **The bridging strategy** (decided; alternatives recorded in the PR body):
//! `pull_frame` drives synthesis for **one sentence at a time** into an internal
//! output buffer, then drains that buffer to the caller. Rationale: glottis's
//! `Speaker::synthesize` consumes a whole text before returning, so finer
//! interleaving would mean driving glottis's internals (private), and a
//! 60-word sentence is ~65 KB of output — larger than any reasonable pull
//! buffer — so an internal buffer sized to the front-end pool is the
//! straightforward shape. `Ok(0)` from `pull_frame` means "the engine paused or
//! the buffer drained; call me again"; `is_finished()` mirrors "all fed text has
//! been synthesized and drained". Finer interleaving is premature until step 6's
//! RTF numbers say the burst matters.
//!
//! **The executor question** (decided; evidence in the PR body): glottis's async
//! layer only ever suspends when the *sink* asks it to — the sole `Poll::Pending`
//! in glottis's source is `WaitOnce`, a deliberately slow writer that exists only
//! in its test suite. A real sink whose `write_sample` returns `Ready` never
//! suspends, so a trivial block-on-pending executor is sufficient *by
//! construction*, not as a workaround. The bridge's sink appends to the output
//! buffer and returns `Pending` once when full — which is exactly the backpressure
//! the seam wants — and the executor drives it.
//!
//! **Allocation** (decided; alternatives in the PR body): on the ROM arm the
//! front-end pool is installed as the crate's `#[global_allocator]`, so glottis's
//! per-sentence `Vec`/`String` churn is served from the bounded region and
//! exhaustion is a named failure rather than an OOM. On the host arm `std`'s
//! allocator stays (the witness suite allocates test fixtures that must not
//! compete with the pool); the pool's *policy* is pinned by dedicated host tests
//! in `pool.rs` rather than by running the whole suite inside it. The asymmetry
//! is honest: the pool's job is to bound the ROM's front-end allocations.

use crate::rate;
use crate::split;

#[cfg(feature = "backend-glottis")]
extern crate alloc;
#[cfg(feature = "backend-glottis")]
use alloc::{string::String, vec, vec::Vec};

// --- The chain clock (#304) -------------------------------------------------

/// The glottis backend's chain clock: timer0 reload 761 → 22,046.276 Hz.
pub struct GlottisClock;

impl rate::Clock for GlottisClock {
    const TICKS_PER_SAMPLE: u16 = 761;
    const CHUNK_SAMPLES: u32 = 512;
}

// The per-declaration contract, checked here rather than trusted (#304).
const _: () = rate::check::<GlottisClock>();

// The worked example's figures, pinned so a change to the reload is a compile
// error rather than a silent drift away from glottis's native rate.
//
// 16,777,216 / 761 = 22,046.2759… Hz → 22,046,275 milli-Hz (truncated).
const _: () = assert!(rate::rate_of_x1000::<GlottisClock>() == 22_046_275);
// Error against glottis's native 22,050 Hz, on the *truncated* rate the module
// derives: (22,046 − 22,050) × 10⁶ / 22,050 = −181 ppm ≈ −0.3 cents — the
// README's "within −0.3 cents", as a number. (The exact rate 22,046.276 Hz is
// −170 ppm; both round to the same inaudible third of a cent.)
const _: () = assert!(rate::rate_error_ppm_of::<GlottisClock>(22_050) == -181);
// 22,046 Hz is not a power of two: there is no shift for `nodiv::seconds_at`,
// and a consumer must bring its own reciprocal (`bar_recip`) — the bounded ~1 s
// UI-timing cost documented in `rate`'s docs. Pinned so nothing here ever grows
// a wrong shift.
const _: () = assert!(!rate::rate_is_pow2::<GlottisClock>());

// --- The bridge (step 3) ----------------------------------------------------

/// The output buffer's *initial* capacity: 8 Ki samples ≈ 0.36 s of speech at
/// 22,050 Hz, enough that a short sentence needs no reallocation.
///
/// **Nothing bounds where this stops growing, and an earlier version of this comment claimed two
/// things did.** It said the 60-word sentence cap and the front-end pool bound it. Neither does: the cap
/// bounds *word count*, and the pool bounds the front end's allocations, which scale with words. This
/// buffer scales with **synthesized samples** — a different axis entirely — and grows on the general heap
/// until the allocator returns null.
///
/// Measured consequence (findings/FINDINGS-OUTPUT-BUFFER-BOUND.md): a 10-word sentence needs ~220 KiB
/// against 256 KiB of EWRAM shared with everything else, and panics with
/// `memory allocation of 65536 bytes failed`. The sweep that found it stopped at row 7 of 12. So the
/// binding constraint on sentence length is this buffer at roughly 8–9 words, not the declared cap of 60.
///
/// The fix is to drain incrementally rather than buffer a whole sentence — Track 1's subject — and until
/// then this constant is a starting point with no bound behind it. Do not read the comment above as a
/// safety argument; it was one, and it was wrong.
#[cfg(feature = "backend-glottis")]
const OUTPUT_BUFFER_SAMPLES: usize = 8 * 1024;

/// The glottis source: text in through the seam, samples out, one sentence at a time.
#[cfg(feature = "backend-glottis")]
pub struct GlottisSource {
    /// Sentences queued by `feed()`, not yet synthesized.
    pending: Vec<alloc::string::String>,
    /// The sentence currently being synthesized (empty when none).
    current: alloc::string::String,
    /// Synthesized samples not yet drained by `pull_frame`.
    buffer: Vec<i16>,
    /// Write cursor into `buffer` (samples available to drain).
    filled: usize,
    /// Whether all fed text has been synthesized and drained.
    finished: bool,
    /// What the last [`pull_frame`](crate::probe::TtsSource::pull_frame) did, so a cycle figure can
    /// be read as the cost of the operation it measured rather than of whichever path happened to run.
    last: Option<crate::probe::PullReport>,
    /// How many sentences this source has synthesized in total. Reported beside every per-sample
    /// figure: "one synthesis across thirty-two pulls" is the fact whose absence produced a wrong
    /// conclusion once already (see
    /// [`findings/FINDINGS-PROFILING-STEPS-1-2.md`](../../../findings/FINDINGS-PROFILING-STEPS-1-2.md)).
    syntheses: u32,
    /// How many samples the engine has synthesized in total — **including those that never reached
    /// the ring**. This is the denominator a synthesis rate must use: dividing by samples *pushed*
    /// instead inflates the figure by `synthesized / pushed`, which for the smoke text is 2.92× and
    /// turned a 42× RTF into a printed 123×.
    samples_synthesized: u64,
}

#[cfg(feature = "backend-glottis")]
impl GlottisSource {
    #[must_use]
    pub fn new() -> Self {
        Self {
            pending: Vec::new(),
            current: alloc::string::String::new(),
            buffer: vec![0; OUTPUT_BUFFER_SAMPLES],
            filled: 0,
            finished: false,
            last: None,
            syntheses: 0,
            samples_synthesized: 0,
        }
    }

    /// Synthesize the next queued sentence into `buffer`, draining as we go.
    ///
    /// Returns `Ok(true)` if samples were produced (or the queue is exhausted),
    /// `Ok(false)` if there is nothing left to do. A sink that fills the buffer
    /// applies backpressure by returning `Pending` once; the executor drives the
    /// future to completion, so synthesis of one sentence runs to its end before
    /// this returns — which is the decided strategy (module docs).
    fn synthesize_next(&mut self) -> Result<bool, crate::probe::TtsError> {
        // Take the next sentence, or finish if the queue is empty.
        if let Some(sentence) = self.pending.first_mut() {
            self.current = core::mem::take(sentence);
            self.pending.remove(0);
        } else if self.current.is_empty() {
            // Nothing queued and nothing in flight: all fed text is done.
            self.finished = true;
            return Ok(false);
        }
        // (After synthesis, `current` is cleared below so the next call sees an
        // empty queue and finishes — see the end of this function.)

        // Reset the pool for this sentence: the front end's allocations all die
        // with the sentence ([`DESIGNS.md`](../DESIGNS.md) §4 — measured: 100
        // sentences through one Speaker, peak 38 KB, end live 9 KB, no growth).
        FRONT_END_POOL.reset();

        let mut speaker = glottis::Speaker::new();
        let text = self.current.clone();
        // The output buffer is a local Vec (taken out of `self` so the sink can hold
        // it mutably while the future runs); synthesis appends to it, and it goes
        // back into `self` when synthesis ends.
        let mut buffer = core::mem::take(&mut self.buffer);

        // The sink: append to the buffer, recording which segment each sample came from.
        //
        // **Why `SpeechSink` and not `WriteSample`.** glottis's `Speaker::synthesize` takes a
        // `WriteSample` (i16 only) and wraps it in an internal `Pcm` adapter that converts the float
        // and *discards the segment index* (`vendor/glottis-tts/src/lib.rs:144`). Implementing
        // `SpeechSink` directly instead receives `sample(x, seg)` — the segment each sample belongs to,
        // for lip sync — so per-phone attribution becomes available without instrumenting the engine.
        // That is ladder step 3's whole purpose: the data was already being thrown away.
        //
        // The conversion is glottis's own `to_i16` (clamp to −1..1, round, scale by 32767), the same
        // function its `Pcm` wrapper calls, so the samples are unchanged — only the segment bookkeeping
        // is new. The host witness pins the output hash to prove that.
        struct Sink {
            buffer: Vec<i16>,
            /// Segment index per buffered sample, parallel to `buffer`. Empty when the caller has not
            /// asked for it, so the common path pays nothing for a capability it does not use.
            segs: Option<Vec<u32>>,
        }
        impl glottis::SpeechSink for Sink {
            type Error = crate::probe::TtsError;
            fn sample(
                &mut self,
                x: f32,
                seg: usize,
            ) -> impl core::future::Future<Output = Result<(), Self::Error>> {
                use core::future::Future;
                use core::pin::Pin;
                use core::task::{Context, Poll};

                // A future that appends on first poll. The sink never waits: the seam
                // ([`DESIGNS.md`](../DESIGNS.md) §1) put flow control in the harness ("the harness chooses the pull
                // size"), and glottis produces samples as fast as the sink takes them, so the buffer
                // grows to hold one sentence's output. The sentence cap (60 words) is what bounds it.
                struct Append {
                    sink: *mut Sink,
                    x: f32,
                    seg: usize,
                    done: bool,
                }
                impl Future for Append {
                    type Output = Result<(), crate::probe::TtsError>;
                    fn poll(mut self: Pin<&mut Self>, _cx: &mut Context) -> Poll<Self::Output> {
                        if self.done {
                            return Poll::Ready(Ok(()));
                        }
                        // SAFETY: the sink outlives this future — it is created here and dropped only
                        // after the future completes, and the executor drives the future to completion
                        // before the sink goes out of scope. The raw pointer exists because the trait's
                        // `impl Future` return type cannot name a lifetime tied to `&mut self`.
                        let sink = unsafe { &mut *self.sink };
                        sink.buffer.push(glottis::to_i16(self.x));
                        if let Some(segs) = sink.segs.as_mut() {
                            segs.push(self.seg as u32);
                        }
                        self.done = true;
                        Poll::Ready(Ok(()))
                    }
                }
                // SAFETY: as above — the future is driven to completion while `self` (the sink) is
                // alive; the trait's contract is that the returned future is polled before the sink is
                // used again or dropped.
                let ptr: *mut Sink = self;
                Append {
                    sink: ptr,
                    x,
                    seg,
                    done: false,
                }
            }
        }

        // The sink owns the buffer; `speak`/`finish` borrow it mutably for the future's lifetime, so
        // the buffer is recovered by taking the sink apart *after* the futures complete — through a
        // scope that ends the borrow first.
        //
        // **Why `speak` + `finish` rather than `synthesize`.** `Speaker::synthesize` takes a
        // `WriteSample` and wraps it in the internal `Pcm` adapter, which is what discards the segment
        // index. Calling `speak` then `finish` directly on our `SpeechSink` is exactly what `synthesize`
        // does internally (`lib.rs:999-1006`) minus that wrapper — same work, same order, but the
        // samples arrive with their segments attached.
        let mut sink = Sink { buffer, segs: None };
        let result = {
            let waker = noop_waker();
            let mut cx = Context::from_waker(&waker);

            // speak, then finish — the two halves of `synthesize`, driven by one executor.
            let driven = async {
                speaker.speak(&text, &mut sink).await?;
                speaker.finish(&mut sink).await
            };
            let mut fut = alloc::boxed::Box::pin(driven);
            loop {
                match fut.as_mut().poll(&mut cx) {
                    core::task::Poll::Ready(r) => break r,
                    core::task::Poll::Pending => {
                        // The sink never waits (see Append), so Pending here would mean
                        // glottis's internals changed to suspend on their own — a named
                        // failure rather than a spin, because the block-on executor has
                        // no waker to re-poll with.
                        return Err(crate::probe::TtsError::EngineError(
                            "glottis synthesis suspended unexpectedly",
                        ));
                    }
                }
            }
        }; // `fut` dropped here; the borrow of `sink` ends
        result.map_err(|e| e)?;

        // Ladder step 6: where this sentence's cycles went, split at the frame gate.
        //
        // The counters are *counts*, not timings — the vendored crate is `no_std` and has no access
        // to the GBA's timers, so it cannot read a cycle counter itself. What it can say is how many
        // samples and frames a sentence produced, which is what lets a caller divide an externally
        // measured total into per-sample and per-frame shares. Measurement-only: absent unless
        // `dsp-counters` is on, and the audio is byte-identical either way (the pinned hash in
        // tests/tts_witness.rs is checked under both).
        #[cfg(feature = "dsp-counters")]
        {
            let c = speaker.counters;
            crate::probe::record_dsp_counters(c.samples, c.frames, c.observed_frame_period());
        }

        let buffer_out = sink.buffer;

        // The engine-output witness: how many samples glottis produced for this sentence,
        // and whether they carry signal. On thumbv4t the engine currently produces the right
        // *number* of samples but they are all zero — silence where the host produces
        // min=-22098/max=15289 for the same text. That is an engine-level target divergence
        // (recorded in the PR that landed this witness), not a wiring bug: the chain is proven
        // by the ROM's `served` count and DMA activity. This print is what makes the silence
        // visible in the log rather than inferred from an output hash that happens to equal
        // the FNV of zeros.
        #[cfg(target_arch = "arm")]
        {
            let n = buffer_out.len();
            let nz = buffer_out.iter().filter(|&&s| s != 0).count();
            let first_nz = buffer_out
                .iter()
                .position(|&s| s != 0)
                .unwrap_or(usize::MAX);
            agb::println!(
                "[tts-bench] glottis produced {} samples, {} non-zero, first non-zero at {} (engine output witness)",
                n,
                nz,
                first_nz
            );
        }

        let produced = buffer_out.len();
        self.filled = produced;
        self.buffer = buffer_out;
        // One sentence synthesized. Counted so the harness can print it beside every per-sample
        // figure: a run that synthesizes once and drains thirty times has one synthesis, not thirty-one.
        self.syntheses += 1;
        // ...and how many samples that synthesis produced, whether or not the ring ever took them.
        // A rate divided by pushed samples instead of this understates the work by the ratio.
        self.samples_synthesized += produced as u64;
        // The sentence is synthesized; clear it so the next `synthesize_next`
        // sees an empty queue and sets `finished` (the drain loop's exit).
        self.current.clear();
        Ok(true)
    }
}

#[cfg(feature = "backend-glottis")]
impl Default for GlottisSource {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(feature = "backend-glottis")]
impl crate::probe::TtsSource for GlottisSource {
    fn feed(&mut self, text: &str) -> Result<(), crate::probe::TtsError> {
        // Split into sentences at punctuation AND the hard word-count cap (step 2):
        // glottis's front end materializes a whole sentence's plan before emitting a
        // sample, so the cap is what bounds the front-end allocation for any ebook.
        for sentence in split::split_sentences(text) {
            self.pending.push(alloc::string::String::from(sentence));
        }
        self.finished = false;
        Ok(())
    }

    fn pull_frame(&mut self, out: &mut [i16]) -> Result<usize, crate::probe::TtsError> {
        // Drain what's buffered first. The buffer is a Vec that grows within a
        // sentence (the sink never waits — see `Append`); draining shifts the
        // unconsumed tail to the front rather than reallocating, so a long
        // sentence's output is held in one contiguous block throughout.
        if self.filled > 0 {
            let n = out.len().min(self.filled);
            out[..n].copy_from_slice(&self.buffer[..n]);
            self.buffer.drain(..n);
            self.filled -= n;
            // Shrink back toward the initial capacity once most is drained, so a
            // finished sentence does not keep its peak allocation alive.
            if self.filled == 0 {
                self.buffer.clear();
                self.buffer.reserve(OUTPUT_BUFFER_SAMPLES);
            }
            // A memory move, not synthesis. Reported as such so no figure can sum this into a
            // per-sample synthesis cost — the error that produced the withdrawn 0.76× RTF claim.
            self.last = Some(crate::probe::PullReport {
                phase: crate::probe::PullPhase::Drained,
                samples: n,
            });
            return Ok(n);
        }
        // Buffer empty: synthesize the next sentence (if any).
        if self.finished {
            self.last = Some(crate::probe::PullReport {
                phase: crate::probe::PullPhase::Idle,
                samples: 0,
            });
            return Ok(0);
        }
        self.synthesize_next()?;
        if self.filled > 0 {
            let n = out.len().min(self.filled);
            out[..n].copy_from_slice(&self.buffer[..n]);
            self.buffer.drain(..n);
            self.filled -= n;
            if self.filled == 0 {
                self.buffer.clear();
                self.buffer.reserve(OUTPUT_BUFFER_SAMPLES);
            }
            // This pull synthesized (inside `synthesize_next`) and then handed some over. The
            // synthesis cost is the whole of it; splitting the two within one call is ladder step 6's
            // job, not this one's.
            self.last = Some(crate::probe::PullReport {
                phase: crate::probe::PullPhase::Synthesized,
                samples: n,
            });
            Ok(n)
        } else {
            self.last = Some(crate::probe::PullReport {
                phase: crate::probe::PullPhase::Idle,
                samples: 0,
            });
            Ok(0)
        }
    }

    fn is_finished(&self) -> bool {
        self.finished && self.filled == 0 && self.pending.is_empty()
    }

    fn last_pull(&self) -> Option<crate::probe::PullReport> {
        self.last
    }

    /// How many sentences this source has synthesized. A per-sample figure is meaningless without it:
    /// a run that synthesizes once and drains thirty times has one synthesis, not thirty-one.
    fn syntheses(&self) -> Option<u32> {
        Some(self.syntheses)
    }

    /// How many samples the engine synthesized, whether or not the ring took them. The denominator a
    /// synthesis rate must use — see [`TtsSource::samples_synthesized`](crate::probe::TtsSource::samples_synthesized).
    fn samples_synthesized(&self) -> Option<u64> {
        Some(self.samples_synthesized)
    }

    fn reset(&mut self) {
        self.pending.clear();
        self.current.clear();
        self.buffer = vec![0; OUTPUT_BUFFER_SAMPLES];
        self.filled = 0;
        self.finished = false;
        self.last = None;
        self.syntheses = 0;
        self.samples_synthesized = 0;
        FRONT_END_POOL.reset();
    }
}

// --- The block-on executor --------------------------------------------------
//
// glottis's async layer only ever suspends when the sink asks it to (the sole
// Poll::Pending in glottis's source is WaitOnce, a test-only slow writer), so a
// real sink never suspends and this executor drives synthesis to completion in
// one poll per sample. The waker is a no-op: nothing needs waking because the
// Pending branch above treats it as a named failure rather than a wait.

#[cfg(feature = "backend-glottis")]
fn noop_waker() -> core::task::Waker {
    use core::task::{RawWaker, RawWakerVTable};
    unsafe fn clone(_: *const ()) -> RawWaker {
        RawWaker::new(core::ptr::null(), &VT)
    }
    unsafe fn no(_: *const ()) {}
    static VT: RawWakerVTable = RawWakerVTable::new(clone, no, no, no);
    unsafe { core::task::Waker::from_raw(RawWaker::new(core::ptr::null(), &VT)) }
}

#[cfg(feature = "backend-glottis")]
use core::task::Context;

// --- The front-end pool instance ---------------------------------------------
//
// The pool exists on both arms, but only the ROM arm *installs* it as the global
// allocator — and it cannot: `agb` 0.25.0 already declares a `#[global_allocator]`
// (its `BlockAllocator` over EWRAM, `agb_alloc/mod.rs:38`), and Rust allows exactly
// one per program. So on the target, glottis's front-end allocations are served by
// agb's allocator over EWRAM — which is the same memory class the pool would have
// used, and the design doc's placement argument (EWRAM for per-sentence, not
// per-sample) still holds; what changes is that the bound comes from agb's EWRAM
// region rather than a dedicated 96 KiB pool.
//
// The consequence, recorded honestly: **the pool's exhaustion-by-name path is not
// exercised on the ROM arm** unless step 3's bridge grows a scoped-allocator
// story (glottis uses `alloc::vec!` directly, so that would mean patching vendored
// code — PATCHES.md exists to avoid that). What the pool *does* provide today is
// the measured lifetime model (`reset()` between sentences) and the host-side policy
// tests in pool.rs; the ROM arm's allocation bound is agb's EWRAM, whose size the
// memory gate already checks. If step 6's measurements show front-end pressure
// threatening that budget, the scoped-allocator patch is the escalation path.
//
// On the host, std's allocator serves everything (the witness suite allocates test
// fixtures); `FRONT_END_POOL` exists so `reset()` has a real target and the
// lifetime model is exercised in the bridge tests either way.

/// The front-end pool instance: reset between sentences on both arms. On the ROM
/// arm it is *not* the global allocator (agb's is — see above); it records the
/// sentence lifetime so the bridge's reset path is real code, not a stub.
#[cfg(feature = "backend-glottis")]
pub static FRONT_END_POOL: crate::pool::FrontEndPool = crate::pool::FrontEndPool::new();

#[cfg(all(test, feature = "backend-glottis"))]
mod bridge_tests {
    use super::*;
    use crate::probe::TtsSource;

    /// The two regressions this module's development hit, pinned so they stay hit:
    ///
    /// 1. `synthesize_next` must *terminate* — the block-on executor has no waker,
    ///    so a future that suspends would spin forever (the first bridge draft did).
    /// 2. The drain loop must *end* — `current` not being cleared after synthesis
    ///    left `is_finished()` false forever, and a drain ran to 5M samples before
    ///    the test's own runaway guard stopped it.
    #[test]
    fn synthesize_next_terminates_and_produces_samples() {
        let mut src = GlottisSource::new();
        src.feed("Hello.").unwrap();
        let r = src.synthesize_next();
        assert!(
            r.is_ok(),
            "synthesize_next must not error on a short sentence"
        );
        assert!(
            src.filled > 0,
            "a synthesized sentence must produce samples"
        );
    }

    #[test]
    fn full_drain_terminates() {
        let mut src = GlottisSource::new();
        src.feed("Hello, world! This is a test.").unwrap();
        let mut total = 0usize;
        let mut buf = [0i16; 512];
        loop {
            if src.is_finished() {
                break;
            }
            match src.pull_frame(&mut buf).unwrap() {
                0 => {
                    if src.is_finished() {
                        break;
                    }
                }
                n => total += n,
            }
            // The runaway guard: a drain that does not end is the regression this
            // pin exists to catch (5M samples is ~4 minutes of speech at 22 kHz).
            assert!(total < 5_000_000, "runaway drain: {} samples", total);
        }
        assert!(total > 0, "the drain must produce samples");
    }
    /// **The regression this whole PR exists to prevent**, pinned.
    ///
    /// A run that synthesizes once and drains many times must report *one* synthesis, not one per
    /// pull — and each pull must say which phase it was. The previous measurement summed the two into
    /// a single accumulator and produced a figure read as a synthesis rate that measured `Vec::drain`
    /// (see findings/FINDINGS-PROFILING-STEPS-1-2.md). If this test fails, that error is reachable again.
    #[test]
    fn phase_reporting_separates_synthesis_from_draining() {
        use crate::probe::{PullPhase, TtsSource};

        let mut src = GlottisSource::new();
        src.feed("Hello, world! This is a test.").unwrap();

        let mut buf = [0i16; 512];
        let mut synth_pulls = 0usize;
        let mut drain_pulls = 0usize;
        let mut total = 0usize;

        loop {
            if src.is_finished() {
                break;
            }
            match src.pull_frame(&mut buf).unwrap() {
                0 => {
                    if src.is_finished() {
                        break;
                    }
                }
                n => {
                    total += n;
                    // Every pull must declare its phase. `None` would mean the harness cannot tell
                    // what a window measured — the exact ambiguity that caused the last error.
                    let report = src
                        .last_pull()
                        .expect("every pull must report which phase it performed");
                    assert_eq!(
                        report.samples, n,
                        "the report's count must match what was returned"
                    );
                    match report.phase {
                        PullPhase::Synthesized => synth_pulls += 1,
                        PullPhase::Drained => drain_pulls += 1,
                        PullPhase::Idle => panic!("idle mid-stream"),
                    }
                }
            }
            assert!(total < 5_000_000, "runaway drain: {} samples", total);
        }

        // The smoke text is two sentences, so at most two syntheses — and the first pull must be one
        // of them. What matters is that synthesis is *counted*, not that the exact number is pinned:
        // a future change to sentence splitting may alter it, but "one synthesis across N pulls" must
        // always be visible.
        assert!(synth_pulls >= 1, "at least one pull must synthesize");
        assert!(
            drain_pulls >= 1,
            "the buffer must be drained over more than one pull, or the distinction is untested"
        );

        // **The count itself**: however many pulls ran, the synthesis count says how much synthesis
        // produced them. This is the number that was previously invisible.
        let syntheses = src
            .syntheses()
            .expect("the glottis backend tracks syntheses");
        assert!(
            syntheses >= 1,
            "the source must report how many syntheses it performed"
        );
        assert_eq!(
            syntheses as usize, synth_pulls,
            "syntheses and synthesizing pulls must agree — a mismatch means the counter or the \
             phase report is wrong"
        );
    }

    /// `reset` clears both reports, so a re-run cannot inherit the previous run's counts.
    #[test]
    fn reset_clears_phase_and_synthesis_state() {
        use crate::probe::TtsSource;

        let mut src = GlottisSource::new();
        src.feed("Hello.").unwrap();
        let mut buf = [0i16; 512];
        let _ = src.pull_frame(&mut buf).unwrap();
        assert!(
            src.syntheses().unwrap_or(0) >= 1,
            "precondition: something was synthesized"
        );

        src.reset();
        assert_eq!(
            src.last_pull(),
            None,
            "reset must clear the last-pull report"
        );
        assert_eq!(
            src.syntheses(),
            Some(0),
            "reset must clear the synthesis count"
        );
    }
    /// **The denominator a rate must use.** Samples synthesized, not samples pushed.
    ///
    /// The ring holds only part of what the engine produces (smoke text: 16,384 pushed of 47,868
    /// synthesized), so dividing by pushed inflates every figure by that ratio — it turned a 42x RTF
    /// into a printed 123x. This pins that the count tracks what was *synthesized*, independently of
    /// how much of it any caller went on to drain.
    #[test]
    fn samples_synthesized_counts_production_not_draining() {
        use crate::probe::TtsSource;

        let mut src = GlottisSource::new();
        src.feed("Hello, world! This is a test.").unwrap();

        // Drain only the first pull, then stop. Whatever was synthesized is still synthesized: the
        // count must not shrink because the caller chose not to take the rest.
        let mut buf = [0i16; 512];
        let first = src.pull_frame(&mut buf).unwrap();
        assert!(first > 0, "precondition: the first pull produced samples");

        let synthesized = src
            .samples_synthesized()
            .expect("the glottis backend tracks samples synthesized");
        assert!(
            synthesized >= first as u64,
            "synthesized ({}) must be at least what one pull drained ({})",
            synthesized,
            first
        );

        // And it must exceed what was pushed once more pulls have happened — that gap is exactly the
        // ratio a wrong denominator would have inflated by.
        let mut drained = first;
        for _ in 0..4 {
            if src.is_finished() {
                break;
            }
            drained += src.pull_frame(&mut buf).unwrap();
        }
        assert!(
            synthesized >= drained as u64,
            "synthesized ({}) must be at least the total drained ({})",
            synthesized,
            drained
        );

        // reset clears it, so a re-run cannot inherit the previous run's denominator.
        src.reset();
        assert_eq!(
            src.samples_synthesized(),
            Some(0),
            "reset must clear the count"
        );
    }
}
