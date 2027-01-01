//! Incremental rendering state and methods for SAM.
//!
//! This module provides an `IncrementalSamRenderer` that can render one frame at a time,
//! enabling concurrent synthesis and playback. The existing `process_frames` function is
//! preserved for backward compatibility.

use alloc::vec::Vec;

use super::{OutputBuffer, Phoneme, PreparedFrames, sinus};

/// Stateful incremental renderer for SAM TTS engine.
///
/// This struct holds all the state needed to render one frame at a time, allowing
/// the caller to interleave rendering with other work (like DMA playback).
pub struct IncrementalSamRenderer {
    /// The prepared frames from phoneme parsing
    prepared_frames: PreparedFrames,

    /// Current position in the frame list
    pos: usize,

    /// Remaining frames to render
    frame_count: usize,

    /// Speed control counter (counts down from `speed` value)
    speed_counter: u8,

    /// Original speed value for resetting the counter
    speed: u8,

    /// Oscillator phases for formant synthesis
    phase1: u32,
    phase2: u32,
    phase3: u32,

    /// Glottal pulse state
    glottal_pulse: isize,
    mem38: isize,

    /// Last sample offset for consonant rendering
    last_sample_offset: usize,
}

impl IncrementalSamRenderer {
    /// Create a new incremental renderer from prepared frames.
    pub fn new(prepared_frames: PreparedFrames, speed: u8) -> Self {
        let initial_pitch = prepared_frames.frames[0].pitch as isize;
        let frame_count = prepared_frames.frame_count;

        Self {
            prepared_frames,
            pos: 0,
            frame_count,
            speed_counter: speed,
            speed,
            phase1: 0,
            phase2: 0,
            phase3: 0,
            glottal_pulse: initial_pitch,
            mem38: (initial_pitch * 3) / 4,
            last_sample_offset: 0,
        }
    }

    /// Render one frame's worth of samples into the output buffer.
    ///
    /// Returns `true` if more frames are available, `false` if rendering is complete.
    ///
    /// # Bounds checking
    ///
    /// This method checks that the output buffer has sufficient space before writing.
    /// If the buffer is full, it returns `false` without advancing state, allowing the caller
    /// to drain the buffer and retry. This prevents the overflow bug where a single call could
    /// write 57,864 samples into a 16,384-byte buffer.
    pub fn render_next(&mut self, output: &mut OutputBuffer) -> bool {
        self.render_next_impl::<false, _>(output, &mut || 0).0
    }

    /// F0 leg 1/2 — the **same unit**, probed (TTS_PLAN.md "F0 leg 1 as
    /// landed" next step): one caller-supplied clock read at unit boundaries,
    /// never per sample — 4 reads per voiced unit, 3 per unvoiced. The clock
    /// is a closure so this crate stays hardware-blind; the GBA bench hands in
    /// its cycle counter and owns the overhead accounting (`synth_probe`).
    /// With `P = false` the spans const-fold away: the shipping `render_next`
    /// pays nothing, and there is exactly **one** body — a forked probe build
    /// is how the `process_frames`/`incremental` pair drifted once already.
    ///
    /// `UnitSpan` boundaries: `mix_c` is the 5-sample oscillator block, `write_c`
    /// is `OutputBuffer::ary` (the bit-expansion writes), `total_c` runs from
    /// entry to just past `ary` on the voiced path / just past `render_sample`
    /// on the unvoiced path, and `book_c` measures the unit tail **after** that
    /// window — the speed/glottal/mem38 bookkeeping, the phase advance, the
    /// interleaved consonant `render_sample` and the pulse restart. The window
    /// legs 2–3 would optimize is `mix_c + write_c`; `total_c + book_c` is what
    /// a caller's window around the call contains, so the two together close
    /// the attribution (a corpus run left ~35 % of the render window outside
    /// the unit spans before `book_c` existed — measured, not guessed).
    /// Clock reads per unit: 4 voiced (entry, mix, write, exit), 3 unvoiced
    /// (entry, write, exit).
    pub fn render_next_probed<F: FnMut() -> u32>(
        &mut self,
        output: &mut OutputBuffer,
        mut clock: F,
    ) -> (bool, UnitSpan) {
        self.render_next_impl::<true, F>(output, &mut clock)
    }

