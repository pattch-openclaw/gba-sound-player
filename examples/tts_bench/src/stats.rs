//! Per-window cost fold — running min / max / sum / worst-window index.
//!
//! Ported from opus_spike's stats module under this repo's shared-consumer
//! rule: the ROM-side stats fold lives in this **library**, is `no_std`
//! pure-Rust with no MMIO, and the host gate (`make tts-test`) drives the
//! *same functions* over hand-built sequences. The ROM calls this one
//! implementation, so host and ROM cannot share a transcription mistake of
//! the fold rules (tie convention, worst-case wrap arithmetic) with a screen
//! verdict as the only oracle.
//!
//! The fold is deliberately **division-free**: the ROM reports sum + count
//! and the mean is derived as arithmetic (host-side). This keeps the
//! measurement path under the same rule the synthesis path follows — no
//! software divide anywhere near the numbers being measured (the ARM7TDMI
//! has none).
//!
//! Overflow model: cycles accumulate in `u64`, so even a pathological 2^32-cycle
//! window cannot wrap the sum. A *window* larger than u32 (the timer pair wrapped
//! mid-synthesis) saturates into [`WORST_WRAPPED`] — that window is reported as
//! worst and the flag fails the ROM's serial checkpoint loudly rather than
//! silently truncating a cycle count.

/// Sentinel window value meaning "the counter pair wrapped before the window
/// closed" (raw > u32::MAX). Not a real cycle count; it makes the window
/// worst-by-construction and trips the harness's wrap checkpoint.
pub const WORST_WRAPPED: u32 = u32::MAX;

/// Compute cycles between two counter readings, handling the 32-bit wrap.
///
/// The GBA's timer pair (timer2 low + timer3 high) forms a 32-bit composite
/// that wraps every 2^32 cycles (~256 seconds at 16.78 MHz). A window that
/// spans the wrap would read as a huge positive number; this function detects
/// the wrap by checking if `end < start` (unsigned) and saturates to
/// [`WORST_WRAPPED`] in that case.
#[must_use]
pub const fn cycles_between(start: u32, end: u32) -> u32 {
    if end >= start {
        end.wrapping_sub(start)
    } else {
        // Wrapped: the counter went past 2^32 between start and end.
        WORST_WRAPPED
    }
}

/// Running cost fold for one synthesis pass.
#[derive(Clone, Debug, Default)]
pub struct SynthCost {
    /// Number of windows measured (synthesis chunks).
    pub count: u32,
    /// Minimum cycle count observed.
    pub min: u32,
    /// Index of the minimum window (0-based).
    pub min_index: u32,
    /// Maximum cycle count observed (or [`WORST_WRAPPED`] if any wrapped).
    pub max: u32,
    /// Index of the maximum window (0-based).
    pub max_index: u32,
    /// Sum of all cycle counts (u64 to avoid overflow on long passes).
    pub sum: u64,
    /// True if any window saturated via [`cycles_between`] (counter wrapped).
    pub wrapped: bool,
}

impl SynthCost {
    /// A fresh fold with no observations.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            count: 0,
            min: u32::MAX,
            min_index: 0,
            max: 0,
            max_index: 0,
            sum: 0,
            wrapped: false,
        }
    }

    /// Record one window's cycle count.
    ///
    /// `index` is the 0-based window number (for worst-case reporting).
    pub fn record(&mut self, index: u32, cycles: u32) {
        self.count += 1;
        self.sum += u64::from(cycles);

        if cycles < self.min {
            self.min = cycles;
            self.min_index = index;
        }
        if cycles > self.max || cycles == WORST_WRAPPED {
            self.max = cycles;
            self.max_index = index;
        }
        if cycles == WORST_WRAPPED {
            self.wrapped = true;
        }
    }

    /// Whether any window wrapped the 32-bit counter.
    #[must_use]
    pub const fn has_wrap(&self) -> bool {
        self.wrapped
    }

    /// Whether the fold has observed anything.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.count == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cycles_between_no_wrap() {
        assert_eq!(cycles_between(0, 0), 0);
        assert_eq!(cycles_between(7, 7), 0);
        assert_eq!(cycles_between(100, 141), 41);
        assert_eq!(cycles_between(0, u32::MAX), u32::MAX);
    }

    #[test]
    fn cycles_between_wrap() {
        // end < start means the counter wrapped.
        assert_eq!(cycles_between(u32::MAX - 10, 5), WORST_WRAPPED);
        assert_eq!(cycles_between(100, 50), WORST_WRAPPED);
    }

    #[test]
    fn fold_tracks_min_max_sum() {
        let mut fold = SynthCost::new();
        fold.record(0, 100);
        fold.record(1, 50);
        fold.record(2, 200);
        fold.record(3, 75);

        assert_eq!(fold.count, 4);
        assert_eq!(fold.min, 50);
        assert_eq!(fold.min_index, 1);
        assert_eq!(fold.max, 200);
        assert_eq!(fold.max_index, 2);
        assert_eq!(fold.sum, 425);
        assert!(!fold.has_wrap());
    }

    #[test]
    fn fold_detects_wrap() {
        let mut fold = SynthCost::new();
        fold.record(0, 100);
        fold.record(1, WORST_WRAPPED);
        fold.record(2, 50);

        assert!(fold.has_wrap());
        assert_eq!(fold.max, WORST_WRAPPED);
        assert_eq!(fold.max_index, 1);
    }

    #[test]
    fn fold_empty() {
        let fold = SynthCost::new();
        assert!(fold.is_empty());
        assert_eq!(fold.count, 0);
        assert_eq!(fold.sum, 0);
    }

    #[test]
    fn sum_does_not_overflow_u32() {
        // Two windows of u32::MAX would overflow u32 but not u64.
        let mut fold = SynthCost::new();
        fold.record(0, u32::MAX);
        fold.record(1, u32::MAX);
        assert_eq!(fold.sum, 2 * u64::from(u32::MAX));
    }
}
