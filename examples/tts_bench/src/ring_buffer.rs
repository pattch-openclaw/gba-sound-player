//! Generic ring buffer for TTS sample streaming.
//!
//! This module provides a fixed-capacity ring buffer that can be used by any TTS backend
//! to stream audio samples from synthesis to playback. The ring buffer decouples the
//! producer (synthesis) from the consumer (playback), allowing them to run at different rates.
//!
//! ## Design
//!
//! - **Fixed capacity**: Allocated once, never grows or shrinks
//! - **No allocation on hot path**: `write` and `read` don't allocate
//! - **Sample-based**: Operates on `i16` samples (mono audio)
//! - **Thread-safe by convention**: Not internally synchronized; caller must ensure
//!   single-producer/single-consumer access or use external synchronization
//!
//! ## Usage
//!
//! ```ignore
//! let mut ring = TtsRingBuffer::new(32768);  // 32 Ki samples ≈ 1.5 seconds at 22 kHz
//!
//! // Producer: write samples as they're synthesized
//! let written = ring.write(&synthesized_samples);
//!
//! // Consumer: read samples for playback
//! let mut output = [0i16; 512];
//! let read = ring.read(&mut output);
//! ```

extern crate alloc;

/// A fixed-capacity ring buffer for TTS audio samples.
///
/// The buffer stores `i16` samples in a contiguous allocation and uses modular
/// arithmetic to implement circular buffering. When full, writes are truncated;
/// when empty, reads return fewer samples than requested.
pub struct TtsRingBuffer {
    /// The underlying sample storage.
    buffer: alloc::vec::Vec<i16>,
    /// Read cursor (where the next sample will be read from).
    read_pos: usize,
    /// Write cursor (where the next sample will be written to).
    write_pos: usize,
    /// Number of samples currently in the buffer.
    filled: usize,
}

impl TtsRingBuffer {
    /// Create a new ring buffer with the given capacity in samples.
    ///
    /// # Arguments
    ///
    /// * `capacity_samples` - Maximum number of samples the buffer can hold.
    ///   Choose based on your latency/memory tradeoff:
    ///   - 8192 samples ≈ 0.37 seconds at 22 kHz (low latency, tight memory)
    ///   - 16384 samples ≈ 0.74 seconds at 22 kHz (balanced)
    ///   - 32768 samples ≈ 1.49 seconds at 22 kHz (high buffering, more memory)
    ///
    /// # Panics
    ///
    /// Panics if `capacity_samples` is 0.
    #[must_use]
    pub fn new(capacity_samples: usize) -> Self {
        assert!(capacity_samples > 0, "Ring buffer capacity must be > 0");

        Self {
            buffer: alloc::vec![0i16; capacity_samples],
            read_pos: 0,
            write_pos: 0,
            filled: 0,
        }
    }

    /// Write samples to the ring buffer.
    ///
    /// Writes as many samples as will fit. If the buffer is full, returns 0.
    /// If the buffer has partial space, writes only what fits.
    ///
    /// # Arguments
    ///
    /// * `samples` - Slice of samples to write.
    ///
    /// # Returns
    ///
    /// The number of samples actually written (may be less than `samples.len()`
    /// if the buffer doesn't have enough space).
    pub fn write(&mut self, samples: &[i16]) -> usize {
        let space = self.buffer.len() - self.filled;
        let to_write = samples.len().min(space);

        if to_write == 0 {
            return 0;
        }

        // Write in up to two segments (wrap-around case)
        let first_segment = to_write.min(self.buffer.len() - self.write_pos);
        self.buffer[self.write_pos..self.write_pos + first_segment]
            .copy_from_slice(&samples[..first_segment]);

        if to_write > first_segment {
            let second_segment = to_write - first_segment;
            self.buffer[..second_segment].copy_from_slice(&samples[first_segment..to_write]);
        }

        self.write_pos = (self.write_pos + to_write) % self.buffer.len();
        self.filled += to_write;

        to_write
    }

    /// Read samples from the ring buffer.
    ///
    /// Reads as many samples as are available, up to `out.len()`. If the buffer
    /// is empty, returns 0.
    ///
    /// # Arguments
    ///
    /// * `out` - Output buffer to read into.
    ///
    /// # Returns
    ///
    /// The number of samples actually read (may be less than `out.len()` if
    /// the buffer doesn't have enough samples).
    pub fn read(&mut self, out: &mut [i16]) -> usize {
        let to_read = out.len().min(self.filled);

        if to_read == 0 {
            return 0;
        }

        // Read in up to two segments (wrap-around case)
        let first_segment = to_read.min(self.buffer.len() - self.read_pos);
        out[..first_segment]
            .copy_from_slice(&self.buffer[self.read_pos..self.read_pos + first_segment]);

        if to_read > first_segment {
            let second_segment = to_read - first_segment;
            out[first_segment..to_read].copy_from_slice(&self.buffer[..second_segment]);
        }

        self.read_pos = (self.read_pos + to_read) % self.buffer.len();
        self.filled -= to_read;

        to_read
    }

