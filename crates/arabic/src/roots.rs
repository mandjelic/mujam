// SPDX-License-Identifier: GPL-3.0-or-later

//! The root of a word. The morphology database hides every و, every ي and every hamza of a root, and
//! `morph/rootinfo.rs` says in which order to try these letters. Which of the possible roots exist, the
//! user's dictionaries know.

use std::cmp::Reverse;
use std::slice;

use crate::headwords::Headwords;

/// A root in all its spellings that a dictionary has as a headword, as a word or in a notation of
/// roots. It has at least one, and links lead to the first.
pub type Root = Vec<String>;

/// The roots that a reading can have, the most likely one first. There are three at most.
///
/// `rootinfo` and `pos` are those of the reading. The database has a root for function words as well,
/// but it would lead to other words: `إلى` "to" would get `ألي`. So they have none here.
pub fn candidates(rootinfo: &str, pos: &str, headwords: &Headwords) -> Vec<Root> {
    let (letters, classes) = rootinfo.split_once('|').unwrap_or((rootinfo, ""));
    let masked = letters.matches('#').count();
    let has_root = match pos {
        "noun" | "verb" | "adj" | "noun_quant" | "noun_prop" => true,
        // A single known class fixes the missing letter, e.g. ط#ل|W for طويلاً.
        // Never guess between classes for an adverb: هنا "here" would get هنأ.
        "adv" => masked == 0 || (masked == 1 && matches!(classes, "W" | "Y" | "H")),
        _ => false,
    };
    if !has_root {
        return Vec::new();
    }
    let candidate =
        |classes: &[char], score: u32| Candidate::of(letters, classes, score, headwords);
    match masked {
        0 => candidate(&[], 0)
            .map(|only| only.root)
            .into_iter()
            .collect(),
        1 => {
            let found = classes.chars().filter_map(|class| candidate(&[class], 0));
            found.take(2).map(|candidate| candidate.root).collect()
        }
        _ => {
            let pairs = classes.split(',').filter_map(|pair| {
                let (classes, score) = pair.split_once(':')?;
                let classes: Vec<char> = classes.chars().collect();
                candidate(&classes, score.parse().ok()?)
            });
            let mut pairs: Vec<Candidate> = pairs.collect();
            // The score knows the word and finds the best pair. Between the others the dictionaries
            // decide. Both sorts are stable, so equal pairs stay in the order of the root information.
            pairs.sort_by_key(|pair| (Reverse(pair.score), Reverse(pair.count)));
            if let Some((_, others)) = pairs.split_first_mut() {
                others.sort_by_key(|pair| (Reverse(pair.count), Reverse(pair.score)));
            }
            pairs.into_iter().take(3).map(|pair| pair.root).collect()
        }
    }
}

struct Candidate {
    root: Root,
    /// The number of dictionaries that have its most frequent spelling.
    count: usize,
    score: u32,
}

impl Candidate {
    /// The root whose masked letters are of these classes, `None` when no dictionary has it.
    fn of(letters: &str, classes: &[char], score: u32, headwords: &Headwords) -> Option<Candidate> {
        let mut count = 0;
        let mut root = spellings(letters, classes);
        root.retain(|spelling| {
            let dictionaries = headwords.dict_count(spelling);
            count = count.max(dictionaries);
            dictionaries > 0
        });
        (count > 0).then_some(Candidate { root, count, score })
    }
}

/// Every way to write a root whose masked letters are of these classes. All ways to write the second
/// masked letter come before the next way to write the first one.
fn spellings(letters: &str, classes: &[char]) -> Vec<String> {
    let last = letters.chars().count().saturating_sub(1);
    let mut classes = classes.iter();
    let mut spellings = vec![String::new()];
    for (place, letter) in letters.chars().enumerate() {
        let choices = match letter {
            '#' => classes.next().map_or(&[][..], |&class| {
                letters_of(class, place == 0, place == last)
            }),
            _ => slice::from_ref(&letter),
        };
        let longer = spellings.iter().flat_map(|start| {
            let choices = choices.iter();
            choices.map(move |letter| format!("{start}{letter}"))
        });
        spellings = longer.collect();
    }
    spellings
}

