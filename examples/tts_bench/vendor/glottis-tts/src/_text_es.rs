/*

SPANISH TEXT NORMALIZER

turns spanish text into words and pause marks with a space after each, in
the form the english normalizer gives: an inline command goes on between
its command marks. accents and ñ are kept.

numbers, dates, times, money, units, common abbreviations and symbols are
written out as words, and [[spell]] as the names of its letters.

a mark is only written after a word, so "¿?" or "..." alone says nothing. a
text of one symbol says its name.

*/
use crate::_lts_es::{is_function_word, letter_name};
use crate::_text::{COMMAND_END, COMMAND_START};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

// how a number ending in one is said: alone ("veintiuno"), or before a noun ("veintiún años", "veintiuna casas")
#[derive(Clone, Copy, PartialEq)]
enum One {
    Alone,
    Masculine,
    Feminine,
}

struct Money {
    one: &'static str,
    many: &'static str,
    cent: &'static str,
    cents: &'static str,
}
const PESO: Money = Money {
    one: "peso",
    many: "pesos",
    cent: "centavo",
    cents: "centavos",
};
const DOLLAR: Money = Money {
    one: "dólar",
    many: "dólares",
    cent: "centavo",
    cents: "centavos",
};
const EURO: Money = Money {
    one: "euro",
    many: "euros",
    cent: "céntimo",
    cents: "céntimos",
};

// before or after the amount
const MONEY_SIGNS: [(&str, Money); 7] = [
    ("US$", DOLLAR),
    ("USD", DOLLAR),
    ("MX$", PESO),
    ("MXN", PESO),
    ("EUR", EURO),
    ("$", PESO),
    ("€", EURO),
];
const MAGNITUDES: [&str; 5] = ["mil", "millón", "millones", "billón", "billones"];

// what may follow a number: as written, said after one, said after any other. the longer of two alike goes first
const UNITS: [(&str, &str, &str, One); 16] = [
    ("%", "por ciento", "por ciento", One::Alone),
    (
        "°C",
        "grado centígrado",
        "grados centígrados",
        One::Masculine,
    ),
    ("°", "grado", "grados", One::Masculine),
    (
        "km/h",
        "kilómetro por hora",
        "kilómetros por hora",
        One::Masculine,
    ),
    ("km", "kilómetro", "kilómetros", One::Masculine),
    ("m", "metro", "metros", One::Masculine),
    ("cm", "centímetro", "centímetros", One::Masculine),
    ("mm", "milímetro", "milímetros", One::Masculine),
    ("kg", "kilo", "kilos", One::Masculine),
    ("g", "gramo", "gramos", One::Masculine),
    ("l", "litro", "litros", One::Masculine),
    ("ml", "mililitro", "mililitros", One::Masculine),
    ("h", "hora", "horas", One::Feminine),
    ("hrs", "hora", "horas", One::Feminine),
    ("min", "minuto", "minutos", One::Masculine),
    ("seg", "segundo", "segundos", One::Masculine),
];

struct Abbreviation {
    written: &'static str, // in small letters, without its last dot
    said: &'static str,
    title: bool, // a name follows, so its dot never ends the sentence
}
const fn title(written: &'static str, said: &'static str) -> Abbreviation {
    Abbreviation {
        written,
        said,
        title: true,
    }
}
const fn short(written: &'static str, said: &'static str) -> Abbreviation {
    Abbreviation {
        written,
        said,
        title: false,
    }
}
const ABBREVIATIONS: [Abbreviation; 24] = [
    title("sr", "señor"),
    title("sra", "señora"),
    title("srta", "señorita"),
    title("sres", "señores"),
    title("dr", "doctor"),
    title("dra", "doctora"),
    title("prof", "profesor"),
    title("lic", "licenciado"),
    title("ing", "ingeniero"),
    title("av", "avenida"),
    title("núm", "número"),
    title("pág", "página"),
    title("tel", "teléfono"),
    short("ud", "usted"),
    short("uds", "ustedes"),
    short("etc", "etcétera"),
    short("ee. uu", "estados unidos"),
    short("ee.uu", "estados unidos"),
    short("eeuu", "estados unidos"),
    short("a. m", "a eme"),
    short("a.m", "a eme"),
    short("am", "a eme"),
    short("p. m", "pe eme"),
    short("p.m", "pe eme"),
];

const SYMBOLS: [(char, &str); 6] = [
    ('&', "y"),
    ('@', "arroba"),
    ('+', "más"),
    ('=', "igual a"),
    ('#', "número"),
    ('%', "por ciento"),
];

