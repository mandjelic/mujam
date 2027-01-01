// SPDX-License-Identifier: AGPL-3.0-only

//! Small dictionaries from the folder to the articles of a clicked word.

#![expect(clippy::unwrap_used, reason = "a test may panic")]

use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

use arabic::morph::Morph;
use arabic::resolve::Word;
use arabic::testing::mini_db;
use dictionaries::library::{Library, Progress};
use dictionaries::lookup::Entry;
use tempfile::TempDir;

/// Folders for the program and for the dictionaries.
struct Place {
    folder: TempDir,
}

impl Place {
    fn new() -> Place {
        let folder = tempfile::tempdir().unwrap();
        fs::create_dir(folder.path().join("books")).unwrap();
        Place { folder }
    }

    fn books(&self) -> PathBuf {
        self.folder.path().join("books")
    }

    fn data(&self) -> PathBuf {
        self.folder.path().join("data")
    }

    fn dsl(&self, file: &str, name: &str, cards: &str) {
        let path = self.books().join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, format!("\u{FEFF}#NAME \"{name}\"\n\n{cards}")).unwrap();
    }

    fn library(&self) -> Library {
        let library = Library::open(&self.data()).unwrap();
        library.scan(&[self.books()], &|_| {}).unwrap();
        library
    }
}

fn names(library: &Library) -> Vec<String> {
    library.list().into_iter().map(|info| info.name).collect()
}

/// The articles for the reading of a word with this dictionary form: the start of each, and whether it
/// matches.
fn lookup(library: &Library, token: &str, lemma: &str) -> Vec<(String, bool)> {
    short(entries(library, token, lemma, true))
}

fn entries(library: &Library, token: &str, lemma: &str, with_root: bool) -> Vec<Entry> {
    let morph = Morph::compiled(&mini_db());
    let headwords = library.headwords();
    let word = Word::new(&morph, &headwords, token);
    let mut readings = word.analyzed.readings.iter();
    let reading = readings.position(|reading| reading.lemma == lemma).unwrap();
    library.lookup(&word, reading, with_root)
}

fn short(entries: Vec<Entry>) -> Vec<(String, bool)> {
    let text = |html: &str| {
        let body = html.split_once("</h3>").map_or(html, |(_, body)| body);
        let parts = body.split('<').filter_map(|part| part.split_once('>'));
        parts.map(|(_, text)| text).collect::<String>()
    };
    let entries = entries.iter();
    entries
        .map(|entry| (text(&entry.html).trim().to_string(), entry.matches))
        .collect()
}

fn expected(entries: &[(&str, bool)]) -> Vec<(String, bool)> {
    let entries = entries.iter();
    entries
        .map(|(text, matches)| (text.to_string(), *matches))
        .collect()
}

#[test]
fn the_articles_of_a_clicked_word_come_before_those_of_other_words() {
    let place = Place::new();
    let cards = "كتاب\n\tكُتَّاب: مدرسة\nكتاب\n\tكِتَاب: سفر\nكتب\n\troot\n";
    place.dsl("a.dsl", "A", cards);
    place.dsl("b.dsl", "B", "كتب\n\tonly the root\n");
    place.dsl("c.dsl", "C", "كِتَابٌ\n\tbook\nقلم\n\tpen\n");
    let library = place.library();
    let found = lookup(&library, "والكتاب", "كِتاب");
    let all = [
        ("كِتَاب: سفر", true),
        ("كُتَّاب: مدرسة", false),
        ("root", false),
        ("only the root", true),
        ("book", true),
    ];
    assert_eq!(found, expected(&all));

    let with_root = entries(&library, "والكتاب", "كِتاب", true);
    let of_root: Vec<bool> = with_root.iter().map(|entry| entry.of_root).collect();
    assert_eq!(of_root, [false, false, true, true, false]);
    let without = entries(&library, "والكتاب", "كِتاب", false);
    assert_eq!(short(without), expected(&[all[0], all[1], all[4]]));
}

#[test]
fn a_text_is_searched_as_it_is() {
    let place = Place::new();
    let cards =
        "كَتَبَ\n\twrote\nكُتُب\n\tbooks\n0 ك ت ب\n\troot\nبيت المال\n\ttreasury\nBook\n\tكتاب\n";
    place.dsl("a.dsl", "A", cards);
    let library = place.library();
    let search = |text| short(library.search(text));
    let whole = [("wrote", true), ("books", true), ("root", true)];
    assert_eq!(search("كتب"), expected(&whole));
    let marked = [("wrote", true), ("root", true), ("books", false)];
    assert_eq!(search("كَتَبَ"), expected(&marked));
    assert_eq!(search("بَيْت  المال"), expected(&[("treasury", true)]));
    assert_eq!(search("book"), expected(&[("كتاب", true)]));
    assert_eq!(search("nothing"), []);
    assert_eq!(search(""), []);
    assert_eq!(library.suggest("ب", 5), ["بيت المال"]);
    assert_eq!(library.suggest("", 5), Vec::<String>::new());
}

