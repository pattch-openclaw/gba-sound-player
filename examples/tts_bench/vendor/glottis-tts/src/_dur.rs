/*

DURATION RULES

each segment's duration is

    dur = (min + (inherent - min) * product_of_rule_factors / TEMPO) / rate

the rules stretch only the part above the minimum; a rate below 1 stretches the whole segment.
a rate above 1 leaves the lengths as they are: the synthesizer plays them faster (clock_speed), so a
segment's transitions and bursts still fit inside it.

spanish has a length per phone and two rules (spanish_ms): its syllables are nearly even.

*/
use crate::_phone::*;
use crate::_utt::{Boundary, Utterance, is_obstruent, is_stop, is_voiced, is_vowel};
use crate::Language;
use alloc::vec;
use alloc::vec::Vec;

pub struct PhoneDur {
    pub inherent: f32,
    pub min: f32,
}

const TEMPO: f32 = 1.165; // the pace at rate 1
pub const MIN_RATE: f32 = 0.5; // the speaking rate's range
pub const MAX_RATE: f32 = 4.0;
pub const START_PAUSE_MS: f32 = 50.0; // silence before the first phone of the input
pub const RELEASE_MS: f32 = 80.0; // phrase-end release phone (AXP/IXP)
const TRILL_MS: f32 = 100.0; // three taps
const COMMA_PAUSE_MS: f32 = 160.0;
const SENTENCE_PAUSE_MS: f32 = 450.0;
const MINOR_PAUSE_MS: f32 = 100.0; // a minor break inside a long phrase

// rule factors, tuned by ear
const PHRASE_FINAL_VOWEL: f32 = 1.4;
const PHRASE_FINAL_CODA: f32 = 1.3;
const SENTENCE_FINAL: f32 = 1.7;
const UNSTRESSED_VOWEL: f32 = 0.7;
const SECONDARY_VOWEL: f32 = 0.85;
const FUNCTION_WORD: f32 = 0.75;
const POLYSYLLABIC: f32 = 0.9;
const POLYSYLLABIC_FLOOR: f32 = 0.7;
const BEFORE_VOICED_OBS: f32 = 1.15;
const BEFORE_VOICELESS_OBS: f32 = 0.9;
const FINAL_BEFORE_VOICED: f32 = 1.4; // the same at a phrase end, where the voicing cue is strongest
const FINAL_BEFORE_VOICELESS: f32 = 0.8;
const CLUSTER_CONSONANT: f32 = 0.8;
const WORD_INITIAL_CONSONANT: f32 = 1.1;
const TENSE_VOWEL: f32 = 1.4; // long (tense) vowels and diphthongs: aa ae ao aw ay er ey iy ow oy uw
const SYLLABIC_L_SCHWA: f32 = 0.5; // the schwa of a syllabic (dark) l ("example") is mostly the l
const GLIDE_THROUGH: f32 = 0.3; // a w or y a vowel glides through into the next one ("follower")
const BEFORE_DENTAL: f32 = 0.5; // an s, z, f or v runs into a th or dh after it ("sixths", "twelfth")
const ACCENTED_VOWEL: f32 = 1.25; // the vowel that carries a pitch accent

// spanish lengths, tuned by ear
const SPANISH_VOWEL_MS: f32 = 82.0;
const SPANISH_STRESSED_MS: f32 = 105.0;
const SPANISH_FINAL_VOWEL: f32 = 1.45; // the last vowel of a phrase
const SPANISH_FINAL_CODA: f32 = 1.25; // and the consonants after it

