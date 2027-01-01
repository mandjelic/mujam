// SPDX-License-Identifier: AGPL-3.0-only

//! The index of one dictionary: where the articles of its headwords are, and where its files are.
//!
//! The headwords are in a second file, in the form that the Arabic engine reads (`arabic::headwords`). The
//! engine says how the dictionaries spell a word, and this index leads from such a spelling to the
//! articles. It also has what the engine leaves out: phrases, and words in other languages.
//!
//! ```text
//! NAME.articles = MAGIC and five parts, joined as `arabic::container` says:
//!                 about | keys.fst | groups | files.fst | places
//! about         = `About` as JSON
//! group         = number of headwords | for each: its text | number of places | the places
//! place         = start | length
//! ```
//!
//! `keys.fst` leads from a key (`key`) to the place where its group begins, and `files.fst` from the name
//! of a file (`files::key`) to its place.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::UNIX_EPOCH;

use arabic::container::{self, push_number, push_text, Part};
use arabic::{headwords, text};
use fst::{IntoStreamer, Map, MapBuilder, Streamer};
use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

use crate::files;
use crate::format::Format;
use crate::reader::{Place, Reader};

/// More headwords or files than this are not taken into an index. They are in memory at the same time, and a
/// small file can hold very many of them when it is unpacked. The largest real dictionaries have some
/// millions.
pub const MAX_NAMES: usize = 1 << 24;

/// All headwords together may not have more bytes than this, and neither may the names of the files.
const MAX_NAME_BYTES: usize = 1 << 30;

/// A longer name of a headword or a file is left out. The map needs much memory for each of its bytes.
const MAX_NAME: usize = 1 << 12;

/// No more than so many spellings of a word are looked at, and so many articles of each. Salmoné's lexicon has
/// 576 articles under one headword.
pub const MAX_ARTICLES: usize = 2000;

/// Counts the names that go into an index.
#[derive(Default)]
struct Size {
    names: usize,
    bytes: usize,
}

impl Size {
    fn add(&mut self, name: &str) -> Result<(), String> {
        self.names += 1;
        self.bytes += name.len();
        if self.names > MAX_NAMES || self.bytes > MAX_NAME_BYTES {
            return Err("a dictionary has too many headwords or files".to_string());
        }
        Ok(())
    }
}

/// To be changed whenever `build` writes something else for the same dictionary.
const MAGIC: &[u8; 8] = b"MUJMAR02";
const OTHER_VERSION: &str = "the index was built by another version of Mujam";
const DAMAGED: &str = headwords::DAMAGED;

/// What the list of dictionaries shows without opening the dictionary.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct About {
    pub name: String,
    /// The number of different headwords.
    pub headwords: u64,
    pub sources: Vec<Source>,
}

/// A file of the dictionary as it was when the index was made.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Source {
    name: String,
    size: u64,
    /// In milliseconds since 1970.
    modified: u64,
}

impl Source {
    pub fn all(format: Format, path: &Path) -> Vec<Source> {
        let sources = format.sources(path).into_iter();
        sources.filter_map(|path| Source::of(&path)).collect()
    }

    /// Whether the file of the dictionary at this path is still the same.
    pub fn is_unchanged(&self, dictionary: &Path) -> bool {
        let now = Source::of(&dictionary.with_file_name(&self.name));
        now.as_ref() == Some(self)
    }

    fn of(path: &Path) -> Option<Source> {
        let file = fs::metadata(path).ok()?;
        let modified = file.modified().ok();
        let modified = modified.and_then(|time| time.duration_since(UNIX_EPOCH).ok());
        Some(Source {
            name: path.file_name()?.to_string_lossy().into_owned(),
            size: file.len(),
            modified: modified.map_or(0, |time| time.as_millis() as u64),
        })
    }
}

