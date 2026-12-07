//! The backend seam's selection point: **the only module that knows an implementor exists** (§4.2b).
//!
//! One backend is chosen at build time (`make album-rom BACKEND=flac|stub`, chosen by cargo feature),
//! never at run time. Everything above this module names [`Source`], [`PcmSource`] and `SourceError`
//! — never `flac-lite`, never a codec crate. That is §4.2 rule 2 made structural: the app cannot
//! write `if flac { … }` above this directory because it has no codec name to write.
//!
//! ```
//! src/backend/mod.rs    this file — the selection, the generated-pin cross-check, one constructor
//! src/backend/flac.rs   feature "backend-flac" — links flac-lite (+ flac-lite-gba under arm-kernel)
//! src/backend/uli2.rs   feature "backend-uli2" — links uli-lite / uli-lite-gba behind uli-playback
//! src/backend/stub.rs   feature "backend-stub" — synthetic PCM, no codec at all
//! ```
//!
//! `stub.rs` is platform-free and codec-free so the host suite and AP-9's stub arm can drive the
//! whole seam without a decoder; `flac.rs` is the shipped arm and `uli2.rs` the second codec arm
//! (W3.3, off by default until W3.5 flips the product default). All three are first-class: none is
//! the app's owner, and the ROM's `main` must never need to change between them.
//!
//! ## The third flag, and the fourth term of the pairing (Q22)
//!
//! `backend-uli2` selects a **codec**. It selects no clock (`clock-c32768`) and no chain shape
//! (`shape-uli2`) — those are the other two flags, and Q22 (`SAMPLE-RATE.md` §10) ruled that they
//! stay separate precisely so that a build's configuration can be *checked* rather than assumed.
//! [`crate::geometry`] refuses a shape at a clock nobody measured it at. What it cannot see is the
//! codec, and a chain at a rate its linked decoder cannot produce is the same defect one layer down:
//! the frames the DMA hands over would not be the frames the decoder emits. So each arm answers one
//! question about itself — [`codec_admits`] dispatches to it — and the assert at the bottom of this
//! module makes the build prove the triple agrees. A codec never gets to *answer* what rate a build
//! plays at; it is only ever asked whether a stated configuration is one it can produce.

use crate::assets;
use crate::clock_profiles::{self, ClockProfile};
use crate::geometry;
use crate::meta::{self, Album, Track};
use crate::pcm::{FrameForm, SourceError};

#[cfg(feature = "backend-flac")]
pub mod flac;
#[cfg(feature = "backend-stub")]
pub mod stub;
#[cfg(feature = "backend-uli2")]
pub mod uli2;

/// The selected backend's implementor — the only type the application layer constructs.
///
/// Three arms, one selection, and the order is written down because a build with two codec features
/// on has to mean one thing: `backend-uli2` wins over `backend-flac`, and `backend-flac` wins over
/// `backend-stub`. A host build can enable both codecs to compile both arms; **a ROM enables one**
/// (§4.2b, one codec per image), and the pairing assert below is what stops a two-codec host build
/// from being mistaken for a coherent product configuration — the selected arm is the one whose codec
/// has to name the chain.
#[cfg(feature = "backend-uli2")]
pub type Source = uli2::Uli2Source;

/// The selected backend's implementor when the ULI2 arm is not compiled in.
#[cfg(all(feature = "backend-flac", not(feature = "backend-uli2")))]
pub type Source = flac::FlacSource;

/// The selected backend's implementor when neither codec is compiled in.
#[cfg(all(
    feature = "backend-stub",
    not(feature = "backend-uli2"),
    not(feature = "backend-flac")
))]
pub type Source = stub::StubSource;

