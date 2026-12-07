//! The **backend seam** for the ULI2 arm (W3.3): the app's own [`album_player::pcm::PcmSource`]
//! driven through `src/backend/uli2.rs` over the baked album.
//!
//! The two ULI2 suites that already exist stop short of this file. `album_uli2_pack_host.rs` reads a
//! *manifest and a container* — bytes, tables, refusals; it never constructs a source, and it says so
//! ("this is not the playback leg — W3.3's adapter is what turns these bytes into sound").
//! `album_geometry_host.rs` pins a *chain and a clock*. What is missing between them is the claim
//! that the adapter in the middle of the app hands the application layer the same samples the codec
//! produces, on the same boundaries, with the same cost row. That is what this file is, and it is the
//! half of W3.3 that a bake cannot make: the pins are generated, the decode is not.
//!
//! It is a host suite and it is honest about which decoder it drives: `uli_lite::Decoder`, the
//! portable bit-exact reference — the same choice `src/backend/uli2.rs` makes on a host build, for
//! the same reason `src/backend/flac.rs` uses the core kernel there. `crates/uli-lite-gba`'s
//! `tests/product_twin.rs` is the file that claims the product decoder and this one agree frame for
//! frame; nothing here re-claims it. What is claimed here belongs to the *adapter*, and it is:
//!
//! 1. the arm opens the baked album and reports the **manifest's** clock, and none of its own (Q22);
//! 2. the track table, the titles and the album metadata the app sees are the `ALBM1` manifest's, not
//!    the `ULA2` container's — even though both carry them;
//! 3. the container and the manifest name the same stream, and every track occupies a whole number
//!    of stream periods — which is now an enforced invariant, not a fixture coincidence: the bake
//!    pads each track to a period and the arm refuses a track that does not begin and end on one, so
//!    the arm's position bookkeeping is exact and no frame of another track's audio can be handed
//!    over (§5's note, and `a_track_that_does_not_occupy_whole_periods_is_refused_by_name`);
//! 4. one frame is one chain frame: the buffer contract is the chain's, not the codec's;
//! 5. for every track, in play order, the samples the adapter hands over are the samples the
//!    reference decoder decodes — planar to interleaved, int8 widened into int16, nothing else;
//! 6. a track ends at its declared length, a re-seek replays it, and a cold start restarts the
//!    current track exactly as the FLAC arm's cold start does;
//! 7. the cost row is the measured U4 gate total, priced at *this* chain's period;
//! 8. the whole-stream decode fold the product instrument computes is the generated pin — computed
//!    here by decoding, not copied.
//!
//! The pairing that *compiles* this arm at all — `backend-uli2` with `shape-uli2` + `clock-c32768`,
//! and the refusals when it does not — is a link-time fact and is `make album-seam-test`'s pairing
//! legs, not a test in this file. `src/backend/mod.rs`'s `const _: () = assert!(…)` is the rule;
//! this file is what runs once the rule is satisfied.

#![cfg(all(
    feature = "backend-uli2",
    feature = "shape-uli2",
    feature = "clock-c32768",
    not(target_arch = "arm")
))]

use album_player::assets;
use album_player::backend;
use album_player::clock_profiles;
use album_player::geometry;
use album_player::meta::Album;
use album_player::pcm::{self, FrameCostModel, SourceError};

use uli_lite::format::M;
use uli_playback::source::{Frame, UliSource};

/// The app's seam, so `.pull_frame(...)` resolves on `backend::Source`.
use album_player::pcm::PcmSource as _;
/// The seam's own trait, so `.pull(...)` and `.seek_track(...)` resolve on `UliSource`. The two
/// traits share a name across the two layers on purpose; neither is in scope by type.
use uli_playback::source::PcmSource as _;

/// The frame this chain is built on, restated from the fixture's clock rather than taken from the
/// codec: `format::M` is what the *decoder* emits, and the whole point of the arm is that the two are
/// the same number because the build was configured that way. Tests 4 and 10 are what tie them.
const FRAME_SAMPLES: usize = 512;
/// 20 s and 8 s at 32,768 Hz — the windows `album_uli2.toml` declares, as
/// `tests/album_uli2_pack_host.rs` restates them. Restated, so the arithmetic below is the config's.
const WINDOW_A: u32 = 655_360;
const WINDOW_B: u32 = 262_144;
/// Play order: window A, window B, window A again. The repeat is the case a per-blob container
/// cannot express and a one-stream container can, so the walk below deliberately revisits a track.
const TRACK_SAMPLES: [u32; 3] = [WINDOW_A, WINDOW_B, WINDOW_A];