pub fn phone_dur(p: u8) -> PhoneDur {
    match p {
        // phone => inherent, min (ms); tuned by ear
        AA => PhoneDur {
            inherent: 129.0,
            min: 58.0,
        },
        AE => PhoneDur {
            inherent: 110.0,
            min: 50.0,
        },
        AH => PhoneDur {
            inherent: 114.0,
            min: 51.0,
        },
        AO => PhoneDur {
            inherent: 120.0,
            min: 54.0,
        },
        AW => PhoneDur {
            inherent: 149.0,
            min: 67.0,
        },
        AX => PhoneDur {
            inherent: 90.0,
            min: 40.0,
        },
        AXR => PhoneDur {
            inherent: 123.0,
            min: 55.0,
        },
        AY => PhoneDur {
            inherent: 117.0,
            min: 52.0,
        },
        B => PhoneDur {
            inherent: 78.0,
            min: 45.0,
        },
        CH => PhoneDur {
            inherent: 95.0,
            min: 43.0,
        },
        D => PhoneDur {
            inherent: 75.0,
            min: 34.0,
        },
        DH => PhoneDur {
            inherent: 66.0,
            min: 30.0,
        },
        EH => PhoneDur {
            inherent: 108.0,
            min: 49.0,
        },
        ER => PhoneDur {
            inherent: 121.0,
            min: 54.0,
        },
        EY => PhoneDur {
            inherent: 119.0,
            min: 54.0,
        },
        F => PhoneDur {
            inherent: 97.0,
            min: 44.0,
        },
        G => PhoneDur {
            inherent: 78.0,
            min: 35.0,
        },
        HH => PhoneDur {
            inherent: 81.0,
            min: 36.0,
        },
        IH => PhoneDur {
            inherent: 105.0,
            min: 47.0,
        },
        IX => PhoneDur {
            inherent: 89.0,
            min: 40.0,
        },
        IY => PhoneDur {
            inherent: 112.0,
            min: 50.0,
        },
        JH => PhoneDur {
            inherent: 85.0,
            min: 38.0,
        },
        K => PhoneDur {
            inherent: 103.0,
            min: 46.0,
        },
        L => PhoneDur {
            inherent: 94.0,
            min: 42.0,
        },
        LX => PhoneDur {
            inherent: 104.0,
            min: 47.0,
        },
        M => PhoneDur {
            inherent: 77.0,
            min: 35.0,
        },
        N => PhoneDur {
            inherent: 83.0,
            min: 37.0,
        },
        NG => PhoneDur {
            inherent: 89.0,
            min: 40.0,
        },
        OW => PhoneDur {
            inherent: 119.0,
            min: 54.0,
        },
        OY => PhoneDur {
            inherent: 156.0,
            min: 70.0,
        },
        P => PhoneDur {
            inherent: 88.0,
            min: 40.0,
        },
        R => PhoneDur {
            inherent: 86.0,
            min: 39.0,
        },
        RX => PhoneDur {
            inherent: 99.0,
            min: 45.0,
        },
        S => PhoneDur {
            inherent: 94.0,
            min: 42.0,
        },
        SH => PhoneDur {
            inherent: 91.0,
            min: 41.0,
        },
        T => PhoneDur {
            inherent: 101.0,
            min: 45.0,
        },
        TH => PhoneDur {
            inherent: 90.0,
            min: 40.0,
        },
        UH => PhoneDur {
            inherent: 110.0,
            min: 50.0,
        },
        UW => PhoneDur {
            inherent: 118.0,
            min: 53.0,
        },
        V => PhoneDur {
            inherent: 81.0,
            min: 36.0,
        },
        W => PhoneDur {
            inherent: 87.0,
            min: 39.0,
        },
        Y => PhoneDur {
            inherent: 85.0,
            min: 38.0,
        },
        Z => PhoneDur {
            inherent: 88.0,
            min: 40.0,
        },
        ZH => PhoneDur {
            inherent: 94.0,
            min: 42.0,
        },
        RR => PhoneDur {
            inherent: TRILL_MS,
            min: TRILL_MS,
        },
        DX => PhoneDur {
            inherent: 45.0,
            min: 30.0,
        }, // a single tap, long enough for its dip to be heard
        _ => PhoneDur {
            inherent: 80.0,
            min: 40.0,
        },
    }
}

pub fn pause_after(end: Boundary, rate: f32) -> f32 {
    let ms = match end {
        Boundary::Comma => COMMA_PAUSE_MS,
        Boundary::Minor => MINOR_PAUSE_MS,
        _ => SENTENCE_PAUSE_MS,
    };
    ms / (TEMPO * planned_rate(rate))
}

