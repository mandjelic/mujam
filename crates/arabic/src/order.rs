// SPDX-License-Identifier: GPL-3.0-or-later

//! The order of the readings of a word. Most words have several: `ذهب` is "he went" and "gold",
//! `فكرة` is "idea" and "so" + "ball". A link follows the first one, so the most probable one has to
//! come first.
//!
//! The base is the probability that the database gives to a lexeme. It says nothing about how the
//! word in the text is made of it, so most parts that are put in front of the word or behind it have
//! a cost (`cost` says which), and so has every letter that the word would be spelled with in another
//! way.

use std::cmp::Ordering;
use std::collections::HashSet;

use serde::Serialize;

use crate::morph::analyze::{dediac, normalize, Analysis};
use crate::morph::format::{L_POS_LEX, S_ENC0, S_NUM, S_POS, S_PRC0, S_PRC1, S_PRC2, S_PRC3};
use crate::morph::overrides::db_mark_order;
use crate::morph::{plain_alef, Morph};
use crate::order_tables::{Key, Tables, TABLES};
use crate::readings::Candidate;

/// The value of a lexeme that has no number in the database. Nearly two thirds of them have none.
const NO_NUMBER: f64 = -8.0;
/// The cost of a part that is not the word itself. The numbers are logarithms (base 10), so this
/// makes a reading about thirty times less probable.
const CLITIC: f64 = 1.5;
/// The cost of the first letter that is spelled in another way, and of each further one.
const FIRST_LETTER: f64 = 1.5;
const FURTHER_LETTER: f64 = 0.75;

/// The word classes of the function words, such as prepositions and pronouns. These words are few, but
/// they are in every sentence. So where a word can be one of them, it usually is: `قبل` is "before",
/// although the database gives the verb "to accept" the higher number.
const FUNCTION_WORDS: [&str; 22] = [
    "prep",
    "conj",
    "conj_sub",
    "part",
    "part_neg",
    "part_verb",
    "part_fut",
    "part_interrog",
    "part_voc",
    "part_focus",
    "part_det",
    "pron",
    "pron_dem",
    "pron_rel",
    "pron_interrog",
    "pron_exclam",
    "adv_interrog",
    "adv_rel",
    "verb_pseudo",
    "interj",
    "noun_quant",
    "adv",
];

/// The letters that many people leave out or replace: `ا` for `أ`, `ه` for `ة`, `ي` for `ى`. Who types
/// one of them means it.
const CAREFUL_LETTERS: [char; 7] = ['أ', 'إ', 'آ', 'ؤ', 'ئ', 'ة', 'ى'];

/// A lexeme that the word can belong to.
#[derive(Debug, Serialize)]
pub struct LexemeReading<'a> {
    /// The name of the lexeme, which ends in the number of its sense: `كَتَب-u_1`.
    pub lexfull: &'a str,
    pub pos: &'a str,
    pub root: &'a str,
    /// How many vowel marks of the word are repeated by its best analyses. The others are not looked
    /// at.
    pub marks: u32,
    /// Whether the word is spelled exactly as the database spells it, apart from vowel marks.
    pub exact: bool,
    /// Whether it is a function word that is as near to the word in the text as any other lexeme.
    pub closed: bool,
    pub score: f64,
    /// The spelling with vowel marks of its best analysis. What follows is from the same analysis.
    pub diac: String,
    #[serde(skip)]
    pub d3tok: String,
    /// Grammatical number of the selected analysis, including broken plurals.
    #[serde(skip)]
    pub number: &'a str,
    #[serde(skip)]
    pub alef_at: Option<usize>,
    /// The dictionary form.
    #[serde(skip)]
    pub lemma: &'a str,
    #[serde(skip)]
    pub rootinfo: &'a str,
    #[serde(skip)]
    pub lexgloss: &'a str,
    /// The number of clitics and of letters that are spelled in another way.
    #[serde(skip)]
    distance: usize,
    /// Whether the word without its clitics is the dictionary form.
    #[serde(skip)]
    citation: bool,
}

