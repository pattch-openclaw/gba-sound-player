//! Voice configuration for TTS synthesis parameters.
//!
//! This module provides a configuration structure for controlling voice characteristics
//! (speed, pitch, mouth, throat) that can be set at ROM bake time but designed to support
//! dynamic updates in the future via a settings UI.
//!
//! ## Design principles
//!
//! - **Bake-time defaults**: Current values are compiled into the ROM as constants
//! - **Dynamic-ready structure**: The `VoiceConfig` struct is designed to be updated at runtime
//!   once a settings UI is implemented
//! - **SAM-native parameters**: All values map directly to SAM's control range (0-255)
//! - **Tempo control**: Speed parameter controls speech rate; lower = slower

#[cfg(target_arch = "arm")]
extern crate agb;

/// Voice synthesis parameters for SAM-style TTS.
///
/// All fields are in SAM's native 0-255 range:
/// - `speed`: Words per minute scaling (typical: 72-96, lower = slower)
/// - `pitch`: Fundamental frequency (typical: 100 for male, 150 for female)
/// - `mouth`: Formant emphasis / vowel quality (typical: 127 for neutral)
/// - `throat`: Formant emphasis / consonant quality (typical: 127 for neutral)
///
/// ## Future dynamic updates
///
/// This struct is designed to be stored in a static mutable location and updated
/// via a settings UI. The synthesis backend reads from this config on each chunk,
/// so changes take effect immediately without restarting playback.
#[derive(Debug, Clone, Copy)]
pub struct VoiceConfig {
    /// Speech rate (words per minute scaling). Lower = slower speech.
    /// SAM range: 0-255, typical: 72-96. Current default: 64 (slower than standard 80).
    pub speed: u8,

    /// Fundamental frequency (pitch). Higher = higher voice.
    /// SAM range: 0-255, typical: 100 for male voice.
    pub pitch: u8,

    /// Formant emphasis for mouth/vowels. Affects vowel quality.
    /// SAM range: 0-255, typical: 127 for neutral.
    pub mouth: u8,

    /// Formant emphasis for throat/consonants. Affects consonant clarity.
    /// SAM range: 0-255, typical: 127 for neutral.
    pub throat: u8,
}

impl VoiceConfig {
    /// Create a new voice configuration with the given parameters.
    #[must_use]
    pub const fn new(speed: u8, pitch: u8, mouth: u8, throat: u8) -> Self {
        Self {
            speed,
            pitch,
            mouth,
            throat,
        }
    }

    /// Create a configuration with default SAM parameters.
    #[must_use]
    pub const fn sam_default() -> Self {
        Self {
            speed: 64,  // Standard SAM speed
            pitch: 100, // Standard male voice
            mouth: 127, // Neutral formant emphasis
            throat: 127,
        }
    }

    /// Create a configuration with slower speech for better intelligibility.
    /// This is the current product default — slower than SAM's standard 80.
    #[must_use]
    pub const fn slow_default() -> Self {
        Self {
            speed: 64,  // Slower than standard (was 80) for better clarity
            pitch: 100, // Keep standard male voice
            mouth: 127, // Neutral formant emphasis
            throat: 127,
        }
    }

    /// Validate that all parameters are within SAM's acceptable range.
    /// Returns true if all values are valid (SAM uses 0-255 for all parameters).
    #[must_use]
    pub const fn is_valid(&self) -> bool {
        // All SAM parameters are u8, so they're always in range 0-255.
        // Future validation could check for specific ranges if needed.
        true
    }
}

/// Default voice configuration baked into the ROM at compile time.
///
/// This is the configuration used when no dynamic settings UI is present.
/// It can be overridden at runtime once a settings menu is implemented.
///
/// ## Current defaults (2026-12-28)
///
/// - Speed: 64 (slower than SAM's standard 80 for better intelligibility)
/// - Pitch: 100 (standard male voice)
/// - Mouth: 127 (neutral formant emphasis)
/// - Throat: 127 (neutral consonant quality)
pub const DEFAULT_VOICE_CONFIG: VoiceConfig = VoiceConfig::slow_default();

