//! The ULI2 backend — W3.3, and **the second place in the app that names a codec crate**.
//!
//! It is the sibling of [`super::flac`], not a variant of it: same [`PcmSource`], same rule that
//! nothing above `src/backend/` may name a codec (§4.2 rule 2). What differs is which container the
//! track table lives in. `GAFP` puts one packed blob per track and the manifest is the only track
//! list; `ULA2` is **one stream for the whole album** with its own track table, seek table and
//! titles inside it. This module reads the manifest, and hands the container to
//! `uli-playback`'s [`UliSource`], which is the adapter the ULI2 product player already uses — so
//! the prerell frame, the `skip` at a track that does not start on a frame boundary, and the seek
//! table are handled by the same code that is measured on hardware, not by a second implementation
//! of them here.
//!
//! ```text
//! open      Album::parse (ALBM1) → the asset region's ULA2 magic → the container's own
//!           profile check (uli_lite::Album::parse refuses a stream no FormatProfile describes)
//! track     UliSource::seek_track — decodes the preroll, reports the samples to drop
//! frame     UliSource::pull → planar int8 ×512 → interleaved int16 (see "Why int8, widened")
//! cost      FrameCostModel::ULI2 — the U4 gate row, at the 262,144-cycle period
//! ```
//!
//! ## Why the app's track, not the container's
//!
//! [`UliSource`] will advance itself from one track to the next. This adapter does not let it: the
//! app's contract (§4.2, and §4.4's hand-off) is *one track per* [`PcmSource::start_track`], and a
//! source that moved on between two pulls would be delivering samples for a track the session clock
//! has not been told about. So the adapter stops at the `end_of_track` the stamp reports and returns
//! [`Ok(0)`](PcmSource::pull_frame), exactly as the FLAC arm does when a track's blob runs out. The
//! auto-advance stays unused — it is a capability of the seam, not a behaviour this arm adopts.
//!
//! ## Why int8, widened
//!
//! The decoder's product path is int8 (`crates/uli-lite-gba/src/decoder.rs`'s fused output, and
//! `uli_player` pushes those bytes straight to the FIFO); the app's stream is interleaved int16.
//! The adapter widens with `<< 8` and nothing else, which is exact rather than approximate: the
//! rule the ROM uses to turn a sample into a FIFO byte is `>> 8`
//! ([`gba_playback::playback::fifo_byte`]), so `(b << 8) >> 8 == b` for every `b` the decoder can
//! emit. Nothing is quantised away that the ULI2 arm ever had. Choosing *not* to ask the decoder
//! for its 16-bit output (`Frame::l16 = None`) is the same choice `uli_player` makes — that field
//! is the pre-DAC path, and the GBA's DAC is 8-bit.
//!
//! ## What this module does *not* decide
//!
//! No clock and no chain. `rate_hz()` reports what the **manifest** declares, the frame size comes
//! from the chain shape this build compiled ([`crate::geometry`]), and the pairing of the two with
//! *this* codec is decided once, at compile time, in [`super`] — see `Q22` there. Nothing here asks
//! a codec what rate it wants.

use crate::clock_profiles::ClockProfile;
use crate::geometry;
use crate::meta::Album;
use crate::pcm::{AlbumMeta, Capability, FrameCostModel, PcmSource, SourceError, TrackMeta};

use uli_lite::format::{self, M};
use uli_playback::source::{Frame, UliSource};

/// The seam's own trait: `pull`, `seek_track`, `track_samples`. Named `as _` because it shares its
/// name with the app's [`PcmSource`], and both are in play in this module — one layer down and one
/// layer up.
use uli_playback::source::PcmSource as _;

/// Whether `uli-lite`, the codec this arm links, names a stream at `clock`'s rate with frames of
/// `frame_samples` samples.
///
/// The same shape as [`super::flac::codec_admits`], and the same rule: **a query about a declared
/// configuration, never a function that hands a caller a rate**. `crates/uli-lite/src/format.rs`
/// keeps the set ([`format::PROFILES`]); `format::admits_stream` searches it; and
/// `uli_lite::Album::parse` applies that very search to a container's header, which is why the two
/// answers cannot disagree.
pub const fn codec_admits(clock: &ClockProfile, frame_samples: u32) -> bool {
    format::admits_stream(clock.rate_hz, frame_samples)
}

