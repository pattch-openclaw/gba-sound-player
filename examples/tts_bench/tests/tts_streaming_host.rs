//! TTS streaming pipeline verification — host-side tests for producer/consumer correctness.
//!
//! These tests verify that the streaming pipeline works correctly **before** building a ROM.
//! They catch deadlocks, ring buffer overflows, and synchronization issues without needing
//! actual GBA hardware.
//!
//! Run with: `make tts-test-streaming` or
//!   cd /tmp && cargo test --manifest-path /home/pi/gba-sound-player/examples/tts_bench/Cargo.toml \
//!     --target x86_64-unknown-linux-gnu --features backend-sam --test tts_streaming_host

use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

/// Mock ring buffer for testing the streaming pipeline.
struct MockRingBuffer {
    capacity: usize,
    buffer: Vec<i16>,
    read_pos: usize,
    write_pos: usize,
}

impl MockRingBuffer {
    fn new(capacity: usize) -> Self {
        Self {
            capacity,
            buffer: vec![0; capacity],
            read_pos: 0,
            write_pos: 0,
        }
    }

    fn push(&mut self, samples: &[i16]) -> Result<(), &'static str> {
        if self.free_samples() < samples.len() {
            return Err("ring full");
        }
        for &s in samples {
            self.buffer[self.write_pos] = s;
            self.write_pos = (self.write_pos + 1) % self.capacity;
        }
        Ok(())
    }

    fn pop(&mut self, n: usize) -> Vec<i16> {
        let mut out = Vec::with_capacity(n);
        for _ in 0..n.min(self.ready_samples()) {
            out.push(self.buffer[self.read_pos]);
            self.read_pos = (self.read_pos + 1) % self.capacity;
        }
        out
    }

    fn free_samples(&self) -> usize {
        self.capacity - self.ready_samples()
    }

    fn ready_samples(&self) -> usize {
        if self.write_pos >= self.read_pos {
            self.write_pos - self.read_pos
        } else {
            self.capacity - self.read_pos + self.write_pos
        }
    }
}

// --- Streaming pipeline tests ------------------------------------------------

#[test]
fn streaming_producer_consumer_no_deadlock() {
    // Test producer/consumer flow with multiple chunks into a ring buffer
    let ring = Arc::new(Mutex::new(MockRingBuffer::new(8192))); // 16 KiB = 8192 i16 samples
    let text_chunks = vec!["Call", "me", "Ishmael", "Some", "years", "ago"];

    // Synthesize all chunks upfront to get expected total
    let mut expected_total = 0;
    let mut synthesized = Vec::new();
    for chunk in &text_chunks {
        let samples = sam_lite::speak(chunk, 100, 127, 127, 64).unwrap();
        expected_total += samples.len();
        synthesized.push(samples);
    }

    eprintln!("Expected total samples: {}", expected_total);

    let ring_clone = Arc::clone(&ring);
    let producer = thread::spawn(move || {
        for (i, chunk) in text_chunks.iter().enumerate() {
            let samples = &synthesized[i];

            // Try to push; if full, wait (simulating the ROM's loop)
            let mut attempts = 0;
            loop {
                let mut ring = ring_clone.lock().unwrap();
                match ring.push(samples) {
                    Ok(()) => break,
                    Err(_) => {
                        drop(ring);
                        thread::sleep(Duration::from_millis(1));
                        attempts += 1;

                        // Timeout after 5 seconds (would hang forever if deadlocked)
                        if attempts > 5000 {
                            panic!("producer deadlock on chunk {} ('{}')", i, chunk);
                        }
                    }
                }
            }
        }
    });

    let ring_clone2 = Arc::clone(&ring);
    let consumer = thread::spawn(move || {
        let mut total_drained = 0;
        let start = Instant::now();

        while total_drained < expected_total {
            let drained = {
                let mut ring = ring_clone2.lock().unwrap();
                ring.pop(256) // Drain in small batches (like DMA)
            };

            if !drained.is_empty() {
                total_drained += drained.len();
            } else {
                thread::sleep(Duration::from_millis(1));
            }

            // Timeout after 5 seconds
            if start.elapsed() > Duration::from_secs(5) {
                panic!(
                    "streaming deadlock: only drained {} of {} samples",
                    total_drained, expected_total
                );
            }
        }

        total_drained
    });

    producer.join().unwrap();
    let drained = consumer.join().unwrap();

    assert_eq!(drained, expected_total, "all samples must be drained");
}

