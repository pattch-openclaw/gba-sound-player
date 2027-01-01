use alloc::string::String;
use alloc::vec::Vec;

/// The reciter's typed rule engine (F0 leg 4 PR A′, TTS_PLAN.md →
/// "F0 leg 4 PR A′ as landed").
///
/// `rules.rs` stays upstream's serialized string form — `"(prefix(source)suffix)"`
/// is the *vendoring format*, kept byte-for-byte so re-vendoring stays a clean
/// diff (its header carries the matching note). What is no longer done is
/// **parsing that format as part of matching**. Before this PR the convention
/// was read in three places (the runtime `ReciterRule::new` per candidate, the
/// const `first_source_char` twin for the bucket index, and the format note
/// itself), and step 2 of PR A still left every bucket candidate materializing
/// a rule — two `split_once` parses and three heap `Vec<char>` per candidate,
/// ~46 allocations for an average input character (bucket mean 15.5, max 59).
/// Now there is **one const parser** and one typed table:
///
/// * `TYPED_RULES` / `RULES_BUCKETED` / `CHARACTER_RULES` are built at compile
///   time from `rules::RULES` / `rules::CHARACTER_RULES`; a malformed pattern
///   or a prefix/suffix symbol outside the recognized vocabulary is a
///   **compile error** naming it — the old code panicked at runtime for one
///   shape and silently skipped another.
/// * A `Rule` is a 56-byte POD: prefix/source/suffix as inline fixed-window
///   byte segments (no slice can be const-built from a `&str` argument on the
///   pinned toolchain — `Index` is not const-stable — but byte *copies* into
///   an array are, so the rule carries its data instead of a range into the
///   pattern). The bucket table is the same PODs stable-sorted by source first
///   character, so a scan is a linear walk of contiguous cache-resident
///   entries that allocates and parses nothing, survivors included.
/// * The **text is bytes too**: `Vec<u8>` input, a 256-entry `FLAGS` table
///   replacing the per-check 128-arm `match`, literal comparisons on bytes.
///   Ingest maps *one char to one byte* (ASCII upper-cased in place, anything
///   else to a single space) so the char-based semantics survive exactly: a
///   non-ASCII char was already a flag-0 position — one output space, never a
///   literal match, never a flagged context — and one space byte is that same
///   flag-0 position. A 3-byte em dash stays one space; `Vec<u8>` never
///   disagrees with `Vec<char>` about positions or lengths.
/// * Every vendored quirk sits where it sat: the suffix `'.'` test reads
///   `position`, not `position + 1`; the suffix `'@'` implements "voiced **or**
///   H"; the `'C'`/`'S'`/`'T'` arm of it stays `unreachable!()`.
///
/// The equivalence claim ("only the representation changed") is witnessed, not
/// asserted: `reciter::scan_equivalence` keeps the pre-leg-4 candidate walk as
/// an oracle at every fixture position (both engines' inputs side by side),
/// reproduces every vendored pattern from the typed table's fields, and fuzzes
/// `text_to_phonemes` against `oracle::text_to_phonemes` — the frozen
/// pre-refactor engine in `oracle.rs`, which shares no loop with this one.
/// Downstream, the phoneme pins (`tts_phoneme_pins_host`) and the FIFO/audio
/// fold pins must not move, and the mutation runs in the PR record show what
/// reddens them.
///
/// `&str` range-slicing is not const-stable on the pinned toolchain; the
/// window copy above is how the same result is got without it.
mod rules;

#[cfg(test)]
mod oracle;

#[derive(Debug)]
pub enum ReciterError {
    BadPunctuation,
    MissingOpenParenthesis,
    MissingCloseParenthesis,
    NoRulesForCharacter(char),
    NoMatchingRuleFoundAtIndex(usize),
    NoMatchingCharacterRuleFoundAtIndex(usize)
}



type CharacterFlag = u8;

mod flag {
    use super::CharacterFlag;

    pub const NUMERIC: CharacterFlag        = 0x01; // numeric
    pub const RULESET_2: CharacterFlag      = 0x02; // use rule set 2
    pub const VOICED: CharacterFlag         = 0x04; // D J L N R S T Z FIXME: is this correct?
    pub const OXO8: CharacterFlag           = 0x08; // B D G J L M N R V W Z unknown
    pub const DIPTHONG: CharacterFlag       = 0x10; // C G J S X Z FIXME: is this correct?
    pub const CONSONANT: CharacterFlag      = 0x20; // B C D F G H J K L M N P Q R S T V W X Y Z ` FIXME: is this correct?
    pub const VOWEL_OR_Y: CharacterFlag     = 0x40; // Is a vowel or Y
    pub const ALPHA_OR_QUOTE: CharacterFlag = 0x80; // Is alpha or '
}

