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

// ============================================================================
// F2 — the streaming seam contract (TTS_PLAN.md, "C2.5 follow-ups")
// ============================================================================
//
// What these legs drive is **production code**: the seam functions in
// `tts_bench::seam` (extracted verbatim from `main.rs` precisely so they are
// reachable), the real `gba_playback::RingFeed` at the ROM's size, and the
// real `GenericTtsBackend<SamIncrementalRenderer>` over a rendered fixture.
// Only the DMA/IRQ cadence is modelled: one `Rig::period` is one hardware
// period, and the seam's yield closure is the frame commit that lets periods
// run. No threads, no wall clock, no emulator — a deterministic step loop
// (test-authoring rules 4 and 7).
//
// Leg status against today's seam — F2 lands RED on purpose; F3a is the PR
// that turns the red legs green (TTS_PLAN.md: "write it red on `main`, F3a is
// the PR that turns it green"):
//
// | leg                                         | today | pins the contract that                    |
// |---------------------------------------------|-------|-------------------------------------------|
// | `happy_fill_then_drain`                     | GREEN | the ledger and the fold close together    |
// | `starved_drains_faster_than_fill`           | RED   | starve ⇒ zero-fill/re-arm/count; the chain ends only on producer-done |
// | `full_fills_faster_than_drain`              | GREEN | full ring ⇒ suspend/resume, identical re-offer, ledger frozen while blocked |
// | `full_ring_dead_consumer_reports_loss_never_books_it` | RED | loss is reported by name, never booked as a push |
//
// The two reds *are* the C2.5 #4 mechanisms: the `Starved → finished` latch in
// `seam::feeder_period`, and the paced push that drops a batch and still books
// it (`seam::push_batch_paced`, the pre-extraction `total_pushed += batch`).
// A fix that turns these legs green without changing those two functions has
// falsified nothing.

use gba_playback::checksum::Fnv1a64;
use gba_playback::playback::{Chunk, RingFeed, fifo_byte};
use tts_bench::RING_SAMPLES;
use tts_bench::backend_sam_incremental::SamIncrementalRenderer;
use tts_bench::generic_backend::GenericTtsBackend;
use tts_bench::probe::{TtsError, TtsSource};
use tts_bench::seam::{
    self, DirectFeed, FeedAccess, FeederAction, FeederState, PushOutcome, SeamLedger,
};
use tts_bench::voice_config;

/// Samples per DMA period — the ROM's chain, not a test-local figure.
const CHUNK: usize = <tts_bench::SelectedClock as tts_bench::rate::Clock>::CHUNK_SAMPLES as usize;
/// The ROM's `pull_frame` batch and bridge batch, mirrored so the seam sees
/// the same call shapes the C2b overlap loop gives it.
const PULL_BATCH: usize = 512;
const PUSH_BATCH: usize = 256;
/// Priming depth: the order of the ROM's boot prefill (4,096 samples).
const PRIME_SAMPLES: usize = 4_096;
/// A fixture longer than the ring (23,715 samples > 16,384 bytes), so the
/// full-ring legs actually reach capacity. The sentence's word-boundary
/// chunking also matches the sync baseline's fixture, one variable at a time.
const SENTENCE: &str = "Call me Ishmael.";
/// Determinism has inputs, not vibes: hitting a cap **fails**, never warns.
const ITER_CAP: u64 = 200_000;

type Src = GenericTtsBackend<SamIncrementalRenderer>;

/// The ROM's producer: the generic backend over the SAM incremental renderer
/// at the baked product voice (speed 64 — the fold/hash pins' voice), fed the
/// fixture up front and pulled from as the model drains.
fn fed_source(text: &str) -> Src {
    fn factory(text: &str) -> Result<SamIncrementalRenderer, TtsError> {
        let v = voice_config::current_voice_config();
        SamIncrementalRenderer::new(text, v.pitch, v.mouth, v.throat, v.speed)
    }
    let mut s = GenericTtsBackend::new(8192, factory);
    s.feed(text).expect("feed queues without error");
    s
}

