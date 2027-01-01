// SPDX-License-Identifier: AGPL-3.0-only

//! DSL, the format of ABBYY Lingvo: a text file, or one that is compressed with dictzip.
//!
//! ```text
//! #NAME "Arabic-English"
//! كِتَاب                     one or more headwords at the start of a line
//! مَكْتُوب
//!     [m1][trn]book[/trn][/m]   the lines of the article, which begin with white space
//! ```
//!
//! In a headword, `{…}` is only shown and not looked up, `(…)` may be left out, and `\` takes the meaning
//! from the next character.

mod markup;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use encoding_rs::{Encoding, WINDOWS_1250, WINDOWS_1251, WINDOWS_1252};

use crate::data::Data;
use crate::encoding::{decode, lines, sniff};
use crate::files::Files;
use crate::reader::{beside, Article, Each, Place, Reader};

/// How much of the file is read to find its name and its encoding.
const START: usize = 1 << 16;

/// A line that is longer is no headword. In a broken file it can be as long as the file.
const MAX_LETTERS: usize = 1000;

/// A card with more headwords is used without the rest. They are in memory at the same time.
const MAX_HEADWORDS: usize = 10_000;

/// The card of an abbreviation is not longer than this in bytes.
const MAX_ABBREVIATION: usize = 1 << 16;

/// How many forms a headword with optional parts can have. Every part doubles their number.
const MAX_FORMS: usize = 64;

/// The meaning of an abbreviation is cut off behind this. It is written wherever the abbreviation stands.
const MAX_MEANING: usize = 1000;

/// A dictionary with more abbreviations is used without the rest. Real ones have some hundred.
const MAX_ABBREVIATIONS: usize = 1 << 16;

pub struct Dsl {
    data: Data,
    name: String,
    encoding: &'static Encoding,
    /// Where the lines begin: behind the mark of the encoding.
    start: usize,
    /// The dictionary of the abbreviations, which lies beside it.
    abbreviations_file: Option<PathBuf>,
    abbreviations: OnceLock<HashMap<String, String>>,
    files: Files,
}

impl Dsl {
    pub fn open(path: &Path) -> Result<Dsl, String> {
        let data = Data::open(path)?;
        let head = data.start(START)?;
        let (encoding, start) = sniff(&head, code_page(&head));
        let mut name = None;
        for line in lines(&head, start, encoding).take_while(|line| line.text.starts_with('#')) {
            if let Some(value) = line.text.strip_prefix("#NAME") {
                name = Some(value.trim().trim_matches('"').trim().to_string());
            }
        }
        let name = name.ok_or_else(|| format!("{} is no DSL file", path.display()))?;
        let file_name = path.file_name().unwrap_or_default().to_string_lossy();
        let plain_name = without_ending(&file_name, ".dz");
        let stem = without_ending(plain_name, ".dsl");
        let abbreviations = [".dsl", ".dsl.dz"].map(|ending| format!("{stem}_abrv{ending}"));
        Ok(Dsl {
            name: if name.is_empty() {
                stem.to_string()
            } else {
                name
            },
            files: Files::new(path, &[plain_name, &file_name]),
            abbreviations_file: beside(path, &abbreviations),
            abbreviations: OnceLock::new(),
            data,
            encoding,
            start,
        })
    }

    fn abbreviations(&self) -> &HashMap<String, String> {
        self.abbreviations.get_or_init(|| {
            let file = self.abbreviations_file.as_deref();
            // Without them the article is still readable.
            file.and_then(|file| read_abbreviations(file).ok())
                .unwrap_or_default()
        })
    }
}

impl Reader for Dsl {
    fn name(&self) -> String {
        self.name.clone()
    }

    fn headwords(&self, each: &mut Each) -> Result<(), String> {
        let bytes = self.data.all()?;
        for card in cards(&bytes, self.start, self.encoding) {
            // A length that does not fit is too long in any case, and `article` says so.
            let length = u32::try_from(card.end - card.start).unwrap_or(u32::MAX);
            let place = Place {
                start: card.start as u64,
                length,
            };
            let main = card.headwords.first().map(|head| forms(head, ""));
            let main = main.and_then(|forms| forms.into_iter().next());
            for headword in &card.headwords {
                for form in forms(headword, main.as_deref().unwrap_or_default()) {
                    each(&form, place)?;
                }
            }
        }
        Ok(())
    }

    fn article(&self, place: Place, headword: &str) -> Result<Article, String> {
        let bytes = self.data.read(place.start, place.length as usize)?;
        let text = decode(&bytes, self.encoding);
        let html = markup::card(&text, headword, self.abbreviations())?;
        Ok(Article::Html(html))
    }

    fn file_beside(&self, name: &str) -> Option<Vec<u8>> {
        self.files.read(name)
    }
}

fn without_ending<'a>(name: &'a str, ending: &str) -> &'a str {
    let length = name.len().saturating_sub(ending.len());
    let (start, end) = name.split_at_checked(length).unwrap_or((name, ""));
    if end.eq_ignore_ascii_case(ending) {
        start
    } else {
        name
    }
}

