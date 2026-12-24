//! tts_bench — the TTS feasibility measurement vehicle (AUDIOBOOK-PLAYER.md §0).
//!
//! This crate answers one question: can a TTS engine synthesize speech fast
//! enough to keep a playback buffer fed, in real time, on the GBA's 16.78 MHz
//! ARM7TDMI CPU?
//!
//! **Scaffold status**: no TTS engine is integrated yet. The structure follows
//! opus_spike / uli_bench patterns:
//!
//! - [`probe`]: the synthesis seam (stub until an engine is chosen)
//! - [`checksum`]: FNV-1a 64-bit for output pins (correctness-before-speed)
//! - [`stats`]: division-free min/max/sum fold for cycle harness
//! - [`assets`]: embedded corpus + pins (generated, not yet present)
//!
//! **Sample rate**: the GBA audio chain will run at ticks_per_sample = 761,
//! giving 22,046.28 Hz playback — within 0.017% of glottis's native 22,050 Hz.
//! No resampling, no pitch correction, no tempo adjustment needed.
//!
//! **Benchmark procedure** (once an engine is integrated):
//! 1. Host witness: synthesize corpus on host, pin output hash
//! 2. ROM decode proof: same synthesis on-target, verify hash matches
//! 3. Cycle harness: time synthesis inside IRQ-off windows
//! 4. Verdict: RTF = cycles / (samples × 761), target ≤ 1.0

#![cfg_attr(not(test), no_std)]
#![cfg_attr(not(test), forbid(unsafe_code))]

#[cfg(test)]
extern crate std;

#[cfg(target_arch = "arm")]
extern crate alloc;

pub mod checksum;
pub mod probe;
pub mod stats;

// Backend modules are gated behind Cargo features. Only one backend is linked
// into any given ROM build. The default feature ("backend-stub") selects the
// stub source; future engines add their own features and modules here.
//
// Example for a future glottis backend:
//   #[cfg(feature = "backend-glottis")]
//   pub mod glottis_backend;
//
// Each backend module implements TtsSource and is selected at build time via
// --features. The measurement harness (synthesize_to_buffer, cycle windows)
// is generic over impl TtsSource, so it drives every backend identically.

// assets module will be generated once the corpus is embedded.
// #[path = "assets.rs"] pub mod assets;