//! Streaming-delivered preview (F4's first red, surveyed — `TTS_PLAN.md`).
//!
//! The F4 entry names the expected red before F4 exists: the streamed run
//! delivers 8,646 of "Hello"'s pinned 9,242 samples, and the corpus probe
//! prints `adv/50` (renderer-appended) against `out` (streamed) on every run.
//! This module is the *scout* for that red: pure helpers that classify the
//! difference between the canonical FIFO stream and the stream the streaming
//! drive actually emits, plus a reconstruction of the dip pattern the ROM's
//! `drain:` line counts. It witnesses nothing and pins nothing — the bin over
//! [`crate::stream_preview`] turns these into listening material (the
//! `tts-fallback-preview` discipline: WAVs are listening artifacts, never
//! pins), and F4 lands the real witness with its own pins.
//!
//! Why the host can stand in for the ROM here: the ROM's byte path is
//! `pull_frame_fifo` → paced push → `RingFeed` → DMA. The seam's ledger laws
//! (F1) prove every byte the drive pulls is delivered, in order; the feeder
//! only ever *inserts* zero-filled periods (a starve consumes nothing). So
//! the bytes between the dips are the drive's output verbatim — diff those
//! against canon and the listening question splits cleanly in two: content
//! (this module) versus dip timing (the reconstruction below).

use alloc::vec::Vec;

/// One DMA period in samples, for the selected backend's clock — the same
/// `chunk_samples` the ROM's `CHAIN.chunk_samples` and the fold witness pad
/// against.
#[must_use]
pub fn period_samples() -> usize {
    crate::chunk_samples() as usize
}

/// The run of FIFO-silence bytes (`0x00`, the signed FIFO's zero) at the head
/// of a stream. The batch path's leading-silence trim and the incremental
/// path's lack of one (F5's open parity question) both show up here first.
#[must_use]
pub fn leading_silence_run(bytes: &[u8]) -> usize {
    bytes.iter().take_while(|&&b| b == 0).count()
}

/// How the driven stream differs from the canonical one, after each side's
/// leading-silence run is trimmed (the trim is a *named* field, never folded
/// silently into the byte comparison — F5's choice must stay visible).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GapReport {
    /// Bytes of `0x00` at the head of the canonical stream (batch `speak()`
    /// trims, so canonically this is 0 — recorded, not assumed).
    pub canon_lead_silence: usize,
    /// Bytes of `0x00` at the head of the driven stream (the untrimmed lead,
    /// if any, that the batch canon does not carry).
    pub driven_lead_silence: usize,
    /// Equal bytes from the aligned heads before the first divergence.
    pub common_prefix: usize,
    /// Bytes the canonical stream has past the driven stream's length
    /// (aligned). The pure tail drop F4 names is exactly this term with
    /// `interior_mismatch == 0 && extra_in_driven == 0`.
    pub tail_missing: usize,
    /// Bytes the driven stream has past the canonical stream's length.
    pub extra_in_driven: usize,
    /// Differing byte positions past the first divergence (an upper bound on
    /// seam-content drift: chunk-boundary prosody differs from a single
    /// whole-text `speak()` by construction at every seam — F4 rules what
    /// the concurrent canon *is*; this number is its input, not its verdict).
    pub interior_mismatch: usize,
}

impl GapReport {
    /// The driven stream is the canonical stream's prefix: nothing moved,
    /// nothing reordered, only the tail is missing.
    #[must_use]
    pub fn pure_tail_drop(&self) -> bool {
        self.interior_mismatch == 0 && self.extra_in_driven == 0
    }
}

/// Compare the two FIFO byte streams. Both sides are aligned by their leading
/// silence run first (recorded in the report, never silently dropped).
#[must_use]
pub fn compare_streams(canon: &[u8], driven: &[u8]) -> GapReport {
    let cl = leading_silence_run(canon);
    let dl = leading_silence_run(driven);
    let a = &canon[cl..];
    let b = &driven[dl..];
    let n = a.len().min(b.len());
    let mut common = 0usize;
    while common < n && a[common] == b[common] {
        common += 1;
    }
    let interior_mismatch = (common..n).filter(|&i| a[i] != b[i]).count();
    GapReport {
        canon_lead_silence: cl,
        driven_lead_silence: dl,
        common_prefix: common,
        tail_missing: a.len().saturating_sub(b.len()),
        extra_in_driven: b.len().saturating_sub(a.len()),
        interior_mismatch,
    }
}

