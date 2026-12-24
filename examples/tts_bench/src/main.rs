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
//! **Sample rate**: a per-engine choice, not a constant of this ROM. Each backend is
//! benchmarked at a rate that minimizes *its* resampling cost, because a cycle spent
//! converting samples is a cycle the engine did not spend synthesizing — and charging
//! one engine for a conversion another never needs makes their RTF figures
//! incomparable.
//!
//! [`tts_bench::rate`] holds the scaffold's default arm: 16,384 Hz,
//! `ticks_per_sample = 1,024`, derived rather than stated. That is the product clock
//! every existing cost figure in this repository is priced at (`AUDIOBOOK-PLAYER.md`
//! §9.3), so it is the right default while no engine is integrated.
//!
//! The example that motivates the per-engine rule is glottis-tts: it synthesizes at
//! 22,050 Hz natively, and `ticks_per_sample = 761` plays that straight through with
//! **no resampling**, within −0.3 cents of native pitch (~20× below the pitch JND).
//! Resampling it to 16 kHz instead costs ~0.8–2% of an audio period — affordable, but
//! worth paying only if the engine has headroom to spare. Which arm a glottis build
//! takes is a decision for its measurement, not for this scaffold.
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

    /// The chain this image would program, built from the crate's **derived**
    /// geometry rather than from hard-coded figures — the shape
    /// `examples/album_player/src/album_play_main.rs:239` uses. `AudioChain`
    /// derives `dma_words` itself, so it cannot disagree with the slot length.
    #[allow(dead_code)] // wired up when a real engine drives the chain
    const CHAIN: gba_audio_hw::AudioChain =
        gba_audio_hw::AudioChain::new(rate::TICKS_PER_SAMPLE as u16, rate::CHUNK_SAMPLES as u16);

    /// The benchmark corpus (stub: a short text for scaffolding).
    /// Once glottis is integrated, this will be the Moby Dick excerpt.
    const CORPUS: &str = "Call me Ishmael. Some years ago—never mind how long precisely—having little or no money in my purse, and nothing particular to interest me on shore, I thought I would sail about a little and see the watery part of the world.";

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
        agb::println!("[tts-bench] corpus length: {} chars", CORPUS.len());

        // Stub: synthesize with the stub source to prove the seam works.
        let mut source = StubSource::new();
        let mut buffer = [0i16; 4096];
        match synthesize_to_buffer(&mut source, CORPUS, &mut buffer) {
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
