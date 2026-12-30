//! Build-script hooks for the TTS bench crate.
//!
//! Two fixtures travel into the ROM through `option_env!`, and `cargo` does not
//! rebuild a crate when an env var it read via `option_env!` changes unless a
//! build script asks it to. Both of these are load-bearing:
//!
//! * `TTS_SAM_TEXT` — the fixture text (pre-existing latent staleness: changing
//!   it silently rebuilt nothing until something else dirtied the crate);
//! * `TTS_EXPECT_FIFO_FOLD` — the R0.4 host-computed FIFO fold the sync ROM
//!   compares its pushed bytes against. A stale binary against a new expected
//!   fold would be exactly the "green gate, wrong audio" failure R0 exists to
//!   end, so this is not optional.

fn main() {
    println!("cargo:rerun-if-env-changed=TTS_SAM_TEXT");
    println!("cargo:rerun-if-env-changed=TTS_EXPECT_FIFO_FOLD");
}
