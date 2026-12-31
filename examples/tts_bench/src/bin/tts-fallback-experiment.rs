//! F0 leg 0 — the slower-clock fallback experiment (TTS_PLAN.md, 2026-12-31).
//!
//! Builds the listener's artifact set: for each fixture, three WAVs —
//!
//! - `control-22046hz`  — `sam_lite::speak()` at the baked voice, written at
//!   the rate `SamClock` actually plays (today's sound, the A-side);
//! - `naive-16384hz`    — the *same bytes* under a 16,384 Hz header: exactly
//!   what moving the chain clock under the current engine would sound like
//!   (tempo and pitch/formants stretched by 1024/761 ≈ 1.346);
//! - `retuned-16384hz`  — a render whose frames and speed are retuned for the
//!   fallback clock ([`tts_bench::clock_fallback`]), i.e. what 16,384 Hz is
//!   allowed to sound like if the retune recipe holds.
//!
//! Mechanical witnesses print with the artifacts and **fail the run** when a
//! band is busted — they never gate the verdict that matters: the fallback is
//! accepted or rejected **by the listener**, whose ruling lands in
//! `TTS_PLAN.md`'s leg 0 row. The retuned-seconds band is 12 %, sized by the
//! named unvoiced-path mechanism in [`tts_bench::clock_fallback`] (it fails an
//! un-retuned render's +34.6 % by a mile). Decimation is deliberately absent
//! (TTS_PLAN.md leg 0: zero RTF gain, do not re-raise).
//!
//! Usage (the Makefile's `tts-fallback-preview` runs exactly this from the
//! neutral gate cwd):
//!
//! ```text
//! cargo run --release --manifest-path examples/tts_bench/Cargo.toml \
//!     --target <host triple> --no-default-features \
//!     --features clock-fallback-experiment --bin tts-fallback-experiment \
//!     -- [--out DIR] [fixture-text ...]
//! ```
//!
//! With no fixture texts the three planned fixtures are used: "Hello",
//! "Call me Ishmael." and one mid-length corpus word ("regulating") — small,
//! voice-config-exact, and already pin-covered end to end.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use tts_bench::clock_fallback::{
    FALLBACK_RATE_HZ, RATIO_DEN, RATIO_NUM, SAM_WAV_RATE_HZ, assert_clocks, render_retuned,
    retuned_speed, wav_bytes,
};
use tts_bench::voice_config::current_voice_config;

struct Fixture {
    text: String,
    slug: String,
}

fn slug(text: &str) -> String {
    let dotted: String = text
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    dotted
        .split('-')
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join("-")
        .chars()
        .take(24)
        .collect()
}

