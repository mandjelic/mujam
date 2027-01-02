// SPDX-License-Identifier: GPL-3.0-or-later

//! From a word of the text to its readings: the dictionary forms that it can belong to, the most
//! probable one first.

use serde::Serialize;

use crate::marks::{self, DAMMA, FATHA, SUKUN};
use crate::morph::analyze::{dediac, Analysis};
use crate::morph::format::{S_ASP, S_PER, S_POS, S_PRC0, S_PRC1, S_PRC2, S_PRC3, S_VOX};
use crate::morph::{lemma_key, plain_alef, Morph};
use crate::nisba;
use crate::order::{self, grouped, letters, LexemeReading};
use crate::order_tables::TABLES;
use crate::text;

const DAGGER_ALEF: char = '\u{0670}';

/// One way to understand a word: a dictionary form with its word class.
#[derive(Debug, Serialize)]
pub struct Reading {
    /// The dictionary form with its vowel marks: `كِتاب`.
    pub lemma: String,
    /// The dictionary form without vowel marks, as a link looks it up.
    pub key: String,
    /// The word class as the database names it: `noun_prop`.
    pub pos: String,
    /// The word class in English: `proper noun`.
    pub label: String,
    /// From what the root is rebuilt; `morph/rootinfo.rs` says how to read it.
    pub rootinfo: String,
    /// The lexemes that are shown as this one reading, such as `أَمْر_1` and `أَمْر_2`. The fields after
    /// `gloss` are about the first of them, but `respelled` is about all.
    pub lexemes: Vec<String>,
    /// The meaning of the dictionary form in English, not of the form in the text.
    pub gloss: String,
    /// The word of the text taken apart: `و + ال + مكتبة`.
    pub seg: String,
    /// The number of parts in `seg`.
    pub parts: usize,
    /// Whether the database spells the word with other letters than the text does.
    pub respelled: bool,
    /// Whether it is a command form that the database lacks.
    pub rescued: bool,
    /// How many vowel marks of the word it repeats.
    pub marks: u32,
    /// Whether it is a function word that is preferred to more probable words.
    pub closed: bool,
    pub score: f64,
}

/// A word of the text with everything that is known about it.
#[derive(Debug, Serialize)]
pub struct AnalyzedToken<'a> {
    pub token: &'a str,
    /// The word in the alphabet of the analyzer. Its letters and marks are the ones that count. There
    /// is none when the word has a letter that the analyzer does not know.
    pub form: Option<String>,
    /// Whether command forms were added to the analyses. It does not say that one of the readings is
    /// such a form, because the word's own analyses can have won.
    pub rescued: bool,
    /// The readings before those of the same dictionary form are put together. For an adjective that
    /// `nisba.rs` has found they are those of its noun.
    pub lexemes: Vec<LexemeReading<'a>>,
    pub readings: Vec<Reading>,
}

/// The readings of a word of the text, the most probable first.
pub fn readings(morph: &Morph, token: &str) -> Vec<Reading> {
    analyze_token(morph, token).readings
}

/// The readings of a word of the text with what they were made of.
pub fn analyze_token<'a>(morph: &'a Morph, token: &'a str) -> AnalyzedToken<'a> {
    analyze_in_text(morph, token, &[])
}

/// The following pieces are only used to disambiguate the conventional spelling بسم الله.
pub(crate) fn analyze_in_text<'a>(
    morph: &'a Morph,
    token: &'a str,
    following: &[text::Token<'_>],
) -> AnalyzedToken<'a> {
    let Some((form, analyses)) = analyses_of(morph, token) else {
        return AnalyzedToken {
            token,
            form: None,
            rescued: false,
            lexemes: Vec::new(),
            readings: Vec::new(),
        };
    };
    let spelling = letters(&form);
    let mut candidates: Vec<Candidate> = analyses
        .into_iter()
        .map(|analysis| Candidate::new(analysis, &spelling, None))
        .collect();
    let mut rescued = false;
    if candidates.iter().all(|candidate| candidate.differing > 0) {
        let added = rescue(morph, &form);
        rescued = !added.is_empty();
        candidates.extend(added);
    }
    let candidates = marks::apply(&form, candidates);
    let mut lexemes = order::rank(&form, candidates, &TABLES);
    expand_bismi(morph, &mut lexemes, following);
    let mut readings = merged(&form, &lexemes);
    if readings.is_empty() {
        if let Some(derived) = nisba::readings(morph, &form) {
            (lexemes, readings) = derived;
        }
    }
    AnalyzedToken {
        token,
        form: Some(form),
        rescued,
        lexemes,
        readings,
    }
}

