/*

PLANNED SONGS

Singer::plan works a whole song out ahead as a Plan: the phones to load, the
melody, the pitch it is rapped at and restart points. a Player then sings it
a sample at a time, from any place in it. the player never allocates, so it
can run in an audio callback while the plan is made on another thread.

a restart point is a copy of the player itself, taken every POINT_EVERY_MS
and at every phone. a seek takes the one before it and runs on from there.
they are always sung, with the first voice, so a seek lands the same way
whatever voice and style the player has.

a long rest is sung as its start and its end, with silence between them, so a
note far along costs nothing to reach.

*/
use crate::_f0::{Contour, REF_HZ};
use crate::_phone::{PAU, SIL};
use crate::_sing::{
    Load, Melody, Note, Passage, Singer, Stream, Style, arrange, rap_contour, rap_utterance,
    singing_engine,
};
use crate::_synth;
use crate::_vtm::{Outside, Voice, m_sr};
use alloc::{vec, vec::Vec};

const POINT_EVERY_MS: i32 = 100;
const LONG_REST_MS: i32 = 1000; // a rest over this is sung as its start and its end ...
const REST_HEAD_MS: i32 = 400; // ... this much, enough for the voice to have died away ...
const REST_TAIL_MS: i32 = 200; // ... and this much, enough to move to the next phone

fn samples(ms: i32) -> usize {
    ms as usize * m_sr as usize / 1000
}

// a phone to load, and the silence left out of it if it is a long rest
struct Step {
    load: Load,
    gap: usize, // samples
}

impl Step {
    fn new(mut load: Load) -> Step {
        if load.phone != PAU || load.ms <= LONG_REST_MS {
            return Step { load, gap: 0 };
        }
        let whole = _synth::samples(load.ms as f32);
        load.ms = REST_HEAD_MS + REST_TAIL_MS;
        Step {
            gap: (whole - _synth::samples(load.ms as f32)) as usize,
            load,
        }
    }
}

/// A song worked out ahead by [`Singer::plan`], for a [`Player`] to sing from any place in it.
pub struct Plan {
    steps: Vec<Step>,
    melody: Melody,
    contour: Contour,    // the pitch when rapped
    points: Vec<Player>, // restart points, the first at sample 0
    len: usize,
}

impl Plan {
    /// The song's length in samples, with the voice dying away after its last note.
    pub fn len(&self) -> usize {
        self.len
    }
    /// Whether there is nothing to sing.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
    /// The pitch it sings.
    pub fn pitch(&self) -> Pitch {
        Pitch(self.melody.clone())
    }

    fn new(steps: Vec<Step>, melody: Melody, contour: Contour) -> Plan {
        let mut plan = Plan {
            steps,
            melody,
            contour,
            points: Vec::new(),
            len: 0,
        };
        let mut player = Player::new();
        let mut points = vec![player.clone()];
        let (mut last_at, mut last_step) = (0, 0);
        while !player.is_done(&plan) {
            player.next(&plan);
            // right after a gap too: it can be too long to run through
            let due = player.at - last_at >= samples(POINT_EVERY_MS) as i64
                || player.next_step != last_step;
            if due && player.gap == 0 {
                points.push(player.clone());
                (last_at, last_step) = (player.at, player.next_step);
            }
            player.skip_gap(i64::MAX);
        }
        (plan.len, plan.points) = (player.at as usize, points);
        plan
    }
}

impl core::fmt::Debug for Plan {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Plan")
            .field("len", &self.len)
            .finish_non_exhaustive()
    }
}

/// The pitch a [`Plan`] sings, to show it.
#[derive(Clone)]
pub struct Pitch(Melody);

impl Pitch {
    /// The pitch at this many ms into the song with this expression, as a MIDI key with a fraction. None where no
    /// note is sung and nothing is drawn.
    pub fn key_at(&self, ms: f64, expression: f32) -> Option<f32> {
        if let Some(key) = self.0.drawn_at(ms) {
            return Some(key);
        }
        if !self.0.is_sung_at(ms) {
            return None;
        }
        self.0.key_at(ms, expression)
    }
}

