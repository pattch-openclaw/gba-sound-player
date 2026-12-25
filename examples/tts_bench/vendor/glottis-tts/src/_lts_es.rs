/*

SPANISH LETTER-TO-SOUND

spanish spelling says how a word sounds, so rules do what english needs a
dictionary for: each letter becomes a phone, an i or u next to another
vowel becomes a glide, then the written accent or the word's ending says
which vowel is stressed.

latin american: c before e or i, and z, are s. rr, and an r that starts
a word or follows l, n or s, are trilled; any other r is one tap.

*/
use crate::_phone::*;
use crate::_utt::is_plain_vowel;
use crate::stressed_token;
use alloc::vec::Vec;

// a phone of the word being read
#[derive(Clone, Copy)]
struct Sound {
    phone: u8,
    accent: bool, // written with an accent mark
    weak: bool,   // an i or u with no accent mark, a glide next to another vowel
}

// the words said without stress: articles, prepositions, conjunctions and unstressed pronouns
const FUNCTION_WORDS: [&str; 52] = [
    "el", "la", "los", "las", "lo", "un", "una", "unos", "unas", "al", "del", "a", "ante", "con",
    "contra", "de", "desde", "en", "entre", "hacia", "hasta", "para", "por", "sin", "sobre", "e",
    "ni", "o", "u", "y", "pero", "sino", "que", "si", "porque", "aunque", "como", "cuando",
    "donde", "mientras", "me", "te", "se", "le", "les", "nos", "mi", "mis", "tu", "tus", "su",
    "sus",
];

// words not said as they are spelled: the start as written, and as it would be spelled by the rules
const RESPELLED: [(&str, &str); 6] = [
    ("méxic", "méjic"),
    ("mexic", "mejic"),
    ("mexiq", "mejiq"),
    ("oaxa", "oaja"),
    ("texas", "tejas"),
    ("texan", "tejan"),
];

// the names of the letters; an accent where the name would else be read as an unstressed word ("de", "o")
const LETTER_NAMES: [(char, &str); 33] = [
    ('b', "be"),
    ('c', "ce"),
    ('d', "dé"),
    ('f', "efe"),
    ('g', "ge"),
    ('h', "hache"),
    ('j', "jota"),
    ('k', "ka"),
    ('l', "ele"),
    ('m', "eme"),
    ('n', "ene"),
    ('ñ', "eñe"),
    ('p', "pe"),
    ('q', "cu"),
    ('r', "erre"),
    ('s', "ese"),
    ('t', "té"),
    ('v', "uve"),
    ('w', "dobleú"),
    ('x', "equis"),
    ('y', "ye"),
    ('z', "zeta"),
    ('a', "á"),
    ('e', "é"),
    ('i', "í"),
    ('o', "ó"),
    ('u', "ú"),
    ('á', "á"),
    ('é', "é"),
    ('í', "í"),
    ('ó', "ó"),
    ('ú', "ú"),
    ('ü', "ú"),
];

pub fn is_function_word(word: &str) -> bool {
    FUNCTION_WORDS.contains(&word.to_lowercase().as_str())
}

// a word's phone tokens, without a boundary; empty for a word with no letters
pub fn word(word: &str) -> Vec<u8> {
    let letters = letters_of(word);
    if is_hum(word, &letters) {
        return stressed_token(M, 0).into_iter().collect();
    }
    let mut sounds = spell(&letters);
    glide(&mut sounds);
    if !sounds.iter().any(|s| is_plain_vowel(s.phone)) {
        return spell_out(&letters);
    }
    let stresses = if is_function_word(word) {
        Vec::new()
    } else {
        stresses(&letters, &sounds)
    };
    let stress_of = |i: usize| stresses.iter().find(|s| s.0 == i).map_or(0, |s| s.1);
    sounds
        .iter()
        .enumerate()
        .filter_map(|(i, s)| stressed_token(s.phone, stress_of(i)))
        .collect()
}

// "mmm" or "hmm", but not the letters of a name like "HM"
fn is_hum(word: &str, letters: &[char]) -> bool {
    letters.len() > 1
        && letters.contains(&'m')
        && letters.iter().all(|c| matches!(c, 'h' | 'm'))
        && word.contains(char::is_lowercase)
}

