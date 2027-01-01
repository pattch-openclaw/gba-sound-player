use alloc::vec::Vec;
use alloc::string::String;

/// The vendored rule tables, in upstream's serialized pattern form.
///
/// `"(prefix(source)suffix)"` is a wire format, not a data structure: the
/// tuple is re-parsed wherever it is used, and after F0 leg 4 PR A the
/// convention is known in three places — the runtime `ReciterRule::new`, its
/// const twin `first_source_char` (the bucket index), and the format itself.
/// The `scan_equivalence` tests exist to keep those parsers provably equal.
///
/// Recorded follow-up (2027-01-01, the PR A review): derive a **typed const
/// table** right here — prefix/source/suffix as byte ranges into the pattern,
/// parsed once at compile time; `find_matching_rule` returns `&'static Rule`
/// and parses/allocates nothing at runtime, survivors included; the bucket
/// index builds from the same single parser. Not an F0 lever: the reciter's
/// entire remaining cost is 19.0 c/sample of the 699.5 synth span, so this is
/// a code-quality PR worth ≤ ~1.2 % of the pipeline (best done before PR B,
/// so PR B's allocator row prices the final shape). `&str` range-slicing is
/// not const-stable on the pinned toolchain — byte ranges + runtime slicing.
/// `rules.rs` itself stays upstream's string form (vendored data, zero
/// re-vendor divergence; its header carries the matching note).
mod rules;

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

// charFlags
fn flags_for_character(character: char) -> CharacterFlag {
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

fn character_rules() -> Vec<ReciterRule<'static>> {
    // ~44 entries. The single caller builds this **once per utterance** and
    // reuses it across the loop (F0 leg 4: it used to be rebuilt per
    // RULESET_2 *character* — digits, punctuation — from inside the scan).
    // A lazy build (construct on the first RULESET_2 character, so a
    // letter-only word pays nothing) measured 2.7 c/sample cheaper but
    // booted the sync bench ROM into a panic — see "F0 leg 4 PR A as
    // landed", rejected-variant row — so the hoist stays eager.
    // Avoids static mut refs which are denied in edition 2024.
    rules::CHARACTER_RULES.iter().map(|(pattern, replacement)|
        ReciterRule::new(pattern, replacement).unwrap_or_else(|err| {
            panic!("Could not instantiate reciter rule for {:?} -> {:?} ({:?})", pattern, replacement, err)
        })
    ).collect()
}

// no_std: rule scan for a given character. 403 rules at HEAD, run once per
// input character — so the *filter* is the cost, and F0 leg 4 moved it
// ahead of the allocations, then ahead of the scan entirely.
//
// `find_matching_rule` used to loop all 403 entries and call
// `ReciterRule::new` — two parses plus three heap `Vec<char>` — *before* the
// first-character rejection that decides the answer for most candidates
// (≈1,200 allocations per input character). Step 1 gated that rejection on
// the raw pattern string; step 2 replaces the whole scan with a const-built
// A–Z bucket index over rule sources, so a character visits only its own
// letter's declaration-ordered slice (~15 rules on average). The row each
// step bought is in the PR record (TTS_PLAN.md, "F0 leg 4 PR A as landed").
//
// Equivalence, in the two steps' terms:
// - The old loop's candidate set for `character` was exactly the rules whose
//   source starts with it, tested in declaration order; malformed patterns
//   were skipped silently (`if let Ok`). `RULE_ORDER` buckets carry exactly
//   those indices in exactly that order (`first_source_char` mirrors the
//   identical first-'(' then first-')' split).
// - Only A–Z characters can reach this function: RULESET_2 characters
//   (digits, punctuation, the apostrophe) take the `character_rules` branch,
//   flag-0 characters become spaces, and non-ALPHA_OR_QUOTE characters are
//   refused before the scan. Every source in the table starts with a single
//   ASCII letter A–Z; a hypothetical source outside A–Z could therefore never
//   match in the old code either, and the index simply excludes it.
// - Survivors run `matches()` unchanged; `ReciterRule::new` is still the
//   single parse point (candidate materialization is what step 2 leaves in
//   the scan — its row is what the index A/B prices).

const N_RULES: usize = rules::RULES.len();