fn manifest() -> Album<'static> {
    match Album::parse(assets::ALBUM1) {
        Ok(album) => album,
        Err(refusal) => panic!("the baked ALBM1 was refused: {refusal}"),
    }
}

/// The `ULA2` stream, through the *codec's* parser. Independent of `meta`: two readers of one
/// region, which is the crossing W3.3 is making legal.
fn container() -> uli_lite::Album<'static> {
    match uli_lite::Album::parse(manifest().asset_region()) {
        Ok(album) => album,
        Err(err) => panic!("the codec refused its own asset region: {err:?}"),
    }
}

/// The arm under test, opened the way a ROM opens it.
fn source() -> backend::Source {
    match backend::open() {
        Ok(source) => source,
        Err(err) => panic!("the ULI2 backend refused the baked album: {err:?}"),
    }
}

/// A second path to the same bytes: `uli-playback`'s own source over the portable reference decoder,
/// with none of the album player's code in it. Comparing the two is a claim about the adapter, which
/// is the only thing W3.3 adds.
fn reference() -> UliSource<'static, uli_lite::Decoder<'static, 'static>> {
    let album = container();
    let state: &'static mut uli_lite::DecoderState =
        Box::leak(Box::new(uli_lite::DecoderState::new()));
    let decoder =
        uli_lite::Decoder::new(album, state).expect("the reference decoder refused the tables");
    match UliSource::new(album, decoder) {
        Ok(source) => source,
        Err(err) => panic!("the reference source refused track 0: {err:?}"),
    }
}

/// Play one track through the app seam, collecting interleaved int16.
fn walk(src: &mut backend::Source, track: usize) -> Vec<i16> {
    src.start_track(track).expect("start_track");
    let mut out = Vec::new();
    let mut frame = vec![0i16; 2 * FRAME_SAMPLES];
    loop {
        let got = src.pull_frame(&mut frame).expect("pull_frame");
        if got == 0 {
            return out;
        }
        assert_eq!(
            got, FRAME_SAMPLES,
            "a frame is one chain frame or the arm is wrong"
        );
        out.extend_from_slice(&frame[..2 * got]);
    }
}

/// Play one track through the reference path, widened the same way, for comparison.
fn walk_reference(src: &mut UliSource<'static, uli_lite::Decoder<'static, 'static>>) -> Vec<i16> {
    let mut out = Vec::new();
    let mut l = [0i8; M];
    let mut r = [0i8; M];
    loop {
        let stamp = {
            let mut frame = Frame {
                l: &mut l,
                r: &mut r,
                l16: None,
            };
            match src.pull(&mut frame) {
                Ok(stamp) => {
                    for i in 0..M {
                        out.push(i16::from(frame.l[i]) << 8);
                        out.push(i16::from(frame.r[i]) << 8);
                    }
                    stamp
                }
                Err(uli_playback::source::SourceError::End) => return out,
                Err(err) => panic!("the reference source failed: {err:?}"),
            }
        };
        if stamp.end_of_track {
            return out;
        }
    }
}

#[test]
fn the_backend_opens_the_baked_album_and_reports_the_manifest_clock() {
    // Q22's arrangement, run rather than asserted in prose: the app asks, the manifest answers, the
    // codec is not consulted. `Source::rate_hz()` is the manifest's declared rate, which is also this
    // build's profile because `meta` refuses any other one — that is the whole mechanism, and there
    // is no path by which `uli-lite`'s rate reaches a caller.
    let album = manifest();
    let src = source();
    assert_eq!(
        src.rate_hz(),
        album.rate_hz(),
        "the clock is the manifest's"
    );
    assert_eq!(src.rate_hz(), assets::RATE_HZ, "and the generated module's");
    assert_eq!(
        src.rate_hz(),
        clock_profiles::ACTIVE.rate_hz,
        "and the profile this build was compiled for — one declared name, not three numbers"
    );
    assert_eq!(src.rate_hz(), geometry::RATE_HZ, "and the chain's clock");
    assert_eq!(
        src.rate_hz(),
        32_768,
        "the fixture's declared clock, restated"
    );
    assert_eq!(
        clock_profiles::ACTIVE.name,
        "c32768",
        "the name, since a rate without a name is not a declared configuration"
    );
    assert_eq!(src.n_tracks(), assets::N_TRACKS as usize);
}

