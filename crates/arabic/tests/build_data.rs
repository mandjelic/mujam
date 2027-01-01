// SPDX-License-Identifier: GPL-3.0-or-later

//! From the text of a morphology database to `morph.idx` and to the lexemes in it.

#![expect(clippy::unwrap_used, reason = "helpers of tests may fail")]

#[path = "../src/testing.rs"]
mod common;

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

use arabic::morph::build::{build, Counts, Report, Table};
use arabic::morph::overrides::{LEMMA_PATCHES, ROOT_OVERRIDES};
use arabic::morph::Morph;
use common::{mini_db, real_data};
use tempfile::TempDir;

/// The lines that begin the sections, in their order.
const MARKERS: [&str; 11] = [
    "###DEFINES###",
    "###DEFAULTS###",
    "###ORDER###",
    "###TOKENIZATIONS###",
    "###STEMBACKOFF###",
    "###PREFIXES###",
    "###SUFFIXES###",
    "###STEMS###",
    "###TABLE AB###",
    "###TABLE BC###",
    "###TABLE AC###",
];

/// A folder with a database, to which the compiled file is added.
struct Folder(TempDir);

impl Folder {
    fn new(database: &str) -> Folder {
        let folder = Folder(TempDir::new().unwrap());
        fs::write(folder.db(), database).unwrap();
        folder
    }

    /// With `mini_db`, already compiled.
    fn compiled() -> Folder {
        let folder = Folder::new(&mini_db());
        folder.build().unwrap();
        folder
    }

    fn db(&self) -> PathBuf {
        self.0.path().join("morphology.db")
    }

    fn index(&self) -> PathBuf {
        self.0.path().join("morph.idx")
    }

    /// Compiles the database without corrections.
    fn build(&self) -> Result<Report, String> {
        build(&self.db(), &self.index(), &[], &[])
    }

    fn open(&self) -> Morph {
        Morph::open(&self.index()).unwrap()
    }

    fn open_error(&self) -> String {
        Morph::open(&self.index()).err().unwrap()
    }

    fn files(&self) -> Vec<String> {
        let mut files: Vec<String> = fs::read_dir(self.0.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        files.sort();
        files
    }
}

/// The lines between the marker of a section and the next marker.
fn section<'a>(database: &'a str, marker: &str) -> Vec<&'a str> {
    let (_, rest) = database.split_once(&format!("{marker}\n")).unwrap();
    rest.lines()
        .take_while(|line| !line.starts_with("###"))
        .collect()
}

fn feature<'a>(line: &'a str, name: &str) -> &'a str {
    let features = line.rsplit('\t').next().unwrap().split(' ');
    let mut pairs = features.filter_map(|feature| feature.split_once(':'));
    pairs.find(|(found, _)| *found == name).unwrap().1
}

#[test]
fn the_counts_are_those_of_the_text() {
    let database = mini_db();
    let folder = Folder::new(&database);
    let Report { counts, warnings } = folder.build().unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");

    let table = |marker| {
        let lines = section(&database, marker);
        let keys = lines.iter().map(|line| line.split('\t').next().unwrap());
        Table {
            entries: lines.len(),
            keys: keys.collect::<BTreeSet<_>>().len(),
        }
    };
    let morph = folder.open();
    let lexemes = morph.lexemes();
    let masked = lexemes.iter().filter(|l| l.rootinfo.contains('|'));
    assert_eq!(
        counts,
        Counts {
            prefixes: table("###PREFIXES###"),
            suffixes: table("###SUFFIXES###"),
            stems: table("###STEMS###"),
            pairs_ab: section(&database, "###TABLE AB###").len(),
            pairs_bc: section(&database, "###TABLE BC###").len(),
            pairs_ac: section(&database, "###TABLE AC###").len(),
            lexemes: lexemes.len(),
            masked_lexemes: masked.count(),
            patched_lines: vec![],
            overridden_lexemes: vec![],
        }
    );
}

