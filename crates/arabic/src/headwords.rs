// SPDX-License-Identifier: GPL-3.0-or-later

//! The headwords of the user's dictionaries: which dictionaries have a word, and how they spell it.
//!
//! Every dictionary has an index file of its own, so that switching it on or off or moving it in the
//! list costs nothing. `Headwords` asks all of them and puts the answers together.
//!
//! A spelling is stored as the dictionary has it, and found under a key without vowel marks and
//! invisible characters.
//!
//! ```text
//! index file = MAGIC and five parts, joined as `container.rs` says:
//!              counts | words.fst | roots.fst | twins.fst | lists
//! counts     = the numbers of `Counts`
//! list       = number of texts | the texts
//! ```
//!
//! The three maps lead from a key to the place where its list begins. The texts of a list are the
//! spellings of a word, the notations of a root, or the keys that share a twin key.

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::panic;
use std::path::Path;
use std::sync::Arc;

use fst::{Map, MapBuilder, Streamer};
use unicode_normalization::UnicodeNormalization;

use crate::container::{self, push_number, push_text, Content, Part, Reader};
use crate::text::{self, is_arabic_letter};

/// To be changed whenever `compile` writes something else for the same headwords. The reader refuses
/// a file with another one.
const MAGIC: &[u8; 8] = b"MUJMHW01";
const OTHER_VERSION: &str = "the index was built by another version of Mujam";
/// The message of a panic when something in an index file is wrong.
pub const DAMAGED: &str = "the index of a dictionary is damaged";

/// The number of characters that a headword may have. What is longer is no word.
const MAX_LENGTH: usize = 100;

/// No more than so many spellings of a word are taken from one dictionary. Real ones have some twenty.
const MAX_SPELLINGS: usize = 200;

/// What the headwords of a dictionary are. Only words and root notations are stored.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Counts {
    pub words: u64,
    pub root_notations: u64,
    pub phrases: u64,
    /// Written like a root, but too short or too long for one: `0 أ خ ط ب و ط`.
    pub other: u64,
    /// Without an Arabic letter, or longer than `MAX_LENGTH`.
    pub left_out: u64,
}

impl Counts {
    pub fn total(&self) -> u64 {
        self.words + self.root_notations + self.phrases + self.other + self.left_out
    }
}

/// A headword as it is written in the dictionaries.
#[derive(Clone, Debug, PartialEq)]
pub struct Spelling<'a> {
    pub text: &'a str,
    /// The dictionaries that have it, by their places in `Headwords`.
    pub dictionaries: Vec<usize>,
}

/// What a headword with an Arabic letter is.
#[derive(Debug, PartialEq)]
enum Kind {
    /// One word, with the key that it is filed under.
    Word(String),
    /// The notation of one or more roots, with the letters of each.
    Roots(Vec<String>),
    Phrase,
    Other,
}

impl Kind {
    fn of(headword: &str) -> Kind {
        let clean = clean(headword);
        if let Some(mut roots) = roots_of_notation(&clean) {
            roots.retain(|root| (2..=5).contains(&root.chars().count()) && is_letters(root));
            if roots.is_empty() {
                Kind::Other
            } else {
                Kind::Roots(roots)
            }
        } else if clean.split_whitespace().count() > 1 {
            Kind::Phrase
        } else {
            Kind::Word(clean)
        }
    }
}

/// The skeleton of a headword without what does not belong to it at both ends: `كتاب` for `(كِتَابٌ)`,
/// and `أحد` for `أَحَد١`. ASCII digits stay, because they are used in the notations of roots, and so
/// does a `b` directly behind a letter or a digit: Lane's dictionary has it like a number (`توىb`).
fn clean(headword: &str) -> String {
    let skeleton = text::skeleton(headword);
    let is_letter_or_digit = |c: char| is_arabic_letter(c) || c.is_ascii_digit();
    let is_cut = |c: char| !is_letter_or_digit(c) && !matches!(c, '|' | '/');
    let start = skeleton.trim_start_matches(is_cut);
    let end = start.trim_end_matches(is_cut).len();
    let has_b = start[..end].ends_with(is_letter_or_digit) && start[end..].starts_with('b');
    start[..end + usize::from(has_b)].to_string()
}

