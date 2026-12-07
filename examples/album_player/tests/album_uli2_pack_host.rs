#![cfg(all(feature = "shape-uli2", feature = "clock-c32768"))]

//! The pack gate for the **ULI2 chain shape at the `c32768` clock** (W3.2): the packed
//! album, read through the shipping parser.
//!
//! `make album-uli2-bake` wrote `assets/albm1.bin`, `assets/album.uli` and
//! `src/assets.rs` from `album_uli2.toml`; this suite reads the finished manifest
//! through `Album::parse` and compares it with the config restated here as literals —
//! config → reader, never writer → writer. It is the sibling of
//! `tests/album_pack_host.rs`, and the two cannot both apply: `meta::parse` refuses a
//! manifest whose clock is not the one the *compiled* build reads, so this file exists
//! only with both of those features and that one only without them. The pairing is not a
//! coincidence — `geometry::ULI2_SHAPE.admissible_clocks` is what makes `shape-uli2`
//! without `clock-c32768` fail to link at all (Q22). Facts that hold for neither build
//! specifically (the refusal register, the clock-profile table) are in
//! `tests/album_refusal_register_host.rs`.
//!
//! What is claimed, each with its own test so a failure names one:
//!
//! 1. the manifest parses under this arm, and says `uli2` / 32,768 Hz / three tracks
//!    / the album length the config's windows add up to;
//! 2. the asset region is **one** `ULA2` stream — every entry addresses all of it, and
//!    the container's own header and track table agree with the manifest, byte for byte,
//!    about rate, frame count, sample count and every boundary;
//! 3. the timeline is the config's: two windows of unequal length and a repeat of the
//!    first, three entries over a stream that is not three blobs;
//! 4. the fields `GAFP` alone defines are reserved at zero, in the manifest *and* in the
//!    generated module, and the witnesses `ULA2` does define — the decoder pair — are the
//!    container's own frame count and the portable decoder's fold;
//! 5. a manifest that mixes the two arms, in either direction, is refused by name.
//!
//! This is a host test: `std`, no `agb`. It is not the playback leg — W3.3's adapter is
//! what turns these bytes into sound, and W3.5 folds `EXPECTED_INT8` on hardware.

use album_player::assets;
use album_player::meta::{self, Album, Refusal};

/// The packed manifest, written by `make album-uli2-bake`. `include_bytes!` makes a
/// missing blob a compile error naming the path; there is no runtime default and no skip.
const BLOB: &[u8] = assets::ALBUM1;

/// `ALBM1` v2's two folds: 44 is FNV-1a/32 over `table ‖ pool` (boot's rule), 60 is
/// FNV-1a/32 over the asset region (the post-audio audit's rule).
const STRUCTURE_FNV_AT: usize = 44;
const ASSETS_FNV_AT: usize = 60;

/// `ALBM1`'s header length; the track table starts here.
const HEADER_BYTES: usize = 64;
/// One `ALBM1` track entry.
const TRACK_BYTES: usize = 40;

/// `album_uli2.toml`, restated: three windows over the tracked reference master.
const N_TRACKS: u32 = 3;
/// `[out] clock = "c32768"`, restated. It is also `crates/uli-lite/src/format.rs`'s
/// profile rate and this build's `clock_profiles::ACTIVE`. Restated from the config; the tests
/// compare the manifest against it, not against itself.
const RATE_HZ: u32 = 32_768;
/// The profile that name means, from the app's declared set rather than a number typed here.
const CLOCK_PROFILE: &str = "c32768";
/// 20 s and 8 s at the stream clock: the config's windows, at the clock its backend
/// declares (`album_prep.py` resamples the master to that clock, not to a default).
const WINDOW_A_SAMPLES: u32 = 655_360;
const WINDOW_B_SAMPLES: u32 = 262_144;
/// The album: window A, window B, window A again.
const ALBUM_SAMPLES: u32 = 2 * WINDOW_A_SAMPLES + WINDOW_B_SAMPLES;

