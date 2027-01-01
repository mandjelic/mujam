// SPDX-License-Identifier: AGPL-3.0-only

//! What the three formats have in common.

use std::fs;
use std::path::{Path, PathBuf};

use percent_encoding::{percent_decode_str, utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};

use crate::data::{read_up_to, MAX_PIECE};

/// Takes what a dictionary has under a name. An error from it ends the reading.
pub type Each<'a> = dyn FnMut(&str, Place) -> Result<(), String> + 'a;

/// Where an article is. What the two numbers mean is up to the format: most count the bytes of the
/// unpacked articles.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct Place {
    pub start: u64,
    pub length: u32,
}

/// What stands at a place.
#[derive(Debug, PartialEq)]
pub enum Article {
    /// The HTML of the article as the dictionary has it, or as it was made out of another markup.
    /// Links lead to `entry://WORD` and `sound://FILE`, and files are named as in the dictionary.
    /// `html::clean` does the rest.
    Html(String),
    /// The article is that of another headword.
    Link(String),
}

/// A dictionary in one of the formats.
pub trait Reader: Send + Sync {
    /// The name that the dictionary gives itself.
    fn name(&self) -> String;

    /// Gives every headword with the place of its article, in any order. A headword with several articles
    /// comes several times. This reads the whole dictionary, so only the index asks.
    fn headwords(&self, each: &mut Each) -> Result<(), String>;

    /// The article at a place, for the headword under which it was found.
    fn article(&self, place: Place, headword: &str) -> Result<Article, String>;

    /// Gives every file inside the dictionary with its place, for the index.
    fn files(&self, _each: &mut Each) -> Result<(), String> {
        Ok(())
    }

    /// A file inside the dictionary. It was given by `files`.
    fn file(&self, _place: Place) -> Result<Vec<u8>, String> {
        Err("this dictionary has no files".to_string())
    }

    /// A picture, sound or stylesheet that lies beside the dictionary. `None` when there is no such file.
    fn file_beside(&self, name: &str) -> Option<Vec<u8>>;
}

/// The file `name` in a folder. The name comes out of a dictionary, so it must not lead out of the
/// folder.
pub fn file_in(folder: &Path, name: &str) -> Option<Vec<u8>> {
    let mut path = folder.to_path_buf();
    for part in parts(name)? {
        path.push(part);
    }
    // Opening a pipe would wait for ever.
    if !path.is_file() {
        return None;
    }
    read_up_to(MAX_PIECE, fs::File::open(path).ok()?).ok()
}

/// The folders and the name in a path that a dictionary has written, `None` when it is not a plain path
/// downwards. Dictionaries were made on Windows and write `\` as well.
pub fn parts(name: &str) -> Option<Vec<&str>> {
    let parts = name.split(['/', '\\']);
    let parts: Vec<&str> = parts
        .filter(|part| !part.is_empty() && *part != ".")
        .collect();
    // Windows leaves out dots and spaces at the end of a name, so `.. ` is `..` there.
    let is_plain =
        |part: &&str| !part.trim_matches(['.', ' ']).is_empty() && !part.contains([':', '\0']);
    (!parts.is_empty() && parts.iter().all(is_plain)).then_some(parts)
}

/// Another file of the same dictionary: `book.syn` for `book.ifo`. The first ending that exists counts.
pub fn sibling(path: &Path, endings: &[&str]) -> Option<PathBuf> {
    let name = path.file_stem()?.to_str()?;
    let names = endings.iter().map(|ending| format!("{name}{ending}"));
    beside(path, &names.collect::<Vec<_>>())
}

/// The first of these files that lies beside the dictionary. `BOOK.MDX` from Windows can have a `Book.mdd`.
pub fn beside(path: &Path, names: &[String]) -> Option<PathBuf> {
    let mut paths = names.iter().map(|name| path.with_file_name(name));
    if let Some(found) = paths.find(|path| path.is_file()) {
        return Some(found);
    }
    let files = fs::read_dir(path.parent()?).ok()?.flatten();
    let files = files.filter_map(|file| {
        let name = file.file_name().to_str()?.to_lowercase();
        Some((name, file.path()))
    });
    let files: Vec<(String, PathBuf)> = files.collect();
    let mut found = names.iter().filter_map(|name| {
        let name = name.to_lowercase();
        files.iter().find(|(other, _)| *other == name)
    });
    found
        .find(|(_, path)| path.is_file())
        .map(|(_, path)| path.clone())
}

const IN_ADDRESS: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~')
    .remove(b'/');

/// Encodes a word or a file name for an address. It needs no escaping in HTML after that.
pub fn encoded(text: &str) -> String {
    utf8_percent_encode(text, IN_ADDRESS).to_string()
}

/// The reverse. What is not encoded stays as it is.
pub fn decoded(address: &str) -> String {
    percent_decode_str(address).decode_utf8_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_cannot_lead_out_of_the_folder() {
        assert_eq!(parts("\\img\\a.png"), Some(vec!["img", "a.png"]));
        assert_eq!(parts("./a b/c"), Some(vec!["a b", "c"]));
        for name in [
            "",
            "/",
            "../a",
            "a/../../b",
            "C:\\a",
            "a\\..\\..",
            "a\0",
            ".. /a",
            "a/. ./b",
        ] {
            assert_eq!(parts(name), None, "{name}");
        }
    }

    #[test]
    fn capitals_do_not_count_in_the_names_of_a_dictionary() {
        let folder = tempfile::tempdir().unwrap();
        let path = |name: &str| folder.path().join(name);
        fs::write(path("Book.IDX.gz"), "").unwrap();
        fs::write(path("Book.MDD"), "").unwrap();
        let has = |endings: &[&str]| sibling(&path("BOOK.ifo"), endings).is_some();
        assert!(has(&[".idx", ".idx.gz"]));
        assert!(has(&[".mdd"]));
        assert!(!has(&[".syn"]));
    }

    #[test]
    fn an_address_can_hold_every_text() {
        for text in ["كِتَاب", "a b?#%/\"'<&", "50%"] {
            let address = encoded(text);
            let is_plain = |c: char| c.is_ascii_alphanumeric() || "-._~/%".contains(c);
            assert!(address.chars().all(is_plain), "{address}");
            assert_eq!(decoded(&address), text);
        }
        assert_eq!(decoded("100%.png"), "100%.png");
    }
}