/// Under what a headword is filed: without vowel marks, capitals and repeated spaces.
pub fn key(headword: &str) -> String {
    let bare = text::skeleton(headword).to_lowercase();
    bare.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Where the two files of a dictionary are.
#[derive(Clone, Debug)]
pub struct Paths {
    pub words: PathBuf,
    pub articles: PathBuf,
}

impl Paths {
    pub fn new(folder: &Path, id: &str) -> Paths {
        Paths {
            words: folder.join(format!("{id}.words")),
            articles: folder.join(format!("{id}.articles")),
        }
    }
}

/// Reads a whole dictionary and writes its index.
pub fn build(reader: &dyn Reader, sources: Vec<Source>, paths: &Paths) -> Result<(), String> {
    let mut entries: Vec<(String, String, Place)> = Vec::new();
    let mut size = Size::default();
    reader.headwords(&mut |headword, place| {
        size.add(headword)?;
        let headword: String = headword.trim().nfc().collect();
        let key = key(&headword);
        if !key.is_empty() && key.len() <= MAX_NAME {
            entries.push((key, headword, place));
        }
        Ok(())
    })?;
    // Places after each other in the dictionary stay in this order, because it can mean something: the
    // first article of a word is often the most important one.
    entries.sort_unstable();
    entries.dedup();
    let mut places: Vec<(String, Place)> = Vec::new();
    let mut size = Size::default();
    reader.files(&mut |name, place| {
        size.add(name)?;
        let key = files::key(name).filter(|key| key.len() <= MAX_NAME);
        places.extend(key.map(|key| (key, place)));
        Ok(())
    })?;
    places.sort();
    places.dedup_by(|a, b| a.0 == b.0);

    let different = entries.chunk_by(|a, b| a.1 == b.1);
    let (words, _) = headwords::compile(different.map(|same| same[0].1.as_str()))?;
    let articles = join(reader.name(), sources, &entries, &places)
        .map_err(|error| format!("cannot build the index of a dictionary: {error}"))?;
    for (path, content) in [(&paths.words, words), (&paths.articles, articles)] {
        container::replace_file(path, &content)
            .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
    }
    Ok(())
}

fn join(
    name: String,
    sources: Vec<Source>,
    entries: &[(String, String, Place)],
    files: &[(String, Place)],
) -> Result<Vec<u8>, fst::Error> {
    let push_place = |bytes: &mut Vec<u8>, place: &Place| {
        push_number(bytes, place.start);
        push_number(bytes, u64::from(place.length));
    };
    let mut headwords = 0;
    let mut groups = Vec::new();
    let mut keys = MapBuilder::memory();
    for group in entries.chunk_by(|a, b| a.0 == b.0) {
        keys.insert(&group[0].0, groups.len() as u64)?;
        push_number(
            &mut groups,
            group.chunk_by(|a, b| a.1 == b.1).count() as u64,
        );
        for same in group.chunk_by(|a, b| a.1 == b.1) {
            headwords += 1;
            push_text(&mut groups, &same[0].1);
            push_number(&mut groups, same.len() as u64);
            for (_, _, place) in same {
                push_place(&mut groups, place);
            }
        }
    }
    let mut places = Vec::new();
    let mut names = MapBuilder::memory();
    for (name, place) in files {
        names.insert(name, places.len() as u64)?;
        push_place(&mut places, place);
    }
    let about = About {
        name,
        headwords,
        sources,
    };
    let about = serde_json::to_vec(&about).expect("it has only texts and numbers");
    let parts = [
        about,
        keys.into_inner()?,
        groups,
        names.into_inner()?,
        places,
    ];
    Ok(container::join(MAGIC, &parts))
}

/// The opened index of a dictionary. As in the engine, damage is noticed only where it is read, and then a
/// function panics.
pub struct Index {
    pub about: About,
    pub words: Arc<headwords::Index>,
    keys: Map<Part>,
    groups: Part,
    files: Map<Part>,
    places: Part,
}

/// A headword with its articles.
#[derive(Debug, PartialEq)]
pub struct Headword<'a> {
    pub text: &'a str,
    pub places: Vec<Place>,
}

impl Index {
    pub fn open(paths: &Paths) -> Result<Index, String> {
        let words = Arc::new(headwords::Index::open(&paths.words)?);
        let file = container::map(&paths.articles)
            .map_err(|error| format!("cannot read {}: {error}", paths.articles.display()))?;
        let [about, keys, groups, files, places] =
            container::owned_parts(Arc::new(file), MAGIC, OTHER_VERSION, DAMAGED)?;
        let map = |part: Part| Map::new(part).map_err(|_| DAMAGED);
        Ok(Index {
            about: serde_json::from_slice(about.as_ref()).map_err(|_| DAMAGED)?,
            words,
            keys: map(keys)?,
            groups,
            files: map(files)?,
            places,
        })
    }

