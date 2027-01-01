// SPDX-License-Identifier: AGPL-3.0-only

//! StarDict: `NAME.ifo` says what the dictionary is, `NAME.idx` has the headwords with the places of their
//! articles, `NAME.dict` the articles, and `NAME.syn` more headwords for the articles of others.
//!
//! The format is described in `doc/StarDictFileFormat` of StarDict. All numbers are big-endian.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use arabic::text::html_escape;

use crate::data::{cannot_read, read_all, read_up_to, Data, MAX_HTML};
use crate::reader::{encoded, file_in, sibling, Article, Each, Place, Reader};

/// The file that describes the dictionary may not be longer than this. Real ones have some kilobytes.
const MAX_IFO: u64 = 1 << 24;

pub struct StarDict {
    ifo: PathBuf,
    name: String,
    data: Data,
    /// The kinds of the parts that every article has. Without it each article names its own.
    kinds: Option<Vec<u8>>,
    /// Whether the places of the articles are numbers of 64 bits.
    has_long_places: bool,
}

impl StarDict {
    pub fn open(ifo: &Path) -> Result<StarDict, String> {
        let text = fs::File::open(ifo).and_then(|file| read_up_to(MAX_IFO, file));
        let text = text.map_err(|error| cannot_read(ifo, &error))?;
        let text = String::from_utf8_lossy(&text);
        let text = text.trim_start_matches('\u{FEFF}');
        if !text.starts_with("StarDict's dict ifo file") {
            return Err(format!("{} is no StarDict file", ifo.display()));
        }
        let fields = text.lines().filter_map(|line| line.split_once('='));
        let fields: HashMap<&str, &str> = fields
            .map(|(key, value)| (key.trim(), value.trim()))
            .collect();
        let dict = sibling(ifo, &[".dict", ".dict.dz"])
            .ok_or_else(|| format!("the file with the articles of {} is missing", ifo.display()))?;
        let stem = ifo.file_stem().unwrap_or_default().to_string_lossy();
        let name = fields.get("bookname").filter(|name| !name.is_empty());
        Ok(StarDict {
            name: name.map_or_else(|| stem.into_owned(), ToString::to_string),
            data: Data::open(&dict)?,
            kinds: fields
                .get("sametypesequence")
                .filter(|kinds| !kinds.is_empty())
                .map(|kinds| kinds.as_bytes().to_vec()),
            has_long_places: fields.get("idxoffsetbits") == Some(&"64"),
            ifo: ifo.to_path_buf(),
        })
    }

    fn read(&self, endings: &[&str]) -> Result<Option<Vec<u8>>, String> {
        let Some(path) = sibling(&self.ifo, endings) else {
            return Ok(None);
        };
        let content = read_all(&path).map_err(|error| cannot_read(&path, &error))?;
        Ok(Some(content))
    }

    /// The next entry of the index.
    fn entry<'a>(&self, rest: &mut &'a [u8]) -> Option<(&'a [u8], Place)> {
        let word = text(rest)?;
        let start = number(rest, if self.has_long_places { 8 } else { 4 })?;
        let length = number(rest, 4)? as u32;
        Some((word, Place { start, length }))
    }

    fn damaged(&self) -> String {
        format!("the index of {} is damaged", self.ifo.display())
    }
}

/// A text up to the zero behind it.
fn text<'a>(rest: &mut &'a [u8]) -> Option<&'a [u8]> {
    let length = rest.iter().position(|&byte| byte == 0)?;
    let text = &rest[..length];
    *rest = &rest[length + 1..];
    Some(text)
}

fn number(rest: &mut &[u8], bytes: usize) -> Option<u64> {
    let (number, behind) = rest.split_at_checked(bytes)?;
    *rest = behind;
    Some(
        number
            .iter()
            .fold(0, |sum, &byte| sum << 8 | u64::from(byte)),
    )
}

impl Reader for StarDict {
    fn name(&self) -> String {
        self.name.clone()
    }