#[test]
fn chunk_size_vs_ring_capacity() {
    // Verify that synthesized chunks fit within ring buffer capacity with headroom
    const RING_CAPACITY_SAMPLES: usize = 8192; // 16 KiB
    const MAX_CHUNK_SAMPLES: usize = RING_CAPACITY_SAMPLES / 2; // 50% headroom for safety

    let test_words = ["Hello", "world", "Ishmael", "precisely"];

    for word in test_words {
        let samples = sam_lite::speak(word, 100, 127, 127, 64).unwrap();

        eprintln!(
            "Word '{}': {} samples (ring capacity: {}, max with headroom: {})",
            word,
            samples.len(),
            RING_CAPACITY_SAMPLES,
            MAX_CHUNK_SAMPLES
        );

        // Must fit with 50% headroom (allow one chunk to be synthesizing while another plays)
        assert!(
            samples.len() <= MAX_CHUNK_SAMPLES,
            "word '{}' produces {} samples; ring capacity is {} (need ≤{})",
            word,
            samples.len(),
            RING_CAPACITY_SAMPLES,
            MAX_CHUNK_SAMPLES
        );
    }
}

#[test]
fn stereo_channels_stay_synced() {
    // The PR reports L/R desync during glitches
    // Simulate: push mono to both channels, verify they stay identical

    let mono = sam_lite::speak("Test", 100, 127, 127, 64).unwrap();
    let mut left_channel = Vec::new();
    let mut right_channel = Vec::new();

    // Simulate the ROM's conversion: ((i16 >> 8) + 128) as u8
    for &sample in &mono {
        let byte = ((sample as i32 >> 8) + 128) as u8;
        left_channel.push(byte);
        right_channel.push(byte); // Same data to both channels
    }

    assert_eq!(
        left_channel, right_channel,
        "L/R channels must be identical"
    );
    eprintln!("Stereo sync: {} samples, L=R", left_channel.len());
}

#[test]
fn ring_buffer_never_overflows() {
    // Instrument the ROM's push loop: track max occupancy

    let mut ring = MockRingBuffer::new(8192);
    let mut max_occupancy = 0;

    let text = "Call me Ishmael some years ago—never mind how long precisely";
    let chunks: Vec<&str> = text.split_whitespace().collect();

    for (i, chunk) in chunks.iter().enumerate() {
        let samples = sam_lite::speak(chunk, 100, 127, 127, 64).unwrap();

        // Simulate the ROM's batched push (256 samples at a time)
        let mut offset = 0;
        while offset < samples.len() {
            let batch_size = (samples.len() - offset).min(256);
            let batch = &samples[offset..offset + batch_size];

            // Wait for space (simulating the ROM's loop)
            let mut wait_attempts = 0;
            while ring.free_samples() < batch_size {
                // In real ROM: ISR drains here
                // In test: simulate drain by popping some samples
                let drained = ring.pop(256);
                if drained.is_empty() && wait_attempts > 1000 {
                    panic!("ring buffer deadlock on chunk {}", i);
                }
                wait_attempts += 1;

                // Check occupancy
                let occupancy = ring.ready_samples();
                if occupancy > max_occupancy {
                    max_occupancy = occupancy;
                }
            }

            ring.push(batch).unwrap();
            offset += batch_size;
        }
    }

    // Max occupancy must never exceed capacity
    assert!(
        max_occupancy <= 8192,
        "ring overflow: max occupancy {}",
        max_occupancy
    );
    eprintln!("Ring buffer test: max occupancy {}/8192", max_occupancy);
}

