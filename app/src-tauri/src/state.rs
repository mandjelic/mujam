// SPDX-License-Identifier: AGPL-3.0-only

//! What the program has open while it runs.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock};

use arabic::morph::Morph;
use dictionaries::library::Library;

use crate::paths;
use crate::settings::{self, Settings};

pub struct State {
    pub data_dir: PathBuf,
    settings_file: PathBuf,
    /// `None` until the Arabic database is there.
    morph: RwLock<Option<Arc<Morph>>>,
    pub library: Library,
    /// A sentence from the command line that the page has not fetched yet.
    arrived: Mutex<Option<String>>,
    /// Held while the list of folders is changed and read.
    folders: Mutex<()>,
    /// Held while the settings are read, changed and written.
    changing_settings: Mutex<()>,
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
            settings_file,
            morph: RwLock::new(None),
            library: Library::open(&data_dir)?,
            arrived: Mutex::new(sentence),
            folders: Mutex::new(()),
            changing_settings: Mutex::new(()),
            data_dir,
        };
        // A missing or damaged database is no reason not to open the window. It is asked for there.
        let _ = state.open_database();
        Ok(state)
    }

    /// Opens the Arabic database, also after it was downloaded.
    pub fn open_database(&self) -> Result<(), String> {
        let morph = database::open(&self.data_dir)?;
        *self.morph.write().unwrap_or_else(PoisonError::into_inner) = Some(Arc::new(morph));
        Ok(())
    }

    pub fn morph(&self) -> Option<Arc<Morph>> {
        let morph = self.morph.read().unwrap_or_else(PoisonError::into_inner);
        morph.as_ref().map(Arc::clone)
    }

    /// Held from reading the list of folders until the changed list is saved, so that no change is lost.
    pub fn lock_folders(&self) -> MutexGuard<'_, ()> {
        lock(&self.folders)
    }

    /// The settings as they are in the file now, because the reader can edit it at any time.
    pub fn settings(&self) -> Result<Settings, String> {
        Settings::read(&self.settings_file)
    }

    /// Changes a part of the settings. A file with an error is not written over. Two changes at the same time
    /// come one after the other, so that neither is lost.
    pub fn change_settings(&self, change: impl FnOnce(&mut Settings)) -> Result<(), String> {
        let _changing = lock(&self.changing_settings);
        let mut settings = self.settings()?;
        change(&mut settings);
        settings.write(&self.settings_file)
    }

    pub fn set_arrived(&self, sentence: String) {
        *lock(&self.arrived) = Some(sentence);
    }

    pub fn take_arrived(&self) -> Option<String> {
        lock(&self.arrived).take()
    }
}
