# Sample-Level TTS Streaming Engine Specification

## Goal

Implement a **sample-level concurrent TTS synthesis engine** that enables true streaming synthesis where audio is generated incrementally at the sample/frame level, not at word or sentence boundaries. This enables novel-length audiobook playback with constant memory footprint and granular suspend/resume capability.

## Why This Is Needed

The current `speak()` function synthesizes entire texts in batch mode, requiring all output to fit in memory before any audio can play. For audiobook-length content (novels, long-form text), this is impractical on GBA's constrained memory (256 KiB EWRAM total).

Previous attempts at streaming synthesis failed because:
1. **Chunk-based approaches** (sentence-level) introduce audible gaps and don't meet requirements
2. **Sample-level incremental synthesis** via `process_frames_with_state()` produced incorrect output due to missing initialization steps from `render()`
3. **No existing API** supports submitting text chunks while synthesis is ongoing, pulling samples on demand, or granular suspend/resume

## Required Architecture

### Engine Design Principles

1. **Own its internal buffer**: The synthesizer maintains its own output buffer, tracking both synthesis state and buffer fill level
2. **Synthesize directly to internal buffer**: Audio is generated into this buffer, not returned as owned Vec chunks
3. **Emit from buffer on request**: Consumers pull samples from the buffer (e.g., for DMA playback)
4. **Keep buffer full during synthesis**: When synthesis is requested, ensure the buffer has data available

### Consumer API

```rust
/// Submit next chunk of text to synthesize
/// Returns error if engine is busy processing previous chunk
fn submit_text_chunk(&mut self, text: &str) -> Result<(), SynthesisError>;

/// Begin or continue background synthesis
/// Can be called multiple times; synthesis continues until complete or suspended
fn start_synthesis(&mut self);

/// Pull next N samples from internal buffer for playback
/// Blocks or returns error if buffer is empty and synthesis hasn't started
fn get_audio_samples(&mut self, count: usize) -> Result<&[i16], AudioError>;

/// Suspend synthesis (can resume later with start_synthesis())
fn suspend_synthesis(&mut self);

/// Check if synthesis is complete and all samples have been consumed
fn is_finished(&self) -> bool;
```

### Internal State Management

The engine must maintain:
- **Phoneme data**: Prepared frames from text parsing
- **Synthesis state**: Frame position, oscillator phases, timetable index, glottal pulse state
- **Internal buffer**: Fixed-size output buffer (size configurable, e.g., 8-32 KiB)
- **Buffer tracking**: Read/write positions, fill level, consumed samples count
- **Text queue**: Pending text chunks waiting to be synthesized

## Acceptance Criteria

### Functional Requirements

1. **No glitches in audio**: Continuous playback without artifacts, clicks, or drops
   - *Validation*: Manual listening on mGBA/cartridge hardware
   
2. **TTS happens concurrently with audio playback**: Synthesis and DMA drain occur simultaneously
   - *Validation*: Audible as continuous speech while new content synthesizes in background
   
3. **Granular suspend/resume synthesis**: Can pause and resume at sample-level granularity
   - *Validation*: Suspend mid-word/mid-phoneme, resume without audio corruption
   
4. **Buffer-level concurrency**: Synthesis operates on samples/frames, not words or sentences
   - *Validation*: Code inspection confirms frame/sample-level processing, not text-chunk batching
   
5. **No gaps in audio**: Ring buffer never starves during normal operation
   - *Validation*: Manual listening for unnatural pauses between phrases/sentences
   
6. **Byte-exact equivalence**: Generated audio matches bulk `speak()` output exactly
   - *Validation*: FNV-1a hash comparison against pinned reference hashes from batch synthesis
   
7. **Arbitrarily long sequences**: Can synthesize novel-length texts by filling/draining internal buffer
   - *Validation*: Test with full Moby Dick corpus (~2M samples), verify no memory growth over time

### Non-Functional Requirements

8. **Manual audio validation required**: All acceptance criteria must be verified by human listening on target hardware/emulator, not just automated tests