#[test]
fn every_lexeme_of_the_text_is_there_once() {
    let database = mini_db();
    let stems = section(&database, "###STEMS###");
    let in_text: BTreeSet<_> = stems
        .iter()
        .map(|stem| (feature(stem, "lex"), feature(stem, "pos")))
        .collect();

    let folder = Folder::compiled();
    let morph = folder.open();
    let lexemes = morph.lexemes();
    let found: BTreeSet<_> = lexemes.iter().map(|l| (l.lexfull, l.pos)).collect();
    assert_eq!(found, in_text);
    assert_eq!(lexemes.len(), in_text.len());
    for lexeme in &lexemes {
        let ending = lexeme.lexfull.strip_prefix(lexeme.lemma).unwrap();
        assert!(ending.starts_with(['_', '-']), "{lexeme:?}");
    }
    assert!(lexemes.is_sorted_by_key(|l| [l.lemma, l.pos, l.rootinfo, l.gloss]));
}

/// `والِدَة` "mother" is filed under `والِد` with the stem `والِد`, which no empty suffix goes with.
#[test]
fn the_gloss_is_not_that_of_a_stem_that_needs_an_ending() {
    let stem = |cat: &str, gloss: &str| {
        format!(
            "والد\t{cat}\tdiac:والِد lex:والِد_1 root:#.ل.د pattern:1ا2ِ3 gloss:{gloss} \
             pos_lex_logprob:-3.9 bw:والِد/NOUN d3tok:والِد pos:noun asp:na vox:na\n"
        )
    };
    let stems = stem("needs-ending", "mother") + &stem("noun", "father");
    let database = mini_db()
        .replace("###TABLE AB###", &format!("{stems}###TABLE AB###"))
        .replace("###TABLE AC###", "needs-ending S-they\n###TABLE AC###");
    let folder = Folder::new(&database);
    folder.build().unwrap();
    let morph = folder.open();
    let lexemes = morph.lexemes();
    let father = lexemes.iter().find(|l| l.lemma == "والِد").unwrap();
    assert_eq!(father.gloss, "father");
}

#[test]
fn the_root_information_and_the_gloss_of_a_lexeme() {
    let folder = Folder::compiled();
    let morph = folder.open();
    let lexemes = morph.lexemes();
    for (lexfull, pos, rootinfo, gloss) in [
        ("قال-u_1", "verb", "ق#ل|WYH", "say"),
        // One masked root, but the verb votes for a ي and the plural of the noun for a و.
        ("باع-i_1", "verb", "ب#ع|YWH", "sell"),
        ("باع_1", "noun", "ب#ع|WYH", "fathom"),
        // The plural stem comes first in the file.
        ("طالِب_1", "noun", "طلب", "student"),
        // Perfect, passive and imperfect come in this order.
        ("كَتَب-u_1", "verb", "كتب", "write"),
        ("أَمْر_1", "noun", "#مر|HWY", "matter"),
        ("أَمْر_2", "noun", "#مر|HWY", "order"),
        // The root `NTWS` stands for "no root".
        ("تِلْفاز_1", "noun", "", "television"),
        // The alef wasla of the database stays.
        ("ٱِسْتَطاع_1", "verb", "ط#ع|WYH", "could"),
        (
            "جاء_1",
            "verb",
            "ج##|WH:1001,YH:1001,HH:1001,WW:0,WY:0,YW:0,YY:0,HW:0,HY:0",
            "came",
        ),
        (
            "إِلَى_1",
            "prep",
            "#ل#|HW:1001,HY:1001,HH:1001,WW:0,WY:0,WH:0,YW:0,YY:0,YH:0",
            "to",
        ),
    ] {
        let found = lexemes
            .iter()
            .find(|l| (l.lexfull, l.pos) == (lexfull, pos));
        let found = found.map(|l| (l.rootinfo, l.gloss));
        assert_eq!(found, Some((rootinfo, gloss)), "{lexfull} {pos}");
    }
}

