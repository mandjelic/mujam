// SPDX-License-Identifier: GPL-3.0-or-later

//! The morphology data: what the program knows about Arabic words.
//!
//! `build` compiles the morphology database into `morph.idx`, and `Morph` is the one way in which
//! the rest of the program reads that file.

pub mod analyze;
pub mod build;
mod evidence;
pub(crate) mod format;
mod index;
mod lexgloss;
pub mod overrides;
mod rootinfo;

use std::path::Path;

use fst::Streamer;

use crate::text;
use format::{B_LEX, B_LEXFULL, B_LEXGLOSS, B_ROOTINFO, S_POS};

/// The name of the compiled file in the data folder.
pub const FILE_NAME: &str = "morph.idx";

/// The opened `morph.idx`.
pub struct Morph {
    blob: index::Blob,
}

/// A lexeme of the database: one dictionary form in one of its senses. All strings are as the
/// database writes them, for example with an alef wasla.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lexeme<'a> {
    /// The dictionary form: `كَتَب`.
    pub lemma: &'a str,
    /// The name of the lexeme, which ends in the number of its sense: `كَتَب-u_1`. Some lexemes
    /// differ only in their word class.
    pub lexfull: &'a str,
    /// The word class.
    pub pos: &'a str,
    /// From what the root is rebuilt; `rootinfo.rs` says how to read it.
    pub rootinfo: &'a str,
    /// The meaning in English: `library;bookstore`.
    pub gloss: &'a str,
}

impl Morph {
    /// Opens the file and checks that it was built by this version of the program, that nothing of it
    /// is missing, and that its maps are undamaged.
    pub fn open(path: &Path) -> Result<Morph, String> {
        let blob = index::Blob::open(path).map_err(|error| {
            let path = path.display();
            format!("cannot read {path}: {error}")
        })?;
        blob.index()?.verify()?;
        Ok(Morph { blob })
    }

    fn index(&self) -> index::Index<'_> {
        self.blob.index().expect("`open` has checked the file")
    }

    /// The analyses of a word, the most probable first. The word has to be in the alphabet of the
    /// analyzer (`text::analyzer_input`), or it has none.
    pub fn analyze<'a>(&'a self, word: &str) -> Vec<analyze::Analysis<'a>> {
        self.analyze_raw(word).analyses
    }

    /// The same with what the analyzer has made of the word, for a look at the analyzer itself.
    pub fn analyze_raw(&self, word: &str) -> analyze::WordResult<'_> {
        analyze::analyze_word(&self.index(), word)
    }

    /// Every lexeme once, sorted by dictionary form, word class, root information and gloss.
    pub fn lexemes(&self) -> Vec<Lexeme<'_>> {
        let index = self.index();
        let mut lexemes = Vec::new();
        let mut stems = index.stem.stream();
        while let Some((_, value)) = stems.next() {
            lexemes.extend(index.entries(value).map(|stem| Lexeme {
                lemma: index.string(stem.big(B_LEX)),
                lexfull: index.string(stem.big(B_LEXFULL)),
                pos: index.string(stem.small(S_POS).into()),
                rootinfo: index.string(stem.big(B_ROOTINFO)),
                gloss: index.string(stem.big(B_LEXGLOSS)),
            }));
        }
        // The name comes last, so that equal lexemes stand next to each other.
        lexemes.sort_unstable_by_key(|l| (l.lemma, l.pos, l.rootinfo, l.gloss, l.lexfull));
        lexemes.dedup();
        lexemes
    }
}

#[cfg(any(test, feature = "testing"))]
impl Morph {
    /// Compiles a small database without corrections and opens the result.
    pub fn compiled(database: &str) -> Morph {
        let folder = tempfile::tempdir().expect("a test can write its files");
        let db = folder.path().join("few-lines.db");
        let file = folder.path().join(FILE_NAME);
        std::fs::write(&db, database).expect("a test can write its files");
        build::build(&db, &file, &[], &[]).expect("a test can write its files");
        // The map stays valid when the folder is removed at the end of this function.
        Morph::open(&file).expect("a test can write its files")
    }
}

/// The vowel marks of the database. It has no others, so this is not the rule for the words of a
/// text (`text::is_mark`).
fn is_diac(c: char) -> bool {
    matches!(c, '\u{064B}'..='\u{0652}' | '\u{0670}')
}

/// The string with an ordinary alef in the place of every alef wasla (`ٱ`). The database writes it in
/// its dictionary forms (`ٱِسْم`), and a typed word can have it too, because Quran print writes it.
/// Dictionary forms are compared and shown with an ordinary alef.
pub(crate) fn plain_alef(s: &str) -> String {
    s.replace('\u{0671}', "\u{0627}")
}