impl Singer {
    /// Work out a whole song ahead, its release after the last note included, with this singer's `humanize` and
    /// `seed`. The voice and the style are the [`Player`]'s. What this singer is singing itself is left alone.
    ///
    /// `drawn` are pitch lines drawn by hand: (ms into the song, MIDI key) points in time order, the lines by start
    /// and apart. Between a line's first and last point it is sung exactly as drawn. Rapping leaves them out.
    pub fn plan(&mut self, notes: &[Note<'_>], drawn: &[Vec<(f32, f32)>]) -> Plan {
        let mut stream = Stream::new();
        let (mut melody, spans) = arrange(
            notes,
            &mut self.reader,
            stream.clock,
            self.humanize,
            self.seed,
        );
        melody.drawn = drawn
            .iter()
            .filter(|line| !line.is_empty())
            .cloned()
            .collect();
        let mut contour = rap_contour();
        let (utt, segs) = rap_utterance(&spans, self.reader.language, 0);
        contour.add_utterance(&utt, &segs);
        // an engine that is only loaded, for what it leaves out of the phones' lengths
        let mut timer = singing_engine();
        let mut passage = Passage::new(spans);
        let mut steps = Vec::new();
        let mut add = |load: Load, timer: &mut _synth::engine| {
            load.start(timer);
            if load.ms > 0 {
                melody
                    .segs
                    .push((load.seg, load.start, load.ms as f32, load.phone));
            }
            steps.push(Step::new(load));
        };
        while let Some(load) = passage.next(&mut stream, &mut timer) {
            add(load, &mut timer);
        }
        let mut phone = PAU;
        while timer.is_not_last() {
            add(stream.flush(phone), &mut timer);
            phone = SIL;
        }
        Plan::new(steps, melody, contour)
    }
}

/// Sings a [`Plan`] one sample at a time, from any place in it, with a voice that can change as it goes. It never
/// allocates. Give it the same plan on every call, or [`seek`](Player::seek) when the plan changes.
#[derive(Clone)]
pub struct Player {
    synth: _synth::engine,
    f0: f32, // the pitch the synthesizer read at its last frame
    expression: f32,
    style: Style,
    speed: f32,
    steps_due: f32, // the part of a sample the song is ahead of at
    at: i64,        // the next sample's place in the song
    next_step: usize,
    loaded: usize,    // the step loaded last, which plays once the next one is loaded
    until_gap: usize, // samples of the playing rest before its gap, 0 if it has none
    gap_next: usize,  // that gap's length
    gap: usize,       // silence left to play
    fresh: bool,      // nothing played since the start or a seek
}

impl Default for Player {
    fn default() -> Player {
        Player::new()
    }
}

impl core::fmt::Debug for Player {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Player")
            .field("at", &self.at)
            .finish_non_exhaustive()
    }
}

impl Player {
    /// A player at the start of a song, singing, with the default voice and full expression.
    pub fn new() -> Player {
        Player {
            synth: singing_engine(),
            f0: REF_HZ,
            expression: 1.0,
            style: Style::Sing,
            speed: 1.0,
            steps_due: 0.0,
            at: 0,
            next_step: 0,
            loaded: 0,
            until_gap: 0,
            gap_next: 0,
            gap: 0,
            fresh: true,
        }
    }

    /// Sing with this voice from the next sample on. In the middle of a sound it glides there without a click, so
    /// it can be called over and over with a moving voice; once every 64 samples is often enough.
    pub fn set_voice(&mut self, v: Voice) {
        if self.fresh {
            self.synth.set_voice(v);
        } else {
            self.synth.glide_voice(v);
        }
    }

    /// How much the voice swells and shapes each note from the next sample on, as [`Singer::expression`]. It can
    /// move while a note sounds, like the voice.
    pub fn set_expression(&mut self, expression: f32) {
        self.expression = expression;
    }

    /// Sing or rap from the next sample on. It can change while a note sounds: the timing is the same.
    pub fn set_style(&mut self, style: Style) {
        self.style = style;
    }

