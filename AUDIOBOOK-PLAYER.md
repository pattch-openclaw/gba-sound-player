# AUDIOBOOK-PLAYER.md — the Audio Book Player application

**Status (2026-12-23).** The audiobook player is a planned generalization of the album player project,
adding text-to-speech playback for long-form content (40+ hour audiobooks vs ~1 hour albums). This document
tracks the design and implementation plan.

How to read this file:

- §0: **OPEN QUESTION — TTS engine selection** (research required before implementation)
- §1–§3: what the product is, how it differs from the album player, and reuse strategy
- §4–§7: architecture, UI changes, text rendering, and scene design
- §8–§10: bake tools, budgets, and work ladder

**Companion files.** This document builds on [`ALBUM-PLAYER.md`](ALBUM-PLAYER.md) and
[`ALBUM-UI.md`](ALBUM-UI.md). It reuses their infrastructure but introduces new requirements.

---

## 0. OPEN QUESTION: TTS Engine Selection (research required)

**This section must be resolved before any implementation begins.** The audiobook player requires a
text-to-speech engine that can run in real time on GBA hardware.

### Requirements

1. **Pure Rust, no-std**: Must be written entirely in Rust with `#![no_std]` compatibility.
   - No reliance on standard library features unavailable in bare-metal ARM7TDMI targets
   - The target triple is `thumbv4t-none-eabi`: only `core` and `alloc` are available, no prebuilt std
   - Assembly acceleration (`.iwram`, hand-written kernels) is acceptable if needed for performance
   - **Critical**: Even Rust-compatible TTS engines may be unsuitable if they depend on std libs,
     OS services, or dynamic allocation patterns incompatible with GBA constraints

2. **Real-time capable**: Must synthesize audio fast enough for continuous playback without underruns
   - Measured against the same budget discipline as codec decoders (ALBUM-PLAYER.md §10)
   - Worst-case frame cost must fit within the audio period with headroom for UI/rendering

3. **Memory efficient**: Must fit within GBA constraints
   - No large model files baked into ROM (unlike neural TTS which may require MBs of weights)
   - Working memory limited to EWRAM (256 KB) + IWRAM (32 KB fast code/data)
   - Code size matters: every KB of synthesis logic competes with text storage and UI assets

4. **Quality acceptable**: Must produce intelligible speech at reasonable quality
   - Target: clear enough for listening, not necessarily natural-sounding
   - Formant synthesis or similar low-footprint approaches preferred over high-fidelity models

### Inspiration and reference points

These are **not candidates** but rather conceptual references for what lightweight TTS can look like.
They inform the kind of approach we might need to implement or port:

#### SanoTTS (https://github.com/Ampixa/sanoTTS) — inspiration only

- **Language**: C (not Rust, not no_std compatible as-is)
- **Approach**: Lightweight TTS, likely formant-based or concatenative
- **Why it's relevant**: Demonstrates that compact TTS is feasible on constrained hardware
- **Why it's not a direct candidate**: Written in C; would require full rewrite to Rust with no_std,
  or extensive FFI work. Use as a *reference implementation* to understand algorithmic approaches,
  not as code to port directly.
- **Action**: Study its architecture (phoneme dictionary, synthesis pipeline, memory layout) to
  inform design of a native Rust alternative.

#### Other conceptual references

Research these categories for algorithmic inspiration:

1. **Formant synthesis engines** (smaller memory footprint, lower quality)
   - Examples: EPDC, Klatt synthesizer, academic papers on GBA-formant approaches
   - Relevant because: Minimal ROM/RAM footprint, deterministic compute cost
   
2. **Concatenative TTS with small voice packs**
   - Pre-recorded phonemes/diphones stored in ROM (~100-500 KB for basic English)
   - Could work if we bake a minimal voice pack and implement simple selection logic
   - Trade-off: Larger ROM usage vs simpler synthesis algorithm
   
3. **Neural TTS on GBA**: Likely infeasible due to compute requirements
   - Even quantized/pruned models probably exceed ARM7TDMI capabilities
   - Keep as long-term research goal, not v1 target

### Candidate engines to evaluate

Search for existing implementations that meet the pure-Rust no_std requirement:

1. **Crates.io survey** (as of 2026-12-23)
   - Search terms: `tts`, `speech-synthesis`, `formant`, `phoneme`
   - Filter for: `no_std` compatible, no std dependencies, ARM-friendly
   - Known result: **None found** as of this writing (to be re-verified during research phase)

2. **GitHub exploration**
   - Search: "rust tts no_std", "embedded speech synthesis rust"
   - Look for experimental/embedded-focused projects, even if incomplete
   - Check recent activity and maintenance status

3. **Academic/embedded TTS implementations**
   - Papers with accompanying code (even in C) that could guide Rust implementation
   - Focus on algorithms, not direct porting targets

---

### Survey Results (2026-12-24)

**Comprehensive landscape survey completed.** The following candidates were identified across multiple search directions: crates.io, GitHub, academic literature, and embedded TTS implementations.

#### Category 1: Existing no_std Rust TTS Engines