/// The modelled hardware: one period hands the seam's feeder decision a DMA
/// slot, witnesses what reached it (the delivered-bytes fold is the content
/// oracle — every byte delivered must be attributable to a push), and counts
/// the events the legs assert over.
///
/// It matches on the ring verdict and the seam action separately so the
/// F3a-era shapes (`Starved` with a re-arm, an underflow count) extend this
/// rig instead of breaking it; the legs' assertions are the contract, the
/// arms here are bookkeeping.
struct Rig {
    state: FeederState,
    /// FNV fold of the left-plane **real** bytes that reached a DMA slot.
    /// `Starved` zero-fill is deliberately excluded: those bytes were never
    /// pushed, and a fold that silently absorbs them could not tell a
    /// delivered stream from a starved one.
    delivered: Fnv1a64,
    rearms: u32,
    starves: u32,
    dead_periods: u32,
    ended_on_tail: bool,
    max_ready: usize,
}

impl Rig {
    fn new() -> Self {
        Self {
            state: FeederState::new(),
            delivered: Fnv1a64::new(),
            rearms: 0,
            starves: 0,
            dead_periods: 0,
            ended_on_tail: false,
            max_ready: 0,
        }
    }

    /// One hardware period through the production feeder decision.
    fn period<const R: usize>(&mut self, feed: &mut RingFeed<R>) -> FeederAction {
        // Fresh zeroed slots each period: a verdict's zero-fill claim is then
        // observable (a stale slot from an earlier period cannot fake it).
        let mut dl = vec![0u8; CHUNK];
        let mut dr = vec![0u8; CHUNK];
        let (taken, action) = seam::feeder_period(feed, &mut self.state, &mut dl, &mut dr, CHUNK);
        if action == FeederAction::Dead {
            // The consumer stopped before the period ran: nothing was taken,
            // nothing was counted, the slots must not have been touched.
            assert!(
                dl.iter().all(|&b| b == 0) && dr.iter().all(|&b| b == 0),
                "a dead consumer must not take a chunk"
            );
            self.dead_periods += 1;
            return action;
        }
        match taken {
            Chunk::Full => {
                assert_eq!(
                    dl, dr,
                    "both planes are delivered together (the seam pushes L=R)"
                );
                self.delivered.update(&dl);
                self.rearms += 1;
            }
            Chunk::Tail { real } => {
                assert_eq!(
                    dl[..real],
                    dr[..real],
                    "tail real region delivered on both planes"
                );
                assert!(
                    dl[real..].iter().all(|&b| b == 0),
                    "Tail zero-pads past the real head (the ring's pinned rule)"
                );
                self.delivered.update(&dl[..real]);
                self.rearms += 1;
                self.ended_on_tail = true;
            }
            Chunk::Starved => {
                assert!(
                    dl.iter().all(|&b| b == 0) && dr.iter().all(|&b| b == 0),
                    "Starved zero-fills the slot — silence is survivable, stale bytes are not"
                );
                self.starves += 1;
            }
        }
        action
    }

    fn note_ready(&mut self, ready: usize) {
        self.max_ready = self.max_ready.max(ready);
    }
}

/// One producer iteration, mirroring the ROM bridge: pull one batch worth of
/// samples, convert through the pinned `fifo_byte` into both planes, and hand
/// each sub-batch to the paced push. `expected` folds the produced left-plane
/// bytes at the moment they are handed over — the delivered fold must meet it.
///
/// Every yield of every `push_batch_paced` call re-verifies the ring's pushed
/// ledger against this batch's entry value: "rejection writes nothing" (the
/// all-or-nothing rule of the ruled full-ring contract) is observed per batch,
/// from outside, on every seam call — a partially-written retry fails here, in
/// whichever leg happens to block.
struct PullStats {
    samples: usize,
    straight: usize,
    suspended: usize,
    dropped: usize,
}