// the word in small letters, respelled if it is not said as written, foreign letters as their nearest spanish ones
fn letters_of(word: &str) -> Vec<char> {
    const FOLD: [(&str, char); 7] = [
        ("àâäãå", 'a'),
        ("èêë", 'e'),
        ("ìîï", 'i'),
        ("òôöõø", 'o'),
        ("ùû", 'u'),
        ("çß", 's'),
        ("ý", 'y'),
    ];
    let mut lower = word.to_lowercase();
    if let Some((from, to)) = RESPELLED.iter().find(|r| lower.starts_with(r.0)) {
        lower = lower.replacen(from, to, 1);
    }
    lower
        .chars()
        .map(|c| FOLD.iter().find(|f| f.0.contains(c)).map_or(c, |f| f.1))
        .filter(|&c| c.is_ascii_lowercase() || "áéíóúüñ".contains(c))
        .collect()
}

// a vowel letter as its sound
fn vowel(letter: char) -> Option<Sound> {
    let (phone, accent) = match letter {
        'a' => (A, false),
        'e' => (E, false),
        'i' => (I, false),
        'o' => (O, false),
        'u' | 'ü' => (U, false),
        'á' => (A, true),
        'é' => (E, true),
        'í' => (I, true),
        'ó' => (O, true),
        'ú' => (U, true),
        _ => return None,
    };
    Some(Sound {
        phone,
        accent,
        weak: !accent && matches!(phone, I | U),
    })
}

// the letters as sounds, each i and u still a vowel
fn spell(letters: &[char]) -> Vec<Sound> {
    let mut sounds: Vec<Sound> = Vec::new();
    let mut i = 0;
    while i < letters.len() {
        if let Some(v) = vowel(letters[i]) {
            sounds.push(v);
            i += 1;
            continue;
        }
        let (phones, used) = consonant(letters, i);
        for &phone in phones {
            // a double consonant is said once ("escena", "pizza")
            if sounds.last().is_none_or(|s| s.phone != phone) {
                sounds.push(Sound {
                    phone,
                    accent: false,
                    weak: false,
                });
            }
        }
        i += used;
    }
    sounds
}

// the phones of the consonant at letter i, and how many letters spell it
fn consonant(letters: &[char], i: usize) -> (&'static [u8], usize) {
    let at = |k: usize| letters.get(k).copied().unwrap_or(' ');
    let front = |c: char| matches!(c, 'e' | 'i' | 'é' | 'í');
    let next = at(i + 1);
    match letters[i] {
        'b' | 'v' => (&[B], 1),
        'c' if next == 'h' => (&[CH], 2),
        'c' if front(next) => (&[S], 1),
        'c' | 'k' => (&[KK], 1),
        'd' => (&[D], 1),
        'f' => (&[F], 1),
        'g' if front(next) => (&[HH], 1),
        'g' if next == 'u' && front(at(i + 2)) => (&[G], 2),
        'g' if next == 'ü' => (&[G, W], 2),
        'g' => (&[G], 1),
        'j' => (&[HH], 1),
        'l' if next == 'l' => (&[Y], 2),
        'l' => (&[L], 1),
        'm' => (&[M], 1),
        'n' => (&[N], 1),
        'ñ' => (&[N, Y], 1),
        'p' if i == 0 && next == 's' => (&[], 1),
        'p' if next == 'h' => (&[F], 2),
        'p' => (&[PP], 1),
        'q' if next == 'u' && front(at(i + 2)) => (&[KK], 2),
        'q' => (&[KK], 1),
        'r' if next == 'r' => (&[RR], 2),
        'r' if i == 0 || matches!(letters[i - 1], 'l' | 'n' | 's') => (&[RR], 1),
        'r' => (&[DX], 1),
        // a foreign sh starts or ends its word ("show", "flash"); in "deshacer" the h is silent
        's' if next == 'h' && (i == 0 || i + 2 == letters.len()) => (&[SH], 2),
        's' | 'z' => (&[S], 1),
        't' => (&[TT], 1),
        'w' => (&[W], 1),
        'x' if i == 0 => (&[S], 1),
        'x' => (&[KK, S], 1),
        'y' if vowel(next).is_some() => (&[Y], 1),
        'y' if i > 0 && vowel(letters[i - 1]).is_some() => (&[Y], 1), // "muy", "estoy"
        'y' => (&[I], 1),
        _ => (&[], 1), // h is silent
    }
}

