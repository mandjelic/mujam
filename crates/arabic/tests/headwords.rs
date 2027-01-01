// SPDX-License-Identifier: GPL-3.0-or-later

//! What the headwords of several dictionaries say about a word.

use std::sync::Arc;

use arabic::headwords::{compile, Counts, Headwords, Index, Spelling, DAMAGED};

const A: [&str; 6] = ["كِتَاب", "مَكْتَبَة", "أكل", "مسؤول", "على", "عَلِيّ"];
const B: [&str; 6] = ["كتاب", "ك ت ب", "كتب", "مسئول", "على", "على كل حال"];
const C: [&str; 8] = [
    "0 ك ت ب",
    "أتو|أتا",
    "اكل",
    "قا\u{200F}موس",
    "dictionary",
    "أبت3",
    "توىb",
    "0 أ خ ط ب و ط",
];

fn abc() -> Headwords {
    Headwords::of(&[&A, &B, &C])
}

fn plain<'a>(spellings: &'a [Spelling]) -> Vec<(&'a str, &'a [usize])> {
    let spellings = spellings.iter();
    spellings.map(|s| (s.text, &s.dictionaries[..])).collect()
}

/// Checks the texts of a list and the places of the dictionaries that have them.
#[track_caller]
fn assert_list(found: Vec<Spelling>, expected: &[(&str, &[usize])]) {
    assert_eq!(plain(&found), expected);
}

#[test]
fn a_word_is_found_with_all_its_spellings() {
    let headwords = abc();
    // One dictionary each, so the order is that of the bytes: `ت` comes before the kasra.
    assert_list(
        headwords.spellings("كتاب"),
        &[("كتاب", &[1]), ("كِتَاب", &[0])],
    );
    assert_list(headwords.spellings("كتب"), &[("كتب", &[1])]);
    assert_list(headwords.spellings("على"), &[("على", &[0, 1])]);
    assert_list(headwords.spellings("قاموس"), &[("قا\u{200F}موس", &[2])]);
    // A key is a skeleton.
    assert_list(headwords.spellings("كِتَاب"), &[]);
    assert_list(headwords.spellings("قلم"), &[]);
}

#[test]
fn a_root_is_found_with_all_its_notations() {
    let headwords = abc();
    let notations = |root| headwords.root_notations(root);
    assert_list(notations("كتب"), &[("0 ك ت ب", &[2]), ("ك ت ب", &[1])]);
    assert_list(notations("أتو"), &[("أتو|أتا", &[2])]);
    assert_list(notations("أتا"), &[("أتو|أتا", &[2])]);
    assert_list(notations("أبت"), &[("أبت3", &[2])]);
    assert_list(notations("توى"), &[("توىb", &[2])]);
    assert_list(notations("أخطبوط"), &[]);
    assert_list(notations("كتاب"), &[]);
}

#[test]
fn the_spelling_that_most_dictionaries_have_comes_first() {
    let headwords = Headwords::of(&[
        &["كِتَاب", "أبت3", "أبت2", "أبت 1"],
        &["كتاب", "كِتَاب", "أبت3"],
        &["كِتَابٌ", "كِتَاب", "كتاب", "أبت1"],
    ]);
    let spellings: &[(&str, &[usize])] = &[("كِتَاب", &[0, 1, 2]), ("كتاب", &[1, 2]), ("كِتَابٌ", &[2])];
    assert_list(headwords.spellings("كتاب"), spellings);
    let notations: &[(&str, &[usize])] = &[("أبت3", &[0, 1]), ("أبت1", &[2]), ("أبت2", &[0])];
    assert_list(headwords.root_notations("أبت"), notations);
}

#[test]
fn a_twin_is_another_spelling_that_a_dictionary_has_instead_of_this_one() {
    let headwords = abc();
    assert_eq!(headwords.twins("مسؤول"), ["مسئول"]);
    assert_eq!(headwords.twins("مسئول"), ["مسؤول"]);
    // The only dictionary with علي has على too, so it takes them for two words.
    assert_eq!(headwords.twins("على"), [""; 0]);
    // B has على and does not have علي.
    assert_eq!(headwords.twins("علي"), ["على"]);
    // No dictionary has it with a Persian letter. Two have the first twin, one the second.
    assert_eq!(headwords.twins("علی"), ["على", "علي"]);
    assert_eq!(headwords.twins("کتاب"), ["كتاب"]);
    assert_eq!(headwords.twins("قلم"), [""; 0]);
    // A root that is only written with spaces is no spelling of the word.
    let headwords = Headwords::of(&[&["ع ل ى", "علي"], &["كتاب"]]);
    assert_eq!(headwords.twins("على"), ["علي"]);
}