    /// Go through the song this many times as fast from the next sample on, at the same pitch. It is for following a
    /// tempo while it moves, and can change while a note sounds.
    pub fn set_speed(&mut self, speed: f32) {
        self.speed = speed;
        self.synth.change_speed(speed);
    }

    /// Go to a sample of the song. Before its start and after its end there is silence.
    pub fn seek(&mut self, plan: &Plan, sample: i64) {
        let (voice, expression, style, speed) =
            (self.synth.voice(), self.expression, self.style, self.speed);
        let k = plan
            .points
            .partition_point(|p| p.at <= sample)
            .saturating_sub(1);
        *self = plan.points[k].clone();
        self.synth.set_voice(voice);
        (self.expression, self.style) = (expression, style);
        if sample < 0 {
            self.at = sample;
        }
        while self.at < sample && !self.is_done(plan) {
            self.next(plan);
            self.skip_gap(sample);
        }
        self.set_speed(speed);
        self.fresh = true;
    }

    /// The next sample, -1 to 1; 0 after the end.
    pub fn next(&mut self, plan: &Plan) -> f32 {
        self.next_fed(plan, Outside::default())
    }

    /// The next sample, sung with sound from outside in place of the voice's pulse or noise. The song still sets
    /// when the tract opens and its shape; an outside carrier sets the pitch.
    pub fn next_fed(&mut self, plan: &Plan, outside: Outside) -> f32 {
        self.fresh = false;
        if self.at < 0 {
            self.at += self.song_steps() as i64;
            return 0.0;
        }
        if self.gap > 0 {
            let steps = self.song_steps();
            self.gap = self.gap.saturating_sub(steps);
            self.at += steps as i64;
            return 0.0;
        }
        while !self.synth.is_running() {
            if !self.load_next(plan) {
                return 0.0;
            }
        }
        if self.synth.wants_frame() {
            let (seg, frac) = self.synth.position();
            let (f0, effort) = match self.style {
                Style::Sing => {
                    plan.melody
                        .sound_at(seg, frac, &self.synth.voice(), self.expression)
                }
                Style::Rap => (plan.contour.hz_at(seg, frac), 0.0),
            };
            self.f0 = f0;
            self.synth.set_effort(effort);
        }
        let steps = self.song_steps();
        self.at += steps as i64;
        if self.until_gap > 0 {
            self.until_gap = self.until_gap.saturating_sub(steps);
            if self.until_gap == 0 {
                self.gap = self.gap_next;
            }
        }
        self.synth.sample_fed(self.f0, outside)
    }

    // how many samples of the song the next one takes
    fn song_steps(&mut self) -> usize {
        self.steps_due += self.speed;
        let steps = self.steps_due as usize;
        self.steps_due -= steps as f32;
        steps
    }

    fn is_done(&self, plan: &Plan) -> bool {
        self.next_step >= plan.steps.len() && !self.synth.is_running() && self.gap == 0
    }

    fn load_next(&mut self, plan: &Plan) -> bool {
        let Some(step) = plan.steps.get(self.next_step) else {
            return false;
        };
        let playing = step.load.start(&mut self.synth);
        if step.load.ms > 0 {
            if playing {
                self.gap_next = plan.steps[self.loaded].gap;
                self.until_gap = if self.gap_next > 0 {
                    samples(REST_HEAD_MS)
                } else {
                    0
                };
            }
            self.loaded = self.next_step;
        }
        self.next_step += 1;
        true
    }

    // jump over silence, as far as a sample
    fn skip_gap(&mut self, to: i64) {
        let n = (self.gap as i64).min(to.saturating_sub(self.at)).max(0);
        self.gap -= n as usize;
        self.at += n;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Singer, SpeechSink, Style, VOICES, parse_score};
    use core::{
        convert::Infallible,
        future::Future,
        pin::pin,
        task::{Context, Poll, Waker},
    };

    const BIRTHDAY: &str =
        "r:300 67:300:happy 67:150:- 69:450:birthday 67:450:- 72:450:to 71:900:you r:300";

