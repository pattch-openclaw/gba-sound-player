# Design: glottis front-end memory (ladder step 2)

**Status**: Proposed — design decision with measurements behind it.
**Date**: 2026-12-26
**Companion to**: [`LADDER-GLOTTIS-INTEGRATION.md`](LADDER-GLOTTIS-INTEGRATION.md) (step 2 is this document's subject), [`RESEARCH-STREAMING-SHAPE.md`](RESEARCH-STREAMING-SHAPE.md) §2–§4 (what glottis does at the synthesis boundary).

Step 2 of the ladder asks: how are glottis's front-end allocations served on target, given that the
bench has no heap and the project is **not coupled to one corpus** — it must generalize across any
ebook, including texts with sentences far longer than anything in the test corpus? This document
records the measurements that decide the question, the design they point to, and the two tuning
axes the design leaves open.

---

## 1. The measurements

Instrumented with a counting `GlobalAlloc` on the host (system allocator underneath; peak = high-water
of live bytes), synthesizing through `Speaker::speak()` with a sink that discards samples. Reproduce
with the harness in §5. All figures are **host** measurements; §6 states what transfers and what does
not.

### 1.1 Peak live heap is linear in *sentence* length, ~1 KB per word

One sentence fed as a single `speak()` call:

| sentence | peak live heap |
|---|---|
| 10 words | 12,838 B |
| 25 words | 27,927 B |
| 50 words | 52,803 B |
| 100 words | 102,633 B |
| 200 words | 201,702 B |
| 400 words | 400,849 B |
| 800 words | 798,517 B |

The slope is ~1,000 B/word with a small fixed floor. **glottis has no sentence-length guard of its
own** — nothing in `src/` bounds a `Draft` or an `Utterance`, so the growth is unbounded from the
engine's side.

### 1.2 The same total text, split differently, costs very differently

400 words total, three ways:

| splitting | peak live heap |
|---|---|
| one 400-word sentence | 409,874 B |
| 8 × 50-word sentences | 79,257 B |
| 40 × 10-word sentences | 26,946 B |

A 15× reduction for the same text. The cost is **per sentence, not per book**: the `Draft`
(`tokens: Vec<u8>`, `texts: Vec<String>`, `marks`) accumulates a whole sentence before synthesis
starts, and `Utterance::build_in` then materializes the full phone/syllable/word plan for that
sentence at once. Neither is streamable from outside — the allocation happens inside glottis, between
`feed`-equivalent input and the first sample out.

### 1.3 The Speaker retains nothing across calls

100 consecutive 30-word sentences through one `Speaker`: peak 38,162 B, **end live 9,024 B**. No
accumulation, no leak — the per-sentence cost is paid and released each time. (The residual ~9 KB is
the Speaker's own state plus allocator rounding, not growth.)

### 1.4 Where the fixed costs live

glottis's large statics are **`.rodata` (cart), not RAM**: `dictdat` 495,303 B, the `KNOWN` table
327,460 B, `SAMPLES`/`LAST_KIND` small. They cost cart space, which is abundant (32 MiB ceiling;
AUDIOBOOK-PLAYER.md §9.1 budgets text at ~1–2 MB), and they do not touch the EWRAM/IWRAM budgets at
all. The synthesis path itself allocates nothing beyond the front end (RESEARCH §2: "no malloc on the
synthesis path" is true of MBROLA; for glottis the equivalent property is that the *per-sample DSP*
allocates nothing — the front end is the only allocator user).

### 1.5 The memory at our disposal

| pool | size | notes |
|---|---|---|
| **IWRAM** | 32 KiB | fast code/data **and the stack — one budget**. The album player's product image leaves 6,392 B of stack under `.iwram` 26,120 B; this is the scarce RAM (ALBUM-PLAYER.md R6). |
| **EWRAM** | 256 KiB | work RAM: data, tables, `.bss`, heap, ring. The product image uses 129,312 B; a TTS image with glottis linked would have roughly **~130 KB of headroom** before the ring and UI state are counted. |
| ROM | ≤ 32 MiB | cart: code, tables, text. Abundant for this purpose. |

The binding constraint is therefore: **a single sentence whose front-end working set exceeds ~100 KB
does not fit the EWRAM headroom a TTS image would have**, and no external allocator can change that,
because the allocation is internal to glottis's whole-sentence plan build.

---

## 2. The design

**Bound the sentence at the harness; serve the bounded front end from a fixed pool. Do not build a
general-purpose heap allocator.**

### 2.1 The harness owns sentence segmentation

Feed `speak()` one bounded sentence at a time. The splitter breaks on:

1. **Sentence-final punctuation** (`.`, `?`, `!`) — the natural boundary, and what glottis's own
   front end treats as a sentence end (`Draft::is_sentence`);
2. **A hard word-count cap** — because real ebooks contain run-on sentences, semicolon chains, and
   list-like prose that blow past any punctuation-only rule. The cap is the mechanism that makes the
   design robust for *any* ebook, which is the project's stated goal; punctuation alone is not.

The cap is a **declared constant with a tuning story** (§4), not a magic number: it is the one knob
that trades memory pressure against prosodic fidelity, and it should be chosen by measurement, then
re-measured when the corpus or the engine changes.

### 2.2 A fixed bump pool over a reserved EWRAM region

Sized to the cap with headroom — not `alloc`'s default general allocator. Rationale:

- glottis's allocation pattern is now **known and bounded**: per-sentence, linear in word count,
  freed before the next sentence (§1.2, §1.3). A workload this well-characterized does not need a
  general allocator; it needs a region that cannot fragment and fails by name on exhaustion.
- A bump pool is simpler than any alternative that could work here, and simplicity is a correctness
  property on a platform where the failure mode of a bad allocator is a silent corruption, not an
  error code.
- This matches the repo's measured discipline (AGENTS.md gotcha 13): placement is a performance fact,
  and a fixed region with a known lifetime is the cheapest correct answer when the workload is this
  well-characterized.

**Exhaustion is a named failure, never a panic**: `TtsError::EngineError("sentence exceeds
front-end pool")`. Because the splitter caps word count *before* feeding glottis, this should be
unreachable; the check is a backstop, not the primary mechanism.

### 2.3 What this deliberately does not do

It does not try to support arbitrarily long single sentences. That is not a limitation to engineer
around — it is a property of glottis's front end (whole-sentence plan materialization, §1.1) that no
external allocator can change. The honest answer is to bound the input and say so. "Robust for
potentially long-running sentences" is satisfied by **splitting them**, not by surviving them whole.
If a future engine streams its front end incrementally, the pool-sizing question reopens; until then,
bounding the sentence is the robust design.

---

## 3. IWRAM vs EWRAM: where the hot path lives

The project's rule (stated here because it shapes every placement decision below): **hot-path
variables go in IWRAM where possible — EWRAM has a bigger pool but is slower, and we only use it when
we can get away with it without performance impact.** IWRAM is fast code/data *and the stack, one
budget* (ALBUM-PLAYER.md R6: the scarce RAM; the product image leaves ~6.4 KB of stack). EWRAM is the
slack.

Applied to this design:

| what | where | why |
|---|---|---|
| **The front-end pool** | **EWRAM** | It is *not* hot-path in the per-sample sense: it is touched during `Utterance::build_in` (a per-sentence burst) and released before synthesis. The per-sample DSP loop reads glottis's filter state, not the pool. Putting a ~64–128 KB pool in IWRAM would consume the entire 32 KiB budget several times over and starve the stack — the one place EWRAM's slowness is unambiguously worth paying. |
| **glottis's per-sample DSP state** (the `engine`/VTM filter state, the `cbuf` cursor) | **IWRAM where it fits, measured** | This *is* the hot path: the per-sample resonator loop and the per-frame coefficient update touch it every sample / every 32 samples. The repo's precedent is exact here — `flac-lite` pins its hot lookup tables to `.iwram` behind `iwram-pin` for a measured zero-wait read, and the album player's OBJ-shadow A/B (ALBUM-PLAYER.md §"The shadow stays in EWRAM") measured **973/1,030 c in EWRAM vs 434/535 c in IWRAM** — IWRAM saves ~540 c per access pair, and the pair *did not* move it because the cost was 432 B of stack. The same weighing applies: pin what is genuinely per-sample and small; leave the rest in EWRAM and re-weigh with an A/B if a measurement says otherwise. |
| **The audio ring / FIFO** | **EWRAM** (as today) | It is DMA-targeted and already lives there in every image in this repo; moving it is not this step's subject. |
| **glottis's static tables** (`dictdat`, `KNOWN`) | **ROM/`.rodata`** (as upstream) | They are immutable lookup data read during word lookup, not per-sample. Cart space is abundant; IWRAM is not. No pinning needed unless a measurement says the lookup path is hot enough to matter — which §1.4's structure suggests it is not (lookup is per-word, not per-sample). |

**The rule in one line**: IWRAM for what the per-sample loop touches and nothing more; EWRAM for
everything whose access class is per-sentence or colder; and every placement that matters gets an A/B
before it is trusted, because this repo has measured both directions (the OBJ shadow stayed in EWRAM
*because* of the measurement, not despite it).

**Open question this design hands to step 3**: glottis's `engine`/VTM state size is not public
(private fields), so "what fits in IWRAM" cannot be answered from the source alone. Step 3 measures
it on target (the `size -A` of a build with real synthesis linked, plus the per-sample access pattern)
and pins what earns it. This document does not guess.

---

## 4. The cap is a tuning opportunity, not a constant to guess

The word-count cap (§2.1) balances two pressures that pull in opposite directions:

- **Memory pressure** wants it small: peak heap is ~1 KB/word (§1.1), so the cap sets the pool size
  almost linearly. A 60-word cap needs ~65 KB; a 100-word cap needs ~103 KB against ~130 KB of EWRAM
  headroom — feasible, but with little margin for the ring and UI state.
- **Fidelity wants it large**: splitting a sentence mid-thought changes prosody at the boundary. The
  effect is mild (glottis re-plans each sentence independently, and §1.3 shows no cross-sentence
  state), but it is real, and for an audiobook the listener hears it. A text with legitimately long
  sentences — legal prose, classical literature, any book that uses semicolons as a style — is where
  a small cap costs the most.

**How to tune it, rather than guess it**:

1. Start at **60 words** (~65 KB peak, wide headroom) as the declared default.
2. Measure the fidelity cost directly: synthesize the same passage split at the cap vs. split only at
   punctuation, and listen / compare. If the boundary prosody is inaudible on a representative sample
   of ebook prose, the cap can rise toward the memory limit; if it is audible, it falls.
3. Re-measure when the corpus changes or glottis is re-vendored — the ~1 KB/word slope is a property
   of *this* engine version, and step 6's RTF measurement is the place where a cap change would show
   up as a cost too (more sentences = more plan builds).

The cap, its measured peak, and the fidelity verdict belong in the README next to the corpus
description, the same way `tps = 761` is a declared constant: a measurement discipline, not a magic
number.

---

## 5. Reproducing the measurements

The harness is a small host crate with a counting `GlobalAlloc` and a minimal block-on executor
(glottis's futures resolve synchronously in practice — the same assumption step 3's bridge will make,
recorded here so it is tested once rather than assumed twice). It depends on the vendored glottis by
path and runs `Speaker::speak()` over texts of increasing length, reporting peak live heap. The
figures in §1 are from this harness on this host (aarch64, nightly-2026-09-04); re-run it before
changing the cap or re-vendoring glottis, because both move the numbers.

(If the harness is wanted in-tree as a step-2 artifact, it lands beside `tests/` with the gate; this
document records the method and the figures, not the binary.)

---

## 6. What transfers from host to target, and what does not

**Transfers**: the *shape* — peak is linear in sentence length (~1 KB/word), the cost is per-sentence
not per-book, the Speaker retains nothing across calls, and splitting bounds it. These are properties
of glottis's front-end algorithms, which are platform-independent Rust.

**Does not transfer**: the exact byte figures. The host uses the system allocator; the target will use
the fixed pool, whose fragmentation and rounding behavior differs. The `cbuf` doubling and `Vec` growth
behave the same, but pool sizing must be re-measured on target once step 3 links real synthesis — the
`size -A` of a build with glottis live, plus a peak-usage figure from the pool's own high-water mark.
The host figures are **starting points for the pool size, not final ones**; the design's correctness
does not depend on them, only its sizing does.

---

## 7. Decision summary

| question | answer |
|---|---|
| General allocator? | No — fixed bump pool over reserved EWRAM, sized to the cap |
| Who splits sentences? | The harness: punctuation **and** a hard word-count cap |
| Can a sentence exceed the pool? | Not if the cap holds; exhaustion is a named `TtsError`, never a panic |
| Where does the pool live? | EWRAM — it is per-sentence, not per-sample (§3) |
| Where does hot DSP state live? | IWRAM where it fits and an A/B says so; measured in step 3, not guessed here |
| What is the cap? | 60 words as the declared default; tuned by measurement (§4), recorded in the README |
| What reopens this? | Re-vendoring glottis, a corpus change, or an engine that streams its front end |
