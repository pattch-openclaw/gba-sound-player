# Issue #302: Streaming Seam Design Decisions

**Status**: All design points resolved. Ready to implement.  
**Date**: 2026-12-25  
**Companion to**: [`RESEARCH-STREAMING-SHAPE.md`](RESEARCH-STREAMING-SHAPE.md) (research findings that informed these decisions)

This document records the design decisions for Issue #302 ("The `TtsSource` seam is batch-shaped; the measurement is streaming"). Each decision includes the rationale and what was rejected.

---

## Decided: Trait Shape (A1)

**Decision**: The trait uses three methods — `feed`, `pull_frame`, and `is_finished`.

```rust
pub trait TtsSource {
    /// Feed text into the synthesizer. May be called repeatedly; more text may follow.
    fn feed(&mut self, text: &str) -> Result<(), TtsError>;

    /// Pull up to `out.len()` samples from the synthesis output.
    /// Returns Ok(n) where n is the number of samples written (may be less than out.len()).
    /// Returns Ok(0) when the engine has nothing ready right now but is not finished.
    fn pull_frame(&mut self, out: &mut [i16]) -> Result<usize, TtsError>;

    /// Whether synthesis is complete and no more samples will ever be produced.
    fn is_finished(&self) -> bool;

    /// Reset to beginning (for re-synthesis or pause/resume).
    fn reset(&mut self);

    /// Current word boundary in samples, if the engine tracks them.
    fn current_word_boundary(&self) -> Option<u32> { None }
}
```

**Rationale**: Both candidate engines (MBROLA, glottis-tts) are inherently incremental. MBROLA's library mode is pull-based (`readtype_Mbrola`); glottis is push-with-backpressure (`write_sample`). A batch-oriented `synthesize_to_buffer` trait is fundamentally incompatible with both. The A1 shape makes "here is more text" explicit in the API and separates feeding from draining, mirroring the album player's separation of control (`start_track`) from data (`pull_frame`).

**Rejected alternatives**:
- *A2 (redefine `synthesize`)*: Minimal diff but the name still implies completion; misleading for streaming.
- *A3 (iterator/pull shape)*: Forces "text fully known up front," which chapter navigation will eventually violate.

---

## Decided: `pull_frame` Return Type

**Decision**: `Result<usize, TtsError>`.

**Rationale**: Idiomatic Rust — payload and error together. The caller checks `Ok(n)` for samples produced, `Err(e)` for failures. End-of-stream is *not* signaled through this return value; it is queried via `is_finished()`. This avoids conflating "empty right now" with "done forever."

**Rejected alternatives**:
- *Bare `usize`*: Loses error information.
- *Enum (`PullResult::Produced/Empty/Finished`)*: Overkill for this interface; adds complexity without benefit since `is_finished()` already handles the terminal state.

---

## Decided: End-of-Signaling Mechanism (Option A)

**Decision**: Explicit `fn is_finished(&self) -> bool` method on the trait.

**Rationale**: Simplest, most queryable option. Maps directly to what both candidate engines already expose internally:
- glottis: `!synth.is_not_last() && staging_buffer.is_empty()`
- MBROLA: parser returned `PHO_EOF` and OLA buffer drained

No ambiguity, no two-phase protocol, no sentinel guessing. The stub implements it trivially. Every backend must provide an answer, but the default can be `false` for engines that don't track completion natively (though both candidates do).

**Rejected alternatives**:
- *Sentinel return from `pull_frame`*: Ambiguous — is `Ok(0)` "try again later" or "never call me again"? Requires external state to disambiguate.
- *End-of-stream error variant*: Unusual pattern; errors imply failure, but EOS is normal completion.
- *Separate `finish()` call*: Two-phase protocol; caller must remember to invoke it. Adds ceremony without benefit.
- *Drop-based*: Can't query "am I done?" without dropping; doesn't work with borrowed sources.

---

## Decided: Flow Control Ownership

**Decision**: Harness-owned. The ring buffer's `free_samples()` dictates the pull size. Engines do not declare frame sizes or bounds.

**Rationale**: Neither engine has a fixed output granularity. MBROLA produces variable-length OLA frames (~50–200 samples, pitch-dependent); glottis produces one sample at a time. Asking engines to declare a maximum frame size would be artificial and potentially wrong. Instead, the harness calls `pull_frame(out)` with whatever space remains in the ring, and the engine fills what it can. If the engine produces fewer samples than requested, that is normal — the caller retries later when more ring space is available.

This matches both engines' natural contracts:
- MBROLA: "give me a buffer, I fill what I can"
- glottis: backpressure via `write_sample` returning `Pending` → maps to "return 0, try again"

---

## Decided: Word Boundaries Are Optional

**Decision**: `fn current_word_boundary(&self) -> Option<u32>` with a default implementation returning `None`.

