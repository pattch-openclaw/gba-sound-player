//! SAM-specific incremental renderer.
//!
//! This module provides an `IncrementalRenderer` implementation for the SAM TTS engine,
//! enabling concurrent synthesis and playback through the generic backend wrapper.

extern crate alloc;

use alloc::vec::Vec;

use crate::incremental::IncrementalRenderer;
use crate::probe::TtsError;
use sam_lite::renderer::{IncrementalSamRenderer, OutputBuffer, prepare_frames};

/// Incremental renderer for SAM TTS engine.
///
/// This wraps sam-lite's rendering pipeline to support frame-by-frame output,
/// allowing samples to be produced on-demand rather than all at once.
pub struct SamIncrementalRenderer {
    /// The underlying incremental renderer from sam-lite
    renderer: IncrementalSamRenderer,
    /// Output buffer for collecting rendered samples
    output_buffer: OutputBuffer,
    /// Voice parameters
    pitch: u8,
    mouth: u8,
    throat: u8,
    speed: u8,
    /// F0 leg 1 (TTS_PLAN.md): per-instance render-path counters, flushed to
    /// the `synth_probe` globals on drop. Plain fields — no MMIO, no atomics
    /// per call, so the probe never measures inside the thing it measures.
    #[cfg(feature = "synth-probe")]
    stats: crate::synth_probe::RendererStats,
}

impl SamIncrementalRenderer {
    /// Create a new SAM incremental renderer from text and voice parameters.
    ///
    /// # Arguments
    ///
    /// * `text` - Text to synthesize
    /// * `pitch` - Pitch parameter (0-255)
    /// * `mouth` - Mouth parameter (0-255)
    /// * `throat` - Throat parameter (0-255)
    /// * `speed` - Speed parameter (0-255)
    pub fn new(text: &str, pitch: u8, mouth: u8, throat: u8, speed: u8) -> Result<Self, TtsError> {
        // F0 leg 1: the front end is three separate spans because the walk's
        // `synth` phase (a whole `pull_frame`) otherwise hides them — the
        // GenericTtsBackend defers renderer construction into the first pull,
        // so reciter + parse + prepare all land inside one synthesis window
        // unless the construction site splits them. Per-text spans: three
        // counter reads each, at zero per-sample cost (rule 8).
        #[cfg(feature = "synth-probe")]
        let fe0 = crate::synth_probe::now();

        // Convert text to phonemes
        let phoneme_str = sam_lite::reciter::text_to_phonemes(text)
            .map_err(|_| TtsError::EngineError("Failed to convert text to phonemes"))?;

        #[cfg(feature = "synth-probe")]
        let fe1 = crate::synth_probe::now();

        let phonemes = sam_lite::parser::parse_phonemes(&phoneme_str)
            .map_err(|_| TtsError::EngineError("Failed to parse phonemes"))?;

        #[cfg(feature = "synth-probe")]
        let fe2 = crate::synth_probe::now();

        // Prepare frames for rendering
        let prepared_frames = prepare_frames(&phonemes, pitch, mouth, throat, false);

        #[cfg(feature = "synth-probe")]
        {
            let fe3 = crate::synth_probe::now();
            crate::synth_probe::note_front_end(
                crate::synth_probe::delta(fe0, fe1),
                crate::synth_probe::delta(fe1, fe2),
                crate::synth_probe::delta(fe2, fe3),
            );
        }

        // Create incremental renderer
        let renderer = IncrementalSamRenderer::new(prepared_frames, speed);

        // Create output buffer (large enough for most chunks)
        // F0 leg 4 PR B: the prefill sub-window — agb-allocator call plus
        // the `vec![128; 16384 + SLACK]` fill. One clock pair per build
        // (rule 8: nothing here is per call or per sample).
        #[cfg(feature = "synth-probe")]
        let ba = crate::synth_probe::now();
        let output_buffer = OutputBuffer::new(16384);
        #[cfg(feature = "synth-probe")]
        {
            let bb = crate::synth_probe::now();
            // The total covers the whole factory call from `fe0`: front end
            // + renderer assembly + prefill. Printed by named subtraction.
            crate::synth_probe::note_build_c(
                crate::synth_probe::delta(fe0, bb),
                crate::synth_probe::delta(ba, bb),
            );
        }

        Ok(Self {
            renderer,
            output_buffer,
            pitch,
            mouth,
            throat,
            speed,
            #[cfg(feature = "synth-probe")]
            stats: crate::synth_probe::RendererStats::new(),
        })
    }