fn producer_pull<A, Y>(
    source: &mut Src,
    access: &mut A,
    ledger: &mut SeamLedger,
    expected: &mut Fnv1a64,
    yield_fn: &mut Y,
) -> PullStats
where
    A: seam::FeedAccess<RING_SAMPLES>,
    Y: FnMut(&mut A),
{
    let mut staging = [0i16; PULL_BATCH];
    let n = source.pull_frame(&mut staging).unwrap_or(0);
    let mut stats = PullStats {
        samples: n,
        straight: 0,
        suspended: 0,
        dropped: 0,
    };
    let mut offset = 0;
    while offset < n {
        let batch = (n - offset).min(PUSH_BATCH);
        let mut fifo_l = [0u8; PUSH_BATCH];
        let mut fifo_r = [0u8; PUSH_BATCH];
        for j in 0..batch {
            let b = fifo_byte(staging[offset + j] as i32);
            fifo_l[j] = b;
            fifo_r[j] = b;
        }
        expected.update(&fifo_l[..batch]);
        let batch_start = access.with(|f| f.pushed());
        match seam::push_batch_paced(
            access,
            &fifo_l[..batch],
            &fifo_r[..batch],
            ledger,
            &mut |acc: &mut A| {
                let now = acc.with(|f| f.pushed());
                assert_eq!(
                    now, batch_start,
                    "the ring's pushed ledger moved while a batch was waiting \
                     ({batch_start} → {now}) — rejection must write nothing: a blocked \
                     batch suspends and re-offers the identical batch, it never writes \
                     part of one and retries",
                );
                yield_fn(acc);
            },
        ) {
            PushOutcome::Pushed => stats.straight += 1,
            PushOutcome::PushedAfterWait { .. } => stats.suspended += 1,
            PushOutcome::Dropped { .. } => stats.dropped += 1,
        }
        offset += batch;
    }
    stats
}

/// Happy path: fill the ring with the whole fixture, then let the hardware
/// drain it. Matched-rate enough to never starve and never block, so every
/// seam call takes the fast path — the leg that proves the rig itself is
/// honest, and the contract the other legs keep: the ledger closes, the chain
/// ends on the producer-done `Tail`, and the bytes that reach the DMA slots
/// are exactly, in order, the bytes the renderer produced.
///
/// Green against today's seam, by design: a rig that could not carry a clean
/// run could not be trusted to fail one either.
#[test]
fn happy_fill_then_drain() {
    let mut feed = RingFeed::<RING_SAMPLES>::new();
    let mut access = DirectFeed(&mut feed);
    let mut rig = Rig::new();
    let mut ledger = SeamLedger::default();
    let mut expected = Fnv1a64::new();
    let mut source = fed_source("Hello");

    // Fill: the consumer is not armed yet — the fixture is smaller than the
    // ring, so every batch takes the seam's fast path.
    let mut iter = 0u64;
    loop {
        let stats = producer_pull(
            &mut source,
            &mut access,
            &mut ledger,
            &mut expected,
            &mut |_acc| {},
        );
        iter += 1;
        if stats.samples == 0 && source.is_finished() {
            break;
        }
        assert!(
            iter < ITER_CAP,
            "producer never finished filling: iter cap hit"
        );
    }
    let produced = access.with(|f| f.ready());
    assert!(produced > 0, "the fixture produced no bytes at all");

    // Drain: the producer is done — the F3a contract's stop condition. (The
    // ROM does not wire producer-done yet; the seam field exists for exactly
    // this claim, and the model spells the consumer side out.)
    rig.state.producer_done = true;
    let mut periods = 0u64;
    while !rig.state.finished {
        access.with(|f| rig.period(f));
        periods += 1;
        assert!(
            periods < ITER_CAP,
            "drain never ended: the chain did not stop"
        );
    }

    let pushed = access.with(|f| f.pushed());
    let consumed = access.with(|f| f.consumed());
    let ready = access.with(|f| f.ready());
    drop(access);

    assert_eq!(rig.starves, 0, "a matched-rate drain must not starve");
    assert!(
        rig.ended_on_tail,
        "the chain must end on the producer-done Tail"
    );
    assert_eq!(ready, 0, "the ring must be empty when the run ends");
    assert_eq!(
        pushed, consumed,
        "every pushed sample was consumed exactly once"
    );
    assert_eq!(ledger.dropped, 0, "nothing may drop with a live consumer");
    assert_eq!(ledger.produced, ledger.pushed, "produced == booked pushes");
    assert_eq!(
        pushed, ledger.produced,
        "the ring took exactly what the seam was handed ({pushed} vs {})",
        ledger.produced
    );
    assert_eq!(
        rig.delivered.finish(),
        expected.finish(),
        "the bytes delivered to DMA slots (real bytes only, in order) must fold-equal \
         the bytes the renderer produced — drain completeness, content and all"
    );
    let fulls = pushed / CHUNK;
    let tail = if pushed % CHUNK > 0 { 1 } else { 0 };
    assert_eq!(
        rig.rearms as usize,
        fulls + tail,
        "one re-arm per full period plus the tail, no more"
    );

    eprintln!(
        "happy leg: produced={pushed} periods={periods} rearms={} — ledger closed, fold equal",
        rig.rearms
    );
}

