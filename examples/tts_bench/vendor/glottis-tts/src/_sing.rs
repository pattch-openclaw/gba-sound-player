/*

SINGING

notes in, sung samples out. a note has a MIDI key, a length and a lyric:

    + a word (or a few) starts a new word on its first syllable
    + "-" takes the next syllable of the word being sung, or holds its vowel
      on a new pitch once the word has none left
    + "" is a rest

a word with more syllables than notes splits its last note among the rest.

in spanish, words in one lyric share a syllable where their vowels meet
("te amo" is tea-mo), and b, d, g and n sound as the note before or after
makes them, up to a rest.

timing: a syllable's vowel starts on its note. the consonants before the
vowel come in ahead of the beat, out of the note or rest before; the ones
after it, and the release before a rest, close its last note. consonants
take at most MAX_CONSONANT_SHARE of the time they come out of.

pitch, in layers on the notes:

    + a glide into each note that ends on its start, with a small dip the
      other way before it and an overshoot after it
    + a scoop up into a note after a rest, a fall at the end of one before a rest
    + vibrato that sets in a while into a note and fades before it ends

the glides, scoops and vibrato are fitted to each note by Singer::expression,
0 for the same on every note. it also keeps the pitch moving:

    + a note is sung into from a little below, a repeated one most of all
    + it drifts all the time, slowly and quickly, so no note is a straight line
    + it dips through voiced consonants
    + the vibrato's cycles are uneven in length and depth

and it gives the voice its effort, louder and brighter together:

    + a phrase, up to a rest or a long syllable, builds and relaxes
    + a long syllable swells, a short one is firm at first and eases off
    + high notes and stressed syllables take more, function words less
    + it moves along with the vibrato

rapped (Style::Rap), the timing is the same but the pitch is spoken: the
speech contour's, laid over the sung lengths, a phrase between rests.

humanized (Singer::humanize, 0 for none), each syllable lands a little early
or late and each note a little sharp or flat, the pitch wanders slowly, and
the vibrato, the effort and how it gets to a note vary; the same seed always gives the same take.

each sing() call is a passage of its own: start it with a rest to give the
first consonants their time ahead of the beat.

*/
use crate::_dread::dictreader;
use crate::_dur::{RELEASE_MS, phone_dur, spanish_consonant};
use crate::_f0::{self, REF_HZ};
use crate::_phone::*;
use crate::_utils::cbuf;
use crate::_utt::{
    Boundary, Kind, Phrase, Seg, Syl, Utterance, Word, is_obstruent, is_plain_vowel, is_voiced,
    is_vowel,
};
use crate::_utt::{TRILL_LEAD_MS, n_before, softened, trill_taps};
use crate::_vtm::Voice;
use crate::{_synth, _vtm::m_sr};
use crate::{Language, Speaker, SpeechSink, normalize_in, release_phone, run_synth};
use alloc::{format, string::String, vec, vec::Vec};
use core::f32::consts::PI;
use core::ops::Range;

// a lyric that carries on the word before
const HOLD: &str = "-";

// timing
const CONSONANT_SCALE: f32 = 0.85; // a sung consonant against its inherent speech length
const MAX_CONSONANT_SHARE: f32 = 0.85; // of the note or rest the consonants come out of
const JOINED_VOWEL_MS: f32 = 60.0; // a Spanish vowel beside the one that holds their syllable
const DIPHTHONG_GLIDE_MS: f32 = 150.0; // a held vowel keeps its first target until this long before its end
const VOWEL_BW_SCALE: f32 = 1.3; // a held vowel's still formants ring on a harmonic unless wider
const VOWEL_MIN_B2: f32 = 130.0; // ... and a narrower F2 rings on its harmonic all the same (ao)
const F1_OVER_F0: f32 = 1.1; // F1 kept over the pitch on a high note, as a singer opens up
const EASE_FROM_HZ: f32 = 262.0; // above middle C the voicing eases off this much an octave ...
const EASE_DB_PER_OCT: f32 = 5.0; // ... or high notes, louder with their pitch, run into the soft clip
const FLUSH_MS: f32 = 50.0; // pause and silence that play out the end in finish()
const SAMPLES_PER_MS: f64 = m_sr as f64 / 1000.0;

// pitch, tuned by ear
const GLIDE_MS: f32 = 60.0; // a glide into the next note, plus GLIDE_MS_PER_ST a semitone
const GLIDE_MS_PER_ST: f32 = 8.0;
pub(crate) const GLIDE_MAX_MS: f32 = 160.0;
const GLIDE_MAX_SHARE: f32 = 0.4; // of the note it leaves
const BEND_SHARE: f32 = 0.15; // the dip before a glide and the overshoot after it, of the interval
const BEND_MAX_ST: f32 = 0.5;
const PREP_MS: f32 = 80.0; // the dip, just before the glide
const OVERSHOOT_MS: f32 = 120.0; // the overshoot, just after the note starts
const SCOOP_ST: f32 = 1.0; // a note after a rest starts this low ...
const SCOOP_MS: f32 = 100.0; // ... and rises over this long
const FALL_ST: f32 = 1.5; // a note before a rest falls this far over its last FALL_MS
const FALL_MS: f32 = 150.0;
const FALL_MAX_SHARE: f32 = 0.3; // of a short note: its fall shorter and shallower, or it droops
const VIBRATO_HZ: f32 = 5.5;
const VIBRATO_ST: f32 = 0.35; // peak deviation
const VIBRATO_DELAY_MS: f32 = 300.0; // into the note
const VIBRATO_RISE_MS: f32 = 400.0;
const VIBRATO_FADE_MS: f32 = 150.0; // before the note, or the glide out of it, ends
const RAP_ACCENT_MS: f32 = 100.0; // rapped, an accent peaks this soon into its vowel at the latest, as spoken
// humanizing, at humanize 1
const HUMAN_ONSET_MS: f32 = 20.0; // a syllable lands up to this early or late ...
const HUMAN_ONSET_ROOM: f32 = 0.25; // ... but takes at most this share of the note or rest beside it
const HUMAN_DETUNE_ST: f32 = 0.1; // a note lands up to this sharp or flat
const HUMAN_WANDER_ST: f32 = 0.08; // the pitch wanders up to this far ...
const HUMAN_WANDER_MS: f32 = 300.0; // ... in a new direction this often
const HUMAN_VIBRATO: f32 = 0.2; // a note's vibrato is up to this share deeper or shallower, a third of it faster
// what each kind of variation draws from the seed
const ONSET_DRAW: u32 = 1;
const DETUNE_DRAW: u32 = 2;
const VIBRATO_DRAW: u32 = 3;
const WANDER_DRAW: u32 = 4;
const EFFORT_DRAW: u32 = 5;
const LAG_DRAW: u32 = 6;
const SCOOP_DRAW: u32 = 7;
const APPROACH_DRAW: u32 = 8;
const DRIFT_DRAW: u32 = 9; // and one more for each of DRIFTS
const VIBRATO_TIME_DRAW: u32 = 20;
const VIBRATO_DEPTH_DRAW: u32 = 21;
// expression, at expression 1: where a constant above has a partner here, it gives way to it
const PHRASE_MIN_MS: f64 = 2500.0; // without a rest, a phrase this long ends after ...
const PHRASE_LAST: f64 = 1.5; // ... a syllable this many times as long as its others
const PHRASE_FULL_MS: f64 = 3000.0; // a shorter phrase builds less
const PHRASE_PEAK_POW: f64 = 1.36; // puts its peak 60% of the way in
const PHRASE_EFFORT: f32 = 0.6; // the rise to its peak ...
const PHRASE_FROM: f32 = -0.28; // ... from this, and back to it
const HEIGHT_EFFORT: f32 = 0.05; // a semitone above the phrase's middle ...
const HEIGHT_EFFORT_MAX: f32 = 0.35; // ... up to this
const STRESS_EFFORT: f32 = 0.12; // a stressed syllable
const WEAK_EFFORT: f32 = -0.15; // an unstressed one, or a function word
const CHANCE_EFFORT: f32 = 0.12; // humanized, a note is up to this stronger or weaker
const EFFORT_EASE_MS: f32 = 80.0; // from one note's effort to the next's
const SWELL_EFFORT: f32 = 0.45; // a syllable's swell ...
const SWELL_FROM: f32 = -0.28; // ... from this, and back to it
const ATTACK_MS: f32 = 60.0; // a short syllable is strongest this soon
const SHORT_MS: f32 = 500.0; // up to this a syllable is short and eases off from the start
const LONG_MS: f32 = 1200.0; // from this on it swells slowly
const VIBRATO_FROM_MS: f32 = 350.0; // up to this a note has no vibrato ...
const VIBRATO_FULL_MS: f32 = 1100.0; // ... and from this on all of it
const LONG_VIBRATO_ST: f32 = 0.55;
const LONG_DELAY_SHARE: f32 = 0.25; // of the note before its vibrato, within these limits
const LONG_DELAY_MS: (f32, f32) = (180.0, 450.0);
const LONG_RISE_MS: f32 = 600.0;
const VIBRATO_EFFORT: f32 = 0.6; // for each semitone of vibrato
const VIBRATO_UNEVEN_MS: f32 = 280.0; // the vibrato's cycles change this often ...
const VIBRATO_UNEVEN: f32 = 0.13; // ... coming up to this share of a cycle early or late ...
const VIBRATO_UNEVEN_DEPTH: f32 = 0.35; // ... and up to this share deeper or shallower
// the pitch drifts this far (semitones) in a new direction this often (ms)
const DRIFTS: [(f32, f32); 3] = [(0.24, 620.0), (0.12, 210.0), (0.04, 70.0)];
const APPROACH_ST: f32 = 0.3; // a note is sung into from this far below ...
const APPROACH_REPEAT_ST: f32 = 0.4; // ... or this far, on the pitch of the one before ...
const APPROACH_FALL_ST: f32 = 0.15; // ... or this far, from a higher one
const APPROACH_HOLD: f32 = 0.5; // ... times this inside a syllable
const APPROACH_DOWN_MS: f32 = 90.0; // it sinks over this long before the note ...
const APPROACH_UP_MS: f32 = 170.0; // ... and rises over this long after its start ...
const APPROACH_SHARE: f32 = 0.4; // ... each within this share of the note it is in
const HUMAN_APPROACH: f32 = 0.6; // up to this share deeper or shallower
const CONSONANT_DIP_ST: f32 = 0.45; // through a voiced stop or fricative, deepest at its end
const SOFT_DIP_ST: f32 = 0.2; // through a nasal, liquid or glide
const CONSONANT_DIP_UP_MS: f32 = 90.0;
const STEP_ST: f32 = 2.0; // a glide this far or less is light ...
const LEAP_ST: f32 = 7.0; // ... and this far or more heavy
const STEP_GLIDE: f32 = 1.4; // how many times as long they take
const LEAP_GLIDE: f32 = 1.8;
const LAG_MS: f32 = 60.0; // a glide ends up to this far into its note, the later the heavier ...
const LAG_MAX_SHARE: f32 = 0.15; // ... within this share of the note
const LAG_OF_STEP: f32 = 0.3;
const LAG_OF_LEAP: f32 = 0.6;
const HUMAN_LAG: f32 = 0.4;
const HUMAN_SCOOP: f32 = 0.6; // a scoop is up to this share deeper and longer, or less
const MIN_HZ: f32 = 40.0;
const MAX_HZ: f32 = 1600.0;

