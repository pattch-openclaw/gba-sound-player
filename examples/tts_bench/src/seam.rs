//! The streaming seam, extracted from the ROM so the host can falsify it.
//!
//! **This module is the streaming seam: the F2 extraction, carrying the F3a
//! contract (ruled 2026-12-31; this is the F3a PR).** F2 moved the ROM's two
//! loops here verbatim — the feeder's one-period decision (the
//! `Full`/`Tail`/`Starved` arms around `RingFeed::take_chunk`) and the
//! producer's paced push — so what `tests/tts_streaming_host.rs` drives is the
//! production code, not a copy of it; the ROM stays the caller.
//!
//! Why it exists at all: a fix PR whose red test is not in the tree first has
//! been asserted, not falsified (TTS_PLAN.md, test-authoring rule 6). The two
//! broken arms lived inside the ROM binary, where the host test could not
//! reach them, so F2 landed them failing on `main`:
//!
//! - `feeder_period`'s `Starved → finished` latch killed the consumer on the
//!   first transient starve (the normal concurrent regime) — C2.5 #4's
//!   deadlock, the starve leg's red;
//! - `push_batch_paced`'s give-up dropped a batch and booked it — C2.5 #4's
//!   silent loss, the loss leg's red (`dropped > 0` hidden inside `pushed`).
//!
//! F3a — this module's state now — is the ruled contract those legs pin:
//!
//! - **starve ⇒ zero-fill, re-arm, count.** A starved period with the
//!   producer alive hands the zero-filled slot to the DMA (silence is
//!   survivable, stale bytes are not — the ring deliberately never zeroes
//!   its own) and counts an underflow; the chain stops only on producer-done
//!   (a `Tail`, or the ring emptied with the producer done).
//! - **full ring ⇒ suspend/resume the producer; never drop.** The paced push
//!   re-offers the identical batch (rejection writes nothing — the ring's
//!   all-or-nothing rule); the bounded give-up is a dead-consumer detector
//!   that reports the loss by name and books nothing.
//!
//! `FeederState::producer_done` is the wiring the contract needs (the chain
//! stops only on producer-done): every producer loop in `main.rs` sets it at
//! its own producer's end — the scaffold walk before arming, the sync arm's
//! per-word sessions, the streaming overlap loop after the last push. In the
//! sync shape (R0's baseline) the ring holds the whole padded word at that
//! point, so its stop remains exactly the drained-ring stop the baseline
//! recorded; in the streaming shape producer-done is what lets every
//! transient starve survive.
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
/// slot over (`rearm_dma`), `Stop`/`Dead` do not. Under the F3a contract a
/// starved period with the producer alive **does** re-arm — onto the
/// zero-filled slot, which is silence, not stale bytes — so the only endings
/// that stop the chain are producer-done ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeederAction {
    /// A chunk reached the slot — real samples (`Full`) or the ruled
    /// contract's zero-filled silence (a starve with the producer alive):
    /// hand it to the DMA and keep going.
    Rearm,
    /// The producer is done and a short residue reached the slot, zero-padded:
    /// hand it over once, then stop so the chain ends rather than looping on
    /// the zero tail.
    RearmThenStop,
    /// The chain has ended — producer-done latched (a `Tail` handed over,
    /// or the ring emptied with the producer done), or a period ran on the
    /// already-ended chain. Nothing is taken, nothing is re-armed: the chain
    /// stops instead of looping on the zero tail.
    Stop,
    /// The F2-era dead-consumer shape: what the latch era's early return
    /// gave every period after the starve that killed the consumer. The
    /// ruled contract never returns it — an ended chain reports `Stop`, and
    /// the starve leg pins `dead_periods == 0` ("a consumer that survived
    /// its starves must not need dead periods"). The variant stays so that
    /// leg keeps witnessing its absence.
    Dead,
}

/// The feeder's cross-period state — the statics the ROM's `feeder()` reads
/// and writes, in one place.
#[derive(Debug, Clone, Copy)]
pub struct FeederState {
    /// The chain-ended latch. The F3a contract sets it **only** on
    /// producer-done endings — a `Tail`, or a `Starved` the producer can no
    /// longer rescue — and never on a transient starve. (The latch era's
    /// one-`Starved` arm was C2.5 #4's deadlock.)
    pub finished: bool,
    /// Whether the *producer* is done feeding — the contract's stop
    /// condition. Every ROM producer loop wires it at its own end (see the
    /// module docs); the host contract test sets it to express when a stop
    /// is legitimate.
    pub producer_done: bool,
    /// Periods the feeder actually served (today's `SERVED` witness: it counts
    /// a `Starved` period too, because `take_chunk` ran and zero-filled —
    /// verbatim the pre-extraction counting).
    pub served: u32,
    /// Starved periods that happened *while the producer was alive* — the
    /// "count" of the ruled contract (starve ⇒ zero-fill, re-arm, count).
    /// Since F1 the ROM verdict judges this at **zero** (user ruling
    /// 2027-01-01, option (c)): the streaming gate stays red at the current
    /// shortfall regime (hello 7, sentence 23) until F0 buys the cycle
    /// margin and F3b sizes the seam; F3b owns re-ruling the constant, by
    /// name.
    pub underflows: u32,
    /// Whether the chain ended on the producer-done `Tail` — the ending that
    /// hands over every byte. The ROM's `drain:` witness prints it; an ended
    /// chain without a Tail emptied its ring on an exact-period residue
    /// (lossless too, but it names itself differently).
    pub ended_on_tail: bool,
}

