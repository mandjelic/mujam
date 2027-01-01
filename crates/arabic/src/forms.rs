// SPDX-License-Identifier: GPL-3.0-or-later

//! Under which headwords the dictionaries can have an article about a reading. Many do not have the
//! dictionary form as it is: they write it with its vowel marks or with its hamza on another letter, or
//! they have only its root.

use crate::headwords::Headwords;
use crate::resolve::Word;
use crate::roots::Root;
use crate::text::{is_mark, skeleton};

/// How a headword belongs to a reading. The headwords of a reading come in this order.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Kind {
    /// The dictionary form as a dictionary spells it: with vowel marks, with a full stop, with an
    /// invisible character.
    Spelling,
    /// The same word with other letters (`Headwords::twins`).
    Twin,
    /// A verb with the pronoun `ه`. Lane's lexicon files many verbs under it. In other dictionaries it is
    /// another word.
    VerbWithObject,
    /// A root of the word.
    Root,
    /// A headword that writes such a root with spaces, with a bar or with a number: `0 ك ت ب`.
    RootNotation,
}

/// A headword with the places of the dictionaries that have it.
#[derive(Clone, Debug, PartialEq)]
pub struct Form<'a> {
    pub kind: Kind,
    pub headword: &'a str,
    pub dictionaries: Vec<usize>,
}

/// The headwords for a reading of a word.
pub fn of_reading<'a>(headwords: &'a Headwords, word: &Word, reading: usize) -> Vec<Form<'a>> {
    let found = &word.analyzed.readings[reading];
    forms(
        headwords,
        &found.key,
        linked_roots(&found.rootinfo, &word.roots[reading]),
        found.pos == "verb",
    )
}

/// The headwords for a word that was typed or stands in a link.
pub fn of_text<'a>(headwords: &'a Headwords, text: &str) -> Vec<Form<'a>> {
    forms(headwords, &skeleton(text), &[], false)
}

fn forms<'a>(
    headwords: &'a Headwords,
    key: &str,
    roots: &[Root],
    is_verb: bool,
) -> Vec<Form<'a>> {
    let mut forms: Vec<Form<'a>> = Vec::new();
    let mut add = |kind, spellings: Vec<crate::headwords::Spelling<'a>>| {
        for spelling in spellings {
            if !forms.iter().any(|form| form.headword == spelling.text) {
                forms.push(Form {
                    kind,
                    headword: spelling.text,
                    dictionaries: spelling.dictionaries,
                });
            }
        }
    };
    add(Kind::Spelling, headwords.spellings(key));
    for twin in headwords.twins(key) {
        add(Kind::Twin, headwords.spellings(twin));
    }
    if is_verb {
        let with_object = headwords.spellings(&format!("{key}ه"));
        add(Kind::VerbWithObject, with_object);
    }
    let roots: Vec<&str> = roots.iter().flatten().map(String::as_str).collect();
    for root in &roots {
        // With vowel marks it is another word of the root, such as كُتُب for the root of كِتاب.
        let mut spellings = headwords.spellings(root);
        spellings.retain(|spelling| !spelling.text.contains(is_mark));
        add(Kind::Root, spellings);
    }
    for root in roots.into_iter().chain([key]) {
        add(Kind::RootNotation, headwords.root_notations(root));
    }
    forms
}

/// The roots whose articles belong to a reading. The first candidate is the right root for most words.
/// But dictionaries do not agree whether a root ends in و or in ي, so the second candidate is taken as well
/// when the last letter is hidden and no other one: `دع#|WYH`.
fn linked_roots<'a>(rootinfo: &str, candidates: &'a [Root]) -> &'a [Root] {
    let letters = rootinfo.split('|').next().unwrap_or_default();
    let first_hidden = letters.find('#');
    let only_last_is_hidden = first_hidden.is_some_and(|at| at + 1 == letters.len());
    let number = 1 + usize::from(only_last_is_hidden);
    &candidates[..number.min(candidates.len())]
}

#[cfg(test)]
mod tests {
    use super::Kind::{Root, RootNotation, Spelling, Twin, VerbWithObject};
    use super::*;
    use crate::morph::Morph;
    use crate::testing::mini_db_with;

    /// The headwords for the reading with this dictionary form, without the dictionaries.
    fn found<'a>(headwords: &'a Headwords, token: &str, lemma: &str) -> Vec<(Kind, &'a str)> {
        let stems = "\
دعا\tperfect\tdiac:دَعا lex:دَعا-u_1 root:د.ع.# pattern:1َ2ا gloss:called pos_lex_logprob:-4.0\n\
مسؤول\tnoun\tdiac:مَسْؤُول lex:مَسْؤُول_1 root:س.#.ل pattern:مَ1ْ2ُو3 gloss:official pos_lex_logprob:-4.0\n";
        let morph = Morph::compiled(&mini_db_with(stems));
        let word = Word::new(&morph, headwords, token);
        let readings = &word.analyzed.readings;
        let at = readings.iter().position(|reading| reading.lemma == lemma);
        let at = at.unwrap_or_else(|| panic!("{token} has no reading {lemma}"));
        let forms = of_reading(headwords, &word, at);
        forms.iter().map(|form| (form.kind, form.headword)).collect()
    }

    #[test]
    fn a_reading_is_found_under_every_spelling_and_its_root() {
        let headwords = Headwords::of(&[
            &["كِتَاب", "كتب", "كَتَبَ"],
            &["كتاب.", "0 ك ت ب", "كتب1"],
            &["كتاب", "كِتَاب"],
        ]);
        assert_eq!(
            found(&headwords, "الكتاب", "كِتاب"),
            [
                (Spelling, "كِتَاب"),
                (Spelling, "كتاب"),
                (Spelling, "كتاب."),
                (Root, "كتب"),
                (RootNotation, "0 ك ت ب"),
                (RootNotation, "كتب1"),
            ]
        );
        // The root of this verb is spelled like the verb itself.
        assert_eq!(
            found(&headwords, "كتب", "كَتَب"),
            [
                (Spelling, "كتب"),
                (Spelling, "كَتَبَ"),
                (RootNotation, "0 ك ت ب"),
                (RootNotation, "كتب1"),
            ]
        );
    }

    #[test]
    fn other_letters_and_a_pronoun_can_belong_to_the_word() {
        let headwords = Headwords::of(&[&["مَسْئُول", "كتبه"], &["كتب"]]);
        let official = found(&headwords, "مسؤول", "مَسْؤُول");
        assert_eq!(official, [(Twin, "مَسْئُول")]);
        let wrote = found(&headwords, "كتب", "كَتَب");
        assert_eq!(wrote, [(Spelling, "كتب"), (VerbWithObject, "كتبه")]);
    }

    #[test]
    fn a_root_that_ends_in_a_weak_letter_is_looked_up_in_both_ways() {
        let headwords = Headwords::of(&[&["دعو"], &["دعي"]]);
        let called = found(&headwords, "دعا", "دَعا");
        assert_eq!(called, [(Root, "دعو"), (Root, "دعي")]);
    }

    #[test]
    fn a_typed_root_finds_its_notations() {
        let headwords = Headwords::of(&[&["0 ك ت ب"], &["كُتُب"]]);
        let forms = of_text(&headwords, "كتب");
        let forms: Vec<_> = forms
            .iter()
            .map(|form| (form.kind, form.headword, form.dictionaries.as_slice()))
            .collect();
        assert_eq!(
            forms,
            [
                (Spelling, "كُتُب", &[1][..]),
                (RootNotation, "0 ك ت ب", &[0]),
            ]
        );
    }
}
