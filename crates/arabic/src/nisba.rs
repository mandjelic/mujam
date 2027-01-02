// SPDX-License-Identifier: AGPL-3.0-only

//! Adjectives that the morphology database lacks, such as `تَكْلِيفِيّ` of `تَكْلِيف`. Arabic makes one of nearly
//! any noun with the ending `ي`, and from it an abstract noun with `ية`, so no list has them all. They are
//! only looked for when a word has no reading at all.

use crate::morph::analyze::dediac;
use crate::morph::format::{S_ENC0, S_POS};
use crate::morph::{plain_alef, Morph};
use crate::order::{self, letters, LexemeReading};
use crate::order_tables::TABLES;
use crate::readings::{merged, parts, Candidate, Reading};
use crate::resolve::ENCLITICS;
use crate::text::{is_mark, skeleton};
use crate::{marks, morph::analyze::Analysis};

const FATHA: char = '\u{064E}';
const KASRA: char = '\u{0650}';
const SHADDA: char = '\u{0651}';

/// What can stand behind the noun when no pronoun follows: the ending with its gender, number and case.
/// The alef of `يا` is the one of `رَسْمِيًّا`.
const ENDINGS: [&str; 9] = ["ي", "يا", "يان", "يين", "يون", "ية", "يات", "يتان", "يتين"];
/// The ones that a pronoun can follow. Behind the others the word would be another form of the noun.
const BEFORE_PRONOUN: [&str; 2] = ["يت", "يات"];

/// A shorter noun is more often a chance than the right one.
pub(crate) const SHORTEST: usize = 3;
/// How many nouns with the same letters are taken, such as عالَم and عالِم.
const MOST: usize = 2;

/// The readings of a word as such an adjective, then as the abstract noun if its ending allows that, then
/// as the noun that it is made of: many dictionaries have only this one. The lexemes are those of the noun.
pub(crate) fn readings<'a>(
    morph: &'a Morph,
    form: &str,
) -> Option<(Vec<LexemeReading<'a>>, Vec<Reading>)> {
    let bare = dediac(form);
    endings(&bare)
        .into_iter()
        .find_map(|(stem, ending, pronoun)| {
            let stem = with_marks(form, stem.chars().count());
            // Of a noun in `ة` only the letters before it are left: ثَقافِيّ of ثَقافة.
            [stem.clone(), stem + "ة"]
                .iter()
                .find_map(|noun| of_noun(morph, noun, ending, pronoun))
        })
}

/// Every way to cut the word into a noun, an ending and a pronoun, which can be empty.
pub(crate) fn endings(bare: &str) -> Vec<(&str, &str, &str)> {
    let with_pronoun = ENCLITICS.map(|pronoun| (pronoun, &BEFORE_PRONOUN[..]));
    let ways = [("", &ENDINGS[..])].into_iter().chain(with_pronoun);
    let cuts = ways.flat_map(|(pronoun, endings)| {
        let rest = bare.strip_suffix(pronoun);
        let cut =
            move |ending: &&'static str| Some((rest?.strip_suffix(ending)?, *ending, pronoun));
        endings.iter().filter_map(cut)
    });
    cuts.collect()
}

/// The first `number` letters of a word with their marks. The vowel of the last one belongs to the ending.
fn with_marks(form: &str, number: usize) -> String {
    let mut seen = 0;
    let start = form.chars().take_while(|&c| {
        seen += usize::from(!is_mark(c));
        seen <= number
    });
    without_last_vowel(&start.collect::<String>()).to_string()
}

fn without_last_vowel(word: &str) -> &str {
    word.trim_end_matches(|c| is_mark(c) && c != SHADDA)
}

fn of_noun<'a>(
    morph: &'a Morph,
    noun: &str,
    ending: &str,
    pronoun: &str,
) -> Option<(Vec<LexemeReading<'a>>, Vec<Reading>)> {
    let spelling = letters(noun);
    let candidates = morph.analyze(noun).into_iter().filter(is_bare_noun);
    let candidates = candidates.map(|analysis| Candidate::new(analysis, &spelling, None));
    let candidates: Vec<Candidate> = candidates.filter(|noun| noun.differing == 0).collect();
    if candidates.is_empty() {
        return None;
    }
    let mut lexemes = order::rank(noun, marks::apply(noun, candidates), &TABLES);
    lexemes.retain(|lexeme| skeleton(stem(lexeme)).chars().count() >= SHORTEST);
    let nouns: Vec<Reading> = merged(noun, &lexemes).into_iter().take(MOST).collect();
    if nouns.is_empty() {
        return None;
    }
    let mut adjectives = Vec::new();
    let mut abstracts = Vec::new();
    let mut bases = Vec::new();
    for base in nouns {
        let lexeme = lexemes
            .iter()
            .find(|lexeme| lexeme.pos == base.pos && lexeme.lexfull == base.lexemes[0])?;
        let mut front = parts(noun, lexeme);
        let word = front.pop()?;
        let word = word.trim_end_matches('ة');
        let split = |last: &[&str]| -> Vec<String> {
            let last = last.iter().filter(|part| !part.is_empty());
            let last = last.map(|part| (*part).to_string());
            front.iter().cloned().chain(last).collect()
        };
        let whole = split(&[&format!("{word}{ending}"), pronoun]);
        let adjective = format!("{}{KASRA}ي{SHADDA}", plain_alef(stem(lexeme)));
        if ending.starts_with("يت") || matches!(ending, "ية" | "يات") {
            let lemma = format!("{adjective}{FATHA}ة");
            abstracts.push(derived(&base, lemma, "noun", "noun", &whole));
        }
        adjectives.push(derived(&base, adjective, "adj", "adjective", &whole));
        let taken_apart = split(&[word, ending, pronoun]);
        bases.push(Reading {
            seg: taken_apart.join(" + "),
            parts: taken_apart.len(),
            ..base
        });
    }
    let readings = adjectives.into_iter().chain(abstracts).chain(bases);
    Some((lexemes, readings.collect()))
}

