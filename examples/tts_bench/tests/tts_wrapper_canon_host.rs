//! F4 fix — the wrapper-vs-canon leg (TTS_PLAN.md "F4-scout as landed").
//!
//! Every gate that predates this file compared the streaming wrapper against
//! **itself** (`native_bytes_are_the_legacy_stream_fifo_encoded` drives the
//! i16 shape and the byte shape through the same `drain_ready`, so both agree
//! on a corrupted stream) or against an **engine-direct** reference that never
//! passes through the wrapper (the parity pins). Nothing compared the wrapper's
//! shifted-buffer output to the engine's own full-drain output — which is why
//! the drive could freeze into 7,494 bytes of DC `0xD0` at the first voiced
//! pulse (sample 1,158 of "Hello") with 120/0 green.
//!
//! Leg A closes that hole: drive one `SamIncrementalRenderer` per chunk of
//! `split_for_synthesis` — the shape `GenericTtsBackend::feed` builds — at the
//! two real pull sizes (64 = `DEFAULT_FRAME_SIZE` the generic backend pulls,
//! 512 = the ROM's batch), and require the bytes to equal the **engine-direct
//! canon**: sam-lite's public API driven with the sanctioned drain-and-retry
//! (`render_next` until false, `OutputBuffer::drain`), never
//! `set_written_samples` outside construction. Canon bytes are native u8
//! samples encoded through the pinned `gba_playback::playback::fifo_byte`,
//! exactly as the sync fold witness encodes its stream.
//!
//! Leg B is the content leg: the longest constant-byte run of the driven
//! stream must not exceed the same run measured on canon. Self-calibrating —
//! real speech has its own silence runs — and it names the freeze (a stuck
//! write cursor is by construction the longest run in the stream).

#![cfg(feature = "backend-sam")]

use tts_bench::backend_sam_incremental::SamIncrementalRenderer;
use tts_bench::incremental::IncrementalRenderer;
use tts_bench::voice_config::current_voice_config;

/// The two fixtures of record: `HELLO` is the matrix fixture, `SMOKE` is
/// `SMOKE_TEXT` verbatim from `main.rs` (both freeze at the same byte).
const HELLO: &str = "Hello";
const SMOKE: &str = "Hello, world! This is a test.";

/// Engine-direct canon: per chunk, drive sam-lite with the drain-and-retry
/// contract only (`render_next` until false, then `drain()`), encode each
/// native byte through the pinned `fifo_byte` composite. This is the shape
/// F4's bisection called "engine-direct" — the one that **never sticks**.
fn engine_direct_canon(text: &str) -> Vec<u8> {
    let v = current_voice_config();
    let mut stream = Vec::new();
    for chunk in tts_bench::split::split_for_synthesis(text) {
        let phoneme_str = sam_lite::reciter::text_to_phonemes(chunk)
            .unwrap_or_else(|e| panic!("reciter failed for {chunk:?}: {e:?}"));
        let phonemes = sam_lite::parser::parse_phonemes(&phoneme_str)
            .unwrap_or_else(|e| panic!("parser failed for {chunk:?}: {e:?}"));
        let prepared =
            sam_lite::renderer::prepare_frames(&phonemes, v.pitch, v.mouth, v.throat, false);
        let mut r = sam_lite::renderer::IncrementalSamRenderer::new(prepared, v.speed);
        let mut ob = sam_lite::renderer::OutputBuffer::new(16384);
        loop {
            while r.render_next(&mut ob) {}
            let drained = ob.drain();
            for &b in &drained {
                stream.push(gba_playback::playback::fifo_byte(i32::from(
                    ((b as i16) - 128) * 256,
                )));
            }
            if r.is_finished() && drained.is_empty() {
                break;
            }
        }
    }
    stream
}