// charFlags. `const` so the byte-indexed `FLAGS` table below is built from
// this one table, not a second copy of it: the old engine called this
// 128-arm `match` once per neighbour test, per candidate rule; the engine
// now reads `FLAGS[byte]`, and this function survives only as the table's
// const source.
const fn flags_for_character(character: char) -> CharacterFlag {
    match character {
        '!' => 0x02,
        '"' => 0x02,
        '#' => 0x02,
        '$' => 0x02,
        '%' => 0x02,
        '&' => 0x02,
        '\''=> 0x82,
        '*' => 0x02,
        '+' => 0x02,
        ',' => 0x02,
        '-' => 0x02,
        '.' => 0x02,
        '/' => 0x02,
        '0' => 0x03,
        '1' => 0x03,
        '2' => 0x03,
        '3' => 0x03,
        '4' => 0x03,
        '5' => 0x03,
        '6' => 0x03,
        '7' => 0x03,
        '8' => 0x03,
        '9' => 0x03,
        ':' => 0x02,
        ';' => 0x02,
        '<' => 0x02,
        '=' => 0x02,
        '>' => 0x02,
        '?' => 0x02,
        '@' => 0x02,
        'A' => 0xc0,
        'B' => 0xa8,
        'C' => 0xb0,
        'D' => 0xac,
        'E' => 0xc0,
        'F' => 0xa0,
        'G' => 0xb8,
        'H' => 0xa0,
        'I' => 0xc0,
        'J' => 0xbc,
        'K' => 0xa0,
        'L' => 0xac,
        'M' => 0xa8,
        'N' => 0xac,
        'O' => 0xc0,
        'P' => 0xa0,
        'Q' => 0xa0,
        'R' => 0xac,
        'S' => 0xb4,
        'T' => 0xa4,
        'U' => 0xc0,
        'V' => 0xa8,
        'W' => 0xa8,
        'X' => 0xb0,
        'Y' => 0xc0,
        'Z' => 0xbc,
        '^' => 0x02,
        '`' => 0x20,
        _   => 0x00
    }
}

/// Byte-indexed flags. Bytes 128..=255 read 0, exactly as the `match` above
/// returned 0 for every non-ASCII char; input bytes are < 128 by ingest
/// (`padded_upper_bytes`), so the tail exists only to make indexing total.
const FLAGS: [CharacterFlag; 256] = {
    let mut table = [0u8; 256];
    let mut byte = 0usize;
    while byte < 128 {
        table[byte] = flags_for_character(byte as u8 as char);
        byte += 1;
    }
    table
};

/// The longest vendored pattern is 11 bytes and the longest source 9 (both
/// pinned by `scan_equivalence::typed_table_reproduces_every_vendored_pattern`
/// via reconstruction), so a 12-byte window carries any segment with a byte
/// to spare. A rule pattern that outgrows it fails the const build by name —
/// a loud compile error, not a silent truncation.
const SEG_WINDOW: usize = 12;

/// One prefix/source/suffix segment: inline bytes, length-prefixed. Prefix
/// and suffix bytes are constrained to the rule symbol vocabulary at parse
/// time (`is_literal_symbol` ∪ the meta set below); source bytes are literal
/// text and are not reinterpreted.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Seg {
    len: u8,
    bytes: [u8; SEG_WINDOW],
}

impl Seg {
    fn as_slice(&self) -> &[u8] {
        &self.bytes[..self.len as usize]
    }
}

const EMPTY_SEG: Seg = Seg { len: 0, bytes: [0; SEG_WINDOW] };

/// A decoded rule. `source_len` is the caller's index advance — the one
/// number the old engine took from `Vec<char>::len` per match.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Rule {
    prefix: Seg,
    source: Seg,
    suffix: Seg,
    source_len: u8,
    target: &'static str,
}

const EMPTY_RULE: Rule = Rule {
    prefix: EMPTY_SEG,
    source: EMPTY_SEG,
    suffix: EMPTY_SEG,
    source_len: 0,
    target: "",
};

// The rule symbol vocabulary. The meta alphabet is exactly nine punctuation
// bytes, disjoint from the literal alphabet (A–Z and the apostrophe — every
// byte with ALPHA_OR_QUOTE set in `flags_for_character`), so a segment byte
// dispatches the same way the old code dispatched: flagged ⇒ literal, else
// meta. `'%'` is a suffix meta only; a `'%'` in a prefix would have panicked
// at runtime before and fails the const build now.
const fn is_literal_symbol(symbol: u8) -> bool {
    FLAGS[symbol as usize] & flag::ALPHA_OR_QUOTE != 0
}

const fn is_prefix_meta(symbol: u8) -> bool {
    symbol == b' ' || symbol == b'#' || symbol == b'.' || symbol == b'&'
        || symbol == b'@' || symbol == b'^' || symbol == b'+' || symbol == b':'
}

const fn is_suffix_meta(symbol: u8) -> bool {
    is_prefix_meta(symbol) || symbol == b'%'
}

/// The single parser, part 1: copy `[lo, hi)` into a window and, for prefix
/// and suffix segments (`validate` 1 / 2), refuse any byte outside the
/// vocabulary for that position. `validate` 0 is a source segment: literal
/// bytes, no reinterpretation.
const fn seg_build(pattern: &[u8], lo: usize, hi: usize, validate: u8) -> Option<Seg> {
    let n = hi - lo;
    if n > SEG_WINDOW {
        return None;
    }
    let mut seg = EMPTY_SEG;
    seg.len = n as u8;
    let mut i = 0;
    while i < n {
        let symbol = pattern[lo + i];
        let known = match validate {
            0 => true,
            1 => is_literal_symbol(symbol) || is_prefix_meta(symbol),
            _ => is_literal_symbol(symbol) || is_suffix_meta(symbol),
        };
        if !known {
            return None;
        }
        seg.bytes[i] = symbol;
        i += 1;
    }
    Some(seg)
}