/// The first source character of a pattern, as an A–Z bucket index — the
/// const twin of the old scan gate. `None` means the rule cannot match any
/// character that reaches the scan: malformed (the old code skipped those
/// too), empty source, or a first byte outside A–Z (see the equivalence
/// notes above: such a rule was unreachable even when the scan walked every
/// entry).
const fn first_source_char(pattern: &str) -> Option<usize> {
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
    if close == open + 1 { return None; } // empty source: skipped by the old gate
    let first = bytes[open + 1];
    if first < b'A' || first > b'Z' { return None; }
    Some((first - b'A') as usize)
}

/// Bucket boundaries over `RULE_ORDER` (prefix sums of the bucket counts),
/// const-built; slot 26 is the end of the last bucket.
const fn rule_starts() -> [u16; 27] {
    let mut counts = [0u16; 26];
    let mut i = 0;
    while i < N_RULES {
        if let Some(bucket) = first_source_char(rules::RULES[i].0) {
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

/// Rule indices grouped by source first character, each bucket in declaration
/// order (the fill walks `RULES` in order, so stability is by construction).
const fn rule_order() -> [u16; N_RULES] {
    let starts = rule_starts();
    let mut next = starts;
    let mut order = [0u16; N_RULES];
    let mut i = 0;
    while i < N_RULES {
        if let Some(bucket) = first_source_char(rules::RULES[i].0) {
            order[next[bucket] as usize] = i as u16;
            next[bucket] += 1;
        }
        i += 1;
    }
    order
}

const RULE_STARTS: [u16; 27] = rule_starts();
const RULE_ORDER: [u16; N_RULES] = rule_order();

/// The rules whose source starts with `character`, in declaration order.
/// An empty slice for anything outside A–Z — which, per the notes above,
/// reproduces the old scan's "no candidate matched" answer for those.
fn rules_for_character(character: char) -> &'static [u16] {
    let byte = character as u32;
    if byte < b'A' as u32 || byte > b'Z' as u32 {
        return &[];
    }
    let k = (byte - b'A' as u32) as usize;
    &RULE_ORDER[RULE_STARTS[k] as usize..RULE_STARTS[k + 1] as usize]
}

fn find_matching_rule(input: &[char], index: usize, character: char) -> Option<ReciterRule<'static>> {
    for &rule_index in rules_for_character(character) {
        let (pattern, replacement) = rules::RULES[rule_index as usize];
        if let Ok(rule) = ReciterRule::new(pattern, replacement) {
            debug_assert_eq!(rule.source.first(), Some(&character));
            if rule.matches(input, index) {
                return Some(rule);
            }
        }
    }
    None
}

struct ReciterRule<'a> {
    prefix: Vec<char>,
    source: Vec<char>,
    suffix: Vec<char>,
    target: &'a str
}

impl<'a> ReciterRule<'a> {
    fn new(pattern: &'a str, replacement: &'a str) -> Result<Self, ReciterError> {
        let (prefix, rest) = pattern.split_once('(').ok_or(ReciterError::MissingOpenParenthesis)?;
        let (source, suffix) = rest.split_once(')').ok_or(ReciterError::MissingCloseParenthesis)?;

        Ok(Self {
            prefix: prefix.chars().collect(),
            source: source.chars().collect(),
            suffix: suffix.chars().collect(),
            target: replacement
        })
    }