/// The key of a dictionary form: no vowel marks, and an ordinary alef. The headwords of the dictionaries
/// are found under it.
pub(crate) fn lemma_key(lemma: &str) -> String {
    text::skeleton(&plain_alef(lemma))
}

#[cfg(test)]
mod tests {
    use super::*;
    use format::{B_DIAC, B_GLOSS, L_LEX, L_POS_LEX, S_GEN};

    /// The lines of the prefixes begin with the empty prefix, and those of the suffixes with the empty
    /// suffix. One gloss has a colon in it, which belongs to the value.
    const DATABASE: &str = "\
###DEFINES###
###DEFAULTS###
###ORDER###
###TOKENIZATIONS###
###STEMBACKOFF###
###PREFIXES###
\tnothing-before\t
و\tand\tdiac:وَ
ال\tthe\tdiac:ال
وال\tthe\tdiac:وَال
###SUFFIXES###
\tnothing-behind\t
ها\ther\tdiac:ها gloss:her
ها\tshe-has\tdiac:ها gloss:it
###STEMS###
دار\tverb\tdiac:دار lex:دار-u_1 pos:verb gen:- gloss:turned lex_logprob:-2.25
دار\tnoun\tdiac:دار lex:دار_1 pos:noun gen:f gloss:house pos_lex_logprob:-1.5
دور\tnoun\tdiac:دُور lex:دار_1 pos:noun gen:- gloss:houses
بيت\tnoun\tdiac:بَيْت lex:بَيْت_1 pos:noun gen:m gloss:home_(also:_verse)
###TABLE AB###
nothing-before noun
nothing-before verb
and noun
and verb
the noun
###TABLE BC###
noun nothing-behind
noun her
verb nothing-behind
verb she-has
###TABLE AC###
nothing-before nothing-behind
nothing-before her
nothing-before she-has
and nothing-behind
and her
and she-has
the nothing-behind
";

    type Records<'a> = Vec<index::Rec<'a>>;

