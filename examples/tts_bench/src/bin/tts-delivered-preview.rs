//! Streaming-delivered preview (F4's first red, surveyed — `TTS_PLAN.md`).
//!
//! Builds listening artifacts that split the streaming intelligibility
//! question into its two independent parts, **without an emulator and without
//! a new pin**:
//!
//! - **content** — the bytes the streaming drive emits (`pull_frame_fifo`,
//!   the same code the ROM's producer loop drives; the ROM's F1 ledger laws
//!   prove the ring delivers those bytes in order, and the feeder only ever
//!   *inserts* zero periods). Written out as `streamed.wav`.
//! - **dips** — the zero-filled starve periods the ROM's `drain:` line counts.
//!   `streamed-dips-N.wav` injects `N` evenly spaced zero periods as a
//!   *reconstruction* (positions are not recorded by the ROM; the count is).
//!
//! Plus `canon.wav` — batch `speak()` of the same text through the pinned
//! `fifo_byte` — and a byte-diff report between canon and the driven stream:
//! lead-silence difference (F5), the pure tail drop F4 names, and any
//! *interior* divergence (chunk-seam prosody shows up there, and F4 gets to
//! rule what the concurrent canon is).
//!
//! **Listening material, never a pin** — the `tts-fallback-preview`
//! discipline. F4 lands the witnessed version with its own recorded pins.
//!
//! Usage (from the neutral gate cwd, like every host bin here):
//!
//! ```text
//! cargo run --release --manifest-path examples/tts_bench/Cargo.toml \
//!     --target <host triple> --no-default-features --features delivered-preview \
//!     --bin tts-delivered-preview -- --out <dir> ['Hello'|--corpus] [--dips N]
//! ```

use std::path::PathBuf;

use gba_playback::checksum::Fnv1a64;
use gba_playback::playback::fifo_byte;
use tts_bench::clock_fallback::{SAM_WAV_RATE_HZ, wav_bytes};
use tts_bench::probe::{Backend as _, SamStreamingBackend, TtsSource as _};
use tts_bench::stream_preview::{GapReport, compare_streams, inject_dips};
use tts_bench::voice_config;

/// The ROM's overlap loop pulls at `PULL_BATCH` (main.rs); mirror it exactly
/// so the driven stream is the byte stream the ROM would have handed the ring.
const PULL_BATCH: usize = 512;

/// Pull cap: the corpus walks in tens of thousands of pulls; hitting a
/// million-to-one bound is a broken drive, and per the test-authoring rules
/// hitting a cap must fail the run, not warn.
const PULL_CAP: u64 = 8_000_000;

fn ms(samples: usize) -> u64 {
    samples as u64 * 1000 / SAM_WAV_RATE_HZ as u64
}

fn fold(bytes: &[u8]) -> u64 {
    let mut f = Fnv1a64::new();
    f.update(bytes);
    f.finish()
}

fn fifo_of(samples: &[i16]) -> Vec<u8> {
    samples.iter().map(|&s| fifo_byte(i32::from(s))).collect()
}

fn wav_from_fifo(bytes: &[u8]) -> Vec<u8> {
    let samples: Vec<i16> = bytes.iter().map(|&b| i16::from(b as i8) * 256).collect();
    wav_bytes(&samples, SAM_WAV_RATE_HZ)
}

fn write(dir: &PathBuf, name: &str, bytes: &[u8]) {
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap_or_else(|e| panic!("write {}: {e}", path.display()));
    println!("  wrote {}", path.display());
}

fn report_gap(g: &GapReport, canon_len: usize, driven_len: usize) {
    println!(
        "gap: lead-silence canon={} driven={} | common prefix={} | tail missing={} | \
         extra in driven={} | interior mismatches={}",
        g.canon_lead_silence,
        g.driven_lead_silence,
        g.common_prefix,
        g.tail_missing,
        g.extra_in_driven,
        g.interior_mismatch
    );
    if g.common_prefix == 0 && g.interior_mismatch > 0 {
        println!("     first divergence at sample 0 of the aligned streams");
    }
    if g.pure_tail_drop() {
        println!(
            "verdict: PURE TAIL DROP — the driven stream is byte-identical to canon \
             (after lead alignment); {} samples ({}) of audio are simply never emitted",
            canon_len.saturating_sub(driven_len.min(canon_len)),
            ms(canon_len.saturating_sub(driven_len.min(canon_len)))
        );
    } else {
        println!(
            "verdict: INTERIOR DIVERGENCE — content differs past sample {} of the aligned \
             streams. Chunk-seam prosody is expected here (the drive renders \
             split_for_synthesis chunks; a single batch speak() does not) — F4 rules the \
             concurrent canon; this number is its input.",
            g.common_prefix
        );
    }
}