/// How a [`Singer`] uses the notes.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Style {
    /// Each vowel held for its note, on the note's pitch.
    Sing,
    /// The same timing, with the pitch of speech.
    Rap,
}

/// One note of a song, for [`Singer::sing`].
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Note<'a> {
    /// MIDI key: 60 is middle C, 69 is A4 at 440 Hz. Ignored for a rest.
    pub key: u8,
    /// Length, in milliseconds.
    pub ms: f32,
    /// The word sung on this note; `"-"` for the word's next syllable, or its vowel held on a new pitch once it has
    /// none left; `""` for a rest.
    pub lyric: &'a str,
}

/// Read a score written as text: notes separated by spaces, each `key:ms:lyric`, or `r:ms` for a rest. The error
/// names the note that can't be read.
///
/// ```
/// let notes = glottis::parse_score("67:300:happy 67:150:- 69:450:birthday r:300").unwrap();
/// assert_eq!(notes.len(), 4);
/// ```
pub fn parse_score(score: &str) -> Result<Vec<Note<'_>>, String> {
    let mut notes = Vec::new();
    for item in score.split_whitespace() {
        let mut f = item.splitn(3, ':');
        let bad = || format!("bad note {item}: use key:ms:lyric or r:ms");
        let key = f.next().ok_or_else(bad)?;
        let ms: f32 = f.next().and_then(|v| v.parse().ok()).ok_or_else(bad)?;
        if key == "r" {
            notes.push(Note {
                key: 0,
                ms,
                lyric: "",
            });
        } else {
            let key: u8 = key.parse().ok().filter(|&k| k < 128).ok_or_else(bad)?;
            notes.push(Note {
                key,
                ms,
                lyric: f.next().ok_or_else(bad)?,
            });
        }
    }
    Ok(notes)
}

// one phone to sing
struct Sung {
    phone: u8,
    stress: u8, // 0, 1 primary, 2 secondary
    word_start: bool,
    ms: f32,
}

// a syllable's phones and which of them is its vowel
struct Syllable {
    phones: Vec<Sung>,
    nucleus: usize,
    function: bool, // of a function word, which takes no accent
}

impl Syllable {
    fn onset(&mut self) -> &mut [Sung] {
        &mut self.phones[..self.nucleus]
    }
    fn coda(&mut self) -> &mut [Sung] {
        &mut self.phones[self.nucleus + 1..]
    }
    fn ends_in_vowel(&self) -> bool {
        self.nucleus + 1 == self.phones.len() && is_plain_vowel(self.phones[self.nucleus].phone)
    }
    fn starts_with_vowel(&self) -> bool {
        self.nucleus == 0 && is_plain_vowel(self.phones[0].phone)
    }

    // take in the next word's first syllable, where this one's vowel meets its vowel
    fn join(&mut self, mut next: Syllable) {
        let (own, other) = (&mut self.phones[self.nucleus], &mut next.phones[0]);
        let stress = if own.stress == 1 || other.stress == 1 {
            1
        } else {
            own.stress.max(other.stress)
        };
        if own.phone == other.phone {
            own.stress = stress;
            next.phones.remove(0);
        } else {
            let order = openness(other.phone).cmp(&openness(own.phone));
            let next_holds =
                order.is_gt() || order.is_eq() && (own.stress == 0 || other.stress != 0);
            if next_holds {
                give_way(own);
                other.stress = stress;
                self.nucleus += 1;
            } else {
                give_way(other);
                own.stress = stress;
            }
        }
        self.phones.append(&mut next.phones);
        self.function &= next.function;
    }
}

// how open a Spanish vowel is: the most open one of two holds their syllable
fn openness(vowel: u8) -> u8 {
    match vowel {
        A => 2,
        E | O => 1,
        _ => 0,
    }
}

// a vowel beside the one that holds the syllable: short, an i or u only a glide
fn give_way(vowel: &mut Sung) {
    vowel.stress = 0;
    vowel.phone = match vowel.phone {
        I => Y,
        U => W,
        p => p,
    };
    let ms = if is_plain_vowel(vowel.phone) {
        JOINED_VOWEL_MS
    } else {
        spanish_consonant(vowel.phone)
    };
    vowel.ms = ms * CONSONANT_SCALE;
}

fn total_ms(p: &[Sung]) -> f32 {
    p.iter().map(|s| s.ms).sum()
}

fn scale(p: &mut [Sung], k: f32) {
    for s in p {
        s.ms *= k;
    }
}

// what a note, or a piece of a split one, sings
enum Part {
    Rest,
    Hold,
    Sing(Syllable),
}

struct Piece {
    key: f32,
    ms: f32,
    part: Part,
}

// a note on the song clock
#[derive(Clone, Default)]
struct Tone {
    start: f64, // ms
    end: f64,
    key: f32,   // with its humanized detuning
    sung: bool, // false for a rest
    vib: f32,   // humanized vibrato: depth this share more, rate a third of it
    shape: Shape,
}
impl Tone {
    fn ms(&self) -> f32 {
        (self.end - self.start) as f32
    }
}

// what full expression makes of a tone
#[derive(Clone, Default)]
struct Shape {
    effort: f32,          // its own, on top of the phrase's and the syllable's
    phrase: (f64, f64),   // where its phrase starts and ends
    syllable: (f64, f64), // and its syllable
    glide: f32,           // the glide into it takes this many times as long ...
    lag: f32,             // ... and ends this many ms after its start
    scoop: f32,           // how many times as deep and long a scoop is
    approach: f32,        // how far below it is sung into, after another note
}

// a syllable, or a rest, over one or more tones
pub(crate) struct Span {
    tones: Range<usize>,
    syl: Option<Syllable>, // None for a rest
    ms: f32,               // the vowel's length, or the pause's
}

// what reads the lyrics
pub(crate) struct Reader {
    pub(crate) language: Language,
    dict: dictreader,
}
impl Reader {
    fn new() -> Reader {
        Reader {
            language: Language::English,
            dict: dictreader::new(),
        }
    }

    // a phone's length before it is fitted into the song
    fn consonant_ms(&self, phone: u8) -> f32 {
        let ms = match self.language {
            Language::English => phone_dur(phone).inherent,
            Language::Spanish => spanish_consonant(phone),
        };
        ms * CONSONANT_SCALE
    }

    // the lyric as an utterance, from the dictionary or letter to sound
    fn utterance(&mut self, lyric: &str) -> Utterance {
        let mut tokens: Vec<u8> = Vec::new();
        let mut texts: Vec<String> = Vec::new();
        let mut wbuf = cbuf::new();
        for word in normalize_in(self.language, lyric).split_whitespace() {
            wbuf.write_text(word);
            match self.language {
                Language::English => {
                    Speaker::word_tokens(&mut wbuf, &mut self.dict, &mut tokens, &mut texts)
                }
                Language::Spanish => Speaker::spanish_word(&mut wbuf, &mut tokens, &mut texts),
            }
        }
        Utterance::build_in(self.language, &tokens, &texts)
    }

    // the lyric's syllables
    fn syllables(&mut self, lyric: &str) -> Vec<Syllable> {
        let utt = self.utterance(lyric);
        let mut out: Vec<Syllable> = Vec::new();
        let mut last_phrase = 0; // the phrase the last syllable is in
        for syl in &utt.syls {
            let word = &utt.words[syl.word];
            let mut phones = Vec::new();
            for i in syl.segs.clone() {
                let s = &utt.segs[i];
                phones.push(Sung {
                    phone: s.phone,
                    stress: s.stress,
                    word_start: word.segs.start == i,
                    ms: self.consonant_ms(s.phone),
                });
            }
            // a syllable with no vowel ("hmm") holds its last sound
            let nucleus = syl.nucleus.map_or(phones.len() - 1, |n| n - syl.segs.start);
            let next = Syllable {
                phones,
                nucleus,
                function: word.function,
            };
            let may_join = self.language == Language::Spanish
                && next.phones[0].word_start
                && word.phrase == last_phrase
                && next.starts_with_vowel();
            last_phrase = word.phrase;
            match out
                .last_mut()
                .filter(|last| may_join && last.ends_in_vowel())
            {
                Some(last) => last.join(next),
                None => out.push(next),
            }
        }
        out
    }
}

// what each note sings: a lyric's syllables go to its note and the "-" notes after it
fn pieces(notes: &[Note], reader: &mut Reader) -> Vec<Piece> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < notes.len() {
        let lyric = notes[i].lyric.trim();
        let run = 1 + notes[i + 1..]
            .iter()
            .take_while(|n| n.lyric.trim() == HOLD)
            .count();
        let mut syls = if lyric.is_empty() || lyric == HOLD {
            Vec::new()
        } else {
            reader.syllables(lyric)
        };
        // syllables left over when the notes run out split the last note
        let last_split = syls.len().saturating_sub(run) + 1;
        syls.reverse();
        for (k, n) in notes[i..i + run].iter().enumerate() {
            let split = if k + 1 == run { last_split } else { 1 };
            for _ in 0..split {
                let part = match syls.pop() {
                    Some(s) => Part::Sing(s),
                    None if k == 0 && lyric.is_empty() => Part::Rest,
                    None => Part::Hold,
                };
                out.push(Piece {
                    key: n.key as f32,
                    ms: n.ms.max(0.0) / split as f32,
                    part,
                });
            }
        }
        i += run;
    }
    out
}