#[test]
fn the_track_table_the_app_sees_is_the_manifest_s() {
    // `ULA2` carries its own track table and its own strings. The app never reads them: the timeline
    // and the labels are `ALBM1`'s (§4.3), and this is the test that says the arm obeys that rather
    // than forwarding the container's view because it is nearer to hand.
    let album = manifest();
    let src = source();
    assert_eq!(src.n_tracks(), album.n_tracks() as usize);
    let meta = src.album();
    assert_eq!(meta.title, album.album_title());
    assert_eq!(meta.artist, album.album_artist());
    assert_eq!(meta.year, album.year());
    assert_eq!(meta.n_samples, album.album_samples());
    assert_eq!(meta.n_samples, assets::TOTAL_SAMPLES);
    assert_eq!(
        meta.n_samples,
        TRACK_SAMPLES.iter().sum::<u32>(),
        "the album length is the config's windows, added"
    );
    for i in 0..src.n_tracks() {
        let want = album.track(i as u32);
        let pin = &assets::TRACKS[i];
        let got = src.track(i).expect("a track the source has");
        assert_eq!(
            got.start_sample, want.start_sample,
            "track {i} start_sample"
        );
        assert_eq!(got.n_samples, want.n_samples, "track {i} n_samples");
        assert_eq!(got.title, want.title, "track {i} title");
        assert_eq!(got.artist, want.artist, "track {i} artist");
        assert_eq!(
            got.start_sample, pin.start_sample,
            "track {i} vs the module"
        );
        assert_eq!(
            got.n_samples, pin.n_samples,
            "track {i} n_samples vs the module"
        );
        assert_eq!(
            got.n_samples, TRACK_SAMPLES[i],
            "track {i} is the config's window"
        );
        assert!(src.track(src.n_tracks()).is_none(), "past the end is None");
    }
}

#[test]
fn the_container_and_the_manifest_name_the_same_stream() {
    // Two readers, one region. `backend::verify_pins` already refuses an `ALBM1` that disagrees with
    // the generated module; this is the crossing nothing else makes — the *container* against the
    // manifest, which is where a stale `album.uli` next to a fresh `albm1.bin` would be caught.
    let album = manifest();
    let uli = container();
    assert_eq!(uli.header().magic, u32::from_le_bytes(*b"ULA2"));
    assert_eq!(uli.n_tracks(), album.n_tracks() as usize);
    assert_eq!(uli.header().sample_rate, album.rate_hz());
    assert_eq!(uli.header().hop as usize, FRAME_SAMPLES);
    assert!(
        uli_lite::format::DEFAULT_PROFILE.describes(uli.header().sample_rate, uli.header().hop),
        "the stream is one the codec's own profile describes — the check `Album::parse` applies"
    );
    for i in 0..album.n_tracks() {
        let want = album.track(i);
        let entry = uli.track(i as usize).expect("the container's track entry");
        assert_eq!(
            entry.start_sample, want.start_sample,
            "container track {i} start"
        );
        assert_eq!(
            entry.n_samples, want.n_samples,
            "container track {i} length"
        );
        // The container carries the same labels the manifest does. It is not what the app shows —
        // test 2 pins that — but the two tables being *the same strings* is what makes "the app reads
        // the manifest" a rule rather than an accident of one of them being empty.
        assert_eq!(
            uli.title(i as usize),
            Some(want.title),
            "container track {i} title"
        );
    }
    // One stream, so every entry's `frames` is the stream's frame count — the field the pack suite
    // calls "frames of the addressed stream", and the value `start_track` cross-checks.
    for i in 0..album.n_tracks() {
        assert_eq!(
            album.track(i).frames,
            uli.n_frames(),
            "track {i} frames the stream"
        );
    }
}

#[test]
fn every_track_starts_on_a_stream_frame_boundary() {
    // The arm keeps whole frames, and a track that starts or ends mid-frame would therefore either
    // open with the silence the seam wrote over `skip` or close with the *next* track's opening
    // audio. Both are refused rather than played (`uli2::track_occupies_whole_periods`), and the bake
    // is what makes the refusal unreachable for a baked album: `scripts/album_bake.py` pads each
    // `uli2` track up to a whole period of silence. This leg is the witness that the padding landed
    // where the arm requires it — the container's own boundaries, not the config's intentions.
    let uli = container();
    for i in 0..uli.n_tracks() {
        let entry = uli.track(i).unwrap();
        assert!(
            album_player::backend::uli2::track_occupies_whole_periods(entry),
            "track {i} is not a whole number of periods: start={} n={} skip={}",
            entry.start_sample,
            entry.n_samples,
            entry.skip
        );
        assert_eq!(entry.skip, 0, "track {i} starts mid-frame");
        assert_eq!(
            entry.start_sample % FRAME_SAMPLES as u32,
            0,
            "track {i} start_sample is not a whole number of frames"
        );
        assert_eq!(
            entry.n_samples % FRAME_SAMPLES as u32,
            0,
            "track {i} is not a whole number of frames"
        );
    }
}

