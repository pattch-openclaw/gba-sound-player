#![no_std]
extern crate alloc;

/// F0 leg 2 (TTS_PLAN.md): `place-ewram` and `place-iwram` are alternative
/// placement arms, not a stack. An both-on build would resolve each `cfg_attr`
/// by attribute order and measure a placement that exists in no other link;
/// refuse it at compile time rather than at probe time.
#[cfg(all(feature = "place-ewram", feature = "place-iwram"))]
compile_error!("place-ewram and place-iwram select alternative F0 leg-2 placement arms; choose one");

pub mod parser;
pub mod reciter;
pub mod renderer;

use alloc::vec::Vec;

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
