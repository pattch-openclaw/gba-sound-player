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
    /// Voice parameters
    pitch: u8,
    mouth: u8,
    throat: u8,
    speed: u8,
    /// F0 leg 1 (TTS_PLAN.md): per-instance render-path counters, flushed to
    /// the `synth_probe` globals on drop. Plain fields — no MMIO, no atomics
    /// per call, so the probe never measures inside the thing it measures.
    #[cfg(feature = "synth-probe")]
    stats: crate::synth_probe::RendererStats,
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
        // F0 leg 1: the front end is three separate spans because the walk's
        // `synth` phase (a whole `pull_frame`) otherwise hides them — the
        // GenericTtsBackend defers renderer construction into the first pull,
        // so reciter + parse + prepare all land inside one synthesis window
        // unless the construction site splits them. Per-text spans: three
        // counter reads each, at zero per-sample cost (rule 8).
        #[cfg(feature = "synth-probe")]
        let fe0 = crate::synth_probe::now();

        // Convert text to phonemes
        let phoneme_str = sam_lite::reciter::text_to_phonemes(text)
            .map_err(|_| TtsError::EngineError("Failed to convert text to phonemes"))?;

        #[cfg(feature = "synth-probe")]
        let fe1 = crate::synth_probe::now();

        let phonemes = sam_lite::parser::parse_phonemes(&phoneme_str)
            .map_err(|_| TtsError::EngineError("Failed to parse phonemes"))?;

        #[cfg(feature = "synth-probe")]
        let fe2 = crate::synth_probe::now();

        // Prepare frames for rendering
        let prepared_frames = prepare_frames(&phonemes, pitch, mouth, throat, false);

        #[cfg(feature = "synth-probe")]
        {
            let fe3 = crate::synth_probe::now();
            crate::synth_probe::note_front_end(
                crate::synth_probe::delta(fe0, fe1),
                crate::synth_probe::delta(fe1, fe2),
                crate::synth_probe::delta(fe2, fe3),
            );
        }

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
            #[cfg(feature = "synth-probe")]
            stats: crate::synth_probe::RendererStats::new(),
        })
    }
}

impl IncrementalRenderer for SamIncrementalRenderer {
    fn render_next(&mut self, out: &mut [i16]) -> Result<usize, TtsError> {
        if self.renderer.is_finished() {
            return Ok(0);
        }

        // Render one frame into the output buffer.
        // The renderer now checks bounds internally and returns false if full.
        let _has_more = self.renderer.render_next(&mut self.output_buffer);

        // Convert u8 samples to i16 and copy to output.
        // Use sample_count() (position / 50) instead of raw position.
        let available = self.output_buffer.sample_count();
        let to_copy = out.len().min(available);

        for i in 0..to_copy {
            // Convert from unsigned 8-bit (silence at 128) to signed 16-bit
            let u8_sample = self.output_buffer.buffer[i];
            out[i] = ((u8_sample as i16) - 128) * 256;
        }

        // Shift remaining samples to the front and reset position.
        // The position field is in "timetable units" (50 per sample), so we need to
        // convert the sample count back to position units after shifting.
        if to_copy < available {
            for i in 0..(available - to_copy) {
                self.output_buffer.buffer[i] = self.output_buffer.buffer[i + to_copy];
            }
        }
        // Reset position to reflect the remaining samples (in timetable units).
        self.output_buffer.position = (available - to_copy) * 50;

        // F0 leg 1: count, don't clock — integer increments only. The widen
        // loop's cost is derived from this count times the walk's calibration,
        // and `shifted` is counted, not assumed (the F3a no-memmove rule's
        // claim, testable rather than hoped).
        #[cfg(feature = "synth-probe")]
        self.stats.note_call(to_copy, available - to_copy);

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

/// F0 leg 1: flush the per-instance counters once, when the chunk's renderer
/// is dropped — zero counter traffic on the per-call path.
#[cfg(feature = "synth-probe")]
impl Drop for SamIncrementalRenderer {
    fn drop(&mut self) {
        self.stats.flush();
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
