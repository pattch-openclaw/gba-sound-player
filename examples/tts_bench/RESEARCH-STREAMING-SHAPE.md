# Research: the streaming shape of TTS engines (#302)

**Status**: research findings, 2026-12-25. This documents what the two leading candidate
engines actually do at their synthesis boundary, and what that means for the `TtsSource`
seam redesign tracked as #302. It is an input to the design conversation, not a decision.

**Sources read** (fetched 2026-12-25, pinned by repo/branch, not by commit):

| Source | What was read |
|---|---|
| `numediart/MBROLA` @ master — `Engine/mbrola.c`, `Engine/mbrola.h`, `Engine/diphone.h`, `Database/database.h`, `Database/database.c` | the diphone engine's synthesis loop and its library-mode pull API |
| `ethanak/Mimbrola` @ main — `esprola.c`, `esprola.h`, `esprola_local.h`, `AudioGeneratorMbrola.cpp/.h`, `tools/README.md`, `tools/voice2c.c` | the ESP32 port: how MBROLA was actually made to run on a microcontroller |
| `rommix0/glottis-tts` @ main — `src/lib.rs`, `src/_synth.rs`, `src/_vtm.rs`, `src/_locus.rs`, `src/_vtbl.rs` | the formant engine's sample-at-a-time API, its fixed-point DSP split, and its front end |

---

## 1. MBROLA: a pull-based diphone engine with a bounded internal buffer

### The library-mode API is already streaming

MBROLA has two build modes (`Engine/mbrola.h`):

- **Standalone** (`Synthesis()` / `oneshot_Mbrola()`): input-driven, synthesizes whole
  diphones and writes them to a file. Not relevant here.
- **Library** (`readtype_Mbrola(mb, buffer_out, nb_wanted, sample_type)`): *output-driven*.
  The caller asks for `nb_wanted` samples; the engine synthesizes only as many diphone
  frames as it needs to fill that request, and returns the effective count (0 = end of
  stream). This is exactly the pull shape a ring-buffered player wants.

The internal state machine (`readtype_Mbrola`, `Engine/mbrola.c:823`):

1. On first call: `reset_Mbrola`, then `NextDiphone` to prepare the first diphone pair
   (`prev_diph` / `cur_diph` — synthesis of one diphone needs pitch information from the
   next, so two are always in flight).
2. Per request, it loops: emit zero-padding (for extra-low-pitch gaps), then copy from
   `ola_integer[0..buffer_shift]` (the overlap-add output buffer) into the caller's buffer,
   advancing `eaten`. When the OLA buffer drains and frames remain in the current diphone,
   it OLAs the next frame; when the diphone is exhausted, it calls
   `NextDiphone` → `MatchProsody` → `Concat` to prepare and synthesize the next one.

### The synthesis unit is a pitch-synchronous OLA frame, not a diphone

The granularity that matters for flow control is **not** the diphone (variable length,
tens of ms) but the **OLA frame**:

- Frame length is `2 × MBRPeriod` samples in the overlap-add window; each synthesized
  frame advances output by `shift = frame_pos[k] − frame_pos[k−1]` samples, which is one
  pitch period for voiced frames and `MBRPeriod` for unvoiced ones (`OverLapAdd`,
  `mbrola.c:668`). So the *output* chunk per synthesis step is a pitch period — roughly
  50–200 samples at voice frequencies, i.e. **sub-millisecond to a few milliseconds of
  audio per step**.
- `MBRPeriod` is a database property (read from the voice file; `database.c:219`, capped
  at 400). Standard voices run 16 kHz with periods in the low hundreds of samples.
- The OLA buffer itself is tiny: `ola_integer[2*MBRPeriod]` int16 — **a few hundred bytes
  to ~1.6 KB** depending on the voice (`mbrola.c:133`, `esprola_local.h:324`).

### Cost structure per step (from the code, not measured)

Per OLA frame the engine does: a `memmove` of the OLA window (`end_window` samples),
then either the unvoiced path (one weighted copy loop over `2*MBRPeriod` samples with an
energy-correction multiply) or the voiced path (interpolation between two database frames
with a Hanning weight). Plus, once per diphone: `MatchProsody` (a stride loop over
analysis frames with pitch-period lookups, float arithmetic) and `Concat` (smoothing
vector computation). **The core DSP is int16 in/out but the prosody matching is float** —
`theta1/theta2/beta`, `GetPitchPeriod` all use `float`. On ARM7TDMI that is software
float; this is a real cost the survey's "integer arithmetic" claim understates.