/// The single parser: the first `'('`/first-`')'` split — the only legal
/// reading of each vendored pattern (the invariant `rules.rs` states and the
/// reconstruction leg pins) — into a typed `Rule`. `None` means malformed
/// (empty source, missing parentheses, out-of-vocabulary symbol, oversized
/// segment); every caller turns that into a compile error naming the table.
const fn parse_rule(pattern: &'static str, target: &'static str) -> Option<Rule> {
    let bytes = pattern.as_bytes();
    let mut i = 0;
    let open = loop {
        if i == bytes.len() { return None; }
        if bytes[i] == b'(' { break i; }
        i += 1;
    };
    let mut j = open + 1;
    let close = loop {
        if j == bytes.len() { return None; }
        if bytes[j] == b')' { break j; }
        j += 1;
    };
    if close == open + 1 { return None; } // empty source
    let prefix = match seg_build(bytes, 0, open, 1) { Some(s) => s, None => return None };
    let source = match seg_build(bytes, open + 1, close, 0) { Some(s) => s, None => return None };
    let suffix = match seg_build(bytes, close + 1, bytes.len(), 2) { Some(s) => s, None => return None };
    Some(Rule { prefix, source, suffix, source_len: (close - open - 1) as u8, target })
}

const N_RULES: usize = rules::RULES.len();
const N_CHARACTER_RULES: usize = rules::CHARACTER_RULES.len();

/// Every `RULES` entry, parsed at compile time. A `None` here is a vendored
/// pattern this engine cannot represent at all — the old code's silent
/// `if let Ok(rule)` skip and the old runtime `panic!` both become a compile
/// failure that names the table and stops the build.
const TYPED_RULES: [Rule; N_RULES] = {
    let mut table = [EMPTY_RULE; N_RULES];
    let mut i = 0;
    while i < N_RULES {
        match parse_rule(rules::RULES[i].0, rules::RULES[i].1) {
            Some(rule) => table[i] = rule,
            None => panic!("reciter::RULES entry is malformed or outside the rule symbol vocabulary"),
        }
        i += 1;
    }
    table
};

/// The rules that the character scan can reach, indexed by source first
/// character: only A–Z sources are bucketable. The same reachability the
/// pre-leg-4 walk had — a source starting outside A–Z could never match a
/// character that reaches the scan (RULESET_2 characters take the
/// `CHARACTER_RULES` branch, flag-0 characters become spaces, and
/// non-ALPHA_OR_QUOTE characters are refused before the scan), so excluding
/// one does not narrow anything that was reachable. Unlike the malformed
/// shapes above, such a rule is *not* a compile error: it is legal vendored
/// data that no input can name. `scan_equivalence` pins that the partition is
/// total on the table as vendored (`RULE_STARTS[26] == N_RULES`), so the day
/// a non-A–Z source is vendored, that leg fires by name rather than a scan
/// quietly growing narrower.
const fn rule_bucket(rule: &Rule) -> Option<usize> {
    if rule.source_len == 0 {
        return None;
    }
    let first = rule.source.bytes[0];
    if first < b'A' || first > b'Z' {
        return None;
    }
    Some((first - b'A') as usize)
}

/// Bucket boundaries over `RULES_BUCKETED` (prefix sums of the bucket
/// counts); slot 26 is the end of the last bucket.
const fn rule_starts() -> [u16; 27] {
    let mut counts = [0u16; 26];
    let mut i = 0;
    while i < N_RULES {
        if let Some(bucket) = rule_bucket(&TYPED_RULES[i]) {
            counts[bucket] += 1;
        }
        i += 1;
    }
    let mut starts = [0u16; 27];
    let mut acc: u16 = 0;
    let mut k = 0;
    while k < 26 {
        starts[k] = acc;
        acc += counts[k];
        k += 1;
    }
    starts[26] = acc;
    starts
}

/// The typed rules grouped by source first character, each bucket in
/// declaration order. The fill walks `TYPED_RULES` in order and copies PODs,
/// so stability — the property the pre-leg-4 oracle compares against — is by
/// construction.
const fn rules_bucketed(starts: &[u16; 27]) -> [Rule; N_RULES] {
    let mut next = *starts;
    let mut out = [TYPED_RULES[0]; N_RULES];
    let mut i = 0;
    while i < N_RULES {
        if let Some(bucket) = rule_bucket(&TYPED_RULES[i]) {
            out[next[bucket] as usize] = TYPED_RULES[i];
            next[bucket] += 1;
        }
        i += 1;
    }
    out
}

const RULE_STARTS: [u16; 27] = rule_starts();
const RULES_BUCKETED: [Rule; N_RULES] = rules_bucketed(&RULE_STARTS);