**Rationale**: glottis tracks phone segments with word flags natively (`segment()`, `position()`, `word_start` per phone). MBROLA has no concept of words in its synthesis core — its parser sees phones, and word boundaries would have to be built by the harness counting samples per word from the front end's output. Making this optional avoids forcing MBROLA-side bookkeeping that the engine's architecture does not want. The highlighting feature (AUDIOBOOK-PLAYER.md §6.1) builds on engines that have it; requiring it would block simpler engines.

---

## Decided: Code Reuse Strategy (Maximal Reuse / Direct Reference)

**Decision**: Extract reusable components into shared crates (`gba-playback` or similar) rather than duplicating code in `tts_bench`. Prefer direct reference over copy-paste wherever possible.

**Rationale**: The repo's shared-consumer rule and the album player's existing discipline (ring buffer, flow control, underflow ledger) should not be reimplemented. If a component can be referenced directly, it should be. This keeps measurement discipline consistent across codecs and TTS, and reduces maintenance burden.

**Scope note**: The exact boundary of extraction (what moves vs. what stays) will be determined during implementation based on what is genuinely generic vs. album-player-specific. The principle is: extract if reusable, keep local if tightly coupled to album semantics.

---

## Decided: Smoke Test Verdict Criteria

**Decision**: Output matches a host-side FNV-1a pin. Correctness before speed.

**Rationale**: We cannot trust any cycle count or RTF figure unless the streaming path produces byte-identical output on host and target. The pin proves determinism and correctness. Real-time performance (underflows, % compute budget) is a separate concern measured after correctness is established. Manual audio validation ("does it sound like speech?") is a goal but not a blocker for #302.

**What this means concretely**:
- Host witness synthesizes the corpus incrementally through the streaming seam, folds output through FNV-1a, pins the hash.
- ROM runs the same synthesis, verifies its output hash matches the host pin before reporting any timing numbers.
- A mismatch means the image and host measured different bytes — a hard failure regardless of speed.

---

## Decided: Host Witness Strategy for Streaming

**Decision**: Feed small chunks incrementally, validate concatenated output against known hashes. Long-running/performance tests deferred to future iterations.

**Rationale**: The current `synthesize_to_buffer` test drains everything into a big array, which exercises the batch path but not the streaming path. For #302, the host witness must prove the *streaming* contract works: incremental feed, incremental pull, correct concatenation, no data loss under backpressure. Small-chunk tests are sufficient to validate this. Performance-oriented long-running tests (sustained synthesis, underflow counting, RTF measurement) come after correctness is proven and belong to later issues.

**What this means concretely**:
- Feed text in sentence-sized pieces via `feed()`.
- Pull in small buffers via `pull_frame()` (e.g., 512 samples at a time).
- Concatenate all pulled samples, fold through FNV-1a, compare against pin.
- Optionally: use a fake/slow source to force backpressure and verify no data loss or corruption.

---

## Decided: `feed()` Argument Type

**Decision**: `&str`.

**Rationale**: Both engines consume text (not raw bytes). glottis normalizes UTF-8 input; MBROLA's parser expects phoneme commands derived from text. Using `&str` makes the contract clear and avoids premature encoding decisions. If a future engine needs raw bytes or a different encoding, the signature can change — but for now, `&str` is correct for both candidates.

---

## Summary: What Is Settled vs. Deferred

### Settled for #302
| Item | Decision |
|------|----------|
| Trait shape | A1: `feed` + `pull_frame` + `is_finished` |
| `pull_frame` return | `Result<usize, TtsError>` |
| End-of-stream signaling | Explicit `is_finished(&self) -> bool` |
| Flow control | Harness-owned via ring's `free_samples()` |
| Word boundaries | Optional (`Option<u32>`, default `None`) |
| Code reuse | Maximal reuse / direct reference over duplication |
| Smoke test verdict | Host-side FNV-1a pin match (correctness before speed) |
| Host witness strategy | Incremental feed + incremental pull, validate against pin |
| `feed()` argument | `&str` |

### Deferred to Future Issues
| Item | Belongs to |
|------|-----------|
| Async/sync bridging for glottis | Glottis integration issue |
| MBROLA port strategy | Fallback engine issue |
| mGBA timing fidelity under concurrent DMA | Measurement validation (after first run) |
| Word boundary tracking implementation | Audiobook UI issue |
| Front-end cost separation mechanics | Engine-specific optimization |
| Long-running / performance host tests | Post-correctness iteration |
| Exact extraction boundary for shared harness | Implementation detail resolved during coding |

---

## Next Steps

Issue #302 has zero open design points. Implementation can proceed:

1. Define the revised `TtsSource` trait in `examples/tts_bench/src/probe.rs` per the decisions above.
2. Update `StubSource` to implement the new trait.
3. Rewrite the host witness (`tests/tts_witness.rs`) to exercise incremental feed/pull and validate against a pin.
4. Wire up the ROM harness to use the streaming seam with ring-buffer flow control.
5. Extract or reference shared components from `gba-playback` as needed (boundary determined during implementation).

Each step should land as an incremental commit, keeping the scaffold buildable and testable throughout.
