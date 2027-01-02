//! Host FIFO fold witness entry (R0.4 + F4, `TTS_PLAN.md`).
//!
//! Prints the canonical FIFO fold of a fixture as `0x%016x` on stdout, for the
//! `make tts-bench-rom` wiring to inject into the ROM build — as
//! `TTS_EXPECT_FIFO_FOLD` for the sync arm (no `--stream`) and as
//! `TTS_EXPECT_STREAM_FOLD` for the streaming arm (`--stream`). The fold
//! definitions live in [`tts_bench::fifo_witness`] and
//! [`tts_bench::stream_witness`] — this binary is deliberately a one-call shim
//! so there is exactly one implementation of each witness.
//!
//! The two canons are **not interchangeable** (F4): the sync fold covers
//! per-word `speak()` streams zero-padded to whole DMA periods; the streaming
//! fold covers the continuous `pull_frame_fifo` stream — no word split, no
//! padding, no over-ring refusal (the streaming shape plays every word, the
//! 19 over-ring corpus words included; that is a large part of why it exists).
//!
//! Usage (the Makefile runs exactly this, from the neutral gate cwd so the
//! root's GBA `build-std` config cannot leak into a host build):
//!
//! ```text
//! cargo run --release --manifest-path examples/tts_bench/Cargo.toml \
//!     --target <host triple> --features fifo-witness \
//!     --bin tts-fifo-witness -- [--stream] ['Hello, world' | --corpus]
//! ```
//!
//! `--corpus` selects the baked Moby Dick fixture (`tts_bench::corpus::TEXT`,
//! the text the `tts-corpus-text` ROM builds play); anything else is taken as
//! the fixture text verbatim, matching the ROM's `TTS_SAM_TEXT` semantics.

use tts_bench::corpus;

fn main() {
    let mut stream = false;
    let mut corpus_fix = false;
    let mut text: Option<String> = None;
    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "--stream" => stream = true,
            "--corpus" => corpus_fix = true,
            other if text.is_none() => text = Some(other.to_string()),
            _ => {}
        }
    }
    let text = match (corpus_fix, text) {
        (true, _) => corpus::TEXT.to_string(),
        (false, Some(t)) => t,
        (false, None) => "Hello".to_string(),
    };
    if stream {
        let folded = tts_bench::stream_witness::stream_fold(&text);
        // stdout is machine-read by the Makefile: exactly one line, the hex
        // fold. The byte/pull counts go to the build log for the human.
        eprintln!(
            "tts-fifo-witness: streaming canon — {} bytes in {} pulls",
            folded.bytes, folded.pulls
        );
        println!("{:#018x}", folded.fold);
        return;
    }
    let folded = tts_bench::fifo_witness::fifo_fold_witnessed(&text);
    // Refusals (the over-ring rule, see `tts_bench::word_offered`) go to the
    // build log so a corpus build shows which words the sync shape skips.
    if !folded.skipped.is_empty() {
        eprintln!(
            "tts-fifo-witness: over-ring refused {} words: {:?}",
            folded.skipped.len(),
            folded.skipped
        );
    }
    println!("{:#018x}", folded.fold);
}