// lay the pieces out from start: a tone each, gathered into spans
fn lay_out(pieces: Vec<Piece>, start: f64) -> (Vec<Tone>, Vec<Span>) {
    let mut tones: Vec<Tone> = Vec::new();
    let mut spans: Vec<Span> = Vec::new();
    let mut t = start;
    for p in pieces {
        let k = tones.len();
        tones.push(Tone {
            start: t,
            end: t + p.ms as f64,
            key: p.key,
            ..Tone::default()
        });
        t += p.ms as f64;
        match (p.part, spans.last_mut()) {
            (Part::Sing(s), _) => spans.push(Span {
                tones: k..k + 1,
                syl: Some(s),
                ms: 0.0,
            }),
            // a hold carries on whatever came before, and rests run together
            (Part::Hold, Some(last)) => last.tones.end = k + 1,
            (Part::Rest, Some(last)) if last.syl.is_none() => last.tones.end = k + 1,
            _ => spans.push(Span {
                tones: k..k + 1,
                syl: None,
                ms: 0.0,
            }),
        }
    }
    for s in &spans {
        for k in s.tones.clone() {
            tones[k].sung = s.syl.is_some();
        }
    }
    (tones, spans)
}

// Spanish sounds that depend on the note beside them. inside a lyric they are already made
fn adapt_across_notes(spans: &mut [Span]) {
    for j in 1..spans.len() {
        let (before, from) = spans.split_at_mut(j);
        let (Some(prev), Some(next)) = (&mut before[j - 1].syl, &mut from[0].syl) else {
            continue;
        };
        let last = prev.phones.len() - 1;
        let (end, start) = (&mut prev.phones[last].phone, &mut next.phones[0].phone);
        if *end == N {
            *end = n_before(*start);
        }
        *start = softened(*start, Some(*end));
    }
}

// a trill after a rest starts with a little voice
fn lead_into_trills(spans: &mut [Span]) {
    for j in 0..spans.len() {
        let after_rest = j == 0 || spans[j - 1].syl.is_none();
        let Some(syl) = spans[j]
            .syl
            .as_mut()
            .filter(|s| after_rest && s.phones[0].phone == RR)
        else {
            continue;
        };
        let word_start = core::mem::replace(&mut syl.phones[0].word_start, false);
        syl.phones.insert(
            0,
            Sung {
                phone: AX,
                stress: 0,
                word_start,
                ms: TRILL_LEAD_MS,
            },
        );
        syl.nucleus += 1;
    }
}

// play each trill as taps, as many as fit the length it was given
fn split_trills(spans: &mut [Span]) {
    for syl in spans.iter_mut().filter_map(|s| s.syl.as_mut()) {
        let Some(at) = syl.phones.iter().position(|p| p.phone == RR) else {
            continue;
        };
        let trill = syl.phones.remove(at);
        let taps = trill_taps(trill.ms);
        if at < syl.nucleus {
            syl.nucleus += taps.len() - 1;
        }
        for (k, (phone, ms)) in taps.into_iter().enumerate() {
            syl.phones.insert(
                at + k,
                Sung {
                    phone,
                    stress: 0,
                    word_start: trill.word_start && k == 0,
                    ms,
                },
            );
        }
    }
}

// a sung span before a rest, or at the end, closes with the release
fn add_releases(spans: &mut [Span]) {
    for j in 0..spans.len() {
        let before_rest = spans.get(j + 1).is_none_or(|s| s.syl.is_none());
        if let Some(s) = spans[j].syl.as_mut()
            && before_rest
        {
            let last = s.phones[s.phones.len() - 1].phone;
            s.phones.push(Sung {
                phone: release_phone(last),
                stress: 0,
                word_start: false,
                ms: RELEASE_MS,
            });
        }
    }
}

// fit the consonants that come out of each span's time, and give its vowel or pause the rest
fn fit(spans: &mut [Span], tones: &[Tone]) {
    for j in 0..spans.len() {
        let own = (tones[spans[j].tones.end - 1].end - tones[spans[j].tones.start].start) as f32;
        // its coda and the next onset; the very first onset has no time before it to come out of
        let mut taken = 0.0;
        if let Some(s) = spans[j].syl.as_mut() {
            taken += total_ms(s.coda());
            if j == 0 {
                taken += total_ms(s.onset());
            }
        }
        if let Some(s) = spans.get_mut(j + 1).and_then(|s| s.syl.as_mut()) {
            taken += total_ms(s.onset());
        }
        let budget = MAX_CONSONANT_SHARE * own;
        let k = if taken > budget { budget / taken } else { 1.0 };
        if let Some(s) = spans[j].syl.as_mut() {
            scale(s.coda(), k);
            if j == 0 {
                scale(s.onset(), k);
            }
        }
        if let Some(s) = spans.get_mut(j + 1).and_then(|s| s.syl.as_mut()) {
            scale(s.onset(), k);
        }
        spans[j].ms = own - taken * k;
    }
}

fn lerp(a: f32, b: f32, x: f32) -> f32 {
    a + (b - a) * x
}

fn ease(x: f32) -> f32 {
    (1.0 - libm::cosf(PI * x.clamp(0.0, 1.0))) / 2.0
}

// 0 at both ends, 1 in the middle, flat at the ends
fn bump(x: f32) -> f32 {
    if !(0.0..=1.0).contains(&x) {
        return 0.0;
    }
    let s = libm::sinf(PI * x);
    s * s
}

// how long a glide into the next note takes, interval in semitones, out of a note this long
pub(crate) fn glide_ms(interval: f32, note_ms: f32) -> f32 {
    (GLIDE_MS + GLIDE_MS_PER_ST * interval.abs())
        .min(GLIDE_MAX_MS)
        .min(GLIDE_MAX_SHARE * note_ms)
}

// the dip before a glide and the overshoot after it, in the glide's direction
fn bend(interval: f32) -> f32 {
    (BEND_SHARE * interval).clamp(-BEND_MAX_ST, BEND_MAX_ST)
}

// how far a note before a rest has fallen with left ms to go
fn fall(left: f32, note_ms: f32) -> f32 {
    let ms = FALL_MS.min(FALL_MAX_SHARE * note_ms).max(1.0);
    FALL_ST * ms / FALL_MS * ease(1.0 - left / ms)
}

// the glide from one tone to the next
struct Glide {
    ms: f32,
    lag: f32, // how long after the next one's start it ends
}
impl Glide {
    fn new(from: &Tone, to: &Tone, expression: f32) -> Glide {
        let ms = glide_ms(to.key - from.key, from.ms()) * lerp(1.0, to.shape.glide, expression);
        let lag = (to.shape.lag * expression).min(LAG_MAX_SHARE * to.ms());
        Glide {
            ms: ms.min(GLIDE_MAX_SHARE * from.ms()),
            lag,
        }
    }
    // the share of the way gone with left ms to the next tone's start
    fn way(&self, left: f32) -> f32 {
        ease(1.0 - (left + self.lag) / self.ms.max(1.0))
    }
}

// how far below its key the pitch is, age ms into a note sung after another; below 0 is before its start
fn approach(from: &Tone, to: &Tone, age: f32) -> f32 {
    let down = APPROACH_DOWN_MS.min(APPROACH_SHARE * from.ms()).max(1.0);
    let up = APPROACH_UP_MS.min(APPROACH_SHARE * to.ms()).max(1.0);
    to.shape.approach
        * if age < 0.0 {
            ease(1.0 + age / down)
        } else {
            1.0 - ease(age / up)
        }
}

// a phrase builds to its peak and relaxes
fn phrase_effort(t: f64, (start, end): (f64, f64)) -> f32 {
    let x = ((t - start) / (end - start).max(1.0)).clamp(0.0, 1.0);
    let full = ((end - start) / PHRASE_FULL_MS).min(1.0) as f32;
    PHRASE_FROM + PHRASE_EFFORT * full * bump(libm::pow(x, PHRASE_PEAK_POW) as f32)
}

// a long syllable swells, a short one is strongest at its start
fn syllable_effort(t: f64, (start, end): (f64, f64)) -> f32 {
    let (age, ms) = ((t - start) as f32, (end - start) as f32);
    let attack = ATTACK_MS.min(ms / 2.0).max(1.0);
    let firm = ease(age / attack) * ease((ms - age) / (ms - attack).max(1.0));
    let long = ease((ms - SHORT_MS) / (LONG_MS - SHORT_MS));
    SWELL_FROM + SWELL_EFFORT * lerp(firm, bump(age / ms.max(1.0)), long)
}

pub(crate) fn key_hz(key: f32) -> f32 {
    440.0 * libm::exp2f((key - 69.0) / 12.0)
}

// the pitch to give the synthesizer so the voice's pitch scaling lands on hz
pub(crate) fn voice_input_hz(hz: f32, v: &Voice) -> f32 {
    REF_HZ * libm::powf(hz / (REF_HZ * v.f0 / 100.0), 100.0 / v.range)
}

// a repeatable random number in -1..1 for draw i of a kind of variation
fn noise(seed: u32, kind: u32, i: u64) -> f32 {
    let mut x = i ^ ((seed as u64) << 32) ^ ((kind as u64) << 56);
    x = x.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    x ^= x >> 29;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 32;
    (x >> 40) as f32 / (1u64 << 23) as f32 - 1.0
}

// a random line through -1..1: a new height every so many ms, eased between
fn smooth_noise(seed: u32, kind: u32, t: f64, every_ms: f32) -> f32 {
    let x = t.max(0.0) / every_ms as f64;
    let k = x as u64;
    let (a, b) = (noise(seed, kind, k), noise(seed, kind, k + 1));
    a + (b - a) * ease((x - k as f64) as f32)
}

// each sung note's detuning and vibrato, drawn by where it falls in the song
fn humanize_tones(tones: &mut [Tone], amount: f32, seed: u32) {
    for t in tones.iter_mut().filter(|t| t.sung) {
        let at = libm::round(t.start) as u64;
        t.key += HUMAN_DETUNE_ST * amount * noise(seed, DETUNE_DRAW, at);
        t.vib = HUMAN_VIBRATO * amount * noise(seed, VIBRATO_DRAW, at);
    }
}