/// The `RULESET_2` table (digits, punctuation, the apostrophe) as the same
/// PODs, in declaration order. Before this PR the engine rebuilt these ~41
/// rules × 3 `Vec`s per utterance (~123 small allocations — paid even by a
/// letter-only word like the sync bench's "Hello", and the reason the
/// eager/lazy hoist question was boot-margin-sensitive at all). Now it is
/// `.rodata`: zero build cost per call, zero allocations, so there is no
/// eager-vs-lazily question left to be sensitive about.
const CHARACTER_RULES: [Rule; N_CHARACTER_RULES] = {
    let mut table = [EMPTY_RULE; N_CHARACTER_RULES];
    let mut i = 0;
    while i < N_CHARACTER_RULES {
        match parse_rule(rules::CHARACTER_RULES[i].0, rules::CHARACTER_RULES[i].1) {
            Some(rule) => table[i] = rule,
            None => panic!("reciter::CHARACTER_RULES entry is malformed or outside the rule symbol vocabulary"),
        }
        i += 1;
    }
    table
};

/// The rules whose source starts with `character`, in declaration order, as
/// `&'static` PODs — parsing and allocation are gone from the scan, survivors
/// included (PR A left those for the survivors; this removes them).
/// An empty slice for anything outside A–Z, which reproduces the old scan's
/// "no candidate matched" answer for those (see `rule_bucket` above).
fn rules_for_character(character: u8) -> &'static [Rule] {
    if character < b'A' || character > b'Z' {
        return &[];
    }
    let k = (character - b'A') as usize;
    &RULES_BUCKETED[RULE_STARTS[k] as usize..RULE_STARTS[k + 1] as usize]
}

fn find_matching_rule(input: &[u8], index: usize, character: u8) -> Option<&'static Rule> {
    for rule in rules_for_character(character) {
        debug_assert_eq!(rule.source.as_slice().first(), Some(&character));
        if rule.matches(input, index) {
            return Some(rule);
        }
    }
    None
}

impl Rule {
    fn check_prefix(&self, text: &[u8], position: usize) -> bool {
        let mut position = position;

        for &rule_symbol in self.prefix.as_slice().iter().rev() {
            if is_literal_symbol(rule_symbol) {
                if position == 0 || text[position - 1] != rule_symbol {
                    // Rule char does not match.
                    return false;
                }

                position -= 1;
                continue;
            }

            match rule_symbol {
                // '' - previous char must not be alpha or quotation mark.
                b' ' => {
                    if position >= 1 && !has_flags_at(text, position - 1, flag::ALPHA_OR_QUOTE) {
                        position -= 1;
                    } else {
                        return false;
                    }
                },

                // '#' - previous char must be a vowel or Y.
                b'#' => {
                    if position >= 1 && has_flags_at(text, position - 1, flag::VOWEL_OR_Y) {
                        position -= 1;
                    } else {
                        return false;
                    }
                },

                // '.' - unknown?
                b'.' => {
                    // Contrary to the use of 0x08 in the suffix, this one is actually used in
                    // the test set.
                    if position >= 1 && has_flags_at(text, position - 1, flag::OXO8) {
                        position -= 1;
                    } else {
                        return false;
                    }
                },

                // '&' - previous char must be a dipthong or previous chars must be 'CH' or 'SH'
                #[allow(clippy::if_same_then_else)]
                b'&' => {
                    if position >= 1 && has_flags_at(text, position - 1, flag::DIPTHONG) {
                        // Dipthong
                        position -= 1;
                    } else if position >= 2 && text[position - 2] == b'C' && text[position - 1] == b'H' {
                        // CH
                        position -= 2;
                    } else if position >= 2 && text[position - 2] == b'S' && text[position - 1] == b'H' {
                        // SH
                        position -= 2;
                    } else {
                        return false;
                    }
                },

                // '@' - previous char must be voiced and not 'H'.
                b'@' => {
                    if position >= 1 && has_flags_at(text, position - 1, flag::VOICED) {
                        // Voiced
                        position -= 1;
                    } else {
                        // Note: logic errors in the original implementation make the "H" check
                        // irrelevant. There is also a check for "C", "S", or "T", that is
                        // never true.
                        return false;
                    }
                },

                // '^' - previous char must be a consonant.
                b'^' => {
                    if position >= 1 && has_flags_at(text, position - 1, flag::CONSONANT) {
                        position -= 1;
                    } else {
                        return false;
                    }
                },

                // '+' - previous char must be either 'E', 'I' or 'Y'.
                b'+' => {
                    if position >= 1 && (text[position - 1] == b'E' || text[position - 1] == b'I' || text[position - 1] == b'Y') {
                        position -= 1;
                    } else {
                        return false;
                    }
                },

                // ':' - walk left in input position until we hit a non consonant or begin of string.
                b':' => {
                    while position >= 1 && has_flags_at(text, position - 1, flag::CONSONANT) {
                        position -= 1;
                    }
                },

                // Unreachable by construction: `parse_rule` validates every
                // prefix byte against this vocabulary at compile time, so a
                // symbol the old code would have panicked on fails the build
                // instead. The arm stays as the statement of that fact.
                _ => panic!("Unrecognized rule prefix character {:?}", rule_symbol as char)
            };
        }

        true
    }

