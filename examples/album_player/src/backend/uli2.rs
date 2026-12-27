//! The ULI2 backend — W3.3, and **the second place in the app that names a codec crate**.
//!
//! It is the sibling of [`super::flac`], not a variant of it: same [`PcmSource`], same rule that
//! nothing above `src/backend/` may name a codec (§4.2 rule 2). What differs is which container the
//! track table lives in. `GAFP` puts one packed blob per track and the manifest is the only track
//! list; `ULA2` is **one stream for the whole album** with its own track table, seek table and
//! titles inside it. This module reads the manifest, and hands the container to
//! `uli-playback`'s [`UliSource`], which is the adapter the ULI2 product player already uses — so
//! the preroll frame, the `skip` at a track that does not start on a frame boundary, and the seek
//! table are handled by the same code that is measured on hardware, not by a second implementation
//! of them here.
//!
//! ```text
//! open      Album::parse (ALBM1) → the asset region's ULA2 magic → the container's own
//!           profile check (uli_lite::Album::parse refuses a stream no FormatProfile describes)
//! track     UliSource::seek_track — decodes the preroll, reports the samples to drop
//! frame     UliSource::pull → planar int8 ×512 → interleaved int16 (see "Why int8, widened")
//! cost      FrameCostModel::ULI2 — the image's worst frame + U4's means, at the 262,144-cycle period
//! ```
//!
//! ## One track occupies a whole number of periods, or it is refused
//!
//! `ULA2` is one stream and its track table may cut a track at any *sample*: the container carries
//! `skip` precisely so that a track can start mid-frame (`crates/uli-enc/src/plan.rs` computes it as
//! `start_sample % M`), and the seam answers a mid-frame start by zero-filling the head of the first
//! frame and reporting the count in `Stamp::skipped`. That is what `examples/uli_player` does, and it
//! costs that player nothing because it counts samples, not positions.
//!
//! The album app cannot copy it, because the app's contract is in album samples: `pull_frame` says how
//! many samples of *this track* it wrote, and §4.2 rule 1 makes that number the session clock. A
//! whole period handed over at a track's end is not `n_samples` of this track — it is
//! `M − (end mod M)` samples of the **next** track's opening audio, which the following `start_track`
//! then re-seeks and plays a second time. Measured with the guard absent, on the baked fixture's own
//! bytes with one field of the container's track table moved: a track declared 655,460 samples handed
//! over 655,872, and the 412-sample excess was byte-identical to the next track's first 412 samples.
//! `tests/album_uli2_seam_host.rs::a_track_that_does_not_occupy_whole_periods_is_refused_by_name`
//! re-creates that doctored container and requires the refusal instead.
//!
//! So this arm **refuses** a track that does not begin and end on a stream frame boundary — see
//! `Uli2Source`'s `start_track` — and the silence is baked instead: `scripts/album_bake.py` pads each
//! `uli2` track up to a whole number of periods, so a baked album's boundaries are periods by
//! construction and the ROM carries no boundary arithmetic at all. `skip` stays what it is for the
//! codec: a capability of the container that this chain chooses not to use.
//!
//! **The deficiency that decision buys, stated here rather than discovered later:** padding each
//! track to a period inserts up to 511 samples (15.6 ms) of silence at the end of every track, so an
//! album whose tracks are *meant* to run into each other — a crossfade, a live segue, a concept
//! record's joined movements — cannot be represented through the app's ULI2 asset path, even though
//! `uli_prep.py` joins the stream gaplessly and `ULA2` carries the boundaries to play it gaplessly.
//! The container supports gapless; this chain does not. The bake prints the pad it applied
//! (`+N samples of silence over M of audio`) so the cost is visible in the report rather than hidden,
//! and refuses nothing — a pad of a few samples is legitimate — so reopening this means either a
//! ROM-side boundary trim (the logic the pad avoids) or a per-album `gapless` switch that decides
//! which side pays. `ALBUM-PLAYER.md` §"W3.3 decision" carries that as the open half; issue #218 is
//! unrelated and stays open.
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
//! No clock and no chain. `rate_hz()` reports what the **manifest** declares, the period the arm
//! fills is the chain's — held to the codec's hop by the `const` assert beside the `left`/`right`
//! buffers — and the pairing of the two with *this* codec is decided once, at compile time, in
//! [`super`] — see `Q22` there. Nothing here asks a codec what rate it wants.