// the speaking rate clamped to MIN_RATE..MAX_RATE (NaN means the normal rate)
fn speed(rate: f32) -> f32 {
    if rate.is_nan() {
        1.0
    } else {
        rate.clamp(MIN_RATE, MAX_RATE)
    }
}

// the part of the rate the lengths here take on, and the part the synthesizer's clock does
fn planned_rate(rate: f32) -> f32 {
    speed(rate).min(1.0)
}
pub fn clock_speed(rate: f32) -> f32 {
    speed(rate).max(1.0)
}

// each segment's length before the clock's speed, at its word's rate
pub fn assign(utt: &mut Utterance) {
    let mut accented = vec![false; utt.segs.len()];
    for k in 0..utt.phrases.len() {
        for n in utt.accented_vowels(k) {
            accented[n] = true;
        }
    }
    for i in 0..utt.segs.len() {
        let (ms, rules) = match utt.language {
            Language::English => english_ms(utt, i, accented[i]),
            Language::Spanish => spanish_ms(utt, i),
        };
        let rate = utt.words[utt.segs[i].word].rate;
        utt.segs[i].dur_ms = ms / planned_rate(rate);
        utt.segs[i].rules = rules;
    }
}

fn english_ms(utt: &Utterance, i: usize, accented: bool) -> (f32, Vec<&'static str>) {
    let (factor, rules) = rule_factor(utt, i, accented);
    let pd = phone_dur(utt.segs[i].phone);
    (pd.min + (pd.inherent - pd.min) * factor / TEMPO, rules)
}

fn spanish_ms(utt: &Utterance, i: usize) -> (f32, Vec<&'static str>) {
    let seg = &utt.segs[i];
    let ms = match seg.phone {
        p if is_vowel(p) => {
            if seg.stress == 0 {
                SPANISH_VOWEL_MS
            } else {
                SPANISH_STRESSED_MS
            }
        }
        p => spanish_consonant(p),
    };
    if !utt.is_last_syl_of_phrase(seg.syl) {
        return (ms, Vec::new());
    }
    match utt.syls[seg.syl].nucleus {
        Some(n) if i == n => (ms * SPANISH_FINAL_VOWEL, vec!["phrase-final"]),
        Some(n) if i > n => (ms * SPANISH_FINAL_CODA, vec!["phrase-final"]),
        _ => (ms, Vec::new()),
    }
}

pub fn spanish_consonant(p: u8) -> f32 {
    match p {
        P | PP => 80.0,
        T | TT => 78.0,
        K | KK => 82.0,
        B => 65.0,
        D => 60.0,
        G => 62.0,
        BH => 48.0,
        DH => 45.0,
        GH => 48.0,
        F => 85.0,
        S | SH => 88.0,
        HH => 70.0,
        CH => 100.0,
        M => 65.0,
        N | NG => 60.0,
        L => 60.0,
        DX => 28.0,
        RR => TRILL_MS,
        W | Y => 45.0,
        _ => phone_dur(p).inherent / TEMPO, // an English phone given in [[ph]]
    }
}