    fn check_suffix(&self, text: &[u8], position: usize) -> bool {
        let mut position = position;

        for &rule_symbol in self.suffix.as_slice().iter() {
            // do we have to handle the byte specially?
            if is_literal_symbol(rule_symbol) {
                if position + 1 >= text.len() || text[position + 1] != rule_symbol {
                    return false;
                }

                position += 1;
                continue;
            }

            // pos37226:
            match rule_symbol {
                // ' ' - next char must not be alpha or quotation mark.
                b' ' => {
                    if position + 1 < text.len() && !has_flags_at(text, position + 1, flag::ALPHA_OR_QUOTE) {
                        position += 1;
                    } else {
                        return false;
                    }
                },

                // '#' - next char must be a vowel or Y.
                b'#' => {
                    if position + 1 < text.len() && has_flags_at(text, position + 1, flag::VOWEL_OR_Y) {
                        position += 1;
                    } else {
                        return false;
                    }
                },

                // '.' - unknown?
                b'.' => {
                    // Note: this code is never triggered in the test suite. Does it have a
                    // function? (The read of `position` rather than
                    // `position + 1` is the upstream quirk, kept verbatim —
                    // the equivalence oracle is right there in `oracle.rs`.)
                    if position + 1 < text.len() && has_flags_at(text, position, flag::OXO8) {
                        position += 1;
                    } else {
                        return false;
                    }
                },

                // '&' - next char must be a dipthong or next chars must be 'HC' or 'HS'
                #[allow(clippy::if_same_then_else)]
                b'&' => {
                    if position + 1 < text.len() && has_flags_at(text, position + 1, flag::DIPTHONG) {
                        // Character is dipthong
                        position += 1;
                    } else if position + 2 < text.len() && text[position + 1] == b'H' && text[position + 2] == b'C' {
                        // HC
                        position += 2;
                    } else if position + 2 < text.len() && text[position + 1] == b'H' && text[position + 2] == b'S' {
                        // HS
                        position += 2;
                    } else {
                        return false;
                    }
                },

                // '@' - next char must be voiced and not 'H'.
                #[allow(clippy::if_same_then_else)]
                b'@' => {
                    // Note, in the original source, the comment for this character says
                    // "voiced and not H", but the original code implements "voiced or H".
                    if position + 1 < text.len() && has_flags_at(text, position + 1, flag::VOICED) {
                        // Voiced character
                        position += 1;
                    } else if position + 1 < text.len() && text[position + 1] == b'H' {
                        // H
                        position += 1;
                    } else if position + 1 < text.len() && (text[position + 1] == b'C' || text[position + 1] == b'S' || text[position + 1] == b'T') {
                        // C, S, or T
                        // FIXME: This is illogical and can never be reached. Bug in original code? reciter.c:489 (pos37367)
                        unreachable!("Should not be reachable for input character {:?}, bug in original code?", text[position + 1] as char);
                    } else {
                        return false;
                    }
                },

                // '^' - next char must be a consonant.
                b'^' => {
                    if position + 1 < text.len() && has_flags_at(text, position + 1, flag::CONSONANT) {
                        position += 1;
                    } else {
                        return false;
                    }
                },

                // '+' - next char must be either 'E', 'I' or 'Y'.
                b'+' => {
                    if position + 1 < text.len() && (text[position + 1] == b'E' || text[position + 1] == b'I' || text[position + 1] == b'Y') {
                        position += 1;
                    } else {
                        return false;
                    }
                },

                // ':' - walk right in input position until we hit a non consonant.
                b':' => {
                    while position + 1 < text.len() && has_flags_at(text, position + 1, flag::CONSONANT) {
                        position += 1;
                    }
                },

                /* '%' - check if we have:
                   - 'ING'
                   - 'E' not followed by alpha or quot
                   - 'ER' 'ES' or 'ED'
                   - 'EFUL'
                   - 'ELY'
                   */
                b'%' => {
                    if position + 3 < text.len() && text[position + 1] == b'I' && text[position + 2] == b'N' && text[position + 3] == b'G' {
                        // ING
                        position += 3;
                    } else if position + 1 < text.len() && text[position + 1] == b'E' && (position + 2 >= text.len() || !has_flags_at(text, position + 2, flag::ALPHA_OR_QUOTE)) {
                        // E not followed by alpha or quote
                        position += 1;
                    } else if position + 2 < text.len() && text[position + 1] == b'E' && (text[position + 2] == b'R' || text[position + 2] == b'S' || text[position + 2] == b'D') {
                        // ER, ES, or ED
                        position += 2;
                    } else if position + 3 < text.len() && text[position + 1] == b'E' && text[position + 2] == b'L' && text[position + 3] == b'Y' {
                        // ELY
                        position += 3;
                    } else if position + 4 < text.len() && text[position + 1] == b'E' && text[position + 2] == b'F' && text[position + 3] == b'U' && text[position + 4] == b'L' {
                        // EFUL
                        position += 4;
                    } else {
                        return false;
                    }
                },

                // Unreachable by construction — see `check_prefix`.
                _ => panic!("Unrecognized rule suffix character {:?}", rule_symbol as char)
            };
        }

        true
    }

    fn matches(&self, text: &[u8], position: usize) -> bool {
        // Check if the source matches
        if !text[position..].starts_with(self.source.as_slice()) {
            return false;
        }

        // Check if the prefix matches
        if !self.check_prefix(text, position) {
            return false;
        }

        // Check if the suffix matches
        if !self.check_suffix(text, position + (self.source_len as usize - 1)) {
            return false;
        }

        true
    }
}