/// CALIMA gives بِسْمِ its own entry, with a preposition in the analysis but no split in
/// d3tok. Restore the omitted alef for dictionary lookup. Keep the original spelling, marks
/// and analysis identity so the sentence, the highlight and raw diagnostics stay faithful.
fn expand_bismi<'a>(
    morph: &'a Morph,
    lexemes: &mut [LexemeReading<'a>],
    following: &[text::Token<'_>],
) {
    let Some(at) = lexemes
        .iter()
        .position(|l| l.lexfull == "بِسْمِ_1" && l.pos == "noun")
    else {
        return;
    };
    let Some(ism) = morph
        .analyze("اسم")
        .into_iter()
        .find(|a| a.small[S_POS] == "noun" && plain_alef(a.lex) == "اِسْم")
    else {
        return;
    };
    let bismi = &mut lexemes[at];
    let Some(prefix) = bismi.d3tok.strip_suffix("بِسْمِ") else {
        return;
    };
    bismi.d3tok = format!("{prefix}بِ+_{}", ism.lex);
    bismi.lemma = ism.lex;
    bismi.lexgloss = ism.lexgloss;
    bismi.rootinfo = ism.rootinfo;

    // Bare بسم also has readings for smiling and for ب + سم. Only prefer the contracted
    // reading in this phrase, and only if the user's vowel marks allowed it in the first place.
    if let [gap, next, ..] = following {
        if at != 0 && gap.text.trim().is_empty() && lemma_key(next.text) == "الله" {
            lexemes[..=at].rotate_right(1);
        }
    }
}

/// An analysis with what the word of the text says about it.
#[derive(Debug)]
pub(crate) struct Candidate<'a> {
    pub analysis: Analysis<'a>,
    /// Only for an analysis that `rescue` has added: the number of the letter that is an alef in the
    /// word and a `ت` in the analysis, 0 or 1.
    pub alef_at: Option<usize>,
    /// The number of letters that the word and the analysis spell differently.
    pub differing: usize,
    /// How many vowel marks of the word the analysis repeats.
    pub marks: u32,
}

impl<'a> Candidate<'a> {
    /// `spelling` are the `letters` of the word.
    pub fn new(analysis: Analysis<'a>, spelling: &str, alef_at: Option<usize>) -> Candidate<'a> {
        let diac = letters(&analysis.diac);
        let differing = if diac.chars().count() == spelling.chars().count() {
            diac.chars()
                .zip(spelling.chars())
                .filter(|(a, b)| a != b)
                .count()
        } else {
            1
        };
        Candidate {
            analysis,
            alef_at,
            differing,
            marks: 0,
        }
    }
}

/// The analyses of a word of the text, and the form of it that was analysed: the first or the second
/// one of `text::analyzer_input`. `None` when it has no form.
fn analyses_of<'a>(morph: &'a Morph, token: &str) -> Option<(String, Vec<Analysis<'a>>)> {
    let mut forms = text::analyzer_input(token).into_iter();
    let first = forms.next()?;
    let mut analyses = morph.analyze(&first);
    // The analyzer drops a dagger alef like a vowel mark, but it stands for a long vowel. So only an
    // analysis that has one as well is meant: `هٰذَا`, but not `كُتُب` for `كِتَٰب`.
    let is_meant =
        |analysis: &Analysis| !first.contains(DAGGER_ALEF) || analysis.diac.contains(DAGGER_ALEF);
    if analyses.iter().any(is_meant) {
        analyses.retain(is_meant);
        return Some((first, analyses));
    }
    if let Some(second) = forms.next() {
        let of_second = morph.analyze(&second);
        if !of_second.is_empty() {
            return Some((second, of_second));
        }
    }
    Some((first, analyses))
}

/// The command forms ("go!") that the word can be. The database has them for a few verbs only, but it
/// has the present tense of the second person, and a command form is made of that. The `ت` in front
/// goes, and where the word would begin with two consonants, an alef comes in its place: `تَجْلِسِي`
/// "you sit" gives `اِجْلِسِي`. Verbs like `أَعْطَى` always get `أَ`.
///
/// So this puts the `ت` back in the place of the alef and asks for that word. It is only right for a
/// word that the database does not have with its own letters: for `أنا` "I" it would find a verb.
fn rescue<'a>(morph: &'a Morph, form: &str) -> Vec<Candidate<'a>> {
    let mut word: Vec<char> = dediac(form).chars().collect();
    let Some(alef_at) = alef_of_command(&word) else {
        return Vec::new();
    };
    word[alef_at] = 'ت';
    let stand_in: String = word.iter().collect();
    let spelling = letters(form);
    morph
        .analyze(&stand_in)
        .into_iter()
        .filter(|analysis| is_command(analysis, &word[..alef_at]))
        .map(|analysis| Candidate::new(analysis, &spelling, Some(alef_at)))
        .collect()
}

/// The place of the alef if a word can be a command form that begins with one: at the start, or
/// behind a conjunction. At least two letters have to follow.
fn alef_of_command(word: &[char]) -> Option<usize> {
    match word {
        ['ا' | 'أ' | 'إ' | '\u{0671}', _, _, ..] => Some(0),
        ['و' | 'ف', 'ا' | 'أ' | 'إ' | '\u{0671}', _, _, ..] => Some(1),
        _ => None,
    }
}