    struct Samples(Vec<f32>);
    impl SpeechSink for Samples {
        type Error = Infallible;
        async fn sample(&mut self, x: f32, _seg: usize) -> Result<(), Infallible> {
            self.0.push(x);
            Ok(())
        }
    }

    fn block_on<F: Future>(f: F) -> F::Output {
        let mut f = pin!(f);
        let mut cx = Context::from_waker(Waker::noop());
        loop {
            if let Poll::Ready(r) = f.as_mut().poll(&mut cx) {
                return r;
            }
        }
    }

    fn plan(score: &str) -> Plan {
        Singer::new().plan(&parse_score(score).unwrap(), &[])
    }

    // n samples from a place in the plan
    fn played(plan: &Plan, voice: usize, from: i64, n: usize) -> Vec<f32> {
        let mut player = Player::new();
        player.set_voice(VOICES[voice]);
        player.seek(plan, from);
        (0..n).map(|_| player.next(plan)).collect()
    }

    #[test]
    fn a_long_song_keeps_time() {
        let samples_over = |notes: usize| {
            let song = vec![
                Note {
                    key: 60,
                    ms: 250.0,
                    lyric: "la"
                };
                notes
            ];
            let mut singer = Singer::new();
            singer.humanize = 0.0;
            singer.plan(&song, &[]).len() as i64 - samples(250 * notes as i32) as i64
        };
        let drift = samples_over(1000) - samples_over(10);
        assert!(drift.abs() <= 2 * samples(1) as i64, "{} samples", drift);
    }

    fn rms_db(x: &[f32]) -> f32 {
        let e: f32 = x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32;
        10.0 * libm::log10f(e + 1e-12)
    }

    fn ms(n: usize) -> usize {
        n * m_sr as usize / 1000
    }

    #[test]
    fn a_plan_and_a_player_can_move_between_threads() {
        fn shared<T: Send + Sync>() {}
        shared::<Plan>();
        shared::<Player>();
    }

    #[test]
    fn a_plan_plays_what_the_singer_sings() {
        let notes = parse_score(BIRTHDAY).unwrap();
        let plan = plan(BIRTHDAY);
        for (voice, style) in [
            (0, Style::Sing),
            (2, Style::Sing),
            (0, Style::Rap),
            (2, Style::Rap),
        ] {
            let mut singer = Singer::new();
            singer.style = style;
            singer.set_voice(VOICES[voice]);
            let mut sung = Samples(Vec::new());
            let Ok(()) = block_on(singer.sing(&notes, &mut sung));
            let Ok(()) = block_on(singer.finish(&mut sung));
            assert_eq!(plan.len(), sung.0.len());
            let mut player = Player::new();
            player.set_voice(VOICES[voice]);
            player.set_style(style);
            let x: Vec<f32> = (0..plan.len()).map(|_| player.next(&plan)).collect();
            assert!(x == sung.0, "voice {} differs, {:?}", voice, style);
        }
    }

    #[test]
    fn a_seek_keeps_the_style() {
        let plan = plan(BIRTHDAY);
        let from = |style: Style| {
            let mut player = Player::new();
            player.set_style(style);
            player.seek(&plan, ms(2000) as i64);
            (0..ms(500))
                .map(|_| player.next(&plan))
                .collect::<Vec<f32>>()
        };
        assert!(from(Style::Sing) == played(&plan, 0, ms(2000) as i64, ms(500)));
        assert!(from(Style::Rap) != from(Style::Sing));
    }

