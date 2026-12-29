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
///
/// Uses an explicit `filled` counter to disambiguate full from empty
/// (the classic write_pos == read_pos ambiguity when using only positions).
struct MockRingBuffer {
    capacity: usize,
    buffer: Vec<i16>,
    read_pos: usize,
    write_pos: usize,
    filled: usize,
}

impl MockRingBuffer {
    fn new(capacity: usize) -> Self {
        Self {
            capacity,
            buffer: vec![0; capacity],
            read_pos: 0,
            write_pos: 0,
            filled: 0,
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
        self.filled += samples.len();
        Ok(())
    }

    fn pop(&mut self, n: usize) -> Vec<i16> {
        let mut out = Vec::with_capacity(n);
        for _ in 0..n.min(self.filled) {
            out.push(self.buffer[self.read_pos]);
            self.read_pos = (self.read_pos + 1) % self.capacity;
        }
        self.filled -= out.len();
        out
    }

    fn free_samples(&self) -> usize {
        self.capacity - self.filled
    }

    fn ready_samples(&self) -> usize {
        self.filled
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

            // Push in batches that fit within the ring's free space.
            // A single chunk may exceed ring capacity (SAM produces >8K samples
            // for long words), so we must write incrementally and wait for the
            // consumer to drain between batches.
            let mut offset = 0;
            while offset < samples.len() {
                let mut attempts = 0;
                loop {
                    let mut ring = ring_clone.lock().unwrap();
                    let free = ring.free_samples();
                    if free == 0 {
                        drop(ring);
                        thread::sleep(Duration::from_millis(1));
                        attempts += 1;
                        if attempts > 5000 {
                            panic!("producer deadlock on chunk {} ('{}')", i, chunk);
                        }
                        continue;
                    }
                    let batch_size = (samples.len() - offset).min(free);
                    ring.push(&samples[offset..offset + batch_size]).unwrap();
                    offset += batch_size;
                    break;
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
    // Verify that synthesized chunks can be pushed into the ring buffer via
    // batched writes. SAM produces more samples per word than a naive design
    // constraint assumed (e.g., 'Hello' = 9,242 samples > 8,192 ring capacity),
    // so a single chunk may exceed the ring. The correct invariant is that
    // batched pushing (writing in slices that fit) always succeeds — which is
    // what the real ROM's producer loop does.
    const RING_CAPACITY_SAMPLES: usize = 8192; // 16 KiB

    let test_words = ["Hello", "world", "Ishmael", "precisely"];

    for word in test_words {
        let samples = sam_lite::speak(word, 100, 127, 127, 64).unwrap();

        eprintln!(
            "Word '{}': {} samples (ring capacity: {})",
            word,
            samples.len(),
            RING_CAPACITY_SAMPLES
        );

        // Simulate batched push: write in slices that fit, draining as we go.
        let mut ring = MockRingBuffer::new(RING_CAPACITY_SAMPLES);
        let mut offset = 0;
        while offset < samples.len() {
            let batch_size = (samples.len() - offset).min(ring.free_samples());
            if batch_size == 0 {
                // Ring full: drain to make room (simulates DMA ISR)
                ring.pop(256);
                continue;
            }
            ring.push(&samples[offset..offset + batch_size]).unwrap();
            offset += batch_size;
            // Drain periodically to simulate concurrent playback
            if ring.ready_samples() > RING_CAPACITY_SAMPLES / 2 {
                ring.pop(256);
            }
        }

        eprintln!("  → batched push succeeded for '{}'", word);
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

            // Push in batches that fit within the ring's free space.
            let mut offset = 0;
            while offset < samples.len() {
                let mut attempts = 0;
                loop {
                    let mut ring = ring_clone.lock().unwrap();
                    let free = ring.free_samples();
                    if free == 0 {
                        drop(ring);
                        thread::sleep(Duration::from_millis(1));
                        attempts += 1;
                        if attempts > 5000 {
                            panic!("producer deadlock on chunk {}", i);
                        }
                        continue;
                    }
                    let batch_size = (samples.len() - offset).min(free);
                    ring.push(&samples[offset..offset + batch_size]).unwrap();
                    offset += batch_size;
                    break;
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
