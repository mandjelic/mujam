// SPDX-License-Identifier: GPL-3.0-or-later

//! The analyzer: every way in which the database can take a word apart into a prefix, a stem and a
//! suffix.
//!
//! It is the analysis loop of CAMeL Tools 1.6.0 (camel_tools/morphology/analyzer.py and utils.py)
//! over `morph.idx`. It gives the same analyses with the same features, and puts them into the order
//! in which CAMeL Tools ranks them. Which of them this program prefers is decided later, in
//! `order.rs`, and not here.

use std::fmt::Write;

use serde_json::Value;

use super::format::{
    B_BW, B_D3TOK, B_DIAC, B_GLOSS, B_LEX, B_LEXFULL, B_LEXGLOSS, B_ROOT, B_ROOTINFO, LOGP, L_LEX,
    L_POS, L_POS_LEX, SMALL, S_FORM_GEN, S_FORM_NUM, S_GEN, S_NUM, S_POS, S_SOURCE,
};
use super::index::{Index, Rec};
use super::is_diac;

/// The characters that a word of the analyzer can have (camel_tools/utils/charsets.py,
/// `AR_CHARSET`). It has the tatweel among the letters.
fn is_ar(c: char) -> bool {
    let is_letter = matches!(
        c,
        '\u{0621}'..='\u{063A}'
            | '\u{0640}'..='\u{064A}'
            | '\u{0671}' // alef wasla
            | '\u{067E}' // peh
            | '\u{0686}' // tcheh
            | '\u{06A4}' // veh
            | '\u{06AF}' // gaf
    );
    is_letter || is_diac(c)
}

/// The word without the vowel marks of the database.
pub(crate) fn dediac(s: &str) -> String {
    s.chars().filter(|&c| !is_diac(c)).collect()
}

/// The spelling under which the database files a word: `ا` for every kind of alef, `ي` for `ى`, `ه`
/// for `ة`, and no tatweel (analyzer.py, `DEFAULT_NORMALIZE_MAP`).
pub(crate) fn normalize(s: &str) -> String {
    let mut normalized = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            'إ' | 'أ' | 'آ' | '\u{0671}' => normalized.push('ا'),
            'ى' => normalized.push('ي'),
            'ة' => normalized.push('ه'),
            '\u{0640}' => {}
            _ => normalized.push(c),
        }
    }
    normalized
}

/// The letters that take over the `ل` of the article before them: `الشمس` is spoken "ash-shams".
pub(crate) const SUN_LETTERS: &str = "تثدذرزسشصضطظلن";

/// Drops the fatha between an alef and a following `ة` or `ت`, and a `+` between alef and fatha with
/// it (utils.py, `_REWRITE_DIAC_RE_3`).
fn drop_fatha_after_alef(s: &[char]) -> Vec<char> {
    let mut out = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        if s[i] == 'ا' {
            let at = if s.get(i + 1) == Some(&'+') {
                i + 2
            } else {
                i + 1
            };
            if s.get(at) == Some(&'\u{064E}') && matches!(s.get(at + 1), Some('ة' | 'ت')) {
                out.push('ا');
                out.push(s[at + 1]);
                i = at + 2;
                continue;
            }
        }
        out.push(s[i]);
        i += 1;
    }
    out
}

/// The spelling with vowel marks, made of the parts of a word with `+` between them (utils.py,
/// `rewrite_diac`: six substitutions, one after the other).
fn rewrite_diac(joined: &str) -> String {
    let joined: Vec<char> = joined.chars().collect();
    // The first two are about the `#` that can stand for the lam of the article: before a sun letter
    // it becomes the shadda of that letter, elsewhere it is dropped.
    let mut assimilated = Vec::with_capacity(joined.len() + 2);
    let mut i = 0;
    while i < joined.len() {
        if joined[i] == '#' {
            i += 1;
            while joined.get(i) == Some(&'+') {
                i += 1;
            }
            if let Some(&letter) = joined.get(i).filter(|c| SUN_LETTERS.contains(**c)) {
                assimilated.push(letter);
                assimilated.push('\u{0651}');
                i += 1;
            }
        } else {
            assimilated.push(joined[i]);
            i += 1;
        }
    }
    // The other four: the fatha after an alef, an ordinary alef for the alef wasla, no `+`, and one
    // shadda where several stand in a row.
    let mut diac = String::new();
    let mut last_is_shadda = false;
    for c in drop_fatha_after_alef(&assimilated) {
        let c = if c == '\u{0671}' { 'ا' } else { c };
        let is_shadda = c == '\u{0651}';
        if c == '+' || (is_shadda && last_is_shadda) {
            continue;
        }
        last_is_shadda = is_shadda;
        diac.push(c);
    }
    diac
}