    /// Render at most one sam-lite unit into the shared output buffer.
    ///
    /// `synth-probe` routes through sam-lite's probed variant — the
    /// **same body** (`render_next_impl`), unit-boundary clock reads only, and
    /// the probe can therefore never measure a machine the product does not
    /// run (the parity leg lives in sam-lite:
    /// `probed_render_matches_production_bytes_and_reports_spans`).
    fn fill_output_buffer(&mut self) -> bool {
        #[cfg(feature = "synth-probe")]
        {
            let a = crate::synth_probe::now();
            let (more, span) = self
                .renderer
                .render_next_probed(&mut self.output_buffer, crate::synth_probe::now);
            self.stats
                .note_fill_c(crate::synth_probe::delta(a, crate::synth_probe::now()));
            self.stats.note_unit(span);
            more
        }
        #[cfg(not(feature = "synth-probe"))]
        self.renderer.render_next(&mut self.output_buffer)
    }

    /// Drain the ready buffer into `out`, mapping each native u8 sample
    /// through `f` (FIFO byte, or the legacy i16 widening), and shift the
    /// residue forward. Returns (handed over, shifted).
    ///
    /// **Drain before finish** (F0 leg 5 defect fix): the historical method
    /// checked `is_finished()` at the top and returned 0, so a residue the
    /// final unit left in the shared buffer — a closing consonant sample can
    /// leave up to ~200 samples — was **dropped at every chunk end**. The
    /// buffer's content is stream bytes whether or not the renderer has
    /// finished, so this offers it first and only renders when it is empty.
    fn drain_ready<T>(&mut self, out: &mut [T], mut f: impl FnMut(u8) -> T) -> (usize, usize) {
        if self.output_buffer.sample_count() == 0 && !self.renderer.is_finished() {
            self.fill_output_buffer();
        }
        let available = self.output_buffer.sample_count();
        let to_copy = out.len().min(available);
        for (o, &b) in out
            .iter_mut()
            .zip(self.output_buffer.buffer[..to_copy].iter())
        {
            *o = f(b);
        }
        if to_copy < available {
            self.output_buffer.buffer.copy_within(to_copy..available, 0);
        }
        // Whole-sample truncation of the write head. F0 leg 3: through the
        // sync'd setter — the carried (samples, rem) is what `sample_count`
        // now returns, and a raw `position` write would desync it.
        self.output_buffer.set_written_samples(available - to_copy);
        (to_copy, available - to_copy)
    }
}

impl IncrementalRenderer for SamIncrementalRenderer {
    fn render_next(&mut self, out: &mut [i16]) -> Result<usize, TtsError> {
        // Legacy sample-value shape ((x − 128) · 256), kept for the host
        // contract legs and anything that speaks i16; the streaming ROM path
        // uses `render_next_bytes` and pays no conversion at all.
        let (n, shifted) =
            self.drain_ready(out, |b| ((b as i16).wrapping_sub(128)).wrapping_mul(256));
        #[cfg(feature = "synth-probe")]
        self.stats.note_call(n, shifted);
        Ok(n)
    }

    /// F0 leg 5: the FIFO byte is `x ^ 0x80` for the native u8 sample `x` —
    /// exact against the legacy composite (`fifo_byte` of the widened value)
    /// for all 256 inputs, pinned by `fifo_byte_composite_is_xor_80` below.
    /// No widen loop, no `fifo_byte` loop, no i16 staging: the renderer's
    /// bytes travel to the sound FIFO unchanged.
    fn render_next_bytes(&mut self, out: &mut [u8]) -> Result<usize, TtsError> {
        #[cfg(feature = "synth-probe")]
        let a = crate::synth_probe::now();
        let (n, shifted) = self.drain_ready(out, |b| b ^ 0x80);
        #[cfg(feature = "synth-probe")]
        {
            self.stats.note_bytes(n, shifted);
            // Entry→exit window over the whole wrapper (its own two clock
            // reads included): compared against the unit spans by the probe's
            // CORE identity line, this splits an attribution gap into
            // inside-call (wrapper/drain) vs between-call (pull loop, ring).
            let c = crate::synth_probe::delta(a, crate::synth_probe::now());
            self.stats.note_call_c(c);
            // The wrapper span of this call (`c − fill`), extreme-tracked:
            // uniform vs heavy-tail decides what the wrapper number means.
            self.stats.note_wrap_c(c);
        }
        Ok(n)
    }