fn has_flags_at(text: &[u8], position: usize, flag: CharacterFlag) -> bool {
    FLAGS[text[position] as usize] & flag != 0
}

/// Upper-case ASCII ingest: **one element per character**, padded with spaces
/// so the ends have word boundaries. ASCII chars are upper-cased in place;
/// every other char becomes a single space byte. That mapping is exactly
/// behaviour-preserving, not approximately: a non-ASCII char had flags 0 in
/// the old `Vec<char>` input, which meant one output space, never a literal
/// match and never a flagged context — and one space byte is the same
/// flag-0 element. Positions and lengths therefore never disagree with the
/// char-based engine (a 3-byte em dash contributes one space either way, and
/// the corpus phoneme pin — which is full of em dashes — is where that is
/// falsified if it is false). `scan_equivalence::ingest_maps_one_byte_per_character`
/// pins the shape; the fuzz leg pins the semantics.
pub(crate) fn padded_upper_bytes(text: &str) -> Vec<u8> {
    let mut input: Vec<u8> = Vec::with_capacity(text.len() + 2);
    input.push(b' ');
    input.extend(text.chars().map(|c| if c.is_ascii() {
        c.to_ascii_uppercase() as u8
    } else {
        b' '
    }));
    input.push(b' ');
    input
}

/// Convert the input text to a representation using phonemes.
pub fn text_to_phonemes(text: &str) -> Result<String, ReciterError> {
    let mut output = String::new();

    let input = padded_upper_bytes(text);

    let mut index = 0;

    // Note: the original implementation bounds this by a maximum of 10000 iterations due to a lack
    // of error checking.
    while index < input.len() {
        let character = input[index];

        // Check for "." not followed by a number
        if character == b'.' && (index + 1 >= input.len() || FLAGS[input[index + 1] as usize] & flag::NUMERIC == 0) {
            output.push('.');
            index += 1;
            continue;
        }

        // Replace characters without flags with spaces
        if FLAGS[character as usize] == 0 {
            output.push(' ');
            index += 1;
            continue;
        }

        // Apply character rules if the rule set 2 flag is set
        if FLAGS[character as usize] & flag::RULESET_2 != 0 {
            if let Some(rule) = CHARACTER_RULES.iter().find(|rule| rule.matches(&input, index)) {
                index += rule.source_len as usize;
                output.push_str(rule.target);
            } else {
                return Err(ReciterError::NoMatchingCharacterRuleFoundAtIndex(index));
            }

            continue;
        }

        // Non-alpha or quote characters should be covered by rule set 2
        if FLAGS[character as usize] & flag::ALPHA_OR_QUOTE == 0 {
            return Err(ReciterError::BadPunctuation);
        }

        // Find and apply the first matching rule that has the character as its starting character
        match find_matching_rule(&input, index, character) {
            Some(rule) => {
                index += rule.source_len as usize;
                output.push_str(rule.target);
            }
            None => {
                // Input is ASCII by ingest, so the byte-to-char round trip is
                // exact and the error carries the same char it always did.
                return Err(ReciterError::NoRulesForCharacter(character as char));
            }
        }
    }

    // Drop exactly the trailing pad character (the loop always appends at
    // least the padding space, so `output` is never empty; every byte ever
    // appended is ASCII, so `pop` removes the same byte the old
    // `output[..len - 1]` slice did — without the second full-size String).
    output.pop();
    Ok(output)
}

#[cfg(test)]
mod scan_equivalence {
    use alloc::format;

    use super::*;
    use super::oracle;

    /// The fixtures the PR A record pins bench-side (hello / sentence / the
    /// arm-picker / the letter-completeness probe) plus the ingest fixture —
    /// non-ASCII characters, which exist on the old side as chars (flag 0)
    /// and on the new side as space bytes, so every position tests the
    /// mapping as well as the scan. Every A–Z character hits the scan at
    /// least once, so the bucket table is exercised for all 26 letters.
    const FIXTURES: &[&str] = &[
        "Hello",
        "Call me Ishmael.",
        "The CHILDREN sang 3 songs; people's (fine!) - 100TH time?",
        "QI ZJAX WEEK VEX JOG KUFY BOX GAZEMPH",
        "Naïve—café's \u{201c}quoted\u{201d} \u{1f642} 3 items.",
    ];

    /// The pre-leg-4 walk (from `oracle.rs`: materialize-first over every
    /// rule) against the typed bucket scan, at every position of every
    /// fixture, on each side's own input representation. The oracle shares
    /// no loop with the implementation under test (test-authoring rule 4).
    #[test]
    fn bucket_scan_matches_the_pre_leg4_gate_on_every_position() {
        for fixture in FIXTURES {
            let legacy_input = oracle::padded_upper(fixture);
            let input = padded_upper_bytes(fixture);
            assert_eq!(legacy_input.len(), input.len(), "position count diverged for {fixture:?}");
            for index in 0..input.len() {
                let old = oracle::find_matching_rule_pre_leg4(&legacy_input, index, legacy_input[index]);
                let new = find_matching_rule(&input, index, input[index])
                    .map(|r| (r.target, r.source_len as usize));
                assert_eq!(
                    old,
                    new,
                    "divergence at fixture {fixture:?} index {index}"
                );
            }
        }
    }

