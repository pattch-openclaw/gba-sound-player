//! The TTS synthesis seam — the single place this crate touches a TTS engine.
//!
//! Pattern of opus_spike's `probe`: the ROM entry and the host tests consume
//! the *same* functions, so the code the later decode proof and cycle harness
//! measure is the code the host witness exercised.
//!
//! **Streaming seam (Issue #302)**: this module defines the [`TtsSource`] trait
//! using the A1 streaming shape decided in [`DESIGNS.md`](../DESIGNS.md) §1. Text is fed
//! incrementally via [`feed`](TtsSource::feed); samples are drained via
//! [`pull_frame`](TtsSource::pull_frame); end-of-stream is queried via
//! [`is_finished`](TtsSource::is_finished). This replaces the earlier batch-shaped
//! `synthesize` + fixed-buffer drain, which could not express "keep the ring fed
//! while the chain plays" and silently truncated long corpora.
//!
//! **Backends**: exactly one engine is linked per build (see [`DESIGNS.md`](../DESIGNS.md)
//! §3). [`StubSource`] is a deterministic synthetic source for scaffolding tests;
//! `backend_glottis` is the first real engine. The ROM and host both drive them
//! through this same seam, so the code the cycle harness measures is the code the
//! host witness exercised.
//!
//! See also: [`TTS_PLAN.md`](../TTS_PLAN.md) (the plan of record) and
//! [`DESIGNS.md`](../DESIGNS.md) (design decisions and research findings).

/// The TTS synthesis seam: text in, samples out, streaming.
///
/// **Backend swapping**: implementations are selected at build time via Cargo
/// features (see `Cargo.toml`). Each backend lives in its own module and is
/// gated behind a feature flag, so only one engine's code is linked into any
/// given ROM. The measurement harness is generic over `impl TtsSource`, so the
/// same walk drives every backend without modification.
///
/// **Streaming contract**: [`feed`](Self::feed) may be called repeatedly with
/// successive chunks of text; more text may follow at any time. Samples are
/// produced lazily and drained via [`pull_frame`](Self::pull_frame), which returns
/// however many samples are available right now (possibly zero). End-of-stream is
/// a distinct state queried via [`is_finished`](Self::is_finished), not signaled
/// through `pull_frame`'s return value.
pub trait TtsSource {
    /// Feed text into the synthesizer. May be called repeatedly; more text may
    /// follow at any time. This does not block or synthesize immediately — it
    /// queues the text for processing. Samples become available via
    /// [`pull_frame`](Self::pull_frame) as the engine produces them.
    ///
    /// Implementations may buffer internally; the caller should interleave calls
    /// to this method with calls to [`pull_frame`](Self::pull_frame) to keep
    /// memory bounded.
    fn feed(&mut self, text: &str) -> Result<(), TtsError>;

    /// Pull up to `out.len()` samples from the synthesis output.
    ///
    /// Returns `Ok(n)` where `n` is the number of samples written (may be less
    /// than `out.len()` if fewer are available). Returns `Ok(0)` when the engine
    /// has nothing ready right now but is **not** finished — the caller should
    /// retry later (e.g., after feeding more text or yielding to other work).
    ///
    /// End-of-stream is queried separately via [`is_finished`](Self::is_finished);
    /// `Ok(0)` alone does not mean synthesis is complete.
    ///
    /// Samples are mono, signed 16-bit, at the synthesis engine's native rate.
    ///
    /// An implementation resamples to the chain's rate **inside this call**, so the
    /// conversion is charged to the backend that needs it and the measurement harness
    /// sees one shape either way. Which rate the chain runs at is a per-engine choice
    /// — see [`crate::rate`] for the rule and glottis's 22,050 Hz case.
    fn pull_frame(&mut self, out: &mut [i16]) -> Result<usize, TtsError>;

