//! FNV-1a 64-bit checksum — the spike's anti-corruption/anti-drift pin.
//!
//! Ported from opus_spike's checksum module under this repo's shared-consumer
//! rule: the ROM-side fold lives in this **library**, is `no_std` pure-Rust,
//! and the host gate (`make tts-test`) drives the *same functions* over the
//! committed corpus. The ROM calls this one implementation, so host and ROM
//! cannot share a transcription mistake with a screen verdict as the only oracle.
//!
//! FNV-1a is an anti-corruption pin, not security. Its two-constant spec makes
//! an *independent* second implementation (the generator's Python one) trivial
//! to cross-check — the witness tests re-derive the generator's pins in Rust
//! over the committed bytes.

/// FNV-1a 64-bit offset basis (the canonical constant).
pub const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;

/// FNV-1a 64-bit prime (the canonical constant).
pub const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

/// Running FNV-1a 64-bit hash state.
#[derive(Clone, Copy, Debug)]
pub struct Fnv1a64 {
    hash: u64,
}

impl Default for Fnv1a64 {
    fn default() -> Self {
        Self::new()
    }
}

impl Fnv1a64 {
    /// A fresh hasher at the offset basis.
    #[must_use]
    pub const fn new() -> Self {
        Self { hash: FNV_OFFSET }
    }

    /// Fold one byte into the hash.
    pub fn write_byte(&mut self, b: u8) {
        self.hash ^= u64::from(b);
        self.hash = self.hash.wrapping_mul(FNV_PRIME);
    }

    /// Fold a byte slice into the hash.
    pub fn write_bytes(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.write_byte(b);
        }
    }

    /// Fold one i16 sample (little-endian) into the hash.
    pub fn write_i16(&mut self, s: i16) {
        let bytes = s.to_le_bytes();
        self.write_bytes(&bytes);
    }

    /// The current hash value.
    #[must_use]
    pub const fn finish(&self) -> u64 {
        self.hash
    }
}

/// One-shot FNV-1a 64-bit over a byte slice.
#[must_use]
pub fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut h = Fnv1a64::new();
    h.write_bytes(bytes);
    h.finish()
}

/// Fold a slice of i16 samples into the hash (little-endian per sample).
pub fn fold_i16_slice(hash: &mut Fnv1a64, samples: &[i16]) {
    for &s in samples {
        hash.write_i16(s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_slice_is_offset_basis() {
        assert_eq!(fnv1a64(&[]), FNV_OFFSET);
    }

    #[test]
    fn canonical_vectors() {
        // FNV-1a 64-bit test vectors from the reference implementation.
        assert_eq!(fnv1a64(b"a"), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(fnv1a64(b"foobar"), 0x8594_4171_f739_67e8);
    }

    #[test]
    fn i16_fold_matches_manual() {
        let samples = [0x0102i16, -1i16, i16::MAX, i16::MIN];
        let mut h = Fnv1a64::new();
        fold_i16_slice(&mut h, &samples);

        let mut manual = Fnv1a64::new();
        for &s in &samples {
            manual.write_bytes(&s.to_le_bytes());
        }
        assert_eq!(h.finish(), manual.finish());
    }
}