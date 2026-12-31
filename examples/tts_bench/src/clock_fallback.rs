//! F0 leg 0 — price the slower-clock fallback (`TTS_PLAN.md`, opened 2026-12-31).
//!
//! The RTF premise (F0's problem statement): SAM costs ~800 c/sample while
//! [`SamClock`](crate::backend_sam::SamClock) (`TICKS_PER_SAMPLE = 761`, 22,046.3 Hz)
//! hands the consumer 761 c/sample — structurally short before any seam cost.
//! A *slower chain clock* buys margin directly, because the ~800 figure is per
//! sample **produced** (rate-independent) while the budget is per sample
//! **played**: `TICKS_PER_SAMPLE = 1024` is exactly 16,384 Hz, i.e. 1,024
//! c/sample and ~224 c of slack against the measured ~800, before any
//! optimization leg runs.
//!
//! This module is the priced experiment, host-side and renderer-free. It does
//! **not** move the product clock and re-pins **nothing**; it produces listening
//! material so the *ear* can accept or reject the fallback before the F0
//! optimization climb decides whether the fallback branch is ever taken.
//!
//! **The retune, and why naive slow playback is not it.** The voice is designed
//! for ≈22,046 Hz; replaying its samples at 16,384 Hz (identical bytes, lower
//! header rate — the `naive` artifact) stretches tempo *and* pitch/formants by
//! the clock ratio r = 1024/761 ≈ 1.3456. The fallback is therefore clock **plus
//! a compensating voice retune**:
//!
//! - formant phase steps `f1/f2/f3` (cycles per sample) scale **up** by r, so
//!   formant Hz = f·R/1024 stays constant as R falls;
//! - the glottal-pulse period `pitch` (samples per pulse) scales **down** by r,
//!   keeping pulse Hz = R/pitch constant;
//! - `speed` (outer iterations per frame, 5 samples each) scales **down** by r,
//!   keeping frame seconds = 5·speed/R constant.
//!
//! All three are the same rational — the clock ratio — applied as integer
//! round-half-up on the u8 controls. This retunes *prepared frames* between
//! `prepare_frames` and `process_frames` (both `pub` in `sam-lite`), so the
//! renderer core is untouched, which is exactly what leg 0 is allowed to
//! assume. Three things that retune does **not** cover, recorded as part of the
//! price (an engine change would; the experiment must not hide that):
//!
//! - the **sampled-consonant** path advances its ROM sample offset by a fixed
//!   step inside `render_sample` — unvoiced fricatives keep the naive pitch
//!   character (stretched low) at the fallback clock;
//! - the same branch consumes **two frames per iteration regardless of
//!   `speed`**, so an unvoiced segment's *sample count* is speed-independent:
//!   the speed retune cannot shorten fricative seconds either. The whole-word
//!   duration error of the retuned render is therefore ≈ 0.35 × (unvoiced
//!   sample share) above the ideal ratio — ≈ 5 % on "Hello", more on sibilant
//!   fixtures — which is where the witness band's width comes from;
//! - `pitch` doubles as the `RISING_INFLECTION` sentinel (255) inside prepared
//!   frames; uniform scaling folds it to 190, so question prosody's rise marker
//!   is retuned away. If the fallback ever ships, a sentinel-aware variant is
//!   engine-side work.
//!
//! **Decimation is not a fallback** (`TTS_PLAN.md` leg 0): interpolating the
//! 22,046 Hz output down to 16,384 Hz playback still *produces* 22,046
//! samples/s — zero RTF gain, only quality loss. No artifact here does that;
//! the retuned render genuinely emits ~761/1024 as many samples.
//!
//! **Voice provenance (user ruling, 2026-12-31):** the pinned voice (speed 64,
//! pitch 100, mouth/throat 127) is an ad-hoc development fixture, not a tuned
//! shipping sound — the product intends to expose pitch/prosody as user knobs.
//! The retune below therefore tunes a placeholder; nothing here claims the
//! shipped product may only sound like this.

use alloc::vec::Vec;

use crate::rate;

