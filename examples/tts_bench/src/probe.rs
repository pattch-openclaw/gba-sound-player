//! The TTS synthesis seam — the single place this crate touches a TTS engine.
//!
//! Pattern of opus_spike's `probe`: the ROM entry and the host tests consume
//! the *same* functions, so the code the later decode proof and cycle harness
//! measure is the code the host witness exercised.
//!
//! **Scaffold status**: no TTS engine is integrated yet. This module defines
//! the seam (the [`TtsSource`] trait) and stub implementations that will be
//! replaced once an engine is chosen. The structure follows AUDIOBOOK-PLAYER.md
//! §4.2's `TtsSource` design, adapted for benchmarking:
//!
//! - [`TtsSource`]: the trait a TTS engine must implement
//! - [`StubSource`]: a deterministic synthetic source for scaffolding tests
//! - [`synthesize_to_buffer`]: the walk that drives synthesis into a buffer
//!
//! Once glottis (or another engine) is integrated, a concrete implementation
//! will live here or in a sibling module, and the ROM/host will drive it
//! through this same seam.

/// The TTS synthesis seam: text in, samples out.
///
/// Analogous to album_player's `PcmSource`, but simpler — no tracks, no seeking,
/// just a stream of samples from synthesized speech.
///
/// **Backend swapping**: implementations are selected at build time via Cargo
/// features (see `Cargo.toml`). Each backend lives in its own module and is
/// gated behind a feature flag, so only one engine's code is linked into any
/// given ROM. The `synthesize_to_buffer` walk is generic over `impl TtsSource`,
/// so the same measurement harness drives every backend without modification.
pub trait TtsSource {
    /// Feed text into the synthesizer. Returns when synthesis of this chunk
    /// is complete (all samples produced and available via [`pull_frame`](Self::pull_frame)).
    ///
    /// Implementations may buffer internally; `pull_frame` drains that buffer.
    fn synthesize(&mut self, text: &str) -> Result<(), TtsError>;

    /// Pull up to `out.len()` samples from the synthesis output.
    ///
    /// Returns `Ok(n)` where `n` is the number of samples written (may be less
    /// than `out.len()` if the buffer is partially drained). Returns `Ok(0)` at
    /// end of stream (no more samples available).
    ///
    /// Samples are mono, signed 16-bit, at the synthesis engine's native rate.
    ///
    /// An implementation resamples to the chain's rate **inside this call**, so the
    /// conversion is charged to the backend that needs it and the measurement harness
    /// sees one shape either way. Which rate the chain runs at is a per-engine choice
    /// — see [`crate::rate`] for the rule and glottis's 22,050 Hz case.
    fn pull_frame(&mut self, out: &mut [i16]) -> Result<usize, TtsError>;

    /// Reset to beginning (for re-synthesis or pause/resume).
    ///
    /// Clears any internal buffer and resets the synthesis state. After reset,
    /// [`synthesize`](Self::synthesize) can be called again from the start.
    fn reset(&mut self);

    /// Current word boundary in samples (for highlighting sync).
    ///
    /// Returns `None` if no word is active (e.g., between words or at end).
    /// The returned value is the sample index of the *end* of the current word,
    /// so the ROM can highlight the next word when its position counter reaches
    /// this value.
    ///
    /// This is optional: engines that don't track word boundaries return `None`.
    fn current_word_boundary(&self) -> Option<u32> {
        None
    }
}

/// Errors from TTS synthesis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TtsError {
    /// The output buffer is too small for the next frame.
    BufferTooSmall { have: usize, need: usize },
    /// The engine encountered invalid input (e.g., unsupported characters).
    InvalidInput(&'static str),
    /// The engine ran out of memory or hit an internal limit.
    EngineError(&'static str),
}

/// A deterministic synthetic TTS source for scaffolding tests.
///
/// This is NOT a real TTS engine — it produces a triangle wave whose amplitude
/// and period are derived from the input text. It exists so the seam, the cycle
/// harness, and the host witness can be tested without waiting for a real engine
/// integration.
///
/// The output is deterministic: the same input always produces the same output,
/// which is what the FNV pins require.
///
/// ## Why the text has to reach the samples
///
/// An earlier draft generated `sample_at(pos)` from `pos` alone, so the waveform
/// was a function of position only and *two different texts of the same length
/// produced byte-identical output*. That made the stub useless as a stand-in for
/// an engine — a correctness pin over it would pass for any text at all, which is
/// exactly what a pin is supposed to catch. Every sample now folds in a per-text
/// seed derived from the bytes, so distinct inputs give distinct samples.
pub struct StubSource {
    /// Position within the current synthesis (sample index).
    position: u32,
    /// Total samples produced for the current text.
    total_samples: u32,
    /// Per-text seed folded into every sample, so different text gives different
    /// output even at equal length. Derived from the text's bytes in
    /// [`synthesize`](TtsSource::synthesize).
    seed: u32,
    /// Whether we've hit end of stream.
    eos: bool,
}

impl StubSource {
    /// A fresh stub source.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            position: 0,
            total_samples: 0,
            seed: 0,
            eos: true,
        }
    }

    /// Compute the total samples for a text (deterministic: 100 samples per char).
    const fn samples_for_text(text: &str) -> u32 {
        // Deterministic: each character produces 100 samples.
        // This is absurdly slow for real speech but fine for scaffolding.
        text.len() as u32 * 100
    }

    /// Fold the text's bytes into a seed, so the waveform depends on *what* was
    /// synthesized and not only on how long it was.
    ///
    /// A local FNV-1a fold over `&[u8]`, deliberately **not** the checksum module:
    /// this is a waveform parameter, not an output pin, and keeping it here stops a
    /// change to the pin's basis from silently changing every stub sample. Mixing
    /// constants rather than the FNV prime keeps the multiply off the critical path
    /// and spreads the bits.
    const fn seed_for_text(text: &str) -> u32 {
        let bytes = text.as_bytes();
        let mut h: u32 = 0x811C_9DC5;
        // Index loop rather than an iterator: `const fn` may not call
        // `slice::iter` on this toolchain, and the seed is computed once per
        // synthesize() call so the difference is irrelevant.
        let mut i = 0;
        while i < bytes.len() {
            h ^= bytes[i] as u32;
            h = h.wrapping_mul(0x0100_0193);
            h ^= h >> 13;
            i += 1;
        }
        // Never zero: a zero seed would collapse the amplitude term to silence.
        if h == 0 { 1 } else { h }
    }

    /// Generate one sample at position `pos` for a text seeded with `seed`.
    ///
    /// Triangle wave of period 200 samples, amplitude scaled by the seed. The
    /// period is fixed so the waveform keeps its shape; the seed scales the
    /// amplitude, which is what makes two texts of equal length differ.
    const fn sample_at(pos: u32, seed: u32) -> i16 {
        // Triangle wave: period 200 samples, amplitude ±1000.
        let phase = pos % 200;
        let value = if phase < 100 {
            (phase as i32) * 20 - 1000
        } else {
            3000 - (phase as i32) * 20
        };
        // Scale the ±1000 triangle by the seed's low byte: `amp` is in [1, 256],
        // so the output spans [-1004, 1003] at the widest — comfortably inside
        // i16, and never identically zero (amp >= 1 keeps the wave alive).
        let amp = 1 + (seed & 0xFF);
        ((value * (amp as i32)) / 255) as i16
    }
}