9. **Memory footprint is constant**: Internal buffer size doesn't grow with text length
   - *Validation*: Measure EWRAM usage during synthesis of increasing text lengths

10. **Synthesis keeps up with playback**: Real-time factor ≤ 1.0x (synthesis faster than or equal to playback rate)
    - *Validation*: Cycle counting shows synthesis completes before buffer drains

## Implementation Approach

### Phase 1: Fix Incremental Synthesis Core

Make sample-level incremental synthesis work correctly by ensuring it matches `render()` exactly:

1. **Add leading silence skipping**: Detect and skip initial silence (first non-128 byte) on first synthesis call
2. **Use proper buffer sizing**: Call `calculate_buffer_size()` for internal buffer allocation
3. **Match all initialization**: Ensure phoneme preparation, frame setup, oscillator initialization match `render()` exactly
4. **Validate against pins**: Test that incremental output hash matches batch synthesis hash for test texts

### Phase 2: Add Internal Buffer Management

Implement the consumer-facing API with proper buffer management:

1. **Internal buffer allocation**: Allocate fixed-size buffer using `calculate_buffer_size()` or configurable size
2. **Write-through synthesis**: Synthesize directly into internal buffer, tracking write position
3. **Read API**: Implement `get_audio_samples()` that returns slice from read position
4. **Auto-refill logic**: When synthesis is requested and buffer has space, continue synthesizing
5. **Flow control**: Handle case where consumer requests more samples than available (block or return error)

### Phase 3: Text Submission Queue

Add support for submitting multiple text chunks while synthesis is ongoing:

1. **Text queue**: FIFO queue of pending text chunks
2. **Submit API**: `submit_text_chunk()` adds to queue, returns error if engine busy
3. **Continuous synthesis**: After completing current chunk, automatically start next from queue
4. **Completion detection**: Engine finished when queue empty AND all samples consumed

### Phase 4: Suspend/Resume Support

Enable granular pause/resume at sample level:

1. **Suspend flag**: Boolean state that halts synthesis loop
2. **State preservation**: All synthesis state (phases, positions, etc.) preserved during suspend
3. **Resume API**: `start_synthesis()` clears suspend flag and continues from saved state
4. **No audio corruption**: Resumed playback matches what would have been produced without suspension

### Phase 5: Validation and Testing

Comprehensive validation against requirements:

1. **Byte-exact tests**: Compare incremental output vs batch synthesis for multiple test texts using pinned FNV-1a hashes (see below)
2. **Corpus test**: Synthesize full Moby Dick corpus incrementally, verify hash matches batch pin
3. **Memory profiling**: Measure EWRAM usage during synthesis of increasing text lengths
4. **Performance measurement**: Cycle counting to verify real-time factor ≤ 1.0x
5. **Manual audio validation**: Listen to output on mGBA/cartridge for glitches, gaps, quality

## Pinned FNV-1a Hashes for Automated Validation

The following pinned hashes provide deterministic automated validation that incremental streaming synthesis produces byte-exact output matching batch `speak()` synthesis. These hashes were manually verified via WAV inspection on 2026-12-29.

### Test Text 1: "Hello"
```rust
const HELLO_TEXT: &str = "Hello";
const HELLO_EXPECTED_HASH: u64 = 0x405c91519386e5ab;
// Expected samples: 9,242 (419ms at 22.05 kHz)
```

### Test Text 2: "Call me Ishmael."
```rust
const SENTENCE_TEXT: &str = "Call me Ishmael.";
const SENTENCE_EXPECTED_HASH: u64 = 0xd4c401ab8c3a3d6a;
// Expected samples: 23,715 (1,075ms at 22.05 kHz)
```