    /// F0 leg 2 (TTS_PLAN.md): the streaming producer's unit drive — the
    /// hottest loop in the product (mix reads `SIN_TABLE` 10× and `frames`
    /// 30× per output sample). Deliberately **not** placement-attributed:
    /// pinning this body to `.iwram` was measured and lost. The drive runs
    /// once per unit (~3.2 output samples); with the bench's caller on
    /// cartridge, an out-of-line pin turns every unit into a cross-memory
    /// `bl` through an ABS long-call thunk — fat LTO otherwise inlines the
    /// drive into the caller. Measured (corpus probe arm): tables + the
    /// naturally-out-of-line bit-expansion body pinned, drive inlined:
    /// synth 864.5 c/sample; the same arm with this body forced out of line
    /// in `.iwram`: 875.5 — the CORE spans get cheaper (write 130.3 →
    /// 107.8) and the calls layer eats more than that outside the spans.
    /// Re-open only in a link where the *caller* is pinned too (a TTS-hosted
    /// album image), where the call does not cross memories. One body either
    /// way (leg 5's rule — probe and shipping `render_next` are the same
    /// unit).
    fn render_next_impl<const P: bool, F: FnMut() -> u32>(
        &mut self,
        output: &mut OutputBuffer,
        clock: &mut F,
    ) -> (bool, UnitSpan) {
        if self.frame_count == 0 || self.pos >= self.prepared_frames.frames.len() {
            return (false, UnitSpan::default());
        }

        // Bounds check: ensure we have space for at least one frame's worth
        // of samples. A single frame can produce up to ~256 samples
        // (consonant sample table) or 5 samples (voiced phoneme), plus
        // write-ahead. Use a conservative estimate of 512 samples. (The
        // logical capacity, not `buffer.len()` — the F0 leg 3b pad tail is
        // write-only and never part of the writable span.)
        let current_sample_pos = output.sample_count();
        if current_sample_pos + 512 >= output.capacity() {
            // Buffer full: caller must drain before we can continue.
            return (false, UnitSpan::default());
        }

        let flags = self.prepared_frames.frames[self.pos].sampled_consonant_flag;

        // Probe t0 (rule 8: unit-boundary reads only; const-folded when !P).
        // `pos0` is the raw timetable position: `position / 50` truncates per
        // unit, so the advance is summed in timetable units and divided once.
        let t0 = if P { clock() } else { 0 };
        let pos0 = if P { output.position() } else { 0 };
        let mut span = UnitSpan::default();
        // Where this unit's measured work window ends (voiced: past `ary`;
        // unvoiced: past `render_sample`); `book_c` runs from here to exit.
        let mut t_work_end = t0;

        /// One exit read: prices the unit tail into `book_c` and closes the
        /// advance. Exactly one call site runs per unit, so the probe adds one
        /// clock read per unit over the pre-`book_c` shape, at every exit.
        #[inline(always)]
        fn note_exit<const Q: bool, G: FnMut() -> u32>(
            clock: &mut G,
            span: &mut UnitSpan,
            output: &OutputBuffer,
            pos0: usize,
            t_work_end: u32,
        ) {
            if Q {
                let t_exit = clock();
                span.book_c = t_exit.wrapping_sub(t_work_end);
                span.pos_advance = (output.position() - pos0) as u32;
            }
        }

        // unvoiced sampled phoneme?
        if flags & 248 != 0 {
            self.last_sample_offset = super::render_sample(
                output,
                self.last_sample_offset,
                flags,
                self.prepared_frames.frames[self.pos & 0xff].pitch,
            );
            if P {
                t_work_end = clock();
                span.path = SpanPath::Unvoiced;
                span.total_c = t_work_end.wrapping_sub(t0);
            }

            // skip ahead two in the phoneme buffer
            self.pos += 2;
            self.frame_count -= 2;
            self.speed_counter = self.speed;
        } else {
            // Voiced phoneme: generate formant synthesis
            let mut ary = [0_u8; 5];

            let mut p1: u32 = self.phase1 * 256;
            let mut p2: u32 = self.phase2 * 256;
            let mut p3: u32 = self.phase3 * 256;

            for sample in ary.iter_mut() {
                // Sine oscillators
                let sp1 = sinus(((p1 >> 8) & 0xff) as u8);
                let sp2 = sinus(((p2 >> 8) & 0xff) as u8);

                // Square oscillator
                let rp3: i8 = if 0xff & (p3 >> 8) < 129 { -0x70 } else { 0x70 };

                let sin1: i32 =
                    sp1 as i32 * (self.prepared_frames.frames[self.pos].a1 & 0x0F) as i32;
                let sin2: i32 =
                    sp2 as i32 * (self.prepared_frames.frames[self.pos].a2 & 0x0F) as i32;
                let rect: i32 =
                    rp3 as i32 * (self.prepared_frames.frames[self.pos].a3 & 0x0F) as i32;

                // Sum the oscillators and convert to unsigned 8 bit audio
                let mix = (sin1 + sin2 + rect + 4096) / 32;

                *sample = mix as u8;

                p1 += self.prepared_frames.frames[self.pos].f1 as u32 * 256 / 4;
                p2 += self.prepared_frames.frames[self.pos].f2 as u32 * 256 / 4;
                p3 += self.prepared_frames.frames[self.pos].f3 as u32 * 256 / 4;
            }

            let t_mix = if P { clock() } else { 0 };
            output.ary(0, ary);
            if P {
                t_work_end = clock();
                span.path = SpanPath::Voiced;
                span.total_c = t_work_end.wrapping_sub(t0);
                span.mix_c = t_mix.wrapping_sub(t0);
                span.write_c = t_work_end.wrapping_sub(t_mix);
            }

            self.speed_counter -= 1;

            if self.speed_counter == 0 {
                self.pos += 1; // go to next amplitude
                self.frame_count -= 1;

                if self.frame_count == 0 {
                    note_exit::<P, F>(clock, &mut span, output, pos0, t_work_end);
                    return (false, span);
                }

                self.speed_counter = self.speed;
            }

            self.glottal_pulse -= 1;

            if self.glottal_pulse != 0 {
                // not finished with a glottal pulse
                self.mem38 -= 1;

                // within the first 75% of the glottal pulse?
                if self.mem38 != 0 || flags == 0 {
                    // Update phases using the current (potentially advanced) pos,
                    // matching process_frames' ordering: the phase accumulation
                    // happens AFTER pos may have been incremented by speed_counter.
                    self.phase1 += self.prepared_frames.frames[self.pos].f1 as u32;
                    self.phase2 += self.prepared_frames.frames[self.pos].f2 as u32;
                    self.phase3 += self.prepared_frames.frames[self.pos].f3 as u32;
                    note_exit::<P, F>(clock, &mut span, output, pos0, t_work_end);
                    return (true, span);
                }

                // voiced sampled phonemes interleave the sample with the glottal pulse
                self.last_sample_offset = super::render_sample(
                    output,
                    self.last_sample_offset,
                    flags,
                    self.prepared_frames.frames[self.pos & 0xFF].pitch,
                );
            }
        }

        // The reference implementation has a bug and tries to read beyond the end of the frame
        // list. In JavaScript this returns undefined, but in rust this results in a panic.
        // The exit read sits before the guard so both fall-through exits carry
        // the tail bookkeeping — and so an interleaved consonant `render_sample`
        // (which advanced the position after this unit's `ary`) lands in **this**
        // unit's advance: summed over the stream, `pos_advance` equals the
        // buffer's total written position, exactly.
        note_exit::<P, F>(clock, &mut span, output, pos0, t_work_end);
        if self.frame_count == 0 {
            return (false, span);
        }

        self.glottal_pulse = self.prepared_frames.frames[self.pos].pitch as isize;
        if self.glottal_pulse > 0 {
            self.mem38 = (self.glottal_pulse * 3) / 4;
        }

        // reset the formant wave generators to keep them in sync with the glottal pulse
        self.phase1 = 0;
        self.phase2 = 0;
        self.phase3 = 0;

        (true, span)
    }