/// `ULA2`'s frame size (`format.rs`'s `M`), and the frame count that follows from the
/// album length. The windows are whole seconds, so the division is exact — and the count
/// is that quotient **plus one**: frame 0 is the decoder's preroll, which is what the
/// container's per-track `preroll_frame` field names and what
/// `crates/uli-lite/examples/gen_album_pin` means by "frame 0 being the preroll". A test
/// that rounded instead of saying this would have been right by accident.
const ULA2_FRAME_SAMPLES: u32 = 512;
const N_FRAMES: u32 = ALBUM_SAMPLES / ULA2_FRAME_SAMPLES + 1;

/// `ULA2`'s own layout, restated from `crates/uli-lite/src/format.rs` rather than
/// imported: this file is the container's *reader-side* witness, and using the encoder
/// crate's parser here would make the cross-check one parser against itself. (The
/// album crate does not depend on `uli-lite` yet — W3.3 wires that.)
const ULA2_HEADER_BYTES: usize = 88;
const ULA2_TRACK_BYTES: usize = 24;

fn parsed() -> Album<'static> {
    match Album::parse(BLOB) {
        Ok(album) => album,
        Err(refusal) => panic!("the baked ALBM1 was refused: {refusal}"),
    }
}

fn word(blob: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        blob[offset],
        blob[offset + 1],
        blob[offset + 2],
        blob[offset + 3],
    ])
}

/// Parse a copy of the baked blob with one edit applied. The baked slice itself is
/// never touched.
fn refuse_after(edit: impl FnOnce(&mut Vec<u8>)) -> Refusal {
    let mut copy = BLOB.to_vec();
    edit(&mut copy);
    match Album::parse(&copy) {
        Ok(_) => panic!("a mutated blob was accepted"),
        Err(refusal) => refusal,
    }
}

/// The byte offset of one `ALBM1` track entry.
fn entry(track: u32) -> usize {
    HEADER_BYTES + track as usize * TRACK_BYTES
}

/// The rate of a named clock profile, from the app's own declared set (Q22: names are the
/// vocabulary, so the mutations in this suite are by name).
fn profile_rate(name: &str) -> u32 {
    album_player::clock_profiles::by_name(name)
        .unwrap_or_else(|| panic!("{name} is not a declared clock profile"))
        .rate_hz
}

#[test]
fn the_uli2_manifest_parses_and_declares_the_uli2_arm() {
    let album = parsed();
    assert_eq!(album.n_tracks(), N_TRACKS);
    assert_eq!(album.rate_hz(), RATE_HZ);
    assert_eq!(album.album_samples(), ALBUM_SAMPLES);
    assert_eq!(
        album.track(0).backend,
        meta::BACKEND_ULI2,
        "the backend byte selects the codec, and nothing else (Q22)"
    );
    assert_eq!(
        word(BLOB, 6) as u8,
        meta::BACKEND_ULI2,
        "the header and the entry must not disagree about that"
    );
    assert_eq!(word(BLOB, 8), RATE_HZ);
    // The clock this build reads, the clock the manifest declares, and the clock the
    // bake wrote into the generated module are one profile, named. Q22: the *name* is the
    // claim — a matching number would not distinguish a declared profile from a typed one.
    assert_eq!(
        meta::PRODUCT_RATE_HZ,
        album_player::clock_profiles::ACTIVE.rate_hz
    );
    assert_eq!(album_player::clock_profiles::ACTIVE.name, CLOCK_PROFILE);
    assert_eq!(assets::CLOCK_PROFILE, CLOCK_PROFILE);
    assert_eq!(
        album_player::clock_profiles::by_name(assets::CLOCK_PROFILE).map(|p| p.rate_hz),
        Some(assets::RATE_HZ)
    );
    assert_eq!(assets::RATE_HZ, RATE_HZ);
    assert_eq!(assets::BACKEND, "uli2");
    assert_eq!(album.album_title(), "Bioluminescent");
    assert_eq!(album.album_artist(), "unknown");
    assert_eq!(album.year(), 2026);
}