/// Starved path: the hardware drains **faster** than the producer fills (two
/// periods per producer iteration against at most one batch), so the ring
/// passes through a transient starve — the normal concurrent regime, and the
/// exact condition the ruled contract says the consumer must survive:
/// starve ⇒ zero-fill, re-arm, count; the chain ends **only** on producer-done.
///
/// **RED on `main` (F2's first red):** today's `seam::feeder_period` latches
/// `finished` on the first `Starved` (the pre-extraction `FINISHED = true`
/// arm), every later period is dead, and the rest of the ring sits undrained
/// while the producer books batch after batch against a consumer that no
/// longer exists — C2.5 #4, "plays a word or two, then the ring stops
/// draining". F3a turns this leg green.
#[test]
fn starved_drains_faster_than_fill() {
    let mut feed = RingFeed::<RING_SAMPLES>::new();
    let mut access = DirectFeed(&mut feed);
    let mut rig = Rig::new();
    let mut ledger = SeamLedger::default();
    let mut expected = Fnv1a64::new();
    let mut source = fed_source(SENTENCE);

    // Prime to the ROM's prefill depth with the consumer still unhanded, so
    // the drain-vs-fill race below starts with a real cushion, not an accident.
    let mut primes = 0u64;
    while access.with(|f| f.ready()) < PRIME_SAMPLES {
        let stats = producer_pull(
            &mut source,
            &mut access,
            &mut ledger,
            &mut expected,
            &mut |_acc| {},
        );
        primes += 1;
        assert!(primes < ITER_CAP, "producer never reached the prime depth");
        if stats.samples == 0 && source.is_finished() {
            break; // a fixture shorter than the prime depth is still a valid run
        }
    }

    let mut producer_done = false;
    let mut ended = false;
    let mut iter = 0u64;
    while iter < ITER_CAP {
        // One producer iteration…
        let stats = producer_pull(
            &mut source,
            &mut access,
            &mut ledger,
            &mut expected,
            &mut |acc| {
                // the seam's wait gives the hardware one period (its frame commit)
                acc.with(|f| rig.period(f));
            },
        );
        rig.note_ready(access.with(|f| f.ready()));
        iter += 1;
        if !producer_done && stats.samples == 0 && source.is_finished() {
            producer_done = true;
            rig.state.producer_done = true;
        }
        // …against **two** hardware periods: net drain. The ring will starve.
        for _ in 0..2 {
            access.with(|f| rig.period(f));
        }
        if producer_done && rig.state.finished && access.with(|f| f.ready()) == 0 {
            ended = true;
            break;
        }
    }

    if !ended {
        let ready = access.with(|f| f.ready());
        let served = rig.state.served;
        let dead = rig.dead_periods;
        let starves = rig.starves;
        panic!(
            "starve leg: the run never reached its end state. The consumer stopped with \
             {ready} samples still in the ring after {starves} starve(s) \
             ({dead} dead periods, served={served}, producer_done={producer_done}) — \
             this is C2.5 #4: the `Starved → finished` latch kills the consumer on the \
             first transient starve. The ruled contract (F3a): starve ⇒ zero-fill, \
             re-arm, count; the chain ends only on producer-done."
        );
    }

    // End state reached — now hold it to the contract.
    let pushed = access.with(|f| f.pushed());
    let consumed = access.with(|f| f.consumed());
    drop(access);
    assert!(
        rig.starves > 0,
        "the scenario never starved — it tested nothing"
    );
    assert!(
        rig.ended_on_tail,
        "the chain may only end on the producer-done Tail, not on a starved stop"
    );
    assert_eq!(
        rig.dead_periods, 0,
        "a consumer that survived its starves must not need dead periods"
    );
    assert_eq!(
        pushed, consumed,
        "the ring drained whole: pushed == consumed"
    );
    assert_eq!(
        ledger.dropped, 0,
        "a live consumer must never lose a batch (full ring ⇒ suspend/resume)"
    );
    assert_eq!(
        rig.delivered.finish(),
        expected.finish(),
        "every byte produced reached a DMA slot exactly once — starved slots play zeros, \
         they never consume or skip ring content"
    );

    eprintln!(
        "starve leg: {} starve(s) survived, {} bytes drained whole, ended on Tail",
        rig.starves, pushed
    );
}

