/*

TEXT-TO-SPEECH SYNTHESIZER

english or spanish text in, mono signed 16-bit samples out at SAMPLE_RATE.
no_std: needs only an allocator.

text -> normalizer -> dictionary, suffix matching or letter-to-sound
     -> utterance -> durations and pitch -> formant synthesizer -> samples

spanish has its own normalizer and letter-to-sound, and no dictionary.

inline commands in the text ([[rate 1.5]], see _markup.rs) change the
speech where they stand.

synthesize() speaks with the default voice. Speaker keeps the rate, trace
and voice (through its synth) across sentences. the samples go to a
WriteSample, or to a SpeechSink for the float samples and the trace.

*/
//! A `no_std` formant text-to-speech synthesizer for English and Spanish: text in, mono signed 16-bit samples out at
//! [`SAMPLE_RATE`]. It needs only an allocator.
//!
//! ```
//! use glottis::{WriteSample, synthesize};
//!
//! struct Samples(Vec<i16>);
//!
//! impl WriteSample for Samples {
//!     type Error = core::convert::Infallible;
//!     async fn write_sample(&mut self, s: i16) -> Result<(), Self::Error> {
//!         self.0.push(s);
//!         Ok(())
//!     }
//! }
//!
//! // run it on any executor; the samples arrive as they are made
//! async fn speak() -> Result<Vec<i16>, core::convert::Infallible> {
//!     let mut out = Samples(Vec::new());
//!     synthesize("Hello, world.", &mut out).await?;
//!     Ok(out.0)
//! }
//! ```
//!
//! The [README](https://github.com/rommix0/glottis-tts#readme) lists the features and has samples to listen to;
//! the [guide](https://github.com/rommix0/glottis-tts/blob/main/GUIDE.md) covers voices, rate, inline commands,
//! float samples and timing, phone input, singing, and running without `std`.
#![allow(non_snake_case, non_camel_case_types, non_upper_case_globals)]
#![cfg_attr(not(test), no_std)]

extern crate alloc;

#[cfg(feature = "dsp-counters")]
pub mod _counters;

mod _dict;
mod _dread;
mod _dur;
mod _f0;
mod _known;
mod _locus;
mod _lts;
mod _lts_es;
mod _lts_tree;
mod _markup;
mod _morph;
mod _phone;
mod _plan;
mod _sing;
mod _synth;
mod _text;
mod _text_es;
mod _text_rules;
mod _utils;
mod _utt;
mod _vtbl;
mod _vtm;

use _dread::{END_OF_PHONES, dictreader};
use _markup::Command;
use _phone::*;
pub use _phone::{TOKEN_BANG, TOKEN_COMMA, TOKEN_CW, TOKEN_FW, TOKEN_PERIOD, TOKEN_QMARK};
pub use _plan::{Pitch, Plan, Player};
pub use _sing::{Note, Singer, Style, parse_score};
use _utils::cbuf;
use _utt::{Boundary, Seg, Utterance};
pub use _vtm::{Outside, VOICES, Voice};
use alloc::{format, string::String, vec, vec::Vec};
use core::{fmt::Write, future::Future};
// the formant table's size, for the hidden table override our own tools use
#[doc(hidden)]
pub use _vtbl::TABLE_LEN;

/// Samples per second of the output: 22050, or 44100 with the `rate-44100` feature.
pub const SAMPLE_RATE: u32 = _vtm::m_sr;

/// Where [`synthesize`] sends the speech: mono, signed 16-bit samples at [`SAMPLE_RATE`], one at a time.
///
/// `write_sample` may wait, to keep pace with an audio device. An error from it stops the synthesis, and
/// `synthesize` returns it. `&mut W` is a writer too, so you can pass `&mut writer` and keep it afterwards.
pub trait WriteSample {
    type Error;
    fn write_sample(&mut self, sample: i16) -> impl Future<Output = Result<(), Self::Error>>;
}

// lets the app pass &mut writer and keep it afterwards
impl<W: WriteSample> WriteSample for &mut W {
    type Error = W::Error;
    fn write_sample(&mut self, sample: i16) -> impl Future<Output = Result<(), Self::Error>> {
        (**self).write_sample(sample)
    }
}

/// Speak `text` into `writer` with the default voice and rate, to the end.
///
/// [`Speaker::synthesize`] does the same with another voice or rate. Dropping the future stops the synthesis.
pub async fn synthesize<W: WriteSample>(text: &str, writer: W) -> Result<(), W::Error> {
    Speaker::new().synthesize(text, writer).await
}

/// Speech output with more than [`WriteSample`] gives, for [`Speaker::speak`], [`Speaker::sentence`] and
/// [`Singer`]: float samples, the segment each belongs to (for lip sync), and the trace.
pub trait SpeechSink {
    type Error;

    /// Take one sample (-1 to 1) and the segment playing. Segments are the phones and pauses, numbered from 0 in
    /// the order they play; the trace's `seg=` field uses the same numbers.
    fn sample(&mut self, x: f32, seg: usize) -> impl Future<Output = Result<(), Self::Error>>;
    /// Take one line of the trace, sent while `trace` is set on the [`Speaker`] or [`Singer`]. Ignored unless
    /// implemented.
    fn trace(&mut self, _line: &str) {}
    /// Take the number of a `[[mark 5]]` in the text and the segment it stands before. It comes ahead of that
    /// segment's first sample; after the last word it may name a segment that never plays. Ignored unless
    /// implemented.
    fn mark(&mut self, _mark: u32, _seg: usize) {}
}

/// Convert a float sample to signed 16-bit, clamped to -1..1 first.
pub fn to_i16(x: f32) -> i16 {
    libm::roundf(x.clamp(-1.0, 1.0) * 32767.0) as i16
}

// wraps a WriteSample as a SpeechSink
struct Pcm<W>(W);
impl<W: WriteSample> SpeechSink for Pcm<W> {
    type Error = W::Error;
    async fn sample(&mut self, x: f32, _seg: usize) -> Result<(), W::Error> {
        self.0.write_sample(to_i16(x)).await
    }
}

// play out what the synthesizer has loaded; sound_at gives the pitch and the effort at a (segment, fraction) position,
// read once a frame, when the synthesizer reads it
async fn run_synth<O: SpeechSink>(
    synth: &mut _synth::engine,
    out: &mut O,
    f0: &mut f32,
    mut sound_at: impl FnMut(usize, f32) -> (f32, f32),
    #[cfg(feature = "dsp-counters")] counters: &mut _counters::DspCounters,
) -> Result<(), O::Error> {
    // Ladder step 6: the two cost centres, counted separately.
    //
    // `synth.sample()` internally computes a `frame` bool and gates the float update on it, so the
    // split is available at exactly one place — but only from outside, by timing the call with and
    // without a frame boundary. This loop cannot see that bool, so it counts what it *can*: the
    // whole per-sample call, and the frame work this loop itself does (`sound_at`, which reads the
    // contour). The resonator path is whatever remains after subtracting both.
    //
    // **What this loop can and cannot attribute.** It counts samples and frames, but it does not
    // time `sound_at` or `synth.sample()` individually — doing that would need a cycle source this
    // crate has no access to (it is `no_std` and knows nothing about the GBA's timers). So the
    // split published below is *counts*, and the cycles come from outside: the caller brackets the
    // whole utterance with its own counter, and the counts here say how to divide it.
    //
    // Measurement-only: with `dsp-counters` off, none of this exists. With it on, the samples are
    // byte-identical — only counters move.
    while synth.is_running() {
        if synth.wants_frame() {
            let (s, f) = synth.position();
            let (hz, effort) = sound_at(s, f);
            *f0 = hz;
            synth.set_effort(effort);
            #[cfg(feature = "dsp-counters")]
            {
                counters.frames += 1;
            }
        }
        let seg = synth.segment();
        out.sample(synth.sample(*f0), seg).await?;
        #[cfg(feature = "dsp-counters")]
        {
            counters.samples += 1;
        }
    }

    Ok(())
}

// the token of a punctuation mark
fn mark_token(c: u8) -> Option<u8> {
    match c {
        b'!' => Some(TOKEN_BANG),
        b',' => Some(TOKEN_COMMA),
        b'.' => Some(TOKEN_PERIOD),
        b'?' => Some(TOKEN_QMARK),
        _ => None,
    }
}

// the phrase-end release after a phone: the voice dying away
fn release_phone(last_phone: u8) -> u8 {
    match last_phone {
        D | T | TT => IXP,
        _ => AXP,
    }
}

/// The token for one phone, for [`Speaker::sentence`]: `p` is a phone number, listed in the guide. A vowel gets
/// primary stress; [`stressed_token`] picks another. `None` for a phone with no token.
pub fn phone_token(p: u8) -> Option<u8> {
    if p == SIL {
        return None;
    }
    stressed_token(p, 1)
}

// a [[pause]]'s length before the clock's speed, or a comma's for a pause given none
fn given_pause(ms: Option<f32>, rate: f32) -> f32 {
    match ms {
        Some(ms) => ms * _dur::clock_speed(rate),
        None => _dur::pause_after(Boundary::Comma, rate),
    }
}

// a MIDI key as the contour's pitch input (semitones from REF_HZ), for the voice's pitch scaling to land on it
fn note_st(key: f32, v: &Voice) -> f32 {
    12.0 * libm::log2f(_sing::voice_input_hz(_sing::key_hz(key), v) / _f0::REF_HZ)
}

/// The token for one phone at a stress: 0 unstressed, 1 primary, 2 secondary. A vowel with no token at that
/// stress gets the nearest one (ax is always unstressed). `None` for a phone with no token.
pub fn stressed_token(p: u8, stress: u8) -> Option<u8> {
    (0..=255u8)
        .filter(|&t| matches!(_utils::PHNIDToPhoneme(t), (a, 0, _, _) if a == p))
        .min_by_key(|&t| _utils::PHNIDToPhoneme(t).2.abs_diff(stress))
}

// undo letters stretched for effect: 3+ of a vowel becomes 1 ("nooooo"), of a consonant becomes 2 ("shhhhh")
fn drawn_out(w: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(w.len());
    let mut i = 0;
    while i < w.len() {
        let c = w[i];
        let mut n = 1;
        while w.get(i + n) == Some(&c) {
            n += 1;
        }
        let keep = if n < 3 || !c.is_ascii_alphabetic() {
            n
        } else if b"aeiou".contains(&c.to_ascii_lowercase()) {
            1
        } else {
            2
        };
        out.extend(core::iter::repeat_n(c, keep));
        i += n;
    }
    out
}

// build a word the dictionary lacks from a known stem and suffixes (letters and apostrophes only)
fn morph_word(word: &str, dict_reader: &mut dictreader) -> Option<Vec<u8>> {
    if word.len() < 4 || !word.bytes().all(|b| b.is_ascii_alphabetic() || b == b'\'') {
        return None;
    }
    let mut lookup = |w: &str| dict_reader.lookup(w);
    _morph::compose(&word.to_ascii_lowercase(), &mut lookup, 2)
}