    /// F0 leg 5 (TTS_PLAN.md): pull up to `out.len()` **FIFO bytes** — the
    /// producer's native byte stream, the shape the streaming ROM bridges to
    /// the sound FIFO with zero per-sample conversion.
    ///
    /// `None` means the backend has no byte path; the caller then falls back
    /// to [`pull_frame`](Self::pull_frame) plus its own conversion. The
    /// generic SAM backend returns `Some` by construction; the byte stream
    /// equals the i16 stream FIFO-encoded (`fifo_byte` of the widened value
    /// ≡ `x ^ 0x80`, exhaustively pinned in `backend_sam_incremental`), so
    /// choosing the byte path cannot change what the speaker plays.
    fn pull_frame_fifo(&mut self, _out: &mut [u8]) -> Option<usize> {
        None
    }

    /// Whether synthesis is complete and no more samples will ever be produced.
    ///
    /// Returns `true` when all fed text has been fully synthesized and drained.
    /// The caller should stop calling [`pull_frame`](Self::pull_frame) once this
    /// returns `true`. After [`reset`](Self::reset), this returns `false` again.
    fn is_finished(&self) -> bool;

    /// Reset to beginning (for re-synthesis or pause/resume).
    ///
    /// Clears any internal buffer and resets the synthesis state. After reset,
    /// [`feed`](Self::feed) can be called again from the start, and
    /// [`is_finished`](Self::is_finished) returns `false`.
    fn reset(&mut self);

    /// Current word boundary in samples (for highlighting sync).
    ///
    /// Returns `None` if no word is active (e.g., between words or at end), or if
    /// the engine does not track word boundaries. The returned value is the sample
    /// index of the *end* of the current word, so the ROM can highlight the next
    /// word when its position counter reaches this value.
    ///
    /// This is optional: engines that don't track word boundaries return `None`.
    /// See [`DESIGNS.md`](../DESIGNS.md) §1, "Word boundaries are optional".
    fn current_word_boundary(&self) -> Option<u32> {
        None
    }

    /// What the last [`pull_frame`](Self::pull_frame) actually did.
    ///
    /// **Why this exists.** A pull can mean two structurally different things depending on the
    /// implementation's internal state: "synthesize more audio" or "hand over what is already
    /// buffered." The first is the engine's cost; the second is a memory move. Timing `pull_frame`
    /// without knowing which path was taken produced exactly that error once already — a figure read
    /// as a synthesis rate that measured `Vec::drain` instead (see
    /// [`findings/FINDINGS-PROFILING-STEPS-1-2.md`](../../../findings/FINDINGS-PROFILING-STEPS-1-2.md)).
    ///
    /// So the harness must be able to ask *what a window measured*, not just how long it was. This is
    /// the same shape as [`current_word_boundary`](Self::current_word_boundary): an optional report an
    /// implementation supplies and a consumer reads, with a default that says nothing rather than
    /// lying.
    fn last_pull(&self) -> Option<PullReport> {
        None
    }

    /// How many syntheses this source has performed in total.
    ///
    /// The companion to [`last_pull`](Self::last_pull), and for the same reason: a per-sample figure
    /// is meaningless without saying how much synthesis produced it. A run that synthesizes once and
    /// drains thirty times has **one** synthesis, not thirty-one — and printing a rate beside that
    /// fact, rather than on a separate line where it can be read past, is what makes the mistake
    /// hard to repeat.
    ///
    /// `None` means the backend does not track it; a consumer must then avoid printing any
    /// per-synthesis figure rather than assuming one.
    fn syntheses(&self) -> Option<u32> {
        None
    }

    /// How many samples the engine has synthesized in total — **including those that never reached
    /// the ring**.
    ///
    /// The denominator a synthesis rate must use. Dividing by samples *pushed* instead inflates the
    /// figure by `synthesized / pushed`: for the smoke text the ring holds 16,384 of the 47,868
    /// samples synthesized, so the wrong denominator turned a 42× RTF into a printed 123×. A rate is
    /// only a rate if its denominator counts what was measured.
    ///
    /// `None` means the backend does not track it; a consumer must then avoid printing any per-sample
    /// rate rather than substituting a pushed-sample count.
    fn samples_synthesized(&self) -> Option<u64> {
        None
    }
}