/// What is left to do for a `d3tok` (utils.py, `rewrite_tok_2`).
fn rewrite_tok_2(s: &str) -> String {
    let s: Vec<char> = s.chars().collect();
    drop_fatha_after_alef(&s).into_iter().collect()
}

/// One way to take a word apart: a prefix, a stem and a suffix that can stand together. The names of
/// the features are those of the database, unless a comment here says something else.
#[derive(Debug)]
pub struct Analysis<'a> {
    /// The word with its vowel marks.
    pub diac: String,
    /// The dictionary form.
    pub lex: &'a str,
    /// The dictionary form with the ending that tells the senses apart: `lex` in the database. With
    /// the word class it names one lexeme.
    pub lexfull: &'a str,
    pub root: &'a str,
    /// From what the root is rebuilt; `rootinfo.rs` says how to read it.
    pub rootinfo: &'a str,
    /// The meanings of prefix, stem and suffix.
    pub gloss: String,
    /// The meaning of the dictionary form.
    pub lexgloss: &'a str,
    pub bw: String,
    /// The word with a `+_` behind each part that is put in front of it, such as an article, and a
    /// `_+` before a pronoun at its end.
    pub d3tok: String,
    /// The values of the features in `format::SMALL`, in that order.
    pub small: [&'a str; SMALL.len()],
    /// The number of letters that belong to the prefix.
    pub prefix_len: usize,
    /// The `diac` of the stem line.
    pub stem: &'a str,
    /// The category of the stem line.
    pub stemcat: &'a str,
    /// The `gloss` of the stem line.
    pub stemgloss: &'a str,
    /// The values of the features in `format::LOGP`, in that order.
    pub logp: [f64; LOGP.len()],
}

/// The parts that are not empty, with `+` between them.
fn join_plus(parts: [&str; 3]) -> String {
    let parts: Vec<&str> = parts.into_iter().filter(|part| !part.is_empty()).collect();
    parts.join("+")
}

/// Puts the features of three lines together (utils.py, `merge_features`, and analyzer.py,
/// `_combined_analyses`). `spelling` is the word without vowel marks.
fn merge<'a>(
    index: &Index<'a>,
    [prefix, stem, suffix]: [Rec<'a>; 3],
    prefix_len: usize,
    spelling: &str,
) -> Analysis<'a> {
    // The stem line has the features. A value of the suffix, and after it one of the prefix, takes
    // the place of the stem's value.
    let says_something = |id: u32| id != 0 && id != u32::from(index.dash);
    let mut small = [0; SMALL.len()];
    for (i, value) in small.iter_mut().enumerate() {
        *value = stem.small(i);
        if *value != 0 {
            for affix in [suffix, prefix] {
                if says_something(affix.small(i).into()) {
                    *value = affix.small(i);
                }
            }
        }
    }
    if small[S_GEN] == index.dash {
        small[S_GEN] = small[S_FORM_GEN];
    }
    if small[S_NUM] == index.dash {
        small[S_NUM] = small[S_FORM_NUM];
    }
    let big = |i: usize| {
        let mut value = stem.big(i);
        if value != 0 {
            for affix in [suffix, prefix] {
                if says_something(affix.big(i)) {
                    value = affix.big(i);
                }
            }
        }
        index.string(value)
    };

    let of = |line: Rec<'a>, i: usize| index.string(line.big(i));
    let joined = |i| join_plus([of(prefix, i), of(stem, i), of(suffix, i)]);
    let diac = rewrite_diac(&joined(B_DIAC));
    // A stem line without a `d3tok` gives its `diac`.
    let stem_tok = match stem.big(B_D3TOK) {
        0 => of(stem, B_DIAC),
        id => index.string(id),
    };
    let d3tok = [of(prefix, B_D3TOK), stem_tok, of(suffix, B_D3TOK)].concat();
    let mut small = small.map(|id| index.string(id.into()));
    // The word is written in another way than the database writes it: `الى` for `إلى`.
    if dediac(&diac) != spelling {
        small[S_SOURCE] = "spvar";
    }
    Analysis {
        diac,
        lex: big(B_LEX),
        lexfull: of(stem, B_LEXFULL),
        root: big(B_ROOT),
        rootinfo: of(stem, B_ROOTINFO),
        gloss: joined(B_GLOSS),
        lexgloss: of(stem, B_LEXGLOSS),
        bw: joined(B_BW),
        d3tok: rewrite_tok_2(&d3tok),
        small,
        prefix_len,
        stem: of(stem, B_DIAC),
        stemcat: index.stem_cat_name(stem.cat()),
        stemgloss: of(stem, B_GLOSS),
        logp: [L_POS, L_LEX, L_POS_LEX].map(|i| stem.logp(i)),
    }
}

