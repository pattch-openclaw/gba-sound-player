/*

INLINE COMMANDS

commands written in the text as [[name args]]. the normalizer passes each
one on between its command marks ([[spell ...]] it reads itself); this
reads them, and the speaker applies them where they stand.

    [[pause 300]]           silence in ms; inside a sentence it is a phrase break
    [[rate 1.5]]            speaking rate, 0.5 to 4, from the next word on
    [[voice 2]]             voice 0 to 7, from the next word on
    [[mark 5]]              tells the sink when the next word starts
    [[f1 110]] to [[f4 90]] a formant (f4: F4 and up) at this percent of the male voice's, 50 to 200
    [[ph hh ah1 l ow1]]     a word in phones, a stress digit on each vowel (none: unstressed);
                            "/" between words, "_" a pause. a phone may take <ms>, <ms,key> or <,key>:
                            its length, and a MIDI key (60 is middle C) it is sung on

*/
use crate::_dur::{MAX_RATE, MIN_RATE};
use crate::_phone::*;
use crate::_utt::is_vowel;
use crate::_vtm::VOICES;
use alloc::{format, string::String, vec, vec::Vec};

pub struct Phone {
    pub phone: u8,
    pub stress: u8,       // 0, 1 primary, 2 secondary
    pub ms: Option<f32>,  // its length, in place of the duration rules'
    pub key: Option<f32>, // a MIDI key it is sung on
}

pub enum Command {
    Pause(Option<f32>), // ms; None: a comma's pause
    Rate(f32),
    Voice(usize),
    Mark(u32),           // a place in the text, by the caller's number
    Formant(usize, f32), // formant 1 to 4 (4: F4 and up), percent of the male voice's
    Word(Vec<Phone>),    // a word given in phones
}

const MAX_PAUSE_MS: f32 = 60_000.0;
const MIN_FORMANT: f32 = 50.0;
const MAX_FORMANT: f32 = 200.0;
const MAX_PHONE_MS: f32 = 10_000.0;
const MIN_KEY: f32 = 24.0; // C1
const MAX_KEY: f32 = 108.0; // C8

const PHONES: [(&str, u8); 54] = [
    ("aa", AA),
    ("ae", AE),
    ("ah", AH),
    ("ao", AO),
    ("aw", AW),
    ("ax", AX),
    ("axr", AXR),
    ("ay", AY),
    ("b", B),
    ("ch", CH),
    ("d", D),
    ("dh", DH),
    ("eh", EH),
    ("er", ER),
    ("ey", EY),
    ("f", F),
    ("g", G),
    ("hh", HH),
    ("ih", IH),
    ("ix", IX),
    ("iy", IY),
    ("jh", JH),
    ("k", K),
    ("l", L),
    ("m", M),
    ("n", N),
    ("ng", NG),
    ("ow", OW),
    ("oy", OY),
    ("p", P),
    ("r", R),
    ("s", S),
    ("sh", SH),
    ("t", T),
    ("th", TH),
    ("uh", UH),
    ("uw", UW),
    ("v", V),
    ("w", W),
    ("y", Y),
    ("z", Z),
    ("zh", ZH),
    ("a", A),
    ("e", E),
    ("i", I),
    ("o", O),
    ("u", U),
    ("pp", PP),
    ("tt", TT),
    ("kk", KK),
    ("bh", BH),
    ("gh", GH),
    ("dx", DX),
    ("rr", RR),
];

// read one command's text; a [[ph]] gives a command for each word and pause in it
pub fn parse(text: &str) -> Result<Vec<Command>, String> {
    let mut args = text.split_whitespace();
    let name = args.next().ok_or("an empty command")?.to_ascii_lowercase();
    let command = match name.as_str() {
        "pause" => Command::Pause(Some(one_number(&mut args, 0.0, MAX_PAUSE_MS)?)),
        "rate" => Command::Rate(one_number(&mut args, MIN_RATE, MAX_RATE)?),
        "voice" => Command::Voice(voice_number(&mut args)?),
        "mark" => Command::Mark(mark_number(&mut args)?),
        "f1" | "f2" | "f3" | "f4" => {
            let formant = (name.as_bytes()[1] - b'0') as usize;
            Command::Formant(formant, one_number(&mut args, MIN_FORMANT, MAX_FORMANT)?)
        }
        "ph" => return phone_words(args),
        _ => return Err(format!("no command named {}", name)),
    };
    Ok(vec![command])
}

// the command's only argument
fn only_arg<'a>(args: &mut impl Iterator<Item = &'a str>) -> Result<&'a str, String> {
    let arg = args.next().ok_or("an argument is missing")?;
    if args.next().is_some() {
        return Err(String::from("too many arguments"));
    }
    Ok(arg)
}

// the command's only argument, a number from lo to hi
fn one_number<'a>(
    args: &mut impl Iterator<Item = &'a str>,
    lo: f32,
    hi: f32,
) -> Result<f32, String> {
    number(only_arg(args)?, lo, hi)
}

fn number(arg: &str, lo: f32, hi: f32) -> Result<f32, String> {
    match arg.parse::<f32>() {
        Ok(x) if (lo..=hi).contains(&x) => Ok(x),
        Ok(_) => Err(format!("{} is outside {} to {}", arg, lo, hi)),
        Err(_) => Err(format!("{} is not a number", arg)),
    }
}

fn voice_number<'a>(args: &mut impl Iterator<Item = &'a str>) -> Result<usize, String> {
    let arg = only_arg(args)?;
    match arg.parse::<usize>() {
        Ok(n) if n < VOICES.len() => Ok(n),
        _ => Err(format!(
            "{} is not a voice from 0 to {}",
            arg,
            VOICES.len() - 1
        )),
    }
}