/// What one [`pull_frame`](TtsSource::pull_frame) call did — reported so a cycle figure can be read
/// as the cost of the operation it actually measured.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PullReport {
    /// Which path the call took.
    pub phase: PullPhase,
    /// Samples handed to the caller by this call.
    pub samples: usize,
}

/// The two paths a [`pull_frame`](TtsSource::pull_frame) can take, and why they must not be summed
/// into one figure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PullPhase {
    /// Synthesized new audio (front end + DSP), then handed some of it over. **This is the engine's
    /// cost** and the only phase a synthesis-rate figure may be built from.
    Synthesized,
    /// Handed over samples that were already synthesized by an earlier call. A memory move, not
    /// synthesis: summing this into a "cycles per sample" denominator is what produced the withdrawn
    /// 0.76× RTF claim.
    Drained,
    /// Nothing available and nothing more to make — end of stream.
    Idle,
}

/// Errors from TTS synthesis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TtsError {
    /// The output buffer is too small for the next frame.
    BufferTooSmall { have: usize, need: usize },
    /// The engine encountered invalid input (e.g., unsupported characters).
    InvalidInput(&'static str),
    /// The engine ran out of memory or hit an internal limit.
    EngineError(&'static str),
}

/// A deterministic synthetic TTS source for scaffolding tests.
///
/// This is NOT a real TTS engine — it produces a triangle wave whose amplitude
/// and period are derived from the input text. It exists so the seam, the cycle
/// harness, and the host witness can be tested without waiting for a real engine
/// integration.
///
/// The output is deterministic: the same input always produces the same output,
/// which is what the FNV pins require.
///
/// ## Why the text has to reach the samples
///
/// An earlier draft generated `sample_at(pos)` from `pos` alone, so the waveform
/// was a function of position only and *two different texts of the same length
/// produced byte-identical output*. That made the stub useless as a stand-in for
/// an engine — a correctness pin over it would pass for any text at all, which is
/// exactly what a pin is supposed to catch. Every sample now folds in a per-text
/// seed derived from the bytes, so distinct inputs give distinct samples.
pub struct StubSource {
    /// Position within the current synthesis (sample index).
    position: u32,
    /// Total samples produced for the current text.
    total_samples: u32,
    /// Per-text seed folded into every sample, so different text gives different
    /// output even at equal length. Derived from the text's bytes in
    /// [`synthesize`](TtsSource::synthesize).
    seed: u32,
    /// Whether we've hit end of stream.
    eos: bool,
    /// What the last [`pull_frame`](TtsSource::pull_frame) did, for the harness to read.
    last: Option<PullReport>,
}

impl StubSource {
    /// A fresh stub source.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            position: 0,
            total_samples: 0,
            seed: 0,
            eos: true,
            last: None,
        }
    }

    /// Compute the total samples for a text (deterministic: 100 samples per char).
    const fn samples_for_text(text: &str) -> u32 {
        // Deterministic: each character produces 100 samples.
        // This is absurdly slow for real speech but fine for scaffolding.
        text.len() as u32 * 100
    }

    /// Fold the text's bytes into a seed, so the waveform depends on *what* was
    /// synthesized and not only on how long it was.
    ///
    /// A local FNV-1a fold over `&[u8]`, deliberately **not** the checksum module:
    /// this is a waveform parameter, not an output pin, and keeping it here stops a
    /// change to the pin's basis from silently changing every stub sample. Mixing
    /// constants rather than the FNV prime keeps the multiply off the critical path
    /// and spreads the bits.
    const fn seed_for_text(text: &str) -> u32 {
        let bytes = text.as_bytes();
        let mut h: u32 = 0x811C_9DC5;
        // Index loop rather than an iterator: `const fn` may not call
        // `slice::iter` on this toolchain, and the seed is computed once per
        // synthesize() call so the difference is irrelevant.
        let mut i = 0;
        while i < bytes.len() {
            h ^= bytes[i] as u32;
            h = h.wrapping_mul(0x0100_0193);
            h ^= h >> 13;
            i += 1;
        }
        // Never zero: a zero seed would collapse the amplitude term to silence.
        if h == 0 { 1 } else { h }
    }

    /// Generate one sample at position `pos` for a text seeded with `seed`.
    ///
    /// Triangle wave of period 200 samples, amplitude scaled by the seed. The
    /// period is fixed so the waveform keeps its shape; the seed scales the
    /// amplitude, which is what makes two texts of equal length differ.
    const fn sample_at(pos: u32, seed: u32) -> i16 {
        // Triangle wave: period 200 samples, amplitude ±1000.
        let phase = pos % 200;
        let value = if phase < 100 {
            (phase as i32) * 20 - 1000
        } else {
            3000 - (phase as i32) * 20
        };
        // Scale the ±1000 triangle by the seed's low byte: `amp` is in [1, 256],
        // so the output spans [-1004, 1003] at the widest — comfortably inside
        // i16, and never identically zero (amp >= 1 keeps the wave alive).
        let amp = 1 + (seed & 0xFF);
        ((value * (amp as i32)) / 255) as i16
    }
}

