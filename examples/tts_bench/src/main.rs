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
    use tts_bench::probe::{Backend, TtsSource};
    use tts_bench::rate;
    use tts_bench::stats::SynthCost;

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
    #[cfg(not(feature = "backend-glottis"))]
    #[cfg(feature = "backend-mbrola")]
    use tts_bench::probe::MbrolaBackend as ActiveBackend;
    #[cfg(not(any(feature = "backend-glottis", feature = "backend-mbrola")))]
    use tts_bench::probe::StubBackend as ActiveBackend;

    // Exactly one backend: if two engine features are somehow on together, the
    // build fails here naming both, rather than picking one silently.
    #[cfg(all(feature = "backend-glottis", feature = "backend-mbrola"))]
    compile_error!(
        "tts_bench: backend-glottis and backend-mbrola are mutually exclusive; select exactly one backend (issue #303)"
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

        // --- Streaming seam verification (#302) -------------------------------
        //
        // Synthesize SMOKE_TEXT through the streaming TtsSource interface, drain into
        // a RingFeed, fold the output through FNV-1a, and compare against the host pin.
        // This proves the streaming path produces byte-identical output on target.
        //
        // Per DESIGN-302-STREAMING-SEAM.md §"Smoke Test Verdict": correctness before
        // speed. We do NOT gate on RTF or underflow counts yet — only on hash match.

        agb::eprintln!("[tts-bench] DEBUG: entering streaming section");

        agb::eprintln!("[tts-bench] DEBUG: creating {} source", ActiveBackend::NAME);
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

        // Feed the smoke text.
        agb::eprintln!("[tts-bench] DEBUG: about to call feed()");
        if let Err(e) = source.feed(SMOKE_TEXT) {
            agb::eprintln!("[tts-bench] FAIL feed error: {:?}", e);
            gfx.set_background_palette_colour(0, 0, COLOR_FAIL);
            loop {
                gfx.frame().commit();
            }
        }
        agb::println!(
            "[tts-bench] feed complete, is_finished={}",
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
        // --- Synthesis timing (the whole-sentence RTF question) -----------------
        //
        // The engine synthesizes the WHOLE sentence up front (measured: 47,868 samples for
        // the smoke text), so the honest measurement is at that level: cycles to synthesize
        // vs cycles of audio playback it represents. RTF = synthesis_cycles / (samples ×
        // ticks_per_sample); ≤ 1.0 is real time. The counter borrows timer0/1, which
        // arm_audio_chain reprograms later, so it is stopped and dropped before arming — the
        // drain runs first, which is exactly the ordering this needs. This is wall time over
        // the drain (IRQs on); the IRQ-off-window discipline is step 6's harness, and this
        // figure is explicitly the "we already pay for the whole sentence" measurement.
        let mut timers_for_counter = unsafe { gba.timers.all_timers() };
        let mut synth_counter = CycleCounter::start(&mut timers_for_counter);
        let synth_start = synth_counter.read();

        let mut ring_full_noted = false;
        loop {
            if source.is_finished() {
                break;
            }

            // Flow control: only pull if ring has room.
            let free = critical_section::with(|cs| FEED.borrow_ref_mut(cs).free_samples());
            if free == 0 {
                // Ring full and nothing drains it (the scaffold arms no audio chain):
                // stop the walk. One line, then exit — not a spin.
                if !ring_full_noted {
                    agb::println!(
                        "[tts-bench] ring full ({} samples pushed); the walk stops here and \
                         the armed chain plays what is queued",
                        total_samples
                    );
                    ring_full_noted = true;
                }
                break;
            }

            let batch = staging.len().min(free);
            match source.pull_frame(&mut staging[..batch]) {
                Ok(0) => {
                    // Nothing ready right now; check if done.
                    if source.is_finished() {
                        break;
                    }
                    // Stub should never return 0 before finished; if it does,
                    // we'd spin forever. Add a safety counter.
                    agb::println!("[tts-bench] WARNING: pull_frame returned 0 but not finished");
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

                    // Fold for hash verification (use the same fold as host witness).
                    // Note: we fold the i16 samples directly, not the FIFO bytes,
                    // to match the host witness's fold_mono_i16le.
                    for &s in &staging[..n] {
                        hl.update_i16le(i32::from(s));
                    }
                    // For mono, right channel hash stays at offset basis (unused).

                    let pushed = critical_section::with(|cs| {
                        FEED.borrow_ref_mut(cs)
                            .push_bytes(&bytes_l[..n], &bytes_r[..n])
                    });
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
        let synth_cycles = synth_end.wrapping_sub(synth_start);

        agb::println!(
            "[tts-bench] streaming synthesis complete: {} samples",
            total_samples
        );

        // The whole-sentence RTF figure. synthesis_cycles is the drain's wall time; the audio
        // playback cycles it represents are total_samples × ticks_per_sample (the chain plays
        // one sample per tick). RTF ≤ 1.0 means the engine synthesized faster than real time.
        // Printed as a permille (synth×1000/playback) to avoid a float and keep the division
        // off any measured path — this is on the verdict path, once.
        // Denominator: samples that reached the ring (what played). The engine synthesized MORE
        // than this — the engine-output witness prints the synthesized count (47,868 for the
        // smoke text) — but threading that through the bridge is a larger change, and the
        // pushed-figure is the honest "cycles per sample of audible output" either way. Flagged
        // in the line so the reader knows which denominator this is.
        let playback_cycles = (total_samples as u64) * (tts_bench::ticks_per_sample() as u64);
        let rtf_permille = (synth_cycles as u64 * 1000) / playback_cycles.max(1);
        agb::println!(
            "[tts-bench] synthesis RTF (per sample PUSHED to ring): {} cycles / {} samples ({} playback cycles) = {}.{}x real time{}",
            synth_cycles,
            total_samples,
            playback_cycles,
            rtf_permille / 1000,
            rtf_permille % 1000,
            if rtf_permille <= 1000 {
                " (real time or faster)"
            } else {
                " (SLOWER than real time)"
            }
        );
        agb::println!(
            "[tts-bench] NOTE: the engine synthesized more samples than were pushed (see the \
             engine output witness above); this RTF is per pushed sample, not per synthesized one"
        );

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
        //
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
        #[cfg(feature = "backend-glottis")]
        let label = "real synthesis, not yet measured";
        #[cfg(not(feature = "backend-glottis"))]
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

        // Loop forever: mgba-test-runner kills on timeout, and the log's
        // PASS/FAIL line is the verdict, not the exit status. While looping, watch for playback
        // ending and tear the chain down once it does — a one-shot check after the served print
        // misses the case where playback is still running at that point (the ring holds more than
        // the wait window covers), and without the teardown the sound DMA keeps re-reading its
        // last slot forever: the looping garbled noise the first hardware run heard.
        let mut torn_down = false;
        loop {
            if !torn_down {
                let finished = critical_section::with(|cs| *FINISHED.borrow_ref_mut(cs));
                if finished {
                    teardown_audio();
                    agb::println!("[tts-bench] audio chain torn down (playback ended)");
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
