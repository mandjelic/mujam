// SPDX-License-Identifier: AGPL-3.0-only

//! The dictionaries of the user: which folders they are in, which are switched on, and in what order.
//!
//! In the data folder of the program:
//!
//! - `library.json` has the folders and the list of dictionaries in the user's order.
//! - `dictionaries/` has the index files. Their names depend on the size and the time of the dictionary's
//!   files. So a changed dictionary gets new ones, and the old ones can still be read until they are
//!   deleted; Windows does not let a program write over a file that is mapped.
//!
//! The dictionaries themselves are only read.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, RwLock};
use std::thread;

use arabic::container::replace_file;
use arabic::headwords::Headwords;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::format::Format;
use crate::index::{self, Index, Paths, Source};
use crate::reader::Reader;

/// How many dictionaries are read at the same time by a scan.
const WORKERS: usize = 4;
/// Folders inside folders are searched this deep. A link that leads upwards would never end.
const DEPTH: usize = 12;

/// A dictionary for the list in the settings.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Info {
    /// Stays the same as long as the dictionary has the same path inside the folder that the user chose.
    pub id: String,
    pub name: String,
    pub format: Format,
    pub path: PathBuf,
    /// The number of different headwords.
    pub headwords: u64,
    pub enabled: bool,
    /// Why the dictionary cannot be used.
    pub error: Option<String>,
}

/// How far a scan is.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Progress {
    /// The number of dictionaries that are ready.
    pub done: usize,
    pub total: usize,
    /// The file of the one that was finished last.
    pub name: String,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
struct Settings {
    #[serde(default)]
    folders: Vec<PathBuf>,
    #[serde(default)]
    dictionaries: Vec<Record>,
}

/// A dictionary in `library.json`.
#[derive(Clone, Debug, Deserialize, Serialize)]
struct Record {
    id: String,
    path: PathBuf,
    format: Format,
    #[serde(default = "yes")]
    enabled: bool,
    /// The name of its index files.
    #[serde(default)]
    index: String,
    /// Why there is no index, or why it is of no use now.
    #[serde(default)]
    error: Option<String>,
}

fn yes() -> bool {
    true
}

/// A dictionary with its opened index.
pub(crate) struct Dictionary {
    pub id: String,
    pub format: Format,
    pub index: Arc<Index>,
    path: PathBuf,
    /// The name of the index files.
    files: String,
    reader: OnceLock<Result<Box<dyn Reader>, String>>,
}

impl Dictionary {
    /// The dictionary itself. It is opened when something of it is read for the first time.
    pub fn reader(&self) -> Result<&dyn Reader, String> {
        let open = || {
            if Source::all(self.format, &self.path) != self.index.about.sources {
                let name = &self.index.about.name;
                return Err(format!(
                    "{name} has changed or is missing. Scan the folders again."
                ));
            }
            self.format.open(&self.path)
        };
        match self.reader.get_or_init(open) {
            Ok(reader) => Ok(reader.as_ref()),
            Err(error) => Err(error.clone()),
        }
    }
}

/// What a lookup works with. A change makes a new one, so that a lookup that has begun is not disturbed.
#[derive(Clone, Default)]
pub(crate) struct State {
    settings: Settings,
    /// The opened dictionaries by their ids, also those that are switched off. An index that cannot be
    /// opened is an error.
    opened: HashMap<String, Result<Arc<Dictionary>, String>>,
    /// Those that are switched on, in the user's order.
    pub active: Vec<Arc<Dictionary>>,
    /// Their headwords, in the same order.
    pub headwords: Headwords,
}

impl State {
    /// Opens what is not open yet.
    fn new(settings: Settings, folder: &Path, old: &State) -> State {
        let mut state = State {
            settings,
            ..State::default()
        };
        for record in &state.settings.dictionaries {
            let old = old.opened.get(&record.id).and_then(|old| old.as_ref().ok());
            let opened = match (old, &record.error) {
                (_, Some(error)) => Err(error.clone()),
                (Some(old), None) if old.files == record.index && old.path == record.path => {
                    Ok(Arc::clone(old))
                }
                (_, None) => Index::open(&Paths::new(folder, &record.index)).map(|index| {
                    Arc::new(Dictionary {
                        id: record.id.clone(),
                        format: record.format,
                        index: Arc::new(index),
                        path: record.path.clone(),
                        files: record.index.clone(),
                        reader: OnceLock::new(),
                    })
                }),
            };
            if let (true, Ok(dictionary)) = (record.enabled, &opened) {
                state.active.push(Arc::clone(dictionary));
            }
            state.opened.insert(record.id.clone(), opened);
        }
        let words = state.active.iter().map(|one| Arc::clone(&one.index.words));
        state.headwords = Headwords::new(words.collect());
        state
    }

    /// A dictionary that is switched on.
    pub fn dictionary(&self, id: &str) -> Option<&Arc<Dictionary>> {
        self.active.iter().find(|dictionary| dictionary.id == id)
    }
}