// the names of symbols that are pauses, or nothing, among words
const LONE_SYMBOLS: [(char, &str); 33] = [
    ('.', "punto"),
    (',', "coma"),
    (';', "punto y coma"),
    (':', "dos puntos"),
    ('…', "puntos suspensivos"),
    ('¿', "abre interrogación"),
    ('?', "cierra interrogación"),
    ('¡', "abre exclamación"),
    ('!', "cierra exclamación"),
    ('(', "abre paréntesis"),
    (')', "cierra paréntesis"),
    ('[', "abre corchete"),
    (']', "cierra corchete"),
    ('{', "abre llave"),
    ('}', "cierra llave"),
    ('«', "abre comillas"),
    ('»', "cierra comillas"),
    ('"', "comillas"),
    ('\'', "apóstrofo"),
    ('-', "guion"),
    ('–', "raya"),
    ('—', "raya"),
    ('_', "guion bajo"),
    ('/', "barra"),
    ('\\', "barra invertida"),
    ('|', "barra vertical"),
    ('*', "asterisco"),
    ('<', "menor que"),
    ('>', "mayor que"),
    ('~', "virgulilla"),
    ('°', "grado"),
    ('$', "signo de pesos"),
    ('€', "euro"),
];

const MONTHS: [&str; 12] = [
    "enero",
    "febrero",
    "marzo",
    "abril",
    "mayo",
    "junio",
    "julio",
    "agosto",
    "septiembre",
    "octubre",
    "noviembre",
    "diciembre",
];

const SMALL: [&str; 30] = [
    "cero",
    "uno",
    "dos",
    "tres",
    "cuatro",
    "cinco",
    "seis",
    "siete",
    "ocho",
    "nueve",
    "diez",
    "once",
    "doce",
    "trece",
    "catorce",
    "quince",
    "dieciséis",
    "diecisiete",
    "dieciocho",
    "diecinueve",
    "veinte",
    "veintiuno",
    "veintidós",
    "veintitrés",
    "veinticuatro",
    "veinticinco",
    "veintiséis",
    "veintisiete",
    "veintiocho",
    "veintinueve",
];
const TENS: [&str; 7] = [
    "treinta",
    "cuarenta",
    "cincuenta",
    "sesenta",
    "setenta",
    "ochenta",
    "noventa",
];
// without the last letter: "os" for a masculine noun, "as" for a feminine one
const HUNDREDS: [&str; 8] = [
    "doscient",
    "trescient",
    "cuatrocient",
    "quinient",
    "seiscient",
    "setecient",
    "ochocient",
    "novecient",
];
const SCALES: [(u64, &str, &str); 3] = [
    (1_000_000_000_000_000_000, "trillón", "trillones"),
    (1_000_000_000_000, "billón", "billones"),
    (1_000_000, "millón", "millones"),
];
// a half to a tenth
const PARTS: [&str; 9] = [
    "medio", "tercio", "cuarto", "quinto", "sexto", "séptimo", "octavo", "noveno", "décimo",
];
const ORDINALS: [&str; 10] = [
    "primer", "segund", "tercer", "cuart", "quint", "sext", "séptim", "octav", "noven", "décim",
];

// ---------- the text ----------

pub fn normalize(text: &str) -> String {
    let text = compose(text);
    let is_lone_symbol = is_lone_symbol(&text);
    let mut reader = Reader {
        rest: &text,
        before: ' ',
        out: String::new(),
        spoken: false,
        is_lone_symbol,
    };
    while let Some(c) = reader.rest.chars().next() {
        if reader.command() || reader.number() || reader.abbreviation() || reader.word() {
            continue;
        }
        reader.symbol(c);
    }
    reader.out
}

// one symbol and nothing else to say: only commands that say nothing may stand around it
fn is_lone_symbol(text: &str) -> bool {
    let mut left = String::new();
    let mut rest = text;
    while let Some((before, (command, after))) = rest
        .split_once("[[")
        .and_then(|(before, r)| Some((before, r.split_once("]]")?)))
    {
        if command.trim().starts_with("ph ") || command.trim().starts_with("spell ") {
            return false;
        }
        left.push_str(before);
        rest = after;
    }
    left.push_str(rest);
    let mut chars = left.trim().chars();
    chars.next().is_some_and(|c| !c.is_alphanumeric()) && chars.next().is_none()
}

// letters written as a plain one and a combining accent, as one letter
fn compose(text: &str) -> String {
    const ACCENTS: [(char, &str, &str); 3] = [
        ('\u{301}', "aeiouAEIOU", "áéíóúÁÉÍÓÚ"),
        ('\u{303}', "nN", "ñÑ"),
        ('\u{308}', "uU", "üÜ"),
    ];
    let mut out = String::new();
    for c in text.chars() {
        if !matches!(c, '\u{300}'..='\u{36F}') {
            out.push(c);
            continue;
        }
        // an accent spanish doesn't have is dropped
        let Some((_, plain, accented)) = ACCENTS.iter().find(|a| a.0 == c) else {
            continue;
        };
        let Some(at) = out
            .chars()
            .last()
            .and_then(|last| plain.chars().position(|p| p == last))
        else {
            continue;
        };
        out.pop();
        out.extend(accented.chars().nth(at));
    }
    out
}

struct Reader<'a> {
    rest: &'a str, // the text still to read
    before: char,  // the character before it
    out: String,
    spoken: bool,         // a word since the last mark
    is_lone_symbol: bool, // the text is one symbol, to be named
}