/// The encoding that an old file names in its head: `#SOURCE_CODE_PAGE "Cyrillic"`.
fn code_page(head: &[u8]) -> &'static Encoding {
    let head = head.to_ascii_lowercase();
    let names = |name: &str| {
        head.windows(name.len())
            .any(|bytes| bytes == name.as_bytes())
    };
    if !names("#source_code_page") {
        WINDOWS_1252
    } else if names("cyrillic") {
        WINDOWS_1251
    } else if names("easterneuropean") {
        WINDOWS_1250
    } else {
        WINDOWS_1252
    }
}

fn read_abbreviations(file: &Path) -> Result<HashMap<String, String>, String> {
    let dictionary = Dsl::open(file)?;
    let bytes = dictionary.data.all()?;
    let mut abbreviations = HashMap::new();
    for card in cards(&bytes, dictionary.start, dictionary.encoding) {
        if card.end - card.start > MAX_ABBREVIATION {
            continue;
        }
        let text = decode(&bytes[card.start..card.end], dictionary.encoding);
        let meaning: String = markup::plain(&text).chars().take(MAX_MEANING).collect();
        // Some editions have forgotten to fill them in.
        if meaning.is_empty() || meaning == "ADD DESCRIPTION" {
            continue;
        }
        for headword in card.headwords.iter().flat_map(|head| forms(head, "")) {
            if abbreviations.len() == MAX_ABBREVIATIONS {
                return Ok(abbreviations);
            }
            abbreviations.insert(headword, meaning.clone());
        }
    }
    Ok(abbreviations)
}

/// An entry of the file: its headwords as they are written, and where it begins and ends.
struct Card {
    headwords: Vec<String>,
    start: usize,
    end: usize,
}

/// The entries behind the head of the file.
fn cards<'a>(
    bytes: &'a [u8],
    start: usize,
    encoding: &'static Encoding,
) -> impl Iterator<Item = Card> + 'a {
    let mut lines = lines(bytes, start, encoding)
        .skip_while(|line| line.text.starts_with('#') || line.text.trim().is_empty())
        .peekable();
    let mut comments = Comments::default();
    std::iter::from_fn(move || {
        let mut headwords = Vec::new();
        let mut add = |headword: &str| {
            if headwords.len() < MAX_HEADWORDS {
                headwords.push(headword.to_string());
            }
        };
        let mut start = None;
        let mut has_body = false;
        while let Some(line) = lines.peek() {
            // The line stays when it belongs to the next card, and its comments are looked at again then.
            let before = comments;
            let text = comments.removed(&line.text);
            let is_blank = text.trim().is_empty();
            let is_body = text.starts_with(char::is_whitespace);
            if !is_blank && !is_body {
                if has_body {
                    comments = before;
                    break;
                }
                start.get_or_insert(line.start);
                add(&text);
            } else if !is_blank && start.is_some() {
                has_body = true;
                // An entry inside this one, with a headword of its own.
                if let Some(headword) = text.trim_start().strip_prefix('@') {
                    if !headword.trim().is_empty() {
                        add(headword.trim());
                    }
                }
            }
            lines.next();
        }
        let end = lines.peek().map_or(bytes.len(), |line| line.start);
        start.map(|start| Card {
            headwords,
            start,
            end,
        })
    })
}

/// Comments stand between `{{` and `}}`, also over several lines.
#[derive(Clone, Copy, Default)]
struct Comments {
    is_open: bool,
}

impl Comments {
    fn removed(&mut self, line: &str) -> String {
        if !self.is_open && !line.contains("{{") {
            return line.to_string();
        }
        let mut text = String::new();
        let mut rest = line;
        while let Some(next) = rest.chars().next() {
            let mut length = next.len_utf8();
            if self.is_open {
                if rest.starts_with("}}") {
                    self.is_open = false;
                    length = 2;
                }
            } else if rest.starts_with("{{") {
                self.is_open = true;
                length = 2;
            } else {
                if next == '\\' {
                    length += rest[1..].chars().next().map_or(0, char::len_utf8);
                }
                text.push_str(&rest[..length]);
            }
            rest = &rest[length..];
        }
        text
    }
}

/// A character, and whether a `\` in front of it has taken its meaning away.
type Letter = (char, bool);

fn letters(text: &str) -> Vec<Letter> {
    let mut chars = text.chars();
    let mut letters = Vec::new();
    while let Some(c) = chars.next() {
        match c {
            '\\' => letters.extend(chars.next().map(|c| (c, true))),
            _ => letters.push((c, false)),
        }
    }
    letters
}