/// The same pair of witnesses as the FLAC arm's, with the polarities of this codec: the profile
/// `crates/uli-lite/src/format.rs` declares is 32,768 Hz at a 512-sample hop, and no profile of
/// this crate has ever described 16,384 Hz or a 2,048-sample frame. Pinned here, where the codec is
/// named, so the guard in [`super`] is never guarding a query that answers `true` for everything.
const _: () = assert!(codec_admits(
    &crate::clock_profiles::C32768,
    geometry::ULI2_SHAPE.frame_samples
));
const _: () = assert!(!codec_admits(
    &crate::clock_profiles::C16384,
    geometry::FLAC_SHAPE.frame_samples
));
const _: () = assert!(!codec_admits(
    &crate::clock_profiles::C32768,
    geometry::FLAC_SHAPE.frame_samples
));

/// The decoder this build links.
///
/// `GbaDecoder` is the product path — the ARM-mode hot path whose numbers `FrameCostModel::ULI2`
/// carries — and it is an arm-only crate, exactly like `flac-lite-gba`'s kernel. A host build links
/// `uli_lite::Decoder`, the bit-exact reference: the seam's transparency (`tests/
/// album_uli2_seam_host.rs`) is then a claim about the bytes and the container, and
/// `uli-lite-gba`'s own `tests/product_twin.rs` is what claims the two decoders agree frame for
/// frame. That split is the same one `super::flac::decode_one` draws, for the same reason.
#[cfg(target_arch = "arm")]
type Decoder<'a> = uli_lite_gba::GbaDecoder<'a, 'static>;

/// [`Decoder`]'s host arm.
#[cfg(not(target_arch = "arm"))]
type Decoder<'a> = uli_lite::Decoder<'a, 'static>;

/// The ULI2 arm's [`PcmSource`].
pub struct Uli2Source {
    /// The `ALBM1` manifest: the track list, the titles and the positions (§4.3). The container's
    /// own table is never used for anything the manifest also states.
    album: Album<'static>,
    /// Built at the first [`PcmSource::start_track`] — opening an album must not pay for a track
    /// nobody asked for, and building this one decodes a preroll frame.
    source: Option<UliSource<'static, Decoder<'static>>>,
    /// Decode scratch: the decoder's own frame, planar int8. Owned once, never reallocated.
    left: [i8; M],
    right: [i8; M],
    /// The track this source is positioned on, as the app named it.
    track: usize,
    /// End of the current track (`end_of_track`), so the next pull says `Ok(0)`.
    eos: bool,
    /// A cold start was asked for: the next pull re-seeks to the current track's first sample.
    resync: bool,
}

/// The decoder's tables and buffers, owned by the platform that has opinions about where they live.
#[cfg(target_arch = "arm")]
struct PlatformState {
    tables: &'static mut uli_lite::CodeTables,
    class: &'static mut uli_lite_gba::ClassTables,
    hot: &'static mut uli_lite_gba::HotState,
}

#[cfg(target_arch = "arm")]
impl PlatformState {
    /// The same three statics `examples/uli_player/src/main.rs:132-142` places, with the same
    /// placement and the same reason: ~100 KiB of Huffman tables in EWRAM, the 560 B of per-class
    /// tables and the hot transform buffers in IWRAM (the split is measured at −897 mean cycles in
    /// `crates/uli-lite-gba/src/decoder.rs`'s own docs). **One decoder state per image**, as in that
    /// player: `get` is called once per album open, and a build holding two live `UliSource`s would
    /// alias these statics. `backend::Source` is one value, and this arm never replaces one once it
    /// exists (a cold start re-seeks — see [`PcmSource::reset_decoder_state`]).
    ///
    /// `unsafe` for the statics only, on the arm that is allowed to use it (`src/lib.rs` forbids
    /// unsafe on the host). The borrow is `'static` because the storage is a static.
    fn get() -> Self {
        Self {
            // SAFETY: single-threaded, no other borrower of these statics — this type is the only
            // way any of them is reached in this crate, and `Uli2Source` is constructed once.
            tables: unsafe { &mut *core::ptr::addr_of_mut!(TABLES) },
            // SAFETY: as above.
            class: unsafe { &mut *core::ptr::addr_of_mut!(CLASS) },
            // SAFETY: as above.
            hot: unsafe { &mut *core::ptr::addr_of_mut!(HOT) },
        }
    }
}

