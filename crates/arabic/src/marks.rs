// SPDX-License-Identifier: GPL-3.0-or-later

//! What the vowel marks of a word say about its analyses. Whoever writes `كُتُب` means "books" and not
//! "he wrote", so marks are evidence: analyses that they contradict are dropped, and for the others
//! it is counted how many of the marks they repeat.

use crate::morph::analyze::SUN_LETTERS;
use crate::morph::format::S_PRC0;
use crate::readings::Candidate;

/// A set of vowel marks, one bit for each.
pub type Marks = u8;

const FATHATAN: Marks = 1;
const DAMMATAN: Marks = 1 << 1;
const KASRATAN: Marks = 1 << 2;
pub const FATHA: Marks = 1 << 3;
pub const DAMMA: Marks = 1 << 4;
const KASRA: Marks = 1 << 5;
const SHADDA: Marks = 1 << 6;
pub const SUKUN: Marks = 1 << 7;

const TANWIN: Marks = FATHATAN | DAMMATAN | KASRATAN;
/// The vowels, and the sign that a letter has none.
const VOWELS: Marks = FATHA | DAMMA | KASRA | SUKUN;

/// The mark, or `None` for a letter. A dagger alef is a long "a", so it counts as a fatha.
fn mark(c: char) -> Option<Marks> {
    match c {
        '\u{064B}' => Some(FATHATAN),
        '\u{064C}' => Some(DAMMATAN),
        '\u{064D}' => Some(KASRATAN),
        '\u{064E}' | '\u{0670}' => Some(FATHA),
        '\u{064F}' => Some(DAMMA),
        '\u{0650}' => Some(KASRA),
        '\u{0651}' => Some(SHADDA),
        '\u{0652}' => Some(SUKUN),
        _ => None,
    }
}

/// A letter with the marks that follow it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Unit {
    pub letter: char,
    pub marks: Marks,
}

/// The letters of a word or of a `diac` with their marks. A mark before the first letter belongs to
/// none and is dropped. An alef wasla is an alef, and a tatweel is no letter.
///
/// Two marks can be written on either of two letters. They are moved, so that both ways give the
/// same.
pub fn units(s: &str) -> Vec<Unit> {
    let mut units: Vec<Unit> = Vec::new();
    for c in s.chars() {
        match mark(c) {
            Some(mark) => {
                if let Some(unit) = units.last_mut() {
                    unit.marks |= mark;
                }
            }
            None if c == '\u{0640}' => {}
            None => units.push(Unit {
                letter: if c == '\u{0671}' { 'ا' } else { c },
                marks: 0,
            }),
        }
    }
    // The shadda of `كلاّ` was typed behind the alef, but it belongs to the lam.
    for i in 1..units.len() {
        if units[i].letter == 'ا' {
            move_mark(&mut units, SHADDA, i, i - 1);
        }
    }
    // `كتابًا` and `كتاباً` are one word.
    if units.len() >= 2 {
        let last = units.len() - 1;
        if matches!(units[last].letter, 'ا' | 'ى') {
            move_mark(&mut units, FATHATAN, last - 1, last);
        }
    }
    units
}

fn move_mark(units: &mut [Unit], mark: Marks, from: usize, to: usize) {
    units[to].marks |= units[from].marks & mark;
    units[from].marks &= !mark;
}

