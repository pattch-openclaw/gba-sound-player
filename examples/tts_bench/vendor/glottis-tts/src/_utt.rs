/*

UTTERANCE STRUCTURE

one sentence of phone tokens from the front end, turned into
segments with their syllable, word, phrase and sentence context

*/
use core::ops::Range;

use crate::_phone::*;
use crate::_utils::PHNIDToPhoneme;
use crate::Language;
use alloc::{string::String, vec, vec::Vec};

// a trill's taps and the short openings between them, about 25 taps a second
const TAP_MS: f32 = 24.0;
const OPENING_MS: f32 = 14.0;
// after a pause the voice starts this long before the first tap, or silence would hide it
pub const TRILL_LEAD_MS: f32 = 32.0;

// phone classes
pub fn is_vowel(p: u8) -> bool {
    matches!(
        p,
        AA | AE
            | AH
            | AO
            | AW
            | AX
            | AXR
            | AY
            | EH
            | ER
            | EY
            | IH
            | IX
            | IY
            | OW
            | OY
            | UH
            | UW
            | AXP
            | IXP
    ) || is_plain_vowel(p)
}
// the Spanish vowels: one quality, however short they are
pub fn is_plain_vowel(p: u8) -> bool {
    matches!(p, A | E | I | O | U)
}
pub fn is_stop(p: u8) -> bool {
    matches!(p, B | D | G | K | P | T | DX | PP | TT | KK)
}
fn is_fricative(p: u8) -> bool {
    matches!(p, CH | DH | F | HH | JH | S | SH | TH | V | Z | ZH)
}
pub fn is_voiced(p: u8) -> bool {
    is_vowel(p)
        || matches!(
            p,
            B | BH
                | D
                | DH
                | G
                | GH
                | JH
                | L
                | LX
                | M
                | N
                | NG
                | R
                | RX
                | V
                | W
                | Y
                | Z
                | ZH
                | DX
                | RR
        )
}
pub fn is_obstruent(p: u8) -> bool {
    is_stop(p) || is_fricative(p)
}
pub fn is_sonorant(p: u8) -> bool {
    is_vowel(p) || matches!(p, BH | GH | L | LX | M | N | NG | R | RX | W | Y)
}

// the glide a vowel ends on: w after ow uw aw, y after iy ey ay oy
fn offglide(p: u8) -> Option<u8> {
    match p {
        OW | UW | AW => Some(W),
        IY | EY | AY | OY => Some(Y),
        _ => None,
    }
}

// legal word onsets, used to split consonants between syllables
fn is_legal_onset(cluster: &[u8]) -> bool {
    match cluster {
        [] => true,
        [x] => !is_vowel(*x) && !matches!(*x, LX | NG | RX), // not lx, ng, rx
        [S, P | T | K | M | N | L | W | F] => true,
        [P | B | K | G | F, L | R] => true,
        [T | D | TH | SH, R] => true,
        [T | D | K | G | TH, W] => true,
        [P | B | K | G | F | V | M | HH, Y] => true,
        [S, P, L | R | Y] => true,
        [S, T, R] => true,
        [S, K, L | R | W | Y] => true,
        _ => false,
    }
}