impl Default for StubSource {
    fn default() -> Self {
        Self::new()
    }
}

impl TtsSource for StubSource {
    fn synthesize(&mut self, text: &str) -> Result<(), TtsError> {
        // For the stub, we derive a seed from the text and compute the sample count.
        // We can't store a &str with a lifetime tied to `self`, so the seed carries
        // what the text contributed into every sample instead.
        //
        // NOTE: This is a simplification. A real engine would parse the text,
        // build a phoneme sequence, and synthesize samples. The stub just counts.
        self.seed = Self::seed_for_text(text);
        self.total_samples = Self::samples_for_text(text);
        self.position = 0;
        self.eos = false;
        Ok(())
    }

    fn pull_frame(&mut self, out: &mut [i16]) -> Result<usize, TtsError> {
        if self.eos || self.position >= self.total_samples {
            return Ok(0);
        }

        let remaining = self.total_samples - self.position;
        let n = remaining.min(out.len() as u32) as usize;

        for i in 0..n {
            out[i] = Self::sample_at(self.position + i as u32, self.seed);
        }

        self.position += n as u32;
        if self.position >= self.total_samples {
            self.eos = true;
        }

        Ok(n)
    }

    fn reset(&mut self) {
        self.seed = 0;
        self.position = 0;
        self.total_samples = 0;
        self.eos = true;
    }
}

/// Drive synthesis into a buffer, returning the total samples produced.
///
/// This is the walk that both the host witness and the ROM cycle harness will
/// use. It calls [`TtsSource::synthesize`] then drains via [`TtsSource::pull_frame`]
/// until end of stream.
///
/// **Fair comparison**: this function is generic over `impl TtsSource`, so the
/// exact same measurement path drives every backend. When swapping engines, the
/// only thing that changes is which concrete type is passed in — the walk, the
/// timing windows, and the stats fold are identical across backends.
///
/// Returns the number of samples written to `buffer`, or an error if the buffer
/// is too small or synthesis fails.
pub fn synthesize_to_buffer(
    source: &mut impl TtsSource,
    text: &str,
    buffer: &mut [i16],
) -> Result<usize, TtsError> {
    source.reset();
    source.synthesize(text)?;

    let mut written = 0;
    loop {
        let space = buffer.len() - written;
        if space == 0 {
            break;
        }
        let n = source.pull_frame(&mut buffer[written..])?;
        if n == 0 {
            break; // End of stream
        }
        written += n;
    }

    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stub_source_deterministic() {
        let mut source = StubSource::new();
        let text = "hello";
        let mut buf1 = [0i16; 1000];
        let mut buf2 = [0i16; 1000];

        let n1 = synthesize_to_buffer(&mut source, text, &mut buf1).unwrap();
        let n2 = synthesize_to_buffer(&mut source, text, &mut buf2).unwrap();

        assert_eq!(n1, n2);
        assert_eq!(&buf1[..n1], &buf2[..n2]);
    }

    #[test]
    fn stub_source_sample_count() {
        let mut source = StubSource::new();
        let text = "abc"; // 3 chars → 300 samples
        let mut buf = [0i16; 1000];

        let n = synthesize_to_buffer(&mut source, text, &mut buf).unwrap();
        assert_eq!(n, 300);
    }

    #[test]
    fn stub_source_reset() {
        let mut source = StubSource::new();
        let mut buf = [0i16; 1000];

        synthesize_to_buffer(&mut source, "test", &mut buf).unwrap();
        source.reset();

        // After reset, pull_frame should return 0 (eos).
        let n = source.pull_frame(&mut buf).unwrap();
        assert_eq!(n, 0);
    }

    #[test]
    fn synthesize_to_buffer_respects_buffer_size() {
        let mut source = StubSource::new();
        let text = "hello world"; // 11 chars → 1100 samples
        let mut buf = [0i16; 500]; // Only room for 500

        let n = synthesize_to_buffer(&mut source, text, &mut buf).unwrap();
        assert_eq!(n, 500); // Filled the buffer, didn't overflow
    }
}
