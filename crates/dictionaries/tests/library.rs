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
fn a_disk_can_be_taken_out_and_put_in_again() {
    let place = Place::new();
    place.dsl("a.dsl", "A", "كتب\n\ta\n");
    place.dsl("sub/b.dsl", "B", "كتب\n\tb\n");
    // Two of them have the same dictionaries.
    let folders = [place.books(), place.books().join("sub")];
    let library = Library::open(&place.data()).unwrap();
    library.scan(&folders, &|_| {}).unwrap();
    let ids: Vec<String> = library.list().into_iter().map(|info| info.id).collect();
    library.set_enabled(&ids[0], false).unwrap();
    library.set_order(&[&ids[1]]).unwrap();
    let away = place.folder.path().join("away");
    let take_out = || fs::rename(place.books(), &away).unwrap();
    let put_in = || fs::rename(&away, place.books()).unwrap();
    let is_as_before = || {
        assert_eq!(names(&library), ["B", "A"]);
        assert!(!library.list()[1].enabled);
        assert_eq!(short(library.search("كتب")), expected(&[("b", true)]));
    };

    take_out();
    let found = short(library.search("كتب"));
    assert!(found[0].0.contains("has changed or is missing"));
    put_in();
    is_as_before();

    take_out();
    let is_lost = |error: &str| {
        library.scan(&folders, &|_| {}).unwrap();
        let list = library.list();
        assert_eq!(list.len(), 2);
        for info in list {
            assert!(info.error.as_ref().unwrap().contains(error), "{info:?}");
        }
    };
    is_lost("is missing");
    is_lost("is missing");
    // On some systems the place of the disk stays.
    fs::create_dir(place.books()).unwrap();
    is_lost("is empty");
    fs::remove_dir(place.books()).unwrap();
    put_in();
    library.scan(&folders, &|_| {}).unwrap();
    is_as_before();
}

#[test]
fn a_dictionary_keeps_its_id_when_another_has_the_same_name() {
    let place = Place::new();
    for folder in ["one", "two"] {
        place.dsl(&format!("{folder}/a.dsl"), folder, "كتب\n\ta\n");
    }
    let [one, two] = ["one", "two"].map(|folder| place.books().join(folder));
    let library = Library::open(&place.data()).unwrap();
    library.scan(&[one.clone(), two.clone()], &|_| {}).unwrap();
    let id = library.list()[0].id.clone();
    library.set_enabled(&id, false).unwrap();
    library.scan(&[two.clone(), one], &|_| {}).unwrap();
    assert_eq!(names(&library), ["one", "two"]);
    assert_eq!(library.list()[0].id, id);
    library.scan(&[two], &|_| {}).unwrap();
    assert_eq!(names(&library), ["two"]);
    assert!(library.list()[0].enabled);
}

#[test]
fn deleted_dictionaries_are_not_found() {
    let place = Place::new();
    place.dsl("a.dsl", "A", "كتب\n\ta\n");
    place.dsl(".Trash-1000/files/b.dsl", "B", "كتب\n\tb\n");
    place.dsl("$RECYCLE.BIN/c.dsl", "C", "كتب\n\tc\n");
    assert_eq!(names(&place.library()), ["A"]);
}

/// Without the sets of visited folders this would not end.
#[cfg(unix)]
#[test]
fn links_between_folders_are_followed_once() {
    use std::os::unix::fs::symlink;
    let place = Place::new();
    place.dsl("sub/a.dsl", "A", "كتب\n\ta\n");
    for name in ["1", "2", "3", "4", "5", "6"] {
        symlink(place.books(), place.books().join(name)).unwrap();
        symlink(place.books(), place.books().join("sub").join(name)).unwrap();
        symlink("/", place.books().join(format!("root{name}"))).unwrap();
    }
    let other = place.folder.path().join("other");
    fs::create_dir(&other).unwrap();
    fs::rename(place.books().join("sub"), other.join("sub")).unwrap();
    symlink(&other, place.books().join("link")).unwrap();
    assert_eq!(names(&place.library()), ["A"]);
}

