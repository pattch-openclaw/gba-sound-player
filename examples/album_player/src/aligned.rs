//! A static whose *address* is aligned, for blobs a decoder loads with wide reads.
//!
//! §4.2 rule 2 keeps a codec name out of every module above `src/backend/`, so this crate cannot
//! reach for `uli_lite::Aligned` — the type the ULI2 product player uses for exactly this — from the
//! generated `assets.rs`. The property is not the codec's, though: a blob embedded with
//! `include_bytes!` has **alignment 1**, whatever its container says, and a reader that performs
//! halfword loads on it needs more than that. The codec names the failure
//! (`uli_lite::Error::UnalignedStream`) and `GbaDecoder` checks it once at open; this module is what
//! makes the check pass.
//!
//! So the wrapper lives here, in tracked platform-free code, and the generated module uses it:
//!
//! ```ignore
//! static ALBUM1_BLOB: Aligned<{ include_bytes!("../assets/albm1.bin").len() }> =
//!     Aligned(*include_bytes!("../assets/albm1.bin"));
//! pub static ALBUM1: &[u8] = &ALBUM1_BLOB.0;
//! ```
//!
//! `align(8)` rather than `align(2)`, for `uli_lite::Aligned`'s reason: it costs nothing on a blob
//! measured in hundreds of kilobytes, and it leaves room for a wider load if one is ever added. The
//! address that matters for `ULA2` is the *asset region's*, which sits at a 4-byte-aligned offset
//! inside this bundle (`scripts/album_bake.py` refuses any other) — so an 8-aligned bundle gives a
//! 4-aligned region, and the region's own `stream_off` is even by the container's parser rule, which
//! is the pair `GbaDecoder` actually checks.
//!
//! `repr(align)` is an attribute on a struct, not an `unsafe` operation, so this module is
//! `no unsafe` like the rest of the crate on the host.

/// A byte array whose static address is a multiple of 8. See the module docs.
#[repr(align(8))]
pub struct Aligned<const N: usize>(pub [u8; N]);

impl<const N: usize> Aligned<N> {
    /// The bytes, as the slice every caller wants.
    pub const fn as_slice(&self) -> &[u8] {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::Aligned;

    static BLOB: Aligned<7> = Aligned(*b"aligned");

    /// The attribute is the whole point; a `repr(align)` typo would otherwise stay invisible until a
    /// decoder refused the blob on hardware.
    #[test]
    fn aligned_types_are_aligned() {
        assert_eq!(BLOB.as_slice(), b"aligned");
        assert_eq!(core::mem::align_of::<Aligned<7>>(), 8);
        assert_eq!(
            BLOB.as_slice().as_ptr() as usize % 8,
            0,
            "Aligned is not 8-aligned, so the attribute is not doing its job"
        );
        // The property the container relies on: a 4-aligned region inside an 8-aligned bundle is
        // still halfword-aligned.
        assert_eq!((BLOB.as_slice().as_ptr() as usize + 4) % 2, 0);
    }
}