/// The current bench chain clock, mirrored for the ratio arithmetic. Pinned
/// equal to [`SamClock`](crate::backend_sam::SamClock) by
/// [`assert_clocks`] (called from the bin's witness block and the tests).
pub const SAM_TICKS_PER_SAMPLE: u32 = 761;

/// The fallback chain clock: `TICKS_PER_SAMPLE = 1024`.
pub const FALLBACK_TICKS_PER_SAMPLE: u32 = 1024;

/// Host-side declaration of the fallback clock so its rate is checked by the
/// same `rate` machinery the bench uses for `SamClock` — tps 1024 is exactly
/// 16,384 Hz (`2^24 / 1024`, no rounding anywhere).
pub struct FallbackClock;

impl rate::Clock for FallbackClock {
    const TICKS_PER_SAMPLE: u16 = FALLBACK_TICKS_PER_SAMPLE as u16;
    const CHUNK_SAMPLES: u32 = 512;
}

const _: () = rate::check::<FallbackClock>();

/// Compile-check: the fallback clock is exactly 16,384 Hz.
const _: () = assert!(rate::rate_of_x1000::<FallbackClock>() == 16_384_000);

/// The current clock's rate in milli-Hz (22,046,276 — 22,046.276 Hz).
#[must_use]
pub const fn sam_rate_x1000() -> u32 {
    // Same tps as SamClock; the equality assert below keeps this honest rather
    // than depending on a generic parameter through a const fn boundary.
    (rate::MIXER_TICK_HZ as u64 * 1_000 / SAM_TICKS_PER_SAMPLE as u64) as u32
}

/// The fallback rate in Hz, exact: 16,384.
pub const FALLBACK_RATE_HZ: u32 = 16_384;

/// Whole-Hz rate the control artifact is written at (22,046 — the truncation
/// of 22,046.276; players take integer rates, and a WAV header cannot express
/// sub-Hz the way the timer chain does).
pub const SAM_WAV_RATE_HZ: u32 = 22_046;

/// Clock ratio r = fallback tps / current tps = 1024/761 ≈ 1.3456. Naive
/// playback stretches by exactly this; the retune cancels exactly this.
pub const RATIO_NUM: u32 = FALLBACK_TICKS_PER_SAMPLE; // 1024
pub const RATIO_DEN: u32 = SAM_TICKS_PER_SAMPLE; // 761

/// Fail loudly (test-time) if the mirrored tps ever drifts from `SamClock`.
#[must_use]
pub fn assert_clocks() -> bool {
    <crate::backend_sam::SamClock as rate::Clock>::TICKS_PER_SAMPLE as u32 == SAM_TICKS_PER_SAMPLE
}

/// Round-half-up `x * num / den` in u32, saturating at `u8::MAX`.
const fn scale_u8(x: u8, num: u32, den: u32) -> u8 {
    let scaled = (x as u32 * num + den / 2) / den;
    if scaled > u8::MAX as u32 {
        u8::MAX
    } else {
        scaled as u8
    }
}

/// Formant phase step → same Hz at the fallback clock: `f' = f × 1024/761`
/// (saturates at 255; the table is coarse and top-of-range steps are rare).
#[must_use]
pub const fn scale_formant(f: u8) -> u8 {
    scale_u8(f, RATIO_NUM, RATIO_DEN)
}

/// A duration in samples/iterations → the same seconds at the fallback clock:
/// `d' = d × 761/1024`. Preserves 0 (the no-pulse sentinel).
#[must_use]
pub const fn scale_duration(d: u8) -> u8 {
    if d == 0 {
        0
    } else {
        scale_u8(d, RATIO_DEN, RATIO_NUM)
    }
}

/// `speed` at the fallback clock: the same frame-seconds pacing. Product voice
/// 64 → 48 (47.56 rounded; the +0.9 % tempo bias is quantization, visible in
/// the bin's duration witness).
#[must_use]
pub const fn retuned_speed(speed: u8) -> u8 {
    scale_duration(speed)
}

/// Retune prepared frames in place for rendering destined to 16,384 Hz
/// playback: formant steps up by the clock ratio, pulse periods down. See the
/// module docs for what this deliberately does *not* retune.
pub fn retune_frames(prepared: &mut sam_lite::renderer::PreparedFrames) {
    for frame in prepared.frames.iter_mut() {
        frame.f1 = scale_formant(frame.f1);
        frame.f2 = scale_formant(frame.f2);
        frame.f3 = scale_formant(frame.f3);
        frame.pitch = scale_duration(frame.pitch);
    }
}

