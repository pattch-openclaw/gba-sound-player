//! TTS synthesis validation using FNV-1a hashing.
//! 
//! This module provides deterministic validation of TTS output by computing
//! FNV-1a 64-bit hashes over the synthesized audio samples, following the same
//! pattern used for FLAC and ULI2 decode validation.

use gba_playback::checksum::{Fnv1a64, fnv1a64};

/// Compute FNV-1a 64 hash over i16 audio samples (little-endian byte order).
/// 
/// This matches the convention used by `gba-playback` for PCM data, ensuring
/// that host-side synthesis can be compared against ROM output.
pub fn hash_samples_i16le(samples: &[i16]) -> u64 {
    let mut hasher = Fnv1a64::new();
    
    for &sample in samples {
        // Convert to little-endian bytes (same as gba-playback's update_i16le)
        hasher.update_i16le(i32::from(sample));
    }
    
    hasher.finish()
}

/// Compute FNV-1a 64 hash over u8 audio samples.
/// 
/// Used for validating GBA FIFO format (u8 where silence=128).
pub fn hash_samples_u8(samples: &[u8]) -> u64 {
    fnv1a64(samples)
}

#[cfg(test)]
mod tests {
    use super::*;
    
    #[test]
    fn test_hash_deterministic() {
        let samples = vec![0i16, 100, -100, 32767, -32768];
        
        let hash1 = hash_samples_i16le(&samples);
        let hash2 = hash_samples_i16le(&samples);
        
        assert_eq!(hash1, hash2, "Hash should be deterministic");
    }
    
    #[test]
    fn test_hash_different_data() {
        let samples1 = vec![0i16, 100, -100];
        let samples2 = vec![0i16, 100, -101];
        
        let hash1 = hash_samples_i16le(&samples1);
        let hash2 = hash_samples_i16le(&samples2);
        
        assert_ne!(hash1, hash2, "Different data should produce different hashes");
    }
    
    #[test]
    fn test_hash_empty() {
        let samples: Vec<i16> = vec![];
        let hash = hash_samples_i16le(&samples);
        
        // Empty input should hash to the offset basis
        assert_eq!(hash, gba_playback::checksum::FNV_OFFSET);
    }
}