    /// Every rule at HEAD is bucketable: the prefix sum ends at the full
    /// table, each rule lands in exactly one bucket, in declaration order,
    /// under a letter that its own source starts with. A future rule the
    /// index cannot represent breaks this leg — the honest place to notice
    /// is here, not in a silently narrower scan.
    #[test]
    fn buckets_partition_the_table_in_declaration_order() {
        // Totals: the prefix sum ends at the full table, so nothing is excluded.
        assert_eq!(super::RULE_STARTS[26] as usize, N_RULES);
        let mut covered = 0usize;
        for k in 0..26 {
            let letter = b'A' + k as u8;
            let bucket = rules_for_character(letter);
            let mut previous: Option<usize> = None;
            for rule in bucket {
                // Membership: every rule in a bucket starts with that letter.
                assert_eq!(rule.source.as_slice().first(), Some(&letter),
                    "a rule in the {} bucket does not start with {}",
                    letter as char, letter as char);
                // Order: declaration index (exact — the duplicate leg below
                // pins that every rule is its own identity).
                let at = TYPED_RULES.iter().position(|r| r == rule)
                    .expect("a bucketed rule must exist in the declaration-ordered table");
                if let Some(p) = previous {
                    assert!(p < at, "bucket for {} is not declaration-ordered", letter as char);
                }
                previous = Some(at);
                covered += 1;
            }
        }
        // Coverage exactly once: the bucket slices tile `RULES_BUCKETED` by
        // `RULE_STARTS` construction, the sum says every slot is inside a
        // bucket, and the const fill places each declaration exactly once.
        assert_eq!(covered, N_RULES, "buckets do not cover the table exactly once");
        // The ordering leg's identity claim needs no exact duplicates; the
        // table as vendored has none. This fires by name if that ever stops
        // being true, rather than letting the order check go vacuous.
        for i in 0..N_RULES {
            for j in (i + 1)..N_RULES {
                assert_ne!(TYPED_RULES[i], TYPED_RULES[j], "RULES entries {i} and {j} are exact duplicates");
            }
        }
    }

    /// The compile-time conversion, checked per rule: reconstructing
    /// `prefix + "(" + source + ")" + suffix` from the typed table's fields
    /// must reproduce the vendored pattern, for **every** entry of both
    /// tables — and the source lengths must match what the table says. This
    /// is the leg that answers "arbitrary input *rules* are converted
    /// correctly": the parse happens at compile time, and this pins that the
    /// compile-time result is exactly the vendored input, one rule at a time.
    /// Also pins the window bound (max pattern/source length) indirectly: an
    /// oversized segment fails the const build before this leg ever runs, and
    /// a truncated one reddens it.
    #[test]
    fn typed_table_reproduces_every_vendored_pattern() {
        // The size the landing record quotes (13 B segments × 3 + len byte +
        // a fat `&str` target, align 8 → 56).
        assert_eq!(core::mem::size_of::<Rule>(), 56, "the POD size the PR record quotes changed");
        for (i, rule) in TYPED_RULES.iter().enumerate() {
            let rebuilt = format!(
                "{}({}){}",
                core::str::from_utf8(rule.prefix.as_slice()).unwrap(),
                core::str::from_utf8(rule.source.as_slice()).unwrap(),
                core::str::from_utf8(rule.suffix.as_slice()).unwrap(),
            );
            assert_eq!(rebuilt, rules::RULES[i].0, "typed RULES entry {i} does not reconstruct");
            assert_eq!(rule.source_len as usize, rule.source.as_slice().len(), "source_len drift at RULES {i}");
            assert_eq!(rule.target, rules::RULES[i].1, "target drift at RULES {i}");
        }
        for (i, rule) in CHARACTER_RULES.iter().enumerate() {
            let rebuilt = format!(
                "{}({}){}",
                core::str::from_utf8(rule.prefix.as_slice()).unwrap(),
                core::str::from_utf8(rule.source.as_slice()).unwrap(),
                core::str::from_utf8(rule.suffix.as_slice()).unwrap(),
            );
            assert_eq!(rebuilt, rules::CHARACTER_RULES[i].0, "typed CHARACTER_RULES entry {i} does not reconstruct");
            assert_eq!(rule.source_len as usize, rule.source.as_slice().len(), "source_len drift at CHARACTER_RULES {i}");
            assert_eq!(rule.target, rules::CHARACTER_RULES[i].1, "target drift at CHARACTER_RULES {i}");
        }
        // The vendored shape the parser assumes: first '(' then first ')'.
        // (Patterns may contain ')' only as the split point and '(' nowhere
        // else; reconstruction above would fail loudly otherwise — this leg
        // just names the max sizes the window assumes.)
        let max_pattern = rules::RULES.iter().chain(rules::CHARACTER_RULES.iter())
            .map(|(p, _)| p.len()).max().unwrap();
        assert!(max_pattern <= SEG_WINDOW + 2, "a pattern outgrew the documented window ({max_pattern} > {SEG_WINDOW}+2)");
    }

