# Option D: Flow-Controlled Synthesis Analysis

**Date**: 2026-12-29  
**Status**: Proposed alternative to Options A/B/C  
**Related**: PR #342, `DESIGNS.md` §10 "Concurrent Playback Architecture"

---

## The Core Insight

Options A/B/C all try to **make the problem fit** by changing chunk sizes, buffer sizes, or sample rates. Option D instead **makes synthesis respect the ring's actual capacity**:

> **The producer should synthesize only as much audio as the ring can hold right now, then stop and wait for the consumer to drain before synthesizing more.**

This is the **correct streaming architecture** — the ring buffer exists precisely to enable dynamic concurrent fill/drain with backpressure.

---

## How It Would Work

### Current Architecture (Broken)

```rust
// Synthesize entire word at once
let samples = sam_lite::speak("Hello", ...)?;  // Returns 16,384 samples

// Try to push to ring
while offset < samples.len() {
    // Wait for space... but ring is only 8,192 samples!
    // DEADLOCK: can't fit 16K into 8K ring
}
```

**Problem**: `sam_lite::speak()` synthesizes the **entire utterance** into a fixed 16 KiB buffer before returning. There's no way to ask for "just 4,096 samples please."

### Proposed Architecture (Flow-Controlled)

```rust
// Check available space in ring
let free_space = ring.free_samples();  // e.g., 4,096 samples

// Synthesize only what fits (or a safe fraction)
let target_samples = (free_space / 2).min(MAX_CHUNK_SAMPLES);

// Call sam-lite with a size hint (requires engine change)
let samples = sam_lite::speak_limited(text, ..., target_samples)?;

// Push to ring
ring.push(&samples)?;

// If ring is now full, stop and wait for drain
if ring.free_samples() < MIN_HEADROOM {
    // Producer pauses here until consumer drains
}
```

**Key change**: sam-lite needs a **size-limited synthesis API** that stops after producing N samples.

---

## Implementation Requirements

### 1. sam-lite API Change

**Current**:
```rust
pub fn speak(text: &str, pitch: u8, mouth: u8, throat: u8, speed: u8) 
    -> Result<Vec<i16>, ReciterError>
```

**Proposed addition**:
```rust
pub fn speak_limited(
    text: &str, 
    pitch: u8, 
    mouth: u8, 
    throat: u8, 
    speed: u8,
    max_samples: usize  // NEW: stop after this many samples
) -> Result<Vec<i16>, ReciterError>
```

**Implementation**: The renderer's main loop checks `output_buffer.len() >= max_samples` and breaks early. This is a **small change** to sam-lite's renderer (~20 lines).

### 2. Producer Loop Change

**Current** (simplified):
```rust
for chunk in chunks {
    let samples = sam_lite::speak(chunk, ...)?;
    push_to_ring(samples);  // May deadlock if samples > ring capacity
}
```

**Proposed**:
```rust
let mut text_queue = VecDeque::from(chunks);

loop {
    // Check if we should synthesize
    let free_space = ring.free_samples();
    if free_space < MIN_HEADROOM {
        // Ring is full, wait for consumer to drain
        wait_for_drain();
        continue;
    }
    
    // Get next text chunk
    let Some(text) = text_queue.pop_front() else {
        break;  // All text synthesized
    };
    
    // Synthesize only what fits (with safety margin)
    let target = (free_space / 2).min(MAX_CHUNK_SAMPLES);
    let samples = sam_lite::speak_limited(text, ..., target)?;
    
    // Push to ring
    ring.push(&samples)?;
}
```

### 3. Consumer Loop (Unchanged)

The consumer (ISR/DMA drain) stays the same:
```rust
fn feeder() {
    loop {
        let samples = ring.pop(CHUNK_SIZE);
        dma_transfer(samples);
        
        if ring.is_empty() && text_queue.is_empty() {
            break;  // Done
        }
    }
}
```

---

## Advantages Over Options A/B/C

