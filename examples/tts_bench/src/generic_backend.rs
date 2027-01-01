//! Generic TTS backend wrapper for incremental rendering.
//!
//! This module provides a generic implementation of `TtsSource` that works with any
//! TTS engine implementing the `IncrementalRenderer` trait. This enables concurrent
//! synthesis and playback across all backends without duplicating logic.
//!
//! ## Architecture
//!
//! The wrapper manages:
//! - A ring buffer for streaming samples from synthesis to playback
//! - Text queueing and chunk splitting
//! - Incremental rendering state machine
//! - End-of-stream detection
//!
//! ## Usage
//!
//! ```ignore
//! use tts_bench::generic_backend::GenericTtsBackend;
//! use my_tts_engine::MyRenderer;
//!
//! type MyBackend = GenericTtsBackend<MyRenderer>;
//! let mut backend = MyBackend::new(ring_capacity);
//! backend.feed("Hello world")?;
//!
//! // In playback loop:
//! let mut samples = [0i16; 512];
//! let n = backend.pull_frame(&mut samples)?;
//! ```

extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;

use crate::byte_ring::ByteRing;
use crate::incremental::IncrementalRenderer;
use crate::probe::{PullPhase, PullReport, TtsError, TtsSource};
use crate::split;

/// Generic TTS backend that wraps any incremental renderer.
///
/// This implements `TtsSource` by delegating to the underlying renderer's
/// `IncrementalRenderer` implementation, managing a ring buffer for streaming,
/// and handling text queueing and chunk splitting.
pub struct GenericTtsBackend<R: IncrementalRenderer> {
    /// Ring carrying **FIFO bytes** since F0 leg 5 (TTS_PLAN.md): the old
    /// i16 ring forced a widen out of the renderer and a narrow at the FIFO
    /// bridge — ~120 c/sample of pure format churn (leg 1). One byte per
    /// mono sample, so capacity in bytes == capacity in samples.
    ring: ByteRing,

    /// Queue of text chunks waiting to be synthesized.
    pending_text: Vec<String>,

    /// The current active renderer (None if no text is being processed).
    current_renderer: Option<R>,

    /// Whether all fed text has been fully synthesized and drained.
    finished: bool,

    /// Factory function to create renderers from text.
    /// This is needed because we need to create new renderer instances for each chunk.
    renderer_factory: fn(&str) -> Result<R, TtsError>,

    /// F0 leg 1 (TTS_PLAN.md): what the **last** `pull_frame` call did, so a
    /// cycle window can be built from the synthesis phase alone. This was
    /// never wired on this backend — the trait's `None` default meant every
    /// "phase-classified" instrument on the SAM streaming arm silently read
    /// its `_` fallback arm, and the F0 probe's first on-target run printed
    /// `synth=0 idle=35` for exactly that. The stub arm has carried a report
    /// since the withdrawn-RTF lesson; now the generic one does too.
    last_pull: Option<PullReport>,

    /// Total samples `render_next` has produced across all chunks — the
    /// denominator a synthesis rate must use (synthesized, not pushed; the
    /// 42×-becomes-123× lesson in `TtsSource::samples_synthesized`).
    synthesized_samples: u64,
}

impl<R: IncrementalRenderer> GenericTtsBackend<R> {
    /// Create a new generic TTS backend with the given ring buffer capacity.
    ///
    /// # Arguments
    ///
    /// * `ring_capacity` - Capacity of the internal ring buffer in samples
    /// * `renderer_factory` - Function to create renderers from text strings
    pub fn new(ring_capacity: usize, renderer_factory: fn(&str) -> Result<R, TtsError>) -> Self {
        Self {
            ring: ByteRing::new(ring_capacity),
            pending_text: Vec::new(),
            current_renderer: None,
            finished: false,
            renderer_factory,
            last_pull: None,
            synthesized_samples: 0,
        }
    }