/// Old archives have names in an old encoding. Other systems do not allow such names.
#[cfg(target_os = "linux")]
#[test]
fn a_name_that_is_no_text_does_not_stop_the_scan() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    let place = Place::new();
    place.dsl("a.dsl", "A", "كتب\n\ta\n");
    let folder = place.books().join(OsStr::from_bytes(b"\xE3\xDA\xCC\xE3"));
    fs::create_dir(&folder).unwrap();
    fs::copy(place.books().join("a.dsl"), folder.join("b.dsl")).unwrap();
    let library = place.library();
    assert_eq!(names(&library), ["A", "b.dsl"]);
    let error = library.list()[1].error.clone().unwrap();
    assert!(error.contains("Rename"), "{error}");
    assert_eq!(
        names(&Library::open(&place.data()).unwrap()),
        ["A", "b.dsl"]
    );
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

#[cfg(unix)]
#[test]
fn what_is_no_ordinary_file_is_no_dictionary() {
    let place = Place::new();
    place.dsl("a.dsl", "A", "كتب\n\ta\n");
    // A socket stands for a pipe here: nobody can open it as a file.
    let _socket = std::os::unix::net::UnixListener::bind(place.books().join("b.dsl")).unwrap();
    let library = Library::open(&place.data()).unwrap();
    library.scan(&[place.books()], &|_| {}).unwrap();
    assert_eq!(names(&library), ["A"]);
}

/// The index files of the dictionaries, with this ending.
fn index_paths(place: &Place, ending: &str) -> Vec<PathBuf> {
    let files = fs::read_dir(place.data().join("dictionaries")).unwrap();
    let paths = files.map(|file| file.unwrap().path());
    paths
        .filter(|path| path.extension().is_some_and(|found| found == ending))
        .collect()
}

#[test]
fn a_damaged_index_hides_no_other_dictionary_and_is_made_again() {
    let place = Place::new();
    place.dsl("a.dsl", "A", "كتاب\n\ta book\n");
    drop(place.library());
    for ending in ["words", "articles"] {
        let path = index_paths(&place, ending).remove(0);
        let mut file = fs::read(&path).unwrap();
        let word = "كتاب".as_bytes();
        // The last one is the spelling. The ones before it are keys, which have a checksum.
        let at = file.windows(word.len()).rposition(|part| part == word);
        file[at.unwrap()] = 0xFF;
        fs::write(&path, file).unwrap();
        // The other dictionary comes later, so that only its own index is made.
        let library = Library::open(&place.data()).unwrap();
        let found = entries(&library, "كتاب", "كِتاب", true);
        assert!(found[0].html.contains("damaged"), "{ending}: {found:?}");

        library.scan(&[place.books()], &|_| {}).unwrap();
        let found = lookup(&library, "كتاب", "كِتاب");
        assert_eq!(found, expected(&[("a book", true)]), "{ending}");
    }
}

#[test]
fn what_an_interrupted_scan_has_left_is_deleted() {
    let place = Place::new();
    place.dsl("a.dsl", "A", "كتاب\n\ta book\n");
    drop(place.library());
    let left = place.data().join("dictionaries/x.words.1.0.tmp");
    fs::write(&left, "").unwrap();
    drop(place.library());
    assert!(!left.exists());
}

#[test]
fn a_word_with_very_many_spellings_has_an_answer() {
    // Vowel marks do not count in a key, so all of these are one word.
    let spelling = |number: usize| {
        let mut word = String::new();
        for (place, letter) in "كتاب".chars().enumerate() {
            word.push(letter);
            let marks = ('\u{064B}'..='\u{0652}').enumerate();
            let marks = marks.filter(|(bit, _)| number >> (8 * place + bit) & 1 == 1);
            word.extend(marks.map(|(_, mark)| mark));
        }
        word
    };
    let place = Place::new();
    let cards: Vec<String> = (0..20_000)
        .map(|number| format!("{}\n\t{number}\n", spelling(number)))
        .collect();
    place.dsl("a.dsl", "A", &cards.concat());
    place.dsl("b.dsl", "B", "كتاب\n\ta book\n");
    let library = place.library();
    for found in [
        library.search("كتاب"),
        entries(&library, "كتاب", "كِتاب", true),
    ] {
        assert!(found.len() <= 2001, "{}", found.len());
        let last = found.last().unwrap();
        assert!(last.html.contains("a book"), "{last:?}");
    }
}
