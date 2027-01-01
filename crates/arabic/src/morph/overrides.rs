// SPDX-License-Identifier: GPL-3.0-or-later

//! Corrections of single lexemes. They are facts about the language, written by hand.
//!
//! The marks of a letter may be typed in any order here, because these strings are compared with
//! those of the database after `db_mark_order` on both sides.

use super::is_diac;

/// Lexemes that the database files under a wrong or malformed name: the `lex` of their stem lines,
/// the word class, and the `lex` that they get instead.
pub const LEMMA_PATCHES: &[(&str, &str, &str)] = &[
    // The verb "to see" (أرى, رأيت, يرى), filed under the noun "rhubarb".
    ("راوَنْد_1", "verb", "رَأَى-a_1"),
    // The verb "to come to mind", filed under the preposition عمّن.
    ("عَمَّن_1", "verb", "عَنّ-iu_1"),
    // The verb "to love" (أحب, يحب): the ending "-i" has become a kasra.
    ("حَبِّ_1", "verb", "حَبّ-i_1"),
    // The noun "cup" (كوب, أكواب), filed under the name Kwan.
    ("كوان_2", "noun", "كُوب_1"),
    // The town Sirte, filed under the adjective "clothed".
    ("مُتَسَرْبِل_1", "noun_prop", "سِرْت_1"),
    // The pronoun "whatever" (أيا): the number of its sense is missing.
    ("أَيّ", "pron_rel", "أَيّ_1"),
];

/// Lexemes whose root is known: the dictionary form, the word class, and the root with its real
/// letters. Where the database writes an alef wasla, an ordinary alef stands here.
pub const ROOT_OVERRIDES: &[(&str, &str, &str)] = &[
    // The rule gives another root first.
    ("ماء", "noun", "موه"),
    ("أَب", "noun", "أبو"),
    ("أَخ", "noun", "أخو"),
    ("إِيمان", "noun", "أمن"),
    // All three share the key مؤمن. A guessed ي on any of them also sends the others to يمن.
    ("مُؤْمِن", "noun", "أمن"),
    ("مُؤَمَّن", "noun", "أمن"),
    ("مُؤَمِّن", "noun", "أمن"),
    ("دار", "noun", "دور"),
    ("بِيئَة", "noun", "بوأ"),
    ("مِئَة", "noun", "مأي"),
    ("رَأَى", "verb", "رأي"),
    ("رَأْي", "noun", "رأي"),
    // The root in the database is wrong.
    ("اِنْبَغَى", "verb", "بغي"),
    ("لَيْسَ", "verb", "ليس"),
    ("جَثا", "verb", "جثو"),
    ("ضَفا", "verb", "ضفو"),
    ("ذَرا", "verb", "ذرو"),
    // Here the database takes a doubled letter for a weak one, or counts a letter that does not belong to
    // the root. Buckwalter's dictionary and the Dictionary of Contemporary Arabic both have these roots.
    ("حارّ", "noun", "حرر"),
    ("حادّ", "noun", "حدد"),
    ("أَمَرّ", "noun", "مرر"),
    ("أَحَدّ", "noun", "حدد"),
    ("أَجَلّ", "noun", "جلل"),
    ("مَصْرِف", "noun", "صرف"),
    ("مَحار", "noun", "حور"),
    ("تُراث", "noun", "ورث"),
    ("اِسْتَماح", "verb", "ميح"),
    // Accusative adverbs with the roots of طَوِيل, يَمِين and تَقْرِيب.
    ("طَوِيلاً", "adv", "طول"),
    ("يَمِيناً", "adv", "يمن"),
    ("تَقْرِيباً", "adv", "قرب"),
];

const SHADDA: char = '\u{0651}';

/// Puts the shadda first within every run of vowel marks, where the database writes it. The other
/// marks keep their order, and nothing else changes.
///
/// Editors and programs that normalise text (NFC) put the vowel first. So a string that was typed
/// by hand and a string of the database are compared after this function on both sides.
pub fn db_mark_order(s: &str) -> String {
    let mut ordered = String::with_capacity(s.len());
    let mut other_marks = String::new();
    for c in s.chars() {
        if c == SHADDA {
            ordered.push(c);
        } else if is_diac(c) {
            other_marks.push(c);
        } else {
            ordered.push_str(&other_marks);
            other_marks.clear();
            ordered.push(c);
        }
    }
    ordered.push_str(&other_marks);
    ordered
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text;

    #[test]
    fn the_shadda_comes_first_among_the_marks_of_a_letter() {
        let shadda_first = "عَم\u{0651}\u{064E}ن_1";
        let vowel_first = "عَم\u{064E}\u{0651}ن_1";
        assert_eq!(db_mark_order(vowel_first), shadda_first);
        assert_eq!(db_mark_order(shadda_first), shadda_first);
        // The last letter of a string, and a letter with three marks.
        assert_eq!(db_mark_order("ب\u{0650}\u{0651}"), "ب\u{0651}\u{0650}");
        assert_eq!(
            db_mark_order("ه\u{064F}\u{0670}\u{0651}م"),
            "ه\u{0651}\u{064F}\u{0670}م"
        );
    }

    #[test]
    fn a_string_without_shadda_stays_as_it_is() {
        for s in [
            "",
            "كِتاب_1",
            "قال-u_1",
            "ه\u{0670}\u{064F}م",
            "\u{064E}\u{0650}",
        ] {
            assert_eq!(db_mark_order(s), s);
        }
    }

    #[test]
    fn the_tables_have_no_character_that_nobody_sees() {
        for (first, pos, last) in LEMMA_PATCHES.iter().chain(ROOT_OVERRIDES) {
            for s in [first, pos, last] {
                let hidden = |c| text::is_invisible(c) || text::is_tatweel(c);
                assert!(!s.contains(hidden), "{s:?}");
            }
        }
    }
}
