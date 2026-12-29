//! Sentence splitting for the glottis arm.
//!
//! [`DESIGNS.md`](../DESIGNS.md) §4: the harness owns
//! sentence segmentation, because glottis's front end materializes a whole sentence's plan before
//! emitting a single sample — peak live heap is ~1 KB per *word of sentence*, unbounded in the
//! engine itself. Splitting bounds that cost: the same 400 words cost 410 KB as one sentence,
//! 79 KB as 8×50-word sentences.
//!
//! The splitter breaks on **sentence-final punctuation** (`.`, `?`, `!`) *and* on a **hard
//! word-count cap**. Punctuation alone is not enough: real ebooks contain run-on sentences,
//! semicolon chains and list-like prose that blow past any punctuation-only rule, and this project
//! must generalize across any ebook (§2.1). The cap is the mechanism that makes the bound hold for
//! *any* text; it is a declared constant with a tuning story (§4), not a magic number.

/// The hard word-count cap per sentence: 60 words, ~65 KB of front-end peak at the measured
/// ~1 KB/word slope (DESIGN §1.1, §4). Tuned by measuring boundary-prosody fidelity against memory
/// pressure, and re-measured when the corpus or the engine changes — recorded in the README next to
/// the corpus the way `tps = 761` is recorded, not left as a magic number.
pub const MAX_WORDS_PER_SENTENCE: usize = 60;

/// The word-count cap per *synthesis chunk*: the maximum number of words fed to glottis in one
/// `speak()` call. Derived from the output buffer's memory budget, not from prosody:
///
/// - Measured: ~7,400–15,000 samples/word at 22,050 Hz (varies widely by content)
/// - Each sample is 2 bytes (i16), so each word costs ~15–30 KB of output buffer
/// - Available EWRAM after front-end pool (96 KiB) + engine state + stack: ~130 KiB
/// - At the high end (30 KB/word): 130 / 30 ≈ 4.3 words → **4 words** is the safe threshold
/// - Verified on mGBA 2026-12-27: the full [1,5,10,20]×3 sweep completes without panic at this
///   threshold; at 5 words the third 10-word trial still panics (fragmentation across chunks).
///
/// This is a *measurement-harness* constraint, not a product constraint. The product will use
/// Track 1's flowing producer/consumer (#319), which drains incrementally and has no such limit.
/// For the sweep and bench, sub-splitting at this threshold keeps peak memory bounded regardless
/// of input sentence length. The tradeoff is that each chunk is synthesized as an independent
/// utterance (no cross-chunk prosody context), which is acceptable for cycles-per-sample measurement
/// but would not be for final audio quality.
pub const MAX_WORDS_PER_CHUNK: usize = 4;

extern crate alloc;

use alloc::vec::Vec;

/// Split `text` into sentences no longer than [`MAX_WORDS_PER_SENTENCE`] words.
///
/// Boundaries are sentence-final punctuation (`.`, `?`, `!`) followed by whitespace or end of text,
/// and — when a run of words exceeds the cap with no punctuation between — a hard break at the cap.
/// A break inside a word never happens: the hard break lands on the next whitespace after the cap's
/// last word, so a 200-word "sentence" becomes four ≤60-word pieces at word boundaries, not at
/// arbitrary byte offsets.
///
/// Whitespace runs are collapsed at each boundary (the pieces are what get fed to `speak()`, and
/// glottis's front end trims leading/trailing spaces itself — `read_english` writes a space either
/// side of the text). Empty pieces are never returned.
#[must_use]
pub fn split_sentences(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    let n = bytes.len();

    // Scan word by word, tracking where the current piece starts and how many words it holds.
    let mut start = 0; // byte offset of the current piece's first non-space byte
    let mut words = 0; // words seen in the current piece
    let mut i = 0;
    while i < n {
        let b = bytes[i];
        let is_space = b == b' ' || b == b'\n' || b == b'\t' || b == b'\r';
        if is_space {
            i += 1;
            continue;
        }
        // A word runs from i to the next space (or end).
        let mut j = i;
        while j < n {
            let c = bytes[j];
            if c == b' ' || c == b'\n' || c == b'\t' || c == b'\r' {
                break;
            }
            j += 1;
        }
        words += 1;

        // Does this word end a sentence? (punctuation-final, then space or end)
        let last = bytes[j - 1];
        let ends_sentence =
            (last == b'.' || last == b'?' || last == b'!') && (j == n || is_space_byte(bytes, j));

        if ends_sentence {
            push_piece(text, start, j, &mut out);
            start = j;
            words = 0;
        } else if words >= MAX_WORDS_PER_SENTENCE {
            // Hard break at the cap: end the piece after this word, but never mid-word —
            // `j` is already the word's end, so the piece ends here and the next starts at j.
            push_piece(text, start, j, &mut out);
            start = j;
            words = 0;
        }
        i = j;
    }
    // Anything left (no final punctuation) is one last piece.
    if start < n {
        push_piece(text, start, n, &mut out);
    }
    out
}

