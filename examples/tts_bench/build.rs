//! Build-script hooks for the TTS bench crate.
//!
//! Three fixtures travel into the ROM through `option_env!`, and `cargo` does
//! not rebuild a crate when an env var it read via `option_env!` changes unless
//! a build script asks it to. All of these are load-bearing:
//!
//! * `TTS_SAM_TEXT` — the fixture text (pre-existing latent staleness: changing
//!   it silently rebuilt nothing until something else dirtied the crate);
//! * `TTS_EXPECT_FIFO_FOLD` — the R0.4 host-computed FIFO fold the sync ROM
//!   compares its pushed bytes against. A stale binary against a new expected
//!   fold would be exactly the "green gate, wrong audio" failure R0 exists to
//!   end, so this is not optional;
//! * `TTS_EXPECT_STREAM_FOLD` — the F4 host-computed **streaming** fold the
//!   streaming ROM compares the bytes its ring accepted against (the same
//!   staleness rule, the concurrent canon; `TTS_PLAN.md` → F4).

fn main() {
    println!("cargo:rerun-if-env-changed=TTS_SAM_TEXT");
    println!("cargo:rerun-if-env-changed=TTS_EXPECT_FIFO_FOLD");
    println!("cargo:rerun-if-env-changed=TTS_EXPECT_STREAM_FOLD");
}