/// The text as the front end reads it: numbers, money, times and abbreviations spelled out as words, inline
/// commands kept in `[[ ]]`. The speaking calls do this themselves; this shows what they will say.
pub fn normalize(text: &str) -> String {
    let mut buf = cbuf::new();
    buf.write(0x20);
    buf.write_text(text);
    buf.write(0x20);
    buf.write(0x00);
    let mut eng = _text::engine::new();
    let mut out = Vec::new();
    while buf.is_not_empty() {
        let done = eng.lex(&mut buf);
        while eng.is_not_empty() {
            match eng.read() {
                _text::COMMAND_START => out.extend(b"[["),
                _text::COMMAND_END => out.extend(b"]]"),
                c => out.push(c),
            }
        }
        if done {
            break;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// [`normalize`] for text in the given language.
pub fn normalize_in(language: Language, text: &str) -> String {
    match language {
        Language::English => normalize(text),
        Language::Spanish => _text_es::normalize(text)
            .replace(_text::COMMAND_START as char, "[[")
            .replace(_text::COMMAND_END as char, "]]"),
    }
}

/// The language a [`Speaker`] reads text in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum Language {
    /// American English.
    #[default]
    English,
    /// Latin American Spanish.
    Spanish,
}

/// Speaks text with a chosen voice and rate, as 16-bit samples or through a [`SpeechSink`].
///
/// A `Speaker` can say several texts in a row. They run on as one stream: only the first starts with the short
/// lead-in silence, the segment numbers keep counting, and the voice carries on where it left off. Use a new
/// `Speaker` to start fresh.
pub struct Speaker {
    /// Speaking rate: 1 is normal, 2 twice as fast, 0.5 half as fast; outside 0.5 to 4 it is clamped. An inline
    /// `[[rate 1.5]]` changes it from its word on.
    pub rate: f32,
    /// Send each word's and segment's plan to [`SpeechSink::trace`].
    pub trace: bool,
    language: Language,
    synth: _synth::engine,
    /// Where the synthesis loop spent its cycles, split at the frame gate. Measurement-only: the
    /// field does not exist unless `dsp-counters` is on, so a shipped build carries nothing for it.
    #[cfg(feature = "dsp-counters")]
    pub counters: _counters::DspCounters,
    contour: _f0::Contour,
    next_seg: usize, // stream index for the next segment
    started: bool,
    last_phone: u8,
    f0: f32,                   // the pitch the synthesizer read at its last frame
    voice_next: Option<Voice>, // a voice for the segment loaded next ...
    voice_due: Option<Voice>,  // ... and for the one loaded last, once it starts playing
}

// a sentence as the front end gathers it
struct Draft {
    tokens: Vec<u8>,              // phone and boundary tokens
    texts: Vec<String>,           // the text of each word
    marks: Vec<(usize, Command)>, // inline commands, each with the number of words before it
}

impl Draft {
    fn new() -> Draft {
        Draft {
            tokens: Vec::new(),
            texts: Vec::new(),
            marks: Vec::new(),
        }
    }
    fn is_sentence(&self) -> bool {
        matches!(
            self.tokens.last(),
            Some(&(TOKEN_PERIOD | TOKEN_QMARK | TOKEN_BANG))
        )
    }
    fn clear(&mut self) {
        self.tokens.clear();
        self.texts.clear();
        self.marks.clear();
    }
}

// normalized text as it is taken in, a character at a time
struct Reading {
    draft: Draft, // the current sentence
    word: cbuf,
    command: Option<Vec<u8>>, // an inline command's text, while it comes in
    dict_reader: dictreader,
}

impl Reading {
    fn new() -> Reading {
        Reading {
            draft: Draft::new(),
            word: cbuf::new(),
            command: None,
            dict_reader: dictreader::new(),
        }
    }
}

impl Default for Speaker {
    fn default() -> Speaker {
        Speaker::new()
    }
}

impl core::fmt::Debug for Speaker {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Speaker")
            .field("rate", &self.rate)
            .field("trace", &self.trace)
            .finish_non_exhaustive()
    }
}

impl Speaker {
    /// A speaker with the default voice (`VOICES[0]`) at the normal rate.
    pub fn new() -> Speaker {
        Speaker {
            language: Language::English,
            synth: _synth::engine::new(),
            #[cfg(feature = "dsp-counters")]
            counters: _counters::DspCounters::default(),
            rate: 1.0,
            trace: false,
            contour: _f0::Contour::new(),
            next_seg: 0,
            started: false,
            last_phone: SIL,
            f0: _f0::REF_HZ,
            voice_next: None,
            voice_due: None,
        }
    }

    /// Speak with this voice: one of [`VOICES`], or a copy of one with its fields changed.
    pub fn set_voice(&mut self, v: Voice) {
        self.synth.set_voice(v);
    }

    /// Read text in this language, from the next [`speak`](Self::speak) or [`synthesize`](Self::synthesize) on.
    pub fn set_language(&mut self, language: Language) {
        self.language = language;
    }

    /// Whisper: breath takes the place of the voicing, with the same words, timing and vowels.
    pub fn set_whisper(&mut self, on: bool) {
        self.synth.whisper = on;
    }

    // a formant table in place of the built-in one, for the formant editor's preview; not part of the stable API
    #[doc(hidden)]
    pub fn set_table(&mut self, tbl: &'static [u16; TABLE_LEN]) {
        self.synth.tbl = tbl;
    }

    async fn play<O: SpeechSink>(
        &mut self,
        out: &mut O,
        phone: u8,
        dur_ms: f32,
        stressed: bool,
        seg: usize,
        word_start: bool,
    ) -> Result<(), O::Error> {
        // feed one phone into the synthesizer and send out what it plays
        self.last_phone = phone;
        // the synthesizer plays the phone before the one it loads: a voice change waits for its segment to start
        if let Some(v) = self.voice_due.take() {
            self.synth.set_voice(v);
        }
        self.voice_due = self.voice_next.take();
        if self.synth.load(
            phone,
            libm::roundf(dur_ms) as i32,
            stressed,
            seg,
            word_start,
        ) {
            run_synth(
                &mut self.synth,
                out,
                &mut self.f0,
                |s, f| (self.contour.hz_at(s, f), 0.0),
                #[cfg(feature = "dsp-counters")]
                &mut self.counters,
            )
            .await?;
        }
        Ok(())
    }

    /// Play out the end of the speech. [`speak`](Self::speak) and [`sentence`](Self::sentence) hold back their
    /// last sound to join it to what comes next: call `finish` after the last of them, or the end is cut off.
    /// [`synthesize`](Self::synthesize) calls it for you.
    pub async fn finish<O: SpeechSink>(&mut self, out: &mut O) -> Result<(), O::Error> {
        // every sentence ends with its release and pause: let the pause run out, then silence
        let mut first = true;
        while self.synth.is_not_last() {
            let seg = self.take_seg();
            self.play(out, if first { PAU } else { SIL }, 50.0, false, seg, true)
                .await?;
            first = false;
        }
        Ok(())
    }

    fn take_seg(&mut self) -> usize {
        let s = self.next_seg;
        self.next_seg += 1;
        s
    }

    /// Say one sentence of phone tokens, skipping the text front end. Each word is a boundary ([`TOKEN_CW`], or
    /// [`TOKEN_FW`] for a function word) and its phones' tokens ([`phone_token`]); [`TOKEN_COMMA`] breaks a phrase,
    /// and [`TOKEN_PERIOD`], [`TOKEN_QMARK`] or [`TOKEN_BANG`] ends the sentence. `texts` has each word's text, for
    /// the trace. Call [`finish`](Self::finish) after the last sentence.
    pub async fn sentence<O: SpeechSink>(
        &mut self,
        tokens: &[u8],
        texts: &[impl AsRef<str>],
        out: &mut O,
    ) -> Result<(), O::Error> {
        self.marked_sentence(tokens, texts, &[], out).await
    }

    // synthesize one sentence with its inline commands, each placed before the word it gives the number of
    async fn marked_sentence<O: SpeechSink>(
        &mut self,
        tokens: &[u8],
        texts: &[impl AsRef<str>],
        marks: &[(usize, Command)],
        out: &mut O,
    ) -> Result<(), O::Error> {
        let mut utt = Utterance::build_in(self.language, tokens, texts);
        self.apply_rates(&mut utt, marks);
        _dur::assign(&mut utt);
        self.give_phones(&mut utt, marks);
        utt.split_trills();

        if self.trace {
            Self::trace_words(&utt, out);
        }

        let first_rate = utt.words.first().map_or(self.rate, |w| w.rate);
        self.synth.set_speed(_dur::clock_speed(first_rate));
        if !self.started {
            self.started = true;
            let seg = self.take_seg();
            self.play(out, PAU, _dur::START_PAUSE_MS, false, seg, true)
                .await?;
        }
        for (_, c) in marks.iter().filter(|m| m.0 == 0) {
            if let Command::Pause(ms) = c {
                self.play_pause(*ms, first_rate, out).await?;
            }
        }

        let (stream, ends) = self.stream_indices(&utt);
        self.contour.add_utterance(&utt, &stream);
        Self::send_marks(&utt, marks, &stream, &ends, out);

        for (k, (ph, &(release, pause))) in utt.phrases.iter().zip(&ends).enumerate() {
            let segs = utt.words[ph.words.start].segs.start..utt.words[ph.words.end - 1].segs.end;
            for i in segs.clone() {
                let s = &utt.segs[i];
                let word_start = utt.words[s.word].segs.start == i;
                if word_start {
                    self.change_voice(s.word, marks);
                    self.synth
                        .set_speed(_dur::clock_speed(utt.words[s.word].rate));
                }
                if self.trace {
                    self.trace_seg(s, stream[i], out);
                }
                if i + 1 < segs.end {
                    self.synth.look_ahead(utt.segs[i + 1].phone);
                }
                self.play(out, s.phone, s.dur_ms, s.stress != 0, stream[i], word_start)
                    .await?;
            }
            // phrase-end release, then the pause
            let pause_ms = Self::phrase_pause(&utt, k, marks);
            self.play_phrase_end(
                utt.segs[segs.end - 1].phone,
                pause_ms,
                (release, pause),
                out,
            )
            .await?;
        }
        // a voice chosen after the last word takes over from the next segment on
        self.change_voice(utt.words.len(), marks);
        Ok(())
    }

    // tell the sink which segment each [[mark]] stands before; after the last word, that is the closing pause
    fn send_marks<O: SpeechSink>(
        utt: &Utterance,
        marks: &[(usize, Command)],
        stream: &[usize],
        ends: &[(usize, usize)],
        out: &mut O,
    ) {
        for (at, c) in marks {
            let Command::Mark(n) = c else { continue };
            let word_seg = utt
                .words
                .get(*at)
                .and_then(|w| stream.get(w.segs.start))
                .copied();
            let closing_pause = ends.last().map(|e| e.1);
            if let Some(seg) = word_seg.or(closing_pause) {
                out.mark(*n, seg);
            }
        }
    }

    // each word's rate: [[rate]] sets it from its word on, and for the sentences after
    fn apply_rates(&mut self, utt: &mut Utterance, marks: &[(usize, Command)]) {
        for w in &mut utt.words {
            w.rate = self.rate;
        }
        for (at, c) in marks {
            let Command::Rate(r) = c else { continue };
            for w in utt.words.iter_mut().skip(*at) {
                w.rate = *r;
            }
            self.rate = *r;
        }
    }

    // the lengths and notes [[ph]] gives its words, over what the duration rules gave
    fn give_phones(&self, utt: &mut Utterance, marks: &[(usize, Command)]) {
        // a note sounds as written in the voice it is sung in
        let mut voice = self.voice_ahead();
        for (at, c) in marks {
            match c {
                Command::Voice(n) => voice = VOICES[*n],
                Command::Word(phones) if *at < utt.words.len() => {
                    // the phones as given: not the w or y the front end puts between two vowels
                    let given: Vec<usize> = utt.words[*at]
                        .segs
                        .clone()
                        .filter(|&i| !utt.segs[i].glide)
                        .collect();
                    for (i, p) in given.into_iter().zip(phones) {
                        if let Some(ms) = p.ms {
                            utt.segs[i].dur_ms = ms * _dur::clock_speed(utt.words[*at].rate);
                            utt.segs[i].rules = vec!["given"];
                        }
                        utt.segs[i].note = p.key.map(|k| note_st(k, &voice));
                    }
                }
                _ => {}
            }
        }
    }

    // the voice the last command chose, whether it is playing yet or not
    fn voice_ahead(&self) -> Voice {
        self.voice_next
            .or(self.voice_due)
            .unwrap_or_else(|| self.synth.voice())
    }

    // a [[voice]] or [[f1]]-[[f4]] before word w: the voice for the segment loaded next
    fn change_voice(&mut self, w: usize, marks: &[(usize, Command)]) {
        for (_, c) in marks.iter().filter(|m| m.0 == w) {
            let mut v = self.voice_ahead();
            match *c {
                Command::Voice(n) => v = VOICES[n],
                Command::Formant(1, pct) => v.f1 = pct,
                Command::Formant(2, pct) => v.f2 = pct,
                Command::Formant(3, pct) => v.f3 = pct,
                Command::Formant(_, pct) => v.fhi = pct.max(_vtm::lowest_fhi(&v)),
                _ => continue,
            }
            self.voice_next = Some(v);
        }
    }

    // the pause after phrase k: a [[pause]] at its end, or the rules'
    fn phrase_pause(utt: &Utterance, k: usize, marks: &[(usize, Command)]) -> f32 {
        let ph = &utt.phrases[k];
        let rate = utt.words[ph.words.end - 1].rate;
        let given = marks.iter().rev().find_map(|(at, c)| match c {
            Command::Pause(ms) if *at == ph.words.end => Some(*ms),
            _ => None,
        });
        match given {
            Some(ms) => given_pause(ms, rate),
            None => _dur::pause_after(ph.end, rate),
        }
    }

    async fn play_pause<O: SpeechSink>(
        &mut self,
        ms: Option<f32>,
        rate: f32,
        out: &mut O,
    ) -> Result<(), O::Error> {
        let seg = self.take_seg();
        let ms = given_pause(ms, rate);
        self.synth.set_speed(_dur::clock_speed(rate));
        if self.trace {
            out.trace(&format!(
                "TRACE {} 0 seg={} dur={:.0} rules=pause",
                PAU,
                seg,
                self.synth.real_ms(ms)
            ));
        }
        self.play(out, PAU, ms, false, seg, true).await
    }

    fn trace_words<O: SpeechSink>(utt: &Utterance, out: &mut O) {
        for w in &utt.words {
            out.trace(&format!(
                "WORD {} fn={} phrase={} syls={}",
                w.text,
                w.function as u8,
                w.phrase,
                w.syls.len()
            ));
        }
    }

    // number the segments in play order: each phrase's segments, then its release and pause
    fn stream_indices(&mut self, utt: &Utterance) -> (Vec<usize>, Vec<(usize, usize)>) {
        let mut stream: Vec<usize> = vec![0; utt.segs.len()];
        let mut ends: Vec<(usize, usize)> = Vec::new(); // (release, pause) per phrase
        for ph in &utt.phrases {
            let segs = utt.words[ph.words.start].segs.start..utt.words[ph.words.end - 1].segs.end;
            for i in segs {
                stream[i] = self.take_seg();
            }
            let r = self.take_seg();
            let p = self.take_seg();
            ends.push((r, p));
        }
        (stream, ends)
    }

    // trace one segment's plan: phone, stress, duration, rules and pitch targets
    fn trace_seg<O: SpeechSink>(&self, s: &Seg, seg: usize, out: &mut O) {
        let mut line = format!(
            "TRACE {} {} seg={} dur={:.0} rules={}",
            s.phone,
            s.stress,
            seg,
            self.synth.real_ms(s.dur_ms),
            s.rules.join(",")
        );
        line.push_str(" targets=");
        for (k, t) in self.contour.targets_of(seg).enumerate() {
            let _ = write!(
                line,
                "{}{:?}@{:.2}:{:+.1}/{:+.1}",
                if k == 0 { "" } else { " " },
                t.kind,
                t.frac,
                t.st,
                t.base
            );
        }
        out.trace(&line);
    }

    async fn play_phrase_end<O: SpeechSink>(
        &mut self,
        last_phone: u8,
        pause: f32,
        (r, p): (usize, usize),
        out: &mut O,
    ) -> Result<(), O::Error> {
        let release = release_phone(last_phone);
        if self.trace {
            let (release_ms, pause_ms) = (
                self.synth.real_ms(_dur::RELEASE_MS),
                self.synth.real_ms(pause),
            );
            out.trace(&format!(
                "TRACE {} 0 seg={} dur={:.0} rules=release",
                release, r, release_ms
            ));
            out.trace(&format!(
                "TRACE {} 0 seg={} dur={:.0} rules=pause",
                PAU, p, pause_ms
            ));
        }
        self.play(out, release, _dur::RELEASE_MS, false, r, true)
            .await?;
        self.play(out, PAU, pause, false, p, true).await?;
        Ok(())
    }

    /// Say `text` into `out`, sentence by sentence. Inline commands such as `[[rate 1.5]]` or `[[voice 2]]` change
    /// the speech where they stand; the guide lists them. Call [`finish`](Self::finish) after the last text.
    pub async fn speak<O: SpeechSink>(&mut self, text: &str, out: &mut O) -> Result<(), O::Error> {
        let mut reading = Reading::new();
        match self.language {
            Language::English => self.read_english(text, &mut reading, out).await?,
            Language::Spanish => {
                for c in _text_es::normalize(text).bytes() {
                    self.read_in(c, &mut reading, out).await?;
                }
            }
        }

        // synthesize whatever is left at the end of input
        let draft = &reading.draft;
        if draft.tokens.is_empty() {
            self.loose_marks(&draft.marks, out).await
        } else {
            self.marked_sentence(&draft.tokens, &draft.texts, &draft.marks, out)
                .await
        }
    }

    async fn read_english<O: SpeechSink>(
        &mut self,
        text: &str,
        reading: &mut Reading,
        out: &mut O,
    ) -> Result<(), O::Error> {
        let mut buf = cbuf::new(); // text stream buffer
        buf.write(0x20);
        buf.write_text(text);
        buf.write(0x20);
        buf.write(0x00);

        let mut text_engine = _text::engine::new();
        while buf.is_not_empty() {
            if text_engine.lex(&mut buf) {
                break;
            }
            while text_engine.is_not_empty() {
                self.read_in(text_engine.read(), reading, out).await?;
            }
        }
        Ok(())
    }

    // take in a character of normalized text, and say the sentence once it is complete
    async fn read_in<O: SpeechSink>(
        &mut self,
        c: u8,
        reading: &mut Reading,
        out: &mut O,
    ) -> Result<(), O::Error> {
        if c == _text::COMMAND_START {
            reading.command = Some(Vec::new());
        } else if c == _text::COMMAND_END {
            if let Some(text) = reading.command.take() {
                self.place_command(&text, &mut reading.draft, out);
            }
        } else if let Some(text) = reading.command.as_mut() {
            text.push(c);
        } else if reading.word.is_not_empty() && c == 0x20 {
            let draft = &mut reading.draft;
            match self.language {
                Language::English => {
                    Self::word_tokens(
                        &mut reading.word,
                        &mut reading.dict_reader,
                        &mut draft.tokens,
                        &mut draft.texts,
                    );
                }
                Language::Spanish => {
                    Self::spanish_word(&mut reading.word, &mut draft.tokens, &mut draft.texts)
                }
            }
            if draft.is_sentence() {
                self.marked_sentence(&draft.tokens, &draft.texts, &draft.marks, out)
                    .await?;
                draft.clear();
            }
        } else {
            reading.word.write(c);
        }
        Ok(())
    }

    // take the word or pause mark out of wbuf and add it to the sentence
    pub(crate) fn spanish_word(wbuf: &mut cbuf, tokens: &mut Vec<u8>, texts: &mut Vec<String>) {
        let mut word = Vec::new();
        while wbuf.is_not_empty() {
            word.push(wbuf.read());
            wbuf.advance();
        }
        let word = String::from_utf8_lossy(&word);
        if let Some(mark) = mark_token(word.as_bytes()[0]) {
            tokens.push(mark);
            return;
        }
        let phones = _lts_es::word(&word);
        if phones.is_empty() {
            return;
        }
        tokens.push(if _lts_es::is_function_word(&word) {
            TOKEN_FW
        } else {
            TOKEN_CW
        });
        tokens.extend(phones);
        texts.push(word.into_owned());
    }

    // read an inline command and place it in the sentence being gathered; a bad one is left out
    fn place_command<O: SpeechSink>(&self, text: &[u8], draft: &mut Draft, out: &mut O) {
        let text = String::from_utf8_lossy(text);
        let commands = match _markup::parse(&text) {
            Ok(commands) => commands,
            Err(why) => {
                if self.trace {
                    out.trace(&format!("COMMAND ignored [[{}]]: {}", text, why));
                }
                return;
            }
        };
        for c in commands {
            let at = draft.texts.len();
            match &c {
                // a pause inside a sentence ends a phrase there
                Command::Pause(_) if at > 0 && draft.tokens.last() != Some(&TOKEN_COMMA) => {
                    draft.tokens.push(TOKEN_COMMA);
                }
                Command::Word(phones) => {
                    draft.tokens.push(TOKEN_CW);
                    draft.texts.push(String::new());
                    draft.tokens.extend(
                        phones
                            .iter()
                            .filter_map(|p| stressed_token(p.phone, p.stress)),
                    );
                }
                _ => {}
            }
            draft.marks.push((at, c));
        }
    }

    // commands after the last word of the text: a pause plays, the rest hold for what is said next
    async fn loose_marks<O: SpeechSink>(
        &mut self,
        marks: &[(usize, Command)],
        out: &mut O,
    ) -> Result<(), O::Error> {
        for (_, c) in marks {
            match c {
                Command::Pause(ms) => self.play_pause(*ms, self.rate, out).await?,
                Command::Rate(r) => self.rate = *r,
                Command::Mark(n) => out.mark(*n, self.next_seg),
                _ => {}
            }
        }
        self.change_voice(0, marks);
        Ok(())
    }

    // take the word out of wbuf and add its phone tokens and text to the sentence
    pub(crate) fn word_tokens(
        wbuf: &mut cbuf,
        dict_reader: &mut dictreader,
        tokens: &mut Vec<u8>,
        texts: &mut Vec<String>,
    ) {
        dict_reader.reset();
        let mut raw = Vec::new();
        while wbuf.is_not_empty() {
            let cin = wbuf.read(); // read in character for dictionary searcher
            wbuf.advance();
            if cin != 0x20 {
                raw.push(cin);
            }
        }
        let mut word_text = String::new();
        for c in drawn_out(&raw) {
            dict_reader.readIn(c);
            word_text.push(c as char);
        }

        if dict_reader.search() {
            // function or content word boundary
            tokens.push(if dict_reader.isFunctionWord() {
                TOKEN_FW
            } else {
                TOKEN_CW
            });
            texts.push(word_text);

            // the word's phones, up to the end mark
            loop {
                let pout = dict_reader.readOut(); // phoneme out
                if pout == END_OF_PHONES {
                    break;
                }
                tokens.push(pout);
            }
        } else if let Some(classes) = morph_word(&word_text, dict_reader) {
            // a known stem with suffixes
            tokens.push(TOKEN_CW);
            texts.push(word_text);
            tokens.extend(classes);
        } else {
            // not in the dictionary: letter to sound
            Self::lts_tokens(&word_text, tokens, texts);
        }
    }

    fn lts_tokens(word_text: &str, tokens: &mut Vec<u8>, texts: &mut Vec<String>) {
        let mut wb_written: bool = false;
        let mut run: Vec<u8> = Vec::new();
        for b in word_text.bytes().chain([0u8]) {
            let code = _lts::letter_code(b);
            if code != 0 {
                run.push(code);
                continue;
            }

            // a run of letters ends: say it, then the punctuation that ended it
            if !run.is_empty() {
                let classes = _lts::word(&run);
                if !classes.is_empty() && !wb_written {
                    // content word boundary once, before the word's first phoneme
                    tokens.push(TOKEN_CW);
                    texts.push(String::from(word_text));
                    wb_written = true;
                }
                tokens.extend(classes);
                run.clear();
            }
            tokens.extend(mark_token(b));
        }
    }

    /// Say `text` into `writer` as 16-bit samples, then [`finish`](Self::finish).
    pub async fn synthesize<W: WriteSample>(
        &mut self,
        text: &str,
        writer: W,
    ) -> Result<(), W::Error> {
        let mut out = Pcm(writer);
        self.speak(text, &mut out).await?;
        self.finish(&mut out).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::_vtm::m_sr;
    use core::{
        convert::Infallible,
        pin::{Pin, pin},
        task::{Context, Poll, Waker},
    };
    use std::string::ToString;

    // run a future to its end, polling again whenever it waits
    fn block_on<F: Future>(f: F) -> F::Output {
        let mut f = pin!(f);
        let mut cx = Context::from_waker(Waker::noop());
        loop {
            if let Poll::Ready(r) = f.as_mut().poll(&mut cx) {
                return r;
            }
        }
    }

    // collects the samples and the segment playing at each
    struct Collect {
        x: Vec<f32>,
        segs: Vec<usize>,
    }
    impl SpeechSink for Collect {
        type Error = Infallible;
        async fn sample(&mut self, x: f32, seg: usize) -> Result<(), Infallible> {
            self.x.push(x);
            self.segs.push(seg);
            Ok(())
        }
    }

    // render one sentence of tokens into samples
    fn render(tokens: &[u8], texts: &[&str]) -> Collect {
        let mut out = Collect {
            x: Vec::new(),
            segs: Vec::new(),
        };
        let mut sp = Speaker::new();
        block_on(async {
            sp.sentence(tokens, &texts, &mut out).await?;
            sp.finish(&mut out).await
        })
        .unwrap();
        out
    }

    // a writer that keeps the samples, like an app's would
    struct Ints(Vec<i16>);
    impl WriteSample for Ints {
        type Error = Infallible;
        async fn write_sample(&mut self, sample: i16) -> Result<(), Infallible> {
            self.0.push(sample);
            Ok(())
        }
    }

    // a writer that waits once before every sample, like one keeping pace with a device
    struct Slow(Vec<i16>);
    struct WaitOnce(bool);
    impl Future for WaitOnce {
        type Output = ();
        fn poll(mut self: Pin<&mut Self>, cx: &mut Context) -> Poll<()> {
            if self.0 {
                return Poll::Ready(());
            }
            self.0 = true;
            cx.waker().wake_by_ref();
            Poll::Pending
        }
    }
    impl WriteSample for Slow {
        type Error = Infallible;
        async fn write_sample(&mut self, sample: i16) -> Result<(), Infallible> {
            WaitOnce(false).await;
            self.0.push(sample);
            Ok(())
        }
    }

    // a writer that fails after taking so many samples
    #[derive(Debug)]
    struct Full;
    impl core::fmt::Display for Full {
        fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
            f.write_str("full")
        }
    }
    impl core::error::Error for Full {}
    struct Small(usize);
    impl WriteSample for Small {
        type Error = Full;
        async fn write_sample(&mut self, _sample: i16) -> Result<(), Full> {
            if self.0 == 0 {
                return Err(Full);
            }
            self.0 -= 1;
            Ok(())
        }
    }

    #[test]
    fn odd_input_neither_panics_nor_drops_text() {
        let say = |text: &str, rate: f32| {
            let mut out = Collect {
                x: Vec::new(),
                segs: Vec::new(),
            };
            let mut sp = Speaker::new();
            sp.rate = rate;
            block_on(async {
                sp.speak(text, &mut out).await?;
                sp.finish(&mut out).await
            })
            .unwrap();
            assert!(
                out.x.iter().all(|x| x.is_finite()),
                "{:?} at rate {}",
                text,
                rate
            );
            out.x.len()
        };
        // numbers past u64, and past the largest scale word
        say(
            "$99999999999999999999.99 and 1,000,000,000,000,000,000,000 km, 18446744073709551617th.",
            1.0,
        );
        let (huge, one) = (say("$1000000000000000000", 1.0), say("$1", 1.0));
        assert!(
            huge > one + m_sr as usize,
            "a huge amount is read, not just its currency"
        );
        // a rate out of range is held to 0.5..2
        assert_eq!(say("It is a test.", 0.0), say("It is a test.", 0.5));
        assert_eq!(say("It is a test.", -1.0), say("It is a test.", 0.5));
        // a NUL is a space, not the end of the text
        assert_eq!(
            say("Hello there.\0 Good bye.", 1.0),
            say("Hello there.  Good bye.", 1.0)
        );
    }

    #[test]
    fn synthesize_writes_the_float_output_rounded() {
        let text = "It is.";
        let mut floats = Collect {
            x: Vec::new(),
            segs: Vec::new(),
        };
        let mut sp = Speaker::new();
        block_on(async {
            sp.speak(text, &mut floats).await?;
            sp.finish(&mut floats).await
        })
        .unwrap();
        let mut ints = Ints(Vec::new());
        block_on(synthesize(text, &mut ints)).unwrap();
        assert!(ints.0.iter().any(|&x| x != 0), "16-bit output is silent");
        assert_eq!(
            ints.0,
            floats.x.iter().copied().map(to_i16).collect::<Vec<i16>>()
        );
    }

    #[test]
    fn synthesize_speaks_with_voice_0_in_full() {
        let text = "Hello there, all of you.";
        let mut plain = Ints(Vec::new());
        block_on(synthesize(text, &mut plain)).unwrap();
        let mut sp = Speaker::new();
        sp.synth.set_voice(_vtm::VOICES[0]);
        let mut voiced = Ints(Vec::new());
        block_on(sp.synthesize(text, &mut voiced)).unwrap();
        assert_eq!(plain.0, voiced.0);
    }

    #[test]
    fn a_writer_that_waits_gets_the_same_samples() {
        let (mut fast, mut slow) = (Ints(Vec::new()), Slow(Vec::new()));
        block_on(synthesize("It is.", &mut fast)).unwrap();
        block_on(synthesize("It is.", &mut slow)).unwrap();
        assert_eq!(fast.0, slow.0);
    }

    #[test]
    fn a_writer_error_stops_the_synthesis() {
        let mut w = Small(1000);
        assert!(block_on(synthesize("It is a long sentence.", &mut w)).is_err());
        assert_eq!(w.0, 0);
    }

    #[test]
    fn every_spoken_phone_has_a_token_of_its_own() {
        for p in (1..=47).chain(57..=65) {
            let (a, b, s, _) = _utils::PHNIDToPhoneme(phone_token(p).unwrap());
            assert_eq!((a, b), (p, 0));
            assert!(
                !_utt::is_vowel(p) || s == 1 || matches!(p, 6 | 7 | 20),
                "phone {} stress {}",
                p,
                s
            );
        }
        assert!(phone_token(0).is_none() && phone_token(48).is_none());
    }

    #[test]
    fn playback_follows_the_schedule() {
        // it is , cat .
        // each segment plays in turn, starting at the sum of the durations before it,
        // less the transition the phone before it carries in
        let (tokens, texts) = (
            [95, 53, 76, 95, 53, 87, 91, 90, 56, 16, 76, 92],
            ["it", "is", "cat"],
        );
        let segs: Vec<u32> = render(&tokens, &texts)
            .segs
            .iter()
            .map(|&s| s as u32)
            .collect();

        // the schedule the driver plays: the start pause, then each phrase's segments, release and pause
        let mut utt = Utterance::build(&tokens, &texts);
        _dur::assign(&mut utt);
        let mut durs = vec![(_dur::START_PAUSE_MS, true)]; // (ms, is a pause)
        for ph in &utt.phrases {
            let range = utt.words[ph.words.start].segs.start..utt.words[ph.words.end - 1].segs.end;
            durs.extend(range.map(|i| (utt.segs[i].dur_ms, false)));
            durs.extend([
                (_dur::RELEASE_MS, false),
                (_dur::pause_after(ph.end, 1.0), true),
            ]);
        }
        let samples = |ms: f32| (ms.round() * m_sr as f32 / 1000.0) as i64;
        let ms = |n: i64| n as f32 * 1000.0 / m_sr as f32;
        assert!(
            segs.windows(2).all(|w| w[0] <= w[1]),
            "segments play out of order"
        );
        let mut due = 0;
        for (k, &(d, _)) in durs.iter().enumerate() {
            let start =
                segs.iter()
                    .position(|&s| s == k as u32)
                    .unwrap_or_else(|| panic!("segment {} never plays", k)) as i64;
            let off = ms(start - due);
            if k > 0 {
                let (prev, after_pause) = durs[k - 1];
                // a pause carries nothing over, so the timeline is back on schedule after one
                if after_pause {
                    assert!(
                        off.abs() <= 1.0,
                        "segment {} after a pause starts {} ms off",
                        k,
                        off
                    );
                }
                assert!(
                    off <= 1.0 && off >= -prev,
                    "segment {} starts {} ms off (the phone before lasts {} ms)",
                    k,
                    off,
                    prev
                );
            }
            due += samples(d);
        }
    }

    #[test]
    fn nothing_sounds_after_the_final_pause() {
        // it is .
        let out = render(&[95, 53, 76, 95, 53, 87, 92], &["it", "is"]).x;
        // the final pause: the last run of silence longer than 300 ms
        let silent = |x: &f32| x.abs() < 1e-4;
        let mut run = 0;
        let mut pause_end = None;
        for (i, x) in out.iter().enumerate() {
            if silent(x) {
                run += 1;
            } else {
                if run > m_sr * 3 / 10 {
                    pause_end = Some(i);
                }
                run = 0;
            }
        }
        if let Some(i) = pause_end {
            let peak = out[i..].iter().fold(0.0f32, |m, x| m.max(x.abs()));
            panic!("sound after the final pause, peak {}", peak);
        }
    }

    // collects samples, segments and the trace
    struct Traced {
        x: Vec<f32>,
        segs: Vec<usize>,
        lines: Vec<String>,
    }
    impl SpeechSink for Traced {
        type Error = Infallible;
        async fn sample(&mut self, x: f32, seg: usize) -> Result<(), Infallible> {
            self.x.push(x);
            self.segs.push(seg);
            Ok(())
        }
        fn trace(&mut self, line: &str) {
            self.lines.push(line.to_string());
        }
    }

    // sing a passage on a voice to the end, with its trace
    fn sing(notes: &[Note], voice: usize) -> Traced {
        perform(notes, voice, Style::Sing)
    }

    #[test]
    fn high_notes_stay_out_of_the_soft_clip() {
        // a sung line up to G6 on the loudest voice keeps its peaks under the output's soft clip (0.85)
        for lyric in ["ah", "ee", "day"] {
            let notes: Vec<Note> = [72u8, 79, 84, 86, 88, 91]
                .iter()
                .map(|&k| Note {
                    key: k,
                    ms: 900.0,
                    lyric,
                })
                .collect();
            let peak = sing(&notes, 5)
                .x
                .iter()
                .fold(0.0f32, |m, &x| m.max(x.abs()));
            assert!(peak < 0.85, "{}: peak {}", lyric, peak);
        }
    }

    // sing or rap a passage exactly as written, on a voice to the end, with its trace
    fn perform(notes: &[Note], voice: usize, style: Style) -> Traced {
        perform_take(notes, voice, style, 0.0, 1)
    }

    // ... humanized this much, as the take seed gives
    fn perform_take(
        notes: &[Note],
        voice: usize,
        style: Style,
        humanize: f32,
        seed: u32,
    ) -> Traced {
        let mut out = Traced {
            x: Vec::new(),
            segs: Vec::new(),
            lines: Vec::new(),
        };
        let mut s = Singer::new();
        s.trace = true;
        s.style = style;
        s.humanize = humanize;
        s.seed = seed;
        s.set_voice(VOICES[voice]);
        block_on(async {
            s.sing(notes, &mut out).await?;
            s.finish(&mut out).await
        })
        .unwrap();
        out
    }

    // the strongest period of x[from..to] (ms) within 4 semitones of near_hz, in Hz
    fn pitch_hz(x: &[f32], from: f32, to: f32, near_hz: f32) -> f32 {
        let at = |ms: f32| (ms * m_sr as f32 / 1000.0) as usize;
        let w = &x[at(from)..at(to)];
        let span = libm::exp2f(4.0 / 12.0);
        let lags = (m_sr as f32 / (near_hz * span)) as usize
            ..(m_sr as f32 / (near_hz / span)) as usize + 1;
        let corr = |lag: usize| -> f32 {
            let n = w.len() - lag;
            w[..n]
                .iter()
                .zip(&w[lag..])
                .map(|(a, b)| a * b)
                .sum::<f32>()
                / n as f32
        };
        let best = lags.max_by(|&a, &b| corr(a).total_cmp(&corr(b))).unwrap();
        m_sr as f32 / best as f32
    }

    #[test]
    fn a_note_sings_at_its_key_on_every_voice() {
        let notes = [
            Note {
                key: 0,
                ms: 200.0,
                lyric: "",
            },
            Note {
                key: 57,
                ms: 1000.0,
                lyric: "la",
            },
        ];
        for voice in [0, 2, 3, 6] {
            // after the scoop, before the vibrato
            let hz = pitch_hz(&sing(&notes, voice).x, 330.0, 480.0, 220.0);
            let off = 12.0 * libm::log2f(hz / 220.0);
            assert!(off.abs() < 0.3, "voice {} sings {} Hz for 220", voice, hz);
        }
    }

    #[test]
    fn a_soprano_high_c_sings_at_its_key() {
        let notes = [
            Note {
                key: 0,
                ms: 200.0,
                lyric: "",
            },
            Note {
                key: 84,
                ms: 1000.0,
                lyric: "la",
            },
        ];
        let hz = pitch_hz(&sing(&notes, 2).x, 330.0, 480.0, 1046.5);
        let off = 12.0 * libm::log2f(hz / 1046.5);
        assert!(off.abs() < 0.3, "sings {} Hz for 1046.5", hz);
    }

    #[test]
    fn every_sung_vowel_is_stressed() {
        // the dictionary has "i" as the unstressed pronoun; sung, it carries a note like any vowel
        let notes = [
            Note {
                key: 0,
                ms: 200.0,
                lyric: "",
            },
            Note {
                key: 60,
                ms: 500.0,
                lyric: "i",
            },
        ];
        let out = sing(&notes, 0);
        let vowel = out
            .lines
            .iter()
            .find(|l| l.starts_with(&format!("TRACE {} ", AY)))
            .unwrap();
        assert!(vowel.starts_with(&format!("TRACE {} 1 ", AY)), "{}", vowel);
    }

    #[test]
    fn rap_keeps_the_singing_timing() {
        // every phone rapped plays as long, and as stressed, as when it is sung
        let notes = [
            Note {
                key: 0,
                ms: 300.0,
                lyric: "",
            },
            Note {
                key: 55,
                ms: 600.0,
                lyric: "farmer",
            },
            Note {
                key: 57,
                ms: 300.0,
                lyric: "-",
            },
            Note {
                key: 60,
                ms: 1000.0,
                lyric: "dog",
            },
            Note {
                key: 0,
                ms: 300.0,
                lyric: "",
            },
        ];
        assert_eq!(
            perform(&notes, 0, Style::Rap).lines,
            perform(&notes, 0, Style::Sing).lines
        );
    }

    #[test]
    fn a_humanized_take_repeats_with_its_seed_and_keeps_its_length() {
        let notes = [
            Note {
                key: 0,
                ms: 300.0,
                lyric: "",
            },
            Note {
                key: 55,
                ms: 600.0,
                lyric: "sat",
            },
            Note {
                key: 57,
                ms: 400.0,
                lyric: "on",
            },
            Note {
                key: 59,
                ms: 800.0,
                lyric: "mats",
            },
            Note {
                key: 0,
                ms: 300.0,
                lyric: "",
            },
        ];
        let take = |seed: u32| perform_take(&notes, 0, Style::Sing, 1.0, seed).x;
        let (one, again, other) = (take(1), take(1), take(2));
        assert_eq!(one, again, "the same seed sings another take");
        assert_ne!(one, other, "another seed sings the same take");
        assert_eq!(
            one.len(),
            perform(&notes, 0, Style::Sing).x.len(),
            "humanizing changed the passage's length"
        );
    }

    #[test]
    fn vowels_start_on_their_beat() {
        // rest, sat, on, mats, rest, eyes: the vowels are due at 300, 900, 1300 and 2400 ms
        let notes = [
            Note {
                key: 0,
                ms: 300.0,
                lyric: "",
            },
            Note {
                key: 55,
                ms: 600.0,
                lyric: "sat",
            },
            Note {
                key: 57,
                ms: 400.0,
                lyric: "on",
            },
            Note {
                key: 59,
                ms: 800.0,
                lyric: "mats",
            },
            Note {
                key: 0,
                ms: 300.0,
                lyric: "",
            },
            Note {
                key: 59,
                ms: 800.0,
                lyric: "eyes",
            },
        ];
        let out = sing(&notes, 0);
        let ms = |seg: usize| {
            out.segs.iter().position(|&s| s == seg).unwrap() as f32 * 1000.0 / m_sr as f32
        };
        let mut vowels = Vec::new();
        for line in &out.lines {
            let f: Vec<&str> = line.split_whitespace().collect();
            let phone: u8 = f[1].parse().unwrap();
            let seg: usize = f[3].trim_start_matches("seg=").parse().unwrap();
            if _utt::is_vowel(phone) && phone != AXP && phone != IXP {
                vowels.push(ms(seg));
            }
        }
        // a vowel's label leads its beat by the transition carried into it; a pause carries none
        for (got, due) in vowels.iter().zip([300.0, 900.0, 1300.0]) {
            assert!(
                got - due <= 1.0 && due - got <= 25.0,
                "vowel at {} ms, due at {}",
                got,
                due
            );
        }
        assert!(
            (vowels[3] - 2400.0).abs() <= 1.0,
            "the vowel after the rest is at {} ms",
            vowels[3]
        );
    }

    #[test]
    fn odd_scores_neither_panic_nor_go_wrong() {
        let n = |key: u8, ms: f32, lyric: &'static str| Note { key, ms, lyric };
        for notes in [
            vec![],
            vec![n(60, 300.0, "-")],
            vec![n(60, f32::NAN, "la"), n(60, -5.0, "la")],
            vec![n(0, 300.0, "la"), n(127, 300.0, "la"), n(60, 0.0, "la")],
            vec![n(60, 300.0, "!!!")],
            vec![n(60, 20.0, "strengths"), n(60, 1.0, "-"), n(60, 20.0, "")],
        ] {
            let out = sing(&notes, 0);
            assert!(out.x.iter().all(|x| x.is_finite()), "{} notes", notes.len());
        }
    }

    // normalize, then collapse the spaces
    fn says(t: &str) -> String {
        normalize(t)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    }

    // check each text's output contains its want
    fn says_all(cases: &[(&str, &str)]) {
        for &(t, want) in cases {
            assert!(says(t).contains(want), "{} -> {}", t, says(t));
        }
    }

    #[test]
    fn long_input_does_not_crash() {
        let long = "Dr. Smith paid $45.50 for 3 km of road. ".repeat(250);
        assert!(says(&long).matches("doctor smith").count() == 250);
        let digits = "7".repeat(3000);
        assert_eq!(says(&digits).matches("seven").count(), 3000);
    }

    #[test]
    fn units_follow_the_number() {
        says_all(&[
            ("It is 100 km away.", "one hundred kilometers"),
            ("It is 1 km away.", "one kilometer away"),
        ]);
        // a rule that starts with a space starts at a tab or newline too
        says_all(&[
            ("5\tbps now.", "five bits per second now"),
            ("5\nbps now.", "five bits per second now"),
        ]);
        // a spaced "in" means inches before punctuation or a size word, else it's the preposition
        says_all(&[
            ("12 ft, 6 in, 2 lb.", "six inches , two pounds"),
            ("It is 5 in. long.", "five inches long ."),
            ("At 6 in the morning.", "six in the morning"),
            ("1 in 10 people.", "one in ten people"),
        ]);
    }

    #[test]
    fn junior_and_senior_run_on_from_the_name() {
        says_all(&[
            ("Prof. Lee, Jr. at 5.", "professor lee junior at five"),
            ("John Smith, Sr. came.", "john smith senior came"),
        ]);
    }

    #[test]
    fn a_named_sign_is_said_once() {
        says_all(&[
            (
                "Negative -42 and positive +5.",
                "negative forty two and positive five",
            ),
            ("It was minus -3 today.", "minus three today"),
            ("It fell to -3 today.", "to negative three today"),
            // after a number, "minus" is the operator; a sign after a space or "+" doesn't make a range
            ("5 minus -3 is 8.", "five minus negative three is eight"),
            ("2 + -3 is 5.", "two plus negative three"),
            ("Between 5 -3 and 4.", "five negative three"),
            ("They tied 0-0 today.", "zero to zero"),
            ("A 0-5 run.", "zero through five"),
        ]);
    }

    #[test]
    fn long_numbers_keep_their_digits_and_signs() {
        says_all(&[
            (
                "-1,234,567,890,123,456,789,012 now",
                "negative one two three four five six seven eight nine oh one two three four five six seven eight nine \
				oh one two now",
            ),
            (
                "$12345678901234567890123.45 now",
                "one two three four five six seven eight nine oh one two three four five six seven eight nine oh one \
				two three dollars and forty five cents",
            ),
            (
                "1,234,567,890,123,456,789,012 now",
                "seven eight nine oh one two now",
            ),
        ]);
    }

    #[test]
    fn states_are_capitals_after_a_comma() {
        says_all(&[
            ("Austin, TX and Portland, OR.", "texas and portland oregon"),
            ("Thanks, al is here.", "thanks , al is here"),
            ("Well, pa said.", "well , pa said"),
        ]);
    }

    #[test]
    fn a_bracketed_decimal_is_a_decimal() {
        says_all(&[
            ("x (.5) y", "x , point five , y"),
            ("It is .75 now.", "it is point seven five now"),
        ]);
    }

    #[test]
    fn drawn_out_words_are_said_once() {
        for (w, said) in [
            ("shhhhh", "shh"),
            ("nooooo", "no"),
            ("whaaat", "what"),
            ("hmmm", "hmm"),
            ("book", "book"),
            ("aah", "aah"),
            ("www", "ww"),
        ] {
            assert_eq!(drawn_out(w.as_bytes()), said.as_bytes(), "{}", w);
        }
    }

    #[test]
    fn times_and_ranges() {
        says_all(&[
            ("10:30 am", "ten thirty A m"),
            ("at 3pm", "three p m"),
            ("at 5 a.m. today", "five A m today"),
            ("pages 3-5", "three through five"),
        ]);
    }

    #[test]
    fn years_and_decades() {
        says_all(&[
            ("In 1999 we", "nineteen ninety nine"),
            ("In 1905 we", "nineteen oh five"),
            ("In 1900 we", "nineteen hundred"),
            ("In 2026 we", "twenty twenty six"),
            ("In 2005 we", "two thousand five"),
            ("the 1990s", "nineteen nineties"),
            ("the '90s", "the nineties"),
            ("the 2000s", "two thousands"),
            ("the 1900s", "nineteen hundreds"),
            (
                "it cost $1999",
                "one thousand nine hundred ninety nine dollars",
            ),
            (
                "1,999 people",
                "one thousand nine hundred ninety nine people",
            ),
        ]);
    }

    #[test]
    fn dates_fractions_and_money() {
        says_all(&[
            ("on 10/23/2026.", "october twenty third , twenty twenty six"),
            ("on 1/5/99.", "january fifth , ninety nine"),
            ("add 1/2 cup", "one half cup"),
            ("add 3/4 cup", "three quarters cup"),
            ("a 5/8 inch", "five eighths inch"),
            ("add 1/3 cup", "one third cup"),
            ("It was $1.5 million.", "one point five million dollars"),
            ("and $20 billion.", "twenty billion dollars"),
            ("on Jan. 5 we", "january fifth we"),
            ("on March 3 we", "march third we"),
        ]);
    }

    #[test]
    fn abbreviations_keep_the_sentence_end() {
        says_all(&[
            ("He lives on Elm St.", "elm street ."),
            ("St. Louis is far.", "saint louis is far"),
            ("They met at the IEEE.", "i e e e ."),
            ("He got a Grade A.", "grade A ."),
            ("Visit www.example.com now.", "w w w dot example dot com"),
        ]);
    }

    #[test]
    fn capitals_numerals_and_quotes() {
        says_all(&[
            ("NASA and the", "nasa and the"),
            ("HELLO WORLD", "hello world"),
            ("a PAT. PEND. sign", "patent pending"),
            ("Chapter IV begins", "chapter four begins"),
            ("World War II ended", "world war two ended"),
            ("Henry VIII was", "henry the eighth was"),
            ("'Twas the night", "'twas the night"),
            ("'Hello,' she said", "hello , she said"),
            ("A cat sat.", "a cat sat"),
            ("She left. \"Bye,\" he said.", "she left . bye ,"),
            ("He said \"hi\" to me.", "he said hi"),
            ("A B C.", "A b c"),
            ("Hi :) there", "hi happy face there"),
        ]);
    }

    #[test]
    fn dr_is_a_doctor_or_a_drive() {
        says_all(&[
            ("dr. jones", "doctor jones"),
            ("saw DR. JONES", "saw doctor jones"),
            ("Dr Jones", "doctor jones"),
            ("the dr. is in", "the doctor is in"),
            ("(dr. smith)", "doctor smith"),
            ("Dr. and Mrs. Smith", "doctor and missus smith"),
            ("12 Oak Dr.", "twelve oak drive ."),
            ("Oak Dr. is closed", "oak drive is closed"),
            ("5 main dr", "five main drive"),
        ]);
    }

    #[test]
    fn a_house_number_makes_dr_a_drive() {
        says_all(&[
            ("12 Oak Dr. Then we left", "twelve oak drive . then we"),
            ("12 oak dr. then", "twelve oak drive then"),
            ("1200 North Oak Dr. Bring", "north oak drive . bring"),
            ("12 Oak Dr. Apt 4", "oak drive Apt four"),
            ("At 5 pm Dr. Smith", "p m doctor smith"),
            ("At 5 Dr. Smith", "five doctor smith"),
            ("5 patients saw Dr. Jones", "saw doctor jones"),
            ("the 5th Dr. Jones", "fifth doctor jones"),
            ("5 days dr. jones", "days doctor jones"),
            ("5 PATIENTS SAW DR. JONES", "saw doctor jones"),
        ]);
    }

    #[test]
    fn st_is_a_saint_or_a_street() {
        says_all(&[
            ("visit st. john", "visit saint john"),
            ("ST. LOUIS", "saint louis"),
            ("St Patrick's Day", "saint patrick's day"),
            ("St. Bede wrote", "saint bede wrote"),
            ("near st. johns", "near saint johns"),
            ("main st. bridge", "main street bridge"),
            ("Main St. and Elm", "main street and elm"),
            ("12 Elm St. Then we", "twelve elm street . then we"),
            ("12 Elm St. Apt 4", "elm street Apt four"),
            ("Route 66 East St. Louis", "east saint louis"),
            ("the 1st. John", "first"),
            ("oak st", "oak street"),
        ]);
    }

    #[test]
    fn titles_are_said_in_full_before_a_name() {
        says_all(&[
            ("Rev. King spoke", "reverend king spoke"),
            ("Sen. J. Smith", "senator j"),
            ("SEN. SMITH", "senator smith"),
            ("Capt Kirk", "captain kirk"),
            ("Capt.Kirk", "captain kirk"),
            ("lt. dan", "lieutenant dan"),
            ("ask the capt.", "the captain ."),
            ("Brig. Gen. Lee", "brigadier general lee"),
            ("Ofc Jones", "officer jones"),
            ("Fr. O'Brien", "father oh brien"),
            ("Sr. Maria came", "sister maria came"),
            ("Sr. Engineer", "senior engineer"),
            ("John Smith Sr. came", "smith senior came"),
            ("ft. worth", "fort worth"),
        ]);
    }

    #[test]
    fn words_like_titles_stay_words() {
        says_all(&[
            ("Sec. 5 applies", "sec . five"),
            ("Gen Z", "gen z"),
            ("3 sec. later", "three seconds later"),
            ("the SEC. Chairman", "chairman"),
            ("6 ft. tall", "six feet tall"),
            ("sen. lee", "sen . lee"),
            ("ofc it is", "of course it is"),
        ]);
    }

    #[test]
    fn md_is_a_degree_after_a_person() {
        says_all(&[
            ("Jane Doe, MD, said", "jane doe , m d , said"),
            ("Baltimore, MD", "baltimore maryland"),
            ("Silver Spring, MD", "silver spring maryland"),
            ("in Owings Creek, MD", "creek maryland"),
            ("Jane Doe, MD 21201", "doe maryland"),
        ]);
    }

    #[test]
    fn no_before_a_digit_is_number() {
        says_all(&[
            ("No. 5 seed", "number five seed"),
            ("track no.12", "track number twelve"),
            ("Nos. 5 and 6", "numbers five and six"),
            ("she said no. 5 people left", "said no . five"),
            ("Oh no. 5 left", "oh no . five left"),
            ("No. Five left", "no . five left"),
            ("a casino. 5 people", "casino . five"),
        ]);
    }

    #[test]
    fn lowercase_abbreviations_are_spelled() {
        says_all(&[
            ("glottis-tts speaks", "glottis t t s speaks"),
            ("Npm, sdk.", "n p m , s d k ."),
            ("the tts's voice", "the t t s's voice"),
            ("two gpus", "two g p u's"),
            ("an mp3 file", "an m p three file"),
            ("my pdfs", "my pdfs"),
        ]);
    }

    #[test]
    fn sounds_without_a_vowel_are_not_spelled() {
        says_all(&[
            ("hmmm", "hmmm"),
            ("brrr", "brrr"),
            ("psst, shh", "psst , shh"),
            ("they'll", "they'll"),
        ]);
    }

    #[test]
    fn a_unit_with_no_number_is_said_in_full() {
        says_all(&[
            ("weight in kg", "weight in kilogram"),
            ("the km marker", "the kilometer marker"),
            ("2.4 ghz wifi", "four gigahertz wifi"),
            ("in cm\u{b2}", "in squared centimeter"),
        ]);
    }

    #[test]
    fn a_stutter_is_not_an_abbreviation() {
        says_all(&[
            ("wh-what is it", "wh what is it"),
            ("ch-ch-changes", "ch ch changes"),
            ("st-stop it", "st stop it"),
            ("dr-drive on", "dr drive on"),
            ("tch, psh", "tch , psh"),
        ]);
    }

    #[test]
    fn st_and_dr_in_bare_capitals_are_spelled() {
        says_all(&[
            ("the Atari ST is", "Atari s t is"),
            ("DR Congo won", "d r congo won"),
            ("a (DR) plan", "d r , plan"),
            ("AWS DR plan", "d r plan"),
            ("123 MAIN ST", "main street"),
            ("12 OAK DR", "oak drive"),
            ("ASK DR SMITH", "ask doctor smith"),
            ("ST LOUIS", "saint louis"),
        ]);
    }

    #[test]
    fn a_title_joined_to_its_name_is_said_in_full() {
        says_all(&[
            ("said Dr.Smith", "said doctor smith"),
            ("in St.Louis now", "in saint louis now"),
            ("the Dr.'s orders", "the doctor 's orders"),
        ]);
    }

    #[test]
    fn a_letter_after_a_title_is_an_initial_only_before_a_name() {
        says_all(&[
            ("I'm Gen Z.", "gen z ."),
            ("Gen X's music", "gen x's music"),
            ("Rev. A. Smith", "reverend A . smith"),
            ("Sec. B. Then", "sec . b . then"),
        ]);
    }

    #[test]
    fn words_like_titles_need_a_period() {
        says_all(&[
            ("Rep Range", "rep range"),
            ("Gen Con", "gen con"),
            ("Rev Counter", "rev counter"),
            ("US Gov Shutdown", "gov shutdown"),
        ]);
    }

    #[test]
    fn what_is_added_to_something_is_a_thing() {
        says_all(&[
            ("add objects to the plan", "add OBJECTS to"),
            ("he sends objects to it", "sends OBJECTS to"),
            ("convert object to string", "convert OBJECT to"),
            ("objects to use are", "OBJECTS to USE"),
            ("nobody objects to it", "nobody objects to"),
            ("people object to it", "people object to"),
        ]);
    }

    #[test]
    fn times_web_addresses_and_versions() {
        says_all(&[
            ("at 10:05 today", "ten oh five today"),
            ("at 3:07 pm", "three oh seven p m"),
            ("Wow :0 there", "wow shocked face there"),
            (
                "Visit https://example.com/page now.",
                "visit h t t p s colon slash slash example dot com slash page now",
            ),
            (
                "See http://a.org.",
                "see h t t p colon slash slash a dot org .",
            ),
            ("on 2026-10-23.", "october twenty third , twenty twenty six"),
            (
                "Version 2.0.1 is out.",
                "version two point oh point one is out",
            ),
        ]);
    }

    #[test]
    fn units_stay_out_of_words() {
        for t in ["background", "bookmark", "acme", "a kgb agent", "kganakga"] {
            assert_eq!(says(t), t);
        }
        says_all(&[
            ("5 kg", "five kilograms"),
            ("5kg of rice", "five kilograms of rice"),
        ]);
    }

    #[test]
    fn units_after_numbers() {
        says_all(&[
            ("5ft tall", "five feet tall"),
            ("1 ft", "one foot"),
            ("6ft2in", "six feet two inches"),
            ("2hrs later", "two hours later"),
            ("30mins", "thirty minutes"),
            ("50mg dose", "fifty milligrams dose"),
            ("5kgs", "five kilograms"),
            ("2.5kg", "two point five kilograms"),
            ("12oz can", "twelve ounces can"),
            ("1 mph", "one mile per hour"),
            ("1,000 ft", "one thousand feet"),
            ("10ms delay", "ten milliseconds delay"),
            ("100km/h", "one hundred kilometers per hour"),
            ("1 km/h", "one kilometer per hour"),
            ("100 km/hr", "one hundred kilometers per hour"),
            ("6 in a row", "six in a row"),
            ("5 minutes", "five minutes"),
            ("3 secrets", "three secrets"),
        ]);
    }

    #[test]
    fn pounds_euros_yen_and_heights() {
        says_all(&[
            ("It costs \u{a3}20 now", "twenty pounds now"),
            ("just \u{a3}1 each", "one pound each"),
            ("about \u{20ac}15 now", "fifteen euros now"),
            ("\u{20ac}1.50 each", "one euro and fifty cents each"),
            ("\u{a3}3.50 each", "three pounds and fifty pence each"),
            ("\u{a5}500 now", "five hundred yen now"),
            ("only \u{20ac}0.99 each", "only ninety nine cents each"),
            ("a \u{a3}2 million deal", "two million pounds deal"),
            ("He's 6'2\" tall.", "six foot two tall"),
            ("She is 5'10\" tall.", "five foot ten tall"),
            (
                "It costs 12.50 dollars.",
                "twelve dollars and fifty cents .",
            ),
            ("only 1.01 euros", "one euro and one cent"),
            ("0.25 dollars", "twenty five cents"),
            ("3.00 dollars", "three dollars"),
            ("It rose 1.50 percent.", "one point five oh percent"),
        ]);
    }

    #[test]
    fn a_closing_quote_keeps_its_punctuation() {
        says_all(&[
            (
                "She said \"Hello.\" and left.",
                "she said hello , and left .",
            ),
            ("He asked \"Why?\" and left.", "why ? and left ."),
            ("She left. \"Bye,\" he said.", "she left . bye ,"),
        ]);
        assert_eq!(says("He said \"Bye.\""), "he said bye .");
    }

    #[test]
    fn years_by_context() {
        says_all(&[
            ("There were 2015 votes.", "two thousand fifteen votes"),
            ("In 2015 votes were cast", "twenty fifteen votes"),
            ("He was born in 1066.", "ten sixty six"),
            ("the 2020 election", "twenty twenty election"),
            ("1066 people came", "one thousand sixty six people"),
            ("It ran 1500 miles", "one thousand five hundred miles"),
            ("In 1999 we", "nineteen ninety nine"),
            ("1999 was good", "nineteen ninety nine was"),
        ]);
        // counts: a falling or counted "X to Y" and a number after a count word;
        // the second number of a range is read like the first
        says_all(&[
            (
                "The vote was 2015 to 1987.",
                "two thousand fifteen to one thousand nine hundred eighty seven",
            ),
            (
                "We had 1300 to 1400 visitors.",
                "one thousand three hundred to one thousand four hundred visitors",
            ),
            (
                "It cost exactly 1250.",
                "exactly one thousand two hundred fifty",
            ),
            ("Over 1500 came", "one thousand five hundred came"),
            (
                "From 1987 to 1990 he",
                "nineteen eighty seven to nineteen ninety",
            ),
            (
                "In 1987 and 1988 it",
                "nineteen eighty seven and nineteen eighty eight",
            ),
            (
                "1914 through 1918 were",
                "nineteen fourteen through nineteen eighteen",
            ),
            // only right after the first number, not from an earlier sentence
            (
                "Over 1500 came. Tom and 1600 came.",
                "tom and sixteen hundred came",
            ),
        ]);
    }

    #[test]
    fn homographs_follow_their_context() {
        // the capitalized spelling selects the dictionary's other reading
        says_all(&[
            ("I will record a record.", "i will RECORD a record ."),
            ("I object to that object.", "i object to that OBJECT"),
            ("We present a present.", "we present a PRESENT"),
            (
                "Please close it, it is close.",
                "please close it , it is CLOSE",
            ),
            ("The subject is hard.", "the SUBJECT is hard"),
            (
                "Prices will increase after the increase.",
                "will increase after thee INCREASE",
            ),
            ("They export grain.", "they EXPORT grain"),
            ("a separate room", "a SEPARATE room"),
            ("to separate them", "to separate them"),
            ("an estimate", "an ESTIMATE"),
            ("to estimate it", "to estimate it"),
            ("The project is late.", "the PROJECT is late"),
            ("They project growth.", "they project growth"),
            ("It affects us.", "it AFFECTS us"),
            ("He records it.", "he RECORDS it"),
            ("Objects fell.", "OBJECTS fell"),
            ("the objective", "thee objective"),
        ]);
    }

    #[test]
    fn sentence_ends_after_abbreviations_and_letters() {
        says_all(&[
            (
                "Meet at 11:00 p.m. In 1999 we left.",
                "eleven p m . in nineteen",
            ),
            (
                "Boston, MA. Plan B. Vitamin C. The letter Q. NASA",
                "boston massachusetts . plan b . vitamin c . the letter q . nasa",
            ),
            ("A. The.", "A . the ."),
            // a spelled capital run is no initial
            ("They live in the UK. World news.", "the u k . world news"),
            ("I saw a TV. Then", "a t v . then"),
            // a title or an initial keeps the name
            ("Dr. Smith came.", "doctor smith came"),
            ("Meet John F. Kennedy now.", "john f kennedy"),
            ("J. R. R. Tolkien", "j r r tolkien"),
        ]);
    }

    #[test]
    fn all_capitals_and_accents() {
        says_all(&[
            ("THIS IS ALL CAPITALS", "this is all capitals"),
            ("the UK and a TV", "the u k and a t v"),
            (
                "Caf\u{e9}, na\u{ef}ve, r\u{e9}sum\u{e9}, Z\u{fc}rich, Stra\u{df}e",
                "cafe , naive , resume , zurich , strasse",
            ),
        ]);
    }

    #[test]
    fn numbers_money_and_marks() {
        for (t, want) in [
            (".75", "point seven five"),
            ("$0.50", "fifty cents"),
            ("$1,250.00", "one thousand two hundred fifty dollars"),
            ("$1.00", "one dollar"),
            ("$0.01", "one cent"),
            ("$2.05", "two dollars and five cents"),
            ("50/50", "fifty fifty"),
            ("a 3-2 win", "a three to two win"),
            ("pages 10-20", "pages ten through twenty"),
            ("wait - no", "wait , no"),
            ("wait\u{2014}no", "wait , no"),
            ("5 - 3", "five minus three"),
            ("\"Quoted,\" she said.", "quoted , she said ."),
            ("\u{2018}single ones\u{2019}", "single ones"),
            ("100 m", "one hundred meters"),
            ("3m tall", "three meters tall"),
            ("1 m", "one meter"),
            ("I'm", "i'm"),
            ("5 * 3", "five times three"),
            ("a * b", "a asterisk b"),
        ] {
            assert_eq!(says(t), want, "{}", t);
        }
    }

    #[test]
    fn homographs_from_the_next_word() {
        let t = says(
            "I will read the book you read yesterday. Lead the team to the lead mine. Record a new record. \
			They live in a house with live music. A tear fell as I saw the tear in the paper. Wind the clock in the \
			wind. Close the door; we are close. Bow to the crowd, then tie a bow. The desert is dry; do not desert me. \
			Wait a minute for the minute details. I object to that object. Present the present. Content with the \
			content.",
        );
        assert_eq!(
            t,
            "i will read the book you READ yesterday . lead the team to the LEAD mine . RECORD a new record \
			. they live in a house with LIVE music . a TEAR fell as i saw the tear in the paper . WIND the clock in \
			the wind . close the door . we are CLOSE . BOW to the crowd , then tie a bow . the desert is dry . do not \
			DESERT me . wait a minute for the MINUTE details . i object to that OBJECT . present the PRESENT . CONTENT \
			with the content ."
        );
        says_all(&[
            ("I have read it.", "have READ it"),
            ("I want to read it last week", "to read it"),
            ("Tears ran down.", "TEARS ran"),
            ("Tear it up.", "tear it up"),
            ("Very minute.", "very MINUTE"),
            ("In contrast the results", "in contrast the"),
        ]);
    }

    #[test]
    fn use_is_a_verb_unless_a_noun_cue_is_beside_it() {
        says_all(&[
            ("I use it.", "i USE it"),
            ("Use the tool.", "USE the tool"),
            ("Use 2 cups.", "USE two cups"),
            ("People use phones.", "people USE phones"),
            ("We don't use.", "don't USE ."),
            ("to use it", "to USE it"),
            ("tools that use power", "that USE power"),
            ("First use the key.", "first USE the key"),
            ("He uses it.", "he USES it"),
            ("This uses power.", "this USES power"),
            ("It just uses a", "just USES a"),
        ]);
        says_all(&[
            ("Its use is clear.", "its use is"),
            ("It is in use now.", "in use now"),
            ("Make use of it.", "make use of"),
            ("for personal use.", "personal use ."),
            ("Drug use fell.", "drug use fell"),
            ("The uses of it", "the uses of"),
            ("It has many uses.", "many uses ."),
            ("other uses include", "other uses"),
        ]);
    }

    #[test]
    fn lead_wound_refuse_and_live_follow_their_context() {
        says_all(&[
            ("They lead the team.", "they lead the"),
            ("the lead pipe", "the LEAD pipe"),
            ("He wound the clock.", "he WOUND the clock"),
            ("She wound it tight.", "she WOUND it"),
            ("The wound healed.", "the wound healed"),
            ("to wound the king", "to wound the"),
            ("a stab wound that bled", "stab wound that"),
            ("The refuse is collected.", "the REFUSE is"),
            ("They refuse to go.", "they refuse to"),
            ("those that refuse to go", "that refuse to"),
            ("The band played live.", "played LIVE ."),
            ("They went live.", "went LIVE ."),
            ("We are live now.", "are LIVE now"),
            ("a live audience", "a LIVE audience"),
            ("They live here.", "they live here"),
            ("people that live there", "that live there"),
        ]);
    }

    #[test]
    fn tears_sow_and_object_look_past_the_next_word() {
        says_all(&[
            ("Tears in her eyes.", "TEARS in her"),
            ("a tear on his cheek", "TEAR on his"),
            ("tears in the paper", "tears in the"),
            ("She tears up the page.", "she tears up"),
            ("Sow the seeds.", "SOW the seeds"),
            ("Sow carrots early.", "SOW carrots"),
            ("as you sow", "you SOW"),
            ("The sow ate.", "the sow ate"),
            ("a fat sow", "fat sow"),
            ("People object to it.", "people object to"),
            ("Object to it.", "object to it"),
            ("the object to buy", "the OBJECT to"),
            ("objects to find", "OBJECTS to find"),
            ("two objects to the left", "two OBJECTS to"),
            ("She strongly objects to the plan.", "strongly objects to"),
            ("John objects to the plan.", "john objects to"),
            ("The mayor objects to her new idea.", "mayor objects to"),
            ("Add objects to the scene.", "OBJECTS to the scene"),
        ]);
    }

    #[test]
    fn wound_and_invalid_have_two_readings() {
        says_all(&[
            ("He wound up.", "he WOUND up ."),
            ("It was wound around the pole.", "was WOUND around"),
            ("The wound around his neck", "the wound around"),
            ("an invalid code", "an invalid code"),
            ("The code is invalid.", "is invalid ."),
            ("He was an invalid.", "an INVALID ."),
        ]);
    }

    #[test]
    fn a_verb_ending_in_ss_is_the_plain_form() {
        says_all(&[
            ("We progress slowly.", "we PROGRESS slowly"),
            ("They address us.", "they ADDRESS us"),
            ("The progress is slow.", "the progress is"),
        ]);
    }

    #[test]
    fn short_months_before_ordinals_and_years() {
        says_all(&[
            (
                "on Dec. 21st, 2026",
                "on december twenty first , twenty twenty six",
            ),
            ("on Jan. 4th we", "on january fourth we"),
            ("on Aug. 3rd we", "on august third we"),
            ("on Nov. 2nd we", "on november second we"),
            ("on March 1st we", "on march first we"),
            ("in Dec. 2026", "in december twenty twenty six"),
            ("in Jan. 2026", "in january twenty twenty six"),
            ("I met Jan. She left.", "i met jan . she left"),
            ("It snowed in Dec. and", "in december and"),
            ("It rained in Aug. and", "in august and"),
        ]);
    }

    #[test]
    fn a_run_of_marks_is_one_mark() {
        // a question if any of them asks, else an exclamation; one mark, so one sentence
        for (t, want) in [
            ("You did that?!", "you did that ?"),
            ("You did that!?", "you did that ?"),
            ("No way!!!", "no way !"),
            ("Really??", "really ?"),
            ("Seriously\u{203d}", "seriously ?"),
            ("What\u{2049}", "what ?"),
        ] {
            assert_eq!(says(t), want, "{}", t);
        }
        // a mark after a space is still read out
        says_all(&[("Is it ? yes", "question mark")]);
    }

    // speak a text to the end with its trace
    fn speak_traced(text: &str) -> Traced {
        let mut out = Traced {
            x: Vec::new(),
            segs: Vec::new(),
            lines: Vec::new(),
        };
        let mut sp = Speaker::new();
        sp.trace = true;
        block_on(async {
            sp.speak(text, &mut out).await?;
            sp.finish(&mut out).await
        })
        .unwrap();
        out
    }

    // (phone, stream index, ms) of each traced segment
    fn traced_segs(t: &Traced) -> Vec<(u8, usize, f32)> {
        let field = |line: &str, key: &str| {
            line.split(' ')
                .find_map(|f| f.strip_prefix(key))
                .unwrap()
                .to_string()
        };
        t.lines
            .iter()
            .filter(|l| l.starts_with("TRACE "))
            .map(|l| {
                let phone = l.split(' ').nth(1).unwrap().parse().unwrap();
                (
                    phone,
                    field(l, "seg=").parse().unwrap(),
                    field(l, "dur=").parse().unwrap(),
                )
            })
            .collect()
    }

    #[test]
    fn commands_pass_through_the_normalizer() {
        assert_eq!(says("a [[pause 3]] b."), "a [[pause 3]] b .");
        assert_eq!(says("[[spell Ab9]]"), "A b nine");
        assert_eq!(says(r"\[[x]] y"), "x y");
        assert_eq!(says("[[a b"), "a b");
    }

    #[test]
    fn a_pause_inside_a_sentence_is_a_phrase_break_of_its_length() {
        let t = speak_traced("One two [[pause 700]] three.");
        assert!(
            t.lines
                .iter()
                .any(|l| l.starts_with("WORD two") && l.contains("phrase=0"))
        );
        assert!(
            t.lines
                .iter()
                .any(|l| l.starts_with("WORD three") && l.contains("phrase=1"))
        );
        assert_eq!(
            traced_segs(&t)
                .iter()
                .filter(|s| s.0 == PAU && s.2 == 700.0)
                .count(),
            1
        );
    }

    fn speak_spanish(text: &str) -> Traced {
        let mut t = Traced {
            x: Vec::new(),
            segs: Vec::new(),
            lines: Vec::new(),
        };
        let mut sp = Speaker::new();
        sp.trace = true;
        sp.set_language(Language::Spanish);
        block_on(async {
            sp.speak(text, &mut t).await?;
            sp.finish(&mut t).await
        })
        .unwrap();
        t
    }

    #[test]
    fn spanish_text_is_said_with_spanish_phones() {
        let t = speak_spanish("Hola, [[rate 1.5]] niño.");
        let phones: Vec<u8> = traced_segs(&t)
            .iter()
            .map(|s| s.0)
            .filter(|&p| p != PAU && p != AXP)
            .collect();
        assert_eq!(phones, [O, L, A, N, I, N, Y, O]);
        assert!(t.lines.iter().any(|l| l.starts_with("WORD niño ")));
    }

    #[test]
    fn spanish_text_without_words_says_nothing() {
        for text in [
            "",
            " ",
            "¿?",
            "...",
            "[[rate 2]]",
            "\u{1F600}",
            "[[",
            "привет.",
        ] {
            assert!(
                !speak_spanish(text)
                    .lines
                    .iter()
                    .any(|l| l.starts_with("WORD")),
                "{:?}",
                text
            );
        }
    }

    #[test]
    fn normalize_in_shows_what_each_language_says() {
        assert_eq!(
            normalize_in(Language::English, "It's 5."),
            normalize("It's 5.")
        );
        assert_eq!(
            normalize_in(Language::Spanish, "Son [[rate 1.5]] 5."),
            "Son [[rate 1.5]]cinco . "
        );
    }

    #[test]
    fn a_bad_command_is_left_out_and_traced() {
        let t = speak_traced("One [[raet 2]] two.");
        assert!(
            t.lines
                .iter()
                .any(|l| l.starts_with("COMMAND ignored [[raet 2]]"))
        );
        assert_eq!(t.lines.iter().filter(|l| l.starts_with("WORD")).count(), 2);
    }

    #[test]
    fn a_mark_names_the_segment_its_word_starts_with() {
        struct Marks {
            marks: Vec<(u32, usize)>,
            lines: Vec<String>,
        }
        impl SpeechSink for Marks {
            type Error = Infallible;
            async fn sample(&mut self, _x: f32, _seg: usize) -> Result<(), Infallible> {
                Ok(())
            }
            fn trace(&mut self, line: &str) {
                self.lines.push(line.to_string());
            }
            fn mark(&mut self, mark: u32, seg: usize) {
                self.marks.push((mark, seg));
            }
        }
        let mut out = Marks {
            marks: Vec::new(),
            lines: Vec::new(),
        };
        let mut sp = Speaker::new();
        sp.trace = true;
        block_on(sp.speak(
            "[[mark 1]] Ah [[mark 2]] ah. [[mark 3]] Ah. [[mark 4]]",
            &mut out,
        ))
        .unwrap();
        let t = Traced {
            lines: out.lines,
            ..speak_traced("")
        };
        let segs = traced_segs(&t);
        let vowels: Vec<usize> = segs.iter().filter(|s| s.0 == AA).map(|s| s.1).collect();
        let after_all = segs.last().unwrap().1 + 1;
        assert_eq!(
            out.marks,
            [
                (1, vowels[0]),
                (2, vowels[1]),
                (3, vowels[2]),
                (4, after_all)
            ]
        );
    }

    #[test]
    fn a_rate_holds_from_its_word_on() {
        let plain = traced_segs(&speak_traced("Go go go go."));
        let fast = traced_segs(&speak_traced("Go go [[rate 2]] go go."));
        let ow_ms = |segs: &[(u8, usize, f32)]| {
            segs.iter()
                .filter(|s| s.0 == OW)
                .map(|s| s.2)
                .collect::<Vec<_>>()
        };
        let (plain, fast) = (ow_ms(&plain), ow_ms(&fast));
        assert_eq!(plain[..2], fast[..2]);
        assert!(fast[2] < plain[2] && fast[3] < plain[3]);
    }

    // how long segment seg plays, in ms
    fn heard_ms(t: &Traced, seg: usize) -> f32 {
        t.segs.iter().filter(|&&s| s == seg).count() as f32 * 1000.0 / m_sr as f32
    }

    #[test]
    fn given_lengths_are_real_ms_at_any_rate() {
        for rate in ["0.5", "1", "3"] {
            let t = speak_traced(&format!(
                "[[rate {}]] One [[pause 400]] [[ph aa1<300>]] two.",
                rate
            ));
            let segs = traced_segs(&t);
            let pause = segs.iter().find(|s| s.0 == PAU && s.2 == 400.0).unwrap();
            // the end of the sound before it plays out in the pause's first few ms
            assert!(
                (heard_ms(&t, pause.1) - 400.0).abs() < 10.0,
                "pause {} ms at {}",
                heard_ms(&t, pause.1),
                rate
            );
            assert!(
                segs.iter().any(|s| s.0 == AA && s.2 == 300.0),
                "no 300 ms aa at {}",
                rate
            );
        }
    }

    #[test]
    fn a_fast_rate_divides_the_whole_length() {
        let heard = |rate: &str| {
            speak_traced(&format!(
                "[[rate {}]] The kettle whistled, then stopped.",
                rate
            ))
            .x
            .len() as f32
        };
        let normal = heard("1");
        for (text, rate) in [("1.5", 1.5), ("2", 2.0), ("4", 4.0)] {
            let faster = normal / heard(text);
            assert!(
                (faster / rate - 1.0).abs() < 0.02,
                "{} times faster at rate {}",
                faster,
                rate
            );
        }
    }

    #[test]
    fn an_f4_command_keeps_the_level() {
        let level = |text: String| {
            let mut out = Collect {
                x: Vec::new(),
                segs: Vec::new(),
            };
            let mut sp = Speaker::new();
            block_on(async {
                sp.speak(&text, &mut out).await?;
                sp.finish(&mut out).await
            })
            .unwrap();
            10.0 * libm::log10f(out.x.iter().map(|x| x * x).sum::<f32>())
        };
        let text = "She has nine thin men to choose.";
        for voice in 0..VOICES.len() {
            let own = level(format!("[[voice {}]] {}", voice, text));
            for f4 in [50, 70, 150, 200] {
                let louder = level(format!("[[voice {}]] [[f4 {}]] {}", voice, f4, text)) - own;
                assert!(
                    louder.abs() < 3.0,
                    "voice {} at f4 {}: {:+.1} dB",
                    voice,
                    f4,
                    louder
                );
            }
        }
    }

    #[test]
    fn a_voice_change_waits_for_its_word() {
        let plain = speak_traced("Ah ah ah ah.");
        let changed = speak_traced("Ah ah [[voice 3]] ah ah.");
        // the first sample of the third word's segment
        let third = traced_segs(&changed)
            .iter()
            .filter(|s| s.0 == AA)
            .nth(2)
            .unwrap()
            .1;
        let at = changed.segs.iter().position(|&s| s == third).unwrap();
        assert_eq!(plain.x[..at], changed.x[..at]);
        assert_ne!(plain.x[at..at + 2000], changed.x[at..at + 2000]);
    }

    #[test]
    fn a_note_change_glides_in_the_voicing_before_it() {
        // the glide from 55 to 57 ends where the aa ends, before the voiceless s, and takes a singer's glide time
        let t = speak_traced("[[ph aa1<400,55> s<80,55> iy1<400,57>]]");
        let line = |phone: u8| {
            t.lines
                .iter()
                .find(|l| l.starts_with(&format!("TRACE {} ", phone)))
                .unwrap()
        };
        let leave = format!(
            "Note@{:.2}:+10.0",
            (400.0 - _sing::glide_ms(2.0, 400.0)) / 400.0
        );
        assert!(line(AA).contains(&leave), "{}", line(AA));
        assert!(line(S).contains("Note@0.00:+12.0"), "{}", line(S));
    }

    #[test]
    fn the_release_after_a_high_note_stays_on_it() {
        // G4, above the speech range: the release keeps it, not the speech range's top
        let t = speak_traced("[[ph aa1<600,67>]]");
        let (_, seg, _) = traced_segs(&t).into_iter().find(|s| s.0 == AXP).unwrap();
        let start = t.segs.iter().position(|&s| s == seg).unwrap() as f32 * 1000.0 / m_sr as f32;
        let hz = pitch_hz(&t.x, start, start + 40.0, 392.0);
        assert!((hz - 392.0).abs() < 8.0, "{} Hz", hz);
    }

    #[test]
    fn a_phone_given_a_key_is_sung_on_it() {
        let t = speak_traced("[[ph aa1<600,57>]]");
        let (_, seg, _) = traced_segs(&t).into_iter().find(|s| s.0 == AA).unwrap();
        let start = t.segs.iter().position(|&s| s == seg).unwrap() as f32 * 1000.0 / m_sr as f32;
        let hz = pitch_hz(&t.x, start + 200.0, start + 400.0, 220.0);
        assert!((hz - 220.0).abs() < 2.0, "{} Hz", hz);
    }
}
