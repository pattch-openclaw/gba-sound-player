//! The R0.4 FIFO fold witness (TTS_PLAN.md → "R0.4 — Make the baseline
//! unloseable"), host side.
//!
//! The sync ROM folds the FIFO bytes it *accepts and pushes* to the ring and
//! refuses `PASS` unless that fold equals the `TTS_EXPECT_FIFO_FOLD` value the
//! Makefile injects — the value this module computes. Equality is the baseline
//! witness: the ROM's push path and the pinned product conversion must together
//! produce exactly the canonical byte stream for the fixture.
//!
//! **The fold definition** (one sentence, kept identical to what the sync ROM
//! folds at its push site): for each `split_whitespace` word of the fixture,
//! synthesize the WHOLE word with `sam_lite::speak()` at the
//! [`current_voice_config`](crate::voice_config::current_voice_config)
//! parameters, convert each i16 sample with the pinned
//! [`gba_playback::playback::fifo_byte`] (`>> 8`, signed FIFO, silence `0x00`),
//! pad each word with zero bytes up to a whole number of
//! [`chunk_samples`](crate::chunk_samples) DMA periods, and absorb every byte —
//! word after word, in order, left channel — into one streaming
//! [`Fnv1a64`](gba_playback::checksum::Fnv1a64).
//!
//! **The over-ring refusal is part of the definition** (2026-12-31, after a
//! listener watched a corpus ROM hang): a word whose padded stream exceeds
//! [`RING_SAMPLES`](crate::RING_SAMPLES) is not offered at all — the sync ROM
//! refuses it by name and the witness skips it, both through the same
//! [`word_offered`](crate::word_offered), so the fold remains exactly "the
//! bytes the ring could accept" on both sides. Playing such words is the
//! streaming seam's job (C2.5/F), not this loop's.
//!
//! Deliberately *not* shared with the ROM: this function goes fixture → bytes
//! through the engine and the crate-pinned conversion; the ROM goes samples →
//! bytes through its own loop and folds what the ring accepted. If the ROM's
//! local expressions drift — a re-introduced `((s >> 8) + 128)`, a
//! `speak_limited` truncation, dropped padding, a lost batch — the ROM's fold
//! diverges from this witness and the run prints `FAIL`. A fold computed from
//! the same possibly-drifted ROM code would agree with itself and prove
//! nothing. The pin [`fifo_byte`] is the one conversion the whole repo meets
//! (unit-pinned at silence → `0x00`, shared by the album player's shipped path
//! and by the `gba-playback` byte-exactness suite), so tying the ROM's push to
//! it is the point, not an implementation detail.
//!
//! Host-only by design: the ROM side folds raw push buffers inline (no
//! allocation), and this module exists to be run *outside* the artifact under
//! test. Enabling `fifo-witness` for an ARM build therefore fails to link the
//! witness bin rather than silently shipping it.

use gba_playback::checksum::Fnv1a64;
use gba_playback::playback::fifo_byte;
// The lib is `no_std` outside `cfg(test)`, and the witness bin links it that way
// (host target, no test cfg) — the macro import is the crate pattern here.
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

/// What a witness run produced: the fold, plus every word the offer rule
/// refused (`(word index, word)`, in fixture order). The sync ROM prints the
/// same refusals by name; `skipped.len()` is the `over-ring skipped=` count in
/// its log.
#[derive(Debug)]
pub struct Folded {
    pub fold: u64,
    pub skipped: Vec<(usize, String)>,
}

/// The canonical FIFO fold of `text` under the baked voice config — see the
/// module docs for the exact definition, including the over-ring refusal.
/// A text with no offered words folds to nothing and returns the FNV-1a offset
/// basis.
#[must_use]
pub fn fifo_fold(text: &str) -> u64 {
    fifo_fold_witnessed(text).fold
}

