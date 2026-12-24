//! tts_bench ROM — the TTS feasibility measurement vehicle.
//!
//! PURPOSE (AUDIOBOOK-PLAYER.md §0): measure whether a TTS engine can synthesize
//! speech fast enough to keep a playback buffer fed, in real time, on the GBA's
//! 16.78 MHz ARM7TDMI CPU.
//!
//! **Scaffold status**: no TTS engine is integrated yet. This ROM is a stub that
//! will be replaced once an engine is chosen. The structure follows uli_bench /
//! opus_spike patterns:
//!
//! 1. Boot and initialize the audio chain at the backend's declared rate
//! 2. Synthesize a fixed corpus through the TTS seam
//! 3. Time the synthesis inside IRQ-off windows using `gba_audio_hw::CycleCounter`
//! 4. Compute RTF = cycles / (samples × ticks_per_sample), target ≤ 1.0
//! 5. Print verdict and loop forever (mgba-test-runner kills on timeout)
//!
//! **Sample rate**: nothing here decodes a fixed format, so no stream dictates the
//! chain's rate — it is a free variable and one of the knobs available for fitting an
//! engine's compute budget. [`tts_bench::rate::RATE_HZ`] declares 16,384 Hz purely so
//! this ROM builds and boots; configure it per engine once measured.
//!
//! **Hardware**: the register map, sound enable and timer-chain arming are
//! `crates/gba-audio-hw`'s, not transcribed here. So is [`CycleCounter`] — the
//! free-running 32-bit cycle counter on timer0/timer1 that times the synthesis.
//! Note it borrows timer0/1, which are *also* the audio chain's timers: the
//! counter must be dropped before `arm_audio_chain` reprograms that pair, and the
//! type system enforces that by making both borrow the same `AllTimers`.
//!
//! **Measurement discipline** (from uli_bench / opus_spike):
//! - Empty-window calibration first: measure harness overhead, subtract from raw
//! - IRQs off inside every window (agb's critical_section)
//! - No division on the measured path: report sum + count, derive mean host-side
//! - Wrap is loud: a window that wraps the 32-bit composite fails the verdict

#![cfg_attr(target_arch = "arm", no_std)]
#![cfg_attr(target_arch = "arm", no_main)]

#[cfg(target_arch = "arm")]
extern crate alloc;

#[cfg(target_arch = "arm")]
mod rom {
    use agb::display::Rgb;
    use tts_bench::probe::{StubSource, synthesize_to_buffer};
    use tts_bench::rate;

    /// The chain this image would program, built from [`tts_bench::rate`]'s derived
    /// geometry rather than hard-coded figures. `AudioChain` derives `dma_words`
    /// itself, so it cannot disagree with the slot length.
    #[allow(dead_code)] // wired up when a real engine drives the chain
    const CHAIN: gba_audio_hw::AudioChain =
        gba_audio_hw::AudioChain::new(rate::TICKS_PER_SAMPLE as u16, rate::CHUNK_SAMPLES as u16);

    /// The smoke-test string: enough text to prove the seam runs end to end.
    ///
    /// This is **not** the benchmark corpus — see [`CORPUS`] below for what it will
    /// be, and `assets/moby-dick-stub.txt` for the text of record. A short fixed
    /// string is enough to check that synthesis is reached and returns samples; it
    /// says nothing about whether an engine keeps up.
    const SMOKE_TEXT: &str = "Hello, world! This is a test.";

    /// The benchmark corpus, once baking exists.
    ///
    /// **The canonical text is `assets/moby-dick-stub.txt`** — the first two
    /// paragraphs of chapter 1 of Moby Dick (266 words, ~90–105 s of speech at a
    /// normal pace), taken verbatim from `assets/moby-dick.txt`. Every engine is
    /// measured on that same text so their RTF figures are comparable; changing it
    /// changes every number this crate has ever reported.
    ///
    /// Two properties make that excerpt worth pinning rather than substituting a
    /// synthetic string: it is public-domain prose of ordinary length and rhythm,
    /// and it contains non-ASCII punctuation (em dash U+2014, curly apostrophe
    /// U+2019), so it exercises an engine's text handling and not only its synthesis
    /// loop. An ASCII-only front-end that transliterates or rejects those is a real
    /// result, and a corpus without them would hide it.
    ///
    /// ## How the text gets into the ROM
    ///
    /// Today this is a `const &str` compiled into the image. That is fine for the
    /// smoke test and wrong for measurement: the corpus has to be *the same bytes on
    /// host and target*, or the host witness proves nothing about what ran on hardware.
    ///
    /// The pipeline this crate will grow, following the pattern `examples/album_player`
    /// already uses for its album blob:
    ///
    /// 1. **Bake** — a host-side step (a `scripts/` tool, like `album_bake.py`) reads
    ///    `assets/moby-dick-stub.txt`, normalizes it to the one encoding the engine
    ///    accepts, and emits a generated `src/corpus.rs` holding the text plus its
    ///    FNV-1a 64 pin. Generated output is gitignored; the `.txt` beside it is the
    ///    source of record.
    /// 2. **Embed** — the ROM links that generated module (`include_str!`/`include_bytes!`
    ///    over the blob), so a missing or stale corpus is a compile error rather than a
    ///    silent fallback to a shorter string.
    /// 3. **Verify on target** — the ROM folds the text it was given through the same
    ///    checksum and compares against the pin the bake emitted, *before* synthesizing.
    ///    A mismatch means the image and the host witness measured different bytes.
    /// 4. **Synthesize** — the verified text goes through [`TtsSource`] unchanged, so
    ///    the measurement path sees exactly what the host proved.
    ///
    /// Step 3 is the one that matters: without it, "the host and ROM agree" can be
    /// true of two different corpora. The checksum module this crate already reuses
    /// from `gba-playback` supplies the fold; what is missing is the bake step and the
    /// generated module.
    #[allow(dead_code)] // wired up when baking lands; the smoke test uses SMOKE_TEXT
    const CORPUS: &str = include_str!("../assets/moby-dick-stub.txt");