    #[test]
    fn another_speed_keeps_the_pitch() {
        let plan = plan("r:200 60:1000:la r:3000 67:1000:la r:200");
        for speed in [0.5, 1.0, 1.7] {
            let mut player = Player::new();
            player.set_speed(speed);
            let x: Vec<f32> = (0..(plan.len() as f32 / speed) as usize)
                .map(|_| player.next(&plan))
                .collect();
            // in the middle of each note, where the song at its own speed has it, at the pitch of its key
            for (middle, key) in [(700, 60.0), (4700, 67.0)] {
                let at = (ms(middle) as f32 / speed) as usize;
                let hz = pitch(&x[at..at + ms(60)]);
                let cents = 1200.0 * libm::log2f(hz / crate::_sing::key_hz(key));
                assert!(
                    cents.abs() < 60.0,
                    "{} cents off key {} at {}x",
                    cents,
                    key,
                    speed
                );
            }
            // and silence in the long rest between them
            let rest = (ms(2500) as f32 / speed) as usize;
            assert!(rms_db(&x[rest..rest + ms(100)]) < -90.0);
        }
    }

    #[test]
    fn a_drawn_line_is_sung_as_drawn() {
        let notes = parse_score("r:200 60:1500:la r:300").unwrap();
        let plan = Singer::new().plan(&notes, &[vec![(500.0, 67.0), (1300.0, 67.0)]]);
        let x = played(&plan, 0, 0, plan.len());
        let cents_off = |at: usize, key: f32| {
            1200.0 * libm::log2f(pitch(&x[ms(at)..ms(at + 60)]) / crate::_sing::key_hz(key))
        };
        assert!(
            cents_off(800, 67.0).abs() < 30.0,
            "{} cents off the line",
            cents_off(800, 67.0)
        );
        assert!(
            cents_off(1500, 60.0).abs() < 60.0,
            "{} cents off the note after it",
            cents_off(1500, 60.0)
        );
        let shown = plan.pitch();
        assert_eq!(
            (shown.key_at(900.0, 1.0), shown.key_at(100.0, 1.0)),
            (Some(67.0), None)
        );
    }

    // the pitch of a steady vowel, from the lag it repeats best at
    fn pitch(x: &[f32]) -> f32 {
        let half = x.len() / 2;
        let like =
            |lag: usize| -> f32 { x[..half].iter().zip(&x[lag..]).map(|(a, b)| a * b).sum() };
        let lags = m_sr as usize / 600..m_sr as usize / 200;
        m_sr as f32 / lags.max_by(|&a, &b| like(a).total_cmp(&like(b))).unwrap() as f32
    }

    #[test]
    fn a_change_of_style_does_not_click() {
        // to speech and back, from a low note and a high one
        for key in [48, 60, 72] {
            let plan = plan(&format!("{key}:3000:la"));
            let sung = |style_at: &dyn Fn(usize) -> Style| {
                let mut player = Player::new();
                let x: Vec<f32> = (0..ms(2500))
                    .map(|i| {
                        player.set_style(style_at(i));
                        player.next(&plan)
                    })
                    .collect();
                // only around the changes: further on, a vibrato's peak can touch the clip in plain singing too
                loudest_top(&x[ms(990)..ms(1040)]).max(loudest_top(&x[ms(1290)..ms(1340)]))
            };
            let still = sung(&|_| Style::Sing).max(sung(&|_| Style::Rap));
            let moved = sung(&|i| {
                if (ms(1000)..ms(1300)).contains(&i) {
                    Style::Rap
                } else {
                    Style::Sing
                }
            });
            assert!(
                moved < still + 6.0,
                "key {}: {} dB for {}",
                key,
                moved,
                still
            );
        }
    }

    #[test]
    fn a_seek_lands_on_the_same_samples() {
        let plan = plan(&format!("{BIRTHDAY} r:3000 60:500:la"));
        let all = played(&plan, 0, 0, plan.len());
        for k in 0..40 {
            let at = k * (plan.len() - 2000) / 40;
            assert!(
                played(&plan, 0, at as i64, 2000) == all[at..at + 2000],
                "differs from {}",
                at
            );
        }
    }

    #[test]
    fn a_seek_in_another_voice_matches_in_level() {
        let plan = plan(BIRTHDAY);
        let all = played(&plan, 2, 0, plan.len());
        // into the long vowel of "you"
        let at = ms(300 + 1800 + 200);
        let x = played(&plan, 2, at as i64, ms(500));
        for w in (ms(200)..ms(480)).step_by(ms(20)) {
            let (a, b) = (
                rms_db(&x[w..w + ms(20)]),
                rms_db(&all[at + w..at + w + ms(20)]),
            );
            assert!((a - b).abs() < 1.0, "{} dB for {} at {}", a, b, w);
        }
    }