// each syllable after the first lands a little early or late, out of the note or rest beside it;
// the passage's start and end stay on the beat, so a long song never drifts
fn humanize_onsets(tones: &mut [Tone], spans: &[Span], amount: f32, seed: u32) {
    for j in 1..spans.len() {
        if spans[j].syl.is_none() {
            continue;
        }
        let (before, k) = (&spans[j - 1].tones, spans[j].tones.start);
        let len = |r: &Range<usize>| (tones[r.end - 1].end - tones[r.start].start) as f32;
        let room = HUMAN_ONSET_ROOM * len(before).min(len(&spans[j].tones));
        let shift =
            (HUMAN_ONSET_MS * amount * noise(seed, ONSET_DRAW, libm::round(tones[k].start) as u64))
                .clamp(-room, room) as f64;
        tones[k].start += shift;
        tones[k - 1].end += shift;
    }
}

// what full expression makes of the notes
fn shape(tones: &mut [Tone], spans: &[Span], humanize: f32, seed: u32) {
    for span in spans {
        let Some(syl) = &span.syl else {
            continue;
        };
        let syllable = (tones[span.tones.start].start, tones[span.tones.end - 1].end);
        let effort = if syl.function || syl.phones[syl.nucleus].stress == 0 {
            WEAK_EFFORT
        } else {
            STRESS_EFFORT
        };
        for k in span.tones.clone() {
            let interval = if k > 0 && tones[k - 1].sung {
                tones[k].key - tones[k - 1].key
            } else {
                0.0
            };
            let leap = ((interval.abs() - STEP_ST) / (LEAP_ST - STEP_ST)).clamp(0.0, 1.0);
            let at = libm::round(tones[k].start) as u64;
            let chance = |draw: u32| humanize * noise(seed, draw, at);
            // detuned, a repeated note is a little off the one before
            let mut approach = match libm::roundf(interval) {
                x if x > 0.0 => APPROACH_ST,
                x if x < 0.0 => APPROACH_FALL_ST,
                _ => APPROACH_REPEAT_ST,
            };
            if k > span.tones.start {
                approach *= APPROACH_HOLD;
            }
            tones[k].shape = Shape {
                effort: effort + CHANCE_EFFORT * chance(EFFORT_DRAW),
                syllable,
                glide: lerp(STEP_GLIDE, LEAP_GLIDE, leap),
                lag: LAG_MS
                    * (lerp(LAG_OF_STEP, LAG_OF_LEAP, leap) + HUMAN_LAG * chance(LAG_DRAW))
                        .max(0.0),
                scoop: 1.0 + HUMAN_SCOOP * chance(SCOOP_DRAW),
                approach: approach * (1.0 + HUMAN_APPROACH * chance(APPROACH_DRAW)).max(0.0),
                ..Shape::default()
            };
        }
    }
    for phrase in phrases(tones, spans) {
        let time = (tones[phrase.start].start, tones[phrase.end - 1].end);
        let middle = tones[phrase.clone()].iter().map(|t| t.key).sum::<f32>() / phrase.len() as f32;
        for tone in &mut tones[phrase] {
            let height = HEIGHT_EFFORT * (tone.key - middle);
            tone.shape.effort += height.clamp(-HEIGHT_EFFORT_MAX, HEIGHT_EFFORT_MAX);
            tone.shape.phrase = time;
        }
    }
}

// the tones of each phrase: it ends at a rest, or after a long syllable once it has gone on for a while
fn phrases(tones: &[Tone], spans: &[Span]) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = Vec::new();
    let mut open = false; // whether the last phrase goes on
    let mut syllables = 0; // in it
    for (j, span) in spans.iter().enumerate() {
        if span.syl.is_none() {
            open = false;
            continue;
        }
        match out.last_mut().filter(|_| open) {
            Some(phrase) => phrase.end = span.tones.end,
            None => {
                out.push(span.tones.clone());
                syllables = 0;
            }
        }
        syllables += 1;
        let start = tones[out[out.len() - 1].start].start;
        let (own, end) = (tones[span.tones.start].start, tones[span.tones.end - 1].end);
        let others = (own - start) / (syllables - 1).max(1) as f64;
        let is_last = end - start >= PHRASE_MIN_MS && end - own >= PHRASE_LAST * others;
        let next_word = spans
            .get(j + 1)
            .and_then(|s| s.syl.as_ref())
            .is_none_or(|s| s.phones[0].word_start);
        open = !(is_last && next_word);
    }
    out
}

// rapped, the passage as an utterance for the speech contour: its words, syllables and stress at the sung
// lengths, a phrase between rests; and the stream index each segment plays as, counting from first_seg
pub(crate) fn rap_utterance(
    spans: &[Span],
    language: Language,
    first_seg: usize,
) -> (Utterance, Vec<usize>) {
    let mut utt = Utterance {
        segs: Vec::new(),
        syls: Vec::new(),
        words: Vec::new(),
        phrases: Vec::new(),
        kind: Kind::Statement,
        language,
    };
    let mut stream: Vec<usize> = Vec::new();
    let mut seg = first_seg;
    let mut phrase_start = 0; // the first word of the phrase being built
    for span in spans {
        let Some(syl) = &span.syl else {
            // the rest's pause plays as a segment of its own, outside the utterance
            seg += 1;
            end_phrase(&mut utt, &mut phrase_start, Boundary::Comma);
            continue;
        };
        let new_word = syl.phones[0].word_start || utt.words.len() == phrase_start;
        if new_word {
            let (n, s) = (utt.segs.len(), utt.syls.len());
            let phrase = utt.phrases.len();
            utt.words.push(Word {
                segs: n..n,
                syls: s..s,
                function: syl.function,
                text: String::new(),
                phrase,
                rate: 1.0,
            });
        }
        let w = utt.words.len() - 1;
        let first = utt.segs.len();
        for (i, p) in syl.phones.iter().enumerate() {
            seg += 1;
            // the release is the voice dying away after the phrase, as in speech
            if matches!(p.phone, AXP | IXP) {
                continue;
            }
            let dur_ms = if i == syl.nucleus { span.ms } else { p.ms };
            let s = utt.syls.len();
            utt.segs.push(Seg {
                phone: p.phone,
                stress: p.stress,
                word: w,
                syl: s,
                dur_ms,
                rules: Vec::new(),
                glide: false,
                note: None,
            });
            stream.push(seg - 1);
        }
        let nucleus = Some(first + syl.nucleus).filter(|&n| is_vowel(utt.segs[n].phone));
        let stress = syl.phones[syl.nucleus].stress;
        utt.syls.push(Syl {
            segs: first..utt.segs.len(),
            nucleus,
            stress,
            word: w,
        });
        utt.words[w].segs.end = utt.segs.len();
        utt.words[w].syls.end = utt.syls.len();
    }
    end_phrase(&mut utt, &mut phrase_start, Boundary::Period);
    // the passage's last phrase ends it like a period, after a rest too
    if let Some(last) = utt.phrases.last_mut() {
        last.end = Boundary::Period;
    }
    (utt, stream)
}

// close the phrase begun at word phrase_start, if it has any words
fn end_phrase(utt: &mut Utterance, phrase_start: &mut usize, end: Boundary) {
    if utt.words.len() > *phrase_start {
        utt.phrases.push(Phrase {
            words: *phrase_start..utt.words.len(),
            end,
        });
        *phrase_start = utt.words.len();
    }
}

// a speech contour for rapping, with nothing in it yet
pub(crate) fn rap_contour() -> _f0::Contour {
    let mut contour = _f0::Contour::new();
    contour.accent_max_ms = RAP_ACCENT_MS;
    contour
}

// the notes and the segments played, on the song clock
#[derive(Clone)]
pub(crate) struct Melody {
    tones: Vec<Tone>,
    pub(crate) segs: Vec<(usize, f64, f32, u8)>, // (stream index, start ms, ms, phone) of every phone played
    pub(crate) drawn: Vec<Vec<(f32, f32)>>, // pitch lines drawn by hand, by start: (ms, key) points
    wander_st: f32,                         // how far the pitch wanders (0: not at all)
    seed: u32,
}

impl Melody {
    // the pitch for the synthesizer and the effort, at a (segment, fraction) position
    pub(crate) fn sound_at(&self, seg: usize, frac: f32, v: &Voice, expression: f32) -> (f32, f32) {
        let k = self.segs.partition_point(|s| s.0 < seg);
        let t = match self.segs.get(k) {
            Some(&(s, start, ms, _)) if s == seg => start + (frac * ms) as f64,
            _ => return (REF_HZ, 0.0),
        };
        let hz = match self.key_at(t, expression) {
            Some(key) => voice_input_hz(key_hz(key).clamp(MIN_HZ, MAX_HZ), v),
            None => REF_HZ,
        };
        (hz, self.effort_at(t, expression))
    }

    // the tone whose pitch sounds at t: in a rest, the note after it (its consonants come ahead of the beat),
    // else the note before it
    fn tone_at(&self, t: f64) -> Option<usize> {
        let k = self
            .tones
            .partition_point(|n| n.start <= t)
            .saturating_sub(1);
        let sung = |i: usize| self.tones.get(i).is_some_and(|n| n.sung);
        if sung(k) {
            return Some(k);
        }
        if sung(k + 1) {
            return Some(k + 1);
        }
        k.checked_sub(1).filter(|&i| sung(i))
    }

    // whether a note is sung at t
    pub(crate) fn is_sung_at(&self, t: f64) -> bool {
        let k = self.tones.partition_point(|n| n.start <= t);
        k.checked_sub(1)
            .is_some_and(|k| self.tones[k].sung && t < self.tones[k].end)
    }

    // the pitch of a line drawn by hand, where one is
    pub(crate) fn drawn_at(&self, t: f64) -> Option<f32> {
        let line = &self.drawn[self
            .drawn
            .partition_point(|l| l[0].0 as f64 <= t)
            .checked_sub(1)?];
        // the first point is at or before t
        let k = line.partition_point(|p| p.0 as f64 <= t);
        if k == line.len() {
            return line.last().filter(|p| p.0 as f64 == t).map(|p| p.1);
        }
        let ((t0, k0), (t1, k1)) = (line[k - 1], line[k]);
        Some(k0 + (k1 - k0) * ((t - t0 as f64) / (t1 - t0) as f64) as f32)
    }