// each of the readers below takes what it knows off the start of the text, or returns false and leaves it
impl<'a> Reader<'a> {
    fn take(&mut self, len: usize) -> &'a str {
        let (taken, rest) = self.rest.split_at(len);
        self.before = taken.chars().last().unwrap_or(self.before);
        self.rest = rest;
        taken
    }

    fn say(&mut self, words: &str) {
        self.out.push_str(words);
        self.out.push(' ');
        self.spoken = true;
    }

    fn pause(&mut self, mark: char) {
        if !self.spoken {
            return;
        }
        self.out.push(mark);
        self.out.push(' ');
        self.spoken = false;
    }

    fn command(&mut self) -> bool {
        // \[[ is written for a [[ that starts no command
        if self.before == '\\' {
            return false;
        }
        let Some((command, _)) = self
            .rest
            .strip_prefix("[[")
            .and_then(|r| r.split_once("]]"))
        else {
            return false;
        };
        self.take(command.len() + 4);
        let command = command.trim();
        if let Some(letters) = command.strip_prefix("spell ") {
            for c in letters.chars() {
                self.spell(c);
            }
            return true;
        }
        self.out.push(COMMAND_START as char);
        self.out.push_str(command);
        self.out.push(COMMAND_END as char);
        // phones given in a command are words too
        self.spoken |= command.starts_with("ph ");
        true
    }

    fn spell(&mut self, c: char) {
        if let Some(digit) = c.to_digit(10) {
            self.say(SMALL[digit as usize]);
        } else if let Some(name) = c.to_lowercase().next().and_then(letter_name) {
            self.say(name);
        }
    }

    fn word(&mut self) -> bool {
        let len = letters(self.rest).len();
        if len == 0 {
            return false;
        }
        let word = self.take(len);
        self.say(word);
        true
    }

    fn abbreviation(&mut self) -> bool {
        let found = ABBREVIATIONS.iter().find_map(|a| {
            let len = prefix_len(self.rest, a.written)?;
            (!starts_with_letter(&self.rest[len..])).then_some((a, len))
        });
        let Some((abbreviation, len)) = found else {
            return false;
        };
        self.take(len);
        self.say(abbreviation.said);
        if self.rest.starts_with('.') {
            self.take(1);
            let next = self.rest.trim_start().chars().next();
            let new_sentence = next.is_none_or(|c| c.is_uppercase() || matches!(c, '¿' | '¡'));
            if new_sentence && !abbreviation.title {
                self.pause('.');
            }
        }
        true
    }

    fn symbol(&mut self, c: char) {
        self.take(c.len_utf8());
        if self.is_lone_symbol
            && let Some((_, name)) = LONE_SYMBOLS.iter().find(|s| s.0 == c)
        {
            self.say(name);
        } else if let Some((_, said)) = SYMBOLS.iter().find(|s| s.0 == c) {
            self.say(said);
        } else if let Some(mark) = mark(c, self.rest) {
            self.pause(mark);
        }
    }

    // a number with its sign, money sign, unit or ordinal ending
    fn number(&mut self) -> bool {
        let signed = !self.before.is_alphanumeric() && self.rest.starts_with(['-', '−']);
        let start = if signed {
            self.rest.chars().next().map_or(0, char::len_utf8)
        } else {
            0
        };
        let text = &self.rest[start..];
        let read = if signed {
            None
        } else {
            date(text).or_else(|| time(text)).or_else(|| ordinal(text))
        };
        // "99/99/2026": no fraction in a longer row
        let after_slash = self.before == '/';
        let read = read
            .or_else(|| dotted(text))
            .or_else(|| if after_slash { None } else { fraction(text) });
        let Some((words, len)) = read.or_else(|| money(text)).or_else(|| quantity(text)) else {
            return false;
        };
        self.take(start + len);
        if signed {
            self.say("menos");
        }
        self.say(&words);
        true
    }
}

// the pause mark for a character that isn't part of a word
fn mark(c: char, rest: &str) -> Option<char> {
    let ends_here = rest.chars().next().is_none_or(|n| !n.is_alphanumeric());
    match c {
        '.' if ends_here => Some('.'), // not inside "www.ejemplo.com"
        '?' | '!' => Some(c),
        '…' => Some('.'),
        // ¿ and ¡ start a phrase of their own inside a sentence ("Hola, ¿cómo estás?")
        ',' | ';' | ':' | '(' | ')' | '—' | '¿' | '¡' => Some(','),
        _ => None,
    }
}

// ---------- pieces of the text ----------

// º and ª count as letters in unicode
fn is_letter(c: char) -> bool {
    c.is_alphabetic() && !matches!(c, 'º' | 'ª')
}
fn letters(text: &str) -> &str {
    &text[..text.find(|c| !is_letter(c)).unwrap_or(text.len())]
}
fn digits(text: &str) -> &str {
    &text[..text
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len())]
}
fn starts_with_letter(text: &str) -> bool {
    text.chars().next().is_some_and(is_letter)
}
fn starts_with_digit(text: &str) -> bool {
    text.starts_with(|c: char| c.is_ascii_digit())
}