/// Whether a command form can be made of this analysis: "you" with a verb in the active present tense,
/// with nothing in front but the conjunction that the word has there. `front` is the letter of that
/// conjunction, if there is one.
fn is_command(analysis: &Analysis, front: &[char]) -> bool {
    let small = &analysis.small;
    let is_you = [(S_POS, "verb"), (S_ASP, "i"), (S_PER, "2"), (S_VOX, "a")]
        .iter()
        .all(|&(feature, value)| small[feature] == value);
    let is_bare = [S_PRC3, S_PRC1, S_PRC0]
        .iter()
        .all(|&feature| matches!(small[feature], "0" | "na"));
    let conjunctions: &[&str] = match front {
        ['و'] => &["wa_conj", "wa_part", "wa_sub"],
        ['ف'] => &["fa_conj", "fa_conn", "fa_rc", "fa_sub"],
        _ => &["0"],
    };
    if !is_you || !is_bare || !conjunctions.contains(&small[S_PRC2]) {
        return false;
    }
    // Either two consonants follow the `ت` without a vowel between them, or the verb is one of those
    // that get `أَ`.
    let diac = marks::units(&analysis.diac);
    let [teh, next, ..] = diac.get(front.len()..).unwrap_or_default() else {
        return false;
    };
    teh.letter == 'ت'
        && (teh.marks == FATHA && next.marks == SUKUN
            || teh.marks == DAMMA && analysis.lex.starts_with("أ\u{064E}"))
}

/// Puts the lexemes together that would be shown as the same line twice, because they have one
/// dictionary form, one word class and one root. They are senses of one word, or a verb with two
/// vowels in the present tense. The order stays.
pub(crate) fn merged<'a>(form: &str, lexemes: &[LexemeReading<'a>]) -> Vec<Reading> {
    let shown =
        |lexeme: &&LexemeReading<'a>| (plain_alef(lexeme.lemma), lexeme.pos, lexeme.rootinfo);
    grouped(lexemes.iter().collect(), shown)
        .iter()
        .map(|lexemes| reading(form, lexemes))
        .collect()
}

/// The reading for lexemes with one dictionary form. There is at least one.
fn reading(form: &str, lexemes: &[&LexemeReading]) -> Reading {
    let first = lexemes[0];
    let mut glosses: Vec<&str> = Vec::new();
    // The added plural خوادم is also used for computer servers. CALIMA's
    // gloss for the other plural خُدّام covers only people.
    if first.lexfull == "خادِم_1" && first.d3tok.contains("خَوادِم") {
        glosses.push("server");
    }
    for lexeme in lexemes {
        if !glosses.contains(&lexeme.lexgloss) {
            glosses.push(lexeme.lexgloss);
        }
    }
    let glosses: Vec<String> = glosses
        .iter()
        .take(3)
        .map(|gloss| gloss.replace('_', " ").replace(';', "; "))
        .collect();
    let parts = parts(form, first);
    Reading {
        lemma: plain_alef(first.lemma),
        key: lemma_key(first.lemma),
        pos: first.pos.to_string(),
        label: label(first.pos).to_string(),
        rootinfo: first.rootinfo.to_string(),
        lexemes: lexemes.iter().map(|l| l.lexfull.to_string()).collect(),
        gloss: glosses.join(" · "),
        seg: parts.join(" + "),
        parts: parts.len(),
        respelled: !lexemes.iter().any(|lexeme| lexeme.exact),
        rescued: first.alef_at.is_some(),
        marks: first.marks,
        closed: first.closed,
        score: first.score,
    }
}

/// The parts of the word in the text: what is put in front, the word itself, a pronoun at the end.
pub(crate) fn parts(form: &str, lexeme: &LexemeReading) -> Vec<String> {
    let mut parts: Vec<String> = lexeme
        .d3tok
        .split("+_")
        .flat_map(|part| part.split("_+"))
        .map(dediac)
        .collect();
    // The database marks an alef that is not spoken after another word; an ordinary text does not.
    if !form.contains('ٱ') {
        parts = parts.iter().map(|part| plain_alef(part)).collect();
    }
    // CALIMA spells the stem of مائة as ماءة in the tokenisation. Keep the
    // hamza seat in the sentence, including in مائتان and مائتين.
    if lexeme.lemma == "مِئَة" && dediac(form).contains("مائ") {
        let word = &mut parts[lexeme.d3tok.matches("+_").count()];
        *word = word.replacen("ماء", "مائ", 1);
    }
    let alef = lexeme.alef_at.and_then(|at| dediac(form).chars().nth(at));
    if let Some(alef) = alef {
        // The word itself, behind the parts in front, gets its alef back.
        let word = &mut parts[lexeme.d3tok.matches("+_").count()];
        *word = word.replacen('ت', &alef.to_string(), 1);
    }
    parts
}