    // the pitch at t, as a MIDI key. a drawn line is sung as it is, with nothing added
    pub(crate) fn key_at(&self, t: f64, expression: f32) -> Option<f32> {
        if let Some(key) = self.drawn_at(t) {
            return Some(key);
        }
        let k = self.tone_at(t)?;
        let tone = &self.tones[k];
        let age = (t - tone.start) as f32; // below 0 for the consonants ahead of the beat
        let left = (tone.end - t) as f32;
        let mut key = tone.key + self.wander(t);

        // INTO THE NOTE
        match self.sung_before(k) {
            Some(p) => {
                let interval = tone.key - p.key;
                let glide = Glide::new(p, tone, expression);
                key -= interval * (1.0 - glide.way(-age));
                key += bend(interval) * bump((age - glide.lag) / OVERSHOOT_MS);
                key -= expression * approach(p, tone, age);
            }
            None => {
                let scoop = lerp(1.0, tone.shape.scoop, expression).max(0.1);
                key -= SCOOP_ST * scoop * (1.0 - ease(age / (SCOOP_MS * scoop)));
            }
        }

        // OUT OF IT
        match self.sung_after(k) {
            Some(n) => {
                let interval = n.key - tone.key;
                let glide = Glide::new(tone, n, expression);
                key += interval * glide.way(left);
                key -= bend(interval) * bump((left + glide.lag - glide.ms) / PREP_MS);
                key -= expression * approach(tone, n, -left);
            }
            None => key -= fall(left, tone.ms()),
        }
        key += expression * (self.drift(t) - self.consonant_dip(t));
        Some(key + self.vibrato(k, t, expression))
    }

    // the voice never holds quite still
    fn drift(&self, t: f64) -> f32 {
        let mut st = 0.0;
        for (i, (depth, every_ms)) in DRIFTS.into_iter().enumerate() {
            st += depth * smooth_noise(self.seed, DRIFT_DRAW + i as u32, t, every_ms);
        }
        st
    }

    // how far the consonants around t pull the pitch down
    fn consonant_dip(&self, t: f64) -> f32 {
        let mut deepest = 0.0f32;
        let first_after = self.segs.partition_point(|s| s.1 <= t);
        for &(_, start, ms, phone) in self.segs[..first_after].iter().rev() {
            let past = (t - start) as f32 - ms;
            if past > CONSONANT_DIP_UP_MS {
                break;
            }
            let depth = if !is_voiced(phone) || is_vowel(phone) {
                0.0
            } else if is_obstruent(phone) {
                CONSONANT_DIP_ST
            } else {
                SOFT_DIP_ST
            };
            let down = ease((t - start) as f32 / ms.max(1.0));
            deepest = deepest.max(depth * down * (1.0 - ease(past / CONSONANT_DIP_UP_MS)));
        }
        deepest
    }

    fn sung_before(&self, k: usize) -> Option<&Tone> {
        k.checked_sub(1).map(|i| &self.tones[i]).filter(|p| p.sung)
    }
    fn sung_after(&self, k: usize) -> Option<&Tone> {
        self.tones.get(k + 1).filter(|n| n.sung)
    }

    // tone k's vibrato at t, in semitones
    fn vibrato(&self, k: usize, t: f64, expression: f32) -> f32 {
        let tone = &self.tones[k];
        let out = self.sung_after(k).map_or(0.0, |n| {
            let glide = Glide::new(tone, n, expression);
            glide.ms - glide.lag
        });
        let long = ease((tone.ms() - VIBRATO_FROM_MS) / (VIBRATO_FULL_MS - VIBRATO_FROM_MS));
        let long_delay = (LONG_DELAY_SHARE * tone.ms()).clamp(LONG_DELAY_MS.0, LONG_DELAY_MS.1);
        let depth = lerp(VIBRATO_ST, LONG_VIBRATO_ST * long, expression).max(0.0);
        let delay = lerp(VIBRATO_DELAY_MS, long_delay, expression);
        let rise = lerp(VIBRATO_RISE_MS, LONG_RISE_MS, expression);

        let age = (t - tone.start) as f32 - delay;
        let left = (tone.end - t) as f32 - out;
        if age <= 0.0 || left <= 0.0 {
            return 0.0;
        }
        let shape = (age / rise).min(1.0) * (left / VIBRATO_FADE_MS).min(1.0);
        let hz = VIBRATO_HZ * (1.0 + tone.vib / 3.0);
        let uneven = |draw: u32| expression * smooth_noise(self.seed, draw, t, VIBRATO_UNEVEN_MS);
        let phase =
            2.0 * PI * hz * age / 1000.0 + 2.0 * PI * VIBRATO_UNEVEN * uneven(VIBRATO_TIME_DRAW);
        let depth =
            depth * (1.0 + tone.vib) * (1.0 + VIBRATO_UNEVEN_DEPTH * uneven(VIBRATO_DEPTH_DRAW));
        depth * shape * libm::sinf(phase)
    }

    // how hard the voice is pressed at t, 0 in the middle
    fn effort_at(&self, t: f64, expression: f32) -> f32 {
        let Some(k) = self.tone_at(t).filter(|_| expression != 0.0) else {
            return 0.0;
        };
        let tone = &self.tones[k];
        let before = self
            .sung_before(k)
            .map_or(tone.shape.effort, |p| p.shape.effort);
        let own = lerp(
            before,
            tone.shape.effort,
            ease((t - tone.start) as f32 / EFFORT_EASE_MS),
        );
        let vibrato = VIBRATO_EFFORT * self.vibrato(k, t, expression);
        expression
            * (phrase_effort(t, tone.shape.phrase)
                + syllable_effort(t, tone.shape.syllable)
                + own
                + vibrato)
    }

    // the slow wander at t
    fn wander(&self, t: f64) -> f32 {
        if self.wander_st == 0.0 {
            return 0.0;
        }
        self.wander_st * smooth_noise(self.seed, WANDER_DRAW, t, HUMAN_WANDER_MS)
    }

    // drop what is older than the previous passage: the synth is never more than a phone or two behind
    fn drop_before(&mut self, seg: usize, t: f64) {
        self.segs.drain(..self.segs.partition_point(|s| s.0 < seg));
        self.tones
            .drain(..self.tones.partition_point(|n| n.end < t));
    }
}

// how far a line of song has come: the song clock against what the synthesizer was given
pub(crate) struct Stream {
    pub(crate) clock: f64, // ms of song so far
    played: i64,           // samples given to the synthesizer, less what it left out
    next_seg: usize,       // stream index for the next phone
}

// one phone for the synthesizer
pub(crate) struct Load {
    pub(crate) phone: u8,
    next: u8,           // the phone after it in its syllable, SIL if none
    pub(crate) ms: i32, // 0 or less: no room for it, so it isn't played
    stressed: bool,
    word_start: bool,
    pub(crate) seg: usize, // stream index
    pub(crate) start: f64, // ms on the song clock
}

impl Stream {
    pub(crate) fn new() -> Stream {
        Stream {
            clock: 0.0,
            played: 0,
            next_seg: 0,
        }
    }

    // whole ms that bring the playback up to the clock: what rounding and the synthesizer's left-out samples cost
    fn ms_until_clock(&mut self, synth: &mut _synth::engine) -> i32 {
        self.played -= synth.take_lost_samples() as i64;
        let behind = self.clock * SAMPLES_PER_MS - self.played as f64;
        libm::round(behind / SAMPLES_PER_MS) as i32
    }

    // every phone takes a stream index, played or not, so rap_utterance can count them out ahead
    fn load(&mut self, phone: u8, next: u8, ms: i32, stressed: bool, word_start: bool) -> Load {
        let load = Load {
            phone,
            next,
            ms,
            stressed,
            word_start,
            seg: self.next_seg,
            start: self.played as f64 / SAMPLES_PER_MS,
        };
        self.next_seg += 1;
        // the synthesizer's own ms to samples
        if ms > 0 {
            self.played += (ms as f32 * m_sr as f32 / 1000.0) as i64;
        }
        load
    }

    // a piece of the pause and silence that play out the end
    pub(crate) fn flush(&mut self, phone: u8) -> Load {
        self.clock += FLUSH_MS as f64;
        self.load(phone, SIL, FLUSH_MS as i32, false, true)
    }
}

impl Load {
    // hand it to the synthesizer; false if that gives nothing to play yet
    pub(crate) fn start(&self, synth: &mut _synth::engine) -> bool {
        if self.next != SIL {
            synth.look_ahead(self.next);
        }
        self.ms > 0
            && synth.load(
                self.phone,
                self.ms,
                self.stressed,
                self.seg,
                self.word_start,
            )
    }
}

// a phone of a passage whose load is still to come
struct Due {
    phone: u8,
    next: u8,
    ms: f32,
    held: bool, // a vowel or pause: it ends on the clock, where a consonant keeps its own length
    stressed: bool,
    word_start: bool,
}

// a passage's phones on their way to the synthesizer
pub(crate) struct Passage {
    due: vec::IntoIter<Due>,
}

impl Passage {
    pub(crate) fn new(spans: Vec<Span>) -> Passage {
        let mut due = Vec::new();
        for span in spans {
            let Some(syl) = span.syl else {
                due.push(Due {
                    phone: PAU,
                    next: SIL,
                    ms: span.ms,
                    held: true,
                    stressed: false,
                    word_start: true,
                });
                continue;
            };
            for (i, p) in syl.phones.iter().enumerate() {
                let held = i == syl.nucleus;
                due.push(Due {
                    phone: p.phone,
                    next: syl.phones.get(i + 1).map_or(SIL, |n| n.phone),
                    ms: if held { span.ms } else { p.ms },
                    held,
                    // every sung vowel carries a note, so none is unstressed ("i" is the pronoun to the dictionary)
                    stressed: p.stress != 0 || held,
                    word_start: p.word_start,
                });
            }
        }
        Passage {
            due: due.into_iter(),
        }
    }

    // the next load; start it before asking for another, as its length may depend on what the synthesizer left out
    pub(crate) fn next(&mut self, stream: &mut Stream, synth: &mut _synth::engine) -> Option<Load> {
        let due = self.due.next()?;
        stream.clock += due.ms as f64;
        let ms = if due.held {
            stream.ms_until_clock(synth)
        } else {
            libm::roundf(due.ms) as i32
        };
        Some(stream.load(due.phone, due.next, ms, due.stressed, due.word_start))
    }
}