#[test]
fn a_missing_marker_is_an_error_that_names_it() {
    for marker in MARKERS {
        let folder = Folder::new(&mini_db().replace(&format!("{marker}\n"), ""));
        let error = folder.build().unwrap_err();
        assert!(error.contains(&format!("{marker} is missing")), "{error}");
        assert_eq!(folder.files(), ["morphology.db"]);
    }
}

#[test]
fn an_unknown_or_misplaced_marker_is_an_error() {
    let database = mini_db();
    let swapped = database
        .replace("###PREFIXES###", "###X###")
        .replace("###SUFFIXES###", "###PREFIXES###")
        .replace("###X###", "###SUFFIXES###");
    let error = Folder::new(&swapped).build().unwrap_err();
    let expected = "###PREFIXES### is missing before ###SUFFIXES###";
    assert!(error.contains(expected), "{error}");

    let error = Folder::new(&(database + "###MORE###\n")).build();
    let error = error.unwrap_err();
    assert!(error.contains("there is no section ###MORE###"), "{error}");
}

#[test]
fn an_empty_section_is_an_error() {
    let database = mini_db();
    for marker in &MARKERS[5..] {
        let lines = section(&database, marker).join("\n");
        let folder = Folder::new(&database.replace(&format!("{lines}\n"), ""));
        let error = folder.build().unwrap_err();
        let expected = format!("the section {marker} is empty");
        assert!(error.contains(&expected), "{error}");
    }
}

#[test]
fn a_line_that_cannot_be_read_is_an_error_with_its_number() {
    let database = mini_db();
    for (right, wrong, message) in [
        ("\tP-any\t\n", "\tP-any\n", "three fields"),
        ("\tS-none\t\n", "\tS-none\t\t\n", "three fields"),
        ("كتاب\tnoun\t", "كتاب noun\t", "three fields"),
        ("P-any noun\n", "P-any\n", "two categories"),
        ("noun S-none\n", "noun S-none S-none\n", "two categories"),
        (" gloss:book ", " book ", "\"book\""),
        (" lex:كِتاب_1 ", " ", "no lex"),
        ("logprob:-3.9 ", "logprob:high ", "\"high\""),
    ] {
        let (before, _) = database.split_once(right).unwrap();
        let line = before.matches('\n').count() + 1;
        let folder = Folder::new(&database.replacen(right, wrong, 1));
        let error = folder.build().unwrap_err();
        let place = format!("{}, line {line}: ", folder.db().display());
        assert!(error.starts_with(&place), "{place}\n{error}");
        assert!(error.contains(message), "{error}");
    }
}

#[test]
fn what_does_not_fit_into_the_file_is_an_error() {
    let database = mini_db();
    let with_prefixes = |lines: &dyn Fn(usize) -> String, number| {
        let lines: String = (0..number).map(lines).collect();
        let marker = "###SUFFIXES###";
        Folder::new(&database.replace(marker, &format!("{lines}{marker}"))).build()
    };
    let same_key = |_| "x\tP-any\tdiac:x\n".to_string();
    assert!(with_prefixes(&same_key, 255).is_ok());
    let error = with_prefixes(&same_key, 256).unwrap_err();
    assert!(error.contains("the key x has 256 lines"), "{error}");

    let values = |i| format!("x{i}\tP-any\trat:{i}\n");
    let error = with_prefixes(&values, 256).unwrap_err();
    assert!(error.contains("one-byte features"), "{error}");

    let categories = |i| format!("x{i}\tP-{i}\tdiac:x\n");
    let error = with_prefixes(&categories, 65536).unwrap_err();
    assert!(error.contains("categories"), "{error}");
}

