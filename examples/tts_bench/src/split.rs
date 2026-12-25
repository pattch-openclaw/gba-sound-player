//! Sentence splitting for the glottis arm (ladder step 2).
//!
//! [`DESIGN-304-FRONTEND-MEMORY.md`](../DESIGN-304-FRONTEND-MEMORY.md) §2.1: the harness owns
//! sentence segmentation, because glottis's front end materializes a whole sentence's plan before
//! emitting a single sample — peak live heap is ~1 KB per *word of sentence*, unbounded in the
//! engine itself (§1.1). Splitting bounds that cost: the same 400 words cost 410 KB as one sentence,
//! 79 KB as 8×50-word sentences (§1.2).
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
}