/// Whether the codec this build links can produce frames of `frame_samples` at `clock`.
///
/// **The question Q22 left open until a second backend existed**: `ChainShape::admits` (crate-internal:
/// [`crate::geometry`]) already refuses a shape at an unmeasured clock, and `meta` refuses a manifest
/// for another profile, but nothing yet refused *a decoder paired with a chain it cannot feed* —
/// `backend-uli2` at the FLAC chain, or the FLAC decoder under a 512-sample period. Each codec arm
/// answers for its own codec, from that codec's own declared set; this module only dispatches and
/// asserts.
///
/// The two declared sets are not the same *kind* of set, and the guard's strength differs accordingly.
/// `uli_lite::format::PROFILES` is a set of whole configurations, so the ULI2 answer is about a
/// *(rate, hop)* pair — `32,768 × 512` and nothing else. `flac_lite`'s is the **product** of
/// `allowed_sample_rates_hz × allowed_blocksizes`, so the FLAC answer is "this codec could code frames
/// of that size at that rate", which is weaker than "someone measured this pairing": today it answers
/// yes to `16,384 × 1,024`, a combination no album chain has ever run. Both refusals this gate
/// witnesses are true of both sets; a second FLAC block size or clock would have to be measured before
/// it joined either list, exactly as `geometry`'s `admissible_clocks` says of a shape.
#[cfg(feature = "backend-uli2")]
pub const fn codec_admits(clock: &ClockProfile, frame_samples: u32) -> bool {
    uli2::codec_admits(clock, frame_samples)
}

/// [`codec_admits`]'s FLAC arm.
#[cfg(all(feature = "backend-flac", not(feature = "backend-uli2")))]
pub const fn codec_admits(clock: &ClockProfile, frame_samples: u32) -> bool {
    flac::codec_admits(clock, frame_samples)
}

/// [`codec_admits`]'s arm for a build that links **no codec** — the stub image, or a build with no
/// backend at all (which has no `Source` to ask about).
///
/// There is no per-arm function to dispatch to here: the stub module answers `true` at the level of
/// this module because it has no decoder whose declared set could disagree, not because its clock and
/// chain are unmeasured — `clock_profiles` and [`crate::geometry`] keep refusing those, and
/// `--features backend-stub,shape-uli2` still fails to link for the pairing rule. The consequence is
/// worth stating plainly rather than rounding off: **a build with no codec selected does link at a
/// ULI2 chain** (`--no-default-features --features shape-uli2,clock-c32768`), because the fourth term
/// is a question about a codec and there is none to ask. What no longer links is the *default* build
/// at that chain, which selects `backend-flac` and so does have a codec to disagree with.
#[cfg(not(any(feature = "backend-uli2", feature = "backend-flac")))]
pub const fn codec_admits(_clock: &ClockProfile, _frame_samples: u32) -> bool {
    true
}

/// The selected codec's native frame form (W3.4b, "the output form") — what [`Source`] hands over
/// without a round trip, and the branch `Producer::next_frame` takes **at compile time**.
///
/// A property of the codec, so each arm declares it and this module only dispatches, as with
/// [`codec_admits`]. The arm's `PcmSource::frame_form` returns the same constant, so the run-time
/// answer (what the host suites and `&mut dyn PcmSource` see) and the compile-time one are one
/// declaration; `tests/album_uli2_seam_host.rs` checks they agree and that the two forms carry
/// identical bytes. Rollback is this line answering `InterleavedI16`.
#[cfg(feature = "backend-uli2")]
pub const FRAME_FORM: FrameForm = uli2::FRAME_FORM;

/// [`FRAME_FORM`] for every arm whose decoder is 16-bit or absent: FLAC, the stub, no backend.
#[cfg(not(feature = "backend-uli2"))]
pub const FRAME_FORM: FrameForm = FrameForm::InterleavedI16;

/// The pairing rule's fourth term, and the reason `backend-uli2`, `shape-uli2` and `clock-c32768` can
/// be three independent flags: a build that links a codec is only coherent if the codec, the chain and
/// the clock all name the same configuration.
///
/// [`crate::geometry`] holds the shape×clock half with its own message; this one fires only when the
/// *codec* is the term that disagrees, so the failure says which of the three to go and change. Both
/// wrong-direction pairings are refused and witnessed by `make album-geometry-test`: `backend-uli2`
/// alone (a ULI2 decoder under the shipped FLAC chain, which is the mistake a default build plus one
/// flag makes) and `backend-flac` under `shape-uli2` + `clock-c32768` (a FLAC decoder asked for
/// 512-sample periods). The half-pairings are refused in their own modules. A build that links no
/// codec is the one combination this guard cannot speak about — see the arm above.
const _: () = assert!(
    codec_admits(clock_profiles::ACTIVE, geometry::FRAME_SAMPLES),
    "this build links a backend whose codec does not name this chain: the clock profile, the chain \n     shape and the codec's own admitted set are three separate declarations, and a build has to be a \n     combination all three agree on. geometry::ACTIVE_SHAPE names the clocks its shape has been \n     measured at; the arm in src/backend/ names the configurations its codec names; the repair is to \n     change one of the three flags, not to make any of them supply the others (Q22)"
);