#[cfg(target_arch = "arm")]
#[unsafe(link_section = ".ewram")]
static mut TABLES: uli_lite::CodeTables = uli_lite::CodeTables::new();
#[cfg(target_arch = "arm")]
#[unsafe(link_section = ".iwram")]
static mut CLASS: uli_lite_gba::ClassTables = uli_lite_gba::ClassTables::new();
#[cfg(target_arch = "arm")]
#[unsafe(link_section = ".iwram")]
static mut HOT: uli_lite_gba::HotState = uli_lite_gba::HotState::new();

/// The reference decoder's state, for the host arm.
#[cfg(not(target_arch = "arm"))]
struct PlatformState(&'static mut uli_lite::DecoderState);

#[cfg(not(target_arch = "arm"))]
impl PlatformState {
    /// Leaked, because the reference decoder borrows it for its whole life and a host build may not
    /// use `unsafe` to put it in a static instead. One allocation per `Uli2Source`, never per frame
    /// and never per cold start; the host arm is the one with a heap and the one that is not
    /// measuring IWRAM.
    fn get() -> Self {
        PlatformState(Box::leak(Box::new(uli_lite::DecoderState::new())))
    }
}

impl Uli2Source {
    /// Open an album, positioned on **no** track — the same posture as the FLAC arm: no container
    /// is parsed and nothing is decoded until the caller names a track. `pull_frame` before the
    /// first `start_track` is `Ok(0)`.
    pub fn new(album: Album<'static>) -> Result<Self, SourceError> {
        Ok(Self {
            album,
            source: None,
            left: [0; M],
            right: [0; M],
            track: 0,
            eos: true,
            resync: false,
        })
    }

    /// The album's one `ULA2` stream, taken from the region every entry addresses.
    ///
    /// Named rather than assumed: a `uli2` album's asset region *is* the stream (the bake writes
    /// one, and `tests/album_uli2_pack_host.rs` holds every entry to addressing all of it), so this
    /// checks the magic and refuses if it is not there — a stale blob from the other arm is R11's
    /// defect, and it should be named at open rather than reported as a malformed stream.
    fn stream(&self) -> Result<&'static [u8], SourceError> {
        let region = self.album.asset_region();
        if region.len() < 4 || &region[0..4] != b"ULA2" {
            return Err(SourceError::Asset("the asset region is not a ULA2 stream"));
        }
        Ok(region)
    }

    /// Build the container view and the seam's source, then land on `track`.
    ///
    /// `UliSource::new` positions at track 0 (that is where its first pull would land); reaching a
    /// later track is one more seek, which is the same operation a track change is. Both are
    /// bounded and both decode exactly one preroll frame.
    fn open_at(&mut self, track: usize) -> Result<(), SourceError> {
        let bytes = self.stream()?;
        let album = match uli_lite::Album::parse(bytes) {
            Ok(album) => album,
            // `uli_lite::Album::parse` refuses by profile (`UnsupportedStream` names the declared
            // rate and hop and the profile that rejects it) or by structure. Which one is the
            // codec's answer, in the codec's words; this arm adds no second rate of its own.
            Err(err) => return Err(SourceError::Asset(ulp_reason(err))),
        };
        // The container's track count against the manifest's before anything is positioned: a
        // one-stream container and an N-entry manifest are two writers of the same timeline, and
        // the first disagreement is a named refusal rather than a seek that lands somewhere odd.
        if album.n_tracks() as usize != self.album.n_tracks() as usize {
            return Err(SourceError::PinMismatch {
                track,
                field: "container_track_count",
            });
        }
        if album.n_frames() != self.album.track(track as u32).frames {
            return Err(SourceError::PinMismatch {
                track,
                field: "frames",
            });
        }
        let source = {
            #[cfg(target_arch = "arm")]
            let decoded = {
                let state = PlatformState::get();
                Decoder::new(album, state.tables, state.class, state.hot)
            };
            #[cfg(not(target_arch = "arm"))]
            let decoded = {
                let state = PlatformState::get();
                Decoder::new(album, state.0)
            };
            match decoded {
                Ok(dec) => dec,
                // `UnalignedStream` is the one refusal a ROM can hit here that a host build cannot:
                // `GbaDecoder` loads the stream with halfword reads, and `include_bytes!` gives a
                // blob alignment 1. W3.4 owns the placement that fixes it (the blob has to be
                // emitted halfword-aligned, as `examples/uli_player` does with `uli_lite::Aligned`);
                // until then this names the requirement instead of letting it surface as a bit
                // error. The host arm uses the reference decoder, which reads bytes.
                Err(err) => return Err(SourceError::Asset(ulp_reason(err))),
            }
        };
        let mut source =
            UliSource::new(album, source).map_err(|_| SourceError::Asset("the seek failed"))?;
        if track != 0 {
            source
                .seek_track(track)
                .map_err(|_| SourceError::Asset("the seek failed"))?;
        }
        self.source = Some(source);
        Ok(())
    }
}

