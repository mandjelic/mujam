// SPDX-License-Identifier: AGPL-3.0-only

//! What all dictionaries have for a word.

use std::collections::HashSet;
use std::ops::Range;
use std::panic::{self, AssertUnwindSafe};
use std::sync::Arc;
use std::time::{Duration, Instant};

use arabic::forms::{self, Form, Kind};
use arabic::headwords::{Headwords, DAMAGED};
use arabic::resolve::Word;
use arabic::text::{html_escape, is_mark, skeleton};
use serde::Serialize;
use unicode_normalization::UnicodeNormalization;

use crate::data::MAX_HTML;
use crate::fit::{self, Class, Section, Wanted};
use crate::format::Format;
use crate::html;
use crate::index::{key, Index, MAX_ARTICLES};
use crate::library::{Dictionary, Library, State};
use crate::reader::{Article, Place, Reader};

/// How many links from one article to the next are followed.
const LINKS: usize = 5;

/// A dictionary may take this long for a lookup. That is enough for a disk that has to start first. Only a
/// dictionary that was made for it needs more.
const TIME: Duration = Duration::from_secs(20);

/// A picture, sound or font may not be larger than this. A page can ask for many at the same time.
const MAX_FILE: usize = 1 << 25;

/// What a dictionary may still read for a lookup.
struct Budget {
    until: Instant,
    articles: usize,
    /// In bytes of HTML.
    length: usize,
}

/// An article for the window.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Entry {
    /// The id of the dictionary.
    pub dictionary: String,
    /// The headword as the dictionary spells it.
    pub headword: String,
    /// Without scripts, and with the addresses that `html.rs` describes.
    pub html: String,
    /// Whether it is about the word that was looked up. If not, it is about another word with the same
    /// letters, or about the whole root.
    pub matches: bool,
    /// Whether it was found under the root of the word and not under the word itself.
    pub of_root: bool,
}

/// A headword to read in one dictionary.
struct Found {
    headword: String,
    /// Whether it is a verb with a pronoun behind it.
    has_object: bool,
    /// Whether its article belongs to the answer whatever is in it.
    always: bool,
    of_root: bool,
}

impl Library {
    /// The articles about a reading of a word. They come in the user's order of the dictionaries, and in
    /// each of these the ones that match come first. Those about the root only come `with_root`. There are
    /// none when the word has no such reading.
    pub fn lookup(&self, word: &Word, reading: usize, with_root: bool) -> Vec<Entry> {
        if reading >= word.analyzed.readings.len() {
            return Vec::new();
        }
        let state = self.state();
        let wanted = wanted(word, reading);
        let find = Find::Reading(word, reading);
        with_forms(&state, &wanted, &find, |forms, dictionary| {
            let forms = forms.iter().filter(|form| {
                (form.kind != Kind::VerbWithObject || dictionary.index.about.name.contains("Lane"))
                    && (with_root || !matches!(form.kind, Kind::Root | Kind::RootNotation))
            });
            let found = forms.map(|form| Found {
                headword: form.headword.to_string(),
                has_object: form.kind == Kind::VerbWithObject,
                always: false,
                of_root: matches!(form.kind, Kind::Root | Kind::RootNotation),
            });
            found.collect()
        })
    }

    /// The articles for a text as it is: for a root, for a link in an article, for a phrase or for a word
    /// in another language. Vowel marks and capitals need not be right.
    pub fn search(&self, text: &str) -> Vec<Entry> {
        let text: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let text: String = text.nfc().collect();
        let state = self.state();
        let wanted = Wanted {
            lemma: text.clone(),
            class: None,
            is_plural: false,
            root: None,
        };
        let find = Find::Text(&text);
        with_forms(&state, &wanted, &find, |forms, dictionary| {
            let mut found: Vec<Found> = Vec::new();
            let group = dictionary.index.group(&key(&text)).into_iter();
            found.extend(group.map(|headword| Found {
                headword: headword.text.to_string(),
                has_object: false,
                always: false,
                of_root: false,
            }));
            found.sort_by_key(|found| found.headword != text);
            for form in forms {
                if !found.iter().any(|found| found.headword == form.headword) {
                    found.push(Found {
                        headword: form.headword.to_string(),
                        has_object: false,
                        always: form.kind == Kind::RootNotation,
                        of_root: false,
                    });
                }
            }
            found
        })
    }

    /// Words that begin so, for the list under the search field: without vowel marks, the short ones
    /// first.
    pub fn suggest(&self, start: &str, limit: usize) -> Vec<String> {
        let state = self.state();
        let start = key(start);
        if start.is_empty() {
            return Vec::new();
        }
        let mut words: HashSet<String> = HashSet::new();
        for dictionary in &state.active {
            let found = guarded(|| Ok(dictionary.index.keys_from(&start, limit)));
            words.extend(found.unwrap_or_default());
        }
        let mut words: Vec<(usize, String)> = words
            .into_iter()
            .map(|word| (word.chars().count(), word))
            .collect();
        words.sort();
        words.truncate(limit);
        words.into_iter().map(|(_, word)| word).collect()
    }

