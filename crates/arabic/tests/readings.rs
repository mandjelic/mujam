// SPDX-License-Identifier: GPL-3.0-or-later

//! The readings of real words with the real morphology database.

#![expect(
    clippy::unwrap_used,
    clippy::print_stdout,
    reason = "helpers of tests may fail"
)]

#[path = "../src/testing.rs"]
mod common;

use std::fs;
use std::path::Path;

use arabic::morph::overrides::db_mark_order;
use arabic::morph::Morph;
use arabic::order::{check_tables, table_keys};
use arabic::readings::{analyze_token, AnalyzedToken};
use common::real_data;

/// The compiled database of the person who runs the tests, if they have one.
fn real_morph() -> Option<Morph> {
    let index = real_data().map(|folder| folder.join("morph.idx"));
    let Some(index) = index.filter(|file| file.exists()) else {
        println!("skipped: no morphology data");
        return None;
    };
    Some(Morph::open(&index).unwrap())
}

/// The lexemes of a word in their order, each as its name and its word class.
fn lexemes(word: &AnalyzedToken) -> Vec<String> {
    let name = |lexfull, pos| db_mark_order(&format!("{lexfull}|{pos}"));
    let lexemes = word.lexemes.iter();
    lexemes.map(|l| name(l.lexfull, l.pos)).collect()
}

#[test]
fn the_tables_of_the_order_fit_the_database() {
    let Some(morph) = real_morph() else { return };
    assert_eq!(check_tables(&morph, &table_keys()), [""; 0]);
}

#[test]
fn the_plural_khawadim_keeps_its_affixes_and_looks_up_khadim() {
    let Some(morph) = real_morph() else { return };
    for (word, parts) in [
        ("خوادم", "خوادم"),
        ("الخَوَادِمِ", "ال + خوادم"),
        ("وبخوادمنا", "و + ب + خوادم + نا"),
        ("خُدّام", "خدام"),
    ] {
        let analysis = analyze_token(&morph, word);
        let first = analysis.readings.first().expect(word);
        assert_eq!((&*first.lemma, &*first.rootinfo), ("خادِم", "خدم"), "{word}");
        assert_eq!(first.seg, parts, "{word}");
        assert_eq!(
            first.gloss.contains("server"),
            parts.contains("خوادم"),
            "{word}"
        );
        assert!(first.gloss.contains("servant"), "{word}");
    }
}

#[test]
fn adjectives_that_the_database_lacks_are_made_of_their_nouns() {
    let Some(morph) = real_morph() else { return };
    for (word, lemma, base) in [
        ("التكليفية", "تَكْلِيفِيّ", "تَكْلِيف"),
        ("التَّكْلِيفِيَّةُ", "تَكْلِيفِيّ", "تَكْلِيف"),
        ("للتكليفيين", "تَكْلِيفِيّ", "تَكْلِيف"),
        ("التشاركية", "تَشارُكِيّ", "تَشارُك"),
        ("الهوياتية", "هُوِيّاتِيّ", "هُوِيَّة"),
    ] {
        let readings = analyze_token(&morph, word).readings;
        let first = readings.first().expect(word);
        assert_eq!((&*first.lemma, &*first.pos), (lemma, "adj"), "{word}");
        let noun = &readings.last().unwrap().lemma;
        assert_eq!(*noun, db_mark_order(base), "{word}");
    }
    // The database has this one itself, and here the `ي` can be "my".
    for (word, lemma) in [("الثقافية", "ثَقافِيّ"), ("تكليفي", "تَكْلِيف")]
    {
        let readings = analyze_token(&morph, word).readings;
        assert_eq!(readings[0].lemma, lemma, "{word}");
        assert!(!readings[0].label.contains("from"), "{word}");
    }
}

#[test]
fn the_expected_readings_come_first() {
    let Some(morph) = real_morph() else { return };
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/order");
    // For how many forms the expected reading is the first one or among the first three, and the
    // number of forms.
    for (file, expected) in [
        ("expected-first.tsv", [397, 397, 400]),
        ("expected-held.tsv", [99, 101, 110]),
        ("expected-clitic.tsv", [76, 78, 78]),
        ("vocalised.tsv", [80, 80, 80]),
    ] {
        let mut counts = [0; 3];
        let mut not_first = Vec::new();
        let list = fs::read_to_string(folder.join(file)).unwrap();
        for line in list.lines().filter(|line| !line.starts_with('#')) {
            let mut fields = line.split('\t');
            let (form, right) = (fields.next().unwrap(), fields.next().unwrap());
            let right: Vec<String> = right.split(" ; ").map(db_mark_order).collect();
            let found = lexemes(&analyze_token(&morph, form));
            let place = found.iter().position(|lexeme| right.contains(lexeme));
            counts[0] += usize::from(place == Some(0));
            counts[1] += usize::from(place.is_some_and(|place| place < 3));
            counts[2] += 1;
            if place != Some(0) {
                not_first.push(form);
            }
        }
        assert_eq!(counts, expected, "{file}, not first: {not_first:?}");
    }
}