#[test]
fn the_corrections_are_applied() {
    // The marks of `إِنَّ` and `أَنَّ` are typed here with the vowel before the shadda; the database has
    // them the other way round.
    let patches = [
        (
            "إِن\u{064E}\u{0651}_1",
            "verb_pseudo",
            "أَن\u{064E}\u{0651}_2",
        ),
        ("طالِب_1", "noun", "طُل\u{0651}اب_1"),
        ("كِتاب_1", "verb", "كاتِب_1"),
    ];
    let overrides = [
        ("اِسْتَطاع", "verb", "طوع"),
        ("أَمْر", "noun", "أمر"),
        ("أَن\u{064E}\u{0651}", "verb_pseudo", "أنن"),
        ("باع", "noun", "بوع"),
        ("قال", "noun", "قيل"),
    ];
    let folder = Folder::new(&mini_db());
    let Report { counts, warnings } =
        build(&folder.db(), &folder.index(), &patches, &overrides).unwrap();
    assert_eq!(counts.patched_lines, [1, 2, 0]);
    assert_eq!(counts.overridden_lexemes, [1, 2, 1, 1, 0]);
    // Only the entries with a word class that the lexeme does not have fit nothing.
    assert_eq!(warnings.len(), 2, "{warnings:?}");
    assert!(warnings[0].contains("كِتاب_1 (verb)"), "{warnings:?}");
    assert!(warnings[1].contains("قال (noun)"), "{warnings:?}");

    let morph = folder.open();
    let lexemes = morph.lexemes();
    let find = |lexfull| {
        let mut found = lexemes.iter().filter(|l| l.lexfull == lexfull);
        let lexeme = found.next().map(|l| (l.lemma, l.rootinfo, l.gloss));
        assert!(found.next().is_none(), "{lexfull}");
        lexeme
    };
    assert_eq!(find("إِن\u{0651}\u{064E}_1"), None);
    let renamed = ("أَن\u{0651}\u{064E}", "#نن|H", "indeed");
    assert_eq!(find("أَن\u{0651}\u{064E}_2"), Some(renamed));
    // The names are corrected first, so the plural stem now is the dictionary form.
    assert_eq!(find("طالِب_1"), None);
    assert_eq!(
        find("طُل\u{0651}اب_1"),
        Some(("طُل\u{0651}اب", "طلب", "students"))
    );
    assert_eq!(find("كِتاب_1"), Some(("كِتاب", "كتب", "book")));
    // The root of a lexeme is found by its dictionary form, with an ordinary alef for the wasla.
    assert_eq!(find("ٱِسْتَطاع_1"), Some(("ٱِسْتَطاع", "ط#ع|W", "could")));
    assert_eq!(find("أَمْر_1"), Some(("أَمْر", "#مر|H", "matter")));
    assert_eq!(find("أَمْر_2"), Some(("أَمْر", "#مر|H", "order")));
    assert_eq!(find("باع_1"), Some(("باع", "ب#ع|W", "fathom")));
    assert_eq!(find("باع-i_1"), Some(("باع", "ب#ع|YWH", "sell")));
    assert_eq!(find("قال-u_1"), Some(("قال", "ق#ل|WYH", "say")));
}

#[test]
fn the_order_of_the_marks_does_not_matter_for_a_correction() {
    let shadda_first = ["إِن\u{0651}\u{064E}", "أَن\u{0651}\u{064E}"];
    let vowel_first = ["إِن\u{064E}\u{0651}", "أَن\u{064E}\u{0651}"];
    for (in_database, in_table) in [(shadda_first, vowel_first), (vowel_first, shadda_first)] {
        let mut text = mini_db();
        for (old, new) in shadda_first.into_iter().zip(in_database) {
            text = text.replace(&format!("lex:{old}_1 "), &format!("lex:{new}_1 "));
        }
        let folder = Folder::new(&text);
        let [renamed, known_root] = in_table;
        let patches = [(&*format!("{renamed}_1"), "verb_pseudo", "إِنْ_1")];
        let overrides = [(known_root, "conj_sub", "أنن")];
        let report = build(&folder.db(), &folder.index(), &patches, &overrides);
        let counts = report.unwrap().counts;
        assert_eq!(counts.patched_lines, [1], "{in_table:?}");
        assert_eq!(counts.overridden_lexemes, [1], "{in_table:?}");
    }
}