    #[test]
    fn expression_keeps_a_songs_loudness() {
        let plan = plan(
            "r:500 62:700:that 67:1400:saved 71:350:a 67:350:- 71:1400:wretch 69:700:like 74:2800:me r:400 \
			60:500:there 60:500:was 55:500:farmer 55:500:- 57:500:had 57:500:a 55:750:dog r:500",
        );
        for voice in [0, 2] {
            let level = |expression: f32| {
                let mut player = Player::new();
                player.set_voice(VOICES[voice]);
                player.set_expression(expression);
                let x: Vec<f32> = (0..plan.len()).map(|_| player.next(&plan)).collect();
                rms_db(&x)
            };
            let louder = level(1.0) - level(0.0);
            assert!(
                louder.abs() < 0.6,
                "voice {} is {} dB louder",
                voice,
                louder
            );
        }
    }

    #[test]
    fn a_seek_outside_the_song_is_silent() {
        let plan = plan(BIRTHDAY);
        let x = played(&plan, 0, -5000, 5000 + plan.len());
        assert!(x[..5000].iter().all(|&v| v == 0.0));
        assert!(x[5000..] == played(&plan, 0, 0, plan.len()));
        assert!(
            played(&plan, 0, plan.len() as i64 + 10, 1000)
                .iter()
                .all(|&v| v == 0.0)
        );
    }

    #[test]
    fn a_long_rest_keeps_few_restart_points() {
        let plan = plan("60:500:la r:6000000 60:500:la");
        assert!(plan.points.len() < 40, "{} points", plan.points.len());
        // the second note is sung in its place
        let at = ms(6_000_500);
        assert!(rms_db(&played(&plan, 0, at as i64 + ms(100) as i64, ms(200))) > -40.0);
        assert!(
            plan.len().abs_diff(ms(6_001_000)) < ms(150),
            "{} samples",
            plan.len()
        );
    }

    #[test]
    fn a_long_rest_is_silent_around_its_gap() {
        let plan = plan("60:500:mean r:3000 60:500:seen");
        let x = played(&plan, 2, 0, plan.len());
        let quiet = &x[ms(800)..ms(3100)];
        assert!(
            quiet.iter().all(|v| v.abs() < 1e-4),
            "peak {}",
            quiet.iter().fold(0.0f32, |m, v| m.max(v.abs()))
        );
    }

    // sing a long la, the voice at each frame given by its sample
    fn la_with(expression: f32, voice_at: impl Fn(usize) -> Voice) -> Vec<f32> {
        let plan = plan("60:3000:la");
        let mut player = Player::new();
        player.set_expression(expression);
        let mut x = Vec::new();
        for i in 0..ms(2500) {
            if i % 64 == 0 {
                player.set_voice(voice_at(i));
            }
            x.push(player.next(&plan));
        }
        x
    }

    // the loudest 5 ms above 8 kHz, in dB
    fn loudest_top(x: &[f32]) -> f32 {
        const HALF: i32 = 24;
        let cut = 8000.0 / m_sr as f32;
        let taps: Vec<f32> = (-HALF..=HALF)
            .map(|k| {
                let w =
                    0.5 + 0.5 * libm::cosf(core::f32::consts::PI * k as f32 / (HALF + 1) as f32);
                let t = 2.0 * core::f32::consts::PI * cut * k as f32;
                let low = if k == 0 {
                    2.0 * cut
                } else {
                    libm::sinf(t) / (core::f32::consts::PI * k as f32)
                };
                w * (if k == 0 { 1.0 } else { 0.0 } - low)
            })
            .collect();
        let top: Vec<f32> = x
            .windows(taps.len())
            .map(|w| w.iter().zip(&taps).map(|(a, b)| a * b).sum())
            .collect();
        top.chunks_exact(ms(5)).map(rms_db).fold(f32::MIN, f32::max)
    }