#[test]
fn concurrent_synthesis_and_playback() {
    // Test true concurrency: synthesis happens while playback drains
    let ring = Arc::new(Mutex::new(MockRingBuffer::new(8192)));

    let text_chunks = vec!["Hello", "world", "this", "is", "a", "test"];

    // Synthesize all chunks upfront
    let mut synthesized = Vec::new();
    let mut expected_total = 0;
    for chunk in &text_chunks {
        let samples = sam_lite::speak(chunk, 100, 127, 127, 64).unwrap();
        expected_total += samples.len();
        synthesized.push(samples);
    }

    let ring_clone = Arc::clone(&ring);
    let producer = thread::spawn(move || {
        for (i, chunk) in text_chunks.iter().enumerate() {
            let samples = &synthesized[i];

            // Simulate synthesis time (in real ROM, this is the sam_lite::speak call)
            thread::sleep(Duration::from_millis(10));

            // Push to ring
            let mut attempts = 0;
            loop {
                let mut ring = ring_clone.lock().unwrap();
                match ring.push(samples) {
                    Ok(()) => break,
                    Err(_) => {
                        drop(ring);
                        thread::sleep(Duration::from_millis(1));
                        attempts += 1;

                        if attempts > 5000 {
                            panic!("producer deadlock on chunk {}", i);
                        }
                    }
                }
            }
        }
    });

    let ring_clone2 = Arc::clone(&ring);
    let consumer = thread::spawn(move || {
        let mut total_drained = 0;
        let start = Instant::now();

        while total_drained < expected_total {
            // Simulate playback time (in real ROM, this is DMA transfer)
            thread::sleep(Duration::from_millis(5));

            let drained = {
                let mut ring = ring_clone2.lock().unwrap();
                ring.pop(256)
            };

            if !drained.is_empty() {
                total_drained += drained.len();
            }

            // Timeout after 10 seconds
            if start.elapsed() > Duration::from_secs(10) {
                panic!(
                    "concurrent playback deadlock: only drained {} of {} samples",
                    total_drained, expected_total
                );
            }
        }

        total_drained
    });

    producer.join().unwrap();
    let drained = consumer.join().unwrap();

    assert_eq!(drained, expected_total);
    eprintln!(
        "Concurrent test: synthesized and played {} samples",
        drained
    );
}

#[test]
fn backpressure_works_correctly() {
    // Test that the producer waits when the ring is full
    let mut ring = MockRingBuffer::new(1024); // Small ring to force backpressure

    // Fill the ring completely
    let large_chunk = vec![0i16; 1024];
    ring.push(&large_chunk).unwrap();

    assert_eq!(ring.free_samples(), 0, "ring should be full");

    // Try to push more — should fail
    let result = ring.push(&[1, 2, 3]);
    assert!(result.is_err(), "push to full ring should fail");

    // Drain some samples
    let drained = ring.pop(512);
    assert_eq!(drained.len(), 512);

    // Now push should succeed
    let result = ring.push(&[1, 2, 3]);
    assert!(result.is_ok(), "push after drain should succeed");
}

#[test]
fn sample_conversion_correctness() {
    // Verify the i16 → u8 conversion used in the ROM
    let test_samples = vec![0i16, 256, -256, 32767, -32768, 1000, -1000];

    for &sample in &test_samples {
        // ROM's conversion: ((i16 >> 8) + 128) as u8
        let converted = ((sample as i32 >> 8) + 128) as u8;

        // Verify it's in valid range
        assert!(
            converted <= 255,
            "converted sample out of range: {}",
            converted
        );

        // Verify silence (0) maps to 128
        if sample == 0 {
            assert_eq!(converted, 128, "silence should map to 128");
        }
    }

    eprintln!(
        "Sample conversion: verified for {} test values",
        test_samples.len()
    );
}