// a synthesizer set up for sung vowels
pub(crate) fn singing_engine() -> _synth::engine {
    let mut synth = _synth::engine::new();
    synth.vowel_glide_ms = Some(DIPHTHONG_GLIDE_MS);
    synth.vowel_bw_scale = VOWEL_BW_SCALE;
    synth.vowel_min_b2 = VOWEL_MIN_B2;
    synth.set_f1_over_f0(F1_OVER_F0);
    synth.set_high_note_ease(EASE_FROM_HZ, EASE_DB_PER_OCT);
    // a sung line runs legato from vowel to vowel
    synth.word_catch = false;
    synth
}

// a passage's melody and what its spans sing, from start ms on
pub(crate) fn arrange(
    notes: &[Note],
    reader: &mut Reader,
    start: f64,
    humanize: f32,
    seed: u32,
) -> (Melody, Vec<Span>) {
    let (mut tones, mut spans) = lay_out(pieces(notes, reader), start);
    humanize_tones(&mut tones, humanize, seed);
    humanize_onsets(&mut tones, &spans, humanize, seed);
    shape(&mut tones, &spans, humanize, seed);
    if reader.language == Language::Spanish {
        adapt_across_notes(&mut spans);
    }
    lead_into_trills(&mut spans);
    add_releases(&mut spans);
    fit(&mut spans, &tones);
    split_trills(&mut spans);
    // a passage ends in a rest, so the next one starts fresh
    let end = tones.last().map_or(start, |n| n.end);
    tones.push(Tone {
        start: end,
        end,
        ..Tone::default()
    });
    (
        Melody {
            tones,
            segs: Vec::new(),
            drawn: Vec::new(),
            wander_st: HUMAN_WANDER_ST * humanize,
            seed,
        },
        spans,
    )
}

/// Sings notes with the same voices as [`Speaker`](crate::Speaker), or raps them with the pitch of speech.
pub struct Singer {
    /// Send each phone's plan to [`SpeechSink::trace`](crate::SpeechSink::trace).
    pub trace: bool,
    /// [`Style::Sing`] (the default) or [`Style::Rap`].
    pub style: Style,
    /// How much the timing and pitch drift like a person's: 0 exactly as written, 1 natural (the default).
    pub humanize: f32,
    /// How much the voice swells, leans on words and shapes each note like a singer's: 0 not at all, with every
    /// note sung the same way, 1 natural (the default).
    pub expression: f32,
    /// Which take: the same seed always drifts the same way.
    pub seed: u32,
    synth: _synth::engine,
    /// Where the synthesis loop spent its cycles. Measurement-only; absent unless `dsp-counters`.
    #[cfg(feature = "dsp-counters")]
    pub counters: crate::_counters::DspCounters,
    melody: Melody,
    contour: _f0::Contour, // the pitch when rapped
    pub(crate) reader: Reader,
    stream: Stream,
    prev_seg: usize, // stream index and clock where the previous passage starts
    prev_ms: f64,
    f0: f32, // the pitch the synthesizer read at its last frame
}

impl Default for Singer {
    fn default() -> Singer {
        Singer::new()
    }
}

impl core::fmt::Debug for Singer {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Singer")
            .field("trace", &self.trace)
            .field("style", &self.style)
            .field("humanize", &self.humanize)
            .field("expression", &self.expression)
            .field("seed", &self.seed)
            .finish_non_exhaustive()
    }
}

impl Singer {
    /// A singer with the default voice, singing, with `humanize` and `expression` at 1.
    pub fn new() -> Singer {
        Singer {
            synth: singing_engine(),
            #[cfg(feature = "dsp-counters")]
            counters: crate::_counters::DspCounters::default(),
            trace: false,
            style: Style::Sing,
            humanize: 1.0,
            expression: 1.0,
            seed: 1,
            melody: Melody {
                tones: Vec::new(),
                segs: Vec::new(),
                drawn: Vec::new(),
                wander_st: 0.0,
                seed: 1,
            },
            contour: rap_contour(),
            reader: Reader::new(),
            stream: Stream::new(),
            prev_seg: 0,
            prev_ms: 0.0,
            f0: REF_HZ,
        }
    }

    /// Sing with this voice: one of [`VOICES`](crate::VOICES), or a copy of one with its fields changed.
    pub fn set_voice(&mut self, v: Voice) {
        self.synth.set_voice(v);
    }

    /// Read the lyrics in this language, from the next [`sing`](Self::sing), [`plan`](Self::plan) or
    /// [`syllables`](Self::syllables) on. In Spanish, words sharing a note run together where their vowels meet:
    /// "te amo" is two syllables.
    pub fn set_language(&mut self, language: Language) {
        self.reader.language = language;
    }

    /// Whisper: breath takes the place of the voicing.
    pub fn set_whisper(&mut self, on: bool) {
        self.synth.whisper = on;
    }

    /// How many syllables a lyric has, which is how many notes it can be spread over.
    pub fn syllables(&mut self, lyric: &str) -> usize {
        self.reader.syllables(lyric).len()
    }