// the same for Spanish: no onset starts with s and a consonant ("es-tá"), and any may end in a glide ("prue-ba")
fn is_spanish_onset(cluster: &[u8]) -> bool {
    let consonants = match cluster {
        [rest @ .., W | Y] => rest,
        _ => cluster,
    };
    match consonants {
        [] => true,
        [x] => !is_vowel(*x) && *x != NG,
        [P | PP | B | BH | K | KK | G | GH | F, L | DX] => true,
        [T | TT | D | DH, DX] => true,
        _ => false,
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Boundary {
    Comma,
    Period,
    Question,
    Exclaim,
    Minor,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Statement,
    Exclamation,
    YesNo,
    Wh,
}

pub struct Seg {
    pub phone: u8,                // phone id
    pub stress: u8,               // 0, 1 primary, 2 secondary
    pub word: usize,              // index into Utterance::words
    pub syl: usize,               // index into Utterance::syls
    pub dur_ms: f32,              // set by the duration rules
    pub rules: Vec<&'static str>, // duration rules that fired (for --trace)
    pub glide: bool,              // a w or y put between two vowels
    pub note: Option<f32>,        // a note given in [[ph]]: the pitch input, semitones from REF_HZ
}
pub struct Syl {
    pub segs: Range<usize>,
    pub nucleus: Option<usize>, // None for a word with no vowel
    pub stress: u8,
    pub word: usize,
}
pub struct Word {
    pub segs: Range<usize>,
    pub syls: Range<usize>,
    pub function: bool,
    pub text: String,
    pub phrase: usize,
    pub rate: f32, // speaking rate, set before the durations
}
pub struct Phrase {
    pub words: Range<usize>,
    pub end: Boundary,
}
pub struct Utterance {
    pub segs: Vec<Seg>,
    pub syls: Vec<Syl>,
    pub words: Vec<Word>,
    pub phrases: Vec<Phrase>,
    pub kind: Kind,
    pub language: Language,
}

// a phrase longer than this many syllables gets a minor break, leaving pieces of at least MIN_PIECE_SYL
const MAX_PHRASE_SYL: usize = 14;
const MIN_PIECE_SYL: usize = 5;
// the break goes before one of these words best ...
// not "that" ("say | that they", "picked | that lingo") or "so" ("quite | so much"): they rarely start a new phrase
const BREAK_BEFORE: [&str; 21] = [
    "and", "but", "or", "nor", "yet", "because", "while", "although", "though", "unless",
    "whereas", "until", "if", "when", "whether", "since", "which", "who", "whom", "whose", "where",
];
// never right after one of these: "one hundred | and forty" is one number
const NUMBER_WORDS: [&str; 5] = ["hundred", "thousand", "million", "billion", "trillion"];
// verbs that take the preposition after them: "look | after", "believe | in", "call | upon"
// (a verb in -ed is caught by its ending)
const PREPOSITION_VERBS: [&str; 15] = [
    "go",
    "goes",
    "went",
    "come",
    "comes",
    "came",
    "look",
    "looks",
    "believe",
    "believes",
    "call",
    "calls",
    "put",
    "puts",
    "speculate",
];
// ... else before a preposition
// (not "to", "into" or "onto": they stay with the word before them, "text to speech", "turned into")
const PREPOSITIONS: [&str; 29] = [
    "in", "on", "at", "by", "near", "over", "under", "after", "before", "with", "without", "from",
    "through", "during", "across", "about", "against", "along", "among", "around", "behind",
    "below", "beside", "between", "beyond", "toward", "towards", "upon", "within",
];
const WH_WORDS: [&str; 9] = [
    "who", "what", "when", "where", "why", "how", "which", "whose", "whom",
];

// the same lists for Spanish. not "que" ("tiene | que", "más | que"), "de" or "a"
const SPANISH_BREAK_BEFORE: [&str; 14] = [
    "y", "e", "o", "u", "pero", "sino", "porque", "aunque", "cuando", "mientras", "si", "donde",
    "quien", "quienes",
];
const SPANISH_NUMBER_WORDS: [&str; 10] = [
    "treinta",
    "cuarenta",
    "cincuenta",
    "sesenta",
    "setenta",
    "ochenta",
    "noventa",
    "mil",
    "millón",
    "millones",
];
const SPANISH_PREPOSITIONS: [&str; 15] = [
    "en", "con", "por", "para", "sin", "sobre", "desde", "hasta", "entre", "contra", "hacia",
    "según", "durante", "ante", "como",
];
const SPANISH_QUESTION_WORDS: [&str; 14] = [
    "qué", "quién", "quiénes", "cómo", "cuándo", "cuánto", "cuánta", "cuántos", "cuántas", "cuál",
    "cuáles", "dónde", "adónde", "cuán",
];
// what a question may start with before its question word: "¿Y de dónde ...", "¿Por qué ..."
const BEFORE_QUESTION_WORD: [&str; 16] = [
    "y", "e", "o", "pero", "a", "de", "en", "con", "por", "para", "sin", "sobre", "desde", "hasta",
    "entre", "hacia",
];

impl Utterance {
    #[cfg(test)]
    pub fn build(tokens: &[u8], texts: &[impl AsRef<str>]) -> Utterance {
        Self::build_in(Language::English, tokens, texts)
    }
    pub fn build_in(language: Language, tokens: &[u8], texts: &[impl AsRef<str>]) -> Utterance {
        // texts[i] is the text of the i-th word (one per word boundary token)
        let mut u = Utterance {
            segs: Vec::new(),
            syls: Vec::new(),
            words: Vec::new(),
            phrases: Vec::new(),
            kind: Kind::Statement,
            language,
        };
        let mut phrase_start: usize = 0;
        let mut text_i: usize = 0;
        for &tk in tokens {
            let (pa, pb, sa, sb) = PHNIDToPhoneme(tk);
            match pa {
                CW | FW => {
                    u.close_word();
                    let text = String::from(texts.get(text_i).map_or("", AsRef::as_ref));
                    text_i += 1;
                    let n = u.segs.len();
                    let ns = u.syls.len();
                    u.words.push(Word {
                        segs: n..n,
                        syls: ns..ns,
                        function: pa == FW,
                        text,
                        phrase: u.phrases.len(),
                        rate: 1.0,
                    });
                }
                COMMA | PERIOD | QMARK | BANG => {
                    u.close_word();
                    u.end_phrase(pa, &mut phrase_start);
                }
                SIL => {}
                _ => u.add_phones([(pa, sa), (pb, sb)]),
            }
        }
        u.close_word();
        if u.words.len() > phrase_start {
            u.phrases.push(Phrase {
                words: phrase_start..u.words.len(),
                end: Boundary::Period,
            });
        }
        // the end of the input ends the sentence like a period, after a comma too
        if let Some(last) = u.phrases.last_mut()
            && last.end == Boundary::Comma
        {
            last.end = Boundary::Period;
        }
        u.kind = u.sentence_kind();
        u.break_long_phrases();
        match language {
            Language::English => {
                u.flap();
                u.dark_l();
            }
            Language::Spanish => {
                u.assimilate_n();
                u.soften();
            }
        }
        u
    }
    // a punctuation token: end the phrase begun at phrase_start
    fn end_phrase(&mut self, pa: u8, phrase_start: &mut usize) {
        let end = match pa {
            COMMA => Boundary::Comma,
            PERIOD => Boundary::Period,
            QMARK => Boundary::Question,
            _ => Boundary::Exclaim,
        };
        if self.words.len() > *phrase_start {
            self.phrases.push(Phrase {
                words: *phrase_start..self.words.len(),
                end,
            });
            *phrase_start = self.words.len();
        } else if let Some(last) = self.phrases.last_mut() {
            // punctuation with no words since the last phrase end replaces that end
            last.end = end;
        }
    }
    // add a phone token's (phone, stress) pairs to the last word
    fn add_phones(&mut self, phones: [(u8, u8); 2]) {
        if self
            .words
            .last()
            .is_none_or(|w| w.phrase != self.phrases.len())
        {
            // phones before any word boundary, or after punctuation: start a content word
            let n = self.segs.len();
            let ns = self.syls.len();
            self.words.push(Word {
                segs: n..n,
                syls: ns..ns,
                function: false,
                text: String::new(),
                phrase: self.phrases.len(),
                rate: 1.0,
            });
        }
        let w = self.words.len() - 1;
        for (p, s) in phones {
            if p == SIL {
                continue;
            }
            // insert the w or y a vowel ends on before the next vowel in its word ("follower", "being"),
            // or before an unstressed vowel starting the next word in its phrase ("go away").
            // a stressed vowel there starts with a glottal catch instead
            let first = self.words[w].segs.is_empty();
            let prev = self
                .segs
                .last()
                .filter(|x| {
                    x.word == w
                        || (first
                            && s == 0
                            && x.word + 1 == w
                            && self.words[x.word].phrase == self.words[w].phrase)
                })
                .map(|x| x.phone);
            if is_vowel(p)
                && let Some(g) = prev.and_then(offglide)
            {
                self.segs.push(Seg {
                    phone: g,
                    stress: 0,
                    word: w,
                    syl: 0,
                    dur_ms: 0.0,
                    rules: Vec::new(),
                    glide: true,
                    note: None,
                });
            }
            self.segs.push(Seg {
                phone: p,
                stress: if is_vowel(p) { s } else { 0 },
                word: w,
                syl: 0,
                dur_ms: 0.0,
                rules: Vec::new(),
                glide: false,
                note: None,
            });
            self.words[w].segs.end = self.segs.len();
        }
    }
    fn sentence_kind(&self) -> Kind {
        match self.phrases.last().map(|p| p.end) {
            Some(Boundary::Exclaim) => Kind::Exclamation,
            Some(Boundary::Question) => {
                if self.has_question_word() {
                    Kind::Wh
                } else {
                    Kind::YesNo
                }
            }
            _ => Kind::Statement,
        }
    }
    // a question that asks for more than a yes or no
    fn has_question_word(&self) -> bool {
        match self.language {
            Language::English => {
                let first = self
                    .words
                    .iter()
                    .find(|w| !w.text.is_empty())
                    .map(|w| w.text.to_lowercase())
                    .unwrap_or_default();
                WH_WORDS.contains(&first.as_str())
            }
            // any phrase may ask it: "Hola, ¿cómo estás?", "¿Cómo estás, Juan?"
            Language::Spanish => self.phrases.iter().any(|ph| {
                self.words[ph.words.clone()]
                    .iter()
                    .map(|w| w.text.to_lowercase())
                    .find(|text| !BEFORE_QUESTION_WORD.contains(&text.as_str()))
                    .is_some_and(|text| SPANISH_QUESTION_WORDS.contains(&text.as_str()))
            }),
        }
    }
    fn break_long_phrases(&mut self) {
        let old = core::mem::take(&mut self.phrases);
        for ph in old {
            let pieces = self.pieces(ph.words, ph.end);
            self.phrases.extend(pieces);
        }
        for (k, ph) in self.phrases.iter().enumerate() {
            for w in ph.words.clone() {
                self.words[w].phrase = k;
            }
        }
    }
    fn pieces(&self, words: Range<usize>, end: Boundary) -> Vec<Phrase> {
        // break a phrase too long to say in one go after a content word, before a conjunction or relative word,
        // else a preposition, the nearer the middle the better. never before another function word:
        // that would split a verb from its object ("using | the") or a noun from "of"
        let syls = |r: Range<usize>| -> usize { r.map(|w| self.words[w].syls.len()).sum() };
        let total = syls(words.clone());
        if total <= MAX_PHRASE_SYL {
            return vec![Phrase { words, end }];
        }
        let mut best: Option<(f32, usize)> = None;
        for j in words.start + 1..words.end {
            let left = syls(words.start..j);
            if left < MIN_PIECE_SYL || total - left < MIN_PIECE_SYL || self.words[j - 1].function {
                continue;
            }
            let score = match self.language {
                Language::English => self.break_score(j),
                Language::Spanish => self.spanish_break_score(j),
            };
            let Some(score) = score else { continue };
            let value = score - 2.0 * (left as f32 / total as f32 - 0.5).abs();
            if best.is_none_or(|(v, _)| value > v) {
                best = Some((value, j));
            }
        }
        let Some((_, j)) = best else {
            return vec![Phrase { words, end }];
        };
        let mut out = self.pieces(words.start..j, Boundary::Minor);
        out.extend(self.pieces(j..words.end, end));
        out
    }
    // how good a place for a break is before word j; None for no place at all
    fn break_score(&self, j: usize) -> Option<f32> {
        let text = self.words[j].text.to_lowercase();
        let prev = self.words[j - 1].text.to_lowercase();
        if NUMBER_WORDS.contains(&prev.as_str()) {
            return None;
        }
        if BREAK_BEFORE.contains(&text.as_str()) && !self.joins_modified_words(j) {
            return Some(3.0);
        }
        // not after a verb that takes the preposition ("carried | on", "believe | in"),
        // nor after an adverb ("depends considerably | upon", "is currently | on")
        let bound = prev.ends_with("ed")
            || prev.ends_with("ly")
            || PREPOSITION_VERBS.contains(&prev.as_str());
        if PREPOSITIONS.contains(&text.as_str()) && !bound {
            return Some(2.0);
        }
        None
    }
    fn spanish_break_score(&self, j: usize) -> Option<f32> {
        let text = self.words[j].text.to_lowercase();
        let prev = self.words[j - 1].text.to_lowercase();
        if SPANISH_NUMBER_WORDS.contains(&prev.as_str()) {
            return None;
        }
        if SPANISH_BREAK_BEFORE.contains(&text.as_str()) {
            return Some(3.0);
        }
        // "veinte por ciento" is one number
        let is_percent = self.words.get(j + 1).is_some_and(|w| w.text == "ciento");
        if SPANISH_PREPOSITIONS.contains(&text.as_str()) && !is_percent {
            return Some(2.0);
        }
        None
    }
    // "and" or "or" at word j joins two words after a modifier, likely two adjectives:
    // "a very resilient | and deadly", "a thoroughly handsome | and enjoyable"
    fn joins_modified_words(&self, j: usize) -> bool {
        if j < 2 || !matches!(self.words[j].text.to_lowercase().as_str(), "and" | "or") {
            return false;
        }
        let modifier = self.words[j - 2].text.to_lowercase();
        modifier == "very" || modifier.ends_with("ly")
    }
    fn flap(&mut self) {
        // flap a t or d after a vowel or r when an unstressed vowel follows in its word ("city", "rider"),
        // or when it ends its word and a vowel follows in the same phrase ("got it").
        // keep the closure on a word's first stop, a stop before a stressed vowel,
        // and a t before a word-final syllabic n ("button")
        for i in 1..self.segs.len().saturating_sub(1) {
            let (prev, cur, next) = (&self.segs[i - 1], &self.segs[i], &self.segs[i + 1]);
            if !matches!(cur.phone, T | D)
                || prev.word != cur.word
                || !(is_vowel(prev.phone) || prev.phone == RX)
            {
                continue;
            }
            let w = &self.words[cur.word];
            let flaps = if next.word == cur.word {
                let syllabic_n = matches!(next.phone, AX | IX)
                    && i + 3 == w.segs.end
                    && self.segs[i + 2].phone == N;
                is_vowel(next.phone) && next.stress == 0 && !syllabic_n
            } else {
                is_vowel(next.phone)
                    && self.words[next.word].phrase == w.phrase
                    && self.words[next.word].segs.start == i + 1
            };
            if flaps {
                self.segs[i].phone = DX;
            }
        }
    }
    fn dark_l(&mut self) {
        // a syllabic l is dark, like the l in "feel"; a clear one rings like an extra vowel.
        // syllabic: ax l / ix l with no vowel after it in its word ("example", "bottles")
        for i in 1..self.segs.len() {
            let w = self.segs[i].word;
            if self.segs[i].phone != L
                || !matches!(self.segs[i - 1].phone, AX | IX)
                || self.segs[i - 1].word != w
            {
                continue;
            }
            let vowel_after = self.segs[i + 1..]
                .iter()
                .take_while(|s| s.word == w)
                .any(|s| is_vowel(s.phone));
            if !vowel_after {
                self.segs[i].phone = LX;
            }
        }
    }
    // the phone before segment i, None after a pause
    fn phone_before(&self, i: usize) -> Option<u8> {
        let prev = i.checked_sub(1)?;
        (self.phrase_of_seg(prev) == self.phrase_of_seg(i)).then(|| self.segs[prev].phone)
    }
    fn assimilate_n(&mut self) {
        for i in 1..self.segs.len() {
            if self.phone_before(i) == Some(N) {
                self.segs[i - 1].phone = n_before(self.segs[i].phone);
            }
        }
    }
    fn soften(&mut self) {
        for i in 0..self.segs.len() {
            self.segs[i].phone = softened(self.segs[i].phone, self.phone_before(i));
        }
    }
    // play each trill as taps, as many as fit its length. done last, once lengths and notes are set
    pub fn split_trills(&mut self) {
        if !self.segs.iter().any(|s| s.phone == RR) {
            return;
        }
        let after_pause: Vec<bool> = (0..self.segs.len())
            .map(|i| self.phone_before(i).is_none())
            .collect();
        let mut starts: Vec<usize> = Vec::new(); // where each segment goes, then the new end
        let mut split: Vec<Seg> = Vec::new();
        for (seg, after_pause) in core::mem::take(&mut self.segs).into_iter().zip(after_pause) {
            starts.push(split.len());
            if seg.phone == RR {
                split.extend(trill(&seg, after_pause));
            } else {
                split.push(seg);
            }
        }
        starts.push(split.len());
        self.segs = split;
        for syl in &mut self.syls {
            syl.segs = starts[syl.segs.start]..starts[syl.segs.end];
            syl.nucleus = syl.nucleus.map(|n| starts[n]);
        }
        for word in &mut self.words {
            word.segs = starts[word.segs.start]..starts[word.segs.end];
        }
    }
    fn close_word(&mut self) {
        // split the last word into syllables once it has all its phones.
        // drop a word boundary with no phones after it
        let Some(w) = self.words.len().checked_sub(1) else {
            return;
        };
        if self.words[w].segs.is_empty() {
            self.words.pop();
            return;
        }
        if self.words[w].syls.end > self.words[w].syls.start {
            return;
        }
        let segs = self.words[w].segs.clone();
        let nuclei: Vec<usize> = segs
            .clone()
            .filter(|&i| is_vowel(self.segs[i].phone))
            .collect();
        let first_syl = self.syls.len();
        let is_onset = match self.language {
            Language::English => is_legal_onset,
            Language::Spanish => is_spanish_onset,
        };
        if nuclei.is_empty() {
            self.syls.push(Syl {
                segs: segs.clone(),
                nucleus: None,
                stress: 0,
                word: w,
            });
        } else {
            let mut start = segs.start;
            for (k, &n) in nuclei.iter().enumerate() {
                let end = match nuclei.get(k + 1) {
                    Some(&next) => {
                        // longest legal onset before the next nucleus goes with it
                        let phones: Vec<u8> = (n + 1..next).map(|i| self.segs[i].phone).collect();
                        let split = (0..=phones.len())
                            .find(|&j| is_onset(&phones[j..]))
                            .unwrap_or(phones.len());
                        n + 1 + split
                    }
                    None => segs.end,
                };
                self.syls.push(Syl {
                    segs: start..end,
                    nucleus: Some(n),
                    stress: self.segs[n].stress,
                    word: w,
                });
                start = end;
            }
        }
        for s in first_syl..self.syls.len() {
            for i in self.syls[s].segs.clone() {
                self.segs[i].syl = s;
            }
        }
        self.words[w].syls = first_syl..self.syls.len();
    }
    pub fn is_last_syl_of_phrase(&self, syl: usize) -> bool {
        let w = self.syls[syl].word;
        syl + 1 == self.words[w].syls.end && w + 1 == self.phrases[self.words[w].phrase].words.end
    }
    pub fn phrase_of_seg(&self, seg: usize) -> usize {
        self.words[self.segs[seg].word].phrase
    }

    // the vowel a content word's accent would fall on: its primary stress, else its secondary
    pub fn accent_of(&self, w: usize) -> Option<usize> {
        let word = &self.words[w];
        if word.function {
            return None;
        }
        let syls = &self.syls[word.syls.clone()];
        syls.iter()
            .find(|s| s.stress == 1)
            .or_else(|| syls.iter().find(|s| s.stress == 2))
            .and_then(|s| s.nucleus)
    }

    // the accented vowels of phrase k: every content word's, but a content word right after an accented one
    // goes without, unless it is the phrase's last
    pub fn accented_vowels(&self, k: usize) -> Vec<usize> {
        let words = self.phrases[k].words.clone();
        let last_content = words.clone().rev().find(|&w| self.accent_of(w).is_some());
        let mut accented: Vec<usize> = Vec::new();
        let mut prev_word: Option<usize> = None;
        for w in words {
            let Some(n) = self.accent_of(w) else {
                continue;
            };
            if prev_word.is_some_and(|a| a + 1 == w) && Some(w) != last_content {
                continue;
            }
            prev_word = Some(w);
            accented.push(n);
        }
        accented
    }
}

// a Spanish n is made where the next consonant is, in the next word too: "un café", "un poco"
pub fn n_before(next: u8) -> u8 {
    match next {
        K | KK | G | GH | HH => NG,
        P | PP | B | BH | M => M,
        _ => N,
    }
}

// a Spanish b, d and g close fully only after a pause (None) or a nasal, and d after an l: "un día", "el día"
pub fn softened(phone: u8, before: Option<u8>) -> u8 {
    let soft = match phone {
        B => BH,
        D => DH,
        G => GH,
        _ => return phone,
    };
    let keeps_closure = match before {
        None | Some(M | N | NG) => true,
        Some(L) => soft == DH,
        _ => false,
    };
    if keeps_closure { phone } else { soft }
}

// a trill this long as phones and their lengths: taps with openings between
pub fn trill_taps(ms: f32) -> Vec<(u8, f32)> {
    let taps = libm::roundf((ms + OPENING_MS) / (TAP_MS + OPENING_MS)).max(1.0);
    let stretch = ms / (taps * TAP_MS + (taps - 1.0) * OPENING_MS);
    let mut parts = Vec::new();
    for k in 0..taps as usize {
        if k > 0 {
            parts.push((AX, OPENING_MS * stretch));
        }
        parts.push((DX, TAP_MS * stretch));
    }
    parts
}

// a trill's segments
fn trill(seg: &Seg, after_pause: bool) -> Vec<Seg> {
    let part = |phone: u8, ms: f32| Seg {
        phone,
        stress: 0,
        word: seg.word,
        syl: seg.syl,
        dur_ms: ms,
        rules: vec!["trill"],
        glide: false,
        note: seg.note,
    };
    let mut parts = Vec::new();
    if after_pause {
        parts.push(part(AX, TRILL_LEAD_MS));
    }
    parts.extend(
        trill_taps(seg.dur_ms)
            .into_iter()
            .map(|(phone, ms)| part(phone, ms)),
    );
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    // boundary tokens, as the front end writes them
    use crate::_phone::{TOKEN_BANG as BANG, TOKEN_PERIOD as PERIOD, TOKEN_QMARK as QMARK};
    use crate::_phone::{TOKEN_COMMA as COMMA, TOKEN_CW as CW, TOKEN_FW as FW};

    fn syl_phones(u: &Utterance, i: usize) -> Vec<u8> {
        u.segs[u.syls[i].segs.clone()]
            .iter()
            .map(|s| s.phone)
            .collect()
    }

    #[test]
    fn a_w_glides_between_vowels() {
        // f 'aa lx ow axr: ow glides through a w into axr, which starts the last syllable
        let u = Utterance::build(&[CW, 46, 15, 60, 66, 37, PERIOD], &["follower"]);
        assert_eq!(
            u.segs.iter().map(|s| s.phone).collect::<Vec<_>>(),
            vec![16, 1, 25, 29, 41, 7]
        );
        assert_eq!(syl_phones(&u, 2), vec![41, 7]);
        // across words: a w before an unstressed vowel, in that vowel's word ("go away");
        // none before a stressed vowel or across a comma
        let u = Utterance::build(&[CW, 66, CW, 32, PERIOD], &["owe", "aa"]);
        assert_eq!(
            u.segs.iter().map(|s| (s.phone, s.word)).collect::<Vec<_>>(),
            vec![(29, 0), (41, 1), (1, 1)]
        );
        assert!(u.segs[1].glide && !u.segs[0].glide);
        let u = Utterance::build(&[CW, 66, CW, 15, PERIOD], &["owe", "aa"]);
        assert_eq!(u.segs.len(), 2);
        let u = Utterance::build(&[CW, 66, COMMA, CW, 32, PERIOD], &["owe", "aa"]);
        assert_eq!(u.segs.len(), 2);
    }

    #[test]
    fn the_spanish_phones_have_the_classes_of_their_sounds() {
        for v in [A, E, I, O, U] {
            assert!(is_vowel(v) && is_voiced(v) && is_sonorant(v), "vowel {}", v);
        }
        for c in [PP, TT, KK] {
            assert!(is_stop(c) && is_obstruent(c) && !is_voiced(c), "stop {}", c);
        }
        for c in [BH, GH] {
            assert!(
                is_voiced(c) && is_sonorant(c) && !is_obstruent(c),
                "soft consonant {}",
                c
            );
        }
    }

    #[test]
    fn syllabify_single_consonant_goes_right() {
        // 'ae p ax l
        let u = Utterance::build(&[CW, 16, 68, 36, 59, PERIOD], &["apple"]);
        assert_eq!(u.syls.len(), 2);
        assert_eq!(syl_phones(&u, 0), vec![2]);
        assert_eq!(syl_phones(&u, 1), vec![31, 6, 25]);
    }

    #[test]
    fn syllabic_l_is_dark() {
        // 'ae p ax l: the syllabic l is dark; 'ae p ax l ax: an l before a vowel stays clear
        assert_eq!(
            phones(&Utterance::build(&[CW, 16, 68, 36, 59, PERIOD], &["apple"]))[3],
            25
        );
        assert_eq!(
            phones(&Utterance::build(
                &[CW, 16, 68, 36, 59, 36, PERIOD],
                &["apple"]
            ))[3],
            24
        );
    }

    #[test]
    fn syllabify_legal_cluster() {
        // 'eh k s t r ax
        let u = Utterance::build(&[CW, 21, 56, 72, 76, 70, 36, PERIOD], &["extra"]);
        assert_eq!(syl_phones(&u, 0), vec![13, 23]);
        assert_eq!(syl_phones(&u, 1), vec![34, 36, 32, 6]);
    }

    #[test]
    fn syllabify_illegal_cluster_split() {
        // ix n s t r 'ah k t
        let u = Utterance::build(&[CW, 53, 64, 72, 76, 70, 17, 56, 76, PERIOD], &["instruct"]);
        assert_eq!(syl_phones(&u, 0), vec![20, 27]);
        assert_eq!(syl_phones(&u, 1), vec![34, 36, 32, 3, 23, 36]);
        assert_eq!(u.syls[1].stress, 1);
        assert_eq!(u.syls[0].stress, 0);
    }

    #[test]
    fn word_without_vowel() {
        // hh m
        let u = Utterance::build(&[CW, 51, 61, PERIOD], &["hmm"]);
        assert_eq!(u.syls.len(), 1);
        assert_eq!(u.syls[0].nucleus, None);
        assert_eq!(syl_phones(&u, 0), vec![18, 26]);
    }

    #[test]
    fn phrases_split_at_comma() {
        // 'ey , b 'iy .
        let u = Utterance::build(&[CW, 24, COMMA, CW, 39, 26, PERIOD], &["a", "b"]);
        assert_eq!(u.phrases.len(), 2);
        assert_eq!(u.phrases[0].end, Boundary::Comma);
        assert_eq!(u.phrases[1].end, Boundary::Period);
        assert_eq!(u.words[1].phrase, 1);
        assert!(u.is_last_syl_of_phrase(0));
        assert_eq!(u.phrase_of_seg(2), 1);
    }

    #[test]
    fn a_trailing_comma_ends_the_sentence() {
        // 'ey ,  at the end of the input
        let u = Utterance::build(&[CW, 24, COMMA], &["a"]);
        assert_eq!(u.phrases.len(), 1);
        assert_eq!(u.phrases[0].end, Boundary::Period);
        // a comma inside the sentence stays
        let u = Utterance::build(&[CW, 24, COMMA, CW, 39, 26, PERIOD], &["a", "b"]);
        assert_eq!(u.phrases[0].end, Boundary::Comma);
    }

    #[test]
    fn kind_detection() {
        let w = ["go"];
        let go = [CW, 48, 27]; // g 'ow
        let with = |p: u8| {
            let mut t = go.to_vec();
            t.push(p);
            t
        };
        assert_eq!(Utterance::build(&with(PERIOD), &w).kind, Kind::Statement);
        assert_eq!(Utterance::build(&with(BANG), &w).kind, Kind::Exclamation);
        assert_eq!(Utterance::build(&with(QMARK), &w).kind, Kind::YesNo);
        assert_eq!(Utterance::build(&with(QMARK), &["Where"]).kind, Kind::Wh);
    }

    #[test]
    fn no_terminal_punctuation() {
        let u = Utterance::build(&[CW, 51, 15], &["ha"]);
        assert_eq!(u.phrases.len(), 1);
        assert_eq!(u.phrases[0].end, Boundary::Period);
        assert_eq!(u.kind, Kind::Statement);
    }

    #[test]
    fn empty_trailing_word_dropped() {
        // a boundary token with no phones after the sentence end adds nothing
        let u = Utterance::build(&[CW, 56, 18, 76, PERIOD, CW], &["cat"]);
        assert_eq!(u.words.len(), 1);
        assert_eq!(u.phrases.len(), 1);
        assert_eq!(u.kind, Kind::Statement);
    }

    #[test]
    fn function_flag() {
        let u = Utterance::build(&[FW, 43, 36, CW, 56, 18, 76, PERIOD], &["the", "cat"]);
        assert!(u.words[0].function);
        assert!(!u.words[1].function);
        assert_eq!(u.words[1].text, "cat");
    }

    fn phones(u: &Utterance) -> Vec<u8> {
        u.segs.iter().map(|s| s.phone).collect()
    }

    // build a sentence of one-syllable words (function?, text), each b 'aa, then a period
    fn sentence(words: &[(bool, &str)]) -> Utterance {
        let mut toks = Vec::new();
        for &(f, _) in words {
            toks.extend([if f { FW } else { CW }, 39, 15]);
        }
        toks.push(PERIOD);
        Utterance::build(&toks, &words.iter().map(|w| w.1).collect::<Vec<_>>())
    }

    #[test]
    fn a_long_phrase_breaks_before_a_conjunction() {
        // 16 syllables: the break goes before "and", not before "the" at the middle or the preposition "of"
        let (c, f) = ((false, "w"), |t| (true, t));
        let u = sentence(&[
            c,
            c,
            f("the"),
            c,
            c,
            c,
            f("and"),
            c,
            f("the"),
            c,
            c,
            f("of"),
            c,
            c,
            c,
            c,
        ]);
        assert_eq!(u.phrases.len(), 2);
        assert_eq!(u.phrases[0].words, 0..6);
        assert_eq!(u.phrases[0].end, Boundary::Minor);
        assert_eq!(u.phrases[1].end, Boundary::Period);
        assert_eq!(u.words[6].phrase, 1);
        assert!(u.is_last_syl_of_phrase(5));
    }

    #[test]
    fn a_long_phrase_keeps_a_verb_with_its_object_and_to_and_of_with_their_words() {
        // "... using | the final version | of the text | to speech ...": no break before an article, "of" or "to"
        let (c, f) = ((false, "w"), |t| (true, t));
        let u = sentence(&[
            c,
            c,
            c,
            c,
            c,
            f("the"),
            c,
            c,
            c,
            f("of"),
            f("the"),
            c,
            f("to"),
            c,
            c,
            c,
            c,
        ]);
        assert_eq!(u.phrases.len(), 1);
    }

    #[test]
    fn no_break_before_that_or_so_inside_a_number_or_between_a_verb_and_its_preposition() {
        // "... called to say | that they ...", "one hundred | and forty ...", "carried | on", "believe | in"
        let (c, f) = ((false, "w"), |t| (true, t));
        let cw = |t| (false, t);
        let pairs = [
            ("say", f("that")),
            ("quite", f("so")),
            ("hundred", f("and")),
            ("carried", f("on")),
            ("believe", f("in")),
        ];
        for (prev, next) in pairs {
            let mut words = vec![c; 15];
            words.insert(7, cw(prev));
            words.insert(8, next);
            assert_eq!(
                sentence(&words).phrases.len(),
                1,
                "a break between {} and {}",
                prev,
                next.1
            );
        }
        // the same places after another word still break
        let mut words = vec![c; 16];
        words.insert(8, f("and"));
        assert_eq!(sentence(&words).phrases.len(), 2);
    }

    #[test]
    fn no_break_after_an_adverb_or_between_two_modified_words() {
        // "is currently | on", "a very resilient | and deadly", "a thoroughly handsome | or enjoyable"
        let (c, f) = ((false, "w"), |t| (true, t));
        let cw = |t| (false, t);
        let runs = [
            vec![cw("currently"), f("on")],
            vec![cw("very"), cw("resilient"), f("and")],
            vec![cw("thoroughly"), cw("handsome"), f("or")],
        ];
        for run in runs {
            let mut words = vec![c; 15];
            words.splice(6..6, run.iter().copied());
            assert_eq!(sentence(&words).phrases.len(), 1, "a break in {:?}", run);
        }
    }

    #[test]
    fn a_phrase_breaks_only_where_it_can() {
        let (c, f) = ((false, "w"), |t| (true, t));
        // short enough
        let mut short = vec![c; 13];
        short.insert(6, f("and"));
        assert_eq!(sentence(&short).phrases.len(), 1);
        // no word between content words to break before
        assert_eq!(sentence(&[c; 16]).phrases.len(), 1);
        // the only place leaves a piece too short
        let mut edge = vec![c; 15];
        edge.insert(2, f("and"));
        assert_eq!(sentence(&edge).phrases.len(), 1);
        // a very long phrase breaks more than once, each piece short enough
        let mut long = Vec::new();
        for _ in 0..6 {
            long.extend([c, c, c, c, c, f("and")]);
        }
        long.pop();
        let u = sentence(&long);
        assert!(u.phrases.len() >= 3, "{} phrases", u.phrases.len());
        for ph in &u.phrases {
            assert!(ph.words.len() <= MAX_PHRASE_SYL, "{:?}", ph.words);
        }
    }

    #[test]
    fn flaps_between_a_vowel_and_an_unstressed_vowel() {
        // s 'ih t iy: the t flaps
        let u = Utterance::build(&[CW, 72, 25, 76, 54, PERIOD], &["city"]);
        assert_eq!(phones(&u), vec![34, 19, 47, 21]);
    }

    #[test]
    fn keeps_the_stop_before_a_stressed_vowel() {
        // ax t 'ae k
        let u = Utterance::build(&[CW, 36, 76, 16, 56, PERIOD], &["attack"]);
        assert_eq!(phones(&u)[1], 36);
    }

    #[test]
    fn keeps_a_words_first_stop() {
        // ax | t 'aa p
        let u = Utterance::build(&[CW, 36, CW, 76, 15, 68, PERIOD], &["a", "top"]);
        assert_eq!(phones(&u)[1], 36);
    }

    #[test]
    fn flaps_a_word_final_stop_before_a_vowel() {
        // g 'aa t | 'ih t: the first t flaps, the phrase-final one does not
        let u = Utterance::build(&[CW, 48, 15, 76, CW, 25, 76, PERIOD], &["got", "it"]);
        assert_eq!(phones(&u), vec![17, 1, 47, 19, 36]);
    }

    #[test]
    fn keeps_the_t_and_schwa_in_button() {
        // b 'ah t ax n
        let u = Utterance::build(&[CW, 39, 17, 76, 36, 64, PERIOD], &["button"]);
        assert_eq!(phones(&u), vec![9, 3, 36, 6, 27]);
    }

    // Spanish words and , . ? marks, all with spaces between
    fn spanish(text: &str) -> Utterance {
        let mut tokens = Vec::new();
        let mut texts = Vec::new();
        for word in text.split(' ') {
            match word {
                "," => tokens.push(COMMA),
                "." => tokens.push(PERIOD),
                "?" => tokens.push(QMARK),
                _ => {
                    tokens.push(if crate::_lts_es::is_function_word(word) {
                        FW
                    } else {
                        CW
                    });
                    tokens.extend(crate::_lts_es::word(word));
                    texts.push(word);
                }
            }
        }
        Utterance::build_in(Language::Spanish, &tokens, &texts)
    }

    #[test]
    fn b_d_g_are_soft_except_after_a_pause_a_nasal_or_l() {
        let cases: [(&str, &[u8]); 9] = [
            ("día .", &[D, I, A]),
            ("los días .", &[L, O, S, DH, I, A, S]),
            ("un día .", &[U, N, D, I, A]),
            ("el día .", &[E, L, D, I, A]),
            ("la boda .", &[L, A, BH, O, DH, A]),
            ("el gol .", &[E, L, GH, O, L]),
            ("un gol .", &[U, NG, G, O, L]),
            ("sí , da .", &[S, I, D, A]),
            ("todo .", &[TT, O, DH, O]),
        ];
        for (text, said) in cases {
            assert_eq!(phones(&spanish(text)), said, "{}", text);
        }
    }

    #[test]
    fn n_takes_the_place_of_the_next_consonant() {
        let cases: [(&str, &[u8]); 5] = [
            ("un café .", &[U, NG, KK, A, F, E]),
            ("un poco .", &[U, M, PP, O, KK, O]),
            ("un vaso .", &[U, M, B, A, S, O]),
            ("un año .", &[U, N, A, N, Y, O]),
            ("son , pan .", &[S, O, N, PP, A, N]),
        ];
        for (text, said) in cases {
            assert_eq!(phones(&spanish(text)), said, "{}", text);
        }
    }

    #[test]
    fn a_spanish_question_with_a_question_word_falls() {
        for text in [
            "dónde estás ?",
            "de dónde eres ?",
            "y por qué no ?",
            "hola , cómo estás ?",
            "cómo estás , juan ?",
            "Qué es ?",
        ] {
            assert_eq!(spanish(text).kind, Kind::Wh, "{}", text);
        }
        for text in [
            "sabes qué hora es ?",
            "quieres un café ?",
            "que no ?",
            "y ?",
        ] {
            assert_eq!(spanish(text).kind, Kind::YesNo, "{}", text);
        }
        assert_eq!(spanish("qué bien .").kind, Kind::Statement);
    }

    #[test]
    fn spanish_syllables() {
        let syllables = |text| {
            let u = spanish(text);
            (0..u.syls.len())
                .map(|i| syl_phones(&u, i).len())
                .collect::<Vec<_>>()
        };
        assert_eq!(syllables("esta ."), [2, 2]);
        assert_eq!(syllables("prueba ."), [4, 2]);
        assert_eq!(syllables("otro ."), [1, 3]);
        assert_eq!(syllables("niño ."), [2, 3]);
        assert_eq!(syllables("hablar ."), [1, 4]);
        assert_eq!(syllables("cansado ."), [3, 2, 2]);
    }

    #[test]
    fn a_long_spanish_phrase_breaks_before_a_conjunction_but_not_inside_a_number() {
        let u = spanish("mañana vamos a comer pescado en la playa y volvemos tarde a casa .");
        assert_eq!(u.phrases.len(), 2);
        assert_eq!(u.words[u.phrases[1].words.start].text, "y");
        for text in [
            "mañana compramos cuarenta y cinco manzanas maduras .",
            "mañana compramos el veinte por ciento restante .",
        ] {
            assert_eq!(spanish(text).phrases.len(), 1, "{}", text);
        }
    }

    // the utterance with every segment ms long and its trills split
    fn with_trills(text: &str, ms: f32) -> Utterance {
        let mut u = spanish(text);
        for s in &mut u.segs {
            s.dur_ms = ms;
        }
        u.split_trills();
        u
    }

    #[test]
    fn a_trill_is_played_as_three_taps() {
        let u = with_trills("el perro va .", 100.0);
        assert_eq!(phones(&u), [E, L, PP, E, DX, AX, DX, AX, DX, O, BH, A]);
        let trill: f32 = u.segs[4..9].iter().map(|s| s.dur_ms).sum();
        assert!((trill - 100.0).abs() < 0.01, "{} ms", trill);
        // the syllables and words still hold their own segments
        assert_eq!(syl_phones(&u, 2), [DX, AX, DX, AX, DX, O]);
        assert_eq!(u.segs[u.syls[2].nucleus.unwrap()].phone, O);
        assert_eq!(u.words[2].segs, 10..12);
        for (k, w) in u.words.iter().enumerate() {
            assert!(u.segs[w.segs.clone()].iter().all(|s| s.word == k));
        }
    }

    #[test]
    fn a_longer_trill_has_more_taps() {
        let taps = |ms| {
            phones(&with_trills("carro .", ms))
                .iter()
                .filter(|&&p| p == DX)
                .count()
        };
        assert_eq!([taps(10.0), taps(100.0), taps(300.0)], [1, 3, 8]);
    }

    #[test]
    fn a_trill_after_a_pause_starts_with_voice() {
        assert_eq!(phones(&with_trills("rey .", 100.0))[..3], [AX, DX, AX]);
        assert_eq!(phones(&with_trills("sí , rey .", 100.0))[2..4], [AX, DX]);
        assert_eq!(phones(&with_trills("el rey .", 100.0))[2..4], [DX, AX]);
    }

    #[test]
    fn no_flap_across_a_phrase_break() {
        // g 'aa t , 'ih t
        let u = Utterance::build(&[CW, 48, 15, 76, COMMA, CW, 25, 76, PERIOD], &["got", "it"]);
        assert_eq!(phones(&u)[2], 36);
    }
}