fn mark_number<'a>(args: &mut impl Iterator<Item = &'a str>) -> Result<u32, String> {
    let arg = only_arg(args)?;
    arg.parse::<u32>()
        .map_err(|_| format!("{} is not a mark number", arg))
}

// the words and pauses of a [[ph]]
fn phone_words<'a>(args: impl Iterator<Item = &'a str>) -> Result<Vec<Command>, String> {
    let mut commands: Vec<Command> = Vec::new();
    let mut word: Vec<Phone> = Vec::new();
    for arg in args {
        // "/" may stand alone or end and start phones ("ow1/w")
        for (k, piece) in arg.split('/').enumerate() {
            if k > 0 {
                end_word(&mut word, &mut commands);
            }
            if piece.is_empty() {
                continue;
            }
            let (name, ms, key) = split_timing(piece)?;
            if name == "_" {
                if key.is_some() {
                    return Err(String::from("a pause has no key"));
                }
                end_word(&mut word, &mut commands);
                commands.push(Command::Pause(ms));
            } else {
                word.push(phone(name, ms, key)?);
            }
        }
    }
    end_word(&mut word, &mut commands);
    if commands.is_empty() {
        return Err(String::from("no phones"));
    }
    Ok(commands)
}

fn end_word(word: &mut Vec<Phone>, commands: &mut Vec<Command>) {
    if !word.is_empty() {
        commands.push(Command::Word(core::mem::take(word)));
    }
}

// "ah1<300,67>" as its name, ms and key
fn split_timing(piece: &str) -> Result<(&str, Option<f32>, Option<f32>), String> {
    let Some((name, rest)) = piece.split_once('<') else {
        return Ok((piece, None, None));
    };
    let inner = rest
        .strip_suffix('>')
        .ok_or(format!("{} has no closing >", piece))?;
    let (ms, key) = inner.split_once(',').unwrap_or((inner, ""));
    let ms = if ms.is_empty() {
        None
    } else {
        Some(number(ms, 1.0, MAX_PHONE_MS)?)
    };
    let key = if key.is_empty() {
        None
    } else {
        Some(number(key, MIN_KEY, MAX_KEY)?)
    };
    Ok((name, ms, key))
}

// "ah1" as a phone: its name and a stress digit if a vowel
fn phone(name: &str, ms: Option<f32>, key: Option<f32>) -> Result<Phone, String> {
    let lower = name.to_ascii_lowercase();
    let (base, stress) = match lower.as_bytes().last() {
        Some(&d @ b'0'..=b'2') => (&lower[..lower.len() - 1], d - b'0'),
        _ => (lower.as_str(), 0),
    };
    let &(_, p) = PHONES
        .iter()
        .find(|(n, _)| *n == base)
        .ok_or(format!("no phone named {}", name))?;
    if stress > 0 && !is_vowel(p) {
        return Err(format!("{} is not a vowel, so takes no stress", name));
    }
    Ok(Phone {
        phone: p,
        stress,
        ms,
        key,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_setting() {
        assert!(matches!(parse("rate 1.5").unwrap()[..], [Command::Rate(r)] if r == 1.5));
        assert!(matches!(parse("Voice 2").unwrap()[..], [Command::Voice(2)]));
        assert!(matches!(parse("f4 90").unwrap()[..], [Command::Formant(4, f)] if f == 90.0));
        assert!(matches!(parse("mark 5").unwrap()[..], [Command::Mark(5)]));
        assert!(
            matches!(parse("pause 300").unwrap()[..], [Command::Pause(Some(ms))] if ms == 300.0)
        );
    }

    #[test]
    fn rejects_a_bad_setting() {
        for bad in [
            "",
            "raet 2",
            "rate",
            "rate 5",
            "rate fast",
            "rate 1 2",
            "voice 8",
            "voice 1.5",
            "mark -1",
            "f1 20",
            "f5 100",
        ] {
            assert!(parse(bad).is_err(), "{:?} was read", bad);
        }
    }

    #[test]
    fn reads_words_and_pauses_in_phones() {
        let commands = parse("ph hh ax0 l ow1/w er1<300,67> l d _<200> ah1<,64.5>").unwrap();
        assert_eq!(commands.len(), 4);
        let Command::Word(hello) = &commands[0] else {
            panic!("not a word")
        };
        let phones: Vec<(u8, u8)> = hello.iter().map(|p| (p.phone, p.stress)).collect();
        assert_eq!(phones, [(HH, 0), (AX, 0), (L, 0), (OW, 1)]);
        let Command::Word(world) = &commands[1] else {
            panic!("not a word")
        };
        assert_eq!((world[1].ms, world[1].key), (Some(300.0), Some(67.0)));
        assert!(matches!(commands[2], Command::Pause(Some(ms)) if ms == 200.0));
        let Command::Word(ah) = &commands[3] else {
            panic!("not a word")
        };
        assert_eq!((ah[0].ms, ah[0].key), (None, Some(64.5)));
    }

    #[test]
    fn rejects_bad_phones() {
        for bad in [
            "ph",
            "ph xx",
            "ph t1",
            "ph aa3",
            "ph aa<300",
            "ph aa<0>",
            "ph aa<,200>",
            "ph _<100,60>",
        ] {
            assert!(parse(bad).is_err(), "{:?} was read", bad);
        }
    }

    #[test]
    fn every_phone_has_a_token_at_each_stress_it_takes() {
        for &(name, p) in &PHONES {
            let stresses: &[u8] = if is_vowel(p) { &[0, 1, 2] } else { &[0] };
            for &s in stresses {
                assert!(
                    crate::stressed_token(p, s).is_some(),
                    "{}{} has no token",
                    name,
                    s
                );
            }
        }
    }
}