impl Default for StubSource {
    fn default() -> Self {
        Self::new()
    }
}

impl TtsSource for StubSource {
    fn feed(&mut self, text: &str) -> Result<(), TtsError> {
        // For the stub, we derive a seed from the text and compute the sample count.
        // We can't store a &str with a lifetime tied to `self`, so the seed carries
        // what the text contributed into every sample instead.
        //
        // NOTE: This is a simplification. A real engine would parse the text,
        // build a phoneme sequence, and synthesize samples incrementally. The stub
        // just counts and generates deterministically from position + seed.
        self.seed = Self::seed_for_text(text);
        self.total_samples = Self::samples_for_text(text);
        self.position = 0;
        self.eos = false;
        self.last = None;
        Ok(())
    }

    fn pull_frame(&mut self, out: &mut [i16]) -> Result<usize, TtsError> {
        if self.eos || self.position >= self.total_samples {
            self.last = Some(PullReport {
                phase: PullPhase::Idle,
                samples: 0,
            });
            return Ok(0);
        }

        let remaining = self.total_samples - self.position;
        let n = remaining.min(out.len() as u32) as usize;

        for i in 0..n {
            out[i] = Self::sample_at(self.position + i as u32, self.seed);
        }

        self.position += n as u32;
        if self.position >= self.total_samples {
            self.eos = true;
        }

        // The stub generates samples on demand rather than synthesizing a sentence into a buffer,
        // so every non-empty pull is a "synthesized" one — there is no drained path to confuse.
        self.last = Some(PullReport {
            phase: PullPhase::Synthesized,
            samples: n,
        });

        Ok(n)
    }

    fn last_pull(&self) -> Option<PullReport> {
        self.last
    }

    fn syntheses(&self) -> Option<u32> {
        // The stub synthesizes on demand: every non-idle pull is one synthesis.
        if self.eos && self.total_samples > 0 {
            Some(1)
        } else if self.total_samples > 0 {
            Some(self.position.div_ceil(1).min(u32::MAX))
        } else {
            None
        }
    }

    fn samples_synthesized(&self) -> Option<u64> {
        // The stub generates on demand and pushes everything it generates, so synthesized == pushed.
        if self.total_samples > 0 {
            Some(u64::from(self.total_samples))
        } else {
            None
        }
    }

    fn is_finished(&self) -> bool {
        // Finished when all fed text has been fully synthesized and drained.
        // Initial/reset state (eos=true, total_samples=0): not finished yet —
        // the caller hasn't fed anything. After feed(), eos becomes false;
        // after draining all samples, eos becomes true again → finished.
        self.eos && self.total_samples > 0
    }

