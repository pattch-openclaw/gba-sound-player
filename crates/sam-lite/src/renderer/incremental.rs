//! Incremental rendering state and methods for SAM.
//!
//! This module provides an `IncrementalSamRenderer` that can render one frame at a time,
//! enabling concurrent synthesis and playback. The existing `process_frames` function is
//! preserved for backward compatibility.

use alloc::vec::Vec;

use super::{OutputBuffer, PreparedFrames, Phoneme, sinus};

/// Stateful incremental renderer for SAM TTS engine.
///
/// This struct holds all the state needed to render one frame at a time, allowing
/// the caller to interleave rendering with other work (like DMA playback).
pub struct IncrementalSamRenderer {
    /// The prepared frames from phoneme parsing
    prepared_frames: PreparedFrames,
    
    /// Current position in the frame list
    pos: usize,
    
    /// Remaining frames to render
    frame_count: usize,
    
    /// Speed control counter (counts down from `speed` value)
    speed_counter: u8,
    
    /// Original speed value for resetting the counter
    speed: u8,
    
    /// Oscillator phases for formant synthesis
    phase1: u32,
    phase2: u32, 
    phase3: u32,
    
    /// Glottal pulse state
    glottal_pulse: isize,
    mem38: isize,
    
    /// Last sample offset for consonant rendering
    last_sample_offset: usize,
}

impl IncrementalSamRenderer {
    /// Create a new incremental renderer from prepared frames.
    pub fn new(prepared_frames: PreparedFrames, speed: u8) -> Self {
        let initial_pitch = prepared_frames.frames[0].pitch as isize;
        let frame_count = prepared_frames.frame_count;
        
        Self {
            prepared_frames,
            pos: 0,
            frame_count,
            speed_counter: speed,
            speed,
            phase1: 0,
            phase2: 0,
            phase3: 0,
            glottal_pulse: initial_pitch,
            mem38: (initial_pitch * 3) / 4,
            last_sample_offset: 0,
        }
    }

    /// Render one frame's worth of samples into the output buffer.
    ///
    /// Returns `true` if more frames are available, `false` if rendering is complete.
    ///
    /// # Bounds checking
    ///
    /// This method checks that the output buffer has sufficient space before writing.
    /// If the buffer is full, it returns `false` without advancing state, allowing the caller
    /// to drain the buffer and retry. This prevents the overflow bug where a single call could
    /// write 57,864 samples into a 16,384-byte buffer.
    pub fn render_next(&mut self, output: &mut OutputBuffer) -> bool {
        if self.frame_count == 0 || self.pos >= self.prepared_frames.frames.len() {
            return false;
        }

        // Bounds check: ensure we have space for at least one frame's worth of samples.
        // A single frame can produce up to ~256 samples (consonant sample table) or 5 samples
        // (voiced phoneme), plus write-ahead. Use a conservative estimate of 512 samples.
        let current_sample_pos = output.position / 50;
        if current_sample_pos + 512 >= output.buffer.len() {
            // Buffer full: caller must drain before we can continue.
            return false;
        }

        let flags = self.prepared_frames.frames[self.pos].sampled_consonant_flag;

        // unvoiced sampled phoneme?
        if flags & 248 != 0 {
            self.last_sample_offset = super::render_sample(
                output,
                self.last_sample_offset,
                flags,
                self.prepared_frames.frames[self.pos & 0xff].pitch,
            );

            // skip ahead two in the phoneme buffer
            self.pos += 2;
            self.frame_count -= 2;
            self.speed_counter = self.speed;
        } else {
            // Voiced phoneme: generate formant synthesis
            let mut ary = [0_u8; 5];

            let mut p1: u32 = self.phase1 * 256;
            let mut p2: u32 = self.phase2 * 256;
            let mut p3: u32 = self.phase3 * 256;
            
            // DEBUG: Show frame values for first few calls
            #[cfg(feature = "debug-rendering")]
            {
                use core::fmt;
                if self.pos < 5 {
                    // Can't use println! in no_std, but we can at least check the values
                    let _ = fmt::Debug;
                }
            }

            for sample in ary.iter_mut() {
                // Sine oscillators
                let sp1 = sinus(((p1 >> 8) & 0xff) as u8);
                let sp2 = sinus(((p2 >> 8) & 0xff) as u8);

                // Square oscillator
                let rp3: i8 = if 0xff & (p3 >> 8) < 129 { -0x70 } else { 0x70 };

                let sin1: i32 = sp1 as i32 * (self.prepared_frames.frames[self.pos].a1 & 0x0F) as i32;
                let sin2: i32 = sp2 as i32 * (self.prepared_frames.frames[self.pos].a2 & 0x0F) as i32;
                let rect: i32 = rp3 as i32 * (self.prepared_frames.frames[self.pos].a3 & 0x0F) as i32;

                // Sum the oscillators and convert to unsigned 8 bit audio
                let mix = (sin1 + sin2 + rect + 4096) / 32;

                *sample = mix as u8;

                p1 += self.prepared_frames.frames[self.pos].f1 as u32 * 256 / 4;
                p2 += self.prepared_frames.frames[self.pos].f2 as u32 * 256 / 4;
                p3 += self.prepared_frames.frames[self.pos].f3 as u32 * 256 / 4;
            }

            output.ary(0, ary);

            self.speed_counter -= 1;

            if self.speed_counter == 0 {
                self.pos += 1; // go to next amplitude
                self.frame_count -= 1;

                if self.frame_count == 0 {
                    return false;
                }

                self.speed_counter = self.speed;
            }

            self.glottal_pulse -= 1;

            if self.glottal_pulse != 0 {
                // not finished with a glottal pulse
                self.mem38 -= 1;

                // within the first 75% of the glottal pulse?
                if self.mem38 != 0 || flags == 0 {
                    // Update phases using the current (potentially advanced) pos,
                    // matching process_frames' ordering: the phase accumulation
                    // happens AFTER pos may have been incremented by speed_counter.
                    self.phase1 += self.prepared_frames.frames[self.pos].f1 as u32;
                    self.phase2 += self.prepared_frames.frames[self.pos].f2 as u32;
                    self.phase3 += self.prepared_frames.frames[self.pos].f3 as u32;
                    return true;
                }

                // voiced sampled phonemes interleave the sample with the glottal pulse
                self.last_sample_offset = super::render_sample(
                    output,
                    self.last_sample_offset,
                    flags,
                    self.prepared_frames.frames[self.pos & 0xFF].pitch,
                );
            }
        }

        // The reference implementation has a bug and tries to read beyond the end of the frame
        // list. In JavaScript this returns undefined, but in rust this results in a panic.
        if self.frame_count == 0 {
            return false;
        }

        self.glottal_pulse = self.prepared_frames.frames[self.pos].pitch as isize;
        if self.glottal_pulse > 0 {
            self.mem38 = (self.glottal_pulse * 3) / 4;
        }

        // reset the formant wave generators to keep them in sync with the glottal pulse
        self.phase1 = 0;
        self.phase2 = 0;
        self.phase3 = 0;

        true
    }

