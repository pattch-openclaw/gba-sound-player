//! The F4 streaming FIFO fold witness (TTS_PLAN.md → "F4 — Byte-exact FIFO
//! parity leg, against a *concurrent* witness").
//!
//! **The fold definition** (one sentence): drive the *real* streaming pipeline
//! — `GenericTtsBackend<SamIncrementalRenderer>`, fed the whole fixture text,
//! pulled through `pull_frame_fifo` until finished — and absorb every byte the
//! drive handed over, in order, into one streaming
//! [`Fnv1a64`](gba_playback::checksum::Fnv1a64). No word split, no
//! whole-period padding, no over-ring refusal: this is criterion 6's identity
//! for the *concurrent* regime, and it is deliberately **not** the sync canon
//! [`fifo_fold`](crate::fifo_witness::fifo_fold) folds. The two canons differ
//! by construction on any multi-word fixture (the sync fold pads each word to
//! whole DMA periods; the streaming stream has no padding at all), and the pin
//! suite carries a leg asserting they differ, so a build can never witness
//! the streaming arm with the sync expectation.
//!
//! **Why driving the backend is the whole witness.** The ROM's byte path is
//! `pull_frame_fifo` → paced push → `RingFeed` → DMA. The F1 ledger laws,
//! folded into the ROM's verdict, prove every byte the drive pulls is booked
//! and handed over exactly once (`pushed + dropped == produced`, `dropped == 0`
//! is a FAIL term); the feeder only ever *inserts* zero-filled periods, which
//! are not pushed bytes and not folded. So a ROM that ends its run with all
//! seven terms green and a fold equal to this witness has proven, in its own
//! artifact, that the bytes it played are the streaming canon — content
//! included, not just bookkeeping. That distinction is the F4-scout lesson: on
//! a frozen (DC-valued) stream every ledger and fold of *bytes* agreed with
//! itself. The fold is over the delivered content; the wrapper≡canon legs in
//! `tests/tts_wrapper_canon_host.rs` are the shape witness.
//!
//! **Construction drift is caught by the gate itself.** This drive duplicates
//! the two numbers of `SamStreamingBackend::new_source` (the 8,192-byte internal
//! ring and the bake-time-voice renderer factory) rather than calling it,
//! because that constructor sits behind the `backend-sam-streaming` feature's
//! probe plumbing while the witness must build under `backend-sam` alone (the
//! per-push fold gate). If the duplication ever diverges from the ROM's real
//! construction, the Makefile-injected expectation stops matching the ROM's
//! own fold and the ROM gate prints `MISMATCH` — the equality is enforced by
//! the artifact under test, not by this comment. The delivered byte *content*
//! is pull-cadence-invariant (the wrapper-vs-canon legs hold it at pulls 64
//! and 512, and the pin suite re-witnesses the fold's invariance), so the
//! choice of pull size here cannot move the fold.

use crate::backend_sam_incremental::SamIncrementalRenderer;
use crate::generic_backend::GenericTtsBackend;
use crate::probe::TtsSource as _;
use alloc::vec;
use gba_playback::checksum::Fnv1a64;

/// Streaming-shape pull cadence duplicated in the module docs; the ROM's own
/// constant lives in `main.rs`.
pub const ROM_PULL_BATCH: usize = 512;

/// The bake-time-voice renderer factory — verbatim `sam_streaming_renderer_factory`
/// (`probe.rs`), duplicated because that one is private behind the streaming
/// feature and the witness must build under `backend-sam` (module docs carry
/// the drift rule: the ROM gate's own fold comparison is the cross-witness).
fn stream_renderer_factory(text: &str) -> Result<SamIncrementalRenderer, crate::probe::TtsError> {
    let config = crate::voice_config::current_voice_config();
    SamIncrementalRenderer::new(
        text,
        config.pitch,
        config.mouth,
        config.throat,
        config.speed,
    )
}

/// What a streaming witness run produced.
#[derive(Debug)]
pub struct StreamFolded {
    /// FNV-1a 64 over every byte the drive handed over, in order.
    pub fold: u64,
    /// Bytes handed over — the same count the ROM's `ring_pushed` reaches when
    /// all its ledger terms are green.
    pub bytes: usize,
    /// `pull_frame_fifo` calls the walk made (0-byte pulls included).
    pub pulls: u32,
}

/// The streaming canon fold of `text` at the ROM's pull cadence.
#[must_use]
pub fn stream_fold(text: &str) -> StreamFolded {
    stream_fold_at(text, ROM_PULL_BATCH)
}

/// [`stream_fold`] at an explicit pull size — the leg that witnesses the
/// fold's cadence-invariance (the property that lets the host fold equal the
/// ROM's, whose pushes are paced by a live DMA consumer and whose pull
/// outcomes differ batch for batch).
///
/// Fails loudly (panics) rather than spinning: a drive that cannot finish
/// within the caps has a defect, and rule 7 of TTS_PLAN.md's test-authoring
/// list says hitting a cap must fail the run, not warn.
#[must_use]
pub fn stream_fold_at(text: &str, pull: usize) -> StreamFolded {
    assert_ne!(pull, 0, "a zero-size pull cannot drain");
    // Construction mirrors `SamStreamingBackend::new_source` (see module docs):
    // 8,192-byte internal ring, bake-time-voice factory, whole text fed at
    // once — `GenericTtsBackend::feed` does the chunk splitting, so the drive
    // shape is the ROM's, not a per-word loop.
    let mut source = GenericTtsBackend::new(8192, stream_renderer_factory);
    source
        .feed(text)
        .unwrap_or_else(|e| panic!("stream_fold: feed({text:?}) failed: {e:?}"));

    let mut fold = Fnv1a64::new();
    let mut out = vec![0u8; pull];
    let mut bytes = 0usize;
    let mut pulls = 0u32;
    // Corpus at the ROM cadence is ~9k pulls; the caps are two orders of
    // magnitude clear of any fixture, so they only ever fire on a stall.
    const PULL_CAP: u32 = 2_000_000;
    let mut zero_streak = 0u32;
    loop {
        if source.is_finished() {
            break;
        }
        pulls += 1;
        assert!(pulls < PULL_CAP, "stream_fold: pull cap {PULL_CAP} hit");
        let n = source
            .pull_frame_fifo(&mut out)
            .expect("stream_fold: backend lost its native byte path");
        if n == 0 {
            // Transient by contract (`Ok(0)` is "nothing this instant", the
            // #369 lesson); a *streak* of them with the source unfinished is
            // the stall the caps exist for.
            zero_streak += 1;
            assert!(
                zero_streak < 10_000,
                "stream_fold: 10,000 zero pulls with the source unfinished (bytes={bytes})"
            );
            continue;
        }
        zero_streak = 0;
        fold.update(&out[..n]);
        bytes += n;
    }
    StreamFolded {
        fold: fold.finish(),
        bytes,
        pulls,
    }
}