### Mimbrola: the embedded precedent, and what it proves

Mimbrola (`ethanak/Mimbrola`) is a working MBROLA-on-ESP32 port and answers several of
the open questions directly:

- **It uses the library-mode pull API unchanged**: `read_Mbrola(mbrola, buffer, 1024)`
  into a **1,024-sample int16 buffer** (`AudioGeneratorMbrola.h:56`), drained one sample
  at a time by the audio task (`AudioGeneratorMbrola.cpp:127`). The ESP32's I2S/DAC pulls
  from that buffer; synthesis runs only when it empties. **This is the ring-buffer pattern
  #302 needs, already proven at microcontroller scale** — with a buffer two DMA periods'
  worth of samples.
- **Static allocation**: `USE_STATIC_MBROLA` puts the whole `Mbrola` struct in BSS
  (`esprola.c:43`); no malloc on the synthesis path. The diphone wave buffers are
  `int16 buffer[max_samples]` inside the struct, sized by the voice's largest diphone.
- **Voice data comes from SPI flash**, not RAM: `getdiphone_data` reads diphone waves on
  demand (`esprola.c:1606`), with A-law or µ-law compression options that halve or quarter
  the footprint (`tools/README.md`). The GBA analogue is cartridge ROM reads — the same
  pattern, since GBA cart reads are memory-mapped and cheap.
- **Voice rate is whatever the database says** (`MBRFreq`, emitted by `voice2c` into a
  generated header, `voice2c.c:737`); Mimbrola programs the DAC to it
  (`set_voicefreq_Mbrola`). Standard MBROLA voices are 16 kHz — which is *below* the
  scaffold's current 16,384 Hz placeholder and close enough that a rate decision (#304)
  has a real choice to make.

### What this means for the seam

- MBROLA's natural shape is **`pull_frame(out) -> n` with text fed incrementally** — its
  own API is `readtype_Mbrola(buffer, nb_wanted)` against a phoneme command stream that
  the parser pulls line-by-line (`grabLine` callback in Mimbrola). The engine never needs
  the whole text up front; it needs *the next phone*.