    /// The ingest mapping itself: one element per character, ASCII
    /// upper-cased in place, everything else exactly one space — pads
    /// included. Written out by hand so the mapping is asserted, not echoed
    /// from the implementation.
    #[test]
    fn ingest_maps_one_byte_per_character() {
        assert_eq!(padded_upper_bytes("a\u{2014}\u{e9}B "), *b" A  B  ");
        assert_eq!(padded_upper_bytes(""), *b"  ");
        assert_eq!(padded_upper_bytes("\u{1f642}"), *b"   ");
    }

    /// Error identity for the fuzz comparison: variant tag plus payload.
    /// The payload indices are small (the fuzz texts are short), so the
    /// `as u32` round trip cannot truncate within this suite.
    fn err_kind(error: &ReciterError) -> (u8, u32) {
        match error {
            ReciterError::BadPunctuation => (1, 0),
            ReciterError::MissingOpenParenthesis => (2, 0),
            ReciterError::MissingCloseParenthesis => (3, 0),
            ReciterError::NoRulesForCharacter(c) => (4, *c as u32),
            ReciterError::NoMatchingRuleFoundAtIndex(i) => (5, *i as u32),
            ReciterError::NoMatchingCharacterRuleFoundAtIndex(i) => (6, *i as u32),
        }
    }

    fn assert_same_outcome(fixture: &str, old: &str, new: &str) {
        assert_eq!(old, new, "phoneme divergence on {fixture:?}");
    }

    /// End-to-end equivalence on the fixtures, errors included: the oracle is
    /// the frozen `ee0f4c8` engine (`oracle.rs`) with its char input, its
    /// string-parsing rules, its eager `character_rules()` — nothing shared
    /// with this module but the vendored data and the error type.
    #[test]
    fn text_to_phonemes_matches_the_legacy_engine_on_fixtures() {
        for fixture in FIXTURES {
            let old = oracle::text_to_phonemes(fixture);
            let new = text_to_phonemes(fixture);
            match (old, new) {
                (Ok(old), Ok(new)) => assert_same_outcome(fixture, &old, &new),
                (Err(old), Err(new)) => assert_eq!(
                    err_kind(&old), err_kind(&new),
                    "error divergence on {fixture:?}"
                ),
                (old, new) => panic!(
                    "outcome class diverged on {fixture:?}: old {:?} vs new {:?}",
                    old.map(|s| s.len()), new.map(|s| s.len())
                ),
            }
        }
        // Degenerate inputs the fixtures do not cover: empty, only-flag-0
        // (one and many), the backtick (flags = CONSONANT only ⇒ the one
        // BadPunctuation path the flag table exposes).
        for fixture in ["", "\u{1f642}\u{1f642}", "`", "a`b", " ", "-", "'", "3.", "3.5", "((", "))"] {
            let old = oracle::text_to_phonemes(fixture);
            let new = text_to_phonemes(fixture);
            match (old, new) {
                (Ok(old), Ok(new)) => assert_same_outcome(fixture, &old, &new),
                (Err(old), Err(new)) => assert_eq!(err_kind(&old), err_kind(&new), "error divergence on {fixture:?}"),
                (old, new) => panic!("outcome class diverged on {fixture:?}: {old:?} vs {new:?}"),
            }
        }
    }

    /// The arbitrary-input leg: deterministic pseudo-random text over a pool
    /// that covers the whole rule surface — letters (both cases), digits,
    /// every `RULESET_2` punctuation, the apostrophe, the backtick, parens,
    /// dashes (ASCII and em), curly quotes, accented letters, and a non-BMP
    /// char — over 5,000 texts up to 40 chars. Both engines run on every
    /// text; Ok strings must be equal byte-for-byte and Errs must agree in
    /// kind and index. This is the leg that a fold pin structurally cannot
    /// be: it does not record outputs, it compares engines on inputs nobody
    /// thought to pin. (PR A ran a 30k-string fuzz as review scratch; this is
    /// that fuzz, landed, against a frozen oracle so it stays runnable.)
    #[test]
    fn text_to_phonemes_matches_the_legacy_engine_under_fuzz() {
        let pool: Vec<char> = "aA bB cC dD eE fF gG hH iI jJ kK lL mM nN oO pP qQ rR sS tT uU vV wW xX yY zZ \
                                0123456789 .,;:!?()'\"-#%&*+/<=@$^~`_[]{}—“”éü\u{1f642}".chars().collect();
        let mut state: u64 = 0x243F6A8885A308D3; // deterministic — no rand, no clock
        for case in 0..5_000usize {
            let mut text = String::new();
            for _ in 0..(1 + case % 40) {
                state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                text.push(pool[((state >> 33) as usize) % pool.len()]);
            }
            let old = oracle::text_to_phonemes(&text);
            let new = text_to_phonemes(&text);
            match (old, new) {
                (Ok(old), Ok(new)) => assert_eq!(old, new, "phoneme divergence on fuzz case {case}: {text:?}"),
                (Err(old), Err(new)) => assert_eq!(err_kind(&old), err_kind(&new), "error divergence on fuzz case {case}: {text:?}"),
                (old, new) => panic!("outcome class diverged on fuzz case {case}: {text:?} — old {:?} vs new {:?}",
                    old.map(|s| s.len()), new.map(|s| s.len())),
            }
        }
    }
}