/// The roots that a headword names if it is written like the notation of a root. `None` when it is
/// not. Four ways to write one are known:
///
/// - two spellings of a root with a bar between them: `أتو|أتا`, `آب | أيب |`
/// - a zero and single letters, also for more than one root: `0 ك ت ب`, `0 ب ل و/ ب ل ي`
/// - single letters: `ك ت ب`
/// - a root and a number, where a dictionary has several entries for it: `أبت3`, `توىb`
fn roots_of_notation(clean: &str) -> Option<Vec<String>> {
    if clean.contains('|') {
        let roots = clean.split('|').map(|root| root.trim().to_string());
        return Some(roots.collect());
    }
    if let Some(roots) = clean.strip_prefix("0 ") {
        let roots = roots.replace("/ ", "/");
        return roots.split('/').map(joined_letters).collect();
    }
    if let Some(root) = joined_letters(clean) {
        return Some(vec![root]);
    }
    let root = clean.trim_end_matches(|c: char| c.is_ascii_digit() || c == 'b');
    (root.len() < clean.len() && is_letters(root)).then(|| vec![root.to_string()])
}

/// `كتب` for `ك ت ب`: two or more letters with one space between them. A single letter is a word.
fn joined_letters(spaced: &str) -> Option<String> {
    let letters: Vec<&str> = spaced.split(' ').collect();
    let is_letter = |piece: &&str| piece.chars().count() == 1 && is_letters(piece);
    (letters.len() > 1 && letters.iter().all(is_letter)).then(|| letters.concat())
}

fn is_letters(s: &str) -> bool {
    s.chars().all(is_arabic_letter)
}

/// Makes the content of an index file out of the headwords of a dictionary.
pub fn compile<T: AsRef<str>>(
    headwords: impl IntoIterator<Item = T>,
) -> Result<(Vec<u8>, Counts), String> {
    let mut counts = Counts::default();
    let mut words: Vec<(String, String)> = Vec::new();
    let mut roots: Vec<(String, String)> = Vec::new();
    for headword in headwords {
        let headword = headword.as_ref();
        if !text::has_arabic(headword) || headword.chars().count() > MAX_LENGTH {
            counts.left_out += 1;
            continue;
        }
        let spelling = || headword.nfc().collect::<String>();
        match Kind::of(headword) {
            Kind::Word(key) => {
                counts.words += 1;
                words.push((key, spelling()));
            }
            Kind::Roots(letters) => {
                counts.root_notations += 1;
                roots.extend(letters.into_iter().map(|root| (root, spelling())));
            }
            Kind::Phrase => counts.phrases += 1,
            Kind::Other => counts.other += 1,
        }
    }
    let file = join(&counts, words, roots)
        .map_err(|error| format!("cannot build the index of a dictionary: {error}"))?;
    Ok((file, counts))
}

fn join(
    counts: &Counts,
    mut words: Vec<(String, String)>,
    mut roots: Vec<(String, String)>,
) -> Result<Vec<u8>, fst::Error> {
    let mut numbers = Vec::new();
    for number in [
        counts.words,
        counts.root_notations,
        counts.phrases,
        counts.other,
        counts.left_out,
    ] {
        push_number(&mut numbers, number);
    }
    let mut lists = Vec::new();
    let word_map = compile_map(&mut words, &mut lists)?;
    let root_map = compile_map(&mut roots, &mut lists)?;
    let keys = words.iter().map(|(key, _)| key.as_str());
    let mut twins: Vec<(String, &str)> = keys.map(|key| (text::twin_key(key), key)).collect();
    let twin_map = compile_map(&mut twins, &mut lists)?;
    Ok(container::join(
        MAGIC,
        &[numbers, word_map, root_map, twin_map, lists],
    ))
}

