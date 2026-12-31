//! Host FIFO fold witness entry (R0.4, `TTS_PLAN.md`).
//!
//! Prints the canonical FIFO fold of a fixture as `0x%016x` on stdout, for the
//! `make tts-bench-rom` wiring to inject into the ROM build as
//! `TTS_EXPECT_FIFO_FOLD`. The fold definition lives in
//! [`tts_bench::fifo_witness`] — this binary is deliberately a one-call shim so
//! there is exactly one implementation of the witness.
//!
//! Usage (the Makefile runs exactly this, from the neutral gate cwd so the
//! root's GBA `build-std` config cannot leak into a host build):
//!
//! ```text
//! cargo run --release --manifest-path examples/tts_bench/Cargo.toml \
//!     --target <host triple> --features fifo-witness \
//!     --bin tts-fifo-witness -- ['Hello, world'] | --corpus
//! ```
//!
//! `--corpus` selects the baked Moby Dick fixture (`tts_bench::corpus::TEXT`,
//! the text the `tts-corpus-text` ROM builds play); anything else is taken as
//! the fixture text verbatim, matching the ROM's `TTS_SAM_TEXT` semantics.

use tts_bench::corpus;
use tts_bench::fifo_witness::fifo_fold_witnessed;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let text = match args.first().map(String::as_str) {
        Some("--corpus") => corpus::TEXT.to_string(),
        Some(other) => other.to_string(),
        None => "Hello".to_string(),
    };
    let folded = fifo_fold_witnessed(&text);
    // stdout is machine-read by the Makefile: exactly one line, the hex fold.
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