// the length of what text starts with, if that is this in capitals or small letters
fn prefix_len(text: &str, small: &str) -> Option<usize> {
    let mut len = 0;
    let mut chars = text.chars();
    for want in small.chars() {
        let c = chars.next()?;
        if !c.to_lowercase().eq([want]) {
            return None;
        }
        len += c.len_utf8();
    }
    Some(len)
}

// the length of a space between a number and its unit
fn space_len(text: &str) -> usize {
    text.chars()
        .next()
        .filter(|c| matches!(c, ' ' | '\u{A0}' | '\u{202F}'))
        .map_or(0, char::len_utf8)
}

// ---------- numbers in the text ----------
// each gives the words, and the length of the text they stand for

struct Number<'a> {
    whole: String,                     // its digits, without the thousands marks
    decimals: Option<(char, &'a str)>, // the mark and the digits after it
    len: usize,
}

impl Number<'_> {
    // None if it is too long to say as a number, or starts with zeros like a code
    fn value(&self) -> Option<u64> {
        if self.whole.len() > 1 && self.whole.starts_with('0') {
            return None;
        }
        self.whole.parse().ok()
    }
    fn is_one(&self) -> bool {
        self.whole == "1" && self.decimals.is_none()
    }
    fn words(&self, one: One) -> String {
        let Some((mark, decimals)) = self.decimals else {
            return whole(&self.whole, one);
        };
        let mark = if mark == ',' { "coma" } else { "punto" };
        let said = if decimals.len() <= 2 {
            whole(decimals, One::Alone)
        } else {
            one_by_one(decimals)
        };
        format!("{} {} {}", whole(&self.whole, One::Alone), mark, said)
    }
}

// a dot, comma or narrow space followed by exactly three digits marks the thousands;
// any other dot or comma the decimals
fn number(text: &str) -> Option<Number<'_>> {
    let first = digits(text);
    if first.is_empty() {
        return None;
    }
    let mut whole = String::from(first);
    let mut len = first.len();
    let mut thousands: Option<char> = None;
    while let Some(c) = text[len..].chars().next() {
        if first.len() > 3 || first.starts_with('0') {
            break;
        }
        if !matches!(c, '.' | ',' | '\u{A0}' | '\u{202F}') || thousands.is_some_and(|t| t != c) {
            break;
        }
        let group = digits(&text[len + c.len_utf8()..]);
        if group.len() != 3 {
            break;
        }
        whole.push_str(group);
        len += c.len_utf8() + 3;
        thousands = Some(c);
    }
    let mut decimals = None;
    if let Some(c @ ('.' | ',')) = text[len..].chars().next()
        && thousands != Some(c)
    {
        let after = digits(&text[len + 1..]);
        if !after.is_empty() {
            decimals = Some((c, after));
            len += 1 + after.len();
        }
    }
    Some(Number {
        whole,
        decimals,
        len,
    })
}

// "192.168.1.1", "2.0.1": three numbers or more with dots between, unless the dots mark thousands
fn dotted(text: &str) -> Option<(String, usize)> {
    let mut parts = Vec::from([digits(text)]);
    let mut len = parts[0].len();
    while let Some(rest) = text[len..].strip_prefix('.')
        && starts_with_digit(rest)
    {
        let part = digits(rest);
        len += 1 + part.len();
        parts.push(part);
    }
    if parts[0].is_empty() || parts.len() < 3 {
        return None;
    }
    let is_thousands = parts[0].len() <= 3 && parts[1..].iter().all(|p| p.len() == 3);
    if is_thousands && !is_address(&parts) {
        return None;
    }
    let said: Vec<String> = parts.iter().map(|p| whole(p, One::Alone)).collect();
    Some((said.join(" punto "), len))
}

// a network address: four numbers up to 255
fn is_address(parts: &[&str]) -> bool {
    parts.len() == 4
        && parts
            .iter()
            .all(|p| (p.len() == 1 || !p.starts_with('0')) && p.parse::<u8>().is_ok())
}

// "3/4" as "tres cuartos"; two numbers that are no simple fraction with the slash named: "24/7"
fn fraction(text: &str) -> Option<(String, usize)> {
    let above = digits(text);
    let below = digits(text[above.len()..].strip_prefix('/')?);
    let len = above.len() + 1 + below.len();
    if above.is_empty() || below.is_empty() {
        return None;
    }
    if text[len..].starts_with(|c: char| c == '/' || c.is_alphanumeric()) {
        return None;
    }
    if let (Ok(n), Ok(d)) = (above.parse::<u64>(), below.parse::<usize>())
        && n > 0
        && n < d as u64
        && d <= 10
    {
        let plural = if n > 1 { "s" } else { "" };
        return Some((
            format!("{} {}{}", cardinal(n, One::Masculine), PARTS[d - 2], plural),
            len,
        ));
    }
    Some((
        format!(
            "{} barra {}",
            whole(above, One::Alone),
            whole(below, One::Alone)
        ),
        len,
    ))
}