/// Drive the bench wrapper as `GenericTtsBackend` does — one renderer per
/// `split_for_synthesis` chunk, pulled `pull` bytes at a time until it
/// reports 0 — and concatenate the FIFO bytes.
fn wrapper_stream(text: &str, pull: usize) -> Vec<u8> {
    let v = current_voice_config();
    let mut stream = Vec::new();
    for chunk in tts_bench::split::split_for_synthesis(text) {
        let mut r =
            SamIncrementalRenderer::new(chunk, v.pitch, v.mouth, v.throat, v.speed).unwrap();
        loop {
            let mut buf = vec![0u8; pull];
            let n = r.render_next_bytes(&mut buf).unwrap();
            stream.extend_from_slice(&buf[..n]);
            if n == 0 {
                break;
            }
        }
    }
    stream
}

/// First index where the two streams differ, or `None` while both have bytes;
/// a length difference counts as a difference at the end of the shorter one.
fn first_difference(a: &[u8], b: &[u8]) -> Option<usize> {
    let common = a.len().min(b.len());
    for i in 0..common {
        if a[i] != b[i] {
            return Some(i);
        }
    }
    if a.len() != b.len() {
        Some(common)
    } else {
        None
    }
}

/// Longest run of one repeated byte: (run length, start offset).
fn longest_constant_run(s: &[u8]) -> (usize, usize) {
    let mut best = (0usize, 0usize);
    let mut start = 0usize;
    for i in 1..=s.len() {
        if i == s.len() || s[i] != s[start] {
            if i - start > best.0 {
                best = (i - start, start);
            }
            start = i;
        }
    }
    best
}

fn assert_wrapper_matches_canon(text: &str, pulls: [usize; 2]) {
    let canon = engine_direct_canon(text);
    let mut fails = Vec::new();
    for pull in pulls {
        let driven = wrapper_stream(text, pull);
        if let Some(at) = first_difference(&canon, &driven) {
            fails.push(format!(
                "wrapper@{pull} diverges at byte {at}: canon[..{}]={:?}… driven[..{}]={:?}… \
                 (canon {} bytes, driven {} bytes)",
                (at + 8).min(canon.len()),
                &canon[at..(at + 8).min(canon.len())],
                (at + 8).min(driven.len()),
                &driven[at..(at + 8).min(driven.len())],
                canon.len(),
                driven.len(),
            ));
        }
    }
    assert!(
        fails.is_empty(),
        "wrapper diverges from engine-direct canon for {text:?}:\n{}",
        fails.join("\n"),
    );
}

#[test]
fn wrapper_matches_engine_direct_canon_hello() {
    assert_wrapper_matches_canon(HELLO, [64, 512]);
}

#[test]
fn wrapper_matches_engine_direct_canon_smoke() {
    assert_wrapper_matches_canon(SMOKE, [64, 512]);
}

fn assert_no_run_beyond_canon(text: &str, pulls: [usize; 2]) {
    let canon = engine_direct_canon(text);
    let (cr, co) = longest_constant_run(&canon);
    let mut fails = Vec::new();
    for pull in pulls {
        let driven = wrapper_stream(text, pull);
        let (dr, doff) = longest_constant_run(&driven);
        if dr > cr {
            let dbyte = driven.get(doff).copied().unwrap_or(0);
            fails.push(format!(
                "wrapper@{pull} holds a constant run of {dr} bytes of {dbyte:#04x} from offset {doff}"
            ));
        }
    }
    assert!(
        fails.is_empty(),
        "wrapper holds a constant run beyond canon's for {text:?} (canon's longest is {cr} \
         from {co}) — a stuck write cursor is by construction the longest run in the stream:\n{}",
        fails.join("\n"),
    );
}

#[test]
fn wrapper_has_no_constant_run_beyond_canon_hello() {
    assert_no_run_beyond_canon(HELLO, [64, 512]);
}

#[test]
fn wrapper_has_no_constant_run_beyond_canon_smoke() {
    assert_no_run_beyond_canon(SMOKE, [64, 512]);
}