/// All dictionaries. Every function can be called from any thread, also during a scan.
pub struct Library {
    settings_file: PathBuf,
    /// Where the index files are.
    folder: PathBuf,
    state: RwLock<Arc<State>>,
    /// Held while something is changed, so that no change is lost.
    changing: Mutex<()>,
    /// Held during a scan. Another one waits, but the user can go on switching and ordering.
    scanning: Mutex<()>,
}

impl Library {
    /// Opens the library in the data folder of the program. There is none before the first scan. That an
    /// index cannot be read is no error here; `list` has it.
    pub fn open(data: &Path) -> Result<Library, String> {
        let settings_file = data.join("library.json");
        let folder = data.join("dictionaries");
        let cannot_read = |error: &dyn std::fmt::Display| {
            format!("cannot read {}: {error}", settings_file.display())
        };
        let settings = match fs::read(&settings_file) {
            Ok(text) => serde_json::from_slice(&text).map_err(|error| cannot_read(&error))?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Settings::default(),
            Err(error) => return Err(cannot_read(&error)),
        };
        let state = State::new(settings, &folder, &State::default());
        Ok(Library {
            settings_file,
            folder,
            state: RwLock::new(Arc::new(state)),
            changing: Mutex::new(()),
            scanning: Mutex::new(()),
        })
    }

    pub(crate) fn state(&self) -> Arc<State> {
        // Nothing panics while the lock is held, and the state is replaced in one step.
        let state = self.state.read().unwrap_or_else(PoisonError::into_inner);
        Arc::clone(&state)
    }

    /// The headwords of the dictionaries that are switched on, for `arabic::resolve::Word` and
    /// `arabic::sentence::pieces`. To be asked again after each change.
    pub fn headwords(&self) -> Headwords {
        self.state().headwords.clone()
    }

    /// The folders that are searched for dictionaries.
    pub fn folders(&self) -> Vec<PathBuf> {
        self.state().settings.folders.clone()
    }

    /// All dictionaries in the user's order.
    pub fn list(&self) -> Vec<Info> {
        let state = self.state();
        let records = state.settings.dictionaries.iter();
        let info = records.map(|record| {
            let opened = state.opened[&record.id].as_ref();
            let about = opened.ok().map(|dictionary| &dictionary.index.about);
            let file = record.path.file_name().unwrap_or_default();
            Info {
                id: record.id.clone(),
                name: about.map_or_else(
                    || file.to_string_lossy().into_owned(),
                    |about| about.name.clone(),
                ),
                format: record.format,
                path: record.path.clone(),
                headwords: about.map_or(0, |about| about.headwords),
                enabled: record.enabled,
                error: opened.err().cloned(),
            }
        });
        info.collect()
    }

    /// Switches a dictionary on or off.
    pub fn set_enabled(&self, id: &str, enabled: bool) -> Result<(), String> {
        self.change(|settings| {
            let mut records = settings.dictionaries.iter_mut();
            if let Some(record) = records.find(|record| record.id == id) {
                record.enabled = enabled;
            }
        })
    }

    /// Puts the dictionaries into this order. Those that are not named come after the others.
    pub fn set_order<T: AsRef<str>>(&self, ids: &[T]) -> Result<(), String> {
        self.change(|settings| {
            let place = |record: &Record| ids.iter().position(|id| id.as_ref() == record.id);
            // This sort keeps the order of those that are equal for it.
            let records = &mut settings.dictionaries;
            records.sort_by_key(|record| place(record).unwrap_or(usize::MAX));
        })
    }

    fn change(&self, change: impl FnOnce(&mut Settings)) -> Result<(), String> {
        let _lock = lock(&self.changing);
        let mut settings = self.state().settings.clone();
        change(&mut settings);
        self.replace(settings)
    }

    /// Saves the settings and works with them from now on. To be called with the lock.
    fn replace(&self, settings: Settings) -> Result<(), String> {
        let text = serde_json::to_vec_pretty(&settings)
            .map_err(|error| format!("cannot save the list of dictionaries: {error}"))?;
        replace_file(&self.settings_file, &text)
            .map_err(|error| format!("cannot write {}: {error}", self.settings_file.display()))?;
        let state = Arc::new(State::new(settings, &self.folder, &self.state()));
        *self.state.write().unwrap_or_else(PoisonError::into_inner) = state;
        Ok(())
    }