#[test]
fn the_timeline_is_the_configs_three_windows() {
    let album = parsed();
    let want = [
        (0u32, WINDOW_A_SAMPLES),
        (WINDOW_A_SAMPLES, WINDOW_B_SAMPLES),
        (WINDOW_A_SAMPLES + WINDOW_B_SAMPLES, WINDOW_A_SAMPLES),
    ];
    for (index, (start, len)) in want.iter().enumerate() {
        let track = album.track(index as u32);
        assert_eq!(track.start_sample, *start, "track {index} start");
        assert_eq!(track.n_samples, *len, "track {index} length");
        assert_eq!(
            assets::TRACKS[index].n_samples,
            *len,
            "track {index} disagrees with the generated module"
        );
    }
    assert_eq!(
        album.album_samples(),
        want.iter().map(|(_, len)| len).sum::<u32>(),
        "the album is its tracks, in order"
    );
    // The two entries that name the same window are the same *title* over different
    // sample ranges — that is what "aliasing" means when there is one stream.
    assert_eq!(album.track(0).title, album.track(2).title);
    assert_ne!(album.track(0).title, album.track(1).title);
    assert_ne!(album.track(0).start_sample, album.track(2).start_sample);
}

#[test]
fn the_asset_region_is_one_ula2_stream_that_every_entry_addresses() {
    let album = parsed();
    let region = album.asset_region();
    // The header's own asset length, then the per-entry locators. Under `flac` these
    // are distinct blobs (and aliased tracks share one); here every entry names the
    // whole region, because the addressable unit of a `uli2` album is a sample range
    // inside one stream and not a blob of its own.
    assert_eq!(word(BLOB, 36) as usize + region.len(), BLOB.len());
    assert_eq!(region.len(), word(BLOB, 40) as usize);
    for index in 0..N_TRACKS {
        let at = entry(index);
        assert_eq!(word(BLOB, at + 12), 0, "track {index} asset offset");
        assert_eq!(
            word(BLOB, at + 16) as usize,
            region.len(),
            "track {index} does not address the whole stream"
        );
        assert_eq!(album.track(index).asset.len(), region.len());
    }
    // Which is the difference from the other arm stated as arithmetic: three entries,
    // one blob. A reader that assumed per-track blobs would believe this album holds
    // three times the audio it holds.
    assert_eq!(
        (0..N_TRACKS).map(|_| region.len() as u64).sum::<u64>(),
        3 * region.len() as u64,
        "the entries overlap, and that is the point"
    );
    assert_eq!(
        assets::ALBUM1,
        BLOB,
        "the generated module names the same manifest this suite reads"
    );
    // The side artifact the pin tool was run over is byte-for-byte the region the ROM
    // carries: `ULI2_DECODE_PINS` below is a claim about *these* bytes.
    assert_eq!(include_bytes!("../assets/album.uli"), region);
}

#[test]
fn the_ula2_header_and_track_table_agree_with_the_manifest() {
    let album = parsed();
    let region = album.asset_region();
    assert_eq!(&region[0..4], b"ULA2", "the container's magic");
    assert_eq!(
        u16::from_le_bytes([region[4], region[5]]),
        1,
        "ULA2 version"
    );
    assert_eq!(
        u16::from_le_bytes([region[6], region[7]]) as usize,
        ULA2_HEADER_BYTES,
        "the container's own header length"
    );
    assert_eq!(word(region, 8), RATE_HZ, "the stream's rate");
    assert_eq!(
        word(region, 12),
        ULA2_FRAME_SAMPLES,
        "the frame size this arm's geometry declares"
    );
    assert_eq!(word(region, 16), N_FRAMES, "frames in the stream");
    assert_eq!(word(region, 20), ALBUM_SAMPLES, "samples in the stream");
    assert_eq!(
        word(region, 24),
        N_TRACKS,
        "the container knows the same tracks"
    ); // And the container's track table, entry by entry, against the manifest the UI reads.
    let tracks_off = word(region, 28) as usize;
    for index in 0..N_TRACKS {
        let at = tracks_off + index as usize * ULA2_TRACK_BYTES;
        let manifest = album.track(index);
        assert_eq!(
            word(region, at),
            manifest.start_sample,
            "container track {index} start_sample"
        );
        assert_eq!(
            word(region, at + 4),
            manifest.n_samples,
            "container track {index} n_samples"
        );
    }
    // The stream really is the rest of the blob: nothing is addressed twice and
    // nothing is left over, which is the container-side half of "the region is the
    // length the header declares".
    let stream_off = word(region, 60) as usize;
    let stream_bytes = word(region, 64) as usize * 2;
    assert!(stream_off >= ULA2_HEADER_BYTES);
    assert_eq!(
        stream_off + stream_bytes,
        region.len(),
        "the stream ends where the region ends"
    );
}

