//! tts_bench ROM — the TTS feasibility measurement vehicle.
//!
//! PURPOSE (AUDIOBOOK-PLAYER.md §0): measure whether a TTS engine can synthesize
//! speech fast enough to keep a playback buffer fed, in real time, on the GBA's
//! 16.78 MHz ARM7TDMI CPU.
//!
//! **Scaffold status**: no TTS engine is integrated yet. This ROM is a stub that
//! will be replaced once an engine is chosen. The structure follows uli_bench /
//! opus_spike patterns:
//!
//! 1. Boot and initialize the audio chain at the backend's declared rate
//! 2. Synthesize a fixed corpus through the TTS seam
//! 3. Time the synthesis inside IRQ-off windows using `gba_audio_hw::CycleCounter`
//! 4. Compute RTF = cycles / (samples × ticks_per_sample), target ≤ 1.0
//! 5. Print verdict and loop forever (mgba-test-runner kills on timeout)
//!
//! **Sample rate**: nothing here decodes a fixed format, so no stream dictates the
//! chain's rate — it is a free variable and one of the knobs available for fitting an
//! engine's compute budget. [`tts_bench::rate::RATE_HZ`] declares 16,384 Hz purely so
//! this ROM builds and boots; configure it per engine once measured.
//!
//! **Hardware**: the register map, sound enable and timer-chain arming are
//! `crates/gba-audio-hw`'s, not transcribed here. So is [`CycleCounter`] — the
//! free-running 32-bit cycle counter on timer0/timer1 that times the synthesis.
//! Note it borrows timer0/1, which are *also* the audio chain's timers: the
//! counter must be dropped before `arm_audio_chain` reprograms that pair, and the
//! type system enforces that by making both borrow the same `AllTimers`.
//!
//! **Measurement discipline** (from uli_bench / opus_spike):
//! - Empty-window calibration first: measure harness overhead, subtract from raw
//! - IRQs off inside every window (agb's critical_section)
//! - No division on the measured path: report sum + count, derive mean host-side
//! - Wrap is loud: a window that wraps the 32-bit composite fails the verdict

#![cfg_attr(target_arch = "arm", no_std)]
#![cfg_attr(target_arch = "arm", no_main)]

#[cfg(target_arch = "arm")]
extern crate alloc;

#[cfg(target_arch = "arm")]
mod rom {
    use agb::display::Rgb;
    use agb::external::critical_section::{self, Mutex};
    use agb::interrupt::{Interrupt, add_interrupt_handler};
    use core::cell::RefCell;
    use gba_audio_hw::{
        AudioChain, CycleCounter, arm_audio_chain, clear_timer1_if, enable_sound, rearm_dma,
        teardown_audio,
    };
    use gba_playback::checksum::Fnv1a64;
    use gba_playback::playback::{Chunk, RingFeed, fifo_byte};
    use tts_bench::audio_hash::hash_samples_i16le;
    use tts_bench::probe::{Backend, TtsSource};
    use tts_bench::rate;
    use tts_bench::seam::{self, FeederAction, FeederState, SeamLedger};
    use tts_bench::split;
    use tts_bench::stats::{SynthCost, cycles_between};
    use tts_bench::{RING_SAMPLES, word_offered};

    // --- Backend selection (#303) ---------------------------------------------
    //
    // The active backend is chosen at build time via Cargo features; exactly one
    // must be on. `tts_bench::probe` refuses to compile with none selected, so an
    // unconfigured build fails at compile time rather than silently running the
    // stub and printing PASS. Two or more selected is caught here by name.
    //
    // To add an engine: declare its feature in Cargo.toml, implement `Backend`
    // for it (a `NAME` and a source constructor) beside its `TtsSource` impl,
    // list the feature in the guard's `any(..)` in probe.rs, and build with
    // `--features backend-<name>` (the Makefile's `TTS_BACKEND=<name>` does this).
    // The measurement harness below is identical across backends — only the
    // concrete source type changes — so every engine is measured on the same
    // corpus, walk and timing discipline.