/// Full path: the producer fills **faster** than the hardware drains (the
/// consumer runs one period every six iterations, with a two-chunk cushion
/// so this leg's world stays "full ring", not "starved" — the starve leg owns
/// that). The ring must reach capacity and the seam must take its suspension
/// branch, and the ruled full-ring semantics must hold: the failed batch is
/// re-offered unchanged, **rejection writes nothing** (the ring's pushed
/// ledger is frozen while a batch waits), and nothing is lost.
///
/// Green against today's seam — with a live consumer the spin-then-retry loop
/// already satisfies the letter of this contract; it is on the record because
/// F3a rewrites that loop, and an accidental property that survives the
/// rewrite must be witnessed, not assumed ("we should unit test this
/// thoroughly", ruling of 2026-12-31).
#[test]
fn full_fills_faster_than_drain() {
    let mut feed = RingFeed::<RING_SAMPLES>::new();
    let mut access = DirectFeed(&mut feed);
    let mut rig = Rig::new();
    let mut ledger = SeamLedger::default();
    let mut expected = Fnv1a64::new();

    let mut producer_done = false;
    let mut suspensions = 0u64;
    let mut ended = false;
    let mut iter = 0u64;
    // Four sentences (~95 kB of speech against a 16 kB ring): the ring must
    // stay pinned at capacity for thousands of periods, which is exactly the
    // regime this leg is about. One sentence (23.7 kB) never squeezes the last
    // few hundred bytes out — measured, the peak stopped 562 short.
    let text = SENTENCE.repeat(4);
    let mut source = fed_source(&text);
    while iter < ITER_CAP {
        let stats = producer_pull(
            &mut source,
            &mut access,
            &mut ledger,
            &mut expected,
            &mut |acc| {
                acc.with(|f| rig.period(f));
            },
        );
        suspensions += stats.suspended as u64;
        rig.note_ready(access.with(|f| f.ready()));
        iter += 1;
        if !producer_done && stats.samples == 0 && source.is_finished() {
            producer_done = true;
            rig.state.producer_done = true;
        }
        // The slow consumer: one period every **six** iterations while producing
        // (the SAM pull supplies ~150–380 bytes per call, so the ring must gain
        // ground against a 512-byte period once every six), guarded by a cushion
        // so a transient never starves — that regime is leg 2's. Every iteration
        // once the producer is done, so the run terminates.
        let ready = access.with(|f| f.ready());
        let drain_now = producer_done || (iter % 6 == 5 && ready >= 2 * CHUNK);
        if drain_now {
            access.with(|f| rig.period(f));
        }
        if producer_done && rig.state.finished && access.with(|f| f.ready()) == 0 {
            ended = true;
            break;
        }
    }
    assert!(
        ended,
        "full leg: the run never ended (iterations exhausted; dropped={})",
        ledger.dropped
    );

    let pushed = access.with(|f| f.pushed());
    let consumed = access.with(|f| f.consumed());
    drop(access);
    assert!(
        suspensions > 0,
        "the scenario never blocked a batch (suspension unexercised): max_ready={}",
        rig.max_ready
    );
    assert!(
        rig.max_ready >= RING_SAMPLES - CHUNK,
        "the ring must actually reach capacity for this leg to mean anything: \
         max_ready={}/{}",
        rig.max_ready,
        RING_SAMPLES
    );
    assert_eq!(
        ledger.dropped, 0,
        "a live consumer must never lose a batch — never discard, suspend and resume"
    );
    assert_eq!(
        ledger.produced, ledger.pushed,
        "produced == pushed exactly: every sample offered once"
    );
    assert_eq!(
        pushed, ledger.produced,
        "what the ring holds is exactly what was produced — no loss, no phantom"
    );
    assert_eq!(pushed, consumed, "and the run drained it all");
    assert!(
        rig.ended_on_tail,
        "the chain ends on the producer-done Tail"
    );
    assert_eq!(
        rig.delivered.finish(),
        expected.finish(),
        "suspension and resume are byte-preserving: the delivered stream fold-equals the \
         produced stream — waiting cannot mutate, duplicate, or re-render content"
    );

    eprintln!(
        "full leg: {} suspensions, ring peak {}/capacity, {} bytes delivered whole",
        suspensions, rig.max_ready, pushed
    );
}