// a number by itself or with its unit: "21 años", "50%", "3,5 km"
fn quantity(text: &str) -> Option<(String, usize)> {
    let n = number(text)?;
    let after = &text[n.len..];
    let space = space_len(after);
    for (written, one, many, gender) in UNITS {
        let Some(rest) = after[space..].strip_prefix(written) else {
            continue;
        };
        if rest.starts_with(char::is_alphanumeric) {
            continue;
        }
        let unit = if n.is_one() { one } else { many };
        return Some((
            format!("{} {}", n.words(gender), unit),
            n.len + space + written.len(),
        ));
    }
    if n.is_one() && names_a_month(after) {
        return Some((String::from("primero"), n.len));
    }
    Some((n.words(before_noun(&n, after)), n.len))
}

// "1 de enero"
fn names_a_month(after: &str) -> bool {
    let Some(month) = after.strip_prefix(" de ") else {
        return false;
    };
    MONTHS.contains(&letters(month).to_lowercase().as_str())
}

// the form of a number before what follows it: a noun, by its ending, or anything else
fn before_noun(n: &Number, after: &str) -> One {
    const NOT_NOUNS: [&str; 6] = ["es", "más", "menos", "después", "además", "entonces"];
    const FEMININE: [&str; 10] = [
        "a", "as", "ción", "ciones", "sión", "siones", "dad", "dades", "vez", "veces",
    ];
    const MASCULINE_IN_A: [&str; 9] = [
        "día", "problema", "programa", "sistema", "tema", "idioma", "poema", "mapa", "planeta",
    ];
    let space = space_len(after);
    let noun = letters(&after[space..]).to_lowercase();
    if noun == "mil" {
        return One::Masculine;
    }
    // after any number but one the noun is plural, which tells it from most other words
    let fits = n.is_one() || noun.ends_with('s');
    if space == 0
        || noun.is_empty()
        || !fits
        || is_function_word(&noun)
        || NOT_NOUNS.contains(&noun.as_str())
    {
        return One::Alone;
    }
    let singular = noun.strip_suffix('s').unwrap_or(&noun);
    let feminine =
        FEMININE.iter().any(|ending| noun.ends_with(ending)) && !MASCULINE_IN_A.contains(&singular);
    if feminine {
        One::Feminine
    } else {
        One::Masculine
    }
}

fn money_sign(text: &str) -> Option<(&'static Money, usize)> {
    let (sign, money) = MONEY_SIGNS.iter().find(|s| text.starts_with(s.0))?;
    // "USD", but not a word that starts with it
    if starts_with_letter(&text[sign.len()..]) {
        return None;
    }
    Some((money, sign.len()))
}

// "$20", "US$5.50", "€3 millones", "20 €"
fn money(text: &str) -> Option<(String, usize)> {
    if let Some((money, sign)) = money_sign(text) {
        let start = sign + space_len(&text[sign..]);
        let n = number(&text[start..])?;
        let after = &text[start + n.len..];
        let space = space_len(after);
        let magnitude = letters(&after[space..]);
        if space > 0 && MAGNITUDES.contains(&magnitude) {
            let of = if magnitude == "mil" { "" } else { "de " };
            let words = format!(
                "{} {} {}{}",
                n.words(One::Masculine),
                magnitude,
                of,
                money.many
            );
            return Some((words, start + n.len + space + magnitude.len()));
        }
        return Some((amount(&n, money), start + n.len));
    }
    let n = number(text)?;
    let start = n.len + space_len(&text[n.len..]);
    let (money, sign) = money_sign(&text[start..])?;
    // "20 $5": the sign belongs to the number after it
    if starts_with_digit(&text[start + sign..]) {
        return None;
    }
    Some((amount(&n, money), start + sign))
}

fn amount(n: &Number, money: &Money) -> String {
    let cents = match n.decimals {
        Some((_, digits)) if digits.len() == 2 => digits.parse::<u64>().unwrap_or(0),
        Some(_) => return format!("{} {}", n.words(One::Alone), money.many),
        None => 0,
    };
    let cent_name = if cents == 1 { money.cent } else { money.cents };
    let cents_said = format!("{} {}", cardinal(cents, One::Masculine), cent_name);
    let value = n.value();
    if value == Some(0) && cents > 0 {
        return cents_said;
    }
    let unit = if value == Some(1) {
        money.one
    } else {
        money.many
    };
    // "un millón de pesos"
    let of = if value.is_some_and(|v| v > 0 && v % 1_000_000 == 0) {
        "de "
    } else {
        ""
    };
    let said = format!("{} {}{}", whole(&n.whole, One::Masculine), of, unit);
    if cents > 0 {
        format!("{} con {}", said, cents_said)
    } else {
        said
    }
}

// a number of at most this many digits and this size, off the start of the text
fn small_number(text: &str, max_digits: usize, max: u64) -> Option<(u64, usize)> {
    let run = digits(text);
    if run.len() > max_digits {
        return None;
    }
    let n = run.parse().ok()?;
    (n <= max).then_some((n, run.len()))
}