/// The letters by which dictionaries write a masked letter of this class, the usual one first. The
/// place of the letter in the root matters: many write a hamza at the start as a mere alef, and a weak
/// letter at the end as the word has it (`دعو` or `دعا`).
fn letters_of(class: char, is_first: bool, is_last: bool) -> &'static [char] {
    match class {
        'W' if is_last => &['و', 'ا'],
        'W' => &['و'],
        'Y' if is_last => &['ي', 'ى', 'ا'],
        'Y' => &['ي'],
        'H' if is_first => &['أ', 'ا'],
        'H' if is_last => &['أ', 'ء', 'ؤ', 'ئ', 'ا'],
        'H' => &['أ', 'ؤ', 'ئ', 'ء'],
        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The roots of a reading as one line: the spellings of a root with a space between them, the roots
    /// with a bar.
    fn found(rootinfo: &str, pos: &str, headwords: &Headwords) -> String {
        let roots = candidates(rootinfo, pos, headwords);
        assert!(roots.iter().all(|root| !root.is_empty()));
        let roots: Vec<String> = roots.iter().map(|root| root.join(" ")).collect();
        roots.join(" | ")
    }

    #[test]
    fn a_root_without_a_masked_letter_exists_or_not() {
        let headwords = Headwords::of(&[&["كتب", "ط ل ب", "0 د ر س", "علي"]]);
        for (rootinfo, expected) in [
            ("كتب", "كتب"),
            ("طلب", "طلب"),
            ("درس", "درس"),
            ("شمس", ""),
            // A dictionary writes this word so, but as a root it does not have it.
            ("على", ""),
            ("", ""),
        ] {
            assert_eq!(found(rootinfo, "noun", &headwords), expected, "{rootinfo}");
        }
    }

    #[test]
    fn only_some_word_classes_have_a_root() {
        let headwords = Headwords::of(&[&["فقط", "هنأ", "ألي", "طول", "يمن", "أمن"]]);
        for pos in ["noun", "verb", "adj", "noun_quant", "noun_prop"] {
            assert_eq!(found("فقط", pos, &headwords), "فقط", "{pos}");
            assert_eq!(found("هن#|HYW", pos, &headwords), "هنأ", "{pos}");
        }
        assert_eq!(found("فقط", "adv", &headwords), "فقط");
        assert_eq!(found("هن#|HYW", "adv", &headwords), "");
        assert_eq!(found("ط#ل|W", "adv", &headwords), "طول");
        assert_eq!(found("#من|Y", "adv", &headwords), "يمن");
        assert_eq!(found("#من|YHW", "adv", &headwords), "");
        for pos in [
            "prep",
            "conj",
            "part_neg",
            "pron",
            "verb_pseudo",
            "adj_comp",
            "",
        ] {
            assert_eq!(found("فقط", pos, &headwords), "", "{pos}");
            assert_eq!(found("#ل#|HY:1", pos, &headwords), "", "{pos}");
        }
    }

    #[test]
    fn the_letters_that_can_stand_for_a_masked_one() {
        // Every letter that is written for one of the three classes somewhere, in each of the places.
        let letters = "ابأإآؤئءويى";
        let all = |start: &str, end: &str| -> Vec<String> {
            let words = letters
                .chars()
                .map(|letter| format!("{start}{letter}{end}"));
            words.collect()
        };
        let words = [all("", "كل"), all("ق", "ل"), all("دع", "")].concat();
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        let headwords = Headwords::of(&[&words]);
        for (rootinfo, expected) in [
            ("#كل|W", "وكل"),
            ("#كل|Y", "يكل"),
            ("#كل|H", "أكل اكل"),
            ("ق#ل|W", "قول"),
            ("ق#ل|Y", "قيل"),
            ("ق#ل|H", "قأل قؤل قئل قءل"),
            ("دع#|W", "دعو دعا"),
            ("دع#|Y", "دعي دعى دعا"),
            ("دع#|H", "دعأ دعء دعؤ دعئ دعا"),
        ] {
            assert_eq!(found(rootinfo, "verb", &headwords), expected, "{rootinfo}");
        }
    }

    #[test]
    fn with_one_masked_letter_the_first_two_classes_that_exist_are_taken() {
        let headwords = Headwords::of(&[&["قول", "ق ي ل", "قأل"], &["قيل", "قأل"]]);
        // The number of dictionaries does not matter here.
        assert_eq!(found("ق#ل|WYH", "verb", &headwords), "قول | قيل");
        assert_eq!(found("ق#ل|HYW", "verb", &headwords), "قأل | قيل");
        // The information about a known root can name fewer classes.
        assert_eq!(found("ق#ل|Y", "verb", &headwords), "قيل");
        let headwords = Headwords::of(&[&["قأل", "قءل"]]);
        assert_eq!(found("ق#ل|WYH", "verb", &headwords), "قأل قءل");
        // Two roots can have a spelling in common.
        let headwords = Headwords::of(&[&["دعا", "دعي"]]);
        assert_eq!(found("دع#|WYH", "verb", &headwords), "دعا | دعي دعا");
    }

    #[test]
    fn with_two_masked_letters_the_best_pair_comes_first_and_then_the_most_frequent_ones() {
        let rootinfo = "ج##|YH:900,WH:800,WW:300,WY:300,HY:200,YY:100,HH:7,HW:6,YW:5";
        let one = &["جوء", "جوو", "جوي", "جأي"][..];
        let headwords = Headwords::of(&[one]);
        // No dictionary has the pair with the highest score. The others are in one dictionary each.
        assert_eq!(found(rootinfo, "verb", &headwords), "جوء | جوو | جوي");
        let headwords = Headwords::of(&[one, &["جأي", "جوي", "جيء"], &["جأي"]]);
        // `جأي` is in three dictionaries, `جوي` in two, the others in one.
        assert_eq!(found(rootinfo, "verb", &headwords), "جيء | جأي | جوي");

        // Between equal scores the count decides. It is that of the most frequent spelling.
        let headwords = Headwords::of(&[&["جوو", "جوي", "جوى"], &["جوى"]]);
        assert_eq!(found(rootinfo, "verb", &headwords), "جوي جوى | جوو");
        let headwords = Headwords::of(&[&["جوو", "جوي", "جوى"], &["جوي"]]);
        assert_eq!(found(rootinfo, "verb", &headwords), "جوي جوى | جوو");
        // It is not the sum: `جوو` is in three dictionaries, each spelling of the other root in two.
        let all = &["جوو", "جوي", "جوى"][..];
        let headwords = Headwords::of(&[all, all, &["جوو"]]);
        assert_eq!(found(rootinfo, "verb", &headwords), "جوو | جوي جوى");
        // The spellings: first all with the first way to write the first letter.
        let headwords = Headwords::of(&[&["أبو", "ابا", "ابو", "أبا"]]);
        assert_eq!(found("#ب#|HW:1", "noun", &headwords), "أبو أبا ابو ابا");
    }

    #[test]
    fn a_damaged_root_information_gives_no_root() {
        let headwords = Headwords::of(&[&["كتب", "قول"]]);
        for rootinfo in [
            "|",
            "ق#ل",
            "ق#ل|",
            "ق#ل|X",
            "#ت#|",
            "#ت#|WW",
            "#ت#|WW:x",
            "###|WWW:1",
        ] {
            assert_eq!(found(rootinfo, "noun", &headwords), "", "{rootinfo}");
        }
    }
}
