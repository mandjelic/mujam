// SPDX-License-Identifier: AGPL-3.0-only

//! The pictures and sounds that lie beside a dictionary: in a folder, or in a ZIP file.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use unicode_normalization::UnicodeNormalization;
use zip::ZipArchive;

use crate::reader::{file_in, parts};

pub struct Files {
    folders: Vec<PathBuf>,
    archives: Vec<Archive>,
}

struct Archive {
    path: PathBuf,
    /// Opened when a file is asked for the first time. `None` when it cannot be read.
    opened: OnceLock<Option<Opened>>,
}

struct Opened {
    archive: Mutex<ZipArchive<BufReader<File>>>,
    places: HashMap<String, usize>,
}

impl Files {
    /// The files of the dictionary at this path. They are in `NAME.files`, in `NAME.files.zip` or right
    /// beside it, for each of these names.
    pub fn new(dictionary: &Path, names: &[&str]) -> Files {
        let mut folders = Vec::new();
        let mut archives = Vec::new();
        for name in names {
            let folder = dictionary.with_file_name(format!("{name}.files"));
            if folder.is_dir() {
                folders.push(folder);
            }
            let path = dictionary.with_file_name(format!("{name}.files.zip"));
            if path.is_file() {
                archives.push(Archive {
                    path,
                    opened: OnceLock::new(),
                });
            }
        }
        folders.extend(dictionary.parent().map(Path::to_path_buf));
        Files { folders, archives }
    }

    pub fn read(&self, name: &str) -> Option<Vec<u8>> {
        let mut archives = self.archives.iter();
        let in_archive = archives.find_map(|archive| archive.read(name));
        in_archive.or_else(|| self.folders.iter().find_map(|folder| file_in(folder, name)))
    }
}

impl Archive {
    fn read(&self, name: &str) -> Option<Vec<u8>> {
        let opened = self.opened.get_or_init(|| open(&self.path)).as_ref()?;
        let place = *opened.places.get(&key(name)?)?;
        let mut archive = opened.archive.lock().ok()?;
        let mut file = archive.by_index(place).ok()?;
        let mut content = Vec::new();
        file.read_to_end(&mut content).ok()?;
        Some(content)
    }
}

fn open(path: &Path) -> Option<Opened> {
    let file = BufReader::new(File::open(path).ok()?);
    let archive = ZipArchive::new(file).ok()?;
    let mut places = HashMap::new();
    for place in 0..archive.len() {
        let name = archive.name_for_index(place).and_then(Result::ok);
        if let Some(key) = name.and_then(|name| key(&name)) {
            places.insert(key, place);
        }
    }
    Some(Opened {
        archive: Mutex::new(archive),
        places,
    })
}

/// Names are compared without capitals and in one normal form, because the article and the archive were
/// often made on different systems.
pub fn key(name: &str) -> Option<String> {
    let path = parts(name)?.join("/");
    Some(path.nfc().flat_map(char::to_lowercase).collect())
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use zip::write::SimpleFileOptions;

    use super::*;

    #[test]
    fn a_file_is_found_in_the_archive_in_the_folder_and_beside() {
        let folder = tempfile::tempdir().unwrap();
        let path = |name: &str| folder.path().join(name);
        let mut archive = zip::ZipWriter::new(File::create(path("a.dsl.files.zip")).unwrap());
        for name in ["Ar/\u{0623}.OPUS", "both.mp3"] {
            archive
                .start_file(name, SimpleFileOptions::default())
                .unwrap();
            archive.write_all(b"archive").unwrap();
        }
        archive.finish().unwrap();
        std::fs::create_dir(path("a.dsl.files")).unwrap();
        std::fs::write(path("a.dsl.files/both.mp3"), "folder").unwrap();
        std::fs::write(path("a.dsl.files/one.mp3"), "folder").unwrap();
        std::fs::write(path("beside.mp3"), "beside").unwrap();

        let files = Files::new(&path("a.dsl.dz"), &["a.dsl", "a.dsl.dz"]);
        for (name, expected) in [
            // Decomposed, and with other capitals.
            ("ar\\\u{0627}\u{0654}.opus", Some("archive")),
            ("both.mp3", Some("archive")),
            ("one.mp3", Some("folder")),
            ("beside.mp3", Some("beside")),
            ("none.mp3", None),
            ("../beside.mp3", None),
        ] {
            let found = files.read(name);
            assert_eq!(found.as_deref(), expected.map(str::as_bytes), "{name}");
        }
    }
}
