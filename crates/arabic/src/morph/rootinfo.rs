// SPDX-License-Identifier: GPL-3.0-or-later

//! From what the root of a lexeme is rebuilt.
//!
//! The database writes a root letter by letter, `ك.ت.ب`, but it masks every و, every ي and every
//! hamza: the root of `قال` is `ق.#.ل`. Which letter is meant shows in the patterns of the stems. A
//! pattern is a stem with a digit in the place of each root letter that is not masked: the stem
//! `قُول` has the pattern `1ُو3`, with a و where the second letter belongs.
//!
//! So every stem line can vote for a class of letters: `W` for و, `Y` for ي, `H` for a hamza. Only the
//! reader's dictionaries can tell which root really exists, and they are not asked here. What is
//! stored is therefore no root but an order in which to try the classes:
//!
//! - `كتب`: no letter of the root is masked.
//! - `ق#ل|WYH`: the masked letter is most likely a و, else a ي, else a hamza.
//! - `ج##|YH:10025,WH:7041,…`: two letters are masked. The nine pairs of classes follow with their
//!   scores, the best one first.
//! - The empty string: the root is not usable, or more than two letters are masked.
//!
//! Two lexemes with the same masked root can have different roots (`باع` "to sell" is from بيع, `باع`
//! "fathom" from بوع), so the votes are counted for each lexeme. The votes of the word family, all
//! lexemes with the same masked root, are counted too, for what the lexeme itself leaves open.

use std::cmp::Reverse;
use std::collections::HashMap;
use std::ops::Range;

use super::is_diac;

const FATHA: char = '\u{064E}';
const DAMMA: char = '\u{064F}';
const KASRA: char = '\u{0650}';
const SHADDA: char = '\u{0651}';
const ALEF: char = '\u{0627}';
const WAW: char = '\u{0648}';
const YEH: char = '\u{064A}';

/// The features of a stem line that say something about the root. `lex` has its ending.
#[derive(Clone, Copy)]
pub struct Line<'a> {
    pub lex: &'a str,
    pub pos: &'a str,
    pub root: &'a str,
    pub pattern: &'a str,
}

/// What a masked letter can be.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Class {
    Waw,
    Yeh,
    Hamza,
}

const CLASSES: [Class; 3] = [Class::Waw, Class::Yeh, Class::Hamza];

impl Class {
    fn of(letter: char) -> Option<Class> {
        match letter {
            WAW => Some(Class::Waw),
            YEH => Some(Class::Yeh),
            'أ' | 'إ' | 'آ' | 'ؤ' | 'ئ' | 'ء' => Some(Class::Hamza),
            _ => None,
        }
    }

    fn code(self) -> char {
        match self {
            Class::Waw => 'W',
            Class::Yeh => 'Y',
            Class::Hamza => 'H',
        }
    }
}

/// How often each class was seen. The classes stand in the order in which they were seen first,
/// because that order decides between equal counts.
#[derive(Default)]
struct Counter(Vec<(Class, u32)>);

impl Counter {
    fn add(&mut self, class: Class) {
        match self.0.iter_mut().find(|(seen, _)| *seen == class) {
            Some((_, count)) => *count += 1,
            None => self.0.push((class, 1)),
        }
    }

    fn count(&self, class: Class) -> u32 {
        let entry = self.0.iter().find(|(seen, _)| *seen == class);
        entry.map_or(0, |&(_, count)| count)
    }

    /// The classes that were seen, the most frequent one first.
    fn most_common(&self) -> Vec<Class> {
        let mut counts = self.0.clone();
        // This sort is stable, so equal counts stay in their order.
        counts.sort_by_key(|&(_, count)| Reverse(count));
        counts.into_iter().map(|(class, _)| class).collect()
    }
}

/// The numbers of the masked letters of a root. Its first letter has the number 1.
fn masked_letters(parts: &[&str]) -> Vec<usize> {
    let masked = parts.iter().zip(1..).filter(|(part, _)| **part == "#");
    masked.map(|(_, number)| number).collect()
}