    /// Returns the number of samples currently available for reading.
    #[must_use]
    pub fn available(&self) -> usize {
        self.filled
    }

    /// Returns the number of samples of free space available for writing.
    #[must_use]
    pub fn free_space(&self) -> usize {
        self.buffer.len() - self.filled
    }

    /// Returns the total capacity of the ring buffer in samples.
    #[must_use]
    pub fn capacity(&self) -> usize {
        self.buffer.len()
    }

    /// Clears the ring buffer, making all space available for writing.
    ///
    /// This does not zero the underlying data, just resets the cursors.
    pub fn clear(&mut self) {
        self.read_pos = 0;
        self.write_pos = 0;
        self.filled = 0;
    }

    /// Returns true if the buffer is empty (no samples available for reading).
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.filled == 0
    }

    /// Returns true if the buffer is full (no space available for writing).
    #[must_use]
    pub fn is_full(&self) -> bool {
        self.filled == self.buffer.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_new_ring_buffer() {
        let ring = TtsRingBuffer::new(1024);
        assert_eq!(ring.capacity(), 1024);
        assert_eq!(ring.available(), 0);
        assert_eq!(ring.free_space(), 1024);
        assert!(ring.is_empty());
        assert!(!ring.is_full());
    }

    #[test]
    fn test_write_and_read() {
        let mut ring = TtsRingBuffer::new(10);

        let data = [1i16, 2, 3, 4, 5];
        let written = ring.write(&data);
        assert_eq!(written, 5);
        assert_eq!(ring.available(), 5);

        let mut output = [0i16; 5];
        let read = ring.read(&mut output);
        assert_eq!(read, 5);
        assert_eq!(output, data);
        assert_eq!(ring.available(), 0);
    }

    #[test]
    fn test_write_partial_space() {
        let mut ring = TtsRingBuffer::new(5);

        let data = [1i16, 2, 3, 4, 5, 6, 7];
        let written = ring.write(&data);
        assert_eq!(written, 5); // Only 5 fit
        assert_eq!(ring.available(), 5);
        assert!(ring.is_full());
    }

    #[test]
    fn test_read_partial_available() {
        let mut ring = TtsRingBuffer::new(10);

        let data = [1i16, 2, 3];
        ring.write(&data);

        let mut output = [0i16; 10];
        let read = ring.read(&mut output);
        assert_eq!(read, 3); // Only 3 available
        assert_eq!(&output[..3], &data[..]);
    }

    #[test]
    fn test_wrap_around() {
        let mut ring = TtsRingBuffer::new(5);

        // Fill partially
        ring.write(&[1, 2, 3]);

        // Read some out
        let mut output = [0i16; 2];
        ring.read(&mut output);
        assert_eq!(output, [1, 2]);

        // Write more (should wrap around): positions straddle the buffer
        // end — read_pos 2, writes land at 3, 4, then wrap to 0.
        ring.write(&[4, 5, 6]);

        // Read all. The ring held 4 samples (one was consumed above): the
        // earlier assertion of 6 counted bytes the buffer never held. The
        // implementation is correct — `TtsRingBuffer` is the live feed ring
        // (`backend_sam`, `generic_backend`), and wrap is its whole purpose.
        let mut output = [0i16; 10];
        let read = ring.read(&mut output);
        assert_eq!(read, 4);
        assert_eq!(&output[..4], &[3, 4, 5, 6][..]);
    }

    #[test]
    fn test_clear() {
        let mut ring = TtsRingBuffer::new(10);

        ring.write(&[1, 2, 3]);
        assert_eq!(ring.available(), 3);

        ring.clear();
        assert_eq!(ring.available(), 0);
        assert!(ring.is_empty());
    }

    #[test]
    fn test_empty_read() {
        let mut ring = TtsRingBuffer::new(10);

        let mut output = [0i16; 5];
        let read = ring.read(&mut output);
        assert_eq!(read, 0);
    }

    #[test]
    fn test_full_write() {
        let mut ring = TtsRingBuffer::new(3);

        ring.write(&[1, 2, 3]);
        assert!(ring.is_full());

        let written = ring.write(&[4, 5]);
        assert_eq!(written, 0); // No space
    }

    #[test]
    #[should_panic(expected = "Ring buffer capacity must be > 0")]
    fn test_zero_capacity_panics() {
        let _ring = TtsRingBuffer::new(0);
    }
}