fn is_space_byte(bytes: &[u8], i: usize) -> bool {
    matches!(bytes[i], b' ' | b'\n' | b'\t' | b'\r')
}

/// Append `text[start..end]` trimmed of surrounding whitespace, skipping empties.
fn push_piece<'a>(text: &'a str, start: usize, end: usize, out: &mut Vec<&'a str>) {
    let slice = &text[start..end];
    let trimmed = slice.trim();
    if !trimmed.is_empty() {
        out.push(trimmed);
    }
}

/// Further split any piece exceeding [`MAX_WORDS_PER_CHUNK`] words at word boundaries.
///
/// Applied after [`split_sentences`] to bound the output buffer's peak memory: glottis synthesizes
/// each piece atomically (the whole text is consumed before `speak()` returns), so a piece that
/// produces more samples than fit in EWRAM causes a heap panic regardless of how the front end is
/// sized. This pass ensures no single synthesis call exceeds the memory budget.
///
/// Pieces at or below the threshold pass through unchanged. Longer pieces are split at whitespace
/// boundaries (never mid-word), same discipline as [`split_sentences`]. Returns byte-offset slices
/// of the original text, so no allocation beyond the Vec itself.
#[must_use]
pub fn sub_split(text: &str) -> Vec<&str> {
    let bytes = text.as_bytes();
    let n = bytes.len();
    let mut out = Vec::new();

    // Scan word by word, tracking chunk boundaries.
    let mut chunk_start = 0; // byte offset where the current chunk's first non-space byte is
    let mut words_in_chunk = 0;
    let mut i = 0;
    while i < n {
        if is_space_byte(bytes, i) {
            i += 1;
            continue;
        }
        // Find the end of this word.
        let mut j = i;
        while j < n && !is_space_byte(bytes, j) {
            j += 1;
        }
        words_in_chunk += 1;

        if words_in_chunk >= MAX_WORDS_PER_CHUNK {
            // End the chunk after this word (at byte j, which is the word's end).
            push_piece(text, chunk_start, j, &mut out);
            chunk_start = j;
            words_in_chunk = 0;
        }
        i = j;
    }
    // Anything left over.
    if chunk_start < n {
        push_piece(text, chunk_start, n, &mut out);
    }
    out
}