/// Where the masked letters `first` to `last` stand in a pattern: behind all letters with a smaller
/// number and before all with a larger one. A digit that is there twice counts where it stands
/// first. The range can end before it starts; then it has nothing in it.
fn slot(pattern: &[char], first: usize, last: usize) -> Range<usize> {
    let mut digits: Vec<(usize, usize)> = Vec::new();
    for (at, c) in pattern.iter().enumerate() {
        if let Some(digit) = c.to_digit(10) {
            let digit = digit as usize;
            if !digits.iter().any(|&(seen, _)| seen == digit) {
                digits.push((digit, at));
            }
        }
    }
    let smaller = digits.iter().filter(|(digit, _)| *digit < first);
    let larger = digits.iter().filter(|(digit, _)| *digit > last);
    let start = smaller.map(|&(_, at)| at + 1).max().unwrap_or(0);
    let end = larger.map(|&(_, at)| at).min().unwrap_or(pattern.len());
    start..end
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Vote {
    class: Class,
    /// False when the و or ي can be a mere long vowel. Such a vowel often belongs to the word
    /// pattern and not to the root: `مِيزان` has a ي, but its root is وزن.
    strong: bool,
}

/// The vote of a pattern for a masked letter that has no other masked letter next to it. `number`
/// is the number of the letter in the root.
fn single_vote(pattern: &[char], number: usize) -> Option<Vote> {
    let mut letters = slot(pattern, number, number)
        .filter(|&at| !is_diac(pattern[at]) && !pattern[at].is_ascii_digit());
    // When there are several letters, the others belong to the word pattern: before the first letter
    // of the root it is a prefix, behind a later letter an ending or a long vowel.
    let at = match number {
        1 => letters.next_back(),
        _ => letters.next(),
    }?;
    let letter = pattern[at];
    let class = Class::of(letter)?;
    let before = at.checked_sub(1).map(|before| pattern[before]);
    let after = pattern.get(at + 1).copied();
    let behind_alef = pattern[..at].iter().rev().find(|&&c| !is_diac(c)) == Some(&ALEF);
    if class == Class::Hamza {
        // Behind an alef a و or ي of the root is written as a hamza too: `قائِل` is from قول, `سَماء` from
        // سمو. So this hamza says nothing.
        let says_nothing = behind_alef && matches!(letter, 'ئ' | 'ء');
        return (!says_nothing).then_some(Vote {
            class,
            strong: true,
        });
    }
    let is_long_vowel = matches!((before, letter), (Some(DAMMA), WAW) | (Some(KASRA), YEH));
    // A long vowel with a shadda (`ُوّ`, `ِيّ`) does not count as a letter with a vowel of its own.
    let has_own_vowel = matches!(after, Some(FATHA | DAMMA | KASRA | SHADDA | ALEF))
        && !(is_long_vowel && after == Some(SHADDA));
    // Behind a fatha the letter is the second half of `aw` or `ay`.
    let strong = has_own_vowel || before == Some(FATHA) || behind_alef;
    Some(Vote { class, strong })
}

/// The votes of a pattern for the two masked letters of a root that has `length` letters: for each
/// letter that shows in the pattern its number and its class.
fn pair_votes(pattern: &[char], pair: [usize; 2], length: usize) -> Vec<(usize, Class)> {
    let [first, last] = pair;
    let found = if last - first == 1 {
        // Both stand in one place, so the first and the last letter there are taken for them.
        let place = pattern.get(slot(pattern, first, last)).unwrap_or_default();
        let letters: Vec<char> = place.iter().copied().filter(|&c| !is_diac(c)).collect();
        match letters[..] {
            [] => vec![],
            [only] if last == length => vec![(last, Class::of(only))],
            [only] => vec![(first, Class::of(only))],
            // At the start of the root the letters before the last two are a prefix.
            [.., one, other] if first == 1 => {
                vec![(first, Class::of(one)), (last, Class::of(other))]
            }
            [one, .., other] => vec![(first, Class::of(one)), (last, Class::of(other))],
        }
    } else {
        let class = |number| single_vote(pattern, number).map(|vote| vote.class);
        pair.map(|number| (number, class(number))).to_vec()
    };
    let known = found.into_iter();
    known
        .filter_map(|(number, class)| Some((number, class?)))
        .collect()
}

/// The vowel in the ending of a verb, which is the vowel of its imperfect: `u` for `قال-u_1`.
fn ending_vowel(lex: &str) -> &str {
    let endings = lex.split('-').skip(1);
    endings
        .filter_map(|ending| Some(ending.split_once('_')?.0))
        .find(|vowels| !vowels.is_empty() && vowels.bytes().all(|vowel| b"aiu".contains(&vowel)))
        .unwrap_or_default()
}

/// Counted votes: by the `lex` of a lexeme or the masked root of a word family, and by the number
/// of the masked letter.
type Votes<'a> = HashMap<(&'a str, usize), Counter>;