#[test]
fn a_track_that_does_not_occupy_whole_periods_is_refused_by_name() {
    // The other half of the rule: a container whose boundary is *not* a period must be refused, not
    // played. This is the defect whole-period delivery would otherwise ship — a track that ends
    // mid-period hands over the following track's first samples, and the next `start_track` re-seeks
    // and plays them again. Reproduced here on the baked bytes by moving two fields of the container's
    // own track table: track 0 loses 100 samples of declared length (so it ends 100 samples short of
    // its period, and its last frame would carry 412 samples of track 1's opening audio) and track 1
    // starts 100 samples later with the `skip` the encoder would have written (so its own first frame
    // would open on 100 samples of silence). Every count the arm cross-checks against the manifest is
    // left consistent, so what fails is the boundary and nothing else.
    //
    // The predicate is tested against synthetic boundaries too, because the arithmetic (a mid-frame
    // *end* is as much a refusal as a mid-frame start) has exactly the case one aligned fixture
    // cannot show.
    struct Case {
        start: u32,
        n: u32,
        skip: u16,
        whole: bool,
        why: &'static str,
    }
    let m = FRAME_SAMPLES as u32;
    for case in [
        Case {
            start: 0,
            n: m,
            skip: 0,
            whole: true,
            why: "one period",
        },
        Case {
            start: 1280 * m,
            n: 655_360,
            skip: 0,
            whole: true,
            why: "the fixture's track 0",
        },
        Case {
            start: 0,
            n: m - 1,
            skip: 0,
            whole: false,
            why: "ends mid-frame",
        },
        Case {
            start: 100,
            n: 2 * m,
            skip: 100,
            whole: false,
            why: "starts mid-frame",
        },
        Case {
            start: 0,
            n: 2 * m + 1,
            skip: 0,
            whole: false,
            why: "one sample into the next period",
        },
        Case {
            start: 100,
            n: 2 * m,
            skip: 0,
            whole: false,
            why: "skip left stale while the start moved",
        },
    ] {
        let entry = uli_lite::TrackEntry {
            start_sample: case.start,
            n_samples: case.n,
            preroll_frame: case.start / m,
            bitpos: 0,
            g_prev: 0,
            skip: case.skip,
            title_off: 0,
            artist_off: 0,
        };
        assert_eq!(
            album_player::backend::uli2::track_occupies_whole_periods(entry),
            case.whole,
            "{}",
            case.why
        );
    }

    // End to end, on the real container: move track 1's start 100 samples into its own first frame
    // (with the `skip` the encoder would have written — `crates/uli-enc/src/plan.rs`'s
    // `start_sample % M`), and shorten track 0's declared length by the same 100 so its **end** lands
    // mid-frame. Each entry keeps its preroll frame, its bit position and the counts the arm
    // cross-checks against the manifest, so the container still parses and still agrees on every
    // crossing except the boundary — which is exactly the case that must never reach the DMA.
    let bundle_bytes = assets::ALBUM1;
    let region = manifest().asset_region();
    let off = bundle_bytes
        .windows(4)
        .position(|w| w == b"ULA2")
        .expect("the bundle carries its ULA2 region");
    assert_eq!(
        &bundle_bytes[off..off + region.len()],
        region,
        "the scan found the region `meta` addresses"
    );
    let mut bytes = bundle_bytes.to_vec();
    let tracks_off = u32::from_le_bytes(bytes[off + 28..off + 32].try_into().unwrap()) as usize;
    let entry_at = |index: usize| off + tracks_off + 24 * index; // `ULA2`'s track stride

    let t0 = entry_at(0);
    let n0 = u32::from_le_bytes(bytes[t0 + 4..t0 + 8].try_into().unwrap());
    bytes[t0 + 4..t0 + 8].copy_from_slice(&(n0 - 100).to_le_bytes());
    let t1 = entry_at(1);
    let s1 = u32::from_le_bytes(bytes[t1..t1 + 4].try_into().unwrap());
    bytes[t1..t1 + 4].copy_from_slice(&(s1 + 100).to_le_bytes());
    bytes[t1 + 18..t1 + 20].copy_from_slice(&100u16.to_le_bytes());

    let bundle: &'static [u8] = Box::leak(bytes.into_boxed_slice());
    let album = Album::parse(bundle).expect(
        "the doctored ALBM1 still parses: `meta` folds the table and pool, not the asset region",
    );
    let mut src = album_player::backend::uli2::Uli2Source::new(album).expect("open");
    assert_eq!(
        src.start_track(0),
        Err(SourceError::Asset(
            album_player::backend::uli2::UNALIGNED_TRACK
        )),
        "track 0 ends mid-frame, so it is refused rather than closed with track 1's opening audio"
    );
    assert_eq!(
        src.start_track(1),
        Err(SourceError::Asset(
            album_player::backend::uli2::UNALIGNED_TRACK
        )),
        "and so is the track that starts mid-frame, whose period would open on silence"
    );

    // The refusal is specific, not a blanket failure: the untouched third track still occupies whole
    // periods, still crosses the manifest, and still starts.
    src.start_track(2)
        .expect("the third track is untouched and plays");
    let mut frame = vec![0i16; 2 * FRAME_SAMPLES];
    assert_eq!(src.pull_frame(&mut frame), Ok(FRAME_SAMPLES));
}

