# Sample-Level TTS Streaming Engine Specification

## Status (2026-12-31)

**This file is the acceptance spec of record: the criteria, pinned hashes and validation rules
below remain authoritative. It is no longer the sequencing of record.** The single plan of
record is [`TTS_PLAN.md`](TTS_PLAN.md), and its C2.5 follow-up ladder — **F1/F2 → F3a → F0 →
F3b–F6 → C3 → C4** — is the order of execution. Where this file's architecture sketch or implementation
phases disagree with what was built, what was built wins and the plan narrates it; the two
sections marked below (Consumer API, Implementation Approach) are historical and carry notes.

State on 2026-12-31: the incremental core is byte-exact against the batch pins (criteria 4 and 6
proven host-side; corpus via its own incremental pin); the ROM seam's C2.5 #4 defects — the
consumer's `Starved` latch killing a run on the first transient starve, and the producer's
backpressure silently dropping batches — are **closed by F3a (2026-12-31)**: starve ⇒ zero-fill,
re-arm, count; full ring ⇒ suspend/resume the producer, never drop; loss reported by name, never
booked — pinned by `tts_streaming_host`'s contract legs and an honest ROM `drain:` line (drain to
producer-done, `dropped=0`, underflows counted). What streaming still owes is the cycle margin,
the seam's numbers (F3b), and the listener's ear: criterion 10 is structurally tight at `SamClock`
(~800 c/sample measured against 761 available) and is F0's problem statement, whose leg 0 prices a
slower-clock fallback; criteria 1, 2, 5, 7 (on ROM), 8
and 9 belong to C3, criterion 3 to C4. The sync baseline (R0, closed 2026-12-31) is the
listener-verified audible reference this spec is judged against — it is not the goal, and it can
never speak over-ring words.

**2027-01-02, the ear re-ruled and the cause moved.** The streaming arms remain unintelligible
(matrix + host preview, `TTS_PLAN.md` → "F4-scout as landed"): the bench wrapper's `drain_ready`
**freezes the voiced path** at the first voiced pulse (canon-exact unvoiced onset, then a stuck DC
byte — "Hello" sounds like "H … p"), and the dips are a separate, also-real defect — ~30 % of the
played timeline is inserted zero-fill silence, heard as popping gaps. Consequence for this spec:
criteria 1, 2, 5, 8 (and 6/10 as measured on ROM) are **unmeasurable** until the freeze fix lands
— every existing gate counts bytes and agrees with itself on a DC waveform — and the zero-underflow
acceptance (F1's ruling) keeps criterion 5's claim honest afterwards. The freeze fix and the dip
fix precede F3b's numbers and every C3 judgment; F4's witness grows the wrapper≡engine-direct leg.

**2027-01-02, later the same day — the state after #395 and F4.** The paragraph above is history: the freeze fix and
the pacing fix landed together (#395 — the streamed voiced path no longer freezes, and both
fixtures read `underflows=0`), and **F4 landed the concurrent witness** (`TTS_PLAN.md` → "F4 as
landed"): the whole-text streaming fold is pinned host-side (hello / sentence / smoke / the full
two-paragraph corpus, 2,173,842 bytes with the 19 over-ring tokens included) and the streaming
ROM folds the bytes its ring accepted and carries `fold … MATCH` inside its own verdict — hello,
smoke and the corpus all `PASS` with all seven ledger terms green on mGBA. Criteria 1, 2, 5, 8
are therefore **measurable again and awaiting the C3 listening pass** (mGBA + cartridge, the F6
witness ROM), criterion 6's concurrent identity is now witnessed on ROM as well as host,
criterion 3 remains C4's, and the remaining named debts are **F5** (the 3-byte untrimmed lead,
pinned inside the streaming canon until F5 decides), **F6** (the quiet-build RTF figure; the
corpus ROM leg is now fold-witnessed and dip-free, so F6 measures rather than discovers) and
**C3/C4**.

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

> **Historical sketch, superseded (2026-12-31).** This trait was the 2026-12-29 design intent.
> The built seam took a different shape: `GenericTtsBackend<R>` pulls frames from
> `IncrementalSamRenderer` into a `RingFeed`, and the DMA feeder's `take_chunk` verdict is the
> consumer contract (see `TTS_PLAN.md` Gap C → C1/C2, and the open C2.5 #4 seam fix, now F3a).
> Acceptance criterion 4's "code inspection" validation reads the built seam, not this trait.
> Kept for the requirements it encodes: non-blocking pull, suspend/resume, finishedness as state.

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

> **Historical sequence, superseded (2026-12-31).** Do not execute these phases; each heading
> carries its status. The execution order is `TTS_PLAN.md`'s C2.5 follow-up ladder (F1/F2 →
> **F3a** — the ruled, world-independent seam contract, turning F2's red green → **F0** —
> concluded before the seam's numbers (F3b) are tuned → F3b–F6, tests first, F2 written red on
> `main`), then C3 and C4.