    #[test]
    fn a_gliding_voice_ends_up_as_set() {
        let moved = la_with(1.0, |i| if i < ms(1000) { VOICES[0] } else { VOICES[2] });
        let still = la_with(1.0, |_| VOICES[2]);
        for w in (ms(1300)..ms(2400)).step_by(ms(100)) {
            let (a, b) = (
                rms_db(&moved[w..w + ms(100)]),
                rms_db(&still[w..w + ms(100)]),
            );
            assert!((a - b).abs() < 1.0, "{} dB for {} at {}", a, b, w);
        }
    }

    #[test]
    fn moving_a_control_does_not_click() {
        type Field = (&'static str, fn(&mut Voice) -> &mut f32, f32, f32);
        let fields: [Field; 11] = [
            ("f1", |v| &mut v.f1, 60.0, 160.0),
            ("f2", |v| &mut v.f2, 60.0, 160.0),
            ("f3", |v| &mut v.f3, 60.0, 160.0),
            ("fhi", |v| &mut v.fhi, 60.0, 160.0),
            ("rd", |v| &mut v.rd, 50.0, 300.0),
            ("br", |v| &mut v.br, 0.0, 15.0),
            ("db", |v| &mut v.db, -6.0, 6.0),
            ("fl", |v| &mut v.fl, 0.0, 250.0),
            ("jit", |v| &mut v.jit, 0.0, 2.0),
            ("shim", |v| &mut v.shim, 0.0, 1.5),
            ("lax", |v| &mut v.lax, 0.0, 100.0),
        ];
        let (from, to) = (ms(1000), ms(1050));
        for (name, field, lo, hi) in fields {
            let at = |x: f32| {
                let mut v = VOICES[0];
                *field(&mut v) = lo + (hi - lo) * x;
                v
            };
            let cut = ms(900)..ms(1200);
            // the sweep passes through every setting, and one in the middle can be the brightest
            // no expression: it eases the louder settings off, and the sweep would be held against a quieter voice
            let still = (0..=8)
                .map(|k| loudest_top(&la_with(0.0, |_| at(k as f32 / 8.0))[cut.clone()]))
                .fold(f32::MIN, f32::max);
            let sweep = |i: usize| (i as f32 - from as f32) / (to - from) as f32;
            let up = loudest_top(&la_with(0.0, |i| at(sweep(i).clamp(0.0, 1.0)))[cut.clone()]);
            let down = loudest_top(&la_with(0.0, |i| at(1.0 - sweep(i).clamp(0.0, 1.0)))[cut]);
            // below -90 dB nothing is heard
            assert!(
                up.max(down) < still.max(-90.0) + 6.0,
                "{}: {} dB up, {} down, {} still",
                name,
                up,
                down,
                still
            );
        }
    }

    #[test]
    fn an_unchanged_voice_glides_to_nothing() {
        let plan = plan("60:3000:la");
        assert!(la_with(1.0, |_| VOICES[2]) == played(&plan, 2, 0, ms(2500)));
    }

    // how much of a core singing takes with every control moving: cargo test --release cost -- --ignored --nocapture
    #[test]
    #[ignore]
    fn cost_with_every_control_moving() {
        let plan = plan("60:30000:la");
        let mut player = Player::new();
        let t = std::time::Instant::now();
        for i in 0..plan.len() {
            if i % 64 == 0 {
                let k = 1.0 + 0.2 * libm::sinf(i as f32 * 1e-3);
                let mut v = VOICES[2];
                for f in [
                    &mut v.f1, &mut v.f2, &mut v.f3, &mut v.fhi, &mut v.rd, &mut v.br, &mut v.db,
                ] {
                    *f *= k;
                }
                player.set_voice(v);
            }
            player.next(&plan);
        }
        println!(
            "{:.2}% of real time",
            100.0 * t.elapsed().as_secs_f64() * m_sr as f64 / plan.len() as f64
        );
    }
}