    /// The records of one key.
    fn records<'a>(index: &index::Index<'a>, map: &fst::Map<&[u8]>, key: &str) -> Records<'a> {
        let value = map
            .get(key)
            .unwrap_or_else(|| panic!("{key:?} is not there"));
        index.entries(value).collect()
    }

    #[test]
    fn every_key_leads_to_its_lines() {
        let morph = Morph::compiled(DATABASE);
        let index = morph.index();
        let forms = |map, key| -> Vec<(&str, &str)> {
            let records = records(&index, map, key).into_iter();
            let strings = records.map(|r| [B_DIAC, B_GLOSS].map(|i| index.string(r.big(i))));
            strings.map(|[diac, gloss]| (diac, gloss)).collect()
        };
        // The lines of one key come in the order of the database.
        assert_eq!(forms(&index.prefix, ""), [("", "")]);
        assert_eq!(forms(&index.prefix, "و"), [("وَ", "")]);
        assert_eq!(forms(&index.prefix, "ال"), [("ال", "")]);
        assert_eq!(forms(&index.prefix, "وال"), [("وَال", "")]);
        assert_eq!(index.prefix.len(), 4);
        assert_eq!(forms(&index.suffix, ""), [("", "")]);
        assert_eq!(forms(&index.suffix, "ها"), [("ها", "her"), ("ها", "it")]);
        assert_eq!(index.suffix.len(), 2);
        assert_eq!(
            forms(&index.stem, "دار"),
            [("دار", "turned"), ("دار", "house")]
        );
        assert_eq!(forms(&index.stem, "دور"), [("دُور", "houses")]);
        assert_eq!(forms(&index.stem, "بيت"), [("بَيْت", "home_(also:_verse)")]);
        assert_eq!(index.stem.len(), 3);

        assert_eq!(index.stem.get(""), None);
        assert_eq!(index.stem.get("دا"), None);
        // The longest keys, in characters: `وال` and `ها`.
        assert_eq!((index.max_prefix, index.max_suffix), (3, 2));
    }

    #[test]
    fn a_record_has_the_features_of_its_line() {
        let morph = Morph::compiled(DATABASE);
        let index = morph.index();
        let [verb, noun] = records(&index, &index.stem, "دار")[..] else {
            panic!("two lines have this key");
        };
        assert_eq!(index.string(noun.small(S_POS).into()), "noun");
        assert_eq!(index.string(noun.small(S_GEN).into()), "f");
        assert_eq!(index.string(noun.big(B_LEX)), "دار");
        assert_eq!(index.string(noun.big(B_LEXFULL)), "دار_1");
        assert_eq!(index.string(noun.big(B_LEXGLOSS)), "house");
        assert_eq!(noun.logp(L_POS_LEX), -1.5);
        assert_eq!(index.stem_cat_name(noun.cat()), "noun");

        assert_eq!(index.string(verb.small(S_POS).into()), "verb");
        assert_eq!(verb.small(S_GEN), index.dash);
        assert_eq!(index.string(verb.big(B_LEXFULL)), "دار-u_1");
        assert_eq!(verb.logp(L_LEX), -2.25);
        assert_eq!(index.stem_cat_name(verb.cat()), "verb");

        // What a line does not have.
        assert_eq!(noun.logp(L_LEX), -99.0);
        assert_eq!(index.string(noun.big(B_ROOTINFO)), "");
        let empty_prefix = records(&index, &index.prefix, "")[0];
        assert_eq!(empty_prefix.small(S_POS), 0);
        assert_eq!(empty_prefix.big(B_LEXFULL), 0);
        assert_eq!(index.string(0), "");
        // Numbers that nothing has.
        assert_eq!(index.string(u32::MAX), "");
        assert_eq!(index.stem_cat_name(u16::MAX), "");
    }

    #[test]
    fn the_tables_have_the_pairs_of_the_database_and_no_other() {
        let morph = Morph::compiled(DATABASE);
        let index = morph.index();
        let cats = |map, key| -> Vec<u16> {
            let records = records(&index, map, key);
            records.into_iter().map(index::Rec::cat).collect()
        };
        let prefix = |key| cats(&index.prefix, key)[0];
        let prefixes = [
            ("nothing-before", prefix("")),
            ("and", prefix("و")),
            ("the", prefix("ال")),
        ];
        assert_eq!(prefix("وال"), prefix("ال"));
        let of_ha = cats(&index.suffix, "ها");
        let suffixes = [
            ("nothing-behind", cats(&index.suffix, "")[0]),
            ("her", of_ha[0]),
            ("she-has", of_ha[1]),
        ];
        let of_dar = cats(&index.stem, "دار");
        let stems = [("verb", of_dar[0]), ("noun", of_dar[1])];
        assert_eq!(cats(&index.stem, "بيت"), of_dar[1..]);

        let has = |table: &str, left: &str, right: &str| {
            let (_, lines) = DATABASE
                .split_once(&format!("###TABLE {table}###\n"))
                .unwrap();
            let mut lines = lines.lines().take_while(|line| !line.starts_with('#'));
            lines.any(|line| line == format!("{left} {right}"))
        };
        for (prefix, prefix_cat) in prefixes {
            for (stem, stem_cat) in stems {
                assert_eq!(
                    index.ab(prefix_cat, stem_cat),
                    has("AB", prefix, stem),
                    "{prefix} {stem}"
                );
            }
            for (suffix, suffix_cat) in suffixes {
                assert_eq!(
                    index.ac(prefix_cat, suffix_cat),
                    has("AC", prefix, suffix),
                    "{prefix} {suffix}"
                );
            }
        }
        for (stem, stem_cat) in stems {
            for (suffix, suffix_cat) in suffixes {
                assert_eq!(
                    index.bc(stem_cat, suffix_cat),
                    has("BC", stem, suffix),
                    "{stem} {suffix}"
                );
            }
        }
        // Numbers that no category has. A row has 8 bits here, so column 8 would be in the next row.
        for (prefix_cat, stem_cat) in [(u16::MAX, 0), (0, u16::MAX), (0, 8)] {
            assert!(!index.ab(prefix_cat, stem_cat));
        }
    }

    #[test]
    fn a_lexeme_with_two_lines_is_there_once() {
        let morph = Morph::compiled(DATABASE);
        let lexeme = |lemma, lexfull, pos, gloss| Lexeme {
            lemma,
            lexfull,
            pos,
            rootinfo: "",
            gloss,
        };
        assert_eq!(
            morph.lexemes(),
            [
                lexeme("بَيْت", "بَيْت_1", "noun", "home_(also:_verse)"),
                lexeme("دار", "دار_1", "noun", "house"),
                lexeme("دار", "دار-u_1", "verb", "turned"),
            ]
        );
    }

    #[test]
    fn the_marks_and_the_alef_of_the_database() {
        for c in ['\u{064B}', '\u{064E}', '\u{0651}', '\u{0652}', '\u{0670}'] {
            assert!(is_diac(c), "{c:?}");
        }
        for c in ['ا', '\u{0640}', '\u{0653}', '\u{0671}', 'ي'] {
            assert!(!is_diac(c), "{c:?}");
        }
        assert_eq!(plain_alef("\u{0671}\u{0650}سْم"), "ا\u{0650}سْم");
        assert_eq!(plain_alef("أَب"), "أَب");
    }

    #[test]
    fn the_key_of_a_dictionary_form() {
        assert_eq!(lemma_key("\u{0671}\u{0650}سْم"), "اسم");
        assert_eq!(lemma_key("هٰذا"), "هذا");
        // Every other letter stays as it is.
        assert_eq!(lemma_key("إِلَى"), "إلى");
        assert_eq!(lemma_key("مَكْتَبَة"), "مكتبة");
    }
}
