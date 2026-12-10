//! The feed: the album's baked timeline, read once a video frame into a [`Reading`] every
//! visualiser shares.
//!
//! This is the one place that turns *where the music is* into *what the visualisers see*, and the
//! only place two of the visualiser's rules live:
//!
//! - **Paused (or any state but playing) reads silence**: level 0 and no onset, so a meter falls and
//!   the pulse settles rather than freezing on the last beat.
//! - **A seek never fires a burst of stale beats**: [`onset_between`] scans only the ticks played
//!   since the last reading, and a jump back or far forward reads the landing tick alone.
//!
//! It knows no scene and no register. The timeline is a trait ([`Timeline`]) so the host legs can
//! drive it with a hand-made one; on the ROM it is `gba_viz::Alvz1`, monomorphised, so the trait costs
//! nothing at run time.
//!
//! The feed also carries the main loop's cost ledger for this work ([`Cost`]): the ROM brackets each
//! reading on the audio clock and hands the result in, and the `viz:` row prints it.

/// The baked timeline, as the feed reads it.
pub trait Timeline {
    /// The tick that album sample `album_sample` falls in.
    fn tick_at(&self, album_sample: u32) -> u32;
    /// `loud` at `tick`, 0..=15, or `None` if the stream is absent or the tick is out of range.
    fn loud(&self, tick: u32) -> Option<u8>;
    /// Whether an onset is marked at `tick`, or `None` if the stream is absent.
    fn beat(&self, tick: u32) -> Option<bool>;
}

impl Timeline for gba_viz::Alvz1<'_> {
    #[inline]
    fn tick_at(&self, album_sample: u32) -> u32 {
        gba_viz::Alvz1::tick_at(self, album_sample)
    }
    #[inline]
    fn loud(&self, tick: u32) -> Option<u8> {
        gba_viz::Alvz1::loud(self, tick)
    }
    #[inline]
    fn beat(&self, tick: u32) -> Option<bool> {
        gba_viz::Alvz1::beat(self, tick)
    }
}

/// One video frame's reading: what every visualiser scene and the pulse are given.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Reading {
    /// `loud` at the playing tick, 0..=15 (0 while not playing).
    pub level: u8,
    /// Whether an onset fell in the ticks played since the last reading.
    pub onset: bool,
    /// Whether the transport is playing. `level` alone cannot say so: a quiet passage reads 0 too,
    /// and a steady backdrop (`[viz] backdrop_motion = "steady"`) slows for a pause, not for quiet.
    pub playing: bool,
    /// Video frames since the last reading, ≥ 1. More than one when a pass held the loop (a FLAC
    /// decode frame spans up to five), so a scene can advance its animation by the time that passed.
    pub frames: u32,
}

/// A pass spans at most a few ticks; eight is a quarter second at 32 ticks a second.
pub const ONSET_SCAN_MAX: u32 = 8;

/// The onset test over the ticks played since the last reading: every tick in `(from, to]`, at most
/// [`ONSET_SCAN_MAX`] of them. A jump backwards (a rewind or a skip to an earlier track) or past the
/// scan bound (a skip forward) reads only `to` itself, so a seek never fires a burst of stale beats.
pub fn onset_between(beat: impl Fn(u32) -> bool, from: u32, to: u32) -> bool {
    if to <= from || to - from > ONSET_SCAN_MAX {
        return beat(to);
    }
    let mut t = from + 1;
    while t <= to {
        if beat(t) {
            return true;
        }
        t += 1;
    }
    false
}

/// The visualiser's per-frame main-loop cost, in CPU cycles: worst and sum over the readings no
/// interrupt landed in, and how many one did. A bracket the audio period IRQ or the vblank handler
/// landed in is wall-clock time that is not this work's, so it is counted and kept out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cost {
    pub worst: u32,
    pub sum: u32,
    pub clean: u32,
    pub preempted: u32,
}

impl Cost {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            worst: 0,
            sum: 0,
            clean: 0,
            preempted: 0,
        }
    }

    /// One reading's bracket: `Some(cycles)` if no interrupt landed in it, `None` if one did.
    pub fn note(&mut self, cycles: Option<u32>) {
        match cycles {
            Some(c) => {
                self.worst = self.worst.max(c);
                self.sum = self.sum.saturating_add(c);
                self.clean += 1;
            }
            None => self.preempted += 1,
        }
    }

    /// The mean over the uninterrupted readings.
    #[must_use]
    pub const fn mean(&self) -> u32 {
        if self.clean == 0 {
            0
        } else {
            self.sum / self.clean
        }
    }
}

/// The feed's state between readings, and the run's counts.
#[derive(Clone, Copy, Debug)]
pub struct Feed {
    /// The video frame of the last reading.
    latch: u32,
    /// The tick of the last reading, the start of the next onset scan.
    tick: u32,
    pub updates: u32,
    pub onsets: u32,
    pub max_level: u8,
    pub cost: Cost,
}

impl Feed {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            latch: 0,
            tick: 0,
            updates: 0,
            onsets: 0,
            max_level: 0,
            cost: Cost::new(),
        }
    }

    /// Start counting frames from `latch` (the run's first video frame).
    pub fn begin(&mut self, latch: u32) {
        self.latch = latch;
    }

    /// Whether a new video frame has begun since the last reading: the frames it spans, or `None`.
    /// Cheap on purpose — the main loop asks every pass, and reads only when this says so.
    pub fn due(&mut self, latch: u32) -> Option<u32> {
        if latch == self.latch {
            return None;
        }
        let frames = latch.wrapping_sub(self.latch);
        self.latch = latch;
        Some(frames)
    }

    /// One reading at `album_sample`, `frames` video frames after the last.
    pub fn read<T: Timeline>(
        &mut self,
        timeline: &T,
        frames: u32,
        playing: bool,
        album_sample: u32,
    ) -> Reading {
        let tick = timeline.tick_at(album_sample);
        let (level, onset) = if playing {
            (
                timeline.loud(tick).unwrap_or(0).min(15),
                onset_between(|t| timeline.beat(t) == Some(true), self.tick, tick),
            )
        } else {
            (0, false)
        };
        self.tick = tick;
        self.updates = self.updates.wrapping_add(1);
        if onset {
            self.onsets = self.onsets.wrapping_add(1);
        }
        self.max_level = self.max_level.max(level);
        Reading {
            level,
            onset,
            playing,
            frames: frames.max(1),
        }
    }
}

impl Default for Feed {
    fn default() -> Self {
        Self::new()
    }
}