| Aspect | Option A (Smaller Chunks) | Option B (Bigger Ring) | Option C (Lower Rate) | **Option D (Flow Control)** |
|--------|---------------------------|------------------------|----------------------|-----------------------------|
| **Memory efficiency** | Good | Poor (64 KiB ring) | Good | **Excellent** (uses exactly what's available) |
| **Implementation effort** | Medium (1-2 days) | Low (0.5 days) | High (3-5 days) | **Medium** (1 day) |
| **Risk to audio quality** | Medium (word boundaries) | None | High (intelligibility) | **None** (same synthesis, just paced) |
| **Scalability** | Good | Poor (fixed at 64 KiB) | Good | **Excellent** (works with any ring size) |
| **Architectural correctness** | Workaround | Workaround | Workaround | **Correct streaming pattern** |

### Why Option D is Architecturally Correct

1. **Respects the ring's purpose**: The ring exists for concurrent fill/drain. Option D uses it as intended.

2. **No arbitrary limits**: Doesn't force "max 4K samples per chunk" or "ring must be 64 KiB." Works with whatever capacity is available.

3. **Natural backpressure**: Producer automatically slows when consumer is slow, speeds up when consumer catches up. No deadlock possible.

4. **Preserves audio quality**: Same synthesis algorithm, just paced differently. No word-boundary artifacts (Option A) or quality loss (Option C).

5. **Future-proof**: Works regardless of sam-lite's internal buffer size or sample rate changes.

---

## Potential Challenges

### Challenge 1: sam-lite's Fixed Buffer Architecture

**Issue**: sam-lite's renderer currently fills a fixed 16 KiB buffer before returning. Adding `max_samples` requires modifying the renderer's main loop.

**Solution**: This is a **small, localized change** (~20 lines in `crates/sam-lite/src/renderer/mod.rs`). The renderer already has a loop that writes samples; we just add a check:

```rust
// In renderer's main synthesis loop
for sample in synthesize_next_sample() {
    output_buffer.push(sample);
    
    // NEW: Stop if we've hit the limit
    if output_buffer.len() >= max_samples {
        break;
    }
}
```

**Risk**: Low — doesn't change synthesis logic, just adds an early exit.

### Challenge 2: Text Chunking Strategy

**Issue**: If we synthesize "Hello" with `max_samples=4096`, we get only part of the word. How do we resume?

**Solution**: Two approaches:

**Approach A: Character-level chunking**
```rust
// Split text into small pieces before synthesis
let chunks = text.chars().collect::<Vec<_>>();
for chunk in chunks {
    let samples = sam_lite::speak_limited(&chunk.to_string(), ..., 4096)?;
    ring.push(&samples)?;
}
```

**Pros**: Simple, no state management  
**Cons**: May break prosody at character boundaries

**Approach B: Word-level with resume**
```rust
// Track position within current word
let mut word_pos = 0;
let mut current_word = "Hello";

loop {
    let free_space = ring.free_samples();
    if free_space < MIN_HEADROOM { break; }
    
    // Synthesize from current position
    let remaining_text = &current_word[word_pos..];
    let samples = sam_lite::speak_limited(remaining_text, ..., free_space / 2)?;
    
    ring.push(&samples)?;
    
    // Update position (estimate based on sample count)
    word_pos += estimate_chars_for_samples(samples.len());
    
    if word_pos >= current_word.len() {
        // Move to next word
        current_word = text_queue.pop_front()?;
        word_pos = 0;
    }
}
```

**Pros**: Better prosody within words  
**Cons**: Complex state management, estimation heuristics

**Recommendation**: Start with **Approach A** (character-level) for simplicity, then optimize to B if prosody suffers.

### Challenge 3: Coordination Between Producer and Consumer

**Issue**: Producer and consumer run concurrently. How do they coordinate without race conditions?

**Solution**: Use the existing ring buffer's synchronization primitives:

```rust
// Producer side
loop {
    let free_space = {
        let mut ring = RING.lock();
        ring.free_samples()
    };
    
    if free_space < MIN_HEADROOM {
        // Wait for consumer to signal drain
        DRAIN_CONDITION.wait(|| ring.free_samples() >= MIN_HEADROOM);
        continue;
    }
    
    // Synthesize and push...
}

// Consumer side (ISR)
fn feeder() {
    loop {
        let samples = {
            let mut ring = RING.lock();
            ring.pop(CHUNK_SIZE)
        };
        
        if !samples.is_empty() {
            dma_transfer(samples);
            DRAIN_CONDITION.notify_all();  // Wake producer
        }
    }
}
```

**Risk**: Medium — requires careful synchronization, but uses standard Rust primitives.

---

## Implementation Plan

### Phase 1: Add `speak_limited` to sam-lite (0.5 days)

1. Add `max_samples` parameter to renderer's main loop
2. Add early exit check in synthesis loop
3. Write unit tests verifying the limit is respected
4. Verify no regression in existing tests

### Phase 2: Implement flow-controlled producer (0.5 days)

1. Create `FlowControlledProducer` struct with text queue and position tracking
2. Implement producer loop with free-space checking
3. Add synchronization primitives (condition variables or channels)
4. Write integration tests with mock ring buffer

### Phase 3: Integrate with ROM (0.5 days)

1. Replace current synthesis loop with `FlowControlledProducer`
2. Test on mGBA with various text lengths
3. Verify no deadlocks, smooth playback
4. Measure memory usage and performance

**Total effort**: ~1.5 days  
**Risk**: Medium (sam-lite change + synchronization)  
**Reward**: Architecturally correct streaming that scales to any text length

---

## Testing Strategy

### Host-Side Tests (Layer 1 & 2)

```rust
#[test]
fn flow_controlled_producer_respects_ring_capacity() {
    let ring = MockRingBuffer::new(8192);
    let producer = FlowControlledProducer::new(ring.clone());
    
    // Feed a long text
    producer.feed("Call me Ishmael. Some years ago—never mind how long precisely");
    
    // Start producer in background
    thread::spawn(move || producer.run());
    
    // Drain concurrently
    let mut total_drained = 0;
    while total_drained < EXPECTED_TOTAL {
        let samples = ring.pop(256);
        total_drained += samples.len();
    }
    
    assert_eq!(total_drained, EXPECTED_TOTAL);
}

#[test]
fn producer_stops_when_ring_full() {
    let ring = MockRingBuffer::new(1024);  // Small ring
    let producer = FlowControlledProducer::new(ring.clone());
    
    producer.feed("Hello world this is a test");
    producer.run_until_full();  // Should stop after filling ring
    
    assert!(ring.free_samples() < MIN_HEADROOM);
}
```

### ROM-Level Tests (Layer 3)

1. Build ROM with flow-controlled producer
2. Run on mGBA with corpus text
3. Verify: no deadlocks, smooth playback, correct audio
4. Measure: memory usage, synthesis rate, drain rate

---

## Conclusion

Option D is the **architecturally correct solution** to PR #342's streaming problem. Instead of working around sam-lite's fixed buffer size (Options A/B/C), it embraces the ring buffer's purpose: dynamic concurrent fill/drain with natural backpressure.

**Key advantages**:
- Uses exactly the available space (no wasted memory)
- Works with any ring size or text length
- Preserves audio quality
- Scales to future requirements

**Recommended path forward**:
1. Implement `speak_limited` in sam-lite (~0.5 days)
2. Build flow-controlled producer (~0.5 days)
3. Integrate and test on hardware (~0.5 days)

**Total effort**: ~1.5 days for a robust, scalable solution.