    /// Check if rendering is complete.
    pub fn is_finished(&self) -> bool {
        self.frame_count == 0 || self.pos >= self.prepared_frames.frames.len()
    }

    /// Reset the renderer to its initial state.
    pub fn reset(&mut self, speed: u8) {
        let initial_pitch = self.prepared_frames.frames[0].pitch as isize;

        self.pos = 0;
        self.frame_count = self.prepared_frames.frame_count;
        self.speed_counter = speed;
        self.speed = speed;
        self.phase1 = 0;
        self.phase2 = 0;
        self.phase3 = 0;
        self.glottal_pulse = initial_pitch;
        self.mem38 = (initial_pitch * 3) / 4;
        self.last_sample_offset = 0;
    }
}

/// Which unit a probed `render_next` call ran (or `None` for a skipped call:
/// finished, or the output buffer full). Counts turn the span totals into
/// per-path rates; see the bench's `CORE:` line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SpanPath {
    #[default]
    None,
    Voiced,
    Unvoiced,
}

/// Cycles between the probe boundaries of one [`SpanPath`] unit, as measured
/// by the caller's clock. Meaningless unless produced by
/// [`IncrementalSamRenderer::render_next_probed`]; always zero from
/// [`IncrementalSamRenderer::render_next`]. The unit arithmetic is wrapping:
/// the caller accumulates into u64 and prices the clock reads itself.
#[derive(Debug, Clone, Copy, Default)]
pub struct UnitSpan {
    pub total_c: u32,
    pub mix_c: u32,
    pub write_c: u32,
    /// The unit tail after the work window: speed/glottal bookkeeping, phase
    /// advance, interleaved consonant sample, pulse restart. This is the term
    /// a caller's window contains but `total_c` did not.
    pub book_c: u32,
    pub path: SpanPath,
    /// **Appended** output, in timetable units (50 per sample), as the raw
    /// `position` delta over this unit. Deliberately not a byte count: `ary`
    /// writes 5 bytes over a `TIMETABLE[old][0]` advance (162 units ≈ 3.24
    /// samples for a voiced unit), the write-ahead overlap — counting writes
    /// as samples inflated the core denominator ~1.5× (leg 5's recorded error).
    /// Snapshot at exit, so an interleaved consonant's advance lands here.
    pub pos_advance: u32,
}

