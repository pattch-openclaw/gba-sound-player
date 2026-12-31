//! The streaming seam, extracted from the ROM so the host can falsify it.
//!
//! **This module is TTS_PLAN.md F2.** It reproduces, verbatim, the two loops
//! the ROM's streaming section (`main.rs`, `backend-sam-streaming`) ran before
//! the extraction: the feeder's one-period decision (the `Full`/`Tail`/`Starved`
//! arms around `RingFeed::take_chunk`, `Starved → FINISHED` latch included) and
//! the producer's paced push (free-check → one yield → spin-with-frame-commits
//! → give-up, `total_pushed` booked even when the push was skipped — the
//! C2.5 #4 silent loss). It is *placement*, not repair: every ROM-visible
//! behaviour is unchanged, and the ROM stays the caller.
//!
//! Why it exists: a fix PR whose red test is not in the tree first has been
//! asserted, not falsified (TTS_PLAN.md, test-authoring rule 6). The two broken
//! arms above lived inside the ROM binary, where `tests/tts_streaming_host.rs`
//! could not reach them — a host test of a *copy* of today's loop would only
//! ever prove the copy. With the seam here, F2's legs drive the production
//! functions and fail on today's behaviour:
//!
//! - `feeder_period`'s latch kills the consumer on the first transient starve
//!   (the normal concurrent regime) — the starve leg's red;
//! - `push_batch_paced`'s give-up drops a batch and books it — the loss leg's
//!   red (`dropped > 0` hidden inside `pushed`).
//!
//! **F3a** is the PR that changes the semantics of both functions to the ruled
//! contract (starve ⇒ zero-fill, re-arm, count; full ring ⇒ suspend/resume the
//! producer, never drop; loss reported by name, never booked) and turns those
//! legs green. The `FeederState::producer_done` field is the wiring that
//! contract needs (the chain stops only on producer-done): this PR declares it
//! and the host model sets it, but **the ROM never sets it yet** — passing it
//! `false` is byte-for-byte today's `take_chunk(…, finished = false)` call,
//! because today's `finished` latch value reaching `take_chunk` was always
//! `false` (the early return ran first). Wiring producer_done to the producer
//! loop is F3a's job, not this PR's.
//!
//! Everything here is allocation-free and platform-free: the ROM supplies the
//! critical-section access through [`FeedAccess`] and its frame commit through
//! the yield closure, so the same code runs in the IRQ-shaped host model and in
//! the timer ISR.

use gba_playback::playback::{Chunk, RingFeed};

/// Yields the paced push spends waiting for ring space before it gives up on a
/// batch. Verbatim the pre-extraction `spins > 100` bound (`main.rs`, the C2b
/// overlap loop); F3b is the thread that retunes this number, and F3a deletes
/// the give-up it guards.
pub const SPIN_LIMIT: u32 = 100;

/// What the feeder's one-period decision left the hardware to do.
///
/// The ROM maps these onto the DMA: `Rearm`/`RearmThenStop` hand the filled
/// slot over (`rearm_dma`), `Stop`/`Dead` do not (today's `Starved` arm
/// deliberately does not re-arm — a starved re-arm would play the zero-filled
/// slot forever; whether that stop is *correct* is exactly what F3a settles).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeederAction {
    /// A full chunk reached the slot: hand it to the DMA and keep going.
    Rearm,
    /// The producer is done and a short residue reached the slot, zero-padded:
    /// hand it over once, then stop so the chain ends rather than looping on
    /// the zero tail.
    RearmThenStop,
    /// Nothing ready and the consumer stopped (today's `Starved → finished`
    /// latch): the slot was zero-filled but must not be re-armed.
    Stop,
    /// The consumer was already finished when the period ran: nothing was
    /// taken, served, or flipped (the pre-extraction early return).
    Dead,
}

/// The feeder's cross-period state — the statics today's `feeder()` read and
/// wrote (`FINISHED`, `SERVED`), in one place.
#[derive(Debug, Clone, Copy)]
pub struct FeederState {
    /// The consumer's stop latch. Today one `Chunk::Starved` arms it
    /// permanently and every later period is [`FeederAction::Dead`]; F3a
    /// retargets it to producer-done (and `Tail`) only.
    pub finished: bool,
    /// Whether the *producer* is done feeding. The ROM never sets this today
    /// (see the module docs — that is F3a's wiring); the host contract test
    /// sets it to express when a stop is legitimate.
    pub producer_done: bool,
    /// Periods the feeder actually served (today's `SERVED` witness: it counts
    /// a `Starved` period too, because `take_chunk` ran and zero-filled —
    /// verbatim the pre-extraction counting).
    pub served: u32,
    /// Starved periods that happened *while the producer was alive*. Today's
    /// ROM counts nothing here (its doc comment promised an underflow count
    /// the code never made); F3a's contract makes every starve counted, and
    /// F3b declares the threshold this counter is judged against.
    pub underflows: u32,
}

