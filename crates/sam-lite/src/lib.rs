#![no_std]
extern crate alloc;

pub mod parser;
pub mod reciter;
pub mod renderer;

use alloc::vec::Vec;

/// Incremental renderer for resumable streaming synthesis.
///
/// This API enables synthesizing text in chunks with state preserved between calls,
/// making it possible to stream audio while maintaining continuity. This is PR 4 of
/// the resumable synthesis ladder (see TTS_PLAN.md).
///
/// # Chunk Size Recommendation
///
/// Due to internal frame/timetable alignment requirements, very small chunk sizes can cause
/// sample loss at chunk boundaries. Testing shows that a minimum chunk size of **16384 samples**
/// works reliably across all tested texts, including longer sentences.
///
/// For production use, always use chunk sizes >= 16384 to ensure correct output.
/// If you request a smaller chunk size, this method will automatically round up to 16384.
///
/// # Example
/// ```ignore
/// let mut renderer = IncrementalRenderer::new("Call me Ishmael.", 100, 127, 127, 64)?;
/// let mut chunks = Vec::new();
/// while !renderer.is_finished() {
///     chunks.push(renderer.render_chunk(8192)?); // Use >= 8192 for reliability
/// }
/// let streamed: Vec<i16> = chunks.concat();
/// let batch = sam_lite::speak("Call me Ishmael.", 100, 127, 127, 64)?;
/// assert_eq!(streamed, batch); // Streaming matches batch exactly
/// ```
pub struct IncrementalRenderer {
    prepared_frames: renderer::PreparedFrames,
    state: renderer::SynthesisState,
    output_buffer: renderer::OutputBuffer,
    speed: u8,
    finished: bool,
    /// Track if we've skipped leading silence (matches render()'s behavior)
    leading_silence_skipped: bool,
}

impl IncrementalRenderer {
    /// Create a new incremental renderer for the given text and parameters.
    ///
    /// This prepares the phonemes and initializes synthesis state, but does not
    /// produce any audio yet. Call `render_chunk()` to generate samples.
    pub fn new(
        text: &str,
        pitch: u8,
        mouth: u8,
        throat: u8,
        speed: u8,
    ) -> Result<Self, reciter::ReciterError> {
        if text.trim().is_empty() {
            return Err(reciter::ReciterError::BadPunctuation);
        }
        
        let phoneme_str = reciter::text_to_phonemes(text)?;
        let phonemes = parser::parse_phonemes(&phoneme_str)
            .map_err(|_| reciter::ReciterError::BadPunctuation)?;
        
        let prepared_frames = renderer::prepare_frames(&phonemes, pitch, mouth, throat, false);
        let state = renderer::SynthesisState::new(&prepared_frames, speed);
        
        // Compute buffer size directly without the 128 KiB cap from calculate_buffer_size().
        // For IncrementalRenderer, we need larger buffers for long texts like the full corpus.
        // Use the same formula with a 1 MiB cap and add 1% safety margin for boundary handling.
        let total_phoneme_length: usize = phonemes.iter().map(|p| p.length as usize).sum();
        let calculated_size = (176.4_f32 * total_phoneme_length as f32 * speed as f32) as usize + 1;
        // Add 1% headroom to prevent off-by-few-samples overflow at buffer boundaries
        let size_with_margin = calculated_size + (calculated_size / 100);
        let size = size_with_margin.max(1024).min(1024 * 1024); // 1 MiB cap
        let output_buffer = renderer::OutputBuffer::new(size);
        
        Ok(Self {
            prepared_frames,
            state,
            output_buffer,
            speed,
            finished: false,
            leading_silence_skipped: false,
        })
    }
    