- The internal buffer is bounded and small (one OLA window + two diphones' pitch data),
  so **flow control is trivial**: the caller decides when to call, and the engine does one
  frame's worth of work per call. Worst-case cost per call is bounded by
  `MatchProsody + Concat + OverLapAdd` for one diphone — measurable, and the variance
  across phones is the question research item 3 below leaves open.
- **No word-boundary tracking exists in MBROLA.** The parser sees phones; word boundaries
  are a front-end concern (the PHO command stream can carry them as markers, but the
  engine does not report them back). `current_word_boundary()` would have to be built by
  the *harness* counting samples per word from the front end's output, or by extending the
  port. This is evidence for keeping word boundaries **outside** the core seam (design
  point D6 below).

---

## 2. glottis-tts: a sample-at-a-time formant engine, already fixed-point in the hot path

### The API is push-per-sample with backpressure

glottis (`rommix0/glottis-tts`) is `no_std` ("needs only an allocator", `lib.rs:49`) and
its public surface is **async, sample-at-a-time**:

```rust
pub trait WriteSample {
    type Error;
    fn write_sample(&mut self, sample: i16) -> impl Future<Output = Result<(), Self::Error>>;
}
```

(`lib.rs:99`.) The docs are explicit about the contract that matters here: *"`write_sample`
may wait, to keep pace with an audio device. An error from it stops the synthesis."* The
synthesis loop (`run_synth`, `lib.rs:149`) is:

```rust
while synth.is_running() {
    ...
    out.sample(synth.sample(*f0), seg).await?;
}
```

One sample per iteration, and **the sink can apply backpressure** — on the GBA this maps
directly onto "synthesize only while the ring has room," which is the album player's
`has_room()` flow control verbatim. glottis was *designed* for a device-paced consumer;
it is the only candidate whose API already assumes streaming.

### The unit of work is one sample; the unit of cost is a frame

- `engine::sample(f0)` (`_synth.rs:1643`) advances the phone by `clock_steps()` (usually 1
  control step per sample, more when sped up) and steps the vocal-tract model (`_vtm.rs`).
- The VTM runs a **frame-based coefficient update every `FRAME = 32` samples** (at
  22,050 Hz; `_vtm.rs:491`) — formant targets, gains, glottal parameters are recomputed in
  float at frame boundaries, and the per-sample DSP glides between them in **fixed point**.
- The fixed-point split is explicit (`_vtm.rs:487`): *"the DSP runs on 32-bit integers, so
  a chip without a floating-point unit keeps up."* Coefficients are Q28, signals Q27; the
  cascade is 9 biquad resonators + nasal zero, the parallel branch ~6 more, all integer
  `mul`/shift (`_vtm.rs:505`, `cascade`/`parallel` at 1502/1538). The float work
  (`libm::powf/sinf/cosf/expf` — 47 call sites in `_vtm.rs`) is concentrated in the
  per-frame path and the glottal pulse generator, **not** in the per-sample resonator loop.

This is the single most important finding for the feasibility question: **the engine that
AUDIOBOOK-PLAYER.md §0 ranked "unknown — needs measurement" has already done the
fixed-point conversion of its hot path.** The remaining float is per-frame (every 32
samples ≈ every 1.45 ms), not per-sample. Whether that float budget fits ARM7TDMI is a
measurement (#302's whole point), but the shape is right: the sanoTTS failure mode
("floating-point support code dominates runtime on FPU-less hardware") is structurally
absent here — glottis's support code *is* the fixed-point DSP.

### Memory shape

- The formant table is a static `u16` array: `TABLE_LEN = 58 × 31 = 1,798` entries ≈
  **3.6 KB** (`_vtbl.rs:38-41`) — ROM-resident, no loader.
- Per-phone state is fixed-size structs (the `engine`, two `Path`s of
  `[i32;5]×8` + `[f32;5]×8` each ≈ a few hundred bytes, `_locus.rs:142`). No per-text
  growth in the synth core.
- **The front end allocates**: `Reading` holds `Vec<u8>` tokens and `Vec<String>` texts
  per sentence (`lib.rs:308`), and `normalize` builds a `String`. Sentence-at-a-time, so
  bounded by the longest sentence — but on the GBA this means the *harness* must feed text
  in sentence-sized pieces and free between them, or use the `sentence()` entry point with
  pre-tokenized input. This is a real allocator-pressure point the batch seam hides.

### Text front end: the corpus's non-ASCII characters are handled

glottis's normalizer explicitly handles the corpus's tricky characters — its own test
suite pins `wait\u{2014}no → "wait , no"` and `\u{2018}single ones\u{2019}` (`lib.rs:1509,
1511`). Em dash and curly apostrophe are transliterated, not rejected. The front end is
also where the *variable* cost lives: dictionary lookup, morphological analysis,
letter-to-sound for unknown words — all per-word, all before any sample exists. For the
measurement this means **front-end cost must be separable from synthesis cost** (research
item 5): glottis makes this easy because `sentence()` takes pre-tokenized phone tokens and
skips the front end entirely (`lib.rs:418`).

### Word boundaries: already in the engine

glottis tracks segments at **phone granularity** with a `word_start` flag per phone
(`load(..., word_start: bool)`, `_synth.rs:1303`) and reports `segment()` / `position()`
back through the sink (`SpeechSink::sample(x, seg)` — "the segment each belongs to (for lip
sync)", `lib.rs:120`). A phone→word mapping exists in the front end (tokens carry word
boundaries). So unlike MBROLA, **glottis can answer "which word is playing" without
harness-side bookkeeping** — evidence that `current_word_boundary()` belongs in the seam
as an *optional* capability some engines have and others don't, not as a required method.

### Rate

`SAMPLE_RATE = 22,050` (or 44,100 with a feature; `_vtm.rs:18`). This is the engine the
README's `tps = 761` worked example is about — and #304's restructuring exists to serve
exactly this case.

---

## 3. Cross-engine comparison: what the seam must accommodate

| Property | MBROLA (port) | glottis-tts | Seam implication |
|---|---|---|---|
| Synthesis granularity | OLA frame ≈ one pitch period (50–200 samples) | one sample (frame of 32 for coefficients) | `pull_frame` must accept "produced fewer than asked" as normal, not exceptional |
| Internal buffering | bounded: one OLA window + 2 diphones (~KB) | none beyond current phone state | neither engine needs a large input queue; **feed can be sentence/paragraph-granular** |
| Text input shape | phoneme command stream, pulled line-by-line | normalized text or pre-tokenized phones, streamed char-by-char | seam's `synthesize(&str)` should mean "here is more text," callable repeatedly — not "here is all of it" |
| Backpressure | caller-driven (pull API) | sink-driven (`write_sample` may wait) | both reduce to: **harness calls pull only when the ring has room** |
| Float in hot path | prosody matching (per diphone) | per-frame coefficient update (per 32 samples); DSP is fixed-point | measurement must separate float-heavy phases; neither is "all integer" as §0's table implies for MBROLA |
| Word boundaries | none in engine | phone segments with word flags | optional capability, not a required method |
| Voice data | ROM/flash-resident diphone DB, read per diphone (Mimbrola pattern) | static 3.6 KB table + dictionary/LTS in ROM | both fit the "data in cart, code in IWRAM" model; voice-pack size is a ROM-budget question, not RAM |
| Native rate | database-defined, typically 16 kHz | 22,050 Hz | #304 must serve both; neither matches the current 16,384 placeholder |
| Allocator use | none on synth path (Mimbrola: static + flash reads) | front end allocates per sentence | host witness and ROM must agree on *when* allocation happens; bench should measure peak heap |

---

## 4. What remains open (feeds the design conversation)

These are the research items from the #302 exploration that this pass did **not** settle,
stated precisely so the design discussion can name them:

1. **Worst-case cost per synthesis step.** Neither engine's code tells us cycles; mGBA
   measurement will. But the *shape* of the question is now sharper: for MBROLA it is
   `MatchProsody + Concat + OverLapAdd` for one diphone (variable with phone pair, float
   included); for glottis it is one sample's fixed-point DSP plus, every 32nd sample, the
   float frame update plus, per phone, `load()`/`build_path()`. The flow-control bound the
   seam needs ("max samples this call could produce") is **not knowable from the API** for
   either engine — MBROLA's output per call is bounded by what the caller asked for;
   glottis's by one sample. This pushes toward a seam where **the harness chooses the pull
   size and the engine promises only to make progress**, with worst-case *time* per pull
   measured, not declared.

2. **Front-end vs synthesis cost separation.** glottis offers it structurally (`sentence()`
   skips the front end); MBROLA's parser is interleaved with synthesis (the `grabLine`
   callback fires inside `NextDiphone`). A fair-comparison seam needs a way to run the
   front end once and time synthesis alone for *both* engines — for MBROLA that means the
   port must pre-parse the phoneme stream into a buffer before the timed loop, which is a
   porting decision, not a seam decision, but the seam should not prevent it.