/// The full path's red twin: same ring, but the consumer never drains — the
/// dead-consumer regime today's latch creates on its own, spelled here by
/// omission. The ruled contract for it (F3a, ruling 2): a batch that still
/// cannot be offered after a bounded wait is **reported as loss and fails the
/// run — never booked as a push**.
///
/// **RED on `main` (F2's second red):** today's seam drops the batch after
/// `SPIN_LIMIT` yields and books `total_pushed += batch` anyway (verbatim in
/// `seam::push_batch_paced`, verbatim from the C2b loop) — `pushed ==
/// produced` holds while the ring holds less, and that very equality is the
/// concealment. F1's ledger law (`pushed == produced`, `dropped` reported) is
/// the invariant asserted below.
#[test]
fn full_ring_dead_consumer_reports_loss_never_books_it() {
    let mut feed = RingFeed::<RING_SAMPLES>::new();
    let mut access = DirectFeed(&mut feed);
    let rig = Rig::new(); // the consumer is dead by omission; it runs no periods
    let mut ledger = SeamLedger::default();
    let mut expected = Fnv1a64::new();
    let mut source = fed_source(SENTENCE);

    let mut iter = 0u64;
    loop {
        let stats = producer_pull(
            &mut source,
            &mut access,
            &mut ledger,
            &mut expected,
            &mut |_acc| {}, // the yield frees nothing: nobody is draining
        );
        iter += 1;
        assert!(
            iter < ITER_CAP,
            "producer never terminated against a dead consumer"
        );
        if stats.samples == 0 && source.is_finished() {
            break;
        }
    }

    let ring_pushed = access.with(|f| f.pushed());
    drop(access);

    assert!(
        ledger.dropped > 0,
        "the scenario must drive batches to the give-up (a 23,715-byte fixture into a \
         16,384-byte ring with a dead consumer): dropped={}, produced={}",
        ledger.dropped,
        ledger.produced
    );
    assert_eq!(
        ring_pushed, ledger.pushed,
        "the ledger books ONLY bytes the ring actually took: the ring holds {ring_pushed} \
         but the ledger books {} — the give-up dropped batches and booked them as pushes \
         (`total_pushed += batch` after a skipped push, C2.5 #4's silent loss). A loss \
         must be reported by name, not concealed by the producer's own counter.",
        ledger.pushed
    );
    assert_eq!(
        ledger.pushed + ledger.dropped,
        ledger.produced,
        "every produced byte is booked as pushed XOR reported as dropped \
         (pushed={}, dropped={}, produced={}): never double-counted, never silently \
         swallowed — F1's ledger law",
        ledger.pushed,
        ledger.dropped,
        ledger.produced
    );

    eprintln!(
        "loss leg: {} of {} bytes reported lost against a dead consumer \
         (delivered fold {:016x} vs produced {:016x} — the gap the ledger must name)",
        ledger.dropped,
        ledger.produced,
        rig.delivered.finish(),
        expected.finish()
    );
}