#[cfg(test)]
mod tests {
    use super::*;
    // The dormant-test repair: this module's legs have not compiled on the
    // host since the crate was extracted (`use alloc::vec` lives at the
    // module tops that the tests do not inherit) — restored minimally so the
    // probe-parity leg below actually runs; `make tts-test` covers it now.
    use crate::renderer::{Phoneme, prepare_frames};
    use alloc::vec;

    #[test]
    fn test_incremental_renderer_creation() {
        // Create a simple test case
        let phonemes = vec![Phoneme {
            index: 5, // Some valid phoneme index
            length: 10,
            stress: 0,
        }];

        let prepared = prepare_frames(&phonemes, 100, 127, 127, false);
        let renderer = IncrementalSamRenderer::new(prepared, 64);

        assert!(!renderer.is_finished());
    }

    #[test]
    fn test_render_next_produces_output() {
        let phonemes = vec![Phoneme {
            index: 5,
            length: 10,
            stress: 0,
        }];

        let prepared = prepare_frames(&phonemes, 100, 127, 127, false);
        let mut renderer = IncrementalSamRenderer::new(prepared, 64);
        let mut output = OutputBuffer::new(1024);

        // Render one frame
        let has_more = renderer.render_next(&mut output);

        // Should have produced some output (or at least not crashed)
        assert!(output.position() > 0 || !has_more);
    }