    /// A picture, a sound or a stylesheet of a dictionary, with its media type. `name` is what stands
    /// behind the id in an address, without percent signs.
    pub fn resource(&self, id: &str, name: &str) -> Option<(Vec<u8>, &'static str)> {
        let state = self.state();
        let dictionary = state.dictionary(id)?;
        let content = guarded(|| {
            let reader = dictionary.reader()?;
            match dictionary.index.file(name) {
                Some(place) if place.length as usize > MAX_FILE => Ok(None),
                Some(place) => reader.file(place).map(Some),
                None => Ok(reader.file_beside(name)),
            }
        });
        let content = content.ok()?.filter(|content| content.len() <= MAX_FILE)?;
        let media_type = media_type(name, &content);
        if media_type == "text/css" {
            let css = html::css_addresses(&String::from_utf8_lossy(&content), id);
            return Some((css.into_bytes(), media_type));
        }
        Some((content, media_type))
    }
}

/// A damaged index file makes a function panic. That must not take the other dictionaries with it.
fn guarded<T>(read: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    let result = panic::catch_unwind(AssertUnwindSafe(read));
    result.unwrap_or_else(|_| Err(format!("{DAMAGED}. Scan the folders again.")))
}

fn wanted(word: &Word, reading: usize) -> Wanted {
    let found = &word.analyzed.readings[reading];
    let mut lexemes = word.analyzed.lexemes.iter();
    // The first lexeme of a reading is the one that its word form was taken from.
    let lexeme = lexemes.find(|lexeme| {
        lexeme.pos == found.pos && found.lexemes.iter().any(|name| name == lexeme.lexfull)
    });
    let root = match word.root_spellings(reading).as_slice() {
        [root] => Some(root.to_string()),
        _ => None,
    };
    Wanted {
        lemma: found.lemma.clone(),
        class: Class::of(&found.pos),
        is_plural: lexeme.is_some_and(|lexeme| lexeme.number == "p"),
        root,
    }
}

/// What the headwords are for.
enum Find<'a> {
    Reading(&'a Word<'a>, usize),
    Text(&'a str),
}

impl Find<'_> {
    fn forms<'h>(&self, headwords: &'h Headwords) -> Vec<Form<'h>> {
        match self {
            Find::Reading(word, reading) => forms::of_reading(headwords, word, *reading),
            Find::Text(text) => forms::of_text(headwords, text),
        }
    }
}

/// The entries for the forms of a word. `choose` gives the headwords to read in a dictionary out of the forms
/// that it has.
fn with_forms(
    state: &State,
    wanted: &Wanted,
    find: &Find,
    choose: impl Fn(&[&Form], &Dictionary) -> Vec<Found>,
) -> Vec<Entry> {
    let all = guarded(|| Ok(find.forms(&state.headwords)));
    entries(state, wanted, |place, dictionary| {
        let Ok(all) = &all else {
            // The index of one of them is damaged. Each on its own, only that one has no answer.
            let own = Headwords::new(vec![Arc::clone(&dictionary.index.words)]);
            return choose(&find.forms(&own).iter().collect::<Vec<_>>(), dictionary);
        };
        let forms = all.iter().filter(|form| form.dictionaries.contains(&place));
        choose(&forms.collect::<Vec<_>>(), dictionary)
    })
}

/// Reads the headwords that `find` gives for each dictionary.
fn entries(
    state: &State,
    wanted: &Wanted,
    find: impl Fn(usize, &Dictionary) -> Vec<Found>,
) -> Vec<Entry> {
    let mut entries = Vec::new();
    for (place, dictionary) in state.active.iter().enumerate() {
        let read = || {
            let budget = Budget {
                until: Instant::now() + TIME,
                articles: MAX_ARTICLES,
                length: MAX_HTML,
            };
            of_dictionary(dictionary, wanted, find(place, dictionary), budget)
        };
        match guarded(read) {
            Ok(found) => entries.extend(found),
            Err(error) => entries.push(Entry {
                dictionary: dictionary.id.clone(),
                headword: String::new(),
                html: format!("<p class=\"problem\">{}</p>", html_escape(&error)),
                matches: true,
                of_root: false,
            }),
        }
    }
    entries
}

