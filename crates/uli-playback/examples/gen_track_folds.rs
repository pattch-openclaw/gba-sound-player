//! Generate the album player's per-track content pins for a `ULA2` album.
//!
//! The album player's `deep-audit` proof re-decodes each visited track cold and
//! folds two things:
//! - the int16 PCM (`fold_i16le_stereo` over the seam's widened samples);
//! - the FIFO bytes (`convert_frame` then `fold_bytes`).
//!
//! It compares those folds with `assets::TRACKS[i].fnv_pcm` / `fnv_fifo_l` /
//! `fnv_fifo_r`. The FLAC bake gets those pins from `flac-lite`'s pack tool. This is
//! the ULI2 bake's source for the same three numbers.
//!
//! **What is folded is what the app plays.** For each track this tool seeks the way
//! the app's `Uli2Source` does: `UliSource::seek_track`, which decodes the preroll.
//! It then pulls whole frames until the stamp reports `end_of_track`. The app widens
//! int8 to int16 by `<< 8`, so this tool does the same, then folds with the
//! `gba-playback` functions the ROM links. The decoder is `uli_lite`'s portable
//! reference, so a ROM that matches these pins has decoded these bytes as the
//! reference does (W3.5's "ARM vs reference on these bytes" claim).
//!
//! Output: one line per track, whitespace-separated, so the bake can parse it
//! without inventing a format:
//!
//! ```text
//! track <index> frames <n> samples <n> fnv_pcm <hex16> fifo_l <hex16> fifo_r <hex16>
//! ```
//!
//! Usage:
//!   cargo run --release --example gen_track_folds -- <album.uli>

use std::env;
use std::fs;
use std::process;

use gba_playback::checksum::{Fnv1a64, fold_i16le_stereo};
use gba_playback::playback::{convert_frame, fold_bytes};
use uli_lite::format::M;
use uli_lite::{Album, Decoder, DecoderState};
use uli_playback::source::{Frame, PcmSource, UliSource};

fn main() {
    if let Err(error) = run() {
        eprintln!("gen_track_folds: {error}");
        eprintln!("usage: gen_track_folds <album.uli>");
        process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let mut args = env::args().skip(1);
    let path = args.next().ok_or("missing <album.uli>")?;
    if args.next().is_some() {
        return Err("too many arguments".into());
    }
    let blob = fs::read(&path).map_err(|e| format!("read {path}: {e}"))?;
    let album = Album::parse(&blob).map_err(|e| format!("album parse: {e:?}"))?;
    let mut state = Box::new(DecoderState::new());
    let dec = Decoder::new(album, &mut state).map_err(|e| format!("tables: {e:?}"))?;
    let mut source = UliSource::new(album, dec).map_err(|e| format!("open: {e:?}"))?;

    let mut l8 = [0i8; M];
    let mut r8 = [0i8; M];
    let mut left = [0i32; M];
    let mut right = [0i32; M];
    let mut bytes_l = [0u8; M];
    let mut bytes_r = [0u8; M];

    for track in 0..source.track_count() {
        source
            .seek_track(track)
            .map_err(|e| format!("track {track}: seek: {e:?}"))?;
        let mut pcm = Fnv1a64::new();
        let mut fifo_l = Fnv1a64::new();
        let mut fifo_r = Fnv1a64::new();
        let mut frames = 0u32;
        let mut samples = 0u64;
        loop {
            let stamp = {
                let mut frame = Frame {
                    l: &mut l8,
                    r: &mut r8,
                    l16: None,
                };
                source
                    .pull(&mut frame)
                    .map_err(|e| format!("track {track} frame {frames}: {e:?}"))?
            };
            if stamp.track != track {
                return Err(format!(
                    "track {track} frame {frames}: the source advanced to track {} without reporting the end",
                    stamp.track
                ));
            }
            if stamp.skipped != 0 {
                // The bake pads every track to whole periods, so a skip is a bake defect, and the
                // app refuses such a track by name. Refuse here too rather than pin a frame the
                // app would never play.
                return Err(format!(
                    "track {track}: the first frame skips {} samples; the album is not period-aligned",
                    stamp.skipped
                ));
            }
            for index in 0..M {
                left[index] = i32::from(l8[index]) << 8;
                right[index] = i32::from(r8[index]) << 8;
            }
            fold_i16le_stereo(&mut pcm, &left, &right)
                .map_err(|s| format!("track {track} frame {frames}: {s} is outside int16"))?;
            convert_frame(&left, &right, &mut bytes_l, &mut bytes_r)
                .map_err(|s| format!("track {track} frame {frames}: {s} is outside int16"))?;
            fold_bytes(&mut fifo_l, &mut fifo_r, &bytes_l, &bytes_r);
            frames += 1;
            samples += M as u64;
            if stamp.end_of_track {
                break;
            }
        }
        let declared = u64::from(source.track_samples());
        if samples != declared {
            return Err(format!(
                "track {track}: pulled {samples} samples, the container declares {declared}"
            ));
        }
        println!(
            "track {track} frames {frames} samples {samples} fnv_pcm {:016x} fifo_l {:016x} fifo_r {:016x}",
            pcm.finish(),
            fifo_l.finish(),
            fifo_r.finish()
        );
    }
    Ok(())
}
