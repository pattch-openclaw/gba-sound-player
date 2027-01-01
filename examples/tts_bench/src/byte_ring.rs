//! FIFO-byte ring: the internal ring of [`GenericTtsBackend`] after F0 leg 5.
//!
//! The i16 [`TtsRingBuffer`](crate::ring_buffer::TtsRingBuffer) forced every
//! streamed sample through two format loops the producer does not need: the
//! u8→i16 widening out of the renderer and the i16→u8 narrowing at the FIFO
//! bridge (F0 leg 1 measured 46 + 74 c/sample — the round trip, ~10 % of the
//! pipeline). The renderer's native output is u8 and the sound FIFO's native
//! input is the FIFO byte; this ring carries exactly that byte.
//!
//! ## The byte is the FIFO byte, and the equivalence is exact
//!
//! [`ByteRing::write`] takes **FIFO-encoded** bytes. The encoder for the SAM
//! renderer's u8 sample `x` (silence 128) is `x ^ 0x80`, which is provably the
//! same byte the old chain produced: the old chain computed
//! `fifo_byte(((x as i16 − 128) * 256))`, and `fifo_byte(s) = (s >> 8) as u8`
//! is arithmetic-shift truncation — `((x − 128) << 8) >> 8` is `x − 128`, and
//! `as u8` wraps it to `x ^ 0x80`. The exhaustive-leg test
//! (`backend_sam_incremental::tests`) pins all 256 values against the pinned
//! [`gba_playback::playback::fifo_byte`], because "provably equal" is a claim
//! and the test is the evidence (R0's lesson: a wrong byte here is a silent
//! audio regression with every log saying PASS).
//!
//! Semantics mirror `TtsRingBuffer`: a write that would overrun the capacity
//! writes its prefix and reports how much landed; a read returns what is
//! available.

/// A fixed-capacity FIFO-byte ring.
pub struct ByteRing {
    buffer: alloc::vec::Vec<u8>,
    read_pos: usize,
    write_pos: usize,
    len: usize,
}

impl ByteRing {
    #[must_use]
    pub fn new(capacity_bytes: usize) -> Self {
        Self {
            buffer: alloc::vec![0u8; capacity_bytes],
            read_pos: 0,
            write_pos: 0,
            len: 0,
        }
    }

    /// Write the longest prefix that fits; return the byte count written.
    ///
    /// Wrap is a compare-and-reset, never `% capacity`: thumbv4t has no
    /// hardware divide and no `umulhi`, so a runtime modulo on this loop
    /// compiles to `__aeabi_uidiv` **per byte** (the leg-5 probe caught its
    /// twin — `OutputBuffer`'s `/ 50` — at 200+ c/sample; the CALIB ring row
    /// priced this one before the cause was known).
    pub fn write(&mut self, bytes: &[u8]) -> usize {
        let free = self.capacity() - self.len;
        let n = bytes.len().min(free);
        for &b in &bytes[..n] {
            self.buffer[self.write_pos] = b;
            self.write_pos += 1;
            if self.write_pos == self.capacity() {
                self.write_pos = 0;
            }
        }
        self.len += n;
        n
    }

    /// Read what is available (at most `out.len()`); return the count read.
    /// Branch wrap, as for [`write`](Self::write).
    pub fn read(&mut self, out: &mut [u8]) -> usize {
        let n = out.len().min(self.len);
        for slot in out.iter_mut().take(n) {
            *slot = self.buffer[self.read_pos];
            self.read_pos += 1;
            if self.read_pos == self.capacity() {
                self.read_pos = 0;
            }
        }
        self.len -= n;
        n
    }

    #[must_use]
    pub fn available(&self) -> usize {
        self.len
    }

    #[must_use]
    pub fn free_space(&self) -> usize {
        self.capacity() - self.len
    }

    #[must_use]
    pub fn capacity(&self) -> usize {
        self.buffer.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    #[must_use]
    pub fn is_full(&self) -> bool {
        self.len == self.capacity()
    }

    pub fn clear(&mut self) {
        self.read_pos = 0;
        self.write_pos = 0;
        self.len = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_truncates_to_capacity_and_reports_it() {
        let mut r = ByteRing::new(4);
        assert_eq!(r.write(&[1, 2, 3, 4, 5]), 4);
        assert!(r.is_full());
        assert_eq!(r.write(&[9]), 0);
    }

    #[test]
    fn wraps_independently_of_read_write_positions() {
        let mut r = ByteRing::new(4);
        r.write(&[1, 2, 3]);
        let mut out = [0u8; 3];
        r.read(&mut out);
        r.write(&[4, 5, 6]); // write_pos wraps past the end
        let mut out2 = [0u8; 6];
        assert_eq!(r.read(&mut out2), 3);
        assert_eq!(&out2[..3], &[4, 5, 6]);
        assert!(r.is_empty());
    }

    #[test]
    fn clear_resets_without_reallocating() {
        let mut r = ByteRing::new(8);
        r.write(&[7; 8]);
        r.clear();
        assert_eq!(r.available(), 0);
        assert_eq!(r.free_space(), 8);
    }
}