/// Render `text` through the same pipeline `sam_lite::speak()` uses —
/// recite → parse → prepare → process → leading-silence trim — but with the
/// frames and speed retuned for the fallback clock. The returned samples are
/// what should be written into a 16,384 Hz WAV so that the seconds, formants
/// and pulse rate match what `speak()` at 22,046 Hz sounds like.
pub fn render_retuned(text: &str) -> Result<Vec<i16>, sam_lite::reciter::ReciterError> {
    let config = crate::voice_config::current_voice_config();
    let phoneme_str = sam_lite::reciter::text_to_phonemes(text)?;
    let phonemes = sam_lite::parser::parse_phonemes(&phoneme_str)
        .map_err(|_| sam_lite::reciter::ReciterError::BadPunctuation)?;

    let mut prepared = sam_lite::renderer::prepare_frames(
        &phonemes,
        config.pitch,
        config.mouth,
        config.throat,
        false,
    );
    retune_frames(&mut prepared);
    let speed = retuned_speed(config.speed);

    // Mirror renderer::render()'s sizing, pumping and trim exactly — any drift
    // here would measure the harness, not the retune.
    let size = sam_lite::renderer::calculate_buffer_size(&phonemes, speed);
    let mut output = sam_lite::renderer::OutputBuffer::new(size);
    sam_lite::renderer::process_frames(&mut output, speed, &prepared);
    let len = (output.position / 50).min(output.buffer.len());
    let start = output.buffer[..len]
        .iter()
        .position(|&b| b != 128)
        .unwrap_or(len);

    // The same u8→i16 widening speak() does, so all three artifacts share one
    // sample format and only the clock hypothesis differs between them.
    Ok(output.buffer[start..len]
        .iter()
        .map(|&s| ((s as i16) - 128) * 256)
        .collect())
}