fn is_bare_noun(analysis: &Analysis) -> bool {
    matches!(analysis.small[S_POS], "noun" | "noun_prop" | "adj")
        && matches!(analysis.small[S_ENC0], "0" | "na")
}

/// The noun as the word has it, with its vowel marks, but without what stands in front of it, its last
/// vowel and its `ة`. It can be a plural: مَعْلُوماتِيّ is made of مَعْلُومات.
fn stem<'b>(lexeme: &'b LexemeReading) -> &'b str {
    let word = lexeme.d3tok.rsplit("+_").next().unwrap_or_default();
    without_last_vowel(without_last_vowel(word).trim_end_matches('ة'))
}

/// A word that is made of this noun. Its label says so, because the database does not know it.
fn derived(base: &Reading, lemma: String, pos: &str, class: &str, parts: &[String]) -> Reading {
    Reading {
        key: skeleton(&lemma),
        lemma,
        pos: pos.to_string(),
        label: format!("{class} (from {})", base.lemma),
        rootinfo: base.rootinfo.clone(),
        lexemes: base.lexemes.clone(),
        gloss: format!("relating to: {}", base.gloss),
        seg: parts.join(" + "),
        parts: parts.len(),
        respelled: false,
        rescued: false,
        marks: base.marks,
        closed: false,
        score: base.score,
    }
}

#[cfg(test)]
mod tests {
    use crate::headwords::Headwords;
    use crate::morph::overrides::db_mark_order;
    use crate::morph::Morph;
    use crate::resolve::Word;
    use crate::testing::mini_db_with;

    const NOUNS: &str = "\
تكليف\tnoun\tdiac:تَكْلِيف lex:تَكْلِيف_1 root:ك.ل.ف pattern:تَ1ْ2ِي3 gloss:charge pos_lex_logprob:-4.0\n";

    fn morph() -> Morph {
        Morph::compiled(&mini_db_with(NOUNS))
    }

    #[test]
    fn an_adjective_that_the_database_lacks_is_made_of_its_noun() {
        let morph = morph();
        let headwords = Headwords::of(&[&["تكليف", "كلف"]]);
        let word = Word::new(&morph, &headwords, "التكليفية");
        let readings = word.analyzed.readings.iter();
        let readings: Vec<_> = readings
            .map(|found| (&*found.lemma, &*found.key, &*found.label, &*found.seg))
            .collect();
        assert_eq!(
            readings,
            [
                ("تَكْلِيفِيّ", "تكليفي", "adjective (from تَكْلِيف)", "ال + تكليفية"),
                (
                    &*db_mark_order("تَكْلِيفِيَّة"),
                    "تكليفية",
                    "noun (from تَكْلِيف)",
                    "ال + تكليفية"
                ),
                ("تَكْلِيف", "تكليف", "noun", "ال + تكليف + ية"),
            ]
        );
        assert_eq!(word.analyzed.readings[0].gloss, "relating to: charge");
        assert_eq!(word.root_spellings(0), ["كلف"]);
        // The dictionary has only the noun.
        assert_eq!(
            (word.chosen, word.target.as_deref()),
            (Some(2), Some("تكليف"))
        );
    }

    #[test]
    fn the_adjective_comes_before_its_noun_when_a_dictionary_has_it() {
        let morph = morph();
        let headwords = Headwords::of(&[&["تكليف", "تَكْلِيفِيّ"]]);
        for token in [
            "التكليفي",
            "التَّكْلِيفِيَّةِ",
            "التكليفيين",
            "التكليفيات",
            "تكليفيا",
            "تكليفيًّا",
            "تكليفيتها",
        ] {
            let word = Word::new(&morph, &headwords, token);
            assert_eq!(word.chosen, Some(0), "{token}");
            assert_eq!(word.target.as_deref(), Some("تكليفي"), "{token}");
        }
    }

    #[test]
    fn a_word_that_the_database_has_gets_no_such_reading() {
        let morph = morph();
        for token in ["كتاب", "كتابها", "التكليف"] {
            let word = Word::new(&morph, &Headwords::default(), token);
            let readings = &word.analyzed.readings;
            assert!(!readings.is_empty(), "{token}");
            assert!(readings.iter().all(|found| !found.label.contains("from")));
        }
        // No noun, and one that is too short.
        for token in ["السمكية", "ية", "ي", "الية"] {
            let word = Word::new(&morph, &Headwords::default(), token);
            assert!(word.analyzed.readings.is_empty(), "{token}");
        }
    }

    #[test]
    fn a_noun_that_only_a_dictionary_knows_is_the_target() {
        let morph = morph();
        let of = |headwords: &[&str], token| {
            Word::new(&morph, &Headwords::of(&[headwords]), token).target
        };
        let both = ["تحفيز", "تحفيزي"];
        assert_eq!(of(&both, "والتحفيزية").as_deref(), Some("تحفيزي"));
        assert_eq!(of(&both[..1], "التحفيزية").as_deref(), Some("تحفيز"));
        assert_eq!(of(&["سمكة"], "السمكية").as_deref(), Some("سمكة"));
    }
}