/// A word class in English. A name that is not known here is shown as it is.
fn label(pos: &str) -> &str {
    match pos {
        "noun_prop" => "proper noun",
        "noun_num" | "adj_num" => "number",
        "noun_quant" => "quantifier",
        "adj" => "adjective",
        "adj_comp" => "adjective (comparative)",
        "adv" | "adv_rel" => "adverb",
        "part" | "part_det" | "part_focus" | "part_fut" | "part_interrog" | "part_neg"
        | "part_restrict" | "part_verb" | "part_voc" | "verb_pseudo" => "particle",
        "prep" => "preposition",
        "conj" | "conj_sub" => "conjunction",
        "pron" => "pronoun",
        "pron_dem" => "demonstrative",
        "pron_rel" => "relative pronoun",
        "pron_interrog" | "adv_interrog" => "question word",
        "pron_exclam" => "exclamation",
        "interj" => "interjection",
        "abbrev" => "abbreviation",
        // `noun` and `verb` are English already.
        _ => pos,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{json, to_value};

    use super::*;
    use crate::testing::mini_db;

    fn mini() -> Morph {
        Morph::compiled(&mini_db())
    }

    /// `mini_db` with more stem lines.
    fn mini_with(stems: &[&str]) -> Morph {
        let marker = "###TABLE AB###";
        let stems = stems.join("\n");
        Morph::compiled(&mini_db().replace(marker, &format!("{stems}\n{marker}")))
    }

    /// The first lexeme and the `seg` of every reading of a word.
    fn found(morph: &Morph, token: &str) -> Vec<[String; 2]> {
        let readings = readings(morph, token).into_iter();
        readings
            .map(|reading| [reading.lexemes[0].clone(), reading.seg])
            .collect()
    }

    /// The spelling with marks of the analyses that the marks of a word do not remove.
    fn kept(morph: &Morph, token: &str) -> Vec<String> {
        let (form, analyses) = analyses_of(morph, token).unwrap();
        let candidates = analyses.into_iter();
        let candidates = candidates.map(|a| Candidate::new(a, &letters(&form), None));
        let kept = marks::apply(&form, candidates.collect()).into_iter();
        kept.map(|candidate| candidate.analysis.diac).collect()
    }

    #[test]
    fn what_a_reading_says() {
        let morph = mini();
        let word = analyze_token(&morph, "بالكتاب");
        assert_eq!(
            to_value(&word).unwrap(),
            json!({
                "token": "بالكتاب",
                "form": "بالكتاب",
                "rescued": false,
                "lexemes": [{
                    "lexfull": "كِتاب_1",
                    "pos": "noun",
                    "root": "ك.ت.ب",
                    "marks": 0,
                    "exact": true,
                    "closed": false,
                    "score": -3.9 - 1.5,
                    "diac": "بِالكِتاب",
                }],
                "readings": [{
                    "lemma": "كِتاب",
                    "key": "كتاب",
                    "pos": "noun",
                    "label": "noun",
                    "rootinfo": "كتب",
                    "lexemes": ["كِتاب_1"],
                    "gloss": "book",
                    "seg": "ب + ال + كتاب",
                    "parts": 3,
                    "respelled": false,
                    "rescued": false,
                    "marks": 0,
                    "closed": false,
                    "score": -3.9 - 1.5,
                }],
            })
        );

        // Another spelling than the database has, with vowel marks, for a function word.
        let word = analyze_token(&morph, "اِلى");
        assert_eq!(word.form.as_deref(), Some("اِلى"));
        let [reading] = &word.readings[..] else {
            panic!("there is one reading");
        };
        assert_eq!(reading.key, "إلى");
        assert_eq!((reading.respelled, reading.closed), (true, true));
        assert_eq!((reading.marks, reading.parts), (1, 1));
        assert_eq!(reading.seg, "إلى");

        // The dictionary form is shown with an ordinary alef.
        let reading = &readings(&morph, "استطاع")[0];
        assert_eq!(reading.lexemes, ["ٱِسْتَطاع_1"]);
        assert_eq!((&*reading.lemma, &*reading.key), ("اِسْتَطاع", "استطاع"));

        let word = analyze_token(&morph, "سمكة");
        assert_eq!(word.form.as_deref(), Some("سمكة"));
        assert!(word.lexemes.is_empty() && word.readings.is_empty());
    }

    #[test]
    fn the_parts_of_a_word() {
        let morph = mini();
        for (token, seg, number) in [
            ("كتاب", "كتاب", 1),
            ("والمكتبة", "و + ال + مكتبة", 3),
            ("كتابها", "كتاب + ها", 2),
            ("فسيكتبونها", "ف + س + يكتبون + ها", 4),
        ] {
            let reading = &readings(&morph, token)[0];
            assert_eq!((&*reading.seg, reading.parts), (seg, number));
        }
    }

    #[test]
    fn the_gloss_is_the_one_of_the_dictionary_form() {
        assert_eq!(readings(&mini(), "طلاب")[0].gloss, "student");
        assert_eq!(readings(&mini(), "طلاب")[0].lemma, "طالِب");
    }

    #[test]
    fn lexemes_that_differ_only_in_their_senses_are_one_reading() {
        let morph = mini();
        let [reading] = &readings(&morph, "أمر")[..] else {
            panic!("there is one reading");
        };
        assert_eq!(reading.lexemes, ["أَمْر_1", "أَمْر_2"]);
        assert_eq!(reading.gloss, "matter · order");
        assert_eq!(reading.score, -3.8);

        // At most three glosses, none of them twice, and written for people.
        let sense = |number, gloss| {
            format!("امر\tnoun\tdiac:أَمْر lex:أَمْر_{number} root:#.م.ر pos:noun gloss:{gloss}")
        };
        let senses = [
            sense(3, "order"),
            sense(4, "big_thing;affair_(of_state)"),
            sense(5, "fifth"),
        ];
        let morph = mini_with(&senses.each_ref().map(String::as_str));
        let reading = &readings(&morph, "أمر")[0];
        assert_eq!(reading.lexemes.len(), 5);
        assert_eq!(
            reading.gloss,
            "matter · order · big thing; affair (of state)"
        );
    }

    #[test]
    fn other_lexemes_are_readings_of_their_own() {
        // Three dictionary forms, in the order of their probability.
        let names = ["عِلْم_1", "عَلِم-a_1", "عَلَم_1"].map(|name| [name, "علم"]);
        assert_eq!(found(&mini(), "علم"), names);

        // One dictionary form with two roots, and with two word classes.
        let morph = mini_with(&[
            "علم\tnoun\tdiac:عَلَم lex:عَلَم_2 root:ع.ل.ل pos:noun gloss:x",
            "علم\tnoun\tdiac:عَلَم lex:عَلَم_3 root:ع.ل.م pos:adj gloss:x",
        ]);
        let readings = readings(&morph, "عَلَم");
        let shown: Vec<_> = readings
            .iter()
            .map(|r| (r.lexemes.join(" "), &*r.rootinfo, &*r.pos))
            .collect();
        let expected = [
            ("عَلَم_1", "علم", "noun"),
            ("عَلَم_2", "علل", "noun"),
            ("عَلَم_3", "علم", "adj"),
        ];
        assert_eq!(
            shown,
            expected.map(|(name, root, pos)| (name.to_string(), root, pos))
        );
    }

    #[test]
    fn a_reading_is_respelled_when_all_its_lexemes_are() {
        let head = |number, diac, value| {
            format!(
                "راس\tnoun\tdiac:{diac} lex:رَأْس_{number} root:ر.س.س pos:noun gloss:head \
                 pos_lex_logprob:{value}"
            )
        };
        let [first, second] = [head(1, "رَأْس", "-3.0"), head(2, "راس", "-5.0")];
        let morph = mini_with(&[&first, &second]);
        let [reading] = &readings(&morph, "راس")[..] else {
            panic!("there is one reading");
        };
        assert_eq!(reading.lexemes, ["رَأْس_1", "رَأْس_2"]);
        assert!(!reading.respelled);
        assert_eq!((&*reading.seg, reading.score), ("رأس", -4.5));
        assert!(readings(&mini_with(&[&first]), "راس")[0].respelled);
    }

    #[test]
    fn the_word_classes_in_english() {
        for (pos, english) in [
            ("noun", "noun"),
            ("noun_prop", "proper noun"),
            ("noun_num", "number"),
            ("adj_num", "number"),
            ("noun_quant", "quantifier"),
            ("adj", "adjective"),
            ("adj_comp", "adjective (comparative)"),
            ("adv", "adverb"),
            ("adv_rel", "adverb"),
            ("verb", "verb"),
            ("verb_pseudo", "particle"),
            ("part", "particle"),
            ("part_det", "particle"),
            ("part_focus", "particle"),
            ("part_fut", "particle"),
            ("part_interrog", "particle"),
            ("part_neg", "particle"),
            ("part_restrict", "particle"),
            ("part_verb", "particle"),
            ("part_voc", "particle"),
            ("prep", "preposition"),
            ("conj", "conjunction"),
            ("conj_sub", "conjunction"),
            ("pron", "pronoun"),
            ("pron_dem", "demonstrative"),
            ("pron_rel", "relative pronoun"),
            ("pron_interrog", "question word"),
            ("adv_interrog", "question word"),
            ("pron_exclam", "exclamation"),
            ("interj", "interjection"),
            ("abbrev", "abbreviation"),
            ("something_new", "something_new"),
        ] {
            assert_eq!(label(pos), english);
        }
    }

    #[test]
    fn the_letters_that_are_spelled_in_another_way() {
        for (word, diac, differing) in [
            ("كتب", "كَتَبَ", 0),
            ("كتابا", "كِتاباً", 0),
            ("ٱسم", "اِسْم", 0),
            ("كـتب", "كَتَبَ", 0),
            ("الى", "إِلَى", 1),
            ("الي", "إِلَى", 2),
            // With another number of letters it counts as one.
            ("كتب", "كِتاب", 1),
            ("ابجد", "كِتابها", 1),
        ] {
            let features = format!("diac:{diac}");
            let analysis = Analysis::from_features(&features);
            let candidate = Candidate::new(analysis, &letters(word), None);
            assert_eq!(candidate.differing, differing, "{word} {diac}");
        }
    }

    #[test]
    fn a_word_in_the_spelling_of_quran_print() {
        let morph = mini();
        let form = |token| analyze_token(&morph, token).form.unwrap();
        // Without marks the first form is `الكتب`, which this database has as well. But no analysis
        // of it has the dagger alef, so the second form counts.
        assert_eq!(form("ٱلۡكِتَٰبُ"), "ٱلْكِتَابُ");
        assert_eq!(found(&morph, "ٱلۡكِتَٰبُ"), [["كِتاب_1", "ال + كتاب"]]);
        // Here the database has the dagger alef itself.
        assert_eq!(form("هَٰذَا"), "هَٰذَا");
        assert_eq!(found(&morph, "هَٰذَا"), [["هٰذا_1", "هذا"]]);
        assert_eq!(form("دَاوُۥدَ"), "دَاوُودَ");
        assert_eq!(found(&morph, "دَاوُۥدَ"), [["داوُود_1", "داوود"]]);
        // The second form of this one is unknown, so the first one counts after all.
        assert_eq!(form("ٱلۡكُتُبٰ"), "ٱلْكُتُبٰ");
        assert_eq!(found(&morph, "ٱلۡكُتُبٰ"), [["كِتاب_1", "ال + كتب"]]);
    }

    #[test]
    fn the_form_counts_and_not_the_typed_word() {
        let morph = mini_with(&[
            "اتت\tperfect\tdiac:آتَت lex:آتَى_1 root:#.ت.# pos:verb gloss:gave pos_lex_logprob:-5.0",
            "اتت\tperfect\tdiac:أَتَت lex:أَتَى-i_1 root:#.ت.# pos:verb gloss:came pos_lex_logprob:-3.0",
        ]);
        // The form is `ٱلْكِتَابُ`. Quran print has another sign for the sukun, and a mark for the alef.
        let reading = &readings(&morph, "ٱلۡكِتَٰبُ")[0];
        assert_eq!((reading.marks, reading.respelled), (3, false));
        // Quran print writes `آ` as a hamza and an alef. Who writes `آ` means it, so "she gave" goes
        // before "she came", which is more probable.
        assert_eq!(
            found(&morph, "ءَاتَتۡ"),
            [["آتَى_1", "آتت"], ["أَتَى-i_1", "أتت"]]
        );
        // A command form with a hamza that was typed as a mark on the alef.
        assert_eq!(found(&morph, "ا\u{0654}كتبي"), [["كَتَب-u_1", "أكتبي"]]);
    }

    #[test]
    fn the_second_form_is_only_asked_when_the_first_gives_nothing() {
        let morph = mini_with(&[
            "هاذا\tnoun\tdiac:هاذا lex:هاذا_1 root:NTWS pos:noun gloss:x",
            "هذا\tnoun\tdiac:هَذا lex:هَذا_2 root:NTWS pos:noun gloss:x",
        ]);
        assert_eq!(text::analyzer_input("هَٰذَا"), ["هَٰذَا", "هَاذَا"]);
        // Of the first form only the analysis with the dagger alef is left.
        assert_eq!(found(&morph, "هَٰذَا"), [["هٰذا_1", "هذا"]]);
        assert_eq!(found(&morph, "هاذا"), [["هاذا_1", "هاذا"]]);
        assert_eq!(found(&morph, "هذا").len(), 2);
    }

    #[test]
    fn a_word_with_a_letter_that_the_analyzer_does_not_know() {
        let morph = mini();
        let word = analyze_token(&morph, "ډال");
        assert_eq!(word.form, None);
        assert!(word.lexemes.is_empty() && word.readings.is_empty());
        assert_eq!(to_value(&word).unwrap()["form"], serde_json::Value::Null);
    }

    #[test]
    fn vowel_marks_choose_between_the_readings() {
        let morph = mini();
        let noun = ["كِتاب_1", "كتب"];
        let verb = ["كَتَب-u_1", "كتب"];
        assert_eq!(found(&morph, "كتب"), [noun, verb]);
        assert_eq!(found(&morph, "كُتُب"), [noun]);
        assert_eq!(found(&morph, "كَتَبَ"), [verb]);
        // The verb by its passive stem.
        assert_eq!(found(&morph, "كُتِبَ"), [verb]);
        assert_eq!(kept(&morph, "كُتِبَ"), ["كُتِب"]);
        let marks = |token: &str| readings(&morph, token)[0].marks;
        assert_eq!([marks("كتب"), marks("كُتب"), marks("كُتُب")], [0, 1, 2]);

        // This fits nothing, but each analysis has only one contradiction.
        assert_eq!(kept(&morph, "كُتَب"), ["كُتُب", "كَتَب", "كُتِب"]);
        // Here two of them have two.
        assert_eq!(kept(&morph, "كِتِب"), ["كُتِب"]);
        // The vowel at the end depends on the sentence.
        for vowel in ["َ", "ُ", "ِ", "ْ", "ً", "ٌ", "ٍ"] {
            assert_eq!(kept(&morph, &format!("كتب{vowel}")).len(), 3);
        }

        let value = |token| to_value(readings(&morph, token)).unwrap();
        assert_eq!(value("كتابًا"), value("كتاباً"));
        assert_eq!(found(&morph, "كتابًا"), [["كِتاب_1", "كتابا"]]);
        assert_eq!(found(&morph, "الشَّمْسُ"), [["شَمْس_1", "ال + شمس"]]);
    }

    #[test]
    fn the_shape_of_a_command_form() {
        for (word, expected) in [
            ("اكت", Some(0)),
            ("أكتبي", Some(0)),
            ("إكتبي", Some(0)),
            ("ٱكتبي", Some(0)),
            ("واكت", Some(1)),
            ("فأكتبي", Some(1)),
            ("وإكتبي", Some(1)),
            ("فٱكتبي", Some(1)),
            // Too short.
            ("اك", None),
            ("واك", None),
            ("", None),
            ("و", None),
            // No alef in this place, or an alef with a madda.
            ("كتبي", None),
            ("آكتبي", None),
            ("وآكتبي", None),
            ("باكتبي", None),
            // The first letter is an alef, so the `و` is a letter of the word.
            ("اوكت", Some(0)),
        ] {
            let word: Vec<char> = word.chars().collect();
            assert_eq!(alef_of_command(&word), expected, "{word:?}");
        }
    }

    #[test]
    fn the_analyses_that_a_command_form_is_made_of() {
        const YOU_SIT: &str = "diac:تَجْلِسِي lex:جَلَس-i_1 pos:verb asp:i per:2 vox:a";
        let check = |features: &str, front: &[char], expected| {
            let analysis = Analysis::from_features(features);
            assert_eq!(is_command(&analysis, front), expected, "{features}");
        };
        check(YOU_SIT, &[], true);
        for (feature, other) in [
            ("pos:verb", "pos:noun"),
            ("asp:i", "asp:p"),
            ("asp:i", "asp:c"),
            ("per:2", "per:3"),
            ("vox:a", "vox:p"),
            // The next letter has a vowel, so the command form needs no alef: `تَعَلَّمِي`.
            ("diac:تَجْلِسِي", "diac:تَجَلِّسِي"),
            ("diac:تَجْلِسِي", "diac:تَجلِسِي"),
            ("diac:تَجْلِسِي", "diac:يَجْلِسِي"),
            ("diac:تَجْلِسِي", "diac:تِجْلِسِي"),
            ("diac:تَجْلِسِي", "diac:تَّجْلِسِي"),
        ] {
            assert!(YOU_SIT.contains(feature));
            check(&YOU_SIT.replace(feature, other), &[], false);
        }
        for clitic in ["prc3:>a_ques", "prc1:sa_fut", "prc0:Al_det"] {
            check(&format!("{YOU_SIT} {clitic}"), &[], false);
        }
        for clitic in ["prc3:na", "prc1:na", "prc0:na", "enc0:3ms_dobj"] {
            check(&format!("{YOU_SIT} {clitic}"), &[], true);
        }

        // The analysis has to have the conjunction that the word has.
        let kinds = [
            "0", "na", "wa_conj", "wa_part", "wa_sub", "fa_conj", "fa_conn", "fa_rc", "fa_sub",
        ];
        for (front, diac, right) in [
            (&[][..], "diac:", &kinds[..1]),
            (&['و'], "diac:وَ", &kinds[2..5]),
            (&['ف'], "diac:فَ", &kinds[5..]),
        ] {
            for kind in kinds {
                let features = format!("{} prc2:{kind}", YOU_SIT.replace("diac:", diac));
                check(&features, front, right.contains(&kind));
            }
        }

        // A verb like `أَعْطَى` has its `أَ` in every command form, also before a vowel: `أَقِيمِي`.
        for (diac, lex, expected) in [
            ("تُعْطِي", "أَعْطَى_1", true),
            ("تُقِيمِي", "أَقام_1", true),
            ("تُعَلِّمِي", "عَلَّم_1", false),
            ("تُعْطِي", "أُعْطَى_1", false),
            ("تَأْخُذِي", "أَخَذ-u_1", true),
            ("تَأَخَّرِي", "أَخَذ-u_1", false),
        ] {
            let features = format!("diac:{diac} lex:{lex} pos:verb asp:i per:2 vox:a");
            check(&features, &[], expected);
        }
    }

    #[test]
    fn a_command_form_that_the_database_lacks_is_found() {
        let morph = mini();
        for (token, seg) in [
            ("اكتبي", "اكتبي"),
            ("واكتبي", "و + اكتبي"),
            ("أكتبي", "أكتبي"),
            ("وأكتبي", "و + أكتبي"),
            ("إكتبي", "إكتبي"),
            ("ٱكتبي", "ٱكتبي"),
        ] {
            let word = analyze_token(&morph, token);
            assert_eq!(word.form.as_deref(), Some(token));
            assert!(word.rescued, "{token}");
            let [reading] = &word.readings[..] else {
                panic!("{token} has one reading");
            };
            assert_eq!(reading.lexemes, ["كَتَب-u_1"]);
            assert_eq!(reading.seg, seg);
            assert!(reading.rescued && reading.respelled);
        }
        // An alef with a madda, too few letters, and no alef.
        for token in ["آكتبي", "اك", "كتبي"] {
            let word = analyze_token(&morph, token);
            let is_command = word.readings.iter().any(|reading| reading.rescued);
            assert!(!word.rescued && !is_command, "{token}");
        }

        // The vowel of the alef is not compared with the one of the `ت`.
        let reading = &readings(&morph, "اُكْتُبِي")[0];
        assert_eq!((reading.marks, reading.rescued), (3, true));

        // The alef is a letter that is spelled in another way, and here the last letter is one more.
        let score = |token| readings(&morph, token)[0].score;
        assert_eq!(score("اكتبي"), -4.2 - 1.5);
        assert_eq!(score("اكتبى"), -4.2 - 2.25);

        // `تكتب` is "you write" and "she writes".
        assert_eq!(morph.analyze("تكتب").len(), 2);
        let added = rescue(&morph, "اكتب");
        let added: Vec<_> = added
            .iter()
            .map(|c| (&*c.analysis.diac, c.alef_at))
            .collect();
        assert_eq!(added, [("تَكْتُب", Some(0))]);
        assert_eq!(rescue(&morph, "واكتب")[0].alef_at, Some(1));
    }

    #[test]
    fn a_word_of_the_database_is_no_command_form() {
        // An invented name that is spelled like the command "write!".
        let name = "اكتب\tname\tdiac:اكتَب lex:اكتَب_1 root:NTWS pos:noun_prop gloss:Aktab \
                    pos_lex_logprob:-7.0";
        let morph = mini_with(&[name]);
        for token in ["اكتب", "ٱكتب", "اكـتب", "اكتَب"] {
            let word = analyze_token(&morph, token);
            assert!(!word.rescued, "{token}");
            assert_eq!(found(&morph, token), [["اكتَب_1", "اكتب"]], "{token}");
        }

        // The name with another alef: now the word can be both.
        let name = name.replace("diac:اكتَب lex:اكتَب_1", "diac:أَكتَب lex:أَكتَب_1");
        let morph = mini_with(&[&name]);
        let word = analyze_token(&morph, "اكتب");
        assert!(word.rescued);
        let readings: Vec<_> = word
            .readings
            .iter()
            .map(|r| (&*r.lemma, &*r.seg, r.rescued, r.respelled))
            .collect();
        assert_eq!(
            readings,
            [("كَتَب", "اكتب", true, true), ("أَكتَب", "أكتب", false, true)]
        );
        assert_eq!(found(&morph, "أكتب"), [["أَكتَب_1", "أكتب"]]);
        // The marks fit the name only, so no reading is a command form, but one was added before.
        let word = analyze_token(&morph, "اكتَب");
        assert!(word.rescued);
        assert_eq!(word.readings.len(), 1);
        assert!(!word.readings[0].rescued);
    }

    #[test]
    fn a_reading_is_a_command_form_when_its_first_lexeme_is_one() {
        // An invented second verb "to write" with another vowel in the present tense. Its stem differs
        // from the word in one letter.
        for (value, lexemes, seg, rescued) in [
            ("-1.0", ["كَتَب-i_1", "كَتَب-u_1"], "أكتب", false),
            ("-7.0", ["كَتَب-u_1", "كَتَب-i_1"], "اكتب", true),
        ] {
            let stem = format!(
                "اكتب\tperfect\tdiac:أَكْتَب lex:كَتَب-i_1 root:ك.ت.ب pos:verb gloss:x \
                 pos_lex_logprob:{value}"
            );
            let [reading] = &readings(&mini_with(&[&stem]), "اكتب")[..] else {
                panic!("there is one reading");
            };
            assert_eq!(reading.lexemes, lexemes);
            assert_eq!((&*reading.seg, reading.rescued), (seg, rescued));
        }
    }

    #[test]
    fn the_parts_of_hundred_keep_the_spelling_of_the_sentence() {
        for (form, lex, d3tok, expected) in [
            ("المائة", "مِئَة", "ال+_ماءَة", "ال + مائة"),
            ("وَبِالْمِائَةِ", "مِئَة", "وَ+_بِ+_ال+_ماءَةِ", "و + ب + ال + مائة"),
            ("المائتان", "مِئَة", "ال+_ماءَتانِ", "ال + مائتان"),
            ("ومائته", "مِئَة", "وَ+_ماءَةِ_+هُ", "و + مائة + ه"),
            ("بالمئة", "مِئَة", "بِ+_ال+_مِئَة", "ب + ال + مئة"),
            ("بالماء", "ماء", "بِ+_ال+_ماء", "ب + ال + ماء"),
        ] {
            let features = format!("diac:{form} d3tok:{d3tok} lex:{lex}_1 pos:noun");
            let candidate =
                Candidate::new(Analysis::from_features(&features), &letters(form), None);
            let lexemes = order::rank(form, vec![candidate], &TABLES);
            let result = merged(form, &lexemes);
            assert_eq!(result[0].seg, expected, "{form}");
            assert_eq!(result[0].lemma, lex);
        }
    }

    #[test]
    fn the_parts_have_an_alef_wasla_only_when_the_word_has_one() {
        for (form, d3tok, expected) in [
            ("الاثنين", "ال+_ٱِثْنَيْن", "ال + اثنين"),
            ("ٱلٱثنين", "ال+_ٱِثْنَيْن", "ال + ٱثنين"),
        ] {
            let features = format!("diac:الٱِثْنَيْن d3tok:{d3tok} lex:x_1 pos:adj");
            let candidate =
                Candidate::new(Analysis::from_features(&features), &letters(form), None);
            let lexemes = order::rank(form, vec![candidate], &TABLES);
            assert_eq!(merged(form, &lexemes)[0].seg, expected);
        }
    }

    #[test]
    fn a_command_form_gets_its_alef_back() {
        let seg = |form: &str, features: &str, alef_at| {
            let analysis = Analysis::from_features(features);
            let candidate = Candidate::new(analysis, &letters(form), Some(alef_at));
            let lexemes = order::rank(form, vec![candidate], &TABLES);
            merged(form, &lexemes).remove(0).seg
        };
        // Only the first `ت` of the word itself is the one that took the place of the alef.
        for (form, d3tok, alef_at, expected) in [
            ("اتلوا", "تَتْلُوا", 0, "اتلوا"),
            ("أعطني", "تُعْطِ_+نِي", 0, "أعط + ني"),
            ("وَأَعْطِنِي", "وَ+_تُعْطِ_+نِي", 1, "و + أعط + ني"),
            ("فٱسمع", "فَ+_تَسْمَع", 1, "ف + ٱسمع"),
        ] {
            let diac = d3tok.replace("+_", "").replace("_+", "");
            let features = format!("diac:{diac} d3tok:{d3tok} lex:x_1 pos:verb");
            assert_eq!(seg(form, &features, alef_at), expected);
        }
    }
}