    /// Sing a passage of notes into `out`. Passages run on into each other: call [`finish`](Self::finish) after
    /// the last, or its end is cut off.
    pub async fn sing<O: SpeechSink>(
        &mut self,
        notes: &[Note<'_>],
        out: &mut O,
    ) -> Result<(), O::Error> {
        self.melody.drop_before(self.prev_seg, self.prev_ms);
        (self.prev_seg, self.prev_ms) = (self.stream.next_seg, self.stream.clock);

        let (passage, spans) = arrange(
            notes,
            &mut self.reader,
            self.stream.clock,
            self.humanize,
            self.seed,
        );
        self.melody.tones.extend(passage.tones);
        (self.melody.wander_st, self.melody.seed) = (passage.wander_st, passage.seed);
        if self.style == Style::Rap {
            let (utt, stream) = rap_utterance(&spans, self.reader.language, self.stream.next_seg);
            self.contour.add_utterance(&utt, &stream);
        }

        let mut passage = Passage::new(spans);
        while let Some(load) = passage.next(&mut self.stream, &mut self.synth) {
            self.play(out, load).await?;
        }
        Ok(())
    }

    /// Play out the end of the song.
    pub async fn finish<O: SpeechSink>(&mut self, out: &mut O) -> Result<(), O::Error> {
        let mut first = true;
        while self.synth.is_not_last() {
            let load = self.stream.flush(if first { PAU } else { SIL });
            self.play(out, load).await?;
            first = false;
        }
        Ok(())
    }

    async fn play<O: SpeechSink>(&mut self, out: &mut O, load: Load) -> Result<(), O::Error> {
        if load.ms > 0 {
            self.melody
                .segs
                .push((load.seg, load.start, load.ms as f32, load.phone));
            if self.trace {
                out.trace(&format!(
                    "TRACE {} {} seg={} dur={} at={:.0}",
                    load.phone, load.stressed as u8, load.seg, load.ms, load.start
                ));
            }
        }
        if load.start(&mut self.synth) {
            let v = self.synth.voice();
            let (melody, contour) = (&self.melody, &self.contour);
            match self.style {
                Style::Sing => {
                    let x = self.expression;
                    run_synth(
                        &mut self.synth,
                        out,
                        &mut self.f0,
                        |s, f| melody.sound_at(s, f, &v, x),
                        #[cfg(feature = "dsp-counters")]
                        &mut self.counters,
                    )
                    .await?
                }
                Style::Rap => {
                    run_synth(
                        &mut self.synth,
                        out,
                        &mut self.f0,
                        |s, f| (contour.hz_at(s, f), 0.0),
                        #[cfg(feature = "dsp-counters")]
                        &mut self.counters,
                    )
                    .await?
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(key: u8, ms: f32, lyric: &str) -> Note<'_> {
        Note { key, ms, lyric }
    }

    #[test]
    fn a_score_reads_notes_and_rests() {
        let n = parse_score("r:400 55:340:happy 55:110:-").unwrap();
        let read: Vec<(u8, f32, &str)> = n.iter().map(|x| (x.key, x.ms, x.lyric)).collect();
        assert_eq!(
            read,
            [(0, 400.0, ""), (55, 340.0, "happy"), (55, 110.0, "-")]
        );
    }

    #[test]
    fn a_score_rejects_a_note_without_a_lyric_or_a_key_past_127() {
        assert!(parse_score("60:300").is_err());
        assert!(parse_score("128:300:la").is_err());
    }

    #[test]
    fn a_word_with_more_syllables_than_notes_splits_the_last_note() {
        let p = pieces(&[note(60, 600.0, "happy")], &mut Reader::new());
        assert_eq!(p.len(), 2);
        for x in &p {
            assert!(matches!(x.part, Part::Sing(_)) && x.ms == 300.0);
        }
    }

    #[test]
    fn syllables_are_counted() {
        let mut singer = Singer::new();
        let counts =
            ["star", "twinkle", "beautiful", "hmm", "42", ""].map(|lyric| singer.syllables(lyric));
        assert_eq!(counts, [1, 2, 3, 1, 3, 0]);
    }

    fn spanish_reader() -> Reader {
        Reader {
            language: Language::Spanish,
            ..Reader::new()
        }
    }

    // the phones of each sung span once these notes are laid out in Spanish
    fn spanish_phones(notes: &[Note]) -> Vec<Vec<u8>> {
        let (_, spans) = arrange(notes, &mut spanish_reader(), 0.0, 0.0, 1);
        spans
            .iter()
            .filter_map(|s| s.syl.as_ref())
            .map(|s| s.phones.iter().map(|p| p.phone).collect())
            .collect()
    }

    #[test]
    fn spanish_syllables_are_counted() {
        let mut singer = Singer::new();
        singer.set_language(Language::Spanish);
        let cases = [
            ("corazón", 3),
            ("niña", 2),
            ("nin\u{303}a", 2),
            ("guitarra", 3),
            ("ciudad", 2),
            ("día", 2),
            ("mmm", 1),
            ("42", 4),
            ("", 0),
            ("...", 0),
        ];
        for (lyric, count) in cases {
            assert_eq!(singer.syllables(lyric), count, "{}", lyric);
        }
        singer.set_language(Language::English);
        assert_eq!(singer.syllables("twinkle"), 2);
    }

    #[test]
    fn spanish_vowels_meet_in_one_syllable_inside_a_lyric() {
        let mut singer = Singer::new();
        singer.set_language(Language::Spanish);
        let cases = [
            ("te amo", 2),
            ("mi alma", 2),
            ("la una", 2),
            ("la alma", 2),
            ("tú y yo", 2),
            ("sí, amo", 3),
            ("los ojos", 3),
            ("voy a", 2),
            ("vamos a amar", 4),
        ];
        for (lyric, count) in cases {
            assert_eq!(singer.syllables(lyric), count, "{}", lyric);
        }
        assert_eq!(singer.syllables("te") + singer.syllables("amo"), 3);
    }

    #[test]
    fn the_more_open_vowel_holds_a_joined_syllable() {
        let held = |lyric: &str| {
            let syl = spanish_reader().syllables(lyric).remove(0);
            (
                syl.phones.iter().map(|p| p.phone).collect::<Vec<u8>>(),
                syl.phones[syl.nucleus].phone,
            )
        };
        assert_eq!(held("te amo"), (vec![TT, E, A], A));
        assert_eq!(held("mi alma"), (vec![M, Y, A, L], A));
        assert_eq!(held("la una"), (vec![L, A, W], A));
        assert_eq!(held("la alma"), (vec![L, A, L], A));
    }

    #[test]
    fn spanish_consonants_listen_to_the_note_before() {
        let barca = |before: &str| {
            spanish_phones(&[note(60, 400.0, before), note(60, 800.0, "barca")])
                .into_iter()
                .rev()
                .nth(1)
                .unwrap()[0]
        };
        assert_eq!([barca("una"), barca("un"), barca("")], [BH, B, B]);
        let un = spanish_phones(&[note(60, 400.0, "un"), note(60, 800.0, "poco")]);
        assert_eq!(un[0], [U, M]);
    }

    #[test]
    fn a_sung_trill_has_as_many_taps_as_fit() {
        let taps = |ms: f32| {
            let phones = spanish_phones(&[note(60, ms, "perro"), note(60, ms, "-")]);
            phones[1].iter().filter(|&&p| p == DX).count()
        };
        assert_eq!([taps(600.0), taps(60.0)], [3, 1]);
        // after a rest it starts with voice
        assert_eq!(
            spanish_phones(&[note(0, 400.0, ""), note(60, 600.0, "rey")])[0][..3],
            [AX, DX, AX]
        );
    }

    #[test]
    fn odd_spanish_lyrics_do_not_stop_the_song() {
        let long = "rrr ".repeat(500);
        for lyric in [
            "?!",
            "...",
            "rr",
            "ñ",
            "\u{1F600}",
            "[[",
            "a",
            "y",
            "o u a e",
            "DNI",
            "1/2",
            "\u{301}",
            &long,
        ] {
            for ms in [0.0, 5.0, 400.0] {
                let notes = [
                    note(60, ms, lyric),
                    note(62, ms, "-"),
                    note(0, ms, ""),
                    note(64, ms, lyric),
                ];
                let (_, spans) = arrange(&notes, &mut spanish_reader(), 0.0, 1.0, 1);
                for span in &spans {
                    let Some(syl) = &span.syl else {
                        continue;
                    };
                    assert!(
                        span.ms >= 0.0
                            && syl.phones.iter().all(|p| p.ms.is_finite() && p.ms >= 0.0),
                        "{}",
                        lyric
                    );
                    assert!(syl.phones.iter().all(|p| p.phone != RR), "{}", lyric);
                }
            }
        }
    }

    #[test]
    fn spanish_vowels_start_on_their_beat() {
        let words = ["el", "perro", "-", "rojo", "-", "te amo", "-"];
        let notes: Vec<Note> = words.iter().map(|w| note(60, 400.0, w)).collect();
        let (melody, spans) = arrange(&notes, &mut spanish_reader(), 0.0, 0.0, 1);
        for (j, span) in spans.iter().enumerate() {
            let own = (melody.tones[span.tones.end - 1].end - melody.tones[span.tones.start].start)
                as f32;
            let syl = span.syl.as_ref().unwrap();
            let onset = if j == 0 {
                total_ms(&syl.phones[..syl.nucleus])
            } else {
                0.0
            };
            let next = spans
                .get(j + 1)
                .and_then(|s| s.syl.as_ref())
                .map_or(0.0, |s| total_ms(&s.phones[..s.nucleus]));
            let all = onset + span.ms + total_ms(&syl.phones[syl.nucleus + 1..]) + next;
            assert!(
                (all - own).abs() < 0.01,
                "syllable {} takes {} of {} ms",
                j,
                all,
                own
            );
        }
    }

    #[test]
    fn a_hold_past_the_last_syllable_carries_the_vowel() {
        let p = pieces(
            &[
                note(60, 300.0, "go"),
                note(62, 300.0, "-"),
                note(64, 300.0, ""),
            ],
            &mut Reader::new(),
        );
        assert!(matches!(p[0].part, Part::Sing(_)));
        assert!(matches!(p[1].part, Part::Hold));
        assert!(matches!(p[2].part, Part::Rest));
        let (tones, spans) = lay_out(p, 0.0);
        assert_eq!(
            spans[0].tones,
            0..2,
            "the held note is part of the syllable"
        );
        assert!(tones[1].sung && !tones[2].sung);
    }

    #[test]
    fn a_rapped_passage_is_spoken_with_early_accents() {
        // rest, farmer (over two notes), dog, rest: one phrase of two content words, ending in a fall,
        // each accent peaking within RAP_ACCENT_MS of its long vowel's start
        let notes = [
            note(0, 300.0, ""),
            note(55, 1000.0, "farmer"),
            note(57, 500.0, "-"),
            note(60, 1000.0, "dog"),
            note(0, 300.0, ""),
        ];
        let (tones, mut spans) = lay_out(pieces(&notes, &mut Reader::new()), 0.0);
        add_releases(&mut spans);
        fit(&mut spans, &tones);
        let (utt, stream) = rap_utterance(&spans, Language::English, 0);
        assert_eq!(utt.words.len(), 2);
        assert_eq!(utt.phrases.len(), 1);
        assert!(utt.phrases[0].end == Boundary::Period);
        assert!(stream.len() == utt.segs.len() && stream.windows(2).all(|w| w[0] < w[1]));
        let mut contour = rap_contour();
        contour.add_utterance(&utt, &stream);
        let mut accents = 0;
        for (i, seg) in utt.segs.iter().enumerate() {
            for t in contour
                .targets_of(stream[i])
                .filter(|t| t.kind == _f0::TargetKind::Accent)
            {
                assert!(
                    t.frac * seg.dur_ms <= RAP_ACCENT_MS + 0.01,
                    "peak {} ms in",
                    t.frac * seg.dur_ms
                );
                accents += 1;
            }
        }
        assert_eq!(accents, 2);
    }

    #[test]
    fn a_short_note_falls_less_before_a_rest() {
        // a long note falls FALL_ST over its last FALL_MS; one of 250 ms over its last 30%, as far in proportion
        let at = |note_ms: f64, left: f64| {
            let tones = vec![
                Tone {
                    start: 0.0,
                    end: note_ms,
                    key: 60.0,
                    sung: true,
                    ..Tone::default()
                },
                Tone {
                    start: note_ms,
                    end: note_ms + 300.0,
                    key: 60.0,
                    ..Tone::default()
                },
            ];
            let m = Melody {
                tones,
                segs: Vec::new(),
                drawn: Vec::new(),
                wander_st: 0.0,
                seed: 0,
            };
            60.0 - m.key_at(note_ms - left, 0.0).unwrap()
        };
        assert!(
            (at(1000.0, 0.0) - FALL_ST).abs() < 0.01,
            "falls {} st",
            at(1000.0, 0.0)
        );
        assert!(
            (at(250.0, 0.0) - FALL_ST * 0.5).abs() < 0.01,
            "falls {} st",
            at(250.0, 0.0)
        );
        assert!(
            at(250.0, 76.0).abs() < 0.01,
            "already {} st down",
            at(250.0, 76.0)
        );
    }

    // a passage laid out: rest, sat, on, mats, a long hum, rest
    fn laid_out() -> (Vec<Tone>, Vec<Span>) {
        let notes = [
            note(0, 300.0, ""),
            note(55, 600.0, "sat"),
            note(57, 400.0, "on"),
            note(59, 800.0, "mats"),
            note(60, 900.0, "hum"),
            note(0, 300.0, ""),
        ];
        lay_out(pieces(&notes, &mut Reader::new()), 0.0)
    }

    #[test]
    fn humanized_syllables_land_near_their_beat() {
        let (mut tones, spans) = laid_out();
        let grid: Vec<(f64, f64)> = tones.iter().map(|t| (t.start, t.end)).collect();
        humanize_onsets(&mut tones, &spans, 1.0, 7);
        let mut moved = 0;
        for (t, &(start, end)) in tones.iter().zip(&grid) {
            assert!(
                (t.start - start).abs() <= HUMAN_ONSET_MS as f64 && t.end > t.start,
                "{} for {}",
                t.start,
                start
            );
            assert!((t.end - end).abs() <= HUMAN_ONSET_MS as f64);
            if t.start != start {
                moved += 1;
            }
        }
        assert!(moved > 0, "nothing moved");
        // the passage starts and ends on the beat
        assert_eq!(
            (tones[0].start, tones[tones.len() - 1].end),
            (grid[0].0, grid[grid.len() - 1].1)
        );
    }

    #[test]
    fn a_humanized_note_lands_near_its_key() {
        let (mut tones, _) = laid_out();
        let keys: Vec<f32> = tones.iter().map(|t| t.key).collect();
        humanize_tones(&mut tones, 1.0, 7);
        let off: Vec<f32> = tones.iter().zip(&keys).map(|(t, k)| t.key - k).collect();
        assert!(
            off.iter().all(|d| d.abs() <= HUMAN_DETUNE_ST) && off.iter().any(|d| *d != 0.0),
            "{:?}",
            off
        );
        // and wanders no further than HUMAN_WANDER_ST
        let m = Melody {
            tones,
            segs: Vec::new(),
            drawn: Vec::new(),
            wander_st: HUMAN_WANDER_ST,
            seed: 7,
        };
        let w: Vec<f32> = (0..300).map(|i| m.wander(i as f64 * 10.0)).collect();
        assert!(
            w.iter().all(|x| x.abs() <= HUMAN_WANDER_ST)
                && w.iter().any(|x| x.abs() > HUMAN_WANDER_ST / 4.0)
        );
    }

    // the melody of these notes, after and before a rest, with no chance in it
    fn melody_of(notes: &[Note]) -> Melody {
        let mut all = vec![note(0, 300.0, "")];
        all.extend_from_slice(notes);
        all.push(note(0, 300.0, ""));
        arrange(&all, &mut Reader::new(), 0.0, 0.0, 1).0
    }

    // how far f goes between two times
    fn range(from: f64, to: f64, f: impl Fn(f64) -> f32) -> f32 {
        let (mut lo, mut hi) = (f32::MAX, f32::MIN);
        for k in 0..=((to - from) / 5.0) as usize {
            let v = f(from + k as f64 * 5.0);
            (lo, hi) = (lo.min(v), hi.max(v));
        }
        hi - lo
    }

    #[test]
    fn no_expression_is_no_effort() {
        let m = melody_of(&[note(60, 1500.0, "la"), note(64, 400.0, "the")]);
        for t in 0..2500 {
            assert_eq!(m.effort_at(t as f64, 0.0), 0.0);
        }
    }

    #[test]
    fn a_phrase_builds_and_relaxes() {
        let m = melody_of(&[note(60, 500.0, "la"); 8]);
        let at = |k: usize| m.effort_at(300.0 + 500.0 * k as f64 + 60.0, 1.0);
        assert!(
            at(4) > at(0) + 0.4 && at(4) > at(7) + 0.3,
            "{} {} {}",
            at(0),
            at(4),
            at(7)
        );
    }

    #[test]
    fn a_long_note_ends_a_phrase_without_a_rest() {
        let line = [
            note(60, 500.0, "la"),
            note(60, 500.0, "la"),
            note(60, 500.0, "la"),
            note(60, 500.0, "la"),
            note(60, 1000.0, "la"),
        ];
        let m = melody_of(&[line, line].concat());
        assert_eq!(m.tones[1].shape.phrase, (300.0, 3300.0));
        assert_eq!(m.tones[6].shape.phrase, (3300.0, 6300.0));
    }

    #[test]
    fn high_notes_and_strong_words_take_more_effort() {
        let m = melody_of(&[
            note(60, 400.0, "dog"),
            note(60, 400.0, "the"),
            note(72, 400.0, "dog"),
        ]);
        let effort = |k: usize| m.tones[k].shape.effort;
        assert!(effort(1) > effort(2) + 0.2 && effort(3) > effort(1) + 0.3);
    }

    #[test]
    fn a_long_note_swells_and_a_short_one_eases_off() {
        let long = melody_of(&[note(60, 2000.0, "la")]);
        let short = melody_of(&[note(60, 300.0, "la")]);
        let at = |m: &Melody, t: f64| m.effort_at(300.0 + t, 1.0);
        assert!(
            at(&long, 900.0) > at(&long, 100.0) + 0.3 && at(&long, 900.0) > at(&long, 1900.0) + 0.3
        );
        assert!(at(&short, 60.0) > at(&short, 250.0) + 0.2);
    }

    #[test]
    fn effort_never_jumps() {
        let m = melody_of(&[
            note(60, 500.0, "dog"),
            note(72, 1500.0, "the"),
            note(55, 300.0, "-"),
            note(64, 900.0, "I"),
            note(60, 1800.0, "owe"),
        ]);
        for t in 300..5300 {
            let step = m.effort_at(t as f64 + 1.0, 1.0) - m.effort_at(t as f64, 1.0);
            assert!(step.abs() < 0.03, "{} at {}", step, t);
        }
    }

    #[test]
    fn expressive_vibrato_is_for_long_notes() {
        let depth = |ms: f32, x: f32| {
            let m = melody_of(&[note(60, ms, "la")]);
            range(300.0 + 0.5 * ms as f64, 300.0 + ms as f64 - 200.0, |t| {
                m.vibrato(1, t, x)
            })
        };
        assert!(depth(900.0, 0.0) > 0.3 && depth(350.0, 1.0) < 0.02);
        assert!(
            depth(2500.0, 1.0) > depth(2500.0, 0.0) + 0.2,
            "{} {}",
            depth(2500.0, 1.0),
            depth(2500.0, 0.0)
        );
    }

    #[test]
    fn vibrato_moves_the_effort() {
        // two near notes of a long swell are half a cycle apart, so it can't be the swell
        let m = melody_of(&[note(60, 3000.0, "la")]);
        let half = 500.0 / VIBRATO_HZ as f64;
        let swing = range(1800.0, 2200.0, |t| {
            m.effort_at(t, 1.0) - (m.effort_at(t - half, 1.0) + m.effort_at(t + half, 1.0)) / 2.0
        });
        assert!(swing > 0.4, "{}", swing);
    }

    #[test]
    fn a_leap_glides_longer_than_a_step() {
        let glide = |to: u8, x: f32| {
            let m = melody_of(&[note(60, 1000.0, "la"), note(to, 450.0, "la")]);
            Glide::new(&m.tones[1], &m.tones[2], x).ms
        };
        assert!(
            glide(62, 1.0) > glide(62, 0.0),
            "{} {}",
            glide(62, 1.0),
            glide(62, 0.0)
        );
        assert!(
            glide(69, 1.0) > glide(62, 1.0) + 50.0,
            "{} {}",
            glide(69, 1.0),
            glide(62, 1.0)
        );
    }

    // the pitch of the note at 300 ms against its key, at t ms into it
    fn off_key(m: &Melody, t: f64, x: f32) -> f32 {
        m.key_at(300.0 + t, x).unwrap() - m.tones[1].key
    }

    #[test]
    fn a_held_note_is_never_still_and_never_out_of_tune() {
        let m = melody_of(&[note(60, 3000.0, "la")]);
        for start in (400..2600).step_by(200) {
            let moves = range(start as f64, start as f64 + 200.0, |t| off_key(&m, t, 1.0));
            assert!(moves > 0.02, "{} st from {}", moves, start);
        }
        let mean = (500..2500).map(|t| off_key(&m, t as f64, 1.0)).sum::<f32>() / 2000.0;
        assert!(mean.abs() < 0.1, "{}", mean);
    }

    #[test]
    fn a_repeated_note_is_sung_into_from_below() {
        let m = melody_of(&[note(60, 500.0, "la"), note(60, 500.0, "dog")]);
        let lowest = |x: f32| {
            (400..600)
                .map(|t| off_key(&m, t as f64, x))
                .fold(f32::MAX, f32::min)
        };
        assert!(
            lowest(0.0) > -0.02 && lowest(1.0) < -0.3,
            "{} {}",
            lowest(0.0),
            lowest(1.0)
        );
    }

    #[test]
    fn a_voiced_consonant_lowers_the_pitch() {
        let mut m = melody_of(&[note(60, 1000.0, "la")]);
        m.segs = vec![
            (0, 300.0, 400.0, AA),
            (1, 700.0, 80.0, Z),
            (2, 780.0, 500.0, AA),
        ];
        let dip = |t: f64| m.consonant_dip(t);
        assert_eq!((dip(650.0), dip(1000.0)), (0.0, 0.0));
        assert!(
            (dip(780.0) - CONSONANT_DIP_ST).abs() < 0.05
                && dip(820.0) > 0.0
                && dip(820.0) < dip(780.0)
        );
    }

    #[test]
    fn vibrato_is_uneven() {
        // the time between its upward crossings, over a long note
        let m = melody_of(&[note(60, 5000.0, "la")]);
        let mut crossings = Vec::new();
        for t in 1800..5000 {
            if m.vibrato(1, t as f64, 1.0) < 0.0 && m.vibrato(1, t as f64 + 1.0, 1.0) >= 0.0 {
                crossings.push(t);
            }
        }
        let cycles: Vec<i32> = crossings.windows(2).map(|w| w[1] - w[0]).collect();
        let (shortest, longest) = (*cycles.iter().min().unwrap(), *cycles.iter().max().unwrap());
        assert!(
            longest - shortest > 8 && shortest > 130 && longest < 240,
            "{:?}",
            cycles
        );
    }

    #[test]
    fn the_pitch_never_jumps() {
        let notes = [
            note(0, 300.0, ""),
            note(60, 500.0, "dog"),
            note(72, 700.0, "the"),
            note(55, 250.0, "-"),
            note(64, 900.0, "I"),
            note(0, 300.0, ""),
        ];
        for seed in 0..20 {
            let m = arrange(&notes, &mut Reader::new(), 0.0, 1.0, seed).0;
            for t in 300..2600 {
                let key = |t: i32| m.key_at(t as f64, 1.0).unwrap();
                assert!(
                    (key(t + 1) - key(t)).abs() < 0.35,
                    "{} st at {} with seed {}",
                    key(t + 1) - key(t),
                    t,
                    seed
                );
            }
        }
    }

    #[test]
    fn consonants_never_take_the_whole_note() {
        let p = pieces(
            &[note(60, 100.0, "strengths"), note(60, 100.0, "")],
            &mut Reader::new(),
        );
        let (tones, mut spans) = lay_out(p, 0.0);
        add_releases(&mut spans);
        fit(&mut spans, &tones);
        assert!(
            spans[0].ms >= 100.0 * (1.0 - MAX_CONSONANT_SHARE) - 0.01,
            "vowel {} ms",
            spans[0].ms
        );
    }

    #[test]
    fn a_passage_gives_every_phone_a_load() {
        let notes = [
            note(0, 300.0, ""),
            note(60, 500.0, "go"),
            note(62, 500.0, "-"),
            note(0, 300.0, ""),
        ];
        let (tones, mut spans) = lay_out(pieces(&notes, &mut Reader::new()), 0.0);
        add_releases(&mut spans);
        fit(&mut spans, &tones);
        let mut stream = Stream::new();
        let mut synth = _synth::engine::new();
        let mut passage = Passage::new(spans);
        let mut phones = Vec::new();
        let mut ms = 0;
        while let Some(load) = passage.next(&mut stream, &mut synth) {
            phones.push(load.phone);
            ms += load.ms;
            load.start(&mut synth);
        }
        assert_eq!(phones, [PAU, G, OW, AXP, PAU]);
        assert!((1599..=1601).contains(&ms), "{} ms", ms);
    }
}