/// Compares the marks of a word with those of one of its analyses. Returns how many of them the
/// analysis contradicts and how many it repeats.
fn compare(word: &[Unit], candidate: &Candidate) -> (u32, u32) {
    let analysis = &candidate.analysis;
    let diac = units(&analysis.diac);
    if diac.len() != word.len() {
        return (0, 0);
    }
    let has_article = analysis.small[S_PRC0] == "Al_det";
    let stem = analysis.prefix_len;
    // The `ل` of the article. In some lexemes, as in `الآن`, the article is a part of the stem.
    let is_article_lam = |i: usize| {
        word[i].letter == 'ل'
            && if has_article {
                i + 1 == stem
            } else {
                i == stem + 1 && diac[stem].letter == 'ا'
            }
    };
    let (mut contradictions, mut repeated) = (0, 0);
    for (i, unit) in word.iter().enumerate() {
        // Where the analysis has a `ت` in the place of the alef, the vowel of the alef says nothing.
        if unit.marks == 0 || candidate.alef_at == Some(i) {
            continue;
        }
        let (vowels, known_vowels) = (unit.marks & VOWELS, diac[i].marks & VOWELS);
        let has_shadda = diac[i].marks & SHADDA != 0;
        if unit.marks & SHADDA != 0 {
            // The database does not write the shadda that the article gives to a sun letter.
            let from_article = has_article && i == stem && SUN_LETTERS.contains(unit.letter);
            if has_shadda || from_article {
                repeated += 1;
            } else {
                contradictions += 1;
            }
        } else if has_shadda && vowels != 0 {
            // Who writes the vowel but no shadda means that there is none: `كُلْ` is not `كُلّ`.
            contradictions += 1;
        }
        if i + 1 == word.len() {
            // The last vowel is an ending or helps to join the next word (`مِنَ`), so it contradicts
            // nothing.
            for kind in [VOWELS, TANWIN] {
                if unit.marks & kind == diac[i].marks & kind {
                    repeated += (unit.marks & kind).count_ones();
                }
            }
        } else if vowels != 0 && known_vowels != 0 {
            if vowels == known_vowels {
                repeated += vowels.count_ones();
            } else {
                contradictions += 1;
            }
        } else if vowels == FATHA && diac[i + 1].letter == 'ا'
            || vowels == SUKUN && is_article_lam(i)
        {
            // Two marks that the database never writes. Without this rule the analysis that has more
            // marks would win, and `كَان` would be `كَأَنَّ`.
            repeated += 1;
        }
    }
    (contradictions, repeated)
}