/// The strings under which a headword is found. `main` is the first headword of the card, for which `~`
/// stands in the others.
fn forms(headword: &str, main: &str) -> Vec<String> {
    // No letter has more than four bytes, and each can have a `\` in front of it.
    if headword.len() > 8 * MAX_LETTERS {
        return Vec::new();
    }
    let mut found = Vec::new();
    let mut depth = 0;
    for letter in letters(headword) {
        match letter {
            ('{', false) => depth += 1,
            ('}', false) => depth -= i32::from(depth > 0),
            _ if depth > 0 => {}
            ('~', false) => found.extend(main.chars().map(|c| (c, true))),
            _ => found.push(letter),
        }
        if found.len() > MAX_LETTERS {
            return Vec::new();
        }
    }
    let mut open = vec![found];
    let mut forms: Vec<String> = Vec::new();
    while let Some(form) = open.pop() {
        match optional_part(&form) {
            Some((start, end)) if open.len() + forms.len() + 1 < MAX_FORMS => {
                let with = [&form[..start], &form[start + 1..end], &form[end + 1..]];
                let without = [&form[..start], &form[end + 1..]];
                open.push(without.concat());
                open.push(with.concat());
            }
            _ => {
                let text: String = form.iter().map(|(c, _)| c).collect();
                let text: Vec<&str> = text.split_whitespace().collect();
                let text = text.join(" ");
                if !text.is_empty() && !forms.contains(&text) {
                    forms.push(text);
                }
            }
        }
    }
    forms
}

/// The places of the first `(` and of the `)` that belongs to it.
fn optional_part(form: &[Letter]) -> Option<(usize, usize)> {
    let start = form.iter().position(|letter| *letter == ('(', false))?;
    let mut depth = 0;
    for (at, letter) in form.iter().enumerate().skip(start) {
        match letter {
            ('(', false) => depth += 1,
            (')', false) => {
                depth -= 1;
                if depth == 0 {
                    return Some((start, at));
                }
            }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use encoding_rs::UTF_8;

    use super::*;

    #[test]
    fn the_forms_of_a_headword() {
        for (headword, expected) in [
            ("كِتَاب", &["كِتَاب"][..]),
            ("كتاب{[sub]1[/sub]}", &["كتاب"]),
            ("أ(ب)ت", &["أبت", "أت"]),
            ("a(b)c(d)", &["abcd", "abc", "acd", "ac"]),
            ("a(b(c))", &["abc", "ab", "a"]),
            ("\\(a\\) \\[b\\]", &["(a) [b]"]),
            ("  a   b ", &["a b"]),
            ("(كتاب)", &["كتاب"]),
            ("a(b", &["a(b"]),
            ("to ~", &["to main"]),
            ("{only shown}", &[]),
            ("a\\", &["a"]),
        ] {
            assert_eq!(forms(headword, "main"), expected, "{headword}");
        }
        assert!(forms(&"(a)b".repeat(40), "").len() <= MAX_FORMS);
    }

    fn cards_of(text: &str) -> Vec<(Vec<String>, &str)> {
        let cards = cards(text.as_bytes(), 0, UTF_8);
        cards
            .map(|card| (card.headwords, &text[card.start..card.end]))
            .collect()
    }

    #[test]
    fn a_file_is_cut_into_its_cards() {
        let first = "one\nuno\n\t[m1]1[/m]\n\n\t@ inner\n\ttext\n";
        let second = "two\n  2";
        let text = format!("#NAME \"x\"\n#INDEX_LANGUAGE \"y\"\n\n{first}{second}");
        let expected = [
            (vec!["one".into(), "uno".into(), "inner".into()], first),
            (vec!["two".into()], second),
        ];
        assert_eq!(cards_of(&text), expected);
        assert_eq!(cards_of("#NAME \"x\"\n"), []);
        assert_eq!(cards_of(""), []);
    }

    #[test]
    fn comments_are_no_text() {
        let text = "one{{ no }}\n\t1 {{ over\ntwo\n lines }}\nthree\n\t3\n";
        let cards = cards_of(text);
        let headwords: Vec<&str> = cards.iter().map(|(heads, _)| heads[0].as_str()).collect();
        assert_eq!(headwords, ["one", "three"]);
        let mut comments = Comments::default();
        assert_eq!(comments.removed("a\\{{{b}}c"), "a\\{c");
    }

    #[test]
    fn a_card_has_a_largest_number_of_headwords() {
        for text in ["a\n", "\t@ b\n"] {
            let text = format!("a\n{}", text.repeat(3 * MAX_HEADWORDS));
            assert_eq!(cards_of(&text)[0].0.len(), MAX_HEADWORDS);
        }
        assert_eq!(forms(&"a".repeat(1 << 20), "").len(), 0);
    }

    #[test]
    fn abbreviations_have_a_largest_number() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("a_abrv.dsl");
        let mut text = "\u{FEFF}#NAME \"a\"\n".to_string();
        for card in 0..10 {
            for head in 0..MAX_ABBREVIATIONS / 8 {
                text.push_str(&format!("{card}.{head}\n"));
            }
            text.push_str("\tmeaning\n");
        }
        std::fs::write(&file, text).unwrap();
        let found = read_abbreviations(&file).unwrap();
        assert!(found.len() <= MAX_ABBREVIATIONS, "{}", found.len());
    }
}