#[test]
fn one_frame_is_the_chain_frame_and_a_short_buffer_is_refused() {
    // The buffer contract is the *chain*'s. A caller that asks for less than one chain frame gets a
    // named refusal, and the arm does not quietly produce a shorter frame to be agreeable — the
    // ring and the DMA are sized from `geometry`, and a half frame is a gap in the output.
    assert_eq!(FRAME_SAMPLES, geometry::FRAME_SAMPLES as usize);
    assert_eq!(
        FRAME_SAMPLES, M,
        "the chain frame and the codec frame are one number"
    );
    assert_eq!(geometry::ACTIVE_SHAPE.frame_samples as usize, M);
    let mut src = source();
    src.start_track(0).expect("start_track");
    let mut short = vec![0i16; 2 * FRAME_SAMPLES - 1];
    assert_eq!(
        src.pull_frame(&mut short),
        Err(SourceError::BufferTooSmall {
            have: FRAME_SAMPLES - 1,
            need: FRAME_SAMPLES,
        }),
        "a short buffer is refused, not partially filled"
    );
    let mut whole = vec![0i16; 2 * FRAME_SAMPLES];
    assert_eq!(src.pull_frame(&mut whole), Ok(FRAME_SAMPLES));
}

#[test]
fn the_adapter_streams_the_reference_decoder_s_samples_for_every_track() {
    // The centre of W3.3. Every track, in play order, through the app's seam — and beside it the
    // same container through `uli-playback` with none of the app in it. Anywhere the adapter moved,
    // dropped, duplicated, reordered or re-quantised a sample, this fails at that sample index.
    //
    // It also covers the three things a per-track container does not force anyone to think about:
    // seeking *into* a track that is not the first (track 1), seeking *backwards* to a window already
    // played (track 2), and the boundaries between them, since each track must end at exactly the
    // length the manifest declares.
    let mut src = source();
    for (track, &n_samples) in TRACK_SAMPLES.iter().enumerate() {
        let got = walk(&mut src, track);
        assert_eq!(
            got.len() / 2,
            n_samples as usize,
            "track {track} delivered {} samples per channel, not the declared {n_samples}",
            got.len() / 2
        );
        let mut reference = reference();
        if track > 0 {
            reference
                .seek_track(track)
                .expect("the reference source refused the track");
        }
        let want = walk_reference(&mut reference);
        assert_eq!(want.len(), got.len(), "track {track} length disagrees");
        for (index, (&a, &b)) in got.iter().zip(want.iter()).enumerate() {
            assert_eq!(a, b, "track {track} sample {index} differs");
        }
    }
}

#[test]
fn every_sample_the_adapter_hands_over_is_a_widened_codec_byte() {
    // Why the widening is exact rather than approximate: the app's stream is int16, the ROM's FIFO
    // byte is the high half of it (`crates/gba-playback/src/playback.rs`'s `fifo_byte` is
    // `(sample >> 8) as u8`), and the ULI2 decoder's product output is int8. So the arm puts the
    // codec byte in the high half and nothing in the low half, and the truncation the sound hardware
    // performs returns it unchanged. This checks the shape of what the arm produced — a sample with a
    // non-zero low byte would be a value no ULI2 frame can hold.
    let mut src = source();
    src.start_track(1).expect("start_track");
    let mut frame = vec![0i16; 2 * FRAME_SAMPLES];
    for _ in 0..8 {
        assert_eq!(src.pull_frame(&mut frame), Ok(FRAME_SAMPLES));
        for (index, &sample) in frame.iter().enumerate() {
            assert_eq!(
                sample & 0xff,
                0,
                "sample {index} carries a low byte the codec cannot have produced"
            );
            let byte = (sample >> 8) as i8;
            assert_eq!(i16::from(byte) << 8, sample, "the round trip is identity");
        }
    }
}

