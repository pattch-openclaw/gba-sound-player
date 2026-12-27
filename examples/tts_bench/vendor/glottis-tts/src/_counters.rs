//! Measurement-only cycle counters for the synthesis loop (ladder step 6).
//!
//! **This module changes nothing about the samples produced.** It counts. A build with
//! `dsp-counters` enabled and one without produce byte-identical audio; the only difference
//! is that this one can say where its cycles went. That property is what makes it safe to
//! vendor, and it is checked by a test rather than asserted here.
//!
//! # Why these two counters and not more
//!
//! Step 4 measured ~34,585 cycles per sample synthesized against an arithmetic budget of
//! ~331, and could not attribute any of it (`findings/FINDINGS-STEP4-BISECT.md`). The loop has
//! exactly two cost centres with different shapes, and `engine::sample_fed` already computes a
//! `frame` bool that separates them:
//!
//! - **per-sample**: the resonator path — nine cascade biquads plus the nasal zero, ~6 parallel
//!   branches, noise generation, the glottal source. Integer arithmetic (Q28 coefficients, Q27
//!   signals), running on every sample including silence.
//! - **per-frame**: the float update, gated by `wants_frame()` — roughly every 32 samples, and
//!   the only place `powf`/`sinf`/`cosf`/`expf` are called.
//!
//! Counting both sides of that gate answers the question step 4 left open: *is the cost
//! arithmetic, or is it the float update?* Everything else about attribution — which resonator,
//! which phone — would need many more counters and a much larger patch, for a question this one
//! answers first.
//!
//! # Counting method
//!
//! The GBA's timer 0 counts CPU cycles at 16.78 MHz. Reading it costs a handful of cycles, so a
//! counter is only meaningful where the work it brackets is large relative to that — which is why
//! this counts *aggregates* (one read per call site) rather than sampling individual iterations.
//! The caller supplies the read function; this module holds no hardware dependency and stays
//! `no_std`-clean.

/// What the synthesis loop spent its cycles on, split at the frame gate.
#[derive(Default, Clone, Copy, Debug)]
pub struct DspCounters {
    /// Cycles in the per-sample resonator path: everything except the float update.
    pub per_sample: u64,
    /// Cycles in the per-frame float update (`set_vtm_inputs` and friends).
    pub per_frame: u64,
    /// Samples synthesized — the denominator every figure below is taken over.
    pub samples: u64,
    /// Frames (float updates) taken. Dividing `frames` into `samples` gives the frame period
    /// actually observed, which should be ~32; if it is not, the estimate of "per-frame" cost
    /// per sample is wrong and worth knowing before trusting any split.
    pub frames: u64,
}

impl DspCounters {
    /// Cycles per sample synthesized, over both cost centres combined.
    pub fn cycles_per_sample(&self) -> u64 {
        if self.samples == 0 {
            0
        } else {
            (self.per_sample + self.per_frame) / self.samples
        }
    }

    /// Cycles per sample attributable to the per-sample resonator path alone.
    pub fn resonator_c_per_sample(&self) -> u64 {
        if self.samples == 0 {
            0
        } else {
            self.per_sample / self.samples
        }
    }

    /// Cycles per sample attributable to the float update alone.
    pub fn frame_c_per_sample(&self) -> u64 {
        if self.samples == 0 {
            0
        } else {
            self.per_frame / self.samples
        }
    }

    /// The observed frame period in samples: `samples / frames`. A frame is expected every ~32
    /// samples; a different number means the per-frame figure above is misattributed.
    pub fn observed_frame_period(&self) -> u64 {
        if self.frames == 0 {
            0
        } else {
            self.samples / self.frames
        }
    }

    /// The float update's share of the total, in permille (parts per thousand). Integer because this
    /// is `no_std` and a percentage would need more precision than it carries.
    ///
    /// **Always 0 unless a caller sets `per_frame`.** This crate has no cycle source — it is `no_std`
    /// and knows nothing about the GBA's timers — so it counts *events*, not time, and cannot split
    /// cycles by itself. A caller that brackets an utterance externally can attribute the frame work
    /// by timing a run with frames suppressed; until then this reads 0 and says so rather than
    /// reporting a share that was never measured. An earlier draft printed it as though it were data,
    /// and every row read `frame_share=0.0%` — true of the counter, misleading as a result.
    pub fn frame_share_permille(&self) -> u64 {
        let total = self.per_sample + self.per_frame;
        if total == 0 {
            0
        } else {
            self.per_frame * 1000 / total
        }
    }

    /// Whether this struct carries a measured cycle split at all. False for anything the engine
    /// counted on its own, because it counts events and has no clock.
    pub fn has_cycle_split(&self) -> bool {
        self.per_frame > 0 || self.per_sample > 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_counters_divide_by_zero_safely() {
        let c = DspCounters::default();
        assert_eq!(c.cycles_per_sample(), 0);
        assert_eq!(c.resonator_c_per_sample(), 0);
        assert_eq!(c.frame_c_per_sample(), 0);
        assert_eq!(c.observed_frame_period(), 0);
        assert_eq!(c.frame_share_permille(), 0);
    }

    #[test]
    fn the_split_adds_up() {
        // The two halves must sum to the whole, or a figure quoted from one is not comparable with
        // one quoted from the other.
        //
        // The numbers are step 4's measurement: ~34,585 cycles per sample over 1,000 samples, split
        // into a resonator share and a frame share. Note the division — 34,585,000 cycles over 1,000
        // samples is 34,585 *per sample*, and an earlier draft of this test wrote the total where a
        // rate belonged and failed. That is the same class of error as step 2's denominator mistake,
        // in miniature, which is why the assertion below checks both the rate and the sum.
        let c = DspCounters {
            per_sample: 30_000_000,
            per_frame: 4_585_000,
            samples: 1_000,
            frames: 31,
        };
        assert_eq!(c.cycles_per_sample(), 34_585);
        assert_eq!(c.resonator_c_per_sample(), 30_000);
        assert_eq!(c.frame_c_per_sample(), 4_585);
        assert_eq!(
            c.resonator_c_per_sample() + c.frame_c_per_sample(),
            c.cycles_per_sample(),
            "the two halves must sum to the whole"
        );
    }

    #[test]
    fn the_observed_period_recovers_the_frame_size() {
        // 1000 samples over 31 frames is ~32 samples a frame — the number the per-frame cost
        // estimate assumes. If this drifts, the split is wrong.
        let c = DspCounters {
            per_sample: 0,
            per_frame: 0,
            samples: 992,
            frames: 31,
        };
        assert_eq!(c.observed_frame_period(), 32);
    }

    #[test]
    fn the_share_is_a_fraction_of_the_whole() {
        let c = DspCounters {
            per_sample: 900,
            per_frame: 100,
            samples: 1,
            frames: 1,
        };
        assert_eq!(c.frame_share_permille(), 100); // 100/1000 = 10%
    }
}