/// Split text into synthesis-ready pieces: sentence boundaries AND memory-bounded chunks.
///
/// This is the function `feed()` should call. It applies [`split_sentences`] first (punctuation and
/// the 60-word cap), then [`sub_split`] on each piece (the 8-word memory bound). The result is a
/// sequence of pieces that are both prosodically reasonable (sentence-aligned where possible) and
/// guaranteed to fit in the output buffer.
#[must_use]
pub fn split_for_synthesis(text: &str) -> Vec<&str> {
    let sentences = split_sentences(text);
    let mut out = Vec::new();
    for s in &sentences {
        let chunks = sub_split(s);
        out.extend(chunks);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_on_punctuation() {
        let pieces =
            split_sentences("Call me Ishmael. Some years ago—never mind how long precisely.");
        assert_eq!(
            pieces,
            vec![
                "Call me Ishmael.",
                "Some years ago—never mind how long precisely."
            ]
        );
    }

    #[test]
    fn question_and_exclamation_are_boundaries() {
        let pieces = split_sentences("Where are we going? Stop! This is fine.");
        assert_eq!(
            pieces,
            vec!["Where are we going?", "Stop!", "This is fine."]
        );
    }

    #[test]
    fn short_text_is_one_piece() {
        assert_eq!(split_sentences("Hello."), vec!["Hello."]);
        assert_eq!(split_sentences(""), Vec::<&str>::new());
        assert_eq!(split_sentences("   "), Vec::<&str>::new());
    }

    #[test]
    fn hard_cap_breaks_a_run_on_sentence() {
        // 200 words, no punctuation at all: must come out as pieces of at most the cap.
        let text = "word ".repeat(200);
        let pieces = split_sentences(&text);
        assert!(!pieces.is_empty());
        for p in &pieces {
            assert!(
                p.split_whitespace().count() <= MAX_WORDS_PER_SENTENCE,
                "piece exceeds the cap: {} words",
                p.split_whitespace().count()
            );
        }
        // 200 words at a 60-word cap => 4 pieces (60+60+60+20).
        assert_eq!(pieces.len(), 4);
    }

    #[test]
    fn hard_cap_never_breaks_mid_word() {
        // A run of 200 one-letter words with no punctuation: the cap must break it at word
        // boundaries, never mid-word. (A single 500-character "word" is one word — the splitter
        // cannot break inside a word, and neither can any sentence splitter that preserves words;
        // the property to pin is that breaks land *between* words.)
        let text = format!("{}tail", "a ".repeat(200));
        let pieces = split_sentences(text.trim());
        assert!(!pieces.is_empty());
        // Every piece is whole words: no piece starts or ends mid-word. The last piece carries
        // the trailing "tail" word; every other piece is all single-char words.
        for (idx, p) in pieces.iter().enumerate() {
            assert!(!p.is_empty());
            let ws: Vec<&str> = p.split_whitespace().collect();
            assert!(ws.len() <= MAX_WORDS_PER_SENTENCE);
            if idx + 1 < pieces.len() {
                assert!(
                    ws.iter().all(|w| *w == "a"),
                    "piece {} malformed: {:?}",
                    idx,
                    p
                );
            }
        }
        // 201 words at a 60-word cap => 4 pieces (60+60+60+21).
        assert_eq!(pieces.len(), 4);
    }

    #[test]
    fn punctuation_inside_a_number_does_not_split() {
        // "3.14" and "U.S." style internals: a period not followed by space/end is not a boundary.
        let pieces = split_sentences("Pi is about 3.14 exactly. That is all.");
        assert_eq!(pieces, vec!["Pi is about 3.14 exactly.", "That is all."]);
    }

    #[test]
    fn every_piece_is_within_the_cap_for_mixed_prose() {
        // Mixed: punctuation boundaries and cap boundaries interleaved.
        let mut text = String::new();
        for s in 0..30 {
            text.push_str(&format!("Sentence number {} has some words in it. ", s));
            if s % 5 == 4 {
                // every fifth "sentence" is a run-on that exceeds the cap
                text.push_str(
                    &"and then it just keeps going and going without stopping ".repeat(20),
                );
            }
        }
        let pieces = split_sentences(&text);
        assert!(!pieces.is_empty());
        for p in &pieces {
            assert!(
                p.split_whitespace().count() <= MAX_WORDS_PER_SENTENCE,
                "piece exceeds the cap: {} words — {:?}",
                p.split_whitespace().count(),
                &p[..p.len().min(60)]
            );
        }
    }

    #[test]
    fn pieces_rejoin_to_the_original_words() {
        // Splitting must not lose or reorder words (whitespace normalization aside).
        let text = "The ship sailed north. It found no land but mist upon the water, where the whales used to play.";
        let pieces = split_sentences(text);
        let rejoined: Vec<&str> = pieces.iter().flat_map(|p| p.split_whitespace()).collect();
        let original: Vec<&str> = text.split_whitespace().collect();
        assert_eq!(rejoined, original);
    }

    #[test]
    fn sub_split_passes_short_text_through() {
        // At or below the threshold: one piece, unchanged.
        assert_eq!(sub_split("hello world"), vec!["hello world"]);
        let exactly_max = "a ".repeat(MAX_WORDS_PER_CHUNK);
        assert_eq!(sub_split(exactly_max.trim()), vec![exactly_max.trim()]); // exactly MAX_WORDS_PER_CHUNK words
    }

    #[test]
    fn sub_split_breaks_long_text_at_word_boundaries() {
        // 20 words, no punctuation: must come out as pieces of at most MAX_WORDS_PER_CHUNK.
        let text = "word ".repeat(20);
        let pieces = sub_split(text.trim());
        assert!(!pieces.is_empty());
        for p in &pieces {
            assert!(
                p.split_whitespace().count() <= MAX_WORDS_PER_CHUNK,
                "piece exceeds chunk cap: {} words",
                p.split_whitespace().count()
            );
        }
        // 20 words at MAX_WORDS_PER_CHUNK-word chunks.
        let expected = (20 + MAX_WORDS_PER_CHUNK - 1) / MAX_WORDS_PER_CHUNK;
        assert_eq!(pieces.len(), expected);
    }

    #[test]
    fn sub_split_never_breaks_mid_word() {
        let text = format!("{}tail", "a ".repeat(20));
        let pieces = sub_split(text.trim());
        for p in &pieces {
            assert!(!p.is_empty());
            // Every piece is whole words.
            for w in p.split_whitespace() {
                assert!(!w.is_empty());
            }
        }
    }

    #[test]
    fn sub_split_preserves_all_words() {
        let text = "the quick brown fox jumps over the lazy dog and then keeps going further";
        let pieces = sub_split(text);
        let rejoined: Vec<&str> = pieces.iter().flat_map(|p| p.split_whitespace()).collect();
        let original: Vec<&str> = text.split_whitespace().collect();
        assert_eq!(rejoined, original);
    }

    #[test]
    fn split_for_synthesis_applies_both_passes() {
        // A long run-on sentence (no punctuation, > 60 words) must be split by both
        // the sentence cap AND the chunk cap.
        let text = "word ".repeat(100);
        let pieces = split_for_synthesis(text.trim());
        assert!(!pieces.is_empty());
        for p in &pieces {
            assert!(
                p.split_whitespace().count() <= MAX_WORDS_PER_CHUNK,
                "piece exceeds chunk cap: {} words",
                p.split_whitespace().count()
            );
        }
        // All words preserved.
        let rejoined: Vec<&str> = pieces.iter().flat_map(|p| p.split_whitespace()).collect();
        assert_eq!(rejoined.len(), 100);
    }

    #[test]
    fn split_for_synthesis_short_sentence_is_one_piece() {
        let pieces = split_for_synthesis("Hello.");
        assert_eq!(pieces, vec!["Hello."]);
    }
}