| Candidate | Status | License | Approach | Key Limitation | Feasibility |
|-----------|--------|---------|----------|----------------|-------------|
| [glottis-tts](https://github.com/rommix0/glottis-tts) | Active (2026-12-23) | MIT/Apache-2.0 | Formant synthesis (Klatt-style) | Uses **f32 arithmetic**; designed for CPUs with FPU, but ARM7TDMI would need software emulation | ⚠️ Needs empirical validation |
| [espeak-ng-rs](https://github.com/eugenehp/espeak-ng-rs) | Active (2026-12-23) | GPL-3.0 | Pure Rust port of eSpeak NG | Depends on `libc`, `rayon`, `tokio` — not no_std | ❌ Not suitable |
| [fry](https://github.com/TTWNO/fry) | Archived (2024-07-15) | None specified | Concatenative (pre-recorded letters) | "Only spells words, does not speak them" — proof-of-concept only | ❌ Not a real TTS engine |

**Verdict**: No existing no_std Rust TTS engine is *proven* suitable for ARM7TDMI. glottis-tts is designed for FPU-equipped hardware, but its performance on ARM7TDMI is an empirical question — the f32 operations would need software emulation, which could be slow, but we don't know how slow until we measure it.

---

#### Category 2: C-Based TTS Engines (Porting Candidates)

| Candidate | Status | License | Approach | Language | Key Features | Feasibility |
|-----------|--------|---------|----------|----------|--------------|-------------|
| [MBROLA](https://github.com/numediart/MBROLA) | Active (2026-12-19), 320 stars | AGPL-3.0 | Diphone concatenation | C (315 KB) | Outputs signed 16-bit samples at 16 kHz; proven on embedded (Mimbrola ESP32 port exists); 100–500 diphones per voice | ✅ **Strong candidate** |
| [Klatt synthesizer](https://github.com/espeak-ng/klatt) | Multiple implementations | GPL-3.0 | Cascade/parallel formant synthesis | C (originally Fortran) | Well-understood algorithm; reference implementation for study | ✅ Reference material |
| [sanoTTS](https://github.com/Ampixa/sanoTTS) | Active (2026-12-24), 1154 stars | GPL-3.0 | Neural TTS (VITS-based) | C99 runtime (`mcu/src/snt_tiny.c`) | Runs on ESP32-S3 at 0.22× RTF; int8 quantized; "no malloc, 25–40 KB arena" | ⚠️ Risky for ARM7TDMI |

**Verdict**: MBROLA is the strongest porting candidate. sanoTTS is interesting but risky (see neural TTS findings below).

---

#### Category 3: Rust TTS Components (Building Blocks)

| Candidate | Status | License | Approach | Key Features | Feasibility |
|-----------|--------|---------|----------|--------------|-------------|
| [phoneme-synth](https://crates.io/crates/phoneme-synth) | Active (2026-07-02) | MIT/Apache-2.0 | Source-filter model with formant resonators | "Engine-agnostic speech-sound synthesis" | ✅ Useful as reference/component |
| [grail-rs](https://github.com/Dimev/grail-rs) | Active (2026-08-13), 34 stars | MIT/Apache-2.0 | Simple formant speech synthesizer | No dependencies; pure Rust | ✅ Reference implementation |
| [nanoaudio](https://github.com/AlixANNERAUD/nanoaudio) | Active | (check license) | Allocation-free no_std audio for embedded Rust | "Forces fixed-point processing by default" | ✅ Useful for audio pipeline infrastructure |

**Verdict**: These are useful building blocks but not complete TTS engines.

---

#### Category 4: Fixed-Point Arithmetic Libraries for Rust

| Candidate | Status | License | Approach | Key Features | Feasibility |
|-----------|--------|---------|----------|--------------|-------------|
| [fixed](https://crates.io/crates/fixed) | Active, mature | (check license) | Fixed-point numbers with saturating arithmetic | Well-tested; suitable for ARM7TDMI | ✅ Suitable |
| [ufix](https://crates.io/crates/ufix) | Active (2025-03-17) | (check license) | Binary fixed-point arithmetic optimized for FPU-less hardware | Explicitly designed for embedded | ✅ Suitable |
| [fpa](https://crates.io/crates/fpa) | Active | (check license) | Fixed-point arithmetic library | "Consider using fixed numbers on systems where there's no FPU" | ✅ Suitable |

**Verdict**: Multiple mature fixed-point libraries available for ARM7TDMI.

---

#### Category 5: Neural TTS on Embedded (sanoTTS Findings)

The [sanoTTS paper](https://arxiv.org/html/2608.21378) (July 2026) provides critical data on neural TTS for FPU-less microcontrollers:

> "On the ESP32-C3 (RV32IMC, no FPU), RTF is **5.72×** — meaning it takes 5.72 seconds of CPU time to generate 1 second of audio"
> 
> "floating-point support code, rather than int8 MACs, dominates runtime"

**Translation**: Even with int8 quantization, neural TTS struggles on FPU-less hardware because the support code (normalization, activation functions) still uses floating point.

**Verdict**: ⚠️ Neural approach is risky for ARM7TDMI unless we can eliminate all f32 operations. The ESP32-C3 has an FPU-less RISC-V core and still struggles; the GBA's ARM7TDMI is even more constrained.

---

### Candidate Ranking by Feasibility

Based on the survey, here are the candidates ranked by their current suspected feasibility for ARM7TDMI:

| Rank | Candidate | Category | Feasibility | Rationale |
|------|-----------|----------|-------------|----------|
| **1** | [MBROLA](https://github.com/numediart/MBROLA) | C-based (port to Rust) | ✅ **High** | Already uses integer arithmetic (16-bit samples); proven on embedded (Mimbrola ESP32 port); diphone concatenation is simpler than formant synthesis; active codebase (315 KB C) |
| **2** | [Klatt synthesizer](https://github.com/espeak-ng/klatt) | C-based (port to Rust) | ✅ **Medium-High** | Well-understood algorithm; multiple C implementations available; can use fixed-point throughout; higher quality than simple formant synthesis |
| **3** | Build from scratch (formant synthesis) | New implementation | ✅ **Medium** | Full control over arithmetic; minimal ROM footprint (~50 KB); well-understood algorithm; but higher development effort |
| **4** | [sanoTTS](https://github.com/Ampixa/sanoTTS) | C-based (port to Rust) | ⚠️ **Low-Medium** | Neural approach could yield better quality; already has int8 quantization; but ARM7TDMI may be too slow; f32 support code dominates runtime on FPU-less hardware |
| **5** | [glottis-tts](https://github.com/rommix0/glottis-tts) | Existing Rust (port to fixed-point) | ⚠️ **Unknown — needs measurement** | Active and well-designed; uses f32 arithmetic throughout; ARM7TDMI would need software emulation of f32, which could be slow but we don't know how slow until we benchmark it. Could also be ported to fixed-point, but that's a significant refactoring effort. |

---

### Recommended Path Forward

**Start with MBROLA port to Rust.**

Rationale:
1. **Proven algorithm** — diphone concatenation is well-understood and produces intelligible speech
2. **Integer arithmetic** — already uses 16-bit samples, no f32 in the core synthesis
3. **Embedded precedent** — [Mimbrola](https://github.com/ethanak/Mimbrola) proves it works on microcontrollers (ESP32)
4. **Moderate effort** — porting C → Rust is more tractable than implementing from scratch
5. **Quality** — diphone synthesis sounds better than formant synthesis for intelligibility

**Next steps**:
1. Study MBROLA's architecture (`Engine/mbrola.c`, `Engine/diphone.h`)
2. Assess ROM footprint for a minimal English voice pack (100–500 diphones)
3. Prototype a Rust port of the core synthesis loop
4. Benchmark on mGBA to verify real-time performance
5. If MBROLA proves infeasible, fall back to Klatt synthesizer or build from scratch

---

### Benchmarking Strategy

**Benchmark platform**: **mGBA** (not real hardware)

Rationale:
- Faster iteration cycle than flashing to real GBA hardware
- mGBA models the ARM7TDMI CPU accurately enough for cycle-count measurements
- This project already uses mGBA for codec benchmarks (`uli_bench`, `flac_integration`)
- Real hardware validation can come later, once we have a working prototype

**Benchmark corpus**: **Moby Dick by Herman Melville** (public domain)

Rationale:
- Public domain, no licensing concerns
- Interesting opening text ("Call me Ishmael...")
- Representative of audiobook content: prose, dialogue, varied vocabulary
- Available as plain text from Project Gutenberg

**Benchmark metrics**:
1. **Real-time factor**: Can TTS synthesize audio faster than real-time playback?
   - Target: RTF ≤ 1.0 (synthesize 1 second of audio in ≤ 1 second of CPU time)
   - Stretch goal: RTF ≤ 0.5 for headroom
2. **Memory footprint**: How much EWRAM/IWRAM does the synthesis engine use?
   - Target: < 100 KB EWRAM (leaves room for text storage and UI)
3. **ROM footprint**: How much ROM does the voice pack + synthesis code occupy?
   - Target: < 500 KB (leaves room for book text)
4. **Audio quality**: Is the output intelligible and acceptable for listening?
   - Subjective assessment via mGBA audio output

**Benchmark procedure**:
1. Implement a minimal TTS engine prototype (MBROLA port or alternative)
2. Create a test harness that synthesizes a fixed corpus (first few paragraphs of Moby Dick)
3. Measure cycle counts per phoneme/word using mGBA's cycle counting
4. Calculate RTF: (cycles to synthesize) / (samples in output × cycles per sample at target rate)
5. Document results and iterate on optimization if needed

### Research tasks

**Phase 0a: Landscape survey** (understand what exists)

- [ ] Survey crates.io for Rust TTS/speech projects; document findings (likely empty)
- [ ] Search GitHub for experimental/embedded Rust TTS implementations
- [ ] Study SanoTTS architecture: phoneme handling, synthesis pipeline, memory layout
      (treat as reference material, not porting target)
- [ ] Review academic literature on lightweight/formant TTS algorithms suitable for embedded systems
- [ ] Document findings in a research log (separate from this plan)

**Phase 0b: Feasibility assessment** (can we build/find something?)

- [ ] If candidate found: verify no_std compatibility, estimate cycle cost per phoneme/word
- [ ] If no candidate: sketch minimal formant synthesizer design based on SanoTTS-inspired approach
- [ ] Benchmark reference implementation (SanoTTS or similar) on desktop to establish baseline
- [ ] Estimate GBA performance: cycles/phoneme × words/sec vs available CPU budget
- [ ] Assess memory requirements: code size, lookup tables, working buffer

**Phase 0c: Decision** (choose path forward)

- [ ] Decide: use existing engine (if found) vs implement from scratch vs hybrid approach
- [ ] Document decision with measured numbers, rationale, and risk assessment
- [ ] Update this §0 section with RESOLVED status and chosen approach
- [ ] Create implementation plan for chosen TTS strategy (separate document or extend §4)

**Gate**: All three phases complete, decision documented, feasibility demonstrated.

### Fallback plan

If no suitable TTS engine is found, consider:

1. **Pre-baked audio approach**: Bake audiobook as compressed audio (ULI2/FLAC) like albums, but split into chapters
   - Pros: No TTS complexity, proven technology
   - Cons: Still limited by ROM size (~43 min per 32 MiB cart with ULI2)
   
2. **Hybrid approach**: Store text + small phoneme dictionary, implement simple rules-based synthesis
   - Pros: Minimal ROM footprint
   - Cons: Robotic quality, significant development effort

**Decision gate**: This section must be marked RESOLVED with a chosen engine and measured feasibility
before proceeding to §1.

### Measurement vehicle (built 2026-12-24, PR #301)

The scaffold this section's benchmarks run on now exists: **`examples/tts_bench/`**, built by
`make tts-bench-rom` / `make tts-bench` (ROM in mGBA) and `make tts-test` (host witness suite).
It reuses `crates/gba-playback` for the FNV-1a output pins and `crates/gba-audio-hw` for the sound
chain (`AudioChain`, `CycleCounter`) rather than carrying its own copies.

The corpus of record is **`examples/tts_bench/assets/moby-dick-stub.txt`** — the first two paragraphs
of chapter 1, cut verbatim from the vendored `assets/moby-dick.txt`. 266 words, ~90–105 s of speech,
and deliberately non-ASCII (em dash U+2014, curly apostrophe U+2019) so an engine's text front-end is
exercised and not only its synthesis loop. **Changing that file invalidates every RTF figure reported
against it.** See `examples/tts_bench/assets/README.md` for provenance and the intended bake pipeline.

The benchmark metrics above stand, with one refinement the scaffold made explicit: **RTF is a secondary,
comparable figure**. The product question is whether the ring stays fed while the chain plays, so the
numbers that decide it are per-chunk worst-case cost against chunk duration and the underflow count
under a live FIFO — the discipline `examples/album_player` already gates on. See #302.

#### Open before an engine is integrated

Three structural gaps were found reviewing #301. Each is a place where the scaffold's docs promise
something its structure does not yet do, and each blocks the *first measurement* rather than the merge:

| Issue | Gap | Why it blocks |
|---|---|---|
| **#302** | The `TtsSource` seam is batch-shaped (`synthesize` + drain into a fixed buffer); the measurement is streaming | The corpus is ~1.5 M samples against a 4,096-sample buffer — a first run silently truncates to 2.7% and reports an RTF for it. Batch RTF also cannot show a live underflow. |
| **#303** | `main.rs` instantiates `StubSource` unconditionally; the backend feature system exists only as a comment | A `TTS_BACKEND=<engine>` build would link the engine, run the stub, and print `PASS` — the gate goes green on an engine never exercised. |
| **#304** | The `rate` module derives rate→tps and pins the rate to a power-of-two divisor of 2²⁴ | A per-engine rate such as `tps = 761` is a compile error today, and there is no per-backend clock selection — though the README's fairness section makes one a pillar. |

None requires new hardware capability: the playback chain already programs timer0 from an arbitrary
`u16` reload via `gba-audio-hw`, so the rate-expressing layer exists and #304 is a restructuring of
`tts_bench`'s own module, not a custom mixer.

**Ordering**: #302 first — it changes the trait an engine would be written against, so settling it after
an integration means rewriting that integration. #303 is small and can land alongside either. #304 can
follow once an engine's native rate is known.

---

## 1. The product in one paragraph

One cartridge, one audiobook. `make audiobook-generate` takes a folder of text files (or a single EPUB/PDF)
and produces a ≤ 32 MiB `.gba` that boots to a "press Start" screen, displays the book's text with word-level
highlighting synchronized to TTS audio, and lets you pause/resume at any point while preserving your position.
Navigation is chapter/page-based rather than track-based. The UI reuses the album player's chrome bands and
scene system but adds a new scrolling text scene with real-time word highlighting.

---

## 2. What this app stands on (reuse from album player)

| Component | Where it lives | Reuse strategy |
|---|---|---|
| **Playback infrastructure** | `crates/gba-playback` | Direct reuse: ring buffer, DMA/timer discipline, pause/resume states |
| **Geometry/clock profiles** | `examples/album_player/src/geometry.rs`, `clock_profiles.rs` | Direct reuse or parameterize for TTS sample rates |
| **UI framework** | `examples/album_player/src/ui/` | Extend: add new scene kind, adapt chrome items |
| **Surface/band model** | `examples/album_player/src/surface.rs`, `chrome.rs` | Direct reuse: band stack, region enforcement |
| **Text layout** | `examples/album_player/src/text.rs`, `glyphs.rs` | Extend: add word-level positioning, highlighting support |
| **Key input handling** | `examples/album_player/src/keys.rs` | Direct reuse: edge detect, repeat, replay source |
| **Layout spec system** | `layout_spec.toml`, `album-layout-gen` | Extend: new variant for audiobook layout |
| **Bake tooling pattern** | `scripts/album_bake.py` | Adapt: new script `scripts/audiobook_bake.py` following same verdict pattern |

### What's NEW (not reused)

1. **TTS engine integration** (§0 must be resolved first)
2. **Text parsing and chapter segmentation**
3. **Word-level position tracking** (different from sample-based album timeline)
4. **Scrolling text scene with real-time highlighting**
5. **New manifest format** (`BKMK1` instead of `ALBM1`)

---

## 3. Key differences from Album Player

| Aspect | Album Player | Audiobook Player |
|---|---|---|
| **Content type** | Compressed audio (ULI2/FLAC) | Text + TTS synthesis |
| **Duration** | ~1 hour per album | 40+ hours per book |
| **Storage** | Audio blobs in ROM | Text files in ROM, no pre-baked audio |
| **Timeline unit** | Samples (album timeline) | Words/paragraphs/chapters |
| **Navigation** | Track list, skip prev/next track | Chapter/page navigation, paragraph jump |
| **Progress display** | Elapsed / total time (mm:ss) | Chapter X of Y, page N, word position |
| **Visual feedback** | Progress bar, album art, viz meter | Scrolling text with word highlighting |
| **Pause behavior** | Freeze DMA chain, preserve ring state | Stop TTS synthesis, remember current word |
| **Resume behavior** | Re-prime from ring head | Resume TTS from current word |
| **Chrome items** | previous / play_pause / next | prev_chapter / play_pause / next_chapter (or similar) |

---

## 4. Architecture

### 4.1 Where the code lives

Proposed structure:

```
examples/audiobook_player/
  src/audiobook_main.rs      ROM entry point, main loop
  src/tts.rs                 TTS engine seam (analogous to pcm.rs)
  src/backend/tts_*/         TTS backend implementations
  src/text_source.rs         Book text parsing, chapter segmentation
  src/word_tracker.rs        Current word position, highlighting state
  src/ui/scene/book.rs       New scene: scrolling text with highlighting
  src/layout_spec.toml       Audiobook-specific layout variant
  book.toml                  Book configuration (title, author, chapters)
  assets/text/               Source text files
```

**Alternative**: Extend `examples/album_player/` with feature flags. This keeps shared code in one place but
complicates the build. Decision needed after §0 resolution.

### 4.2 The TTS seam (new trait)

Analogous to `PcmSource`, we need a `TtsSource` trait. **The shape below is the original design sketch;
the seam actually implemented in `examples/tts_bench` differs from it**, and the difference is tracked as
open work rather than silently reconciled:

```rust
// Original sketch (word-level):
pub trait TtsSource {
    fn synthesize_word(&mut self, word: &str) -> Result<(), TtsError>;
    fn get_audio_frame(&mut self, out: &mut [i16]) -> Result<usize, TtsError>;
    fn reset(&mut self);  // Clear synthesis state between words
    fn current_word_complete(&self) -> bool;  // Has the current word finished synthesizing?
}
```

```rust
// Implemented in examples/tts_bench (chunk-level):
pub trait TtsSource {
    fn synthesize(&mut self, text: &str) -> Result<(), TtsError>;
    fn pull_frame(&mut self, out: &mut [i16]) -> Result<usize, TtsError>;
    fn reset(&mut self);
    fn current_word_boundary(&self) -> Option<u32>;  // sample index; None if unsupported
}
```

The implemented seam is **chunk-level** (whole text in, samples drained) rather than word-level. Two
consequences are open, not settled:

- **Streaming vs batch.** The chunk-level shape as implemented drains into a fixed buffer, which cannot
  express "keep the ring fed while the chain plays" — and the corpus does not fit any practical buffer.
  Tracked as **#302**.
- **Word boundaries.** `current_word_boundary()` returns a sample index rather than a completion flag,
  which is what §6.1's highlighting needs, but it is optional: engines that do not track word boundaries
  return `None`. Whether word-level synthesis belongs in the seam at all is still open.

**Design question**: Should the seam be word-level or phoneme-level? Word-level is simpler but less flexible.
Phoneme-level allows better prosody control but requires a dictionary. Decide after TTS engine selection.

### 4.3 Text source and chapter segmentation

The book text needs to be:

1. Parsed from input format (plain text, EPUB, PDF?)
2. Segmented into chapters (by headers, page breaks, or explicit markers)
3. Indexed for random access (chapter → byte offset mapping)
4. Stored efficiently in ROM (compressed? plain UTF-8?)

**Proposed manifest (`BKMK1`)**:

```
Header:
  magic: "BKMK1"
  version: u16
  n_chapters: u16
  title_offset: u32, title_len: u16
  author_offset: u32, author_len: u16
  
Chapter table (n_chapters entries):
  title_offset: u32, title_len: u16
  text_offset: u32, text_len: u32
  
String pool:
  [title][author][chapter titles...]
  
Text data:
  [chapter 0 text][chapter 1 text]...
```

**Compression**: Consider LZSS or similar for text (typical compression ratio 2-3x for prose).
Decision needed based on measured book sizes.

### 4.4 Word tracking and position

Unlike albums (where position = sample number), audiobooks need:

- **Current chapter index**
- **Current paragraph index within chapter**
- **Current word index within paragraph**
- **Character offset within current word** (for sub-word highlighting, optional)

This state must survive pause/resume and be serializable for "bookmark" features (future).

---

## 5. UI changes

### 5.1 Chrome band modifications

The chrome bands remain, but items change:

| Item | Album Player | Audiobook Player |
|---|---|---|
| Left item | `previous` (track) | `prev_chapter` or `prev_page` |
| Center item | `play_pause` | `play_pause` (same) |
| Right item | `next` (track) | `next_chapter` or `next_page` |

**Clock display**: Replace "elapsed / total" with:
- Chapter indicator: "Ch 3/12"
- Page indicator: "Page 45" (if page-based)
- Or progress percentage: "37%"

**Progress bar**: Could show chapter progress within current chapter, or overall book progress.
Decision needed based on UX testing.

### 5.2 New scene: `book` (scrolling text with highlighting)

This is the core new UI element. Requirements:

1. **Display multiple lines of text** (how many? depends on font size — see §6)
2. **Auto-scroll** as TTS progresses through text
3. **Word-level highlighting**: Current word shown differently (inverse video? underline? color?)
4. **Smooth scrolling**: Not jumpy; ideally pixel-by-pixel or line-by-line
5. **Manual scroll override**: User can scroll ahead/back temporarily (future feature?)

**Rendering approach**:

- Use existing glyph atlas infrastructure
- Need word boundary detection in rendered text
- Highlighting: draw current word with inverted palette or different color
- Scrolling: update BG map entries as position advances

**Performance concern**: Redrawing text every frame is expensive. Options:

1. **Dirty rectangle tracking**: Only redraw changed cells (like album player's list scene)
2. **Double buffering**: Render to shadow buffer, swap on vblank
3. **Tile caching**: Cache rendered words as tiles, reuse across scrolls

Decision needed after prototyping.

### 5.3 Font size and readability

**Problem**: The current product face (`ark-pixel-10px` at 16px pitch) may be too large for dense text.
The 8px instrument face is too small.

**Options**:

1. **Use 12px or 14px intermediate size**: Requires finding/creating a font that rasterizes cleanly
2. **Scale existing font**: May introduce aliasing artifacts
3. **Custom bitmap font**: Design a compact font specifically for audiobook text

**Constraint**: Font must have all glyphs on pixel grid (no sub-pixel rendering).

**Recommendation**: Research available pixel fonts in the 10-14px range that meet GBA constraints.
May need to commission or create one.

---

## 6. Text rendering details

### 6.1 Word boundary detection

To highlight the current word, we need to know where words start/end in the rendered text.

**Approach**:

1. Parse text into tokens (words, punctuation, whitespace)
2. Track token positions as we render
3. When TTS reaches word N, look up its screen coordinates
4. Apply highlight style to those cells

**Challenges**:

- Word wrapping: Lines break at spaces, so a word's position depends on line width
- Punctuation: Should punctuation be part of the word or separate?
- Hyphenation: Long words may need breaking (future feature?)

### 6.2 Scrolling strategy

**Option A: Line-by-line scroll**
- When current line is fully spoken, shift entire view up by one line
- Simple to implement, matches typical e-reader behavior
- May feel jumpy if lines are tall

**Option B: Pixel-by-pixel scroll**
- Smooth continuous scrolling as text progresses
- More complex: need to track sub-line position
- Better UX but higher implementation cost

**Option C: Hybrid**
- Scroll line-by-line normally
- Smooth scroll within a line for very long paragraphs

**Recommendation**: Start with Option A (line-by-line), evaluate UX, add smooth scrolling if needed.

### 6.3 Highlighting style

Options (in order of preference):

1. **Inverse video**: Swap foreground/background colors for current word
   - Pros: High contrast, easy to implement
   - Cons: Can be visually jarring
   
2. **Underline**: Draw a line under current word
   - Pros: Less intrusive
   - Cons: Requires extra tile row or overlay
   
3. **Color change**: Render current word in accent color
   - Pros: Subtle, modern look
   - Cons: May not be visible on all displays (colorblindness concern from §5.6 of ALBUM-PLAYER.md)

4. **Box/border**: Draw a rectangle around current word
   - Pros: Clear indication
   - Cons: Uses more tiles, may clutter layout

**Decision**: Prototype options A and C, test with target users (including colorblind considerations).

---

## 7. Scene design

### 7.1 Scene registry extension

Add new scene kind to `layout_spec.toml`:

```toml
[[scene]]
kind = "book"
focus = "none"  # or "items" if we want interactive text selection
resident = true
cycle = true
```

### 7.2 Scene state machine

States:

1. **Idle**: Book loaded, waiting for Start press
2. **Playing**: TTS synthesizing, text scrolling, word highlighting active
3. **Paused**: TTS stopped, text frozen at current word, position preserved
4. **Navigating**: User pressing prev/next chapter (text jumps to new chapter)

Transitions mirror album player's transport states but adapted for TTS.

### 7.3 Input handling in book scene

| Button | Action |
|---|---|
| Start | Toggle play/pause (global, same as album) |
| L/R | Previous/next chapter (or page) |
| Up/Down | Scroll text manually (when paused?) |
| A | Activate (maybe jump to next paragraph?) |
| B | Return to chrome focus |

**Open question**: Should manual scrolling be allowed during playback? Probably not (confuses sync).
Allow when paused only.

---

## 8. Bake tools

### 8.1 New bake script: `scripts/audiobook_bake.py`

Follows the same pattern as `album_bake.py`:

1. Read `book.toml` configuration
2. Parse input text files (EPUB/PDF/plain text)
3. Segment into chapters
4. Generate `BKMK1` manifest
5. Compress and pack text data
6. Validate against constraints (size limits, encoding checks)
7. Emit `.gba` ROM

**Verdict pattern**: Refuse bad input by name (like album bake refuses invalid audio).

**The benchmark corpus is a smaller instance of the same job.** `examples/tts_bench` needs one fixed text
baked into a ROM with a checksum pin, and its intended pipeline — host-side bake to a generated module,
embed so a stale corpus is a compile error, verify the pin on target *before* synthesizing — is described
in [`examples/tts_bench/assets/README.md`](examples/tts_bench/assets/README.md). The verification step is
the part worth carrying into `audiobook_bake.py`: without it, "host and ROM agree" can be true of two
different corpora.

### 8.2 Text preprocessing

Steps:

1. **Extract text** from source format (EPUB → HTML → plain text; PDF → text extraction)
2. **Normalize whitespace** (collapse multiple spaces, normalize line endings)
3. **Detect chapter boundaries** (regex for "Chapter N", markdown headers, etc.)
4. **ASCII fold** if needed (same as album titles — U+0020–U+007E only?)
   - **Problem**: Audiobooks may contain non-ASCII characters (accents, quotes, etc.)
   - **Solution**: Extend glyph atlas? Or transliterate? Decision needed.

### 8.3 Compression considerations

Text compression options:

1. **LZSS**: Simple, good compression ratio (~2-3x for prose), low memory
2. **Huffman coding**: Better for repeated patterns, more complex
3. **No compression**: Fastest, largest ROM footprint

**Recommendation**: Implement LZSS first (proven in GBA homebrew), measure results on sample books.

---

## 9. Budgets and constraints

### 9.1 Memory budget

GBA has 4 MB address space, but realistically:

- **EWRAM**: 256 KB (work RAM, stack, heap)
- **IWRAM**: 32 KB (fast code/data)
- **VRAM**: 96 KB (tile data, maps, palettes)
- **ROM**: Up to 32 MiB (cartridge size limit)

**Text storage**: A 40-hour audiobook ≈ 360,000 words ≈ 2.5 MB raw text. With 2x compression ≈ 1.25 MB.
Fits comfortably in 32 MiB ROM.

**TTS engine code**: Unknown until §0 resolved. Estimate 50-200 KB depending on approach.

**VRAM budget**: Text rendering needs tiles for glyphs + highlight overlays. Current atlas uses ~188 tiles.
Adding word highlighting may need 50-100 more tiles. Still within 512-slot pool.

### 9.2 CPU budget

**Critical question**: Can TTS synthesis run in real time alongside text rendering?

Album player measurements:
- ULI2 decode: ~86% of one audio period at worst frame
- FLAC decode: ~104% of period (too slow, hence 16 kHz rate)

TTS synthesis cost depends entirely on engine choice (§0). Must be measured before committing.

**Worst case**: If TTS takes >50% of CPU, text rendering will suffer. May need to:
- Reduce text update frequency
- Simplify highlighting
- Use lower sample rate for TTS output

### 9.3 Audio quality

TTS output sample rate? Options:

- **8 kHz**: Telephone quality, lowest CPU cost
- **16 kHz**: FM radio quality, moderate cost (matches FLAC arm)
- **22 kHz**: Better quality, higher cost
- **32 kHz**: CD quality (unlikely feasible for TTS on GBA)

**Recommendation**: Start at 16 kHz (proven feasible), optimize down if needed.

---

## 10. Work ladder

### Phase 0: TTS engine research (§0) — BLOCKING

- [x] Survey candidates (2026-12-24; results in §0)
- [x] Build the measurement vehicle (`examples/tts_bench`, PR #301)
- [ ] Close the three structural gaps that block a first measurement: **#302** (streaming seam),
      **#303** (ROM ignores the backend features and would print PASS for an engine it never ran),
      **#304** (rate module cannot express a per-engine rate). Order matters: #302 changes the trait an
      engine is written against, so it lands first.
- [ ] Prototype/benchmark top candidate
- [ ] Decision: which engine, measured feasibility
- [ ] **Gate**: §0 marked RESOLVED

### Phase 1: Foundation (after Phase 0)

- [ ] Create `examples/audiobook_player/` skeleton (or extend album_player with features)
- [ ] Implement `TtsSource` trait and backend wrapper
- [ ] Basic text parsing and chapter segmentation
- [ ] Generate simple test book (short excerpt)
- [ ] **Gate**: Can synthesize audio from text on GBA

### Phase 2: UI integration

- [ ] Add `book` scene to layout spec
- [ ] Implement basic text rendering (no highlighting yet)
- [ ] Wire up TTS playback to text position
- [ ] **Gate**: Text displays and scrolls roughly in sync with audio

### Phase 3: Word highlighting

- [ ] Implement word boundary detection
- [ ] Add highlighting style (start with inverse video)
- [ ] Sync highlight to TTS output precisely
- [ ] **Gate**: Current word highlighted accurately during playback

### Phase 4: Navigation and polish

- [ ] Chapter navigation (prev/next buttons)
- [ ] Pause/resume with position preservation
- [ ] Chrome band updates (chapter indicator, progress bar)
- [ ] Manual scroll when paused
- [ ] **Gate**: Full user workflow works end-to-end

### Phase 5: Optimization and testing

- [ ] Profile CPU usage, optimize hot paths
- [ ] Test with multiple book formats/lengths
- [ ] Validate on real GBA hardware
- [ ] Documentation and user guide
- [ ] **Gate**: Product-ready audiobook player

---

## 11. Open questions (beyond §0)

These will be resolved during implementation:

1. **Text encoding**: ASCII-only (like album titles) or extended character set?
   - If extended: which glyphs to add to atlas? Cost/benefit analysis needed.

2. **Input formats**: Plain text only, or also EPUB/PDF?
   - EPUB parsing adds complexity but expands content sources.

3. **Bookmark feature**: Should users be able to save multiple positions?
   - Nice-to-have, not MVP. Defer to post-v1.

4. **Search functionality**: Can users search within the book?
   - Requires text index in ROM. Probably defer.

5. **Font selection**: What font size/style for optimal readability?
   - User testing required. May need custom font design.

6. **TTS voice customization**: Multiple voices? Speed control?
   - Depends on TTS engine capabilities (§0).

7. **Chapter metadata**: Should chapters have titles displayed, or just numbers?
   - UX decision based on testing.

---

## 12. Non-goals (for v1)

Explicitly out of scope for initial release:

- ❌ Multiple books per cartridge (one book per ROM, like one album per ROM)
- ❌ DRM or copy protection
- ❌ Cloud sync or online features
- ❌ Adjustable TTS parameters (speed, pitch, voice) unless trivially supported by engine
- ❌ Advanced text formatting (bold, italic, links)
- ❌ Image/embedded media in books
- ❌ Export/import of bookmarks
- ❌ Sleep timer
- ❌ Playback speed adjustment

These may be revisited in future versions based on user feedback.

---

## 13. Definition of done (v1)

An audiobook player is considered v1-complete when:

1. ✅ TTS engine selected and integrated (§0 resolved)
2. ✅ Can load a book from text files and segment into chapters
3. ✅ Displays text with word-level highlighting synchronized to audio
4. ✅ Play/pause works with position preservation
5. ✅ Chapter navigation (prev/next) works
6. ✅ Runs without underruns on real GBA hardware
7. ✅ UI is readable and usable (tested with target users)
8. ✅ Bake tool produces valid ROM from book configuration
9. ✅ Documentation covers setup, usage, and limitations

---

## Appendix A: Relationship to Album Player

The audiobook player **shares infrastructure** with the album player but is a **separate product**:

- Different content type (text vs audio)
- Different navigation model (chapters vs tracks)
- Different UI focus (text rendering vs artwork/viz)
- Different backend (TTS vs codec decoding)

However, they share:
- Playback infrastructure (ring buffer, DMA, timers)
- UI framework (panes, focus, scenes)
- Surface/band model
- Text rendering basics
- Key input handling
- Build/bake tooling patterns

**Code sharing strategy**: TBD after Phase 0. Options:
1. Separate crates with shared dependencies
2. Single crate with feature flags
3. Shared library crate + two application crates

Decision depends on how much code is truly reusable vs audiobook-specific.

---

## Appendix B: Sample book.toml configuration

```toml
[book]
title = "Example Audiobook"
author = "Author Name"
source = "assets/text/chapter-*.txt"  # Glob pattern for chapter files
encoding = "utf-8"

[chapters]
# Optional: explicit chapter list instead of auto-detection
detect_by = "regex"  # or "manual"
pattern = "^Chapter \\d+"

[audio]
sample_rate = 16000
tts_engine = "sano"  # Depends on §0 decision

[layout]
variant = "book-A"  # New variant for audiobook text layout

[text]
font_size = 12  # Hypothetical; actual value TBD
highlight_style = "inverse"  # or "underline", "color"
scroll_mode = "line"  # or "pixel"
```

---

**Next steps**: Resolve §0 (TTS engine research) before any implementation work begins.