impl FeederState {
    /// The state a fresh playback section (or session) resets to.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            finished: false,
            producer_done: false,
            served: 0,
            underflows: 0,
            ended_on_tail: false,
        }
    }
}

/// One feeder period: take a chunk from the ring into the DMA slot and decide
/// what the hardware does next — the ruled F3a contract, pinned by the legs
/// in `tests/tts_streaming_host.rs`.
///
/// * An ended chain (`finished`, set only by producer-done endings) touches
///   nothing: `(Starved, Stop)`.
/// * `Full` → re-arm.
/// * `Tail` (producer done, residue zero-padded) → hand it over once, latch
///   the end, and record it on [`FeederState::ended_on_tail`].
/// * `Starved` with the producer **alive** → `take_chunk` already zero-filled
///   the slot (silence is survivable, stale bytes are not) and consumed
///   nothing, so the ledger cannot drift: count the underflow and re-arm.
///   The run continues — this is the normal concurrent regime, not a fault.
/// * `Starved` with the producer **done** → the ring is empty and no more is
///   coming (the exact-period-residue case the `Tail` cannot catch): latch
///   the end and stop.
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
        // The chain ended (producer-done latch). Hand over nothing — `Stop`,
        // not the F2-era `Dead`: a stopped chain is not a killed consumer,
        // and the starve leg pins that nothing returns `Dead` anymore.
        return (Chunk::Starved, FeederAction::Stop);
    }
    let taken = feed.take_chunk(dst_l, dst_r, chunk, state.producer_done);
    state.served += 1;
    let action = match taken {
        Chunk::Full => FeederAction::Rearm,
        Chunk::Tail { .. } => {
            state.finished = true;
            state.ended_on_tail = true;
            FeederAction::RearmThenStop
        }
        Chunk::Starved => {
            if state.producer_done {
                // Empty ring, producer done: the run is over.
                state.finished = true;
                FeederAction::Stop
            } else {
                // The ruled contract's starve arm: the slot is zero-filled
                // silence, nothing was consumed, the chain lives. Counting
                // stays honest — F3b will judge this number, never hide it.
                state.underflows += 1;
                FeederAction::Rearm
            }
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
    /// The batch still could not be offered after [`SPIN_LIMIT`] yields: the
    /// consumer is dead. The loss is reported here by name and booked
    /// **nowhere** (F3a; the pre-extraction arm also booked it as pushed —
    /// the concealment the loss leg exists to catch). Against a live
    /// consumer this arm is unreachable; reaching it means a defect caught,
    /// never an escape hatch that keeps synthesis running into a dead end.
    Dropped {
        /// Yields spent before the give-up.
        yields: u32,
    },
}

/// The producer side's sample ledger — honest booking, F1's ledger law.
///
/// Counting is per channel-plane byte (the ROM pushes `L = R`, so one number
/// counts the plane):
///
/// - [`SeamLedger::pushed`] counts **only bytes the ring actually took**. The
///   pre-extraction shape (`total_pushed += batch` after every batch, pushed
///   or skipped) made `pushed == produced` hold while the ring held less —
///   that very equality was the concealment the loss leg exists to catch;
///   the F3a booking makes the equality mean what it says.
/// - [`SeamLedger::dropped`] is the reported loss; `pushed + dropped ==
///   produced` is the invariant the loss leg pins. The ROM's `drain:` line
///   prints it; F1 folds it into the verdict.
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
///    are spent, at which point the batch is reported lost
///    ([`PushOutcome::Dropped`]) and **nothing is booked**: the give-up is a
///    dead-consumer detector, not an escape hatch. (The pre-extraction arm
///    booked the drop as a push; F3a deleted that and the loss leg keeps it
///    deleted.)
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
            // cannot fire and mono/stereo length is asserted above. A
            // rejection would be a contract violation, and the legs observe
            // rejections from outside (the pushed-ledger check at every
            // yield); here it is unreachable-by-construction and the `let _`
            // is verbatim.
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
            // The give-up (F3a): no consumer came back within the bound, so
            // this is loss against a dead consumer — reported by name and
            // booked NOWHERE. The pre-extraction arm ran `ledger.pushed += n`
            // here (the C2b `total_pushed += batch` after a skipped push),
            // which is the concealment the loss leg exists to catch.
            // Against a live consumer this arm is unreachable: the yields
            // drive the real feeder, and the re-offer is the identical batch.
            ledger.dropped += n;
            return PushOutcome::Dropped { yields };
        }
        yield_fn(access);
        yields += 1;
        spins += 1;
    }
}