### Phase 1: Fix Incremental Synthesis Core — ✅ DONE (Gap A, commit `751b6a4`; leading-silence trim parity deferred as F5's recorded choice)

Make sample-level incremental synthesis work correctly by ensuring it matches `render()` exactly:

1. **Add leading silence skipping**: Detect and skip initial silence (first non-128 byte) on first synthesis call
2. **Use proper buffer sizing**: Call `calculate_buffer_size()` for internal buffer allocation
3. **Match all initialization**: Ensure phoneme preparation, frame setup, oscillator initialization match `render()` exactly
4. **Validate against pins**: Test that incremental output hash matches batch synthesis hash for test texts

### Phase 2: Add Internal Buffer Management — ✅ landed in a different shape (`OutputBuffer` + `RingFeed` + batched push; no blocking `get_audio_samples()` was built)

Implement the consumer-facing API with proper buffer management:

1. **Internal buffer allocation**: Allocate fixed-size buffer using `calculate_buffer_size()` or configurable size
2. **Write-through synthesis**: Synthesize directly into internal buffer, tracking write position
3. **Read API**: Implement `get_audio_samples()` that returns slice from read position
4. **Auto-refill logic**: When synthesis is requested and buffer has space, continue synthesizing
5. **Flow control**: Handle case where consumer requests more samples than available (block or return error)

### Phase 3: Text Submission Queue — ✅ landed in a different shape (the bench feeds its fixture text up front and pushes in ring-fitting batches — Gap E; live multi-chunk `submit_text_chunk()` is unbuilt and unneeded by the current fixtures)

Add support for submitting multiple text chunks while synthesis is ongoing:

1. **Text queue**: FIFO queue of pending text chunks
2. **Submit API**: `submit_text_chunk()` adds to queue, returns error if engine busy
3. **Continuous synthesis**: After completing current chunk, automatically start next from queue
4. **Completion detection**: Engine finished when queue empty AND all samples consumed

### Phase 4: Suspend/Resume Support — ⏳ this is the plan's C4 (after C1–C3)

Enable granular pause/resume at sample level:

1. **Suspend flag**: Boolean state that halts synthesis loop
2. **State preservation**: All synthesis state (phases, positions, etc.) preserved during suspend
3. **Resume API**: `start_synthesis()` clears suspend flag and continues from saved state
4. **No audio corruption**: Resumed playback matches what would have been produced without suspension

### Phase 5: Validation and Testing — ⏳ this is the plan's C3; the host legs already exist (Layers 1–2b plus the fold suite, see `TTS_PLAN.md`)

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
// Batch synthesis (truncated at 128 KiB buffer cap):
const CORPUS_BATCH_HASH: u64 = 0x546d7a6bd506f3ac;
// Expected samples: 129,825 (5.9s at 22.05 kHz)

// Incremental synthesis with drain-and-retry (complete output):
const CORPUS_INCREMENTAL_HASH: u64 = 0xdeb639b20ad09c84;
// Expected samples: 2,174,019 (98.6s at 22.05 kHz)
// Note: the original pin 0xe60c507053ed7f6b (2,174,028 samples) predates the
// 128 KiB buffer cap; the 9-sample difference is write-ahead samples at the tail.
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

## Audio Capture and Automated Analysis (Future Enhancement)

### Current Limitation

The current mGBA test runner (`mgba-test-runner`) does not support audio capture. Validation relies on:
1. **Automated**: FNV-1a hash comparison against pinned reference hashes (byte-exact equivalence)
2. **Manual**: Human listening on mGBA or cartridge hardware for glitches, gaps, quality

### Desired Capability

Automatic extraction of audio output from ROM execution to WAV file for automated analysis:
- Detect glitches, clicks, pops via signal analysis
- Measure silence/gaps between phrases
- Verify waveform matches expected envelope
- Enable regression testing without manual listening

### Implementation Options

#### Option 1: mGBA Lua Scripting API
Use mGBA's built-in Lua scripting to capture audio buffer data:
```lua
-- Hypothetical Lua script to capture audio
local audio_data = {}  -- Collect samples
function frame_callback()
    -- Read FIFO_A register or internal audio buffer
    local samples = memory.readforeach(0x040000A0, 512)
    table.insert(audio_data, samples)
end
-- Write to WAV file at end
```
**Pros**: No ROM modification needed, works with standard mGBA  
**Cons**: Requires mGBA built with Lua support, may need custom build

