// SPDX-License-Identifier: AGPL-3.0-only

//! What the program has open while it runs.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};

use crate::stub::Library;
use arabic::morph::{self, Morph};

use crate::paths;
use crate::settings::{self, Settings};

pub struct State {
    pub data_dir: PathBuf,
    settings_file: PathBuf,
    /// The error says what is wrong in the file. Then it must not be overwritten with defaults.
    settings: Mutex<Result<Settings, String>>,
    /// `None` until the Arabic database is there.
    morph: RwLock<Option<Arc<Morph>>>,
    library: RwLock<Library>,
    /// A sentence from the command line that the page has not fetched yet.
    arrived: Mutex<Option<String>>,
}

// A panic in another command leaves these values as they were before or after a change, because each of
// them is replaced as a whole. So a lock that such a panic has poisoned is used all the same.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl State {
    pub fn open(sentence: Option<String>) -> Result<State, String> {
        let data_dir = paths::data()?;
        let settings_file = paths::config()?.join(settings::FILE_NAME);
        let state = State {
            settings: Mutex::new(Settings::read(&settings_file)),
            settings_file,
            morph: RwLock::new(None),
            library: RwLock::new(Library::open(&data_dir)?),
            arrived: Mutex::new(sentence),
            data_dir,
        };
        // A missing or damaged database is no reason not to open the window. It is asked for there.
        let _ = state.open_database();
        Ok(state)
    }

    /// Opens the Arabic database, also after it was downloaded.
    pub fn open_database(&self) -> Result<(), String> {
        let morph = Morph::open(&self.data_dir.join(morph::FILE_NAME))?;
        *self.morph.write().unwrap_or_else(PoisonError::into_inner) = Some(Arc::new(morph));
        Ok(())
    }

    pub fn morph(&self) -> Option<Arc<Morph>> {
        let morph = self.morph.read().unwrap_or_else(PoisonError::into_inner);
        morph.as_ref().map(Arc::clone)
    }

    pub fn library(&self) -> RwLockReadGuard<'_, Library> {
        self.library.read().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn change_library(&self) -> RwLockWriteGuard<'_, Library> {
        self.library.write().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn settings(&self) -> Result<Settings, String> {
        lock(&self.settings).clone()
    }

    pub fn save_settings(&self, new: Settings) -> Result<(), String> {
        let mut settings = lock(&self.settings);
        // The reader may have repaired the file, or may have edited it in the meantime.
        Settings::read(&self.settings_file)?;
        new.write(&self.settings_file)?;
        *settings = Ok(new);
        Ok(())
    }

    pub fn set_arrived(&self, sentence: String) {
        *lock(&self.arrived) = Some(sentence);
    }

    pub fn take_arrived(&self) -> Option<String> {
        lock(&self.arrived).take()
    }
}