// multiply the rule factors for segment i, and list the rules that fired
fn rule_factor(utt: &Utterance, i: usize, accented: bool) -> (f32, Vec<&'static str>) {
    let p = utt.segs[i].phone;
    let vowel = is_vowel(p);
    let w = utt.segs[i].word;
    let syl = utt.segs[i].syl;
    let word = &utt.words[w];
    let same_word = |j: usize| j < utt.segs.len() && utt.segs[j].word == w;
    let mut factor: f32 = 1.0;
    let mut rules: Vec<&'static str> = Vec::new();
    let mut apply = |name: &'static str, x: f32| {
        factor *= x;
        rules.push(name);
    };

    // phrase-final lengthening: the nucleus and coda of the last syllable of a phrase
    if utt.is_last_syl_of_phrase(syl) {
        let nucleus = utt.syls[syl].nucleus;
        let is_nucleus = nucleus == Some(i);
        let is_coda = !vowel && nucleus.is_some_and(|n| i > n);
        // the second stop of a final stop cluster ("worked", "act") is all silent closure:
        // lengthened, it sounds like a gap before the release
        let second_stop = is_coda && is_stop(p) && is_stop(utt.segs[i - 1].phone);
        if is_nucleus || is_coda {
            apply(
                "phrase-final",
                if is_nucleus {
                    PHRASE_FINAL_VOWEL
                } else {
                    PHRASE_FINAL_CODA
                },
            );
            if !second_stop
                && !matches!(
                    utt.phrases[word.phrase].end,
                    Boundary::Comma | Boundary::Minor
                )
            {
                apply("sentence-final", SENTENCE_FINAL);
            }
        }
    }

    if vowel {
        match utt.segs[i].stress {
            0 => apply("unstressed", UNSTRESSED_VOWEL),
            2 => apply("secondary", SECONDARY_VOWEL),
            _ => {}
        }
        if accented {
            apply("accent", ACCENTED_VOWEL);
        }
        if matches!(p, AA | AE | AO | AW | AY | ER | EY | IY | OW | OY | UW) {
            apply("tense", TENSE_VOWEL);
        }
        let n = word.syls.len();
        if n >= 2 {
            apply(
                "polysyllabic",
                libm::powf(POLYSYLLABIC, (n - 1) as f32).max(POLYSYLLABIC_FLOOR),
            );
        }
        if same_word(i + 1) && utt.segs[i + 1].phone == LX && matches!(p, AX | IX) {
            apply("syllabic-l", SYLLABIC_L_SCHWA);
        }
        if same_word(i + 1) && is_obstruent(utt.segs[i + 1].phone) {
            let final_syl = utt.is_last_syl_of_phrase(syl);
            if is_voiced(utt.segs[i + 1].phone) {
                apply(
                    "before-voiced",
                    if final_syl {
                        FINAL_BEFORE_VOICED
                    } else {
                        BEFORE_VOICED_OBS
                    },
                );
            } else {
                apply(
                    "before-voiceless",
                    if final_syl {
                        FINAL_BEFORE_VOICELESS
                    } else {
                        BEFORE_VOICELESS_OBS
                    },
                );
            }
        }
    } else {
        let cons = |j: usize| same_word(j) && !is_vowel(utt.segs[j].phone);
        if cons(i + 1) || (i > 0 && cons(i - 1)) {
            apply("cluster", CLUSTER_CONSONANT);
        }
        if i == word.segs.start {
            apply("word-initial", WORD_INITIAL_CONSONANT);
        }
        if matches!(p, S | Z | F | V)
            && same_word(i + 1)
            && matches!(utt.segs[i + 1].phone, TH | DH)
        {
            apply("before-dental", BEFORE_DENTAL);
        }
        if utt.segs[i].glide {
            apply("glide-through", GLIDE_THROUGH);
        }
    }

    if word.function {
        apply("function-word", FUNCTION_WORD);
    }

    (factor, rules)
}

#[cfg(test)]
mod tests {
    use super::*;

    // boundary tokens, as the front end writes them
    use crate::_phone::{
        TOKEN_COMMA as COMMA, TOKEN_CW as CW, TOKEN_FW as FW, TOKEN_PERIOD as PERIOD,
    };

    fn build(tokens: &[u8]) -> Utterance {
        let n = tokens.iter().filter(|&&t| t == CW || t == FW).count();
        Utterance::build(tokens, &vec!["w"; n])
    }
    fn stretch(u: &Utterance, i: usize) -> f32 {
        let pd = phone_dur(u.segs[i].phone);
        u.segs[i].dur_ms - pd.min
    }
    // segment i's stretch over its stretchable range, the accent left out, so only the other rules show
    fn unaccented_factor(u: &Utterance, i: usize) -> f32 {
        let pd = phone_dur(u.segs[i].phone);
        let accent = if u.segs[i].rules.contains(&"accent") {
            ACCENTED_VOWEL
        } else {
            1.0
        };
        stretch(u, i) / (pd.inherent - pd.min) / accent
    }

