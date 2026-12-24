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
//! 1. Boot and initialize the audio chain at ticks_per_sample = 761 (22,046 Hz)
//! 2. Synthesize a fixed corpus through the TTS seam
//! 3. Time the synthesis inside IRQ-off windows using timer2/timer3 cascade counter
//! 4. Compute RTF = cycles / (samples × 761), target ≤ 1.0
//! 5. Print verdict and loop forever (mgba-test-runner kills on timeout)
//!
//! **Sample rate**: the GBA audio chain runs at ticks_per_sample = 761, giving
//! 22,046.28 Hz playback — within 0.017% of glottis's native 22,050 Hz. No
//! resampling, no pitch correction, no tempo adjustment needed.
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
    use tts_bench::probe::{StubSource, TtsSource, synthesize_to_buffer};
    use tts_bench::stats::{SynthCost, cycles_between};

    /// The GBA machine clock: 16.78 MHz (16,777,216 Hz = 2^24).
    const GBA_CLOCK_HZ: u32 = 16_777_216;

    /// TTS playback sample rate: ticks_per_sample = 761 → 22,046.28 Hz.
    /// This is within 0.017% of glottis's native 22,050 Hz.
    const TTS_TICKS_PER_SAMPLE: u16 = 761;

    /// Samples per DMA period (chunk). Chosen for a ~35 ms period:
    /// 768 × 761 = 584,448 cycles ≈ 34.8 ms.
    const TTS_CHUNK_SAMPLES: u16 = 768;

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
        agb::println!(
            "[tts-bench] entry started — TTS feasibility measurement ROM (scaffold)"
        );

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
        agb::println!("[tts-bench] sample rate plan: ticks_per_sample={} ({}.{:02} Hz)",
            TTS_TICKS_PER_SAMPLE,
            GBA_CLOCK_HZ / u32::from(TTS_TICKS_PER_SAMPLE),
            (GBA_CLOCK_HZ % u32::from(TTS_TICKS_PER_SAMPLE)) * 100 / u32::from(TTS_TICKS_PER_SAMPLE)
        );
        agb::println!("[tts-bench] chunk samples: {} (period ≈ {}.{:01} ms)",
            TTS_CHUNK_SAMPLES,
            u32::from(TTS_CHUNK_SAMPLES) * u32::from(TTS_TICKS_PER_SAMPLE) / GBA_CLOCK_HZ,
            (u32::from(TTS_CHUNK_SAMPLES) * u32::from(TTS_TICKS_PER_SAMPLE) * 10 % GBA_CLOCK_HZ) / (GBA_CLOCK_HZ / 10)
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

        agb::eprintln!(
            "[tts-bench] scaffold verdict {} — screen {} (no real synthesis yet)",
            if pass { "PASSED" } else { "FAILED" },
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