/// PCM16 little-endian mono WAV bytes — a 44-byte canonical header plus the
/// samples. Written by the host bin only; the lib stays `no_std` and the ROM
/// never links this module.
#[must_use]
pub fn wav_bytes(samples: &[i16], rate_hz: u32) -> Vec<u8> {
    let data_len = samples.len() * 2;
    let mut out = Vec::with_capacity(44 + data_len);
    fn tag(out: &mut Vec<u8>, t: &[u8; 4]) {
        out.extend_from_slice(t);
    }
    fn u32le(out: &mut Vec<u8>, x: u32) {
        out.extend_from_slice(&x.to_le_bytes());
    }
    fn u16le(out: &mut Vec<u8>, x: u16) {
        out.extend_from_slice(&x.to_le_bytes());
    }
    tag(&mut out, b"RIFF");
    u32le(&mut out, 36 + data_len as u32);
    tag(&mut out, b"WAVE");
    tag(&mut out, b"fmt ");
    u32le(&mut out, 16); // fmt chunk size
    u16le(&mut out, 1); // PCM
    u16le(&mut out, 1); // mono
    u32le(&mut out, rate_hz);
    u32le(&mut out, rate_hz * 2); // byte rate
    u16le(&mut out, 2); // block align
    u16le(&mut out, 16); // bits
    tag(&mut out, b"data");
    u32le(&mut out, data_len as u32);
    for s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_ratio_is_the_declared_clocks() {
        assert!(assert_clocks(), "SAM_TICKS mirror drifted from SamClock");
        assert_eq!(FALLBACK_RATE_HZ, 16_384);
        assert_eq!(sam_rate_x1000(), 22_046_275); // truncated milli-Hz, per rate_of_x1000
        // The naive stretch factor, to 5 decimals: 22046.276 / 16384.
        let stretch = (rate::MIXER_TICK_HZ as f64 / RATIO_DEN as f64) / 16_384.0;
        assert!((stretch - 1.34558).abs() < 5e-5, "stretch {stretch}");
    }

    #[test]
    fn duration_scaling_rounds_half_up_and_keeps_sentinels() {
        // The product voice's tempo, and SAM's own standard 80.
        assert_eq!(retuned_speed(64), 48); // 47.56 → 48
        assert_eq!(retuned_speed(80), 59); // 59.45 → 59
        assert_eq!(scale_duration(0), 0); // the no-pulse sentinel stays 0
        assert_eq!(scale_duration(100), 74); // pulse period example
        assert_eq!(scale_duration(255), 190); // incl. the folded inflection sentinel
    }

    #[test]
    fn formant_scaling_saturates_without_wrap() {
        assert_eq!(scale_formant(0), 0);
        assert_eq!(scale_formant(100), 135); // 134.56 → 135
        assert_eq!(scale_formant(190), 255); // 255.6 saturates, never wraps
        assert_eq!(scale_formant(255), 255);
    }

    #[test]
    fn retune_frames_touches_formants_and_pitch_only() {
        let frame = sam_lite::renderer::Frame {
            pitch: 100,
            f1: 80,
            f2: 120,
            f3: 200,
            a1: 5,
            a2: 9,
            a3: 12,
            sampled_consonant_flag: 0,
        };
        let mut prepared = sam_lite::renderer::PreparedFrames {
            frame_count: 1,
            frames: alloc::vec![frame],
        };
        retune_frames(&mut prepared);
        let f = &prepared.frames[0];
        assert_eq!((f.pitch, f.f1, f.f2, f.f3), (74, 108, 161, 255));
        // Amplitudes and the sample flag are not clock quantities.
        assert_eq!((f.a1, f.a2, f.a3, f.sampled_consonant_flag), (5, 9, 12, 0));
    }

    #[test]
    fn wav_header_is_canonical_pcm16_mono() {
        let samples = [0i16, 256, -256];
        let bytes = wav_bytes(&samples, FALLBACK_RATE_HZ);
        assert_eq!(bytes.len(), 44 + samples.len() * 2);
        assert_eq!(&bytes[0..4], b"RIFF");
        assert_eq!(&bytes[8..12], b"WAVE");
        assert_eq!(&bytes[12..16], b"fmt ");
        assert_eq!(&bytes[16..20], &16u32.to_le_bytes()); // fmt chunk size
        assert_eq!(&bytes[20..22], &1u16.to_le_bytes()); // PCM
        assert_eq!(&bytes[22..24], &1u16.to_le_bytes()); // mono
        assert_eq!(&bytes[24..28], &16_384u32.to_le_bytes());
        assert_eq!(&bytes[28..32], &32_768u32.to_le_bytes()); // byte rate
        assert_eq!(&bytes[32..34], &2u16.to_le_bytes()); // block align
        assert_eq!(&bytes[34..36], &16u16.to_le_bytes()); // bits
        assert_eq!(&bytes[36..40], b"data");
        assert_eq!(&bytes[40..44], &((samples.len() * 2) as u32).to_le_bytes());
        assert_eq!(&bytes[44..46], &0i16.to_le_bytes());
        assert_eq!(&bytes[46..48], &256i16.to_le_bytes());
        assert_eq!(&bytes[48..50], &(-256i16).to_le_bytes());
    }

    #[test]
    fn retuned_render_shortens_by_the_clock_ratio() {
        // The mechanical witness, as a test: the retuned render's SECONDS at
        // 16,384 Hz must land near speak()'s seconds at 22,046.28 Hz. The
        // band is not slack, it is the *named mechanism*: unvoiced segments
        // consume frames speed-independently (module docs), so the ceiling is
        // ≈ 1 + 0.35 × (unvoiced share). 12 % covers a third-fricatives word
        // and still fails a retune that never happened (+34.6 %). The bin
        // asserts the same rule per fixture, and the ear owns the verdict.
        let control = sam_lite::speak("Hello", 100, 127, 127, 64).expect("synthesizable");
        let retuned = render_retuned("Hello").expect("synthesizable");
        let expected = control.len() as f64 * RATIO_DEN as f64 / RATIO_NUM as f64;
        let err = (retuned.len() as f64 - expected).abs() / expected;
        assert!(
            err <= 0.12,
            "retuned {} vs expected {expected:.0} (err {err:.3})",
            retuned.len()
        );
    }
}