fn main() {
    let mut out_dir: Option<PathBuf> = None;
    let mut dips = 0usize;
    let mut text = String::new();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--out" => out_dir = Some(PathBuf::from(args.next().expect("--out needs a directory"))),
            "--dips" => {
                dips = args
                    .next()
                    .expect("--dips needs a count")
                    .parse()
                    .expect("--dips is a number")
            }
            "--corpus" => text = tts_bench::corpus::TEXT.to_string(),
            other => text = other.to_string(),
        }
    }
    let out_dir = out_dir.expect("--out <dir> is required");
    std::fs::create_dir_all(&out_dir).expect("create --out dir");
    if text.is_empty() {
        text = String::from("Hello");
    }

    let config = voice_config::current_voice_config();
    println!("== tts-delivered-preview (F4 scout — listening material, never a pin) ==");
    println!(
        "text: {:?} ({} bytes), voice: speed={} pitch={} mouth={} throat={}",
        if text.len() > 60 {
            format!("{}…", text.chars().take(60).collect::<String>())
        } else {
            text.clone()
        },
        text.len(),
        config.speed,
        config.pitch,
        config.mouth,
        config.throat
    );

    // Canon: batch speak() of the whole text, through the pinned conversion.
    let canon_samples = sam_lite::speak(
        &text,
        config.pitch,
        config.mouth,
        config.throat,
        config.speed,
    )
    .unwrap_or_else(|e| panic!("canon speak() failed: {e:?}"));
    let canon = fifo_of(&canon_samples);

    // Driven: the ROM's own drive loop shape, on the host. Break on
    // is_finished exactly where the ROM's overlap loop breaks; Some(0) is the
    // ROM's `ring_empty_polls` branch (a frame commit there is a wait the host
    // does not model — it changes no bytes, only when they arrive).
    let mut source = SamStreamingBackend::new_source();
    source.feed(&text).expect("feed");
    let mut staging = [0u8; PULL_BATCH];
    let mut driven: Vec<u8> = Vec::new();
    let mut pulls = 0u64;
    let mut zero_polls = 0u64;
    loop {
        if source.is_finished() {
            break;
        }
        match source.pull_frame_fifo(&mut staging) {
            Some(0) => zero_polls += 1,
            Some(n) => driven.extend_from_slice(&staging[..n]),
            None => panic!("backend lost its native byte path (the F1 M-D class)"),
        }
        pulls += 1;
        if pulls > PULL_CAP {
            panic!("pull cap {PULL_CAP} reached — the drive does not terminate");
        }
    }
    let synthesized = source
        .samples_synthesized()
        .expect("the SAM streaming backend reports synthesis counts");

    println!(
        "canon  (batch speak):   {} samples ({} ms), fold {:#018x}",
        canon.len(),
        ms(canon.len()),
        fold(&canon)
    );
    println!(
        "driven (stream drive):  {} samples ({} ms), fold {:#018x} | pulls={} zero-pulls={} renderer-synthesized={}",
        driven.len(),
        ms(driven.len()),
        fold(&driven),
        pulls,
        zero_polls,
        synthesized
    );
    if driven.len() > canon.len() && canon.len() >= 129_000 && canon.len() <= 130_000 {
        println!(
            "note: the batch canon is truncated at the 128 KiB render cap (Gap B) — the \
             comparison below is prefix-only for this corpus fixture."
        );
    }

    let gap = compare_streams(&canon, &driven);
    report_gap(&gap, canon.len(), driven.len());

    write(&out_dir, "canon.wav", &wav_from_fifo(&canon));
    write(&out_dir, "streamed.wav", &wav_from_fifo(&driven));
    if dips > 0 {
        let reconstructed = inject_dips(&driven, dips);
        let name = format!("streamed-dips-{dips}.wav");
        write(&out_dir, &name, &wav_from_fifo(&reconstructed));
        println!(
            "note: {name} is a RECONSTRUCTION — {dips} evenly spaced zero periods (the ROM's \
             underflow count, not its positions). It answers 'how audible is that dip count', \
             not 'what exactly did the ROM play'."
        );
    }
    println!(
        "fidelity: the driven bytes are what the ROM plays between its dips — same drive \
                code, and the ROM's F1 laws (bridge/ring/cross) prove the seam delivers them \
                in order. Cross-check driven against the ROM's `drain:` ring_pushed."
    );
}