    /// The probe is a measurement, not a second engine: a probed render must
    /// be **byte-identical** to the shipping one, or every number taken
    /// through it describes a different machine.
    #[test]
    fn probed_render_matches_production_bytes_and_reports_spans() {
        let phonemes = vec![
            Phoneme {
                index: 5,
                length: 10,
                stress: 0,
            },
            Phoneme {
                index: 24,
                length: 8,
                stress: 0,
            },
        ];
        let mut prod =
            IncrementalSamRenderer::new(prepare_frames(&phonemes, 100, 127, 127, false), 64);
        let mut probe =
            IncrementalSamRenderer::new(prepare_frames(&phonemes, 100, 127, 127, false), 64);
        let mut out_p = OutputBuffer::new(4096);
        let mut out_q = OutputBuffer::new(4096);

        // A deterministic monotone clock: every read advances, so any span
        // that should contain a read cannot read zero.
        let mut ticks = 0u32;
        let mut clock = || {
            ticks = ticks.wrapping_add(7);
            ticks
        };

        let mut saw_voiced = false;
        let mut sum_advance = 0u32;
        let mut saw_advance_after_book = false;
        for _ in 0..32 {
            let more_prod = prod.render_next(&mut out_p);
            let (more_probe, span) = probe.render_next_probed(&mut out_q, &mut clock);
            assert_eq!(more_prod, more_probe);
            assert_eq!(out_p.position(), out_q.position());
            // `position` is timetable units (50 per sample) — compare the
            // written byte span, not the raw position.
            assert_eq!(
                &out_p.buffer[..out_p.sample_count()],
                &out_q.buffer[..out_q.sample_count()]
            );
            sum_advance += span.pos_advance;
            // The exit read closes the advance **after** the work window, so a
            // unit whose tail advanced the output (interleaved consonant, or
            // any write at exit) reports more than the window's own advance.
            if span.book_c > 0 && span.path != SpanPath::None {
                saw_advance_after_book = true;
            }
            match span.path {
                SpanPath::Voiced => {
                    saw_voiced = true;
                    assert!(span.mix_c > 0, "mix span must contain a clock read");
                    assert!(span.write_c > 0, "write span must contain a clock read");
                    assert_eq!(span.total_c, span.mix_c + span.write_c);
                    // Appended, not written: `ary` writes 5 bytes over a
                    // 162-unit advance (TIMETABLE[0][0]); the write-ahead
                    // overlap is why counting writes inflated the denominator.
                    assert!(
                        span.pos_advance > 0 && span.pos_advance < 5 * 50,
                        "voiced advance must be real appended output, got {}",
                        span.pos_advance
                    );
                }
                SpanPath::Unvoiced => {
                    assert!(span.total_c > 0);
                    assert_eq!(span.mix_c, 0);
                }
                SpanPath::None => {
                    assert!(!more_probe);
                    assert_eq!(span.total_c, 0);
                }
            }
        }
        assert!(saw_voiced, "fixture must reach the voiced path");
        assert!(
            saw_advance_after_book,
            "no probed unit carried a tail span — book_c is not wired to an exit"
        );
        // The structural identity: exit-closed advances partition the stream.
        // Every sample the buffer ever held was advanced by exactly one unit,
        // so Σ pos_advance equals the final written position — the denominator
        // the CORE rates must use to be comparable with the window rates.
        assert_eq!(
            sum_advance as usize,
            out_q.position(),
            "Σ unit advances must equal total written output"
        );
    }

    #[test]
    fn test_reset() {
        let phonemes = vec![Phoneme {
            index: 5,
            length: 10,
            stress: 0,
        }];

        let prepared = prepare_frames(&phonemes, 100, 127, 127, false);
        let mut renderer = IncrementalSamRenderer::new(prepared, 64);

        // Render a few frames
        let mut output = OutputBuffer::new(1024);
        for _ in 0..5 {
            if !renderer.render_next(&mut output) {
                break;
            }
        }

        // Reset and verify state is cleared
        renderer.reset(80);
        assert_eq!(renderer.pos, 0);
        assert_eq!(renderer.speed_counter, 80);
        assert!(!renderer.is_finished());
    }
}