impl<'a> LexemeReading<'a> {
    /// `candidates` are all analyses that belong to this lexeme.
    fn new(mut candidates: Vec<Candidate<'a>>, tables: &Tables) -> LexemeReading<'a> {
        let marks = candidates.iter().map(|c| c.marks).max().unwrap_or(0);
        candidates.retain(|c| c.marks == marks);
        let exact = candidates.iter().any(|c| c.differing == 0);
        let distances = candidates
            .iter()
            .map(|c| clitics(&c.analysis) + c.differing);
        let distance = distances.min().unwrap_or(0);
        let citation = candidates
            .iter()
            .filter(|c| !exact || c.differing == 0)
            .any(|c| own_word(&c.analysis.d3tok) == normalize(&letters(c.analysis.lex)));
        let (score, best) = candidates
            .into_iter()
            .map(|c| (value(&c.analysis, tables) - cost(&c), c))
            .min_by(|(x, a), (y, b)| {
                let by_score = y.total_cmp(x);
                by_score.then_with(|| a.analysis.diac.cmp(&b.analysis.diac))
            })
            .expect("a lexeme is only there because of an analysis");
        let Candidate {
            analysis, alef_at, ..
        } = best;
        LexemeReading {
            lexfull: analysis.lexfull,
            pos: analysis.small[S_POS],
            root: analysis.root,
            marks,
            exact,
            closed: false,
            score,
            diac: analysis.diac,
            d3tok: analysis.d3tok,
            number: analysis.small[S_NUM],
            alef_at,
            lemma: analysis.lex,
            rootinfo: analysis.rootinfo,
            lexgloss: analysis.lexgloss,
            distance,
            citation,
        }
    }

    fn is(&self, key: &(&str, &str)) -> bool {
        is_lexeme(key, self.lexfull, self.pos)
    }

    /// The number of the sense in the name: 2 for `أَمْر_2`.
    fn sense(&self) -> u32 {
        let (_, number) = self.lexfull.rsplit_once('_').unwrap_or_default();
        number.parse().unwrap_or(0)
    }
}

/// The lexemes that a word can belong to, the most probable first. `form` is the word in the alphabet
/// of the analyzer, `candidates` are its analyses.
pub(crate) fn rank<'a>(
    form: &str,
    candidates: Vec<Candidate<'a>>,
    tables: &Tables,
) -> Vec<LexemeReading<'a>> {
    let lexeme = |c: &Candidate<'a>| {
        let analysis = &c.analysis;
        (analysis.lexfull, analysis.small[S_POS], analysis.root)
    };
    let mut readings: Vec<LexemeReading> = grouped(candidates, lexeme)
        .into_iter()
        .map(|candidates| LexemeReading::new(candidates, tables))
        .collect();
    let least = readings.iter().map(|reading| reading.distance).min();
    for reading in &mut readings {
        reading.closed = Some(reading.distance) == least
            && FUNCTION_WORDS.contains(&reading.pos)
            && !tables.not_promoted.iter().any(|key| reading.is(key));
    }
    let is_careful = form.contains(CAREFUL_LETTERS);
    readings.sort_by(|a, b| compare(a, b, is_careful));

    let letters = letters(form);
    let first = tables.first_readings.iter().find(|row| row.0 == letters);
    let first = first.and_then(|(_, key)| readings.iter().position(|reading| reading.is(key)));
    if let Some(at) = first {
        readings[..=at].rotate_right(1);
    }
    readings
}

/// `Less` when the reading `a` goes before `b`. The last two questions say nothing about which word
/// is meant: the smaller spelling goes first, as in CAMeL Tools (camel_tools/disambig/common.py),
/// and the last one makes sure that no two readings are equal.
fn compare(a: &LexemeReading, b: &LexemeReading, is_careful: bool) -> Ordering {
    let is_misspelled = |reading: &LexemeReading| is_careful && !reading.exact;
    let is_verb = |reading: &LexemeReading| reading.pos == "verb";
    // `false` is less than `true`, so `b` stands before `a` where a "yes" goes first.
    b.marks
        .cmp(&a.marks)
        .then(is_misspelled(a).cmp(&is_misspelled(b)))
        .then(b.closed.cmp(&a.closed))
        .then(b.score.total_cmp(&a.score))
        .then(b.exact.cmp(&a.exact))
        .then(b.citation.cmp(&a.citation))
        .then(is_verb(a).cmp(&is_verb(b)))
        .then_with(|| a.sense().cmp(&b.sense()))
        .then_with(|| a.diac.cmp(&b.diac))
        .then_with(|| (a.lexfull, a.pos, a.root).cmp(&(b.lexfull, b.pos, b.root)))
}

/// Puts the items with equal keys together. The groups come in the order of their first items, and
/// the items of a group keep their order.
pub(crate) fn grouped<T, K: PartialEq>(items: Vec<T>, key: impl Fn(&T) -> K) -> Vec<Vec<T>> {
    let mut groups: Vec<(K, Vec<T>)> = Vec::new();
    for item in items {
        let key = key(&item);
        match groups.iter_mut().find(|(other, _)| *other == key) {
            Some((_, group)) => group.push(item),
            None => groups.push((key, vec![item])),
        }
    }
    groups.into_iter().map(|(_, group)| group).collect()
}

/// The letters of a word or of a `diac`: no vowel marks, no tatweel, and an ordinary alef for the
/// alef wasla.
pub(crate) fn letters(s: &str) -> String {
    plain_alef(&dediac(s)).replace('\u{0640}', "")
}

