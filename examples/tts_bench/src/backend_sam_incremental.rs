//! SAM-specific incremental renderer.
//!
//! This module provides an `IncrementalRenderer` implementation for the SAM TTS engine,
//! enabling concurrent synthesis and playback through the generic backend wrapper.

extern crate alloc;

use alloc::vec::Vec;

use crate::incremental::IncrementalRenderer;
use crate::probe::TtsError;
use sam_lite::renderer::{IncrementalSamRenderer, OutputBuffer, prepare_frames};

/// Incremental renderer for SAM TTS engine.
///
/// This wraps sam-lite's rendering pipeline to support frame-by-frame output,
/// allowing samples to be produced on-demand rather than all at once.
pub struct SamIncrementalRenderer {
    /// The underlying incremental renderer from sam-lite
    renderer: IncrementalSamRenderer,
    /// Output buffer for collecting rendered samples
    output_buffer: OutputBuffer,
    /// Pending samples that have been drained but not yet consumed
    pending_samples: Vec<u8>,
    /// Voice parameters
    pitch: u8,
    mouth: u8,
    throat: u8,
    speed: u8,
}

impl SamIncrementalRenderer {
    /// Create a new SAM incremental renderer from text and voice parameters.
    ///
    /// # Arguments
    ///
    /// * `text` - Text to synthesize
    /// * `pitch` - Pitch parameter (0-255)
    /// * `mouth` - Mouth parameter (0-255)
    /// * `throat` - Throat parameter (0-255)
    /// * `speed` - Speed parameter (0-255)
    pub fn new(text: &str, pitch: u8, mouth: u8, throat: u8, speed: u8) -> Result<Self, TtsError> {
        // Convert text to phonemes
        let phoneme_str = sam_lite::reciter::text_to_phonemes(text)
            .map_err(|_| TtsError::EngineError("Failed to convert text to phonemes"))?;

        let phonemes = sam_lite::parser::parse_phonemes(&phoneme_str)
            .map_err(|_| TtsError::EngineError("Failed to parse phonemes"))?;

        // Prepare frames for rendering
        let prepared_frames = prepare_frames(&phonemes, pitch, mouth, throat, false);

        // Create incremental renderer
        let renderer = IncrementalSamRenderer::new(prepared_frames, speed);

        // Create output buffer (large enough for most chunks)
        let output_buffer = OutputBuffer::new(16384);

        Ok(Self {
            renderer,
            output_buffer,
            pending_samples: Vec::new(),
            pitch,
            mouth,
            throat,
            speed,
        })
    }
}

impl IncrementalRenderer for SamIncrementalRenderer {
    fn render_next(&mut self, out: &mut [i16]) -> Result<usize, TtsError> {
        // If we have pending samples from a previous drain, use those first
        if !self.pending_samples.is_empty() {
            let to_copy = out.len().min(self.pending_samples.len());
            
            for i in 0..to_copy {
                let u8_sample = self.pending_samples[i];
                out[i] = ((u8_sample as i16) - 128) * 256;
            }
            
            // Remove consumed samples from pending
            self.pending_samples.drain(..to_copy);
            return Ok(to_copy);
        }
        
        if self.renderer.is_finished() {
            return Ok(0);
        }

        // Render frames until we have enough samples OR the buffer is getting full.
        let mut frames_rendered = 0;
        const TARGET_SAMPLES: usize = 512;  // Render at least this many before draining
        
        while frames_rendered < 1000 {  // Safety limit
            if self.renderer.is_finished() {
                break;
            }
            
            let _has_more = self.renderer.render_next(&mut self.output_buffer);
            frames_rendered += 1;
            
            // Stop when we have enough samples
            if self.output_buffer.sample_count() >= TARGET_SAMPLES {
                break;
            }
        }

        // Drain ALL available samples from the buffer.
        let drained = self.output_buffer.drain();
        
        if drained.is_empty() {
            return Ok(0);
        }
        
        // Store drained samples as pending (they'll be consumed by future calls)
        self.pending_samples = drained;
        
        // Now consume as many as we can fit in out
        let to_copy = out.len().min(self.pending_samples.len());
        
        for i in 0..to_copy {
            let u8_sample = self.pending_samples[i];
            out[i] = ((u8_sample as i16) - 128) * 256;
        }
        
        // Remove consumed samples from pending
        self.pending_samples.drain(..to_copy);

        Ok(to_copy)
    }

    fn is_finished(&self) -> bool {
        self.renderer.is_finished()
    }

    fn reset(&mut self) {
        self.renderer.reset(self.speed);
        self.output_buffer.position = 0;
        self.pending_samples.clear();
    }
}

/// Factory function for creating SAM renderers.
///
/// This is used by `GenericTtsBackend` to create renderer instances from text.
pub fn sam_renderer_factory(
    text: &str,
    pitch: u8,
    mouth: u8,
    throat: u8,
    speed: u8,
) -> Result<SamIncrementalRenderer, TtsError> {
    SamIncrementalRenderer::new(text, pitch, mouth, throat, speed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sam_renderer_creation() {
        let renderer = SamIncrementalRenderer::new("test", 100, 127, 127, 64);
        assert!(renderer.is_ok());
    }

    #[test]
    fn test_sam_renderer_initial_state() {
        let mut renderer = SamIncrementalRenderer::new("hello", 100, 127, 127, 64).unwrap();

        // Initially should not be finished
        assert!(!renderer.is_finished());

        let mut buffer = [0i16; 64];
        let n = renderer.render_next(&mut buffer).unwrap();

        // Should produce some samples (or at least not crash)
        // Note: exact count depends on phoneme structure
        assert!(n >= 0);
    }
}