    /// Start synthesizing the next queued chunk of text.
    ///
    /// Returns true if a new renderer was started, false if the queue is empty.
    fn start_next_chunk(&mut self) -> Result<bool, TtsError> {
        if let Some(text) = self.pending_text.first() {
            let text = text.clone();
            self.pending_text.remove(0);

            // Create a new renderer for this chunk
            self.current_renderer = Some((self.renderer_factory)(&text)?);
            Ok(true)
        } else {
            Ok(false)
        }
    }

    /// Render one frame from the current renderer into the ring buffer.
    ///
    /// Returns the number of samples rendered (0 if finished or no active renderer).
    fn render_frame(&mut self) -> Result<usize, TtsError> {
        if let Some(ref mut renderer) = self.current_renderer {
            // Render into a temporary buffer as FIFO bytes, then queue them.
            // F0 leg 5: bytes end to end — no widen loop anywhere on this
            // path; the sample's only transformation is the renderer's own
            // `x ^ 0x80`, exhaustively equal to the old widen→fifo_byte
            // composite (backend_sam_incremental's test).
            let mut temp_buf = [0u8; crate::incremental::DEFAULT_FRAME_SIZE];
            let n = renderer.render_next_bytes(&mut temp_buf)?;

            if n > 0 {
                self.ring.write(&temp_buf[..n]);
                self.synthesized_samples += n as u64;
            }

            // Check if this renderer is done
            if renderer.is_finished() {
                self.current_renderer = None;
            }

            Ok(n)
        } else {
            Ok(0)
        }
    }

    /// The byte-shaped pull — the one the streaming ROM and the F0 probe
    /// walk drive. Structure is verbatim the historical `pull_frame` (drain
    /// first; render until half a batch; hand over), with the leg-1 phase
    /// taxonomy reporting what each call actually did.
    fn pull_bytes(&mut self, out: &mut [u8]) -> usize {
        // If ring has data, drain it first
        if !self.ring.is_empty() {
            let n = self.ring.read(out);
            self.last_pull = Some(PullReport {
                phase: if n > 0 {
                    PullPhase::Drained
                } else {
                    PullPhase::Idle
                },
                samples: n,
            });
            return n;
        }

        // Ring empty: try to render more data
        if self.ensure_active_renderer().is_err() {
            self.last_pull = Some(PullReport {
                phase: PullPhase::Idle,
                samples: 0,
            });
            return 0;
        }

        if self.finished {
            self.last_pull = Some(PullReport {
                phase: PullPhase::Idle,
                samples: 0,
            });
            return 0;
        }

        // Render frames until ring has enough data or we're done
        let mut total_rendered = 0;
        while self.ring.free_space() >= crate::incremental::MIN_FRAME_SIZE && !self.finished {
            let rendered = match self.render_frame() {
                Ok(n) => n,
                Err(_) => break,
            };

            if rendered == 0 {
                break;
            }
            total_rendered += rendered;

            // If we've rendered enough, stop early to reduce latency
            if total_rendered >= out.len() / 2 {
                break;
            }
        }

        // Drain from ring to output
        let n = self.ring.read(out);

        // A pull that produced new audio is the Synthesized phase — that is
        // what a measured window around it priced. A pull that only moved
        // bytes an earlier call already synthesized is a memory move, and is
        // reported as such (the withdrawn-RTF taxonomy).
        self.last_pull = Some(PullReport {
            phase: if total_rendered > 0 {
                PullPhase::Synthesized
            } else if n > 0 {
                PullPhase::Drained
            } else {
                PullPhase::Idle
            },
            samples: n,
        });

        n
    }

    /// Ensure we have an active renderer, starting one if needed.
    fn ensure_active_renderer(&mut self) -> Result<(), TtsError> {
        if self.current_renderer.is_none() && !self.pending_text.is_empty() {
            self.start_next_chunk()?;
        }

        // If no renderer and no pending text, we're done
        if self.current_renderer.is_none() && self.pending_text.is_empty() {
            self.finished = true;
        }

        Ok(())
    }
}

