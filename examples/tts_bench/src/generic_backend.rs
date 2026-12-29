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

#[cfg(target_arch = "arm")]
extern crate agb;

use alloc::string::String;
use alloc::vec::Vec;

use crate::incremental::IncrementalRenderer;
use crate::probe::{TtsError, TtsSource};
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
        }
    }

    /// Start synthesizing the next queued chunk of text.
    ///
    /// Returns true if a new renderer was started, false if the queue is empty.
    fn start_next_chunk(&mut self) -> Result<bool, TtsError> {
        #[cfg(target_arch = "arm")]
        agb::println!("[tts-bench] generic_backend: start_next_chunk() ENTER");

        if let Some(text) = self.pending_text.first() {
            #[cfg(target_arch = "arm")]
            agb::println!(
                "[tts-bench] generic_backend: [CHUNK] Got text from queue (len={})",
                text.len()
            );
            let text = text.clone();
            self.pending_text.remove(0);

            #[cfg(target_arch = "arm")]
            agb::println!("[tts-bench] generic_backend: [CHUNK] Calling renderer_factory...");
            // Create a new renderer for this chunk
            self.current_renderer = Some((self.renderer_factory)(&text)?);
            #[cfg(target_arch = "arm")]
            agb::println!("[tts-bench] generic_backend: [CHUNK] Renderer created successfully");

            #[cfg(target_arch = "arm")]
            agb::println!("[tts-bench] generic_backend: start_next_chunk() returning Ok(true)");
            Ok(true)
        } else {
            #[cfg(target_arch = "arm")]
            agb::println!(
                "[tts-bench] generic_backend: [CHUNK] No pending text, returning Ok(false)"
            );
            Ok(false)
        }
    }

    /// Render one frame from the current renderer into the ring buffer.
    ///
    /// Returns the number of samples rendered (0 if finished or no active renderer).
    fn render_frame(&mut self) -> Result<usize, TtsError> {
        #[cfg(target_arch = "arm")]
        agb::println!("[tts-bench] generic_backend: render_frame() ENTER");

        if let Some(ref mut renderer) = self.current_renderer {
            #[cfg(target_arch = "arm")]
            agb::println!(
                "[tts-bench] generic_backend: Have active renderer, calling render_next()..."
            );

            // Render into a temporary buffer, then write to ring
            let mut temp_buf = [0i16; crate::incremental::DEFAULT_FRAME_SIZE];

            #[cfg(target_arch = "arm")]
            agb::println!(
                "[tts-bench] generic_backend: [RENDER] Before render_next(), SP check..."
            );
            let n = renderer.render_next(&mut temp_buf)?;
            #[cfg(target_arch = "arm")]
            agb::println!(
                "[tts-bench] generic_backend: [RENDER] After render_next(), got {} samples",
                n
            );

            if n > 0 {
                #[cfg(target_arch = "arm")]
                agb::println!(
                    "[tts-bench] generic_backend: [RENDER] Writing {} samples to ring...",
                    n
                );
                self.ring.write(&temp_buf[..n]);
                #[cfg(target_arch = "arm")]
                agb::println!(
                    "[tts-bench] generic_backend: [RENDER] Write complete, ring available={}",
                    self.ring.available()
                );
            }

            // Check if this renderer is done
            if renderer.is_finished() {
                #[cfg(target_arch = "arm")]
                agb::println!("[tts-bench] generic_backend: [RENDER] Renderer finished, clearing");
                self.current_renderer = None;
            }

            #[cfg(target_arch = "arm")]
            agb::println!(
                "[tts-bench] generic_backend: render_frame() returning Ok({})",
                n
            );
            Ok(n)
        } else {
            #[cfg(target_arch = "arm")]
            agb::println!(
                "[tts-bench] generic_backend: render_frame() NO RENDERER, returning Ok(0)"
            );
            Ok(0)
        }
    }

    /// Ensure we have an active renderer, starting one if needed.
    fn ensure_active_renderer(&mut self) -> Result<(), TtsError> {
        #[cfg(target_arch = "arm")]
        agb::println!("[tts-bench] generic_backend: ensure_active_renderer() ENTER");

        if self.current_renderer.is_none() && !self.pending_text.is_empty() {
            #[cfg(target_arch = "arm")]
            agb::println!(
                "[tts-bench] generic_backend: No renderer but have pending text, starting chunk..."
            );
            self.start_next_chunk()?;
            #[cfg(target_arch = "arm")]
            agb::println!("[tts-bench] generic_backend: start_next_chunk() returned");
        } else if self.current_renderer.is_some() {
            #[cfg(target_arch = "arm")]
            agb::println!("[tts-bench] generic_backend: Already have active renderer");
        } else {
            #[cfg(target_arch = "arm")]
            agb::println!("[tts-bench] generic_backend: No renderer and no pending text");
        }

        // If no renderer and no pending text, we're done
        if self.current_renderer.is_none() && self.pending_text.is_empty() {
            #[cfg(target_arch = "arm")]
            agb::println!("[tts-bench] generic_backend: Setting finished=true");
            self.finished = true;
        }

        #[cfg(target_arch = "arm")]
        agb::println!("[tts-bench] generic_backend: ensure_active_renderer() EXIT");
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
        // INSTRUMENTATION: Track entry to pull_frame
        #[cfg(target_arch = "arm")]
        agb::println!("[tts-bench] generic_backend: pull_frame() ENTER");

        #[cfg(target_arch = "arm")]
        let sp_entry: u32;
        #[cfg(target_arch = "arm")]
        unsafe {
            core::arch::asm!("mov {0}, sp", out(reg) sp_entry);
        }
        #[cfg(target_arch = "arm")]
        agb::println!(
            "[tts-bench] generic_backend: [SP] Entry: 0x{:08X}",
            sp_entry
        );

        // If ring has data, drain it first
        if !self.ring.is_empty() {
            #[cfg(target_arch = "arm")]
            agb::println!(
                "[tts-bench] generic_backend: Ring has {} samples, draining",
                self.ring.available()
            );
            let n = self.ring.read(out);
            #[cfg(target_arch = "arm")]
            agb::println!(
                "[tts-bench] generic_backend: Drained {} samples, returning Ok({})",
                n,
                n
            );
            return Ok(n);
        }

        #[cfg(target_arch = "arm")]
        agb::println!("[tts-bench] generic_backend: Ring empty, need to render");

        // Ring empty: try to render more data
        #[cfg(target_arch = "arm")]
        agb::println!("[tts-bench] generic_backend: Calling ensure_active_renderer()...");
        self.ensure_active_renderer()?;
        #[cfg(target_arch = "arm")]
        agb::println!("[tts-bench] generic_backend: ensure_active_renderer() returned");

        if self.finished {
            #[cfg(target_arch = "arm")]
            agb::println!("[tts-bench] generic_backend: finished=true, returning Ok(0)");
            return Ok(0);
        }

        #[cfg(target_arch = "arm")]
        agb::println!("[tts-bench] generic_backend: finished=false, entering render loop");

        // Render frames until ring has enough data or we're done
        let mut total_rendered = 0;
        let mut iteration = 0;
        while self.ring.free_space() >= crate::incremental::MIN_FRAME_SIZE && !self.finished {
            iteration += 1;
            #[cfg(target_arch = "arm")]
            agb::println!(
                "[tts-bench] generic_backend: [LOOP-{}] free_space={}, calling render_frame()...",
                iteration,
                self.ring.free_space()
            );

            let rendered = self.render_frame()?;
            #[cfg(target_arch = "arm")]
            agb::println!(
                "[tts-bench] generic_backend: [LOOP-{}] render_frame() returned {}",
                iteration,
                rendered
            );

            if rendered == 0 {
                #[cfg(target_arch = "arm")]
                agb::println!(
                    "[tts-bench] generic_backend: [LOOP-{}] rendered=0, breaking",
                    iteration
                );
                break;
            }
            total_rendered += rendered;

            // If we've rendered enough, stop early to reduce latency
            if total_rendered >= out.len() / 2 {
                #[cfg(target_arch = "arm")]
                agb::println!(
                    "[tts-bench] generic_backend: [LOOP-{}] total_rendered={} >= {}/2, breaking",
                    iteration,
                    total_rendered,
                    out.len()
                );
                break;
            }
        }

        #[cfg(target_arch = "arm")]
        agb::println!(
            "[tts-bench] generic_backend: Render loop done after {} iterations, total_rendered={}",
            iteration,
            total_rendered
        );

        // Drain from ring to output
        #[cfg(target_arch = "arm")]
        agb::println!(
            "[tts-bench] generic_backend: Draining from ring (available={})...",
            self.ring.available()
        );
        let n = self.ring.read(out);
        #[cfg(target_arch = "arm")]
        agb::println!("[tts-bench] generic_backend: Returning Ok({})", n);

        Ok(n)
    }

    fn is_finished(&self) -> bool {
        self.finished && self.ring.is_empty() && self.pending_text.is_empty()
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