// "3:45", "15:00", "3:45:10"
fn time(text: &str) -> Option<(String, usize)> {
    let (hour, hour_len) = small_number(text, 2, 24)?;
    let (minute, mut len) = sixtieths(&text[hour_len..])?;
    len += hour_len;
    let mut said = cardinal(hour, One::Feminine);
    let mut in_hours = false;
    if minute == 0 {
        in_hours = hour == 0 || hour > 12;
        said.push_str(if in_hours { " horas" } else { " en punto" });
    } else {
        if minute < 10 {
            said.push_str(" cero");
        }
        said = format!("{} {}", said, cardinal(minute, One::Alone));
    }
    if let Some((second, second_len)) = sixtieths(&text[len..]) {
        let unit = if second == 1 { "segundo" } else { "segundos" };
        said = format!("{} con {} {}", said, cardinal(second, One::Masculine), unit);
        len += second_len;
    }
    if text[len..].starts_with(|c: char| c == ':' || c.is_alphanumeric()) {
        return None;
    }
    // "15:30 h"
    let space = space_len(&text[len..]);
    if letters(&text[len + space..]) == "h" {
        len += space + 1;
        if !in_hours {
            said.push_str(" horas");
        }
    }
    Some((said, len))
}

// the minutes or seconds of a time, with the colon before them
fn sixtieths(text: &str) -> Option<(u64, usize)> {
    let (n, len) = small_number(text.strip_prefix(':')?, 2, 59)?;
    (len == 2).then_some((n, 3))
}

// "22/12/2026" or "22-12-2026": day, month, year
fn date(text: &str) -> Option<(String, usize)> {
    let (day, day_len) = small_number(text, 2, 31)?;
    let separator = text[day_len..]
        .chars()
        .next()
        .filter(|c| matches!(c, '/' | '-'))?;
    let (month, month_len) = small_number(&text[day_len + 1..], 2, 12)?;
    let year = digits(text[day_len + 1 + month_len..].strip_prefix(separator)?);
    let len = day_len + month_len + year.len() + 2;
    if day == 0 || month == 0 || !matches!(year.len(), 2 | 4) || text[len..].starts_with(separator)
    {
        return None;
    }
    let day = if day == 1 {
        String::from("primero")
    } else {
        cardinal(day, One::Alone)
    };
    Some((
        format!(
            "{} de {} de {}",
            day,
            MONTHS[month as usize - 1],
            whole(year, One::Alone)
        ),
        len,
    ))
}

// "1.º", "2ª", "3.er", "4to": first to tenth
fn ordinal(text: &str) -> Option<(String, usize)> {
    const ENDINGS: [(&str, &str); 14] = [
        ("º", "o"),
        ("ro", "o"),
        ("do", "o"),
        ("to", "o"),
        ("mo", "o"),
        ("vo", "o"),
        ("no", "o"),
        ("ª", "a"),
        ("ra", "a"),
        ("da", "a"),
        ("ta", "a"),
        ("ma", "a"),
        ("va", "a"),
        ("er", ""),
    ];
    let (n, mut len) = small_number(text, 2, ORDINALS.len() as u64)?;
    let stem = ORDINALS[(n as usize).checked_sub(1)?];
    if text[len..].starts_with('.') {
        len += 1;
    }
    let (written, said) = ENDINGS.iter().find(|e| text[len..].starts_with(e.0))?;
    len += written.len();
    if starts_with_letter(&text[len..]) {
        return None;
    }
    Some((format!("{}{}", stem, said), len))
}

// ---------- numbers as words ----------

// a run of digits: one by one if it starts with zeros like a code, or is too long to say as a number
fn whole(digits: &str, one: One) -> String {
    let is_code = digits.len() > 1 && digits.starts_with('0');
    match digits.parse::<u64>() {
        Ok(n) if !is_code => cardinal(n, one),
        _ => one_by_one(digits),
    }
}

fn one_by_one(digits: &str) -> String {
    let names: Vec<&str> = digits.bytes().map(|d| SMALL[(d - b'0') as usize]).collect();
    names.join(" ")
}

fn cardinal(n: u64, one: One) -> String {
    if n == 0 {
        return String::from(SMALL[0]);
    }
    let mut words: Vec<String> = Vec::new();
    let mut rest = n;
    for (scale, name, names) in SCALES {
        let count = rest / scale;
        rest %= scale;
        if count == 0 {
            continue;
        }
        below_million(count, One::Masculine, &mut words);
        words.push(String::from(if count == 1 { name } else { names }));
    }
    below_million(rest, one, &mut words);
    words.join(" ")
}

fn below_million(n: u64, one: One, words: &mut Vec<String>) {
    let thousands = n / 1000;
    // "mil", not "un mil"; and "veintiún mil", never "veintiuno mil"
    if thousands > 1 {
        below_thousand(
            thousands,
            if one == One::Alone {
                One::Masculine
            } else {
                one
            },
            words,
        );
    }
    if thousands > 0 {
        words.push(String::from("mil"));
    }
    below_thousand(n % 1000, one, words);
}