#[test]
fn the_planar_form_is_the_fifo_byte_of_the_int16_form_for_every_sample() {
    // W3.4b, "the output form": the ULI2 arm declares `PlanarBytes`, the producer plays through
    // `pull_planar`, and the claim that makes that safe is §4.2 rule 4's identity — the planar byte
    // is exactly `fifo_byte` of the int16 sample `pull_frame` hands over. Checked over every track,
    // whole, on two independently opened sources, plus the short-buffer and end-of-stream contract
    // the two forms must share.
    assert_eq!(backend::FRAME_FORM, pcm::FrameForm::PlanarBytes);
    let mut wide = source();
    let mut planar = source();
    assert_eq!(
        planar.frame_form(),
        backend::FRAME_FORM,
        "the arm's run-time answer and the producer's compile-time branch are one declaration"
    );
    let mut frame = vec![0i16; 2 * FRAME_SAMPLES];
    let mut l = vec![0u8; FRAME_SAMPLES];
    let mut r = vec![0u8; FRAME_SAMPLES];
    for track in 0..TRACK_SAMPLES.len() {
        wide.start_track(track).expect("start_track");
        planar.start_track(track).expect("start_track");
        let mut samples = 0usize;
        loop {
            let a = wide.pull_frame(&mut frame).expect("pull_frame");
            let b = planar.pull_planar(&mut l, &mut r).expect("pull_planar");
            assert_eq!(
                a, b,
                "track {track}: the two forms disagree on frame length"
            );
            if a == 0 {
                break;
            }
            for i in 0..a {
                assert_eq!(
                    (l[i], r[i]),
                    (
                        gba_playback::playback::fifo_byte(i32::from(frame[2 * i])),
                        gba_playback::playback::fifo_byte(i32::from(frame[2 * i + 1])),
                    ),
                    "track {track} sample {}: the planar byte is not the int16 sample's FIFO byte",
                    samples + i
                );
            }
            samples += a;
        }
        assert_eq!(samples as u32, TRACK_SAMPLES[track], "track {track} length");
        assert_eq!(
            planar.pull_planar(&mut l, &mut r),
            Ok(0),
            "end of stream stays end of stream"
        );
    }
    // The size contract is the same one `pull_frame` keeps: never a partial frame.
    let mut fresh = source();
    fresh.start_track(0).expect("start_track");
    let mut short = vec![0u8; FRAME_SAMPLES - 1];
    assert_eq!(
        fresh.pull_planar(&mut short, &mut r),
        Err(SourceError::BufferTooSmall {
            have: FRAME_SAMPLES - 1,
            need: FRAME_SAMPLES
        })
    );
}

#[test]
fn a_track_ends_at_its_declared_length_and_a_reseek_replays_it() {
    // Two separate refusals to be sloppy about: running past the end, and coming back. The arm does
    // not let the container auto-advance (the app owns the hand-off), so a finished track keeps
    // answering `Ok(0)`; and a track is not re-opened by a seek, so a rewind costs a seek and a
    // preroll frame, not a new decoder.
    let mut src = source();
    let first = walk(&mut src, 0);
    let mut frame = vec![0i16; 2 * FRAME_SAMPLES];
    for _ in 0..3 {
        assert_eq!(src.pull_frame(&mut frame), Ok(0), "the track is over");
    }
    assert_eq!(
        src.start_track(99),
        Err(SourceError::NoSuchTrack {
            index: 99,
            n_tracks: assets::N_TRACKS as usize,
        }),
        "past the album is a named refusal"
    );
    assert_eq!(
        src.start_sample(0),
        Err(SourceError::Unsupported(pcm::Capability::Seek)),
        "intra-track seek is Q5, deferred and named — not silently approximate"
    );

    // Back to the first track through the *same* source. Byte-identical to the first pass, so the
    // seek reset the transform and overlap state it had to and kept the tables it did not need.
    let again = walk(&mut src, 0);
    assert_eq!(
        again.len(),
        first.len(),
        "a rewind changed the track length"
    );
    for (index, (&a, &b)) in again.iter().zip(first.iter()).enumerate() {
        assert_eq!(a, b, "sample {index} differs after a rewind");
    }
}