    fn check_prefix(&self, text: &[char], position: usize) -> bool {
        let mut position = position;

        for rule_character in self.prefix.iter().rev() {
            if has_flags(*rule_character, flag::ALPHA_OR_QUOTE) {
                if position == 0 || text[position - 1] != *rule_character {
                    // Rule char does not match.
                    return false;
                }

                position -= 1;
                continue;
            }

            match rule_character {
                // '' - previous char must not be alpha or quotation mark.
                ' ' => {
                    if position >= 1 && !has_flags_at(text, position - 1, flag::ALPHA_OR_QUOTE) {
                        position -= 1;
                    } else {
                        return false;
                    }
                },

                // '#' - previous char must be a vowel or Y.
                '#' => {
                    if position >= 1 && has_flags_at(text, position - 1, flag::VOWEL_OR_Y) {
                        position -= 1;
                    } else {
                        return false;
                    }
                },

                // '.' - unknown?
                '.' => {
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
                '&' => {
                    if position >= 1 && has_flags_at(text, position - 1, flag::DIPTHONG) {
                        // Dipthong
                        position -= 1;
                    } else if position >= 2 && text[position - 2] == 'C' && text[position - 1] == 'H' {
                        // CH
                        position -= 2;
                    } else if position >= 2 && text[position - 2] == 'S' && text[position - 1] == 'H' {
                        // SH
                        position -= 2;
                    } else {
                        return false;
                    }
                },

                // '@' - previous char must be voiced and not 'H'.
                '@' => {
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
                '^' => {
                    if position >= 1 && has_flags_at(text, position - 1, flag::CONSONANT) {
                        position -= 1;
                    } else {
                        return false;
                    }
                },

                // '+' - previous char must be either 'E', 'I' or 'Y'.
                '+' => {
                    if position >= 1 && (text[position - 1] == 'E' || text[position - 1] == 'I' || text[position - 1] == 'Y') {
                        position -= 1;
                    } else {
                        return false;
                    }
                },

                // ':' - walk left in input position until we hit a non consonant or begin of string.
                ':' => {
                    while position >= 1 && has_flags_at(text, position - 1, flag::CONSONANT) {
                        position -= 1;
                    }
                },

                _ => panic!("Unrecognized rule prefix character {:?}", rule_character)
            };
        }

        true
    }

    fn check_suffix(&self, text: &[char], position: usize) -> bool {
        let mut position = position;

        for rule_character in &self.suffix {
            // do we have to handle the byte specially?
            if has_flags(*rule_character, flag::ALPHA_OR_QUOTE) {
                if position + 1 >= text.len() || text[position + 1] != *rule_character {
                    return false;
                }

                position += 1;
                continue;
            }

            // pos37226:
            match rule_character {
                // ' ' - next char must not be alpha or quotation mark.
                ' ' => {
                    if position + 1 < text.len() && !has_flags_at(text, position + 1, flag::ALPHA_OR_QUOTE) {
                        position += 1;
                    } else {
                        return false;
                    }
                },

                // '#' - next char must be a vowel or Y.
                '#' => {
                    if position + 1 < text.len() && has_flags_at(text, position + 1, flag::VOWEL_OR_Y) {
                        position += 1;
                    } else {
                        return false;
                    }
                },

                // '.' - unknown?
                '.' => {
                    // Note: this code is never triggered in the test suite. Does it have a
                    // function?
                    if position + 1 < text.len() && has_flags_at(text, position, flag::OXO8) {
                        position += 1;
                    } else {
                        return false;
                    }
                },

                // '&' - next char must be a dipthong or next chars must be 'HC' or 'HS'
                #[allow(clippy::if_same_then_else)]
                '&' => {
                    if position + 1 < text.len() && has_flags_at(text, position + 1, flag::DIPTHONG) {
                        // Character is dipthong
                        position += 1;
                    } else if position + 2 < text.len() && text[position + 1] == 'H' && text[position + 2] == 'C' {
                        // HC
                        position += 2;
                    } else if position + 2 < text.len() && text[position + 1] == 'H' && text[position + 2] == 'S' {
                        // HS
                        position += 2;
                    } else {
                        return false;
                    }
                },

                // '@' - next char must be voiced and not 'H'.
                #[allow(clippy::if_same_then_else)]
                '@' => {
                    // Note, in the original source, the comment for this character says
                    // "voiced and not H", but the original code implements "voiced or H".
                    if position + 1 < text.len() && has_flags_at(text, position + 1, flag::VOICED) {
                        // Voiced character
                        position += 1;
                    } else if position + 1 < text.len() && text[position + 1] == 'H' {
                        // H
                        position += 1;
                    } else if position + 1 < text.len() && (text[position + 1] == 'C' || text[position + 1] == 'S' || text[position + 1] == 'T') {
                        // C, S, or T
                        // FIXME: This is illogical and can never be reached. Bug in original code? reciter.c:489 (pos37367)
                        unreachable!("Should not be reachable for input character {:?}, bug in original code?", text[position + 1]);
                    } else {
                        return false;
                    }
                },

                // '^' - next char must be a consonant.
                '^' => {
                    if position + 1 < text.len() && has_flags_at(text, position + 1, flag::CONSONANT) {
                        position += 1;
                    } else {
                        return false;
                    }
                },

                // '+' - next char must be either 'E', 'I' or 'Y'.
                '+' => {
                    if position + 1 < text.len() && (text[position + 1] == 'E' || text[position + 1] == 'I' || text[position + 1] == 'Y') {
                        position += 1;
                    } else {
                        return false;
                    }
                },

                // ':' - walk right in input position until we hit a non consonant.
                ':' => {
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
                '%' => {
                    if position + 3 < text.len() && text[position + 1] == 'I' && text[position + 2] == 'N' && text[position + 3] == 'G' {
                        // ING
                        position += 3;
                    } else if position + 1 < text.len() && text[position + 1] == 'E' && (position + 2 >= text.len() || !has_flags_at(text, position + 2, flag::ALPHA_OR_QUOTE)) {
                        // E not followed by alpha or quote
                        position += 1;
                    } else if position + 2 < text.len() && text[position + 1] == 'E' && (text[position + 2] == 'R' || text[position + 2] == 'S' || text[position + 2] == 'D') {
                        // ER, ES, or ED
                        position += 2;
                    } else if position + 3 < text.len() && text[position + 1] == 'E' && text[position + 2] == 'L' && text[position + 3] == 'Y' {
                        // ELY
                        position += 3;
                    } else if position + 4 < text.len() && text[position + 1] == 'E' && text[position + 2] == 'F' && text[position + 3] == 'U' && text[position + 4] == 'L' {
                        // EFUL
                        position += 4;
                    } else {
                        return false;
                    }
                },

                _ => panic!("Unrecognized rule suffix character {:?}", rule_character)
            };
        }

        true
    }

    fn matches(&self, text: &[char], position: usize) -> bool {
        // Check if the source matches
        if !text[position..].starts_with(&self.source) {
            return false;
        }

        // Check if the prefix matches
        if !self.check_prefix(text, position) {
            return false;
        }

        // Check if the suffix matches
        if !self.check_suffix(text, position + (self.source.len() - 1)) {
            return false;
        }

        true
    }
}

fn has_flags(character: char, flag: CharacterFlag) -> bool {
    flags_for_character(character) & flag != 0
}

fn has_flags_at(text: &[char], position: usize, flag: CharacterFlag) -> bool {
    flags_for_character(text[position]) & flag != 0
}

/// Convert the input text to a representation using phonemes.
pub fn text_to_phonemes(text: &str) -> Result<String, ReciterError> {
    let mut output = String::new();

    // Pad the input string with spaces so the ends have word boundaries.
    // Upper-casing is folded into the char collection: `to_ascii_uppercase()`
    // first was a full intermediate String per utterance (F0 leg 4 — per-call
    // churn, same family as the rule-materialization hoist).
    let mut input: Vec<char> = Vec::with_capacity(text.len() + 2);
    input.push(' ');
    input.extend(text.chars().map(|c| c.to_ascii_uppercase()));
    input.push(' ');

    // Built once per utterance and reused: the rules are pure const data, so
    // rebuilding them per RULESET_2 character (the old call site, inside the
    // loop below) was pure allocation churn on digit/punctuation-heavy text.
    let cr = character_rules();

    let mut index = 0;

    // Note: the original implementation bounds this by a maximum of 10000 iterations due to a lack
    // of error checking.
    while index < input.len() {
        let character = input[index];

        // Check for "." not followed by a number
        if character == '.' && (index + 1 >= input.len() || !has_flags_at(&input, index + 1, flag::NUMERIC)) {
            output += ".";
            index += 1;
            continue;
        }

        // Replace characters without flags with spaces
        if flags_for_character(character) == 0 {
            output += " ";
            index += 1;
            continue;
        }

        // Apply character rules if the rule set 2 flag is set
        if has_flags(character, flag::RULESET_2) {
            if let Some(rule) = cr.iter().find(|rule| rule.matches(&input, index)) {
                index += rule.source.len();
                output += rule.target;
            } else {
                return Err(ReciterError::NoMatchingCharacterRuleFoundAtIndex(index));
            }

            continue;
        }

        // Non-alpha or quote characters should be covered by rule set 2
        if !has_flags(character, flag::ALPHA_OR_QUOTE) {
            return Err(ReciterError::BadPunctuation);
        }

        // Find and apply the first matching rule that has the character as its starting character
        match find_matching_rule(&input, index, character) {
            Some(rule) => {
                index += rule.source.len();
                output += rule.target;
            }
            None => {
                return Err(ReciterError::NoRulesForCharacter(character));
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
    use super::*;

    /// The pre-F0-leg-4 scan, verbatim in its candidate semantics: walk every
    /// rule in declaration order, materialize first, gate second
    /// (`!source.is_empty() && source[0] == character`), `matches()` third.
    /// This is deliberately an *oracle*, not a re-implementation of the new
    /// bucket scan — the new path is index-based and shares no loop with this
    /// one (test-authoring rule 4: an oracle that duplicates the loop agrees
    /// with itself).
    fn find_matching_rule_pre_leg4(
        input: &[char],
        index: usize,
        character: char,
    ) -> Option<(&'static str, usize)> {
        for (pattern, replacement) in rules::RULES {
            if let Ok(rule) = ReciterRule::new(pattern, replacement) {
                if !rule.source.is_empty()
                    && rule.source[0] == character
                    && rule.matches(input, index)
                {
                    // The consumed length travels with the target: two rules
                    // sharing a target must not mask a source-length
                    // divergence (a matched rule also advances `index` by
                    // `source.len()` in the caller).
                    return Some((rule.target, rule.source.len()));
                }
            }
        }
        None
    }

    fn padded_upper(text: &str) -> Vec<char> {
        let mut input: Vec<char> = Vec::with_capacity(text.len() + 2);
        input.push(' ');
        input.extend(text.chars().map(|c| c.to_ascii_uppercase()));
        input.push(' ');
        input
    }

    /// The fixtures are the ones the text→phoneme canon pins bench-side
    /// (hello / sentence / the arm-picker) plus a letter-completeness probe:
    /// every A–Z character hits the scan at least once, so the bucket table
    /// is exercised for all 26 letters.
    const FIXTURES: &[&str] = &[
        "Hello",
        "Call me Ishmael.",
        "The CHILDREN sang 3 songs; people's (fine!) - 100TH time?",
        "QI ZJAX WEEK VEX JOG KUFY BOX GAZEMPH",
    ];

    #[test]
    fn bucket_scan_matches_the_pre_leg4_gate_on_every_position() {
        for fixture in FIXTURES {
            let input = padded_upper(fixture);
            for index in 0..input.len() {
                let character = input[index];
                let old = find_matching_rule_pre_leg4(&input, index, character);
                let new = super::find_matching_rule(&input, index, character)
                    .map(|r| (r.target, r.source.len()));
                assert_eq!(
                    old,
                    new,
                    "divergence at fixture {fixture:?} index {index} character {character:?}"
                );
            }
        }
    }

    #[test]
    fn buckets_partition_the_table_in_declaration_order() {
        // Every rule at HEAD is bucketable: the prefix sum ends at the full
        // table. A future rule with a malformed pattern or a source outside
        // A–Z breaks this leg — the honest place to notice is here, not in a
        // silently narrower scan.
        assert_eq!(super::RULE_STARTS[26] as usize, N_RULES);
        let mut seen = [false; N_RULES];
        for k in 0..26 {
            let letter = (b'A' + k as u8) as char;
            let bucket = super::rules_for_character(letter);
            let mut previous = None;
            for &i in bucket {
                assert!(!seen[i as usize], "rule {i} in two buckets");
                seen[i as usize] = true;
                if let Some(p) = previous {
                    assert!(p < i, "bucket for {letter} is not declaration-ordered");
                }
                previous = Some(i);
                // Membership agrees with the old gate, rule by rule.
                let (pattern, _) = rules::RULES[i as usize];
                let Ok(rule) = ReciterRule::new(pattern, "") else {
                    panic!("bucketed rule {i} must parse");
                };
                assert_eq!(rule.source.first(), Some(&letter));
            }
        }
        assert!(seen.iter().all(|s| *s), "some rule is in no bucket");
    }
}