impl PcmSource for Uli2Source {
    fn n_tracks(&self) -> usize {
        self.album.n_tracks() as usize
    }

    fn track(&self, i: usize) -> Option<TrackMeta> {
        if i >= self.n_tracks() {
            return None;
        }
        let track = self.album.track(i as u32);
        Some(TrackMeta {
            start_sample: track.start_sample,
            n_samples: track.n_samples,
            title: track.title,
            artist: track.artist,
        })
    }

    fn album(&self) -> AlbumMeta {
        AlbumMeta {
            title: self.album.album_title(),
            artist: self.album.album_artist(),
            year: self.album.year(),
            n_samples: self.album.album_samples(),
            art: None,
        }
    }

    /// The clock the **manifest** declares — which is the clock this build was compiled for, because
    /// `meta::Refusal::RateNotThisBuildProfile` refuses any other one at the parse that made this
    /// source possible. Q22's arrangement in one line: the app asks, the manifest answers, and no
    /// codec is consulted.
    fn rate_hz(&self) -> u32 {
        self.album.rate_hz()
    }

    fn start_track(&mut self, i: usize) -> Result<(), SourceError> {
        if i >= self.n_tracks() {
            return Err(SourceError::NoSuchTrack {
                index: i,
                n_tracks: self.n_tracks(),
            });
        }
        if self.source.is_none() {
            self.open_at(i)?;
        } else if let Some(source) = self.source.as_mut() {
            source
                .seek_track(i)
                .map_err(|_| SourceError::Asset("the seek failed"))?;
        }
        self.track = i;
        self.eos = false;
        self.resync = false;

        // The container against the manifest and the generated pin, for the track about to play —
        // the same crossing the FLAC arm makes at its `start_track` (§4.3 rule 1, D-C rule 2). A
        // `uli2` entry's `frames` is frames *of the addressed stream*, and the lengths are the
        // stream's sample positions, so this is where a re-encoded or stale blob is caught.
        let source = self.source.as_ref().expect("just opened or seeked");
        if source.track_samples() != self.album.track(i as u32).n_samples {
            return Err(SourceError::PinMismatch {
                track: i,
                field: "container_n_samples",
            });
        }
        Ok(())
    }

    /// Q5: seek inside a track is deferred past v1. The container can seek to a *frame*, which is
    /// the unit §4.2 rule 1 keeps on the producer's side, so there is nothing honest to say here
    /// yet — the same answer the FLAC arm gives, for the same reason.
    fn start_sample(&mut self, _s: u32) -> Result<(), SourceError> {
        Err(SourceError::Unsupported(Capability::Seek))
    }

