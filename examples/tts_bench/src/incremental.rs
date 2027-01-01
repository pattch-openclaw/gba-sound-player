//! Incremental rendering trait for TTS engines.
//!
//! This module defines a generic interface for TTS engines that support incremental,
//! frame-by-frame rendering. This enables concurrent synthesis and playback by allowing
//! the engine to produce samples on-demand rather than synthesizing entire chunks at once.
//!
//! ## Design Principles
//!
//! - **Generic**: Works with any TTS engine (SAM, Glottis, future engines)
//! - **Incremental**: Produces small batches of samples per call (not whole sentences)
//! - **Stateful**: Maintains rendering state between calls
//! - **Backward-compatible**: Engines can implement this without breaking existing APIs
//!
//! ## Usage Pattern
//!
//! ```ignore
//! let mut renderer = MyTtsRenderer::new(text, config)?;
//! let mut ring = TtsRingBuffer::new(CAPACITY);
//!
//! loop {
//!     if renderer.is_finished() {
//!         break;
//!     }
//!     
//!     // Render one frame (or small batch) of samples
//!     let mut samples = [0i16; FRAME_SIZE];
//!     let n = renderer.render_next(&mut samples)?;
//!     
//!     if n > 0 {
//!         ring.write(&samples[..n]);
//!     }
//! }
//! ```

use crate::probe::TtsError;

/// Trait for TTS engines that support incremental rendering.
///
/// Implementors should maintain all necessary state to resume rendering from where
/// they left off on each call to `render_next`. The trait is designed to be called
/// repeatedly in a loop until `is_finished` returns true.
pub trait IncrementalRenderer {
    /// Render the next batch of samples into the output buffer.
    ///
    /// # Arguments
    ///
    /// * `out` - Output buffer to write samples into. Must be at least `FRAME_SIZE` samples.
    ///
    /// # Returns
    ///
    /// * `Ok(n)` where `n` is the number of samples written (may be less than `out.len()`
    ///   if fewer are available, or 0 if rendering is complete)
    /// * `Err(TtsError)` if synthesis fails
    ///
    /// # Behavior
    ///
    /// - Each call should produce a small, fixed-size batch of samples (e.g., 5-512 samples)
    /// - The method should be non-blocking and return quickly
    /// - Calling this after `is_finished()` returns true should return `Ok(0)`
    fn render_next(&mut self, out: &mut [i16]) -> Result<usize, TtsError>;

    /// F0 leg 5 (TTS_PLAN.md): render the next batch as **FIFO bytes**
    /// (silence-centered two's-complement bytes — what the sound FIFO takes
    /// verbatim), killing the u8→i16→u8 round trip for producers that
    /// override this natively.
    ///
    /// The default is the honest fallback — render through
    /// [`render_next`](Self::render_next) and narrow with the pinned
    /// [`gba_playback::playback::fifo_byte`]. The SAM renderer overrides this
    /// with its native byte path (u8 `^ 0x80`, exhaustively equal to the
    /// default's composite — see `backend_sam_incremental`'s tests); anything
    /// else inherits correctness, not speed.
    fn render_next_bytes(&mut self, out: &mut [u8]) -> Result<usize, TtsError> {
        let mut tmp = [0i16; DEFAULT_FRAME_SIZE];
        let want = out.len().min(DEFAULT_FRAME_SIZE);
        let n = self.render_next(&mut tmp[..want])?;
        for (o, &s) in out.iter_mut().zip(tmp[..n].iter()) {
            *o = gba_playback::playback::fifo_byte(i32::from(s));
        }
        Ok(n)
    }

    /// Check if rendering is complete.
    ///
    /// Returns true when all input text has been fully synthesized and no more
    /// samples will be produced by `render_next`.
    fn is_finished(&self) -> bool;

    /// Reset the renderer to its initial state for re-synthesis.
    ///
    /// Clears any internal buffers and resets to the beginning. After reset,
    /// `is_finished` returns false and `render_next` can be called again.
    fn reset(&mut self);
}

/// Standard frame size for incremental rendering.
///
/// This is a reasonable default that balances:
/// - Latency: Small enough for responsive playback
/// - Efficiency: Large enough to amortize function call overhead
/// - Memory: Fits comfortably in cache and ring buffers
pub const DEFAULT_FRAME_SIZE: usize = 64;

/// Minimum frame size supported by most TTS engines.
pub const MIN_FRAME_SIZE: usize = 5;

/// Maximum recommended frame size for incremental rendering.
///
/// Larger frames reduce overhead but increase latency and memory pressure.
pub const MAX_FRAME_SIZE: usize = 512;

#[cfg(test)]
mod tests {
    use super::*;

    // Mock renderer for testing the trait
    struct MockRenderer {
        samples_remaining: usize,
        current_sample: i16,
        /// Initial state, restored by `reset()`. The trait contract is
        /// *re-render this utterance from the beginning* — the whole reason
        /// `test_reset` exists — so the mock must honor it (it used to
        /// hardcode a fresh 100-sample utterance, which pins the mock's
        /// sloppiness instead of the contract).
        init_remaining: usize,
        init_sample: i16,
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
            self.samples_remaining = self.init_remaining;
            self.current_sample = self.init_sample;
        }
    }

    #[test]
    fn test_mock_renderer() {
        let mut renderer = MockRenderer {
            samples_remaining: 10,
            current_sample: 0,
            init_remaining: 10,
            init_sample: 0,
        };

        let mut buffer = [0i16; 5];

        // First render
        let n = renderer.render_next(&mut buffer).unwrap();
        assert_eq!(n, 5);
        assert_eq!(buffer, [0, 1, 2, 3, 4]);
        assert!(!renderer.is_finished());

        // Second render
        let n = renderer.render_next(&mut buffer).unwrap();
        assert_eq!(n, 5);
        assert_eq!(buffer, [5, 6, 7, 8, 9]);

        // Should be finished now
        assert!(renderer.is_finished());

        // Rendering after finish should return 0
        let n = renderer.render_next(&mut buffer).unwrap();
        assert_eq!(n, 0);
    }

    #[test]
    fn test_reset() {
        let mut renderer = MockRenderer {
            samples_remaining: 3,
            current_sample: 100,
            init_remaining: 3,
            init_sample: 100,
        };

        let mut buffer = [0i16; 5];

        // Render all samples
        renderer.render_next(&mut buffer).unwrap();
        assert!(renderer.is_finished());

        // Reset and render again
        renderer.reset();
        assert!(!renderer.is_finished());

        let n = renderer.render_next(&mut buffer).unwrap();
        assert_eq!(n, 3);
        assert_eq!(buffer[..3], [100, 101, 102]);
    }

    #[test]
    fn test_frame_size_constants() {
        assert!(MIN_FRAME_SIZE <= DEFAULT_FRAME_SIZE);
        assert!(DEFAULT_FRAME_SIZE <= MAX_FRAME_SIZE);
        assert!(MIN_FRAME_SIZE > 0);
        assert!(MAX_FRAME_SIZE > 0);
    }
}