fn main() -> ExitCode {
    let mut out_dir = PathBuf::from("fallback-preview");
    let mut texts: Vec<String> = Vec::new();
    let mut argv = std::env::args().skip(1);
    while let Some(a) = argv.next() {
        if a == "--out" {
            match argv.next() {
                Some(dir) => out_dir = PathBuf::from(dir),
                None => {
                    eprintln!("tts-fallback-experiment: --out needs a directory");
                    return ExitCode::FAILURE;
                }
            }
        } else {
            texts.push(a);
        }
    }
    if texts.is_empty() {
        texts = ["Hello", "Call me Ishmael.", "regulating"]
            .iter()
            .map(|s| s.to_string())
            .collect();
    }

    // The mirrored clock constants must equal the declared chain clock, or
    // every ratio below prices the wrong world.
    assert!(assert_clocks(), "SAM_TICKS mirror drifted from SamClock");

    let voice = current_voice_config();
    println!(
        "tts-fallback-experiment: voice speed={} pitch={} mouth={} throat={} (development \
         fixture, not a tuned shipping voice — TTS_PLAN.md leg 0 provenance)",
        voice.speed, voice.pitch, voice.mouth, voice.throat
    );
    println!(
        "  budget: SamClock tps 761 = 22,046.28 Hz = 761 c/sample; fallback tps 1024 = \
         16,384 Hz = 1,024 c/sample; vs the ~800 c/sample figure: +224 c/sample of slack \
         (ratio {}/{})",
        RATIO_NUM, RATIO_DEN
    );
    println!(
        "  retune: formant steps x{RATIO_NUM}/{RATIO_DEN}, pulse period and speed \
         x{RATIO_DEN}/{RATIO_NUM} (speed {} -> {}); sampled consonants are NOT retuned \
         (renderer-internal step) and carry the naive character",
        voice.speed,
        retuned_speed(voice.speed)
    );

    if let Err(e) = fs::create_dir_all(&out_dir) {
        eprintln!(
            "tts-fallback-experiment: cannot create {}: {e}",
            out_dir.display()
        );
        return ExitCode::FAILURE;
    }

    let mut manifest = String::new();
    let mut failures: Vec<String> = Vec::new();

    for text in &texts {
        let fx = Fixture {
            text: text.clone(),
            slug: slug(text),
        };

        let control = match sam_lite::speak(
            &fx.text,
            voice.pitch,
            voice.mouth,
            voice.throat,
            voice.speed,
        ) {
            Ok(s) => s,
            Err(e) => {
                failures.push(format!("{}: control speak failed: {e:?}", fx.slug));
                continue;
            }
        };
        let retuned = match render_retuned(&fx.text) {
            Ok(s) => s,
            Err(e) => {
                failures.push(format!("{}: retuned render failed: {e:?}", fx.slug));
                continue;
            }
        };

        // Witness 1 — the naive artifact's stretch is exactly the clock ratio
        // (same bytes, two header rates). Trivially true by construction; it
        // exists so the artifact's *definition* is asserted, not implied.
        let secs_control = control.len() as f64 / SAM_WAV_RATE_HZ as f64;
        let secs_naive = control.len() as f64 / FALLBACK_RATE_HZ as f64;
        let expected_stretch = (22_046_275.0 / 1_000.0) / FALLBACK_RATE_HZ as f64;
        let stretch = secs_naive / secs_control;
        let stretch_ok = ((stretch - expected_stretch).abs() / expected_stretch) < 1e-3;

        // Witness 2 — the retune's promise: same seconds at the lower rate,
        // within the band sized by the unvoiced-path mechanism (module docs;
        // fails the run — an un-retuned render is +34.6 %).
        let expected_n = control.len() as f64 * RATIO_DEN as f64 / RATIO_NUM as f64;
        let signed_err = (retuned.len() as f64 - expected_n) / expected_n;
        let dur_ok = signed_err.abs() <= 0.12;

        let secs_retuned = retuned.len() as f64 / FALLBACK_RATE_HZ as f64;
        println!(
            "  {:<16} control n={:<7} {:.3}s @22046 | naive {:.3}s @16384 (x{:.4}) {} | \
             retuned n={:<7} {:.3}s err={:+.1}% {}",
            fx.slug,
            control.len(),
            secs_control,
            secs_naive,
            stretch,
            if stretch_ok { "PASS" } else { "FAIL" },
            retuned.len(),
            secs_retuned,
            signed_err * 100.0,
            if dur_ok { "PASS" } else { "FAIL" },
        );
        if !stretch_ok {
            failures.push(format!(
                "{}: naive stretch {stretch} != clock ratio",
                fx.slug
            ));
        }
        if !dur_ok {
            failures.push(format!(
                "{}: retuned seconds error {:+.1}% exceeds the 12% band",
                fx.slug,
                signed_err * 100.0
            ));
        }

        let artifacts = [
            (
                format!("{}.control-22046hz.wav", fx.slug),
                &control,
                SAM_WAV_RATE_HZ,
            ),
            (
                format!("{}.naive-16384hz.wav", fx.slug),
                &control,
                FALLBACK_RATE_HZ,
            ),
            (
                format!("{}.retuned-16384hz.wav", fx.slug),
                &retuned,
                FALLBACK_RATE_HZ,
            ),
        ];
        for (name, samples, rate) in artifacts {
            let bytes = wav_bytes(samples, rate);
            let path = out_dir.join(&name);
            if let Err(e) = write_and_verify(&path, &bytes) {
                failures.push(format!("{}: {e}", fx.slug));
            } else {
                manifest.push_str(&format!("{} {} Hz\n", name, rate));
            }
        }
    }

    if !failures.is_empty() {
        eprintln!("tts-fallback-experiment PREVIEW FAIL:");
        for f in &failures {
            eprintln!("  - {f}");
        }
        eprintln!("artifacts (possibly partial) under {}", out_dir.display());
        return ExitCode::FAILURE;
    }

    let _ = fs::write(out_dir.join("manifest.txt"), manifest);
    println!(
        "tts-fallback-experiment PREVIEW OK — artifacts under {}",
        out_dir.display()
    );
    println!(
        "  listen: control vs naive vs retuned per fixture; the verdict (accept/reject the \
         fallback clock + retune) is the listener's and belongs in TTS_PLAN.md leg 0. \
         Leg 1's probes wait for that row."
    );
    ExitCode::SUCCESS
}

fn write_and_verify(path: &Path, bytes: &[u8]) -> Result<(), String> {
    fs::write(path, bytes).map_err(|e| format!("write {}: {e}", path.display()))?;
    let on_disk = fs::metadata(path)
        .map_err(|e| format!("stat {}: {e}", path.display()))?
        .len();
    if on_disk as usize != bytes.len() {
        return Err(format!(
            "{}: {} bytes expected, {} on disk",
            path.display(),
            bytes.len(),
            on_disk
        ));
    }
    Ok(())
}