#[test]
fn a_cold_start_restarts_the_current_track_as_the_flac_arm_does() {
    // §4.4's cold start is defined by what both arms do with it, not by a comment in one of them:
    // the FLAC arm drops its decoder and rebuilds it from the track's container, which restarts the
    // current track from its first sample. The ULI2 arm's equivalent is a re-seek — reset the
    // transform, FFT and overlap state, re-position the bit reader, decode one preroll frame — and it
    // is not a re-open, because the tables are per album and re-reading ~100 KiB of Huffman tables is
    // the part of a cold start this codec does not need.
    let mut src = source();
    let clean = walk(&mut src, 0);
    src.start_track(0).expect("start_track");
    let mut frame = vec![0i16; 2 * FRAME_SAMPLES];
    let mut after = Vec::new();
    for _ in 0..5 {
        assert_eq!(src.pull_frame(&mut frame), Ok(FRAME_SAMPLES));
        after.extend_from_slice(&frame);
    }
    src.reset_decoder_state();
    assert_eq!(src.pull_frame(&mut frame), Ok(FRAME_SAMPLES));
    after.clear();
    after.extend_from_slice(&frame);
    for _ in 1..40 {
        assert_eq!(src.pull_frame(&mut frame), Ok(FRAME_SAMPLES));
        after.extend_from_slice(&frame);
    }
    assert_eq!(
        after,
        clean[..after.len()],
        "a cold start restarted the track, and restarted it identically"
    );
}

#[test]
fn the_cost_row_is_the_measured_gate_total_at_this_chain_s_period() {
    // §10.2b: the budget is part of the seam, so the arm has to state a cost, and the row it states
    // is priced against the period *this build's* clock gives. 262,144 cycles is not typed here — it
    // is derived from the declared pair, which is the only reason the comparison means anything.
    let src = source();
    let model = src.producer_frame();
    assert_eq!(model, FrameCostModel::ULI2);
    assert_eq!(geometry::PERIOD_CYCLES, 262_144, "the ULI2 chain's period");
    // `ULI2.md:18-19` / U4's row in PLAN-OF-RECORD (the means): mean and worst over the 16,553-frame album
    // corpus, at WAITCNT 4/2 in mGBA with no UI in that arm. Rounded to permille the same way the
    // recorded percentages round (74.27 / 64.60 / 86.27 / 76.53), so this test is the arithmetic the
    // constants in `pcm.rs` are made of — with the cycles, not with the percentages.
    let period = u64::from(geometry::PERIOD_CYCLES);
    let permille = |cycles: u64| ((cycles * 1_000 + period / 2) / period) as u16;
    assert_eq!(model.decode_permille, permille(169_354), "mean decode wall");
    assert_eq!(model.work_permille, permille(200_624), "mean gate total");
    // The worst frame is the shipped image's own since W3.4b step 4 (2026-12-07): the producer
    // frame `make album-uli2-test` prints through the app's seam, not the bench's 226,152, which
    // bypasses the seam (`ALBUM-PLAYER.md` §10.2c). The replay instrument prints no mean, so the
    // two means above stay U4's.
    const IMAGE_WORST_FRAME: u64 = 236_544;
    assert_eq!(
        model.worst_frame_permille,
        permille(IMAGE_WORST_FRAME),
        "worst frame: the image's own producer frame"
    );
    assert!(
        model.worst_frame_permille < 1_000,
        "a frame that costs a whole period is not a configuration this seam can play"
    );
    assert!(
        IMAGE_WORST_FRAME < period,
        "the recorded worst frame fits the period — the margin R1b asks an album UI to fit inside"
    );

    // **The budget rule that decouples the UI track from this switchover** (ruled 2026-12-04): the
    // audio chain's worst frame must stay under 95% of the period, and everything above 95% is not
    // this arm's to spend. The image measures 90.24% (236,544 of 262,144), so the rule leaves 12,492
    // cycles (4.76 points) for whatever is drawing. U4's bench row read 86.27% and 8.71 points; it
    // bypasses the seam, which is why it no longer sets this figure. The UI track
    // (R1b) owns that remainder and is gated on its own arm; what this leg makes non-negotiable is the
    // half of the contract this arm controls: the chain does not creep into the UI's 5%.
    //
    // Why a budget split is enough, given the failure that R1b actually measured: the coupling that
    // breaks audio is not average spend, it is a *single long pass* delaying the feeder (the lossy
    // player's 1 Hz redraw cost 104 late re-arms of 16,553 periods on hardware). That is caught by the
    // late/underrun ledger on whichever arm draws, not by this percentage — so the percentage can be a
    // static contract and the ledger the dynamic one. The same player measured 94.52–95.89% worst on
    // hardware with its text UI, which is why 95% is the line this row names rather than a rounder
    // number: it is where a working ULI2 UI has actually been seen to sit.
    assert!(
        model.worst_frame_permille <= 950,
        "the ULI2 chain's worst frame is {} permille of the period; the budget rule for a UI track \
         running beside it is <= 950, and this row is the arm that has to keep it",
        model.worst_frame_permille
    );
    let ui_share_cycles = period * 5 / 100;
    assert_eq!(ui_share_cycles, 13_107, "5% of one ULI2 period");
    assert!(
        IMAGE_WORST_FRAME + ui_share_cycles < period,
        "the recorded worst frame plus the UI track's 5% has to fit one period"
    );
}