    fn reset(&mut self) {
        self.seed = 0;
        self.position = 0;
        self.total_samples = 0;
        self.eos = true;
        self.last = None;
    }
}

/// The build's active backend, selected by Cargo features.
///
/// Issue #303: the ROM must never be able to report a measurement for an engine
/// it did not run. Exactly one `backend-*` feature may be on per build; if none
/// is, the crate does not compile (see the `compile_error!` below) rather than
/// silently falling back to a stub and printing PASS.
pub trait Backend: 'static {
    /// The backend's name, as it must appear in every log line of a measurement
    /// run — "which engine produced this number" is answerable from the log alone.
    const NAME: &'static str;

    /// Construct a fresh source for this backend.
    fn new_source() -> Self::Source;

    /// The concrete streaming source type this backend drives.
    type Source: TtsSource;
}

/// The stub backend — the scaffold's deterministic synthetic source.
///
/// It is a *named* backend, not an absence of one: selecting it compiles and
/// runs like any other, but its log lines say `backend=stub` so a number
/// produced by it can never be mistaken for an engine measurement (#303).
#[cfg(feature = "backend-stub")]
pub struct StubBackend;

#[cfg(feature = "backend-stub")]
impl Backend for StubBackend {
    const NAME: &'static str = "stub";
    type Source = StubSource;

    fn new_source() -> StubSource {
        StubSource::new()
    }
}

/// The glottis backend — the real engine, wired through the streaming seam
/// (ladder step 3). The placeholder this replaces refused loudly at the seam;
/// [`crate::backend_glottis::GlottisSource`] now synthesizes for real.
///
/// Its chain clock is declared (#304): see [`crate::backend_glottis`].
#[cfg(feature = "backend-glottis")]
pub struct GlottisBackend;

#[cfg(feature = "backend-glottis")]
impl Backend for GlottisBackend {
    const NAME: &'static str = "glottis";
    type Source = crate::backend_glottis::GlottisSource;

    fn new_source() -> Self::Source {
        crate::backend_glottis::GlottisSource::new()
    }
}

/// The SAM backend — table-driven formant synthesis via `sam-lite`.
///
/// Expected to be orders of magnitude cheaper per sample than glottis's
/// 9-resonator cascade. See `backend_sam` for the architecture.
#[cfg(feature = "backend-sam")]
pub struct SamBackend;

#[cfg(feature = "backend-sam")]
impl Backend for SamBackend {
    const NAME: &'static str = "sam";
    type Source = crate::backend_sam::SamSource;

    fn new_source() -> Self::Source {
        crate::backend_sam::SamSource::new()
    }
}

/// Streaming SAM backend: uses `GenericTtsBackend<SamIncrementalRenderer>` for
/// concurrent synthesis and playback. Opt-in via the `backend-sam-streaming`
/// feature flag; the sync `SamBackend` above remains the default.
#[cfg(feature = "backend-sam-streaming")]
pub struct SamStreamingBackend;

#[cfg(feature = "backend-sam-streaming")]
impl Backend for SamStreamingBackend {
    const NAME: &'static str = "sam-streaming";
    type Source = crate::generic_backend::GenericTtsBackend<
        crate::backend_sam_incremental::SamIncrementalRenderer,
    >;

    fn new_source() -> Self::Source {
        use crate::voice_config;
        let config = voice_config::current_voice_config();
        // The factory signature is fn(&str) -> Result<R, TtsError>, but
        // SamIncrementalRenderer::new takes (text, pitch, mouth, throat, speed).
        // We capture the voice config in a closure-like wrapper via a static
        // helper that reads the bake-time defaults.
        crate::generic_backend::GenericTtsBackend::new(
            8192, // ring capacity: 8,192 BYTES (ByteRing counts bytes, not samples)
            sam_streaming_renderer_factory,
        )
    }
}

