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

use crate::incremental::IncrementalRenderer;
use crate::probe::{PullPhase, PullReport, TtsError, TtsSource};
use crate::ring_buffer::TtsRingBuffer;
use crate::split;

/// Generic TTS backend that wraps any incremental renderer.
///
/// This implements `TtsSource` by delegating to the underlying renderer's
/// `IncrementalRenderer` implementation, managing a ring buffer for streaming,
/// and handling text queueing and chunk splitting.
pub struct GenericTtsBackend<R: IncrementalRenderer> {
    /// Ring buffer for streaming samples from synthesis to playback.
    ring: TtsRingBuffer,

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
            ring: TtsRingBuffer::new(ring_capacity),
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
            // Render into a temporary buffer, then write to ring
            let mut temp_buf = [0i16; crate::incremental::DEFAULT_FRAME_SIZE];
            let n = renderer.render_next(&mut temp_buf)?;

            if n > 0 {
                self.ring.write(&temp_buf[..n]);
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
            return Ok(n);
        }

        // Ring empty: try to render more data
        self.ensure_active_renderer()?;

        if self.finished {
            self.last_pull = Some(PullReport {
                phase: PullPhase::Idle,
                samples: 0,
            });
            return Ok(0);
        }

        // Render frames until ring has enough data or we're done
        let mut total_rendered = 0;
        while self.ring.free_space() >= crate::incremental::MIN_FRAME_SIZE && !self.finished {
            let rendered = self.render_frame()?;

            if rendered == 0 {
                break;
            }
            total_rendered += rendered;
            self.synthesized_samples += rendered as u64;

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

        Ok(n)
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