#[test]
fn the_user_switches_and_orders_the_dictionaries() {
    let place = Place::new();
    for name in ["a", "b", "c"] {
        place.dsl(&format!("{name}.dsl"), name, &format!("كتب\n\t{name}\n"));
    }
    let library = place.library();
    assert_eq!(names(&library), ["a", "b", "c"]);
    let ids: Vec<String> = library.list().into_iter().map(|info| info.id).collect();
    library.set_order(&[&ids[2], &ids[0]]).unwrap();
    library.set_enabled(&ids[0], false).unwrap();
    let check = |library: &Library| {
        assert_eq!(names(library), ["c", "a", "b"]);
        let enabled: Vec<bool> = library.list().iter().map(|info| info.enabled).collect();
        assert_eq!(enabled, [true, false, true]);
        let found = short(library.search("كتب"));
        assert_eq!(found, expected(&[("c", true), ("b", true)]));
    };
    check(&library);
    // After a start and after another scan it is still so.
    let library = Library::open(&place.data()).unwrap();
    check(&library);
    place.dsl("0.dsl", "0", "كتب\n\t0\n");
    library.scan(&library.folders(), &|_| {}).unwrap();
    assert_eq!(names(&library), ["c", "a", "b", "0"]);
}

#[test]
fn a_choice_during_a_scan_is_kept() {
    let place = Place::new();
    place.dsl("a.dsl", "a", "كتب\n\ta\n");
    place.dsl("b.dsl", "b", "كتب\n\tb\n");
    let library = place.library();
    let ids: Vec<String> = library.list().into_iter().map(|info| info.id).collect();
    let choose = |_| {
        library.set_enabled(&ids[0], false).unwrap();
        library.set_order(&[&ids[1]]).unwrap();
    };
    library.scan(&[place.books()], &choose).unwrap();
    assert_eq!(names(&library), ["b", "a"]);
    assert_eq!(short(library.search("كتب")), expected(&[("b", true)]));
}

fn index_files(place: &Place) -> Vec<String> {
    let files = fs::read_dir(place.data().join("dictionaries")).unwrap();
    let names = files.map(|file| file.unwrap().file_name().into_string().unwrap());
    let mut names: Vec<String> = names.collect();
    names.sort();
    names
}

#[test]
fn a_scan_does_only_what_is_new() {
    let place = Place::new();
    place.dsl("a.dsl", "A", "كتب\n\told\n");
    place.dsl("sub/b.dsl", "B", "كتب\n\tb\n");
    place.dsl("sub/b_abrv.dsl", "B", "n.\n\tnoun\n");
    fs::write(place.books().join("broken.mdx"), "nonsense").unwrap();
    let library = Library::open(&place.data()).unwrap();
    let steps: Mutex<Vec<Progress>> = Mutex::new(Vec::new());
    let scan = |folders: &[PathBuf]| {
        let progress = |step| steps.lock().unwrap().push(step);
        library.scan(folders, &progress).unwrap();
    };
    scan(&[place.books(), place.books().join("sub")]);
    assert_eq!(names(&library), ["A", "broken.mdx", "B"]);
    let broken = &library.list()[1];
    assert!(broken.error.as_ref().unwrap().contains("broken.mdx"));
    let mut done: Vec<usize> = steps.lock().unwrap().iter().map(|step| step.done).collect();
    done.sort_unstable();
    assert_eq!(done, [1, 2, 3]);

    let files = index_files(&place);
    assert_eq!(files.len(), 4);
    place.dsl("a.dsl", "A", "كتب\n\tchanged\n");
    // The dictionary on the disk is not the one that the index is for.
    let library = Library::open(&place.data()).unwrap();
    assert!(short(library.search("كتب"))[0]
        .0
        .contains("Scan the folders again"));
    library.scan(&[place.books()], &|_| {}).unwrap();
    assert_eq!(
        short(library.search("كتب"))[0],
        ("changed".to_string(), true)
    );
    let now = index_files(&place);
    assert_eq!(now.len(), 4);
    assert_eq!(now.iter().filter(|name| files.contains(name)).count(), 2);

    // A folder that is not there now keeps its dictionaries, but one that the user takes out does not.
    fs::rename(place.books(), place.folder.path().join("away")).unwrap();
    library.scan(&[place.books()], &|_| {}).unwrap();
    assert!(library.list()[0]
        .error
        .as_ref()
        .unwrap()
        .contains("is missing"));
    assert_eq!(index_files(&place), now);
    assert_eq!(library.search("كتب"), []);
    fs::rename(place.folder.path().join("away"), place.books()).unwrap();
    library.scan(&[place.books()], &|_| {}).unwrap();
    assert_eq!(library.search("كتب").len(), 2);
    library.scan(&[], &|_| {}).unwrap();
    assert_eq!(library.list(), []);
    assert_eq!(index_files(&place), Vec::<String>::new());
}

#[test]
fn files_of_a_dictionary_are_found() {
    let place = Place::new();
    place.dsl("a.dsl", "A", "كتب\n\t[s]a b.mp3[/s] [s]c.png[/s]\n");
    let files = place.books().join("a.dsl.files");
    fs::create_dir(&files).unwrap();
    fs::write(files.join("a b.mp3"), "sound").unwrap();
    fs::write(files.join("c.png"), "picture").unwrap();
    fs::write(files.join("d.css"), "a{background:url(c.png)}").unwrap();
    let library = place.library();
    let id = &library.list()[0].id;
    let html = &library.search("كتب")[0].html;
    assert!(
        html.contains(&format!("mujam://sound/{id}/a%20b.mp3")),
        "{html}"
    );
    assert!(html.contains(&format!("mujam://res/{id}/c.png")), "{html}");
    let resource = |name| library.resource(id, name);
    assert_eq!(resource("a b.mp3"), Some((b"sound".to_vec(), "audio/mpeg")));
    assert_eq!(resource("C.PNG").is_some(), cfg!(windows));
    let css = String::from_utf8(resource("d.css").unwrap().0).unwrap();
    assert_eq!(
        css,
        format!("a{{background:url(\"mujam://res/{id}/c.png\")}}")
    );
    assert_eq!(resource("../../data/library.json"), None);
    assert_eq!(library.resource("other", "c.png"), None);
}