    /// The headwords that are the same without vowel marks and capitals.
    pub fn group(&self, key: &str) -> Vec<Headword<'_>> {
        let Some(start) = self.keys.get(key) else {
            return Vec::new();
        };
        let mut group: Vec<Headword> = Vec::new();
        let read = self.read_group(start, |text, place| {
            let length = group.len();
            match group.last_mut().filter(|last| last.text == text) {
                Some(last) if last.places.len() < MAX_ARTICLES => last.places.push(place),
                Some(_) => {}
                None if length == MAX_ARTICLES => return false,
                None => group.push(Headword {
                    text,
                    places: vec![place],
                }),
            }
            true
        });
        read.expect(DAMAGED);
        group
    }

    /// Gives each headword of a group with each of its places, until `each` returns `false`. `None` when the
    /// group is damaged.
    fn read_group<'a>(
        &'a self,
        start: u64,
        mut each: impl FnMut(&'a str, Place) -> bool,
    ) -> Option<()> {
        let mut groups = container::Reader(self.groups.as_ref().get(start as usize..)?);
        for _ in 0..groups.number()? {
            let text = groups.text()?;
            for _ in 0..groups.number()? {
                if !each(text, place(&mut groups)?) {
                    return Some(());
                }
            }
        }
        Some(())
    }

    /// The articles of a headword that is spelled exactly so.
    pub fn places(&self, headword: &str) -> Vec<Place> {
        let mut places = Vec::new();
        if let Some(start) = self.keys.get(key(headword)) {
            let read = self.read_group(start, |text, place| {
                if text == headword {
                    places.push(place);
                    places.len() < MAX_ARTICLES
                } else {
                    places.is_empty()
                }
            });
            read.expect(DAMAGED);
        }
        places
    }

    /// Reads all of the index and gives damage as an error. After that none of the other functions panics.
    pub fn verify(&self) -> Result<(), String> {
        self.words.verify()?;
        for map in [&self.keys, &self.files] {
            map.as_fst().verify().map_err(|_| DAMAGED)?;
        }
        let mut keys = self.keys.stream();
        while let Some((_, start)) = keys.next() {
            self.read_group(start, |_, _| true).ok_or(DAMAGED)?;
        }
        let mut files = self.files.stream();
        while let Some((_, start)) = files.next() {
            let bytes = self.places.as_ref().get(start as usize..).ok_or(DAMAGED)?;
            place(&mut container::Reader(bytes)).ok_or(DAMAGED)?;
        }
        Ok(())
    }

    /// The place of a file inside the dictionary.
    pub fn file(&self, name: &str) -> Option<Place> {
        let start = self.files.get(files::key(name)?)?;
        let places = self.places.as_ref().get(start as usize..);
        Some(place(&mut container::Reader(places.expect(DAMAGED))).expect(DAMAGED))
    }

    /// The first keys in alphabetical order that begin so.
    pub fn keys_from(&self, start: &str, limit: usize) -> Vec<String> {
        let mut found = Vec::new();
        let mut keys = self.keys.range().ge(start).into_stream();
        while let Some((key, _)) = keys.next() {
            if found.len() == limit || !key.starts_with(start.as_bytes()) {
                break;
            }
            found.push(String::from_utf8_lossy(key).into_owned());
        }
        found
    }
}