3. **mGBA timing under concurrent DMA.** Unresolved from code reading; needs an experiment
   (the album player's `handler_samples`/timer2 pattern is the starting point). This is a
   harness question, orthogonal to the trait shape.

4. **glottis on thumbv4t: does it build, and what does it cost?** The fixed-point DSP is
   promising but unmeasured; `libm` on ARM7TDMI is software float throughout; the front
   end's `Vec`/`String` use needs an allocator story (the bench has none yet — `no_std` +
   `alloc` is declared in `lib.rs` but nothing supplies a heap). The README's "next steps"
   already lists vendoring glottis and attempting a thumbv4t build; this research confirms
   that is the right first integration target, with MBROLA as the fallback whose *shape* is
   better understood.

---

## 5. Conclusions carried into the #302 design

- **The batch seam is wrong for both candidates.** MBROLA's own library API is pull-based;
  glottis's is push-with-backpressure. Neither wants "synthesize whole text into a buffer."
  The trait should express *incremental feed + incremental drain*, with end-of-stream as a
  distinct state from "empty right now."
- **Feed granularity is sentence/paragraph, not word.** Both engines consume text
  progressively but neither needs word-at-a-time feeding; MBROLA's parser and glottis's
  reader both buffer at least a sentence. The seam's `synthesize` can stay chunk-granular
  *if* its contract says "more text may follow" — the current doc comment ("Returns when
  synthesis of this chunk is complete") is what makes it batch-shaped.
- **Flow control belongs to the harness, expressed as pull size.** Both engines' natural
  contract is "give me a buffer, I fill what I can." The ring's `free_samples()` is the
  honest bound; the engine should not declare frame sizes it cannot guarantee.
- **Word boundaries stay optional.** One candidate has them natively, one does not; a
  required method would force MBROLA-side bookkeeping that the engine's architecture does
  not want. Keep `current_word_boundary() -> Option<u32>` as-is, and let the highlighting
  feature (#302-adjacent, later) build on engines that have it.
- **The rate question (#304) is real for both**: 16 kHz (MBROLA voices) and 22,050 Hz
  (glottis) are both off the current power-of-two placeholder. The seam's sample contract
  ("at the engine's native rate") is right; the chain's rate must become per-engine.
- **Allocation is a measured quantity, not an assumption.** glottis allocates in its front
  end; MBROLA (as ported by Mimbrola) does not. The bench should report peak heap use per
  engine alongside cycles — it is part of "can this run on the GBA."