impl FeederState {
    /// The state a fresh playback section resets to (the pre-extraction
    /// `FINISHED = false; SERVED = 0` statics reset).
    #[must_use]
    pub const fn new() -> Self {
        Self {
            finished: false,
            producer_done: false,
            served: 0,
            underflows: 0,
        }
    }
}

/// One feeder period: take a chunk from the ring into the DMA slot and decide
/// what the hardware does next.
///
/// Reproduces the pre-extraction `main.rs::feeder` decision exactly:
/// already-finished → [`FeederAction::Dead`] with nothing touched; otherwise
/// `take_chunk(…, finished = producer_done)` (today `producer_done` is always
/// `false` in the ROM, matching the extraction), the serve count advances, and
/// the verdict latches the consumer on `Starved` exactly as the
/// `FINISHED = true` arm did.
///
/// Returns the ring's verdict alongside the action so callers (and the host
/// legs) can witness *why* the chain stopped, not only that it did.
pub fn feeder_period<const R: usize>(
    feed: &mut RingFeed<R>,
    state: &mut FeederState,
    dst_l: &mut [u8],
    dst_r: &mut [u8],
    chunk: usize,
) -> (Chunk, FeederAction) {
    if state.finished {
        return (Chunk::Starved, FeederAction::Dead);
    }
    let taken = feed.take_chunk(dst_l, dst_r, chunk, state.producer_done);
    state.served += 1;
    let action = match taken {
        Chunk::Full => FeederAction::Rearm,
        Chunk::Tail { .. } => {
            state.finished = true;
            FeederAction::RearmThenStop
        }
        Chunk::Starved => {
            // Today's latch: one transient starve and the consumer never runs
            // again — the C2.5 #4 deadlock. The F3a contract replaces this arm
            // with zero-fill + re-arm + count while the producer is alive.
            state.finished = true;
            FeederAction::Stop
        }
    };
    (taken, action)
}

/// How the ROM reaches the shared ring from a seam call.
///
/// The ROM implements this with one `critical_section::with` per access (the
/// crate-wide discipline: the CS window is the copy, never the wait — the
/// 2026-10-21 push-window fix this crate's docs record); the host model
/// implements it as a direct call ([`DirectFeed`]). The paced push calls
/// `with` between yields, never across one.
pub trait FeedAccess<const R: usize> {
    fn with<T>(&mut self, f: impl FnOnce(&mut RingFeed<R>) -> T) -> T;
}

/// The host [`FeedAccess`]: no critical section, one ring behind a mutable
/// reference.
pub struct DirectFeed<'a, const R: usize>(pub &'a mut RingFeed<R>);

impl<const R: usize> FeedAccess<R> for DirectFeed<'_, R> {
    fn with<T>(&mut self, f: impl FnOnce(&mut RingFeed<R>) -> T) -> T {
        f(self.0)
    }
}

/// What one paced push call did with its batch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PushOutcome {
    /// The first free-space check passed and the batch went in without waiting.
    Pushed,
    /// The batch could not fit immediately; the seam yielded (waiting for the
    /// consumer) and offered the identical batch again until it fit.
    PushedAfterWait {
        /// Yields spent before the batch was accepted.
        yields: u32,
    },
    /// The batch still could not be offered after [`SPIN_LIMIT`] yields: it
    /// was dropped. Today's seam **also books it as pushed** (see
    /// [`SeamLedger::pushed`]) — the booked loss the F2 loss leg exists to
    /// catch; F3a makes reporting honest and then makes this arm unreachable
    /// against a live consumer.
    Dropped {
        /// Yields spent before the give-up.
        yields: u32,
    },
}

