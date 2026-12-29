//! The SAM backend: text-to-phonemes-to-samples via `sam-lite`.
//!
//! SAM-style synthesis is table-driven (pre-computed formant waveforms, not real-time
//! resonator filters), so it is expected to be orders of magnitude cheaper per sample
//! than glottis's 9-resonator cascade. This backend exists to measure that claim on
//! hardware.
//!
//! ## Architecture
//!
//! `sam_lite::speak()` is synchronous and returns all samples for one text at once.
//! The bridge queues sentences (via [`split::split_for_synthesis`], the same sub-splitter
//! that bounds glottis's output buffer), synthesizes one chunk at a time into a bounded
//! ring, and drains to the caller via [`pull_frame`](crate::probe::TtsSource::pull_frame).
//!
//! Unlike the glottis bridge, there is no async executor: sam-lite's pipeline is purely
//! synchronous (reciter → parser → renderer), so `synthesize_next` runs to completion
//! for one chunk and returns. Peak memory is O(chunk_size), not O(sentence_length).

use crate::rate;
use crate::ring_buffer::TtsRingBuffer;
use crate::split;

#[cfg(target_arch = "arm")]
extern crate agb;

#[cfg(feature = "backend-sam")]
extern crate alloc;
#[cfg(feature = "backend-sam")]
use alloc::{string::String, vec, vec::Vec};

#[cfg(feature = "backend-sam")]
use crate::voice_config;

// --- The chain clock ---------------------------------------------------------
//
// sam-lite outputs at 22,050 Hz natively. The GBA chain runs at 22,046 Hz
// (ticks_per_sample = 761). The 0.02% difference is inaudible and requires no
// resampling — same declaration as the glottis backend.

/// The SAM backend's chain clock: timer0 reload 761 → 22,046.276 Hz.
pub struct SamClock;

impl rate::Clock for SamClock {
    const TICKS_PER_SAMPLE: u16 = 761;
    const CHUNK_SAMPLES: u32 = 512;
}

const _: () = rate::check::<SamClock>();

// --- The bridge --------------------------------------------------------------

/// Ring capacity: 16 Ki samples ≈ 0.74 s of speech at 22 kHz.
/// Increased from 8 Ki to support slower speech speeds (speed parameter).
/// Matches sam-lite's renderer buffer size to avoid allocation failures.
///
/// **Heap-allocated, not stack.** The GBA's stack is ~6 KB after .iwram;
/// a fixed-size array of this size would overflow it. Use `TtsRingBuffer` instead.
#[cfg(feature = "backend-sam")]
const RING_CAPACITY: usize = 16 * 1024;

/// The SAM source: text in through the seam, samples out, one chunk at a time.
#[cfg(feature = "backend-sam")]
pub struct SamSource {
    /// Chunks queued by `feed()`, not yet synthesized.
    pending: Vec<String>,
    /// Ring buffer for streaming audio samples from synthesis to playback.
    /// Decouples producer (synthesis) from consumer (playback), allowing them
    /// to run at different rates. Sized to support slower speech speeds.
    ring: TtsRingBuffer,
    /// Whether all fed text has been synthesized and drained.
    finished: bool,
    /// What the last pull_frame did.
    last: Option<crate::probe::PullReport>,
    /// How many chunks this source has synthesized.
    syntheses: u32,
    /// How many samples the engine has synthesized in total.
    samples_synthesized: u64,
}

#[cfg(feature = "backend-sam")]
impl SamSource {
    #[must_use]
    pub fn new() -> Self {
        Self {
            pending: Vec::new(),
            ring: TtsRingBuffer::new(RING_CAPACITY),
            finished: false,
            last: None,
            syntheses: 0,
            samples_synthesized: 0,
        }
    }

    /// Synthesize the next queued chunk into the ring.
    ///
    /// sam-lite is synchronous: this runs to completion for one chunk and returns.
    /// Voice parameters are read from the current voice configuration, which can be
    /// updated dynamically via a settings UI (future work).
    fn synthesize_next(&mut self) -> Result<bool, crate::probe::TtsError> {
        if let Some(chunk) = self.pending.first_mut() {
            let text = chunk.clone();
            self.pending.remove(0);

            // Read current voice configuration (bake-time default for now,
            // dynamic updates via settings UI in the future).
            let config = voice_config::current_voice_config();

            // Synthesize via sam-lite with configured parameters.
            let samples = sam_lite::speak(
                &text,
                config.pitch,
                config.mouth,
                config.throat,
                config.speed,
            )
            .map_err(|_e| crate::probe::TtsError::EngineError("sam-lite synthesis failed"))?;

            // Write samples into the ring buffer.
            // The ring buffer will write as many as fit; if the chunk is too large,
            // we'll lose some samples, but with 32 Ki capacity this should be rare.
            let written = self.ring.write(&samples);

            // Log if we couldn't write all samples (shouldn't happen with proper chunking)
            if written < samples.len() {
                #[cfg(target_arch = "arm")]
                agb::println!(
                    "[tts-bench] sam: WARNING ring buffer full, wrote {}/{} samples",
                    written,
                    samples.len()
                );
            }

            self.syntheses += 1;
            self.samples_synthesized += samples.len() as u64;
            Ok(true)
        } else {
            self.finished = true;
            Ok(false)
        }
    }
}

#[cfg(feature = "backend-sam")]
impl Default for SamSource {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(feature = "backend-sam")]
impl crate::probe::TtsSource for SamSource {
    fn feed(&mut self, text: &str) -> Result<(), crate::probe::TtsError> {
        // Use the same sub-splitter as glottis: sentence boundaries + memory-bounded chunks.
        for piece in split::split_for_synthesis(text) {
            self.pending.push(String::from(piece));
        }
        self.finished = false;
        Ok(())
    }

    fn pull_frame(&mut self, out: &mut [i16]) -> Result<usize, crate::probe::TtsError> {
        // Drain what's in the ring buffer first.
        if !self.ring.is_empty() {
            let n = self.ring.read(out);
            self.last = Some(crate::probe::PullReport {
                phase: crate::probe::PullPhase::Drained,
                samples: n,
            });
            return Ok(n);
        }

        // Ring empty: synthesize the next chunk.
        if self.finished {
            self.last = Some(crate::probe::PullReport {
                phase: crate::probe::PullPhase::Idle,
                samples: 0,
            });
            return Ok(0);
        }

        self.synthesize_next()?;

        if !self.ring.is_empty() {
            let n = self.ring.read(out);
            self.last = Some(crate::probe::PullReport {
                phase: crate::probe::PullPhase::Synthesized,
                samples: n,
            });
            Ok(n)
        } else {
            self.last = Some(crate::probe::PullReport {
                phase: crate::probe::PullPhase::Idle,
                samples: 0,
            });
            Ok(0)
        }
    }

    fn is_finished(&self) -> bool {
        self.finished && self.ring.is_empty() && self.pending.is_empty()
    }

    fn last_pull(&self) -> Option<crate::probe::PullReport> {
        self.last
    }

    fn syntheses(&self) -> Option<u32> {
        Some(self.syntheses)
    }

    fn samples_synthesized(&self) -> Option<u64> {
        Some(self.samples_synthesized)
    }

    fn reset(&mut self) {
        self.pending.clear();
        self.ring.clear();
        self.finished = false;
        self.last = None;
        self.syntheses = 0;
        self.samples_synthesized = 0;
    }
}