/// Renderer factory for the streaming SAM backend. Reads voice config from the
/// bake-time defaults (same source as the sync SamBackend).
#[cfg(feature = "backend-sam-streaming")]
fn sam_streaming_renderer_factory(
    text: &str,
) -> Result<crate::backend_sam_incremental::SamIncrementalRenderer, TtsError> {
    let config = crate::voice_config::current_voice_config();
    crate::backend_sam_incremental::SamIncrementalRenderer::new(
        text,
        config.pitch,
        config.mouth,
        config.throat,
        config.speed,
    )
}

// --- The backend-selection guard (#303) -------------------------------------
//
// A build with no `backend-*` feature selected used to link the stub anyway and
// print PASS — a gate that goes green on an engine that was never exercised.
// That failure mode is now a compile error. Exactly one backend may be on; if
// none is, the crate refuses to build. (Two or more is caught by the ROM's
// `const _: ()` asserts in main.rs, which name both features.)

#[cfg(not(any(
    feature = "backend-stub",
    feature = "backend-glottis",
    feature = "backend-mbrola",
    feature = "backend-sam"
)))]
compile_error!(
    "tts_bench: no TTS backend selected. Build with exactly one of \
     --features backend-stub (the scaffold's synthetic source), or an engine \
     feature such as backend-glottis / backend-sam / backend-mbrola. An \
     unselected build must not silently run the stub and report PASS (#303)."
);

/// Drive synthesis into a buffer, returning the total samples produced.
///
/// **Deprecated**: this batch-shaped helper is retained only for backward
/// compatibility during the #302 transition. New code should use the streaming
/// seam directly: call [`feed`](TtsSource::feed) with text chunks, then drain via
/// [`pull_frame`](TtsSource::pull_frame) in a loop gated by
/// [`is_finished`](TtsSource::is_finished). See [`DESIGNS.md`](../DESIGNS.md) §1
/// for the rationale.
///
/// This function calls [`feed`](TtsSource::feed) once then drains via
/// [`pull_frame`](TtsSource::pull_frame) until the buffer is full or synthesis
/// finishes. It cannot express incremental feeding or backpressure.
#[deprecated(
    since = "0.1.0",
    note = "use streaming feed/pull/is_finished directly; see DESIGNS.md §1"
)]
pub fn synthesize_to_buffer(
    source: &mut impl TtsSource,
    text: &str,
    buffer: &mut [i16],
) -> Result<usize, TtsError> {
    source.reset();
    source.feed(text)?;

    let mut written = 0;
    loop {
        if source.is_finished() {
            break;
        }
        let space = buffer.len() - written;
        if space == 0 {
            break;
        }
        let n = source.pull_frame(&mut buffer[written..])?;
        if n == 0 && source.is_finished() {
            break;
        }
        written += n;
    }

    Ok(written)
}

// --- Ladder step 6: DSP cost attribution --------------------------------------
//
// The vendored engine counts samples and frames but cannot read a cycle counter — it is `no_std`
// and knows nothing about the GBA's timers. So the split happens here: the caller brackets an
// utterance with its own counter, and these counts say how to divide what it measured.
//
// Only present under `dsp-counters`. A shipped build carries none of this.
#[cfg(feature = "dsp-counters")]
mod dsp_counters {
    use core::cell::UnsafeCell;

    /// What the last synthesis said about where its cycles went.
    #[derive(Default, Clone, Copy)]
    pub struct DspSplit {
        /// Samples synthesized — the denominator.
        pub samples: u64,
        /// Frame (float-update) boundaries taken.
        pub frames: u64,
        /// Observed frame period in samples. Expected ~32; a different number means the per-frame
        /// cost estimate is misattributed and any split built on it should not be trusted.
        pub frame_period: u64,
    }

    // SAFETY: single-threaded by construction — the ROM has no threads, and the host witness runs
    // one synthesis at a time. `UnsafeCell` needs an explicit `Sync` impl to sit in a `static`.
    struct SingleThreaded(UnsafeCell<Option<DspSplit>>);
    unsafe impl Sync for SingleThreaded {}