impl<R: IncrementalRenderer> TtsSource for GenericTtsBackend<R> {
    fn feed(&mut self, text: &str) -> Result<(), TtsError> {
        // Split text into chunks and queue them
        for chunk in split::split_for_synthesis(text) {
            self.pending_text.push(String::from(chunk));
        }

        self.finished = false;
        Ok(())
    }

    fn pull_frame(&mut self, out: &mut [i16]) -> Result<usize, TtsError> {
        // F0 leg 5 compat shape: pull the byte stream and widen it back to
        // the historical sample values — a FIFO byte b is the two's-complement
        // of the old `(x − 128)`, so `b as i8 · 256` reproduces exactly the
        // i16 values this API reported before. Allocates a scratch; this
        // shape exists for the host contract legs and the scaffold, not for
        // the streaming ROM's hot loop (that uses `pull_frame_fifo`).
        let mut tmp = alloc::vec![0u8; out.len()];
        let n = self.pull_frame_fifo(&mut tmp).unwrap_or(0);
        for (o, &b) in out[..n].iter_mut().zip(tmp[..n].iter()) {
            *o = (b as i8) as i16 * 256;
        }
        Ok(n)
    }

    fn pull_frame_fifo(&mut self, out: &mut [u8]) -> Option<usize> {
        Some(self.pull_bytes(out))
    }

    fn is_finished(&self) -> bool {
        self.finished && self.ring.is_empty() && self.pending_text.is_empty()
    }

    fn last_pull(&self) -> Option<PullReport> {
        self.last_pull
    }

    fn samples_synthesized(&self) -> Option<u64> {
        Some(self.synthesized_samples)
    }

    fn reset(&mut self) {
        self.pending_text.clear();
        self.ring.clear();
        self.current_renderer = None;
        self.finished = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    // Mock renderer for testing
    struct MockRenderer {
        samples_remaining: usize,
        current_sample: i16,
    }

    impl IncrementalRenderer for MockRenderer {
        fn render_next(&mut self, out: &mut [i16]) -> Result<usize, TtsError> {
            let to_write = out.len().min(self.samples_remaining);

            for i in 0..to_write {
                out[i] = self.current_sample;
                self.current_sample = self.current_sample.wrapping_add(1);
            }

            self.samples_remaining -= to_write;
            Ok(to_write)
        }

        fn is_finished(&self) -> bool {
            self.samples_remaining == 0
        }

        fn reset(&mut self) {
            self.samples_remaining = 100;
            self.current_sample = 0;
        }
    }

    fn mock_renderer_factory(text: &str) -> Result<MockRenderer, TtsError> {
        // Simple factory: each character produces 10 samples
        Ok(MockRenderer {
            samples_remaining: text.len() * 10,
            current_sample: 0,
        })
    }

    #[test]
    fn test_generic_backend_basic() {
        let mut backend = GenericTtsBackend::new(1024, mock_renderer_factory);

        backend.feed("hi").unwrap();
        assert!(!backend.is_finished());

        let mut output = [0i16; 512];
        let n = backend.pull_frame(&mut output).unwrap();

        // Should have produced some samples (2 chars * 10 samples = 20 total)
        assert!(n > 0);
        assert!(n <= 20);
    }

    #[test]
    fn test_generic_backend_completion() {
        let mut backend = GenericTtsBackend::new(1024, mock_renderer_factory);

        backend.feed("a").unwrap();

        // Drain all samples
        let mut output = [0i16; 512];
        loop {
            let n = backend.pull_frame(&mut output).unwrap();
            if n == 0 {
                break;
            }
        }

        assert!(backend.is_finished());
    }

    #[test]
    fn test_generic_backend_reset() {
        let mut backend = GenericTtsBackend::new(1024, mock_renderer_factory);

        backend.feed("test").unwrap();

        let mut output = [0i16; 512];
        backend.pull_frame(&mut output).unwrap();

        backend.reset();

        assert!(!backend.is_finished());
        assert!(backend.pending_text.is_empty());
        assert!(backend.ring.is_empty());
    }
}
