// SPDX-License-Identifier: AGPL-3.0-only

//! The formats of dictionaries, and how to recognize them.

use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::dsl::Dsl;
use crate::mdict::Mdict;
use crate::reader::Reader;
use crate::stardict::StarDict;

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
pub enum Format {
    StarDict,
    #[serde(rename = "DSL")]
    Dsl,
    #[serde(rename = "MDX")]
    Mdict,
}

impl Format {
    /// The format of a dictionary with this path. `None` for other files, and for those that belong to a
    /// dictionary but do not name it.
    pub fn of(path: &Path) -> Option<Format> {
        let name = path.file_name()?.to_string_lossy().to_lowercase();
        let unpacked = name.strip_suffix(".dz");
        let (stem, ending) = unpacked.unwrap_or(&name).rsplit_once('.')?;
        let is_packed = unpacked.is_some();
        match ending {
            // macOS puts `._book.mdx` beside `book.mdx`.
            _ if name.starts_with('.') => None,
            "ifo" if !is_packed => Some(Format::StarDict),
            "mdx" if !is_packed => Some(Format::Mdict),
            "dsl" if !stem.ends_with("_abrv") => Some(Format::Dsl),
            _ => None,
        }
    }

    pub fn open(self, path: &Path) -> Result<Box<dyn Reader>, String> {
        Ok(match self {
            Format::StarDict => Box::new(StarDict::open(path)?),
            Format::Dsl => Box::new(Dsl::open(path)?),
            Format::Mdict => Box::new(Mdict::open(path)?),
        })
    }

    /// The files out of which the index is made, in alphabetical order. When one of them changes, the
    /// index is no longer right.
    pub fn sources(self, path: &Path) -> Vec<PathBuf> {
        if self == Format::Dsl {
            return vec![path.to_path_buf()];
        }
        // `book.ifo`, `book.idx`, `book.dict.dz`; `book.mdx`, `book.mdd`, `book.1.mdd`.
        let stem = path.file_stem().unwrap_or_default().to_string_lossy();
        let start = format!("{stem}.").to_lowercase();
        let files = path.parent().map(fs::read_dir).into_iter().flatten();
        let files = files.flatten().flatten().map(|file| file.path());
        let belongs = |file: &PathBuf| {
            let name = file.file_name().and_then(OsStr::to_str);
            name.is_some_and(|name| name.to_lowercase().starts_with(&start)) && file.is_file()
        };
        let mut files: Vec<PathBuf> = files.filter(belongs).collect();
        files.sort();
        files
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dictionary_is_recognized_by_its_name() {
        for (name, format) in [
            ("a.ifo", Some(Format::StarDict)),
            ("a.IFO", Some(Format::StarDict)),
            ("a.dsl", Some(Format::Dsl)),
            ("a.dsl.dz", Some(Format::Dsl)),
            ("a_abrv.dsl", None),
            ("a_abrv.dsl.dz", None),
            ("a.mdx", Some(Format::Mdict)),
            ("a.mdd", None),
            ("a.dict.dz", None),
            ("a.dsl.files.zip", None),
            ("._a.mdx", None),
        ] {
            assert_eq!(
                Format::of(&Path::new("folder").join(name)),
                format,
                "{name}"
            );
        }
    }
}