#[test]
fn the_stream_fold_the_product_instrument_computes_is_the_generated_pin() {
    // The `EXPECTED_INT8` half of `assets::ULI2_DECODE_PINS`. It is generated by
    // `crates/uli-lite/examples/gen_album_pin` off the encoded bytes and folded on the ROM by
    // `examples/uli_bench`; W3.5 folds it on hardware. Folding it here, host-side, by decoding, is
    // the W3.3 leg: it says the pin is a property of these bytes and this decoder, so a ROM that
    // folded something else is reporting a different decode, not a different checksum. Frame 0 is the
    // preroll and is part of the fold — that is the instrument's definition, restated from the
    // generator rather than imported.
    let uli = container();
    let state: &'static mut uli_lite::DecoderState =
        Box::leak(Box::new(uli_lite::DecoderState::new()));
    let mut decoder = uli_lite::Decoder::new(uli, state).expect("tables");
    let mut l = [0i8; M];
    let mut r = [0i8; M];
    let mut all: u32 = 2_166_136_261;
    for frame in 0..uli.n_frames() {
        decoder
            .decode_frame(&mut l, &mut r, None, None)
            .unwrap_or_else(|err| panic!("frame {frame}: {err:?}"));
        let mut h: u32 = 2_166_136_261;
        for v in l.iter().chain(r.iter()) {
            h ^= u32::from(*v as u8);
            h = h.wrapping_mul(16_777_619);
        }
        for byte in h.to_le_bytes() {
            all ^= u32::from(byte);
            all = all.wrapping_mul(16_777_619);
        }
    }
    for (index, pin) in assets::ULI2_DECODE_PINS.iter().enumerate() {
        assert_eq!(pin[0], uli.n_frames(), "pin {index} frame count");
        assert_eq!(pin[0], assets::TRACKS[index].frames, "pin vs the module");
        assert_eq!(
            pin[1], all,
            "pin {index} EXPECTED_INT8 is not what this decoder folds from these bytes"
        );
    }
}

#[test]
fn every_track_folds_to_the_bake_s_content_pins_through_the_app_seam() {
    // The pins the ROM's `deep-audit` proof compares against: `fnv_pcm` over the int16 the seam
    // hands over, and the two FIFO byte folds over `convert_frame`'s output, per track. The bake
    // generates them from `uli-playback`'s source over the reference decoder; this leg recomputes
    // them through the **app's** adapter (`walk`, the same `start_track` + `pull_frame` the proof
    // drives), so the bake's numbers are a property of the app's playback path, not only of the
    // tool that wrote them. The proof on the ROM then adds the one claim the host cannot make: the
    // ARM decoder produces the same bytes.
    use gba_playback::checksum::{Fnv1a64, fold_i16le_stereo};
    use gba_playback::playback::{convert_frame, fold_bytes};

    let mut src = source();
    for (index, pin) in assets::TRACKS.iter().enumerate() {
        let samples = walk(&mut src, index);
        let n = samples.len() / 2;
        assert_eq!(n as u64, pin.samples, "track {index}: sample count");
        let left: Vec<i32> = samples.iter().step_by(2).map(|&s| i32::from(s)).collect();
        let right: Vec<i32> = samples
            .iter()
            .skip(1)
            .step_by(2)
            .map(|&s| i32::from(s))
            .collect();
        let mut pcm = Fnv1a64::new();
        fold_i16le_stereo(&mut pcm, &left, &right).expect("inside the int16 profile");
        assert_eq!(pcm.finish(), pin.fnv_pcm, "track {index}: fnv_pcm");
        let mut bytes_l = vec![0u8; n];
        let mut bytes_r = vec![0u8; n];
        convert_frame(&left, &right, &mut bytes_l, &mut bytes_r).expect("inside the int16 profile");
        let (mut fifo_l, mut fifo_r) = (Fnv1a64::new(), Fnv1a64::new());
        fold_bytes(&mut fifo_l, &mut fifo_r, &bytes_l, &bytes_r);
        assert_eq!(fifo_l.finish(), pin.fnv_fifo_l, "track {index}: fnv_fifo_l");
        assert_eq!(fifo_r.finish(), pin.fnv_fifo_r, "track {index}: fnv_fifo_r");
    }
}