// turn each weak i or u next to another vowel into y or w: before a vowel ("bueno"), or after one ("aire")
fn glide(sounds: &mut [Sound]) {
    for i in 0..sounds.len() {
        let before_vowel = sounds.get(i + 1).is_some_and(|s| is_plain_vowel(s.phone));
        let after_vowel = i > 0 && is_plain_vowel(sounds[i - 1].phone);
        if sounds[i].weak && (before_vowel || after_vowel) {
            sounds[i].phone = if sounds[i].phone == I { Y } else { W };
        }
    }
}

// the stressed sounds as (index, stress): 1 primary, 2 secondary
fn stresses(letters: &[char], sounds: &[Sound]) -> Vec<(usize, u8)> {
    let Some(stem) = adverb_stem(letters) else {
        return Vec::from_iter(main_stress(letters, sounds).map(|i| (i, 1)));
    };
    // "fácilmente": the stem keeps its own stress as a secondary one, and "men" takes the primary
    let mut stem_sounds = spell(stem);
    glide(&mut stem_sounds);
    let men = nuclei(sounds).iter().rev().nth(1).map(|&i| (i, 1));
    main_stress(stem, &stem_sounds)
        .map(|i| (i, 2))
        .into_iter()
        .chain(men)
        .collect()
}

fn nuclei(sounds: &[Sound]) -> Vec<usize> {
    (0..sounds.len())
        .filter(|&i| is_plain_vowel(sounds[i].phone))
        .collect()
}

// the vowel with the accent mark; else the last but one after a final vowel, n or s, and the last after any other
fn main_stress(letters: &[char], sounds: &[Sound]) -> Option<usize> {
    if let Some(i) = sounds.iter().position(|s| s.accent) {
        return Some(i);
    }
    let nuclei = nuclei(sounds);
    let last = *nuclei.last()?;
    let open = letters
        .last()
        .is_some_and(|&c| vowel(c).is_some() || matches!(c, 'n' | 's'));
    if open && nuclei.len() > 1 {
        Some(nuclei[nuclei.len() - 2])
    } else {
        Some(last)
    }
}

// the adjective under an adverb in -mente. a short stem is no adjective: "aumente", "clemente"
fn adverb_stem(letters: &[char]) -> Option<&[char]> {
    let stem = letters.strip_suffix(&['m', 'e', 'n', 't', 'e'])?;
    (stem.len() >= 4).then_some(stem)
}

// a small letter's name
pub fn letter_name(letter: char) -> Option<&'static str> {
    LETTER_NAMES.iter().find(|n| n.0 == letter).map(|n| n.1)
}