/// The votes of all stem lines.
#[derive(Default)]
struct Evidence<'a> {
    // For roots with one masked letter.
    strong: Votes<'a>,
    weak: Votes<'a>,
    family: Votes<'a>,
    // For roots with two.
    pair: Votes<'a>,
    pair_family: Votes<'a>,
}

impl<'a> Evidence<'a> {
    fn add(&mut self, line: Line<'a>) {
        let parts: Vec<&str> = line.root.split('.').collect();
        let pattern: Vec<char> = line.pattern.chars().collect();
        match masked_letters(&parts)[..] {
            [number] => {
                if let Some(Vote { class, strong }) = single_vote(&pattern, number) {
                    let own = if strong {
                        &mut self.strong
                    } else {
                        &mut self.weak
                    };
                    own.entry((line.lex, number)).or_default().add(class);
                    let family = self.family.entry((line.root, number));
                    family.or_default().add(class);
                }
            }
            [first, last] => {
                for (number, class) in pair_votes(&pattern, [first, last], parts.len()) {
                    let own = self.pair.entry((line.lex, number));
                    own.or_default().add(class);
                    let family = self.pair_family.entry((line.root, number));
                    family.or_default().add(class);
                }
            }
            _ => {}
        }
    }

    /// The order in which to try the three classes for the only masked letter of a root.
    fn order(&self, line: Line, number: usize, length: usize) -> Vec<Class> {
        let seen = |votes: &Votes, key: (&str, usize)| {
            let counter = votes.get(&key);
            counter.map(Counter::most_common).unwrap_or_default()
        };
        let strong = seen(&self.strong, (line.lex, number));
        let weak = seen(&self.weak, (line.lex, number));
        let family = seen(&self.family, (line.root, number));

        // A hamza that is heard is one of the root, unless other stems have a و or ي there.
        let only_hamza = (strong == [Class::Hamza]).then_some(Class::Hamza);
        // The imperfect of a verb tells its middle or last letter: يَقُول has a و, يَبِيع has a ي.
        let has_hint = line.pos == "verb" && number >= 2 && length == 3;
        let hint = match ending_vowel(line.lex) {
            "u" if has_hint => Some(Class::Waw),
            "i" if has_hint => Some(Class::Yeh),
            _ => None,
        };
        // Inside a word the word pattern makes the long vowels (`مِيزان` from وزن, `أَقام` from قوم), so
        // there the word family says more than the weak votes of the lexeme. For the last letter of a
        // root it is the other way round. Both were measured against the roots in dictionaries.
        let (next, then) = if number < length {
            (family, weak)
        } else {
            (weak, family)
        };
        let mut order = Vec::new();
        let first = only_hamza.into_iter().chain(hint);
        for class in first.chain(strong).chain(next).chain(then).chain(CLASSES) {
            if !order.contains(&class) {
                order.push(class);
            }
        }
        order
    }

    /// The pairs of classes for the two masked letters of a root with their scores. The votes of the
    /// lexeme itself count a thousand times as much as those of its word family.
    fn scored_pairs(&self, line: Line, pair: [usize; 2]) -> Vec<(u32, [Class; 2])> {
        let count = |votes: &Votes, key: (&str, usize), class: Class| {
            votes.get(&key).map_or(0, |counter| counter.count(class))
        };
        let score = |number: usize, class: Class| {
            1000 * count(&self.pair, (line.lex, number), class)
                + count(&self.pair_family, (line.root, number), class)
        };
        let mut pairs = Vec::new();
        for one in CLASSES {
            for other in CLASSES {
                pairs.push((score(pair[0], one) + score(pair[1], other), [one, other]));
            }
        }
        // This sort is stable: pairs with equal scores stay in the order WW, WY, WH, YW and so on.
        pairs.sort_by_key(|&(score, _)| Reverse(score));
        pairs
    }