    fn pull_frame(&mut self, out: &mut [i16]) -> Result<usize, SourceError> {
        if self.eos {
            return Ok(0);
        }
        let need = M;
        let have = out.len() / 2;
        if have < need {
            return Err(SourceError::BufferTooSmall { have, need });
        }

        if self.resync {
            // §4.4's cold start: re-seek to the current track's first sample. The seek resets the
            // overlap state and decodes the preroll, which is exactly "drop every bit of decoded
            // state" for this codec; no table is re-parsed, which is why this is not a rebuild.
            let track = self.track;
            let source = self
                .source
                .as_mut()
                .ok_or(SourceError::Asset("no track has been selected"))?;
            source
                .seek_track(track)
                .map_err(|_| SourceError::Asset("the seek failed"))?;
            self.resync = false;
        }

        let source = self
            .source
            .as_mut()
            .ok_or(SourceError::Asset("no track has been selected"))?;
        let stamp = {
            let mut frame = Frame {
                l: &mut self.left,
                r: &mut self.right,
                l16: None,
            };
            match source.pull(&mut frame) {
                Ok(stamp) => {
                    // "Widened, not converted": see the module header. The shift is a place value,
                    // and `gba_playback::playback::fifo_byte`'s `>> 8` recovers the exact byte.
                    for index in 0..M {
                        out[2 * index] = i16::from(frame.l[index]) << 8;
                        out[2 * index + 1] = i16::from(frame.r[index]) << 8;
                    }
                    stamp
                }
                Err(uli_playback::source::SourceError::End) => return Ok(0),
                Err(error) => return Err(ulp_error(error)),
            }
        };

        if stamp.end_of_track {
            self.eos = true;
        }
        // The whole frame, including the `skip` samples the seek asked to drop: the DMA period is
        // one frame and the samples at a non-frame-aligned track start are played as the silence the
        // seam wrote over them — the measured behaviour of `examples/uli_player`, which reports the
        // same figure as `skipped_samples` rather than shortening a period. `stamp.skipped` is
        // therefore 0 for a track that starts on a frame boundary, and this arm's position runs
        // exactly that many samples long when one does not; `tests/album_uli2_seam_host.rs` says so
        // about the fixture instead of leaving it implied.
        Ok(M)
    }

    /// The ULI2 row of the cost table: the **U4 gate total**, at the 262,144-cycle period this
    /// chain's clock defines. Stated with the label `ULI2.md` gives it — mGBA, WAITCNT 4/2, no UI
    /// in that arm, so it is not a hardware playback claim; the hardware runs behind it are U5's.
    fn producer_frame(&self) -> FrameCostModel {
        FrameCostModel::ULI2
    }

    fn reset_decoder_state(&mut self) {
        // Not a rebuild: the tables are per-album and the cost of re-parsing ~100 KiB of Huffman
        // tables is the part of a cold start this codec does not need. The seek that the next pull
        // runs resets the transform, FFT and overlap state and re-positions the bit reader.
        self.resync = true;
        self.eos = false;
    }
}

// The frame this arm produces is the frame the DMA hands over, and the codec's constant (`M`) is the
// same number — but that pairing is exactly what [`super`]'s guard decides, so it is not restated
// here as a second `const _`. A local assert with a generic message would fire first and be the one a
// repairer read, instead of `codec_admits(clock_profiles::ACTIVE, geometry::FRAME_SAMPLES)`, which is
// the same check phrased as the question they can answer: which of the three flags is wrong.

/// Map the seam's error onto the app's. `End` is handled by the caller as `Ok(0)`; everything else
/// is the decoder refusing something, which is a named asset refusal, never a silent retry.
fn ulp_error(error: uli_playback::source::SourceError) -> SourceError {
    match error {
        uli_playback::source::SourceError::End => SourceError::Asset("the stream ended"),
        uli_playback::source::SourceError::Decode(err) => SourceError::Asset(ulp_reason(err)),
        uli_playback::source::SourceError::BadTrack => {
            SourceError::Asset("the container has no such track")
        }
        uli_playback::source::SourceError::ShortBuffer => {
            SourceError::Asset("the decode buffers are shorter than one frame")
        }
    }
}

/// The codec's own reason, as a static string.
///
/// `uli_lite::Error` is `Display`, not `'static`; the app's seam carries `&'static str` for asset
/// refusals (it is what a boot log prints), so each variant this arm can reach gets a sentence here
/// and the codec's name travels in it. Anything not listed says so explicitly rather than reporting
/// the last one again.
fn ulp_reason(error: uli_lite::Error) -> &'static str {
    match error {
        uli_lite::Error::UnalignedStream => {
            "the ULA2 stream is not halfword-aligned (GbaDecoder's reader); W3.4 owns the placement"
        }
        _ => "the container was refused (see uli_lite::Album::parse)",
    }
}