use crate::clock_profiles::ClockProfile;
use crate::geometry;
use crate::meta::Album;
use crate::pcm::{
    AlbumMeta, Capability, FrameCostModel, FrameForm, PcmSource, SourceError, TrackMeta,
};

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
/// This codec's native frame form: the decoder's product output is planar int8, which **is** the
/// FIFO byte (`as u8`), so the arm hands it over planar and the producer skips the int16 round trip
/// (W3.4b). `pull_frame` still widens, for the proof and the host suites.
pub const FRAME_FORM: FrameForm = FrameForm::PlanarBytes;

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

/// The hop of the one stream configuration this build's codec declares, as the arm uses it: one
/// frame in, one period out. `geometry::FRAME_SAMPLES` is the *chain's* period, and
/// [`super::codec_admits`] asks the codec whether it names that period — which is a question about
/// `PROFILES`, never about this constant. Nothing else in the tree relates the two, so it is related
/// here: with one profile they are the same number by construction, and a second profile is exactly
/// the change that could make them differ while the guard still answered yes. This assert can only
/// fire on a build the guard already passed, so it never pre-empts the pairing message in [`super`].
const _: () = assert!(M == geometry::FRAME_SAMPLES as usize);

/// `stack-probe` (PV-13, #238): the decode path's stack high-water, read through the seam.
///
/// The codec samples SP at the top of every out-of-line decode function body
/// (`crates/uli-lite-gba/src/stack_probe.rs`); this module is the only place above
/// `src/backend/` that may name the codec crate (§4.2 rule 2), so the read-out is
/// a seam of its own rather than a call from the bin. The minima are per-path SP
/// values — `u32::MAX` means the path was never sampled (a sparse album may never
/// take the `eg_slow`/`huff_slow` escapes; that is a fact about the content, and
/// the §14 worst-case fixture exists to make it not true). The hand-written
/// kernels' prologues are not sampled; [`stack_probe::ASM_BAND_B`] is the unsampled
/// band the print line carries beside the number.
#[cfg(all(feature = "stack-probe", target_arch = "arm"))]
pub mod stack_probe {
    /// The sample-point names, in id order (`frame`, `chan`, `eg_slow`, `huff_slow`,
    /// `vblank`, `feeder`).
    pub const NAMES: [&'static str; 6] = uli_lite_gba::stack_probe::NAMES;

    /// Sample the current SP as path `id`'s high-water candidate. The ids are
    /// `uli_lite_gba::stack_probe`'s constants; the app calls this at the two IRQ
    /// handler entries (`VBLANK`, `FEEDER`) so the print line names the IRQ half
    /// of the fatal total beside the decode half. `#[inline(always)]` is part of
    /// the sampling contract (`stack_probe::sample`'s own doc): an out-of-line
    /// wrapper would read SP one call frame too deep.
    #[inline(always)]
    pub fn sample(id: usize) {
        uli_lite_gba::stack_probe::sample(id);
    }

    /// The two IRQ handler entry ids — the app's vblank and feeder handlers
    /// sample through them (the seam is the only place above `src/backend/`
    /// that may name the codec crate's constants).
    pub const VBLANK: usize = uli_lite_gba::stack_probe::VBLANK;
    pub const FEEDER: usize = uli_lite_gba::stack_probe::FEEDER;

    /// The unsampled band: the deepest prologue among the hand-written ASM kernels
    /// the synthesis wrappers call (`asm/fft_arm_v4.s` pushes 9 registers = 36 B
    /// and reserves 32 B; `pre`/`post`/`ola` push 36 B; `ms` pushes 28 B). The
    /// codec's reported minima are its Rust frames; the true peak is at most this
    /// many bytes below the deepest reported minimum.
    pub const ASM_BAND_B: i64 = 68;

    /// The per-path minima as seen so far; `u32::MAX` = path never sampled.
    pub fn minima() -> [u32; 6] {
        uli_lite_gba::stack_probe::minima()
    }
}

/// The refusal for a track the app's chain cannot host: its first or last sample is not on a stream
/// frame boundary, so whole periods would carry another track's audio (the end) or silence (the
/// start) into this one's position. See the module header's "One track occupies a whole number of
/// periods, or it is refused".
pub const UNALIGNED_TRACK: &str = "this track does not begin and end on a ULA2 frame boundary; the app's chain plays whole \
     periods, so the bake pads each track to one (scripts/album_bake.py) — a container with a \
     mid-frame boundary is refused rather than played with another track's samples in it";

/// Whether `entry`'s span is a whole number of `M`-sample periods on the stream's own numbering.
///
/// Public and separate from [`Uli2Source::start_track`] so the seam suite can test the arithmetic
/// against the boundaries the bake is required to produce, and the refusal site stays one line.
pub const fn track_occupies_whole_periods(entry: uli_lite::TrackEntry) -> bool {
    entry.skip == 0
        && entry.start_sample % M as u32 == 0
        && (entry.start_sample + entry.n_samples) % M as u32 == 0
}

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
///
/// Both arms are named by a host build regardless of which one this module *calls*: `uli-playback`
/// depends on `uli-lite-gba` for its `FrameDecoder` impl over the product decoder, so a host build
/// of the triple compiles that crate too (`cargo tree` shows it). Unlike the FLAC arm, where
/// `flac-lite-gba` genuinely never enters a host graph, the split here is about which decoder this
/// module **drives** — the portable reference, so the host seam leg is a claim about the bytes and
/// not about the asm — and not about what the linker is offered.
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
    // **No decode scratch here** (the merge of #236, measured). This value lives in the ROM main's
    // frame, and a `[i8; M]` pair was 1,024 of its 1,384 B: with it, `main` plus the boot's open
    // chain needed 6,444 B of the 6,392 the ULI2 arm leaves. The playback form decodes straight into
    // the producer's bytes ([`PcmSource::pull_planar`]); the int16 form, which on the ROM is only the
    // cold `deep-audit` proof, uses the `.bss` pair `I16_SCRATCH_L`/`_R`.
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
    /// alias these statics. `backend::Source` is one value, and this arm never replaces one while it
    /// is live (a cold start re-seeks — see [`PcmSource::reset_decoder_state`]). Since `END`
    /// (`ALBUM-UI.md` §7.5) the ROM opens the album **once per session**: the previous session's
    /// source is dropped before the next is opened, so there is still one live source, and the new one
    /// inherits these statics as they were left. That is the state a mid-album skip back to the first
    /// track starts from too, and `start_track` takes the stream from there.
    ///
    /// `unsafe` for the statics only, on the arm that is allowed to use it (`src/lib.rs` forbids
    /// unsafe on the host). The borrow is `'static` because the storage is a static.
    fn get() -> Self {
        Self {
            // SAFETY: single-threaded, no other borrower of these statics — this type is the only
            // way any of them is reached in this crate, and only one `Uli2Source` is live at a time
            // (one per session under `END`, each dropped before the next is opened).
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

/// The int16 form's planar scratch on the ROM ([`PcmSource::pull_frame`]): `.bss`, i.e. EWRAM, the
/// cold access class — on the ROM that form is only the `deep-audit` proof's re-decode.
#[cfg(target_arch = "arm")]
static mut I16_SCRATCH_L: [i8; M] = [0; M];
#[cfg(target_arch = "arm")]
static mut I16_SCRATCH_R: [i8; M] = [0; M];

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

    /// One frame into `left`/`right` (the decoder's planar int8): the end-of-stream check, the size
    /// check, the cold-start re-seek and the end-of-track latch. Both output forms call this and
    /// differ only in where they point it, so the control flow exists once (W3.4b step 1). Returns
    /// `M`, or `0` at end of stream.
    fn decode_next(&mut self, left: &mut [i8], right: &mut [i8]) -> Result<usize, SourceError> {
        if self.eos {
            return Ok(0);
        }
        let need = M;
        let have = left.len().min(right.len());
        if have < need {
            return Err(SourceError::BufferTooSmall { have, need });
        }

        if self.resync {
            // §4.4's cold start: re-seek to the current track's first sample. The seek re-positions
            // the bit reader, restores the frame's `g` state from the track entry, clears the
            // **overlap** buffer (`p`) and decodes the preroll. It does not clear the transform and
            // FFT buffers (`x`, `buf`) — only `Decoder::new`/`HotState::reset` does that — and it does
            // not need to: the band loop writes every one of the `M` coefficients per frame and per
            // channel, so no stale word reaches the output. That is what makes a re-seek equal
            // "drop every bit of *decoded* state" for this codec; `tests/album_uli2_seam_host.rs`
            // witnesses the equality on the portable decoder, byte for byte. No table is re-parsed,
            // which is why this is not a rebuild.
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
                l: left,
                r: right,
                l16: None,
            };
            match source.pull(&mut frame) {
                Ok(stamp) => stamp,
                Err(uli_playback::source::SourceError::End) => return Ok(0),
                Err(error) => return Err(ulp_error(error)),
            }
        };

        if stamp.end_of_track {
            self.eos = true;
        }
        // Always a whole period. `start_track` refused any track that does not begin and end on a
        // stream frame boundary, so `stamp.skipped` is 0 here and every sample in this frame belongs
        // to the track the session clock is counting: the silence a mid-frame boundary would need is
        // baked (see the module header), not carried per playback. `examples/uli_player` can use the
        // `skip` path because it counts samples rather than owning an album timeline.
        Ok(M)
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
            // `uli_lite::Album::parse` refuses either by profile or by structure, and the two are
            // different answers to different questions; [`ulp_reason`] names each one the arm can
            // reach. This arm adds no second rate of its own and invents no second message: where
            // the codec's refusal carries numbers (`UnsupportedStream`'s declared rate and hop), the
            // string says which rule fired and points at the codec's type for the numbers, because
            // the seam carries `&'static str` and cannot carry them.
            Err(err) => return Err(SourceError::Asset(ulp_reason(err))),
        };
        // The chain's own precondition, before anything is paid for it — no table parse, no preroll
        // frame, no seek. Whole periods only, so the samples `pull_frame` commits to the session clock
        // are this track's and nobody else's: a track that starts mid-frame would open with silence
        // and one that ends mid-frame would close with the **next** track's opening audio (the seam
        // hands over whole frames either way). A baked album satisfies this because
        // `scripts/album_bake.py` pads each `uli2` track up to a whole period; a container that does
        // not is refused by name. See the module header's "One track occupies a whole number of
        // periods, or it is refused".
        if !album.track(track).is_some_and(track_occupies_whole_periods) {
            return Err(SourceError::Asset(UNALIGNED_TRACK));
        }
        // The container's track count against the manifest's before anything is positioned: a
        // one-stream container and an N-entry manifest are two writers of the same timeline, and
        // the first disagreement is a named refusal rather than a seek that lands somewhere odd.
        if album.n_tracks() as usize != self.album.n_tracks() as usize {
            return Err(SourceError::PinMismatch {
                track,
                field: "container_track_count",
            });
        }
        // Container against manifest — `backend::open()` has already compared the manifest against
        // the generated pin, so this is the third reader of the same number, and the `field` names
        // it. A `uli2` entry's `frames` is frames *of the addressed stream*, so the value to match is
        // the container's whole-stream count, not a per-track one.
        if album.n_frames() != self.album.track(track as u32).frames {
            return Err(SourceError::PinMismatch {
                track,
                field: "container_frames",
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
            // Already open, so the container is in hand: the chain's whole-period precondition is
            // asked before the seek, exactly as [`Self::open_at`] asks it before the table parse.
            if !source
                .album()
                .track(i)
                .is_some_and(track_occupies_whole_periods)
            {
                return Err(SourceError::Asset(UNALIGNED_TRACK));
            }
            source
                .seek_track(i)
                .map_err(|_| SourceError::Asset("the seek failed"))?;
        }
        self.track = i;
        self.eos = false;
        self.resync = false;

        // The container against the manifest, for the track about to play: the same crossing the
        // FLAC arm makes at its `start_track` (§4.3 rule 1, D-C rule 2), with the generated pin
        // already compared by `backend::open()` and the stream's frame count compared in
        // [`Self::open_at`].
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
        // The int16 form needs the planar bytes somewhere before it interleaves them. On the ROM it
        // is the cold `deep-audit` proof's form, so the scratch is a `.bss` pair (the same cold
        // access class `GbaDecoder::seek_track`'s preroll scratch uses) rather than 1,024 B of the
        // ROM main's frame. Host builds keep the arrays local: parallel host tests must not share a
        // `static mut`, and the host arm forbids `unsafe`.
        #[cfg(target_arch = "arm")]
        // SAFETY: single-threaded, and this method is the only reader or writer of the pair; no
        // borrow of it outlives this call.
        let (left, right): (&mut [i8; M], &mut [i8; M]) = unsafe {
            (
                &mut *core::ptr::addr_of_mut!(I16_SCRATCH_L),
                &mut *core::ptr::addr_of_mut!(I16_SCRATCH_R),
            )
        };
        #[cfg(not(target_arch = "arm"))]
        let (mut host_l, mut host_r) = ([0i8; M], [0i8; M]);
        #[cfg(not(target_arch = "arm"))]
        let (left, right) = (&mut host_l, &mut host_r);
        // The size contract is the int16 buffer's: two shorts per sample.
        if out.len() / 2 < M && !self.eos {
            return Err(SourceError::BufferTooSmall {
                have: out.len() / 2,
                need: M,
            });
        }
        let n = self.decode_next(left, right)?;
        // "Widened, not converted": see the module header. The shift is a place value, and
        // `gba_playback::playback::fifo_byte`'s `>> 8` recovers the exact byte.
        for index in 0..n {
            out[2 * index] = i16::from(left[index]) << 8;
            out[2 * index + 1] = i16::from(right[index]) << 8;
        }
        Ok(n)
    }

    fn frame_form(&self) -> FrameForm {
        FRAME_FORM
    }

    /// The playback form (W3.4b): the decoder's int8 **is** the FIFO byte, so on the ROM the
    /// decoder's OLA stage writes it straight into the caller's buffers — no scratch, no copy.
    /// Byte-identical to `fifo_byte` over [`Self::pull_frame`]'s widened samples, which
    /// `tests/album_uli2_seam_host.rs` checks over the whole album.
    #[cfg(target_arch = "arm")]
    fn pull_planar(&mut self, left: &mut [u8], right: &mut [u8]) -> Result<usize, SourceError> {
        // SAFETY: `u8` and `i8` have the same size and alignment and every bit pattern is valid
        // for both, so a byte slice is an `i8` slice of the same length; the borrows are the
        // caller's and end with this call. The OLA kernel stores with `strb`, so no alignment
        // beyond a byte is assumed of the destination.
        let (l, r) = unsafe {
            (
                core::slice::from_raw_parts_mut(left.as_mut_ptr().cast::<i8>(), left.len()),
                core::slice::from_raw_parts_mut(right.as_mut_ptr().cast::<i8>(), right.len()),
            )
        };
        self.decode_next(l, r)
    }

    /// The host arm of [`Self::pull_planar`]: the same bytes through local planar scratch and a
    /// cast, because the host arm forbids `unsafe` and has the stack to spare.
    #[cfg(not(target_arch = "arm"))]
    fn pull_planar(&mut self, left: &mut [u8], right: &mut [u8]) -> Result<usize, SourceError> {
        let (mut l, mut r) = ([0i8; M], [0i8; M]);
        if left.len().min(right.len()) < M && !self.eos {
            return Err(SourceError::BufferTooSmall {
                have: left.len().min(right.len()),
                need: M,
            });
        }
        let n = self.decode_next(&mut l, &mut r)?;
        for (dst, &src) in left[..n].iter_mut().zip(&l[..n]) {
            *dst = src as u8;
        }
        for (dst, &src) in right[..n].iter_mut().zip(&r[..n]) {
            *dst = src as u8;
        }
        Ok(n)
    }

    /// The ULI2 row of the cost table: the **U4 gate total**, at the 262,144-cycle period this
    /// chain's clock defines. Stated with the label `ULI2.md` gives it — mGBA, WAITCNT 4/2, no UI
    /// in that arm, so it is not a hardware playback claim; the hardware runs behind it are U5's.
    fn producer_frame(&self) -> FrameCostModel {
        FrameCostModel::ULI2
    }

    fn reset_decoder_state(&mut self) {
        // Not a rebuild: the tables are per-album and the cost of re-parsing ~100 KiB of Huffman
        // tables is the part of a cold start this codec does not need. The seek the next pull runs
        // re-positions the bit reader, restores `g` from the track entry and clears the overlap
        // buffer — see the longer note in `pull_frame`, and the seam suite's cold-start leg for the
        // byte-for-byte equality this claims with the FLAC arm's rebuild-from-frame-0.
        self.resync = true;
        self.eos = false;
    }
}

/// Map the seam's error onto the app's. `End` is handled by the caller as `Ok(0)`; everything else
/// is the decoder refusing something, which is a named asset refusal, never a silent retry. The
/// `End` arm below exists to keep the match total — this arm never reaches it.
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
/// `uli_lite::Error` is `Display`, not `'static`, and the app's seam carries `&'static str` for asset
/// refusals (it is what a boot log prints), so every variant of the codec's error gets its own
/// sentence here — a named one, not a shared shrug. The match is **deliberately exhaustive with no
/// wildcard**: a variant added to `uli_lite::Error` is a compile error in this arm rather than a new
/// failure mode that reports the last message again. What the seam cannot carry is the codec's
/// *numbers* (`UnsupportedStream`'s declared rate, hop and profile), so those strings say which rule
/// fired and name the type that holds the numbers, and this arm invents no rate of its own.
fn ulp_reason(error: uli_lite::Error) -> &'static str {
    match error {
        uli_lite::Error::BadAlbum => {
            "the ULA2 header, a section bound or a track/seek entry is invalid (uli_lite::Error::BadAlbum)"
        }
        uli_lite::Error::BadTables => {
            "the ULA2 tables blob is truncated or unsupported-shaped (uli_lite::Error::BadTables)"
        }
        uli_lite::Error::BadBitstream => {
            "the ULA2 bitstream is truncated or ran out of padding (uli_lite::Error::BadBitstream)"
        }
        uli_lite::Error::BadFrame => {
            "a ULA2 frame broke a format invariant (uli_lite::Error::BadFrame)"
        }
        uli_lite::Error::OutputTooSmall => {
            "the decode buffers are shorter than one frame (uli_lite::Error::OutputTooSmall)"
        }
        uli_lite::Error::EndOfStream => {
            "the decoder ran past the album's last frame (uli_lite::Error::EndOfStream)"
        }
        uli_lite::Error::BadSeek => {
            "the track or seek index is outside the album (uli_lite::Error::BadSeek)"
        }
        uli_lite::Error::UnalignedStream => {
            "the ULA2 stream is not halfword-aligned (GbaDecoder's reader); W3.4 owns the placement"
        }
        uli_lite::Error::UnsupportedStream { .. } => {
            "the stream declares a rate and hop outside the codec's declared profile set \
             (uli_lite::Error::UnsupportedStream names both and the profile that refused them)"
        }
    }
}