/// Open the album this image carries: parse `ALBM1`, cross-check every generated pin against the
/// manifest, and return the arm's source. The caller names the track it wants — neither arm starts
/// one here, so a boot no longer pays for a track it will not play.
///
/// **The pin cross-check is §4.3 rule 1 and spec D-C rule 2**: the manifest is authoritative, the
/// bake cross-checked it against each packed container, and the ROM re-checks the pair rather than
/// picking whichever file it read last. Any disagreement is a named [`SourceError::PinMismatch`].
///
/// This constructor exists for the two codec arms, because a stub image's track list is the caller's
/// (there is no container to read) — a stub ROM builds [`Source`] with `StubSource::new`.
#[cfg(any(feature = "backend-flac", feature = "backend-uli2"))]
pub fn open() -> Result<Source, SourceError> {
    let album = Album::parse(assets::ALBUM1).map_err(SourceError::Manifest)?;
    verify_pins(&album)?;
    Source::new(album)
}

/// Every field the bake recorded twice must agree: the manifest's `Track` and the generated
/// `assets::TRACKS` pin. One failure per field, each naming the track.
///
/// Called by both arms' boot paths (and by the host gate for every track), so a stale generated
/// file cannot be believed by a build that never re-ran the bake. Public because a stub image reads
/// the same manifest and owes the same refusal — the check is arm-independent, and a stub ROM that
/// skipped it could play a timeline the packed container does not have.
pub fn verify_pins(album: &Album<'_>) -> Result<(), SourceError> {
    let pins = &assets::TRACKS;
    if pins.len() != album.n_tracks() as usize {
        return Err(SourceError::PinMismatch {
            track: album.n_tracks() as usize,
            field: "n_tracks",
        });
    }
    for (index, pin) in pins.iter().enumerate() {
        let track: Track<'_> = album.track(index as u32);
        if track.frames != pin.frames {
            return Err(pin_mismatch(index, "frames"));
        }
        if track.n_samples != pin.n_samples {
            return Err(pin_mismatch(index, "n_samples"));
        }
        if track.start_sample != pin.start_sample {
            return Err(pin_mismatch(index, "start_sample"));
        }
        if track.recip != pin.recip {
            return Err(pin_mismatch(index, "recip"));
        }
        if track.max_fixed_order != pin.max_fixed_order {
            return Err(pin_mismatch(index, "max_fixed_order"));
        }
        // The manifest's `(offset, len)` slices the asset region; the pin records that length. A
        // blob that shrank under a stale pin is caught here, as a named refusal, rather than as a
        // decode failure at play time.
        if track.asset.len() != pin.asset_len as usize {
            return Err(pin_mismatch(index, "asset_len"));
        }
        // The bounded content tripwire: the first 32 KiB and last 4 KiB of the blob, against the
        // bake's pins. A cold boot reads ~148 KiB here for the whole album — milliseconds — and it
        // is what catches a stale blob (R11) without hashing the cart before the audio.
        if meta::prefix_fnv(track.asset) != pin.prefix_fnv {
            return Err(pin_mismatch(index, "prefix_fnv"));
        }
        if meta::suffix_fnv(track.asset) != pin.suffix_fnv {
            return Err(pin_mismatch(index, "suffix_fnv"));
        }
    }
    Ok(())
}

/// The one-field disagreement, so the caller's log names the field and not just the track.
fn pin_mismatch(track: usize, field: &'static str) -> SourceError {
    SourceError::PinMismatch { track, field }
}