    fn headwords(&self, each: &mut Each) -> Result<(), String> {
        let index = self.read(&[".idx", ".idx.gz", ".idx.dz"])?;
        let index = index.ok_or_else(|| self.damaged())?;
        let mut rest = index.as_slice();
        let mut places = Vec::new();
        while !rest.is_empty() {
            let entry = self.entry(&mut rest);
            let (word, place) = entry.ok_or_else(|| self.damaged())?;
            each(&String::from_utf8_lossy(word), place)?;
            places.push(place);
        }
        let synonyms = self
            .read(&[".syn", ".syn.dz", ".syn.gz"])?
            .unwrap_or_default();
        let mut rest = synonyms.as_slice();
        while !rest.is_empty() {
            let word = text(&mut rest).ok_or_else(|| self.damaged())?;
            let article = number(&mut rest, 4).ok_or_else(|| self.damaged())?;
            // Some tools have written numbers that no article has.
            if let Some(&place) = places.get(article as usize) {
                each(&String::from_utf8_lossy(word), place)?;
            }
        }
        Ok(())
    }

    fn article(&self, place: Place, headword: &str) -> Result<Article, String> {
        let bytes = self.data.read(place.start, place.length as usize)?;
        let heading = html_escape(headword);
        let mut html = format!("<h3 class=\"headword\" dir=\"auto\">{heading}</h3>");
        for (kind, content) in parts(&bytes, self.kinds.as_deref()) {
            html.push_str(&part(kind, content));
            if html.len() > MAX_HTML {
                return Err("an article is too long".to_string());
            }
        }
        Ok(Article::Html(html))
    }

    fn file_beside(&self, name: &str) -> Option<Vec<u8>> {
        let folder = self.ifo.parent()?;
        file_in(&folder.join("res"), name).or_else(|| file_in(folder, name))
    }
}

/// The parts of an article with their kinds. A kind in a small letter is a text, and a zero stands behind
/// it. One in a capital letter is a file, and its length stands in front of it. Neither is there for the
/// last part when the kinds are the same for all articles.
fn parts<'a>(mut bytes: &'a [u8], kinds: Option<&[u8]>) -> Vec<(u8, &'a [u8])> {
    let mut parts = Vec::new();
    let mut kinds_left = kinds;
    loop {
        let kind = match &mut kinds_left {
            Some(kinds) => match kinds.split_first() {
                Some((&kind, behind)) => {
                    *kinds = behind;
                    kind
                }
                None => break,
            },
            None => match bytes.split_first() {
                Some((&kind, behind)) => {
                    bytes = behind;
                    kind
                }
                None => break,
            },
        };
        if kinds_left.is_some_and(<[u8]>::is_empty) {
            parts.push((kind, bytes));
            break;
        }
        let content = if kind.is_ascii_uppercase() {
            let length = number(&mut bytes, 4).unwrap_or(0) as usize;
            let (content, behind) = bytes.split_at(length.min(bytes.len()));
            bytes = behind;
            content
        } else {
            // The zero behind the last text of an article is sometimes missing.
            text(&mut bytes).unwrap_or_else(|| std::mem::take(&mut bytes))
        };
        parts.push((kind, content));
    }
    parts
}

/// The HTML of a part. Sounds and pictures inside the file of articles are left out; nobody seems to
/// make them.
fn part(kind: u8, content: &[u8]) -> String {
    let content = String::from_utf8_lossy(content);
    let content = content.trim_end_matches('\0');
    match kind {
        b'h' | b'g' => {
            // Many dictionaries were made out of plain text and have bare line breaks. In real HTML most
            // stand behind a tag, and there they mean nothing.
            let is_plain =
                content.contains('\n') && ![">\n", ">\r\n"].iter().any(|end| content.contains(end));
            let lines = if is_plain { " sd-lines" } else { "" };
            let kind = kind as char;
            format!("<div class=\"sd-{kind}{lines}\" dir=\"auto\">{content}</div>")
        }
        b'x' => format!("<div class=\"sd-x\" dir=\"auto\">{}</div>", xdxf(content)),
        b'm' | b'l' | b'k' | b'w' | b'n' => plain(content),
        b't' | b'y' => format!("<div class=\"sd-t\">[{}]</div>", html_escape(content)),
        b'r' => content.lines().filter_map(resource).collect(),
        _ => String::new(),
    }
}