/// Keeps the analyses that contradict the fewest marks of the word, and counts for each of them how
/// many marks it repeats.
///
/// There can be a contradiction in all of them, when a mark is mistyped or the database lacks the
/// word. The nearest ones stay then.
pub fn apply<'a>(form: &str, candidates: Vec<Candidate<'a>>) -> Vec<Candidate<'a>> {
    let word = units(form);
    if word.iter().all(|unit| unit.marks == 0) {
        return candidates;
    }
    let mut compared: Vec<(u32, Candidate)> = candidates
        .into_iter()
        .map(|mut candidate| {
            let (contradictions, repeated) = compare(&word, &candidate);
            candidate.marks = repeated;
            (contradictions, candidate)
        })
        .collect();
    let fewest = compared
        .iter()
        .map(|&(contradictions, _)| contradictions)
        .min();
    compared.retain(|&(contradictions, _)| Some(contradictions) == fewest);
    compared
        .into_iter()
        .map(|(_, candidate)| candidate)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::morph::analyze::Analysis;
    use crate::order::letters;

    /// The units of a word, those without marks as their letter alone.
    fn check_units(s: &str, expected: &[(char, Marks)]) {
        let units: Vec<(char, Marks)> = units(s).iter().map(|u| (u.letter, u.marks)).collect();
        assert_eq!(units, expected, "{s}");
    }

    #[test]
    fn a_unit_is_a_letter_with_all_marks_behind_it() {
        check_units("", &[]);
        check_units(
            "كِتَابٌ",
            &[('ك', KASRA), ('ت', FATHA), ('ا', 0), ('ب', DAMMATAN)],
        );
        check_units("كُلٍّ", &[('ك', DAMMA), ('ل', SHADDA | KASRATAN)]);
        check_units("قَلْ", &[('ق', FATHA), ('ل', SUKUN)]);
        // An alef wasla and a tatweel.
        check_units("ٱلـَب", &[('ا', 0), ('ل', FATHA), ('ب', 0)]);
        // A mark that the database does not have is a letter to it.
        check_units("ب\u{0653}", &[('ب', 0), ('\u{0653}', 0)]);
    }

    #[test]
    fn a_dagger_alef_is_a_fatha() {
        check_units("هٰذا", &[('ه', FATHA), ('ذ', 0), ('ا', 0)]);
        check_units("هَٰذَا", &[('ه', FATHA), ('ذ', FATHA), ('ا', 0)]);
    }

    #[test]
    fn a_mark_before_the_first_letter_is_dropped() {
        check_units("\u{064E}كتب", &[('ك', 0), ('ت', 0), ('ب', 0)]);
        check_units("ـ\u{0651}\u{064E}كت", &[('ك', 0), ('ت', 0)]);
        check_units("\u{064E}", &[]);
    }

    #[test]
    fn a_shadda_behind_an_alef_belongs_to_the_letter_before() {
        let expected = [('ك', 0), ('ل', SHADDA), ('ا', 0)];
        check_units("كلاّ", &expected);
        check_units("كلّا", &expected);
        // The vowel of the alef stays there, and so does the shadda of another letter.
        check_units("لا\u{0651}\u{064E}", &[('ل', SHADDA), ('ا', FATHA)]);
        check_units("كلىّ", &[('ك', 0), ('ل', 0), ('ى', SHADDA)]);
        // There is no letter before.
        check_units("اّل", &[('ا', SHADDA), ('ل', 0)]);
    }

    #[test]
    fn a_fathatan_before_the_last_alef_belongs_to_the_alef() {
        let expected = [('ك', 0), ('ت', 0), ('ا', 0), ('ب', 0), ('ا', FATHATAN)];
        check_units("كتابًا", &expected);
        check_units("كتاباً", &expected);
        check_units("فتًى", &[('ف', 0), ('ت', 0), ('ى', FATHATAN)]);
        // Only for the last letter, only for these two letters, and only this mark.
        check_units("بًاب", &[('ب', FATHATAN), ('ا', 0), ('ب', 0)]);
        check_units("بًب", &[('ب', FATHATAN), ('ب', 0)]);
        check_units("بٌا", &[('ب', DAMMATAN), ('ا', 0)]);
        check_units("ب\u{0651}\u{064B}ا", &[('ب', SHADDA), ('ا', FATHATAN)]);
        check_units("اً", &[('ا', FATHATAN)]);
    }

    fn candidate<'a>(word: &str, features: &'a str) -> Candidate<'a> {
        Candidate::new(Analysis::from_features(features), &letters(word), None)
    }

    /// Compares a word with an analysis and checks the numbers of contradictions and of repeated
    /// marks.
    fn check(word: &str, features: &str, expected: (u32, u32)) {
        let compared = compare(&units(word), &candidate(word, features));
        assert_eq!(compared, expected, "{word} {features}");
    }

    #[test]
    fn the_vowels_inside_a_word() {
        check("كَتَب", "diac:كَتَب", (0, 2));
        check("كَتَب", "diac:كُتِب", (2, 0));
        check("كَتِب", "diac:كَتَب", (1, 1));
        check("كَتْب", "diac:كَتَب", (1, 1));
        // A letter with a vowel on one side only says nothing.
        check("كَتب", "diac:كَتَب", (0, 1));
        check("كَتب", "diac:كتب", (0, 0));
        check("كتب", "diac:كَتَب", (0, 0));
        // Two vowels on one letter.
        let both = "كَ\u{064F}تب";
        check(both, "diac:كَ\u{064F}تب", (0, 2));
        check(both, "diac:كَتب", (1, 0));
        // A tanwin inside a word is not looked at.
        check("كًتب", "diac:كًتب", (0, 0));
        check("كًتب", "diac:كَتب", (0, 0));
    }

    #[test]
    fn a_shadda() {
        check("كَسَّر", "diac:كَسَّر", (0, 3));
        // Only one side has it.
        check("كَسَّر", "diac:كَسَر", (1, 2));
        check("كَسَر", "diac:كَسَّر", (1, 2));
        check("كَسْر", "diac:كَسَّر", (2, 1));
        // The word has no mark on this letter, or one that is no vowel: a shadda can be missing.
        check("كَسر", "diac:كَسَّر", (0, 1));
        check("كُلٌ", "diac:كُلّ", (0, 1));
        // The last letter can be contradicted as well.
        check("كُلّ", "diac:كُلّ", (0, 2));
        check("كُلّ", "diac:كُل", (1, 1));
        check("كُلْ", "diac:كُلّ", (1, 1));
    }

    #[test]
    fn the_last_vowel_contradicts_nothing() {
        for vowel in ["َ", "ُ", "ِ", "ْ", "ً", "ٌ", "ٍ"] {
            let word = format!("كتب{vowel}");
            check(&word, &format!("diac:كتب{vowel}"), (0, 1));
            check(&word, "diac:كتب", (0, 0));
            for other in ["َ", "ٌ"] {
                if other != vowel {
                    check(&word, &format!("diac:كتب{other}"), (0, 0));
                }
            }
        }
        // It is the last letter that counts, not the last one with a mark.
        check("كتَب", "diac:كتُب", (1, 0));
        // A tanwin and a vowel are compared one by one.
        check("كتبٌَ", "diac:كتبَ", (0, 1));
        check("كتبٌَ", "diac:كتبٌَ", (0, 2));
    }

    #[test]
    fn a_spelling_of_another_length_says_nothing() {
        check("كَتَب", "diac:كِتاب", (0, 0));
        check("كِتَاب", "diac:كُتُب", (0, 0));
    }

    #[test]
    fn the_fatha_before_an_alef_counts_as_repeated() {
        check("كِتَاب", "diac:كِتاب", (0, 2));
        check("كَان", "diac:كان", (0, 1));
        // So this one is no better.
        check("كَان", "diac:كَأَنَّ", (0, 1));
        // The alef is the one of the analysis, and only a fatha alone stands before it.
        check("رَأس", "diac:راس", (0, 1));
        check("راس", "diac:رأس", (0, 0));
        check("رَاس", "diac:رأس", (0, 0));
        check("كُان", "diac:كان", (0, 0));
        check("كَ\u{064F}ان", "diac:كان", (0, 0));
    }

    #[test]
    fn the_marks_that_the_article_brings() {
        let sun = "الشَّمْس";
        check(sun, "diac:الشَمْس prc0:Al_det prefix_len:2", (0, 3));
        check(sun, "diac:الشَمْس prefix_len:2", (1, 2));
        check(sun, "diac:الشَمْس prc0:Al_det prefix_len:1", (1, 2));
        // The moon does not take over the lam.
        check("القَّمَر", "diac:القَمَر prc0:Al_det prefix_len:2", (1, 2));

        let book = "الْكتاب";
        check(book, "diac:الكِتاب prc0:Al_det prefix_len:2", (0, 1));
        check(book, "diac:الكِتاب prc0:Al_det prefix_len:1", (0, 0));
        check(book, "diac:الكِتاب prefix_len:2", (0, 0));
        // The article is a part of the stem.
        check(book, "diac:الكِتاب prefix_len:0", (0, 1));
        check("وَالْآنَ", "diac:وَالآنَ prefix_len:1", (0, 3));
        // Only a sukun, and only on a lam behind an alef.
        check("الَكتاب", "diac:الكِتاب prc0:Al_det prefix_len:2", (0, 0));
        check("اسْم", "diac:اسم prefix_len:0", (0, 0));
        check("سلْم", "diac:سلم prefix_len:0", (0, 0));
        check("ألْف", "diac:ألف prefix_len:0", (0, 0));
    }

    #[test]
    fn the_vowel_of_an_alef_that_stands_for_a_ta() {
        let compared = |word: &str, diac: &str, alef_at| {
            let analysis = Analysis::from_features(diac);
            let candidate = Candidate::new(analysis, &letters(word), alef_at);
            compare(&units(word), &candidate)
        };
        assert_eq!(compared("اُكْتُب", "diac:تَكْتُب", Some(0)), (0, 2));
        assert_eq!(compared("اُكْتُب", "diac:تَكْتُب", None), (1, 2));
        assert_eq!(compared("وَاكْتُب", "diac:وَتَكْتُب", Some(1)), (0, 3));
        assert_eq!(compared("وَاُكْتُب", "diac:وَتَكْتُب", Some(1)), (0, 3));
        assert_eq!(compared("وُاكْتُب", "diac:وَتَكْتُب", Some(1)), (1, 2));
    }

    /// The `diac` and the number of repeated marks of the analyses that stay.
    fn kept(word: &str, analyses: &[&str]) -> Vec<(String, u32)> {
        let candidates = analyses.iter().map(|a| candidate(word, a)).collect();
        let kept = apply(word, candidates).into_iter();
        kept.map(|c| (c.analysis.diac, c.marks)).collect()
    }

    #[test]
    fn the_analyses_with_the_fewest_contradictions_stay() {
        let analyses = ["diac:كَتَب", "diac:كُتِب", "diac:كَتِب", "diac:كَتَّب"];
        let kept = |word| kept(word, &analyses);
        let diac = |s: &str, marks| (s.to_string(), marks);
        assert_eq!(kept("كَتَب"), [diac("كَتَب", 2)]);
        // Nothing contradicts the first letter alone, except in the second analysis.
        assert_eq!(
            kept("كَتب"),
            [diac("كَتَب", 1), diac("كَتِب", 1), diac("كَتَّب", 1)]
        );
        // Every analysis has a contradiction, but some have two.
        assert_eq!(kept("كِتِب"), [diac("كُتِب", 1), diac("كَتِب", 1)]);
        assert_eq!(kept("كْتْب").len(), 3);
    }

    #[test]
    fn a_word_without_marks_keeps_all_analyses() {
        let analyses = ["diac:كَتَب", "diac:كُتِب"];
        // The mark before the first letter does not count.
        for word in ["كتب", "كـتب", "\u{064E}كتب"] {
            let expected = [("كَتَب".to_string(), 0), ("كُتِب".to_string(), 0)];
            assert_eq!(kept(word, &analyses), expected, "{word}");
        }
        assert_eq!(kept("كَتَب", &[]), []);
    }
}