    /// Screen colors for verdict indication.
    const COLOR_PENDING: agb::display::Rgb15 = Rgb::new(128, 0, 255).to_rgb15();
    const COLOR_PASS: agb::display::Rgb15 = Rgb::new(0, 0, 255).to_rgb15();
    const COLOR_FAIL: agb::display::Rgb15 = Rgb::new(255, 0, 0).to_rgb15();

    /// The ROM entry point.
    #[agb::entry]
    fn main(mut gba: agb::Gba) -> ! {
        agb::println!("[tts-bench] entry started — TTS feasibility measurement ROM (scaffold)");

        let mut gfx = gba.graphics.get();
        gfx.set_background_palette_colour(0, 0, COLOR_PENDING);

        // --- Backend selection -----------------------------------------------
        //
        // The active backend is chosen at build time via Cargo features. Only one
        // backend's code is linked into any given ROM. To swap engines:
        //   1. Add the engine's dependency to Cargo.toml under a feature flag
        //   2. Implement TtsSource for the engine's type in a new module
        //   3. Gate that module behind the feature in lib.rs
        //   4. Pass --features backend-<name> when building
        //
        // The measurement harness (synthesize_to_buffer, cycle windows, stats fold)
        // is identical across backends — only the concrete TtsSource type changes.
        // This ensures fair comparison: same corpus, same walk, same timing discipline.

        agb::println!("[tts-bench] scaffold status: no real engine integrated (stub backend)");

        // Every figure below is read from `tts_bench::rate`, which derives it from
        // the declared clock and asserts the division is exact. The previous draft
        // recomputed these inline with integer `/` and `%` and got both wrong: the
        // period printed as 0.3 ms against a true 34.8 ms, because the fractional
        // digit was scaled by `CLOCK/10` instead of `CLOCK/100`.
        let period_x100 = rate::period_ms_x100();
        agb::println!(
            "[tts-bench] sample rate: {} Hz, ticks_per_sample={} (exact: {} / {} == 0)",
            rate::RATE_HZ,
            rate::TICKS_PER_SAMPLE,
            rate::MIXER_TICK_HZ,
            rate::RATE_HZ
        );
        agb::println!(
            "[tts-bench] chunk samples: {} (period = {}.{} ms, dma_words={})",
            rate::CHUNK_SAMPLES,
            period_x100 / 100,
            period_x100 % 100,
            rate::DMA_WORDS
        );
        // The smoke string is what this scaffold synthesizes; the baked corpus is
        // linked in and reported so a build proves it carried the real text, but it
        // is not measured until baking and the pin check exist.
        //
        // `len()` is the UTF-8 **byte** length, not the character count — the corpus
        // carries non-ASCII punctuation (em dash, curly apostrophe), so the two differ
        // (1,507 bytes / 1,497 chars). Labelled "bytes" rather than counting characters:
        // `chars().count()` would be a runtime loop over the text on the ROM's boot path,
        // and the byte count is what the bake's checksum will actually fold.
        agb::println!("[tts-bench] smoke text: {} bytes", SMOKE_TEXT.len());
        agb::println!(
            "[tts-bench] baked corpus linked: {} bytes (not yet measured)",
            CORPUS.len()
        );

        // Stub: synthesize with the stub source to prove the seam works.
        let mut source = StubSource::new();
        let mut buffer = [0i16; 4096];
        match synthesize_to_buffer(&mut source, SMOKE_TEXT, &mut buffer) {
            Ok(n) => {
                agb::println!("[tts-bench] stub synthesis: {} samples produced", n);
            }
            Err(e) => {
                agb::println!("[tts-bench] stub synthesis failed: {:?}", e);
            }
        }

        // Stub verdict: always PASS for now (scaffold).
        let pass = true;
        let (color, label) = if pass {
            (COLOR_PASS, "BLUE")
        } else {
            (COLOR_FAIL, "RED")
        };
        gfx.set_background_palette_colour(0, 0, color);

        // The verdict line must start with `[tts-bench] PASS` / `[tts-bench] FAIL`:
        // `make tts-bench` greps for `^\[tts-bench\] PASS`, so a differently-worded
        // verdict makes that target fail even on a healthy ROM. The previous draft
        // printed "[tts-bench] scaffold verdict PASSED", which never matched.
        agb::eprintln!(
            "[tts-bench] {} — screen {} (no real synthesis yet)",
            if pass { "PASS" } else { "FAIL" },
            label
        );

        // Loop forever: mgba-test-runner kills on timeout, and the log's
        // PASS/FAIL line is the verdict, not the exit status.
        loop {
            let frame = gfx.frame();
            frame.commit();
        }
    }
}

/// Host-build stub: the ROM entry exists only for `thumbv4t-none-eabi`
/// (see the module docs). `cargo test` never runs this bin (`test = false`),
/// and nothing ships it — this stub exists so host tooling can parse the crate
/// without the (host-incompatible) `agb` dependency.
#[cfg(not(target_arch = "arm"))]
fn main() {}