    fn is_finished(&self) -> bool {
        self.renderer.is_finished()
    }

    fn reset(&mut self) {
        self.renderer.reset(self.speed);
        self.output_buffer.set_written_samples(0);
    }
}

/// F0 leg 1: flush the per-instance counters once, when the chunk's renderer
/// is dropped — zero counter traffic on the per-call path.
#[cfg(feature = "synth-probe")]
impl Drop for SamIncrementalRenderer {
    fn drop(&mut self) {
        self.stats.flush();
    }
}

/// Factory function for creating SAM renderers.
///
/// This is used by `GenericTtsBackend` to create renderer instances from text.
pub fn sam_renderer_factory(
    text: &str,
    pitch: u8,
    mouth: u8,
    throat: u8,
    speed: u8,
) -> Result<SamIncrementalRenderer, TtsError> {
    SamIncrementalRenderer::new(text, pitch, mouth, throat, speed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sam_renderer_creation() {
        let renderer = SamIncrementalRenderer::new("test", 100, 127, 127, 64);
        assert!(renderer.is_ok());
    }

    #[test]
    fn test_sam_renderer_initial_state() {
        let mut renderer = SamIncrementalRenderer::new("hello", 100, 127, 127, 64).unwrap();

        // Initially should not be finished
        assert!(!renderer.is_finished());

        let mut buffer = [0i16; 64];
        let n = renderer.render_next(&mut buffer).unwrap();

        // Should produce some samples (or at least not crash)
        // Note: exact count depends on phoneme structure
        assert!(n > 0);
    }

    /// The leg-5 equivalence, exhaustively: the FIFO byte produced natively
    /// (`x ^ 0x80`) must equal the legacy chain's composite — widen then the
    /// pinned `fifo_byte` — for **every** u8 input. "Provably equal" is a
    //  claim; all 256 legs are the evidence (R0's lesson: a wrong byte here
    //  is silent audio with every log saying PASS).
    #[test]
    fn fifo_byte_composite_is_xor_80() {
        for x in 0u8..=255 {
            let native = x ^ 0x80;
            let legacy = gba_playback::playback::fifo_byte(i32::from(((x as i16) - 128) * 256));
            assert_eq!(native, legacy, "byte mismatch for sample {x}");
        }
    }

    /// The two public shapes are the same stream, not two streams: the bytes
    /// of `render_next_bytes` must equal `fifo_byte` over the i16 values
    /// `render_next` reports — run against one shared renderer by driving
    /// identical calls on two instances (both deterministic).
    #[test]
    fn native_bytes_are_the_legacy_stream_fifo_encoded() {
        let mut legacy =
            SamIncrementalRenderer::new("Call me Ishmael.", 100, 127, 127, 64).unwrap();
        let mut native =
            SamIncrementalRenderer::new("Call me Ishmael.", 100, 127, 127, 64).unwrap();
        let mut total = 0usize;
        loop {
            let mut a = [0i16; 97]; // odd size: exercises the residue path
            let mut b = [0u8; 97];
            let na = legacy.render_next(&mut a).unwrap();
            let nb = native.render_next_bytes(&mut b).unwrap();
            assert_eq!(na, nb, "stream lengths diverged at sample {total}");
            for i in 0..na {
                assert_eq!(
                    b[i],
                    gba_playback::playback::fifo_byte(i32::from(a[i])),
                    "stream bytes diverged at sample {total}+{i}"
                );
            }
            total += na;
            if na == 0 {
                break;
            }
        }
        // Drain-before-finish, pinned structurally: at stream end the shared
        // buffer must be **empty**. The historical method returned 0 while a
        // residue was still live in it — that is the chunk-end drop, and it
        // would leave exactly this reading non-zero. (23,272 samples for
        // this fixture at speed 64; the length floor is just sanity.)
        assert!(total > 10_000, "stream unexpectedly short ({total})");
        assert_eq!(
            native.output_buffer.sample_count(),
            0,
            "stream ended with a live residue — the chunk-end drop is back"
        );
    }
}