#[test]
fn two_builds_give_the_same_file() {
    let (one, other) = (Folder::compiled(), Folder::compiled());
    let file = fs::read(one.index()).unwrap();
    assert!(file == fs::read(other.index()).unwrap());
}

#[test]
fn a_missing_folder_is_made() {
    let folder = Folder::new(&mini_db());
    let index = folder.0.path().join("data/mujam/morph.idx");
    build(&folder.db(), &index, &[], &[]).unwrap();
    assert!(Morph::open(&index).is_ok());
}

#[test]
fn a_failed_build_leaves_the_old_file_and_nothing_else() {
    let folder = Folder::compiled();
    let old = fs::read(folder.index()).unwrap();
    fs::write(folder.db(), "###DEFINES###\n").unwrap();
    folder.build().unwrap_err();
    assert!(old == fs::read(folder.index()).unwrap());
    assert_eq!(folder.files(), ["morph.idx", "morphology.db"]);

    // The file is written completely, but it cannot take the place of a folder.
    let folder = Folder::new(&mini_db());
    fs::create_dir(folder.index()).unwrap();
    let error = folder.build().unwrap_err();
    let index = folder.index();
    let expected = format!("cannot write {}: ", index.display());
    assert!(error.starts_with(&expected), "{error}");
    assert_eq!(folder.files(), ["morph.idx", "morphology.db"]);

    fs::remove_file(folder.db()).unwrap();
    let error = folder.build().unwrap_err();
    let expected = format!("cannot read {}: ", folder.db().display());
    assert!(error.starts_with(&expected), "{error}");
}

#[test]
fn a_file_that_is_open_does_not_change_when_it_is_built_again() {
    let folder = Folder::compiled();
    let gloss = |morph: &Morph| {
        let lexemes = morph.lexemes();
        let book = lexemes.iter().find(|l| l.lexfull == "كِتاب_1");
        book.unwrap().gloss.to_string()
    };
    let open = folder.open();
    fs::write(folder.db(), mini_db().replace("gloss:book ", "gloss:work ")).unwrap();
    folder.build().unwrap();
    assert_eq!(gloss(&open), "book");
    assert_eq!(gloss(&folder.open()), "work");
}

#[test]
fn a_file_of_another_version_is_refused() {
    let folder = Folder::compiled();
    let file = fs::read(folder.index()).unwrap();
    let records = file.windows(8).position(|bytes| bytes == b"MUJMREC1");
    let version = records.unwrap() + 8;
    assert_eq!(file[version..version + 4], 4u32.to_le_bytes());
    for (at, other) in [
        (0, &b"GDARALL2"[..]),
        (records.unwrap(), b"GDARMOR2"),
        (version, &2u32.to_le_bytes()),
        (version, &3u32.to_le_bytes()),
        (version, &5u32.to_le_bytes()),
        // The size of a record.
        (version + 4, &68u32.to_le_bytes()),
    ] {
        let mut changed = file.clone();
        changed[at..at + other.len()].copy_from_slice(other);
        fs::write(folder.index(), changed).unwrap();
        assert_eq!(
            folder.open_error(),
            "the Arabic database was prepared by another version of Mujam and has to be set up again"
        );
    }
}