fn of_dictionary(
    dictionary: &Dictionary,
    wanted: &Wanted,
    found: Vec<Found>,
    mut budget: Budget,
) -> Result<Vec<Entry>, String> {
    if found.is_empty() {
        return Ok(Vec::new());
    }
    let reader = dictionary.reader()?;
    let mut seen_places = HashSet::new();
    let mut seen_articles = HashSet::new();
    let mut sections: Vec<Section> = Vec::new();
    // For each article how it was found, and where its sections are.
    let mut origins: Vec<(&Found, Range<usize>)> = Vec::new();
    for from in &found {
        let headword = &from.headword;
        let index = &dictionary.index;
        for (heading, html) in articles(reader, index, headword, &mut seen_places, &mut budget)? {
            if !seen_articles.insert(content(&html, headword).to_string()) {
                continue;
            }
            budget.check_time(headword)?;
            let document = html::clean(&html, &dictionary.id);
            let is_dsl = dictionary.format == Format::Dsl;
            let first = sections.len();
            let parts = fit::sections(&document, &heading, is_dsl, wanted).into_iter();
            sections.extend(parts.map(|part| {
                if from.has_object {
                    part.without_object()
                } else {
                    part
                }
            }));
            origins.push((from, first..sections.len()));
        }
    }
    let best = fit::best(&sections, wanted);
    let mut entries = Vec::new();
    for matches in [true, false] {
        for (from, range) in &origins {
            let parts = range
                .clone()
                .filter(|&at| (best[at] || from.always) == matches);
            let parts: Vec<&Section> = parts.map(|at| &sections[at]).collect();
            let Some(first) = parts.first() else { continue };
            let html: String = parts.iter().map(|part| part.html.as_str()).collect();
            entries.push(Entry {
                dictionary: dictionary.id.clone(),
                headword: from.headword.clone(),
                html: first.styles.to_string() + &html,
                matches,
                of_root: from.of_root,
            });
        }
    }
    Ok(entries)
}

/// What tells articles apart. Some dictionaries have the same article under two spellings, each time with that
/// spelling in front of it.
fn content<'a>(html: &'a str, headword: &str) -> &'a str {
    let html = html.trim();
    match html.split_once(char::is_whitespace) {
        Some((first, rest)) if skeleton(first) == skeleton(headword) => rest.trim_start(),
        _ => html,
    }
}

impl Budget {
    fn check_time(&self, headword: &str) -> Result<(), String> {
        if Instant::now() > self.until {
            return Err(format!("the articles of {headword} take too long"));
        }
        Ok(())
    }

    fn take_length(&mut self, length: usize, headword: &str) -> Result<(), String> {
        let left = self.length.checked_sub(length);
        self.length = left.ok_or_else(|| format!("the articles of {headword} are too long"))?;
        Ok(())
    }
}

/// The articles of a headword, each with the spelling that says most about it. Links are followed inside
/// the dictionary. When there are more articles than the budget has, the others are left out.
fn articles(
    reader: &dyn Reader,
    index: &Index,
    headword: &str,
    seen: &mut HashSet<Place>,
    budget: &mut Budget,
) -> Result<Vec<(String, String)>, String> {
    let mut articles = Vec::new();
    let mut names = vec![headword.to_string()];
    let mut known: HashSet<String> = HashSet::new();
    for _ in 0..=LINKS {
        let mut linked = Vec::new();
        for name in &names {
            budget.check_time(headword)?;
            for place in index.places(name) {
                if !seen.insert(place) {
                    continue;
                }
                if budget.articles == 0 {
                    return Ok(articles);
                }
                budget.articles -= 1;
                budget.check_time(headword)?;
                if place.length as usize > MAX_HTML {
                    return Err(format!("the articles of {headword} are too long"));
                }
                match reader.article(place, name)? {
                    Article::Html(html) => {
                        budget.take_length(html.len(), headword)?;
                        let says_more = name.contains(is_mark) && !headword.contains(is_mark);
                        let is_same = skeleton(name) == skeleton(headword);
                        let heading = if says_more && is_same { name } else { headword };
                        articles.push((heading.to_string(), html));
                    }
                    Article::Link(target) => {
                        let target: String = target.trim().nfc().collect();
                        let targets = if index.places(&target).is_empty() {
                            let group = index.group(&key(&target)).into_iter();
                            group.map(|headword| headword.text.to_string()).collect()
                        } else {
                            vec![target]
                        };
                        for target in targets {
                            if known.insert(target.clone()) {
                                linked.push(target);
                            }
                        }
                    }
                }
            }
        }
        if linked.is_empty() {
            break;
        }
        names = linked;
    }
    Ok(articles)
}

fn media_type(name: &str, content: &[u8]) -> &'static str {
    let ending = name.rsplit('.').next().unwrap_or_default();
    match ending.to_ascii_lowercase().as_str() {
        "css" => "text/css",
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        "tif" | "tiff" => "image/tiff",
        "mp3" => "audio/mpeg",
        "ogg" | "oga" | "opus" | "spx" => "audio/ogg",
        "wav" => "audio/wav",
        "m4a" | "aac" => "audio/mp4",
        "flac" => "audio/flac",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        // Files without a usable ending.
        _ if content.starts_with(b"\x89PNG") => "image/png",
        _ if content.starts_with(b"\xFF\xD8") => "image/jpeg",
        _ if content.starts_with(b"GIF8") => "image/gif",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_spelling_in_front_of_an_article_does_not_count() {
        // The marks can be in another order than in the headword.
        let marked = content("كُتَّابٌ\r\nكُتَّابٌ , see", "كُتَّابٌ");
        assert_eq!(content("كتاب\r\nكُتَّابٌ , see", "كتاب"), marked);
        assert_eq!(content("a book", "كتاب"), "a book");
    }

    #[test]
    fn files_have_a_media_type() {
        assert_eq!(media_type("a/b.JPG", b""), "image/jpeg");
        assert_eq!(media_type("picture", b"\x89PNG\r\n"), "image/png");
        assert_eq!(media_type("nothing", b"text"), "application/octet-stream");
    }
}