/// The producer side's sample ledger.
///
/// Counting is per channel-plane byte (the ROM pushes `L = R`, so one number
/// counts the plane). Field meanings are the contract F2 asserts; the
/// *booking* is today's behaviour, warts verbatim:
///
/// - [`SeamLedger::pushed`] follows the pre-extraction `total_pushed += batch`
///   that ran **after every batch, pushed or skipped** — so against a dead
///   consumer `pushed == produced` while the ring holds less. That equality
///   hiding a loss is the F2 loss leg's red assertion; F3a re-targets the
///   booking to actual pushes only.
/// - [`SeamLedger::dropped`] is new observation, booked truthfully, read by
///   nothing in the ROM yet (F1 puts it in the verdict).
#[derive(Debug, Clone, Copy, Default)]
pub struct SeamLedger {
    /// Bytes per plane handed to the seam, ever.
    pub produced: usize,
    /// Bytes per plane booked as pushed — today including dropped batches
    /// (see the field docs; this is the `total_pushed` the ROM logs).
    pub pushed: usize,
    /// Bytes per plane the seam gave up on, booked truthfully.
    pub dropped: usize,
}

/// Offer one already-converted batch to the ring, waiting for space the way
/// the pre-extraction C2b overlap loop waited:
///
/// 1. if the ring has room, push now ([`PushOutcome::Pushed`]);
/// 2. else yield once and retry;
/// 3. else spin — free-check, and if there is still no room, yield — until the
///    batch fits ([`PushOutcome::PushedAfterWait`]) or [`SPIN_LIMIT`] yields
///    are spent, at which point the batch is dropped ([`PushOutcome::Dropped`],
///    and today *also booked as pushed* — see [`SeamLedger::pushed`]).
///
/// The yield closure is the ROM's `gfx.frame().commit()`: one frame of letting
/// the DMA (and the feeder ISR feeding it) run. The host model passes a
/// closure that runs modelled feeder periods — it receives the same
/// [`FeedAccess`] (the seam lends it back between its own accesses, never
/// inside one) so the model can drain the very ring the batch is waiting on.
///
/// `bytes_r` must be empty (mono) or exactly `bytes_l.len()` — the ring's
/// contract; the pre-extraction code held this by construction (the ROM
/// duplicated the left plane), and the debug assert pins it here.
pub fn push_batch_paced<const R: usize, A: FeedAccess<R>, Y: FnMut(&mut A)>(
    access: &mut A,
    bytes_l: &[u8],
    bytes_r: &[u8],
    ledger: &mut SeamLedger,
    mut yield_fn: Y,
) -> PushOutcome {
    let n = bytes_l.len();
    debug_assert!(bytes_r.is_empty() || bytes_r.len() == n);
    ledger.produced += n;

    if access.with(|feed| feed.free_samples()) >= n {
        access.with(|feed| {
            // The pre-extraction shape ignored the result: the free check
            // above ran under the same access discipline, so `OutOfSpace`
            // cannot fire and mono/stereo length is asserted above. F3a's
            // suspension rules make the rejection observable; today it is
            // unreachable-by-construction and the `let _` is verbatim.
            let _ = feed.push_bytes(bytes_l, bytes_r);
        });
        ledger.pushed += n;
        return PushOutcome::Pushed;
    }

    // The first give-space chance (one frame commit in the ROM) …
    yield_fn(access);
    let mut yields = 1u32;
    if access.with(|feed| feed.free_samples()) >= n {
        access.with(|feed| {
            let _ = feed.push_bytes(bytes_l, bytes_r);
        });
        ledger.pushed += n;
        return PushOutcome::PushedAfterWait { yields };
    }
    // … then the spin: check, and only yield when the check failed (verbatim
    // the pre-extraction `free3 >= batch || spins > 100` loop, whose first
    // re-check repeats the one above — kept, not tidied, so this is the same
    // code the C2.5 #4 report is about).
    let mut spins = 0u32;
    loop {
        let fits = access.with(|feed| feed.free_samples()) >= n;
        if fits || spins > SPIN_LIMIT {
            if fits {
                access.with(|feed| {
                    let _ = feed.push_bytes(bytes_l, bytes_r);
                });
                ledger.pushed += n;
                return PushOutcome::PushedAfterWait { yields };
            }
            // The give-up: today's caller ran `total_pushed += batch` after
            // this arm regardless, so the drop is booked as a push — the
            // silent loss recorded in C2.5 #4. `dropped` now sees it honestly;
            // the booking stays as-is until F3a (and the loss leg's red).
            ledger.pushed += n;
            ledger.dropped += n;
            return PushOutcome::Dropped { yields };
        }
        yield_fn(access);
        yields += 1;
        spins += 1;
    }
}