/// Whether a clitic feature says that there is such a part.
fn is_set(value: &str) -> bool {
    !matches!(value, "0" | "na" | "")
}

/// The number of parts that are put in front of the word or behind it.
fn clitics(analysis: &Analysis) -> usize {
    let features = [S_PRC3, S_PRC2, S_PRC1, S_PRC0, S_ENC0];
    let is_there = |&&feature: &&usize| is_set(analysis.small[feature]);
    features.iter().filter(is_there).count()
}

/// How probable the lexeme is, as a logarithm (base 10).
fn value(analysis: &Analysis, tables: &Tables) -> f64 {
    let limit = |rows: &[(Key, f64)]| {
        let is_this =
            |(key, _): &&(Key, f64)| is_lexeme(key, analysis.lexfull, analysis.small[S_POS]);
        rows.iter().find(is_this).map(|&(_, limit)| limit)
    };
    let mut value = analysis.logp[L_POS_LEX];
    if value <= -99.0 {
        value = NO_NUMBER;
    }
    if let Some(limit) = limit(tables.lower_limits) {
        value = value.max(limit);
    }
    if let Some(limit) = limit(tables.upper_limits) {
        value = value.min(limit);
    }
    value
}

/// What the way from the lexeme to the word in the text costs.
///
/// The parts are added up here and taken from the value in one step. Then two readings with the
/// same costs have exactly the same score, and the next question of the order decides.
fn cost(candidate: &Candidate) -> f64 {
    let small = &candidate.analysis.small;
    let mut cost = 0.0;
    for proclitic in [S_PRC3, S_PRC2, S_PRC1] {
        // The `س` of the future is as common as the verb itself, and so is the article (`prc0`).
        if is_set(small[proclitic]) && small[proclitic] != "sa_fut" {
            cost += CLITIC;
        }
    }
    // A function word with a pronoun, such as `له`, is a stem of its own in the database, and its
    // category begins with FW.
    if is_set(small[S_ENC0]) && !candidate.analysis.stemcat.starts_with("FW") {
        cost += CLITIC;
    }
    if candidate.differing > 0 {
        cost += FIRST_LETTER + FURTHER_LETTER * (candidate.differing - 1) as f64;
    }
    cost
}

/// The word itself without the parts in front of it and behind it, normalised as the analyzer does.
fn own_word(d3tok: &str) -> String {
    let (_, word) = d3tok.rsplit_once("+_").unwrap_or(("", d3tok));
    let (word, _) = word.split_once("_+").unwrap_or((word, ""));
    normalize(&letters(word))
}

/// Whether a table means this lexeme.
fn is_lexeme(key: &(&str, &str), lexfull: &str, pos: &str) -> bool {
    key.1 == pos && db_mark_order(key.0) == db_mark_order(lexfull)
}

/// Every lexeme that the tables name.
pub fn table_keys() -> Vec<(&'static str, &'static str)> {
    let Tables {
        lower_limits,
        upper_limits,
        not_promoted,
        first_readings,
    } = TABLES;
    let limits = lower_limits.iter().chain(upper_limits);
    let keys = limits
        .map(|&(key, _)| key)
        .chain(not_promoted.iter().copied())
        .chain(first_readings.iter().map(|&(_, key)| key));
    // One of them is named for three words.
    let mut distinct = Vec::new();
    for key in keys {
        if !distinct.contains(&key) {
            distinct.push(key);
        }
    }
    distinct
}