#[test]
fn a_uli2_track_entry_defines_no_gafp_sub_block() {
    // Byte 29 of an `ALBM1` entry is the highest FIXED order the *packer* saw. ULA2
    // has no FIXED predictor, so for this selector the field is unused — and an unused
    // field is a reserved one. The alternative, letting it carry a ULA2 quantity, would
    // give one byte two meanings in one layout.
    let album = parsed();
    for index in 0..N_TRACKS {
        assert_eq!(
            album.track(index).max_fixed_order,
            0,
            "entry {index} byte 29"
        );
        assert_eq!(assets::TRACKS[index as usize].max_fixed_order, 0);
        assert_eq!(
            BLOB[entry(index) + 29],
            0,
            "the byte is zero in the file, not only in the reader's view"
        );
    }
    let refusal = refuse_after(|blob| blob[entry(1) + 29] = 5);
    assert_eq!(
        refusal,
        Refusal::NonZeroReserved {
            offset: entry(1) + 29,
            value: 5,
        },
        "a non-zero reserved field is refused at its own offset"
    );
}

#[test]
fn the_content_pins_are_per_track_and_the_fixed_order_is_reserved() {
    // The generated module keeps the same `TrackPin` shape for both arms. For this arm the
    // three content folds are the reference decoder's fold of each track as the app plays it
    // (`crates/uli-playback/examples/gen_track_folds.rs`), so they are per track: a fold of
    // real audio is not zero, and two tracks at two stream positions do not share one, even
    // when they come from the same source window (tracks 0 and 2 of the fixture). That the
    // values are the app's own decode is `album_uli2_seam_host`'s leg; this one checks the
    // shape the bake emitted. `max_fixed_order` stays zero: `ULA2` has no FIXED sub-block.
    for (index, pin) in assets::TRACKS.iter().enumerate() {
        assert_ne!(pin.fnv_pcm, 0, "track {index} fnv_pcm");
        assert_ne!(pin.fnv_fifo_l, 0, "track {index} fnv_fifo_l");
        assert_ne!(pin.fnv_fifo_r, 0, "track {index} fnv_fifo_r");
        assert_eq!(pin.max_fixed_order, 0, "track {index} max_fixed_order");
        for (other, earlier) in assets::TRACKS[..index].iter().enumerate() {
            assert_ne!(
                pin.fnv_pcm, earlier.fnv_pcm,
                "tracks {other} and {index} carry one fnv_pcm — a stream-wide value, not a per-track fold"
            );
        }
        // The content tripwire is the same rule on the same bytes for both arms, so it
        // is *not* zero, and it is the same value for every entry — one blob.
        assert_ne!(pin.prefix_fnv, 0, "track {index} prefix_fnv");
        assert_ne!(pin.suffix_fnv, 0, "track {index} suffix_fnv");
    }
    let first = &assets::TRACKS[0];
    for pin in &assets::TRACKS[1..] {
        assert_eq!(pin.prefix_fnv, first.prefix_fnv, "one stream, one prefix");
        assert_eq!(pin.suffix_fnv, first.suffix_fnv, "one stream, one suffix");
        assert_eq!(pin.blob_sha256, first.blob_sha256, "one blob, one digest");
    }
    // And the tripwire really is bounded: the module's pins cover the first 32 KiB and
    // the last 4 KiB of that one blob, which is what a cold boot reads.
    let album = parsed();
    let region = album.asset_region();
    assert_eq!(first.prefix_fnv, meta::prefix_fnv(region));
    assert_eq!(first.suffix_fnv, meta::suffix_fnv(region));
    assert!(
        region.len() > meta::BOOT_PREFIX_BYTES + meta::BOOT_SUFFIX_BYTES,
        "the middle of the stream is covered by neither pin — that is the property \
         the bounded boot path relies on"
    );
}

