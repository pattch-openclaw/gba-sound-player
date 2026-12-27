//! The Album Player's playback ROM — `make album-rom`.
//!
//! It boots, verifies its own embedded album, plays **track 1 ("Bioluminescent Clip 1", 240 frames /
//! 491,520 samples) end to end** through the shipped feeder, and prints a `[album-rom]` ledger that
//! is the record of the run. Then it loops forever, so `timeout`'s exit 124 **is** the pass — the
//! same contract `product-play.gba` has.
//!
//! What this ROM is not: no progress bar, no tiles, no sprites, no menu.
//!
//! **Track-end auto-advance**: when a visit's producer has finished and the
//! feeder has drained its ring, the run advances to the next track through the skip's hand-off minus
//! the truncate (there is no stale audio left to drop), and stops at the album's last track instead
//! of wrapping — §1's start-to-finish. The `traversal:` line states the visit count, the last track
//! and whether the album's end was reached.
//!
//! **Pause and resume**: Start or A fades the hand-off gain to zero and
//! freezes the chain; a second press primes both DMA buffers from the same ring head, re-arms, and
//! ramps the gain back up. That contract is [`transport`]'s and is modelled on the host; §4.4 has
//! its bounds.
//!
//! **Skip and restart**: Right/R and Left/L step to the next and previous
//! track with §5.3's wrap at both album ends, and Down restarts the current one — §4.4's six steps,
//! with the fade at the hand-off, a truncate whose first silence chunk shares its critical section,
//! and a measured `to_new` per skip rather than an asserted one ([`Skips`]). A skip while paused is
//! refused and counted, by design: see [`transport`]'s docs.
//!
//! What this ROM *does* show is a screen: the surface while it is working (the chrome/title art,
//! the blank scene, the clock, the title and the control icons), and then the verdict — `PASSED` on
//! blue or `FAILED` on red, in words, through the same renderer the shipped product ROM uses (this
//! crate's [`text`]). See "The verdict is a word" below.
//!
//! ## Where every ordering choice comes from
//!
//! `examples/flac_integration/src/product_play_main.rs` is the witness, cited by line below, and
//! this file re-derives none of its protocol. The register map, `enable_sound`, `teardown_audio`,
//! `rearm_dma`, `arm_audio_chain` and `clear_timer1_if` are `crates/gba-audio-hw`'s, lifted from
//! that file (ALBUM-PLAYER.md §2.2 / D4: the app may not `#[path]`-include a spike or a probe).
//! The ring, the 8-bit conversion and both FNV folds are `crates/gba-playback`'s — the same
//! implementation the host models run.
//!
//! ## The run, in the order hardware settled it
//!
//! ```text
//! booting        the surface: the chrome/title art, the blank scene and the control icons, then
//!                the start track's title, `0:00` and an empty bar (boot option (c), §5.2)
//! vblank         every frame: increment the latch. While the chain is armed, also: read
//!                REG_KEYINPUT, run keys::Sampler, post the newest Action with its frame, and
//!                bracket the body with REG_TM1_DATA → the handler's cost in samples of audio time
//! verify (§D-C)  Album::parse → open()/verify_pins → the track's pins vs meta::Track → the FLAC
//!                boot gate (start_track), each refusal a named FAIL and a stop
//! prefill        16 chunks / 8,960 samples: pull_frame → widen → convert_frame → push_bytes,
//!                one CHUNK-sized critical section per slice
//! prime          hand the first chunk to the DMA and re-arm it before the chain exists
//! enable         enable_sound → clear_timer1_if → register the feeder → arm_audio_chain
//! produce        §4.5's frame loop: one producer frame per pass while the ring has room for a
//!                whole frame and no video frame is latched; a latched frame is served (the
//!                posted action + one position read) before any further decode; until frames ==
//!                the pin's total_frames
//! pause / resume a Start/A edge is taken at the next period boundary: the hand-off gain ramps to
//!                zero inside one chunk, that chunk is played out over the next period, then timers
//!                1/0/2 and both sound DMAs stop with the ring and the decoder untouched; a second
//!                edge primes both DMA buffers from the ring head (the next sample — the ramped
//!                buffer is not replayed), re-arms, and ramps back up
//! finish         `finished` is set in the same critical section as the final push
//! track end      drained (`consumed == pushed`) → advance through the same hand-off a skip uses minus
//!                the truncate, or, on the last track, `end=ALBUM_END` with no wrap
//! drain          poll until consumed() == pushed()
//! audit          every handler entry classifies the period: coalesced overflows, and lateness past
//!                geometry::REARM_GRACE_SAMPLES — both refuse the verdict
//! teardown       stop the chain, teardown_audio
//! proof          (feature `deep-audit`) the PCM and FIFO pins over a cold re-decode of the gate
//!                track — a decode witness; the ring ledger above (`pushed == consumed == expected`)
//!                is what witnesses the bytes the DMA actually carried
//! audit (assets) (feature `deep-audit`) the full asset-region fold, after the audio (ALBM1 v2)
//! verdict        the word on the backdrop — blue "PASSED" or red "FAILED" — one commit, then the
//!                verdict line, then `loop {}`
//! ```
//!
//! ## The verdict is a word
//!
//! Fix 2 shipped a verdict lamp whose only signal was the backdrop's hue, and the person who runs
//! this cart is colourblind: violet→blue is the pair they cannot separate, so the lamp let them
//! verify nothing. Fix 3 answered that with a blink *and* a tone, which was two inventions to work
//! around a hue the builder had ruled out by rule. The rule over-generalised: full red against full
//! blue is easy to tell, and what is hard is violet against blue. So the verdict is a **word**, from
//! the renderer the shipped product ROM already uses ([`text`]), and the colour is the belt to that
//! word's braces:
//!
//! | state | backdrop | text |
//! |---|---|---|
//! | running (boot → verdict) | the surface | the track's title, clock and state word |
//! | PASSED | blue | `PASSED` |
//! | FAILED | red | `FAILED <TERM>` — the first false term's name (`text::TERMS`) |
//! | *(paused at teardown)* | either | `… PAUSED` appended, whatever the verdict |
//!
//! The term name is R13's screen half: a cartridge that printed only `FAILED` left the person who
//! can reproduce the bug with nothing to report, and a run that reached its verdict while the
//! transport was frozen said nothing at all about that state. The `PAUSED` suffix is a report, not a
//! term — what a press inside a fade means is still the caller's open product decision.
//!
//! Red-vs-blue rides the blue/yellow axis, which deuteranopia and protanopia (the common cases)
//! preserve — and the word is there regardless, so the colour is decoration and the text is the
//! signal. A boot refusal prints `FAILED` on red like every other failure; that also retires fix 3's
//! §5.6 open item, where a refusal had no tone because the refusal path cannot own timer0. There is
//! no tone any more, so there is nothing for timer0 to carry.
//!
//! Nothing is animated: the screen is presented **once** per state, from a background shown into
//! that frame, and every path ends in `loop {}`. The commit's background-enable mask is why that
//! works (§4.5, and [`text`]'s docs): a commit from a frame that shows nothing repaints the backdrop
//! alone, which is exactly the "running" screen and is not something to do twice.
//!
//! **What this drops.** `arm_tone` was the first code in this application to re-arm the audio chain
//! after a teardown (`enable_sound` → a primed chunk → `arm_audio_chain`) — the shape §4.4's
//! skip path needs, derived properly (with tests) rather than inherited from an annunciator's
//! rehearsal.
//!
//! ## The two folds, and why they are a second pass
//!
//! The reference folds after the audio, in a `proof()` pass, because the house FNV-1a is 64-bit and
//! ARM7TDMI has no 64-bit multiply: ~800,000 cycles for one frame's worth of bytes
//! (`product_play_main.rs:1690-1712`). This ROM's first run folded them on the producer's push path
//! instead — this app plays the same frames at 16,384 Hz, where a frame's budget is 2,097,152
//! cycles, so it looked affordable — and measured **553 underflows in 1,430 periods** (mGBA, one
//! run — one observation, not a budget line): two folds over 12,288 bytes per frame outran the
//! producer. Both pins still matched, which is exactly the trap: a byte-perfect run that is not a
//! playback run. So the folds live in [`Producer::proof`], after the teardown, and the audio pass
//! carries no hashing at all.
//!
//! ## The period audit, and what each witness is worth
//!
//! The feeder reads the chain's two witness counters at handler entry, before anything else, the way
//! the reference does (`product_play_main.rs:746-760`): timer2 counts periods elapsed (it cascades
//! from timer1, so IRQ delivery cannot stall it) and timer1 is the chunk index inside the period, so
//! `TM1_DATA − TM1_RELOAD` is how far into the period the interrupt sat. That pair is classified
//! exactly as the witness classifies it (`:782-799`): a **coalesced overflow** is a period gap
//! greater than one — the re-arm was a whole period late, the repeat DMA replayed the buffer it
//! still had, the "inserted samples" fault — and a **late service** is a gap of one whose lateness
//! exceeds `geometry::REARM_GRACE_SAMPLES`, i.e. the DMA had already reloaded the old source and
//! this period replays a tail mid-waveform (the pop the 2026-10-19 hardware reading heard). Both are
//! part of the verdict (`:1865-1894`), not supporting evidence, and both are printed, so this ROM's
//! PASS means what `product-play.gba`'s PASS means. The handler pays two volatile reads and integer
//! compares for them: no multiply, no fold, no log.
//!
//! The two folds above are a **decode** witness. [`Producer::proof`] cold-restarts the gate track and
//! re-decodes it, so a MATCH says the decoder reproduces the bake's pins for that track; it does
//! **not** say those bytes reached the DMA — a ROM that had played track 2 would still MATCH. What
//! witnesses the bytes actually carried is the ring ledger (`pushed == consumed == expected`) plus
//! the boot-time pin cross-checks.
//!
//! ## What the ROM cannot witness, and what stands in for it
//!
//! The cart's own witnesses stop at the hand-off. The ring ledger says what `take_chunk` consumed;
//! the period audit says the re-arm beat the FIFO's grace; `old`/`content_at` say what the bytes
//! after a hand-off looked like. None of them can see the *audible stream* across a transition: a
//! pause tears the DMA down between periods and nothing in the cart samples what left the DAC, so a
//! chunk served at zero gain and a chunk of the cover are indistinguishable on the wire. The
//! transport's witness is therefore the **host model** (`tests/album_seam_host.rs`), which drives
//! the same `RingFeed` + `Transport` + double-buffer hand-off and records the post-gain bytes
//! exactly as they are handed to `rearm_dma`; `pcm`/`fifo` here are a **content/decoder** witness
//! (which bytes of which track the decoder produced) and are never cited for the transport. Sound
//! on a cartridge is AP-7's, by ear.

#![cfg_attr(target_arch = "arm", no_std)]
#![cfg_attr(target_arch = "arm", no_main)]

#[cfg(target_arch = "arm")]
extern crate alloc;

// `crash-probe`: the hardware diagnostic (HARDWARE-CRASH.md §6). A module of the
// bin, not of the lib: it is the app's own instrument, feature-gated like
// `deep-audit`, and re-implemented in app source per the §2.2/D4 rule that keeps
// `examples/album_probe` out of the app.
//
// The `#[path]` is explicit because this bin's root is a custom-named file
// (`album_play_main.rs`, not `main.rs`): rustc resolves the root's submodules
// relative to `src/`, so a bare `mod probe;` would look for `src/probe.rs`. It
// lives in the bin's own support directory instead.
#[cfg(all(feature = "crash-probe", target_arch = "arm"))]
#[path = "album_play_main/probe.rs"]
mod probe;

// `stack-hog`: §14 Fixture B, the hardware hog (HARDWARE-CRASH.md §13/§14; #238, #321). The same
// shape as `probe` above — a module of the bin, feature-gated like every other diagnostic — plus
// one more term: the fixture's claim is the *ULI2* decode path's depth, so it exists only on the
// ULI2 arm, and a `stack-hog` build that selects no ULI2 codec is refused below rather than
// linking a fixture that can never fire.
#[cfg(all(feature = "stack-hog", feature = "backend-uli2", target_arch = "arm"))]
#[path = "album_play_main/stack_hog.rs"]
mod stack_hog;

#[cfg(all(feature = "stack-hog", not(feature = "backend-uli2")))]
compile_error!(
    "stack-hog is the ULI2 decode-path fixture (HARDWARE-CRASH.md §14 Fixture B): the FLAC arm has no ULI2 decode stack to hog — build the ULI2 triple (make album-stack-hog-rom)"
);

#[cfg(target_arch = "arm")]
mod rom {
    use agb::display::{Graphics, Rgb, Rgb15};
    use agb::external::critical_section::{self, Mutex};
    use agb::interrupt::{Interrupt, add_interrupt_handler};
    use alloc::format;
    use alloc::vec;
    use alloc::vec::Vec;
    use core::cell::RefCell;

    use album_player::assets;
    use album_player::backend;
    use album_player::chrome;
    use album_player::focus_ring;
    use album_player::geometry;
    use album_player::glyphs;
    use album_player::keys;
    use album_player::layout;
    use album_player::meta::{Album, Track};
    use album_player::pcm::{FrameForm, PcmSource, SourceError};
    use album_player::position;
    use album_player::surface;
    use album_player::text;
    use album_player::transport::{
        SKIP_PRIME_CHUNKS, State, Step, Transport, pause_to_freeze_bound, take_to_handoff_bound,
    };
    use album_player::ui;
    // Only the `input-replay` arm reads its resume bound (see the `resume_bound` split below);
    // the fast player image does not import a name it never calls.
    #[cfg(feature = "input-replay")]
    use album_player::transport::resume_to_audio_bound;
    use gba_audio_hw::{
        AudioChain, CycleCounter, arm_audio_chain, clear_timer1_if, enable_sound, io_read_u16,
        rearm_dma, regs, teardown_audio,
    };
    // The content proofs are the `deep-audit` feature's whole body; without it this image does not
    // link the 64-bit folds at all, which is what `make album-player-rom` means by fast.
    #[cfg(feature = "deep-audit")]
    use gba_playback::checksum::{Fnv1a64, fold_i16le_stereo};
    #[cfg(feature = "deep-audit")]
    use gba_playback::playback::fold_bytes;
    use gba_playback::playback::{Chunk, RingFeed, convert_frame};

    // ------------------------------------------------- geometry, by shorter name
    //
    // Aliases, not definitions: every value is `geometry`'s, and `geometry` pins its own
    // derivation at compile time (`geometry.rs`'s `const _: () = assert!(…)` block). The short
    // names are here so this file reads like the reference ROM it is transcribed from.
    const CHUNK: usize = geometry::CHUNK_SAMPLES as usize;
    const FRAME_SAMPLES: usize = geometry::FRAME_SAMPLES as usize;
    const RING_CHUNKS: usize = geometry::RING_CHUNKS as usize;
    const RING_SAMPLES: usize = geometry::RING_SAMPLES as usize;
    const PREFILL_CHUNKS: usize = geometry::PREFILL_CHUNKS as usize;
    const PREFILL_SAMPLES: usize = geometry::PREFILL_SAMPLES as usize;
    const PERIOD_CYCLES: u32 = geometry::PERIOD_CYCLES;

    /// Timer1's latch as `arm_audio_chain` programs it: the counter runs *up* from the negative
    /// latch to its overflow, so `TM1_DATA − TM1_RELOAD` is how far into the current period the
    /// sample clock stands. That subtraction is the whole lateness measurement
    /// (`product_play_main.rs:305-308`).
    const TM1_RELOAD: u16 = 0u16.wrapping_sub(CHUNK as u16);

    /// The FIFO's half-full refill window — a hardware fact, so it does not scale with the rate. A
    /// re-arm inside it swaps the source before the repeat controller reloads; one later splices
    /// mid-waveform (`product_play_main.rs:310-315`; `geometry::REARM_GRACE_SAMPLES` owns it).
    const REARM_GRACE_SAMPLES: u32 = geometry::REARM_GRACE_SAMPLES;

    /// The chain this image programs, built from the app's **derived** geometry rather than from a
    /// hard-coded 560 (§4.2b): `gba-audio-hw` is parameterised precisely so the app's declared facts
    /// decide the clock, and a 32,768 Hz / 512-sample arm would be this same line with other inputs.
    const CHAIN: AudioChain = AudioChain::new(
        geometry::TICKS_PER_SAMPLE as u16,
        geometry::CHUNK_SAMPLES as u16,
    );

    /// **The track this image starts on: 0 for a product build, 1 for a gate arm.**
    ///
    /// The album starts at track 0, and §1's start-to-finish playthrough begins there. The gate's 1
    /// is the clock: track 0 is the 4.3-minute full master (`assets::TRACKS[0]`: 2,069 frames /
    /// 4,237,112 samples, 4:18), 8.6× the clip's 491,520 samples, so a scripted run starting at 0
    /// would play 9,457,264 album samples (~9.6 min) against 5,220,152 (~5.3 min) for no extra proof.
    /// `product-start` is the one knob `make album-player-rom` sets: the human artifact opens on the
    /// record's first track, while `album-rom`, `album-test` and every scene arm keep 1. The boot log
    /// prints the number this image actually used, so neither start can be read as the album's.
    #[cfg(feature = "product-start")]
    const START_TRACK: usize = 0;
    #[cfg(not(feature = "product-start"))]
    const START_TRACK: usize = 1;

    /// The audited whole-track fold's caps, in frames: **512** for one track, **1,024** for a whole
    /// proof pass.
    ///
    /// **These are a run-time budget, not a coverage claim about the album.** The arithmetic, not a
    /// guess: the gate track's 240 frames are measured at 812,370,488 c of cold fold, i.e. **3.39 M
    /// c/frame**. 512 frames is therefore ~1.74 G c per track and 1,024 the ~3.5 G c a whole pass may
    /// spend — against a gate run whose leash is 600 s (10.07 G cycles). The fixture's tracks 0 and 2
    /// point at the 4.3-minute master's blob (2,069 frames, ~7 G c, ~8.6x the gate track), so folding
    /// them is not a matter of patience but of fitting the run at all. A track past the cap is
    /// printed as `SKIPPED` with this arithmetic, its boot tripwire and the asset-region fold named
    /// as what did cover it, and is never reported as `MATCH`: the log line says "budget", so a
    /// reader cannot mistake it for a gap in the album's coverage.
    #[cfg(all(feature = "deep-audit", not(feature = "backend-uli2")))]
    const PROOF_FRAME_CAP: u32 = 512;
    /// See [`PROOF_FRAME_CAP`]: the whole pass's frame budget, so a fixture with many short tracks
    /// cannot make the gate's post-audio phase unbounded either.
    #[cfg(all(feature = "deep-audit", not(feature = "backend-uli2")))]
    const PROOF_FRAMES_TOTAL: u32 = 1_024;
    /// The ULI2 arm's caps, in **its** frames (512 samples). Same rule — a run-time budget, never a
    /// coverage claim — at this arm's per-frame cost: **~0.81 M c/frame** cold (measured on the ULI2
    /// fixture, 2026-12-07: 3,072 frames in 2,501,964,993 c, of which ~0.27 M is the re-decode and
    /// ~0.54 M the two folds). One track up to 4,096 frames (64 s at 32,768 Hz), and 4,096 for the
    /// pass (~3.3 G c, the FLAC arm's ~3.5 G c budget): that covers the gate script's two 30-second
    /// clips (1,920 frames each, padded to whole periods) and skips the two 4.3-minute masters
    /// (16,552 frames) exactly as the FLAC arm does.
    #[cfg(all(feature = "deep-audit", feature = "backend-uli2"))]
    const PROOF_FRAME_CAP: u32 = 4_096;
    /// See the ULI2 [`PROOF_FRAME_CAP`].
    #[cfg(all(feature = "deep-audit", feature = "backend-uli2"))]
    const PROOF_FRAMES_TOTAL: u32 = 4_096;
    /// The measured cold cost per frame the caps above were derived from, as the SKIPPED line
    /// prints it.
    #[cfg(all(feature = "deep-audit", not(feature = "backend-uli2")))]
    const PROOF_COST_PER_FRAME: &str = "3.39 M";
    /// See the FLAC [`PROOF_COST_PER_FRAME`].
    #[cfg(all(feature = "deep-audit", feature = "backend-uli2"))]
    const PROOF_COST_PER_FRAME: &str = "0.81 M";

    /// A track's frame count in the **chain's** frames. The FLAC pin is already per track (one
    /// `GAFP` blob per track); the ULI2 pin's `frames` is the whole stream's (one `ULA2` stream
    /// addresses every track), so a track's count is derived from its own samples — the bake pads
    /// every track to whole periods, so the division is exact.
    #[cfg(feature = "deep-audit")]
    fn track_frames(pin: &assets::TrackPin) -> u32 {
        #[cfg(feature = "backend-uli2")]
        {
            (pin.samples as usize).div_ceil(FRAME_SAMPLES) as u32
        }
        #[cfg(not(feature = "backend-uli2"))]
        {
            pin.frames
        }
    }

    /// The bytes a track decodes, as the proof's "already folded" key. FLAC: the packed blob's range
    /// (two aliased tracks are the same bytes, §15 Q15). ULI2: every track addresses the one stream,
    /// so the range alone would fold only the first visit; the track's own window is part of the key.
    #[cfg(feature = "deep-audit")]
    fn proof_key(pin: &assets::TrackPin) -> (u32, u32, u32) {
        #[cfg(feature = "backend-uli2")]
        {
            (pin.asset_off, pin.asset_len, pin.start_sample)
        }
        #[cfg(not(feature = "backend-uli2"))]
        {
            (pin.asset_off, pin.asset_len, 0)
        }
    }

    /// How many track visits the run keeps **for printing** — and for the content proof's work list.
    ///
    /// This is a bounded *print* buffer, and its depth is **not** any total's and **not a verdict**:
    /// the ledger's Σ and its hand-off count are running totals accumulated by
    /// [`Visits::begin`]/[`Visits::close`] over every visit, however many there are, and the census
    /// line prints `occurred=` beside `printed=` (R13: summing these rows made a print bound act as a
    /// gate, and a print bound cannot witness a wrong sample). The proof enumerates its work list
    /// from the rows that fitted, so the census is how the log says how much content the proof could
    /// have covered — that is a coverage statement, not a failure.
    const VISIT_LOG: usize = 24;

    /// How many skips the run keeps **for printing** (the first [`VISIT_LOG`] visits can hold at most
    /// one fewer).
    ///
    /// A bounded print buffer like [`VISIT_LOG`]: `Skips::ok()`'s terms are per record, so a session
    /// with more skips than this prints the first [`SKIP_LOG`] rows and a census line, and its verdict
    /// does not depend on how many rows fitted (R13).
    const SKIP_LOG: usize = 16;

    /// How many wire-watch **slots** the run has: one per in-flight transition, and [`SKIP_LOG`] of
    /// them so every transition that can own a log row owns its own latch.
    ///
    /// The depth is the fidelity claim, not a budget. A hand-off is at least `FADE_PERIODS +
    /// SKIP_PRIME_CHUNKS` periods after the one before it (the transport will not start a second
    /// transition while the first ramp is in flight), and a latch resolves `SKIP_PRIME_CHUNKS + 1`
    /// periods after its mark on a track that opens audibly, plus the track's own `head_silence` — so
    /// a correct run has two or three armed at once, and this pool is several times that. Exhausting
    /// it is a **named refusal** from `transition_hand_off`, never a silent overwrite: that overwrite
    /// is exactly R13's second defect.
    const WATCH_SLOTS: usize = SKIP_LOG;

    /// The cover's zeros: one whole chunk, pushed as real ring data (§4.4 step 4).
    const ZEROS: [u8; CHUNK] = [0u8; CHUNK];

    // ------------------------------------------------------------------ colors

    // The boot screen used to be `COLOR_RUNNING` — full white, "still working", with no text. 2a
    // The surface itself replaced it: §5.2's option (c) puts the chrome, the title band
    // and the `blank` region in front of a person before the first sample, so a cart that reached the
    // surface is unmistakably booted by what it *says* rather than by how bright it is. The two
    // verdict hues below are unchanged, and §5.6's rule is why they are the only colours a verdict
    // uses: the verifier cannot separate violet from blue, and both judgements ride the blue/yellow
    // axis on a screen whose word is the signal.
    /// PASSED: **full blue**. Against [`COLOR_FAIL`]'s full red, the pair rides the blue/yellow axis
    /// that deuteranopia and protanopia preserve — and the screen says `PASSED` either way, so the
    /// colour is decoration and the word is the signal.
    const COLOR_PASS: Rgb15 = Rgb::new(0, 0, 255).to_rgb15();
    /// FAILED: **full red**. See [`COLOR_PASS`].
    const COLOR_FAIL: Rgb15 = Rgb::new(255, 0, 0).to_rgb15();

    // ------------------------------------------------------------------ statics

    /// Ping-pong DMA payload, word-aligned (a DMA source must be), one buffer per channel per slot.
    /// `CHUNK` bytes per buffer per period; `next` lives in the same static so both sides see the
    /// same alternation (`product_play_main.rs:346-368`).
    #[repr(align(4))]
    struct SndBufs {
        l0: [u8; CHUNK],
        r0: [u8; CHUNK],
        l1: [u8; CHUNK],
        r1: [u8; CHUNK],
        next: usize,
    }

    impl SndBufs {
        const fn new() -> Self {
            Self {
                l0: [0u8; CHUNK],
                r0: [0u8; CHUNK],
                l1: [0u8; CHUNK],
                r1: [0u8; CHUNK],
                next: 0,
            }
        }
    }

    /// One in-flight transition's wire watch: the stamps `SkipRecord`/`AdvanceRecord` read, held by the
    /// **slot** that transition's hand-off armed rather than by a single global latch.
    ///
    /// A slot is armed by [`transition_hand_off`] (which takes the mark inside the hand-off's critical
    /// section) and freed by the record that owns it, through `watch_disarm`, when its own new track
    /// reaches the wire. The `armed` bit is [`Stats::watch_armed`]'s, not a field here: one place that
    /// says whether a slot is live, so the pool cannot disagree with itself.
    #[derive(Clone, Copy)]
    struct WatchSlot {
        /// The period (a `handler_entries` value) the hand-off's mark was taken at.
        at: u32,
        /// The first all-silent period after `at`; `0` = not seen yet (the same sentinel the probe uses,
        /// and why its raw `old_periods` had a floor of one).
        silent_at: u32,
        /// The first non-silent period after `silent_at`; `0` = not seen yet.
        new_at: u32,
        /// The period of the first chunk handed over **after** the cover countdown — the new track's own
        /// first chunk, by the machinery. `0` = not seen yet.
        ///
        /// This is the second half of a skip's measurement, and it exists because the wire cannot answer
        /// the first half alone: a track whose own head is digital silence (this fixture's master: its
        /// first non-zero sample is at 0.4539 s) is byte-identical to the cover, so "the first non-silent
        /// chunk" lags the transition by however long the track starts quiet. The feeder reads this off
        /// the hand-off gain's cover countdown, so it witnesses that the cover was exactly
        /// `SKIP_PRIME_CHUNKS` chunks and that the ramp started on the track's own first chunk rather than
        /// on a cover chunk.
        content_at: u32,
        /// `underflows` when the mark was taken: each record's delta is the whole claim.
        underflows_at: u32,
    }

    impl WatchSlot {
        /// A free slot. Arming overwrites it wholesale, so a stale stamp can never be read as a new one.
        const FREE: Self = Self {
            at: 0,
            silent_at: 0,
            new_at: 0,
            content_at: 0,
            underflows_at: 0,
        };
    }

    /// `RingFeed::new()` is `const` precisely so a consumer with no allocator in an interrupt can
    /// hold one in a static; the const argument resolves to `geometry::RING_SAMPLES`, so the host
    /// models instantiate the identical type (`product_play_main.rs:370-372`).
    static FEED: Mutex<RefCell<RingFeed<RING_SAMPLES>>> = Mutex::new(RefCell::new(RingFeed::new()));
    static BUFS: Mutex<RefCell<SndBufs>> = Mutex::new(RefCell::new(SndBufs::new()));

    /// The feeder's view of the audio: whether the producer is done, the underflow count (the
    /// judge), how many times it was entered, how many of those were a classified tail, and the
    /// period audit's counters.
    ///
    /// No `Default` derive — a `static` initialiser has to name every field, which is also the
    /// statement that they all start at zero (`product_play_main.rs:373-381`).
    struct Stats {
        /// Set by the producer in the same critical section as the final push. After that a short
        /// chunk is a classified tail rather than a hole.
        finished: bool,
        /// Periods served with silence while the producer still had work to do. **The judge.**
        underflows: u32,
        /// The handler's entry count (full, tail or starved period). Not a period count: the prime
        /// handed a chunk to the DMA *before* the chain was armed, so it is one fewer than the
        /// periods the track spans (`product_play_main.rs:389-390`). A resume's prime is the same
        /// again, which is why the hand-off ledger below adds the two.
        handler_entries: u32,
        tail_periods: u32,
        /// Samples the most recent chunk did not carry: the zero padding of a classified tail, and
        /// `0` for a full chunk. This is the first term of a track boundary's audible gap — the
        /// silence at the end of the last period that carried the outgoing track's audio.
        ///
        /// A `Starved` period leaves it alone on purpose: after a visit drains, the feeder serves
        /// starved periods before the hand-off, and the padding they follow is still the tail's.
        tail_padding: u32,
        /// `starved_periods` when the main loop observed a visit's drain and posted the advance.
        /// The delta to the hand-off is that boundary's starved count: the fade, the loop's
        /// detection, and nothing of the next track.
        advance_starved_at: u32,
        /// Periods the feeder entered with no ring data at all. One of these is the silence
        /// between a track's last sample and its hand-off: `finished` keeps it from
        /// being an underflow, but it is still a hand-off that carried nothing, so the hand-off
        /// ledger has to count it.
        starved_periods: u32,
        /// Chunk hand-offs the **main loop** made rather than the feeder: the boot prime, plus one
        /// per resume. `handler_entries + primes` is the number of chunks the DMA was handed, which
        /// is `ceil(n_samples / CHUNK)` whether or not the run was paused.
        primes: u32,
        /// Periods served in the epochs before the current one. `arm_audio_chain` reloads timer2
        /// from zero, so a resume starts a new epoch; without banking the old count the first entry
        /// after a resume would read a ~65,000-period gap and book it as coalesced overflows.
        periods_before: u32,
        // --- Period audit, in the reference's meaning and reading order
        // (`product_play_main.rs:394-412`). Timer2 cascades from timer1 and so counts hardware
        // periods even while IME is off: IRQ delivery cannot stall it, which makes it ground truth
        // for periods elapsed versus periods serviced.
        /// The last period count seen at handler entry.
        last_period: u16,
        /// Σ(period gap − 1) over handler entries: the re-arm was a whole period late, so the
        /// repeat DMA replayed the buffer it already had — the audible "inserted samples" fault.
        /// Counted, not smoothed: this is how "the ring absorbed a burst" is told apart from "the
        /// hardware lost a period".
        coalesced: u32,
        /// Entries whose `TM1_DATA` says the IRQ sat more than `REARM_GRACE_SAMPLES` past the
        /// overflow: the DMA had already reloaded the old source, so this period replays a tail and
        /// splices mid-waveform. A late re-arm *inside* the grace is harmless and is not counted.
        late_servicings: u32,
        /// The worst of those latenesses, in samples — timer1 cascades from the sample clock, so its
        /// counter is a sample counter.
        max_delay_samples: u32,
        // --- the transitions' wire watch (§4.4's "measured at AP-1, not asserted") ----
        //
        // The probe's idea, re-implemented in app source: latch the first all-silent chunk handed to
        // the DMA after a hand-off, and the first non-silent one after that, so `to_new` is read off the
        // bytes the DMA was given rather than off the producer's intentions. **One slot per in-flight
        // record**, because a single global latch is what made R13's second defect: a second hand-off
        // re-armed the watch and left the first record `open` with `content_at = 0`. The scan costs a
        // pass over both DMA slots, so it runs only while some slot is armed — an ordinary period pays
        // one mask compare.
        /// The wire watches, one per in-flight transition, as [`WatchSlot`] describes.
        watch: [WatchSlot; WATCH_SLOTS],
        /// Which of those slots are armed, as a bitmask: bit `i` is `watch[i]`. A `u16` because
        /// [`WATCH_SLOTS`] is [`SKIP_LOG`] = 16; the feeder walks the set bits, so a period with one
        /// armed slot costs one iteration rather than sixteen.
        watch_armed: u16,
        /// Samples `RingFeed::truncate()` has stepped over in this run. The session clock does not
        /// see them (`consumed` moves, `commit` does not), so this is the term that keeps
        /// `consumed == committed + dropped` exact with skips in the run.
        dropped_samples: u32,
        /// Samples of silence cover pushed as real ring data (§4.4 step 4): the other term the ring's
        /// ledger needs, because a cover chunk is pushed and consumed but is not track content.
        cover_samples: u32,
        /// Samples of *track content* pushed by the producer, over every visit.
        content_pushed: u32,
    }

    static STATS: Mutex<RefCell<Stats>> = Mutex::new(RefCell::new(STATS_ZERO));

    /// The power-on [`Stats`], and what a restart puts back (`END`, [`reset_session`]).
    const STATS_ZERO: Stats = Stats {
        finished: false,
        underflows: 0,
        handler_entries: 0,
        tail_periods: 0,
        tail_padding: 0,
        advance_starved_at: 0,
        starved_periods: 0,
        primes: 0,
        periods_before: 0,
        last_period: 0,
        coalesced: 0,
        late_servicings: 0,
        max_delay_samples: 0,
        watch: [WatchSlot::FREE; WATCH_SLOTS],
        watch_armed: 0,
        dropped_samples: 0,
        cover_samples: 0,
        content_pushed: 0,
    };

    /// The playback transport (§4.4): the state the main loop drives and the hand-off
    /// gain the feeder applies, in one cell — so "is the hand-off faded?" has exactly one answer.
    /// The feeder and the main loop are the only two borrowers, and each holds it for integer work.
    static TRANSPORT: Mutex<RefCell<Transport>> = Mutex::new(RefCell::new(Transport::new()));

    /// The verdict's numbers, read in one critical section.
    ///
    /// They have to come from one instant — the instant the drain is *observed* complete. The
    /// reference reads its ledger pair straight after its drain loop, before the teardown
    /// (`product_play_main.rs:1653-1656`); this image also takes the feeder's counts there, because
    /// the chain keeps raising the interrupt until it is stopped, so a read taken later folds
    /// post-drain silence periods into an entry count. The skip's wire watch is read in the same
    /// section, so "did the last skip resolve, and what was its underflow delta" comes from the same
    /// instant as the ledger.
    struct Observed {
        pushed: usize,
        consumed: usize,
        underflows: u32,
        handler_entries: u32,
        tail_periods: u32,
        starved_periods: u32,
        primes: u32,
        /// Periods in every epoch the run had (`periods_before + last_period`), so a paused run's
        /// count is the sum of its epochs rather than only the last one.
        hw_periods: u32,
        coalesced: u32,
        late_servicings: u32,
        max_delay_samples: u32,
        /// Samples `truncate()` stepped over, samples of silence cover pushed, and samples of track
        /// content the producer pushed: the three terms the ring's ledger is stated on once a run can
        /// skip. Read in the same instant as `pushed`/`consumed`, or they would not add up.
        dropped_samples: u32,
        cover_samples: u32,
        content_pushed: u32,
    }

    // ------------------------------------------------------------------ input

    /// The video-frame latch (§4.5, §10.4's sibling). The vblank handler increments it; the main
    /// loop and the position reader load it and compare against the frame they last served. **The
    /// counter is the latch**: one increment is both the "a frame started" event and the frame's
    /// number, so there is no second cell that could fall out of step and no flag that could be
    /// cleared before a reader looked at it.
    ///
    /// Deliberately in `.bss`, not `.iwram`: §4.5 records that the *audio* timer IRQ owns the
    /// tightest deadline in the system and the 4-byte `.iwram` ruling (§10.4) is spent on the
    /// session clock. One store per video frame, at AP-0's measured 280,896-cycle period, pays a
    /// couple of EWRAM wait states — 0.001% of the frame it paces.
    static mut FRAME_LATCH: u32 = 0;

    /// `CHROME-OBJ`'s present, timed by the vblank handler to the cycle (§11 note (5), ruling 3's
    /// A/B reads it). Handler-owned; read once after the run.
    struct PresentTiming {
        timed: u32,
        preempted: u32,
        sum: u64,
        worst: u32,
    }

    static mut OBJ_PRESENT_TIMING: PresentTiming = PresentTiming {
        timed: 0,
        preempted: 0,
        sum: 0,
        worst: 0,
    };

    /// The ROM main's single cold paint batch (W3.4a). Const-initialised in `.ewram` rather than
    /// `Box::new(Writes::new())`: the box form constructs a full 3,608 B `Writes` in the caller's
    /// frame before moving it to the heap, and that temporary is what made the boot frame large.
    #[unsafe(link_section = ".ewram")]
    static mut UI_WRITES: surface::Writes = surface::Writes::new();

    /// The whole-run cold residents, const-initialised in `.ewram` (W3.4a). `Box::new(T::new())`
    /// leaves a full `T` on the caller's stack before the move; these are the same EWRAM wait
    /// states without a construction temporary. `Producer` and its source stay on the stack.
    #[unsafe(link_section = ".ewram")]
    static mut SCREEN: surface::Surface = surface::Surface::new();
    #[unsafe(link_section = ".ewram")]
    static mut VISITS: Visits = Visits::new();
    /// `VIZ`'s main-loop half: the feed (the last reading's frame and tick, the run's counts and
    /// cost) and the visualiser scenes' models, touched once a video frame. EWRAM like the other
    /// loop ledgers; the vblank half's shadow is `viz::arm::SHADOW`.
    #[unsafe(link_section = ".ewram")]
    static mut VIZ_FEED: album_player::viz::feed::Feed = album_player::viz::feed::Feed::new();
    #[unsafe(link_section = ".ewram")]
    static mut VIZ_LIVE: album_player::ui::scene::live::Live =
        album_player::ui::scene::live::Live::new(album_player::viz::STYLE);

    /// `VIZ`'s per-frame work, the part the `viz:` row's `update_worst=` times: one reading from the
    /// feed, handed to the scenes and the pulse inside the shadow's critical section.
    ///
    /// **Out of line on purpose (measured 2026-12-09).** Inlined into the ROM's main loop, this
    /// work's cost moved with unrelated code elsewhere in that function: adding the backdrop (§8.1 R3),
    /// which puts no line in this path, raised the bracket from 4,621 c to 5,416 c worst and
    /// 3,119 c to 3,386 c mean, the same with BG3 shown or hidden, i.e. a register-allocation
    /// change in the 42 KB function, not work. A function of its own keeps its code fixed: out of
    /// line, with the backdrop, the bracket reads 4,803 c worst and 3,263 c mean, inside AP-6's 2 %
    /// (5,242 c at the ULI2 period).
    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    fn viz_update(
        viz: &gba_viz::Alvz1<'static>,
        feed: &mut album_player::viz::feed::Feed,
        live: &mut album_player::ui::scene::live::Live,
        frames: u32,
        playing: bool,
        album_sample: u32,
        scene: surface::SceneId,
        cover_shown: bool,
    ) {
        let reading = feed.read(viz, frames, playing, album_sample);
        album_player::viz::arm::publish(|shadow| live.react(scene, cover_shown, &reading, shadow));
    }
    #[unsafe(link_section = ".ewram")]
    static mut SKIPS: Skips = Skips::new();
    #[unsafe(link_section = ".ewram")]
    static mut ADVANCES: Advances = Advances::new();
    #[unsafe(link_section = ".ewram")]
    static mut FOCUS_EVENTS: [FocusEvent; FOCUS_LOG] = [FocusEvent {
        frame: 0,
        pane: ui::Pane::Chrome,
        item: 0,
        cells: 0,
    }; FOCUS_LOG];
    #[unsafe(link_section = ".ewram")]
    static mut PAUSES: Pauses = Pauses::new();

    /// The input seam's ISR half, installed for exactly the window in which the audio clock runs.
    ///
    /// `Some` between the chain being armed and the timer chain being stopped; `None` during boot
    /// (there is no audio clock to measure a sample against, and no track to act on) and after the
    /// run (nothing may keep sampling into a stopped timer, and the numbers the log prints must be
    /// the ones the run produced).
    static INPUT: Mutex<RefCell<Option<Input<RomSource>>>> = Mutex::new(RefCell::new(None));

    /// `END` (ALBUM-UI.md §7.5): put every per-session static back to its power-on value, so the
    /// next session's boot starts from the state a power-on does. Called with the chain stopped and
    /// the seam removed, so neither interrupt half can see a field mid-reset.
    ///
    /// **Out of line on purpose.** `Visits` and its siblings are rebuilt from their `const`
    /// constructors, and those temporaries must live in this frame for the length of the call, not
    /// join `main`'s frame for the whole run: the ULI2 arm's stack is 6,392 B (`AGENTS.md` gotcha
    /// 13). The ring is reset in place for the same reason; at 2 × `RING_SAMPLES` bytes it cannot be
    /// a temporary at all.
    ///
    /// **Kept, on purpose:** `FRAME_LATCH` (the video clock is the cart's, not the session's), the
    /// OBJ present counters (whole-cart totals), and `viz::arm::SHADOW`, which holds the backdrop's
    /// `Select` state that §7.5 rules survives a restart.
    #[inline(never)]
    fn reset_session() {
        critical_section::with(|cs| {
            FEED.borrow_ref_mut(cs).reset();
            BUFS.borrow_ref_mut(cs).next = 0;
            *STATS.borrow_ref_mut(cs) = STATS_ZERO;
            *TRANSPORT.borrow_ref_mut(cs) = Transport::new();
        });
        position::reset();
        // SAFETY: the main thread is these statics' only user, and the session that borrowed them
        // has ended; the next borrow is taken after this returns.
        unsafe {
            core::ptr::addr_of_mut!(VISITS).write(Visits::new());
            core::ptr::addr_of_mut!(SKIPS).write(Skips::new());
            core::ptr::addr_of_mut!(ADVANCES).write(Advances::new());
            core::ptr::addr_of_mut!(PAUSES).write(Pauses::new());
        }
    }

    /// `END`'s leak witness: the address of a fresh one-word heap block, printed at each session's
    /// prompt. agb's allocator reuses freed blocks, so a session that left a block behind moves this
    /// address; equal addresses across sessions are the "no heap growth" reading (§7.5).
    #[inline(never)]
    fn heap_probe() -> usize {
        let probe = alloc::boxed::Box::new(0u32);
        core::ptr::from_ref::<u32>(&probe) as usize
    }

    /// `END`'s second leak witness (§7.5): the producer's five buffers are the largest blocks a
    /// session allocates, and they come after everything else the session puts on the heap, so a block
    /// the previous session left behind moves at least one of them. Reading their own addresses costs
    /// no allocation, unlike a wide probe, which could fail on a full heap. Out of line because the
    /// formatting arguments cost `main`'s frame 192 B when the row was written in place.
    #[inline(never)]
    fn log_producer_heap(session: u32, producer: &Producer<'_>) {
        agb::println!(
            "[album-rom] heap: session={} producer={:p},{:p},{:p},{:p},{:p}",
            session,
            producer.interleaved.as_ptr(),
            producer.left.as_ptr(),
            producer.right.as_ptr(),
            producer.bytes_l.as_ptr(),
            producer.bytes_r.as_ptr()
        );
    }

    /// The shipped arm samples the keypad; `input-replay` swaps the compiled-in script in.
    #[cfg(not(feature = "input-replay"))]
    type RomSource = keys::Hardware;
    #[cfg(feature = "input-replay")]
    type RomSource = keys::Replay;

    /// The re-arm slack, in samples of the audio clock: `TM1_DATA` counts one tick per sample, so a
    /// bracket of two readings is the handler's duration in samples, and this is what it is compared
    /// against (`geometry::REARM_GRACE_SAMPLES`, hardware rather than a knob).
    const _: () = assert!(REARM_GRACE_SAMPLES == 16);

    /// The vblank handler: sample the keypad, run the input machine, and measure what that cost the
    /// audio clock.
    ///
    /// **Why the sample lives here.** One producer frame measured 1.04–1.09 M cycles of
    /// uninterruptible decode — 3.7–3.9 of AP-0's 280,896-cycle video frames — so a main loop cannot
    /// observe the keypad once per frame at any poll rate. The vblank handler is the only code in
    /// this system that runs at video rate, so the sample moves here and the main loop consumes what
    /// it posts (`Input::take`).
    ///
    /// **The floor, in full.** §4.4's observable is *not* three video frames, which is what an
    /// earlier version of this comment claimed by counting only the sample and the period boundary.
    /// The chain is: the debounce frame (≤ 1 video frame, `detect_max`), **plus the wait for the main
    /// loop to take the post** — the consumer runs at producer cadence, so that leg is one producer
    /// frame, 3.7–3.9 video frames (`take_max`) — plus the boundary the transition cannot straddle
    /// (one period = 2.04 video frames, `boundary_max`). The ROM prints all three and their sum; the
    /// `reaction` verdict term gates each against its bound, and the sum is ~18 video frames ≈ 306 ms
    /// end to end once the skip's 5-period cover is added. None of these legs can be removed: the
    /// sample is a vblank's, the take cannot pre-empt a decode frame, and a transition may not
    /// straddle a period.
    ///
    /// **What it costs the audio, and how that is known rather than hoped.** This handler and the
    /// feeder are both IRQs at the same priority, so a timer1 overflow that is pending while this
    /// runs *waits*: ARM7TDMI has no nested interrupts. The shipped margin is
    /// `geometry::REARM_GRACE_SAMPLES` = 16 samples of the sound FIFO's half-full window, and a
    /// re-arm later than that splices mid-waveform. So the handler brackets its whole body with the
    /// audio clock — timer1 is the sample counter inside the period and timer2 the period counter
    /// (it cascades from timer1) — and the worst bracket is part of the verdict, not a remark: a
    /// worst past the grace fails the run. The grace is hardware, not a knob (`geometry.rs`), so the
    /// handler fits inside it or this step is not done.
    ///
    /// It draws no cell, logs nothing, allocates nothing, divides nothing, and touches no DISPCNT and
    /// no tile or map VRAM. Since `VIZ` it does present one thing: the visualiser's shadow
    /// (`viz::arm::present`) — up to fifteen palette words of the meter's bank, `BLDCNT`
    /// and `BLDY` — which is the VBlank-presentation shape §5.7 rules for anything that moves every
    /// frame, and it sits inside the bracket below so the grace term prices it.
    fn vblank(cs: critical_section::CriticalSection<'_>) {
        // The audio clock, read *first*: the measurement's whole point is how long the interrupt
        // sat, and any work before it would be outside the answer.
        let entry = audio_clock();
        // `crash-probe`: sample the stack at the handler's shallowest point — the
        // IRQ depth the main loop's own sampling cannot see (HARDWARE-CRASH.md §6.2).
        #[cfg(feature = "crash-probe")]
        crate::probe::sample_sp_irq();
        // `stack-probe` (PV-13, #321's first piece): the vblank handler's entry SP,
        // the IRQ half of the fatal total — the handler stacks on whatever SP the
        // interrupted code left (§13 fact 2). The slot is written by this handler
        // alone (disjoint from the decode ids), so the monotonic min stays a single
        // writer per slot.
        #[cfg(all(feature = "stack-probe", feature = "backend-uli2", target_arch = "arm"))]
        backend::uli2::stack_probe::sample(backend::uli2::stack_probe::VBLANK);
        // SAFETY: one writer (this handler) and one aligned 32-bit read-modify-write, which is
        // atomic on ARM7TDMI. The readers' loads are the same-aligned read on the other side.
        let latch = unsafe {
            FRAME_LATCH = FRAME_LATCH.wrapping_add(1);
            FRAME_LATCH
        };
        // `CHROME-OBJ` (§5.7, §11 note (5)): copy the chrome's OAM range if it changed and the main
        // loop is not writing it — one DMA3 of 108 words, or a counted deferral, never a wait. Ahead of
        // the seam's check so a boot-time change is never stranded; inside the bracket once the run's
        // seam exists, so the grace term prices it like the keypad read.
        //
        // Timed to the cycle (`audio_cycles_now`, timer0 inside the sample) when it copies: the
        // handler's own bracket is whole samples (512 c at the ULI2 rate), too coarse for a ~900 c
        // transfer, and ruling 3's IWRAM/EWRAM A/B is decided by this number. A bracket a period
        // boundary landed in is counted, not timed — the same rule as `VIZ`'s `update_worst`.
        let before = audio_cycles_now();
        // Only once the run's seam exists: before it the audio clock is not running, and a reading
        // there would be a zero, not a cost.
        let copied = album_player::chrome_obj::arm::present();
        let after = audio_cycles_now();
        if copied && INPUT.borrow_ref(cs).is_some() {
            // SAFETY: handler-owned; the main loop reads it after the run.
            let t = unsafe { &mut *core::ptr::addr_of_mut!(OBJ_PRESENT_TIMING) };
            if after.0.1 == before.0.1 {
                let c = audio_cycles_between(before, after);
                t.timed = t.timed.saturating_add(1);
                t.sum = t.sum.saturating_add(u64::from(c));
                t.worst = t.worst.max(c);
            } else {
                t.preempted = t.preempted.saturating_add(1);
            }
        }
        let mut slot = INPUT.borrow_ref_mut(cs);
        // Boot, and after the run: the latch above and the chrome's present are the whole job.
        let Some(input) = slot.as_mut() else {
            return;
        };
        input.sample(latch);
        // `VIZ` (§8): present the visualiser's shadow — a few palette words and three registers,
        // only while the run is playing. Inside the bracket, so its cost is the handler's measured
        // worst and the grace term gates it like the keypad read.
        album_player::viz::arm::present(cs);
        input.record_handler(handler_samples(entry, audio_clock()));
    }

    /// A stable `(samples, periods)` pair from the audio clock: `TM1_DATA` (the sample inside the
    /// period), `TM2_DATA` (the periods elapsed, cascaded from timer1), and `TM1_DATA` again — with a
    /// retry when the first reading was on the far side of a period boundary, so the pair is never
    /// torn.
    ///
    /// The retry is the same discipline as `CycleCounter::read`'s re-read, and it is needed even
    /// though this handler is short: without it a boundary inside the four I/O reads of a bracket
    /// would pair an old sample with a new period, which is exactly what the measured first run of
    /// this step looked like — a worst of 64,977 samples for a handler that took one.
    fn audio_clock() -> (u16, u16) {
        // SAFETY: fixed I/O addresses, read only.
        let mut samples = unsafe { io_read_u16(regs::REG_TM1_DATA) };
        let mut spins = 0;
        loop {
            // SAFETY: as above.
            let periods = unsafe { io_read_u16(regs::REG_TM2_DATA) };
            // SAFETY: as above.
            let again = unsafe { io_read_u16(regs::REG_TM1_DATA) };
            if again >= samples || spins == 2 {
                return (again, periods);
            }
            samples = again;
            spins += 1;
        }
    }

    /// The audio clock to the CPU cycle: an [`audio_clock`] reading plus timer0, which runs at `/1`
    /// and overflows once per sample, so its value is the cycles into the current sample. Timer0 is
    /// read on both sides of the clock; if it wrapped in between, the pair could disagree by a
    /// sample, so the reading is retaken (bounded, like `audio_clock`'s own retry). No new hardware:
    /// the chain's own timers, read only.
    fn audio_cycles_now() -> ((u16, u16), u16) {
        for _ in 0..3 {
            // SAFETY: fixed I/O address, read only.
            let before = unsafe { io_read_u16(regs::REG_TM0_DATA) };
            let clock = audio_clock();
            // SAFETY: as above.
            let after = unsafe { io_read_u16(regs::REG_TM0_DATA) };
            if after >= before {
                return (clock, after);
            }
        }
        let clock = audio_clock();
        // SAFETY: as above.
        (clock, unsafe { io_read_u16(regs::REG_TM0_DATA) })
    }

    /// CPU cycles between two [`audio_cycles_now`] readings: whole samples from the audio clock, and
    /// the difference of timer0's position inside its sample. Exact for brackets far shorter than
    /// a period's worth of samples, which is the only use (`VIZ`'s `update_worst`).
    fn audio_cycles_between(entry: ((u16, u16), u16), exit: ((u16, u16), u16)) -> u32 {
        let samples = handler_samples(entry.0, exit.0);
        (samples * geometry::TICKS_PER_SAMPLE + u32::from(exit.1))
            .saturating_sub(u32::from(entry.1))
    }

    /// The handler's duration in samples of the audio clock, from two [`audio_clock`] readings.
    ///
    /// Timer1 **does not wrap to zero**: it reloads to `TM1_RELOAD` at every overflow, so a plain
    /// subtraction across a period boundary is 559 samples too large rather than one sample — the
    /// bug this step's first run printed. Timer2 counts the boundaries, so the elapsed time is the
    /// part of the old period still to run, the part of the new one already run, and any whole
    /// periods in between. The result is exact for any bracket shorter than 65,536 periods (38
    /// minutes), which is what "bounded" means here.
    fn handler_samples(entry: (u16, u16), exit: (u16, u16)) -> u32 {
        let (entry_samples, entry_periods) = entry;
        let (exit_samples, exit_periods) = exit;
        let periods = u32::from(exit_periods.wrapping_sub(entry_periods));
        if periods == 0 {
            u32::from(exit_samples.wrapping_sub(entry_samples))
        } else {
            let before = u32::from(entry_samples.wrapping_neg());
            let after = u32::from(exit_samples.wrapping_sub(TM1_RELOAD));
            (periods - 1) * CHUNK as u32 + before + after
        }
    }

    /// The latch's current value, with no critical section needed (see [`vblank`]).
    fn frame_latch() -> u32 {
        // SAFETY: read only; an aligned 32-bit load is atomic on ARM7TDMI.
        unsafe { FRAME_LATCH }
    }

    /// Wait for the next video frame (`BOOT`'s wait — nothing else uses it, because the run's loop is
    /// never waiting for a frame; it is waiting for the ring).
    ///
    /// The counter is [`FRAME_LATCH`], which the vblank handler bumps before it consults the seam, so it
    /// is a video-frame clock from the first frame of boot — which is exactly what a prompt's wait has to
    /// be counted in, and it is the same counter the run's own cadence rows use. HALT rather than a spin:
    /// the listener may take a minute to press Start, and a minute of busy CPU buys nothing. The frame
    /// boundary is still detected by the counter, not by the wake-up, because a stopped CPU resumes on any
    /// enabled interrupt and only vblank is the one we are waiting for.
    fn wait_frame() {
        let before = frame_latch();
        while frame_latch() == before {
            // BIOS Halt (Thumb SWI 0x02): the CPU stops until the next enabled interrupt. The vblank
            // handler was registered before the manifest was read, so an interrupt source is enabled and
            // this cannot sleep past a frame. Not SWI 0x03 — that is **Stop**, which sleeps the system
            // until a keypad/serial/cartridge interrupt; `mgba-test-runner` happens to treat it as a
            // halt, but desktop mGBA (and hardware) do not, so the boot prompt shut the game down.
            // `agb::halt` also declares the SWI's register clobbers, which bare `asm!` did not.
            agb::halt();
        }
    }

    /// AP-0's measured video period, in cycles: one commit per frame is a vblank halt at 280,896 c,
    /// 59.73 Hz (`examples/album_probe/README.md`). The unit the cadence gate counts in, and the
    /// unit the action floor is stated in.
    const VIDEO_PERIOD_CYCLES: u32 = 280_896;

    /// The largest gap between two input samples the ROM can show, in video frames: **one**, because
    /// the sample is the vblank handler's and the handler runs on every vblank.
    ///
    /// The limit here was five, and it was five for a measured reason: a main-loop poll
    /// cannot happen inside a producer frame's 1.04–1.09 M cycles (3.7–3.9 video frames), so one
    /// poll per frame was unreachable from the loop. Moving the sample into the ISR is exactly what
    /// replaces that number, so the gate tightens to the property the ISR has: a gap of two means a
    /// vblank was missed — the handler did not run at all — and the run fails rather than reporting
    /// a slower rate as a pass.
    const MAX_SAMPLE_GAP: u32 = 1;

    /// The wait for the next audio period boundary, in video frames: **one period, rounded up to a
    /// frame**. §4.4's action floor — an action may not change what the DMA is playing mid-buffer,
    /// so it waits for the boundary the feeder already owns.
    ///
    /// **Neither input is an emulator measurement.** `PERIOD_CYCLES` is this build's chain geometry
    /// (`geometry.rs`'s derivation: 512 samples × 512 ticks = 262,144 on the ULI2 chain, 560 × 1,024
    /// = 573,440 on the FLAC one) and `VIDEO_PERIOD_CYCLES` is the vblank hardware's own 280,896
    /// cycles, so this is the same wait on a cartridge as on mGBA. It is therefore kept as a derived
    /// bound rather than demoted (R13: an emulator-derived bound is not a product property; this one
    /// is not emulator-derived).
    ///
    /// **The value is 1 or 3, and which one is the chain's** (issue #224): a ULI2 period is shorter
    /// than a vblank frame (262,144 < 280,896), so the wait is one frame; a FLAC period spans 2.04
    /// frames, so it is three. The old `assert!(MAX_BOUNDARY_FRAMES == 3)` was the FLAC arm's number
    /// wearing a general name, and it made `--bin album-play` refuse to compile on the ULI2 chain for
    /// a *true* arithmetic result. Both pins are kept, one per shape, so a geometry change is still a
    /// compile error rather than a silent bound change.
    const MAX_BOUNDARY_FRAMES: u32 =
        (PERIOD_CYCLES + VIDEO_PERIOD_CYCLES - 1) / VIDEO_PERIOD_CYCLES;
    #[cfg(feature = "shape-uli2")]
    const _: () = assert!(MAX_BOUNDARY_FRAMES == 1);
    #[cfg(not(feature = "shape-uli2"))]
    const _: () = assert!(MAX_BOUNDARY_FRAMES == 3);

    /// The margin a main-loop pass's cycle bound allows over the run's own worst producer frame:
    /// **one video frame**, 280,896 cycles.
    ///
    /// The bound is `pass ≤ producer frame + PERIOD_CYCLES + PASS_MARGIN_CYCLES`, and its first two
    /// terms are the pass's decode and the loop's flow-control quantum (an action waits for a period
    /// boundary, a fade and its deferral are period-granular). The margin is the pass's *other*
    /// work — the frame slice served at the top of the pass: the take (one critical section and one
    /// transport entry), one position read, the transport's tick, the watched records' resolve scan
    /// and one paint sample per latched frame. All of that is bounded by the service of one vblank,
    /// so one video frame is its derivation rather than a guess.
    ///
    /// **Why the ceiling is no longer a constant measured on mGBA.** It used to be
    /// `MAX_PASS_FRAMES = 4 + 1 + 1`: four whole video frames for the measured 1.04–1.09 M-cycle
    /// producer frame plus the pass's two latch edges. mGBA models no cartridge wait states (R3), so
    /// a cart's pass is strictly longer in cycles and that ceiling would have failed `reaction` on a
    /// *correct* cartridge — a red louder than its witness (R13). The bound is now measured by the
    /// run that is gated (the worst producer frame and the worst pass, both on the audio clock), so
    /// it moves with the machine instead of against it.
    ///
    /// **Gated to the replay arm, and that is not papering over a gap.** All three of its consumers are
    /// `input-replay`: `pass_bound_cycles`, the `input:` bound row printed beside the cycles, and
    /// `reaction_ok`'s FAIL text — the shipped arm has no scripted press to gate a pass against, so it
    /// computes no pass bound. Left ungated it is a warning in `make album-player-rom`, the one build a
    /// person sits in front of, and a warning they see every day is what hides the warning they needed.
    /// One `cfg`, the same feature, beside the two functions that already carry it.
    #[cfg(feature = "input-replay")]
    const PASS_MARGIN_CYCLES: u32 = VIDEO_PERIOD_CYCLES;

    /// The cycle ceiling a main-loop pass is gated against, from the run's own measured worst
    /// producer frame: one frame of decode + one period of flow control + one vblank of frame
    /// service (see [`PASS_MARGIN_CYCLES`]). Not a `const`: both inputs are this run's measurements.
    /// `input-replay` only, because only that arm has a scripted press whose term gates the bound.
    #[cfg(feature = "input-replay")]
    fn pass_bound_cycles(producer_max_cycles: u32) -> u32 {
        producer_max_cycles
            .saturating_add(PERIOD_CYCLES)
            .saturating_add(PASS_MARGIN_CYCLES)
    }

    /// A cycle count in whole video frames, rounded up — the unit the log prints beside the cycles so
    /// the bound can be read against a screen's refresh rate. One divide, in the report path only.
    #[cfg(feature = "input-replay")]
    fn frames_of(cycles: u32) -> u32 {
        (cycles + VIDEO_PERIOD_CYCLES - 1) / VIDEO_PERIOD_CYCLES
    }

    /// Video frames from a detection to the next audio period boundary.
    ///
    /// `cycles` is what is left of the current period, so it is at most `PERIOD_CYCLES` and the answer
    /// is `1..=MAX_BOUNDARY_FRAMES` — three on the FLAC chain, **one** on the ULI2 one, where a period
    /// is shorter than a vblank frame, so the first branch is the only one that can take. Two compares
    /// are therefore exact for either chain, and there is no divide on a measured path (§6).
    fn frames_to_boundary(cycles: u32) -> u32 {
        if cycles <= VIDEO_PERIOD_CYCLES {
            1
        } else if cycles <= 2 * VIDEO_PERIOD_CYCLES {
            2
        } else {
            3
        }
    }

    /// The producer loop's wedge bound, in passes with a full ring and no frame due. The deepest
    /// legitimate wait is one frame's drain (~3.7 audio periods), so this is the ring's depth plus
    /// two frames' worth of passes — bounded so a wedge fails visibly instead of at the harness
    /// timeout, which is what the bounded `wait_for_room` was for.
    const WEDGE_PASSES: u32 = (RING_CHUNKS as u32 + 2) * 4096;

    /// How long a pending scene paint may wait, in video frames, before it is forced onto a pass
    /// that also carries a producer frame (ALBUM-UI.md §9.2, ALBUM-PLAYER.md §10.6).
    ///
    /// This is a **caller ruling**, not an optimisation: *visible lag is not important for this
    /// project; only audible artifacts are.* Without it the "a pass carries a frame or a paint" rule
    /// degenerates into "never paint" whenever the transport is behind — a wedge no existing leg
    /// would catch. 20 video frames ≈ 335 ms at 59.73 Hz. A forced paint is clamped to
    /// [`surface::PAINT_CELLS_PER_PASS`], so forcing never puts more than the budget beside a frame.
    ///
    /// The deadline is applied **one pass early** (this pass's wait plus the previous pass's span),
    /// because a pass cannot be preempted mid-frame: waiting for the first pass *at* 20 can paint at
    /// 21–24 on a run whose passes are a producer frame long, which is a pass's granularity rather
    /// than a liveness failure. Forcing early keeps `wait_max ≤ 20` true as measured.
    const PAINT_DEADLINE_FRAMES: u32 = 20;

    /// How many input events this ROM keeps for its end-of-run log.
    ///
    /// Bounded on purpose: an `agb::println!` is a semihosting trap, and this list is filled from
    /// the producer loop — the one place the module docs forbid logging. So the edges are *recorded*
    /// on the audio path and *printed* after the teardown, which is the same discipline the two
    /// content folds follow for a cost reason and this follows for a latency reason.
    const EDGE_LOG: usize = 16;
    /// Focus changes recorded for the end-of-run report. Bounded for [`EDGE_LOG`]'s reason: a print
    /// in the loop is a semihosting trap, so the rows are kept here and printed after the drain.
    const FOCUS_LOG: usize = 24;

    /// One recorded input event: the video frame it landed on, the mask, and whether it was a
    /// repeat rather than an edge.
    struct KeyEvent {
        frame: u32,
        mask: u16,
        repeat: bool,
    }

    /// One focus change, recorded with the cells it cost and printed after the drain (ALBUM-UI.md
    /// §8.1 F6/F7's `focus:` row).
    #[derive(Clone, Copy)]
    struct FocusEvent {
        frame: u32,
        pane: ui::Pane,
        item: usize,
        cells: usize,
    }

    /// The input seam's ROM half as the vblank handler sees it: a source, the platform-free
    /// [`keys::Sampler`] (machine + pending event + frame stamp), the frame accounting, and the
    /// measurements the log prints.
    ///
    /// **Inert by design.** Without a playback state machine a [`ui::Action`] here is
    /// detected, stamped, posted, taken and counted, and changes nothing: pressing Start does not
    /// pause, Right does not skip. That is the step's contract — the sample moved into the ISR, and
    /// the audio numbers are the acceptance test — and it is what lets the sample's cost be measured
    /// against a source whose behaviour is already known exactly.
    struct Input<S: keys::KeySource> {
        source: S,
        sampler: keys::Sampler,
        /// The latch the previous sample served.
        served: u32,
        /// Whether the cadence window is open: `true` from the first sample of the audio window.
        ///
        /// `BOOT` is why this is a flag rather than "is this the first sample ever". The boot screen
        /// samples the same machine ([`boot_frame`](Self::boot_frame)) because F13 requires it — a key
        /// held at the prompt is held in the run's first pass — so the sampler's frame stamp and the
        /// script's clock continue across the prompt. The *cadence* accounting may not: the samples on
        /// either side of the prompt are separated by everything between it and the arm (the prefill is
        /// tens of video frames), and the gate's claim is that two samples inside the audio window are
        /// never more than one frame apart. [`open_window`](Self::open_window) starts that window at the
        /// arm, which is what the first-sample rule means for a run with no boot at all.
        window_open: bool,
        /// The sampler's count when [`open_window`](Self::open_window) ran: the boot screen's
        /// frames. [`seam_sampled`](Self::seam_sampled) subtracts it, so the verdict's paint term
        /// compares the paint reader with the frames the *seam* sampled and the prompt's frames are
        /// not slack in it (`BOOT` × W3.4b's install-frame fix).
        boot_sampled: u32,
        /// Σ(latch deltas) over the frames served after the first: the cadence line's denominator.
        frames: u32,
        /// The largest latch delta between two consecutive samples, in video frames.
        max_gap: u32,
        /// The worst bracket of the handler body, in samples of the audio clock.
        worst_handler: u32,
        /// The largest frame distance from a scripted mask transition to its press being detected.
        /// Only a script knows when a press was supposed to happen, so only the REPLAY arm measures
        /// it (and the host twin pins the arithmetic).
        #[cfg(feature = "input-replay")]
        detect_max: u32,
        /// The largest wait, in video frames, from a detection to the next period boundary.
        boundary_max: u32,
        /// The latch of the vblank that posted the action now in the slot. It is what makes the
        /// ISR→consumer half of the lateness measurable: `Input::take` subtracts the latch it reads
        /// from this one, and the consumer runs at producer cadence, not video cadence. Measured
        /// beside `detect_max` and for the same reason: only a scripted run has a press to time.
        #[cfg(feature = "input-replay")]
        posted_latch: u32,
        /// The largest wait, in video frames, from a post to the main loop taking it. **This is the
        /// term the previous log did not have**: the action is taken at the top of a pass, after the
        /// producer's inner loop, and one producer frame is 3.7–3.9 video frames of uninterruptible
        /// decode, so a press cannot be served inside the frame it was detected on.
        #[cfg(feature = "input-replay")]
        take_max: u32,
        /// The largest main-loop pass, in video frames: the bound [`Self::take_max`] is gated
        /// against, measured by this run rather than chosen here.
        #[cfg(feature = "input-replay")]
        pass_max: u32,
        /// The largest main-loop pass, in **cycles of the audio clock**, over **every** pass of the
        /// run — scene entries included. This is the number a press waits behind
        /// ([`Self::take_max`]'s bound, `pass_periods`) and it is measured on every arm: a
        /// cartridge's skips are gated against the burst length derived from it too.
        pass_max_cycles: u32,
        /// The largest pass that did **not** paint a scene entry. The `reaction` term's cost leg is
        /// gated against this one, and the reason is a measurement rather than a convenience —
        /// `album-card-test` reported a scene pass at 2 008 064 c against a bound of 2 007 360 c while
        /// every steady pass in the same run was under 1.22 M c, and the bound
        /// ([`pass_bound_cycles`]: one producer frame + one period of flow control + one vblank of
        /// frame service) has no term for a 480-cell region fill. A bound that does not model the
        /// thing it measures fails a correct run; this split is the fix, and the *event* pass is
        /// measured beside it ([`Self::event_passes`], [`Self::event_max_cycles`]) and printed, so
        /// nothing is hidden by the exclusion — its cost is the paint budget's to gate
        /// (ALBUM-UI.md §9.2, ALBUM-PLAYER.md §10.6).
        #[cfg(feature = "input-replay")]
        steady_max_cycles: u32,
        /// Passes that painted a scene entry, and the worst of them. Printed, never gated here: a
        /// scene paint is an **event**, priced by AP-3b, and the paint-budget leg is where it will be
        /// bounded (ALBUM-PLAYER.md §10.6).
        #[cfg(feature = "input-replay")]
        event_passes: u32,
        #[cfg(feature = "input-replay")]
        event_max_cycles: u32,
        /// The largest single producer frame, in cycles of the audio clock: the bound's other half.
        /// Only the REPLAY arm has a scripted press to time, so only that arm reads it.
        #[cfg(feature = "input-replay")]
        producer_max_cycles: u32,
        /// Actions the main loop took out of the slot.
        consumed: u32,
        log: [KeyEvent; EDGE_LOG],
        logged: usize,
    }

    impl<S: keys::KeySource> Input<S> {
        fn new(source: S) -> Self {
            Self {
                source,
                sampler: keys::Sampler::new(),
                served: 0,
                window_open: false,
                boot_sampled: 0,
                frames: 0,
                max_gap: 0,
                worst_handler: 0,
                #[cfg(feature = "input-replay")]
                detect_max: 0,
                boundary_max: 0,
                #[cfg(feature = "input-replay")]
                posted_latch: 0,
                #[cfg(feature = "input-replay")]
                take_max: 0,
                #[cfg(feature = "input-replay")]
                pass_max: 0,
                pass_max_cycles: 0,
                #[cfg(feature = "input-replay")]
                steady_max_cycles: 0,
                #[cfg(feature = "input-replay")]
                event_passes: 0,
                #[cfg(feature = "input-replay")]
                event_max_cycles: 0,
                #[cfg(feature = "input-replay")]
                producer_max_cycles: 0,
                consumed: 0,
                log: core::array::from_fn(|_| KeyEvent {
                    frame: 0,
                    mask: 0,
                    repeat: false,
                }),
                logged: 0,
            }
        }

        /// One video frame, from the vblank handler: sample the source, run the machine, post what
        /// it detected, and accumulate the cadence and the two reaction latencies.
        ///
        /// The source's own frame clock and the sampler's count advance together — one call of this
        /// is one video frame — so a post's frame stamp, the `cadence` line and a scripted entry's
        /// frame are one clock, and the measurements below are subtractions rather than inferences.
        fn sample(&mut self, latch: u32) {
            // The cadence accounting: the first sample of the audio window only opens the window (the
            // frames before it were boot, and no sample could have served them); every sample after it
            // must serve exactly one frame ([`MAX_SAMPLE_GAP`]).
            if self.window_open {
                let gap = latch.wrapping_sub(self.served);
                self.frames = self.frames.saturating_add(gap);
                if gap > self.max_gap {
                    self.max_gap = gap;
                }
            }
            self.served = latch;
            self.window_open = true;
            let raw = self.source.sample();
            let events = self.sampler.sample(raw);

            // A press **or a repeat** is an event (ALBUM-UI.md §2.1, G13): the repeat is the whole
            // reason the machine exists, and the old single-`action` slot could not carry it.
            if events.pressed != 0 || events.repeated != 0 {
                #[cfg(feature = "input-replay")]
                {
                    self.posted_latch = latch;
                }
                // The period-boundary wait is the *press's*: a repeat is a navigation step and has no
                // transport constraint (ALBUM-UI.md §5.3's second half). A repeat posts, is taken and
                // is dispatched — it is simply not priced against the boundary.
                if events.pressed != 0 {
                    // What is left of the current period, in audio cycles: timer1's counter runs up
                    // from `TM1_RELOAD` to its overflow, so `TM1_DATA − TM1_RELOAD` is the samples
                    // elapsed and the rest of the chunk is the wait. `TICKS_PER_SAMPLE` is a
                    // constant, so the multiply is a shift.
                    // SAFETY: fixed I/O address, read only.
                    let elapsed = u32::from(
                        unsafe { io_read_u16(regs::REG_TM1_DATA) }.wrapping_sub(TM1_RELOAD),
                    );
                    let remaining = (CHUNK as u32).saturating_sub(elapsed);
                    let boundary = frames_to_boundary(remaining * geometry::TICKS_PER_SAMPLE);
                    if boundary > self.boundary_max {
                        self.boundary_max = boundary;
                    }
                    // From the scripted mask transition to the frame its press was detected on. The
                    // press is `DEBOUNCE_FRAMES - 1` after the transition, which is the bound this is
                    // measured against.
                    #[cfg(feature = "input-replay")]
                    {
                        let detected = self.sampler.sampled().saturating_sub(1);
                        if let Some(scripted) = self.source.mask_changed() {
                            let latency = detected.saturating_sub(scripted);
                            if latency > self.detect_max {
                                self.detect_max = latency;
                            }
                        }
                    }
                }
            }

            let mask = if events.repeated != 0 {
                events.repeated
            } else {
                events.pressed
            };
            if mask != 0 && self.logged < EDGE_LOG {
                self.log[self.logged] = KeyEvent {
                    frame: latch,
                    mask,
                    repeat: events.repeated != 0,
                };
                self.logged += 1;
            }
        }

        /// Open the cadence window (`BOOT`): called when the chain is armed, so the boot screen's
        /// samples are not part of the run's cadence claim. See [`window_open`](Self::window_open).
        fn open_window(&mut self) {
            self.window_open = false;
            self.boot_sampled = self.sampler.sampled();
        }

        /// **One boot-screen frame** (`BOOT`, ALBUM-UI.md §7.2). Returns whether this frame is the one
        /// that starts the album.
        ///
        /// Deliberately not [`sample`](Self::sample): that one is the vblank handler's, and its cost
        /// accounting and period-boundary wait read the audio clock, which does not exist at the prompt.
        /// What it does share is the machine — the same `source` and the same `sampler` the run will use.
        /// That is the point (F13): a key held through the prompt is still held on the run's first pass,
        /// which is why the acceptance calls [`reset_repeat`](Self::reset_repeat) rather than pretending
        /// the keypad was empty.
        ///
        /// The decision stays the model's. `Ui::dispatch` under `Boot::Unstarted` refuses every action
        /// but `Start` and counts the refusal in the model (`Ui::boot_refused`), so the witness cannot be
        /// dropped by a shell that got the gate right; and the gate is on the **action**, so a chrome
        /// `Activate` that would perform the same verb is not the boot screen's answer (F10).
        fn boot_frame(&mut self, panes: &mut ui::Ui, ctx: &ui::Context) -> bool {
            let raw = self.source.sample();
            // Sampled, and taken here rather than left in the slot: the run's first `take_action()` must
            // not find the boot's press waiting for it, which would be a pause the listener never asked
            // for on the first pass of the album.
            self.sampler.sample(raw);
            let Some(event) = self.sampler.take() else {
                return false;
            };
            let dispatched = panes.dispatch_event(event.pressed, event.repeated, ctx);
            dispatched
                .commands
                .iter()
                .any(|command| matches!(command, ui::Command::Transport(_)))
        }

        /// Hold off the current autorepeat burst (`BOOT`, F13). Delegates to
        /// [`keys::Sampler::reset_repeat`], which holds it off without inventing a release edge.
        fn reset_repeat(&mut self) {
            self.sampler.reset_repeat();
        }

        /// The handler's bracket, from the vblank handler: keep the worst case and nothing else, so
        /// the measurement cannot grow into the thing it is measuring.
        fn record_handler(&mut self, samples: u32) {
            if samples > self.worst_handler {
                self.worst_handler = samples;
            }
        }

        /// Take the newest action the handler posted, if any — the consumer half of the seam.
        ///
        /// The ISR→take wait is measured **here**, at the instant the main loop actually takes the
        /// post: the latch difference to the vblank that posted it, in video frames. That wait is a
        /// producer frame wide, not a video frame — the consumer runs at producer cadence — which is
        /// the reason this term exists.
        fn take(&mut self) -> Option<keys::Detected> {
            let detected = self.sampler.take();
            if detected.is_some() {
                self.consumed = self.consumed.saturating_add(1);
                #[cfg(feature = "input-replay")]
                {
                    let waited = frame_latch().wrapping_sub(self.posted_latch);
                    if waited > self.take_max {
                        self.take_max = waited;
                    }
                }
            }
            detected
        }

        /// One main-loop pass's length, in video frames — the bound `take_max` is gated against,
        /// because a take happens at the top of a pass and its predecessor is the widest wait the
        /// slot can hold.
        #[cfg(feature = "input-replay")]
        fn note_pass(&mut self, frames: u32) {
            if frames > self.pass_max {
                self.pass_max = frames;
            }
        }

        /// One main-loop pass's length, in cycles of the audio clock — the run's own measurement,
        /// used to derive the skip rows' take→hand-off bound ([`Self::pass_periods`]) and split by
        /// whether the pass painted a **scene entry**:
        ///
        /// - every pass feeds [`Self::pass_max_cycles`], which is the latency a press can wait behind
        ///   and therefore stays conservative;
        /// - only passes that painted nothing feed [`Self::steady_max_cycles`], which is what the
        ///   `reaction` term's cost leg is gated against ([`pass_bound_cycles`] models one producer
        ///   frame + one period of flow control + one vblank of frame service, and a region fill is
        ///   none of those — ALBUM-UI.md §9.1);
        /// - the event passes are counted and their worst remembered so the exclusion is *printed*
        ///   rather than silently applied.
        ///
        /// A pass the transport was not feeding for is not timed: a frozen chain has no audio clock
        /// to read.
        fn note_pass_cycles(&mut self, cycles: u32, scene_entry: bool) {
            if cycles > self.pass_max_cycles {
                self.pass_max_cycles = cycles;
            }
            // The two-class split is the **REPLAY arm's** (`reaction`'s cost leg reads it), and those
            // three counters are compiled out with the feature. The pass *maximum* above is not:
            // every arm measures it, because a cartridge's skip bound derives from it — which is why
            // this writer could not simply be gated whole (the player arm stopped linking when it
            // was, 2026-12-03).
            #[cfg(feature = "input-replay")]
            {
                if scene_entry {
                    self.event_passes = self.event_passes.saturating_add(1);
                    if cycles > self.event_max_cycles {
                        self.event_max_cycles = cycles;
                    }
                } else if cycles > self.steady_max_cycles {
                    self.steady_max_cycles = cycles;
                }
            }
            #[cfg(not(feature = "input-replay"))]
            let _ = scene_entry;
        }

        /// One producer frame's cost, in cycles of the audio clock — the measured half of
        /// [`pass_bound_cycles`]. The bound is only as good as this number, so it is taken over the
        /// whole run rather than the first frame.
        #[cfg(feature = "input-replay")]
        fn note_producer_cycles(&mut self, cycles: u32) {
            if cycles > self.producer_max_cycles {
                self.producer_max_cycles = cycles;
            }
        }

        /// This run's worst main-loop pass, in feeder periods: `ceil(pass_max_cycles / PERIOD_CYCLES)`
        /// with a floor of one. It is the argument to
        /// [`take_to_handoff_bound`](crate::transport::take_to_handoff_bound), so the skip rows' bound
        /// is the loop's own measured burst length and not a number from another machine.
        fn pass_periods(&self) -> u32 {
            let periods = (self.pass_max_cycles + PERIOD_CYCLES - 1) / PERIOD_CYCLES;
            if periods == 0 { 1 } else { periods }
        }

        /// Video frames sampled.
        fn sampled(&self) -> u32 {
            self.sampler.sampled()
        }

        /// Video frames the vblank handler sampled for the seam — [`sampled`](Self::sampled) less the
        /// boot screen's. The paint reader serves only these, so this is the verdict's bound on
        /// `paint.frames`; with the boot's frames in it the bound had slack and could not see the
        /// install-frame off-by-one it exists to catch.
        fn seam_sampled(&self) -> u32 {
            self.sampler.sampled().saturating_sub(self.boot_sampled)
        }

        /// Whether the cadence gate passes: at least one gap was measured, every gap is one frame
        /// ([`MAX_SAMPLE_GAP`]), and the samples cover the frames they claim.
        fn cadence_ok(&self) -> bool {
            self.sampled() >= 2 && self.frames > 0 && self.max_gap <= MAX_SAMPLE_GAP
        }

        /// Whether the handler stayed inside the sound FIFO's half-full window — the audio's
        /// acceptance test for this step.
        fn handler_ok(&self) -> bool {
            self.worst_handler <= REARM_GRACE_SAMPLES
        }

        /// Whether a scripted press was detected within its debounce frame, the action was taken
        /// inside one main-loop pass, and the action's wait for the next period boundary was inside
        /// one period. The first two are the seam's floor — a press cannot be served sooner than the
        /// pass it landed in — and the third the audio clock's. Not
        /// measurable without a script, so the verdict term is `SKIPPED` on the shipped arm.
        ///
        /// **The pass ceiling is this run's, not the emulator's** (R13): `pass_max_cycles` is gated
        /// against the run's worst producer frame plus one period and the margin
        /// ([`PASS_MARGIN_CYCLES`]). The old `pass_max <= MAX_PASS_FRAMES` compared the run against
        /// a frame count measured on an instrument without cartridge wait states, so a correct cart
        /// could fail it; a pass that is one frame of decode plus bounded overhead passes this
        /// whatever the decode costs.
        #[cfg(feature = "input-replay")]
        fn reaction_ok(&self) -> bool {
            self.detect_max <= keys::DEBOUNCE_FRAMES as u32 - 1
                && self.steady_pass_ok()
                && self.take_max <= self.pass_max
                && self.boundary_max <= MAX_BOUNDARY_FRAMES
        }

        /// The cost leg: **a steady pass** is inside one producer frame + one period of flow control
        /// + one vblank of frame service. A scene entry is excluded and measured on its own line — see
        /// [`Self::steady_max_cycles`] for the run that made this split necessary, and
        /// ALBUM-PLAYER.md §10.6 for the rule that will bound the event itself.
        #[cfg(feature = "input-replay")]
        fn steady_pass_ok(&self) -> bool {
            self.steady_max_cycles <= pass_bound_cycles(self.producer_max_cycles)
        }

        /// The end-of-run summary: the cadence gate's numbers first (they are the video clock's own
        /// witness), then the handler's cost against the audio clock, then what was delivered, then —
        /// one line each, only the first [`EDGE_LOG`] — what the edges were.
        fn report(&self, source: &str) {
            agb::println!(
                "[album-rom] cadence: video_frames={} input_polls={} ratio={}/{} max_gap={} frames limit={} [{}]",
                self.frames,
                self.sampled(),
                self.sampled(),
                self.frames,
                self.max_gap,
                MAX_SAMPLE_GAP,
                if self.cadence_ok() { "PASS" } else { "FAIL" }
            );
            if !self.cadence_ok() {
                agb::println!(
                    "[album-rom] FAIL the cadence: {} samples over {} video frames, worst gap {} frames (limit {}) — the sample is ISR-driven, so it must serve every vblank",
                    self.sampled(),
                    self.frames,
                    self.max_gap,
                    MAX_SAMPLE_GAP
                );
            }
            agb::println!(
                "[album-rom] input: vblank ISR worst={} samples = {}c over {} frames (grace limit {} samples) [{}]",
                self.worst_handler,
                self.worst_handler * geometry::TICKS_PER_SAMPLE,
                self.sampled(),
                REARM_GRACE_SAMPLES,
                if self.handler_ok() { "PASS" } else { "FAIL" }
            );
            if !self.handler_ok() {
                agb::println!(
                    "[album-rom] FAIL the vblank handler: worst {} samples of audio time is past the {} -sample re-arm grace — it delays the feeder past the point where the DMA reloads the old source",
                    self.worst_handler,
                    REARM_GRACE_SAMPLES
                );
            }
            #[cfg(feature = "input-replay")]
            {
                agb::println!(
                    "[album-rom] input: edges={} detect_latency max={} frames (bound {}) action@next-period max={} frames (bound {})",
                    self.sampler.presses(),
                    self.detect_max,
                    keys::DEBOUNCE_FRAMES as u32 - 1,
                    self.boundary_max,
                    MAX_BOUNDARY_FRAMES
                );
                let bound = pass_bound_cycles(self.producer_max_cycles);
                // Line 1 is the pass a press can wait behind: **every** pass, scene entries included,
                // because the take at the top of the next pass is what the wait is measured to. It is
                // the bound `take_latency` is gated against and the number `pass_periods` derives the
                // skip bound from, so it stays conservative and is never narrowed.
                agb::println!(
                    "[album-rom] input: pass worst={}c = {} frames (all passes; the take waits behind this one)",
                    self.pass_max_cycles,
                    frames_of(self.pass_max_cycles)
                );
                // Line 2 is the **steady** pass, which is the only class the bound models: one producer
                // frame + one period of flow control + one vblank of frame service. A scene entry is an
                // event, printed on line 3 and gated by the paint budget rather than here.
                agb::println!(
                    "[album-rom] input: steady pass worst={}c = {} frames; producer frame worst={}c = {} frames; bound={}c = {} frames (frame + period {}c + margin {}c) [{}]",
                    self.steady_max_cycles,
                    frames_of(self.steady_max_cycles),
                    self.producer_max_cycles,
                    frames_of(self.producer_max_cycles),
                    bound,
                    frames_of(bound),
                    PERIOD_CYCLES,
                    PASS_MARGIN_CYCLES,
                    if self.steady_pass_ok() {
                        "PASS"
                    } else {
                        "FAIL"
                    }
                );
                agb::println!(
                    "[album-rom] input: event passes={} worst={}c = {} frames (a scene entry: excluded from the steady bound, ALBUM-UI.md §9.1; its cost is the paint budget's, ALBUM-PLAYER.md §10.6)",
                    self.event_passes,
                    self.event_max_cycles,
                    frames_of(self.event_max_cycles)
                );
                agb::println!(
                    "[album-rom] input: take_latency max={} frames (bound {} = this run's worst main-loop pass by latch) — ISR→take, gated by the reaction term",
                    self.take_max,
                    self.pass_max
                );
                if !self.reaction_ok() {
                    agb::println!(
                        "[album-rom] FAIL the reaction: a scripted press was detected {} frames after its mask change (limit {}), a steady pass cost {}c against its bound {}c (this run's worst producer frame {}c + period {}c + margin {}c; event passes are measured separately), taken {} frames after its post (bound {} = the run's worst pass, all classes), and an action waited {} frames for a period boundary (limit {})",
                        self.detect_max,
                        keys::DEBOUNCE_FRAMES as u32 - 1,
                        self.steady_max_cycles,
                        bound,
                        self.producer_max_cycles,
                        PERIOD_CYCLES,
                        PASS_MARGIN_CYCLES,
                        self.take_max,
                        self.pass_max,
                        self.boundary_max,
                        MAX_BOUNDARY_FRAMES
                    );
                }
            }
            agb::println!(
                "[album-rom] input: {source} — sampled={} presses={} repeats={} logged={} consumed={} dropped={}",
                self.sampled(),
                self.sampler.presses(),
                self.sampler.repeats(),
                self.logged,
                self.consumed,
                self.sampler.dropped()
            );
            for event in &self.log[..self.logged] {
                // The *map* is `ui::action_for`'s and is pane-independent; which item acts is the
                // model's answer, and it is printed on the `focus:` lines beside this log.
                agb::println!(
                    "[album-rom] input edge: video={} {}={:04X} action={:?}",
                    event.frame,
                    if event.repeat { "repeated" } else { "pressed" },
                    event.mask,
                    ui::action_for(event.mask)
                );
            }
        }
    }

    /// Take the newest action the vblank handler posted, if any.
    ///
    /// The ISR owns the seam now, so the consumer's half is a critical section — the same idiom the
    /// ring and the stats use. **Inert at first**: the action was counted at the call site to
    /// witness that the slot is reachable from the main loop, and changes nothing else.
    fn take_action() -> Option<keys::Detected> {
        critical_section::with(|cs| match INPUT.borrow_ref_mut(cs).as_mut() {
            Some(input) => input.take(),
            None => None,
        })
    }

    /// Record one main-loop pass's length, in video frames, for the reaction gate's measured bound
    /// ([`Input::pass_max`]). Called once per pass from the frame loop, the only place that knows
    /// where a pass begins and ends.
    #[cfg(feature = "input-replay")]
    fn note_pass(frames: u32) {
        critical_section::with(|cs| {
            if let Some(input) = INPUT.borrow_ref_mut(cs).as_mut() {
                input.note_pass(frames);
            }
        });
    }

    /// Record one main-loop pass's length in **cycles of the audio clock** — the run's own measurement
    /// of the burst the pass bound is gated against ([`pass_bound_cycles`]) and the skip rows' bound is
    /// derived from ([`Input::pass_periods`]). Called once per pass from the frame loop, and only for
    /// a pass the transport was feeding from start to end: a frozen chain has no clock to read.
    fn note_pass_cycles(cycles: u32, scene_entry: bool) {
        critical_section::with(|cs| {
            if let Some(input) = INPUT.borrow_ref_mut(cs).as_mut() {
                input.note_pass_cycles(cycles, scene_entry);
            }
        });
    }

    /// Record one producer frame's cost in cycles of the audio clock — the measured half of the pass
    /// bound. `input-replay` only, because only the REPLAY arm has a term to gate it against.
    #[cfg(feature = "input-replay")]
    fn note_producer_cycles(cycles: u32) {
        critical_section::with(|cs| {
            if let Some(input) = INPUT.borrow_ref_mut(cs).as_mut() {
                input.note_producer_cycles(cycles);
            }
        });
    }

    // -------------------------------------------------------------- the frame's other half

    /// §4.5's second per-frame job: the position the UI will paint from, read once per latched video
    /// frame the main loop is awake for, and the monotonicity §4.4 requires of it.
    ///
    /// The key sample of §4.5's pair moved into the vblank handler; this read stayed
    /// the main loop's, because it happens between producer frames. A producer frame is 3.7–3.9 video
    /// frames, so this reads at most as many frames as the ISR sampled and usually fewer — the ROM
    /// prints both numbers (`frames=<read> of <sampled>`). What it witnesses is unchanged: within one
    /// track `paint_position` is monotone in `committed_samples`, so a regression is a broken clock
    /// and never a rounding artefact. Two frames of the map are the host gate's (§13 AP-2); this is
    /// the same map at the cadence it runs at.
    struct Paint {
        /// The track's length, from the bake's pin.
        total: u32,
        /// The session clock when this visit's timeline starts: the hand-off's instant plus the
        /// silence cover, because the cover is committed to the clock (it is handed to the DMA) but is
        /// not part of any track. `committed - base` is therefore the visit's own position, which is
        /// what makes §4.4's "0 at a track start" true again once a run can skip.
        base: u32,
        /// The last painted position, in **samples**, from `position::paint_position`. The bar cell
        /// is derived from it by `surface::BarCell::from_displayed_second` — §9.3's cap, then this
        /// track's §6 reciprocal; it is not itself a cell (the two are both `u32`, which is how 2a
        /// An early build filled the bar on its first frame by passing this value straight to the draw path).
        /// The clock beside it counts [`Paint::visit`] instead, and the two differ only where the
        /// position is clamped at a track's end.
        last: u32,
        /// Samples played inside this visit, which is what the surface's clock counts. Kept here
        /// rather than re-read by the UI so the clock and the bar can never disagree about where
        /// the track is (§4.4's "0 at a track start", once per visit).
        visit: u32,
        /// The latch this reader last served; the ISR owns the sampler's own cursor.
        served: u32,
        /// Frames this was read on.
        frames: u32,
        /// Frames whose paint was below the previous frame's. Zero on every correct run.
        regressions: u32,
    }

    impl Paint {
        /// A reader that has already "served" `installed`: the latch read inside the critical
        /// section that installed the input seam. The verdict's `paint.frames <= input.seam_sampled()`
        /// says this reader serves only frames the seam sampled, and the latch has been counting
        /// since boot — starting at 0 made the first `due()` true at once, so the reader served the
        /// install frame itself, which no vblank had sampled for the seam: `frames=N+1 of N` on
        /// every run whose paint kept up with every frame (W3.4b, 2026-12-07). Starting at the
        /// install latch makes the first serve the seam's first sampled frame.
        const fn new(installed: u32) -> Self {
            Self {
                total: 0,
                base: 0,
                last: 0,
                visit: 0,
                served: installed,
                frames: 0,
                regressions: 0,
            }
        }

        /// Start a visit: its length, and the clock its painted position counts from. The monotonicity
        /// counter is not reset — §4.4's "never backwards" is asked of *every* frame the loop reads,
        /// and a visit's base only makes the position smaller, which is the one intended step back
        /// (a new track starts at 0) and cannot happen inside a visit.
        fn start(&mut self, total: u32, base: u32) {
            self.total = total;
            self.base = base;
            self.last = 0;
            self.visit = 0;
        }

        /// Whether a video frame has been latched since this reader last served one — §4.5's
        /// `frame_due`. One load and a compare, so the producer loop asks it between frames.
        fn due(&self) -> bool {
            frame_latch() != self.served
        }

        /// One frame's read: the committed samples, the painted position, and the monotonicity
        /// check. No critical section — an aligned 32-bit load is atomic on ARM7TDMI
        /// (`position::committed_samples`).
        ///
        /// The latch is stamped **here**, before the caller draws, which is what bounds the surface to
        /// at most one commit per pass: `refresh_surface` can only be reached once per latch value, and
        /// `PASS_MARGIN_CYCLES` reserves exactly one video period for the whole frame slice — the take,
        /// the position read, the transport's tick, the record scan, one paint sample *and* one
        /// possible commit halt. A worst-case halt spends that reservation by itself, so a second
        /// serve in the same pass, or a heavy take beside it, is outside a bound that is already tight.
        /// The ordering of these two statements is a budget, not a style.
        fn sample(&mut self) {
            self.served = frame_latch();
            let visit = position::committed_samples().saturating_sub(self.base);
            let paint = position::paint_position(visit, self.total);
            if paint < self.last {
                self.regressions = self.regressions.saturating_add(1);
            }
            self.last = paint;
            self.visit = visit;
            self.frames = self.frames.saturating_add(1);
        }
    }

    /// One frame's surface update: build the view, and apply **only if a cell changed** (§5.1's rule 2
    /// — "partial map rewrites, changed cells only" — and §5.2's cadence rule, which is why there is no
    /// timer here: a frame that changed nothing writes nothing).
    ///
    /// **`CHROME-OBJ` retired the exception below for the chrome (§11 note (5), ladder step (b)).** The
    /// cells now go to the OAM range shadow (`chrome_obj`), which the vblank handler presents with one
    /// DMA3, so the caller commits only when [`Refresh::bg`] says a write was left on the map — none on
    /// the product variant. The rest of this comment is the reasoning that made the exception an
    /// exception; it still describes what a **scene** paint's commit costs, and it is kept for that.
    ///
    /// "Changed cells only" bounds the `set_tile`/map work, not the VRAM copy: agb 0.25's
    /// `RegularBackground::show` includes a background's map only when it is dirty, but a dirty map
    /// is copied **whole** (2,048 B) by `frame.commit()`; clean backgrounds cost no map copy. At
    /// this cadence (clock 1 Hz, title/bar on events) that is bounded and is documented at
    /// `surface::Painted::commit`; AP-3b prices the per-element legs and AP-3c the commit itself.
    /// There is no partial-map commit API.
    ///
    /// **This is §5.7's interim exception, so it is written down where someone would extend it.** What
    /// is being excused is not the copy, it is the *wait* inside `Painted::commit` — a BIOS halt whose
    /// length a VBlank sets — and §5.7's rule is that the main loop may not be paused by the display
    /// while the audio producer is live. Three things keep this call site inside the exception rather
    /// than outside it, and all three are checkable here rather than in prose:
    ///
    /// - **at most one commit per pass.** `paint.due()` is a latch compare and `sample()` stamps the
    ///   latch before this runs, so a second serve cannot happen in the same frame. One commit's
    ///   worst-case halt is one video period, and `PASS_MARGIN_CYCLES` reserves exactly one video
    ///   period for the whole frame slice — which that halt would spend by itself. The bound is tight
    ///   against precisely this call, and that is the quantitative form of "2a's cadence is
    ///   affordable, a per-frame chrome is not".
    /// - **nothing here delays the audio ISR.** The draw path takes no critical section and holds no
    ///   lock the feeder owns (`position::committed_samples` is an aligned load), and agb's display
    ///   code masks no interrupts; the period's `take_chunk` + `rearm_dma` stay the ISR's, and the
    ///   `REARM_GRACE_SAMPLES` budget is the *handler's* bound, not this one's. So the exposure of a
    ///   stall here is producer time absorbed by the ring's prefill, not a late re-arm — and R1b's
    ///   measured 1 Hz redraw (104 late of 16,553 periods, on the sibling player) is why the exception
    ///   is worded as a rule instead of shrugging at that arithmetic.
    /// - **it is gated on the thing that changed**, so a still frame — the overwhelming majority of
    ///   frames, at this cadence — writes nothing and commits nothing.
    ///
    /// Should this path ever be asked to do more? No, and the "no" is settled: a
    /// chrome that wants 60 Hz (`BADGE`, a scrolling list) does not get it by
    /// committing harder here. It gets presented from VBlank — the shadow the
    /// DMA copies while the producer keeps running — which is what
    /// `CHROME-OBJ` shipped (`src/chrome_obj.rs`; arm D measured the commit
    /// wait as the dominant cost, `ALBUM-PLAYER.md` §11 note (5)).
    ///
    /// Called from both places a frame is served — the playback loop and the drain — so the clock and
    /// the bar keep moving through a track's ending rather than freezing one second early.
    /// The progress bar's published cell — **ALBUM-UI.md §9.3's witness**, printed as the `bar:` row and
    /// read by the short-track fixture's target. The two claims §9.3 exists for are held apart here so a
    /// frozen bar cannot pass for a capped one:
    ///
    /// - **it tracks the song, and it is full at the end**: `fills` counts the visits of a track long
    ///   enough to have a displayed second that ended with the bar at its end-of-grid cell, and
    ///   `ends_short` the visits that did not. A fixture of short tracks makes that a claim about a real
    ///   run rather than a table lookup.
    /// - **it moves at the clock's rate, not the album's**: `max_per_second` is the largest number of bar
    ///   moves inside one displayed second, over the whole run — a rate, which is only a claim until
    ///   something prints it. Uncapped, a 0.25 s track moves the bar once per audio period (§9.3's
    ///   table), so a number that scales with `1 / track length` is the defect. `moves` is the companion
    ///   term: a cap that *froze* the bar would satisfy the rate and fail that.
    ///
    /// The counting is narrower than "every change", and the difference is the point:
    /// - a **fill** is the pass at a track's end — one boundary event per visit, not a rate, and the
    ///   thing that makes "full at the end" true without the bar moving inside the last second;
    /// - a **move** is a forward change attributed to a displayed second — what the bar's own rate can
    ///   produce, and what `max_per_second` bounds;
    /// - a **re-seat** — backwards, because a skip or a track change started a new visit — is neither,
    ///   and is not counted at all. Counting it would have made this row a second monotonicity ledger,
    ///   which `position:` already is.
    ///
    /// The bucket is `(track, displayed second)`, so a skip that rewinds a track cannot merge two
    /// visits' worth of moves into one second.
    struct BarLedger {
        /// The cell published on the last pass, so a "change" means a change of what the screen
        /// was asked to draw — not of an internal quantization step.
        last_cell: u32,
        track: usize,
        second: u32,
        in_second: u32,
        moves: u32,
        fills: u32,
        ends_short: u32,
        /// Whether this visit's end has already been claimed. A track's end position is **sampled more
        /// than once**: `position::paint_position` clamps at `total`, and the clamp holds across the
        /// hand-off, so the boundary pass and the pass that starts the next visit both arrive with
        /// `last >= total`. Measured on the short fixture: every non-final track's end arrives twice.
        /// One claim per visit is the claim; the second is the same boundary.
        in_end: bool,
        max_per_second: u32,
        final_cell: u32,
        started: bool,
    }

    impl BarLedger {
        const fn new() -> Self {
            Self {
                last_cell: 0,
                track: 0,
                second: 0,
                in_second: 0,
                moves: 0,
                fills: 0,
                ends_short: 0,
                in_end: false,
                max_per_second: 0,
                final_cell: 0,
                started: false,
            }
        }

        /// Record the cell one pass published. `second` is the position's own whole second — the same
        /// quantity [`surface::BarCell::from_displayed_second`] quantizes to — so a move can only ever
        /// land in a bucket on its own boundary.
        ///
        /// `end` is `Some(end-of-grid cell)` on the pass that reaches the end of a track with at least
        /// one displayed second in it, and `None` everywhere else. It is compared against **what that
        /// pass published** rather than re-derived here, which is what makes it a claim about the run and
        /// not about the conversion: a loop that stopped publishing before the end, or re-seated over it,
        /// shows up as `ends_short`.
        fn note(&mut self, track: usize, cell: u32, second: u32, end: Option<u32>) {
            if !self.started {
                self.started = true;
                self.last_cell = cell;
                self.final_cell = cell;
                self.track = track;
                self.second = second;
                return;
            }
            if let Some(end_cell) = end {
                self.last_cell = cell;
                self.final_cell = cell;
                if self.in_end {
                    return;
                }
                self.in_end = true;
                if cell >= end_cell {
                    self.fills = self.fills.saturating_add(1);
                } else {
                    self.ends_short = self.ends_short.saturating_add(1);
                }
                return;
            }
            self.in_end = false;
            if cell < self.last_cell {
                // A re-seat: the bar went backwards, which only a new visit (or a skip into one)
                // can do, since the position it is derived from is monotone inside a visit — the
                // `position:` ledger holds that term, not this one. It also ends the bucket: the
                // gate script revisits track indices (`→track 0` from 1 and later from 2), and two
                // visits that each cross their first second are not one displayed second moving the
                // bar twice. Counting them that way would make this row a second skip ledger.
                self.last_cell = cell;
                self.final_cell = cell;
                self.in_second = 0;
                return;
            }
            if cell == self.last_cell {
                return;
            }
            self.last_cell = cell;
            self.final_cell = cell;
            self.moves = self.moves.saturating_add(1);
            if track != self.track || second != self.second {
                self.track = track;
                self.second = second;
                self.in_second = 1;
            } else {
                self.in_second = self.in_second.saturating_add(1);
            }
            self.max_per_second = self.max_per_second.max(self.in_second);
        }

        /// Clause 1, on the target rather than in a host test: no displayed second carried more
        /// than one move of the bar's own rate.
        fn capped_ok(&self) -> bool {
            self.max_per_second <= 1
        }

        /// Both claims at once: the bar kept the clock's rate **and** every visit of a track with a
        /// second in it ended at its end cell. Either term alone is satisfied by a bar that never moves,
        /// so the row reports the pair.
        fn within_terms(&self) -> bool {
            self.capped_ok() && self.ends_short == 0
        }
    }

    fn refresh_surface(
        paint: &Paint,
        album: &Album<'static>,
        track: usize,
        state: State,
        focus: Option<usize>,
        screen: &mut surface::Surface,
        writes: &mut surface::Writes,
        ui_bg: &mut surface::Painted,
        tiles: &surface::Tilesets,
        bar: &mut BarLedger,
    ) -> Refresh {
        let track_info = album.track(track as u32);
        // §9.3: the published cell is the cell of the **displayed second**. The cap is a derivation at
        // this one site, not a latch: a move can only land on a pass where the displayed second
        // advanced, which is a pass where a clock digit advanced too, so the bar never buys a present of
        // its own. `bar` counts what this publishes so both halves of the rule stay numbers: the rate
        // (`max_per_second`, `moves`) and the intent the rate exists to serve (`fills`, `ends_short` —
        // the bar tracks the song and is full when the track ends).
        let bar_cell =
            surface::BarCell::from_displayed_second(paint.last, paint.total, track_info.recip);
        // A visit "should be full at its end" only if it is long enough to have a displayed second. A
        // sub-second visit is clause 4's accepted case — its bar stays empty exactly as its clock stays
        // at 0:00 — so it is never an `ends_short`.
        let end_cell = (paint.last >= paint.total && paint.total >= geometry::RATE_HZ)
            .then(|| surface::BarCell::from_samples(paint.total, track_info.recip).get());
        bar.note(
            track,
            bar_cell.get(),
            paint.last / geometry::RATE_HZ,
            end_cell,
        );
        let view = surface::View {
            title: album.track_title(track as u32),
            elapsed_samples: paint.visit,
            total_samples: paint.total,
            bar_cell,
            shows_play: chrome_shows_play(state),
            state_word: transport_word(state),
            // R8's zero state (ALBUM-UI.md §1.3) is `None` — no pane holds the focus until the first
            // D-pad press, so no indicator is drawn. UI-1d-b is the rung that gives the shell a focus
            // to put here: `panes.focus_item()`, and `None` for a scene, which draws its own.
            focus,
        };
        if screen.update(&view, writes) {
            let applied = ui_bg.apply(writes, tiles);
            // The **cells**, not the commit: the pass presents once (ALBUM-UI.md §4.2, F6), and since
            // `CHROME-OBJ` only a cell the OBJ path left on the map asks it to (`bg`).
            Refresh {
                cells: writes.len(),
                bg: applied.bg,
            }
        } else {
            Refresh { cells: 0, bg: 0 }
        }
    }

    /// One `refresh_surface`: the cells the chrome's diff wrote, and how many of them the OBJ path
    /// left on the foreground map. `bg == 0` is a **chrome-only** change — every cell went to the range
    /// shadow the vblank handler presents — and that pass takes no `commit` (§5.7, `CHROME-OBJ`).
    #[derive(Clone, Copy)]
    struct Refresh {
        cells: usize,
        bg: usize,
    }

    /// The pass's **one** commit site (ALBUM-UI.md §4.2's invariant; F6's `commits=`).
    ///
    /// Three writers can want the screen in one pass — the clock/bar reader, a scene entry, and a
    /// focus move — and two `commit()` calls in one pass is exactly what F6 cannot survive. So the
    /// writers only apply their cells, and the pass calls this once, after all of them.
    fn present(ui_bg: &mut surface::Painted, gfx: &mut Graphics<'_>, focus: Option<usize>) {
        ui_bg.commit(gfx, focus);
    }

    /// **Paint one whole scene in the boot path** (`BOOT`): both batches, unclamped, one commit.
    ///
    /// This is deliberately not the loop's [`ScenePaint`] scheduling. That one exists to be preempted —
    /// UI-5's cell budget bounds a pass that is also feeding the DMA — and at the prompt there is no
    /// DMA, no ring, and nothing to preempt. What the two share is the batch builder
    /// ([`ScenePaint::build`]), so the boot screen cannot become a different picture depending on which
    /// path asked for it, and the scene's blank-fill-first rule (§5.2's backing) is not re-derived here.
    ///
    /// Returns the cells written, which is the term the boot ledger prints: the prompt's cost belongs in
    /// the same row as the surface's and the open's (§7.1's stage table is the only honest boot timing).
    fn paint_scene_whole(
        scene: surface::SceneId,
        album: &Album<'static>,
        ui_bg: &mut surface::Painted,
        gfx: &mut Graphics<'_>,
        writes: &mut surface::Writes,
        tiles: &surface::Tilesets,
    ) -> usize {
        // No list state to capture: the boot screen has no rows, and the started scene this is used for
        // is `blank`, which has no content batch.
        let mut job = ScenePaint::new(
            scene,
            ListPaint {
                scroll: 0,
                cursor: 0,
                now_playing: 0,
                focused: false,
            },
        );
        let mut cells = 0usize;
        while !job.done() {
            cells = cells.saturating_add(job.apply(usize::MAX, album, writes, ui_bg, tiles));
        }
        // One commit, and no focus indicator: the boot screen declares `focus = "none"` and the model has
        // nothing focused yet (R8's zero state), so there is nothing for the ring to draw.
        present(ui_bg, gfx, None);
        cells
    }

    /// **UI-5's resumable scene paint** (ALBUM-UI.md §9.2, ALBUM-PLAYER.md §10.6).
    ///
    /// One scene entry is two `Writes` batches — the region's blank fill (480 cells) and the scene's
    /// content (≤256 here) — and a pass may apply only [`surface::PAINT_CELLS_PER_PASS`] of them when
    /// the ring is below its prefill depth, when the pass pushed a producer frame, or when the
    /// entry's deadline expired. `batch`/`offset` are where the next pass resumes. The batch is
    /// rebuilt from scratch each pass: the map write is the cost this budget bounds, and rebuilding
    /// 480 `Write`s is a few thousand cycles against the ~440 k c the write itself costs.
    ///
    /// The batches are applied in order because §5.2's backing rule is why the blank fill exists: a
    /// scene must cover the rectangle the previous scene left, and its content rides on top.
    struct ScenePaint {
        scene: surface::SceneId,
        /// The list's window and marks, captured when the paint was requested (`LIST` only; ignored
        /// by every other scene). Captured rather than read live so a spread paint of one entry is
        /// internally consistent; a cursor move resets the job with a fresh capture.
        list: ListPaint,
        /// 0 is the blank fill, 1 is the content. `Blank` has only batch 0.
        batch: u8,
        /// Cells of the current batch already applied.
        offset: usize,
        /// Passes this entry has painted on — the `spread=` witness (ACT-3).
        passes: u32,
    }

    /// The list's paint inputs, captured from the model and the transport when a paint is requested.
    #[derive(Clone, Copy)]
    struct ListPaint {
        scroll: usize,
        cursor: usize,
        now_playing: usize,
        /// Whether the scene pane holds the focus. The cursor marker is drawn only when it does;
        /// the now-playing mark is independent (ruled 2026-12-05).
        focused: bool,
    }

    impl ScenePaint {
        const fn new(scene: surface::SceneId, list: ListPaint) -> Self {
            Self {
                scene,
                list,
                batch: 0,
                offset: 0,
                passes: 0,
            }
        }

        /// How many batches this scene has: `blank` is the fill alone, every other scene adds content.
        const fn batches(&self) -> u8 {
            if matches!(self.scene, surface::SceneId::Blank) {
                1
            } else {
                2
            }
        }

        /// Whether every batch has been applied.
        const fn done(&self) -> bool {
            self.batch >= self.batches()
        }

        /// Build one batch into `writes` and return its cell count.
        fn build(
            scene: surface::SceneId,
            batch: u8,
            list: ListPaint,
            album: &Album<'static>,
            writes: &mut surface::Writes,
            tiles: &surface::Tilesets,
        ) -> usize {
            if batch == 0 {
                surface::Surface::paint_blank(writes);
            } else {
                build_scene_content(scene, list, album, writes, tiles);
            }
            writes.len()
        }

        /// Apply up to `budget` cells, advancing through batches as each is exhausted, and return
        /// how many cells reached the map.
        fn apply(
            &mut self,
            budget: usize,
            album: &Album<'static>,
            writes: &mut surface::Writes,
            ui_bg: &mut surface::Painted,
            tiles: &surface::Tilesets,
        ) -> usize {
            let mut applied = 0usize;
            while applied < budget && !self.done() {
                let len = Self::build(self.scene, self.batch, self.list, album, writes, tiles);
                let remaining = len.saturating_sub(self.offset);
                if remaining == 0 {
                    self.batch += 1;
                    self.offset = 0;
                    continue;
                }
                let take = remaining.min(budget - applied);
                ui_bg.apply_scene_range(writes, self.offset, take, tiles);
                self.offset += take;
                applied += take;
                if self.offset == len {
                    self.batch += 1;
                    self.offset = 0;
                }
            }
            if applied != 0 {
                self.passes = self.passes.saturating_add(1);
            }
            applied
        }
    }

    /// Build one scene's **content** batch (batch 1 of [`ScenePaint`]): the art cover, the title
    /// card, or the list window. The region's blank fill is batch 0 and is `paint_blank`'s.
    fn build_scene_content(
        scene: surface::SceneId,
        list: ListPaint,
        album: &Album<'static>,
        writes: &mut surface::Writes,
        tiles: &surface::Tilesets,
    ) {
        match scene {
            surface::SceneId::Art => match &tiles.art_image {
                Some(image) => surface::Surface::paint_art(writes, image, tiles.art_bank),
                None => writes.clear(),
            },
            surface::SceneId::List => build_list_window(list, album, writes),
            surface::SceneId::TitleCard => surface::Surface::paint_card(
                writes,
                &card_for(album),
                tiles
                    .art_image
                    .as_ref()
                    .map(|image| (image, tiles.art_bank)),
            ),
            // `BOOT`: the album's identity screen, the card's composition from the spans the spec
            // declares under `scene = "boot"`, plus the prompt. It goes through this builder as well as
            // through the boot path so the picture cannot depend on which of the two asked for it.
            surface::SceneId::Boot => surface::Surface::paint_boot(
                writes,
                &card_for(album),
                tiles
                    .art_image
                    .as_ref()
                    .map(|image| (image, tiles.art_bank)),
            ),
            surface::SceneId::Meter => album_player::ui::scene::meter::paint(writes),
            surface::SceneId::Blank => writes.clear(),
        }
    }

    /// Compose the list's visible window and hand it to the **scene's own painter**: the titles at
    /// `scroll..`, named through the model's own [`list::track_at`] because the window mapping belongs
    /// to the list, and the marks, from the model's cursor and the transport. `list::paint` draws the
    /// rows; nothing here knows columns, glyphs, or cells (§5.2's split: the shell composes a view, the
    /// scene draws it, the drawer writes cells).
    fn build_list_window(list: ListPaint, album: &Album<'static>, writes: &mut surface::Writes) {
        use ui::scene::list::{Marks, Window, paint, track_at};
        let n = album.n_tracks() as usize;
        let mut titles = [""; surface::LIST_WINDOW];
        let mut row = 0;
        while row < surface::LIST_WINDOW {
            let track = track_at(list.scroll, row);
            if track < n {
                titles[row] = album.track_title(track as u32);
            }
            row += 1;
        }
        paint(
            writes,
            &Window {
                titles,
                marks: Marks::at(
                    list.scroll,
                    list.focused.then_some(list.cursor),
                    Some(list.now_playing),
                ),
            },
        );
    }

    /// The title card's strings, from the album's own manifest.
    ///
    /// The minutes line rounds **up** and is ASCII: §5.5a's cut has no middle dot, so the
    /// separator is `-`. The sum is over `ALBM1`'s per-track sample counts, and
    /// `seconds / RATE_HZ` is a shift (the rate is a declared constant), so no divide
    /// helper is linked for it.
    fn card_for(album: &Album<'static>) -> surface::Card<'static> {
        let mut samples = 0u32;
        let mut index = 0u32;
        while index < album.n_tracks() {
            samples = samples.saturating_add(album.track(index).n_samples);
            index += 1;
        }
        surface::Card {
            title: album.album_title(),
            artist: album.album_artist(),
            year: album.year(),
            n_tracks: album.n_tracks(),
            seconds: samples / geometry::RATE_HZ,
        }
    }

    /// The focus's pane as the log spells it (`pane=chrome`/`pane=scene`, ALBUM-UI.md §8.1 F7).
    fn pane_name(pane: ui::Pane) -> &'static str {
        match pane {
            ui::Pane::Chrome => "chrome",
            ui::Pane::Scene => "scene",
        }
    }

    /// The transport state as the debug word (§5.3's 2026-11-27 ruling: the word is debug chrome,
    /// gated at the drawing by the crate feature `state-word`; the product's state signal is the
    /// `start` slot's play/pause drawing). Every one of these fits `keylabels`' nine cells, and the
    /// host gate measures that rather than trusting an eye.
    fn transport_word(state: State) -> &'static str {
        match state {
            State::Idle => "IDLE",
            State::Playing => "PLAYING",
            State::Pausing => "PAUSING",
            State::Paused => "PAUSED",
            State::Resuming => "RESUME",
            State::Skipping => "SKIP",
            State::Repriming => "PRIME",
            State::Buffering => "BUFFER",
        }
    }

    /// Whether the `start` slot shows the **play triangle** (`chrome::transport_icon`'s argument, §5.3).
    ///
    /// The convention is that a control shows the action a press performs, so the triangle is for the two
    /// states where `Start` *starts* audio: `Paused` (§5.3), and `Idle` — `BOOT`'s prompt
    /// (`ALBUM-UI.md` §7.2: "the play/pause icon shows the play triangle"). The transient states keep the
    /// pause bars, exactly as §5.3 ruled: a press during them either pauses or is refused, and the state
    /// word names them when the debug feature is on. This is one function rather than two `matches!`s so
    /// the boot frame and the run's frames cannot disagree about a screen the listener sees in both.
    fn chrome_shows_play(state: State) -> bool {
        matches!(state, State::Paused | State::Idle)
    }

    // -------------------------------------------------------------- the replay script

    /// The compiled-in key script for the REPLAY arm (feature `input-replay`, off by default).
    ///
    /// A whole history rather than a delta list: "from script frame `F` the mask is `M`", with a
    /// frame and no entry repeating the previous mask. One entry is applied per sample, and since
    /// The handler samples once per vblank, so `F` **is** a video-frame number again. Since `BOOT` it is a
    /// video-frame number of the *whole* run rather than of the audio window: the boot screen samples the
    /// same key machine, so frame 0 is the first vblank of boot and every row keeps the number the boot
    /// loop counts. The seam is still installed only when the chain is armed, and the frames between the
    /// accepted `Start` and the first sampled frame of the run are the prefill — which is why the first
    /// press's rows are all applied in one sample, exactly as they were before. The ROM prints the
    /// measured detection latency against these frames (`detect_latency max=…`), so the claim is
    /// checked rather than assumed. The *sequence* of transitions is fixed regardless, and it is what
    /// the ROM's end line can be read against: **23 edges and 7 autorepeats inside the run**, by the host
    /// twin's own arithmetic (`tests/album_seam_host.rs` drives this same shape). The boot screen takes
    /// **two** more edges before any of that: a `Select` the model refuses and counts (F10) and the
    /// `Start` that starts the run (F11) — a press the run does not log as an action, because it is what
    /// makes there be a run. So the machine reports 25 delivered edges and the run's own `action:` rows
    /// stay 23.
    ///
    /// What it covers, and every row is a §5.3 control the gate has to see:
    ///
    /// | frames | input | what it witnesses |
    /// |---|---|---|
    /// | 2–4 | Select, **held** 2 frames | `BOOT` F10: an action at the prompt that is **not** `Start`. The key machine delivers it like any other press; the model refuses it, counts the refusal, and the panes do not move (`refused=1` beside `changes=0`) |
    /// | 5–7 | Start, **held** 2 frames | `BOOT` F11: the press that starts the album — F10's one accepted action, and the transition to the arm. Refused input *before* it is the point of the row above |
    /// | 8–88 | Right, **held** 80 frames | R8's entry (`previous`) and then the burst: 7 autorepeats walk the ring `previous → play_pause → next → …` and land on `play_pause`. This is G13's delivery half — the repeats reach the pane (UI-1d-b) |
    /// | 110 | A | `play_pause` activated: one pause (no `A` ≡ `Start` alias any more) |
    /// | 160 | Start | the global toggle: one resume, from wherever the focus is |
    /// | 200–230 | Right, A | focus `next`, activate: skip 1 → 2 |
    /// | 260–320 | Left, Left, A | focus `previous`, activate: skip 2 → 1 |
    /// | 350, 380 | A | `previous` again: 1 → 0, then the wrap 0 → 3 |
    /// | 410–470 | Right, Right, A | focus `next`, activate: the wrap 3 → 0 |
    /// | 500 | A | 0 → 1 — the visit the near-end skip is measured on |
    /// | 530–560 | Left, A | `play_pause` activated: the second pause |
    /// | 590–620 | Right, A | a skip **while paused** is refused and counted |
    /// | 650 | Start | the resume (and the visit's audio clock restarts) |
    /// | 2260 | A | a skip **near the end** of that clip's visit (~28 s of 30 s), with the ring nearly a full queue deep |
    /// | 2300–2360 | Left, Left, A | and straight back; that visit then plays the clip out and the album **auto-advances** 1 → 2 → 3 to its end |
    ///
    /// The last two rows used to be discarded: the old loop broke as soon as the producer finished and
    /// its drain served no actions. The loop now stays alive through the drain (it has to — that is
    /// where a track's end is detected), so they act, and the run reaches the album's end at track 3
    /// with no wrap. That is what makes this arm witness D5 as well: the visit after the final Left
    /// plays to its own end and the log's `traversal:` line says `end=ALBUM_END`.
    ///
    /// Between them they exercise every rule `keys.rs` adds to agb and §4.4's pause, skip and traversal
    /// contracts, which is the whole of what a gate can witness without a cartridge. What they do
    /// **not** witness is a physical press: no emulator here can make one, and the ROM's log says so.
    ///
    /// The skipper visits the album's two 4.3-minute tracks only in passing (a few tenths of a second
    /// each, one skip apart) on purpose: they are the same blob and their whole-track folds are past
    /// the proof's cap, and the point of visiting them early is the *wrap*, not their length. The
    /// final visit does play track 2 in full on its way to the album's end, which is the traversal
    /// witness and costs the divergence only (the proof skips it by its frame cap). The pauses are
    /// short and both resume: a run that ended paused would never reach its verdict, and a run with a
    /// minutes-long pause would only cost the gate wall-clock, since the audio clock is stopped for the
    /// whole frozen span.
    ///
    /// Not compiled under `replay-script-list`: that arm is the one script that does **not** build on
    /// this one (its walk is its own short `blank → art → list` sequence, and the pairwise
    /// `compile_error!` guards below refuse it beside any other script), so under it this would be a
    /// constant nothing reads — a warning rather than a fact.
    #[cfg(all(feature = "input-replay", not(feature = "replay-script-list")))]
    const GATE_REPLAY_SCRIPT: [(u32, u16); 50] = [
        // `BOOT` F10: an action at the prompt that is *not* the answer. `Select` is the scene cycle, so
        // if the boot screen let anything through this is the press that would visibly move the screen —
        // and the gate reads `refused=1` beside `scene: … changes=0` to show it did not. Held two frames
        // and released: one mask change per sampled frame is one transition, and `keys::Keys` would be
        // shown a press occupying no frame at all.
        (2, keys::BTN_R),
        (4, 0),
        // `BOOT` F11: the press that gets the arm past the boot screen.
        (5, keys::BTN_START),
        (7, 0),
        // R8's entry, then one held direction: the burst walks the ring and the repeats reach the
        // pane (G13). It ends on `play_pause`, which is why the next press is the pause.
        (8, keys::BTN_RIGHT),
        (88, 0),
        (110, keys::BTN_A),
        (116, 0),
        (160, keys::BTN_START),
        (166, 0),
        (200, keys::BTN_RIGHT),
        (206, 0),
        (230, keys::BTN_A),
        (236, 0),
        (260, keys::BTN_LEFT),
        (266, 0),
        (290, keys::BTN_LEFT),
        (296, 0),
        (320, keys::BTN_A),
        (326, 0),
        (350, keys::BTN_A),
        (356, 0),
        (380, keys::BTN_A),
        (386, 0),
        (410, keys::BTN_RIGHT),
        (416, 0),
        (440, keys::BTN_RIGHT),
        (446, 0),
        (470, keys::BTN_A),
        (476, 0),
        (500, keys::BTN_A),
        (506, 0),
        (530, keys::BTN_LEFT),
        (536, 0),
        (560, keys::BTN_A),
        (566, 0),
        (590, keys::BTN_RIGHT),
        (596, 0),
        (620, keys::BTN_A),
        (626, 0),
        (650, keys::BTN_START),
        (656, 0),
        (2260, keys::BTN_A),
        (2266, 0),
        (2300, keys::BTN_LEFT),
        (2306, 0),
        (2330, keys::BTN_LEFT),
        (2336, 0),
        (2360, keys::BTN_A),
        (2366, 0),
    ];

    /// The gate script plus the card arm's **three** scene edges (the focus model moved the cycle
    /// from `Select` to the `R` shoulder, and `LIST` put the list into the cycle, ALBUM-UI.md §1.5).
    ///
    /// Built from [`GATE_REPLAY_SCRIPT`] by a `const fn` rather than copied, so the card arm cannot
    /// drift from the run every other term is measured on. The edges sit between the resume's release
    /// (166) and the first focus press (200) — the quietest stretch in the script, where a scene change
    /// cannot change the skip arithmetic the gate reads.
    #[cfg(all(feature = "replay-script-card", not(feature = "replay-script-viz")))]
    const CARD_REPLAY_INSET: [(u32, u16); 6] = [
        // Three `R` edges: the cycle is blank → art → list → title_card, so the card is the third
        // step (`LIST` inserted the list between art and the card). `BOOT` is in the registry and out of
        // that ring (U15), so the walk never touches it.
        (150u32, keys::BTN_R),
        (156, 0),
        (168, keys::BTN_R),
        (174, 0),
        (186, keys::BTN_R),
        (192, 0),
    ];

    /// **`VIZ`'s replay arm (AP-6)**: the card arm's three edges and a **fourth**, which steps from
    /// the title card to the meter (`meter` sits after `title_card` in the registry). Everything the
    /// gate script does after it — the focus walk, the skips, the second pause — then happens with
    /// the meter on screen and the reactors live, which is the run AP-6's terms are read
    /// from. `replay-script-viz` implies `replay-script-card`, so the script selection is the card's.
    ///
    /// **And two `Select` edges** (R3, 2026-12-09): the backdrop hidden at frame 243 and shown again at
    /// 513, each in a gap between the gate script's presses (after a release at 236 and 506, before the
    /// next press at 260 and 530). The run is then measured with the picture both ways, and the `viz:`
    /// row's `shown=true backdrop_toggles=2` says both presses reached the shadow and the art came back.
    #[cfg(feature = "replay-script-viz")]
    const CARD_REPLAY_INSET: [(u32, u16); 12] = [
        (150u32, keys::BTN_R),
        (156, 0),
        (168, keys::BTN_R),
        (174, 0),
        (186, keys::BTN_R),
        (192, 0),
        (194, keys::BTN_R),
        (198, 0),
        (243, keys::BTN_SELECT),
        (249, 0),
        (513, keys::BTN_SELECT),
        (519, 0),
    ];

    /// The length is derived from the two parts, never written out: the gate script grows at the prompt
    /// for `BOOT`, and a hand-maintained total is exactly the number that drifts.
    #[cfg(feature = "replay-script-card")]
    const CARD_REPLAY_SCRIPT: [(u32, u16); GATE_REPLAY_SCRIPT.len() + CARD_REPLAY_INSET.len()] =
        card_replay_script();

    #[cfg(feature = "replay-script-card")]
    const fn card_replay_script() -> [(u32, u16); GATE_REPLAY_SCRIPT.len() + CARD_REPLAY_INSET.len()]
    {
        let mut out = [(0u32, 0u16); GATE_REPLAY_SCRIPT.len() + CARD_REPLAY_INSET.len()];
        let inset = CARD_REPLAY_INSET;
        let mut i = 0;
        let mut inserted = 0;
        while i < GATE_REPLAY_SCRIPT.len() {
            while inserted < inset.len() && inset[inserted].0 < GATE_REPLAY_SCRIPT[i].0 {
                out[i + inserted] = inset[inserted];
                inserted += 1;
            }
            out[i + inserted] = GATE_REPLAY_SCRIPT[i];
            i += 1;
        }
        out
    }

    /// The gate script plus **one `R` edge immediately after a skip** — UI-5's ACT-3 witness
    /// (ALBUM-UI.md §9.2). The skip's truncate leaves the ring at its `SKIP_PRIME_CHUNKS` re-prime,
    /// and the producer has not yet refilled it to `PREFILL_SAMPLES`, so the scene entry lands on the
    /// **shallowest** ring this app can present. That is the one product risk §9.2 names, and it is
    /// why the entry must spread under the cell budget rather than paint whole: the gate reads
    /// `spread>0` and `underflows=0` from the `paint:` and `feed:` lines. The insert sits between the
    /// first skip's release (236) and the next gate press (260) — a few frames after the hand-off,
    /// inside the refill window, and far enough from the next press for the debounce.
    ///
    /// **Re-timed on the FLAC arm (2026-12-10, `CHROME-OBJ`): the `R` at 240, not 248.** The witness
    /// needs the ring to stay below its prefill for the whole 20-frame paint deadline, so the entry is
    /// *forced* onto a shallow ring and must spread. Until `CHROME-OBJ` the chrome's per-second commits
    /// (each a VBlank wait) slowed the post-skip refill enough for that to happen from 248; with the
    /// chrome presented from VBlank the refill finished ~9 frames after that `R`, and the entry painted
    /// whole on a healthy ring — the rule working, with nothing left to witness. Eight frames earlier
    /// the deadline falls inside the refill again. The gate's terms are unchanged.
    ///
    /// **The ULI2 arm keeps 248.** Its leg already expects the other outcome (deferred, then painted
    /// whole on a healthy ring inside the deadline — its short producer frames refill first), so it has
    /// nothing to re-time.
    #[cfg(all(feature = "replay-script-act3", feature = "backend-flac"))]
    const ACT3_REPLAY_INSET: [(u32, u16); 2] = [(240u32, keys::BTN_R), (246, 0)];
    #[cfg(all(feature = "replay-script-act3", not(feature = "backend-flac")))]
    const ACT3_REPLAY_INSET: [(u32, u16); 2] = [(248u32, keys::BTN_R), (254, 0)];

    #[cfg(feature = "replay-script-act3")]
    const ACT3_REPLAY_SCRIPT: [(u32, u16); GATE_REPLAY_SCRIPT.len() + ACT3_REPLAY_INSET.len()] =
        act3_replay_script();

    /// **`LIST`'s replay arm**: walk the scene cycle to the list, transfer the focus in with `Up`,
    /// move to the fourth row, and activate it. The cold entry is the **first** row (`enter =
    /// "first"`, ruled 2026-12-05), so three `Down`s reach the short final track; `A` retargets the
    /// transport to it through the ordinary skip hand-off, and the album then plays out and ends on
    /// its own. (`Up` and `Down` are both transfer keys; this arm uses `Up` and the host legs cover
    /// `Down`.)
    ///
    /// The script is deliberately tiny: its assertions are the scene summary (`last=list`), the
    /// skip row (`→track=3`, `content_at=5`), the paint line (a real list window painted), and the
    /// audio ledger (`underflows=0`). It is not a second traversal witness (`album-test` owns that).
    #[cfg(feature = "replay-script-list")]
    const LIST_REPLAY_SCRIPT: [(u32, u16); 18] = [
        // `BOOT` first, as in every arm: the album starts on a press, not on a fixture.
        (2, keys::BTN_START),
        (4, 0),
        (8, keys::BTN_RIGHT),
        (14, 0),
        (20, keys::BTN_R),
        (26, 0),
        (40, keys::BTN_R),
        (46, 0),
        (60, keys::BTN_UP),
        (66, 0),
        (80, keys::BTN_DOWN),
        (86, 0),
        (100, keys::BTN_DOWN),
        (106, 0),
        (120, keys::BTN_DOWN),
        (126, 0),
        (140, keys::BTN_A),
        (146, 0),
    ];

    #[cfg(feature = "replay-script-act3")]
    const fn act3_replay_script() -> [(u32, u16); GATE_REPLAY_SCRIPT.len() + ACT3_REPLAY_INSET.len()]
    {
        let mut out = [(0u32, 0u16); GATE_REPLAY_SCRIPT.len() + ACT3_REPLAY_INSET.len()];
        let inset = ACT3_REPLAY_INSET;
        let mut i = 0;
        let mut inserted = 0;
        while i < GATE_REPLAY_SCRIPT.len() {
            while inserted < inset.len() && inset[inserted].0 < GATE_REPLAY_SCRIPT[i].0 {
                out[i + inserted] = inset[inserted];
                inserted += 1;
            }
            out[i + inserted] = GATE_REPLAY_SCRIPT[i];
            i += 1;
        }
        out
    }

    /// R13's scenarios, in the same `(frame, mask)` units as [`GATE_REPLAY_SCRIPT`]: three press
    /// histories from the 2026-11-17 hardware session, so the emulator can be asked which of them a
    /// headless run refuses. Selected at build time by `replay-script-a|b|c`; with none of those
    /// features set [`REPLAY_SCRIPT`] is the gate's script, so `make album-test` is unchanged.
    ///
    /// These are **diagnostic arms, not gates**: they exist to classify R13 (a transport defect, a
    /// saturating counter, or a bound shaped by the gate's own script), and no bound was moved to
    /// suit them.
    ///
    /// To run one (the log is the verdict, and exit 124 is the pass path — a verdict loops forever):
    ///
    /// ```text
    /// cd examples/album_player
    /// cargo build --release --target thumbv4t-none-eabi --bin album-play \
    ///   --features "input-replay deep-audit replay-script-c"
    /// agb-gbafix target/thumbv4t-none-eabi/release/album-play -o /tmp/r13-c.gba
    /// timeout -k 5 240 mgba-test-runner /tmp/r13-c.gba | grep '^\[album-rom\]'
    /// ```
    ///
    /// **A — no presses at all.** The human's first leg: an unpressed playthrough of tracks 1→2→3
    /// ending `PASSED`. The fixture starts on track 1 (`START_TRACK`), plays it out, and the album
    /// auto-advances to its end.
    ///
    /// Since `BOOT` the row list is not empty: this leg presses Start and nothing else. That is the
    /// leg's claim now rather than no input at all — an album left alone after the prompt still plays to
    /// its end — and it is also the one arm that witnesses the boot screen being *only* a gate: one
    /// accepted press, no other action, no other scene.
    #[cfg(all(feature = "input-replay", feature = "replay-script-a"))]
    const REPLAY_SCRIPT_A: &[(u32, u16)] = &[(2, keys::BTN_START), (4, 0)];

    /// **`END`'s witness (ALBUM-UI.md §7.5): two sessions of an `at_end = "restart"` album.** `Start`
    /// begins session 1, `Right` gives the chrome the focus (the ring is shown) and `Select` hides the
    /// backdrop. The album then plays to its end, and the cart must come back to the prompt with no
    /// focus and the backdrop still hidden. The second `Start` begins session 2, which plays to the end
    /// and, being the script's last ([`REPLAY_SESSIONS`]), ends on the verdict, so the run terminates.
    ///
    /// The frames are the replay's own sampled frames, and nothing samples between a session's drain
    /// and the next prompt, so frame 1000 is the second prompt on any album shorter than ~15 s. The
    /// fixture (`make album-end-test`) is the six-track short album, ~7 s.
    #[cfg(all(feature = "input-replay", feature = "replay-script-end"))]
    const REPLAY_SCRIPT_END: &[(u32, u16)] = &[
        (2, keys::BTN_START),
        (4, 0),
        (60, keys::BTN_RIGHT),
        (62, 0),
        (100, keys::BTN_SELECT),
        (102, 0),
        (1000, keys::BTN_START),
        (1002, 0),
    ];

    /// **`PAUSED-SEEK`'s witness (ALBUM-UI.md §4.5, U14/U16, F14): track presses while `Paused`.** On the
    /// six-track short album (3 s, 2 s, 1 s, 0.5 s, 0.25 s, 10 ms; `make album-seek-test`):
    ///
    /// - **Pair 1**, paused ~0.6 s into track 0. `Right` focuses `previous` (the chrome's first item),
    ///   then `previous` twice: the first reads the playing visit (under two seconds) and wraps to track 5,
    ///   the second reads the displayed `0:00` and goes back one more, to 4 — property (ii). `Left` wraps
    ///   the focus to `next`, and `next` twice goes 4 → 5 → 0. The resume applies track 0: a retarget onto
    ///   the track that was paused is a restart from `0:00`.
    /// - **Pair 2**, paused early in that restarted track 0. `next` five times walks the displayed track
    ///   to 5, the 10 ms track, which is shorter than the prefill's depth: the refill ends when the visit
    ///   has nothing left to push, the album's last track plays, and the run ends on its verdict.
    #[cfg(all(feature = "input-replay", feature = "replay-script-seek"))]
    const REPLAY_SCRIPT_SEEK: &[(u32, u16)] = &[
        (2, keys::BTN_START),
        (4, 0),
        // Pair 1.
        (40, keys::BTN_START),
        (42, 0),
        (60, keys::BTN_RIGHT),
        (62, 0),
        (70, keys::BTN_A),
        (72, 0),
        (80, keys::BTN_A),
        (82, 0),
        (90, keys::BTN_LEFT),
        (92, 0),
        (100, keys::BTN_A),
        (102, 0),
        (110, keys::BTN_A),
        (112, 0),
        (130, keys::BTN_START),
        (132, 0),
        // Pair 2.
        (170, keys::BTN_START),
        (172, 0),
        (190, keys::BTN_A),
        (192, 0),
        (200, keys::BTN_A),
        (202, 0),
        (210, keys::BTN_A),
        (212, 0),
        (220, keys::BTN_A),
        (222, 0),
        (230, keys::BTN_A),
        (232, 0),
        (250, keys::BTN_START),
        (252, 0),
    ];

    /// How many album ends a REPLAY run plays before its verdict. One, except on `END`'s witness,
    /// whose script plays the album twice. A hardware build has no such bound: under
    /// `at_end = "restart"` it comes back to the prompt for as long as the cart is on.
    #[cfg(all(feature = "input-replay", feature = "replay-script-end"))]
    const REPLAY_SESSIONS: u32 = 2;
    #[cfg(all(feature = "input-replay", not(feature = "replay-script-end")))]
    const REPLAY_SESSIONS: u32 = 1;

    // `END`'s two build rules. The content proofs (`deep-audit`) mean something only at a verdict, so
    // an audited image cannot restart; and a REPLAY arm whose script stops pressing at one prompt would
    // wait at the next one forever, so only `END`'s own script may replay a restarting album.
    #[cfg(feature = "deep-audit")]
    const _: () = assert!(
        !assets::AT_END_RESTART,
        "a deep-audit build ends on its verdict: bake the album with [play] at_end = \"verdict\" (ALBUM-UI.md §7.5)"
    );
    #[cfg(all(feature = "input-replay", not(feature = "replay-script-end")))]
    const _: () = assert!(
        !assets::AT_END_RESTART,
        "this replay script plays one session; a restarting album needs replay-script-end (ALBUM-UI.md §7.5)"
    );

    /// **B — Right, Right, then play the third track out.** The human's second leg. Two presses a
    /// few hundred ms apart (0.6 s here), each strictly after the previous transition settled, then
    /// nothing: track 3 plays to the album's end.
    #[cfg(all(feature = "input-replay", feature = "replay-script-b"))]
    const REPLAY_SCRIPT_B: &[(u32, u16)] = &[
        (2, keys::BTN_START),
        (4, 0),
        (150, keys::BTN_RIGHT),
        (156, 0),
        (288, keys::BTN_RIGHT),
        (294, 0),
    ];

    /// **C — interactive-heavy at human cadence.** The leg that ends in `FAILED` on the cartridge,
    /// and the one that reproduces it here. Every press is 5 frames (84 ms) held; the gaps are in
    /// video frames (~59.7/s):
    ///
    /// | frames | input | why it is here |
    /// |---|---|---|
    /// | 300–805 | **three** Start pause/resume pairs, 100 frames (1.67 s) apart | the report's "repeated Start pause/resume", inside track 1's 30 s visit so a resume always has a ring head to prime |
    /// | 900–1045 | Right/Left alternating every 20 frames (335 ms) | the report's "repeated Left/Right": one press per period triplet, so some land inside the previous transition |
    /// | 1100–1870 | **18** Rights every 45 frames (753 ms) | "more than three Right skips" — past the four the report names and past [`SKIP_LOG`]'s 16 |
    /// | 1870– | *(no more input)* | the settling: track 3, which the 18 Rights wrap onto from track 1, plays out to the album's end |
    ///
    /// The cadence is the whole point of the scenario: the gate's script spaces every action a track
    /// apart (~1000 frames), so it never has two transitions in flight and never approaches a fixed
    /// cap. This one does both, at the rate a human reaches them.
    #[cfg(all(feature = "input-replay", feature = "replay-script-c"))]
    const REPLAY_SCRIPT_C: &[(u32, u16)] = &[
        // `BOOT`, as in every arm.
        (2, keys::BTN_START),
        (4, 0),
        (300, keys::BTN_START),
        (305, 0),
        (400, keys::BTN_START),
        (405, 0),
        (500, keys::BTN_START),
        (505, 0),
        (600, keys::BTN_START),
        (605, 0),
        (700, keys::BTN_START),
        (705, 0),
        (800, keys::BTN_START),
        (805, 0),
        (900, keys::BTN_RIGHT),
        (905, 0),
        (920, keys::BTN_LEFT),
        (925, 0),
        (940, keys::BTN_RIGHT),
        (945, 0),
        (960, keys::BTN_LEFT),
        (965, 0),
        (980, keys::BTN_RIGHT),
        (985, 0),
        (1000, keys::BTN_LEFT),
        (1005, 0),
        (1020, keys::BTN_RIGHT),
        (1025, 0),
        (1040, keys::BTN_LEFT),
        (1045, 0),
        (1100, keys::BTN_RIGHT),
        (1105, 0),
        (1145, keys::BTN_RIGHT),
        (1150, 0),
        (1190, keys::BTN_RIGHT),
        (1195, 0),
        (1235, keys::BTN_RIGHT),
        (1240, 0),
        (1280, keys::BTN_RIGHT),
        (1285, 0),
        (1325, keys::BTN_RIGHT),
        (1330, 0),
        (1370, keys::BTN_RIGHT),
        (1375, 0),
        (1415, keys::BTN_RIGHT),
        (1420, 0),
        (1460, keys::BTN_RIGHT),
        (1465, 0),
        (1505, keys::BTN_RIGHT),
        (1510, 0),
        (1550, keys::BTN_RIGHT),
        (1555, 0),
        (1595, keys::BTN_RIGHT),
        (1600, 0),
        (1640, keys::BTN_RIGHT),
        (1645, 0),
        (1685, keys::BTN_RIGHT),
        (1690, 0),
        (1730, keys::BTN_RIGHT),
        (1735, 0),
        (1775, keys::BTN_RIGHT),
        (1780, 0),
        (1820, keys::BTN_RIGHT),
        (1825, 0),
        (1865, keys::BTN_RIGHT),
        (1870, 0),
    ];

    // The selection itself: one compiled-in script per build, chosen by feature. A gate build names
    // none of them, so it gets the script `make album-test` asserts on.
    #[cfg(all(feature = "input-replay", feature = "replay-script-list"))]
    const REPLAY_SCRIPT: &[(u32, u16)] = &LIST_REPLAY_SCRIPT;
    #[cfg(all(
        feature = "input-replay",
        feature = "replay-script-act3",
        not(feature = "replay-script-list")
    ))]
    const REPLAY_SCRIPT: &[(u32, u16)] = &ACT3_REPLAY_SCRIPT;
    #[cfg(all(
        feature = "input-replay",
        feature = "replay-script-card",
        not(feature = "replay-script-act3"),
        not(feature = "replay-script-list")
    ))]
    const REPLAY_SCRIPT: &[(u32, u16)] = &CARD_REPLAY_SCRIPT;
    #[cfg(all(
        feature = "input-replay",
        feature = "replay-script-a",
        not(feature = "replay-script-card"),
        not(feature = "replay-script-act3"),
        not(feature = "replay-script-list")
    ))]
    const REPLAY_SCRIPT: &[(u32, u16)] = REPLAY_SCRIPT_A;
    #[cfg(all(
        feature = "input-replay",
        feature = "replay-script-b",
        not(feature = "replay-script-card"),
        not(feature = "replay-script-act3"),
        not(feature = "replay-script-list")
    ))]
    const REPLAY_SCRIPT: &[(u32, u16)] = REPLAY_SCRIPT_B;
    #[cfg(all(
        feature = "input-replay",
        feature = "replay-script-c",
        not(feature = "replay-script-card"),
        not(feature = "replay-script-act3"),
        not(feature = "replay-script-list")
    ))]
    const REPLAY_SCRIPT: &[(u32, u16)] = REPLAY_SCRIPT_C;
    #[cfg(all(feature = "input-replay", feature = "replay-script-end"))]
    const REPLAY_SCRIPT: &[(u32, u16)] = REPLAY_SCRIPT_END;
    #[cfg(all(feature = "input-replay", feature = "replay-script-seek"))]
    const REPLAY_SCRIPT: &[(u32, u16)] = REPLAY_SCRIPT_SEEK;
    #[cfg(all(
        feature = "input-replay",
        not(any(
            feature = "replay-script-a",
            feature = "replay-script-b",
            feature = "replay-script-c",
            feature = "replay-script-card",
            feature = "replay-script-act3",
            feature = "replay-script-list",
            feature = "replay-script-end",
            feature = "replay-script-seek"
        ))
    ))]
    const REPLAY_SCRIPT: &[(u32, u16)] = &GATE_REPLAY_SCRIPT;
    #[cfg(all(
        feature = "replay-script-seek",
        any(
            feature = "replay-script-a",
            feature = "replay-script-b",
            feature = "replay-script-c",
            feature = "replay-script-card",
            feature = "replay-script-act3",
            feature = "replay-script-list",
            feature = "replay-script-end"
        )
    ))]
    compile_error!("replay-script-seek and another script are two different key scripts; pick one");
    #[cfg(all(
        feature = "replay-script-end",
        any(
            feature = "replay-script-a",
            feature = "replay-script-b",
            feature = "replay-script-c",
            feature = "replay-script-card",
            feature = "replay-script-act3",
            feature = "replay-script-list"
        )
    ))]
    compile_error!("replay-script-end and another script are two different key scripts; pick one");

    // One script per build: two scenario features would silently pick one of them by `cfg` order.
    #[cfg(all(feature = "replay-script-a", feature = "replay-script-b"))]
    compile_error!("replay-script-a and replay-script-b are two different key scripts; pick one");
    #[cfg(all(feature = "replay-script-b", feature = "replay-script-c"))]
    compile_error!("replay-script-b and replay-script-c are two different key scripts; pick one");
    #[cfg(all(feature = "replay-script-a", feature = "replay-script-c"))]
    compile_error!("replay-script-a and replay-script-c are two different key scripts; pick one");
    #[cfg(all(
        feature = "replay-script-card",
        any(
            feature = "replay-script-a",
            feature = "replay-script-b",
            feature = "replay-script-c"
        )
    ))]
    compile_error!(
        "replay-script-card and a diagnostic script are two different key scripts; pick one"
    );
    #[cfg(all(
        feature = "replay-script-act3",
        any(
            feature = "replay-script-a",
            feature = "replay-script-b",
            feature = "replay-script-c",
            feature = "replay-script-card"
        )
    ))]
    compile_error!("replay-script-act3 and another script are two different key scripts; pick one");
    #[cfg(all(
        feature = "replay-script-list",
        any(
            feature = "replay-script-a",
            feature = "replay-script-b",
            feature = "replay-script-c",
            feature = "replay-script-card",
            feature = "replay-script-act3"
        )
    ))]
    compile_error!("replay-script-list and another script are two different key scripts; pick one");

    /// The track a direction command moves to, §5.3's wrap at the album's ends.
    ///
    /// No modulo: §6's rule is "no divide on any path", and two compares are cheaper than the divide
    /// the ring's own code refuses at the same size.
    fn neighbour(track: usize, verb: ui::Verb, n_tracks: usize) -> usize {
        match verb {
            ui::Verb::TrackNext => {
                let next = track + 1;
                if next == n_tracks { 0 } else { next }
            }
            ui::Verb::TrackPrev => {
                if track == 0 {
                    n_tracks - 1
                } else {
                    track - 1
                }
            }
            // The toggle never asks for a target: it is the faded pause/resume in place, and the
            // dispatcher routes it to its own arm.
            ui::Verb::TransportToggle => track,
        }
    }

    /// The pane's state for `scene`: what the **declaration** says its pane holds, with the album's row
    /// count as the rows. The list's *values* — cursor, scroll, entered — stay in the model; this only
    /// supplies the count, and `Scene::show` keeps the remembered position (R5). There is no
    /// `if scene == List` here: `focus = "items"` in the spec is the only place "does this scene have
    /// rows" is written (D9), and `SceneState::declared` is the only thing that reads it.
    fn scene_state_for(scene: surface::SceneId, album: &Album<'static>) -> ui::scene::SceneState {
        ui::scene::SceneState::declared(scene, album.n_tracks() as usize)
    }

    // ------------------------------------------------------------------ feeder

    /// Hand the next ring chunk to the free ping-pong slot and return the two pointers
    /// [`rearm_dma`] needs.
    ///
    /// Raw pointers to the slot BEFORE filling, in their own statement: the static never moves, so
    /// they stay valid past the borrow, and the caller consumes them once the copy is done.
    /// Destructuring to field borrows avoids double-borrowing the struct through two `IndexMut`s in
    /// one expression (which is what `bufs.l[bufs.next]` would be) —
    /// `product_play_main.rs:818-860`.
    ///
    /// `transport` is the hand-off gain's home (§4.4): `take_chunk` has just copied the
    /// ring's next chunk into the slot that starts playing on the next `rearm_dma`, so scaling it
    /// *here* — after the copy and before the re-arm, in the same critical section — fades exactly
    /// what is about to be heard and never touches the ring. That is what makes a pause resumable
    /// without a seek; the producer-side shape the probe uses would dim 1.23 s of queued audio.
    ///
    /// The gain's home also owns the transition's deferral (`Transport::note_hand_off`): the note is
    /// taken **before** the gain is applied, so it asks about the slot the previous period handed over
    /// — the one that is finishing now — not about the ramp this period is about to apply.
    fn take_into_slot(
        bufs: &mut SndBufs,
        feed: &mut RingFeed<RING_SAMPLES>,
        finished: bool,
        transport: &mut Transport,
        scan: bool,
    ) -> (Chunk, *const u8, *const u8, bool) {
        let (lp, rp) = {
            let SndBufs {
                l0,
                r0,
                l1,
                r1,
                next,
            } = &*bufs;
            if *next == 0 {
                (l0.as_ptr(), r0.as_ptr())
            } else {
                (l1.as_ptr(), r1.as_ptr())
            }
        };
        let verdict = {
            let SndBufs {
                l0,
                r0,
                l1,
                r1,
                next,
            } = &mut *bufs;
            let (dl, dr) = if *next == 0 {
                (&mut l0[..], &mut r0[..])
            } else {
                (&mut l1[..], &mut r1[..])
            };
            let taken = feed.take_chunk(dl, dr, CHUNK, finished);
            // The deferral's whole cost (see `Transport::note_hand_off`): this is the boundary at
            // which the previous slot has finished playing, so the transport can tell that a
            // ramped-but-silent chunk has been served rather than merely handed over.
            transport.note_hand_off();
            // The hand-off, in place: no copy, no second buffer, and the ring's bytes are read
            // once and never written.
            transport.apply(dl, dr);
            // The bytes the DMA is about to be given, after the gain: that is what the skip's wire
            // watch asks about (see `all_silent`).
            let silent = scan && all_silent(dl) && all_silent(dr);
            *next = 1 - *next;
            (taken, silent)
        };
        (verdict.0, lp, rp, verdict.1)
    }

    /// Whether every byte of a handed-off slot is `0x00`.
    ///
    /// `0x00` **is** silence: `fifo_byte` is `(sample >> 8) as u8`, i.e. signed 8-bit around zero
    /// (`transport::scale_byte`'s docs), and `take_chunk` zero-fills whatever a `Starved` or `Tail`
    /// chunk did not fill. So "all zeros" is the wire's own silence verdict — the question the probe's
    /// skip arm asked (`probe_hw.rs:560-575`), asked here of the bytes after the hand-off gain has
    /// been applied rather than of the ring's.
    fn all_silent(bytes: &[u8]) -> bool {
        bytes.iter().all(|&byte| byte == 0)
    }

    /// The mixer interrupt: hand the next chunk to the sound DMA, or silence if the producer has
    /// not delivered one.
    ///
    /// The period audit (two volatile reads + integer compares), then `take_chunk` + the slot flip +
    /// [`rearm_dma`] + the counters, and **nothing else** (§4.5, and the reference's handler at
    /// `product_play_main.rs:746-899`): no decode, no log, no allocation, no multiply-heavy math —
    /// not even the audit's. All three static borrows use the `CriticalSection` token the handler is
    /// handed, which is also the race gate — the producer only touches the ring inside a critical
    /// section, so a copy cannot be interleaved by anything.
    ///
    /// **The hand-off gain is the one addition, and it is not bracketed.** A bracket
    /// here would be a second timer read pair on the deadline the bracket is protecting, so the
    /// measure of this handler's cost is the audit the reads above already feed: a feeder slower than
    /// the FIFO's 16-sample grace is `late`/`late_max`, and one that misses a period entirely is
    /// `coalesced`. The steady-state cost is one `is_transparent` compare plus the deferral's one
    /// `is_silent` compare and a store (a period with no fade in flight returns immediately); a fade
    /// period pays a multiply, shift and clamp per channel-sample over one chunk. Both runs' audits
    /// read `coalesced=0 late=0 late_max=0`, including the fade chunks the REPLAY run served, so the
    /// addition did not move the deadline.
    fn feeder(cs: critical_section::CriticalSection<'_>) {
        // `crash-probe`: sample the stack at the timer handler's shallowest point
        // (HARDWARE-CRASH.md §6.2). Probe-only: the product build has no such code.
        #[cfg(feature = "crash-probe")]
        crate::probe::sample_sp_irq();
        // `stack-probe` (PV-13, #321's first piece): the feeder's entry SP — the
        // other IRQ chain, and the one no instrument had named before the vblank
        // pair. Same single-writer-per-slot argument as the vblank handler.
        #[cfg(all(feature = "stack-probe", feature = "backend-uli2", target_arch = "arm"))]
        backend::uli2::stack_probe::sample(backend::uli2::stack_probe::FEEDER);
        // The audit reads stay first, exactly as the harness orders them: their whole point is how
        // long the interrupt sat, and any work before them would be inside the answer
        // (`product_play_main.rs:746-760`). Two reads are ~10² cycles, far under the 16-sample grace
        // this rate's DMA gives the re-arm.
        let (periods, delay) = unsafe {
            (
                io_read_u16(regs::REG_TM2_DATA),
                u32::from(io_read_u16(regs::REG_TM1_DATA).wrapping_sub(TM1_RELOAD)),
            )
        }; // SAFETY: fixed I/O addresses from `gba_audio_hw::regs`, read only.

        let mut bufs = BUFS.borrow_ref_mut(cs);
        let mut feed = FEED.borrow_ref_mut(cs);
        let mut stats = STATS.borrow_ref_mut(cs);
        let mut transport = TRANSPORT.borrow_ref_mut(cs);

        // The skip's second measurement, read *before* the gain spends this chunk's cover count: a
        // countdown of one means this is the last cover chunk, so the next period is the new track's
        // own first chunk. `handler_entries` is incremented in the audit below (the reference's
        // order), so this entry's own index is `+ 1` and the next one is `+ 2`.
        //
        // Only the slot whose cover is counting can be waiting for this stamp, and at most one can be:
        // a second transition needs the first ramp back, which spends the countdown. Each armed slot
        // still waiting takes it, and no slot can steal another's.
        let armed = stats.watch_armed;
        if armed != 0 && transport.gain().held_chunks() == 1 {
            let content_at = stats.handler_entries.wrapping_add(2);
            let mut waiting = armed;
            while waiting != 0 {
                let index = waiting.trailing_zeros() as usize;
                waiting &= waiting - 1;
                let slot = &mut stats.watch[index];
                if slot.content_at == 0 {
                    slot.content_at = content_at;
                }
            }
        }

        let gap = periods.wrapping_sub(stats.last_period);
        stats.last_period = periods;
        if gap > 1 {
            // Whole period(s) of overflow coalesced into this one delivery: the repeat DMA
            // replayed the buffer it still had.
            stats.coalesced += u32::from(gap - 1);
        }
        // A gap greater than one means timer1 re-wrapped past a whole period, so the coalesced
        // count already owns that case; only a gap of one times a sub-period lateness, and that is
        // the late splice (`product_play_main.rs:790-793`).
        if gap == 1 && delay > REARM_GRACE_SAMPLES {
            stats.late_servicings += 1;
            if delay > stats.max_delay_samples {
                stats.max_delay_samples = delay;
            }
        }
        stats.handler_entries += 1;

        let finished = stats.finished;
        let scan = stats.watch_armed != 0;
        let (verdict, lp, rp, silent) =
            take_into_slot(&mut *bufs, &mut *feed, finished, &mut transport, scan);
        // The wire watch (D4's "measured at AP-1, not asserted"): the first all-silent period after the
        // hand-off's mark, then the first non-silent one after that. `handler_entries` is the period
        // clock — it was just incremented, so this entry's index is the value latched. **Per slot**: each
        // armed record waits for its own stamps, so a later hand-off cannot move an earlier one's. The
        // mask walk costs one iteration per armed slot and one compare when none is.
        if scan {
            let entry = stats.handler_entries;
            let mut armed = stats.watch_armed;
            while armed != 0 {
                let index = armed.trailing_zeros() as usize;
                armed &= armed - 1;
                let slot = &mut stats.watch[index];
                if slot.new_at != 0 {
                    continue;
                }
                if slot.silent_at == 0 {
                    if silent {
                        slot.silent_at = entry;
                    }
                } else if !silent {
                    slot.new_at = entry;
                }
            }
        }
        // The session clock (§10.4, ruled option A). It counts what this period actually
        // committed — a whole chunk, a classified tail's real samples, or nothing — so it equals
        // `RingFeed`'s `consumed` by construction rather than by a parallel computation: the seam
        // prints it and the transport drives the bar and the mm:ss readout from it.
        let committed = match verdict {
            Chunk::Full => {
                stats.tail_padding = 0;
                CHUNK as u32
            }
            Chunk::Tail { real } => {
                stats.tail_periods += 1;
                // The boundary gap's sub-period term: what this period did not carry, and the DMA
                // therefore rendered as silence after the visit's last real sample.
                stats.tail_padding = CHUNK as u32 - real as u32;
                real as u32
            }
            Chunk::Starved => {
                stats.starved_periods += 1;
                // Only a starved period while the producer still has work is an underflow. The
                // ledger did not advance for it (`take_chunk` consumes nothing it does not copy),
                // so real samples stay queued behind the silence.
                if !finished {
                    stats.underflows += 1;
                }
                0
            }
        };
        drop(feed);
        // SAFETY: aligned pointers into the static ping-pong; the other slot was handed to the DMA
        // a whole period ago, and the FIFO's 4-word pulls (µs for a whole buffer) are long finished
        // by the next period (17.1 ms at this rate) — `product_play_main.rs:878-883`.
        unsafe { rearm_dma(lp, rp, &CHAIN) };
        // After the re-arm, never before it: the DMA's next buffer is the deadline, and this is a
        // load/add/store that buys nothing if the re-arm is late.
        position::commit(committed);
        drop(bufs);
    }

    // ------------------------------------------------- §4.4's pause, from both sides

    /// Hand the ring's head to the DMA through the hand-off gain: the boot prime, and a resume's.
    ///
    /// One chunk, then `rearm_dma`, exactly as the boot path does. `take_chunk` zero-pads a
    /// classified tail, so a prime at the very end of a track still hands over a whole buffer. The
    /// session clock is committed here for the same reason the boot prime commits: this chunk
    /// reached the DMA, so it is no longer queued.
    ///
    /// `false` means the ring had nothing to give — at boot that is a refusal, and after a resume it
    /// is a FAIL. Arming a chain with no primed buffer would start a starved run, which is the one
    /// thing the shipped order exists to prevent.
    fn prime_hand_off() -> bool {
        critical_section::with(|cs| {
            let mut bufs = BUFS.borrow_ref_mut(cs);
            let mut feed = FEED.borrow_ref_mut(cs);
            let mut transport = TRANSPORT.borrow_ref_mut(cs);
            let mut stats = STATS.borrow_ref_mut(cs);
            let finished = stats.finished;
            let (verdict, lp, rp, _) =
                take_into_slot(&mut *bufs, &mut *feed, finished, &mut transport, false);
            let committed = match verdict {
                Chunk::Full => CHUNK as u32,
                Chunk::Tail { real } => real as u32,
                Chunk::Starved => return false,
            };
            // SAFETY: aligned pointers into the static ping-pong, filled for a whole transfer by
            // `take_chunk` just above.
            unsafe { rearm_dma(lp, rp, &CHAIN) };
            position::commit(committed);
            stats.primes += 1;
            true
        })
    }

    /// Whether the ring can supply the resume's prime **now** — the question `take_chunk` asks, asked
    /// one level earlier so the transport can route a starved resume instead of refusing it (the
    /// Q18's ruling: a product must not stop when a listener asks to hear the track again).
    ///
    /// Not a new threshold and not a second classification: `Chunk::Starved` is exactly what a
    /// `ready() < CHUNK` ring hands a feeder, and a finished visit's short tail is a `Chunk::Tail` at
    /// any `ready() > 0` — the same distinction `prime_hand_off`'s own `finished` argument selects, read
    /// from the same `Stats::finished` flag. Asking it one pass early cannot make the answer wrong in a
    /// way that matters: the chain is frozen, so nothing is being consumed underneath it, and the direct
    /// arm still goes through `prime_hand_off`'s own `false` for the truly empty ring.
    fn ring_primable() -> bool {
        critical_section::with(|cs| {
            let stats = STATS.borrow_ref(cs);
            let feed = FEED.borrow_ref(cs);
            feed.ready() >= CHUNK || (stats.finished && feed.ready() > 0)
        })
    }

    /// Whether a starved resume's refill has reached the depth the plan requires before audio may start
    /// at all: [`PREFILL_SAMPLES`], §4.2b's own figure and the boot prefill's target — not a second,
    /// smaller number to argue about.
    ///
    /// The **caller** owns that question: `Transport::end_buffer` has no ring to look at and says so
    /// ("the caller asks when the ring reaches the target and may ask on every pass afterwards"), and the
    /// state machine's half is the state and the ramp. Keeping the threshold out of the transport is also
    /// what keeps it a borrow of `geometry`'s constant rather than a second definition of it.
    ///
    /// `ready()`, not `pushed()`: the boot prefill measures an empty ring, where the two are the same
    /// number, and here they are not. Crossing the target in a *whole* frame is the boot path's
    /// behaviour too, and `geometry.rs` pins at compile time that every reachable entry depth reaches the
    /// target in [`geometry::PREFILL_FRAMES`] frames — so the wait is never "the last few hundred
    /// samples, forever".
    fn ring_refilled() -> bool {
        critical_section::with(|cs| FEED.borrow_ref(cs).ready() >= PREFILL_SAMPLES)
    }

    /// Re-arm the chain from the ring's head: the resume's arm, on either route the transport reached it
    /// by (the direct prime, or the starved-resume refill — both answer [`Step::Prime`]).
    ///
    /// The order is the boot path's, for the boot path's reasons (`enable_sound` → prime →
    /// `clear_timer1_if` → the already-installed handler → `arm_audio_chain`), under one critical
    /// section for the reason `freeze_chain` gives: no vblank bracket may straddle the timer reset.
    /// `prime_hand_off` takes its own nested section inside this one, which agb's implementation allows.
    /// `false` is the truly empty album — §15 Q13's and R5's subject, not the refill rule's, and the caller keeps
    /// its named FAIL for it.
    fn resume_arm(timers: &mut agb::timer::AllTimers<'_>) -> bool {
        critical_section::with(|_cs| {
            if !prime_hand_off() {
                return false;
            }
            enable_sound();
            clear_timer1_if();
            arm_audio_chain(timers, &CHAIN);
            true
        })
    }

    /// Close a resume: read the position the chain is being re-armed on, re-arm it, and complete the
    /// pause's record. Both routes end here — the direct prime in the pass that served the press, a
    /// refill in whichever pass reaches the target — and only *when* differs, which is the record's
    /// business, not this function's.
    ///
    /// The position is read **before** the prime: the prime commits a chunk to the DMA, and the pause's
    /// claim is about the sample the resume started from, not the one after its first buffer.
    fn complete_resume(
        timers: &mut agb::timer::AllTimers<'_>,
        pauses: &mut Pauses,
        press_frame: u32,
        refilled: bool,
    ) -> Result<(), &'static str> {
        let at_resume = position::committed_samples();
        if !resume_arm(timers) {
            return Err("the resume had nothing to prime — the ring was empty");
        }
        pauses.resumed(press_frame, frame_latch(), at_resume, refilled);
        Ok(())
    }

    /// **`PAUSED-SEEK`'s application** (ALBUM-UI.md §4.5, U14/U16): the resume of a pair that took a
    /// track press while `Paused`. Called with the chain still frozen and before the toggle, and returns
    /// the samples the truncate stepped over.
    ///
    /// It is the deferred option the ruling chose, and it needs no state the transport does not have:
    /// the ring is emptied (the paused track's queued audio is the skip's stale span, booked in
    /// `dropped` the same way), the visit is closed on the session clock and the target opened, and the
    /// new visit starts on the **same** clock reading, because nothing was played in between. No silence
    /// cover: a frozen chain cannot starve, so the toggle that follows finds an empty ring and takes the
    /// refill route — decode to the prefill's depth, then the same prime a resume always arms with, with
    /// the gain ramping in on the new track's first chunk. Out of line, like [`reset_session`], so its
    /// temporaries stay out of `main`'s frame.
    #[inline(never)]
    fn apply_paused_seek(
        producer: &mut Producer<'_>,
        visits: &mut Visits,
        paint: &mut Paint,
        target: usize,
    ) -> Result<u32, SourceError> {
        let committed = position::committed_samples();
        let dropped = critical_section::with(|cs| {
            let mut feed = FEED.borrow_ref_mut(cs);
            let mut stats = STATS.borrow_ref_mut(cs);
            let dropped = feed.truncate() as u32;
            stats.dropped_samples = stats.dropped_samples.saturating_add(dropped);
            // The new visit has pushed nothing: a `finished` left from the paused track's last frame
            // would make the prime treat the new track's first chunk as a tail.
            stats.finished = false;
            dropped
        });
        visits.close(producer.pushed as u32, committed);
        producer.open_track(target)?;
        visits.begin(target, committed);
        paint.start(assets::TRACKS[target].n_samples as u32, committed);
        Ok(dropped)
    }

    // ----------------------------------------------------- §4.4's skip, from both sides

    /// The wire watch's state and the counters around it, read in one instant.
    ///
    /// One of these is **one record's** latch (`slot`'s stamps, plus the counters live at the moment it
    /// is read), which is what makes "every transition resolves from its own latch" true: the stamps and
    /// the underflow mark a record's delta is taken from are its slot's, not a shared watch's.
    struct Watch {
        /// The period the hand-off's mark was taken at.
        at: u32,
        /// The first all-silent period after the mark, and the first non-silent one after that.
        silent_at: u32,
        new_at: u32,
        /// The first period after the cover countdown: where the new track's own chunk starts.
        content_at: u32,
        /// The underflow count now, and at the mark: the delta is the skip's own claim. The mark's
        /// value is taken inside the hand-off's critical section, so a period starved between the mark
        /// and the record being opened cannot be lost from the delta.
        underflows: u32,
        underflows_at: u32,
        /// The starved periods now, and when the advancing visit's drain was observed: the delta is
        /// the track boundary's own silence, in whole periods. A press adds a
        /// press-to-hand-off wait; a drain has none, so this delta is the whole of the machinery's
        /// share of the gap.
        starved: u32,
        starved_at: u32,
    }

    /// What one armed slot's wire watch has seen so far (D4's "measured at AP-1, not asserted").
    fn watch_state(slot: u8) -> Watch {
        critical_section::with(|cs| {
            let stats = STATS.borrow_ref(cs);
            let seen = stats.watch[slot as usize];
            Watch {
                at: seen.at,
                silent_at: seen.silent_at,
                new_at: seen.new_at,
                content_at: seen.content_at,
                underflows: stats.underflows,
                underflows_at: seen.underflows_at,
                starved: stats.starved_periods,
                starved_at: stats.advance_starved_at,
            }
        })
    }

    /// Free one wire-watch slot: the record that armed it has resolved, or never opened (its row
    /// overflowed the log, which is already that run's gated failure). The next arm re-zeroes the slot,
    /// so a resolved transition costs the feeder nothing after this.
    fn watch_disarm(slot: u8) {
        critical_section::with(|cs| {
            let mut stats = STATS.borrow_ref_mut(cs);
            let bit = 1u16 << slot;
            if stats.watch_armed & bit != 0 {
                stats.watch_armed &= !bit;
                stats.watch[slot as usize] = WatchSlot::FREE;
            }
        });
    }

    /// Arm one free wire-watch slot for a hand-off and return its index: the record that hand-off opens
    /// owns the slot until its own new track reaches the wire.
    ///
    /// Called inside [`transition_hand_off`]'s critical section, so the mark and the transition cannot
    /// be interleaved by a feeder entry. **All slots armed is a named refusal**, never a reuse: reusing
    /// one is the shared latch that was R13's second defect, and a refusal is a FAIL line a reader can
    /// act on while a silent overwrite is a wrong number in someone else's row.
    fn watch_arm(stats: &mut Stats) -> Result<u8, &'static str> {
        let armed = stats.watch_armed;
        let at = stats.handler_entries;
        let underflows_at = stats.underflows;
        for (index, slot) in stats.watch.iter_mut().enumerate() {
            let bit = 1u16 << index;
            if armed & bit != 0 {
                continue;
            }
            *slot = WatchSlot {
                at,
                silent_at: 0,
                new_at: 0,
                content_at: 0,
                underflows_at,
            };
            stats.watch_armed |= bit;
            return Ok(index as u8);
        }
        Err("every wire-watch slot was armed: a hand-off would have had no latch of its own")
    }

    /// One whole chunk of zeros as real ring data — §4.4 step 4's cover.
    ///
    /// **Whole chunks, always.** `take_chunk` takes whole chunks only, so a partial push left in the
    /// ring while the producer is running can never be taken: it starves the DMA forever and every
    /// later period books an underflow (`examples/album_probe/src/probe_hw.rs:735-740`). Each push
    /// is its own critical section for the same reason the producer's slices are: a `CHUNK`-sized
    /// section costs ~4,014 c, a whole cover's would be 4× that against a 16-sample (9,199 c) grace.
    fn push_cover_chunk() -> bool {
        critical_section::with(|cs| {
            let outcome = FEED.borrow_ref_mut(cs).push_bytes(&ZEROS, &ZEROS);
            let ok = outcome.is_ok();
            if ok {
                let mut stats = STATS.borrow_ref_mut(cs);
                stats.cover_samples = stats.cover_samples.saturating_add(CHUNK as u32);
            }
            ok
        })
    }

    /// What a skip's or a track end's hand-off did, in the units the ledger and the log read.
    struct HandOff {
        /// Samples `truncate()` stepped over — §4.4 step 2's own witness. **Zero on a track end**:
        /// the ring was already drained, so there was nothing stale to step over.
        dropped: u32,
        /// Whether this hand-off **performed** a truncate. A pressed skip does, even when the ring is
        /// empty (`dropped == 0`); a track end does not. This is the property the skip rows gate in
        /// place of `dropped >= 1`, which was a scenario rather than a claim (R13).
        truncated: bool,
        /// The session clock at the instant of the hand-off, before any cover chunk could be
        /// committed. The new visit's paint base is this plus the cover (see the caller).
        committed: u32,
        /// Samples of silence in the outgoing visit's last chunk: the zero padding of its classified
        /// tail, read inside the hand-off's section so a cover chunk taken by the feeder afterwards
        /// cannot clear it. Zero when the visit ended on a full chunk. This is the sub-period term of
        /// a track boundary's gap.
        tail_padding: u32,
        /// The wire-watch slot this hand-off armed. The record opened for the hand-off owns it, and only
        /// that record's own readings ever come out of it.
        watch: u8,
    }

    /// §4.4's steps 2, 4 (its first chunk) and 5's arming — in **one** critical section.
    ///
    /// Three things have to happen together, and each was learned the hard way:
    ///
    /// - the transport's transition (`begin_reprime`), because it arms the gain's cover hold and a
    ///   feeder period landing before the truncate would spend a cover count on a chunk of the old
    ///   track — starting the ramp-in one chunk early, which puts the new track's first samples on
    ///   the wire at full gain;
    /// - `RingFeed::truncate()`, because the queued span is the *old* track and §4.4 step 2 says it is
    ///   dropped, not played;
    /// - the cover's first whole chunk, because a **bare** truncate leaves a window in which a feeder
    ///   period finds an empty ring with the producer still running: that period is `Starved` and
    ///   books an underflow that is really an artefact of the window
    ///   (`examples/album_probe/src/probe_hw.rs:840-875` — `truncate_stale` does exactly this, and
    ///   this is the app's own re-implementation of that shape, not a call into the probe: §2.2/D4).
    ///
    /// `finished` is cleared here too. It marks *this visit's* last push, and the new track has not
    /// pushed anything yet — leaving it set would classify the new track's first starved period as a
    /// `Tail` and hide it from the underflow count.
    ///
    /// The wire watch's mark is taken at this instant rather than at the command, and that is the
    /// honest place for it: the fade-out was applied to the chunk the feeder had *already taken*, so
    /// the old track's ramp-out is heard **before** this mark, and what the mark measures is the
    /// hand-off — whether any stale audio follows it.
    ///
    /// **`truncate` is the one thing a press and a track end do not share.** A press's queued span
    /// is the old track and §4.4 step 2 drops it. A track end reaches here only after
    /// [`visit_drained`] (`consumed == pushed`), so the ring holds none of the old track and there
    /// is nothing stale to drop; calling `truncate()` there would put a zero in `dropped` that no
    /// truncate earned. The rest — the transport's transition, the cleared `finished`, the cover's
    /// first whole chunk, in one section — is the same sequence for both, which is why this is one
    /// function and not two.
    fn transition_hand_off(truncate: bool) -> Result<HandOff, &'static str> {
        critical_section::with(|cs| {
            let mut feed = FEED.borrow_ref_mut(cs);
            let mut transport = TRANSPORT.borrow_ref_mut(cs);
            let mut stats = STATS.borrow_ref_mut(cs);
            if !transport.begin_reprime(SKIP_PRIME_CHUNKS) {
                return Err("the hand-off was not in its transition");
            }
            let dropped = if truncate {
                let dropped = feed.truncate() as u32;
                stats.dropped_samples = stats.dropped_samples.saturating_add(dropped);
                dropped
            } else {
                // Nothing stale to drop: the ring was drained before the hand-off, so `dropped` is
                // zero by construction rather than by measurement.
                0
            };
            // The wire watch is armed for **both** kinds of hand-off, one slot per
            // in-flight transition. A press's row uses it to say no stale audio followed the truncate;
            // a track end's uses the same latch to say the same of a drained ring, and to put a number
            // on the boundary's silence. A press adds its own press-to-hand-off wait; a drain has none,
            // because the trigger is the drain itself.
            let watch = watch_arm(&mut stats)?;
            let tail_padding = stats.tail_padding;
            stats.finished = false;
            let committed = position::committed_samples();
            feed.push_bytes(&ZEROS, &ZEROS)
                .map_err(|_| "the cover's first chunk did not fit")?;
            stats.cover_samples = stats.cover_samples.saturating_add(CHUNK as u32);
            Ok(HandOff {
                dropped,
                truncated: truncate,
                committed,
                tail_padding,
                watch,
            })
        })
    }

    /// One track visit: which track, how much of it reached the ring, and where its timeline starts.
    #[derive(Clone, Copy)]
    struct Visit {
        track: usize,
        /// Samples of this track's own audio pushed into the ring during the visit.
        pushed: u32,
        /// The session clock when the visit's first content could reach the DMA — the hand-off's
        /// instant plus the cover. §4.4's "0 at a track start" is this subtraction.
        base: u32,
        /// The session clock when the visit ended (the next hand-off, or the end of the run).
        end: u32,
    }

    impl Visit {
        const ZERO: Self = Self {
            track: 0,
            pushed: 0,
            base: 0,
            end: 0,
        };
    }

    /// The run's track visits, in play order — the per-track ledger's rows and the content proof's
    /// list of what to fold.
    struct Visits {
        list: [Visit; VISIT_LOG],
        len: usize,
        /// Visits past the print log: counted and printed as a census, **never a verdict** (R13: the
        /// log's depth is a print constraint). The proof enumerates its work list from `list`, so a
        /// visit past the log is a track nothing folded — the census says how many, and the log's
        /// `proof` lines still name every track it did prove.
        overflow: u32,
        /// The open visit's `base`, held here rather than read back out of `list`: a visit past
        /// [`VISIT_LOG`] has no row, and it still owns a span that the running totals must book.
        base: u32,
        /// Whether a visit is open — what makes `close` idempotent, as the ledger's callers assume.
        open: bool,
        /// Σ of every visit's content pushes, accumulated as the run goes.
        ///
        /// The figure `Stats::content_pushed` is checked against, so the two bookkeepings cannot part.
        /// It is a **running total and not a sum over [`Visits::list`]**: the list is a bounded print
        /// buffer, so summing it made the *print* depth the ledger's total and a session with more
        /// than `VISIT_LOG` visits reported a ledger disagreement beside the real overflow (R13's
        /// suspect (b)).
        pushed_total: u32,
        /// Σ of `ceil((end − base) / CHUNK)` over every visit, on the same rule and for the same
        /// reason: it is the per-visit half of the hand-off ledger, and it must not depend on how many
        /// rows the log could keep.
        hand_offs: usize,
        /// The last visit **opened** and the last one **closed**, kept as running state rather than
        /// read back from `list`: the rows are a bounded print buffer, so in a session past
        /// [`VISIT_LOG`] the last row is not the last visit — and the ledger's "the album's last
        /// track played to its end" and the painted position's track both read exactly that (R13:
        /// capacity must not reach the verdict, not even through a row).
        last_track: usize,
        last_pushed: u32,
    }

    impl Visits {
        const fn new() -> Self {
            Self {
                list: [Visit::ZERO; VISIT_LOG],
                len: 0,
                overflow: 0,
                base: 0,
                open: false,
                pushed_total: 0,
                hand_offs: 0,
                last_track: 0,
                last_pushed: 0,
            }
        }

        /// Open a visit for `track`: `base` is where its painted position starts from.
        fn begin(&mut self, track: usize, base: u32) {
            self.base = base;
            self.last_track = track;
            self.open = true;
            if self.len == VISIT_LOG {
                self.overflow = self.overflow.saturating_add(1);
                return;
            }
            self.list[self.len] = Visit {
                track,
                pushed: 0,
                base,
                end: base,
            };
            self.len += 1;
        }

        /// Close the open visit: how much of the track reached the ring, and where the clock stood.
        ///
        /// The running totals are booked here **whether or not the visit fitted in the log**, and the
        /// row is written only if it did. One divide per visit, at a hand-off or the run's end, and
        /// never on the audio path.
        fn close(&mut self, pushed: u32, end: u32) {
            if !self.open {
                return;
            }
            self.open = false;
            self.last_pushed = pushed;
            self.pushed_total = self.pushed_total.saturating_add(pushed);
            let span = end.saturating_sub(self.base) as usize;
            self.hand_offs += (span + CHUNK - 1) / CHUNK;
            if self.len == 0 {
                return;
            }
            let visit = &mut self.list[self.len - 1];
            visit.pushed = pushed;
            visit.end = end;
        }

        fn list(&self) -> &[Visit] {
            &self.list[..self.len]
        }

        /// Σ of every visit's content pushes, over **every** visit — see [`Visits::pushed_total`].
        fn pushed_total(&self) -> u32 {
            self.pushed_total
        }
    }

    /// One skip, in feeder periods — the probe's units, so these rows can be read against its table.
    #[derive(Clone, Copy)]
    struct SkipRecord {
        from_track: usize,
        to_track: usize,
        /// The mark: the hand-off's period.
        at: u32,
        /// The first all-silent period after the mark, and the first non-silent one after that.
        silent_at: u32,
        new_at: u32,
        /// The first chunk after the cover countdown — the new track's own first chunk.
        content_at: u32,
        /// `underflows` at the mark, so the delta is the skip's own claim.
        underflows_at: u32,
        underflows: u32,
        /// Samples `truncate()` stepped over at this hand-off.
        dropped: u32,
        /// Whether the hand-off performed a truncate. Skips always do: a press steps the queued span
        /// over, and an empty ring is `dropped == 0` with the truncate still performed, which is why
        /// this is the term gated rather than the count.
        truncated: bool,
        /// The period the main loop took the post on: what makes the frame loop's own cost
        /// measurable rather than inferable. It is the **take**, not the press: the press→detect and
        /// detect→take legs are the ISR seam's and are measured by `Input` (the verdict's `reaction`
        /// term), so this field's row starts where the main loop woke up. See
        /// [`SkipRecord::take_to_handoff`].
        take_at: u32,
        /// The wire-watch slot this record's hand-off armed: every stamp read below is **this** slot's,
        /// which is what keeps a second, later transition from retiring this row's reading.
        watch: u8,
        /// The watch has not resolved yet.
        open: bool,
    }

    impl SkipRecord {
        const ZERO: Self = Self {
            from_track: 0,
            to_track: 0,
            at: 0,
            silent_at: 0,
            new_at: 0,
            content_at: 0,
            underflows_at: 0,
            underflows: 0,
            dropped: 0,
            truncated: false,
            take_at: 0,
            watch: 0,
            open: false,
        };
    }

    impl SkipRecord {
        /// Periods from the mark to the first silent chunk on the wire. `1` is the watch's floor (the
        /// first post-mark period), so the *delivered* stale periods are [`SkipRecord::old`].
        fn silent_after_mark(&self) -> u32 {
            self.silent_at.wrapping_sub(self.at)
        }

        /// Stale-track periods heard after the hand-off: the raw reading minus the watch's floor, the
        /// same convention the probe's table uses (`README.md` → "The deep arm", the † note).
        ///
        /// In this architecture the gain has already reached silence by the mark, so a stale chunk
        /// that did reach the wire would read as silence and this term would not see it — the term
        /// that catches a missing truncate here is [`SkipRecord::to_new`] (41 periods for a drain at
        /// this prime instead of 5) and `dropped`, which is what the truncate actually stepped over.
        /// Said here rather than left for a reader to discover: this is the weakest of the three.
        fn old(&self) -> u32 {
            self.silent_after_mark().saturating_sub(1)
        }

        /// Periods the wire carried the cover's silence.
        fn silence(&self) -> u32 {
            self.new_at.wrapping_sub(self.silent_at)
        }

        /// Periods from the hand-off to the new track's first audible chunk — the probe's own
        /// question (`new_at - at`), and the listener's.
        ///
        /// It equals `SKIP_PRIME_CHUNKS + 1` for a track that starts audibly, which is every clip in
        /// this fixture and was every row of the probe's table. It reads **longer** for a track whose
        /// own head is digital silence, and this fixture has two of those: tracks 0 and 2 are both the
        /// packed master from offset 0, whose own head is all-zero for 4,480 samples (273 ms at
        /// 16,384 Hz) — the wire watch reads 8 periods of lead-in there and 0 on the two clips, which
        /// are cut at t=1.0 s and t=57.0 s and open audibly. A silent chunk of the track and a chunk
        /// of the cover are the same bytes on the wire, so `to_new` cannot separate them: it is a
        /// property of the track, not of the skip. The gate is therefore stated on
        /// [`SkipRecord::content_at`] and this figure is reported beside it, with
        /// [`SkipRecord::head_silence`] naming the difference as the track's own.
        fn to_new(&self) -> u32 {
            self.new_at.wrapping_sub(self.at)
        }

        /// Periods from the hand-off to the first chunk handed over after the cover countdown: the
        /// machinery's transition, which is `SKIP_PRIME_CHUNKS + 1` and nothing else.
        ///
        /// `saturating_sub`, not `wrapping_sub`: an unresolved latch reads `0` — which the row prints as
        /// `UNRESOLVED` and which fails the content-point term as a number — rather than `0 − at`
        /// wrapped to four billion in a log line (R13's second defect, from the reading side).
        fn content_at(&self) -> u32 {
            self.content_at.saturating_sub(self.at)
        }

        /// Periods of the new track's own silence that follow the cover — `to_new - content_at`.
        ///
        /// Zero for a track that opens audibly, and **8** for both full-master tracks in this fixture.
        /// Measured: the master's head is all-zero for the first 4,480 samples at 16,384 Hz, and the
        /// first non-zero sample is a **−1** at index 4,951 — inside the ninth chunk, where
        /// `(sample >> 8) as u8` turns it into `0xFF`, a full-scale-negative byte. So the wire stops
        /// calling the track silent exactly 8 periods after its own first chunk. That is the track's,
        /// so it is printed with its own name and is not gated: a gate on it would fail on every album
        /// whose first track fades in from nothing, which is a *musical* fact and not a defect in the
        /// hand-off.
        ///
        /// **Pinned on the host, not inferred from the log**: (`album_seam_host`'s
        /// `the_masters_head_is_digital_silence_in_the_fifos_own_bytes`) decodes that head through
        /// `FlacSource` → `pull_frame` → `convert_frame` and asserts the FIFO bytes are **exactly
        /// `0x00`**, with the first non-zero byte at index 4,951. So the wire watch's all-zero
        /// predicate is not misreporting a quiet passage as silence — the 8 is real music's digital
        /// silence and `to_new` needs no bound of its own.
        fn head_silence(&self) -> u32 {
            self.to_new().saturating_sub(self.content_at())
        }

        fn underflow_delta(&self) -> u32 {
            self.underflows.saturating_sub(self.underflows_at)
        }

        /// Periods from the main loop taking the post to the hand-off's critical section: the part
        /// of the listener's wait that this app owns.
        ///
        /// Measured, not inferred, and **not** the press's whole latency: it starts at the take, so
        /// the press→detect (≤ 1 video frame) and detect→take (one main-loop pass — a producer frame
        /// is 3.7–3.9 video frames of uninterruptible decode) legs are outside it and are the
        /// `reaction` term's. What it does span is the one fade period §4.4 step 1 costs plus
        /// however long the frame loop takes to come back around to see the gain has reached silence,
        /// so a regression in that loop (a longer decode pass, a loop that stops serving latches)
        /// moves this number and nothing else in the ledger. The rest of the wait to audio is
        /// [`SkipRecord::content_at`] — the cover, 5 periods = 171 ms — and
        /// [`SkipRecord::head_silence`], which is the new track's own.
        ///
        /// The physical floor, stated once: the transition cannot straddle a decode frame (the take
        /// happens after the producer's inner loop, so its floor is one producer frame) and cannot
        /// straddle a period (`apply` runs at a boundary, and one period is 2.04 video frames). The
        /// three legs read together are therefore ~1 + 3.9 + 2.04 ≈ 7 video frames ≈ 115 ms to the
        /// hand-off, before the cover.
        ///
        /// The bound it is gated against is [`take_to_handoff_bound`], derived from this run's own
        /// worst pass rather than from a fixed number of periods (R13); its name predates the
        /// three-legged split and its value bounds this leg only.
        fn take_to_handoff(&self) -> u32 {
            self.at.wrapping_sub(self.take_at)
        }

        /// The truncate's real witness: the hand-off **performed** a truncate, and what it stepped
        /// over is no more than the ring can hold.
        ///
        /// The old form required `dropped >= 1`, which is a *scenario* rather than a property: a
        /// press taken on the pass where a visit's audio has already drained finds an empty ring,
        /// and `truncate()` correctly returns 0 (`crates/gba-playback/src/playback.rs`, the ledge a
        /// human pressing Right at a track boundary hits). The fuzz found 12 such cases in 2,048, and
        /// that gate was a live false-FAIL source — a red louder than its witness (R13). So the term
        /// is the property: the transition *called* the truncate (recorded at the hand-off), and it
        /// cannot have stepped over more than the ring holds. `dropped == 0` is legal and the row
        /// prints it as `(ring empty at mark)` so it reads as understood rather than as a missing
        /// truncate. A track end keeps requiring `dropped == 0` ([`AdvanceRecord::ok`]): that one IS
        /// a property, because a drained ring has nothing to drop.
        fn dropped_is_a_truncate(&self) -> bool {
            self.truncated && self.dropped <= RING_SAMPLES as u32
        }

        /// The machinery's claim about one skip, and the frame loop's — nothing about the *track*.
        ///
        /// `content_at` is the gated transition: the cover's own depth plus the hand-off period,
        /// so `SKIP_PRIME_CHUNKS + 1`. `to_new` is **not** gated against it, because a track whose
        /// own head is digital silence cannot be told from the cover on the wire (see
        /// [`SkipRecord::head_silence`]); `to_new >= content_at` is the only order claim the bytes
        /// can make. `old` and `underflow_delta` are what a hand-off that got its critical section
        /// wrong would book, but `old` is the weaker term (see
        /// [`SkipRecord::dropped_is_a_truncate`]) — `dropped` is the truncate's own witness — and
        /// `take_to_handoff` is the frame loop's own latency, bounded by
        /// [`take_to_handoff_bound`](crate::transport::take_to_handoff_bound) from this run's pass.
        /// [`SkipRecord::dropped_is_a_truncate`] is the property here, and `hand_off_bound` is this
        /// run's own `take_to_handoff_bound` — the pass it measured, plus the deferral.
        fn ok(&self, hand_off_bound: u32) -> bool {
            !self.open
                && self.new_at != 0
                && self.content_at() == SKIP_PRIME_CHUNKS + 1
                && self.to_new() >= self.content_at()
                && self.old() == 0
                && self.underflow_delta() == 0
                && self.dropped_is_a_truncate()
                && self.take_to_handoff() <= hand_off_bound
        }
    }

    /// The run's skips: the verdict's terms, and the rows the log prints.
    struct Skips {
        records: [SkipRecord; SKIP_LOG],
        recorded: usize,
        /// Direction commands delivered but refused — a skip while paused or mid-transition. Counted
        /// because a silently dropped press is the thing §10.5's honesty discipline forbids.
        ignored: u32,
        /// Skips past the print log. Counted and printed as a census, **not gated** (R13: the log's
        /// depth is a print constraint, not a claim about the run).
        overflow: u32,
    }

    impl Skips {
        const fn new() -> Self {
            Self {
                records: [SkipRecord::ZERO; SKIP_LOG],
                recorded: 0,
                ignored: 0,
                overflow: 0,
            }
        }

        /// Record a skip's hand-off. The watch fields stay zero until it resolves.
        fn begin(
            &mut self,
            from: usize,
            to: usize,
            take_at: u32,
            hand_off: &HandOff,
            watch: &Watch,
        ) {
            if self.recorded == SKIP_LOG {
                // The hand-off armed its own slot, and no row will read it: free it. `overflow` is
                // already this run's gated failure, and a slot nobody reads would keep the feeder
                // scanning for a record that does not exist.
                watch_disarm(hand_off.watch);
                self.overflow = self.overflow.saturating_add(1);
                return;
            }
            self.records[self.recorded] = SkipRecord {
                from_track: from,
                to_track: to,
                at: watch.at,
                silent_at: 0,
                new_at: 0,
                content_at: 0,
                underflows_at: watch.underflows_at,
                underflows: watch.underflows,
                dropped: hand_off.dropped,
                truncated: hand_off.truncated,
                take_at,
                watch: hand_off.watch,
                open: true,
            };
            self.recorded += 1;
        }

        /// Whether any skip is still waiting for its own new track to reach the wire.
        fn any_open(&self) -> bool {
            self.records[..self.recorded]
                .iter()
                .any(|record| record.open)
        }

        /// Take **every** open record's own watch reading, and close the ones whose latch has resolved.
        ///
        /// Every open record is read, not just the newest: a second hand-off can be behind the first
        /// one (`head_silence` periods of a track that opens on digital silence), and each record's
        /// readings come from the slot its own hand-off armed. That is the whole fix for R13's second
        /// defect — one global watch, re-armed per hand-off, left the earlier record `open` with
        /// `content_at = 0`.
        fn resolve(&mut self) {
            for index in 0..self.recorded {
                if !self.records[index].open {
                    continue;
                }
                let slot = self.records[index].watch;
                let watch = watch_state(slot);
                let record = &mut self.records[index];
                record.underflows = watch.underflows;
                if watch.new_at == 0 {
                    continue;
                }
                record.silent_at = watch.silent_at;
                record.new_at = watch.new_at;
                record.content_at = watch.content_at;
                record.open = false;
                watch_disarm(slot);
            }
        }

        /// Every skip's cover was exactly `SKIP_PRIME_CHUNKS` chunks, the new track's own chunk
        /// followed it immediately, no stale audio was heard after the hand-off, no underflow was
        /// booked, the hand-off performed its truncate, and every press reached its hand-off inside
        /// the bound derived from this run's own pass (`hand_off_bound`, in periods).
        ///
        /// The terms are [`SkipRecord::ok`]'s, so this summary and the rows below cannot disagree
        /// about which skip failed or why. **Capacity is not a term** (R13): a session with more skips
        /// than [`SKIP_LOG`] holds prints the first `SKIP_LOG` rows and says how many occurred; the
        /// rows it kept are each their own witness, and the print depth is not a claim about the run.
        fn ok(&self, hand_off_bound: u32) -> bool {
            let mut clean = !self.any_open();
            for record in &self.records[..self.recorded] {
                clean &= record.ok(hand_off_bound);
            }
            clean
        }

        /// The worst observed `take→hand-off` and `content_at`, in periods: the two legs of the
        /// listener's wait the skip rows own. The end-of-run chain line adds them to the ISR seam's
        /// three legs, so press→audible is printed as one number instead of inferred.
        #[cfg(feature = "input-replay")]
        fn worst_legs(&self) -> (u32, u32) {
            let mut hand_off = 0u32;
            let mut audible = 0u32;
            for record in &self.records[..self.recorded] {
                hand_off = hand_off.max(record.take_to_handoff());
                audible = audible.max(record.content_at());
            }
            (hand_off, audible)
        }

        /// The end-of-run lines: one summary, then one row per skip in the probe's units.
        ///
        /// Every gated term is printed next to the number it is gated against, and the track's own
        /// lead-in is printed last as `head_silence`: a row that showed `to_new=13` beside an
        /// unlabelled "expected 5" is what a reader (rightly) took for a failing assertion
        /// (ALBUM-PLAYER.md §4.5's ledger rule). The row's `old=(weak: zero-gain hides stale)` is the
        /// short form of the summary's note: `old` cannot witness a stale chunk served at zero gain.
        /// `dropped` is the truncate's own witness and `dropped=0 (ring empty at mark)` is a legal
        /// reading of it — a press on the pass where the visit's audio had already drained (R13).
        ///
        /// `hand_off_bound` is this run's own: `take_to_handoff_bound` of the pass it measured, so a
        /// slower machine raises the bound instead of failing it.
        fn report(&self, hand_off_bound: u32) {
            agb::println!(
                "[album-rom] skip: skips={} ignored={} limit={} expected_content_at={} take\u{2192}hand-off<={} periods (= this run's worst pass, +1; old=0 is weak: zero-gain hides stale; dropped= is the truncate witness, 0..=RING) [{}]",
                self.recorded,
                self.ignored,
                SKIP_LOG,
                SKIP_PRIME_CHUNKS + 1,
                hand_off_bound,
                if self.ok(hand_off_bound) {
                    "PASS"
                } else {
                    "FAIL"
                }
            );
            for record in &self.records[..self.recorded] {
                agb::println!(
                    "[album-rom] skip: \u{2192}track {} (from {}) content_at={} periods (expected {}){} old={} (weak: zero-gain hides stale) underflow_delta={} take\u{2192}hand-off={} periods (bound {}) head_silence={} periods to_new={} periods silence={} dropped={}{} [{}]",
                    record.to_track,
                    record.from_track,
                    record.content_at(),
                    SKIP_PRIME_CHUNKS + 1,
                    if record.content_at == 0 {
                        " UNRESOLVED (its own latch never reached the wire)"
                    } else {
                        ""
                    },
                    record.old(),
                    record.underflow_delta(),
                    record.take_to_handoff(),
                    hand_off_bound,
                    record.head_silence(),
                    record.to_new(),
                    record.silence(),
                    record.dropped,
                    if record.dropped == 0 {
                        " (ring empty at mark)"
                    } else {
                        ""
                    },
                    if record.ok(hand_off_bound) {
                        "PASS"
                    } else {
                        "FAIL"
                    }
                );
            }
            if !self.ok(hand_off_bound) {
                agb::println!(
                    "[album-rom] FAIL a skip did not land: every skip's cover must be {} chunks followed at once by the new track's own chunk, with no stale audio after the hand-off, no underflow booked, the hand-off must have performed its truncate (dropping no more than the ring holds), and every press inside the {} -period hand-off bound this run's own pass derives (old=0 alone cannot see a stale chunk served at zero gain — dropped= is the truncate's witness)",
                    SKIP_PRIME_CHUNKS,
                    hand_off_bound
                );
            }
            // The census, not a verdict (R13: capacity is a print constraint). A session with more
            // skips than the log holds prints the first `SKIP_LOG` rows and says how many occurred;
            // every row it kept is PASS on its own terms, which is all the depth ever promised.
            agb::println!(
                "[album-rom] skips: occurred={} printed={} (SKIP_LOG={} bounds the print log only)",
                self.recorded + self.overflow as usize,
                self.recorded,
                SKIP_LOG
            );
        }
    }

    /// How many track-end advances the run keeps for its end-of-run log: [`VISIT_LOG`]'s visits can
    /// hold at most one fewer, and a fixture with more advances than this is not a gate.
    const ADVANCE_LOG: usize = 16;

    /// One track-end auto-advance, in feeder periods and off the same wire watch as a skip's row, so
    /// the two can be read side by side.
    ///
    /// Two things a skip's row has are missing here, and both are properties: there is no press, so
    /// no `take_to_handoff` term (the trigger is the drain); and there is no truncate, so `dropped`
    /// is zero by construction rather than measured. What the row adds is the **gap**: a drained
    /// ring means the silence a listener hears at the boundary is countable from three terms — the
    /// outgoing visit's tail padding, the periods the feeder was starved between the drain and the
    /// hand-off, and the cover the hand-off pushes. Q4 rules that the lossless path *has* inter-track
    /// gaps and says so; this is the number it says it with. It is **derived**, not measured: 4 of
    /// its periods are the `SKIP_PRIME_CHUNKS` design constant, and only `tail_padding` and `starved`
    /// are counted.
    #[derive(Clone, Copy)]
    struct AdvanceRecord {
        from_track: usize,
        to_track: usize,
        /// The mark: the hand-off's period.
        at: u32,
        silent_at: u32,
        new_at: u32,
        content_at: u32,
        underflows_at: u32,
        underflows: u32,
        /// Starved periods from the drain to the hand-off.
        starved: u32,
        /// Samples of zero padding in the outgoing visit's last chunk.
        tail_padding: u32,
        /// Samples `truncate()` stepped over: **zero by construction** here — a track end reaches
        /// its hand-off only after the ring has drained, so there was nothing stale to drop. Printed
        /// and gated so the track-end row's claim is the same shape as a press's, not an unstated
        /// omission.
        dropped: u32,
        /// The wire-watch slot this advance's hand-off armed, on the skip row's rule: the record owns its
        /// own latch.
        watch: u8,
        open: bool,
    }

    impl AdvanceRecord {
        const ZERO: Self = Self {
            from_track: 0,
            to_track: 0,
            at: 0,
            silent_at: 0,
            new_at: 0,
            content_at: 0,
            underflows_at: 0,
            underflows: 0,
            starved: 0,
            tail_padding: 0,
            dropped: 0,
            watch: 0,
            open: false,
        };
    }

    impl AdvanceRecord {
        /// Stale-track periods heard after the hand-off, on the skip row's convention: the raw
        /// reading minus the watch's floor. A drained visit left nothing queued, so this can only be
        /// zero — a non-zero reading would be a hand-off that replayed the old track.
        fn old(&self) -> u32 {
            self.silent_at.wrapping_sub(self.at).saturating_sub(1)
        }

        fn underflow_delta(&self) -> u32 {
            self.underflows.saturating_sub(self.underflows_at)
        }

        /// Periods from the hand-off to the first chunk handed over after the cover countdown: the
        /// machinery's transition, `SKIP_PRIME_CHUNKS + 1` and nothing else. `saturating_sub` for the
        /// skip row's reason: an unresolved latch reads `0`, which the row prints as `UNRESOLVED`.
        fn content_at(&self) -> u32 {
            self.content_at.saturating_sub(self.at)
        }

        /// Samples of silence between the outgoing visit's last real sample and the incoming
        /// track's first chunk: tail padding + starved periods + the cover.
        ///
        /// The cover is [`SKIP_PRIME_CHUNKS`] periods here, not + 1: the mark's own period is
        /// already counted in `starved` (the hand-off happens inside it, after the feeder served a
        /// starved chunk), which is why a skip's `content_at` reads 5 while four cover chunks are
        /// pushed. The new track's own head, if it opens on digital silence, is not in this figure:
        /// it belongs to the track, exactly as a skip's `head_silence` does.
        fn gap_samples(&self) -> u32 {
            self.tail_padding.saturating_add(
                self.starved
                    .saturating_add(SKIP_PRIME_CHUNKS)
                    .saturating_mul(CHUNK as u32),
            )
        }

        /// The boundary's claim: the new track's first chunk at the machinery's
        /// `SKIP_PRIME_CHUNKS + 1` periods, no stale audio after the mark, no underflow booked, and
        /// no truncate — the ring had already drained, so `dropped` must be zero. Note that `old`
        /// alone is the weaker witness (a stale chunk served at zero gain would read as silence);
        /// the advance's stronger witness is that every sample was handed over before the mark.
        /// The gap is derived and printed but **not gated** — §4.4 and Q4 accept an inter-track gap
        /// in v1; closing it is the cross-track ring bridge (the shared-feeder follow-up).
        fn ok(&self) -> bool {
            !self.open
                && self.new_at != 0
                && self.content_at() == SKIP_PRIME_CHUNKS + 1
                && self.old() == 0
                && self.underflow_delta() == 0
                && self.dropped == 0
        }
    }

    /// The run's advances: the verdict's term, and the rows the log prints.
    struct Advances {
        records: [AdvanceRecord; ADVANCE_LOG],
        recorded: usize,
        /// Advances past the print log. Counted and printed as a census, **not gated** — the same
        /// R13 ruling as [`Visits::overflow`] and [`Skips::overflow`].
        overflow: u32,
    }

    impl Advances {
        const fn new() -> Self {
            Self {
                records: [AdvanceRecord::ZERO; ADVANCE_LOG],
                recorded: 0,
                overflow: 0,
            }
        }

        /// Record an advance's hand-off. The watch fields stay zero until it resolves.
        fn begin(&mut self, from: usize, to: usize, hand_off: &HandOff, watch: &Watch) {
            if self.recorded == ADVANCE_LOG {
                watch_disarm(hand_off.watch);
                self.overflow = self.overflow.saturating_add(1);
                return;
            }
            self.records[self.recorded] = AdvanceRecord {
                from_track: from,
                to_track: to,
                at: watch.at,
                silent_at: 0,
                new_at: 0,
                content_at: 0,
                underflows_at: watch.underflows_at,
                underflows: watch.underflows,
                starved: watch.starved.saturating_sub(watch.starved_at),
                tail_padding: hand_off.tail_padding,
                dropped: hand_off.dropped,
                watch: hand_off.watch,
                open: true,
            };
            self.recorded += 1;
        }

        /// Whether any advance is still waiting for its own new track to reach the wire.
        fn any_open(&self) -> bool {
            self.records[..self.recorded]
                .iter()
                .any(|record| record.open)
        }

        /// Take every open record's own watch reading, and close the ones whose latch has resolved —
        /// [`Skips::resolve`]'s rule, for the same reason.
        fn resolve(&mut self) {
            for index in 0..self.recorded {
                if !self.records[index].open {
                    continue;
                }
                let slot = self.records[index].watch;
                let watch = watch_state(slot);
                let record = &mut self.records[index];
                record.underflows = watch.underflows;
                if watch.new_at == 0 {
                    continue;
                }
                record.silent_at = watch.silent_at;
                record.new_at = watch.new_at;
                record.content_at = watch.content_at;
                record.open = false;
                watch_disarm(slot);
            }
        }

        /// Every advance landed at the machinery's `SKIP_PRIME_CHUNKS + 1` periods with no stale
        /// audio and no underflow, per [`AdvanceRecord::ok`].
        fn ok(&self) -> bool {
            let mut clean = !self.any_open();
            for record in &self.records[..self.recorded] {
                clean &= record.ok();
            }
            clean
        }

        /// The end-of-run lines: one summary, then one row per advance with its gap in periods, in
        /// samples and in milliseconds. One period is `CHUNK / RATE_HZ` = 34.18 ms at 16,384 Hz;
        /// that conversion is stated here rather than left to the reader because it is the figure
        /// Q4's ruling is quoted with.
        fn report(&self) {
            agb::println!(
                "[album-rom] advance: advances={} limit={} expected_content_at={} periods [{}]",
                self.recorded,
                ADVANCE_LOG,
                SKIP_PRIME_CHUNKS + 1,
                if self.ok() { "PASS" } else { "FAIL" }
            );
            for record in &self.records[..self.recorded] {
                let gap = record.gap_samples();
                // Two divides, once per advance and after the teardown — never on the audio path.
                let tenths = (gap * 10 + CHUNK as u32 / 2) / CHUNK as u32;
                let ms = u64::from(gap) * 1_000 / u64::from(geometry::RATE_HZ);
                agb::println!(
                    "[album-rom] advance: \u{2192}track {} (from {}) content_at={} periods{} old={} (weak: zero-gain hides stale) underflow_delta={} starved={} dropped={} (a drained ring has nothing to drop) gap={}.{} periods ({} samples = {} ms at {} Hz) [{}]",
                    record.to_track,
                    record.from_track,
                    record.content_at(),
                    if record.content_at == 0 {
                        " UNRESOLVED (its own latch never reached the wire)"
                    } else {
                        ""
                    },
                    record.old(),
                    record.underflow_delta(),
                    record.starved,
                    record.dropped,
                    tenths / 10,
                    tenths % 10,
                    gap,
                    ms,
                    geometry::RATE_HZ,
                    if record.ok() { "PASS" } else { "FAIL" }
                );
            }
            if !self.ok() {
                agb::println!(
                    "[album-rom] FAIL a track-end advance did not land: every advance must reach the new track's first chunk {} periods after the hand-off, with no stale audio after the mark, no underflow booked, and dropped=0 (the ring had drained; a track end never truncates)",
                    SKIP_PRIME_CHUNKS + 1
                );
            }
            // The census, not a verdict (R13) — an interactive session can cross more boundaries
            // than the log holds, and the depth was never a claim about the boundaries.
            agb::println!(
                "[album-rom] advances: occurred={} printed={} (ADVANCE_LOG={} bounds the print log only)",
                self.recorded + self.overflow as usize,
                self.recorded,
                ADVANCE_LOG
            );
        }
    }

    /// §4.4's pause, applied by the main loop at a period boundary: the timer chain, then both sound
    /// DMAs, and nothing else — the ring and the decoder are left exactly as they are.
    ///
    /// The order is the shipped teardown's (`product_play_main.rs:1844-1846`): timer1 first, so no
    /// period is entered after its counter is frozen, then timer0/timer2, then `teardown_audio`.
    ///
    /// **The underflow counter cannot tick while frozen, and that is a property rather than a flag.**
    /// It is incremented only in the feeder's `Chunk::Starved` arm, and a stopped timer1 means the
    /// feeder is not entered at all — so a frozen chain cannot look like a starved one, and there is
    /// no "paused" test in the hot path that could fall out of step with the hardware. A starved
    /// period pending at the freeze was booked before it, and nothing is rewritten after.
    ///
    /// The period audit's epoch ends here: `arm_audio_chain` reloads timer2 from zero, so the periods
    /// served so far are banked and `last_period` restarts at zero. Without that, the first entry
    /// after a resume would read a ~65,000-period gap and book it as coalesced overflows.
    ///
    /// The whole transition is one critical section, and so is the resume below. That is not about
    /// the ring: it is so no **vblank** bracket can straddle the counter reset. The handler brackets
    /// itself on `TM1_DATA`/`TM2_DATA`, so one that entered before the stop and left after the re-arm
    /// would read a 65,000-period jump and record a handler that sat for a whole minute — a FAIL with
    /// no fault behind it. A few hundred masked cycles twice per pause cost nothing the audio can
    /// notice, and the feeder is not running yet when this returns.
    fn freeze_chain(timers: &mut agb::timer::AllTimers<'_>) {
        critical_section::with(|cs| {
            timers.timer1.set_interrupt(false).set_enabled(false);
            timers.timer0.set_enabled(false);
            timers.timer2.set_enabled(false);
            teardown_audio();
            let mut stats = STATS.borrow_ref_mut(cs);
            stats.periods_before = stats
                .periods_before
                .saturating_add(u32::from(stats.last_period));
            stats.last_period = 0;
        });
    }

    /// The transport's state, read in one critical section.
    fn transport_state() -> State {
        critical_section::with(|cs| TRANSPORT.borrow_ref(cs).state())
    }

    /// Whether this visit's audio has all reached the DMA: the producer pushed its last sample
    /// (`finished`, set in that push's own critical section) and the feeder has handed every queued
    /// sample over, the classified tail included (`consumed == pushed`).
    ///
    /// This is the trigger for a track's end. It is deliberately *not* "the producer
    /// finished": at that instant up to 1.23 s of the track is still queued, and a hand-off there
    /// would drop the track's own ending.
    fn visit_drained() -> bool {
        critical_section::with(|cs| {
            let stats = STATS.borrow_ref(cs);
            let feed = FEED.borrow_ref(cs);
            stats.finished && feed.consumed() >= feed.pushed()
        })
    }

    /// Latch the starved periods at the instant a visit's drain is observed and its advance posted.
    ///
    /// The feeder is running (the chain is stopped only at teardown), and from the drain until the
    /// hand-off's cover lands its ring is empty, so every period there is `Starved` — with `finished`
    /// set, so none is an underflow. Those periods are the machinery's share of the boundary's
    /// silence; `transition_hand_off` reads the delta against this baseline.
    fn note_advance_start() {
        critical_section::with(|cs| {
            let mut stats = STATS.borrow_ref_mut(cs);
            stats.advance_starved_at = stats.starved_periods;
        });
    }

    /// The feeder's entry count — the fade's own budget, read at the two ends of a transition.
    fn handler_entries() -> u32 {
        critical_section::with(|cs| STATS.borrow_ref(cs).handler_entries)
    }

    /// The hand-off gain as it stands, for the pause log (it must read 0 at a freeze).
    fn handoff_gain() -> i32 {
        critical_section::with(|cs| TRANSPORT.borrow_ref(cs).gain().gain())
    }

    /// How many pause/resume pairs this ROM keeps for its end-of-run log.
    ///
    /// Bounded for the same reason [`EDGE_LOG`] is: the record is filled from the audio path, where
    /// an `agb::println!` (a semihosting trap) is forbidden, and printed after the teardown.
    const PAUSE_LOG: usize = 4;

    /// How many `PAUSED-SEEK` presses the pause ledger keeps for its end-of-run log (F14's rows). A press
    /// past it is still counted in [`Pauses::seeks`]; only its row is lost.
    const SEEK_LOG: usize = 12;

    /// One `PAUSED-SEEK` press (ALBUM-UI.md §4.5, U14/U16): what the target rule read, and what it chose.
    /// The transport stays `Paused`; the screen moves to `to` at `0:00`, and the resume applies it.
    #[derive(Clone, Copy)]
    struct SeekPress {
        frame: u32,
        /// The displayed track and visit the rule read: the playing track and its position on the first
        /// press of a pause, the previous press's target at `0:00` after it.
        from: usize,
        visit: u32,
        to: usize,
    }

    impl SeekPress {
        const ZERO: Self = Self {
            frame: 0,
            from: 0,
            visit: 0,
            to: 0,
        };
    }

    /// One pause/resume pair as the main loop observed it.
    ///
    /// `resumed_committed − frozen_committed` is the whole claim — **0**, because the ring is never
    /// touched — and `frozen_gain` is its other half (the fade reached silence before the chain
    /// stopped). The frame span is the response, in the unit the contract's bounds are stated in.
    struct PauseRecord {
        action_frame: u32,
        frozen_frame: u32,
        frozen_gain: i32,
        frozen_committed: u32,
        /// Feeder periods between the toggle and the freeze: the fade's own cost, in periods.
        fade_periods: u32,
        /// The pass that served the resume press — the take, whichever route the transport answered by.
        resumed_frame: u32,
        resumed_committed: u32,
        /// The pass that actually re-armed the chain. Equal to `resumed_frame` on the
        /// direct route (the prime *is* the take's step), later when the ring had to be refilled, and
        /// `0` while a refill is still open — which fails the pair, because a burst that never ends is
        /// not a resume.
        armed_frame: u32,
        /// Whether the resume took the refill route (the ring could not give the prime's chunk).
        refilled: bool,
        /// The session clock at the press that asked for a starved resume. Its equality with
        /// `resumed_committed` is the no-seek invariant seen from the other side: the refill's frames
        /// of decode moved nothing, because a frozen chain consumes nothing.
        head_at_press: u32,
        /// **`PAUSED-SEEK`.** The track presses made while this pair was frozen, and the target the
        /// resume applied (`None`: the pair resumed the track it paused). A retarget empties the ring,
        /// so it always resumes by the refill route, and the session clock still does not move across
        /// the pair: the old visit ends and the new one starts on the sample the freeze stopped on.
        seek_presses: u32,
        seek_from: usize,
        seek_to: Option<usize>,
        /// Samples of the paused track the retarget's truncate stepped over (also in `dropped=` on the
        /// `feed:` row, beside every skip's).
        seek_dropped: u32,
    }

    /// The pause ledger: totals for the verdict, and the first [`PAUSE_LOG`] pairs in full.
    struct Pauses {
        /// Completed pairs (frozen and resumed).
        pairs: u32,
        /// Pause/resume toggles taken, and the ones ignored because a transition was in flight.
        toggles: u32,
        ignored: u32,
        /// How many of this run's resumes found a ring too short to prime from and took the
        /// refill route. Printed on the summary line even when it is `0`: a branch the fixture never
        /// reaches has to read as an intentional zero rather than as an absent line, or a run that did
        /// meet it looks identical to one that did not (§11 item 2).
        refills: u32,
        /// The pair currently open: the toggle's frame and the feeder's entry count.
        opening_frame: u32,
        opening_periods: u32,
        /// A starved resume's take: the pass that served it, and the ring head it was served on.
        resume_press_frame: u32,
        resume_press_head: u32,
        records: [PauseRecord; PAUSE_LOG],
        recorded: usize,
        /// **`PAUSED-SEEK`.** Track presses taken while `Paused`, and resumes that applied one.
        seeks: u32,
        applied: u32,
        seek_log: [SeekPress; SEEK_LOG],
        seek_logged: usize,
    }

    impl PauseRecord {
        const ZERO: Self = Self {
            action_frame: 0,
            frozen_frame: 0,
            frozen_gain: 0,
            frozen_committed: 0,
            fade_periods: 0,
            resumed_frame: 0,
            resumed_committed: 0,
            armed_frame: 0,
            refilled: false,
            head_at_press: 0,
            seek_presses: 0,
            seek_from: 0,
            seek_to: None,
            seek_dropped: 0,
        };
    }

    impl Pauses {
        const fn new() -> Self {
            Self {
                pairs: 0,
                toggles: 0,
                ignored: 0,
                refills: 0,
                opening_frame: 0,
                opening_periods: 0,
                resume_press_frame: 0,
                resume_press_head: 0,
                records: [PauseRecord::ZERO; PAUSE_LOG],
                recorded: 0,
                seeks: 0,
                applied: 0,
                seek_log: [SeekPress::ZERO; SEEK_LOG],
                seek_logged: 0,
            }
        }

        /// The pair still frozen, if the log kept it: the record a `PAUSED-SEEK` press or its resume
        /// writes to.
        fn open_record(&mut self) -> Option<&mut PauseRecord> {
            let recorded = self.recorded;
            self.records[..recorded]
                .last_mut()
                .filter(|record| record.resumed_frame == 0)
        }

        /// A track press while `Paused` (`PAUSED-SEEK`): the screen moved to `to` at `0:00` and the
        /// transport did not move. Counted on the open pair and logged for F14's rows.
        fn seek_press(&mut self, frame: u32, from: usize, visit: u32, to: usize) {
            self.seeks = self.seeks.saturating_add(1);
            if let Some(record) = self.open_record() {
                record.seek_presses = record.seek_presses.saturating_add(1);
            }
            if self.seek_logged < SEEK_LOG {
                self.seek_log[self.seek_logged] = SeekPress {
                    frame,
                    from,
                    visit,
                    to,
                };
                self.seek_logged += 1;
            }
        }

        /// The resume applied the pair's target: the ring was emptied and `to` opened, before the
        /// refill route that arms it.
        fn seek_applied(&mut self, from: usize, to: usize, dropped: u32) {
            self.applied = self.applied.saturating_add(1);
            if let Some(record) = self.open_record() {
                record.seek_from = from;
                record.seek_to = Some(to);
                record.seek_dropped = dropped;
            }
        }

        /// A pause was requested: the fade-out is issued and the chain is still running.
        fn begin(&mut self, frame: u32, periods: u32) {
            self.toggles += 1;
            self.opening_frame = frame;
            self.opening_periods = periods;
        }

        /// The chain stopped. The gain must be zero here or the pause ends on a step.
        fn frozen(&mut self, frame: u32, committed: u32, gain: i32, periods: u32) {
            let record = PauseRecord {
                action_frame: self.opening_frame,
                frozen_frame: frame,
                frozen_gain: gain,
                frozen_committed: committed,
                fade_periods: periods.saturating_sub(self.opening_periods),
                resumed_frame: 0,
                resumed_committed: 0,
                armed_frame: 0,
                refilled: false,
                head_at_press: 0,
                seek_presses: 0,
                seek_from: 0,
                seek_to: None,
                seek_dropped: 0,
            };
            if self.recorded < PAUSE_LOG {
                self.records[self.recorded] = record;
                self.recorded += 1;
            }
        }

        /// A resume was taken on a ring too short to give the prime's chunk (Q18's ruling). The
        /// pair's take frame and the ring head at that instant are recorded **now** — this is the pass
        /// that served the press, and the row's `resume@frame=` has to keep naming the take rather than
        /// the arm — and the chain stays frozen until the ring holds the prefill's depth again.
        ///
        /// `seek` is a `PAUSED-SEEK` resume, which takes the same route because the retarget emptied the
        /// ring: it is not a *starved* ring, so it is not counted in `refills`, and its record says
        /// `retarget=` instead.
        fn starved_resume(&mut self, frame: u32, head: u32, seek: bool) {
            if !seek {
                self.refills += 1;
            }
            self.resume_press_frame = frame;
            self.resume_press_head = head;
        }

        /// The chain was primed and re-armed: close the open pair and read off what it cost.
        ///
        /// `press_frame` is the take, `armed_frame` the pass that re-armed, and the two are the same
        /// pass unless `refilled` — which is why the leg between them is the ledger's only new number
        /// and every existing term keeps its meaning. The toggle is counted here, as it was before
        /// so `pairs * 2 + ignored == toggles` balances on either route; a starved resume that
        /// never re-arms is short a pair *and* a toggle, so that check cannot see it and
        /// `record_ok`'s `resumed_frame` term does.
        fn resumed(&mut self, press_frame: u32, armed_frame: u32, committed: u32, refilled: bool) {
            self.toggles += 1;
            if self.recorded > 0 {
                let record = &mut self.records[self.recorded - 1];
                if record.resumed_frame == 0 {
                    record.resumed_frame = press_frame;
                    record.armed_frame = armed_frame;
                    record.resumed_committed = committed;
                    record.refilled = refilled;
                    record.head_at_press = self.resume_press_head;
                }
            }
            self.pairs += 1;
            self.resume_press_frame = 0;
            self.resume_press_head = 0;
        }

        /// A toggle arrived while a transition was already running: no cancel, so it is counted.
        fn ignored(&mut self) {
            self.toggles += 1;
            self.ignored += 1;
        }

        /// Video frames between the pass that served the resume press and the pass that re-armed the
        /// chain: **0** on the direct route by construction, `PREFILL_FRAMES` passes' worth when the
        /// ring had to be refilled. The refill leg, and the first of §4.4's legs whose unit is frames —
        /// there are no periods to count while the chain is frozen.
        fn resume_leg(record: &PauseRecord) -> u32 {
            record.armed_frame.saturating_sub(record.resumed_frame)
        }

        /// Samples lost across a pair: zero by contract.
        fn dropped(record: &PauseRecord) -> u32 {
            record
                .resumed_committed
                .saturating_sub(record.frozen_committed)
        }

        /// The one-line check the rows print and [`Pauses::ok`] reuses, so a verdict term can never be
        /// true over a row that printed `FAIL` (R0). `freeze_bound` is this run's own, from
        /// [`pause_to_freeze_bound`]: the ledger's exactness, the fade having reached silence, and that
        /// leg lying inside the bound this run's measurements support.
        ///
        /// `resume_bound` is the refill route's counterpart, from [`resume_to_audio_bound`]; `None` means this arm
        /// has no measured pass to price a refill with, and the row prints `bound=not measured` — the
        /// same honesty `reaction`'s `SKIPPED` reaches on the shipped arm. The three terms it adds are
        /// structural and checked on every arm: the re-arm never precedes the take; a refill's ring head
        /// is the **same sample** at the press and at the arm (§4.4's no-seek invariant read from the
        /// other side — the burst's frames of decode delivered nothing, because a frozen chain consumes
        /// nothing); and the wait is inside the bound where there is one.
        fn record_ok(record: &PauseRecord, freeze_bound: u32, resume_bound: Option<u32>) -> bool {
            record.frozen_gain == 0
                && Self::dropped(record) == 0
                && record.fade_periods <= freeze_bound
                && record.armed_frame >= record.resumed_frame
                && (!record.refilled || record.head_at_press == record.resumed_committed)
                && resume_bound.is_none_or(|bound| Self::resume_leg(record) <= bound)
                // `PAUSED-SEEK`: a pair either took no track press and resumed its own track, or took
                // at least one and resumed onto its target — and a target always resumes by the refill
                // route, because applying it empties the ring.
                && (record.seek_presses == 0) == record.seek_to.is_none()
                && (record.seek_to.is_none() || record.refilled)
        }

        /// Every pair kept the position exactly, every fade reached silence before the chain stopped and
        /// did so inside this run's own bound on that leg, every resume re-armed on the sample it was
        /// asked for and inside its own bound, and every toggle is accounted for.
        fn ok(&self, freeze_bound: u32, resume_bound: Option<u32>) -> bool {
            let mut clean = self.recorded > 0 || self.pairs == 0;
            for record in &self.records[..self.recorded] {
                clean &= Self::record_ok(record, freeze_bound, resume_bound)
                    && record.frozen_frame >= record.action_frame
                    && record.resumed_frame >= record.frozen_frame;
            }
            clean && self.pairs * 2 + self.ignored == self.toggles && self.applied <= self.seeks
        }

        /// The end-of-run lines: one summary, then one line per pair (the first [`PAUSE_LOG`]). The
        /// bounds travel with the rows, because a row that prints a leg and no bound asks a human to
        /// judge that number by eye. `refills=` is printed whatever its value: on this fixture the
        /// emulator's ring never drains inside a visit, so the refill branch is a deliberate zero, and a
        /// line that is missing cannot be told apart from a branch that was met.
        fn report(&self, freeze_bound: u32, resume_bound: Option<u32>) {
            // The bound travels with the rows as a string so the not-measured case reads as words
            // instead of a sentinel a human has to know. Allocated once, after the teardown, where every
            // other report line is built.
            let resume_bound_text = match resume_bound {
                Some(bound) => format!("{bound}"),
                None => "not measured on this arm".into(),
            };
            agb::println!(
                "[album-rom] pause: pairs={} toggles={} ignored={} refills={} seeks={} applied={} limit={} bound={} resume bound={} [{}]",
                self.pairs,
                self.toggles,
                self.ignored,
                self.refills,
                self.seeks,
                self.applied,
                PAUSE_LOG,
                freeze_bound,
                resume_bound_text,
                if self.ok(freeze_bound, resume_bound) {
                    "PASS"
                } else {
                    "FAIL"
                }
            );
            for (index, record) in self.records[..self.recorded].iter().enumerate() {
                agb::println!(
                    "[album-rom] pause {}: action@frame={} frozen@frame={} action→freeze={} periods (bound {}) gain={} committed={} ; resume@frame={} committed={} dropped={} primable={} resume→arm={} frames (bound {}) [{}]",
                    index + 1,
                    record.action_frame,
                    record.frozen_frame,
                    record.fade_periods,
                    freeze_bound,
                    record.frozen_gain,
                    record.frozen_committed,
                    record.resumed_frame,
                    record.resumed_committed,
                    Self::dropped(record),
                    if record.refilled { "no" } else { "yes" },
                    Self::resume_leg(record),
                    resume_bound_text,
                    if Self::record_ok(record, freeze_bound, resume_bound) {
                        "PASS"
                    } else {
                        "FAIL"
                    }
                );
                // `PAUSED-SEEK`'s half of the pair, on a row of its own because the pause row is already
                // near the runner's 256-byte line: which track the pair paused on, which it resumed onto,
                // after how many presses, and what the retarget's truncate stepped over. Its pass/fail is
                // the pause row's, whose `record_ok` holds the seek terms.
                if record.seek_presses > 0 || record.seek_to.is_some() {
                    match record.seek_to {
                        Some(to) => agb::println!(
                            "[album-rom] pause-seek {}: track {}→{} presses={} truncated={} route={}",
                            index + 1,
                            record.seek_from,
                            to,
                            record.seek_presses,
                            record.seek_dropped,
                            if record.refilled { "refill" } else { "direct" }
                        ),
                        None => agb::println!(
                            "[album-rom] pause-seek {}: presses={} and no target applied",
                            index + 1,
                            record.seek_presses
                        ),
                    }
                }
            }
            // F14's rows: each press while `Paused`, as the target rule read it. The screen showed `to`
            // at `0:00` from that frame, with the transport still `Paused`.
            for (index, press) in self.seek_log[..self.seek_logged].iter().enumerate() {
                agb::println!(
                    "[album-rom] paused-seek: press={} frame={} read track={} visit={} → track={} visit=0 state=Paused",
                    index + 1,
                    press.frame,
                    press.from,
                    press.visit,
                    press.to
                );
            }
            if !self.ok(freeze_bound, resume_bound) {
                agb::println!(
                    "[album-rom] FAIL a pause did not hold: every pair must freeze at gain 0 within this run's bound ({freeze_bound} periods), resume on the sample it stopped on (dropped=0, and a refill's ring head unchanged across the burst), re-arm inside its own bound ({resume_bound_text} frames), account for its toggles, and resume onto its PAUSED-SEEK target by the refill route if it took a track press"
                );
            }
        }
    }

    // --------------------------------------------------------------- the audio

    /// Why the producer stopped (`product_play_main.rs`'s `Halt`).
    enum Halt {
        /// The stream ended before the manifest's frame count.
        Ended,
        /// A named stage refused; the log already says which.
        Failed,
    }

    /// The producer: the seam's source plus the scratch its frames are pulled, folded, converted
    /// and pushed through, and the three folds this image's proof is made of.
    /// The ULI2 arm borrows the one source (its 6,392 B stack cannot afford the by-value
    /// construction copy); the FLAC arm owns it, as before, because a `&mut` indirection in the
    /// per-frame loop measured +22,528 c on the shipped arm's worst pass. The type is the only
    /// thing that differs; the producer's code is the same on both arms.
    #[cfg(feature = "backend-uli2")]
    type ProducerSource<'a> = &'a mut backend::Source;
    #[cfg(not(feature = "backend-uli2"))]
    type ProducerSource<'a> = backend::Source;

    struct Producer<'a> {
        source: ProducerSource<'a>,
        /// Unused on the ULI2 arm (the borrow uses `'a`); keeps one `Producer<'a>` shape.
        #[cfg(not(feature = "backend-uli2"))]
        _source_lifetime: core::marker::PhantomData<&'a ()>,
        /// Interleaved i16 — the seam's form (§4.2): `2 × FRAME_SAMPLES` shorts.
        interleaved: Vec<i16>,
        /// The decoder's i32 form, per channel. `convert_frame` and `fold_i16le_stereo` are defined
        /// over it, so the seam's i16 is sign-extended back exactly (`i32::from`), which is
        /// lossless for both.
        left: Vec<i32>,
        right: Vec<i32>,
        /// The FIFO byte form the ring carries, per channel.
        bytes_l: Vec<u8>,
        bytes_r: Vec<u8>,
        /// The track being decoded: this *visit*'s track. A visit's
        /// counters are reset by [`Producer::open_track`], so `frames == total_frames` still means
        /// "this track is complete" and `pushed == total_samples` still means "the ring has every
        /// sample of it" — both were true only by accident of a single-track run before.
        track: usize,
        /// Samples per channel this visit's track must deliver, from the bake's pin.
        total_samples: usize,
        /// Frames this visit's track carries, from the bake's pin.
        total_frames: usize,
        frames: usize,
        /// Samples of this visit's track pushed into the ring so far — the per-track term the
        /// ledger's arithmetic is stated on, and the reason `finished` can be per visit.
        pushed: usize,
        /// The three folds [`Producer::proof`] builds; they are empty until that pass runs. Absent
        /// from a `deep-audit`-less build, which does not fold 64-bit FNV at all.
        #[cfg(feature = "deep-audit")]
        pcm: Fnv1a64,
        #[cfg(feature = "deep-audit")]
        fifo_l: Fnv1a64,
        #[cfg(feature = "deep-audit")]
        fifo_r: Fnv1a64,
    }

    impl<'a> Producer<'a> {
        /// A producer whose first visit is `track`: every counter is that track's pin, so the boot
        /// path below needs no separate seeding.
        #[cfg(feature = "backend-uli2")]
        fn new(source: &'a mut backend::Source, track: usize) -> Self {
            Self::with_source(source, track)
        }

        #[cfg(not(feature = "backend-uli2"))]
        fn new(source: backend::Source, track: usize) -> Self {
            Self::with_source(source, track)
        }

        fn with_source(source: ProducerSource<'a>, track: usize) -> Self {
            let pin = &assets::TRACKS[track];
            let total_samples = usize::try_from(pin.samples).unwrap_or(usize::MAX);
            // The ULI2 bake pins `frames` as the **whole stream's** pair (one `ULA2` stream
            // addresses every track), so it is not this track's frame count. Derive the track's
            // count from its own samples instead; the stream is padded to whole periods, so the
            // division is exact. The FLAC arm's pin is already per track.
            #[cfg(feature = "backend-uli2")]
            let total_frames = total_samples.div_ceil(FRAME_SAMPLES);
            #[cfg(not(feature = "backend-uli2"))]
            let total_frames = pin.frames as usize;
            Self {
                source,
                #[cfg(not(feature = "backend-uli2"))]
                _source_lifetime: core::marker::PhantomData,
                interleaved: vec![0i16; 2 * FRAME_SAMPLES],
                left: vec![0i32; FRAME_SAMPLES],
                right: vec![0i32; FRAME_SAMPLES],
                bytes_l: vec![0u8; FRAME_SAMPLES],
                bytes_r: vec![0u8; FRAME_SAMPLES],
                track,
                total_samples,
                total_frames,
                frames: 0,
                pushed: 0,
                #[cfg(feature = "deep-audit")]
                pcm: Fnv1a64::new(),
                #[cfg(feature = "deep-audit")]
                fifo_l: Fnv1a64::new(),
                #[cfg(feature = "deep-audit")]
                fifo_r: Fnv1a64::new(),
            }
        }

        /// One frame through the seam into the FIFO byte form the ring carries, in the backend's
        /// native form (W3.4b, "the output form"). `backend::FRAME_FORM` is a `const`, so this is a
        /// compile-time branch and each image carries one arm. `Ok(0)` is end of stream.
        fn next_frame(&mut self) -> Result<usize, Halt> {
            match backend::FRAME_FORM {
                FrameForm::PlanarBytes => self.next_frame_planar(),
                FrameForm::InterleavedI16 => self.next_frame_i16(),
            }
        }

        /// The planar arm: the backend's bytes straight into `bytes_l`/`bytes_r`. No widen, no
        /// de-interleave, no `convert_frame` — the identity round trip W3.4b measured at ~101,000 c
        /// per frame. `left`/`right`/`interleaved` are not written here; [`Producer::proof`] takes
        /// [`Producer::next_frame_i16`] explicitly.
        fn next_frame_planar(&mut self) -> Result<usize, Halt> {
            // `stack-hog` (§14 Fixture B): the decode runs inside the hog's frame — this is the
            // single per-frame decode chokepoint the boot prefill and steady playback both go
            // through, which is why §13's A/B seated it here. `seated_entry` prints the seat once
            // (the mGBA read-out; on a cart the screen is the log and the HUD tells the story).
            #[cfg(feature = "stack-hog")]
            let pulled = crate::stack_hog::across_decode(|| {
                crate::stack_hog::seated_entry();
                self.source
                    .pull_planar(&mut self.bytes_l, &mut self.bytes_r)
            });
            #[cfg(not(feature = "stack-hog"))]
            let pulled = self
                .source
                .pull_planar(&mut self.bytes_l, &mut self.bytes_r);
            match pulled {
                Ok(n) => Ok(n),
                Err(error) => {
                    agb::println!(
                        "[album-rom] FAIL pull_planar at frame {}: {}",
                        self.frames,
                        error
                    );
                    Err(Halt::Failed)
                }
            }
        }

        /// The int16 arm: one frame through the seam's default form and into the two forms the rest
        /// of this file uses: the decoder's i32 per channel (`convert_frame`'s and
        /// `fold_i16le_stereo`'s input — the seam's interleaved i16 sign-extended back, which is
        /// lossless for both) and the FIFO byte form the ring carries. Every arm has it; the proof
        /// uses it on every arm so `fnv_pcm` keeps one definition.
        fn next_frame_i16(&mut self) -> Result<usize, Halt> {
            let n = match self.source.pull_frame(&mut self.interleaved) {
                Ok(n) => n,
                Err(error) => {
                    agb::println!(
                        "[album-rom] FAIL pull_frame at frame {}: {}",
                        self.frames,
                        error
                    );
                    return Err(Halt::Failed);
                }
            };
            if n == 0 {
                return Ok(0);
            }
            for index in 0..n {
                self.left[index] = i32::from(self.interleaved[2 * index]);
                self.right[index] = i32::from(self.interleaved[2 * index + 1]);
            }
            if convert_frame(
                &self.left[..n],
                &self.right[..n],
                &mut self.bytes_l[..n],
                &mut self.bytes_r[..n],
            )
            .is_err()
            {
                agb::println!(
                    "[album-rom] FAIL convert at frame {}: sample outside the 16-bit profile",
                    self.frames
                );
                return Err(Halt::Failed);
            }
            Ok(n)
        }

        /// One frame, end to end on the audio path: pull → widen → convert → push in `CHUNK`-sized
        /// critical sections.
        ///
        /// No borrow is held across the push: each slice is its own complete, credited
        /// `push_bytes`, so the feeder sees either the previous slice or this one, never a torn one
        /// (`product_play_main.rs:1215-1236` — the 7-2 fix: a whole-frame section held interrupts
        /// ~14,680 c against a 16-sample grace, a `CHUNK`-sized one costs ~4,014 c). Nothing here
        /// hashes: see the module docs for the measured reason.
        fn push_one(&mut self) -> Result<usize, Halt> {
            let n = self.next_frame()?;
            if n == 0 {
                return Err(Halt::Ended);
            }

            let mut offset = 0usize;
            while offset < n {
                let start = offset;
                let end = (start + CHUNK).min(n);
                let outcome = critical_section::with(|cs| {
                    let mut feed = FEED.borrow_ref_mut(cs);
                    let outcome =
                        feed.push_bytes(&self.bytes_l[offset..end], &self.bytes_r[offset..end]);
                    let complete =
                        outcome.is_ok() && self.pushed + (end - start) == self.total_samples;
                    drop(feed);
                    let mut stats = STATS.borrow_ref_mut(cs);
                    // The per-visit counter and the ring-wide one move together, in the push's own
                    // critical section, so the ledger cannot see a half-counted push.
                    if outcome.is_ok() {
                        stats.content_pushed =
                            stats.content_pushed.saturating_add((end - offset) as u32);
                    }
                    // The `finished` flag is set in the *same* critical section as the final push
                    // (`product_play_main.rs:1272-1281`): setting it after the producer loop leaves
                    // a window in which the feeder sees an empty ring while the flag is still
                    // false and counts the final short chunk as an underflow. It is **this visit's**
                    // last push, not the album's: a skip clears it again at its hand-off, so the
                    // new track's first starved period is an underflow and not a tail.
                    if complete {
                        stats.finished = true;
                    }
                    outcome
                });
                if outcome.is_err() {
                    agb::println!(
                        "[album-rom] FAIL push refused at frame {} in slice {}..{} of {}",
                        self.frames,
                        offset,
                        end,
                        n
                    );
                    return Err(Halt::Failed);
                }
                offset = end;
                self.pushed += end - start;
            }
            self.frames += 1;
            Ok(n)
        }

        /// Move to another track — §4.4 step 3's seam call, and this visit's counter reset.
        ///
        /// The per-backend repositioning stays the adapter's (`PcmSource::start_track`: the FLAC arm
        /// rebuilds its decoder from the container, the stub arm resets its cursor), so a skip costs
        /// a container parse here and nothing else. `finished` is the caller's to clear, because it
        /// must happen inside the hand-off's critical section rather than before it.
        fn open_track(&mut self, index: usize) -> Result<(), SourceError> {
            self.source.start_track(index)?;
            let pin = &assets::TRACKS[index];
            self.track = index;
            self.total_samples = usize::try_from(pin.samples).unwrap_or(usize::MAX);
            #[cfg(feature = "backend-uli2")]
            {
                self.total_frames = self.total_samples.div_ceil(FRAME_SAMPLES);
            }
            #[cfg(not(feature = "backend-uli2"))]
            {
                self.total_frames = pin.frames as usize;
            }
            self.frames = 0;
            self.pushed = 0;
            Ok(())
        }

        /// The producer's flow control, asked once per pass by §4.5's loop: has the ring room for
        /// everything a frame can add (`product_play_main.rs:1345-1382`)?
        ///
        /// The room demanded is the declared frame size — the maximum a frame of this stream can be
        /// — not the current frame's, because a frame's true size is only known after it is
        /// decoded. The substitution is conservative in the direction that matters, and
        /// `push_bytes` re-checks with the real length and writes nothing if it refuses.
        ///
        /// **Never hold the `FEED` borrow across the call**: edition-2024 temporaries live to the
        /// end of the enclosing statement, so a borrow held while deciding would deadlock against
        /// the feeder's own borrow in IRQ context. That is also why this is a predicate and not the
        /// bounded wait the pre-loop build had: §4.5's loop does the waiting, and it serves the frame latch while
        /// it waits (the bound moved with it — [`WEDGE_PASSES`]).
        fn has_room(&self) -> bool {
            critical_section::with(|cs| {
                let feed = FEED.borrow_ref(cs);
                feed.free_samples() >= FRAME_SAMPLES
            })
        }

        /// Fill the ring before the chain exists (`product_play_main.rs:1313-1343`): there is
        /// always room for a frame for the first `PREFILL_CHUNKS` frames, so no flow-control wait
        /// here — a prefill gate that waited would be waiting for a consumer that does not exist
        /// yet.
        fn prefill(&mut self, target: usize) -> Result<usize, Halt> {
            loop {
                let pushed = critical_section::with(|cs| FEED.borrow_ref(cs).pushed());
                if pushed >= target {
                    return Ok(pushed);
                }
                self.push_one()?;
            }
        }

        /// The correctness pass, **after** the audio (`product_play_main.rs:1689-1785`).
        ///
        /// This is the `deep-audit` feature's largest piece: it re-decodes the whole gate track and
        /// folds both pins, which is ~817,000,000 cycles here (measured) — the cost that put it
        /// behind a feature, because a gate artifact may spend 75 s and something a human sits in
        /// front of may not.
        ///
        /// A cold restart of the gate track (the FLAC arm rebuilds its decoder from the container,
        /// so the pull starts at frame 0 again), then the same seam → widen → `convert_frame` path
        /// the producer ran, folding both pins on the way. Not timed *against the audio deadline*,
        /// for the reason the reference records: a window containing the fold prices the fold. The
        /// cycle figures printed here are the proof's own cost, read from the counter the caller
        /// starts after the teardown — they are not on the audio path and are not a budget line.
        ///
        /// **What it witnesses.** The decoder: a cold re-decode of the same track folded to the
        /// bake's pins. It is *not* a witness of the ring — a ROM that had played a different track
        /// would still MATCH here. The bytes actually carried to the DMA are witnessed by the ring
        /// ledger (`pushed == consumed == expected`) and the boot-time pin cross-checks.
        ///
        /// **Why it is a second pass.** Measured, in this ROM's first run: folding FNV-1a-64 on the
        /// producer's push path — a per-byte 64-bit multiply-and-XOR over two channels' worth of
        /// 12,288 B per frame against a 2,097,152-cycle frame budget — cost **553 underflows in
        /// 1,430 periods** (mGBA; one run, so an observation rather than a budget line — this image
        /// carries no cycle instrument, R10). Both pins still matched: a byte-perfect run that was
        /// not a playback run. The conclusion is that the folds live off the audio deadline, which
        /// is why they are here.
        ///
        /// Returns `(pcm_ok, fifo_ok)`; both are compared against the bake's pins, never against
        /// this run's own output.
        ///
        /// `clock` is the caller's post-teardown counter. Each frame is bracketed twice — one
        /// window around the pull/widen/convert (`redecode`) and one around the two folds (`fold`) —
        /// and the four reads per frame are priced into the phase they bracket. That overhead only
        /// exists in this pass; the producer path carries no clock read at all.
        ///
        /// **Per track, once a run can skip.** A skip makes the audio pass cover more
        /// than one track's bytes, and a single accumulator over two tracks would match neither
        /// track's pin — the strongest witness in this image would fail while the bytes were
        /// perfect. So the passes are per track: the accumulators are reset at each `start_track`,
        /// each visited track's fold is compared against **that track's own** `assets::TRACKS[i]`
        /// pins, and one line is printed per visited track. That is also the only shape that can
        /// tell track 1's bytes from track 3's when two tracks share one packed blob (Q15/D8).
        ///
        /// **What it can and cannot afford.** A whole-track fold costs ~3.39 M cycles per frame
        /// (measured: 812,370,488 c for the gate track's 240 frames). This fixture's other two
        /// entries point at the 4.3-minute master's blob — 2,069 frames, ~8.6x the gate track — so
        /// its cold fold is ~7 G cycles (~419 s of CPU), which does not fit the gate's 600 s leash
        /// twice over. Those tracks are therefore named `SKIPPED` with their arithmetic, **never**
        /// reported as `MATCH`: their content is witnessed by the boot-time prefix/suffix tripwire
        /// and by the whole-region asset fold, and the log says exactly which leg is missing.
        #[cfg(feature = "deep-audit")]
        fn proof(&mut self, clock: &mut CycleCounter<'_>, visits: &[usize]) -> Proof {
            let total_start = clock.read();
            let mut folded = 0u32;
            let mut skipped = 0u32;
            let mut pcm_ok = true;
            let mut fifo_ok = true;
            // One fold per packed blob: two tracks pointing at the same `(offset, len)` are the same
            // bytes, and re-folding them would buy nothing (§15 Q15's aliased pair).
            let mut done: Vec<(u32, u32, u32)> = Vec::new();
            let mut folded_frames = 0u32;
            self.pcm = Fnv1a64::new();
            self.fifo_l = Fnv1a64::new();
            self.fifo_r = Fnv1a64::new();

            for &track in visits {
                let pin = &assets::TRACKS[track];
                let range = proof_key(pin);
                let pin_frames = track_frames(pin);
                if done.contains(&range) {
                    agb::println!(
                        "[album-rom] proof track {track}: same packed blob as a track already folded (off={} len={} sha256={}) — one fold covers both",
                        pin.asset_off,
                        pin.asset_len,
                        pin.blob_sha256
                    );
                    continue;
                }
                done.push(range);
                if pin_frames > PROOF_FRAME_CAP || folded_frames + pin_frames > PROOF_FRAMES_TOTAL {
                    skipped += 1;
                    agb::println!(
                        "[album-rom] proof track {track}: SKIPPED — {} frames is past the audited fold's cap, which is this run's time budget ({} per track, {} a pass at the measured {} c/frame), not a gap in the album's coverage: its fold would not fit the leash, so its content is covered by the boot tripwire (prefix 0x{:08X} suffix 0x{:08X}) and by the asset-region fold",
                        pin_frames,
                        PROOF_FRAME_CAP,
                        PROOF_FRAMES_TOTAL,
                        PROOF_COST_PER_FRAME,
                        pin.prefix_fnv,
                        pin.suffix_fnv
                    );
                    continue;
                }
                folded_frames += pin_frames;

                // A cold restart of *this* track (the FLAC arm rebuilds its decoder from the
                // container, so the pull starts at frame 0 again) and a fresh accumulator: the
                // reset is the whole point of doing this per track.
                if let Err(error) = self.source.start_track(track) {
                    agb::println!(
                        "[album-rom] FAIL proof: track {track} would not restart: {error}"
                    );
                    return Proof {
                        pcm_ok: false,
                        fifo_ok: false,
                        folded,
                        skipped,
                    };
                }
                self.pcm = Fnv1a64::new();
                self.fifo_l = Fnv1a64::new();
                self.fifo_r = Fnv1a64::new();

                let mut frames = 0usize;
                let mut samples = 0usize;
                let mut redecode = 0u32;
                let mut fold = 0u32;
                loop {
                    let pull_start = clock.read();
                    // The int16 form on every arm, whatever the playback form: `fnv_pcm` is
                    // defined over it, and a cold re-decode is off the audio deadline (W3.4b step 3).
                    let n = match self.next_frame_i16() {
                        Ok(0) => break,
                        Ok(n) => n,
                        Err(_) => {
                            return Proof {
                                pcm_ok: false,
                                fifo_ok: false,
                                folded,
                                skipped,
                            };
                        }
                    };
                    let pull_end = clock.read();
                    redecode = redecode.wrapping_add(pull_end.wrapping_sub(pull_start));
                    let fold_start = clock.read();
                    if fold_i16le_stereo(&mut self.pcm, &self.left[..n], &self.right[..n]).is_err()
                    {
                        agb::println!(
                            "[album-rom] FAIL proof: a sample is outside the int16 profile at track {track} frame {frames}"
                        );
                        return Proof {
                            pcm_ok: false,
                            fifo_ok: false,
                            folded,
                            skipped,
                        };
                    }
                    fold_bytes(
                        &mut self.fifo_l,
                        &mut self.fifo_r,
                        &self.bytes_l[..n],
                        &self.bytes_r[..n],
                    );
                    fold = fold.wrapping_add(clock.read().wrapping_sub(fold_start));
                    frames += 1;
                    samples += n;
                }
                let cycle = clock.read().wrapping_sub(total_start);
                agb::println!(
                    "[album-rom] proof track {track}: redecode={redecode}c fold={fold}c cumulative={cycle}c"
                );

                let pcm = self.pcm.finish();
                let this_pcm_ok = frames == pin_frames as usize
                    && samples == pin.samples as usize
                    && pcm == pin.fnv_pcm;
                agb::println!(
                    "[album-rom] proof track {track}: frames={} samples={} pcm_fnv=0x{:016X} expected=0x{:016X} [{}]",
                    frames,
                    samples,
                    pcm,
                    pin.fnv_pcm,
                    if this_pcm_ok { "MATCH" } else { "MISMATCH" }
                );
                let fifo_l = self.fifo_l.finish();
                let fifo_r = self.fifo_r.finish();
                let this_fifo_ok = fifo_l == pin.fnv_fifo_l && fifo_r == pin.fnv_fifo_r;
                agb::println!(
                    "[album-rom] proof track {track}: fifo L=0x{:016X} R=0x{:016X} expected L=0x{:016X} R=0x{:016X} [{}]",
                    fifo_l,
                    fifo_r,
                    pin.fnv_fifo_l,
                    pin.fnv_fifo_r,
                    if this_fifo_ok { "MATCH" } else { "MISMATCH" }
                );
                // And the proof leaves the decoder where the run left it — on the last visited
                // track — so nothing after this pass can read a stale "current" track.
                pcm_ok &= this_pcm_ok;
                fifo_ok &= this_fifo_ok;
                folded += 1;
            }
            let total = clock.read().wrapping_sub(total_start);
            agb::println!(
                "[album-rom] proof: tracks folded={folded} skipped={skipped} frames={folded_frames} total={total}c"
            );
            Proof {
                // A pass that folded nothing proves nothing on content, so it is a failure rather
                // than a pass with a quiet weaker term.
                pcm_ok: pcm_ok && folded > 0,
                fifo_ok: fifo_ok && folded > 0,
                folded,
                skipped,
            }
        }
    }

    /// One run of [`Producer::proof`]: what it proved, and what it cost.
    ///
    /// `folded == 0` is a failure of the content terms rather than a pass — see the proof's docs.
    #[cfg(feature = "deep-audit")]
    struct Proof {
        pcm_ok: bool,
        fifo_ok: bool,
        folded: u32,
        skipped: u32,
    }

    // ------------------------------------------------------------------ boot

    /// The selected backend's source over `album`.
    ///
    /// The shipped arm is `backend::open()` — parse, `verify_pins` (which includes every track's
    /// bounded content tripwire), then the arm's constructor. `Source::new` starts no track: the
    /// caller names the one it plays, so a boot no longer gates track 0. A stub-only image builds
    /// the same [`backend::Source`] from the manifest it still carries: the
    /// stub's track table is the caller's by design (`backend/stub.rs`'s `StubSource::new`), so it
    /// is leaked once into `'static`. That keeps this ROM's `main` free of any codec name (§4.2
    /// rule 2) — the arm changes here and nowhere else.
    /// **The `cfg` is "any codec", not "FLAC"** (issue #224's second half): the first version of
    /// this keyed on `backend-flac` alone, which was true while the app had two arms and became the
    /// stub arm's code the moment a third one existed — so `--features backend-uli2,shape-uli2,
    /// clock-c32768 --bin album-play` tried to build `StubSource` out of a crate the ULI2 triple does
    /// not link. It mirrors `backend/mod.rs`'s own selection, which is the one place that decides
    /// which arm `backend::Source` is.
    #[cfg(any(feature = "backend-flac", feature = "backend-uli2"))]
    #[inline(never)]
    fn open_source(_album: &Album<'static>) -> Result<backend::Source, SourceError> {
        backend::open()
    }

    /// [`open_source`]'s codec-free arm: the same pin cross-check, then a synthetic track list
    /// derived from the manifest (no second copy of the album's numbers lives in this file).
    ///
    /// The list is leaked because `StubSource` borrows it for `'static`, and it is leaked **once**:
    /// `END` opens the source again every session, and a leak per open would grow the heap by one
    /// track list per restart. The manifest is the same album every time, so the first list serves
    /// every later session.
    #[cfg(not(any(feature = "backend-flac", feature = "backend-uli2")))]
    fn open_source(album: &Album<'static>) -> Result<backend::Source, SourceError> {
        use album_player::backend::stub::{StubSource, StubTrack};
        static mut TRACKS: Option<&'static [StubTrack]> = None;
        backend::verify_pins(album)?;
        // SAFETY: single-threaded, and `main` is this static's only user, once per session.
        if let Some(tracks) = unsafe { *core::ptr::addr_of!(TRACKS) } {
            return Ok(StubSource::new(tracks));
        }
        let tracks: Vec<StubTrack> = (0..album.n_tracks())
            .map(|index| {
                let track = album.track(index);
                StubTrack {
                    start_sample: track.start_sample,
                    n_samples: track.n_samples,
                    title: track.title,
                    artist: track.artist,
                }
            })
            .collect();
        let tracks: &'static [StubTrack] = Vec::leak(tracks);
        // SAFETY: as above.
        unsafe { core::ptr::addr_of_mut!(TRACKS).write(Some(tracks)) };
        Ok(StubSource::new(tracks))
    }

    // ---------------------------------------------------------- the verdict terms

    /// A verdict term a build may not have checked at all.
    ///
    /// `None` is **not** a pass: it is `SKIPPED`, is printed by name in the verdict line, and does
    /// not fail the verdict because the build was explicitly asked not to check it
    /// (`make album-player-rom`). The name is the point — an image that verified no content must not
    /// read like one that did.
    fn term_ok(value: Option<bool>) -> bool {
        value.unwrap_or(true)
    }

    /// [`term_ok`]'s printout: `true`, `false`, or `SKIPPED`.
    fn term_name(value: Option<bool>) -> &'static str {
        match value {
            Some(true) => "true",
            Some(false) => "false",
            None => "SKIPPED",
        }
    }

    /// Say what was refused, by name, and put `FAILED` on screen in red.
    ///
    /// R5: a partial run that still printed PASS would be worse than no run at all, so every boot
    /// refusal ends here rather than continuing. It ends on the same verdict screen a failed run
    /// shows, not just a printed line: a refusal the caller cannot perceive is the exact defect this
    /// fixes, and this path used to fall straight into a bare `loop {}` after printing. The reason
    /// itself stays in the log — the screen carries the two-word verdict only.
    fn refuse(gfx: &mut Graphics<'_>, what: &str) -> ! {
        agb::println!("[album-rom] FAIL {what}");
        // The takeover owns the screen: the chrome's sprites come down and the handler stops copying
        // them, or a dirty range would be re-presented over the verdict.
        let _ = album_player::chrome_obj::arm::stop();
        // Every exit path emits a verdict: `make album-rom`'s echo tells a human to judge by the
        // `verdict` line, so a refusal that printed only `FAIL` would leave the log with no verdict
        // to read at all.
        agb::println!(
            "[album-rom] verdict FAILED (boot refusal) — screen RED \"{}\"",
            text::FAILED
        );
        text::show(gfx, text::FAILED, COLOR_FAIL);
        loop {}
    }

    // ------------------------------------------------------------------ main

    /// `stack-probe` (PV-13, #238): print the decode path's stack high-water line.
    ///
    /// The codec samples SP at the top of every out-of-line decode function body
    /// (`crates/uli-lite-gba/src/stack_probe.rs`); this line is the read-out, and
    /// it is the number the margin work (#321) and the §14 fixtures are sized
    /// against. `margin` is the deepest sampled SP above (`+`) or below (`-`)
    /// `__iwram_end`; `band` is the hand-written kernels' unsampled prologue band;
    /// `guarantee` is `margin − band` — the conservative figure a fix must keep
    /// positive. Printed after the boot prefill (the first deep window, and the one
    /// the guard touches on every run) and at the verdict (the whole run).
    #[cfg(all(feature = "stack-probe", feature = "backend-uli2", target_arch = "arm"))]
    fn stack_probe_line(when: &str) {
        unsafe extern "C" {
            static __iwram_end: u8;
        }
        let floor = unsafe { core::ptr::addr_of!(__iwram_end) } as u32;
        let minima = backend::uli2::stack_probe::minima();
        let names = backend::uli2::stack_probe::NAMES;
        // The decode half (ids 0..4): PV-13's pinned quantities. `deepest`/`margin`/
        // `guarantee` stay decode-only so the gate's figure stays comparable across
        // builds; the IRQ half prints beside it and feeds `transient`.
        let mut deep: u32 = u32::MAX;
        let mut deep_name = "";
        for (name, sp) in names.iter().zip(minima.iter()).take(4) {
            if *sp != u32::MAX && *sp < deep {
                deep = *sp;
                deep_name = *name;
            }
        }
        let hex = |v: u32| {
            if v == u32::MAX {
                alloc::format!("never")
            } else {
                alloc::format!("0x{v:08X}")
            }
        };
        if deep == u32::MAX {
            agb::println!(
                "[album-rom] stack: when={when} deepest=never floor=0x{floor:08X} margin=never guarantee=never — no decode path sampled yet"
            );
            return;
        }
        // The sampled high-water across all six slots — the conservative composite
        // of the fatal total (the unsampled handler tails and the ASM band are
        // priced in HARDWARE-CRASH.md §14's geometry table, not folded in here).
        let mut worst: u32 = u32::MAX;
        for sp in minima.iter() {
            if *sp != u32::MAX && *sp < worst {
                worst = *sp;
            }
        }
        let margin = deep as i64 - floor as i64;
        let transient = worst as i64 - floor as i64;
        let band = backend::uli2::stack_probe::ASM_BAND_B;
        let guarantee = margin - band;
        agb::println!(
            "[album-rom] stack: when={when} {}={} {}={} {}={} {}={} {}={} {}={} deepest=0x{deep:08X}({deep_name}) floor=0x{floor:08X} margin={margin} band={band} transient={transient} guarantee={guarantee}",
            names[0],
            hex(minima[0]),
            names[1],
            hex(minima[1]),
            names[2],
            hex(minima[2]),
            names[3],
            hex(minima[3]),
            names[4],
            hex(minima[4]),
            names[5],
            hex(minima[5])
        );
    }

    #[agb::entry]
    fn main(mut gba: agb::Gba) -> ! {
        agb::println!("[album-rom] entry — the album player's playback path");
        // **The stack must not collide with `.iwram`** (W3.4a's finding): the BIOS leaves SP at
        // 0x03007F00, so every byte `.iwram` claims at the bottom of IWRAM comes straight out of the
        // stack budget, and a frame that overruns it lands *inside* the placed statics — the decoder's
        // tables, `HotState`, this app's bars — where the first large write smashes a return address
        // and the ROM jumps to a data value. That reads as "Jumped to invalid address: 1211100A",
        // which names nothing. The ULI2 arm's `.iwram` is 26,120 B (94 KiB of Huffman tables in
        // EWRAM, `HotState` + `ClassTables` + the codec's ARM kernels in IWRAM), leaving 6,392 B,
        // while this function's frame alone is 14,648 B — so on that arm the collision is real and
        // this check is what says so instead of the emulator's fault message.
        //
        // It runs before anything else touches memory, and it is cheap: two reads and a compare.
        #[cfg(target_arch = "arm")]
        {
            unsafe extern "C" {
                static __iwram_end: u8;
            }
            let sp: usize;
            // SAFETY: reading the stack pointer has no side effects.
            unsafe {
                core::arch::asm!("mov {}, sp", out(reg) sp);
            }
            let end = unsafe { core::ptr::addr_of!(__iwram_end) } as usize;
            if sp <= end {
                agb::println!(
                    "[album-rom] FAIL the stack does not fit above .iwram: sp=0x{sp:08X} iwram_end=0x{end:08X}, so this frame is {} B into the placed statics — see ALBUM-PLAYER.md §10.2's memory gate",
                    end - sp
                );
                loop {
                    core::hint::spin_loop();
                }
            }
        }

        // `crash-probe`: arm the stack guard before any deep work runs — the guard
        // lives in the free stack region above `__iwram_end` and must be written
        // before the first frame can descend into it (HARDWARE-CRASH.md §6.2).
        #[cfg(feature = "crash-probe")]
        crate::probe::arm();

        // The screen first, before any work that can be slow: the surface's own bands say "booting",
        // and a cart left showing them is a boot that never reached a verdict. `gfx` and `timers` are
        // disjoint fields of `gba`, so both handles live for the whole run.
        //
        // §5.2's boot option (c): chrome + title band + `blank`, drawn before the first sample. The
        // audio path below is byte-identical to the gate ROM's — nothing is pressed to get here — so
        // AP-1's "audio begins within 1.5 s of boot" measures the same run it always did.
        // ---- the boot clock (R10's counter lift): timer0 at /1 cascading into timer1, started
        // BEFORE anything a human waits through — the surface's first frame included — and stopped
        // before `arm_audio_chain` reprograms the same pair. `CycleCounter` borrows the two timers,
        // so "read the boot total first" is enforced by the borrow checker rather than by this
        // comment. The unit is the CPU cycle; ÷ 16,777,216 is seconds on any GBA, which wall time on
        // an emulator is not. An earlier build moved the start above the surface fill: a figure that named
        // "boot" while excluding 600 tile writes would be the kind of measurement this file spends
        // its comments refusing to make.
        let mut gfx = gba.graphics.get();
        let mut timers = unsafe { gba.timers.all_timers() }; // SAFETY: no agb::sound::mixer::Mixer is instantiated in this ROM.
        let mut clock = CycleCounter::start(&mut timers);
        let boot_start = clock.read();
        // Both tilesets, kept for the whole run: agb copies a tile's bytes out of the tileset a write
        // names, so the atlas and the authored chrome have to outlive every frame that draws them.
        let tilesets = surface::Tilesets::new();
        let mut ui_bg = surface::Painted::new(&mut gfx, &tilesets);
        // The drawing state (`screen` diffs elements) and the interaction state (`panes` owns the
        // focus) are two different questions about the same band, so they are named apart.
        // **Event-scoped buffers live in EWRAM; per-frame state stays on the stack** (W3.4a). The
        // ULI2 arm leaves 6,392 B of stack under the BIOS's 0x03007F00 SP, and this app's *live data*
        // is ~8.4 KiB before a single temporary — so something has to leave the stack, and the only
        // question is which. These three classes are touched when the UI paints or a track boundary is
        // reported, not once per period, so their access class does not matter: `Writes` (3,608 B) is
        // filled for one paint and read once, `Surface` (828) diffs elements on a paint, and the run
        // ledgers (~1.9 KiB of record arrays) are written on events and read once at the verdict.
        // The **producer and its source stay on the stack**: they are touched every frame, and moving
        // them was measured at +33,792 c on the worst pass and +21,504 c on the worst producer frame
        // (see the W3.4a row) — that is the cost this split deliberately does not pay.
        let mut screen: &'static mut surface::Surface =
            unsafe { &mut *core::ptr::addr_of_mut!(SCREEN) };
        // The cold buffers are const-initialised `.ewram` statics, not `Box::new(T::new())`.
        // `Box::new` constructs the value in the caller's frame and then moves it to the heap, so
        // the live object moved to EWRAM but a full 3,608 B `Writes` *temporary* stayed on the
        // stack — twice, once here and once inside `Painted::new`. The statics are the same EWRAM
        // (same access class, and the heap never freed the leaks anyway) with no construction temp.
        let mut ui_writes: &'static mut surface::Writes =
            unsafe { &mut *core::ptr::addr_of_mut!(UI_WRITES) };
        ui_bg.commit(&mut gfx, None);
        let after_surface = clock.read();

        // `make album-player-rom` builds without `deep-audit`: it plays the same album but proves no
        // decoded content. Say so at boot as well as in the verdict, so an unverified image cannot be
        // mistaken for a gate artifact by someone reading only the top of the log.
        #[cfg(not(feature = "deep-audit"))]
        agb::println!(
            "[album-rom] NOTE this build does not verify decoded content; it is a player artifact, not a gate artifact"
        );

        // ---- the video clock and the input seam §4.5. Registered here,
        // before the boot clock starts, so the boot ledger's `parse=`/`open=`/... spans stay
        // comparable with every earlier run's. The handler allocates (agb boxes the closure), which
        // is why registration is not on any audio deadline — it is boot work, like the Timer1
        // registration further down. The handler itself does nothing until the seam is installed
        // ([`INPUT`]), which happens with the chain.
        //
        // SAFETY: the handler allocates nothing, logs nothing and touches no register beyond the
        // keypad read and the two timer reads — agb's interrupt-handler contract.
        let _vblank = unsafe { add_interrupt_handler(Interrupt::VBlank, vblank) };
        #[cfg(not(feature = "input-replay"))]
        let input_source = keys::Hardware::new();
        #[cfg(feature = "input-replay")]
        let input_source = keys::Replay::new(REPLAY_SCRIPT);
        // Which source fed this run, always, and the honesty line §10.5 requires: the shipped
        // artifact reads the keypad, and a headless run therefore cannot have observed a press. The
        // REPLAY arm is the gate's only witness of the seam and says that it is a script.
        #[cfg(not(feature = "input-replay"))]
        agb::println!(
            "[album-rom] input: HARDWARE (REG_KEYINPUT) — a headless run cannot press a key; the physical leg is AP-7a's"
        );
        #[cfg(feature = "input-replay")]
        agb::println!(
            "[album-rom] input: REPLAY ({} entries, scripted at the keys layer; the delivered count is printed at the end) — no physical press is implied",
            REPLAY_SCRIPT.len()
        );

        // §D-C rule 1: the manifest is authoritative and is read before anything it describes is
        // believed. A refusal names the rule and its payload (`meta::Refusal`'s `Display`).
        let album = match Album::parse(assets::ALBUM1) {
            Ok(album) => album,
            Err(refusal) => refuse(&mut gfx, &format!("manifest refused: {refusal}")),
        };
        let after_parse = clock.read();
        agb::println!(
            "[album-rom] album: {} tracks, {} samples, rate {} Hz, \"{}\"",
            album.n_tracks(),
            album.album_samples(),
            album.rate_hz(),
            album.album_title()
        );
        // §13's AP-3 row: every hardware report has to be attributable to a geometry, so the boot
        // line names the variant and its bar grid. Both come from the generated `layout` module — the
        // same one `meta::parse` just compared the manifest against — which is what makes a report
        // like "the bar looked wrong at 240 px" a statement about a known layout rather than an
        // unnamed one. Printed after the parse so a refused manifest prints no layout it did not use.
        agb::println!(
            "[album-rom] layout={} bar_cells={} bar_px={} cell_px={} (generated: ALBUM-PLAYER.md §5, §6)",
            layout::LAYOUT_ID,
            layout::BAR_CELLS,
            layout::BAR_PX,
            layout::BAR_CELL_PX
        );
        // §5.0's attribution rule for the surface: the layout id above is enough to name a *geometry*,
        // but 2a's report also has to name what was drawn with it — the band stack, the one scene, the
        // authored chrome — or "the title band looked wrong" is a statement about nothing in particular.
        agb::println!(
            "[album-rom] surface: bands={} elements={} region={}x{} scenes={} of {} declared boot={} boot_spans={} card={} art={} icons={} chrome_tiles={} atlas_tiles={} (generated: ALBUM-PLAYER.md §5.0, §5.1, §5.2, §5.3)",
            layout::BANDS.len(),
            layout::ELEMENTS.len(),
            layout::REGION.cols,
            layout::REGION.rows,
            surface::SceneId::IMPLEMENTED.len(),
            layout::SCENES.len(),
            surface::SceneId::Boot.id(),
            if surface::BOOT_TITLE.is_some() {
                "declared"
            } else {
                "none"
            },
            if surface::CARD_ART.is_some() {
                "declared"
            } else {
                "none"
            },
            if assets::HAS_ART {
                assets::ART_BOX_PX_W
            } else {
                0
            },
            chrome::ICON_TILES,
            chrome::TILE_COUNT,
            glyphs::ATLAS_TILES
        );
        // The seam, built before the prompt because building it is boot work (`keys::Replay` seeds a
        // `ButtonController`, which allocates), and sampled at the prompt by [`Input::boot_frame`] — from
        // the main thread, not from the vblank handler, whose cost accounting reads the audio clock that
        // does not exist yet. It is nevertheless **this** machine the run goes on to use: that is F13's
        // requirement, that a key held at the prompt is a key held on the run's first pass. Built once
        // for the cart: a restart (`END`) hands the same one back to the next session's prompt.
        let mut input = Input::new(input_source);

        // ---- `END` (ALBUM-UI.md §7.5): one turn of this loop is one session, from the boot screen to
        // the album's end. Everything above is the cart's and is built once; everything below is the
        // session's. Under `[play] at_end = "restart"` a natural end puts the session statics back
        // (`reset_session`) and comes round to the prompt; otherwise, and on any halt, the session ends
        // on the verdict screen, which never returns.
        //
        // The boot clock borrows the timers, and each session's arm needs them back, so each session
        // runs its own clock. The first one carries over what the cart spent before the loop — the
        // surface, the manifest, the lines above — so its `boot:` row is the whole power-on boot, as
        // before; only the few instructions between the stop and the restart go uncounted.
        let pre_surface = after_surface.wrapping_sub(boot_start);
        let pre_parse = after_parse.wrapping_sub(after_surface);
        let pre_total = clock.read().wrapping_sub(boot_start);
        clock.stop();
        drop(clock);
        let mut session: u32 = 0;
        'session: loop {
            session += 1;
            let mut clock = CycleCounter::start(&mut timers);
            let now = clock.read();
            // A later session rebuilds no surface and parses no manifest, so those spans are zero in
            // its `boot:` row and `total` is that session's own boot work.
            let (boot_start, after_surface, after_parse) = if session == 1 {
                let start = now.wrapping_sub(pre_total);
                let surface = start.wrapping_add(pre_surface);
                (start, surface, surface.wrapping_add(pre_parse))
            } else {
                (now, now, now)
            };
            if session > 1 {
                // The chrome's OBJ range was stopped (hidden) with the previous session's ledgers; its
                // shadow still holds the chrome it last showed, which is what `screen` believes is drawn.
                album_player::chrome_obj::arm::load();
            }
            // UI-1d-b: the focus model, and the accounting the gate reads. `BOOT`: the model starts
            // **unstarted** (`ui::Boot::Unstarted`), so every action but `Start` is refused by the model
            // itself and the refusals are counted there — a runtime that implemented the gate but forgot the
            // witness would not pass F10 (ALBUM-UI.md §7.2). A new session starts a new model: no focus.
            let mut panes = ui::Ui::at(ui::Boot::Unstarted);
            let focus_log: &'static mut [FocusEvent; FOCUS_LOG] =
                unsafe { &mut *core::ptr::addr_of_mut!(FOCUS_EVENTS) };
            let mut focus_logged = 0usize;
            let mut focus_moves = 0u32;
            let mut focus_cells_max = 0usize;
            let mut focus_dirty = false;
            let mut commits = 0u32;
            // `CHROME-OBJ`'s witness: passes whose chrome changed and that took **no** commit, because
            // every cell went to the OBJ range the vblank handler presents (§5.7). Before `CHROME-OBJ`
            // each of these was a main-loop commit and its VBlank wait.
            let mut chrome_only = 0u32;
            // §9.3's witness, updated wherever the shell publishes a bar cell — see [`BarLedger`].
            let mut bar = BarLedger::new();
            // The first frame with content in it: the gate's start track's title, the clock at 0:00 and
            // the bar at its first cell. Written here rather than through `refresh_surface` because
            // `paint` does not exist yet — the visit it tracks starts below — and this is the one frame
            // whose view is a constant rather than a reading. Element-addressed like every other frame,
            // so it is about forty cells rather than a screen: the title's 20 columns and the clock's 10.
            let boot_view = surface::View {
                title: album.track_title(START_TRACK as u32),
                elapsed_samples: 0,
                total_samples: assets::TRACKS[START_TRACK].n_samples,
                bar_cell: surface::BarCell::new(0),
                // `BOOT`: the chrome is up and **inert** at the prompt (§7.2) — clock at 0:00, bar at its first
                // cell, and the play triangle, because the press that follows starts audio. `Idle` is not
                // `Paused`, but the icon's rule is the action a press performs, not the state's name.
                shows_play: chrome_shows_play(transport_state()),
                state_word: transport_word(transport_state()),
                // The same zero state as every other frame: R8, and UI-1d is what supplies a real index.
                focus: None,
            };
            if screen.update(&boot_view, &mut *ui_writes) {
                ui_bg.apply(&*ui_writes, &tilesets);
                ui_bg.commit(&mut gfx, None);
            }
            let after_ui = clock.read();
            agb::println!(
                "[album-rom] start_track={} (the gate arms start at track 1; a product build starts at the record's first track)",
                START_TRACK
            );
            // §14 R5's gap, stated rather than implied: R5 promises a named `DATA ERROR`, a skip forward
            // and a stop at the end when a mid-album decode fails. None of that is built — a decode
            // failure aborts `FAILED` — so the omission is printed in every run's log and cannot be read
            // as an implemented path. Building it is a later PR's work; this line is the whole of it here.
            agb::println!(
                "[album-rom] error path: no recovery; a mid-album decode failure aborts FAILED (R5 open)"
            );

            // §D-C rule 2: the generated pins against the manifest, then the arm's own constructor.
            // `open()` cross-checks every pin (including each track's bounded content tripwire); the
            // gate track's own container gate runs at `start_track` below, so a container this image
            // cannot play is a boot refusal, not a first-frame surprise.
            let mut source = match open_source(&album) {
                Ok(source) => source,
                Err(error) => refuse(&mut gfx, &format!("the backend refused the album: {error}")),
            };
            let after_open = clock.read();

            // The gate track's own entry against its bake pin, field by field. `verify_pins` has
            // already swept every track; this is the pair the rest of `main` reads numbers from.
            let track: Track<'static> = album.track(START_TRACK as u32);
            let pin = &assets::TRACKS[START_TRACK];
            if track.frames != pin.frames {
                refuse(
                    &mut gfx,
                    "the gate track's frame count disagrees with the bake's pin",
                );
            }
            if track.n_samples != pin.n_samples {
                refuse(
                    &mut gfx,
                    "the gate track's sample count disagrees with the bake's pin",
                );
            }
            agb::println!(
                "[album-rom] track {}: \"{}\" {} frames, {} samples, {} asset bytes",
                START_TRACK,
                track.title,
                pin.frames,
                pin.n_samples,
                pin.asset_len
            );

            // The FLAC boot gate for the gate track (§D-C rule 3): profile, stereo, rate identity and
            // the container's pins, all inside `start_track`.
            if let Err(error) = source.start_track(START_TRACK) {
                refuse(
                    &mut gfx,
                    &format!("track {START_TRACK} failed its boot gate: {error}"),
                );
            }
            let after_gate = clock.read();

            agb::println!(
                "[album-rom] geometry: chunk={} ring={}x{}={} prefill={}x{}={} dma_words={} frame={}",
                CHUNK,
                RING_CHUNKS,
                CHUNK,
                RING_SAMPLES,
                PREFILL_CHUNKS,
                CHUNK,
                PREFILL_SAMPLES,
                CHAIN.dma_words,
                FRAME_SAMPLES
            );

            // ---- BOOT: the screen between validation and audio (ALBUM-UI.md §7.1's placement C, §7.2;
            // U15, U26, F10, F11, F13).
            //
            // Everything above this line is validation: the manifest parsed, the generated pins checked, the
            // backend opened, the gate track's container gate passed. Everything below it is audio: the
            // prefill, the prime, the arm. The boot screen is the difference between the two halves, and the
            // ruling is about which side each piece of work falls on — an album that will be refused has to be
            // refused **before** the prompt (a `PRESS START` that then refuses is the worst case §7.1 names),
            // and an album that is accepted has to have decoded **nothing** before it.
            //
            // The scene is the declared one: `layout::SCENE_BOOT`, the first entry of the registry, with
            // `cycle = false`, `focus = "none"` and `shares_image = "art"`, so its own tile term is the art
            // scene's. It is never in the `L`/`R` ring — `surface::SceneId::cycles` reads that flag, which is
            // why the ring is unchanged by its existing. The transport stays [`State::Idle`]: no period served,
            // no clock moving, no gain ramp, no position to paint. The model stays at `Boot::Unstarted`: every
            // action but `Start` is refused *by the model*, and counted there.
            //
            // The prompt is painted whole, here, rather than through the loop's paint scheduler: that one
            // exists to be preempted by a producer frame, and there is no producer frame yet.
            let boot_cells = paint_scene_whole(
                surface::SceneId::Boot,
                &album,
                &mut ui_bg,
                &mut gfx,
                &mut ui_writes,
                &tilesets,
            );
            // Each term is read, not written: the transport, the periods the feeder has served, and the
            // model's focus. On a restart (`END`) this line is the witness that the session came back to
            // the zero state rather than printing it.
            agb::println!(
                "[album-rom] boot: screen=boot cells={} transport={} periods={} focus={} icon={} — waiting for Start",
                boot_cells,
                if transport_state() == State::Idle {
                    "IDLE"
                } else {
                    "NOT-IDLE"
                },
                critical_section::with(|cs| STATS.borrow_ref(cs).handler_entries),
                if panes.focus_item().is_none() {
                    "none"
                } else {
                    "SET"
                },
                if chrome_shows_play(transport_state()) {
                    "play"
                } else {
                    "pause"
                }
            );
            // `heap=` is `END`'s leak witness (`heap_probe`): the same address at every session's prompt.
            agb::println!(
                "[album-rom] session: n={} at_end={} heap=0x{:08X}",
                session,
                if assets::AT_END_RESTART {
                    "restart"
                } else {
                    "verdict"
                },
                heap_probe()
            );
            let boot_ctx = ui::Context::for_scene(surface::SceneId::Boot, START_TRACK);
            let prompt_at = clock.read();
            let mut boot_frames = 0u32;
            loop {
                wait_frame();
                boot_frames = boot_frames.saturating_add(1);
                if input.boot_frame(&mut panes, &boot_ctx) {
                    break;
                }
            }
            // The press the boot accepted is the album's first press, and it is not also its first pause: the
            // transition it names is the arm, and the arm is the shell's work (prefill, prime, then
            // [`Transport::arm`]), not the transport machine's — there is no `Step` for starting an album that
            // has never run. Then F13's other half: the autorepeat burst is **held off**, not released. A
            // direction held through the prompt must not move a row the listener never asked for, and clearing
            // `held` would invent a release edge the keypad did not produce.
            panes.start();
            input.reset_repeat();
            let boot_wait = clock.read().wrapping_sub(prompt_at);
            agb::println!(
                "[album-rom] boot: started frames={} refused={} — the album begins at track {}",
                boot_frames,
                panes.boot_refused(),
                START_TRACK
            );
            // And the started screen, painted for the mirror-image reason: the loop repaints the region only
            // when a scene *changes*, so if this line were missing the boot screen would stay on the map for
            // the whole run. `blank` is the scene this firmware begins a run on (§5.2's option (c)); `boot`
            // is out of the ring and is never painted again.
            let _ = paint_scene_whole(
                surface::SceneId::Blank,
                &album,
                &mut ui_bg,
                &mut gfx,
                &mut ui_writes,
                &tilesets,
            );

            // The producer **borrows** the one source. Holding it by value makes the compiler copy a
            // 1,384 B `Uli2Source` at least twice (the `open_source` result and the `Producer::new`
            // argument) before it lands in the producer's field. The source is per-frame live data and
            // stays on the stack exactly once; the producer is its metadata plus five `Vec` headers.
            #[cfg(feature = "backend-uli2")]
            let mut producer = Producer::new(&mut source, START_TRACK);
            #[cfg(not(feature = "backend-uli2"))]
            let mut producer = Producer::new(source, START_TRACK);
            log_producer_heap(session, &producer);

            // ---- prefill (ring only; the consumer does not exist yet)
            let prefilled = match producer.prefill(PREFILL_SAMPLES) {
                Ok(n) => n,
                Err(_) => refuse(&mut gfx, "the prefill did not complete"),
            };
            agb::println!(
                "[album-rom] prefilled {} samples in {} frames (target {})",
                prefilled,
                producer.frames,
                PREFILL_SAMPLES
            );
            // `stack-probe`: the boot prefill is the decode path's first deep window
            // — the one the guard touches on every run (HARDWARE-CRASH.md §11) — so
            // the minima are printed here as well as at the verdict, and a run that
            // dies mid-song still has the boot's depth on the mGBA log.
            #[cfg(all(feature = "stack-probe", feature = "backend-uli2", target_arch = "arm"))]
            stack_probe_line("prefill");
            let after_prefill = clock.read();

            // ---- prime: the first chunk is handed to the DMA before the first period boundary can ask
            // for one, so audio begins at arming rather than one period late
            // (`product_play_main.rs:1492-1530`). In repeat mode `rearm_dma` starts playing the moment it
            // is written, and the first boundary is then a re-arm like any other. A resume runs this
            // same function: the ring's head is the sample the freeze stopped on, which is why no seek
            // is needed.
            if !prime_hand_off() {
                refuse(
                    &mut gfx,
                    "the prime could not fill a whole chunk (the prefill is shorter than one)",
                );
            }

            enable_sound();
            // Clear a stale Timer1 `IF` *before* the source is enabled: registering the handler sets the
            // `IE` bit, and a pending bit left by the boot path would enter the feeder before the chain
            // has a period to serve. The first real overflow is a whole chunk away, so installing the
            // handler before arming loses no period (`product_play_main.rs:1548-1558`).
            clear_timer1_if();
            // SAFETY: the handler allocates nothing, logs nothing and touches only the statics above —
            // agb's interrupt-handler contract.
            let _handler = unsafe { add_interrupt_handler(Interrupt::Timer1, feeder) };

            // The boot total is read with the pair still owned by `clock`, i.e. before the line that
            // reprograms them. Everything from `boot_start` to here is what a human waits through
            // before audio; `enable_sound` and the IF clear are part of it.
            let boot_total = clock.read().wrapping_sub(boot_start);
            clock.stop();
            drop(clock);
            // AP-6's data, on every run: the ring's spend against the variant's declared OBJ
            // budget and the hardware pool. A sprite is invisible to every BG-side refusal, so a
            // hardware report has to carry this line or the OBJ side is unattributed. The chrome
            // half of the line is the DERIVED term (note (5) ruling 4), printed beside the
            // ceiling the variant declared: the bake refuses the gap, so seeing both numbers here
            // is the same claim from the running side, and `worst line` is the scanline two boxes
            // share without touching. The palette clause is ruling 4b's placement: the bank the
            // chrome's objects own, and what the layout needs (one table, because the atlas blocks
            // are verbatim copies). `bg bank ids` is the separate BG-map count — it says nothing
            // about palette memory, and one generated table is loaded into more than one of them.
            agb::println!(
                "[album-rom] obj: focus {} tiles/{} entries/{} banks of budget {}/{}/{} (pool 1024/128/16); chrome derived {}/{} of ceiling {}/{} (glyph {} + icons {} + bar {}); obj palette bank {}+{} of {} needs {}; bg bank ids {}; worst line {}/{}",
                focus_ring::TILES,
                focus_ring::ENTRIES,
                focus_ring::BANKS,
                layout::OBJ_TILES_BUDGET,
                layout::OBJ_ENTRIES_BUDGET,
                layout::OBJ_BANKS_BUDGET,
                layout::OBJ_CHROME_TILES,
                layout::OBJ_CHROME_ENTRIES,
                layout::OBJ_CHROME_TILES_CEILING,
                layout::OBJ_CHROME_ENTRIES_CEILING,
                layout::OBJ_GLYPH_TILES,
                layout::OBJ_ICON_TILES,
                layout::OBJ_BAR_TILES,
                layout::OBJ_BANK_BASE,
                layout::OBJ_CHROME_BANKS,
                layout::OBJ_BANKS_BUDGET,
                layout::OBJ_BANKS_NEEDED,
                layout::OBJ_CHROME_BG_BANK_IDS,
                layout::OBJ_CHROME_LINE_MAX,
                layout::OBJ_PER_LINE_BUDGET
            );
            agb::println!(
                "[album-rom] boot: surface={}c parse={}c ui={}c open={}c gate={}c prompt={}c wait={}c prefill={}c total={}c",
                after_surface.wrapping_sub(boot_start),
                after_parse.wrapping_sub(after_surface),
                after_ui.wrapping_sub(after_parse),
                after_open.wrapping_sub(after_ui),
                after_gate.wrapping_sub(after_open),
                prompt_at.wrapping_sub(after_gate),
                boot_wait,
                after_prefill.wrapping_sub(after_gate),
                boot_total
            );
            agb::println!(
                "[album-rom] boot takes {} ms of CPU at 16.78 MHz — `wait` is the listener's, not the cart's, and audio begins at the arm after `Start`",
                u64::from(boot_total) * 1_000 / 16_777_216
            );

            // The timers were handed out before the manifest was read (the boot clock), because taking
            // all four is `unsafe` only where a `Mixer` would own timer0/1 and this crate never
            // constructs one — which is what makes the raw DMA path legal here
            // (`product_play_main.rs:1836-1839`).
            arm_audio_chain(&mut timers, &CHAIN);
            // The transport's one transition that is not a [`Step`]: the album validated, the ring prefilled,
            // the hand-off primed, and the chain is now running — so the state the boot screen ran in
            // ([`State::Idle`]) is over, and `Playing` begins at the arming rather than one period late, which
            // is the same reason the prime exists. Not [`Transport::toggle`]: a toggle is a pause pressed onto a
            // chain that is running or frozen on a sample, and this chain has never run.
            critical_section::with(|cs| TRANSPORT.borrow_ref_mut(cs).arm());
            agb::println!(
                "[album-rom] armed: {} ticks/sample x {} samples = {} cycles/period, {} DMA words",
                CHAIN.ticks_per_sample,
                CHAIN.chunk_samples,
                PERIOD_CYCLES,
                CHAIN.dma_words
            );
            // ---- the seam goes live with the chain: the handler samples the keypad once per vblank and
            // measures itself from `REG_TM1_DATA` only from here, so the scripted frames of the REPLAY
            // arm are video frames of the audio window and the cost is read from a free-running audio
            // clock rather than from the boot counter. It is the same `Input` the boot screen sampled
            // (F13) — which is also why [`Input::open_window`] runs at this line: the boot's frames are not
            // part of the run's cadence claim.
            // The latch at install is read in the same critical section, so no vblank can fall between
            // the two: every frame after it is one the handler sampled for the seam (`Paint::new`).
            input.open_window();
            let installed = critical_section::with(|cs| {
                *INPUT.borrow_ref_mut(cs) = Some(input);
                frame_latch()
            });

            // ---- §4.5's frame loop. No logging inside: one `agb::println!` is a semihosting trap,
            // which on hardware is a syscall into a host that may not exist.
            //
            // Two clocks meet here and this loop is the whole of their arbitration. The producer is the
            // thief of leftover time: it runs only while the ring has room for another whole frame, it
            // stops the moment a video frame is due, and it does not run at all while the transport is
            // mid-transition — a pause that is being applied must not be fed another frame. A latched
            // frame is then served before any more decode — the action the vblank handler posted, and
            // one position read — which is everything §4.5 gives the video clock today. The key *sample*
            // is the handler's, so it keeps happening while the decoder is inside a
            // producer frame; this loop only reads what it left. The audio path is untouched by the
            // restructure: the period IRQ takes a chunk, applies the hand-off gain, re-arms the DMA and
            // counts, and the producer's flow control is the same predicate it always was, asked once
            // per pass.
            // The implemented scene registry, starting on `blank` (2a's boot
            // scene, option (c)). `Select` advances `scene` and parks the target in
            // `pending_scene`; the frame slice below paints it, so the card's map write and
            // the chrome's share one commit (§5.7's at-most-one-commit rule).
            let mut scene = surface::SceneId::Blank;
            // The pane's kind comes from the **same rule** as a scene change (D9). `Ui::new()` cannot know
            // the row count, and a pane installed only on `Command::Scene` happens to work today because
            // `blank` declares no items — which is an assumption about the boot scene, not a rule.
            panes.show_scene(scene_state_for(scene, &album));
            let mut pending_scene: Option<surface::SceneId> = None;
            // The scene change is **recorded** here and printed after the drain, never
            // from inside the loop. `agb::println!` is a semihosting trap, and this file's own
            // rule (and the audit at the end of this module) is that no print may sit in a pass
            // that is feeding the DMA.
            let mut scene_changes = 0u32;
            let mut last_scene = surface::SceneId::Blank;
            // `VIZ` (§8): the album's visualiser timeline, held to the manifest's clock and length before
            // anything reads it. A refusal turns the reactors off and is printed after the run; it never
            // stops the audio, because a visualiser is not what the listener came for.
            let viz_data: Result<Option<gba_viz::Alvz1<'static>>, gba_viz::Refusal> =
                if album_player::viz::ENABLED {
                    gba_viz::Alvz1::parse(assets::ALVZ1)
                        .and_then(|v| {
                            v.agrees_with(assets::RATE_HZ, assets::TOTAL_SAMPLES)
                                .map(|()| v)
                        })
                        .map(Some)
                } else {
                    Ok(None)
                };
            let viz_blob = viz_data.as_ref().ok().copied().flatten();
            // SAFETY: the main loop is these statics' only user (the vblank half reads `viz::arm::SHADOW`).
            let viz_feed: &'static mut album_player::viz::feed::Feed =
                unsafe { &mut *core::ptr::addr_of_mut!(VIZ_FEED) };
            let viz_live: &'static mut album_player::ui::scene::live::Live =
                unsafe { &mut *core::ptr::addr_of_mut!(VIZ_LIVE) };
            viz_feed.begin(frame_latch());
            let mut paint = Paint::new(installed);
            paint.start(producer.total_samples as u32, 0);
            let mut visits: &'static mut Visits = unsafe { &mut *core::ptr::addr_of_mut!(VISITS) };
            visits.begin(START_TRACK, 0);
            let mut skips: &'static mut Skips = unsafe { &mut *core::ptr::addr_of_mut!(SKIPS) };
            let mut advances: &'static mut Advances =
                unsafe { &mut *core::ptr::addr_of_mut!(ADVANCES) };
            let mut pauses: &'static mut Pauses = unsafe { &mut *core::ptr::addr_of_mut!(PAUSES) };
            // A transition whose fade is in flight: the track its hand-off must go to. Kept apart from
            // the transport because the target is the caller's arithmetic (§5.3's wrap for a press,
            // `i + 1` for a track's end), not the machine's.
            let mut pending: Option<usize> = None;
            // **`PAUSED-SEEK`** (ALBUM-UI.md §4.5, U14/U16): the track a press chose while `Paused`. The
            // transport stays `Paused`; the screen shows this track at `0:00` (the title, the clock, the
            // bar and the list's now-playing mark all read `shown_track`), and the resume applies it. One
            // `Option`, not a queue: a later press replaces it. `Some` only while `Paused`.
            let mut paused_target: Option<usize> = None;
            // Whether that transition is a track's end rather than a press. It is the
            // one difference at the hand-off: there is no truncate, because the ring was drained when
            // the transition started. It has a row of its own all the same: the
            // `/advance:` ledger reads the same wire watch a skip's does.
            let mut pending_auto = false;
            // The album reached its last track's end: the loop stops there instead of wrapping (§1).
            let mut album_end = false;
            // The period the loop took that post on — the start of the one wait this app owns. See
            // `SkipRecord::take_to_handoff`.
            let mut pending_at: u32 = 0;
            let n_tracks = album.n_tracks() as usize;
            let mut halt: Option<&'static str> = None;
            // Passes in a row with a full ring and no frame due — the wedge bound ([`WEDGE_PASSES`]).
            let mut idle: u32 = 0;
            // UI-5's counters (ALBUM-UI.md §9.2's ACT-1..4), kept here because they are the loop's own
            // actions and no library needs them: a pass is one turn of this loop, a push is one producer
            // frame, and `pushed` is whether *this* pass carried one — the boolean the paint decision and
            // ACT-1 read. They are printed after the drain, never from inside the loop.
            let mut passes: u32 = 0;
            let mut pushes: u32 = 0;
            let mut pushes_with_paint: u32 = 0;
            let mut paint_passes: u32 = 0;
            let mut paint_max_cells: usize = 0;
            let mut paint_mixed_over: u32 = 0;
            let mut paint_wait_max: u32 = 0;
            let mut paint_spread: u32 = 0;
            let mut paint_forced: u32 = 0;
            // The entry in flight (UI-5): a scene command parks `pending_scene`, and a paint that must
            // spread keeps this job until both batches are on the map. `scene_pending_at` is the video
            // frame the entry was latched on — the deadline's origin, kept apart from a skip's
            // `pending_at` below because the two waits are different quantities.
            let mut scene_job: Option<ScenePaint> = None;
            let mut scene_pending_at: u32 = 0;
            let mut list_track = producer.track;
            // The previous pass's span in video frames, so the paint deadline can be applied one pass
            // early: a pass cannot be preempted, and forcing on the first pass *at* 20 can land the paint
            // at 21–24 on a run whose passes are a producer frame long.
            let mut last_pass_frames: u32 = 0;
            let loop_start_frame = frame_latch();
            'frames: loop {
                // Where this pass starts on the video clock. The reaction gate's bound is the widest pass
                // the run shows ([`Input::pass_max`]): a take happens at the top of a pass and drains a
                // slot filled during the pass before, so no take can wait longer than one pass. Only the
                // REPLAY arm measures it — it is the arm with a scripted press to time.
                let pass_top = frame_latch();
                #[cfg(feature = "input-replay")]
                let pass_start = pass_top;
                // The pass's cost in cycles of the audio clock, for the bound both the `reaction` term
                // and the skip rows are gated against (R13: the pass's length belongs to the machine, so
                // the run measures it rather than borrowing an emulator's). A frozen chain has no clock
                // to read, so only a pass the transport was feeding from start to end is timed — and
                // `pass_timeable` is `feeds()` without `Buffering`, because the refill pass *is* a pass
                // and *is* bounded, but its cost is decode rather than a share of an audio period that is
                // not running: timing it against a stopped counter would book the pass at a few cycles and
                // lower the very bound the refill's own wait is gated against.
                let pass_clock = if transport_state().pass_timeable() {
                    Some(audio_clock())
                } else {
                    None
                };
                // Whether *this* pass pushes a producer frame — UI-5's "or", and ACT-1's other input.
                let mut pushed = false;
                // The producer runs while the transport is a feeding state — `Playing`, or `Repriming`,
                // where the new track's audio has to reach the ring behind the skip's silence cover.
                if transport_state().feeds() {
                    // A starved resume's refill is a burst with the chain frozen, so the loop's own
                    // yield points do not apply to it — there is no audio to keep fed, and the ring is short
                    // by definition. It is held to **one frame per pass** instead, for two reasons this
                    // loop's structure pays for: the burst's price is then one ordinary pass's decode, which
                    // is the quantity this run already measures (`producer frame worst`) and which
                    // [`resume_to_audio_bound`] is written in; and a burst that ran to completion inside one
                    // pass would be `PREFILL_FRAMES` frames of decode with no vblank service in it — the
                    // frame slice below is the loop's only paint sample, its only input poll, and the only
                    // thing that keeps the watchdog fed.
                    //
                    // Read once per pass, not per frame: the state is another decision's to move, and a
                    // burst that stopped mid-way because a `tick()` changed the answer underneath it would
                    // be a wait with no bound at all. The refill's frames are ordinary producer frames and
                    // are timed as such, so the pass bound the wait is gated against includes them.
                    let refilling = transport_state() == State::Buffering;
                    while !paint.due()
                        && producer.frames < producer.total_frames
                        && producer.has_room()
                    {
                        idle = 0;
                        #[cfg(feature = "input-replay")]
                        let frame_clock = audio_clock();
                        match producer.push_one() {
                            Ok(_) => {
                                pushed = true;
                                pushes = pushes.saturating_add(1);
                                // `crash-probe`: sample the stack after the deepest work of
                                // the pass and check the guard at once — a touch here is the
                                // decode that reached it (HARDWARE-CRASH.md §6.2).
                                #[cfg(feature = "crash-probe")]
                                {
                                    crate::probe::sample_sp_main();
                                    crate::probe::check_guard();
                                }
                            }
                            Err(Halt::Ended) => {
                                agb::println!(
                                    "[album-rom] FAIL the stream ended at frame {} of {}",
                                    producer.frames,
                                    producer.total_frames
                                );
                                halt = Some("stream ended early");
                                break 'frames;
                            }
                            Err(Halt::Failed) => {
                                halt = Some("producer");
                                break 'frames;
                            }
                        }
                        // One producer frame on the audio clock: the decode half of the pass bound, read
                        // around the push itself so the edges are the frame's and not the pass's.
                        #[cfg(feature = "input-replay")]
                        note_producer_cycles(
                            handler_samples(frame_clock, audio_clock())
                                .saturating_mul(geometry::TICKS_PER_SAMPLE),
                        );
                        if refilling {
                            // One frame per pass: the pass ends, the frame slice runs, and the next pass
                            // continues the burst from the ring's new depth.
                            break;
                        }
                    }
                }
                // The refill ends where the plan says audio may start — the ring holding
                // `PREFILL_SAMPLES` again, §4.2b's figure — and `end_buffer` owns the other half: the state,
                // and the ramp that starts here rather than at the press because a ramp is spent on whatever
                // the feeder hands over next, and a frozen chain hands over nothing. Its `Prime` is the
                // direct resume's `Prime` on the same ring head, so the arm below *is* the same arm.
                //
                // The head is read inside `complete_resume`, **before** the prime, and `record_ok` compares
                // it to the one latched at the press: that equality is this run's own witness that the
                // burst's frames of decode delivered no sample of the paused track.
                //
                // **Or the visit has nothing left to push** (`PAUSED-SEEK`): a target shorter than the
                // prefill's depth — the short fixture's 10 ms track — can never reach it, and a refill
                // waiting for it would hold the chain frozen for ever (the wedge bound only counts while
                // `Playing`). The whole track is then in the ring, and the prime takes it as the tail it is.
                if transport_state() == State::Buffering
                    && (ring_refilled() || producer.frames >= producer.total_frames)
                {
                    match critical_section::with(|cs| TRANSPORT.borrow_ref_mut(cs).end_buffer()) {
                        Step::Prime => {
                            let press = pauses.resume_press_frame;
                            if let Err(why) = complete_resume(&mut timers, &mut pauses, press, true)
                            {
                                agb::println!("[album-rom] FAIL {why}");
                                halt = Some("resume");
                                break 'frames;
                            }
                        }
                        // Only reachable if the state moved underneath this pass, which only `tick()` can
                        // do — and only out of `Resuming`, so it would mean the arm had already been taken:
                        // a second prime in one pair is the bug, not a case to handle.
                        Step::Idle => {}
                        other => {
                            agb::println!(
                                "[album-rom] FAIL a starved resume answered {other:?} instead of re-arming"
                            );
                            halt = Some("resume refill");
                            break 'frames;
                        }
                    }
                }
                // The frame slice: the vblank handler detected the edge, stamped it with the frame it
                // landed on and posted it. Every action §5.3 maps acts here and only here, on the next
                // period boundary, because changing what the DMA is mid-buffer is the splice §4.4
                // forbids: Start/A is the pause; Right/R, Left/L and Down are
                // the skip and the restart.
                let event = take_action();
                if event.is_some() {
                    idle = 0;
                }
                // **The map flip (UI-1d-b).** The ISR posts masks; the model decides. The shell performs
                // what the model returned, and nothing below here maps a button.
                // **The map flip (UI-1d-b).** The ISR posts masks; the model decides. `dispatch_event`
                // applies §2.2's order (edge, then repeat) and "a scene change takes the frame" — both
                // are the model's rules and both are host legs, so the shell only performs what it is
                // handed.
                let focus_before = panes.focus();
                let dispatched = match event {
                    Some(event) => panes.dispatch_event(
                        event.pressed,
                        event.repeated,
                        &ui::Context::for_scene(scene, paused_target.unwrap_or(producer.track)),
                    ),
                    None => ui::Dispatched::NONE,
                };
                if dispatched.moves != 0 {
                    focus_moves = focus_moves.saturating_add(u32::from(dispatched.moves));
                    focus_dirty = true;
                    // The list's cursor lives in the **scene** background, so every focus move that
                    // touches the scene pane re-requests a paint with the model's new state: entering it
                    // (draw the cursor), moving within it (move the cursor), and **leaving it** (clear
                    // the cursor — otherwise a `>`, which is not the chrome's ring, stays on the map
                    // while the chrome is focused). The chrome's own ring is the foreground's and needs
                    // no scene paint. UI-5 schedules the paint; a move on a shallow ring spreads.
                    let was_scene = matches!(
                        focus_before,
                        Some(ui::Focus {
                            pane: ui::Pane::Scene,
                            ..
                        })
                    );
                    let is_scene = matches!(
                        panes.focus(),
                        Some(ui::Focus {
                            pane: ui::Pane::Scene,
                            ..
                        })
                    );
                    if scene == surface::SceneId::List && (was_scene || is_scene) {
                        pending_scene = Some(scene);
                        scene_pending_at = frame_latch();
                        scene_job = None;
                    }
                }
                // At most one non-`None` command per frame: an edge and a repeat that both move the focus
                // return `None`, and the two that reach the transport or the registry are edge-only.
                let command = dispatched
                    .commands
                    .iter()
                    .copied()
                    .find(|command| !matches!(command, ui::Command::None))
                    .unwrap_or(ui::Command::None);
                if let ui::Command::Scene(next) = command {
                    // §5.3's Select (now the `R` shoulder): one step through the implemented scenes, in
                    // the order the generated registry declares them (§5.2). The paint is deferred to
                    // the paint-budget block below; audio keeps playing, because a scene is not a
                    // transport state. A new edge resets any entry still in flight: the one-slot latch
                    // keeps the *newest* target, and its blank fill covers whatever the abandoned entry
                    // had already written.
                    scene = next;
                    pending_scene = Some(scene);
                    scene_pending_at = frame_latch();
                    scene_job = None;
                    scene_changes = scene_changes.wrapping_add(1);
                    last_scene = scene;
                    // Every `focus = "none"` scene leaves the pane item-less, so a focus that was in the
                    // chrome simply stays there (§1.5); the list installs its rows (`LIST`).
                    panes.show_scene(scene_state_for(scene, &album));
                }
                // A track command's target, read against the **displayed** track and visit: the playing
                // track and its position, or — after a press while `Paused` — that press's target at `0:00`.
                // `TrackNext` is the next track (wrapping); `TrackPrev` is F12's rule (restart past two
                // seconds, back one before), one function, host-tested; a list row's `A` names its track.
                // Reading the displayed pair is what makes two `previous` presses while paused go back two
                // tracks, with no second rule (§4.5's property (ii)).
                let shown_track = paused_target.unwrap_or(producer.track);
                let retarget = match command {
                    ui::Command::Transport(verb @ ui::Verb::TrackNext) => {
                        Some(neighbour(shown_track, verb, n_tracks))
                    }
                    ui::Command::Transport(ui::Verb::TrackPrev) => {
                        Some(ui::previous_target(shown_track, paint.visit, n_tracks))
                    }
                    ui::Command::Track(index) => Some(index),
                    _ => None,
                };
                if let Some(target) = retarget
                    && transport_state() == State::Paused
                {
                    // **`PAUSED-SEEK`** (U14/U16): the press moves the screen and nothing else. The
                    // transport stays `Paused` — its contract refuses a re-target, because the ring's
                    // head is the sample the freeze stopped on — so the target waits for the resume,
                    // which applies it (`apply_paused_seek`). The painted visit restarts at the frozen
                    // clock, so the clock reads `0:00` and the bar is empty until the resume.
                    pauses.seek_press(frame_latch(), shown_track, paint.visit, target);
                    paused_target = Some(target);
                    paint.start(
                        assets::TRACKS[target].n_samples as u32,
                        position::committed_samples(),
                    );
                } else if let Some(target) = retarget {
                    // A skip's first step only: the transport issues the ramp-out and the track's
                    // arithmetic is kept here. A command the state machine will not take (a transition
                    // already in flight) is counted rather than dropped in silence.
                    match critical_section::with(|cs| TRANSPORT.borrow_ref_mut(cs).skip()) {
                        Step::FadeOut => {
                            pending = Some(target);
                            pending_auto = false;
                            pending_at = handler_entries();
                        }
                        Step::Ignored => skips.ignored = skips.ignored.saturating_add(1),
                        _ => {}
                    }
                }
                if let ui::Command::Backdrop = command {
                    // `Select` (§8.1 R3): one bit in the vblank half's shadow. The handler rewrites the
                    // backdrop's bank next frame (the picture, or `chrome_light` while hidden); nothing is
                    // painted and the transport is untouched. The model answers this only in an album
                    // with a backdrop.
                    album_player::viz::arm::publish(|shadow| shadow.backdrop.toggle());
                }
                if let ui::Command::Transport(ui::Verb::TransportToggle) = command {
                    // The pass that served the press: a `PAUSED-SEEK` resume's leg to the arm starts
                    // here, so the track open below is inside the measured wait, not before it.
                    let take = frame_latch();
                    // **`PAUSED-SEEK`'s application.** A resume of a pair that took a track press opens
                    // the target first, with the chain still frozen; the ring is then empty, so the
                    // toggle below answers `Buffer` and the refill route arms the new track. `take_if`
                    // leaves a target alone in any other state (a toggle then is not this pair's resume).
                    let seeking = match paused_target
                        .take_if(|_| transport_state() == State::Paused)
                    {
                        Some(target) => {
                            let from = producer.track;
                            match apply_paused_seek(&mut producer, visits, &mut paint, target) {
                                Ok(dropped) => pauses.seek_applied(from, target, dropped),
                                Err(error) => {
                                    agb::println!(
                                        "[album-rom] FAIL the paused seek to track {target} could not start it: {error}"
                                    );
                                    halt = Some("paused seek");
                                    break 'frames;
                                }
                            }
                            true
                        }
                        None => false,
                    };
                    // The ring's answer, read before the state machine's: the starved-resume rule routes a resume by it, and
                    // `Transport::toggle`'s doc says why the caller cannot ask afterwards.
                    let primable = ring_primable();
                    match critical_section::with(|cs| {
                        TRANSPORT.borrow_ref_mut(cs).toggle(true, primable)
                    }) {
                        Step::FadeOut => pauses.begin(frame_latch(), handler_entries()),
                        Step::Prime => {
                            // §4.4's resume, in the boot path's order: the ring's head is the sample the
                            // freeze stopped on, so this is a prime and not a seek. The transport has
                            // already set the gain ramping in, and the primed chunk is the ramp's first.
                            if let Err(why) =
                                complete_resume(&mut timers, &mut pauses, frame_latch(), false)
                            {
                                agb::println!("[album-rom] FAIL {why}");
                                halt = Some("resume");
                                break 'frames;
                            }
                        }
                        Step::Buffer => {
                            // The one wait this route cannot wait out, and the case it is not: a stream that
                            // has ended *and* a ring that is empty means there is nothing left to hear, so no
                            // pass will ever push the frame the target needs. That is §15 Q13's truly-empty
                            // album, which the refill rule keeps out of scope on purpose — and it must not
                            // make it worse, which is what it would do by default: an empty ring cannot reach
                            // PREFILL_SAMPLES, so the run would sit in `Buffering` with a frozen chain and
                            // never print its end lines. The old halt at least terminated. So the press is
                            // ended where it stands, with the reason naming whose case it is — which is also
                            // what makes the `State::Buffering` entry claim true: having passed this gate, the
                            // producer still has work, so the target is reachable from here by construction.
                            let exhausted = critical_section::with(|cs| {
                                STATS.borrow_ref(cs).finished && FEED.borrow_ref(cs).ready() == 0
                            });
                            if exhausted {
                                agb::println!(
                                    "[album-rom] pause: the ring was empty and the stream had ended — nothing is left to hear, so this is the album's end and not a starved resume (Q13's case, out of the refill rule's scope)"
                                );
                                halt = Some("resume");
                                break 'frames;
                            }
                            // Q18's ruling, not a stop: the listener asked to hear the track again and the
                            // ring cannot give the prime's chunk, so the chain stays frozen, the head stays
                            // where it was (§4.4's no-seek invariant), and the producer refills the ring to
                            // the prefill's depth one frame per pass. This pass *is* the take — the row's
                            // `resume@frame=` keeps naming the press and the leg to the arm is its own
                            // number — and the head is latched here as the pair's no-seek witness: the same
                            // value has to be read at the re-arm, with nothing delivered in between.
                            pauses.starved_resume(take, position::committed_samples(), seeking);
                        }
                        Step::Ignored => pauses.ignored(),
                        _ => {}
                    }
                }
                // A track change while the list is up repaints its now-playing mark (the mark is a scene
                // cell, so it rides the same scene paint as a cursor move). The mark follows the
                // **displayed** track, so a `PAUSED-SEEK` press moves it while the transport stays put.
                let shown_track = paused_target.unwrap_or(producer.track);
                if scene == surface::SceneId::List && shown_track != list_track {
                    list_track = shown_track;
                    pending_scene = Some(scene);
                    scene_pending_at = frame_latch();
                    scene_job = None;
                }
                // ---- UI-5: the paint budget (ALBUM-UI.md §9.2, ALBUM-PLAYER.md §10.6).
                //
                // A pass carries a producer frame **or** a large scene paint, never both: a scene entry
                // paints only on a pass whose producer block pushed nothing. Liveness is the deadline —
                // a pending paint is forced after `PAINT_DEADLINE_FRAMES` video frames whatever the
                // producer is doing — and while the ring is below its prefill depth the entry is spread
                // under `surface::PAINT_CELLS_PER_PASS`, so a paint never blocks the producer on the
                // shallowest ring. An idle pass on a healthy ring paints the entry whole; a pushed pass
                // (a forced paint) and every pass on a shallow ring are held to the cell budget.
                let mut scene_committed = false;
                if let Some(next) = pending_scene {
                    let waited = frame_latch().wrapping_sub(scene_pending_at);
                    // Force on the pass whose wait plus the previous pass's span reaches the deadline:
                    // the pass cannot be preempted mid-frame, so waiting for `waited >= 20` alone can
                    // paint at 21–24 and overshoot the liveness bound by one pass.
                    let forced = waited.saturating_add(last_pass_frames) >= PAINT_DEADLINE_FRAMES;
                    if !pushed || forced {
                        let job = scene_job.get_or_insert_with(|| {
                            ScenePaint::new(
                                next,
                                ListPaint {
                                    scroll: panes.scene_scroll(),
                                    cursor: panes.scene_item(),
                                    now_playing: paused_target.unwrap_or(producer.track),
                                    focused: matches!(
                                        panes.focus(),
                                        Some(ui::Focus {
                                            pane: ui::Pane::Scene,
                                            ..
                                        })
                                    ),
                                },
                            )
                        });
                        let budget = if pushed || !ring_refilled() {
                            surface::PAINT_CELLS_PER_PASS
                        } else {
                            usize::MAX
                        };
                        let scene_cells =
                            job.apply(budget, &album, &mut *ui_writes, &mut ui_bg, &tilesets);
                        if scene_cells != 0 {
                            scene_committed = true;
                            paint_passes = paint_passes.saturating_add(1);
                            paint_max_cells = paint_max_cells.max(scene_cells);
                            if pushed {
                                pushes_with_paint = pushes_with_paint.saturating_add(1);
                                // ACT-1: a pass that pushed must not also write more than the budget.
                                // The clamp above makes this unreachable; counting it is how a
                                // regression that removed the clamp would show up.
                                if scene_cells > surface::PAINT_CELLS_PER_PASS {
                                    paint_mixed_over = paint_mixed_over.saturating_add(1);
                                }
                            }
                            if forced {
                                paint_forced = paint_forced.saturating_add(1);
                            }
                            // ACT-2 reads the wait to an entry's *first* paint; the later passes of a
                            // spread entry are bounded by the budget, not by the deadline.
                            if job.passes == 1 && waited > paint_wait_max {
                                paint_wait_max = waited;
                            }
                        }
                        if job.done() {
                            if job.passes > 1 {
                                paint_spread = paint_spread.saturating_add(1);
                            }
                            scene_job = None;
                            pending_scene = None;
                        }
                    }
                }
                // `VIZ` (§8): once per video frame, the feed reads the album position into one
                // `Reading`, and `Live` hands it to the visualiser scene on screen and the cover pulse,
                // which write the shadow the vblank handler presents. No cell, no commit. This loop
                // supplies only what it alone knows — the frame, the transport, the position, the scene —
                // and times the work on the audio clock (`update_worst=` on the `viz:` row): a bracket an
                // interrupt landed in (a period boundary, or the frame latch moving) is counted, not timed.
                if let Some(viz) = viz_blob.as_ref() {
                    let latch = frame_latch();
                    if let Some(frames) = viz_feed.due(latch) {
                        let entry = audio_cycles_now();
                        let track = album.track(paused_target.unwrap_or(producer.track) as u32);
                        let in_track = position::committed_samples()
                            .saturating_sub(paint.base)
                            .min(track.n_samples.saturating_sub(1));
                        let cover_shown =
                            matches!(scene, surface::SceneId::Art | surface::SceneId::TitleCard)
                                && tilesets.art_image.is_some();
                        viz_update(
                            viz,
                            viz_feed,
                            viz_live,
                            frames,
                            matches!(transport_state(), State::Playing),
                            track.start_sample.saturating_add(in_track),
                            scene,
                            cover_shown,
                        );
                        let exit = audio_cycles_now();
                        viz_feed.cost.note(
                            (exit.0.1 == entry.0.1 && frame_latch() == latch)
                                .then(|| audio_cycles_between(entry, exit)),
                        );
                    }
                }
                // **One commit site per pass** (ALBUM-UI.md §4.2, F6's `commits=`): the clock/bar reader,
                // a scene entry and a focus move all only *apply* cells, and this pass presents them at
                // most once. The scene pass suppresses the chrome refresh — its latch stays due — so a
                // pass never carries two paints.
                let mut rendered = scene_committed;
                // A chrome change reaches the screen through the OBJ range (`CHROME-OBJ`), so it renders
                // nothing here unless a cell was left on the map (`Refresh::bg`). What still commits: a
                // scene paint, a focus move (the ring is on agb's object path), and that fallback.
                let mut refreshed = Refresh { cells: 0, bg: 0 };
                if paint.due() && !scene_committed {
                    paint.sample();
                    idle = 0;
                    // §5.1's rule 2: only the cells that changed, and only when something changed. A
                    // still frame writes nothing and does not commit, which is what keeps the surface off
                    // this loop's critical path (§5.2's cadence rule).
                    refreshed = refresh_surface(
                        &paint,
                        &album,
                        paused_target.unwrap_or(producer.track),
                        transport_state(),
                        panes.focus_item(),
                        &mut *screen,
                        &mut *ui_writes,
                        &mut ui_bg,
                        &tilesets,
                        &mut bar,
                    );
                } else if focus_dirty && !scene_committed {
                    // A focus move lands on the next pass, not on the audio clock (§5.3: a `Nav` is not
                    // period-bound). The clock's tick stays due, so the next latch services it.
                    refreshed = refresh_surface(
                        &paint,
                        &album,
                        paused_target.unwrap_or(producer.track),
                        transport_state(),
                        panes.focus_item(),
                        &mut *screen,
                        &mut *ui_writes,
                        &mut ui_bg,
                        &tilesets,
                        &mut bar,
                    );
                }
                let cells = refreshed.cells;
                rendered |= refreshed.bg != 0;
                // The focus indicator is an OAM entry on agb's path, not a cell: a move writes nothing to
                // the map, so it does not raise `cells` — but it still needs this pass's one present, or
                // the ring would stay where the previous frame drew it (UI-4).
                if focus_dirty && !scene_committed {
                    rendered = true;
                }
                if refreshed.cells != 0 && !rendered {
                    chrome_only = chrome_only.saturating_add(1);
                }
                if rendered {
                    present(&mut ui_bg, &mut gfx, panes.focus_item());
                    commits = commits.saturating_add(1);
                }
                if focus_dirty && rendered && !scene_committed {
                    // The move is on the map now: record what it cost, which is the figure F6 reads
                    // ("a focus move is 1–3 cells + at most one commit"). `focus_dirty` stays set if the
                    // scene pass owned this pass's commit; the next pass draws and records it.
                    focus_dirty = false;
                    focus_cells_max = focus_cells_max.max(cells);
                    if let Some(focus) = panes.focus()
                        && focus_logged < FOCUS_LOG
                    {
                        focus_log[focus_logged] = FocusEvent {
                            frame: frame_latch(),
                            pane: focus.pane,
                            item: focus.item,
                            cells,
                        };
                        focus_logged += 1;
                    }
                }
                // A skip's or an advance's measurement closes as soon as the wire has carried **its own** new
                // track: every open record's own slot is read here, and each resolved one frees its slot, so
                // the scan stops costing the feeder its pass over the DMA slots once nothing is armed. The
                // newest record is not special: a second hand-off can be behind the first (R13's second
                // defect, where resolving only the newest left the earlier one open with `content_at = 0`).
                skips.resolve();
                advances.resolve();
                // One main-loop pass's transport decision, independent of commands: has the fade
                // finished (freeze the chain), is a skip ready to hand off, or has the ramp back returned
                // (Playing again)?
                match critical_section::with(|cs| TRANSPORT.borrow_ref_mut(cs).tick()) {
                    Step::Freeze => {
                        freeze_chain(&mut timers);
                        pauses.frozen(
                            frame_latch(),
                            position::committed_samples(),
                            handoff_gain(),
                            handler_entries(),
                        );
                    }
                    Step::SkipHandOff => {
                        // §4.4's steps 2-6, in one main-loop pass: the hand-off's critical section, the
                        // rest of the cover, the seam call, and the bookkeeping that keeps both ledgers
                        // and the painted position per track.
                        let Some(next) = pending.take() else {
                            agb::println!(
                                "[album-rom] FAIL a transition reached its hand-off with no target track"
                            );
                            halt = Some("skip target");
                            break 'frames;
                        };
                        let auto = pending_auto;
                        pending_auto = false;
                        let hand_off = match transition_hand_off(!auto) {
                            Ok(hand_off) => hand_off,
                            Err(why) => {
                                agb::println!("[album-rom] FAIL the hand-off: {why}");
                                halt = Some("skip hand-off");
                                break 'frames;
                            }
                        };
                        // Step 4: the rest of the cover, one whole chunk per push. Every push is whole
                        // for `take_chunk`'s reason (`push_cover_chunk`).
                        let mut covered = 1;
                        while covered < SKIP_PRIME_CHUNKS {
                            if !push_cover_chunk() {
                                agb::println!(
                                    "[album-rom] FAIL the skip's cover was refused after {covered} chunks"
                                );
                                halt = Some("skip cover");
                                break 'frames;
                            }
                            covered += 1;
                        }
                        let from = producer.track;
                        visits.close(producer.pushed as u32, hand_off.committed);
                        let watch = watch_state(hand_off.watch);
                        if !auto {
                            skips.begin(from, next, pending_at, &hand_off, &watch);
                        } else {
                            advances.begin(from, next, &hand_off, &watch);
                        }
                        // Step 3: the seam call. Its cost is a container parse plus the first frame's
                        // decode, and it is spent behind `SKIP_PRIME_CHUNKS` periods of silence cover.
                        if let Err(error) = producer.open_track(next) {
                            agb::println!(
                                "[album-rom] FAIL the skip to track {next} could not start it: {error}"
                            );
                            halt = Some("skip seam");
                            break 'frames;
                        }
                        // The cover is committed to the session clock (it is handed to the DMA) but it is
                        // not part of any track, so the visit's timeline starts *after* it: that is what
                        // makes §4.4's "0 at a track start" true again with a skip in the run.
                        let base = hand_off
                            .committed
                            .saturating_add(SKIP_PRIME_CHUNKS * CHUNK as u32);
                        visits.begin(next, base);
                        paint.start(assets::TRACKS[next].n_samples as u32, base);
                        idle = 0;
                    }
                    _ => {}
                }
                if transport_state() != State::Playing {
                    idle = 0;
                }
                // A visit's producer finishing is not the album's end: its last samples
                // are still in the ring, and the feeder has to hand them over before the listener has
                // heard the track. So wait for the drain here, then either post the advance through the
                // same transport entry a press uses or stop at the album's last track.
                if producer.frames >= producer.total_frames && transport_state() == State::Playing {
                    if !visit_drained() {
                        // Draining is the feeder's job, not the wedge the bound above is for: the ring
                        // is *emptying*, and no frame is due only because this visit is over.
                        idle = 0;
                    } else if producer.track + 1 == n_tracks {
                        // §1 plays the record start to finish, so there is no wrap here: §5.3's wrap is
                        // the buttons' rule, not the album's.
                        album_end = true;
                        break;
                    } else {
                        // §12.2's admission rule: the ring has just drained, so it has the whole
                        // transition's headroom. The fade is the press path's — the one omission is the
                        // truncate, which the hand-off makes because there is nothing stale left. The
                        // starved baseline is latched here, before the fade spends its period, so the
                        // advance's row counts every period the boundary carried nothing.
                        note_advance_start();
                        match critical_section::with(|cs| TRANSPORT.borrow_ref_mut(cs).skip()) {
                            Step::FadeOut => {
                                pending = Some(producer.track + 1);
                                pending_auto = true;
                            }
                            _ => {
                                agb::println!(
                                    "[album-rom] FAIL a track end could not start its transition"
                                );
                                halt = Some("track end");
                                break 'frames;
                            }
                        }
                        idle = 0;
                    }
                }
                // Only reachable with a full ring and no frame served, i.e. §4.5's leftover time spent
                // waiting for the consumer. Bounded so a wedge fails visibly instead of at the harness
                // timeout.
                idle += 1;
                if idle > WEDGE_PASSES {
                    agb::println!(
                        "[album-rom] FAIL the ring wedged at frame {}; the consumer stopped advancing",
                        producer.frames
                    );
                    halt = Some("ring wedged");
                    break;
                }
                #[cfg(feature = "input-replay")]
                note_pass(frame_latch().wrapping_sub(pass_start));
                // `crash-probe`: sample the stack at the pass end, check the guard
                // (this also covers idle passes that pushed nothing), and tick the
                // 1 Hz state HUD (HARDWARE-CRASH.md §6.2).
                #[cfg(feature = "crash-probe")]
                {
                    crate::probe::sample_sp_main();
                    crate::probe::check_guard();
                    let probe_frame = frame_latch();
                    if crate::probe::hud_due(probe_frame) {
                        crate::probe::tick(
                            scene,
                            transport_state(),
                            pushes,
                            probe_frame,
                            &mut ui_bg,
                            &tilesets,
                            &mut gfx,
                            panes.focus_item(),
                        );
                    }
                }
                passes = passes.saturating_add(1);
                last_pass_frames = frame_latch().wrapping_sub(pass_top);
                if let Some(entry) = pass_clock
                    && transport_state().pass_timeable()
                {
                    // `scene_committed` marks the pass that painted a scene entry, which is the one
                    // class the steady bound does not model — see `Input::note_pass_cycles`.
                    note_pass_cycles(
                        handler_samples(entry, audio_clock())
                            .saturating_mul(geometry::TICKS_PER_SAMPLE),
                        scene_committed,
                    );
                }
            }
            // The loop's own video-frame span, read before the drain serves its last frames: ACT-4's
            // idle duty cycle is this loop's pushes over the frames it ran, not the drain's.
            let loop_video_frames = frame_latch().wrapping_sub(loop_start_frame);
            if halt.is_none() && producer.frames != producer.total_frames {
                agb::println!(
                    "[album-rom] FAIL frame count {} does not match the pin's {}",
                    producer.frames,
                    producer.total_frames
                );
                halt = Some("frame count");
            }
            // Take the last skip's (or advance's) reading before the drain: the wire watch resolves on the
            // new track's first chunk, long before the ring empties, so this is not the drain's business.
            skips.resolve();
            advances.resolve();

            // Belt and braces: `push_one` already sets this in the same critical section as the final
            // push; this covers a producer that stopped on an error path and is idempotent otherwise.
            critical_section::with(|cs| STATS.borrow_ref_mut(cs).finished = true);
            agb::println!("[album-rom] producer finished ({} frames)", producer.frames);

            // ---- drain: whole periods take full chunks, the residue lands as one zero-padded tail, and
            // the ledger advances by real samples only — so `consumed` reaches `pushed` exactly when the
            // last real sample has been handed to the DMA (`product_play_main.rs:1626-1650`). Bounded in
            // periods so a wedged consumer fails visibly rather than at the harness timeout.
            let max_polls = (RING_CHUNKS + 2) as u64 * 8192;
            let mut polls = 0u64;
            let (drained, observed) = loop {
                // The drain spins for the ring's last 1.2 s, so it is a second place a frame is
                // served: the same pair as the loop above, on the same latch comparison. The posted
                // action is taken here too, so an edge that arrived after the producer finished cannot
                // leave the slot occupied when the seam is removed.
                let _ = take_action();
                if paint.due() {
                    paint.sample();
                    // The last ~1.2 s of a track are served here, so the clock and the bar keep moving
                    // through a track's ending instead of freezing one second early. The drain has no
                    // focus moves (nothing dispatches here), so the same one commit site serves it — and,
                    // since `CHROME-OBJ`, only for a cell the OBJ path left on the map.
                    let refreshed = refresh_surface(
                        &paint,
                        &album,
                        producer.track,
                        transport_state(),
                        panes.focus_item(),
                        &mut *screen,
                        &mut *ui_writes,
                        &mut ui_bg,
                        &tilesets,
                        &mut bar,
                    );
                    if refreshed.bg != 0 {
                        present(&mut ui_bg, &mut gfx, panes.focus_item());
                        commits = commits.saturating_add(1);
                    } else if refreshed.cells != 0 {
                        chrome_only = chrome_only.saturating_add(1);
                    }
                }
                let (done, seen) = critical_section::with(|cs| {
                    let feed = FEED.borrow_ref(cs);
                    let stats = STATS.borrow_ref(cs);
                    (
                        feed.consumed() >= feed.pushed(),
                        Observed {
                            pushed: feed.pushed(),
                            consumed: feed.consumed(),
                            underflows: stats.underflows,
                            handler_entries: stats.handler_entries,
                            tail_periods: stats.tail_periods,
                            starved_periods: stats.starved_periods,
                            primes: stats.primes,
                            hw_periods: stats
                                .periods_before
                                .saturating_add(u32::from(stats.last_period)),
                            coalesced: stats.coalesced,
                            late_servicings: stats.late_servicings,
                            max_delay_samples: stats.max_delay_samples,
                            dropped_samples: stats.dropped_samples,
                            cover_samples: stats.cover_samples,
                            content_pushed: stats.content_pushed,
                        },
                    )
                });
                polls += 1;
                if done || polls > max_polls {
                    break (done, seen);
                }
            };
            agb::println!("[album-rom] drain: {} polls", polls);
            if !drained {
                agb::println!("[album-rom] FAIL the drain never finished");
            }
            // Close the open visit **after** the drain: its `end` is the session clock when its audio
            // finished reaching the DMA, and the hand-off ledger below reads each visit's consumed span
            // as `end - base`. Closing it when the producer stopped (as a single-track run could) would
            // leave the last visit's queued span out of its own row.
            visits.close(producer.pushed as u32, position::committed_samples());

            // ---- the seam comes out with the chain, before the timer stop: the handler must not sample
            // into a stopped audio clock, and the counts printed below have to be the run's. The local
            // owns them from here.
            let Some(taken) = critical_section::with(|cs| INPUT.borrow_ref_mut(cs).take()) else {
                refuse(&mut gfx, "the input seam was never installed");
            };
            input = taken;

            // ---- silence and teardown, in the order the harness settled on
            // (`product_play_main.rs:1844-1846`): the timer chain first (through the handle this
            // function still holds), then the sound hardware.
            timers.timer1.set_interrupt(false).set_enabled(false);
            timers.timer0.set_enabled(false);
            timers.timer2.set_enabled(false);
            teardown_audio();

            let Observed {
                pushed,
                consumed,
                underflows,
                handler_entries,
                tail_periods: tails,
                starved_periods: starved,
                primes,
                hw_periods,
                coalesced,
                late_servicings: late,
                max_delay_samples: late_max,
                dropped_samples: dropped,
                cover_samples: cover,
                content_pushed: content,
            } = observed;
            // The per-track ledger, one row per visit: what the run actually did with each track. This is
            // what makes "the album played track by track" visible per track rather than
            // as one total, and its `pushed` column is the figure the content proof and the run's
            // arithmetic below are stated on.
            let visits_pushed = visits.pushed_total();
            for (index, visit) in visits.list().iter().enumerate() {
                let pin = &assets::TRACKS[visit.track];
                agb::println!(
                    "[album-rom] feed: visit={} track={} \"{}\" pushed={} of {} samples base={} end={} [{}]",
                    index + 1,
                    visit.track,
                    album.track(visit.track as u32).title,
                    visit.pushed,
                    pin.n_samples,
                    visit.base,
                    visit.end,
                    if visit.pushed <= pin.n_samples {
                        "ok"
                    } else {
                        "OVER-PUSHED"
                    }
                );
            }
            // The ring's arithmetic, in the terms a skip adds. Every pushed sample is either track content
            // or the skip's silence cover, so those two must add up to the producer's frontier exactly;
            // and after the final drain every pushed sample has been taken except the ones a truncate
            // stepped over, so `consumed == pushed` and `taken == pushed - dropped`. The per-track sum is
            // checked against the ring-wide counter so the two bookkeepings cannot part.
            let visits_ok = visits_pushed == content;
            agb::println!(
                "[album-rom] feed: pushed={} content={} cover={} consumed={} dropped={} taken={} frames={}/{} underflows={} handler_entries={} tails={} primes={} visits={} [{}]",
                pushed,
                content,
                cover,
                consumed,
                dropped,
                pushed.saturating_sub(dropped as usize),
                producer.frames,
                producer.total_frames,
                underflows,
                handler_entries,
                tails,
                primes,
                visits.len,
                if visits_ok { "MATCH" } else { "MISMATCH" }
            );
            // The census, not a verdict (R13): the sums above are running totals over every visit, so a
            // session with more visits than the log holds still closes them. `printed` is also the content
            // proof's work list, so this is how the log says how much the proof could have covered.
            agb::println!(
                "[album-rom] visits: occurred={} printed={} (VISIT_LOG={} bounds the print log and the proof's work list, not the sums)",
                visits.len + visits.overflow as usize,
                visits.len,
                VISIT_LOG
            );
            if visits_pushed != content {
                agb::println!(
                    "[album-rom] FAIL the per-track ledger disagrees with the ring's: visits sum {} vs content {}",
                    visits_pushed,
                    content
                );
            }
            // D5's one-line statement of the traversal: how many visits, which track it stopped on, and
            // whether that was the album's last. `NOT_REACHED` is the honest reading of a run that
            // stopped for a halt or a frame-count mismatch, so a short run cannot read as an album end.
            let last_track = visits.last_track;
            agb::println!(
                "[album-rom] traversal: visits={} last_track={} end={}",
                visits.len,
                last_track,
                if album_end {
                    "ALBUM_END"
                } else {
                    "NOT_REACHED"
                }
            );
            // The hand-off ledger, restated for a run that visits tracks, can skip, and advances at a
            // track's end: a chunk reaches the DMA either through the feeder (a handler entry) or
            // through the main loop's prime (the boot one, and one per resume). Per visit, the content
            // that actually reached the DMA is `end - base` — both are session-clock readings, and the
            // cover between two visits is committed but belongs to neither — and that span is handed
            // over in whole chunks plus at most one classified tail, so it needs `ceil(span / chunk)`
            // hand-offs. Add the cover's own whole chunks and the periods that carried nothing (a
            // track end's fade is starved with `finished` set: not an underflow, but a hand-off the DMA
            // was re-armed on). `handler_entries` alone would look short by one per resume and long by
            // one per truncated queue, which is the shape of a dishonest comparison.
            //
            // The per-visit half of it is the running total `Visits::close` keeps, not a sum over the rows
            // the log could hold: a visit past `VISIT_LOG` still hands its chunks over. One divide per
            // visit, computed at its close and never on the audio path.
            let expected_hand_offs = cover as usize / CHUNK + visits.hand_offs + starved as usize;
            let hand_offs = handler_entries as usize + primes as usize;
            let hand_offs_ok = hand_offs == expected_hand_offs;
            agb::println!(
                "[album-rom] handoffs: handler_entries+primes={} expected={} [{}]",
                hand_offs,
                expected_hand_offs,
                if hand_offs_ok { "MATCH" } else { "MISMATCH" }
            );
            if !hand_offs_ok {
                agb::println!(
                    "[album-rom] FAIL the hand-off ledger is short: {} chunks reached the DMA, {} were expected",
                    hand_offs,
                    expected_hand_offs
                );
            }
            // The audit, in the units it is measured in: `late_max` is in **samples** (timer1's counter
            // is a sample counter), the grace is 16 of them and one period is `CHUNK` of them. Printed
            // so a regression has numbers to diff instead of a claim. `late_max` is the worst *late*
            // lateness, so `late=0 late_max=0` reads "nothing exceeded the grace", not "the worst
            // service was on time": a re-arm inside the grace is harmless and is not recorded, which is
            // the reference's choice (`product_play_main.rs:407-412`, `:793-799`).
            agb::println!(
                "[album-rom] audit: hw_periods={} coalesced={} late={} late_max={} samples grace={}",
                hw_periods,
                coalesced,
                late,
                late_max,
                REARM_GRACE_SAMPLES
            );
            // The scene summary, printed only with the audio stopped (see the note at the
            // loop's state): which scenes `Select` walked, and how many times. `implemented` and
            // `declared` are the registry's own counts, so the line is attributable to a spec.
            agb::println!(
                "[album-rom] scene: last={} changes={} implemented={} declared={} (printed after the drain; a print in the loop is a semihosting trap)",
                last_scene.id(),
                scene_changes,
                surface::SceneId::IMPLEMENTED.len(),
                layout::SCENES.len()
            );
            // `VIZ` (§8): stop presenting before anything else takes the screen, then say what ran. The
            // feed's counts and cost are the main loop's; `presents`/`kicks` are the vblank half's. AP-6's gate
            // reads this row beside the feed ledger and the handler's worst bracket.
            let (viz_presents, viz_kicks) = album_player::viz::arm::stop();
            // `CHROME-OBJ` (§5.7, §11 note (5)): stop presenting the chrome's range too, then say what the
            // OBJ path carried. `chrome_only=` is the passes whose chrome changed and that took no commit —
            // each was a main-loop commit and its VBlank wait before this path existed; `deferred=` is
            // ruling 2's witness (vblanks that found the shadow mid-write and waited one frame rather than
            // tearing an entry), the number that decides whether a per-frame consumer needs a second buffer;
            // `bg=` is the writes the OBJ path could not take (0 on the product variant, and each would have
            // forced a commit). The row passes when nothing fell back to the map and a changed range was
            // presented at least once.
            let obj_shown = album_player::chrome_obj::arm::shown();
            let obj = album_player::chrome_obj::arm::stop();
            let obj_ok = obj.bg == 0 && (chrome_only == 0 || obj.presents > 0);
            // SAFETY: the handler stopped presenting at `stop` above, so this read has no writer.
            let timing = unsafe { &*core::ptr::addr_of!(OBJ_PRESENT_TIMING) };
            // Ruling 3's A/B term: the present's own cost to the cycle, in the region the shadow is in.
            agb::println!(
                "[album-rom] obj: present cost shadow_in={} timed={} preempted={} worst={}c mean={}c (one DMA3 of {} words)",
                album_player::chrome_obj::arm::SHADOW_REGION,
                timing.timed,
                timing.preempted,
                timing.worst,
                if timing.timed == 0 {
                    0
                } else {
                    (timing.sum / u64::from(timing.timed)) as u32
                },
                album_player::chrome_obj::BYTES / 4
            );
            agb::println!(
                "[album-rom] obj: present chrome_only={} commits={} presents={} deferred={} republishes={} batches={} entries={} max_entries={} shown={} bg={} shadow={}B range={}..{} [{}]",
                chrome_only,
                commits,
                obj.presents,
                obj.deferred,
                obj.republishes,
                obj.batches,
                obj.entries,
                obj.max_entries,
                obj_shown,
                obj.bg,
                album_player::chrome_obj::BYTES,
                layout::OBJ_ENTRY_FIRST,
                layout::OBJ_ENTRY_LIMIT,
                if obj_ok { "PASS" } else { "FAIL" }
            );
            let (backdrop_shown, backdrop_toggles) = album_player::viz::arm::backdrop_state();
            match &viz_data {
                Ok(Some(blob)) => agb::println!(
                    "[album-rom] viz: on cover_pulse={} ticks={} loud={} beat={} updates={} onsets={} kicks={} presents={} max_level={} update_worst={}c update_mean={}c preempted={} period={}c backdrop={} shown={} backdrop_toggles={}",
                    album_player::viz::STYLE.cover_pulse.name(),
                    blob.n_ticks(),
                    blob.has_loud(),
                    blob.has_beat(),
                    viz_feed.updates,
                    viz_feed.onsets,
                    viz_kicks,
                    viz_presents,
                    viz_feed.max_level,
                    viz_feed.cost.worst,
                    viz_feed.cost.mean(),
                    viz_feed.cost.preempted,
                    PERIOD_CYCLES,
                    assets::BACKDROP_NAME,
                    backdrop_shown,
                    backdrop_toggles
                ),
                Ok(None) => agb::println!("[album-rom] viz: off (the album has no [viz])"),
                Err(refusal) => agb::println!("[album-rom] viz: refused ({refusal})"),
            }
            // The backdrop's baked choices, on a row of their own: the `viz:` row above is at the
            // 256-character print limit, and a key added there truncates the terms the gate reads.
            if album_player::viz::BACKDROP {
                let style = album_player::viz::STYLE;
                agb::println!(
                    "[album-rom] viz: backdrop motion={} speed={} pulse={}",
                    style.backdrop_motion.name(),
                    style.backdrop_speed.name(),
                    style.backdrop_pulse.name()
                );
            }
            // UI-1d-b's witness: the focus the run actually walked, what each move cost, and how many
            // passes presented. §8.1's F6/F7 read this row; `cells=` is the "1–3 cells" figure, and
            // `commits=` is the one-commit-site invariant's own total.
            agb::println!(
                "[album-rom] focus: moves={} printed={} commits={} max_cells={} entries={} limit={}",
                focus_moves,
                focus_logged,
                commits,
                focus_cells_max,
                if focus_moves > 0 { 1 } else { 0 },
                FOCUS_LOG
            );
            for event in &focus_log[..focus_logged] {
                agb::println!(
                    "[album-rom] focus: frame={} pane={} item={} cells={}",
                    event.frame,
                    pane_name(event.pane),
                    event.item,
                    event.cells
                );
            }
            // §9.3's witness, in the same place as the other display ledgers, and in both directions: what
            // the rule forbids (`max_per_second=` is clause 1 as a number — the largest number of moves of
            // the bar's own rate any one displayed second carried) and what it exists to keep true
            // (`fills=`/`ends_short=` — every visit of a track with a second in it ended with the bar at its
            // end cell). `moves=` is the anti-freeze control a cap could otherwise hide behind, and
            // `final_cell=` is what the last published frame showed.
            agb::println!(
                "[album-rom] bar: moves={} max_per_second={} fills={} ends_short={} final_cell={} [{}]",
                bar.moves,
                bar.max_per_second,
                bar.fills,
                bar.ends_short,
                bar.final_cell,
                if bar.within_terms() { "PASS" } else { "FAIL" }
            );
            if !bar.capped_ok() {
                agb::println!(
                    "[album-rom] FAIL one displayed second carried {} bar moves — ALBUM-UI.md §9.3 caps the published cell at one per second, whatever the track's length",
                    bar.max_per_second
                );
            }
            if bar.ends_short != 0 {
                agb::println!(
                    "[album-rom] FAIL {} visits of a track of a second or more ended short of the end of the bar — the bar tracks the song and is full when the track ends (ALBUM-UI.md §9.3)",
                    bar.ends_short
                );
            }
            // UI-5's witness (ALBUM-UI.md §9.2's ACT-1..4), in this run's own numbers. `mixed_over=` is
            // ACT-1 (a pass that pushed a frame *and* wrote more than the budget — structurally 0 because
            // the budget is clamped on a pushed pass, and printed so a regression that removed the clamp
            // is visible); `wait_max <= deadline` is ACT-2; `pushes / video_frames` is ACT-4's idle duty
            // cycle; `spread=` is ACT-3's witness when a shallow ring forces an entry across passes.
            agb::println!(
                "[album-rom] paint: passes={} pushes={} video_frames={} paint_passes={} pushes_with_paint={} max_cells={} budget={} wait_max={} deadline={} spread={} forced={} mixed_over={} [{}]",
                passes,
                pushes,
                loop_video_frames,
                paint_passes,
                pushes_with_paint,
                paint_max_cells,
                surface::PAINT_CELLS_PER_PASS,
                paint_wait_max,
                PAINT_DEADLINE_FRAMES,
                paint_spread,
                paint_forced,
                paint_mixed_over,
                if paint_mixed_over == 0 && paint_wait_max <= PAINT_DEADLINE_FRAMES {
                    "PASS"
                } else {
                    "FAIL"
                }
            );
            // The skip rows' take→hand-off bound is this run's own: the worst main-loop pass it measured,
            // in feeder periods, plus the deferral (`take_to_handoff_bound`). A cart's slower pass raises
            // the bound instead of failing a correct run (R13).
            let hand_off_bound = take_to_handoff_bound(input.pass_periods());
            // The pause rows' action→freeze bound is the same run's measurement (`pause_to_freeze_bound`):
            // the deferral's own period count, one period of boundary alignment, and one more pass — a
            // pause's transition is performed by the main loop rather than by the period ISR, so the loop's
            // next turn lies inside this leg. The ROM has recorded `fade_periods` since the pause landed and
            // compared it to nothing: §4.4's fourth leg, and the one left unbounded.
            let pause_freeze_bound = pause_to_freeze_bound(input.pass_periods());
            // The refill route's counterpart for the resume rows. The refill is `PREFILL_FRAMES` producer frames of
            // decode, and the loop takes one of them per pass, so the wait costs that many of *this run's*
            // passes: the same pass ceiling the `reaction` term gates against, in frames, plus the boundary
            // allowance every other leg of §4.4's chain is allowed (`MAX_BOUNDARY_FRAMES`, derived from the
            // period and the vblank — not chosen). `resume_to_audio_bound` carries the argument; the number
            // is not a constant because a cart's pass is not this emulator's (R13).
            //
            // `None` on the shipped arm: that arm measures no pass (`producer_max_cycles` is the replay
            // arm's, and a shipped run has no scripted press to time), so the rows print
            // `bound=not measured on this arm` and `record_ok` keeps only the structural terms — the same
            // honesty `reaction`'s `SKIPPED` reaches on that arm.
            #[cfg(feature = "input-replay")]
            let resume_bound: Option<u32> = Some(resume_to_audio_bound(
                frames_of(pass_bound_cycles(input.producer_max_cycles)),
                MAX_BOUNDARY_FRAMES,
            ));
            #[cfg(not(feature = "input-replay"))]
            let resume_bound: Option<u32> = None;

            // ---- the input seam's end-of-run lines The counts are
            // what a gate reads: a REPLAY build's script has a known number of edges and repeats, and a
            // HARDWARE build's `presses=0` is the honest reading of a headless run rather than a failure.
            // Which source it was is in the line, always.
            #[cfg(not(feature = "input-replay"))]
            input.report("HARDWARE (REG_KEYINPUT) — no physical press was observed by this run");
            #[cfg(feature = "input-replay")]
            input.report(&format!(
                "REPLAY ({} entries, {} edges delivered) — scripted, not a physical press",
                input.source.entries(),
                input.source.edges()
            ));

            // ---- §4.4's pause ledger : the pairs, and the one line each that says the
            // position did not move. Printed here, after the teardown, for the reason the key edges are:
            // `agb::println!` is a semihosting trap and the record is filled on the audio path.
            pauses.report(pause_freeze_bound, resume_bound);

            // ---- §4.4's skip ledger: one row per skip, in the probe's own units, so these
            // lines can be read against its table ("The deep arm": `to_new = prime + 1`, and 5 periods at
            // prime 4 is 171 ms of silence). Printed after the teardown for the same reason every other
            // record is: `agb::println!` is a semihosting trap and the rows are filled on the audio path.
            skips.report(hand_off_bound);

            // ---- the listener's whole wait, term by term and then summed. The reaction line above prints
            // the audio clock's phase at detection and the ISR seam's two frame legs; the skip rows print
            // the two period legs. None of them is the press→audible number on its own, and reading any
            // one of them as it is what made the earlier "≤ 3 video frames" claim: the physical floor is
            // the debounce frame, plus one producer frame of decode the take cannot interrupt, plus the
            // period boundary the transition cannot straddle, plus the cover. This line is the sum of the
            // worst of each term, not the worst of the sum — it is an upper bound, and it is what a
            // listener's worst press actually costs.
            #[cfg(feature = "input-replay")]
            {
                let (worst_hand_off, worst_audible) = skips.worst_legs();
                let seam_frames = input.detect_max + input.take_max;
                // One u64 divide in the report path, after the teardown, never on a measured path.
                let cycles = u64::from(seam_frames) * u64::from(VIDEO_PERIOD_CYCLES)
                    + u64::from(worst_hand_off + worst_audible) * u64::from(PERIOD_CYCLES);
                agb::println!(
                    "[album-rom] latency: press→detect={}f + detect→take={}f + take→hand-off={}p + hand-off→audible={}p (cover) = press→audible {} frames = {} ms (worst per term; gated by reaction + skip rows; +the new track's own head_silence if it opens silent)",
                    input.detect_max,
                    input.take_max,
                    worst_hand_off,
                    worst_audible,
                    cycles / u64::from(VIDEO_PERIOD_CYCLES),
                    cycles * 1_000 / 16_777_216
                );
            }

            // ---- the track boundaries : one row per auto-advance, read off the same wire
            // watch a skip's row is, with the boundary's audible gap in periods, samples and ms. This is
            // the derived form of Q4's ruling — the lossless path has inter-track gaps and says so.
            advances.report();

            // ---- the session clock (§10.4), printed where the ledger it mirrors was printed. The
            // equality is structural — the clock is incremented by exactly what `take_chunk` returned —
            // so a MISMATCH means the increment and the ledger have come apart, which is why it is part
            // of the verdict rather than a remark.
            let committed = position::committed_samples();
            // The **last visit's** own base and track, from the running fields rather than the last row:
            // a session past `VISIT_LOG` has no row for it, and reading row 24 as "the last visit" made
            // both this comparison and `last_played` depend on the log's depth (R13's suspect (b) in its
            // last hiding place).
            let last_total = assets::TRACKS[last_track].n_samples;
            let painted =
                position::paint_position(committed.saturating_sub(visits.base), last_total);
            // The arithmetic the session clock owes once a skip can truncate: the clock is incremented by
            // exactly what `take_chunk` returned, `consumed` by that *plus* what a truncate stepped over,
            // so `consumed == committed + dropped` is the identity — and `taken == committed` says the
            // clock saw every sample the DMA was given and nothing else.
            let position_ok = committed.saturating_add(dropped) == consumed as u32
                && painted == last_total
                && paint.frames <= input.seam_sampled()
                && paint.regressions == 0;
            agb::println!(
                "[album-rom] position: committed={} dropped={} ledger={} lead={} paint={}/{} of track {} frames={} of {} regressions={} [{}]",
                committed,
                dropped,
                consumed,
                position::LEAD_SAMPLES,
                painted,
                last_total,
                last_track,
                paint.frames,
                input.seam_sampled(),
                paint.regressions,
                if position_ok { "MATCH" } else { "MISMATCH" }
            );
            if !position_ok {
                agb::println!(
                    "[album-rom] FAIL the session clock, the ring ledger and the per-frame position reads disagree — one increment per committed period and no regression in what was painted is the contract"
                );
            }

            // At most one tail period per visit: a skip truncates the queued span instead of draining
            // it, and a track end drains it, so each visit can leave at most its own residue. The latter
            // is why the bound is the visit count and not 1 any more.
            let last_played = visits.last_pushed == assets::TRACKS[last_track].n_samples;
            let ledger_ok = pushed == content as usize + cover as usize
                && consumed == pushed
                && producer.frames == producer.total_frames
                && last_played
                && underflows == 0
                && tails as usize <= visits.len
                && halt.is_none()
                && pushed != 0
                && position_ok
                && visits_ok;
            // The audit is part of the verdict, not supporting evidence (`product_play_main.rs:1865-1894`):
            // a coalesced overflow is a full-buffer replay, a late service is a mid-waveform splice, and
            // both are exactly what `product-play.gba` refuses — so this image's PASS cannot be weaker
            // than that one's.
            let audit_ok = coalesced == 0 && late == 0;
            // The frame loop's own term: every sample serves exactly one video frame, and the worst gap
            // is one frame — the sample is the vblank handler's (the vblank handler). Its numbers are printed by
            // `Input::report` above, beside this gate's limit.
            let cadence_ok = input.cadence_ok();
            // The two terms this step is accepted or rejected on: the handler's measured cost against
            // the sound FIFO's re-arm grace, and — on the REPLAY arm, the only one where an edge's
            // scripted frame is known — the reaction's two latencies. Both are printed by
            // `Input::report` with their limits.
            let handler_ok = input.handler_ok();
            #[cfg(feature = "input-replay")]
            let reaction_ok: Option<bool> = Some(input.reaction_ok());
            #[cfg(not(feature = "input-replay"))]
            let reaction_ok: Option<bool> = None;
            if !ledger_ok {
                // Name the terms: `ledger_ok` is an AND of ten, and a single "short" sentence sent the
                // 2026-12-07 investigation after the sample ledger when only the position term had failed.
                agb::println!(
                    "[album-rom] FAIL the ledger — the verdict cannot pass (pushed={} consumed={} frames={} last_played={} underflows={} tails={} halt={} nonempty={} position={} visits={})",
                    pushed == content as usize + cover as usize,
                    consumed == pushed,
                    producer.frames == producer.total_frames,
                    last_played,
                    underflows == 0,
                    tails as usize <= visits.len,
                    halt.is_none(),
                    pushed != 0,
                    position_ok,
                    visits_ok
                );
            }
            if !audit_ok {
                agb::println!(
                    "[album-rom] FAIL the period audit: coalesced={} late={} late_max={} samples (grace {}) — the DMA replayed or spliced",
                    coalesced,
                    late,
                    late_max,
                    REARM_GRACE_SAMPLES
                );
            }

            // ---- the two content proofs (feature `deep-audit`), after the audio and over a cold
            // restart of the gate track (see `Producer::proof`); the pins are the bake's, not this run's
            // own output. The counter is restarted here so the proof's own cost is measured: it is off
            // the audio deadline, which is why it is a second pass at all. Without the feature the terms
            // are `None` — *SKIPPED*, and named as such in the verdict rather than quietly `true`.
            #[cfg(feature = "deep-audit")]
            let (pcm_ok, fifo_ok, proof_tracks) = {
                let mut proof_clock = CycleCounter::start(&mut timers);
                let visits: Vec<usize> = visits.list().iter().map(|visit| visit.track).collect();
                let proof = producer.proof(&mut proof_clock, &*visits);
                proof_clock.stop();
                drop(proof_clock);
                (
                    Some(proof.pcm_ok),
                    Some(proof.fifo_ok),
                    Some((proof.folded, proof.skipped)),
                )
            };
            #[cfg(not(feature = "deep-audit"))]
            let (pcm_ok, fifo_ok, _proof_tracks): (
                Option<bool>,
                Option<bool>,
                Option<(u32, u32)>,
            ) = (None, None, None);

            // ---- the asset audit (feature `deep-audit`): the O(asset-region) fold, moved off the
            // pre-audio path in ALBM1 v2. Boot verifies the structure fold and each track's bounded
            // tripwire; this is the fold that still covers every byte, and after the audio nothing is
            // waiting on it. Measured, because its whole reason for moving is its cost.
            #[cfg(feature = "deep-audit")]
            let assets_ok: Option<bool> = {
                let mut audit_clock = CycleCounter::start(&mut timers);
                let assets = album.verify_assets();
                let audit_cycles = audit_clock.read();
                audit_clock.stop();
                drop(audit_clock);
                agb::println!(
                    "[album-rom] audit: assets={audit_cycles}c [{}]",
                    if assets.is_ok() { "MATCH" } else { "MISMATCH" }
                );
                if let Err(refusal) = assets {
                    agb::println!("[album-rom] FAIL the asset fold refuses: {refusal}");
                }
                Some(assets.is_ok())
            };
            #[cfg(not(feature = "deep-audit"))]
            let assets_ok: Option<bool> = None;

            // A pause is part of the verdict on every arm, not a remark: every pair must have frozen at
            // gain 0 and resumed on the sample it stopped on, its fade must have reached silence inside the
            // bound this run's own pass measurement supports, and the hand-off ledger must add up
            // (`handler_entries + primes`). On the HARDWARE arm `pairs=0` is the honest reading of a
            // headless run — nothing pressed a key — and the term is trivially true, exactly as
            // `presses=0` is.
            let pauses_ok = pauses.ok(pause_freeze_bound, resume_bound);
            // §4.4's skip, measured per skip rather than asserted: every skip must reach its new track in
            // `SKIP_PRIME_CHUNKS + 1` periods with no stale audio after it and no underflow booked, exactly
            // as `Skips::report` prints. On the shipped HARDWARE arm `skips=0` is the honest reading of a
            // headless run and the term is trivially true, the same way `presses=0` is.
            let skips_ok = skips.ok(hand_off_bound);
            // The track boundaries, checked per advance rather than assumed from `visits >= 2`: every
            // advance must reach the new track's first chunk at `SKIP_PRIME_CHUNKS + 1` periods with no
            // stale audio after the mark and no underflow booked, exactly as `Advances::report` prints.
            let advances_ok = advances.ok();
            // The verdict's terms, in `text::TERMS`'s order — the first false one is drawn beside
            // `FAILED`, because a cartridge that says only `FAILED` leaves the one person who can
            // reproduce the bug with no term to report (R13). One list feeds both the screen and the
            // log's `(ledger=, …)` line, so they cannot name different terms.
            let terms = [
                ledger_ok,
                audit_ok,
                hand_offs_ok,
                pauses_ok,
                skips_ok,
                advances_ok,
                cadence_ok,
                handler_ok,
                term_ok(reaction_ok),
                term_ok(pcm_ok),
                term_ok(fifo_ok),
                term_ok(assets_ok),
            ];
            let first_false = text::TERMS
                .iter()
                .copied()
                .zip(terms)
                .find(|&(_, ok)| !ok)
                .map(|(name, _)| name);
            let pass = first_false.is_none();
            // A run that reached its verdict while frozen says so: the screen must not omit the state
            // the run ended in. This is a suffix, not a term — `PAUSE` already names the pause ledger's
            // own failure — and it never changes what a press inside a fade means.
            let paused = transport_state() == State::Paused;
            let mut words = match first_false {
                Some(term) => format!("{} {term}", text::FAILED),
                None => format!("{}", text::PASSED),
            };
            if paused {
                words.push(' ');
                words.push_str(text::PAUSED);
            }
            let (word, backdrop, screen) = if pass {
                (text::PASSED, COLOR_PASS, "BLUE")
            } else {
                (text::FAILED, COLOR_FAIL, "RED")
            };
            // ---- `END` (ALBUM-UI.md §7.5). Under `at_end = "restart"` a session that reached the album's
            // natural end is never shown its verdict: the line goes to the log, where an emulator run can
            // read it, and the cart goes back to the boot screen. A halt is the one failure that takes the
            // screen, because there is no safe state to return to. The REPLAY arm ends on the verdict after
            // its script's last session, so a headless run terminates.
            #[cfg(feature = "input-replay")]
            let last_session = session >= REPLAY_SESSIONS;
            #[cfg(not(feature = "input-replay"))]
            let last_session = false;
            if assets::AT_END_RESTART && album_end && halt.is_none() && !last_session {
                agb::println!(
                    "[album-rom] end: session={} verdict {} — logged, not shown (at_end=restart); back to the boot screen",
                    session,
                    words
                );
                reset_session();
                continue 'session;
            }
            // The verdict is a full-screen takeover, and §5.2 makes that legal only because the audio path
            // has stopped. Give the display back first, so the takeover owns the frame it commits rather
            // than painting over the three backgrounds it left enabled.
            drop(ui_bg);
            text::show(&mut gfx, &words, backdrop);
            // `stack-probe`: the whole-run minima beside the verdict — the line
            // `album-stack-gate` reads and bounds (PV-13, #238).
            #[cfg(all(feature = "stack-probe", feature = "backend-uli2", target_arch = "arm"))]
            stack_probe_line("verdict");
            // The audited image's line names what is on screen, not only a hue: "screen BLUE" alone was a
            // promise the caller could not check, since violet against blue is exactly the pair they
            // cannot separate. The unaudited one may not borrow any promise that content was checked: it
            // names the five terms and the feature that is missing, which is the whole difference between
            // the two artifacts.
            #[cfg(feature = "deep-audit")]
            agb::println!(
                "[album-rom] verdict {} — screen {} \"{}\" (ledger={}, audit={}, handoffs={}, pause={}, skip={}, advance={}, cadence={}, isr={}, reaction={}, pcm={}, fifo={}, assets={}, proof_tracks={}/{})",
                word,
                screen,
                words,
                ledger_ok,
                audit_ok,
                hand_offs_ok,
                pauses_ok,
                skips_ok,
                advances_ok,
                cadence_ok,
                handler_ok,
                term_name(reaction_ok),
                term_name(pcm_ok),
                term_name(fifo_ok),
                term_name(assets_ok),
                proof_tracks.map(|(folded, _)| folded).unwrap_or(0),
                proof_tracks
                    .map(|(folded, skipped)| folded + skipped)
                    .unwrap_or(0)
            );
            #[cfg(not(feature = "deep-audit"))]
            agb::println!(
                "[album-rom] verdict {} — screen {} \"{}\" (ledger={}, audit={}, handoffs={}, pause={}, skip={}, advance={}, cadence={}, isr={}, reaction={}, pcm={}, fifo={}, assets={} — built without deep-audit)",
                word,
                screen,
                words,
                ledger_ok,
                audit_ok,
                hand_offs_ok,
                pauses_ok,
                skips_ok,
                advances_ok,
                cadence_ok,
                handler_ok,
                term_name(reaction_ok),
                term_name(pcm_ok),
                term_name(fifo_ok),
                term_name(assets_ok)
            );

            // Held for as long as the cart is on: one present of the word on its backdrop, then `loop {}`
            // with nothing shown into any later frame — a second commit would repaint the backdrop alone
            // (`text`'s one-shot contract). Everything is already down at this point, so there is no
            // deadline left to protect and nothing armed that could starve audio.
            loop {}
        }
    }
}

/// Host-build stub (the same dual-target pattern the other ROM files use), so a host `cargo test`
/// of this crate can build the bin at all.
#[cfg(not(target_arch = "arm"))]
fn main() {}