    fn rootinfo(&self, line: Line) -> String {
        let parts: Vec<&str> = line.root.split('.').collect();
        // `NTWS` ("no root") and a root that is written without dots are not usable.
        let is_usable =
            (2..=5).contains(&parts.len()) && parts.iter().all(|part| part.chars().count() == 1);
        if !is_usable {
            return String::new();
        }
        let letters = parts.concat();
        match masked_letters(&parts)[..] {
            [] => letters,
            [number] => {
                let order = self.order(line, number, parts.len());
                let codes: String = order.into_iter().map(Class::code).collect();
                format!("{letters}|{codes}")
            }
            [first, last] => {
                let pairs = self.scored_pairs(line, [first, last]).into_iter();
                let pairs = pairs
                    .map(|(score, [one, other])| format!("{}{}:{score}", one.code(), other.code()));
                format!("{letters}|{}", pairs.collect::<Vec<_>>().join(","))
            }
            _ => String::new(),
        }
    }
}

/// The root information of every lexeme by its `lex` with the ending. The votes of all its lines
/// count; the root and the word class are those of the last line. A line without a root is left out.
pub fn root_infos<'a>(lines: impl Iterator<Item = Line<'a>>) -> HashMap<&'a str, String> {
    let mut evidence = Evidence::default();
    let mut last_lines = HashMap::new();
    for line in lines.filter(|line| !line.root.is_empty()) {
        evidence.add(line);
        last_lines.insert(line.lex, line);
    }
    let last_lines = last_lines.into_iter();
    last_lines
        .map(|(lex, line)| (lex, evidence.rootinfo(line)))
        .collect()
}