### Test Text 3: Full Moby Dick Corpus Excerpt
```rust
const CORPUS_TEXT: &str = r#"Call me Ishmael. Some years ago—never mind how long precisely—having
little or no money in my purse, and nothing particular to interest me
on shore, I thought I would sail about a little and see the watery part
of the world. It is a way I have of driving off the spleen and
regulating the circulation. Whenever I find myself growing grim about
the mouth; whenever it is a damp, drizzly November in my soul; whenever
I find myself involuntarily pausing before coffin warehouses, and
bringing up the rear of every funeral I meet; and especially whenever
my hypos get such an upper hand of me, that it requires a strong moral
principle to prevent me from deliberately stepping into the street, and
methodically knocking people's hats off—then, I account it high time to
get to sea as soon as I can. This is my substitute for pistol and ball.
With a philosophical flourish Cato throws himself upon his sword; I
quietly take to the ship. There is nothing surprising in this. If they
but knew it, almost all men in their degree, some time or other,
cherish very nearly the same feelings towards the ocean with me.

There now is your insular city of the Manhattoes, belted round by
wharves as Indian isles by coral reefs—commerce surrounds it with her
surf. Right and left, the streets take you waterward. Its extreme
downtown is the battery, where that noble mole is washed by waves, and
cooled by breezes, which a few hours previous were out of sight of
land. Look at the crowds of water-gazers there.
"#;
const CORPUS_EXPECTED_HASH: u64 = 0xe60c507053ed7f6b;
// Expected samples: 2,174,028 (98.6s at 22.05 kHz)
```

### Validation Procedure

For each test text:

1. **Batch synthesis** (reference): `let batch = sam_lite::speak(text, 100, 127, 127, 64)?;`
2. **Incremental synthesis**: Stream through new engine with same parameters
3. **Compute hash**: `let hash = hash_samples_i16le(&samples);`
4. **Assert match**: `assert_eq!(hash, EXPECTED_HASH);`
5. **Verify sample count**: Confirm output length matches expected sample count

These tests must pass before proceeding to manual audio validation. Any hash mismatch indicates the incremental synthesis is not byte-exact equivalent to batch synthesis and must be fixed.

## Technical Constraints

### GBA Memory Limits

- **EWRAM**: 256 KiB total (shared with other data/code)
- **Internal buffer size**: Must leave room for stack, heap, ROM code/data
- **Recommended buffer**: 8-32 KiB (configurable based on use case)

### Performance Targets

- **Real-time factor**: ≤ 1.0x (synthesis must keep up with 22.05 kHz playback)
- **Latency**: First audio starts within ~100ms of `start_synthesis()` call
- **Suspend/resume latency**: < 1ms to suspend, < 10ms to resume

### Compatibility

- **Must match batch synthesis exactly**: Incremental output byte-for-byte identical to `speak()`
- **No regression in existing APIs**: `speak()`, `render()`, `render_limited()` continue working unchanged
- **GBA target only**: Uses `no_std`, core+alloc only (no std dependency)

## Out of Scope

The following are explicitly NOT part of this specification:

1. **Multiple concurrent streams**: Only one text can be synthesized at a time
2. **Priority scheduling**: No preemption or priority-based synthesis
3. **Compression/encoding**: Output is raw PCM i16 samples, no compression
4. **Interactive use cases**: Not designed for real-time conversation (latency too high)
5. **Voice changing mid-stream**: Voice parameters fixed at construction time

## Success Metrics

This implementation is successful when:

1. ✅ All 10 acceptance criteria pass (functional + non-functional)
2. ✅ Manual audio validation confirms no glitches/gaps on mGBA and cartridge hardware
3. ✅ Full Moby Dick corpus synthesizes correctly with constant memory footprint
4. ✅ Byte-exact equivalence verified against batch synthesis pins
5. ✅ Real-time factor ≤ 1.0x confirmed via cycle counting

## References

- Previous investigation: PRs #344-#354 (all closed as inadequate)
- Batch synthesis reference: `crates/sam-lite/src/lib.rs::speak()`
- Renderer implementation: `crates/sam-lite/src/renderer/mod.rs`
- Hash validation tests: `examples/tts_bench/tests/test_synthesis_hashes.rs`
- TTS plan of record: `examples/tts_bench/TTS_PLAN.md`

## Next Steps

1. Review and approve this specification
2. Implement Phase 1 (fix incremental synthesis core)
3. Validate against batch synthesis pins before proceeding to Phase 2
4. Continue through phases sequentially, validating each before moving to next
5. Final manual audio validation on target hardware