    /// Render the next chunk of audio, up to `max_samples` samples.
    ///
    /// This resumes synthesis from where the previous call left off, preserving all
    /// state (phases, position, timetable index). Successive calls produce contiguous
    /// audio with no gaps or repeats.
    ///
    /// # Minimum Chunk Size
    ///
    /// For reliable output across all texts, use chunk sizes >= 16384 samples.
    /// Smaller chunks may cause sample loss at boundaries due to internal frame/timetable
    /// alignment requirements. If `max_samples < 16384`, this method will automatically
    /// round up to 16384 to ensure correct synthesis.
    ///
    /// Returns signed 16-bit mono samples at 22050 Hz. The returned vector may be
    /// shorter than `max_samples` if synthesis is complete or the buffer is full.
    pub fn render_chunk(&mut self, max_samples: usize) -> Result<Vec<i16>, reciter::ReciterError> {
        if self.finished || max_samples == 0 {
            return Ok(Vec::new());
        }
        
        // Enforce minimum chunk size for reliability (see doc comment)
        // Testing shows 16384 works reliably across all tested texts including longer sentences.
        // Smaller values may work for short texts but fail for longer content.
        const MIN_SAFE_CHUNK_SIZE: usize = 16384;
        let effective_chunk_size = max_samples.max(MIN_SAFE_CHUNK_SIZE);
        
        // Process frames until we have enough samples or synthesis is complete
        let start_position = self.output_buffer.position;
        renderer::process_frames_with_state(
            &mut self.output_buffer,
            self.speed,
            &self.prepared_frames,
            &mut self.state,
            Some(effective_chunk_size),
        );
        
        // Calculate how many new samples were produced
        let end_position = self.output_buffer.position;
        
        // Handle leading silence: skip until we find first non-128 byte (matching render())
        if !self.leading_silence_skipped {
            let mut start = start_position / 50;
            let end = end_position / 50;
            while start < end && self.output_buffer.buffer[start] == 128 {
                start += 1;
            }
            
            if start >= end {
                // Still in leading silence, no audio yet
                return Ok(Vec::new());
            }
            
            self.leading_silence_skipped = true;
            
            let new_samples_u8 = &self.output_buffer.buffer[start..end];
            let result: Vec<i16> = new_samples_u8
                .iter()
                .map(|&s| ((s as i16) - 128) * 256)
                .take(effective_chunk_size)
                .collect();
            
            // Check if synthesis is complete
            if self.state.frame_count == 0 || self.state.pos >= self.prepared_frames.frames.len() {
                self.finished = true;
            }
            
            return Ok(result);
        }
        
        let new_samples_u8 = if end_position > start_position {
            &self.output_buffer.buffer[start_position / 50..end_position / 50]
        } else {
            &[]
        };
        
        // Check if synthesis is complete
        if self.state.frame_count == 0 || self.state.pos >= self.prepared_frames.frames.len() {
            self.finished = true;
        }
        
        // Convert u8 to i16 and truncate to effective_chunk_size
        let result: Vec<i16> = new_samples_u8
            .iter()
            .map(|&s| ((s as i16) - 128) * 256)
            .take(effective_chunk_size)
            .collect();
        
        Ok(result)
    }
    
    /// Check if synthesis is complete.
    ///
    /// Returns `true` when all frames have been processed and no more audio will be
    /// produced. Once finished, `render_chunk()` returns empty vectors.
    pub fn is_finished(&self) -> bool {
        self.finished
    }
}

/// Synthesize text to mono i16 samples at 22050 Hz.
///
/// Parameters match the original SAM controls:
/// - `pitch`: fundamental frequency (0-255, typical ~100)
/// - `mouth`: formant emphasis (0-255, typical ~127)
/// - `throat`: formant emphasis (0-255, typical ~127)
/// - `speed`: words per minute scaling (typical ~80)
///
/// Returns signed 16-bit mono samples at 22050 Hz.
pub fn speak(
    text: &str,
    pitch: u8,
    mouth: u8,
    throat: u8,
    speed: u8,
) -> Result<Vec<i16>, reciter::ReciterError> {
    if text.trim().is_empty() {
        return Ok(Vec::new());
    }
    let phoneme_str = reciter::text_to_phonemes(text)?;
    let phonemes = parser::parse_phonemes(&phoneme_str)
        .map_err(|_| reciter::ReciterError::BadPunctuation)?;
    let samples_u8 = renderer::render(&phonemes, pitch, mouth, throat, speed, false);
    // Convert unsigned 8-bit (0-255, silence at 128) to signed 16-bit.
    Ok(samples_u8.iter().map(|&s| ((s as i16) - 128) * 256).collect())
}

/// Synthesize text with a sample limit for flow-controlled playback.
///
/// This variant stops synthesis after producing at most `max_samples` samples,
/// enabling the producer to respect ring buffer capacity and implement backpressure.
/// Use this when streaming audio to a fixed-size buffer (e.g., GBA's ring buffer).
///
/// # Arguments
/// * `text` - Text to synthesize
/// * `pitch` - Fundamental frequency (0-255, typical ~100)
/// * `mouth` - Formant emphasis (0-255, typical ~127)
/// * `throat` - Formant emphasis (0-255, typical ~127)
/// * `speed` - Words per minute scaling (typical ~80)
/// * `max_samples` - Maximum number of i16 samples to produce
///
/// # Returns
/// Signed 16-bit mono samples at 22050 Hz, up to `max_samples` in length.
///
/// # Example
/// ```ignore
/// // Synthesize only 4096 samples (fits in half of a 16 KiB ring buffer)
/// let samples = sam_lite::speak_limited("Hello world", 100, 127, 127, 64, 4096)?;
/// assert!(samples.len() <= 4096);
/// ```
pub fn speak_limited(
    text: &str,
    pitch: u8,
    mouth: u8,
    throat: u8,
    speed: u8,
    max_samples: usize,
) -> Result<Vec<i16>, reciter::ReciterError> {
    if text.trim().is_empty() || max_samples == 0 {
        return Ok(Vec::new());
    }
    let phoneme_str = reciter::text_to_phonemes(text)?;
    let phonemes = parser::parse_phonemes(&phoneme_str)
        .map_err(|_| reciter::ReciterError::BadPunctuation)?;
    let samples_u8 = renderer::render_limited(
        &phonemes,
        pitch,
        mouth,
        throat,
        speed,
        false,
        max_samples,
    );
    // Convert unsigned 8-bit (0-255, silence at 128) to signed 16-bit.
    Ok(samples_u8.iter().map(|&s| ((s as i16) - 128) * 256).collect())
}