    static LAST: SingleThreaded = SingleThreaded(UnsafeCell::new(None));

    /// Record what a synthesis reported. Called from the backend after each sentence.
    pub fn record(samples: u64, frames: u64, frame_period: u64) {
        unsafe {
            *LAST.0.get() = Some(DspSplit {
                samples,
                frames,
                frame_period,
            });
        }
    }

    /// The most recent synthesis's split, if one has run.
    pub fn last() -> Option<DspSplit> {
        // `*ptr` on an `Option<DspSplit>` copies it because DspSplit is Copy; `.copied()` is for
        // `Option<&T>` and does not apply here.
        let v: &Option<DspSplit> = unsafe { &*LAST.0.get() };
        *v
    }
}

#[cfg(feature = "dsp-counters")]
pub use dsp_counters::{last as dsp_split_last, record as record_dsp_counters};

#[cfg(test)]
mod tests {
    use super::*;

    /// Helper: drain all samples from a source into a Vec using the streaming API.
    #[allow(dead_code)]
    fn drain_all(source: &mut StubSource) -> Vec<i16> {
        let mut out = Vec::new();
        let mut buf = [0i16; 512];
        loop {
            if source.is_finished() {
                break;
            }
            match source.pull_frame(&mut buf).unwrap() {
                0 => {
                    // Nothing ready right now; for the stub this means done.
                    if source.is_finished() {
                        break;
                    }
                }
                n => out.extend_from_slice(&buf[..n]),
            }
        }
        out
    }

    #[test]
    fn stub_source_deterministic_streaming() {
        let text = "hello";

        let mut source1 = StubSource::new();
        source1.feed(text).unwrap();
        let samples1 = drain_all(&mut source1);

        let mut source2 = StubSource::new();
        source2.feed(text).unwrap();
        let samples2 = drain_all(&mut source2);

        assert_eq!(samples1, samples2);
    }

    #[test]
    fn stub_source_sample_count_streaming() {
        let mut source = StubSource::new();
        source.feed("abc").unwrap(); // 3 chars → 300 samples
        let samples = drain_all(&mut source);
        assert_eq!(samples.len(), 300);
    }

    #[test]
    fn stub_source_reset_streaming() {
        let mut source = StubSource::new();
        source.feed("test").unwrap();
        let _ = drain_all(&mut source);
        source.reset();

        // After reset, is_finished should be false (initial empty state).
        assert!(!source.is_finished());

        // pull_frame should return 0 in initial state.
        let mut buf = [0i16; 100];
        let n = source.pull_frame(&mut buf).unwrap();
        assert_eq!(n, 0);
    }

    #[test]
    fn stub_source_is_finished_tracking() {
        let mut source = StubSource::new();

        // Initial state: not finished (never fed).
        assert!(!source.is_finished());

        // After feed but before drain: not finished.
        source.feed("hi").unwrap();
        assert!(!source.is_finished());

        // Partial drain: still not finished.
        let mut buf = [0i16; 50];
        let n = source.pull_frame(&mut buf).unwrap();
        assert!(n > 0);
        assert!(!source.is_finished());

        // Drain everything: now finished.
        let samples = drain_all(&mut source);
        assert!(samples.len() + n as usize == 200); // "hi" = 2 chars * 100
        assert!(source.is_finished());
    }

    #[test]
    fn synthesize_to_buffer_deprecated_compat() {
        // Verify the deprecated helper still works for backward compat.
        let mut source = StubSource::new();
        let text = "hello world"; // 11 chars → 1100 samples
        let mut buf = [0i16; 500]; // Only room for 500

        #[allow(deprecated)]
        let n = synthesize_to_buffer(&mut source, text, &mut buf).unwrap();
        assert_eq!(n, 500); // Filled the buffer, didn't overflow
    }
}