/// Every line gets its own direction. What is too long for an article ends behind the limit.
fn plain(text: &str) -> String {
    let mut html = String::new();
    for line in text.lines() {
        let line = html_escape(line);
        html.push_str(&format!("<div class=\"sd-m\" dir=\"auto\">{line}</div>"));
        if html.len() > MAX_HTML {
            break;
        }
    }
    html
}

/// A line of a list of files: `img:folder/a.png`, `snd:a.mp3`.
fn resource(line: &str) -> Option<String> {
    let (kind, name) = line.trim().split_once(':')?;
    let address = encoded(name);
    match kind {
        "img" => Some(format!("<img src=\"{address}\" alt=\"\">")),
        "snd" => Some(format!(
            "<a class=\"sound\" href=\"sound://{address}\"></a>"
        )),
        _ => None,
    }
}

/// The tags of XDXF that are no HTML. The others stay and get their looks from the stylesheet. Line
/// breaks count in this markup.
fn xdxf(text: &str) -> String {
    let mut html = String::new();
    let mut rest = text;
    while let Some(start) = rest.find("<kref") {
        let Some((tag, behind)) = rest[start..].split_once('>') else {
            break;
        };
        let (word, behind) = behind.split_once("</kref>").unwrap_or((behind, ""));
        html.push_str(&rest[..start]);
        // `<kref k="word">shown</kref>` leads to another word than the one that is shown.
        let target = tag
            .split_once("k=\"")
            .and_then(|(_, value)| value.split_once('"'));
        let target = target.map_or(word, |(target, _)| target);
        let target = target.replace("&amp;", "&").replace("&apos;", "'");
        let address = encoded(target.trim());
        html.push_str(&format!("<a href=\"entry://{address}\">{word}</a>"));
        rest = behind;
    }
    html.push_str(rest);
    html.replace("<c c=\"", "<font color=\"")
        .replace("<c>", "<font color=\"darkgreen\">")
        .replace("</c>", "</font>")
        .replace('\n', "<br>")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Writes a dictionary with these articles and synonyms, and opens it.
    fn dictionary(
        folder: &Path,
        kinds: &str,
        articles: &[(&str, &[u8])],
        synonyms: &[(&str, u32)],
    ) -> StarDict {
        let path = |ending: &str| folder.join(format!("a.b{ending}"));
        let (mut index, mut dict, mut syn) = (Vec::new(), Vec::new(), Vec::new());
        for (word, article) in articles {
            index.extend([word.as_bytes(), b"\0"].concat());
            index.extend((dict.len() as u32).to_be_bytes());
            index.extend((article.len() as u32).to_be_bytes());
            dict.extend(*article);
        }
        for (word, number) in synonyms {
            syn.extend([word.as_bytes(), b"\0", &number.to_be_bytes()].concat());
        }
        let kinds = match kinds {
            "" => String::new(),
            _ => format!("sametypesequence={kinds}\n"),
        };
        let ifo = format!("StarDict's dict ifo file\nversion=2.4.2\nbookname = A book\n{kinds}");
        fs::write(path(".ifo"), ifo).unwrap();
        fs::write(path(".idx"), index).unwrap();
        fs::write(path(".dict"), dict).unwrap();
        fs::write(path(".syn"), syn).unwrap();
        StarDict::open(&path(".ifo")).unwrap()
    }

    /// The headwords with their articles.
    fn articles(dictionary: &StarDict) -> Vec<(String, String)> {
        let mut found = Vec::new();
        let result = dictionary.headwords(&mut |word, place| {
            let Ok(Article::Html(html)) = dictionary.article(place, word) else {
                panic!("{word} has no article");
            };
            let heading = format!("<h3 class=\"headword\" dir=\"auto\">{word}</h3>");
            let html = html.strip_prefix(&heading).unwrap();
            found.push((word.to_string(), html.to_string()));
            Ok(())
        });
        result.unwrap();
        found
    }

    #[test]
    fn bare_line_breaks_are_shown() {
        for (text, class) in [
            ("type\nwrite", "sd-h sd-lines"),
            ("<p>type</p>\n<p>write\nagain</p>", "sd-h"),
            ("type", "sd-h"),
        ] {
            let expected = format!("<div class=\"{class}\" dir=\"auto\">{text}</div>");
            assert_eq!(part(b'h', text.as_bytes()), expected);
        }
    }

    #[test]
    fn the_headwords_and_their_articles() {
        let folder = tempfile::tempdir().unwrap();
        let entries: &[(&str, &[u8])] = &[("كتاب", b"<b>book</b>"), ("قلم", b"pen")];
        let synonyms = [("كُتُب", 0), ("nothing", 7)];
        let dictionary = dictionary(folder.path(), "h", entries, &synonyms);
        assert_eq!(dictionary.name(), "A book");
        let html = |text| format!("<div class=\"sd-h\" dir=\"auto\">{text}</div>");
        let expected = [
            ("كتاب", html("<b>book</b>")),
            ("قلم", html("pen")),
            ("كُتُب", html("<b>book</b>")),
        ];
        assert_eq!(
            articles(&dictionary),
            expected.map(|(word, html)| (word.to_string(), html))
        );
    }

    #[test]
    fn an_article_can_have_several_parts() {
        let texts = "<div class=\"sd-t\">[a]</div><div class=\"sd-m\" dir=\"auto\">b &lt;</div>\
                     <div class=\"sd-m\" dir=\"auto\">c</div>";
        for (kinds, article) in [
            ("tm", &b"a\0b <\nc"[..]),
            ("", b"ta\0mb <\nc\0"),
            ("", b"ta\0W\0\0\0\x02\0\0mb <\nc"),
            ("tWm", b"a\0\0\0\0\x02xxb <\nc"),
        ] {
            let folder = tempfile::tempdir().unwrap();
            let dictionary = dictionary(folder.path(), kinds, &[("w", article)], &[]);
            assert_eq!(
                articles(&dictionary),
                [("w".to_string(), texts.to_string())]
            );
        }
    }

    #[test]
    fn a_damaged_index_is_an_error() {
        let folder = tempfile::tempdir().unwrap();
        let dictionary = dictionary(folder.path(), "m", &[("word", b"text")], &[("other", 0)]);
        for (file, length) in [("a.b.syn", 8), ("a.b.idx", 12)] {
            let path = folder.path().join(file);
            let content = fs::read(&path).unwrap();
            fs::write(&path, &content[..length]).unwrap();
            let error = dictionary.headwords(&mut |_, _| Ok(())).unwrap_err();
            assert!(error.ends_with("a.b.ifo is damaged"), "{error}");
        }
    }

    #[test]
    fn the_markup_of_xdxf() {
        assert_eq!(
            xdxf("<c c=\"red\">a</c>\n<kref>b c</kref> <kref k=\"d\">e</kref>"),
            "<font color=\"red\">a</font><br><a href=\"entry://b%20c\">b c</a> \
             <a href=\"entry://d\">e</a>"
        );
    }

    #[test]
    fn an_article_does_not_become_endless() {
        let lines = b"\n".repeat(MAX_HTML / 20);
        let parts = b"h\0".repeat(MAX_HTML / 20);
        for (kinds, article) in [("m", lines), ("", parts)] {
            let folder = tempfile::tempdir().unwrap();
            let length = article.len() as u32;
            let dictionary = dictionary(folder.path(), kinds, &[("w", &article)], &[]);
            let found = dictionary.article(Place { start: 0, length }, "w");
            assert!(found.is_err(), "{kinds}");
        }
    }
}