    #[test]
    fn plan_and_clock_together_divide_every_length_by_the_rate() {
        // k 'ae t  s 'ae t .
        let toks = [CW, 56, 16, 76, CW, 72, 16, 76, PERIOD];
        for rate in [MIN_RATE, 1.5, MAX_RATE] {
            let mut a = build(&toks);
            let mut b = build(&toks);
            assign(&mut a);
            for w in &mut b.words {
                w.rate = rate;
            }
            assign(&mut b);
            for i in 0..a.segs.len() {
                assert!(
                    (b.segs[i].dur_ms / clock_speed(rate) * rate - a.segs[i].dur_ms).abs() < 0.01,
                    "{}: {} ms at rate {}, {} at 1",
                    i,
                    b.segs[i].dur_ms,
                    rate,
                    a.segs[i].dur_ms
                );
            }
            let pause = pause_after(Boundary::Comma, rate) / clock_speed(rate);
            assert!((pause * rate - pause_after(Boundary::Comma, 1.0)).abs() < 0.01);
        }
    }

    #[test]
    fn s_and_f_before_th_are_short() {
        // s 'ih k s th s .  against  s 'ih k s t s ., then the same with f for the s
        for c in [72, 46] {
            let mut th = build(&[CW, 72, 25, 56, c, 77, 72, PERIOD]);
            let mut t = build(&[CW, 72, 25, 56, c, 76, 72, PERIOD]);
            assign(&mut th);
            assign(&mut t);
            let ratio = stretch(&th, 3) / stretch(&t, 3);
            assert!(
                (ratio - BEFORE_DENTAL).abs() < 0.01,
                "{}: ratio {}",
                c,
                ratio
            );
        }
    }

    #[test]
    fn phrase_final_vowel_longer() {
        // k 'ae t  k 'ae t .
        let mut u = build(&[CW, 56, 16, 76, CW, 56, 16, 76, PERIOD]);
        assign(&mut u);
        let ratio = stretch(&u, 4) / stretch(&u, 1);
        let voicing = FINAL_BEFORE_VOICELESS / BEFORE_VOICELESS_OBS;
        assert!(
            (ratio - PHRASE_FINAL_VOWEL * SENTENCE_FINAL * voicing).abs() < 0.01,
            "ratio {}",
            ratio
        );
    }

    #[test]
    fn the_second_stop_of_a_final_cluster_skips_sentence_final() {
        // k 'ae k t .: the t is only phrase-final, the k before it gets both; after an s, the t gets both
        let mut kt = build(&[CW, 56, 16, 56, 76, PERIOD]);
        let mut st = build(&[CW, 56, 16, 72, 76, PERIOD]);
        assign(&mut kt);
        assign(&mut st);
        let has = |u: &Utterance, i: usize, rule| u.segs[i].rules.contains(&rule);
        assert!(has(&kt, 2, "sentence-final"), "{:?}", kt.segs[2].rules);
        assert!(
            has(&kt, 3, "phrase-final") && !has(&kt, 3, "sentence-final"),
            "{:?}",
            kt.segs[3].rules
        );
        assert!(has(&st, 3, "sentence-final"), "{:?}", st.segs[3].rules);
    }

    #[test]
    fn minor_break_lengthens_without_sentence_final() {
        // k 'ae t , k 'ae t . with the comma taken as a minor break
        let mut u = build(&[CW, 56, 16, 76, COMMA, CW, 56, 16, 76, PERIOD]);
        u.phrases[0].end = Boundary::Minor;
        assign(&mut u);
        assert!(u.segs[1].rules.contains(&"phrase-final"));
        assert!(!u.segs[1].rules.contains(&"sentence-final"));
        assert_eq!(pause_after(Boundary::Minor, 1.0), MINOR_PAUSE_MS / TEMPO);
    }