/// A word and what the analyzer has made of it.
pub struct WordResult<'a> {
    /// The word without vowel marks.
    pub dediac: String,
    /// The spelling that is looked up.
    pub normalized: String,
    /// `ar` for a word that can be analysed. A word of any other class has no analysis.
    pub class: &'static str,
    /// The most probable analysis comes first.
    pub analyses: Vec<Analysis<'a>>,
}

/// Stands in for the punctuation and the symbols of Unicode, for which the standard library has no
/// table.
fn is_punct(c: char) -> bool {
    c.is_ascii_punctuation()
        || matches!(
            c,
            '\u{00A1}'..='\u{00BF}'
                | '\u{060C}'
                | '\u{061B}'
                | '\u{061F}'
                | '\u{066A}'..='\u{066D}'
                | '\u{06D4}'
                | '\u{2010}'..='\u{205E}'
        )
}

/// The class of a word that is not empty. The questions are asked in the order of analyzer.py.
fn class(word: &str) -> &'static str {
    let is_digit = |c: char| c.is_ascii_digit() || matches!(c, '\u{0660}'..='\u{0669}');
    if word.contains(is_digit) {
        "digit"
    } else if word.chars().all(is_punct) {
        "punc"
    } else if word.contains(is_punct) {
        "has_punc"
    } else if !word.chars().all(is_ar) {
        "foreign"
    } else {
        "ar"
    }
}

/// All analyses of a word that is written in the alphabet of the analyzer (analyzer.py, `analyze`).
pub(super) fn analyze_word<'a>(index: &Index<'a>, word: &str) -> WordResult<'a> {
    let word = word.trim();
    let dediac = dediac(word);
    let mut result = WordResult {
        normalized: normalize(&dediac),
        dediac,
        class: if word.is_empty() {
            "empty"
        } else {
            class(word)
        },
        analyses: Vec::new(),
    };
    if result.class != "ar" {
        return result;
    }
    let normalized: &str = &result.normalized;
    let spelling = result.dediac.replace('\u{0640}', "");
    // Where the letters begin, and the end of the word. Lengths are counted in letters.
    let bounds: Vec<usize> = normalized
        .char_indices()
        .map(|(at, _)| at)
        .chain([normalized.len()])
        .collect();
    let letters = bounds.len() - 1;
    if letters == 0 {
        return result;
    }
    // What the map of the suffixes has said for each start of a suffix, shared by all prefixes.
    let mut suffixes: Vec<Option<Option<u64>>> = vec![None; letters + 1];
    for prefix_len in 0..=index.max_prefix.min(letters - 1) {
        let stem_start = bounds[prefix_len];
        let Some(prefix) = index.prefix.get(&normalized[..stem_start]) else {
            continue;
        };
        let rest = letters - prefix_len;
        for stem_len in rest.saturating_sub(index.max_suffix).max(1)..=rest {
            let suffix_at = prefix_len + stem_len;
            let suffix_start = bounds[suffix_at];
            let suffix = *suffixes[suffix_at]
                .get_or_insert_with(|| index.suffix.get(&normalized[suffix_start..]));
            let Some(suffix) = suffix else {
                continue;
            };
            let Some(stem) = index.stem.get(&normalized[stem_start..suffix_start]) else {
                continue;
            };
            // The lines are combined in the order in which they stand in the database, because equal
            // analyses keep this order in the sort below.
            for prefix in index.entries(prefix) {
                for stem in index.entries(stem) {
                    if !index.ab(prefix.cat(), stem.cat()) {
                        continue;
                    }
                    for suffix in index.entries(suffix) {
                        if index.bc(stem.cat(), suffix.cat())
                            && index.ac(prefix.cat(), suffix.cat())
                        {
                            let lines = [prefix, stem, suffix];
                            result
                                .analyses
                                .push(merge(index, lines, prefix_len, &spelling));
                        }
                    }
                }
            }
        }
    }
    // The order of camel_tools/disambig/common.py (`ScoredAnalysis`) for analyses with equal scores:
    // the more probable lexeme with its word class, the more probable lexeme, the smaller `diac`.
    // A sort can panic without a total order. Adding 0.0 makes -0.0 equal to it.
    let descending = |x: f64, y: f64| (y + 0.0).total_cmp(&(x + 0.0));
    result.analyses.sort_by(|a, b| {
        descending(a.logp[L_POS_LEX], b.logp[L_POS_LEX])
            .then(descending(a.logp[L_LEX], b.logp[L_LEX]))
            .then_with(|| a.diac.cmp(&b.diac))
    });
    result
}