#[test]
fn the_first_readings_of_some_words() {
    let Some(morph) = real_morph() else { return };
    // The first lexemes of a word, and the parts of its first reading.
    for (token, first, seg) in [
        ("والمكتبة", &["مَكْتَبَة_1|noun"][..], "و + ال + مكتبة"),
        (
            "وبالكتاب",
            &["كِتاب_1|noun", "كاتِب_1|noun", "كُتّاب_1|noun"],
            "و + ب + ال + كتاب",
        ),
        ("فسيكتبونها", &["كَتَب-u_1|verb"], "ف + س + يكتبون + ها"),
        ("الطلاب", &["طالِب_1|noun"], "ال + طلاب"),
        ("ذهب", &["ذَهَب-a_1|verb", "ذَهَب_1|noun"], "ذهب"),
        ("إلى", &["إِلَى_1|prep"], "إلى"),
        // `كُرَة` would be first without the cost of the `ف` in front of it.
        ("فكرة", &["فِكْرَة_1|noun", "كُرَة_1|noun"], "فكرة"),
        // These words need the tables of `order_tables.rs`.
        ("كل", &["كُلّ_1|noun"], "كل"),
        ("ترى", &["رَأَى-a_1|verb", "ياتُرَى_1|adv"], "ترى"),
        (
            "رب",
            &["رَبّ_1|noun", "رَبّ_2|noun", "رُبّ_1|noun", "رُبَّ_1|part"],
            "رب",
        ),
        ("نفسي", &["نَفْس_1|noun"], "نفس + ي"),
        // Typed with the yeh of a Persian keyboard.
        ("نفسی", &["نَفْس_1|noun"], "نفس + ي"),
        ("ٱثنين", &["ٱِثْنانِ_1|adj"], "ٱثنين"),
        ("إن", &["إِنَّ_1|verb_pseudo"], "إن"),
        ("ان", &["أَنَّ_1|conj_sub"], "أن"),
        // Not `أَوَّل`, which would be spelled with an `ي`.
        ("الأولى", &["أُولَى_1|adj"], "ال + أولى"),
        // A function word before a verb that is more probable.
        ("قبل", &["قَبْلَ_1|prep"], "قبل"),
        // Marks that the database never writes: before an alef, and after the article.
        ("كَان", &["كان_1|verb"], "كان"),
        ("ٱلْبَابَ", &["باب_1|noun"], "ال + باب"),
        ("السّنة", &["سَنَة_1|noun"], "ال + سنة"),
        ("ٱلۡكِتَٰبُ", &["كِتاب_1|noun"], "ال + كتاب"),
        // Command forms.
        ("اجلسي", &["جَلَس-i_1|verb", "أَجْلَس_1|verb"], "اجلسي"),
        ("أعطني", &["أَعْطَى_1|verb"], "أعط + ني"),
        ("وأعطني", &["أَعْطَى_1|verb"], "و + أعط + ني"),
        ("اذهبوا", &["ذَهَب-a_1|verb", "أَذْهَب_1|verb"], "اذهبوا"),
        ("اِذْهَبُوا", &["ذَهَب-a_1|verb"], "اذهبوا"),
        ("ٱعۡبُدُواْ", &["عَبَد-u_1|verb"], "ٱعبدوا"),
    ] {
        let word = analyze_token(&morph, token);
        let found = lexemes(&word);
        let first: Vec<String> = first.iter().map(|name| db_mark_order(name)).collect();
        assert!(found.starts_with(&first), "{token}: {found:?}");
        assert_eq!(word.readings[0].seg, seg, "{token}");
    }
}

#[test]
fn words_with_marks_that_leave_one_reading() {
    let Some(morph) = real_morph() else { return };
    for (token, only, marks) in [
        ("كُتُب", "كِتاب_1|noun", 2),
        ("كَتَبَ", "كَتَب-u_1|verb", 3),
        // The alef wasla counts as an alef, so this is no command form.
        ("ٱلَّذِي", "الَّذِي_1|pron_rel", 3),
    ] {
        let word = analyze_token(&morph, token);
        assert_eq!(lexemes(&word), [db_mark_order(only)]);
        assert_eq!(word.readings[0].marks, marks);
        assert!(!word.rescued);
    }
    let word = analyze_token(&morph, "ٱلۡكِتَٰبُ");
    assert_eq!(word.form.as_deref(), Some("ٱلْكِتَابُ"));
}

#[test]
fn which_readings_are_command_forms() {
    let Some(morph) = real_morph() else { return };
    for (token, expected) in [
        ("اجلسي", &[true, true][..]),
        ("أعطني", &[true]),
        ("وأعطني", &[true]),
        // The second reading is a form that the database has: "they removed".
        ("اذهبوا", &[true, false]),
        ("ٱعۡبُدُواْ", &[true]),
        ("أنا", &[false]),
    ] {
        let word = analyze_token(&morph, token);
        let rescued: Vec<bool> = word.readings.iter().map(|r| r.rescued).collect();
        assert!(rescued.starts_with(expected), "{token}: {rescued:?}");
    }
    // The vowel of the alef does not fit "they removed".
    let word = analyze_token(&morph, "اِذْهَبُوا");
    assert!(word.readings.iter().all(|reading| reading.rescued));
    let removed = db_mark_order("أَذْهَب_1|verb");
    assert!(!lexemes(&word).contains(&removed));
}