fn below_thousand(n: u64, one: One, words: &mut Vec<String>) {
    let (hundreds, rest) = ((n / 100) as usize, (n % 100) as usize);
    match hundreds {
        0 => {}
        1 => words.push(String::from(if rest == 0 { "cien" } else { "ciento" })),
        _ => words.push(format!(
            "{}{}",
            HUNDREDS[hundreds - 2],
            if one == One::Feminine { "as" } else { "os" }
        )),
    }
    let ones = |n: usize| match (n, one) {
        (1, One::Masculine) => "un",
        (1, One::Feminine) => "una",
        (21, One::Masculine) => "veintiún",
        (21, One::Feminine) => "veintiuna",
        _ => SMALL[n],
    };
    if rest >= 30 {
        words.push(String::from(TENS[rest / 10 - 3]));
        if rest % 10 > 0 {
            words.push(format!("y {}", ones(rest % 10)));
        }
    } else if rest > 0 {
        words.push(String::from(ones(rest)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reads_all(cases: &[(&str, &str)]) {
        for &(text, want) in cases {
            assert_eq!(normalize(text).trim_end(), want, "{:?}", text);
        }
    }

    #[test]
    fn words_and_marks_are_set_apart() {
        assert_eq!(normalize("Hola, ¿cómo estás?"), "Hola , cómo estás ? ");
        assert_eq!(
            normalize("¡Qué día! El niño (Juan) ríe..."),
            "Qué día ! El niño , Juan , ríe . "
        );
        assert_eq!(normalize("Bien ¿y tú?"), "Bien , y tú ? ");
    }

    #[test]
    fn marks_without_words_are_left_out() {
        assert_eq!(normalize("¿? ... ¡!"), "");
    }

    #[test]
    fn a_command_is_passed_on() {
        assert_eq!(
            normalize("uno [[rate 1.5]] dos"),
            "uno \u{1}rate 1.5\u{2}dos "
        );
        assert_eq!(normalize("[[ph o1 l a0]]."), "\u{1}ph o1 l a0\u{2}. ");
    }

    #[test]
    fn a_backslash_keeps_brackets_from_being_a_command() {
        assert_eq!(normalize("uno \\[[rate 2]] dos"), "uno rate dos dos ");
    }

    #[test]
    fn whole_numbers() {
        reads_all(&[
            ("0", "cero"),
            ("16", "dieciséis"),
            ("21", "veintiuno"),
            ("31", "treinta y uno"),
            ("100", "cien"),
            ("105", "ciento cinco"),
            ("500", "quinientos"),
            ("999", "novecientos noventa y nueve"),
            ("1000", "mil"),
            ("1.500", "mil quinientos"),
            ("1,500", "mil quinientos"),
            ("21.000", "veintiún mil"),
            ("2026", "dos mil veintiséis"),
            ("1.000.000", "un millón"),
            ("2,000,001", "dos millones uno"),
            ("1000000000", "mil millones"),
            ("3000000000000", "tres billones"),
            (
                "18446744073709551615",
                "dieciocho trillones cuatrocientos cuarenta y seis mil \
				setecientos cuarenta y cuatro \
				billones setenta y tres mil setecientos nueve millones quinientos cincuenta y un mil \
				seiscientos quince",
            ),
            ("007", "cero cero siete"),
            ("99999999999999999999", &["nueve"; 20].join(" ")),
        ]);
    }

    #[test]
    fn a_number_agrees_with_its_noun() {
        reads_all(&[
            ("21 años", "veintiún años"),
            ("1 año", "un año"),
            ("1 casa", "una casa"),
            ("21 personas", "veintiuna personas"),
            ("200 casas", "doscientas casas"),
            ("31 días", "treinta y un días"),
            ("21 veces", "veintiuna veces"),
            ("1 y 2", "uno y dos"),
            ("Son 21.", "Son veintiuno ."),
            ("21 mil", "veintiún mil"),
            ("el 21 es", "el veintiuno es"),
        ]);
    }

    #[test]
    fn decimals_signs_and_units() {
        reads_all(&[
            ("3,5", "tres coma cinco"),
            ("3.5", "tres punto cinco"),
            ("0,125", "cero coma uno dos cinco"),
            ("3,05", "tres coma cero cinco"),
            ("1.500,75", "mil quinientos coma setenta y cinco"),
            ("-4", "menos cuatro"),
            ("COVID-19", "COVID diecinueve"),
            ("50%", "cincuenta por ciento"),
            ("100 %", "cien por ciento"),
            ("21%", "veintiuno por ciento"),
            ("5 km", "cinco kilómetros"),
            ("1 kg", "un kilo"),
            ("90 km/h", "noventa kilómetros por hora"),
            ("-3 °C", "menos tres grados centígrados"),
            ("5 manzanas", "cinco manzanas"),
            ("1, 2, 3.", "uno , dos , tres ."),
        ]);
    }

    #[test]
    fn ordinals() {
        reads_all(&[
            ("1.º", "primero"),
            ("2.ª", "segunda"),
            ("3.er piso", "tercer piso"),
            ("4to", "cuarto"),
            ("10º", "décimo"),
            ("1 de mayo", "primero de mayo"),
            ("0º", "cero"),
            ("21.º", "veintiuno"),
            ("5 toros", "cinco toros"),
        ]);
    }

    #[test]
    fn money_amounts() {
        reads_all(&[
            ("$20", "veinte pesos"),
            ("$1", "un peso"),
            ("$21", "veintiún pesos"),
            ("MX$5", "cinco pesos"),
            ("US$5", "cinco dólares"),
            ("USD 5", "cinco dólares"),
            ("€3", "tres euros"),
            ("20 €", "veinte euros"),
            ("$20.50", "veinte pesos con cincuenta centavos"),
            ("$1,500.00", "mil quinientos pesos"),
            ("€0,01", "un céntimo"),
            ("$1.000.000", "un millón de pesos"),
            ("$3.5 millones", "tres punto cinco millones de pesos"),
            ("$20 mil", "veinte mil pesos"),
            ("-$5", "menos cinco pesos"),
        ]);
    }

    #[test]
    fn times_and_dates() {
        reads_all(&[
            ("3:45", "tres cuarenta y cinco"),
            ("1:05", "una cero cinco"),
            ("8:00", "ocho en punto"),
            ("15:00", "quince horas"),
            ("15:30 h", "quince treinta horas"),
            ("3:45 p. m.", "tres cuarenta y cinco pe eme ."),
            ("22/12/2026", "veintidós de diciembre de dos mil veintiséis"),
            ("1/5/2026", "primero de mayo de dos mil veintiséis"),
            ("22-12-26", "veintidós de diciembre de veintiséis"),
            (
                "99/99/2026",
                "noventa y nueve noventa y nueve dos mil veintiséis",
            ),
        ]);
    }

    #[test]
    fn dotted_numbers_are_read_part_by_part() {
        reads_all(&[
            (
                "192.168.1.1",
                "ciento noventa y dos punto ciento sesenta y ocho punto uno punto uno",
            ),
            (
                "10.100.200.250",
                "diez punto cien punto doscientos punto doscientos cincuenta",
            ),
            ("versión 2.0.1.", "versión dos punto cero punto uno ."),
            ("1.000.000.000", "mil millones"),
            (
                "1.234.567.890",
                "mil doscientos treinta y cuatro millones \
				quinientos sesenta y siete mil ochocientos noventa",
            ),
        ]);
    }

    #[test]
    fn fractions() {
        reads_all(&[
            ("1/2", "un medio"),
            ("3/4", "tres cuartos"),
            ("2/3.", "dos tercios ."),
            ("-1/10", "menos un décimo"),
            ("24/7", "veinticuatro barra siete"),
            ("5/12", "cinco barra doce"),
            ("1/0", "uno barra cero"),
        ]);
    }

    #[test]
    fn a_symbol_alone_is_named() {
        reads_all(&[
            (".", "punto"),
            (" , ", "coma"),
            ("?", "cierra interrogación"),
            ("¿", "abre interrogación"),
            ("/", "barra"),
            ("*", "asterisco"),
            ("€", "euro"),
            ("$", "signo de pesos"),
            ("-", "guion"),
            ("\\", "barra invertida"),
            ("[", "abre corchete"),
            ("%", "por ciento"),
        ]);
        // a screen reader sets marks around it
        assert_eq!(
            normalize("[[mark 1]] ? [[mark 2]]"),
            "\u{1}mark 1\u{2}cierra interrogación \u{1}mark 2\u{2}"
        );
    }

    #[test]
    fn abbreviations() {
        reads_all(&[
            ("El Sr. Pérez", "El señor Pérez"),
            ("la Dra. Ruiz", "la doctora Ruiz"),
            ("EE. UU. es", "estados unidos es"),
            ("en EE.UU. Luego", "en estados unidos . Luego"),
            ("peras, etc. y más", "peras , etcétera y más"),
            ("a las 3 a.m. en casa", "a las tres a eme en casa"),
            ("¿Y Uds.?", "Y ustedes ?"),
            ("srañas amor", "srañas amor"),
            ("Pan & café", "Pan y café"),
        ]);
    }

    #[test]
    fn letters_are_spelled_by_name() {
        assert_eq!(normalize("La [[spell ONU]]."), "La ó ene ú . ");
        assert_eq!(normalize("[[spell Dñ9 é]]"), "dé eñe nueve é ");
    }

    #[test]
    fn combining_accents_are_joined_to_their_letters() {
        assert_eq!(
            normalize("man\u{303}ana, cafe\u{301}, pingu\u{308}ino, e\u{300}"),
            "mañana , café , pingüino , e "
        );
    }

    #[test]
    fn odd_text_is_read_without_a_panic() {
        for text in [
            "1/",
            "1:",
            "1.",
            "$ ",
            "US$",
            "-",
            "−",
            "1.º.",
            "3.é",
            "ñ1ñ",
            "€€",
            "12:é",
            "1/1/",
            "[[spell ]]",
            "[[",
            "٣",
        ] {
            normalize(text);
        }
    }
}