    /// Searches these folders, which take the place of the old ones, and makes an index for each
    /// dictionary that is new or has changed. This takes a few seconds for each large dictionary that has
    /// no index yet, and next to nothing for the others. Lookups go on with the old list meanwhile.
    ///
    /// A dictionary that cannot be read is in the list with its error. When a whole folder is missing, as
    /// on a disk that is not plugged in, its dictionaries keep their place and their index.
    pub fn scan(
        &self,
        folders: &[PathBuf],
        progress: &(dyn Fn(Progress) + Sync),
    ) -> Result<(), String> {
        let _lock = lock(&self.scanning);
        let mut settings = Settings {
            folders: folders.to_vec(),
            dictionaries: find(folders, &self.state().settings.dictionaries),
        };
        let total = settings.dictionaries.len();
        let done = AtomicUsize::new(0);
        let records = Mutex::new(settings.dictionaries.iter_mut());
        let next = || lock(&records).next();
        let work = || {
            while let Some(record) = next() {
                if record.error.is_none() {
                    record.error = self.refresh(record).err();
                }
                let name = record.path.file_name().unwrap_or_default();
                progress(Progress {
                    done: done.fetch_add(1, Ordering::Relaxed) + 1,
                    total,
                    name: name.to_string_lossy().into_owned(),
                });
            }
        };
        thread::scope(|scope| {
            for _ in 0..WORKERS.min(total) {
                scope.spawn(work);
            }
        });
        let _lock = lock(&self.changing);
        keep_choices(
            &mut settings.dictionaries,
            &self.state().settings.dictionaries,
        );
        self.replace(settings)?;
        self.delete_old_files();
        Ok(())
    }

    /// Makes the index of a dictionary unless there is one that is still right.
    fn refresh(&self, record: &mut Record) -> Result<(), String> {
        let sources = Source::all(record.format, &record.path);
        record.index = format!("{}-{}", record.id, hash(&format!("{sources:?}")));
        let paths = Paths::new(&self.folder, &record.index);
        if Index::open(&paths).is_ok() {
            return Ok(());
        }
        // A file that is broken in an unexpected way must not stop the scan of the others.
        let build = || index::build(record.format.open(&record.path)?.as_ref(), sources, &paths);
        let built = panic::catch_unwind(AssertUnwindSafe(build));
        built.unwrap_or_else(|_| Err(format!("{} is damaged", record.path.display())))
    }

    /// Deletes the index files of dictionaries that are gone or have changed. What cannot be deleted
    /// now is deleted after another scan.
    fn delete_old_files(&self) {
        let state = self.state();
        let records = state.settings.dictionaries.iter();
        let used: HashSet<&str> = records.map(|record| record.index.as_str()).collect();
        for file in fs::read_dir(&self.folder).into_iter().flatten().flatten() {
            let path = file.path();
            let ending = path.extension().unwrap_or_default();
            let name = path.file_stem().unwrap_or_default().to_string_lossy();
            if (ending == "words" || ending == "articles") && !used.contains(&*name) {
                let _ = fs::remove_file(&path);
            }
        }
    }
}

/// A short name for a text that is the same in every run of the program.
fn hash(text: &str) -> String {
    let digest = Sha256::digest(text.as_bytes());
    let start = digest.first_chunk().expect("it has 32 bytes");
    format!("{:016x}", u64::from_be_bytes(*start))
}

/// The value is right also after a panic: nothing leaves it half changed.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The dictionaries in the folders.
fn find(folders: &[PathBuf], old: &[Record]) -> Vec<Record> {
    let mut found: Vec<Record> = Vec::new();
    let mut seen = HashSet::new();
    for folder in folders {
        if !folder.is_dir() {
            let lost = old.iter().filter(|record| record.path.starts_with(folder));
            found.extend(lost.cloned().map(|record| Record {
                error: Some(format!("the folder {} is missing", folder.display())),
                ..record
            }));
            continue;
        }
        let mut paths = Vec::new();
        dictionaries_in(folder, DEPTH, &mut paths);
        paths.sort();
        for (path, format) in paths {
            // One folder can lie inside another, and `book.dsl` beside the packed `book.dsl.dz`.
            let real = fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
            let is_packed = real.extension().is_some_and(|ending| ending == "dz");
            if !seen.insert(if is_packed {
                real.with_extension("")
            } else {
                real
            }) {
                continue;
            }
            let inside = path.strip_prefix(folder).unwrap_or(&path);
            let inside: Vec<_> = inside.iter().map(|part| part.to_string_lossy()).collect();
            let mut id = hash(&inside.join("/"));
            if found.iter().any(|record| record.id == id) {
                id = hash(&path.to_string_lossy());
            }
            found.push(Record {
                enabled: true,
                id,
                path,
                format,
                index: String::new(),
                error: None,
            });
        }
    }
    found
}

/// Takes over what the user has chosen for the dictionaries that were known before. They come first, in
/// the old order.
fn keep_choices(found: &mut [Record], old: &[Record]) {
    let place = |record: &Record| old.iter().position(|old| old.id == record.id);
    for record in found.iter_mut() {
        record.enabled = place(record).is_none_or(|at| old[at].enabled);
    }
    found.sort_by_key(|record| place(record).unwrap_or(usize::MAX));
}

fn dictionaries_in(folder: &Path, depth: usize, found: &mut Vec<(PathBuf, Format)>) {
    for file in fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = file.path();
        if path.is_dir() {
            if depth > 0 {
                dictionaries_in(&path, depth - 1, found);
            }
        } else if let Some(format) = Format::of(&path) {
            found.push((path, format));
        }
    }
}