/// Reconstruct a dip pattern: fold `dips` zero-filled DMA periods into
/// `stream`, evenly spaced across its real-period count (dip `k` of `dips`
/// lands before real period `k · real_periods / dips`).
///
/// **This is a reconstruction, not a replay.** The ROM's `drain:` line counts
/// the dips but not their positions; this artifact answers the listening
/// question the count implies — *how bad is N dips across T seconds?* — with
/// the same bytes the listener would meet between the ROM's dips. When
/// `dips ≥ real_periods` the spacing degenerates (floor-division clusters,
/// including at the head); the artifact stays indicative only, never a pin.
#[must_use]
pub fn inject_dips(stream: &[u8], dips: usize) -> Vec<u8> {
    let period = period_samples();
    if dips == 0 {
        return Vec::from(stream);
    }
    let real_periods = stream.len().div_ceil(period).max(1);
    let mut out = Vec::with_capacity(stream.len() + dips * period);
    let mut placed = 0usize;
    for t in 0..=real_periods {
        // Dip k (1-based) belongs before real period `k * real_periods / dips`
        // — nondecreasing in k, so place everything whose boundary has passed.
        while placed < dips && (placed + 1) * real_periods / dips <= t {
            out.resize(out.len() + period, 0);
            placed += 1;
        }
        let s = t * period;
        if s >= stream.len() {
            break;
        }
        out.extend_from_slice(&stream[s..(s + period).min(stream.len())]);
    }
    // The boundary walk always places all `dips`, but the length promise must
    // not depend on that argument.
    while placed < dips {
        out.resize(out.len() + period, 0);
        placed += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p() -> usize {
        period_samples()
    }

    /// A stream of `n` whole periods, each a constant distinct byte.
    fn periods(n: usize) -> Vec<u8> {
        let mut v = Vec::with_capacity(n * p());
        for t in 0..n {
            v.resize(v.len() + p(), 0x11 + t as u8);
        }
        v
    }

    #[test]
    fn leading_silence_counts_fifo_zero_only() {
        // FIFO silence is 0x00 (the signed FIFO's zero, the same value the
        // pinned fifo_byte maps 0 to). 0x80 is NOT silence here.
        let mut v = vec![0u8; 7];
        v.extend_from_slice(&[0x80, 0, 1]);
        assert_eq!(leading_silence_run(&v), 7);
        assert_eq!(leading_silence_run(&[]), 0);
        assert_eq!(leading_silence_run(&[1; 4]), 0);
    }

    #[test]
    fn compare_identical_reports_zero() {
        let a = periods(3);
        let r = compare_streams(&a, &a);
        assert_eq!(
            r,
            GapReport {
                canon_lead_silence: 0,
                driven_lead_silence: 0,
                common_prefix: a.len(),
                tail_missing: 0,
                extra_in_driven: 0,
                interior_mismatch: 0,
            }
        );
        assert!(r.pure_tail_drop());
    }

    #[test]
    fn compare_classifies_a_pure_tail_drop() {
        let a = periods(5);
        let b = a[..3 * p()].to_vec();
        let r = compare_streams(&a, &b);
        assert_eq!(r.common_prefix, 3 * p());
        assert_eq!(r.tail_missing, 2 * p());
        assert_eq!(r.extra_in_driven, 0);
        assert_eq!(r.interior_mismatch, 0);
        assert!(r.pure_tail_drop());
    }

    #[test]
    fn compare_counts_interior_divergence() {
        let a = periods(3);
        let mut b = a.clone();
        b[1] ^= 0xff; // an interior drift inside the common head
        b[2 * p() + 1] ^= 0x02; // and one past it
        let r = compare_streams(&a, &b);
        assert_eq!(r.common_prefix, 1); // diverged at the first drift
        assert_eq!(r.interior_mismatch, 2); // both counted past the divergence
        assert!(!r.pure_tail_drop());
    }

    #[test]
    fn compare_aligns_a_leading_silence_difference() {
        // The F5 shape: the driven stream carries an untrimmed lead the batch
        // canon does not. Alignment must see the payload as identical, and
        // the lead must stay visible as its own term.
        let canon = periods(2);
        let mut driven = vec![0u8; 100];
        driven.extend_from_slice(&canon);
        let r = compare_streams(&canon, &driven);
        assert_eq!(r.canon_lead_silence, 0);
        assert_eq!(r.driven_lead_silence, 100);
        assert_eq!(r.common_prefix, canon.len());
        assert_eq!(r.tail_missing, 0);
        assert_eq!(r.extra_in_driven, 0);
        assert!(r.pure_tail_drop());
    }

    #[test]
    fn inject_zero_dips_is_the_identity() {
        let s = periods(3);
        assert_eq!(inject_dips(&s, 0), s);
    }

    #[test]
    fn inject_adds_exactly_dips_zero_periods() {
        // The length promise, over shapes on both sides of whole-period.
        for len_periods in [1usize, 4, 9] {
            for dips in [1usize, 3, 8] {
                let s = periods(len_periods);
                let out = inject_dips(&s, dips);
                assert_eq!(out.len(), s.len() + dips * p());
                // Every real byte survives, in order: stripping whole zero
                // periods must rebuild the input.
                let stripped: Vec<u8> = out
                    .chunks(p())
                    .filter(|c| c.iter().any(|&b| b != 0))
                    .flat_map(|c| c.iter().copied())
                    .collect();
                assert_eq!(stripped, s);
            }
        }
    }

    #[test]
    fn inject_spaces_dips_evenly_when_one_per_real_period_fits() {
        // Four real periods, four dips: the floor-division schedule places
        // one dip before each boundary 1..=4 — A 0 B 0 C 0 D 0.
        let s = periods(4);
        let out = inject_dips(&s, 4);
        let chunks: Vec<&[u8]> = out.chunks_exact(p()).collect();
        assert_eq!(chunks.len(), 8);
        for i in 0..4 {
            assert!(chunks[2 * i].iter().all(|&b| b == 0x11 + i as u8));
            assert!(chunks[2 * i + 1].iter().all(|&b| b == 0));
        }
    }

    #[test]
    fn inject_beyond_one_dip_per_period_is_still_complete_and_ordered() {
        // Spacing degenerates (the doc's caveat), completeness does not:
        // every dip is present and the payload keeps its order.
        let s = periods(1);
        let out = inject_dips(&s, 3);
        assert_eq!(out.len(), 4 * p());
        let zero_periods = out
            .chunks_exact(p())
            .filter(|c| c.iter().all(|&b| b == 0))
            .count();
        assert_eq!(zero_periods, 3);
        let payload: Vec<u8> = out
            .chunks_exact(p())
            .find(|c| c.iter().any(|&b| b != 0))
            .map(<[u8]>::to_vec)
            .unwrap();
        assert_eq!(payload, s);
    }
}
