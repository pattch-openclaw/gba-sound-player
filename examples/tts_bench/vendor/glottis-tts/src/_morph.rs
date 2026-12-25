/*

SUFFIX MATCHING

say a word the dictionary lacks as a known stem plus an inflection or a
common suffix. a stem is known if the dictionary has it, or if it's a word
the letter-to-sound tree says right (the KNOWN hashes).

mirrors compose() in tools/build_lexicon.py

*/
use crate::_known::*;
use crate::_lts;
use alloc::{
    format,
    string::{String, ToString},
    vec,
    vec::Vec,
};

const MIN_STEM: usize = 3;

// how a suffix changes the stem's spelling (Way), and the suffix's phones (Ending)
#[derive(Clone, Copy)]
enum Way {
    ShortAddE,
    Same,
    AddE,
    AddY,
    IToY,
    Undouble,
    Sibilant,
}
#[derive(Clone, Copy)]
enum Ending {
    Phones(&'static [u8]),
    S,
    Ed,
}

const SUFFIXES: [(&str, &[Way], Ending); 11] = [
    (
        "ness",
        &[Way::Same, Way::IToY],
        Ending::Phones(&[PH_N, PH_AX, PH_S]),
    ),
    (
        "less",
        &[Way::Same, Way::IToY],
        Ending::Phones(&[PH_L, PH_AX, PH_S]),
    ),
    (
        "ful",
        &[Way::Same, Way::IToY],
        Ending::Phones(&[PH_F, PH_AX, PH_L]),
    ),
    (
        "ing",
        &[Way::ShortAddE, Way::Same, Way::AddE, Way::Undouble],
        Ending::Phones(&[PH_IX, PH_NG]),
    ),
    ("ies", &[Way::AddY], Ending::Phones(&[PH_Z])),
    ("ied", &[Way::AddY], Ending::Phones(&[PH_D])),
    (
        "ed",
        &[Way::ShortAddE, Way::Same, Way::AddE, Way::Undouble],
        Ending::Ed,
    ),
    ("'s", &[Way::Same], Ending::S),
    ("ly", &[Way::Same], Ending::Phones(&[PH_L, PH_IY])),
    ("es", &[Way::Sibilant], Ending::S),
    ("s", &[Way::Same], Ending::S),
];

fn fnv(w: &str) -> u32 {
    w.bytes().fold(0x811C9DC5u32, |h, b| {
        (h ^ b as u32).wrapping_mul(0x01000193)
    })
}

pub fn known(w: &str) -> bool {
    KNOWN.binary_search(&fnv(w)).is_ok()
}

// one syllable with a single vowel letter and a single consonant after it ("slop", "quot"); it would double its
// last letter before -ed and -ing, so an undoubled one lost an e
fn is_short(s: &str) -> bool {
    let is_vowel = |c: &u8| b"aeiouy".contains(c);
    let Some((last, rest)) = s.as_bytes().split_last() else {
        return false;
    };
    let Some((vowel, onset)) = rest.split_last() else {
        return false;
    };
    let onset = onset.strip_suffix(b"qu").unwrap_or(onset);
    !is_vowel(last) && !b"wx".contains(last) && is_vowel(vowel) && !onset.iter().any(is_vowel)
}

fn stem(s: &str, way: Way) -> Option<String> {
    let b = s.as_bytes();
    match way {
        Way::ShortAddE => {
            if is_short(s) {
                stem(s, Way::AddE)
            } else {
                None
            }
        }
        Way::Same => Some(s.to_string()),
        Way::AddE => Some(format!("{}e", s)),
        Way::AddY => Some(format!("{}y", s)),
        Way::IToY => s.strip_suffix('i').map(|t| format!("{}y", t)),
        Way::Undouble => {
            let n = b.len();
            if n > 1 && b[n - 1] == b[n - 2] && !b"aeiouy".contains(&b[n - 1]) {
                Some(s[..n - 1].to_string())
            } else {
                None
            }
        }
        Way::Sibilant => {
            if ["s", "x", "z", "ch", "sh"].iter().any(|e| s.ends_with(e)) {
                Some(s.to_string())
            } else {
                None
            }
        }
    }
}

fn ending(e: Ending, stem: &[u8]) -> Vec<u8> {
    let kind = stem.last().map_or(0, |&p| LAST_KIND[p as usize]);
    match e {
        Ending::Phones(p) => p.to_vec(),
        Ending::S => match kind {
            4 | 5 => vec![PH_IX, PH_Z],
            1 | 3 => vec![PH_S],
            _ => vec![PH_Z],
        },
        Ending::Ed => match kind {
            1 | 2 => vec![PH_IX, PH_D],
            3 | 4 => vec![PH_T],
            _ => vec![PH_D],
        },
    }
}

// look up a stem's phones: the dictionary's, or the tree's for a known word
fn lookup(w: &str, dict: &mut dyn FnMut(&str) -> Option<Vec<u8>>) -> Option<Vec<u8>> {
    if let Some(p) = dict(w)
        && !p.is_empty()
    {
        return Some(p);
    }
    if known(w) {
        let p = _lts::word(&w.bytes().map(_lts::letter_code).collect::<Vec<u8>>());
        if !p.is_empty() {
            return Some(p);
        }
    }
    None
}

// build phone classes for a lowercase word from a known stem and up to `depth` suffixes, or None
pub fn compose(
    w: &str,
    dict: &mut dyn FnMut(&str) -> Option<Vec<u8>>,
    depth: u32,
) -> Option<Vec<u8>> {
    let p = lookup(w, dict);
    if p.is_some() || depth == 0 {
        return p;
    }
    for &(suf, ways, e) in SUFFIXES.iter() {
        if w.len() >= suf.len() + MIN_STEM && w.ends_with(suf) {
            let base = &w[..w.len() - suf.len()];
            for &way in ways {
                if let Some(respelled) = stem(base, way)
                    && let Some(mut phones) = compose(&respelled, dict, depth - 1)
                {
                    let tail = ending(e, &phones);
                    phones.extend(tail);
                    return Some(phones);
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::_dread::dictreader;

    #[test]
    fn matches_the_builder() {
        let mut r = dictreader::new();
        for &(w, want) in SAMPLES.iter() {
            let got = compose(w, &mut |s| r.lookup(s), 2);
            assert_eq!(got.as_deref(), Some(want), "{}", w);
        }
    }

    #[test]
    fn suffix_follows_the_stems_last_sound() {
        // -s: cat s, dog z, kiss ix z; -ed: want ix d, kiss t, hug d
        assert_eq!(ending(Ending::S, &[PH_T]), vec![PH_S]);
        assert_eq!(ending(Ending::S, &[PH_D]), vec![PH_Z]);
        assert_eq!(ending(Ending::S, &[PH_S]), vec![PH_IX, PH_Z]);
        assert_eq!(ending(Ending::Ed, &[PH_T]), vec![PH_IX, PH_D]);
        assert_eq!(ending(Ending::Ed, &[PH_S]), vec![PH_T]);
        assert_eq!(ending(Ending::Ed, &[PH_N]), vec![PH_D]);
    }

    fn say(w: &str) -> Vec<u8> {
        let mut r = dictreader::new();
        compose(w, &mut |s| r.lookup(s), 2).unwrap_or_default()
    }

    #[test]
    fn an_undoubled_short_stem_lost_an_e() {
        assert_eq!(say("sloped"), [say("slope"), vec![PH_T]].concat());
        assert_eq!(say("poled"), [say("pole"), vec![PH_D]].concat());
        assert_eq!(say("slopped"), [say("slop"), vec![PH_T]].concat());
    }

    #[test]
    fn homophones_sound_the_same() {
        for (a, b) in [
            ("tern", "turn"),
            ("thyme", "time"),
            ("hertz", "hurts"),
            ("caul", "call"),
            ("rheum", "room"),
            ("fiancee", "fiance"),
            ("cession", "session"),
            ("betel", "beetle"),
        ] {
            assert_eq!(say(a), say(b), "{} and {}", a, b);
        }
    }

    #[test]
    fn unknown_stem_is_left_to_the_tree() {
        let mut r = dictreader::new();
        assert!(compose("zorblats", &mut |s| r.lookup(s), 2).is_none());
    }
}