    /// Check if rendering is complete.
    pub fn is_finished(&self) -> bool {
        self.frame_count == 0 || self.pos >= self.prepared_frames.frames.len()
    }

    /// Reset the renderer to its initial state.
    pub fn reset(&mut self, speed: u8) {
        let initial_pitch = self.prepared_frames.frames[0].pitch as isize;
        
        self.pos = 0;
        self.frame_count = self.prepared_frames.frame_count;
        self.speed_counter = speed;
        self.speed = speed;
        self.phase1 = 0;
        self.phase2 = 0;
        self.phase3 = 0;
        self.glottal_pulse = initial_pitch;
        self.mem38 = (initial_pitch * 3) / 4;
        self.last_sample_offset = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::renderer::{prepare_frames, Phoneme};

    #[test]
    fn test_incremental_renderer_creation() {
        // Create a simple test case
        let phonemes = vec![Phoneme {
            index: 5, // Some valid phoneme index
            length: 10,
            stress: 0,
        }];
        
        let prepared = prepare_frames(&phonemes, 100, 127, 127, false);
        let renderer = IncrementalSamRenderer::new(prepared, 64);
        
        assert!(!renderer.is_finished());
    }

    #[test]
    fn test_render_next_produces_output() {
        let phonemes = vec![Phoneme {
            index: 5,
            length: 10,
            stress: 0,
        }];
        
        let prepared = prepare_frames(&phonemes, 100, 127, 127, false);
        let mut renderer = IncrementalSamRenderer::new(prepared, 64);
        let mut output = OutputBuffer::new(1024);
        
        // Render one frame
        let has_more = renderer.render_next(&mut output);
        
        // Should have produced some output (or at least not crashed)
        assert!(output.position > 0 || !has_more);
    }

    #[test]
    fn test_reset() {
        let phonemes = vec![Phoneme {
            index: 5,
            length: 10,
            stress: 0,
        }];
        
        let prepared = prepare_frames(&phonemes, 100, 127, 127, false);
        let mut renderer = IncrementalSamRenderer::new(prepared, 64);
        
        // Render a few frames
        let mut output = OutputBuffer::new(1024);
        for _ in 0..5 {
            if !renderer.render_next(&mut output) {
                break;
            }
        }
        
        // Reset and verify state is cleared
        renderer.reset(80);
        assert_eq!(renderer.pos, 0);
        assert_eq!(renderer.speed_counter, 80);
        assert!(!renderer.is_finished());
    }
}