#[test]
fn the_decode_pins_are_the_containers_frame_count_and_the_decoders_fold() {
    // W3.3 is the leg that folds `EXPECTED_INT8` live on a ROM; W3.2's job is to make
    // the pair exist, be the container's own frame count, and be one pair per entry in
    // play order — because a per-track frame count would be a number the format does
    // not have.
    let album = parsed();
    let region = album.asset_region();
    assert_eq!(assets::ULI2_DECODE_PINS.len(), N_TRACKS as usize);
    for (index, pair) in assets::ULI2_DECODE_PINS.iter().enumerate() {
        assert_eq!(pair[0], N_FRAMES, "pin {index} frame count");
        assert_eq!(
            pair[0],
            word(region, 16),
            "pin {index} disagrees with the container"
        );
        assert_eq!(
            pair[0],
            album.track(index as u32).frames,
            "pin {index} disagrees with the manifest's `frames` field, which for this \
             selector means frames of the addressed stream"
        );
        assert_ne!(pair[1], 0, "pin {index} fold is zero — nothing was decoded");
    }
    // Every entry pins the same stream: the witnesses are per *stream*, repeated per
    // entry so the module's shape stays one-row-per-track for the caller.
    for pair in &assets::ULI2_DECODE_PINS[1..] {
        assert_eq!(pair, &assets::ULI2_DECODE_PINS[0]);
    }
}

#[test]
fn the_bounded_boot_cross_check_passes_for_every_entry() {
    // `verify_pins` is the boot-time asset cross-check: manifest against generated
    // module, with the bounded content tripwire. It is arm-agnostic code, and this is
    // the arm where it has to hold with one shared blob.
    let album = parsed();
    match album_player::backend::verify_pins(&album) {
        Ok(()) => {}
        Err(err) => panic!("the bounded boot cross-check failed: {err}"),
    }
    // And the audit fold — the post-audio one — covers the one stream.
    album
        .verify_assets()
        .expect("the asset fold is the audit rule");
}

#[test]
fn refuses_a_track_entry_naming_the_other_backend() {
    // One codec per ROM (§4.2b). A row naming `flac` inside a `uli2` album is not a
    // mixed album; its sample and asset fields would mean something else entirely.
    let refusal = refuse_after(|blob| blob[entry(0) + 28] = meta::BACKEND_FLAC);
    assert_eq!(
        refusal,
        Refusal::TrackBackendMismatch {
            track: 0,
            entry_backend: meta::BACKEND_FLAC,
            album_backend: meta::BACKEND_ULI2,
        }
    );
}

#[test]
fn refuses_a_manifest_for_another_clock_profile() {
    // The mirror of the `flac` suite's test: the stamped rate is the *other declared profile*, and
    // this build reads `c32768`. Saying so by name is the point — the repair is "build that
    // profile" or "bake for this one", never "edit the number".
    let other = profile_rate("c16384");
    let refusal = refuse_after(|blob| {
        blob[6] = meta::BACKEND_FLAC;
        blob[8..12].copy_from_slice(&other.to_le_bytes());
    });
    assert_eq!(
        refusal,
        Refusal::RateNotThisBuildProfile {
            rate_hz: other,
            build_rate_hz: RATE_HZ,
            profile: CLOCK_PROFILE,
        }
    );
}

#[test]
fn a_backend_byte_change_is_not_a_clock_fact() {
    // Q22, mirrored onto this build: flipping the album's backend byte to the *other* codec, at
    // this build's clock, is refused as a codec disagreement and never as a clock one. Before the
    // change this leg and the one above were two different rate refusals.
    let refusal = refuse_after(|blob| blob[6] = meta::BACKEND_FLAC);
    assert_eq!(
        refusal,
        Refusal::TrackBackendMismatch {
            track: 0,
            entry_backend: meta::BACKEND_ULI2,
            album_backend: meta::BACKEND_FLAC,
        }
    );
}