/// Returns those of the lexemes that the database does not have. A table that names such a lexeme
/// has no effect, and nothing else would show it.
pub fn check_tables(morph: &Morph, keys: &[(&str, &str)]) -> Vec<String> {
    let lexemes: HashSet<(String, &str)> = morph
        .lexemes()
        .iter()
        .map(|lexeme| (db_mark_order(lexeme.lexfull), lexeme.pos))
        .collect();
    keys.iter()
        .filter(|(lexfull, pos)| !lexemes.contains(&(db_mark_order(lexfull), *pos)))
        .map(|(lexfull, pos)| format!("{lexfull} {pos}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::mini_db;

    const NO_TABLES: Tables = Tables {
        lower_limits: &[],
        upper_limits: &[],
        not_promoted: &[],
        first_readings: &[],
    };

    /// Analyses made by hand for a word, each with a number of vowel marks that it repeats.
    fn candidates<'a>(form: &str, analyses: &[(u32, &'a str)]) -> Vec<Candidate<'a>> {
        let candidate = |&(marks, features): &(u32, &'a str)| Candidate {
            marks,
            ..Candidate::new(Analysis::from_features(features), &letters(form), None)
        };
        analyses.iter().map(candidate).collect()
    }

    /// The reading of a lexeme that has these analyses.
    fn reading<'a>(form: &str, analyses: &[(u32, &'a str)]) -> LexemeReading<'a> {
        let mut readings = rank(form, candidates(form, analyses), &NO_TABLES);
        assert_eq!(readings.len(), 1, "{analyses:?}");
        readings.remove(0)
    }

    /// The names of the lexemes in their order, for a word that has one analysis for each.
    fn ranked<'a>(form: &str, analyses: &[&'a str], tables: &Tables) -> Vec<&'a str> {
        let analyses: Vec<(u32, &str)> = analyses.iter().map(|&a| (0, a)).collect();
        let readings = rank(form, candidates(form, &analyses), tables);
        readings.iter().map(|reading| reading.lexfull).collect()
    }

    /// Checks that `first` goes before `second`, in whatever order the analyses come.
    fn check_order(form: &str, first: &str, second: &str) {
        let name = |features| Analysis::from_features(features).lexfull;
        for analyses in [[first, second], [second, first]] {
            assert_eq!(
                ranked(form, &analyses, &NO_TABLES),
                [name(first), name(second)],
                "{form}"
            );
        }
    }

    #[test]
    fn the_value_of_a_lexeme() {
        let tables = Tables {
            lower_limits: &[
                (("بَعْض_1", "adj"), -2.9),
                (("ثُم\u{064E}\u{0651}_1", "adv"), -3.2),
            ],
            upper_limits: &[(("عُشْر_1", "noun"), -5.7)],
            ..NO_TABLES
        };
        for (features, expected) in [
            ("lex:كِتاب_1 pos:noun pos_lex_logprob:-3.5", -3.5),
            // Two ways of the database to say that it has no number.
            ("lex:كِتاب_1 pos:noun pos_lex_logprob:-99.0", -8.0),
            ("lex:كِتاب_1 pos:noun pos_lex_logprob:-99.9", -8.0),
            ("lex:كِتاب_1 pos:noun pos_lex_logprob:-98.0", -98.0),
            ("lex:بَعْض_1 pos:adj pos_lex_logprob:-4.0", -2.9),
            ("lex:بَعْض_1 pos:adj", -2.9),
            ("lex:بَعْض_1 pos:adj pos_lex_logprob:-2.5", -2.5),
            ("lex:عُشْر_1 pos:noun pos_lex_logprob:-3.0", -5.7),
            ("lex:عُشْر_1 pos:noun pos_lex_logprob:-6.0", -6.0),
            ("lex:عُشْر_1 pos:noun", -8.0),
            // Another word class and another sense are other lexemes.
            ("lex:بَعْض_1 pos:noun pos_lex_logprob:-4.0", -4.0),
            ("lex:بَعْض_2 pos:adj pos_lex_logprob:-4.0", -4.0),
            // The marks stand in another order here than in the table.
            (
                "lex:ثُم\u{0651}\u{064E}_1 pos:adv pos_lex_logprob:-6.0",
                -3.2,
            ),
        ] {
            assert_eq!(
                value(&Analysis::from_features(features), &tables),
                expected,
                "{features}"
            );
        }
        let not = Analysis::from_features("lex:لَيْسَ_1 pos:verb");
        assert_eq!(value(&not, &TABLES), -2.5);
    }

    #[test]
    fn what_the_parts_and_the_spelling_of_a_word_cost() {
        for (form, features, expected) in [
            ("كتب", "diac:كَتَب", 0.0),
            ("كتب", "diac:كَتَب prc3:>a_ques", 1.5),
            ("كتب", "diac:كَتَب prc2:wa_conj", 1.5),
            ("كتب", "diac:كَتَب prc1:bi_prep", 1.5),
            (
                "كتب",
                "diac:كَتَب prc3:>a_ques prc2:wa_conj prc1:bi_prep",
                4.5,
            ),
            (
                "كتب",
                "diac:كَتَب prc3:na prc2:na prc1:na prc0:na enc0:na",
                0.0,
            ),
            // The article and the `س` of the future are free.
            ("كتب", "diac:كَتَب prc0:Al_det", 0.0),
            ("كتب", "diac:كَتَب prc1:sa_fut", 0.0),
            ("كتب", "diac:كَتَب enc0:3ms_poss stemcat:Nall", 1.5),
            ("كتب", "diac:كَتَب enc0:3ms_poss stemcat:FW-WaBi", 0.0),
            // Letters that are spelled in another way.
            ("امر", "diac:أَمْر", 1.5),
            ("اسءله", "diac:أَسْئِلة", 3.0),
            ("اسءلة", "diac:أَسْئِلة", 2.25),
            ("كتاب", "diac:كُتُب", 1.5),
            ("وامر", "diac:وَأَمْر prc2:wa_conj", 3.0),
        ] {
            let candidates = candidates(form, &[(0, features)]);
            assert_eq!(cost(&candidates[0]), expected, "{form} {features}");
        }
    }

    #[test]
    fn letters_and_word_without_clitics() {
        assert_eq!(letters("ٱلْـكِتَٰبُ أُولَىٰ"), "الكتب أولى");
        for (d3tok, word) in [
            ("كِتاب", "كتاب"),
            ("وَ+_بِ+_ال+_مَكْتَبَة", "مكتبه"),
            ("سَ+_يَكْتُبُونَ_+ها", "يكتبون"),
            ("كِتاب_+ها", "كتاب"),
            ("ٱِسْم_+ي", "اسم"),
            ("عَلَى", "علي"),
        ] {
            assert_eq!(own_word(d3tok), word);
        }
    }

    #[test]
    fn a_reading_has_the_analyses_of_one_lexeme() {
        let form = "امر";
        let analyses = [
            (0, "diac:أَمْر lex:أَمْر_1 pos:noun root:أ.م.ر"),
            (0, "diac:أَمَر lex:أَمَر_1 pos:verb root:أ.م.ر"),
            (0, "diac:أَمْرُ lex:أَمْر_1 pos:noun root:أ.م.ر"),
            // Each of these differs in one thing from the first.
            (0, "diac:أَمْر lex:أَمْر_2 pos:noun root:أ.م.ر"),
            (0, "diac:أَمْر lex:أَمْر_1 pos:adj root:أ.م.ر"),
            (0, "diac:أَمْر lex:أَمْر_1 pos:noun root:م.ر.ر"),
        ];
        let readings = rank(form, candidates(form, &analyses), &NO_TABLES);
        let mut lexemes: Vec<_> = readings
            .iter()
            .map(|r| (r.lexfull, r.pos, r.root))
            .collect();
        assert_eq!(lexemes.len(), 5);
        lexemes.sort_unstable();
        lexemes.dedup();
        assert_eq!(lexemes.len(), 5);
    }

    #[test]
    fn the_best_analysis_of_a_lexeme() {
        let a = "diac:أَمْرَ lex:أَمْر_1 pos:noun pos_lex_logprob:-4.0 d3tok:a";
        let b = "diac:أَمْرُ lex:أَمْر_1 pos:noun pos_lex_logprob:-4.0 d3tok:b";
        let better = "diac:أَمْرِ lex:أَمْر_1 pos:noun pos_lex_logprob:-3.0 d3tok:c";
        let same = "diac:أَمْرَ lex:أَمْر_1 pos:noun pos_lex_logprob:-4.0 d3tok:d";
        for (analyses, best) in [
            (&[a, b, better][..], "c"),
            // Equal scores: the smaller spelling, and then the first one.
            (&[b, a], "a"),
            (&[a, b], "a"),
            (&[a, same], "a"),
            (&[same, a], "d"),
        ] {
            let analyses: Vec<(u32, &str)> = analyses.iter().map(|&a| (0, a)).collect();
            assert_eq!(reading("امر", &analyses).d3tok, best);
        }
        // The costs count.
        let with_clitic = "diac:وَمُر lex:مُرّ_1 pos:noun pos_lex_logprob:-3.0 prc2:wa_conj";
        let without = "diac:وَمُر lex:مُرّ_1 pos:noun pos_lex_logprob:-4.0";
        let best = reading("ومر", &[(0, with_clitic), (0, without)]);
        assert_eq!(best.score, -4.0);
        assert_eq!(best.distance, 0);
    }

    #[test]
    fn only_the_analyses_that_repeat_the_most_marks_speak_for_a_lexeme() {
        let far = "diac:وَأَمْرَ lex:مَرّ_1 pos:noun prc2:wa_conj pos_lex_logprob:-6.0";
        let near = "diac:وامر d3tok:مَرّ lex:مَرّ_1 pos:noun pos_lex_logprob:-2.0";
        let reading = reading("وامر", &[(1, near), (2, far), (0, near)]);
        assert_eq!(reading.marks, 2);
        assert!(!reading.exact);
        assert!(!reading.citation);
        assert_eq!(reading.distance, 2);
        assert_eq!(reading.score, -9.0);
        assert_eq!(reading.diac, "وَأَمْرَ");
    }

    #[test]
    fn the_citation_form() {
        for (form, analyses, expected) in [
            ("كتاب", &["diac:كِتاب lex:كِتاب_1 pos:noun"][..], true),
            ("كتب", &["diac:كُتُب lex:كِتاب_1 pos:noun"], false),
            (
                "وبكتابها",
                &["diac:وَبِكِتابها lex:كِتاب_1 pos:noun d3tok:وَ+_بِ+_كِتاب_+ها"],
                true,
            ),
            // The analyzer has a `ه` for `ة` and an ordinary alef for every other.
            ("مكتبه", &["diac:مَكْتَبَة lex:مَكْتَبَة_1 pos:noun"], true),
            ("استطاع", &["diac:اِسْتَطاع lex:ٱِسْتَطاع_1 pos:verb"], true),
            // An analysis with the letters of the word counts more than one with others.
            (
                "انا",
                &[
                    "diac:أَنا lex:أَنا_1 pos:pron",
                    "diac:انا lex:أَنا_1 pos:pron d3tok:ان",
                ],
                false,
            ),
            (
                "انا",
                &[
                    "diac:أَنا lex:أَنا_1 pos:pron",
                    "diac:إنا lex:أَنا_1 pos:pron d3tok:ان",
                ],
                true,
            ),
        ] {
            let analyses: Vec<(u32, &str)> = analyses.iter().map(|&a| (0, a)).collect();
            assert_eq!(reading(form, &analyses).citation, expected, "{form}");
        }
    }

    #[test]
    fn a_reading_that_repeats_more_marks_goes_first() {
        let form = "كَتَب";
        let one = "diac:كَتَب lex:one_1 pos:prep pos_lex_logprob:-2.0";
        let two = "diac:كَتَب lex:two_1 pos:verb pos_lex_logprob:-7.0";
        let readings = rank(form, candidates(form, &[(1, one), (2, two)]), &NO_TABLES);
        let names: Vec<_> = readings.iter().map(|r| (r.lexfull, r.marks)).collect();
        assert_eq!(names, [("two_1", 2), ("one_1", 1)]);
    }

    #[test]
    fn who_types_a_careful_letter_means_it() {
        for (careful, plain) in [
            ('أ', 'ا'),
            ('إ', 'ا'),
            ('آ', 'ا'),
            ('ؤ', 'و'),
            ('ئ', 'ي'),
            ('ة', 'ه'),
            ('ى', 'ي'),
        ] {
            // The second word is so much more probable that its other spelling would not matter.
            let first = format!("diac:س{careful}ر lex:careful_1 pos:noun pos_lex_logprob:-3.0");
            let second = format!("diac:س{plain}ر lex:plain_1 pos:noun pos_lex_logprob:-0.5");
            check_order(&format!("س{careful}ر"), &first, &second);
            check_order(&format!("س{plain}ر"), &second, &first);
        }
        // Without such a letter in the word, one is as good as the other.
        let first = "diac:إِن lex:first_1 pos:noun pos_lex_logprob:-3.0";
        let second = "diac:أَن lex:second_1 pos:noun pos_lex_logprob:-0.5";
        check_order("إن", first, second);
        check_order("ان", second, first);
    }

    #[test]
    fn a_function_word_goes_before_other_words_that_are_as_near() {
        let noun = "diac:قِبَل lex:noun_1 pos:noun pos_lex_logprob:-3.0";
        let function_word = |pos: &str| format!("diac:قَبْلَ lex:function_1 pos:{pos}");
        for pos in [
            "prep",
            "conj_sub",
            "pron_dem",
            "verb_pseudo",
            "adv",
            "noun_quant",
        ] {
            check_order("قبل", &function_word(pos), noun);
        }
        for pos in ["part_restrict", "noun_prop", "adj_num", "abbrev"] {
            check_order("قبل", noun, &function_word(pos));
        }
        let tables = Tables {
            not_promoted: &[("function_1", "prep")],
            ..NO_TABLES
        };
        let closed = |pos, tables| {
            let function_word = function_word(pos);
            let analyses = [(0, noun), (0, &*function_word)];
            let readings = rank("قبل", candidates("قبل", &analyses), tables);
            let closed: Vec<bool> = readings.iter().map(|r| r.closed).collect();
            closed
        };
        assert_eq!(closed("prep", &NO_TABLES), [true, false]);
        assert_eq!(closed("prep", &tables), [false, false]);
        assert_eq!(closed("adv", &tables), [true, false]);
        assert_eq!(
            ranked("قبل", &[noun, &function_word("prep")], &tables),
            ["noun_1", "function_1"]
        );
    }

    #[test]
    fn a_function_word_that_is_further_away_stays_where_it_is() {
        let noun = "diac:به lex:noun_1 pos:noun pos_lex_logprob:-3.0";
        for features in [
            "diac:بِهِ prc1:bi_prep",
            "diac:بِهِ enc0:3ms_pron",
            // The article costs nothing, but it is a part all the same.
            "diac:بِهِ prc0:Al_det",
            "diac:بِة",
        ] {
            let function_word = format!("{features} lex:function_1 pos:prep pos_lex_logprob:-3.5");
            check_order("به", noun, &function_word);
        }
        // Now both are one step away, whether it is a part or a letter. A spelling of another length
        // is one step as well.
        for features in ["diac:بِهِ enc0:3ms_pron", "diac:بِة", "diac:بِهِما"] {
            let function_word = format!("{features} lex:function_1 pos:prep pos_lex_logprob:-7.0");
            for noun in [
                "diac:به prc1:bi_prep lex:noun_1 pos:noun pos_lex_logprob:-3.0",
                "diac:بة lex:noun_1 pos:noun pos_lex_logprob:-3.0",
            ] {
                check_order("به", &function_word, noun);
            }
        }
    }

    #[test]
    fn the_more_probable_reading_goes_first() {
        let idea = "diac:فِكْرَة lex:idea_1 pos:noun pos_lex_logprob:-4.0";
        let ball = "diac:فَكُرَة lex:ball_1 pos:noun pos_lex_logprob:-3.0 prc2:fa_conj d3tok:فَ+_كُرَة";
        check_order("فكرة", idea, ball);
        // As a word on its own the ball is the more probable one.
        let ball = "diac:فَكُرَة lex:ball_1 pos:noun pos_lex_logprob:-3.0";
        check_order("فكرة", ball, idea);
    }

    #[test]
    fn equal_costs_give_equal_scores() {
        // With this number `-0.43 - 1.5 - 1.5` is not equal to `-0.43 - 3.0`.
        let two_parts =
            "diac:وَبِمُرّ lex:a_1 pos:noun pos_lex_logprob:-0.43 prc2:wa_conj prc1:bi_prep";
        let three_letters = "diac:أئآ lex:a_1 pos:noun pos_lex_logprob:-0.43";
        let score = reading("وبمر", &[(0, two_parts)]).score;
        assert_eq!(score, reading("ايا", &[(0, three_letters)]).score);
        assert_eq!(score, -0.43 - 3.0);
    }

    // In each of the next tests the second reading would go first if the question that the test is
    // about were left out, or if it were asked after one of the later ones.

    #[test]
    fn between_equal_scores_the_exact_spelling_decides() {
        let exact = "diac:امَر lex:مَرّ_2 pos:verb pos_lex_logprob:-4.5";
        let other = "diac:أَمْر lex:أَمْر_1 pos:noun pos_lex_logprob:-3.0";
        check_order("امر", exact, other);
    }

    #[test]
    fn then_the_dictionary_form_goes_first() {
        let citation = "diac:كُتُب lex:كُتُب_2 pos:verb";
        let other = "diac:كَتَب lex:كاتِب_1 pos:noun";
        check_order("كتب", citation, other);
    }

    #[test]
    fn then_a_verb_goes_behind_other_words() {
        let noun = "diac:كُتِب lex:كِتاب_2 pos:noun";
        let verb = "diac:كَتَب lex:كاتِب_1 pos:verb";
        check_order("كتب", noun, verb);
    }

    #[test]
    fn then_the_number_of_the_sense_decides() {
        for (first, second) in [
            ("ك_1", "ا_2"),
            ("ك_2", "ا_10"),
            ("ك", "ا_1"),
            ("ك-ui_1", "ا_2"),
        ] {
            let first = format!("diac:كُتِب lex:{first} pos:noun");
            let second = format!("diac:كَتَب lex:{second} pos:noun");
            check_order("كتب", &first, &second);
        }
    }

    #[test]
    fn then_the_smaller_spelling_goes_first() {
        let first = "diac:كَتَب lex:ك_1 pos:noun";
        let second = "diac:كُتِب lex:ا_1 pos:noun";
        check_order("كتب", first, second);
    }

    #[test]
    fn no_two_readings_are_equal() {
        // The name of the lexeme, then the word class, then the root.
        let analyses = [
            "diac:كَتَب lex:ا_1 pos:noun root:ي",
            "diac:كَتَب lex:ك_1 pos:adj root:ي",
            "diac:كَتَب lex:ك_1 pos:noun root:ك",
            "diac:كَتَب lex:ك_1 pos:noun root:ي",
        ];
        let expected = [
            ("ا_1", "noun", "ي"),
            ("ك_1", "adj", "ي"),
            ("ك_1", "noun", "ك"),
            ("ك_1", "noun", "ي"),
        ];
        for turn in 0..4 {
            for reversed in [false, true] {
                let mut analyses = analyses.map(|a| (0, a));
                analyses.rotate_left(turn);
                if reversed {
                    analyses.reverse();
                }
                let readings = rank("كتب", candidates("كتب", &analyses), &NO_TABLES);
                let found: Vec<_> = readings
                    .iter()
                    .map(|r| (r.lexfull, r.pos, r.root))
                    .collect();
                assert_eq!(found, expected);
            }
        }
    }

    #[test]
    fn a_word_whose_first_reading_is_known() {
        let noun = "diac:نَفْسِي lex:نَفْس_1 pos:noun pos_lex_logprob:-3.5 enc0:1s_poss d3tok:نَفْس_+ي";
        let adjective = "diac:نَفْسِيّ lex:نَفْسِيّ_1 pos:adj pos_lex_logprob:-3.9";
        let verb = "diac:نَفِّسِي lex:نَفَّس_1 pos:verb";
        let analyses = [noun, adjective, verb];
        let names = ["نَفْس_1", "نَفْسِيّ_1", "نَفَّس_1"];
        for form in ["نفسي", "نَفْسِي", "نـفسي"] {
            assert_eq!(ranked(form, &analyses, &TABLES), names, "{form}");
        }
        // Without the table the noun is second.
        let names = ["نَفْسِيّ_1", "نَفْس_1", "نَفَّس_1"];
        assert_eq!(ranked("نفسي", &analyses, &NO_TABLES), names);
        // The word does not have the reading that the table names.
        assert_eq!(
            ranked("نفسي", &[verb, adjective], &TABLES),
            ["نَفْسِيّ_1", "نَفَّس_1"]
        );
        let other_class = noun.replace("pos:noun", "pos:noun_prop");
        assert_eq!(
            ranked("نفسي", &[&other_class, adjective], &TABLES)[0],
            "نَفْسِيّ_1"
        );
        // The table is for one spelling.
        assert_eq!(ranked("نفسى", &analyses, &TABLES)[0], "نَفْسِيّ_1");

        // An alef wasla is an alef here as well.
        let two = "diac:اِثْنَيْنِ lex:ٱِثْنانِ_1 pos:adj pos_lex_logprob:-5.0";
        let other = "diac:اِثْنَيْنِ lex:ٱِثْنَيْنِ_1 pos:noun pos_lex_logprob:-3.0";
        for form in ["اثنين", "ٱثنين"] {
            assert_eq!(ranked(form, &[other, two], &TABLES)[0], "ٱِثْنانِ_1", "{form}");
        }
    }

    #[test]
    fn the_first_of_two_lexemes_with_the_name_in_the_table() {
        let tables = Tables {
            first_readings: &[("كتب", ("ك_1", "noun"))],
            ..NO_TABLES
        };
        let analyses = [
            (0, "diac:كَتَب lex:ا_1 pos:noun pos_lex_logprob:-1.0"),
            (0, "diac:كَتَب lex:ب_1 pos:noun pos_lex_logprob:-2.0"),
            (0, "diac:كَتَب lex:ك_1 pos:noun root:1 pos_lex_logprob:-4.0"),
            (0, "diac:كَتَب lex:ك_1 pos:noun root:2 pos_lex_logprob:-3.0"),
        ];
        let readings = rank("كتب", candidates("كتب", &analyses), &tables);
        let found: Vec<_> = readings.iter().map(|r| (r.lexfull, r.root)).collect();
        assert_eq!(
            found,
            [("ك_1", "2"), ("ا_1", ""), ("ب_1", ""), ("ك_1", "1")]
        );
    }

    #[test]
    fn items_with_equal_keys_come_together() {
        let words = vec!["b1", "a1", "b2", "c1", "a2", "b3"];
        let groups = grouped(words, |word| word.chars().next());
        assert_eq!(
            groups,
            [vec!["b1", "b2", "b3"], vec!["a1", "a2"], vec!["c1"]]
        );
    }

    #[test]
    fn the_lexemes_of_the_tables() {
        let keys = table_keys();
        for key in [
            ("كُلّ_1", "noun"),
            ("عُشْر_1", "noun"),
            ("رُبَّ_1", "part"),
            ("نَفْس_1", "noun"),
        ] {
            let found = keys.iter().filter(|(name, pos)| is_lexeme(&key, name, pos));
            assert_eq!(found.count(), 1, "{key:?}");
        }

        // The small database has one of them.
        let morph = Morph::compiled(&mini_db());
        let missing = check_tables(&morph, &keys);
        assert_eq!(missing.len(), keys.len() - 1);
        assert!(missing.contains(&"كُلّ_1 noun".to_string()));
        assert!(!missing.contains(&"لَيْسَ_1 verb".to_string()));

        let keys = [
            ("كِتاب_1", "noun"),
            ("كِتاب_1", "verb"),
            // The marks stand in another order than in the database.
            ("إِن\u{064E}\u{0651}_1", "verb_pseudo"),
        ];
        assert_eq!(check_tables(&morph, &keys), ["كِتاب_1 verb"]);
        assert_eq!(check_tables(&morph, &[]), [""; 0]);
    }
}