#[test]
fn an_alef_without_its_hamza_is_another_word() {
    let abc = abc();
    assert!(abc.has_content("أكل") && abc.has_content("اكل"));
    let c = Headwords::of(&[&C]);
    assert!(c.has_content("اكل"));
    assert!(!c.has_content("أكل"));
    assert_eq!(c.twins("أكل"), [""; 0]);
    assert_eq!(c.stored_key("أكل"), None);
}

#[test]
fn a_word_leads_to_what_a_dictionary_can_answer() {
    let headwords = abc();
    for key in ["كتاب", "كتب", "أتو", "أبت", "على", "علی", "مسئول"] {
        assert!(headwords.has_content(key), "{key}");
    }
    for key in ["أتي", "قلم", "على كل حال", "dictionary", "أخطبوط", ""] {
        assert!(!headwords.has_content(key), "{key}");
        assert_eq!(headwords.stored_key(key), None, "{key}");
        assert_eq!(headwords.dict_count(key), 0, "{key}");
    }
    for (key, stored) in [
        ("كتاب", "كتاب"),
        ("أتو", "أتو"),
        ("علي", "علي"),
        ("علی", "على"),
        ("کتاب", "كتاب"),
    ] {
        assert_eq!(headwords.stored_key(key), Some(stored), "{key}");
    }
    // B has it as a word and as a root, C as a root only.
    assert_eq!(headwords.dict_count("كتب"), 2);
    assert_eq!(headwords.dict_count("كتاب"), 2);
    assert_eq!(headwords.dict_count("مسؤول"), 1);
    assert_eq!(headwords.dict_count("علی"), 0);
}

#[test]
fn a_spelling_is_stored_as_it_is_but_in_nfc() {
    let decomposed = "ا\u{654}كْل\u{650}\u{651}";
    let composed = "\u{623}كْل\u{650}\u{651}";
    // Written with presentation forms. NFC does not change them, unlike NFKC.
    let presentation = "ﺃﻛﻞ";
    let headwords = Headwords::of(&[
        &[decomposed, composed],
        &[" (أكل)\u{200E}", "أكل", presentation],
    ]);
    let expected: &[(&str, &[usize])] = &[
        (" (أكل)\u{200E}", &[1]),
        ("أكل", &[1]),
        (composed, &[0]),
        (presentation, &[1]),
    ];
    assert_list(headwords.spellings("أكل"), expected);
}

#[test]
fn the_kinds_of_headwords_are_counted() {
    // 100 characters with the marks, but only 50 letters.
    let longest = "كَ".repeat(50);
    let longer = format!("{longest}ك");
    let headwords = [&B[..], &C, &[&longest, &longer]].concat();
    let (file, counts) = compile(headwords).unwrap();
    let expected = Counts {
        words: 7,
        root_notations: 5,
        phrases: 1,
        other: 1,
        left_out: 2,
    };
    assert_eq!(counts, expected);
    assert_eq!(counts.total(), 16);
    let index = Index::new(Arc::new(file)).unwrap();
    assert_eq!(index.counts, expected);
    let headwords = Headwords::new(vec![Arc::new(index)]);
    assert_list(headwords.spellings(&"ك".repeat(50)), &[(&longest, &[0])]);
}

#[test]
fn no_dictionary_and_an_empty_one_have_nothing() {
    for headwords in [Headwords::default(), Headwords::of(&[&[]])] {
        assert!(!headwords.has_content("كتاب"));
        assert_eq!(headwords.stored_key("كتاب"), None);
        assert_list(headwords.spellings("كتاب"), &[]);
    }
}

fn error(file: Vec<u8>) -> Option<String> {
    Index::new(Arc::new(file)).err()
}

#[test]
fn a_file_that_cannot_be_used_is_refused() {
    let (file, _) = compile(A).unwrap();
    let mut other = file.clone();
    other[7] = b'9';
    let message = "the index was built by another version of Mujam";
    assert_eq!(error(other).as_deref(), Some(message));
    for length in 0..file.len() {
        assert_eq!(error(file[..length].to_vec()).as_deref(), Some(DAMAGED));
    }
    assert_eq!(
        error([&file[..], &[0; 8]].concat()).as_deref(),
        Some(DAMAGED)
    );
}

#[test]
fn verify_notices_a_wrong_byte_in_the_maps() {
    let (file, _) = compile(A).unwrap();
    assert!(Index::new(Arc::new(file.clone())).unwrap().verify().is_ok());
    let length = |part: usize| {
        let at = 8 + 8 * part;
        u64::from_le_bytes(file[at..at + 8].try_into().unwrap()) as usize
    };
    let mut start = 48 + length(0).next_multiple_of(8);
    for part in 1..4 {
        for at in start..start + length(part) {
            let mut changed = file.clone();
            changed[at] ^= 1;
            let verified = Index::new(Arc::new(changed)).and_then(|index| index.verify());
            assert_eq!(verified, Err(DAMAGED.to_string()), "at {at}");
        }
        start = (start + length(part)).next_multiple_of(8);
    }
}