    #[cfg(feature = "backend-glottis")]
    use tts_bench::probe::GlottisBackend as ActiveBackend;
    #[cfg(all(feature = "backend-sam", not(feature = "backend-sam-streaming")))]
    use tts_bench::probe::SamBackend as ActiveBackend;
    #[cfg(feature = "backend-sam-streaming")]
    use tts_bench::probe::SamStreamingBackend as ActiveBackend;
    #[cfg(not(any(
        feature = "backend-glottis",
        feature = "backend-sam",
        feature = "backend-mbrola"
    )))]
    use tts_bench::probe::StubBackend as ActiveBackend;

    // Exactly one backend: if two engine features are somehow on together, the
    // build fails here naming both, rather than picking one silently.
    #[cfg(all(feature = "backend-glottis", feature = "backend-mbrola"))]
    compile_error!(
        "tts_bench: backend-glottis and backend-mbrola are mutually exclusive; select exactly one backend (issue #303)"
    );
    #[cfg(all(feature = "backend-glottis", feature = "backend-sam"))]
    compile_error!(
        "tts_bench: backend-glottis and backend-sam are mutually exclusive; select exactly one backend"
    );

    /// Ring capacity and the offer rule live in the lib (`tts_bench::
    /// RING_SAMPLES`, `word_offered`) so the host witness applies the exact
    /// same refusal; the history of the value is on the lib constant.

    /// Batch size for pull_frame calls. Small enough to exercise incremental draining,
    /// large enough to amortize overhead. Matches the host witness's drain buffer.
    const PULL_BATCH: usize = 512;

    // --- Profiling constants (steps 1-2 of findings/LADDER-PROFILING-MEASUREMENT.md) -----
    //
    // Every figure below exists to answer one question the previous measurement could not:
    // is the 1.56-billion-cycle RTF figure real, and if so which phase costs it? Two things
    // make that hard, and both are handled here rather than assumed away.
    //
    // **Printing costs cycles, and this ROM prints a lot.** `agb::println!` is not free:
    // every call runs `Mgba::new()`, which does an mGBA handshake — two MMIO writes to
    // 0x04FFF780 and a read back (`mgba.rs:23-27`) — *before* it formats anything, and then
    // writes the formatted bytes one MMIO store per byte to 0x04FFF600. agb's own docs call
    // it "reasonably slow". A 90-character line is therefore ~90 stores plus the handshake,
    // on top of `format_args!`'s work. That is why nothing in a measured window prints, and
    // why the witnesses below accumulate into registers and print *after* the window closes.
    //
    // **The counter borrows the audio chain's timers.** `CycleCounter` runs on timer0/timer1,
    // which `arm_audio_chain` reprograms. The borrow checker enforces "stop before arming",
    // but it cannot tell us whether the composite reads correctly — which is step 1's job.

    /// Iterations of the calibration loop (step 1).
    ///
    /// Chosen so the loop is long enough to dominate its own measurement overhead: at a few
    /// cycles an iteration this is ~100k+ cycles, well clear of the counter's read cost and
    /// far below anything that could wrap the 32-bit composite.
    const CALIBRATION_ITERS: u32 = 20_000;

    /// The calibration loop's expected cost per iteration, in CPU cycles.
    ///
    /// **This is an estimate, and the whole point of step 1 is to find out whether it is a
    /// good one.** The loop body is `acc = acc.wrapping_mul(3).wrapping_add(i)`: two
    /// 32-bit multiplies (ARM7TDMI `MUL`/`MLA`, 1 cycle each plus pipeline), an add, and the
    /// loop's own compare-and-branch. Six cycles is a fair guess for optimised ARM code with
    /// the accumulator in a register.
    ///
    /// What matters is not that 6 is exact but that the measured figure lands within a small
    /// multiple of it. A counter reading CPU cycles should land near 1x; one mis-scaled by a
    /// timer prescaler, or counting something else entirely, lands at 8x, 64x, 256x — powers of
    /// two, because that is what a divider does. The verdict therefore reports the ratio and
    /// lets the *shape* of the discrepancy speak, rather than gating on a guessed constant.
    const CALIBRATION_CYCLES_PER_ITER: u32 = 6;

    /// The chain this image programs, built from the selected backend's declared
    /// clock (#304) rather than hard-coded figures. `AudioChain` derives `dma_words`
    /// itself, so it cannot disagree with the slot length.
    const CHAIN: AudioChain = AudioChain::new(
        <tts_bench::SelectedClock as tts_bench::rate::Clock>::TICKS_PER_SAMPLE,
        <tts_bench::SelectedClock as tts_bench::rate::Clock>::CHUNK_SAMPLES as u16,
    );

    /// Samples per DMA period: the chain's chunk, which is also one feeder slot.
    const CHUNK: usize = CHAIN.chunk_samples as usize;

    /// The playback ring, shared between the producer (main loop) and the feeder
    /// (timer1 ISR). `Mutex` + `RefCell` because the ARM7TDMI target has no atomics
    /// and every shared access happens under the critical section — the same shape
    /// the album player's `FEED`/`BUFS` statics take.
    static FEED: Mutex<RefCell<RingFeed<RING_SAMPLES>>> = Mutex::new(RefCell::new(RingFeed::new()));

    /// The DMA ping-pong: two slots of FIFO bytes per channel, so the ISR can hand
    /// one to the DMA while the producer fills the other. `next` is the slot the
    /// *last* hand-off used; the ISR flips it before each re-arm.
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
                l0: [0; CHUNK],
                r0: [0; CHUNK],
                l1: [0; CHUNK],
                r1: [0; CHUNK],
                next: 0,
            }
        }
    }
    static BUFS: Mutex<RefCell<SndBufs>> = Mutex::new(RefCell::new(SndBufs::new()));

    /// The feeder's cross-period state — the decision the ISR makes every
    /// period, held in one `FeederState` so the seam
    /// (`tts_bench::seam::feeder_period`) owns it. Under the F3a contract
    /// `finished` latches only on producer-done endings (a `Tail`, or an
    /// emptied ring); a starve with the producer alive re-arms zero-filled
    /// silence and counts an underflow instead. Every producer loop here
    /// wires `producer_done` at its own end (the walk before arming, the
    /// sync arm per word, the streaming loop after the last push).
    static FEEDER_STATE: Mutex<RefCell<FeederState>> = Mutex::new(RefCell::new(FeederState::new()));

    /// The ROM's [`seam::FeedAccess`]: one `critical_section` per ring access,
    /// never across a yield (the crate's push-window discipline — the seam's
    /// frame commits must run with interrupts live).
    struct CsFeed;

    impl seam::FeedAccess<RING_SAMPLES> for CsFeed {
        fn with<T>(&mut self, f: impl FnOnce(&mut RingFeed<RING_SAMPLES>) -> T) -> T {
            critical_section::with(|cs| f(&mut FEED.borrow_ref_mut(cs)))
        }
    }

    /// The smoke-test string: enough text to prove the seam runs end to end.
    ///
    /// This is **not** the benchmark corpus — see [`CORPUS`] below for what it will
    /// be, and `assets/moby-dick-stub.txt` for the text of record. A short fixed
    /// string is enough to check that synthesis is reached and returns samples; it
    /// says nothing about whether an engine keeps up.
    const SMOKE_TEXT: &str = "Hello, world! This is a test.";

    /// The benchmark corpus, baked and pinned (ladder step 4).
    ///
    /// **The canonical text is `assets/moby-dick-stub.txt`** — the first two
    /// paragraphs of chapter 1 of Moby Dick (266 words, ~90–105 s of speech at a
    /// normal pace), taken verbatim from `assets/moby-dick.txt`. Every engine is
    /// measured on that same text so their RTF figures are comparable; changing it
    /// changes every number this crate has ever reported.
    ///
    /// Two properties make that excerpt worth pinning rather than substituting a
    /// synthetic string: it is public-domain prose of ordinary length and rhythm,
    /// and it contains non-ASCII punctuation (em dash U+2014, curly apostrophe
    /// U+2019), so it exercises an engine's text handling and not only its synthesis
    /// loop. An ASCII-only front-end that transliterates or rejects those is a real
    /// result, and a corpus without them would hide it.
    ///
    /// ## How the text gets into the ROM (landed)
    ///
    /// `scripts/tts_corpus_bake.py` reads the source of record, normalizes it to
    /// UTF-8, and emits the generated `src/corpus.rs` (gitignored — a function of a
    /// tracked input) holding `TEXT`, its `LEN`, and its FNV-1a 64 `FNV_TEXT` pin.
    /// The ROM links that module and verifies the pin *before* synthesizing, so "host
    /// and ROM synthesized the same bytes" is a checked fact rather than a hope: a
    /// mismatch means the image and the host witness measured different bytes, and it
    /// fails by name rather than silently falling back to a shorter string.
    ///
    /// The smoke test below still synthesizes `SMOKE_TEXT` — a short fixed string that
    /// proves the seam runs end to end and says nothing about whether an engine keeps
    /// up. Whether the *measurement* runs on the full corpus or a fixed excerpt is
    /// step 6's decision; this step pins the corpus path so that switch needs no new
    /// infrastructure.
    #[allow(dead_code)] // the smoke test synthesizes SMOKE_TEXT; the corpus is verified below
    const CORPUS: &str = tts_bench::corpus::TEXT;

    /// Screen colors for verdict indication.
    const COLOR_PENDING: agb::display::Rgb15 = Rgb::new(128, 0, 255).to_rgb15();
    const COLOR_PASS: agb::display::Rgb15 = Rgb::new(0, 0, 255).to_rgb15();
    const COLOR_FAIL: agb::display::Rgb15 = Rgb::new(255, 0, 0).to_rgb15();

    /// Take one chunk from the ring into the next DMA slot, and re-arm.
    ///
    /// The album player's feeder, reduced to what this scaffold needs: no transport
    /// gain, no audit reads, no viz — just "copy a chunk out of the ring, hand the
    /// slot to the DMA, flip the ping-pong". The *decision* itself — take_chunk's
    /// verdict, the serve count, the stop latch — is the shared seam
    /// ([`tts_bench::seam::feeder_period`]); what stays here is only the GBA
    /// plumbing: which ping-pong slot, and handing it to `rearm_dma`.
    fn feeder(cs: critical_section::CriticalSection<'_>) {
        let mut bufs = BUFS.borrow_ref_mut(cs);
        let mut feed = FEED.borrow_ref_mut(cs);
        let mut state = FEEDER_STATE.borrow_ref_mut(cs);

        // The slot the DMA is about to be given, read before the fill (the album
        // player's take_into_slot shape: pointers first, then the mutable fill, so
        // the borrow checker sees disjoint uses).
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
        let action = {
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
            let (_taken, action) = seam::feeder_period(&mut feed, &mut state, dl, dr, CHUNK);
            // Flip the ping-pong only for a period that handed a slot over
            // (`Rearm` — real samples or the ruled contract's starved
            // zero-fill — or `RearmThenStop`). A `Stop`/`Dead` period took
            // nothing and touched no slot.
            if matches!(action, FeederAction::Rearm | FeederAction::RearmThenStop) {
                *next = 1 - *next;
            }
            action
        };
        match action {
            FeederAction::Rearm | FeederAction::RearmThenStop => {
                // Real samples (or the final zero-padded tail): hand the slot to
                // the DMA. For RearmThenStop this is the last hand-over — the
                // latch is set, so the next period is Dead and the chain ends
                // rather than looping on the zero tail forever.
                // SAFETY: aligned pointers into the static ping-pong; the other slot was
                // handed to the DMA a whole period ago, and the FIFO's 4-word pulls are
                // long finished by the next period. Same reasoning as the album player.
                unsafe { rearm_dma(lp, rp, &CHAIN) };
            }
            FeederAction::Stop | FeederAction::Dead => {
                // Nothing to hand over: the chain ended (a Tail was served,
                // or the ring emptied with the producer done). A starve with
                // the producer alive no longer lands here — it re-arms
                // zero-filled silence as `Rearm` and keeps the chain alive
                // (F3a: silence is survivable, the deadlock and stale bytes
                // are not).
            }
        }
    }

    /// Hand the ring's head to the DMA: the boot prime, so audio begins at arming
    /// rather than one period late. `false` means the ring had nothing to give — at
    /// boot that is a refusal, because arming a chain with no primed buffer would
    /// start a starved run.
    fn prime() -> bool {
        critical_section::with(|cs| {
            let mut bufs = BUFS.borrow_ref_mut(cs);
            let mut feed = FEED.borrow_ref_mut(cs);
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
            let ok = {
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
                match feed.take_chunk(dl, dr, CHUNK, false) {
                    Chunk::Full | Chunk::Tail { .. } => {
                        *next = 1 - *next;
                        true
                    }
                    Chunk::Starved => false,
                }
            };
            if !ok {
                return false;
            }
            // SAFETY: aligned pointers into the static ping-pong, filled for a whole
            // transfer by `take_chunk` just above.
            unsafe { rearm_dma(lp, rp, &CHAIN) };
            true
        })
    }

    /// The ROM entry point.
    #[agb::entry]
    fn main(mut gba: agb::Gba) -> ! {
        agb::println!("[tts-bench] entry started — TTS feasibility measurement ROM (scaffold)");

        let mut gfx = gba.graphics.get();
        gfx.set_background_palette_colour(0, 0, COLOR_PENDING);

        // --- Backend selection -----------------------------------------------
        //
        // The active backend's name is printed first, before anything else: for
        // these targets the log is the verdict, not the exit status, so "which
        // engine produced this number" must be answerable from the log alone
        // (issue #303).
        agb::println!("[tts-bench] backend: {}", ActiveBackend::NAME);

        // Every figure below is read from `tts_bench`, which re-exports the
        // *selected backend's* declared clock (#304): tps is the declaration, the
        // rate is derived. The previous draft recomputed these inline with integer
        // `/` and `%` and got both wrong: the period printed as 0.3 ms against a
        // true 34.8 ms, because the fractional digit was scaled by `CLOCK/10`
        // instead of `CLOCK/100`.
        let tps = tts_bench::ticks_per_sample();
        let rate_x1000 = tts_bench::rate_hz_x1000();
        let period_x100 = tts_bench::rate::period_ms_x100::<tts_bench::SelectedClock>();
        agb::println!(
            "[tts-bench] sample rate: {}.{} Hz (ticks_per_sample={}, mixer clock {} Hz)",
            rate_x1000 / 1_000,
            rate_x1000 % 1_000,
            tps,
            rate::MIXER_TICK_HZ
        );
        agb::println!(
            "[tts-bench] chunk samples: {} (period = {}.{} ms, dma_words={})",
            tts_bench::chunk_samples(),
            period_x100 / 100,
            period_x100 % 100,
            tts_bench::dma_words()
        );
        // The smoke string is what this scaffold synthesizes; the baked corpus is
        // linked in and reported so a build proves it carried the real text, but it
        // is not measured until baking and the pin check exist.
        //
        // `len()` is the UTF-8 **byte** length, not the character count — the corpus
        // carries non-ASCII punctuation (em dash, curly apostrophe), so the two differ
        // (1,507 bytes / 1,497 chars). Labelled "bytes" rather than counting characters:
        // `chars().count()` would be a runtime loop over the text on the ROM's boot path,
        // and the byte count is what the bake's checksum will actually fold.
        agb::println!("[tts-bench] smoke text: {} bytes", SMOKE_TEXT.len());
        agb::println!(
            "[tts-bench] baked corpus linked: {} bytes (not yet measured)",
            CORPUS.len()
        );

        // --- Corpus pin verification (ladder step 4) ---------------------------
        //
        // Fold the corpus text through FNV-1a 64 and compare against the pin the
        // bake emitted, *before* synthesizing. A mismatch means the image and the
        // host witness measured different bytes — a named failure, never a silent
        // fallback to a shorter string. This is the check that makes every number
        // after it trustworthy: without it, "the host and ROM agree" can be true of
        // two different corpora.
        {
            let mut h = Fnv1a64::new();
            h.update(CORPUS.as_bytes());
            let pin = h.finish();
            agb::println!(
                "[tts-bench] corpus pin: computed 0x{:016x}, baked 0x{:016x}",
                pin,
                tts_bench::corpus::FNV_TEXT
            );
            if pin != tts_bench::corpus::FNV_TEXT {
                agb::eprintln!(
                    "[tts-bench] FAIL corpus pin — the image and the bake disagree; \
                     re-bake (scripts/tts_corpus_bake.py) or the text changed under a \
                     stale module"
                );
                gfx.set_background_palette_colour(0, 0, COLOR_FAIL);
                loop {
                    gfx.frame().commit();
                }
            }
        }

        // F0 leg 1 note: the probe section below prints its own header and
        // its own `synth-probe:`-prefixed lines, and its own verdict. The
        // boot scaffolding (steps 1–6) still runs in a probe build: gating
        // it behind a `cfg(not(synth-probe))` block was tried and rejected —
        // rustfmt re-indents the whole wrapped region (a ~2,000-line diff
        // for a diagnostic build's few seconds of emulated boot), and the
        // real wall-clock cost turned out to be the runner waiting for a
        // verdict that had already printed (fixed at the recipe: the runner
        // is stopped at the verdict line, see `tts-probe` in the Makefile).
        // --- Step 1: is the cycle counter telling the truth? -----------------------
        //
        // Everything below trusts `CycleCounter`. Before trusting it, time a loop whose cost we
        // can predict and compare. The point is not to confirm a guessed constant but to see the
        // *shape* of any discrepancy: a counter reading CPU cycles lands near 1x its predicted
        // cost, while one mis-scaled by a timer prescaler or counting something else lands at a
        // power-of-two multiple — 8x, 64x, 256x — because that is what a divider does.
        //
        // The loop is deliberately free of anything the compiler could elide: `acc` feeds both
        // operations and is printed afterwards, so it cannot be optimised away. No printing
        // happens inside the window (see the profiling constants' note on what `println!`
        // costs); the two readings bracket the loop and nothing else.
        let mut timers_for_cal = unsafe { gba.timers.all_timers() };
        let mut cal_counter = CycleCounter::start(&mut timers_for_cal);

        // Empty-window calibration first: what does read() + the surrounding code cost with no
        // work between the readings? Subtracted from the loop figure below, so the reported cost
        // is the loop's and not the harness's. This is the discipline uli_bench/opus_spike
        // established and the previous RTF figure skipped.
        let empty_a = cal_counter.read();
        let empty_b = cal_counter.read();
        let empty_window = cycles_between(empty_a, empty_b);

        let cal_start = cal_counter.read();
        let mut acc: u32 = 1;
        for i in 0..CALIBRATION_ITERS {
            acc = acc.wrapping_mul(3).wrapping_add(i);
        }
        let cal_end = cal_counter.read();

        cal_counter.stop();
        drop(cal_counter);
        drop(timers_for_cal);

        // Printed after the window closes: the loop's own cost is now settled, so printing here
        // cannot inflate the figure it reports.
        let cal_raw = cycles_between(cal_start, cal_end);
        let cal_net = cal_raw.saturating_sub(empty_window);
        let expected_cal = CALIBRATION_ITERS * CALIBRATION_CYCLES_PER_ITER;
        // Integer permille rather than a float: no division on the measured path, and the ratio
        // is what we actually want to read.
        let cal_ratio_pm = ((cal_net as u64) * 1000 / (expected_cal as u64).max(1)) as u32;
        agb::println!(
            "[tts-bench] CALIBRATION: {} iters x {} c predicted = {} c; measured {} c raw, {} c net of a {} c empty window",
            CALIBRATION_ITERS,
            CALIBRATION_CYCLES_PER_ITER,
            expected_cal,
            cal_raw,
            cal_net,
            empty_window
        );
        agb::println!(
            "[tts-bench] CALIBRATION: measured/predicted = {}.{}x — a counter reading CPU cycles lands near 1.0x; \
             a power-of-two multiple (8/64/256x) means a prescaler or the wrong quantity",
            cal_ratio_pm / 1000,
            cal_ratio_pm % 1000
        );
        // The accumulator is printed so the loop cannot be dismissed as elided.
        agb::println!(
            "[tts-bench] CALIBRATION: loop accumulator = {} (proves the work ran)",
            acc
        );

        if cal_ratio_pm == 0 || cal_ratio_pm > 4000 {
            // Outside 0.0x–4.0x of prediction, the counter is not measuring what we think and no
            // figure below means anything. Say so loudly rather than reporting a number.
            agb::eprintln!(
                "[tts-bench] WARNING: calibration ratio {}.{:03}x is outside 0.0-4.0x — the counter is \
                 suspect and every cycle figure in this log should be read as unvalidated",
                cal_ratio_pm / 1000,
                cal_ratio_pm % 1000
            );
        }

        // --- Step 4: the front-end bisect -----------------------------------------
        //
        // The question this answers is not "is synthesis slow" (we know it is, ~42x real time) but
        // *which stage* is slow. glottis's `[[ph ...]]` inline command injects phone tokens directly,
        // skipping the text front end — normalization, dictionary lookup and letter-to-sound. Timing
        // a `[[ph]]` utterance against its plain-text equivalent therefore isolates front-end cost
        // from everything downstream (plan build, per-phone setup, the DSP loop) with **no vendored
        // patches**.
        //
        // Three texts, chosen so the comparison is about the front end and not about the words:
        //   plain  — ordinary text, full front end
        //   phones — the same sound as `[[ph]]`, no front end
        //   pause  — `[[pause]]` only: plan build and DSP over silence, no phones at all
        //
        // The third is the control. If pause costs nearly as much as phones, the cost is per-sample
        // DSP or fixed overhead rather than anything phone-specific; if it costs almost nothing, the
        // cost scales with phones and the front end is a candidate.
        //
        // **Nothing here prints inside a window** — same discipline as the walk below. Each utterance
        // gets its own counter pair, taken and dropped in sequence, because `CycleCounter` borrows the
        // timer pair the walk will need later.
        {
            use tts_bench::probe::{Backend as _, TtsSource as _};

            const PLAIN: &str = "act";
            const PHONES: &str = "[[ph ae1 k2 t0]]";
            const PAUSE_ONLY: &str = "[[pause 50]]";

            /// Synthesize one utterance through the seam and report its cost. Returns
            /// (cycles, samples synthesized). The counter is started and stopped inside, so the
            /// caller cannot accidentally leave it borrowed across the walk below.
            ///
            /// Takes the timer pair rather than the whole `Gba`: `gfx` already holds a mutable borrow
            /// of it for the run's lifetime, so asking for `&mut Gba` here would not compile. The
            /// caller takes the pair once and hands it over per utterance.
            fn time_utterance(text: &str, timers: &mut agb::timer::AllTimers<'_>) -> (u64, u64) {
                let mut source = ActiveBackend::new_source();
                if source.feed(text).is_err() {
                    return (0, 0);
                }
                let mut c = CycleCounter::start(timers);
                let a = c.read();

                // Drain everything: synthesized samples are the denominator, not pushed ones.
                let mut buf = [0i16; 512];
                let mut drained = 0u64;
                loop {
                    if source.is_finished() {
                        break;
                    }
                    match source.pull_frame(&mut buf) {
                        Ok(0) => {
                            if source.is_finished() {
                                break;
                            }
                        }
                        Ok(n) => drained += n as u64,
                        Err(_) => break,
                    }
                }

                let b = c.read();
                c.stop();
                drop(c);
                // The synthesized count is the honest denominator: what the engine produced, whether
                // or not anything was consumed.
                let synth_n = source.samples_synthesized().unwrap_or(drained);
                ((b - a) as u64, synth_n)
            }

            // SAFETY: no agb::sound::mixer::Mixer is instantiated in this ROM, so the timers are
            // free to hand over — the same reasoning the walk's own counter uses.
            let mut bisect_timers = unsafe { gba.timers.all_timers() };
            let (plain_c, plain_n) = time_utterance(PLAIN, &mut bisect_timers);
            let (phones_c, phones_n) = time_utterance(PHONES, &mut bisect_timers);
            let (pause_c, pause_n) = time_utterance(PAUSE_ONLY, &mut bisect_timers);
            drop(bisect_timers);

            agb::println!(
                "[tts-bench] BISECT plain  {:>12?}: {} c, {} samples synthesized",
                PLAIN,
                plain_c,
                plain_n
            );
            agb::println!(
                "[tts-bench] BISECT phones {:>12?}: {} c, {} samples synthesized",
                PHONES,
                phones_c,
                phones_n
            );
            agb::println!(
                "[tts-bench] BISECT pause  {:>12?}: {} c, {} samples synthesized",
                PAUSE_ONLY,
                pause_c,
                pause_n
            );

            // **The split cannot be read off a cycle difference, and the first draft of this block
            // got that wrong.** `plain` synthesizes more SAMPLES than `phones` (different words,
            // different lengths), so subtracting their cycles attributes the extra audio to the front
            // end. It printed "front end ~7.9%", which was arithmetically true and completely
            // misleading: at ~34k c/sample the extra samples account for essentially the whole gap.
            //
            // What can be compared is the RATE — cycles per sample synthesized — because that divides
            // out how much audio each utterance happened to produce. If the front end were expensive,
            // `plain`'s rate would exceed `phones`'s by its cost; if it is not, the rates converge and
            // whatever remains is per-sample DSP.
            let rate_plain = if plain_n > 0 { plain_c / plain_n } else { 0 };
            let rate_phones = if phones_n > 0 { phones_c / phones_n } else { 0 };
            let rate_pause = if pause_n > 0 { pause_c / pause_n } else { 0 };

            if rate_plain > rate_phones && rate_phones > 0 {
                // The excess of plain's rate over phones', as a permille of plain's. This is the only
                // figure in this block that means anything about the front end.
                let excess = ((rate_plain - rate_phones) * 1000 / rate_plain) as u32;
                agb::println!(
                    "[tts-bench] BISECT: plain runs {}.{}% above phones per sample — that excess is \
                     the front end's share; the rest is plan build, per-phone setup and DSP",
                    excess / 10,
                    excess % 10
                );
            } else {
                agb::eprintln!(
                    "[tts-bench] BISECT: plain ({}) does not exceed phones ({}) per sample — the \
                     front end is not measurably expensive, and any cycle difference between them is \
                     the extra audio plain produced rather than front-end work",
                    rate_plain,
                    rate_phones
                );
            }

            // Per-sample rates, each over its own denominator. Comparing these answers whether cost
            // scales with phones or is fixed per utterance — the question that decides whether
            // synthesizing one word at a time (or one phone at a time) would help.
            let rate = |c: u64, n: u64| -> u32 { if n == 0 { 0 } else { (c / n) as u32 } };
            agb::println!(
                "[tts-bench] BISECT per-sample: plain={} c/sample, phones={} c/sample, pause={} c/sample",
                rate(plain_c, plain_n),
                rate(phones_c, phones_n),
                rate(pause_c, pause_n)
            );
        }

        // --- Steps 5 + 6: the sentence-length sweep and the DSP split --------------
        //
        // Step 4 left two questions open, and both are answered by the same measurement run.
        //
        // **Step 5** asked whether `MAX_WORDS_PER_SENTENCE = 60` is a constraint or a free parameter.
        // The ladder wanted cycles/sample at 1, 5, 20 and 60-word sentences. Step 4's finding — cost
        // is linear in samples with no meaningful fixed cost per utterance — predicts the sweep will
        // be flat, and this measures whether that prediction holds rather than assuming it.
        //
        // **Step 6** asks where the per-sample cycles go: the resonator path or the per-frame float
        // update. The vendored engine counts samples and frames under `dsp-counters`; this divides an
        // externally measured total by those counts.
        //
        // Both are behind `dsp-counters` because both need the counters. Without it the block does not
        // compile, so a shipped build carries neither.
        #[cfg(feature = "dsp-counters")]
        {
            use tts_bench::probe::{Backend as _, TtsSource as _};

            agb::println!(
                "[tts-bench] SWEEP: {} random word sets at 4 word counts (seed 0x{:08x})",
                tts_bench::sweep::SWEEP_ROWS.len(),
                tts_bench::sweep::SWEEP_SEED
            );

            // The texts are baked, not hand-written. The first attempt compared two arbitrary
            // sentences and read a ~20% rise in cycles-per-sample as a length effect — but those two
            // texts differ in *content* as well as length, so the rise may have been nothing but
            // different phones. Several random draws at each count let the variance across trials be
            // measured, which is what tells a length trend apart from content noise.
            //
            // **This sweep costs roughly 25 minutes of synthesis on hardware.** At step 4's measured
            // rate a 20-word sentence alone is ~5.5G cycles. A timeout that cuts it short yields
            // partial rows, and the count below says how many completed.
            let mut done = 0usize;
            for row in tts_bench::sweep::SWEEP_ROWS {
                let mut source = ActiveBackend::new_source();
                if source.feed(row.text).is_err() {
                    agb::println!(
                        "[tts-bench] SWEEP words={:>2} t{}: feed refused",
                        row.words,
                        row.trial
                    );
                    continue;
                }
                let mut timers = unsafe { gba.timers.all_timers() };
                let mut c = CycleCounter::start(&mut timers);
                let a = c.read();

                let mut buf = [0i16; 512];
                loop {
                    if source.is_finished() {
                        break;
                    }
                    match source.pull_frame(&mut buf) {
                        Ok(0) => {
                            if source.is_finished() {
                                break;
                            }
                        }
                        Ok(_) => {}
                        Err(_) => break,
                    }
                }

                let b = c.read();
                c.stop();
                drop(c);
                drop(timers);

                let synth_n = source.samples_synthesized().unwrap_or(0);
                let cycles = (b - a) as u64;
                let per_sample = if synth_n > 0 { cycles / synth_n } else { 0 };
                done += 1;

                // What the engine counted for this sentence. It counts EVENTS, not time — the crate
                // is `no_std` and has no clock — so this row reports samples and frames and lets a
                // reader do the division; it does not claim a cycle split it cannot measure.
                let split = tts_bench::probe::dsp_split_last();
                match split {
                    Some(sp) => agb::println!(
                        "[tts-bench] SWEEP words={:>2} t{} samples={:>7} {:>8} c/sample frames={} period={}",
                        row.words,
                        row.trial,
                        synth_n,
                        per_sample,
                        sp.frames,
                        sp.frame_period
                    ),
                    None => agb::println!(
                        "[tts-bench] SWEEP words={:>2} t{} samples={:>7} {:>8} c/sample (no counts)",
                        row.words,
                        row.trial,
                        synth_n,
                        per_sample
                    ),
                }
            }

            agb::println!(
                "[tts-bench] SWEEP: {} of {} rows completed",
                done,
                tts_bench::sweep::SWEEP_ROWS.len()
            );

            // **What step 6 could and could not establish, stated plainly.**
            //
            // The engine counts events, not time: it is `no_std` and has no access to the GBA's timers,
            // so it cannot tell us how many cycles the float update costs. What it establishes is the
            // frame PERIOD — measured below — which bounds what any per-frame explanation could account
            // for. At ~31 samples a frame, the float work runs once per 31 samples; even at an extreme
            // 3,000 cycles per `powf` and three calls, that is ~9,000 cycles per frame or ~290 per
            // sample — under 1% of the ~34,585 measured. **The float update cannot explain the cost.**
            //
            // That is a real result, and it is the one step 6 was for: it eliminates a candidate by
            // measurement rather than by estimate. Attributing the remaining cycles to specific
            // resonators would need per-call-site counters inside `_vtm.rs` — a much larger patch for a
            // narrower question, and one worth taking only if IWRAM placement and sample-rate reduction
            // both fail.
            if let Some(sp) = tts_bench::probe::dsp_split_last() {
                let ok = sp.frame_period >= 16 && sp.frame_period <= 64;
                agb::println!(
                    "[tts-bench] STEP-6: frame period {} samples — {}",
                    sp.frame_period,
                    if ok {
                        "as expected (~32), so the float update runs once per ~31 samples"
                    } else {
                        "OUT OF RANGE (expected ~32) — re-read the per-frame reasoning before trusting it"
                    }
                );
            }
        }

        // --- Streaming seam verification (#302) -------------------------------
        //
        // Synthesize SMOKE_TEXT through the streaming TtsSource interface, drain into
        // a RingFeed, fold the output through FNV-1a, and compare against the host pin.
        // This proves the streaming path produces byte-identical output on target.
        //
        // Per [`DESIGNS.md`](../DESIGNS.md) §7: correctness before
        // speed. We do NOT gate on RTF or underflow counts yet — only on hash match.
        //
        // The three `DEBUG:` lines this section used to carry are gone: each one costs an mGBA
        // handshake plus a per-byte MMIO write, and they sat immediately before the measured
        // region. They were diagnostics for a bug that is fixed; the phase breakdown below
        // reports what they were guessing at.

        let mut source = ActiveBackend::new_source();
        // The ring is the *static* one the feeder ISR and the prime read, not a local:
        // the samples have to land where the audio chain can reach them. Reset first so
        // a re-run starts clean.
        critical_section::with(|cs| {
            FEED.borrow_ref_mut(cs).reset();
            FEEDER_STATE.borrow_ref_mut(cs).finished = false;
        });
        let mut hl = Fnv1a64::new();
        let mut total_samples: usize = 0;
        let mut staging = [0i16; PULL_BATCH];

        // Feed the smoke text. `feed` queues rather than synthesizes, so on every backend it is
        // cheap — but "cheap" is a guess, and guessing is what this PR exists to stop doing. It
        // gets its own counter pair: the walk's counter cannot time it, because the walk's window
        // opens after the feed. Both counters borrow the same timer pair, so they are taken and
        // dropped in sequence rather than held at once.
        // Which text to feed the active backend. `backend-sam-streaming` implies `backend-sam`,
        // so the corpus arm below used to match the streaming build as well: the scaffold's feed
        // and drain ran over the corpus *before* the streaming section even started, and the
        // listener heard corpus speech ahead of the fixture. The streaming arms mirror the
        // playback section's own `STREAM_TEXT` selection exactly — same `TTS_SAM_TEXT` fixture,
        // same `tts-corpus-text` override — so this section exercises what the listener will hear.
        #[cfg(all(feature = "backend-sam-streaming", feature = "tts-corpus-text"))]
        let feed_text = tts_bench::corpus::TEXT;
        #[cfg(all(feature = "backend-sam-streaming", not(feature = "tts-corpus-text")))]
        let feed_text: &str = match option_env!("TTS_SAM_TEXT") {
            Some(s) => s,
            None => "Hello",
        };
        #[cfg(all(feature = "backend-sam", not(feature = "backend-sam-streaming")))]
        let feed_text = tts_bench::corpus::TEXT;
        #[cfg(not(feature = "backend-sam"))]
        let feed_text = SMOKE_TEXT;

        let cyc_feed = {
            let mut t = unsafe { gba.timers.all_timers() };
            let mut c = CycleCounter::start(&mut t);
            let a = c.read();
            let r = source.feed(feed_text);
            let b = c.read();
            c.stop();
            drop(c);
            drop(t);
            if let Err(e) = r {
                agb::eprintln!("[tts-bench] FAIL feed error: {:?}", e);
                gfx.set_background_palette_colour(0, 0, COLOR_FAIL);
                loop {
                    gfx.frame().commit();
                }
            }
            (b - a) as u64
        };
        agb::println!(
            "[tts-bench] feed: {} cycles for {} bytes of text, is_finished={} after",
            cyc_feed,
            feed_text.len(),
            source.is_finished()
        );

        // Drain via streaming loop with ring flow control.
        //
        // The stub source produces all samples immediately after feed(), so its
        // is_finished() flips once everything is drained and the ring (4096 samples)
        // never fills for the ~2900-sample smoke text. A real engine (glottis, step 3)
        // produces far more samples than the ring holds, so the ring-full branch is
        // reached for real: the walk stops there and the armed chain plays what is
        // queued, rather than spinning (which burned 23.8M warning lines on the glottis
        // arm before this was fixed). The verdict is still reachable: total_samples
        // counts what was pushed, and the hash folds what was synthesized.
        // --- Step 2: phase breakdown (feed / pull / convert / fold / push) ---------
        //
        // The previous figure wrapped the entire drain in one window, so it could not say
        // *which* part costs what. This splits the same walk into five accumulators and reports
        // each separately, then checks the parts sum to the whole — a breakdown whose parts do
        // not add up means a window leaked into another.
        //
        // **Nothing prints inside any window.** Every accumulator is a register; the witnesses
        // print after the walk closes. `agb::println!` costs an mGBA handshake (two MMIO writes
        // and a read at 0x04FFF780) plus one MMIO store per formatted byte, so a single line in
        // a hot loop would dominate what it is meant to measure — and the old figure had exactly
        // that problem: its ring-full branch printed from inside the walk.
        //
        // The phases, with `pull` split by what it actually did:
        //   synth  — a pull that synthesized (front end + DSP). **The only phase a synthesis rate
        //            may be built from.**
        //   drain  — a pull that handed over already-synthesized samples. A memory move.
        //   convert — i16 → FIFO bytes (`convert_frame`, the shipped path)
        //   fold    — the FNV-1a hash over the samples (correctness bookkeeping, not audio)
        //   push    — the ring write under the critical section
        //   flow    — `free_samples()` + loop overhead, the harness's own share
        //
        // Splitting `pull` is the point. The previous measurement summed synthesis and draining into
        // one accumulator and reported the total as a per-sample cost; thirty-one of its thirty-two
        // windows were memmoves. See findings/FINDINGS-PROFILING-STEPS-1-2.md.
        let mut timers_for_counter = unsafe { gba.timers.all_timers() };
        let mut synth_counter = CycleCounter::start(&mut timers_for_counter);
        let synth_start = synth_counter.read();

        // Per-phase accumulators. u64 so no phase can wrap; the walk is ~1e9 cycles at worst and
        // a single phase could plausibly approach 2^32.
        let mut cyc_synth: u64 = 0;
        let mut cyc_drain: u64 = 0;
        let mut cyc_idle: u64 = 0;
        let mut cyc_convert: u64 = 0;
        let mut cyc_fold: u64 = 0;
        let mut cyc_push: u64 = 0;
        let mut cyc_flow: u64 = 0;
        let mut pulls: u32 = 0;
        let mut zero_pulls: u32 = 0;
        let mut synth_pulls: u32 = 0;
        let mut drain_pulls: u32 = 0;
        let mut idle_pulls: u32 = 0;

        // Each phase's *distribution*, not just its total: min, max and worst index over its windows.
        // A mean hides variance, and variance is what matters for a flowing producer — a phase that
        // averages cheap but spikes past the audio period causes an underflow even though its mean says
        // otherwise. Kept separate per phase so a drain spike cannot masquerade as a synthesis one.
        let mut synth_cost = SynthCost::new();
        let mut drain_cost = SynthCost::new();

        // Why the walk ended, reported after it closes rather than from inside it.
        let mut stopped_on: &str = "finished";
        loop {
            if source.is_finished() {
                stopped_on = "finished";
                break;
            }

            // Flow control: only pull if ring has room.
            let flow_a = synth_counter.read();
            let free = critical_section::with(|cs| FEED.borrow_ref_mut(cs).free_samples());
            let flow_b = synth_counter.read();
            cyc_flow += (flow_b - flow_a) as u64;

            if free == 0 {
                // Ring full and nothing drains it (the scaffold arms no audio chain):
                // stop the walk. The old draft printed here, from inside the measured walk —
                // that is exactly what this rewrite removes. Note it and break; print later.
                stopped_on = "ring full";
                break;
            }

            let batch = staging.len().min(free);
            let pull_a = synth_counter.read();
            let pulled = source.pull_frame(&mut staging[..batch]);
            let pull_b = synth_counter.read();
            // `cycles_between` rather than a raw subtract: it saturates to WORST_WRAPPED instead of
            // wrapping silently, and the fold below turns that into a loud flag.
            let pull_cycles = cycles_between(pull_a, pull_b);

            // **Accumulate by phase, never into one bucket.** A pull either synthesized or drained,
            // and summing them produced a figure read as a synthesis rate that measured `Vec::drain`
            // (see findings/FINDINGS-PROFILING-STEPS-1-2.md). Each phase gets its own accumulator and
            // its own window fold, so no total can silently mix the two.
            let phase = source.last_pull().map(|r| r.phase);
            match phase {
                Some(tts_bench::probe::PullPhase::Synthesized) => {
                    cyc_synth += pull_cycles as u64;
                    synth_cost.record(pulls, pull_cycles);
                    synth_pulls += 1;
                }
                Some(tts_bench::probe::PullPhase::Drained) => {
                    cyc_drain += pull_cycles as u64;
                    drain_cost.record(pulls, pull_cycles);
                    drain_pulls += 1;
                }
                _ => {
                    cyc_idle += pull_cycles as u64;
                    idle_pulls += 1;
                }
            }

            pulls += 1;

            match pulled {
                Ok(0) => {
                    // Nothing ready right now; check if done. Counted rather than printed inside
                    // the window — the warning used to fire from here, and a print in a measured
                    // path is the confound this rewrite exists to remove.
                    zero_pulls += 1;
                    if source.is_finished() {
                        break;
                    }
                    // A zero that is not the end would spin forever; stop rather than risk it, and
                    // report after the window closes via the pulls/zero-pulls line above.
                    break;
                }
                Ok(n) => {
                    // Convert through `convert_frame` — the shipped path's conversion,
                    // the same function every other audio output in this repo uses (the
                    // album player, the product playback path). A hand-rolled `fifo_byte`
                    // loop was the first draft; it produced the right bytes but bypassed
                    // the fit gate and the word-copy fast path, and "reuse existing
                    // patterns" is the rule for anything that reaches the speaker.
                    //
                    // Mono in, stereo out: convert_frame packs the left channel from an
                    // i32 window; the right is duplicated into the ring so the DMA's two
                    // channels both carry audio (the album player's shape).
                    let conv_a = synth_counter.read();
                    let mut samples_i32 = [0i32; PULL_BATCH];
                    for i in 0..n {
                        samples_i32[i] = i32::from(staging[i]);
                    }
                    let mut bytes_l = [0u8; PULL_BATCH];
                    let mut bytes_r = [0u8; PULL_BATCH];
                    gba_playback::playback::convert_frame(
                        &samples_i32[..n],
                        &[], // mono: no right input
                        &mut bytes_l[..n],
                        &mut bytes_r,
                    )
                    .map_err(|out_of_range| {
                        agb::eprintln!(
                            "[tts-bench] FAIL sample out of i16 range: {}",
                            out_of_range
                        );
                    })
                    .ok();
                    // Duplicate left into right for the DMA's two channels.
                    bytes_r[..n].copy_from_slice(&bytes_l[..n]);
                    let conv_b = synth_counter.read();
                    cyc_convert += (conv_b - conv_a) as u64;

                    // Fold for hash verification (use the same fold as host witness).
                    // Note: we fold the i16 samples directly, not the FIFO bytes,
                    // to match the host witness's fold_mono_i16le.
                    let fold_a = synth_counter.read();
                    for &s in &staging[..n] {
                        hl.update_i16le(i32::from(s));
                    }
                    let fold_b = synth_counter.read();
                    cyc_fold += (fold_b - fold_a) as u64;
                    // For mono, right channel hash stays at offset basis (unused).

                    let push_a = synth_counter.read();
                    let pushed = critical_section::with(|cs| {
                        FEED.borrow_ref_mut(cs)
                            .push_bytes(&bytes_l[..n], &bytes_r[..n])
                    });
                    let push_b = synth_counter.read();
                    cyc_push += (push_b - push_a) as u64;

                    if let Err(e) = pushed {
                        agb::eprintln!("[tts-bench] FAIL ring push error: {:?}", e);
                        gfx.set_background_palette_colour(0, 0, COLOR_FAIL);
                        loop {
                            gfx.frame().commit();
                        }
                    }

                    total_samples += n;
                }
                Err(e) => {
                    agb::eprintln!("[tts-bench] FAIL pull_frame error: {:?}", e);
                    gfx.set_background_palette_colour(0, 0, COLOR_FAIL);
                    loop {
                        gfx.frame().commit();
                    }
                }
            }
        }

        let synth_end = synth_counter.read();
        synth_counter.stop();
        drop(synth_counter);
        drop(timers_for_counter);
        let synth_cycles = (synth_end - synth_start) as u64;

        agb::println!(
            "[tts-bench] streaming synthesis complete: {} samples in {} pulls ({} zero), stopped on: {}",
            total_samples,
            pulls,
            zero_pulls,
            stopped_on
        );

        // --- The phase breakdown, printed now that every window is closed ---------
        //
        // Each figure is a sum over the walk's iterations; none includes a print, because no print
        // happened inside a window. `parts` is the sum of the accumulators and is compared against
        // `whole`: if they disagree by more than the read overhead, a window leaked into another.
        let parts = cyc_synth + cyc_drain + cyc_idle + cyc_convert + cyc_fold + cyc_push + cyc_flow;
        let drift = if parts > synth_cycles {
            parts - synth_cycles
        } else {
            synth_cycles - parts
        };

        // **The count comes first, on its own line.** Every per-sample figure below is meaningless
        // without it: a run that synthesizes once and drains thirty times has one synthesis, not
        // thirty-one, and the previous measurement hid exactly that by never printing the count.
        let syntheses = source.syntheses();
        agb::println!(
            "[tts-bench] WALK: {} pulls = {} synthesized + {} drained + {} idle; \
             syntheses performed: {}; samples pushed: {}",
            pulls,
            synth_pulls,
            drain_pulls,
            idle_pulls,
            match syntheses {
                Some(n) => n,
                None => u32::MAX, // "not tracked" would need a format; u32::MAX is the sentinel
            },
            total_samples
        );

        agb::println!(
            "[tts-bench] PHASES: synth={} drain={} idle={} convert={} fold={} push={} flow={} (total {})",
            cyc_synth,
            cyc_drain,
            cyc_idle,
            cyc_convert,
            cyc_fold,
            cyc_push,
            cyc_flow,
            parts
        );
        agb::println!(
            "[tts-bench] PHASES: whole-window={} drift={} ({}.{:01}% of the parts) — a large drift means a window leaked",
            synth_cycles,
            drift,
            (drift * 1000 / parts.max(1)) / 10,
            (drift * 1000 / parts.max(1)) % 10
        );

        // The share each phase takes, as permille of the accounted total. Integer throughout: no
        // float and no division on any measured path, per the crate's discipline.
        if parts > 0 {
            let share = |c: u64| (c * 1000 / parts) as u32;
            agb::println!(
                "[tts-bench] PHASE SHARES (permille of {}): synth={}.{}% drain={}.{}% convert={}.{}% fold={}.{}% push={}.{}% flow={}.{}%",
                parts,
                share(cyc_synth) / 10,
                share(cyc_synth) % 10,
                share(cyc_drain) / 10,
                share(cyc_drain) % 10,
                share(cyc_convert) / 10,
                share(cyc_convert) % 10,
                share(cyc_fold) / 10,
                share(cyc_fold) % 10,
                share(cyc_push) / 10,
                share(cyc_push) % 10,
                share(cyc_flow) / 10,
                share(cyc_flow) % 10
            );

            // Per-sample figures. **The denominator is samples SYNTHESIZED for the synth row**, not
            // samples pushed: dividing synthesis cycles by pushed samples understates the cost by
            // however much was synthesized but never reached the ring. The drain row uses its own
            // denominator for the same reason. This is the rule that replaces the old caveat-in-prose.
            if total_samples > 0 {
                let per_sample =
                    |c: u64, n: usize| -> u32 { if n == 0 { 0 } else { (c / (n as u64)) as u32 } };
                agb::println!(
                    "[tts-bench] PER-SAMPLE (cycles/sample): convert={} fold={} push={} flow={} \
                     (over {} pushed samples)",
                    per_sample(cyc_convert, total_samples),
                    per_sample(cyc_fold, total_samples),
                    per_sample(cyc_push, total_samples),
                    per_sample(cyc_flow, total_samples),
                    total_samples
                );
            }
        }

        // The synth phase's spread — the figure a synthesis rate may be built from. min/max/worst-index
        // rather than a mean: the question a flowing producer has to answer is "can any single
        // synthesis outrun the audio period", and a mean cannot answer it.
        if !synth_cost.is_empty() {
            agb::println!(
                "[tts-bench] SYNTH SPREAD over {} synthesizing pulls: min={} c (at {}), max={} c (at {}), sum={} c",
                synth_cost.count,
                synth_cost.min,
                synth_cost.min_index,
                synth_cost.max,
                synth_cost.max_index,
                synth_cost.sum
            );
            // Per synthesized sample. **The denominator is samples SYNTHESIZED, not samples pushed.**
            // The ring holds only part of what the engine produces (smoke text: 16,384 pushed of
            // 47,868 synthesized), so dividing by pushed inflates every figure by that ratio — it
            // turned a 42x RTF into a printed 123x. Both counts are printed so the difference is
            // visible rather than buried in whichever denominator was chosen.
            let synth_denom = source.samples_synthesized();
            if let Some(n) = synth_denom {
                if n > 0 {
                    let period =
                        tts_bench::rate::period_cycles_of::<tts_bench::SelectedClock>().max(1);
                    let c = (synth_cost.sum / n) as u32;
                    agb::println!(
                        "[tts-bench] SYNTH COST: {} cycles over {} synthesizing pulls, \
                         / {} samples SYNTHESIZED = {} c/sample \
                         ({}.{:01}% of one {}-cycle period). [{} samples reached the ring; \
                         dividing by those instead would read {} c/sample]",
                        synth_cost.sum,
                        synth_pulls,
                        n,
                        c,
                        (c as u64 * 1000 / period as u64) / 10,
                        (c as u64 * 1000 / period as u64) % 10,
                        period,
                        total_samples,
                        if total_samples > 0 {
                            (synth_cost.sum / (total_samples as u64)) as u32
                        } else {
                            0
                        }
                    );
                }
            } else {
                agb::eprintln!(
                    "[tts-bench] SYNTH COST: not reported — this backend does not track samples \
                     synthesized, and a rate over pushed samples would be wrong"
                );
            }
            if synth_cost.has_wrap() {
                agb::eprintln!(
                    "[tts-bench] WARNING: a synth window wrapped the 32-bit counter — its max is \
                     \"{}\" (the sentinel), not a measurement",
                    tts_bench::stats::WORST_WRAPPED
                );
            }
        }

        // The drain phase's spread, reported separately so a memmove spike cannot masquerade as a
        // synthesis one. This is the figure that was previously read as a synthesis rate.
        if !drain_cost.is_empty() {
            agb::println!(
                "[tts-bench] DRAIN SPREAD over {} draining pulls (memory moves, NOT synthesis): \
                 min={} c, max={} c, sum={} c",
                drain_cost.count,
                drain_cost.min,
                drain_cost.max,
                drain_cost.sum
            );
        }

        // --- RTF: synthesis cycles against synthesis samples ---------------------------
        //
        // **The denominator is samples SYNTHESIZED.** Dividing by samples *pushed* to the ring
        // inflates every figure by `synthesized / pushed` — for the smoke text, 47,868 synthesized
        // against 16,384 pushed, so a 42x RTF printed as 123x. A rate is only a rate if its
        // denominator counts what was measured, and the ring holding part of the output is exactly
        // the kind of mismatch that makes a figure look plausible while being wrong by ~3x.
        //
        // Both figures are printed because they answer different questions:
        //   whole window — everything this ROM did between opening and closing the counter, which
        //                  includes draining and scaffold work. Kept for continuity with earlier
        //                  runs; it says nothing about the engine.
        //   synth phase  — only the pulls that synthesized. **This is the one that means anything.**
        let tps = tts_bench::ticks_per_sample() as u64;
        let synth_n = source.samples_synthesized();

        match synth_n {
            Some(n) if n > 0 => {
                // The real-time figure: cycles to synthesize N samples, against the cycles it takes
                // the chain to play those same N samples. <= 1.0 is real time or faster.
                let synth_playback_cycles = n * tps;
                let rtf_synth_permille = (cyc_synth * 1000) / synth_playback_cycles.max(1);
                agb::println!(
                    "[tts-bench] RTF (SYNTH phase — the figure that means anything): {} cycles to \
                     synthesize {} samples vs {} playback cycles = {}.{}x real time{}",
                    cyc_synth,
                    n,
                    synth_playback_cycles,
                    rtf_synth_permille / 1000,
                    rtf_synth_permille % 1000,
                    if rtf_synth_permille <= 1000 {
                        " (real time or faster)"
                    } else {
                        " (SLOWER than real time)"
                    }
                );

                // The whole-window figure over the same denominator, so the two are comparable and
                // the gap between them is this scaffold's overhead rather than a denominator change.
                let rtf_all_permille = (synth_cycles * 1000) / synth_playback_cycles.max(1);
                agb::println!(
                    "[tts-bench] RTF (whole window, same denominator — includes draining and \
                     scaffold overhead): {} cycles = {}.{}x real time",
                    synth_cycles,
                    rtf_all_permille / 1000,
                    rtf_all_permille % 1000
                );

                // What the wrong denominator would have said, printed so the correction is visible
                // rather than a silent change to a number that has been quoted around.
                if total_samples > 0 && (total_samples as u64) != n {
                    let pushed_playback = (total_samples as u64) * tps;
                    let rtf_wrong_permille = (cyc_synth * 1000) / pushed_playback.max(1);
                    agb::println!(
                        "[tts-bench] RTF (WRONG denominator, for contrast — {} samples PUSHED \
                         instead of {} SYNTHESIZED): {}.{}x. Any figure quoted from an earlier run \
                         on this basis is inflated by {:.2}x.",
                        total_samples,
                        n,
                        rtf_wrong_permille / 1000,
                        rtf_wrong_permille % 1000,
                        (n as f64 / total_samples as f64)
                    );
                }
            }
            _ => {
                // No synthesized count: refuse to print a rate rather than substituting pushed samples.
                agb::eprintln!(
                    "[tts-bench] RTF: not reported — this backend does not track samples \n                     synthesized, and a rate over pushed samples would be wrong by their ratio"
                );
            }
        }

        // The signal witness, BEFORE arming: are the ring's bytes actually non-zero? A ring
        // full of zeros would play silence even with the chain armed correctly, and "is there
        // signal?" is otherwise answerable only by ear. This consumes one chunk (prime takes
        // the next), which is harmless before arming. On the glottis arm this currently reads
        // 0/0 because the engine emits silence on thumbv4t — a finding recorded in the PR, not
        // a wiring bug: the chain is proven by `served` below.
        {
            // Peek a chunk from *past* glottis's lead-in silence (measured at ~9,474 samples
            // for the smoke text), not the first chunk — the first chunk is silence by design,
            // so witnessing it would always read 0 and prove nothing about whether speech reached
            // the ring. Skip to sample 12,288 (chunk 24) and count non-zero there.
            let (ready, nz_l, nz_r) = critical_section::with(|cs| {
                let mut feed = FEED.borrow_ref_mut(cs);
                let ready = feed.ready();
                let mut l = [0u8; 512];
                let mut r = [0u8; 512];
                // Consume up to the offset, peek one chunk, then... consuming corrupts the
                // ledger for playback. Instead: this witness runs before arming and consumes
                // anyway (prime takes the next chunk), so consume `skip` bytes by taking
                // chunks until we reach the offset, then take one more as the witness.
                // Witness the FIRST chunk without skipping: skipping consumed ~12 KiB of the
                // ring before arming and left only ~6 chunks to play, which is why the first
                // audible run was so short. The "is there speech past the lead-in?" question is
                // answered by the engine-output witness's first-non-zero offset plus `served`;
                // this witness just confirms the ring holds bytes at all.
                let mut l = [0u8; 512];
                let mut r = [0u8; 512];
                let _ = feed.take_chunk(&mut l, &mut r, 512, false);
                (
                    ready,
                    l.iter().filter(|&&b| b != 0).count(),
                    r.iter().filter(|&&b| b != 0).count(),
                )
            });
            agb::println!(
                "[tts-bench] signal witness: ring ready={}, {} / {} non-zero bytes in the first chunk (L / R)",
                ready,
                nz_l,
                nz_r
            );
        }

        // --- Audio chain: prime, enable, arm ----------------------------------
        // For SAM: skip entirely; the batch loop below handles its own arming.
        #[cfg(not(feature = "backend-sam"))]
        {
            // The drain above filled the ring (or stopped when it filled); now hand the
            // chain to the hardware so the samples actually reach the speaker. The album
            // player's order, reduced: prime (the first chunk to the DMA before the first
            // period boundary can ask for one), enable_sound, clear a stale Timer1 IF,
            // register the feeder, arm_audio_chain. A prime that cannot fill a whole chunk
            // is a refusal — arming a chain with no primed buffer starts a starved run.
            // F3a wiring, walk shape: the boot feed completed above, so the
            // producer is done **before arming** — the chain's stop condition
            // is the drained-ring ending (`Starved` with producer-done), the
            // same stop this section recorded when the blind latch existed.
            // Without the wiring a drained walk would re-arm silence forever.
            critical_section::with(|cs| FEEDER_STATE.borrow_ref_mut(cs).producer_done = true);
            if !prime() {
                agb::eprintln!(
                    "[tts-bench] FAIL prime — the ring could not fill a whole chunk; \
                 nothing to play"
                );
                gfx.set_background_palette_colour(0, 0, COLOR_FAIL);
                loop {
                    gfx.frame().commit();
                }
            }
            enable_sound();
            // Clear a stale Timer1 IF *before* the source is enabled: registering the handler
            // sets the IE bit, and a pending bit left by the boot path would enter the feeder
            // before the chain has a period to serve.
            clear_timer1_if();
            // SAFETY: the handler allocates nothing, logs nothing and touches only the statics
            // above — agb's interrupt-handler contract.
            let _handler = unsafe { add_interrupt_handler(Interrupt::Timer1, feeder) };
            // SAFETY: no agb::sound::mixer::Mixer is instantiated in this ROM, so the timers
            // are free to hand over (the album player's reasoning, same crate version).
            let mut timers = unsafe { gba.timers.all_timers() };
            arm_audio_chain(&mut timers, &CHAIN);
            agb::println!("[tts-bench] audio chain armed — playback running");

            // The producer is done feeding (wired above, before arming), but
            // playback is NOT: the ring still holds 4096 samples (8 periods at
            // this rate). The chain-ended latch stays clear so the ISR keeps
            // serving them; it ends playback on its own once the ring drains
            // (a `Starved` with the producer done), rather than being told to
            // stop before the audio has played. Latching `finished` here was
            // the historical bug: the ISR's first read saw finished and
            // stopped re-arming after one chunk, so the DMA ran (the log shows
            // it) but only ~512 samples of the 4096 ever reached the FIFO.

            // Verify against host pin. The pin for "Hello, world!" was established in
            // Step 2's host witness (streaming_deterministic_hash_pin). We synthesize
            // SMOKE_TEXT here which is different, so we compute our own pin and print it.
            // In a future iteration, SMOKE_TEXT will be replaced with the exact text used
            // for the host pin, or the pin will be baked alongside the corpus.
            let rom_pin = hl.finish();
            agb::println!("[tts-bench] output hash: {:#018x}", rom_pin);

            // For now, PASS if we produced any samples. Hash comparison against a known
            // pin requires baking infrastructure (future work). The important thing is that
            // the streaming path runs end-to-end without errors.
            let pass = total_samples > 0;
            let color = if pass { COLOR_PASS } else { COLOR_FAIL };
            gfx.set_background_palette_colour(0, 0, color);

            // The verdict line must start with `[tts-bench] PASS` / `[tts-bench] FAIL`:
            // `make tts-bench` greps for `^\[tts-bench\] PASS`, so a differently-worded
            // verdict makes that target fail even on a healthy ROM. The previous draft
            // printed "[tts-bench] scaffold verdict PASSED", which never matched.
            //
            // The backend name rides along (#303): a surviving log artifact says which
            // engine produced the number, and a stub run is labelled as such so its
            // PASS can never be read as an engine measurement. The label tracks the
            // backend: the stub synthesizes nothing real, while glottis (step 3) does —
            // so "no real synthesis yet" is true of one and false of the other, and a
            // log that says the same thing for both would misreport the glottis run.
            #[cfg(any(feature = "backend-glottis", feature = "backend-sam"))]
            let label = "real synthesis, not yet measured";
            #[cfg(not(any(feature = "backend-glottis", feature = "backend-sam")))]
            let label = "no real synthesis yet";
            agb::eprintln!(
                "[tts-bench] {} — backend={} ({})",
                if pass { "PASS" } else { "FAIL" },
                ActiveBackend::NAME,
                label
            );

            // The playback witness: how many chunks the feeder served. 4096 samples at
            // CHUNK=512 is 8 periods; a served count near 8 means the ring played out, and
            // one near 1 means the chain stopped early (the bug this print exists to catch).
            // Wait long enough for the whole ring to play (8 periods × 23.22 ms ≈ 186 ms,
            // ~11 frames at 60 Hz) before reading, so the count is the final one rather than
            // a mid-playback snapshot. The ISR stops re-arming on Starved now, so this settles.
            for _ in 0..14 {
                gfx.frame().commit();
            }
            let served = critical_section::with(|cs| FEEDER_STATE.borrow_ref(cs).served);
            agb::println!("[tts-bench] feeder served {} chunks", served);
        } // end cfg(not(backend-sam))

        // --- SAM streaming playback: overlapping synthesis and DMA drain (C2b/C2c) -------------
        // Synthesis runs while DMA drains the FEED ring. The main loop pulls from the generic
        // backend and bridges to FEED without blocking on ring-full when the ISR is actively
        // consuming — overlap comes from doing both work between DMA periods. Still polling-based;
        // no new IRQs for synthesis completion.
        //
        // C2c adds cycle-counting instrumentation around synthesis and bridge phases, plus
        // RTF computation. All println! calls are OUTSIDE measured windows to avoid skewing.
        //
        // The F0 leg-1 probe build (`synth-probe`, TTS_PLAN.md) **replaces**
        // this section: the probe measures with the audio chain unarmed (its
        // counter lives on timer2/3 precisely so it never touches the chain's
        // timer0/1 — the collision that made C2c skip its concurrent
        // measurement), so the two arms must not coexist in one boot.
        #[cfg(all(feature = "backend-sam-streaming", not(feature = "synth-probe")))]
        {
            use tts_bench::probe::{Backend as _, TtsSource as _};
            use tts_bench::voice_config;

            let config = voice_config::current_voice_config();

            #[cfg(not(feature = "tts-corpus-text"))]
            const STREAM_TEXT: &str = match option_env!("TTS_SAM_TEXT") {
                Some(s) => s,
                None => "Hello",
            };
            #[cfg(feature = "tts-corpus-text")]
            const STREAM_TEXT: &str = tts_bench::corpus::TEXT;

            agb::println!(
                "[tts-bench] sam-streaming: starting playback for '{}' (speed={} pitch={})",
                STREAM_TEXT,
                config.speed,
                config.pitch
            );

            // F1 — verdict honesty (TTS_PLAN.md). Every streaming leg folds
            // into `pass`; the section ends in exactly one verdict line.
            // Mid-run `sam-streaming: FAIL …` prints name the leg for the
            // human reading the log — only the anchored final line moves the
            // gate (`tts-run-verdict` greps `^[tts-bench] PASS|FAIL`).
            let mut pass = true;
            let mut reason: &'static str = "";

            // Reset ring and feeder state — all of it (F3a): the session's
            // stop condition, underflow count and Tail witness start fresh.
            critical_section::with(|cs| {
                FEED.borrow_ref_mut(cs).reset();
                *FEEDER_STATE.borrow_ref_mut(cs) = FeederState::new();
            });

            let mut source = ActiveBackend::new_source();
            if let Err(e) = source.feed(STREAM_TEXT) {
                pass = false;
                reason = "feed failed";
                agb::eprintln!("[tts-bench] sam-streaming: FAIL feed — {:?}", e);
            } else {
                // Native FIFO bytes end to end (F0 leg 5, TTS_PLAN.md): the
                // producer's `pull_frame_fifo` hands over exactly the bytes
                // the sound FIFO takes — the old i16 staging plus a per-
                // sample `fifo_byte` loop here was ~74 c/sample of pure
                // format churn over bytes that started as bytes.
                let mut fifo_staging = [0u8; PULL_BATCH];
                // The bridge's sample ledger lives in the seam. Since F3a
                // `ledger.pushed` books only bytes the ring actually took and
                // `ledger.dropped` names a give-up loss — the `drain:` line
                // below prints both; F1 folds them into the verdict.
                let mut bridge = SeamLedger::default();
                let mut pulls = 0u32;
                // Producer-side observation, not the contract's term: a pull
                // that found the ring empty while the source still worked.
                // The ruled underflow count is the feeder's, in
                // FEEDER_STATE — the `drain:` line prints that one.
                let mut ring_empty_polls = 0u32;

                // F4 — the streaming content witness (TTS_PLAN.md). One FNV
                // fold over the bytes every *accepted* push handed the ring,
                // at both push sites (the prime loop and the bridge), left
                // plane only — L=R by construction, so one fold is one byte
                // stream, the same canon the host witness folds. Compared
                // against the injected `TTS_EXPECT_STREAM_FOLD` after the
                // terms: a green ledger on a DC-valued stream is exactly what
                // the F4-scout freeze hid (every counter agreed with itself),
                // and this fold is the leg that closes that class for the
                // streaming arm — the sync arm's R0.4 fold never covered it.
                let mut push_fold = Fnv1a64::new();

                // C2c instrumentation: cycle counters for synthesis and bridge phases.
                // arm_audio_chain needs a mutable timer borrow; CycleCounter also needs one.
                // Solution: arm first (before the counter is started), then start the counter
                // with a fresh borrow that lives across the loop.
                let mut max_feed_ready: usize = 0;

                // Prime the FEED ring with initial samples before arming DMA.
                // F1: the push result is booked, not discarded — `primed`
                // counts only bytes the ring actually took, so the verdict's
                // cross-law (`primed + bridge.pushed == ring_pushed`) is a
                // fact and not a hope. A refusal here names a broken ring:
                // the ring was just reset and no consumer is live, so
                // capacity cannot legitimately be short — fail the run.
                //
                // F3b: prime to a cushion, not one chunk. prime() hands the DMA
                // exactly one CHUNK (slot A), so at arm the ring alone carries
                // the producer-vs-drain race: a feeder IRQ that finds less than
                // a chunk is a counted dip. K = 3/4 of the ring = 12,288 B = 24
                // periods ≈ 0.56 s of drain at the 22,046 B/s clock — comfortably
                // past the longest production synthesis burst measured pre-F3b
                // (the per-chunk renderer restart: 4.02 Mc ≈ 0.24 s, smoke). The
                // remaining quarter (4,096 B) is paced-push headroom: the loop
                // can end at worst with 12,287 + 512 = 12,799 B ready — inside
                // the ring, so the refusal FAIL arm below stays a broken-ring
                // witness and never a steady state. A stream shorter than K
                // (hello: 9,245 B) primes whole and arms only once synthesis has
                // finished — its counted window is empty by construction.
                const PRIME_TARGET: usize = RING_SAMPLES * 3 / 4;
                let mut primed = 0usize;
                while primed < PRIME_TARGET {
                    // `is_finished` here means every produced byte has left the
                    // source (generic_backend gates it on an empty ring), so a
                    // break on it cannot strand a byte outside the FEED ring.
                    if source.is_finished() {
                        break;
                    }
                    let n = match source.pull_frame_fifo(&mut fifo_staging) {
                        Some(0) | None => break,
                        Some(n) => n,
                    };
                    let accepted = critical_section::with(|cs| {
                        let mut feed = FEED.borrow_ref_mut(cs);
                        // Mono duplication: the same bytes to both channels,
                        // the identical ring content the old per-sample loop
                        // pushed.
                        if feed
                            .push_bytes(&fifo_staging[..n], &fifo_staging[..n])
                            .is_ok()
                        {
                            n
                        } else {
                            0
                        }
                    });
                    if accepted == 0 {
                        pass = false;
                        reason = "priming push refused on a reset ring";
                        agb::eprintln!(
                            "[tts-bench] sam-streaming: FAIL prime-push — {} bytes refused",
                            n
                        );
                        break;
                    }
                    push_fold.update(&fifo_staging[..accepted]);
                    primed += accepted;
                }

                // Register ISR handler for DMA drain.
                let _handler = unsafe { add_interrupt_handler(Interrupt::Timer1, feeder) };

                // Note: CycleCounter measurement skipped for now to avoid Timer1 interrupt conflict.
                // We'll measure RTF separately after confirming audio playback works.

                // Arm the audio chain.
                if !prime() {
                    pass = false;
                    reason = "prime refused — the ring could not fill a whole chunk";
                    agb::eprintln!(
                        "[tts-bench] sam-streaming: FAIL prime — the ring could not fill a whole chunk"
                    );
                } else {
                    enable_sound();
                    clear_timer1_if();

                    // Arm audio chain (Timer0/1 configured for playback with interrupts enabled).
                    {
                        let mut arm_timers = unsafe { gba.timers.all_timers() };
                        arm_audio_chain(&mut arm_timers, &CHAIN);
                    }

                    // Overlapping loop: synthesize and bridge to FEED while ISR drains.
                    // C2c: cycle counters wrap synthesis (pull_frame) and bridge (convert+push)
                    // separately. No println! inside any measured window.
                    loop {
                        if source.is_finished() {
                            break;
                        }

                        // --- Synthesis phase ---
                        let n = match source.pull_frame_fifo(&mut fifo_staging) {
                            Some(0) => {
                                // Nothing ready right now. Check if FEED is also empty
                                // (underflow) vs just needing another synthesis cycle.
                                let feed_ready =
                                    critical_section::with(|cs| FEED.borrow_ref(cs).ready());
                                if feed_ready > max_feed_ready {
                                    max_feed_ready = feed_ready;
                                }
                                if feed_ready == 0 && !source.is_finished() {
                                    ring_empty_polls += 1;
                                }
                                gfx.frame().commit();
                                continue;
                            }
                            Some(n) => n,
                            None => {
                                // The SAM streaming backend implements the byte
                                // path by construction; losing it is a wiring
                                // failure, named — not a silent i16 fallback.
                                // F1: naming it was not enough. Pre-F1 this
                                // `break` fell straight through the drain path
                                // to `PASS` — the mid-run FAIL line does not
                                // match the harness regex, so the run read
                                // green while confessing in prose.
                                agb::eprintln!(
                                    "[tts-bench] sam-streaming: FAIL — backend lost its native byte path"
                                );
                                pass = false;
                                reason = "backend lost its native byte path";
                                break;
                            }
                        };

                        // --- Bridge phase: hand the producer's bytes to FEED ---
                        // F0 leg 5: no conversion loop — the byte the
                        // renderer emitted is the byte the DMA plays.
                        let mut offset = 0;
                        while offset < n {
                            let batch = (n - offset).min(256);
                            let s = &fifo_staging[offset..offset + batch];

                            // The paced push is the shared seam (`tts_bench::seam::
                            // push_batch_paced`): free-check, one frame commit, spin
                            // with frame commits up to SPIN_LIMIT, ledger booking —
                            // verbatim the pre-extraction block, now reachable by the
                            // F2 host legs. The yield is the frame commit it was.
                            let outcome =
                                seam::push_batch_paced(&mut CsFeed, s, s, &mut bridge, |_access| {
                                    gfx.frame().commit();
                                });
                            // F4: fold the bytes the ring *took*. A Dropped
                            // batch was not taken and is not folded — the
                            // `dropped0` term already fails the run when one
                            // happens, and folding a byte the ring never held
                            // would desync the content witness from its own
                            // ledger.
                            if !matches!(outcome, seam::PushOutcome::Dropped { .. }) {
                                push_fold.update(s);
                            }

                            offset += batch;
                        }

                        // Track max FEED occupancy during bridge phase.
                        let feed_ready = critical_section::with(|cs| FEED.borrow_ref(cs).ready());
                        if feed_ready > max_feed_ready {
                            max_feed_ready = feed_ready;
                        }

                        pulls += 1;
                        // F3b: deliberately no commit here. agb's `commit` ends
                        // in `wait_for_vblank` (agb 0.25.0 display/mod.rs:314-
                        // 317), so a per-pull commit pinned this loop at one
                        // 256-byte pull per video frame — 256 B × 60 Hz =
                        // 15.3 KB/s against the DMA's 22.05 KB/s drain, a
                        // structural deficit no engine speed can out-run (the
                        // pre-F3b reds: hello 7 dips/25 served, smoke 61/157,
                        // the ring pinned at 0-256 B). The loop is synthesis-
                        // paced now. The yields that remain are where the
                        // contract needs them: the Some(0) park above, the
                        // seam's paced push when the ring refuses (one commit
                        // per yield), and the drain loop below. The feeder is
                        // the Timer1 ISR and needs no cooperation; the terminal
                        // commit loop at section end keeps the screen live.
                    }

                    // F3a wiring, streaming shape: the producer is done —
                    // every byte this run will ever produce has been handed
                    // to the paced push. From here a starved period may
                    // legitimately end the chain. While this flag was false
                    // the same starve was transient: the seam kept the
                    // consumer alive on zero-filled silence and counted it.
                    critical_section::with(|cs| {
                        FEEDER_STATE.borrow_ref_mut(cs).producer_done = true;
                    });

                    // Counter was already stopped/dropped before arming audio (album player pattern).
                    // For now, skip RTF measurement during concurrent playback — we'll measure it separately.
                    // The key fix here is that Timer1 interrupts now work, so audio should play.
                    let tps = tts_bench::ticks_per_sample() as u64;
                    // RTF = synthesis cycles / (samples × ticks_per_sample)
                    let rtf_numerator = cyc_synth;
                    let rtf_denominator = (bridge.pushed as u64).saturating_mul(tps);
                    let rtf_permille = if rtf_denominator > 0 {
                        (rtf_numerator.saturating_mul(1000)) / rtf_denominator
                    } else {
                        0
                    };

                    agb::println!(
                        "[tts-bench] sam-streaming: complete — {} samples pushed in {} pulls, ring_empty_polls={}",
                        bridge.pushed,
                        pulls,
                        ring_empty_polls
                    );
                    agb::println!(
                        "[tts-bench] sam-streaming: max_feed_ready={}/{}",
                        max_feed_ready,
                        RING_SAMPLES
                    );

                    // Drain to producer-done (F3a). Under the ruled contract
                    // a full ring is the steady state, so at producer-done the
                    // ring can hold up to its whole capacity: 16,384 samples
                    // over 512-byte periods at ~0.7 periods per video frame
                    // is ≈45 frames. The leash is a named bound, never an
                    // open-ended wait (R0's rule: a loop that can only hang is
                    // not an assertion), and `drained=no` names a run that hit
                    // it.
                    let mut drain_frames = 0u32;
                    let drained = loop {
                        let ended = critical_section::with(|cs| {
                            FEEDER_STATE.borrow_ref(cs).finished && FEED.borrow_ref(cs).ready() == 0
                        });
                        if ended {
                            break true;
                        }
                        if drain_frames >= 240 {
                            break false;
                        }
                        drain_frames += 1;
                        gfx.frame().commit();
                    };

                    let served = critical_section::with(|cs| FEEDER_STATE.borrow_ref(cs).served);
                    agb::println!("[tts-bench] sam-streaming: feeder served {} chunks", served);

                    // The F3a drain witness (TTS_PLAN.md F3a falsification):
                    // the ruled contract's counters on one line, read after
                    // the chain ended. `underflows` is the feeder's own count
                    // (the contract's term); `ended=` names which
                    // producer-done ending fired; `drained=` says the ring
                    // emptied inside the leash. Whatever these say about RTF
                    // is F3b/F6's input — the line's job is to be honest.
                    let (ring_pushed, ring_consumed, ring_ready) = critical_section::with(|cs| {
                        let feed = FEED.borrow_ref(cs);
                        (feed.pushed(), feed.consumed(), feed.ready())
                    });
                    let fstate = critical_section::with(|cs| *FEEDER_STATE.borrow_ref(cs));
                    agb::println!(
                        "[tts-bench] sam-streaming: drain: produced={} pushed={} dropped={} \
                         ring_pushed={} consumed={} ready={} underflows={} served={} \
                         ended={} drained={}",
                        bridge.produced,
                        bridge.pushed,
                        bridge.dropped,
                        ring_pushed,
                        ring_consumed,
                        ring_ready,
                        fstate.underflows,
                        fstate.served,
                        if fstate.ended_on_tail {
                            "tail"
                        } else {
                            "empty-stop"
                        },
                        if drained { "yes" } else { "no" }
                    );

                    // F1 — the ledger folds into the verdict (TTS_PLAN.md).
                    // The three laws are F3a's ledger laws read after the
                    // chain ended: the bridge books every produced byte
                    // exactly once (`pushed + dropped == produced`), the ring
                    // returns what it took (`pushed == consumed + ready`),
                    // and the two ledgers meet at the single push sites
                    // (`primed + bridge.pushed == ring_pushed`). Loss is
                    // never booked; the run ends only on producer-done with
                    // the ring emptied inside the leash. `underflows == 0` is
                    // the ruled acceptance term (user ruling 2027-01-01,
                    // option (c) — zero, not a bound). Pre-F3b this gate ran
                    // RED at hello=7 dips / sentence=61 (the "sentence=23"
                    // once quoted here was stale — re-measured on the
                    // Milestone-A burst shape); F3b closed it by pacing the
                    // producer by synthesis and priming the ring to a
                    // cushion (TTS_PLAN.md), no engine change. A run that
                    // dips into silence can still never read PASS.
                    let law_bridge = bridge.pushed + bridge.dropped == bridge.produced;
                    let law_ring = ring_pushed == ring_consumed + ring_ready;
                    let law_cross = primed + bridge.pushed == ring_pushed;
                    let clean_drop = bridge.dropped == 0;
                    let ended = fstate.finished;
                    let emptied = drained && ring_ready == 0;
                    let no_dips = fstate.underflows == 0;
                    let mark = |b: bool| if b { "[PASS]" } else { "[FAIL]" };
                    agb::println!(
                        "[tts-bench] sam-streaming: terms: bridge={} ring={} cross={} \
                         dropped0={} ended={} drained={} underflows0={}",
                        mark(law_bridge),
                        mark(law_ring),
                        mark(law_cross),
                        mark(clean_drop),
                        mark(ended),
                        mark(emptied),
                        mark(no_dips)
                    );
                    let terms_ok = law_bridge
                        && law_ring
                        && law_cross
                        && clean_drop
                        && ended
                        && emptied
                        && no_dips;
                    if !terms_ok && reason.is_empty() {
                        reason = "ledger terms failed — see the terms: line";
                    }
                    pass &= terms_ok;

                    // F4 — the content witness, in the artifact's own verdict
                    // (the R0.4 pattern, streaming canon). `push_fold` covers
                    // the bytes this run's ring accepted; the expectation is
                    // the host streaming fold (`tts-fifo-witness --stream`)
                    // for the same fixture at the same baked voice, injected
                    // by `make tts-bench-rom`. With the seven terms green the
                    // fold is over the entire stream by construction
                    // (`primed + bridge.pushed == ring_pushed`, `dropped == 0`),
                    // so MATCH means the ROM played exactly the streaming
                    // canon — a re-introduced conversion drift, a truncation,
                    // or a stuck write cursor diverges here, not in prose.
                    let got_fold = push_fold.finish();
                    let fold_ok = match option_env!("TTS_EXPECT_STREAM_FOLD") {
                        Some(raw) => {
                            let trimmed =
                                raw.trim().trim_start_matches("0x").trim_start_matches("0X");
                            match u64::from_str_radix(trimmed, 16) {
                                Ok(expected) => {
                                    let ok = got_fold == expected;
                                    agb::println!(
                                        "[tts-bench] sam-streaming: fold pushed={:#018x} \
                                         expected={:#018x} {}",
                                        got_fold,
                                        expected,
                                        if ok { "MATCH" } else { "MISMATCH" }
                                    );
                                    ok
                                }
                                Err(_) => {
                                    agb::eprintln!(
                                        "[tts-bench] sam-streaming: fold pushed={:#018x} — \
                                         expected witness unparsable: '{}'",
                                        got_fold,
                                        raw
                                    );
                                    false
                                }
                            }
                        }
                        None => {
                            agb::println!(
                                "[tts-bench] sam-streaming: fold pushed={:#018x} — no \
                                 TTS_EXPECT_STREAM_FOLD in this build (make tts-bench-rom \
                                 always injects one for a streaming arm)",
                                got_fold
                            );
                            true
                        }
                    };
                    if !fold_ok && reason.is_empty() {
                        reason = "stream fold mismatch — the bytes the ring took are not the host streaming canon";
                    }
                    pass &= fold_ok;

                    teardown_audio();
                }
            }

            // F1: exactly one verdict line per streaming run, folded from
            // every leg. A failed feed/prime once fell through with NO
            // verdict line at all — the harness then paid the whole leash
            // before failing as "no verdict"; such runs now end by name.
            gfx.set_background_palette_colour(0, 0, if pass { COLOR_PASS } else { COLOR_FAIL });
            if pass {
                agb::eprintln!("[tts-bench] PASS — backend=sam-streaming");
            } else {
                agb::eprintln!("[tts-bench] FAIL — backend=sam-streaming: {}", reason);
            }
        } // end cfg(backend-sam-streaming)

        // --- F0 leg 1: on-target synthesis phase probes (TTS_PLAN.md) --------------------
        //
        // The judgment rule (≤ ~600 c/sample keeps `SamClock`; ≥ ~700 elects
        // the leg-0 fallback) needs *where* the ~800 c/sample sits, and one
        // `synth=` total cannot say. This section walks the production
        // producer seam (`GenericTtsBackend::pull_frame` → front end →
        // `render_next` → widen → residual shift → internal ring; then the
        // same `fifo_byte` + `seam::push_batch_paced` bridge into the same
        // `FEED` ring) with a **modelled** consumer — `seam::feeder_period`
        // driven by the producer exactly when space is needed — and the audio
        // chain unarmed, so no audio IRQ can misattribute its cycles into a
        // synthesis window. That is C2c's timer collision made structurally
        // impossible rather than skipped: the probe's counter is
        // timer2/timer3 (`synth_probe`), timer0/1 are never programmed here.
        //
        // Rule 8 (do not measure inside what you measure): counter reads
        // happen only at per-text, per-pull and per-batch boundaries — never
        // per sample. The per-sample constituents the plan names (widen, the
        // residual shift, the internal ring moves, the FIFO conversion) are
        // *calibrated on target* over their exact production shapes (CALIB),
        // counted per-path by the renderer hooks (`synth_probe::RendererStats`
        // — integer increments, flushed on drop), and derived by named
        // subtraction from the synthesis span. Every derived figure is
        // labelled `≈` with its bound printed beside it. Nothing prints
        // inside a window. If the phase windows cannot explain ≥ 90 % of the
        // walk's own total, the run FAILs by name: a probe that does not add
        // up is not evidence.
        #[cfg(feature = "synth-probe")]
        {
            use tts_bench::probe::{Backend as _, PullPhase, TtsSource as _};
            use tts_bench::seam::PushOutcome;
            use tts_bench::synth_probe;

            // The fixture selection mirrors the streaming section's exactly,
            // so the probe prices what the listener's ROM will run.
            #[cfg(not(feature = "tts-corpus-text"))]
            const PROBE_TEXT: &str = match option_env!("TTS_SAM_TEXT") {
                Some(t) => t,
                None => "Hello",
            };
            #[cfg(feature = "tts-corpus-text")]
            const PROBE_TEXT: &str = tts_bench::corpus::TEXT;

            agb::println!(
                "[tts-bench] synth-probe: F0 leg-1 phase accounting for '{}' (chain unarmed)",
                PROBE_TEXT
            );

            // SAFETY: the playback section's argument, strengthened — no agb
            // mixer exists in this ROM and this section never calls
            // `arm_audio_chain`, so timers 0–3 are unclaimed.
            {
                let mut timers = unsafe { gba.timers.all_timers() };
                synth_probe::start(&mut timers);
            }

            // Preflight: an instrument that silently reads zero is the
            // failure mode this section already lived through once (a wrong
            // register map printed a screen of zeros and garbage and still
            // PASSed). The composite must advance across a short spin, or the
            // run FAILs by name before a single figure is believed.
            {
                let t0 = synth_probe::now();
                let mut spin = 0u32;
                while spin < 5000 {
                    spin = spin.wrapping_add(1);
                }
                let t1 = synth_probe::now();
                if t1 == t0 {
                    agb::eprintln!(
                        "[tts-bench] FAIL — backend=synth-probe: timer2/3 composite did not advance (reads {})",
                        t0
                    );
                    gfx.set_background_palette_colour(0, 0, COLOR_FAIL);
                    loop {
                        gfx.frame().commit();
                    }
                }
                agb::println!(
                    "[tts-bench] synth-probe: PREFLIGHT composite advanced {} -> {} (spin {})",
                    t0,
                    t1,
                    spin
                );
            }

            // ---- CALIB: per-sample rates over the exact production shapes ----
            //
            // Three reps each over 512 units (one DMA period's worth), min and
            // max kept: the min is the rate, the spread feeds the DERIVED
            // bound. `cal_sink` is printed on the CALIB line so no loop can
            // be optimized away.
            const CAL_BATCH: usize = 512;
            let mut cal_sink: i64 = 0;
            let mut widen_src = [0i16; CAL_BATCH];
            {
                let mut k = 0i16;
                for s in widen_src.iter_mut() {
                    k = k.wrapping_add(37);
                    *s = k;
                }
            }
            let mut widen_dst = [0i16; CAL_BATCH];
            let mut cal_widen = (u64::MAX, 0u64);
            for _ in 0..3 {
                let a = synth_probe::now();
                for i in 0..CAL_BATCH {
                    widen_dst[i] = widen_src[i].wrapping_sub(128).wrapping_mul(256);
                }
                let c = u64::from(synth_probe::delta(a, synth_probe::now()));
                cal_widen = (cal_widen.0.min(c), cal_widen.1.max(c));
                cal_sink += i64::from(widen_dst[CAL_BATCH - 1]);
            }
            let mut fifo_dst = [0u8; CAL_BATCH];
            let mut cal_fifo = (u64::MAX, 0u64);
            for _ in 0..3 {
                let a = synth_probe::now();
                for i in 0..CAL_BATCH {
                    fifo_dst[i] = gba_playback::playback::fifo_byte(i32::from(widen_src[i]));
                }
                let c = u64::from(synth_probe::delta(a, synth_probe::now()));
                cal_fifo = (cal_fifo.0.min(c), cal_fifo.1.max(c));
                cal_sink += i64::from(fifo_dst[0]);
            }
            // The residual shift, at a mid-buffer residue on purpose: the
            // renderer shifts ~0 samples on production batch sizes (STATS
            // counts it) — the *rate* still has to be real when it shifts.
            let mut sh_src = [0u8; CAL_BATCH];
            let mut sh_dst = [0u8; CAL_BATCH];
            {
                let mut k = 0u8;
                for s in sh_src.iter_mut() {
                    k = k.wrapping_add(11);
                    *s = k;
                }
            }
            const SHIFT_HEAD: usize = 131;
            let mut cal_shift = (u64::MAX, 0u64);
            for _ in 0..3 {
                let a = synth_probe::now();
                sh_dst[..CAL_BATCH - SHIFT_HEAD].copy_from_slice(&sh_src[SHIFT_HEAD..]);
                let c = u64::from(synth_probe::delta(a, synth_probe::now()));
                cal_shift = (cal_shift.0.min(c), cal_shift.1.max(c));
                cal_sink += i64::from(sh_dst[0]);
            }
            // One write+read of the *internal* ring (the `ByteRing` the
            // backend uses since F0 leg 5) per sample — the move the walk's
            // synth phase contains twice (write in render, read into the
            // hand-off staging).
            let mut tring = tts_bench::byte_ring::ByteRing::new(2048);
            let mut ring_src = [0u8; CAL_BATCH];
            {
                let mut k = 0u8;
                for s in ring_src.iter_mut() {
                    k = k.wrapping_add(53);
                    *s = k;
                }
            }
            let mut ring_dst = [0u8; CAL_BATCH];
            let mut cal_ring = (u64::MAX, 0u64);
            for _ in 0..3 {
                let a = synth_probe::now();
                cal_sink += tring.write(&ring_src) as i64;
                cal_sink += tring.read(&mut ring_dst) as i64;
                let c = u64::from(synth_probe::delta(a, synth_probe::now()));
                cal_ring = (cal_ring.0.min(c), cal_ring.1.max(c));
            }
            let cal_read = {
                let mut acc = 0u32;
                let a = synth_probe::now();
                for _ in 0..128 {
                    acc ^= synth_probe::now();
                }
                cal_sink += i64::from(acc);
                u64::from(synth_probe::delta(a, synth_probe::now())) / 128
            };

            /// (whole, tenth) of `total / n` for `{w}.{t}` printing.
            fn tenth(total: u64, n: u64) -> (u64, u64) {
                if n == 0 {
                    (0, 0)
                } else {
                    let x = total.saturating_mul(10) / n;
                    (x / 10, x % 10)
                }
            }
            let cw = tenth(cal_widen.0, CAL_BATCH as u64);
            let cf = tenth(cal_fifo.0, CAL_BATCH as u64);
            let csh = tenth(cal_shift.0, (CAL_BATCH - SHIFT_HEAD) as u64);
            let cr = tenth(cal_ring.0, CAL_BATCH as u64);
            agb::println!(
                "[tts-bench] synth-probe: CALIB c/read={} c/widen={}.{}..{} c/fifo={}.{}..{} c/shift={}.{}..{} c/ringmove={}.{}..{} sink={}",
                cal_read,
                cw.0,
                cw.1,
                cal_widen.1 / CAL_BATCH as u64,
                cf.0,
                cf.1,
                cal_fifo.1 / CAL_BATCH as u64,
                csh.0,
                csh.1,
                cal_shift.1 / (CAL_BATCH - SHIFT_HEAD) as u64,
                cr.0,
                cr.1,
                cal_ring.1 / CAL_BATCH as u64,
                cal_sink
            );

            // ---- WALK: production seam, modelled DMA, one fixture ----
            synth_probe::reset();
            critical_section::with(|cs| FEED.borrow_ref_mut(cs).reset());
            let mut source = ActiveBackend::new_source();

            let mut fifo_staging = [0u8; PULL_BATCH];
            let mut slot_l = [0u8; CHUNK];
            let mut slot_r = [0u8; CHUNK];
            let mut bridge = SeamLedger::default();
            // The feeder state lives in the section's static, not a local:
            // the `drain_period` closure below and the producer's
            // producer-done assignments both touch it, and a captured local
            // would make that a borrow-check conflict. The static is the
            // production site too — only the DMA and the ISR are missing.
            critical_section::with(|cs| {
                let mut st = FEEDER_STATE.borrow_ref_mut(cs);
                *st = FeederState::new();
            });

            let cyc_feed;
            let mut cyc_synth = 0u64;
            let mut cyc_drain = 0u64;
            let mut cyc_idle = 0u64;
            let mut cyc_conv = 0u64;
            let mut cyc_push = 0u64;
            let mut cyc_consumer = 0u64;
            let mut pulls = 0u32;
            let mut synth_pulls = 0u32;
            let mut drain_pulls = 0u32;
            let mut idle_pulls = 0u32;
            let mut batches = 0u32;
            let mut periods = 0u32;
            let mut starve_periods = 0u32;
            let mut pulled_samples = 0u64;
            let mut synth_samples = 0u64;
            let mut pushed_bytes = 0u64;
            let mut synth_worst = 0u64;
            let mut synth_worst_n = 0usize;
            let mut synth_cost = SynthCost::new();
            let mut failed: Option<&str> = None;

            // One modelled DMA period: the production `feeder_period` over
            // the production `FEED`, minus the DMA and the ISR. The stop bit
            // distinguishes the chain's end from a starved period.
            let mut drain_period = || -> (bool, bool) {
                let a = synth_probe::now();
                let (took, stop) = critical_section::with(|cs| {
                    let mut feed = FEED.borrow_ref_mut(cs);
                    let mut fstate = FEEDER_STATE.borrow_ref_mut(cs);
                    let (chunk, action) = seam::feeder_period(
                        &mut *feed,
                        &mut *fstate,
                        &mut slot_l,
                        &mut slot_r,
                        CHUNK,
                    );
                    (
                        !matches!(chunk, Chunk::Starved),
                        matches!(action, FeederAction::Stop),
                    )
                });
                cyc_consumer += u64::from(synth_probe::delta(a, synth_probe::now()));
                periods += 1;
                if !took {
                    starve_periods += 1;
                }
                (took, stop)
            };

            let whole_a = synth_probe::now();
            {
                let a = synth_probe::now();
                let r = source.feed(PROBE_TEXT);
                cyc_feed = u64::from(synth_probe::delta(a, synth_probe::now()));
                if r.is_err() {
                    failed = Some("feed refused the probe text");
                }
            }

            let mut done = false;
            let mut iters = 0u32;
            while !done && failed.is_none() {
                iters += 1;
                if iters > 200_000 {
                    // ~9k iterations carry the whole corpus walk; this leash
                    // fires only on a livelock, and the WALK line prints the
                    // progress counters that name where.
                    failed = Some("walk leash fired (see WALK counters)");
                    break;
                }

                let p_a = synth_probe::now();
                let pulled = source.pull_frame_fifo(&mut fifo_staging);
                let p_c = u64::from(synth_probe::delta(p_a, synth_probe::now()));
                match pulled {
                    None => {
                        failed = Some("the SAM streaming backend lost its native byte path");
                    }
                    Some(0) => {
                        cyc_idle += p_c;
                        idle_pulls += 1;
                        if source.is_finished() {
                            critical_section::with(|cs| {
                                FEEDER_STATE.borrow_ref_mut(cs).producer_done = true;
                            });
                            done = true;
                        } else {
                            // The only way to make room for a stalled
                            // producer is the consumer — the F3a shape.
                            drain_period();
                        }
                    }
                    Some(n) => {
                        pulled_samples += n as u64;
                        pulls += 1; // The existing taxonomy, unchanged: a synthesis rate
                        // is built from the Synthesized phase only.
                        match source.last_pull().map(|r| r.phase) {
                            Some(PullPhase::Synthesized) => {
                                cyc_synth += p_c;
                                synth_pulls += 1;
                                synth_samples += n as u64;
                                synth_cost.record(pulls, p_c.min(u32::MAX as u64) as u32);
                                if p_c > synth_worst {
                                    synth_worst = p_c;
                                    synth_worst_n = n;
                                }
                            }
                            Some(PullPhase::Drained) => {
                                cyc_drain += p_c;
                                drain_pulls += 1;
                            }
                            _ => {
                                cyc_idle += p_c;
                                idle_pulls += 1;
                            }
                        }
                        // The bridge in the production shape (F0 leg 5):
                        // 256-byte batches of the producer's own FIFO bytes,
                        // the paced push. There is no conversion phase any
                        // more — the FIFO encoding is the producer's single
                        // `x ^ 0x80` — so the `conv` window stays honestly
                        // zero: that zero *is* the leg-5 result. The yield
                        // remains the modelled DMA — never a frame commit,
                        // whose vblank wait would dominate its own window.
                        let mut off = 0;
                        while off < n && failed.is_none() {
                            let b = (n - off).min(256);
                            let s = &fifo_staging[off..off + b];
                            let s_a = synth_probe::now();
                            let outcome =
                                seam::push_batch_paced(&mut CsFeed, s, s, &mut bridge, |_access| {
                                    drain_period();
                                });
                            cyc_push += u64::from(synth_probe::delta(s_a, synth_probe::now()));
                            batches += 1;
                            match outcome {
                                PushOutcome::Dropped { .. } => {
                                    // Against a live, draining consumer the
                                    // give-up arm is a contract violation —
                                    // the F3a rule, enforced by measurement.
                                    failed =
                                        Some("the seam DROPPED a batch against a live consumer");
                                }
                                PushOutcome::Pushed | PushOutcome::PushedAfterWait { .. } => {
                                    pushed_bytes += b as u64;
                                }
                            }
                            off += b;
                        }
                        // Stay under capacity the way an armed DMA would.
                        while failed.is_none()
                            && critical_section::with(|cs| FEED.borrow_ref(cs).ready()) >= CHUNK
                        {
                            drain_period();
                        }
                    }
                }
            }

            // Producer done: run the chain out the way the ISR would — the
            // tail, then the Stop state. Leashed like every other wait here.
            if failed.is_none() {
                critical_section::with(|cs| {
                    FEEDER_STATE.borrow_ref_mut(cs).producer_done = true;
                });
                let mut guard = 0u32;
                loop {
                    let (_took, stop) = drain_period();
                    if stop {
                        break;
                    }
                    guard += 1;
                    if guard > 200_000 {
                        failed = Some("end-drain leash fired");
                        break;
                    }
                }
            }
            let whole = u64::from(synth_probe::delta(whole_a, synth_probe::now()));

            // ---- Report ----
            let snap = synth_probe::snapshot();
            let parts = cyc_feed
                .saturating_add(cyc_synth)
                .saturating_add(cyc_drain)
                .saturating_add(cyc_idle)
                .saturating_add(cyc_conv)
                .saturating_add(cyc_push)
                .saturating_add(cyc_consumer);
            let drift = if whole >= parts {
                whole - parts
            } else {
                parts - whole
            };
            if failed.is_none() && whole > 0 && drift > whole / 10 {
                failed = Some(
                    "phase windows drifted >10% of the walk — the probe cannot explain its own total",
                );
            }

            agb::println!(
                "[tts-bench] synth-probe: WALK pulls={} synth={} drain={} idle={} batches={} periods={} starves={} pulled={} synth_samples={} pushed={} iters={}",
                pulls,
                synth_pulls,
                drain_pulls,
                idle_pulls,
                batches,
                periods,
                starve_periods,
                pulled_samples,
                synth_samples,
                pushed_bytes,
                iters
            );
            agb::println!(
                "[tts-bench] synth-probe: PHASES feed={} synth={} drain={} idle={} conv={} push={} consumer={} whole={} drift={}",
                cyc_feed,
                cyc_synth,
                cyc_drain,
                cyc_idle,
                cyc_conv,
                cyc_push,
                cyc_consumer,
                whole,
                drift
            );
            agb::println!(
                "[tts-bench] synth-probe: STATS renderers={} render_calls={} rendered={} widened={} bytes_out={} shifted={} front(recite={} parse={} prepare={}) frontpool(allocs={} bytes={})",
                snap.renderers_built,
                snap.render_calls,
                snap.rendered_samples,
                snap.widened_samples,
                snap.bytes_out,
                snap.shifted_samples,
                snap.reciter_cyc,
                snap.parse_cyc,
                snap.prepare_cyc,
                snap.pool_allocs,
                snap.pool_bytes
            );
            // F0 leg 5 split: the sam-lite core at unit boundaries — the work
            // window (mix, write), the unit tail after it (book), and the
            // renderer's appended output as the raw timetable advance. Rates
            // are per OUTPUT sample, the same denominator RATES uses; writes
            // ≠ samples — `ary` writes 5 bytes over a ~3.24-sample advance
            // (TIMETABLE[0][0]=162), the write-ahead overlap that inflated
            // the leg-1 core denominator ~1.5×.
            let core_reads = 4 * u64::from(snap.voiced_units) + 3 * u64::from(snap.unvoiced_units);
            // Voiced totals are exactly mix + write; whatever `total` carries
            // beyond them is the unvoiced units' window (their `render_sample`).
            let other_core = u64::from(snap.core_total_c)
                .saturating_sub(u64::from(snap.core_mix_c))
                .saturating_sub(u64::from(snap.core_write_c));
            let out_n = synth_samples.max(1);
            let ct = tenth(u64::from(snap.core_total_c), out_n);
            let cm = tenth(u64::from(snap.core_mix_c), out_n);
            let cwr = tenth(u64::from(snap.core_write_c), out_n);
            let cb = tenth(u64::from(snap.core_book_c), out_n);
            let co = tenth(other_core, out_n);
            agb::println!(
                "[tts-bench] synth-probe: CORE units(v/u/skip)={}/{}/{} adv_units={} adv/50={} out={}",
                snap.voiced_units,
                snap.unvoiced_units,
                snap.skipped_units,
                snap.core_pos_units,
                u64::from(snap.core_pos_units) / 50,
                synth_samples
            );
            agb::println!(
                "[tts-bench] synth-probe: CORE cycles total={} mix={} write={} book={} unv≈{}",
                snap.core_total_c,
                snap.core_mix_c,
                snap.core_write_c,
                snap.core_book_c,
                other_core
            );
            agb::println!(
                "[tts-bench] synth-probe: CORE c/out-sample total={}.{} mix={}.{} write={}.{} book={}.{} unv≈{}.{} (unit reads≈{}, priced into DERIVED reads)",
                ct.0,
                ct.1,
                cm.0,
                cm.1,
                cwr.0,
                cwr.1,
                cb.0,
                cb.1,
                co.0,
                co.1,
                core_reads
            );
            let rs = tenth(cyc_synth, synth_samples);
            let rd = tenth(cyc_drain, pulled_samples.saturating_sub(synth_samples));
            // F0 leg 5 note: `pushed_bytes` counts one side (bytes == mono
            // samples). The leg-1 reading divided this by two — inflating
            // conv/push per-sample rates ×2; denominators are honest here.
            let rc = tenth(cyc_conv, pushed_bytes.max(1));
            let rp = tenth(cyc_push, pushed_bytes.max(1));
            let rcons = tenth(cyc_consumer, periods as u64);
            agb::println!(
                "[tts-bench] synth-probe: RATES c/sample synth={}.{} drain={}.{} conv={}.{} push={}.{} | c/period consumer={}.{}",
                rs.0,
                rs.1,
                rd.0,
                rd.1,
                rc.0,
                rc.1,
                rp.0,
                rp.1,
                rcons.0,
                rcons.1
            );
            // The synthesis span decomposed: front end (measured directly),
            // the per-sample constituents (count × calibrated rate), and
            // whatever the renderer core actually costs left over.
            let frontend = u64::from(snap.reciter_cyc)
                + u64::from(snap.parse_cyc)
                + u64::from(snap.prepare_cyc);
            // F0 leg 4 PR B — the allocator row, in cycles (TTS_PLAN.md's
            // PR B amendment). Renderer construction is where the SAM arm
            // allocates on the production walk: per chunk the front-end
            // `Vec`s (inside the spans above), the `IncrementalSamRenderer`
            // assembly, and `OutputBuffer::new(16384)` + the 128-prefill
            // (the sub-window); the previous chunk's ~20.5 KB free happens
            // just before, inside a pull window. Sums amortize against the
            // same denominator RATES/CORE use; the max is the chunk-boundary
            // burst in periods, because F1's zero-underflow acceptance is a
            // max-cost property — an average can read ~0 while the boundary
            // still dips. `rest` is what the build window holds beyond the
            // front-end spans and the prefill sub-window, by named
            // subtraction — the assembly/allocator bookkeeping share.
            let period_c =
                u64::from(tts_bench::rate::period_cycles_of::<tts_bench::SelectedClock>());
            let build_rest = u64::from(snap.build_c)
                .saturating_sub(frontend)
                .saturating_sub(u64::from(snap.prefill_c));
            agb::println!(
                "[tts-bench] synth-probe: ALLOC builds={} build(sum/min/max)={}/{}/{} prefill(sum/min/max)={}/{}/{} rest={}",
                snap.renderers_built,
                snap.build_c,
                snap.build_min_c,
                snap.build_max_c,
                snap.prefill_c,
                snap.prefill_min_c,
                snap.prefill_max_c,
                build_rest
            );
            let br = tenth(u64::from(snap.build_c), out_n);
            let pr = tenth(u64::from(snap.prefill_c), out_n);
            let rr = tenth(build_rest, out_n);
            let wp = tenth(u64::from(snap.build_max_c), period_c.max(1));
            agb::println!(
                "[tts-bench] synth-probe: ALLOC c/out-smp build≈{}.{} prefill≈{}.{} rest≈{}.{} | worst build {} c = {}.{} periods",
                br.0,
                br.1,
                pr.0,
                pr.1,
                rr.0,
                rr.1,
                snap.build_max_c,
                wp.0,
                wp.1
            );
            let widen_est = u64::from(snap.widened_samples) * cal_widen.0 / CAL_BATCH as u64;
            let shift_est = u64::from(snap.shifted_samples) * cal_shift.0 / CAL_BATCH as u64;
            let ring_est = u64::from(snap.rendered_samples) * cal_ring.0 / CAL_BATCH as u64;
            let probe_reads = 2 * (u64::from(pulls) + u64::from(batches) + u64::from(periods))
                // PR B adds one clock pair per construction (ba/bb).
                + 5 * u64::from(snap.renderers_built)
                + core_reads;
            let reads_est = probe_reads * cal_read;
            let render_est = (cyc_synth as i64
                - frontend as i64
                - widen_est as i64
                - shift_est as i64
                - ring_est as i64
                - reads_est as i64)
                .max(0) as u64;
            let bound = u64::from(snap.widened_samples) * (cal_widen.1 - cal_widen.0)
                / CAL_BATCH as u64
                + u64::from(snap.shifted_samples) * (cal_shift.1 - cal_shift.0) / CAL_BATCH as u64
                + u64::from(snap.rendered_samples) * (cal_ring.1 - cal_ring.0) / CAL_BATCH as u64
                + reads_est;
            agb::println!(
                "[tts-bench] synth-probe: DERIVED synth={} − frontend={} − widen≈{} − shift≈{} − ring≈{} − reads≈{} → render_core≈{} (bound≈{})",
                cyc_synth,
                frontend,
                widen_est,
                shift_est,
                ring_est,
                reads_est,
                render_est,
                bound
            );
            // Attribution close-out (F0 leg 5): the window-derived core,
            // nested four deep — `spans` (unit work windows + tails) sit
            // inside `fill` (render_next entry guards/exit glue too), which
            // sits inside `calls` (the drain wrapper too), which sits inside
            // the window (the pull loop + ring hand-off around them). Each Δ
            // names exactly one layer's unexplained cost.
            let span_c = u64::from(snap.core_total_c) + u64::from(snap.core_book_c);
            let fill_c = u64::from(snap.fill_c);
            let call_c = u64::from(snap.call_c);
            let d_entry = (fill_c as i64 - span_c as i64).max(0) as u64;
            let d_wrap = (call_c as i64 - fill_c as i64).max(0) as u64;
            let between = (render_est as i64 - call_c as i64).max(0) as u64;
            agb::println!(
                "[tts-bench] synth-probe: CORE identity window≈{} calls={} fill={} spans={}",
                render_est,
                call_c,
                fill_c,
                span_c
            );
            agb::println!(
                "[tts-bench] synth-probe: CORE Δ entry/exit≈{} ({}‰) wrapper≈{} ({}‰) between≈{} ({}‰) [of window, each its own layer]",
                d_entry,
                d_entry.saturating_mul(1000) / render_est.max(1),
                d_wrap,
                d_wrap.saturating_mul(1000) / render_est.max(1),
                between,
                between.saturating_mul(1000) / render_est.max(1)
            );
            // Wrapper distribution: uniform per-call cost reads min≈max;
            // min≪max names a heavy tail (one event class pays, most calls
            // do not) and retargets the optimization accordingly.
            agb::println!(
                "[tts-bench] synth-probe: CORE wrapper c/call mean={} min={} max={} n={}",
                d_wrap / u64::from(snap.wrap_n.max(1)),
                snap.wrap_min_c,
                snap.wrap_max_c,
                snap.wrap_n
            );
            let period_c = (CHUNK as u64).saturating_mul(u64::from(tts_bench::ticks_per_sample()));
            let worst_permille = if period_c > 0 {
                synth_worst.saturating_mul(1000) / period_c
            } else {
                0
            };
            let budget_permille = if synth_samples > 0 {
                rs.0 as u64 * 1000 / u64::from(tts_bench::ticks_per_sample())
            } else {
                0
            };
            agb::println!(
                "[tts-bench] synth-probe: BUDGET period={} synth_mean={}‰of-clock synth_worst={}/{} ({}‰, {} samples)",
                period_c,
                budget_permille,
                synth_worst,
                period_c,
                worst_permille,
                synth_worst_n
            );

            match failed {
                None => {
                    gfx.set_background_palette_colour(0, 0, COLOR_PASS);
                    agb::eprintln!("[tts-bench] PASS — backend=synth-probe");
                }
                Some(reason) => {
                    gfx.set_background_palette_colour(0, 0, COLOR_FAIL);
                    agb::eprintln!("[tts-bench] FAIL — backend=synth-probe: {}", reason);
                }
            }
        } // end cfg(synth-probe)

        // --- SAM playback: synchronous generate→play loop --------------------------------
        // The R0.2 restoration (TTS_PLAN.md): the `f05e683` loop shape, ported forward.
        // One whole word synthesized with `sam_lite::speak()` — never `speak_limited`,
        // whose `max_samples` truncates mid-word and drops the tail (the 810a8a2 defect:
        // "Hello" is 9,242 samples and was being synthesized to ≤4,096) — pushed whole,
        // primed, armed, played until the feeder starves, then torn down and reset for
        // the next word. The inter-chunk gap is the known PR #340 shape, and part of its
        // recorded experience. Conversion goes through the pinned `fifo_byte` (`>> 8`,
        // signed FIFO, silence = 0x00 — never a `+128` offset), and each byte is pushed
        // to both channels (the `a3b0afb` stereo fix: a mono push leaves the ring's right
        // plane stale, and the ring deliberately never zeroes its bytes).
        //
        // Per-chunk prime/arm/teardown is also what makes the feeder's `Starved →
        // stop-latch` (`FeederState::finished`) the correct stop mechanism rather
        // than a permanent consumer death: each word starts a fresh play session
        // with a fresh ledger.
        //
        // NOTE: This path is mutually exclusive with backend-sam-streaming. When streaming
        // is enabled, this section does not compile or run — the streaming path is the sole
        // playback mechanism. See C2.5 Bug #3 in TTS_PLAN.md.
        #[cfg(all(feature = "backend-sam", not(feature = "backend-sam-streaming")))]
        {
            use sam_lite;
            use tts_bench::voice_config;

            // Fixture text: set at build time via TTS_SAM_TEXT environment variable.
            // Default is "Hello" for the pinned audio test. Set to smoke text or corpus for testing.
            // For corpus ROM builds (feature tts-corpus-text), use the baked Moby Dick excerpt.
            #[cfg(not(feature = "tts-corpus-text"))]
            const SAM_TEXT: &str = match option_env!("TTS_SAM_TEXT") {
                Some(text) => text,
                None => "Hello",
            };

            #[cfg(feature = "tts-corpus-text")]
            const SAM_TEXT: &str = tts_bench::corpus::TEXT;

            // Read voice configuration.
            let config = voice_config::current_voice_config();

            agb::println!(
                "[tts-bench] sam: starting synchronous generate→play for '{}' (speed={} pitch={})",
                SAM_TEXT,
                config.speed,
                config.pitch
            );

            // Reset ring and feeder state (all of it, F3a — see the
            // streaming section's note).
            critical_section::with(|cs| {
                FEED.borrow_ref_mut(cs).reset();
                *FEEDER_STATE.borrow_ref_mut(cs) = FeederState::new();
            });

            // Word-level chunks: the shape that respects the 8 KiB renderer cap and the
            // shape `f05e683` shipped. `split_for_synthesis`'s multi-word chunks are what
            // re-crossed that cap (and what the 4,096-target truncation ate); they are
            // not used on this path.
            let chunks: alloc::vec::Vec<&str> = SAM_TEXT.split_whitespace().collect();
            agb::println!("[tts-bench] sam: {} word chunks", chunks.len());

            // Register the ISR handler once for the entire playback session.
            let _handler = unsafe { add_interrupt_handler(Interrupt::Timer1, feeder) };

            let mut total_pushed = 0usize;
            let mut failed = false;
            // R0.4 content witness state: the FNV-1a fold of every FIFO byte
            // this run pushes to the ring (left plane; L=R by construction).
            // Compared against the host-computed `TTS_EXPECT_FIFO_FOLD` in the
            // verdict below — see `fifo_witness.rs` for the definition.
            let mut push_fold = Fnv1a64::new();
            let mut over_ring = 0usize;

            for (idx, text) in chunks.iter().enumerate() {
                // --- Generate: the WHOLE word, no limit, no truncation ---
                let samples = match sam_lite::speak(
                    text,
                    config.pitch,
                    config.mouth,
                    config.throat,
                    config.speed,
                ) {
                    Ok(s) => s,
                    Err(e) => {
                        agb::eprintln!("[tts-bench] sam: chunk {} '{}' failed: {:?}", idx, text, e);
                        failed = true;
                        continue;
                    }
                };
                let n = samples.len();
                if idx == 0 {
                    // Content witness for the first chunk. At the baked voice config
                    // (speed=64) "Hello" must hash to the host pin 0x405c91519386e5ab.
                    let hash = hash_samples_i16le(&samples);
                    agb::println!(
                        "[tts-bench] sam: first chunk '{}' ({} samples, hash={:#018x})",
                        text,
                        n,
                        hash
                    );
                }

                // --- Push: pinned `fifo_byte`, duplicated to both channels. Pad the word
                // out to a whole number of DMA periods with zero bytes — silence in the
                // signed FIFO, i.e. the tail of the word gap — so `prime` never faces a
                // sub-period remainder: `take_chunk(..., false)` reports a short word
                // (e.g. "a") Starved, and `prime` refuses it.
                let padded = n.div_ceil(CHUNK) * CHUNK;
                // Over-ring guard (TTS_PLAN.md → "over-ring"): the offer below
                // has no consumer yet, so a word wider than the ring can never
                // be fully pushed — the retry loop would spin with no log and
                // no verdict, which is exactly the corpus hang of 2026-12-31.
                // Refuse by name instead: the word is skipped, counted, and the
                // witness folds the same refusal (both sides call the same
                // `word_offered`), so the fold still means "the bytes the ring
                // could accept". Playing over-ring words is the streaming
                // seam's work (C2.5/F), not this loop's.
                if !word_offered(padded) {
                    agb::println!(
                        "[tts-bench] sam: chunk {} '{}' over-ring ({} bytes > ring {}), skipped",
                        idx,
                        text,
                        padded,
                        RING_SAMPLES
                    );
                    over_ring += 1;
                    continue;
                }
                let mut offset = 0;
                while offset < padded {
                    let batch = (padded - offset).min(CHUNK);
                    let mut fifo_l = [0u8; CHUNK];
                    let mut fifo_r = [0u8; CHUNK];
                    for j in 0..batch {
                        let i = offset + j;
                        let b = if i < n {
                            fifo_byte(samples[i] as i32)
                        } else {
                            0
                        };
                        fifo_l[j] = b;
                        fifo_r[j] = b;
                    }

                    // Wait until the ring has room, then push both channels.
                    // Credit and fold move together: the fold is over the bytes
                    // the ring *accepted*, so the ROM's ledger is exactly the
                    // byte stream the host witness models.
                    //
                    // The retry is bounded: with the over-ring guard above, a
                    // refusal that outlives ~10 s of frames is a broken ring,
                    // not a full one — name it and FAIL rather than spin (R0's
                    // rule: a loop that can only hang is not an assertion).
                    let mut accepted = false;
                    let mut offer_frames = 0u32;
                    while !accepted {
                        let free = critical_section::with(|cs| FEED.borrow_ref(cs).free_samples());
                        if free >= batch {
                            accepted = critical_section::with(|cs| {
                                let mut feed = FEED.borrow_ref_mut(cs);
                                feed.push_bytes(&fifo_l[..batch], &fifo_r[..batch]).is_ok()
                            });
                        }
                        if !accepted {
                            offer_frames += 1;
                            if offer_frames > 600 {
                                agb::eprintln!(
                                    "[tts-bench] sam: FAIL offer-stuck chunk {} off {} free {} batch {}",
                                    idx,
                                    offset,
                                    free,
                                    batch
                                );
                                failed = true;
                                break;
                            }
                            gfx.frame().commit();
                        }
                    }
                    if !accepted {
                        break;
                    }
                    push_fold.update(&fifo_l[..batch]);

                    offset += batch;
                    total_pushed += batch;
                }

                // --- Play: prime, arm, run until the feeder's producer-done
                // stop ---
                if n == 0 || !prime() {
                    agb::eprintln!("[tts-bench] sam: FAIL prime chunk {}", idx);
                    failed = true;
                    break;
                }
                // F3a wiring, sync shape: this word's producer is done — the
                // ring holds the whole padded word, so the session's stop is
                // the drained-ring ending the R0 baseline recorded: periods
                // serve the padded word whole, then a `Starved` with
                // producer-done latches `finished`, which the wait below
                // reads. The word is whole periods deep, so the latch never
                // fires mid-word and no zero slot is ever handed over.
                critical_section::with(|cs| {
                    let mut st = FEEDER_STATE.borrow_ref_mut(cs);
                    st.finished = false;
                    st.producer_done = true;
                });
                enable_sound();
                clear_timer1_if();
                let mut timers = unsafe { gba.timers.all_timers() };
                arm_audio_chain(&mut timers, &CHAIN);

                let mut waited = 0u32;
                loop {
                    gfx.frame().commit();
                    waited += 1;

                    let finished =
                        critical_section::with(|cs| FEEDER_STATE.borrow_ref(cs).finished);
                    if finished {
                        break;
                    }

                    // Timeout safety (~10 seconds per chunk).
                    if waited > 600 {
                        agb::println!("[tts-bench] sam: chunk {} timeout", idx);
                        failed = true;
                        break;
                    }
                }

                let served = critical_section::with(|cs| FEEDER_STATE.borrow_ref(cs).served);
                agb::println!(
                    "[tts-bench] sam: chunk {} '{}' played ({} samples, {} served, {} frames)",
                    idx,
                    text,
                    n,
                    served,
                    waited
                );
                if failed {
                    break;
                }

                // Tear down and reset for the next chunk. Without teardown,
                // stale DMA state or pending interrupts can cause audio artifacts
                // (e.g. repeating the tail of the previous chunk). The PR #340
                // inter-word gap lives here: it is the shape of this loop.
                if idx + 1 < chunks.len() {
                    teardown_audio();
                    critical_section::with(|cs| {
                        FEED.borrow_ref_mut(cs).reset();
                        FEEDER_STATE.borrow_ref_mut(cs).finished = false;
                        FEEDER_STATE.borrow_ref_mut(cs).served = 0;
                    });
                }
            }

            agb::println!(
                "[tts-bench] sam: complete — {} samples pushed, over-ring skipped={}",
                total_pushed,
                over_ring
            );

            teardown_audio();

            // R0.4: the content witness. `push_fold` covers the FIFO bytes
            // this run actually pushed; `TTS_EXPECT_FIFO_FOLD` is the host
            // witness (`tts-fifo-witness`: whole words, crate-pinned
            // `fifo_byte`, period padding) for the same fixture at the same
            // baked voice. A re-introduced `+128`, a truncation, dropped
            // padding or a lost batch diverges here — in the artifact's own
            // verdict, not in prose a nobody reads.
            let got_fold = push_fold.finish();
            let fold_ok = match option_env!("TTS_EXPECT_FIFO_FOLD") {
                Some(raw) => {
                    let trimmed = raw.trim().trim_start_matches("0x").trim_start_matches("0X");
                    match u64::from_str_radix(trimmed, 16) {
                        Ok(expected) => {
                            let ok = got_fold == expected;
                            agb::println!(
                                "[tts-bench] sam: fold pushed={:#018x} expected={:#018x} {}",
                                got_fold,
                                expected,
                                if ok { "MATCH" } else { "MISMATCH" }
                            );
                            ok
                        }
                        Err(_) => {
                            agb::eprintln!(
                                "[tts-bench] sam: fold pushed={:#018x} — expected witness unparsable: '{}'",
                                got_fold,
                                raw
                            );
                            false
                        }
                    }
                }
                None => {
                    agb::println!(
                        "[tts-bench] sam: fold pushed={:#018x} — no TTS_EXPECT_FIFO_FOLD in this build (make tts-bench-rom always injects one)",
                        got_fold
                    );
                    true
                }
            };
            if !fold_ok {
                failed = true;
            }

            // The verdict is the log line the harness greps — print FAIL when a
            // leg failed, and the fold now means that line carries *content*,
            // not just control flow (R0.4: green logs passed three days of
            // broken audio; this line is the answer to that).
            if failed || total_pushed == 0 {
                gfx.set_background_palette_colour(0, 0, COLOR_FAIL);
                agb::eprintln!("[tts-bench] FAIL — backend=sam");
            } else {
                gfx.set_background_palette_colour(0, 0, COLOR_PASS);
                agb::eprintln!("[tts-bench] PASS — backend=sam");
            }
        }

        // Loop forever: mgba-test-runner kills on timeout, and the log's
        // PASS/FAIL line is the verdict, not the exit status.
        let mut torn_down = false;
        loop {
            if !torn_down {
                let finished = critical_section::with(|cs| FEEDER_STATE.borrow_ref(cs).finished);
                if finished {
                    teardown_audio();
                    torn_down = true;
                }
            }
            let frame = gfx.frame();
            frame.commit();
        }
    }
}

/// Host-build stub: the ROM entry exists only for `thumbv4t-none-eabi`
/// (see the module docs). `cargo test` never runs this bin (`test = false`),
/// and nothing ships it — this stub exists so host tooling can parse the crate
/// without the (host-incompatible) `agb` dependency.
#[cfg(not(target_arch = "arm"))]
fn main() {}
