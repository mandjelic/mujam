// SPDX-License-Identifier: AGPL-3.0-only

//! MDict: `NAME.mdx` with the articles, and `NAME.mdd`, `NAME.1.mdd` and so on with their pictures, sounds
//! and stylesheets.

mod container;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use encoding_rs::{UTF_16LE, UTF_8};

use crate::encoding::decode;
use crate::files::Files;
use crate::reader::{Article, Place, Reader};
use container::Container;

/// What an article consists of when it is that of another headword.
const LINK: &str = "@@@LINK=";

/// The places in all files of pictures and sounds are one row of numbers. Each file has this many.
const FILE_SIZE: u64 = 1 << 48;

pub struct Mdict {
    name: String,
    articles: Container,
    files: Vec<Container>,
    /// What the signs `` `1` `` in the articles stand for: what comes before the text behind them, and what
    /// behind it.
    styles: HashMap<String, [String; 2]>,
    beside: Files,
}

impl Mdict {
    pub fn open(path: &Path) -> Result<Mdict, String> {
        let articles = Container::open(path)?;
        let stem = path.file_stem().unwrap_or_default().to_string_lossy();
        let title = articles.attributes.get("Title").map(|title| title.trim());
        // What the tool that makes the files has written when nobody gave a title.
        let title = title.filter(|title| !title.is_empty() && !title.starts_with("Title (No HTML"));
        let styles = articles.attributes.get("StyleSheet");
        Ok(Mdict {
            name: title.unwrap_or(&stem).to_string(),
            styles: styles.map(|text| styles_of(text)).unwrap_or_default(),
            files: files_of(path)
                .iter()
                .map(|path| Container::open(path))
                .collect::<Result<_, _>>()?,
            beside: Files::new(path, &[]),
            articles,
        })
    }

    /// Puts the styles in the place of their signs.
    fn styled(&self, text: &str) -> String {
        if self.styles.is_empty() {
            return text.to_string();
        }
        let mut html = String::new();
        let mut end = "";
        let mut rest = text;
        while let Some((before, behind)) = rest.split_once('`') {
            let sign = behind.split_once('`').filter(|(number, _)| {
                !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit())
            });
            html.push_str(before);
            let Some((number, behind)) = sign else {
                html.push('`');
                rest = behind;
                continue;
            };
            html.push_str(end);
            let style = self.styles.get(number);
            html.push_str(style.map_or("", |[start, _]| start));
            end = style.map_or("", |[_, end]| end);
            rest = behind;
        }
        html + rest + end
    }
}

/// The files with pictures and sounds of the dictionary at this path.
fn files_of(path: &Path) -> Vec<PathBuf> {
    let numbered = (1..).map(|number| path.with_extension(format!("{number}.mdd")));
    let mut files = vec![path.with_extension("mdd")];
    files.retain(|file| file.is_file());
    files.extend(numbered.take_while(|file| file.is_file()));
    files
}

/// Three lines for each style: its number, what comes before the text, and what behind it.
fn styles_of(text: &str) -> HashMap<String, [String; 2]> {
    let mut lines = text.lines();
    let mut styles = HashMap::new();
    while let (Some(number), Some(start)) = (lines.next(), lines.next()) {
        let end = lines.next().unwrap_or_default();
        styles.insert(
            number.trim().to_string(),
            [start.to_string(), end.to_string()],
        );
    }
    styles
}

impl Reader for Mdict {
    fn name(&self) -> String {
        self.name.clone()
    }

    fn headwords(&self, each: &mut dyn FnMut(&str, Place)) -> Result<(), String> {
        for (key, place) in self.articles.keys()? {
            each(key.trim(), place);
        }
        Ok(())
    }

    fn article(&self, place: Place, _headword: &str) -> Result<Article, String> {
        let record = self.articles.record(place)?;
        // Some files say UTF-16 and have only their keys in it. No text in UTF-16 is right UTF-8 without a
        // zero in it.
        let is_utf_8 = self.articles.encoding == UTF_16LE
            && str::from_utf8(&record)
                .is_ok_and(|text| !text.trim_end_matches('\0').contains('\0'));
        let encoding = if is_utf_8 {
            UTF_8
        } else {
            self.articles.encoding
        };
        let text = decode(&record, encoding);
        let text = text.trim_matches(|c: char| c == '\0' || c.is_whitespace());
        Ok(match text.strip_prefix(LINK) {
            Some(target) => Article::Link(target.trim().to_string()),
            None => Article::Html(self.styled(text)),
        })
    }

    fn files(&self, each: &mut dyn FnMut(&str, Place)) -> Result<(), String> {
        for (number, file) in self.files.iter().enumerate() {
            for (name, place) in file.keys()? {
                let start = place.start + number as u64 * FILE_SIZE;
                each(&name, Place { start, ..place });
            }
        }
        Ok(())
    }

    fn file(&self, place: Place) -> Result<Vec<u8>, String> {
        let file = self.files.get((place.start / FILE_SIZE) as usize);
        let file = file.ok_or("a file with pictures and sounds is missing")?;
        let start = place.start % FILE_SIZE;
        file.record(Place { start, ..place })
    }

    fn file_beside(&self, name: &str) -> Option<Vec<u8>> {
        self.beside.read(name)
    }
}