/// Makes a map of entries of key and text, and appends its lists to `lists`.
fn compile_map<K, T>(entries: &mut Vec<(K, T)>, lists: &mut Vec<u8>) -> Result<Vec<u8>, fst::Error>
where
    K: AsRef<str> + Ord,
    T: AsRef<str> + Ord,
{
    entries.sort_unstable();
    entries.dedup();
    let mut map = MapBuilder::memory();
    for same_key in entries.chunk_by(|a, b| a.0 == b.0) {
        map.insert(same_key[0].0.as_ref(), lists.len() as u64)?;
        push_number(lists, same_key.len() as u64);
        for (_, text) in same_key {
            push_text(lists, text.as_ref());
        }
    }
    map.into_inner()
}

/// The opened index file of one dictionary.
///
/// A lookup has no time to test every byte of the file. So damage is noticed only where it is read, if at
/// all: a function then panics with the message `DAMAGED`, or its answer is wrong. `verify` tests it all.
pub struct Index {
    pub counts: Counts,
    words: Map<Part>,
    roots: Map<Part>,
    twins: Map<Part>,
    lists: Part,
}

impl Index {
    /// Opens the file and checks that it was built by this version of the program and that nothing of
    /// it is missing.
    pub fn open(path: &Path) -> Result<Index, String> {
        let file = container::map(path)
            .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
        Index::new(Arc::new(file))
    }

    /// The same for the content of such a file.
    pub fn new(file: Content) -> Result<Index, String> {
        let [counts, words, roots, twins, lists] =
            container::owned_parts(file, MAGIC, OTHER_VERSION, DAMAGED)?;
        let map = |part: Part| Map::new(part).map_err(|_| DAMAGED);
        let mut numbers = Reader(counts.as_ref());
        // The fields are read in the order in which they stand here, which is that of `join`.
        let mut number = || numbers.number().ok_or(DAMAGED);
        Ok(Index {
            counts: Counts {
                words: number()?,
                root_notations: number()?,
                phrases: number()?,
                other: number()?,
                left_out: number()?,
            },
            words: map(words)?,
            roots: map(roots)?,
            twins: map(twins)?,
            lists,
        })
    }

    /// Reads the whole file and gives damage as an error. After that none of the other functions panics.
    /// Only the maps have a checksum, so a wrong letter in a spelling is not noticed.
    pub fn verify(&self) -> Result<(), String> {
        for map in [&self.words, &self.roots, &self.twins] {
            map.as_fst().verify().map_err(|_| DAMAGED)?;
            let mut entries = map.stream();
            while let Some((_, start)) = entries.next() {
                self.list_at(start, usize::MAX).ok_or(DAMAGED)?;
            }
        }
        Ok(())
    }

    /// The list of a key in one of the three maps. Empty when the map does not have the key.
    fn list(&self, map: &Map<Part>, key: &str) -> Vec<&str> {
        match list_start(map, key) {
            Some(start) => self.list_at(start, MAX_SPELLINGS).expect(DAMAGED),
            None => Vec::new(),
        }
    }

    /// The list that begins at this place, `None` when it is damaged. No list is empty. No memory is
    /// reserved for the number that it begins with: a wrong one can be so large that the program would
    /// be aborted. What is behind the first `limit` texts is left out.
    fn list_at(&self, start: u64, limit: usize) -> Option<Vec<&str>> {
        let mut lists = Reader(self.lists.as_ref().get(start as usize..)?);
        let mut list = Vec::new();
        for _ in 0..lists.number()?.min(limit as u64) {
            list.push(lists.text()?);
        }
        (!list.is_empty()).then_some(list)
    }
}

/// Where the list of a key begins, `None` when the map does not have the key. `fst` does not test the
/// bytes that it reads: a wrong one can make it panic, and its own text would not say what to do.
fn list_start(map: &Map<Part>, key: &str) -> Option<u64> {
    panic::catch_unwind(|| map.get(key)).unwrap_or_else(|_| panic!("{DAMAGED}"))
}