#[test]
fn a_damaged_file_is_refused() {
    const MESSAGE: &str = "the Arabic database is damaged and has to be set up again";
    let folder = Folder::compiled();
    let file = fs::read(folder.index()).unwrap();
    let records = file.windows(8).position(|bytes| bytes == b"MUJMREC1");
    let records = records.unwrap();
    for (at, other) in [
        // The length of the first part.
        (8, [0xFF; 8]),
        (8, [0; 8]),
        // The start of the first part, the map of the prefixes.
        (40, [0xFF; 8]),
        // The number of records, then where the first section begins.
        (records + 16, [0xFF; 8]),
        (records + 48, [0xFF; 8]),
    ] {
        let mut changed = file.clone();
        changed[at..at + 8].copy_from_slice(&other);
        fs::write(folder.index(), changed).unwrap();
        assert_eq!(folder.open_error(), MESSAGE, "at {at}");
    }
    // One wrong bit in any byte of the three maps. They stand between their lengths and the records.
    let mut start = 40;
    for field in [8, 16, 24] {
        let length = u64::from_le_bytes(file[field..field + 8].try_into().unwrap()) as usize;
        for at in start..start + length {
            let mut changed = file.clone();
            changed[at] ^= 1;
            fs::write(folder.index(), changed).unwrap();
            assert_eq!(folder.open_error(), MESSAGE, "at {at}");
        }
        start = (start + length).next_multiple_of(8);
    }
    assert_eq!(start, records);
    let longer = [&file[..], &[0; 8]].concat();
    fs::write(folder.index(), longer).unwrap();
    assert_eq!(folder.open_error(), MESSAGE);
    // A copy that was interrupted, at every possible place.
    let index = fs::OpenOptions::new().write(true).open(folder.index());
    let index = index.unwrap();
    for length in (0..file.len()).rev() {
        index.set_len(length as u64).unwrap();
        assert_eq!(folder.open_error(), MESSAGE, "length {length}");
    }
}

#[test]
fn a_missing_file_is_an_error_that_says_what_to_do() {
    let folder = Folder::new("");
    let error = folder.open_error();
    let expected = format!("cannot read {}: ", folder.index().display());
    assert!(error.starts_with(&expected), "{error}");
}

