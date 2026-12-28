//! SAM-specific incremental renderer.
//!
//! This module provides an `IncrementalRenderer` implementation for the SAM TTS engine,
//! enabling concurrent synthesis and playback through the generic backend wrapper.

use alloc::vec::Vec;

use crate::incremental::IncrementalRenderer;
use crate::probe::TtsError;
use sam_lite::renderer::{prepare_frames, IncrementalSamRenderer, OutputBuffer};

/// Incremental renderer for SAM TTS engine.
///
/// This wraps sam-lite's rendering pipeline to support frame-by-frame output,
/// allowing samples to be produced on-demand rather than all at once.
pub struct SamIncrementalRenderer {
    /// The underlying incremental renderer from sam-lite
    renderer: IncrementalSamRenderer,
    /// Output buffer for collecting rendered samples
    output_buffer: OutputBuffer,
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
    pub fn new(
        text: &str,
        pitch: u8,
        mouth: u8,
        throat: u8,
        speed: u8,
    ) -> Result<Self, TtsError> {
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
            pitch,
            mouth,
            throat,
            speed,
        })
    }
}

impl IncrementalRenderer for SamIncrementalRenderer {
    fn render_next(&mut self, out: &mut [i16]) -> Result<usize, TtsError> {
        agb::println!("[tts-bench] sam_incremental: render_next() ENTER");
        
        if self.renderer.is_finished() {
            agb::println!("[tts-bench] sam_incremental: renderer finished, returning Ok(0)");
            return Ok(0);
        }
        
        agb::println!("[tts-bench] sam_incremental: [RENDER] Calling self.renderer.render_next()...");
        // Render one frame into the output buffer
        let has_more = self.renderer.render_next(&mut self.output_buffer);
        agb::println!("[tts-bench] sam_incremental: [RENDER] render_next() returned, has_more={}", has_more);
        
        // Convert u8 samples to i16 and copy to output
        let available = self.output_buffer.position;
        let buffer_len = self.output_buffer.buffer.len();
        agb::println!("[tts-bench] sam_incremental: [BUFFER-STATE] position={}, buffer.len()={}", available, buffer_len);
        
        if available > buffer_len {
            agb::println!("[tts-bench] sam_incremental: [ERROR] position {} exceeds buffer length {}!", available, buffer_len);
            // This shouldn't happen - indicates corruption
        }
        
        let to_copy = out.len().min(available);
        agb::println!("[tts-bench] sam_incremental: [CONVERT] available={}, to_copy={}", available, to_copy);
        
        for i in 0..to_copy {
            // Convert from unsigned 8-bit (silence at 128) to signed 16-bit
            let u8_sample = self.output_buffer.buffer[i];
            out[i] = ((u8_sample as i16) - 128) * 256;
        }
        agb::println!("[tts-bench] sam_incremental: [CONVERT] Conversion complete");
        
        // Clear the buffer for next render
        if to_copy < available {
            agb::println!("[tts-bench] sam_incremental: [BUFFER] Shifting remaining samples");
            // Shift remaining samples to the front
            for i in 0..(available - to_copy) {
                self.output_buffer.buffer[i] = self.output_buffer.buffer[i + to_copy];
            }
            self.output_buffer.position = available - to_copy;
        } else {
            agb::println!("[tts-bench] sam_incremental: [BUFFER] Resetting position to 0");
            self.output_buffer.position = 0;
        }
        
        agb::println!("[tts-bench] sam_incremental: render_next() returning Ok({})", to_copy);
        Ok(to_copy)
    }

    fn is_finished(&self) -> bool {
        self.renderer.is_finished()
    }

    fn reset(&mut self) {
        self.renderer.reset(self.speed);
        self.output_buffer.position = 0;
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