/// The headwords of all dictionaries that are switched on, in the user's order.
#[derive(Clone, Default)]
pub struct Headwords {
    dictionaries: Vec<Arc<Index>>,
}

impl Headwords {
    pub fn new(dictionaries: Vec<Arc<Index>>) -> Headwords {
        Headwords { dictionaries }
    }

    /// The headwords of dictionaries that are given as lists. For tests.
    pub fn of(dictionaries: &[&[&str]]) -> Headwords {
        let dictionaries = dictionaries.iter().map(|headwords| {
            let (file, _) = compile(*headwords).expect("the keys are sorted");
            Arc::new(Index::new(Arc::new(file)).expect("`compile` has just made it"))
        });
        Headwords::new(dictionaries.collect())
    }

    /// The lists of a key in all dictionaries as one. The text that most dictionaries have comes first,
    /// and equally frequent ones are in byte order.
    fn list(&self, map: impl Fn(&Index) -> &Map<Part>, key: &str) -> Vec<Spelling<'_>> {
        let mut texts: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
        for (place, index) in self.dictionaries.iter().enumerate() {
            for text in index.list(map(index), key) {
                texts.entry(text).or_default().push(place);
            }
        }
        let texts = texts.into_iter();
        let mut list: Vec<_> = texts
            .map(|(text, dictionaries)| Spelling { text, dictionaries })
            .collect();
        // This sort keeps the order of texts that are equal for it.
        list.sort_by_key(|spelling| Reverse(spelling.dictionaries.len()));
        list
    }

    /// How the dictionaries spell the word with this key, which is a skeleton (`text::skeleton`).
    pub fn spellings(&self, key: &str) -> Vec<Spelling<'_>> {
        self.list(|index| &index.words, key)
    }

    /// The headwords that write a root with spaces, with a bar or with a number, in the same order. The
    /// root is given as its letters: `كتب` finds `0 ك ت ب`.
    pub fn root_notations(&self, letters: &str) -> Vec<Spelling<'_>> {
        self.list(|index| &index.roots, letters)
    }

    /// The keys that are another way to write this one: those with the same `text::twin_key` that some
    /// dictionary has which does not have this key. The key that most dictionaries have comes first.
    ///
    /// A dictionary that has both keys takes them for two words, as with على and علي. One that has only
    /// the other key may write this word so.
    pub fn twins(&self, key: &str) -> Vec<&str> {
        let keys = self.list(|index| &index.twins, &text::twin_key(key));
        let own = keys.iter().find(|other| other.text == key);
        let has_key = |place: &usize| own.is_some_and(|own| own.dictionaries.contains(place));
        // This leaves out `key` itself as well.
        let twins = keys
            .iter()
            .filter(|other| !other.dictionaries.iter().all(has_key));
        twins.map(|twin| twin.text).collect()
    }

    /// Whether a dictionary has an article for the dictionary form with this key, if need be under
    /// another spelling (`forms.rs`).
    pub fn has_content(&self, key: &str) -> bool {
        self.has_key(key) || !self.twins(key).is_empty()
    }

    fn has_key(&self, key: &str) -> bool {
        let has_key = |index: &Arc<Index>| {
            list_start(&index.words, key).is_some() || list_start(&index.roots, key).is_some()
        };
        self.dictionaries.iter().any(has_key)
    }

    /// The key to look up for a string that is no dictionary form: itself if a dictionary has it, else
    /// its first twin.
    pub fn stored_key<'a>(&'a self, key: &'a str) -> Option<&'a str> {
        if self.has_key(key) {
            Some(key)
        } else {
            self.twins(key).into_iter().next()
        }
    }

    /// How many dictionaries have this key as a word or as a root.
    pub fn dict_count(&self, key: &str) -> usize {
        let has_key = |index: &&Arc<Index>| {
            list_start(&index.words, key).is_some() || list_start(&index.roots, key).is_some()
        };
        self.dictionaries.iter().filter(has_key).count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(key: &str) -> Kind {
        Kind::Word(key.to_string())
    }

    fn roots<const N: usize>(roots: [&str; N]) -> Kind {
        Kind::Roots(roots.map(String::from).to_vec())
    }

    #[test]
    fn a_word_is_filed_under_its_skeleton_without_what_stands_around_it() {
        for headword in [
            "كتاب",
            "كِتَاب",
            "كِتَابٌ",
            "كتاب.",
            "(كتاب)",
            "«كِتاب»، ",
            "كـتاب",
            "كتا\u{200F}ب",
            "كتاب \u{200F}",
            "ﻛﺘﺎﺏ",
            "book كتاب",
            "كتاب book",
            "كتاب٢",
            "٢ كتاب",
            "كتاب^",
            "b كتاب b",
        ] {
            assert_eq!(Kind::of(headword), word("كتاب"), "{headword}");
        }
        assert_eq!(Kind::of("أَحَد١"), word("أحد"));
        // No letter is changed, and nothing inside the word is dropped.
        for key in [
            "أكل",
            "اكل",
            "على",
            "علي",
            "علی",
            "مسئول",
            "ج.م.ع",
            "3كتاب",
            "ك",
        ] {
            assert_eq!(Kind::of(key), word(key), "{key}");
        }
        assert_eq!(Kind::of("ج.م.ع."), word("ج.م.ع"));
        // A `b` at the end stays only directly behind a letter or a digit.
        assert_eq!(Kind::of("ج.م3b"), word("ج.م3b"));
        assert_eq!(Kind::of("كتاب/b"), word("كتاب/"));
    }

    #[test]
    fn a_notation_is_filed_under_each_root_that_it_names() {
        for (headword, expected) in [
            ("أتو|أتا", roots(["أتو", "أتا"])),
            ("آب | أيب |", roots(["آب", "أيب"])),
            ("كتب|", roots(["كتب"])),
            // A part with another number of letters does not count, nor does one with something else in it.
            ("أتو|أ|أحبوشة|أ ت|ab", roots(["أتو"])),
            ("0 ك ت ب", roots(["كتب"])),
            ("0 كَ تَ بَ", roots(["كتب"])),
            ("0 ب ل و/ ب ل ي", roots(["بلو", "بلي"])),
            ("0 ب ل و/ب ل ي", roots(["بلو", "بلي"])),
            ("0 أ خ ط ب و ط/ ب ل ي", roots(["بلي"])),
            ("ك ت ب", roots(["كتب"])),
            ("د د", roots(["دد"])),
            ("إ ب ر ي ق", roots(["إبريق"])),
            ("(ك ت ب)", roots(["كتب"])),
            ("أبت3", roots(["أبت"])),
            ("أبت12", roots(["أبت"])),
            ("توىb", roots(["توى"])),
            ("توى3b", roots(["توى"])),
            ("توىb.", roots(["توى"])),
        ] {
            assert_eq!(Kind::of(headword), expected, "{headword}");
        }
        for headword in [
            "0 أ خ ط ب و ط",
            "أ خ ط ب و ط",
            "أ123",
            "استعمال2",
            "أ|ب",
            "أحبوشة|أحبوشات",
        ] {
            assert_eq!(Kind::of(headword), Kind::Other, "{headword}");
        }
    }

    #[test]
    fn everything_else_with_a_space_in_it_is_a_phrase() {
        for headword in [
            "على كل حال",
            "كتاب\u{A0}كبير",
            "كتاب\tكبير",
            "كتاب 2",
            // Nearly a root: two spaces, no space, another digit, a slash without the zero, a word.
            "ك  ت ب",
            "0  ك ت ب",
            "0 كتب",
            "0 ك ت ب/",
            "0 ك ت ب/ كتب",
            "1 ك ت ب",
            "ب ل و/ ب ل ي",
            "ك ت بي",
        ] {
            assert_eq!(Kind::of(headword), Kind::Phrase, "{headword}");
        }
    }
}