fn field(out: &mut String, name: &str, value: &str) {
    let _ = write!(out, "\"{name}\":{},", Value::from(value));
}

/// Writes a word with all its analyses as one line of JSON.
pub fn write_json(out: &mut String, input: &str, result: &WordResult) {
    out.push('{');
    field(out, "input", input);
    field(out, "dediac", &result.dediac);
    field(out, "normalized", &result.normalized);
    field(out, "class", result.class);
    let _ = write!(out, "\"n_analyses\":{},\"lemmas\":[", result.analyses.len());
    // Every dictionary form once, with the rank of its best analysis.
    let mut lemmas: Vec<(&str, &str, &str)> = Vec::new();
    for (analysis, rank) in result.analyses.iter().zip(1..) {
        let lemma = (analysis.lex, analysis.root, analysis.small[S_POS]);
        if lemmas.contains(&lemma) {
            continue;
        }
        if !lemmas.is_empty() {
            out.push(',');
        }
        lemmas.push(lemma);
        out.push('{');
        field(out, "lex", analysis.lex);
        field(out, "root", analysis.root);
        field(out, "pos", analysis.small[S_POS]);
        field(out, "stemgloss", analysis.stemgloss);
        let _ = write!(
            out,
            "\"best_rank\":{rank},\"pos_lex_logprob\":{}}}",
            analysis.logp[L_POS_LEX]
        );
    }
    out.push_str("],\"analyses\":[");
    for (analysis, rank) in result.analyses.iter().zip(1..) {
        if rank > 1 {
            out.push(',');
        }
        let _ = write!(out, "{{\"rank\":{rank},");
        let strings = [
            ("diac", analysis.diac.as_str()),
            ("lex", analysis.lex),
            ("root", analysis.root),
            ("gloss", &analysis.gloss),
            ("bw", &analysis.bw),
            ("d3tok", &analysis.d3tok),
            ("stem", analysis.stem),
            ("stemcat", analysis.stemcat),
            ("stemgloss", analysis.stemgloss),
        ];
        for (name, value) in strings
            .into_iter()
            .chain(SMALL.into_iter().zip(analysis.small))
        {
            field(out, name, value);
        }
        let numbers = LOGP.iter().zip(analysis.logp);
        let numbers: Vec<String> = numbers
            .map(|(name, value)| format!("\"{name}\":{value}"))
            .collect();
        out.push_str(&numbers.join(","));
        out.push('}');
    }
    out.push_str("]}\n");
}