/// [`fifo_fold`] with the refusal ledger attached, for hosts (the witness bin,
/// the pin suite) that want to see *which* words the sync shape cannot play.
#[must_use]
pub fn fifo_fold_witnessed(text: &str) -> Folded {
    let config = crate::voice_config::current_voice_config();
    let chunk = crate::chunk_samples() as usize;
    let mut fold = Fnv1a64::new();
    let mut skipped = Vec::new();
    for (wi, word) in text.split_whitespace().enumerate() {
        let samples = sam_lite::speak(
            word,
            config.pitch,
            config.mouth,
            config.throat,
            config.speed,
        )
        .unwrap_or_else(|e| panic!("fifo_fold: speak({word:?}) failed: {e:?}"));
        let n = samples.len();
        let padded = n.div_ceil(chunk) * chunk;
        if !crate::word_offered(padded) {
            // The same rule the ROM applies at its offer site — the fold is
            // the bytes the ring could accept, and an over-ring word is never
            // offered, hence never folded, on either side.
            skipped.push((wi, String::from(word)));
            continue;
        }
        let mut bytes = vec![0u8; padded];
        for (i, &sample) in samples.iter().enumerate() {
            bytes[i] = fifo_byte(i32::from(sample));
        }
        fold.update(&bytes);
    }
    Folded {
        fold: fold.finish(),
        skipped,
    }
}

#[cfg(test)]
mod tests {
    use super::fifo_fold;
    use alloc::vec::Vec;
    use gba_playback::checksum::{FNV_OFFSET, Fnv1a64};
    use gba_playback::playback::fifo_byte;

    #[test]
    fn empty_text_folds_the_offset_basis() {
        // No word, no byte: the fold is the offset basis, by definition.
        assert_eq!(fifo_fold(""), FNV_OFFSET);
        assert_eq!(fifo_fold("   "), FNV_OFFSET);
    }

    #[test]
    fn padding_is_part_of_the_fold() {
        // "Hello" is 9,242 samples at the baked voice — not a whole number of
        // 512-sample periods — so the witness that silently ignores the padding
        // must be a *different* value than one that folds it. This pins the
        // padding rule into the witness definition (R0.4's explicit ask).
        let samples = sam_lite::speak("Hello", 100, 127, 127, 64).expect("synthesizable");
        let mut unpadded = Fnv1a64::new();
        let mut padded = Fnv1a64::new();
        let bytes: Vec<u8> = samples.iter().map(|&s| fifo_byte(i32::from(s))).collect();
        unpadded.update(&bytes);
        let chunk = crate::chunk_samples() as usize;
        let pad = samples.len().div_ceil(chunk) * chunk;
        let mut stream = bytes;
        stream.resize(pad, 0);
        padded.update(&stream);
        assert_ne!(
            unpadded.finish(),
            padded.finish(),
            "padding changes the fold"
        );
        assert_eq!(
            fifo_fold("Hello"),
            padded.finish(),
            "the witness folds samples + silence padding per whole period"
        );
    }

    #[test]
    fn multi_word_text_folds_word_after_word() {
        // The fixture-level fold is exactly the per-word folds absorbed in
        // order — the same stream the sync loop pushes, one play session per
        // word. Pinned by composition, not by a fresh constant.
        let whole = fifo_fold("Call me Ishmael.");
        let mut by_word = Fnv1a64::new();
        for word in ["Call", "me", "Ishmael."] {
            let fold_word = fifo_fold(word);
            // Re-derive: absorb this word's canonical bytes into the running
            // state — identical to what fifo_fold does per word internally.
            let config = crate::voice_config::current_voice_config();
            let chunk = crate::chunk_samples() as usize;
            let samples = sam_lite::speak(
                word,
                config.pitch,
                config.mouth,
                config.throat,
                config.speed,
            )
            .expect("synthesizable");
            let n = samples.len();
            let mut bytes = vec![0u8; n.div_ceil(chunk) * chunk];
            for (i, &s) in samples.iter().enumerate() {
                bytes[i] = fifo_byte(i32::from(s));
            }
            by_word.update(&bytes);
            assert_ne!(fold_word, FNV_OFFSET, "a spoken word is not an empty fold");
        }
        assert_eq!(whole, by_word.finish());
    }
}