    #[test]
    fn unstressed_shorter_than_stressed() {
        // p 'aa p  p aa p  b 'iy .
        let mut u = build(&[CW, 68, 15, 68, CW, 68, 32, 68, CW, 39, 26, PERIOD]);
        assign(&mut u);
        let ratio = unaccented_factor(&u, 4) / unaccented_factor(&u, 1);
        assert!((ratio - 0.7).abs() < 0.01, "ratio {}", ratio);
    }

    #[test]
    fn tense_vowel_longer_than_lax() {
        // b 'iy t  b 'ih t  b 'iy .
        let mut u = build(&[CW, 39, 26, 76, CW, 39, 25, 76, CW, 39, 26, PERIOD]);
        assign(&mut u);
        let ratio = unaccented_factor(&u, 1) / unaccented_factor(&u, 4);
        assert!((ratio - TENSE_VOWEL).abs() < 0.01, "ratio {}", ratio);
    }

    #[test]
    fn before_voiced_longer() {
        // b 'ah z  b 'ah s  b 'iy .
        let mut u = build(&[CW, 39, 17, 87, CW, 39, 17, 72, CW, 39, 26, PERIOD]);
        assign(&mut u);
        let ratio = unaccented_factor(&u, 1) / unaccented_factor(&u, 4);
        assert!(
            (ratio - BEFORE_VOICED_OBS / BEFORE_VOICELESS_OBS).abs() < 0.01,
            "ratio {}",
            ratio
        );
    }

    #[test]
    fn the_voicing_cue_is_stronger_at_a_phrase_end() {
        // b 'ah z .  against  b 'ah s .
        let mut z = build(&[CW, 39, 17, 87, PERIOD]);
        let mut s = build(&[CW, 39, 17, 72, PERIOD]);
        assign(&mut z);
        assign(&mut s);
        let ratio = stretch(&z, 1) / stretch(&s, 1);
        assert!(
            (ratio - FINAL_BEFORE_VOICED / FINAL_BEFORE_VOICELESS).abs() < 0.01,
            "ratio {}",
            ratio
        );
    }

    #[test]
    fn an_accented_vowel_is_longer_than_a_deaccented_one() {
        // k 'ae t  k 'ae t  k 'ae t .  the middle word follows an accented one and isn't last, so goes without
        let mut u = build(&[CW, 56, 16, 76, CW, 56, 16, 76, CW, 56, 16, 76, PERIOD]);
        assign(&mut u);
        let ratio = stretch(&u, 1) / stretch(&u, 4);
        assert!((ratio - ACCENTED_VOWEL).abs() < 0.01, "ratio {}", ratio);
        assert!(
            (stretch(&u, 0) - stretch(&u, 3)).abs() < 0.01,
            "the consonants keep their length"
        );
    }

    #[test]
    fn spanish_lengths() {
        // "pan, pasas": the closing vowel and n are longer, and a rate below 1 stretches everything
        let mut tokens = vec![CW];
        tokens.extend(crate::_lts_es::word("pan"));
        tokens.extend([COMMA, CW]);
        tokens.extend(crate::_lts_es::word("pasas"));
        tokens.push(PERIOD);
        let mut u = Utterance::build_in(Language::Spanish, &tokens, &["pan", "pasas"]);
        let expected = [
            80.0,
            105.0 * 1.45,
            60.0 * 1.25,
            80.0,
            105.0,
            88.0,
            82.0 * 1.45,
            88.0 * 1.25,
        ];
        for rate in [1.0, 0.5] {
            for w in &mut u.words {
                w.rate = rate;
            }
            assign(&mut u);
            assert_eq!(u.segs.len(), expected.len());
            for (s, ms) in u.segs.iter().zip(expected) {
                assert!(
                    (s.dur_ms * rate - ms).abs() < 0.01,
                    "phone {}: {} ms at rate {}",
                    s.phone,
                    s.dur_ms,
                    rate
                );
            }
        }
    }

    #[test]
    fn pause_values() {
        assert_eq!(pause_after(Boundary::Comma, 1.0), 160.0 / TEMPO);
        assert_eq!(pause_after(Boundary::Period, 0.5), 450.0 / (0.5 * TEMPO));
    }
}