#[cfg(test)]
impl<'a> Analysis<'a> {
    /// An analysis made by hand, written like a line of the database: `diac:أَمْر lex:أَمْر_1 pos:noun`.
    /// `lex` has the name of the lexeme here. What is not named is as in a word without clitics that
    /// has no number in the database.
    pub(crate) fn from_features(features: &'a str) -> Analysis<'a> {
        let mut analysis = Analysis {
            diac: String::new(),
            lex: "",
            lexfull: "",
            root: "",
            rootinfo: "",
            gloss: String::new(),
            lexgloss: "",
            bw: String::new(),
            d3tok: String::new(),
            small: ["0"; SMALL.len()],
            prefix_len: 0,
            stem: "",
            stemcat: "",
            stemgloss: "",
            logp: [-99.0; LOGP.len()],
        };
        for feature in features.split(' ') {
            let (name, value) = feature.split_once(':').unwrap();
            match name {
                "diac" => analysis.diac = value.to_string(),
                "lex" => {
                    analysis.lexfull = value;
                    analysis.lex = super::build::lemma(value);
                }
                "root" => analysis.root = value,
                "rootinfo" => analysis.rootinfo = value,
                "lexgloss" => analysis.lexgloss = value,
                "d3tok" => analysis.d3tok = value.to_string(),
                "prefix_len" => analysis.prefix_len = value.parse().unwrap(),
                "stemcat" => analysis.stemcat = value,
                "pos_lex_logprob" => analysis.logp[L_POS_LEX] = value.parse().unwrap(),
                _ => {
                    let number = SMALL.iter().position(|&known| known == name);
                    let number = number.unwrap_or_else(|| panic!("no feature is named {name}"));
                    analysis.small[number] = value;
                }
            }
        }
        if analysis.d3tok.is_empty() {
            analysis.d3tok = analysis.diac.clone();
        }
        analysis
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::morph::format::S_PER;
    use crate::morph::Morph;
    use crate::testing::mini_db;

    /// The test database with more lines: each one is put in front of the marker of the section that
    /// follows its own.
    fn mini_db_with(lines: &[(&str, &str)]) -> String {
        let mut database = mini_db();
        for (line, marker) in lines {
            assert!(database.contains(marker), "{marker}");
            database = database.replace(marker, &format!("{line}\n{marker}"));
        }
        database
    }

    /// The spelling with marks, the lexeme and the length of the prefix for each analysis of a word.
    fn analyses<'a>(morph: &'a Morph, word: &str) -> Vec<(String, &'a str, usize)> {
        let analyses = morph.analyze(word).into_iter();
        analyses
            .map(|a| (a.diac, a.lexfull, a.prefix_len))
            .collect()
    }

    fn found(
        diac: &str,
        lexfull: &'static str,
        prefix_len: usize,
    ) -> (String, &'static str, usize) {
        (diac.to_string(), lexfull, prefix_len)
    }

    #[test]
    fn a_word_is_taken_apart_into_prefix_stem_and_suffix() {
        let morph = Morph::compiled(&mini_db());
        assert_eq!(analyses(&morph, "كتاب"), [found("كِتاب", "كِتاب_1", 0)]);
        assert_eq!(
            analyses(&morph, "والمكتبة"),
            [found("وَالمَكْتَبَة", "مَكْتَبَة_1", 3)]
        );
        assert_eq!(analyses(&morph, "كتابها"), [found("كِتابها", "كِتاب_1", 0)]);
        assert_eq!(analyses(&morph, "مكتوب"), []);
        assert_eq!(analyses(&morph, "ها"), []);

        // The longest prefix and the longest suffix of this database.
        let [word] = &morph.analyze("فسيكتبونها")[..] else {
            panic!("there is one analysis");
        };
        assert_eq!(word.diac, "فَسَيَكْتُبُونَها");
        assert_eq!((word.lex, word.lexfull), ("كَتَب", "كَتَب-u_1"));
        assert_eq!((word.root, word.rootinfo), ("ك.ت.ب", "كتب"));
        assert_eq!(word.gloss, "so_+_will_+_he+write+they_+_her");
        assert_eq!(word.lexgloss, "write");
        assert_eq!(
            word.bw,
            "فَ/CONJ+سَ/FUT_PART+يَ/IV3MS+كْتُب/IV+ُونَ/IVSUFF_SUBJ:MP_MOOD:I+ها/IVSUFF_DO:3FS"
        );
        assert_eq!(word.d3tok, "فَ+_سَ+_يَكْتُبُونَ_+ها");
        assert_eq!(word.prefix_len, 3);
        assert_eq!((word.stem, word.stemcat), ("كْتُب", "imperfect"));
        assert_eq!(word.stemgloss, "write");
        assert_eq!(word.logp, [-99.0, -99.0, -4.2]);
        let small: Vec<_> = SMALL.into_iter().zip(word.small).collect();
        assert_eq!(
            small,
            [
                ("pos", "verb"),
                ("prc3", "0"),
                ("prc2", "fa_conj"),
                ("prc1", "sa_fut"),
                ("prc0", "0"),
                ("enc0", "3fs_dobj"),
                ("per", "3"),
                ("asp", "i"),
                ("vox", "a"),
                ("mod", "i"),
                ("gen", "m"),
                ("num", "p"),
                ("stt", "na"),
                ("cas", "na"),
                ("form_gen", "m"),
                ("form_num", "p"),
                ("rat", "n"),
                ("source", "lex"),
            ]
        );
    }

    #[test]
    fn only_lines_that_can_stand_together_are_combined() {
        let morph = Morph::compiled(&mini_db());
        // `كتب` is a plural of "book" and three stems of "to write", but no verb has the article.
        assert_eq!(analyses(&morph, "الكتب"), [found("الكُتُب", "كِتاب_1", 2)]);
        // A noun can have an article, and it can have a pronoun, but not both.
        assert_eq!(analyses(&morph, "الكتابها"), []);
        // With a pronoun the last letter of this noun would be a `ت`.
        assert_eq!(analyses(&morph, "مكتبهها"), []);
    }

    #[test]
    fn a_word_without_prefix_and_suffix_needs_the_lines_of_the_empty_ones() {
        for line in ["\tP-any\t\n", "\tS-none\t\n"] {
            let database = mini_db();
            assert!(database.contains(line));
            let morph = Morph::compiled(&database.replace(line, ""));
            assert_eq!(analyses(&morph, "كتاب"), []);
        }
    }

    #[test]
    fn a_stem_can_be_a_single_letter() {
        let stem = "ق\tperfect\tdiac:قِ lex:وَقَى-i_1 pos:verb";
        let morph = Morph::compiled(&mini_db_with(&[(stem, "###TABLE AB###")]));
        for (word, diac, prefix_len) in [
            ("ق", "قِ", 0),
            ("وق", "وَقِ", 1),
            ("قها", "قِها", 0),
            ("وقها", "وَقِها", 1),
        ] {
            assert_eq!(analyses(&morph, word), [found(diac, "وَقَى-i_1", prefix_len)]);
        }
    }

    #[test]
    fn the_affixes_change_the_features_of_the_stem() {
        let morph = Morph::compiled(&mini_db_with(&[
            ("س\tP-any\tdiac:سَ per:1 asp:p gen:-", "###SUFFIXES###"),
            ("ن\tS-none\tdiac:نَ per:2 mod:s gen:- cas:n", "###STEMS###"),
            (
                "قلم\tnoun\tdiac:قَلَم lex:قَلَم_1 pos:noun per:3 asp:na mod:na gen:m",
                "###TABLE AB###",
            ),
        ]));
        for (word, name, value) in [
            // All three have a value: the one of the prefix counts, then the one of the suffix.
            ("سقلمن", "per", "1"),
            ("قلمن", "per", "2"),
            ("قلم", "per", "3"),
            ("سقلمن", "asp", "p"),
            ("سقلمن", "mod", "s"),
            // A dash is no value.
            ("سقلمن", "gen", "m"),
            // What the stem does not have at all, an affix does not add.
            ("سقلمن", "cas", ""),
        ] {
            let analyses = morph.analyze(word);
            assert_eq!(analyses.len(), 1, "{word}");
            let number = SMALL.iter().position(|&known| known == name).unwrap();
            assert_eq!(analyses[0].small[number], value, "{word} {name}");
        }
    }

    #[test]
    fn the_written_gender_and_number_stand_in_for_missing_ones() {
        // "Soul" is feminine, although the word does not look like it. The plural is invented.
        let stem = "نفس\tnoun\tdiac:نَفْس lex:نَفْس_1 pos:noun gen:f num:s form_gen:m form_num:p";
        let morph = Morph::compiled(&mini_db_with(&[(stem, "###TABLE AB###")]));
        for (word, gender, number) in [
            ("كتاب", "m", "s"),
            ("مكتبة", "f", "s"),
            ("طلاب", "m", "p"),
            ("نفس", "f", "s"),
        ] {
            let small = morph.analyze(word)[0].small;
            assert_eq!((small[S_GEN], small[S_NUM]), (gender, number), "{word}");
        }
    }

    #[test]
    fn a_word_that_the_database_spells_with_other_letters_is_marked() {
        let morph = Morph::compiled(&mini_db());
        for (word, source) in [
            ("المكتبة", "lex"),
            ("المَكتَبَةُ", "lex"),
            ("المـكتبة", "lex"),
            ("المكتبه", "spvar"),
            ("إلى", "lex"),
            ("الى", "spvar"),
            ("إلي", "spvar"),
            // The database has an alef wasla in this stem, but the analyzer gives an ordinary alef.
            ("استطاع", "lex"),
            ("ٱستطاع", "spvar"),
        ] {
            let analyses = morph.analyze(word);
            assert_eq!(analyses.len(), 1, "{word}");
            assert_eq!(analyses[0].small[S_SOURCE], source, "{word}");
        }
    }

    #[test]
    fn the_most_probable_analysis_comes_first() {
        let stem = |diac, lex, pos_lex, lex_only| {
            format!(
                "سمك\tnoun\tdiac:{diac} lex:{lex} pos:noun \
                 pos_lex_logprob:{pos_lex} lex_logprob:{lex_only}"
            )
        };
        let stems = [
            stem("سُمْك", "سُمْك_1", "-4.0", "-1.0"),
            stem("سَمِك", "سَمِك_1", "-3.0", "-3.5"),
            stem("سَمَك", "سَمَك_2", "-3.0", "-3.5"),
            stem("سَمَك", "سَمَك_1", "-3.0", "-3.5"),
            stem("سِمَك", "سِمَك_1", "-3.0", "-2.5"),
        ];
        let marker = "###TABLE AB###";
        let lines: Vec<(&str, &str)> = stems.iter().map(|stem| (stem.as_str(), marker)).collect();
        let morph = Morph::compiled(&mini_db_with(&lines));
        assert_eq!(
            analyses(&morph, "سمك"),
            [
                found("سِمَك", "سِمَك_1", 0),
                // Equal numbers: the smaller spelling is first, and equal ones keep the order of the
                // database.
                found("سَمَك", "سَمَك_2", 0),
                found("سَمَك", "سَمَك_1", 0),
                found("سَمِك", "سَمِك_1", 0),
                found("سُمْك", "سُمْك_1", 0),
            ]
        );
        // Two lines of one prefix.
        let persons = morph.analyze("تكتب").into_iter().map(|a| a.small[S_PER]);
        assert_eq!(persons.collect::<Vec<_>>(), ["2", "3"]);
    }

    #[test]
    fn only_words_in_the_alphabet_of_the_database_are_analysed() {
        let morph = Morph::compiled(&mini_db());
        for (word, class) in [
            ("كتاب", "ar"),
            (" كتاب ", "ar"),
            ("پچڤگـٱ", "ar"),
            ("", "empty"),
            (" ", "empty"),
            ("12", "digit"),
            ("كتاب١", "digit"),
            ("كتاب،1", "digit"),
            ("؟", "punc"),
            ("«…»", "punc"),
            ("كتاب؟", "has_punc"),
            ("book.", "has_punc"),
            ("book", "foreign"),
            ("كتاب book", "foreign"),
            // The Persian kaf and yeh, and a mark that the database does not have.
            ("کتاب", "foreign"),
            ("علی", "foreign"),
            ("كتاب\u{0653}", "foreign"),
        ] {
            let result = morph.analyze_raw(word);
            assert_eq!(result.class, class, "{word:?}");
            assert_eq!(
                !result.analyses.is_empty(),
                word.trim() == "كتاب",
                "{word:?}"
            );
        }
        // Marks alone are no word.
        let result = morph.analyze_raw("\u{064E}");
        assert_eq!((result.class, result.analyses.len()), ("ar", 0));
    }

    #[test]
    fn the_spelling_that_is_looked_up() {
        let morph = Morph::compiled(&mini_db());
        let result = morph.analyze_raw("إِلَى\u{0670}");
        assert_eq!((&*result.dediac, &*result.normalized), ("إلى", "الي"));
        assert_eq!(normalize("أإآٱا ىي ةه ـؤئء"), "ااااا يي هه ؤئء");
        assert_eq!(dediac("كُتَّابٌ هٰذا\u{0653}"), "كتاب هذا\u{0653}");
    }

    #[test]
    fn the_parts_of_a_spelling_are_joined() {
        for (joined, diac) in [
            ("وَ+كِتاب+ها", "وَكِتابها"),
            // The mark of the article before a sun letter, before another letter, and at the end.
            ("ال#+شَمْس", "الش\u{0651}\u{064E}مْس"),
            ("ال#++شَمْس", "الش\u{0651}\u{064E}مْس"),
            ("ال#+قَمَر", "القَمَر"),
            ("ال#", "ال"),
            // The fatha between an alef and `ة` or `ت`.
            ("صَلا+َة", "صَلاة"),
            ("صَلاَتها", "صَلاتها"),
            ("كِتاَب", "كِتاَب"),
            ("كِتا+َب", "كِتاَب"),
            ("ٱِسْم", "اِسْم"),
            // Two shaddas can come together when the `+` between them goes.
            ("كُلّّ", "كُلّ"),
            ("كُلّ+ّ", "كُلّ"),
            ("كُلّ+لّ", "كُلّلّ"),
        ] {
            assert_eq!(rewrite_diac(joined), diac, "{joined}");
        }
        // Of these rules only the one about the fatha is for `d3tok`.
        assert_eq!(rewrite_tok_2("ال+_صَلا+َة_+ها ٱلّّ#+"), "ال+_صَلاة_+ها ٱلّّ#+");
    }

    #[test]
    fn the_fatha_of_an_ending_is_dropped_behind_an_alef() {
        let morph = Morph::compiled(&mini_db_with(&[
            ("ه\tS-none\tdiac:َة d3tok:َة", "###STEMS###"),
            (
                "صلا\tnoun\tdiac:صَلا lex:صَلاة_1 pos:noun d3tok:صَلا",
                "###TABLE AB###",
            ),
        ]));
        let word = &morph.analyze("وصلاة")[0];
        assert_eq!((&*word.diac, &*word.d3tok), ("وَصَلاة", "وَ+_صَلاة"));
    }

    #[test]
    fn a_word_as_a_line_of_json() {
        let morph = Morph::compiled(&mini_db());
        let json = |word: &str| -> Value {
            let mut line = String::new();
            write_json(&mut line, word, &morph.analyze_raw(word));
            assert_eq!(line.find('\n'), Some(line.len() - 1));
            serde_json::from_str(&line).unwrap()
        };
        let word = json("أمر");
        assert_eq!(word["input"], "أمر");
        assert_eq!(word["dediac"], "أمر");
        assert_eq!(word["normalized"], "امر");
        assert_eq!(word["class"], "ar");
        assert_eq!(word["n_analyses"], 2);
        // The two lexemes differ only in the number of their sense.
        let lemma = r##"[{"lex": "أَمْر", "root": "#.م.ر", "pos": "noun", "stemgloss": "matter",
                         "best_rank": 1, "pos_lex_logprob": -3.8}]"##;
        assert_eq!(
            word["lemmas"],
            serde_json::from_str::<Value>(lemma).unwrap()
        );
        assert_eq!(word["analyses"][0]["rank"], 1);
        let second = r##"{"rank": 2, "diac": "أَمْر", "lex": "أَمْر", "root": "#.م.ر",
                          "gloss": "order", "bw": "أَمْر/NOUN", "d3tok": "أَمْر", "stem": "أَمْر",
                          "stemcat": "noun", "stemgloss": "order", "pos": "noun", "prc3": "0",
                          "prc2": "0", "prc1": "0", "prc0": "0", "enc0": "0", "per": "na",
                          "asp": "na", "vox": "na", "mod": "na", "gen": "m", "num": "s",
                          "stt": "i", "cas": "u", "form_gen": "m", "form_num": "s", "rat": "i",
                          "source": "lex", "pos_logprob": -99, "lex_logprob": -99,
                          "pos_lex_logprob": -4.1}"##;
        assert_eq!(
            word["analyses"][1],
            serde_json::from_str::<Value>(second).unwrap()
        );

        let lemmas = json("كتب")["lemmas"].clone();
        assert_eq!(lemmas[0]["lex"], "كِتاب");
        assert_eq!(lemmas[1]["lex"], "كَتَب");
        assert_eq!(lemmas[1]["best_rank"], 2);
        assert_eq!(lemmas.as_array().unwrap().len(), 2);

        let quoted = json("a\"\\");
        assert_eq!(quoted["input"], "a\"\\");
        assert_eq!(quoted["analyses"], Value::Array(Vec::new()));
    }
}