// each letter by its name
fn spell_out(letters: &[char]) -> Vec<u8> {
    letters
        .iter()
        .filter_map(|&c| letter_name(c))
        .flat_map(word)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::_utils::PHNIDToPhoneme;
    use alloc::{format, string::String, vec};

    const NAMES: [(u8, &str); 26] = [
        (A, "a"),
        (E, "e"),
        (I, "i"),
        (O, "o"),
        (U, "u"),
        (PP, "pp"),
        (TT, "tt"),
        (KK, "kk"),
        (B, "b"),
        (D, "d"),
        (G, "g"),
        (F, "f"),
        (S, "s"),
        (HH, "hh"),
        (CH, "ch"),
        (SH, "sh"),
        (M, "m"),
        (N, "n"),
        (L, "l"),
        (DX, "dx"),
        (W, "w"),
        (Y, "y"),
        (NG, "ng"),
        (Z, "z"),
        (R, "r"),
        (RR, "rr"),
    ];

    // a word's phones by name, with the stress on each stressed vowel
    fn phones(w: &str) -> String {
        let mut out: Vec<String> = vec![];
        for t in word(w) {
            let (p, _, stress, _) = PHNIDToPhoneme(t);
            let name = NAMES.iter().find(|n| n.0 == p).unwrap().1;
            out.push(if stress > 0 {
                format!("{}{}", name, stress)
            } else {
                String::from(name)
            });
        }
        out.join(" ")
    }

    fn reads_all(cases: &[(&str, &str)]) {
        for &(w, want) in cases {
            assert_eq!(phones(w), want, "{}", w);
        }
    }

    #[test]
    fn a_hum_is_hummed_and_a_name_in_capitals_spelled() {
        let hum = vec![stressed_token(M, 0).unwrap()];
        for text in ["mmm", "hmm", "Hmm", "mm"] {
            assert_eq!(word(text), hum, "{}", text);
        }
        for text in ["HM", "m"] {
            assert_ne!(word(text), hum, "{}", text);
        }
    }

    #[test]
    fn letters_follow_the_spelling_rules() {
        reads_all(&[
            ("hola", "o1 l a"),
            ("mañana", "m a n y a1 n a"),
            ("queso", "kk e1 s o"),
            ("guerra", "g e1 rr a"),
            ("pingüino", "pp i n g w i1 n o"),
            ("gente", "hh e1 n tt e"),
            ("jugo", "hh u1 g o"),
            ("cielo", "s y e1 l o"),
            ("zapato", "s a pp a1 tt o"),
            ("casa", "kk a1 s a"),
            ("vaca", "b a1 kk a"),
            ("lluvia", "y u1 b y a"),
            ("ayer", "a y e1 dx"),
            ("chico", "ch i1 kk o"),
            ("escena", "e s e1 n a"),
            ("acción", "a kk s y o1 n"),
            ("examen", "e kk s a1 m e n"),
            ("xilófono", "s i l o1 f o n o"),
            ("deshacer", "d e s a s e1 dx"),
            ("show", "sh o1 w"),
            ("psicólogo", "s i kk o1 l o g o"),
            ("agua", "a1 g w a"),
            ("guitarra", "g i tt a1 rr a"),
        ]);
    }

    #[test]
    fn an_r_is_trilled_when_doubled_at_a_word_start_and_after_l_n_or_s() {
        reads_all(&[
            ("caro", "kk a1 dx o"),
            ("perro", "pp e1 rr o"),
            ("Rojo", "rr o1 hh o"),
            ("alrededor", "a l rr e d e d o1 dx"),
            ("honra", "o1 n rr a"),
            ("Israel", "i s rr a e1 l"),
            ("tres", "tt dx e1 s"),
            ("carta", "kk a1 dx tt a"),
        ]);
    }

    #[test]
    fn an_unaccented_i_or_u_glides_next_to_a_vowel() {
        reads_all(&[
            ("bueno", "b w e1 n o"),
            ("aire", "a1 y dx e"),
            ("auto", "a1 w tt o"),
            ("ciudad", "s y u d a1 d"),
            ("cuidado", "kk w i d a1 d o"),
            ("día", "d i1 a"),
            ("país", "pp a i1 s"),
            ("baúl", "b a u1 l"),
            ("hueso", "w e1 s o"),
            ("hielo", "y e1 l o"),
            ("muy", "m u1 y"),
            ("buey", "b w e1 y"),
            ("y", "i"),
            ("estoy", "e s tt o1 y"),
            ("teatro", "tt e a1 tt dx o"),
            ("yo", "y o1"),
        ]);
    }

    #[test]
    fn stress_follows_the_accent_mark_or_the_ending() {
        reads_all(&[
            ("canción", "kk a n s y o1 n"),
            ("reloj", "rr e l o1 hh"),
            ("usted", "u s tt e1 d"),
            ("hablan", "a1 b l a n"),
            ("lunes", "l u1 n e s"),
            ("árbol", "a1 dx b o l"),
            ("fácilmente", "f a2 s i l m e1 n tt e"),
            ("aumente", "a w m e1 n tt e"),
        ]);
    }

    #[test]
    fn a_few_words_are_respelled() {
        reads_all(&[
            ("México", "m e1 hh i kk o"),
            ("mexicana", "m e hh i kk a1 n a"),
            ("Oaxaca", "o a hh a1 kk a"),
        ]);
    }

    #[test]
    fn capitals_read_like_small_letters() {
        for (big, small) in [("ÁRBOL", "árbol"), ("PELIGRO", "peligro"), ("NIÑO", "niño")] {
            assert_eq!(phones(big), phones(small));
        }
    }

    #[test]
    fn every_word_with_letters_is_said() {
        // foreign words by the same rules, words with no vowel by their letters' names
        for w in [
            "WhatsApp", "k", "w", "km", "pizza", "Müller", "façade", "h", "Straße", "qu", "gu",
        ] {
            assert!(
                word(w).iter().any(|&t| is_plain_vowel(PHNIDToPhoneme(t).0)),
                "{} is silent",
                w
            );
        }
        assert_eq!(phones("km"), "kk a1 e1 m e");
        assert!(word("").is_empty() && word("...").is_empty());
    }

    #[test]
    fn function_words_have_no_stress() {
        assert_eq!(phones("para"), "pp a dx a");
        assert!(is_function_word("Que") && !is_function_word("qué"));
    }
}