#### Option 2: ROM Modification for Audio Dump
Modify TTS bench ROM to write audio samples to a debug output channel:
```rust
// In producer loop, after synthesizing each chunk
for &sample in &samples {
    // Normal path: push to ring buffer for playback
    feed.push_sample(sample);
    
    // Debug path: accumulate for dump
    if DEBUG_AUDIO_DUMP {
        audio_dump_buffer.push(sample);
    }
}

// At end of synthesis, write dump via mGBA IO interface
if DEBUG_AUDIO_DUMP {
    mgba_io_write_wav(&audio_dump_buffer, "output.wav");
}
```
**Pros**: Full control over what's captured, works with any emulator  
**Cons**: Requires ROM rebuild for each test, adds debug code to production path

#### Option 3: Debugger-Based Memory Extraction
Use mGBA debugger or gdb stub to extract audio memory after synthesis:
```bash
# Run ROM to completion
mgba-test-runner tts-bench.gba

# Attach debugger and dump audio buffer region
gdb -ex "target remote localhost:2345" \
    -ex "dump binary memory audio_dump.bin 0x02000000 0x02004000" \
    -ex "detach"

# Convert raw samples to WAV
python3 scripts/raw_to_wav.py audio_dump.bin output.wav
```
**Pros**: No ROM modification, captures exact memory state  
**Cons**: Requires debugger support, complex setup, platform-specific

#### Option 4: Alternative Emulator with Audio Capture
Use an emulator that natively supports audio recording:
- **VisualBoyAdvance-M**: Has audio recording feature
- **SameBoy**: Supports audio dump on some platforms  
- **RetroArch cores**: Various cores support audio recording via netplay/record features

**Pros**: Leverages existing emulator features  
**Cons**: May not match mGBA timing/behavior exactly, requires separate toolchain

### Recommended Approach

**Short-term**: Continue with current approach (hash validation + manual listening)  
**Medium-term**: Implement Option 2 (ROM modification) for TTS bench specifically  
**Long-term**: Evaluate Option 1 (Lua API) if standard mGBA gains audio capture support

### Automated Analysis Pipeline (Once Audio Capture Exists)

```python
# Hypothetical analysis script
def analyze_audio(wav_path: Path, reference_wav: Path):
    """Analyze captured audio for quality issues."""
    
    test_samples = load_wav(wav_path)
    ref_samples = load_wav(reference_wav)
    
    # Check 1: Length match (within tolerance)
    assert abs(len(test_samples) - len(ref_samples)) < len(ref_samples) * 0.05
    
    # Check 2: No excessive silence gaps
    silence_regions = detect_silence(test_samples, threshold=-40dB)
    max_gap = max((end - start) for start, end in silence_regions)
    assert max_gap < expected_max_gap  # e.g., 100ms between words
    
    # Check 3: No clipping/distortion
    peak_level = np.max(np.abs(test_samples))
    assert peak_level < 32767 * 0.95  # Allow 5% headroom
    
    # Check 4: Waveform correlation with reference
    correlation = np.corrcoef(test_samples, ref_samples)[0, 1]
    assert correlation > 0.95  # High similarity expected
    
    # Check 5: Spectral analysis (optional)
    test_spectrum = compute_fft(test_samples)
    ref_spectrum = compute_fft(ref_samples)
    spectral_distance = compute_spectral_distance(test_spectrum, ref_spectrum)
    assert spectral_distance < threshold
```

This pipeline would enable fully automated regression testing for audio quality, complementing the existing hash-based byte-exact validation.

## References

- Previous investigation: PRs #344-#354 (all closed as inadequate)
- Batch synthesis reference: `crates/sam-lite/src/lib.rs::speak()`
- Renderer implementation: `crates/sam-lite/src/renderer/mod.rs`
- Hash validation tests: `examples/tts_bench/tests/test_synthesis_hashes.rs`
- TTS plan of record: `examples/tts_bench/TTS_PLAN.md`
- Audio capture placeholder: `examples/tts_bench/scripts/validate_rom_audio.py`

## Next Steps

This spec carries acceptance criteria, not a sequence. The order of work is
[`TTS_PLAN.md`](TTS_PLAN.md) → C2.5 follow-ups: **F1** (ROM-verdict honesty ledger) and **F2**
(host ring-drain contract, written red on `main`) → **F3a** (the ruled seam contract — starve ⇒
zero-fill, re-arm, count; full ring ⇒ suspend/resume the producer, never drop — world-independent,
the PR that turns F2 green) → **F0** (SAM performance — concluded before the seam's *numbers* are
tuned; leg 0 prices the slower-clock fallback first) → **F3b** (priming/ring sizing, pacing and
the underflow threshold, declared before F6's measurement) → **F4** (byte-exact FIFO parity
through the existing folds) → **F5** (trim-parity decision) → **F6** (clean RTF and the
all-266-token corpus witness) → **C3** (criteria 1, 2, 5, 7, 8, 9, 10 on mGBA and hardware —
criterion 8's final word is the listener, on the F6 witness ROM) → **C4** (criterion 3,
listener-facing suspend/resume; the pacing form landed with F3a).