/// Static mutable voice configuration for dynamic updates.
///
/// This will be the single source of truth for voice parameters once a settings UI
/// is implemented. For now, it's initialized to the bake-time defaults and never changed.
///
/// ## Future implementation
///
/// When adding a settings UI:
/// 1. Store the current config in this static
/// 2. Update fields via critical sections (to avoid races with synthesis)
/// 3. Synthesis backend reads from this on each chunk
/// 4. Changes take effect immediately without restarting playback
///
/// Example future usage:
/// ```ignore
/// // In settings UI handler:
/// critical_section::with(|cs| {
///     let config = VOICE_CONFIG.borrow_ref_mut(cs);
///     config.speed = new_speed;
/// });
/// ```
#[cfg(feature = "backend-sam")]
pub static mut VOICE_CONFIG: VoiceConfig = DEFAULT_VOICE_CONFIG;

/// Get the current voice configuration.
///
/// For now, this returns the bake-time default. In the future, this will read
/// from the dynamic `VOICE_CONFIG` static once a settings UI is implemented.
#[cfg(feature = "backend-sam")]
#[must_use]
pub fn current_voice_config() -> VoiceConfig {
    // SAFETY: This is safe because:
    // 1. We're only reading, not writing
    // 2. The static is initialized at compile time
    // 3. No other code writes to it yet (until settings UI is added)
    // 4. When dynamic updates are added, this will use critical_section::with()
    unsafe { VOICE_CONFIG }
}

/// Update the voice configuration dynamically.
///
/// This function is a placeholder for future dynamic updates. Currently it does nothing,
/// but when a settings UI is implemented, it will update the `VOICE_CONFIG` static.
///
/// ## Thread safety
///
/// When dynamic updates are implemented, this must be called within a critical section
/// to avoid races with the synthesis backend reading the config.
#[cfg(feature = "backend-sam")]
pub fn set_voice_config(config: VoiceConfig) {
    // TODO: When settings UI is implemented, update VOICE_CONFIG here.
    // For now, this is a no-op placeholder.
    //
    // Future implementation:
    // critical_section::with(|cs| {
    //     VOICE_CONFIG.borrow_ref_mut(cs).speed = config.speed;
    //     VOICE_CONFIG.borrow_ref_mut(cs).pitch = config.pitch;
    //     VOICE_CONFIG.borrow_ref_mut(cs).mouth = config.mouth;
    //     VOICE_CONFIG.borrow_ref_mut(cs).throat = config.throat;
    // });

    // Log that we would update (for debugging)
    #[cfg(target_arch = "arm")]
    agb::println!(
        "[tts-bench] voice: set speed={} pitch={} mouth={} throat={}",
        config.speed,
        config.pitch,
        config.mouth,
        config.throat
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_voice_config_creation() {
        let config = VoiceConfig::new(80, 100, 127, 127);
        assert_eq!(config.speed, 80);
        assert_eq!(config.pitch, 100);
        assert_eq!(config.mouth, 127);
        assert_eq!(config.throat, 127);
    }

    #[test]
    fn test_sam_default() {
        let config = VoiceConfig::sam_default();
        assert_eq!(config.speed, 80);
        assert_eq!(config.pitch, 100);
    }

    #[test]
    fn test_slow_default() {
        let config = VoiceConfig::slow_default();
        assert_eq!(config.speed, 64); // Slower than standard
        assert_eq!(config.pitch, 100);
    }

    #[test]
    fn test_validation() {
        let config = VoiceConfig::new(80, 100, 127, 127);
        assert!(config.is_valid());
    }

    #[test]
    fn test_default_config() {
        assert_eq!(DEFAULT_VOICE_CONFIG.speed, 64);
        assert_eq!(DEFAULT_VOICE_CONFIG.pitch, 100);
    }
}