/// The root information of a root that is known, given with its real letters: `د#ر|W` for `دور`,
/// `#ب#|HW:1` for `أبو`. As above it is empty when more than two letters are masked.
pub fn known_root(root: &str) -> String {
    let masked = |c| Class::of(c).map_or(c, |_| '#');
    let letters: String = root.chars().map(masked).collect();
    let codes: String = root
        .chars()
        .filter_map(Class::of)
        .map(Class::code)
        .collect();
    match codes.len() {
        0 => letters,
        1 => format!("{letters}|{codes}"),
        2 => format!("{letters}|{codes}:1"),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::Class::{Hamza, Waw, Yeh};
    use super::*;

    fn vote(pattern: &str, number: usize) -> Option<Vote> {
        single_vote(&pattern.chars().collect::<Vec<_>>(), number)
    }

    fn strong(class: Class) -> Option<Vote> {
        let strong = true;
        Some(Vote { class, strong })
    }

    fn weak(class: Class) -> Option<Vote> {
        let strong = false;
        Some(Vote { class, strong })
    }

    #[test]
    fn votes_for_a_letter_in_the_middle() {
        for (pattern, expected) in [
            // An alef can stand for a و and for a ي, and nothing behind it counts.
            ("1ا3", None),
            ("1ائِ3", None),
            ("1اوِ3", None),
            ("1اءَ3", None),
            // `aw` and `ay`.
            ("1َوْ3", strong(Waw)),
            ("1َيْ3", strong(Yeh)),
            // Long vowels, also with a shadda.
            ("1ُو3", weak(Waw)),
            ("1ِي3", weak(Yeh)),
            ("1ُوّ3", weak(Waw)),
            ("1ِيّ3", weak(Yeh)),
            // Consonants.
            ("1َوّ3", strong(Waw)),
            ("1ُوَ3", strong(Waw)),
            ("1ِيا3", strong(Yeh)),
            ("1ُيّا3", strong(Yeh)),
            ("1ْوُو3", strong(Waw)),
            ("1ْوِي3", strong(Waw)),
            ("1أ3", strong(Hamza)),
            // Without a vowel mark that tells more.
            ("1ْو3", weak(Waw)),
            ("1ووا3", weak(Waw)),
            // Nothing stands there, or the letters of the root are in another order.
            ("13", None),
            ("3ُو1", None),
            // A letter that comes twice counts where it comes first.
            ("1و13", weak(Waw)),
        ] {
            assert_eq!(vote(pattern, 2), expected, "{pattern}");
        }
    }

    #[test]
    fn votes_for_the_first_and_the_last_letter() {
        // Before the first letter there can be a prefix, so the last sign there is the one.
        for (pattern, expected) in [
            ("مِي2ا3", weak(Yeh)),
            ("وَ2َ3", strong(Waw)),
            ("أَ2ْ3", strong(Hamza)),
            ("أَوْ2", strong(Waw)),
            ("يُو2ِ3", weak(Waw)),
            ("2َ3", None),
            // Behind an alef a و is a consonant, but a hamza can stand for any of the three.
            ("اوْ2", strong(Waw)),
            ("ائ2", None),
            ("اأ2", strong(Hamza)),
        ] {
            assert_eq!(vote(pattern, 1), expected, "{pattern}");
        }
        // Behind the last letter there can be an ending, so there it is the first sign.
        for (pattern, expected) in [
            ("1َ2َو", strong(Waw)),
            ("1ْ2ُو", weak(Waw)),
            ("1ِ2ِي", weak(Yeh)),
            ("1َ2ِيّ", weak(Yeh)),
            ("1َ2َوات", strong(Waw)),
            // The و stands before the second letter, so it is not the last one of the root.
            ("1ُو2ِي", weak(Yeh)),
            ("1ْ2ُو2", weak(Waw)),
            ("1َ2ا", None),
            ("1َ2ّى", None),
            ("1َ2اء", None),
        ] {
            assert_eq!(vote(pattern, 3), expected, "{pattern}");
        }
    }

    #[test]
    fn votes_for_two_letters() {
        for (pair, length, pattern, expected) in [
            // The last two of three, like `ج.#.#`.
            ([2, 3], 3, "1َوِي", vec![(2, Waw), (3, Yeh)]),
            ([2, 3], 3, "1ِيء", vec![(2, Yeh), (3, Hamza)]),
            ([2, 3], 3, "1اء", vec![(3, Hamza)]),
            ([2, 3], 3, "1اي", vec![(3, Yeh)]),
            ([2, 3], 3, "1َوَيْت", vec![(2, Waw)]),
            ([2, 3], 3, "1ا", vec![]),
            // A single letter is the last one of the root, if the root ends there.
            ([2, 3], 3, "1َو", vec![(3, Waw)]),
            ([2, 3], 4, "1و4", vec![(2, Waw)]),
            ([2, 3], 4, "1ُوي4", vec![(2, Waw), (3, Yeh)]),
            // The first two: what stands before the last two letters is a prefix.
            ([1, 2], 3, "أَوْ3", vec![(1, Hamza), (2, Waw)]),
            ([1, 2], 3, "يَؤُو3", vec![(1, Hamza), (2, Waw)]),
            ([1, 2], 3, "مَآ3", vec![(2, Hamza)]),
            ([1, 2], 3, "آ3", vec![(1, Hamza)]),
            ([1, 2], 3, "3", vec![]),
            // The first and the last one: each has a place of its own.
            ([1, 3], 3, "أَ2ُو", vec![(1, Hamza), (3, Waw)]),
            ([1, 3], 3, "وَ2ِيّ", vec![(1, Waw), (3, Yeh)]),
            ([1, 3], 3, "إِ2َى", vec![(1, Hamza)]),
            ([1, 3], 3, "2ِي", vec![(3, Yeh)]),
            ([1, 3], 3, "ائ2اء", vec![]),
        ] {
            let pattern_chars: Vec<char> = pattern.chars().collect();
            let votes = pair_votes(&pattern_chars, pair, length);
            assert_eq!(votes, expected, "{pattern}");
        }
    }

    #[test]
    fn the_vowel_in_the_ending_of_a_verb() {
        for (lex, vowel) in [
            ("قال-u_1", "u"),
            ("باع-i_1", "i"),
            ("نام-a_1", "a"),
            ("عَنّ-iu_1", "iu"),
            ("طالِب_1", ""),
            ("x-_1", ""),
            ("x-w_1", ""),
            ("x-a-u_1", "u"),
            ("x-w-u_1", "u"),
            ("x-u", ""),
        ] {
            assert_eq!(ending_vowel(lex), vowel, "{lex}");
        }
    }

    /// Checks the root information of all lexemes of some stem lines, which are given by `lex`, word
    /// class, root and pattern.
    fn check(lines: &[[&str; 4]], expected: &[(&str, &str)]) {
        let lines = lines.iter().map(|&[lex, pos, root, pattern]| Line {
            lex,
            pos,
            root,
            pattern,
        });
        let infos = root_infos(lines);
        for &(lex, rootinfo) in expected {
            assert_eq!(infos[lex], rootinfo, "{lex}");
        }
        assert_eq!(infos.len(), expected.len());
    }

    #[test]
    fn equal_counts_keep_the_order_in_which_the_classes_were_seen() {
        check(
            &[
                ["yeh-first_1", "noun", "ب.#.ت", "1َيْ3"],
                ["yeh-first_1", "noun", "ب.#.ت", "1َوْ3"],
                ["waw-first_1", "noun", "ب.#.ث", "1َوْ3"],
                ["waw-first_1", "noun", "ب.#.ث", "1َيْ3"],
                ["yeh-ahead_1", "noun", "ب.#.ج", "1َوْ3"],
                ["yeh-ahead_1", "noun", "ب.#.ج", "1َيْ3"],
                ["yeh-ahead_1", "noun", "ب.#.ج", "1َيْ3"],
                // The votes of a word family: the first lexeme has none of its own.
                ["family_1", "noun", "ت.#.ب", "1ا3"],
                ["family_2", "noun", "ت.#.ب", "1َيْ3"],
                ["family_3", "noun", "ت.#.ب", "1َوْ3"],
            ],
            &[
                ("yeh-first_1", "ب#ت|YWH"),
                ("waw-first_1", "ب#ث|WYH"),
                ("yeh-ahead_1", "ب#ج|YWH"),
                ("family_1", "ت#ب|YWH"),
                ("family_2", "ت#ب|YWH"),
                ("family_3", "ت#ب|WYH"),
            ],
        );
    }

    #[test]
    fn the_family_comes_before_weak_votes_except_for_the_last_letter() {
        check(
            &[
                ["first_1", "noun", "#.ث.ب", "مِي2ا3"],
                ["first_2", "noun", "#.ث.ب", "وَ2َ3"],
                ["first_2", "noun", "#.ث.ب", "وَ2ْ3"],
                ["middle_1", "noun", "ث.#.ب", "1ُو3"],
                ["middle_2", "noun", "ث.#.ب", "1َيْ3"],
                ["middle_2", "noun", "ث.#.ب", "1َيَ3"],
                ["last_1", "noun", "ث.ب.#", "1ْ2ُو"],
                ["last_2", "noun", "ث.ب.#", "1ْ2َي"],
                ["last_2", "noun", "ث.ب.#", "1َ2َي"],
            ],
            &[
                ("first_1", "#ثب|WYH"),
                ("first_2", "#ثب|WYH"),
                ("middle_1", "ث#ب|YWH"),
                ("middle_2", "ث#ب|YWH"),
                ("last_1", "ثب#|WYH"),
                ("last_2", "ثب#|YWH"),
            ],
        );
    }

    #[test]
    fn the_imperfect_of_a_verb_comes_before_the_votes() {
        check(
            &[
                ["middle-u_1", "verb", "ج.#.ب", "1َيْ3"],
                ["middle-i_1", "verb", "ج.#.ت", "1َوْ3"],
                ["last-u_1", "verb", "ج.ب.#", "1َ2َي"],
                // No hint: another vowel, two vowels, no verb, the first letter, four letters.
                ["middle-a_1", "verb", "ج.#.ث", "1َيْ3"],
                ["middle-iu_1", "verb", "ج.#.ح", "1َيْ3"],
                ["noun-u_1", "noun", "ج.#.خ", "1َيْ3"],
                ["first-u_1", "verb", "#.ج.ب", "يَ2ِ3"],
                ["four-u_1", "verb", "ج.#.ب.د", "1َيْ3ِ4"],
            ],
            &[
                ("middle-u_1", "ج#ب|WYH"),
                ("middle-i_1", "ج#ت|YWH"),
                ("last-u_1", "جب#|WYH"),
                ("middle-a_1", "ج#ث|YWH"),
                ("middle-iu_1", "ج#ح|YWH"),
                ("noun-u_1", "ج#خ|YWH"),
                ("first-u_1", "#جب|YWH"),
                ("four-u_1", "ج#بد|YWH"),
            ],
        );
    }

    #[test]
    fn a_hamza_comes_first_when_it_is_the_only_strong_vote() {
        check(
            &[
                ["only-i_1", "verb", "ح.#.ب", "1َأَ3"],
                ["other-i_1", "verb", "ح.#.ت", "1َأَ3"],
                ["other-i_1", "verb", "ح.#.ت", "1َأَ3"],
                ["other-i_1", "verb", "ح.#.ت", "1َوْ3"],
                // A weak vote for another letter does not count against it.
                ["weak_1", "noun", "ح.ث.#", "1ُ2ُو"],
                ["weak_1", "noun", "ح.ث.#", "1َ2َأ"],
            ],
            &[
                ("only-i_1", "ح#ب|HYW"),
                ("other-i_1", "ح#ت|YHW"),
                ("weak_1", "حث#|HWY"),
            ],
        );
    }

    #[test]
    fn two_masked_letters_have_scored_pairs() {
        check(
            &[
                ["own_1", "noun", "خ.#.#", "1َوِي"],
                ["own_2", "noun", "خ.#.#", "1اء"],
                // Two lines that leave the first letter open.
                ["equal_1", "noun", "#.خ.#", "وَ2ا"],
                ["equal_1", "noun", "#.خ.#", "أَ2ْي"],
            ],
            &[
                (
                    "own_1",
                    "خ##|WY:2002,WH:1002,WW:1001,YY:1001,HY:1001,YH:1,HH:1,YW:0,HW:0",
                ),
                (
                    "own_2",
                    "خ##|WH:1002,YH:1001,HH:1001,WY:2,WW:1,YY:1,HY:1,YW:0,HW:0",
                ),
                (
                    "equal_1",
                    "#خ#|WY:2002,HY:2002,WW:1001,WH:1001,YY:1001,HW:1001,HH:1001,YW:0,YH:0",
                ),
            ],
        );
    }

    #[test]
    fn the_last_line_with_a_root_decides_and_all_lines_vote() {
        check(
            &[
                ["root_1", "noun", "د.ب.ت", "1َ2َ3"],
                ["root_1", "noun", "د.#.ت", "1َيْ3"],
                ["root_1", "noun", "", "1َوْ3"],
                ["votes_1", "noun", "د.#.ث", "1َيْ3"],
                ["votes_1", "noun", "د.#.ث", "1ا3"],
                ["noun-u_1", "verb", "د.#.ج", "1َيْ3"],
                ["noun-u_1", "noun", "د.#.ج", "1ا3"],
                ["verb-u_1", "noun", "د.#.ح", "1َيْ3"],
                ["verb-u_1", "verb", "د.#.ح", "1ا3"],
                // A lexeme without any root has no root information.
                ["none_1", "noun", "", "1َيْ3"],
            ],
            &[
                ("root_1", "د#ت|YWH"),
                ("votes_1", "د#ث|YWH"),
                ("noun-u_1", "د#ج|YWH"),
                ("verb-u_1", "د#ح|WYH"),
            ],
        );
    }

    #[test]
    fn a_usable_root_has_two_to_five_letters() {
        check(
            &[
                ["one_1", "noun", "ب", "1"],
                ["two_1", "noun", "ب.ت", "12"],
                ["five_1", "noun", "ب.ت.ث.ج.ح", "12345"],
                ["five_2", "noun", "ب.ت.ث.ج.#", "1234و"],
                ["six_1", "noun", "ب.ت.ث.ج.ح.خ", "123456"],
                ["no-dots_1", "noun", "NTWS", "NTWS"],
                ["two-in-one-part_1", "noun", "بت.ث", "12"],
                ["empty-part_1", "noun", "ب..ت", "13"],
                ["three-masked_1", "noun", "#.#.#", "أَوَى"],
            ],
            &[
                ("one_1", ""),
                ("two_1", "بت"),
                ("five_1", "بتثجح"),
                ("five_2", "بتثج#|WYH"),
                ("six_1", ""),
                ("no-dots_1", ""),
                ("two-in-one-part_1", ""),
                ("empty-part_1", ""),
                ("three-masked_1", ""),
            ],
        );
    }

    #[test]
    fn a_known_root_has_one_class_for_each_masked_letter() {
        for (root, rootinfo) in [
            ("كتب", "كتب"),
            ("ترجم", "ترجم"),
            ("دور", "د#ر|W"),
            ("بغي", "بغ#|Y"),
            ("أمن", "#من|H"),
            ("أبو", "#ب#|HW:1"),
            ("رأي", "ر##|HY:1"),
            ("ضوء", "ض##|WH:1"),
            // More than two masked letters.
            ("أوي", ""),
        ] {
            assert_eq!(known_root(root), rootinfo, "{root}");
        }
    }
}
