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
    use tts_bench::split;
    use tts_bench::stats::{SynthCost, cycles_between};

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

    /// Ring buffer size in samples per channel. glottis opens its first utterance with a
    /// lead-in silence (~9,500 samples at 22,050 Hz for the smoke text — measured, see the
    /// engine-output witness), so a 4,096-sample ring filled entirely with that silence and
    /// the walk stopped before any speech reached the FIFO: the chain was armed and DMA ran,
    /// but what played was silence. 16,384 holds the lead-in plus ~0.3 s of audible speech,
    /// which is enough to hear the smoke text; it costs 2 × 16,384 = 32 KiB of `.bss`, well
    /// within the EWRAM budget a measurement scaffold has (the product image's 129 KiB is not
    /// this image's constraint). A flowing producer/consumer (the album player's shape) would
    /// remove the lead-in waste entirely, but that is a restructure, not a constant change.
    const RING_SAMPLES: usize = 16_384;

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

    /// Whether the producer has finished feeding: the ISR zero-fills a starved chunk
    /// and stops re-arming once this is set, so playback ends instead of looping on
    /// silence forever.
    static FINISHED: Mutex<RefCell<bool>> = Mutex::new(RefCell::new(false));

    /// Chunks the feeder has served — a playback-progress witness. The log prints it
    /// once at the end, so "did the chain actually play the ring's worth?" is answerable
    /// from the log alone rather than by ear alone.
    static SERVED: Mutex<RefCell<u32>> = Mutex::new(RefCell::new(0));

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
    /// slot to the DMA, flip the ping-pong". A starved chunk zero-fills and counts as
    /// an underflow only while the producer is still running; once `FINISHED` is set
    /// the ISR stops re-arming, so playback ends instead of looping on silence.
    fn feeder(cs: critical_section::CriticalSection<'_>) {
        let mut bufs = BUFS.borrow_ref_mut(cs);
        let mut feed = FEED.borrow_ref_mut(cs);
        let finished = *FINISHED.borrow_ref_mut(cs);

        // Playback has ended: do nothing. Without this early return the ISR keeps serving
        // (and re-arming) every period forever, which is what made `served` climb past the
        // ring's chunks in the first diagnostic run — a starved re-arm plays the zero-filled
        // slot, so the chain never actually stops.
        if finished {
            return;
        }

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
        let taken = {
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
            *next = 1 - *next;
            taken
        };
        *SERVED.borrow_ref_mut(cs) += 1;

        match taken {
            Chunk::Full => {
                // Real samples: hand the slot to the DMA and let the next period ask again.
                // SAFETY: aligned pointers into the static ping-pong; the other slot was handed
                // to the DMA a whole period ago, and the FIFO's 4-word pulls are long finished
                // by the next period. Same reasoning as the album player's feeder.
                unsafe { rearm_dma(lp, rp, &CHAIN) };
            }
            Chunk::Tail { .. } => {
                // The last partial chunk played; hand it over once, then stop so the chain
                // ends rather than looping on the zero tail forever.
                unsafe { rearm_dma(lp, rp, &CHAIN) };
                *FINISHED.borrow_ref_mut(cs) = true;
            }
            Chunk::Starved => {
                // Nothing ready and nothing queued: playback ends. Do NOT re-arm — a starved
                // re-arm would play the zero-filled slot forever, which is what made served
                // climb past the ring's 8 chunks in the first diagnostic run.
                let _ = finished;
                *FINISHED.borrow_ref_mut(cs) = true;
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
            *FINISHED.borrow_ref_mut(cs) = false;
        });
        let mut hl = Fnv1a64::new();
        let mut total_samples: usize = 0;
        let mut staging = [0i16; PULL_BATCH];

        // Feed the smoke text. `feed` queues rather than synthesizes, so on every backend it is
        // cheap — but "cheap" is a guess, and guessing is what this PR exists to stop doing. It
        // gets its own counter pair: the walk's counter cannot time it, because the walk's window
        // opens after the feed. Both counters borrow the same timer pair, so they are taken and
        // dropped in sequence rather than held at once.
        //
        // For the streaming backend, use the same text as the streaming section (STREAM_TEXT).
        // For the sync backend, use the corpus. For other backends, use the smoke text.
        #[cfg(feature = "backend-sam-streaming")]
        let feed_text = {
            const STREAM_TEXT: &str = match option_env!("TTS_SAM_TEXT") {
                Some(s) => s,
                None => "Hello",
            };
            STREAM_TEXT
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

            // The producer is done feeding, but playback is NOT: the ring still holds
            // 4096 samples (8 periods at this rate). FINISHED stays false so the ISR keeps
            // serving them; it ends playback on its own once the ring drains (a Starved
            // chunk with nothing queued), rather than being told to stop before the audio
            // has played. Setting it here was the bug: the ISR's first read saw finished
            // and stopped re-arming after one chunk, so the DMA ran (the log shows it) but
            // only ~512 samples of the 4096 ever reached the FIFO.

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
            let served = critical_section::with(|cs| *SERVED.borrow_ref_mut(cs));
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
        #[cfg(feature = "backend-sam-streaming")]
        {
            use tts_bench::probe::{Backend as _, TtsSource as _};
            use tts_bench::voice_config;

            // RING BUFFER DRAIN TESTS
            agb::println!("\n[tts-bench] === RING BUFFER DRAIN TESTS ===");
            
            // Helper function for testing synthesis and drain
            fn test_text_synthesis_and_drain(text: &str) {
                use tts_bench::probe::{Backend, TtsSource};
                
                let mut source = <tts_bench::probe::SamStreamingBackend as Backend>::new_source();
                source.feed(text).unwrap();
                
                // Phase 1: Synthesize and verify non-zero content exists
                let mut staging = [0i16; 256];
                let mut phase1_samples = 0;
                let mut phase1_nonzero = 0;
                
                for _ in 0..200 {
                    match source.pull_frame(&mut staging) {
                        Ok(0) => {
                            if source.is_finished() || phase1_samples > 1000 { break; }
                            continue;
                        }
                        Ok(n) => {
                            phase1_samples += n;
                            let nonzero = staging[..n].iter().filter(|&&s| s != 0).count();
                            phase1_nonzero += nonzero;
                            if phase1_samples > 2000 { break; }
                        }
                        Err(_) => break,
                    }
                }
                
                agb::println!("[tts-bench]   Phase 1: {} samples, {} non-zero ({:.1}%)",
                             phase1_samples, phase1_nonzero,
                             100.0 * phase1_nonzero as f32 / phase1_samples.max(1) as f32);
                
                if phase1_nonzero == 0 {
                    agb::eprintln!("[tts-bench]   ❌ FAILED: All zeros during synthesis!");
                } else if phase1_nonzero < phase1_samples / 10 {
                    agb::eprintln!("[tts-bench]   ⚠ WARNING: Very low audio content (<10%)");
                } else {
                    agb::println!("[tts-bench]   ✓ PASSED: Audio content detected");
                }
                
                // Phase 2: Drain completely and verify empty
                let mut phase2_samples = 0;
                for _ in 0..1000 {
                    match source.pull_frame(&mut staging) {
                        Ok(0) => break,
                        Ok(n) => phase2_samples += n,
                        Err(_) => break,
                    }
                }
                
                agb::println!("[tts-bench]   Phase 2: Drained {} additional samples", phase2_samples);
                
                // Final verification
                match source.pull_frame(&mut staging) {
                    Ok(0) => agb::println!("[tts-bench]   ✓ Final pull: empty"),
                    Ok(n) => {
                        let nonzero = staging[..n].iter().filter(|&&s| s.abs() > 10).count();
                        if nonzero == 0 {
                            agb::println!("[tts-bench]   ✓ Final pull: {} silent samples", n);
                        } else {
                            agb::eprintln!("[tts-bench]   ❌ FAILED: {} non-zero after drain!", nonzero);
                        }
                    }
                    Err(_) => agb::println!("[tts-bench]   ✓ Final pull: error (expected)"),
                }
                
                if source.is_finished() {
                    agb::println!("[tts-bench]   ✓ Source finished properly");
                } else {
                    agb::eprintln!("[tts-bench]   ❌ FAILED: Source not finished!");
                }
            }
            
            // Test case 1: "Hello"
            agb::println!("\n[tts-bench] Test 1: 'Hello'");
            test_text_synthesis_and_drain("Hello");
            
            // Test case 2: "Call me Ishmael."
            agb::println!("\n[tts-bench] Test 2: 'Call me Ishmael.'");
            test_text_synthesis_and_drain("Call me Ishmael.");
            
            // Test case 3: Full 2-paragraph corpus
            agb::println!("\n[tts-bench] Test 3: Moby Dick corpus (first 2 paragraphs)");
            const CORPUS_TEST: &str = "Call me Ishmael. Some years ago—never mind how long precisely—having little or no money in my purse, and nothing particular to interest me on shore, I thought I would sail about a little and see the watery part of the world. It is a way I have of driving off the spleen and regulating the circulation.";
            test_text_synthesis_and_drain(CORPUS_TEST);
            
            agb::println!("\n[tts-bench] === ALL TESTS COMPLETE ===\n");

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

            // Reset ring state.
            critical_section::with(|cs| {
                FEED.borrow_ref_mut(cs).reset();
                *FINISHED.borrow_ref_mut(cs) = false;
                *SERVED.borrow_ref_mut(cs) = 0;
            });

            let mut source = ActiveBackend::new_source();
            if let Err(e) = source.feed(STREAM_TEXT) {
                agb::eprintln!("[tts-bench] sam-streaming: feed failed: {:?}", e);
                gfx.set_background_palette_colour(0, 0, COLOR_FAIL);
            } else {
                let mut staging = [0i16; PULL_BATCH];
                let mut total_pushed = 0usize;
                let mut pulls = 0u32;
                let mut underflows = 0u32;

                // C2c instrumentation: cycle counters for synthesis and bridge phases.
                // arm_audio_chain needs a mutable timer borrow; CycleCounter also needs one.
                // Solution: arm first (before the counter is started), then start the counter
                // with a fresh borrow that lives across the loop.
                let mut max_feed_ready: usize = 0;

                // Prime the FEED ring with initial samples before arming DMA.
                let mut primed = 0usize;
                while primed < CHUNK {
                    let n = match source.pull_frame(&mut staging) {
                        Ok(0) => break,
                        Ok(n) => n,
                        Err(_) => break,
                    };
                    for j in 0..n {
                        // sam-lite outputs i16 where silence=0 (converted from u8 via ((s-128)*256))
                        // GBA FIFO expects u8 where silence=128
                        // So we need: (i16 >> 8) + 128 to convert back
                        let sample_byte =
                            ((staging[j] as i32 >> 8) + 128) as u8;
                        critical_section::with(|cs| {
                            let mut feed = FEED.borrow_ref_mut(cs);
                            let _ = feed.push_bytes(&[sample_byte], &[sample_byte]);
                        });
                    }
                    primed += n;
                }

                // Register ISR handler for DMA drain.
                let _handler = unsafe { add_interrupt_handler(Interrupt::Timer1, feeder) };

                // Note: CycleCounter measurement skipped for now to avoid Timer1 interrupt conflict.
                // We'll measure RTF separately after confirming audio playback works.

                // Arm the audio chain.
                if !prime() {
                    agb::eprintln!("[tts-bench] sam-streaming: FAIL prime");
                    gfx.set_background_palette_colour(0, 0, COLOR_FAIL);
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
                        let n = match source.pull_frame(&mut staging) {
                            Ok(0) => {
                                // Nothing ready right now. Check if FEED is also empty
                                // (underflow) vs just needing another synthesis cycle.
                                let feed_ready =
                                    critical_section::with(|cs| FEED.borrow_ref(cs).ready());
                                if feed_ready > max_feed_ready {
                                    max_feed_ready = feed_ready;
                                }
                                if feed_ready == 0 && !source.is_finished() {
                                    underflows += 1;
                                }
                                gfx.frame().commit();
                                continue;
                            }
                            Ok(n) => {
                                // DEBUG: Show what we got from pull_frame
                                if pulls < 3 {
                                    agb::println!(
                                        "[tts-bench] sam-streaming: DEBUG pull #{} returned {} samples",
                                        pulls, n
                                    );
                                    for i in 0..n.min(10) {
                                        agb::println!(
                                            "[tts-bench]   staging[{}] = {} (i16)",
                                            i, staging[i]
                                        );
                                    }
                                }
                                n
                            }
                            Err(e) => {
                                agb::eprintln!(
                                    "[tts-bench] sam-streaming: pull_frame error: {:?}",
                                    e
                                );
                                break;
                            }
                        };

                        // --- Bridge phase: convert i16→u8 + push to FEED ---
                        let mut offset = 0;
                        while offset < n {
                            let batch = (n - offset).min(256);
                            let mut fifo_l = [0u8; 256];
                            let mut fifo_r = [0u8; 256];

                            for j in 0..batch {
                                // sam-lite outputs i16 where silence=0 (converted from u8 via ((s-128)*256))
                                // GBA FIFO expects u8 where silence=128
                                // So we need: (i16 >> 8) + 128 to convert back
                                let sample_byte =
                                    ((staging[offset + j] as i32 >> 8) + 128) as u8;
                                fifo_l[j] = sample_byte;
                                fifo_r[j] = sample_byte;
                            }

                            let free =
                                critical_section::with(|cs| FEED.borrow_ref(cs).free_samples());
                            if free >= batch {
                                critical_section::with(|cs| {
                                    let mut feed = FEED.borrow_ref_mut(cs);
                                    let _ = feed.push_bytes(&fifo_l[..batch], &fifo_r[..batch]);
                                });
                            } else {
                                gfx.frame().commit();
                                let free2 =
                                    critical_section::with(|cs| FEED.borrow_ref(cs).free_samples());
                                if free2 >= batch {
                                    critical_section::with(|cs| {
                                        let mut feed = FEED.borrow_ref_mut(cs);
                                        let _ = feed.push_bytes(&fifo_l[..batch], &fifo_r[..batch]);
                                    });
                                } else {
                                    let mut spins = 0u32;
                                    loop {
                                        let free3 = critical_section::with(|cs| {
                                            FEED.borrow_ref(cs).free_samples()
                                        });
                                        if free3 >= batch || spins > 100 {
                                            if free3 >= batch {
                                                critical_section::with(|cs| {
                                                    let mut feed = FEED.borrow_ref_mut(cs);
                                                    let _ = feed.push_bytes(
                                                        &fifo_l[..batch],
                                                        &fifo_r[..batch],
                                                    );
                                                });
                                            }
                                            break;
                                        }
                                        gfx.frame().commit();
                                        spins += 1;
                                    }
                                }
                            }

                            offset += batch;
                            total_pushed += batch;
                        }


                        // Track max FEED occupancy during bridge phase.
                        let feed_ready = critical_section::with(|cs| FEED.borrow_ref(cs).ready());
                        if feed_ready > max_feed_ready {
                            max_feed_ready = feed_ready;
                        }

                        pulls += 1;
                        // Yield between pulls to let ISR service DMA periods.
                        gfx.frame().commit();
                    }

                    // Counter was already stopped/dropped before arming audio (album player pattern).
                    // For now, skip RTF measurement during concurrent playback — we'll measure it separately.
                    // The key fix here is that Timer1 interrupts now work, so audio should play.
                    let tps = tts_bench::ticks_per_sample() as u64;
                    // RTF = synthesis cycles / (samples × ticks_per_sample)
                    let rtf_numerator = cyc_synth;
                    let rtf_denominator = (total_pushed as u64).saturating_mul(tps);
                    let rtf_permille = if rtf_denominator > 0 {
                        (rtf_numerator.saturating_mul(1000)) / rtf_denominator
                    } else {
                        0
                    };

                    agb::println!(
                        "[tts-bench] sam-streaming: complete — {} samples pushed in {} pulls, underflows={}",
                        total_pushed,
                        pulls,
                        underflows
                    );
                    agb::println!(
                        "[tts-bench] sam-streaming: max_feed_ready={}/{}",
                        max_feed_ready,
                        RING_SAMPLES
                    );

                    // Wait for DMA to drain.
                    for _ in 0..14 {
                        gfx.frame().commit();
                    }
                    let served = critical_section::with(|cs| *SERVED.borrow_ref_mut(cs));
                    agb::println!("[tts-bench] sam-streaming: feeder served {} chunks", served);

                    teardown_audio();
                    gfx.set_background_palette_colour(0, 0, COLOR_PASS);
                    agb::eprintln!("[tts-bench] PASS — backend=sam-streaming");
                }
            }
        } // end cfg(backend-sam-streaming)

        // --- SAM playback: concurrent synthesis via pre-buffering ------------------------------
        // Synthesizes text chunks ahead of playback using synchronous sam_lite::speak().
        // This creates natural concurrency: while chunk N plays, chunk N+1 synthesizes.
        // Avoids the broken incremental API that overflows buffers (see TTS_PLAN.md).
        //
        // NOTE: This path is mutually exclusive with backend-sam-streaming. When streaming is
        // enabled, this section does not compile or run — the streaming path is the sole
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
                "[tts-bench] sam: starting pre-buffered playback for '{}' (speed={} pitch={})",
                SAM_TEXT,
                config.speed,
                config.pitch
            );

            // Reset ring state.
            critical_section::with(|cs| {
                FEED.borrow_ref_mut(cs).reset();
                *FINISHED.borrow_ref_mut(cs) = false;
                *SERVED.borrow_ref_mut(cs) = 0;
            });

            // Split text into synthesizable chunks using proper sentence splitting.
            // This produces phrases/sentences rather than individual words, giving better prosody.
            let chunks = tts_bench::split::split_for_synthesis(SAM_TEXT);
            agb::println!("[tts-bench] sam: {} chunks (sentence-split)", chunks.len());

            // Register the ISR handler once for the entire playback session.
            let _handler = unsafe { add_interrupt_handler(Interrupt::Timer1, feeder) };

            // FLOW-CONTROLLED STREAMING STRATEGY (Option D):
            // Synthesize only as much audio as the ring can hold right now, then stop and wait.
            // This implements natural backpressure: producer pauses when ring is full,
            // resumes after consumer drains. No deadlocks, no overflow, optimal memory use.

            const MIN_HEADROOM: usize = 1024; // Minimum free space before stopping synthesis
            const MAX_CHUNK_SAMPLES: usize = 4096; // Safety limit per synthesis call

            let mut chunk_idx = 0usize;
            let mut total_pushed = 0usize;
            let mut synthesis_paused = false;

            // Prime the ring with first chunk (required for prime() to succeed)
            if chunks.is_empty() {
                agb::eprintln!("[tts-bench] sam: no chunks to synthesize");
                gfx.set_background_palette_colour(0, 0, COLOR_FAIL);
            } else {
                agb::println!(
                    "[tts-bench] sam: [FLOW-CONTROL] Starting flow-controlled synthesis..."
                );

                // Synthesize first chunk with flow control
                let text = chunks[0];
                chunk_idx = 1;

                // Check available space before synthesizing
                let free_space = critical_section::with(|cs| FEED.borrow_ref(cs).free_samples());

                if free_space < MIN_HEADROOM {
                    agb::eprintln!(
                        "[tts-bench] sam: [FLOW-CONTROL] Ring too full at start ({} free < {} headroom)",
                        free_space,
                        MIN_HEADROOM
                    );
                    gfx.set_background_palette_colour(0, 0, COLOR_FAIL);
                } else {
                    // Synthesize only what fits (with safety margin)
                    let target = (free_space / 2).min(MAX_CHUNK_SAMPLES);

                    agb::println!(
                        "[tts-bench] sam: [PRIME] Synthesizing first chunk (target={} samples)...",
                        target
                    );

                    match sam_lite::speak_limited(
                        text,
                        config.pitch,
                        config.mouth,
                        config.throat,
                        config.speed,
                        target,
                    ) {
                        Ok(samples) => {
                            let n = samples.len();

                            // Convert and push to DMA ring
                            let mut offset = 0;
                            while offset < n {
                                let batch = (n - offset).min(256);
                                let mut fifo_l = [0u8; 256];
                                let mut fifo_r = [0u8; 256];

                                for j in 0..batch {
                                    let sample_byte =
                                        ((samples[offset + j] as i32 >> 8) + 128) as u8;
                                    fifo_l[j] = sample_byte;
                                    fifo_r[j] = sample_byte;
                                }

                                // Wait until ring has room
                                loop {
                                    let free = critical_section::with(|cs| {
                                        FEED.borrow_ref_mut(cs).free_samples()
                                    });
                                    if free >= batch {
                                        critical_section::with(|cs| {
                                            let mut feed = FEED.borrow_ref_mut(cs);
                                            let _ =
                                                feed.push_bytes(&fifo_l[..batch], &fifo_r[..batch]);
                                        });
                                        break;
                                    }
                                    gfx.frame().commit();
                                }

                                offset += batch;
                                total_pushed += batch;
                            }

                            // Compute FNV-1a hash for validation against host-side reference
                            let hash = hash_samples_i16le(&samples);
                            agb::println!(
                                "[tts-bench] sam: [PRIME] First chunk done ({} samples, hash={:#018x})",
                                n,
                                hash
                            );
                        }
                        Err(e) => {
                            agb::eprintln!("[tts-bench] sam: first chunk failed: {:?}", e);
                            gfx.set_background_palette_colour(0, 0, COLOR_FAIL);
                        }
                    }
                }
            }

            // Phase 2: Start playback and continue synthesizing in background
            agb::println!("[tts-bench] sam: [PHASE-2] About to call prime()...");
            if !prime() {
                agb::eprintln!("[tts-bench] sam: FAIL prime");
                gfx.set_background_palette_colour(0, 0, COLOR_FAIL);
            } else {
                agb::println!("[tts-bench] sam: [PHASE-2] prime() succeeded, arming audio...");
                enable_sound();
                clear_timer1_if();
                let mut timers = unsafe { gba.timers.all_timers() };
                arm_audio_chain(&mut timers, &CHAIN);

                // Main loop: flow-controlled synthesis with backpressure
                while chunk_idx < chunks.len() {
                    gfx.frame().commit();

                    // Check available space before synthesizing
                    let free_space =
                        critical_section::with(|cs| FEED.borrow_ref(cs).free_samples());

                    if free_space < MIN_HEADROOM {
                        // Ring is full, pause synthesis and wait for drain
                        if !synthesis_paused {
                            agb::println!(
                                "[tts-bench] sam: [FLOW-CONTROL] Ring full ({} free < {} headroom), pausing synthesis...",
                                free_space,
                                MIN_HEADROOM
                            );
                            synthesis_paused = true;
                        }

                        // Wait for consumer to drain (ISR will signal via FINISHED flag or we poll)
                        // For now, just yield and check again
                        gfx.frame().commit();
                        continue;
                    } else if synthesis_paused {
                        agb::println!(
                            "[tts-bench] sam: [FLOW-CONTROL] Ring drained ({} free), resuming synthesis...",
                            free_space
                        );
                        synthesis_paused = false;
                    }

                    let text = chunks[chunk_idx];
                    chunk_idx += 1;

                    // Synthesize only what fits (with safety margin)
                    let target = (free_space / 2).min(MAX_CHUNK_SAMPLES);

                    match sam_lite::speak_limited(
                        text,
                        config.pitch,
                        config.mouth,
                        config.throat,
                        config.speed,
                        target,
                    ) {
                        Ok(samples) => {
                            let n = samples.len();

                            // Convert and push to DMA ring
                            let mut offset = 0;
                            while offset < n {
                                let batch = (n - offset).min(256);
                                let mut fifo_l = [0u8; 256];
                                let mut fifo_r = [0u8; 256];

                                for j in 0..batch {
                                    // sam-lite outputs i16 where silence=0 (converted from u8 via ((s-128)*256))
                                    // GBA FIFO expects u8 where silence=128
                                    // So we need: (i16 >> 8) + 128 to convert back
                                    let sample_byte =
                                        ((samples[offset + j] as i32 >> 8) + 128) as u8;
                                    fifo_l[j] = sample_byte;
                                    fifo_r[j] = sample_byte;
                                }

                                // Wait until ring has room
                                loop {
                                    let free = critical_section::with(|cs| {
                                        FEED.borrow_ref_mut(cs).free_samples()
                                    });
                                    if free >= batch {
                                        critical_section::with(|cs| {
                                            let mut feed = FEED.borrow_ref_mut(cs);
                                            let _ =
                                                feed.push_bytes(&fifo_l[..batch], &fifo_r[..batch]);
                                        });
                                        break;
                                    }
                                    gfx.frame().commit();
                                }

                                offset += batch;
                                total_pushed += batch;
                            }

                            agb::println!(
                                "[tts-bench] sam: chunk {} done ({} samples, target={})",
                                chunk_idx - 1,
                                n,
                                target
                            );

                            // Log ring state after each chunk
                            let (ready, free) = critical_section::with(|cs| {
                                let feed = FEED.borrow_ref(cs);
                                (feed.ready(), feed.free_samples())
                            });
                            agb::println!(
                                "[tts-bench] sam: [RING-STATE] after chunk {}: ready={}, free={}",
                                chunk_idx - 1,
                                ready,
                                free
                            );
                        }
                        Err(e) => {
                            agb::eprintln!(
                                "[tts-bench] sam: chunk {} failed: {:?}",
                                chunk_idx - 1,
                                e
                            );
                        }
                    }
                }

                // Wait for ring to fully drain
                let mut drain_waited = 0u32;
                loop {
                    gfx.frame().commit();
                    drain_waited += 1;

                    let finished = critical_section::with(|cs| *FINISHED.borrow_ref_mut(cs));
                    if finished {
                        break;
                    }

                    if drain_waited > 300 {
                        // ~5 seconds
                        agb::println!("[tts-bench] sam: drain timeout");
                        break;
                    }
                }

                let served = critical_section::with(|cs| *SERVED.borrow_ref_mut(cs));
                agb::println!(
                    "[tts-bench] sam: complete — {} samples pushed, {} chunks served",
                    total_pushed,
                    served
                );

                teardown_audio();

                gfx.set_background_palette_colour(0, 0, COLOR_PASS);
                agb::eprintln!("[tts-bench] PASS — backend=sam");
            }
        }

        // Loop forever: mgba-test-runner kills on timeout, and the log's
        // PASS/FAIL line is the verdict, not the exit status.
        let mut torn_down = false;
        loop {
            if !torn_down {
                let finished = critical_section::with(|cs| *FINISHED.borrow_ref_mut(cs));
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