fn place(bytes: &mut container::Reader) -> Option<Place> {
    Some(Place {
        start: bytes.number()?,
        length: u32::try_from(bytes.number()?).ok()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reader::{Article, Each};

    struct Sample;

    fn at(start: u64) -> Place {
        Place { start, length: 7 }
    }

    impl Reader for Sample {
        fn name(&self) -> String {
            "قاموس".to_string()
        }

        fn headwords(&self, each: &mut Each) -> Result<(), String> {
            for (headword, start) in [
                ("كِتَاب", 300),
                ("كتاب", 200),
                ("كتاب ", 100),
                ("كتاب", 200),
                ("بيت  المال", 1),
                ("Book", 1 << 48),
                ("", 2),
            ] {
                each(headword, at(start))?;
            }
            Ok(())
        }

        fn article(&self, _: Place, _: &str) -> Result<Article, String> {
            Err("not asked".to_string())
        }

        fn files(&self, each: &mut Each) -> Result<(), String> {
            each("\\Img\\A.png", at(5))
        }

        fn file_beside(&self, _: &str) -> Option<Vec<u8>> {
            None
        }
    }

    #[test]
    fn headwords_and_files_are_found_again() {
        let folder = tempfile::tempdir().unwrap();
        let paths = Paths::new(folder.path(), "id");
        let source = Source {
            name: "a.dsl".to_string(),
            size: 1,
            modified: 2,
        };
        build(&Sample, vec![source.clone()], &paths).unwrap();
        let index = Index::open(&paths).unwrap();
        let about = About {
            name: "قاموس".to_string(),
            headwords: 4,
            sources: vec![source],
        };
        assert_eq!(index.about, about);
        assert_eq!(index.words.counts.words, 2);
        assert_eq!(index.places("كتاب"), [at(100), at(200)]);
        assert_eq!(index.places("كِتَاب"), [at(300)]);
        assert_eq!(index.places("كُتَاب"), []);
        let group = index.group(&key("كُتَاب"));
        let group: Vec<&str> = group.iter().map(|headword| headword.text).collect();
        assert_eq!(group, ["كتاب", "كِتَاب"]);
        assert_eq!(index.group(&key("بيتُ المال")).len(), 1);
        assert_eq!(index.group("book")[0].places, [at(1 << 48)]);
        assert_eq!(index.keys_from("ك", 5), ["كتاب"]);
        assert_eq!(index.keys_from("", 2), ["book", "بيت المال"]);
        assert_eq!(index.file("img/a.PNG"), Some(at(5)));
        assert_eq!(index.file("img/b.png"), None);
    }

    #[test]
    fn a_damaged_index_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        let paths = Paths::new(folder.path(), "id");
        assert!(Index::open(&paths).is_err());
        build(&Sample, Vec::new(), &paths).unwrap();
        let content = fs::read(&paths.articles).unwrap();
        fs::write(&paths.articles, &content[..content.len() - 8]).unwrap();
        assert_eq!(Index::open(&paths).err().unwrap(), DAMAGED);
        fs::write(&paths.articles, [b"MUJMAR00", &content[8..]].concat()).unwrap();
        assert_eq!(Index::open(&paths).err().unwrap(), OTHER_VERSION);
    }

    #[test]
    fn an_index_has_a_largest_size() {
        let mut size = Size {
            names: MAX_NAMES - 1,
            bytes: 0,
        };
        assert!(size.add("a").is_ok());
        assert!(size.add("a").is_err());
        let mut size = Size {
            names: 0,
            bytes: MAX_NAME_BYTES - 1,
        };
        assert!(size.add("a").is_ok());
        assert!(size.add("a").is_err());
    }

    #[test]
    fn a_very_long_name_is_left_out() {
        struct Long;
        impl Reader for Long {
            fn name(&self) -> String {
                String::new()
            }
            fn headwords(&self, each: &mut Each) -> Result<(), String> {
                each(&"a".repeat(1 << 20), at(0))?;
                each("كتاب", at(1))
            }
            fn article(&self, _: Place, _: &str) -> Result<Article, String> {
                Err("not asked".to_string())
            }
            fn files(&self, each: &mut Each) -> Result<(), String> {
                each(&"a".repeat(1 << 20), at(0))
            }
            fn file_beside(&self, _: &str) -> Option<Vec<u8>> {
                None
            }
        }
        let folder = tempfile::tempdir().unwrap();
        let paths = Paths::new(folder.path(), "id");
        build(&Long, Vec::new(), &paths).unwrap();
        let index = Index::open(&paths).unwrap();
        assert_eq!(index.about.headwords, 1);
        assert_eq!(index.file(&"a".repeat(1 << 20)), None);
    }
}
