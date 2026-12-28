#![no_std]
extern crate alloc;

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