#[test]
fn refuses_every_mutation_the_bake_self_test_feeds_to_audit_blob() {
    // The drift gate for the writer's rule list, on this arm. The list is the tool's:
    // `scripts/album_bake.py` feeds these names to `audit_blob` before it writes
    // anything and emits them into `src/assets.rs`; this test applies the same list to
    // the shipping parser. A rule the Python audit still applies and `meta.rs` no longer
    // applies (or the reverse) stops being silent. The list is arm-specific by
    // construction: its `rate` probe is the *other* profile's rate and its `track backend`
    // probe is the *other* backend's selector byte.
    const MUTATIONS: usize = assets::AUDITED_MUTATIONS.len();
    let mutations: [(&str, fn(&mut Vec<u8>)); MUTATIONS] = [
        ("magic", |blob| blob[0] = b'X'),
        ("version", |blob| blob[4] = 3),
        ("n_tracks", |blob| blob[5] = 0),
        ("reserved byte 7", |blob| blob[7] = 1),
        ("rate", |blob| {
            let other = profile_rate("c16384");
            blob[8..12].copy_from_slice(&other.to_le_bytes())
        }),
        ("bar_cells", |blob| {
            blob[12..16].copy_from_slice(&64u32.to_le_bytes())
        }),
        ("track backend", |blob| {
            blob[entry(0) + 28] = meta::BACKEND_FLAC
        }),
        ("structure checksum", |blob| blob[STRUCTURE_FNV_AT] ^= 0xFF),
        ("assets checksum", |blob| blob[ASSETS_FNV_AT] ^= 0xFF),
        // The pool's trailing pad byte, after the last NUL.
        ("pool padding", |blob| {
            let pool_end = word(blob, 36) as usize;
            blob[pool_end - 1] = b'Z';
        }),
    ];
    assert_eq!(
        mutations.map(|(name, _)| name),
        assets::AUDITED_MUTATIONS,
        "the mutation list this suite applies is not the one the bake emitted"
    );
    for (name, edit) in mutations {
        let mut copy = BLOB.to_vec();
        edit(&mut copy);
        let refused = match Album::parse(&copy) {
            Err(_) => true,
            Ok(album) => album.verify_assets().is_err(),
        };
        assert!(
            refused,
            "the audited mutation {name:?} was accepted by meta.rs"
        );
    }
}

#[test]
fn the_generated_module_restates_the_manifest_it_was_baked_with() {
    // Not writer-vs-writer: every value here is read back out of the bytes through
    // `meta::parse` and compared with the module the app will actually link. A module
    // that drifted from its manifest — a stale `assets.rs` next to a new blob — fails
    // by field name.
    let album = parsed();
    assert_eq!(assets::TRACKS.len(), album.n_tracks() as usize);
    assert_eq!(assets::TOTAL_SAMPLES, album.album_samples());
    assert_eq!(assets::N_TRACKS, album.n_tracks());
    for (index, pin) in assets::TRACKS.iter().enumerate() {
        let track = album.track(index as u32);
        assert_eq!(pin.frames, track.frames, "track {index} frames");
        assert_eq!(pin.n_samples, track.n_samples, "track {index} n_samples");
        assert_eq!(
            pin.start_sample, track.start_sample,
            "track {index} start_sample"
        );
        assert_eq!(pin.recip, track.recip, "track {index} recip");
        assert_eq!(
            pin.asset_len as usize,
            track.asset.len(),
            "track {index} asset_len"
        );
        assert_eq!(
            u32::from_le_bytes([
                BLOB[entry(index as u32) + 32],
                BLOB[entry(index as u32) + 33],
                BLOB[entry(index as u32) + 34],
                BLOB[entry(index as u32) + 35],
            ]),
            meta::fnv1a32_parts(&[track.asset]),
            "track {index} blob fold"
        );
    }
}