/// Some lexemes of the real database: dictionary form with an ordinary alef for the wasla, word
/// class, root information, and the gloss or nothing. `…` stands for the rest of a long line.
const REAL_LEXEMES: &[(&str, &str, &str, &str)] = &[
    // The feminine is filed under the same name, with a stem that is spelled alike.
    ("والِد", "noun", "#لد|WYH", "father"),
    ("جَدّ", "noun", "جدد", "grandfather"),
    ("أَسَد", "noun", "#سد|HWY", "lion"),
    ("مُمَثِّل", "noun", "مثل", "actor"),
    ("كِتاب", "noun", "كتب", "book"),
    ("طالِب", "noun", "طلب", "student"),
    ("مَكْتَبَة", "noun", "كتب", "library;bookstore"),
    ("تَرْجَم", "verb", "ترجم", ""),
    ("قال", "verb", "ق#ل|WYH", "say"),
    ("باع", "verb", "ب#ع|YWH", ""),
    ("باع", "noun", "ب#ع|WYH", ""),
    ("نام", "verb", "ن#م|WHY", ""),
    ("دَعا", "verb", "دع#|WYH", ""),
    ("رَمَى", "verb", "رم#|YWH", ""),
    ("أَكَل", "verb", "#كل|HWY", ""),
    ("سَأَل", "verb", "س#ل|HYW", ""),
    ("قَرَأ", "verb", "قر#|HYW", ""),
    ("وَقَف", "verb", "#قف|WYH", ""),
    ("آمَن", "verb", "#من|HYW", ""),
    ("مُؤْمِن", "noun", "#من|H", "believer"),
    ("مُؤْمِن", "noun", "#من|H", "believer_(Muslim)"),
    ("مُؤَمَّن", "noun", "#من|H", "guaranteed;insured"),
    ("مُؤَمِّن", "noun", "#من|H", "guarantor;insurer"),
    ("يَمَن", "noun_prop", "#من|YHW", "Yemen"),
    ("مُسْتَشْفَى", "noun", "شف#|YWH", ""),
    ("جاء", "verb", "ج##|YH:…", ""),
    ("شَيْء", "noun", "ش##|YH:…", ""),
    ("مِيزان", "noun", "#زن|WYH", ""),
    ("اِسْتَطاع", "verb", "ط#ع|WYH", ""),
    ("أَقام", "verb", "ق#م|WYH", ""),
    ("بِنْزِين", "noun", "", ""),
    ("حائِط", "noun", "ح#ط|YWH", ""),
    ("شاة", "noun", "ش#ه|WYH", ""),
    ("نِساء", "noun", "نس#|YHW", ""),
    ("أَناخ", "verb", "ن#خ|HWY", ""),
    ("يائِس", "adj", "##س|YH:1017,HH:1017,WH:1008,…", ""),
    ("وِئام", "noun", "##م|HW:1019,HH:1019,HY:1015,…", ""),
    ("ماء", "noun", "م#ه|W", ""),
    ("أَب", "noun", "#ب#|HW:1", ""),
    ("رَأَى", "verb", "ر##|HY:1", ""),
    ("حَبّ", "verb", "حبب", "love;like;want"),
    ("اِنْبَغَى", "verb", "بغ#|Y", ""),
    ("لَيْسَ", "verb", "ل#س|Y", ""),
    ("حارّ", "noun", "حرر", "hot;fervent"),
    ("حادّ", "noun", "حدد", "sharp;intense"),
    ("أَمَرّ", "noun", "مرر", "more;most_bitter"),
    ("أَحَدّ", "noun", "حدد", "sharper"),
    ("أَجَلّ", "noun", "جلل", "greater;more_splendid"),
    ("مَصْرِف", "noun", "صرف", "bank"),
    ("مَحار", "noun", "ح#ر|W", "oysters;shellfish;mother-of-pearl"),
    ("تُراث", "noun", "#رث|W", "heritage;inheritance"),
    ("اِسْتَماح", "verb", "م#ح|Y", "request"),
    ("طَوِيلاً", "adv", "ط#ل|W", ""),
    ("يَمِيناً", "adv", "#من|Y", ""),
    ("تَقْرِيباً", "adv", "قرب", ""),
];

#[test]
fn the_real_database() {
    let database = real_data().map(|folder| folder.join("src/morphology.db"));
    let Some(database) = database.filter(|file| file.exists()) else {
        println!("skipped: no morphology data");
        return;
    };
    let folder = Folder(TempDir::new().unwrap());
    let Report { counts, warnings } =
        build(&database, &folder.index(), LEMMA_PATCHES, ROOT_OVERRIDES).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    let table = |entries, keys| Table { entries, keys };
    assert_eq!(
        counts,
        Counts {
            prefixes: table(452, 60),
            suffixes: table(828, 193),
            stems: table(72_735, 37_302),
            pairs_ab: 1_648,
            pairs_bc: 1_285,
            pairs_ac: 598,
            lexemes: 39_819,
            masked_lexemes: 10_881,
            patched_lines: vec![9, 7, 4, 2, 1, 1],
            // `مُؤْمِن` and `مِئَة` each name two lexemes.
            overridden_lexemes: vec![
                1, 1, 1, 1, 2, 1, 1, 1, 1, 2, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1,
                1,
            ],
        }
    );

    let morph = folder.open();
    let lexemes = morph.lexemes();
    assert_eq!(lexemes.len(), 39_819);
    for (lemma, pos, rootinfo, gloss) in REAL_LEXEMES {
        let found = lexemes.iter().any(|l| {
            l.lemma.replace('ٱ', "ا") == *lemma
                && l.pos == *pos
                && match rootinfo.strip_suffix('…') {
                    Some(start) => l.rootinfo.starts_with(start),
                    None => l.rootinfo == *rootinfo,
                }
                && (gloss.is_empty() || l.gloss == *gloss)
        });
        assert!(found, "{lemma} {pos} {rootinfo} {gloss}");
    }
}
