// SPDX-License-Identifier: AGPL-3.0-only

//! What the page can ask for. Every command runs on its own thread, so the window stays alive meanwhile.

use std::panic::{self, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::Arc;

use arabic::morph::Morph;
use arabic::resolve::Word;
use dictionaries::library::Info;
use dictionaries::lookup::Entry;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_dialog::DialogExt;

use crate::settings::Settings;
use crate::state::State;
use crate::{resources, video, view};

type App<'a> = tauri::State<'a, State>;

const NO_DATABASE: &str = "the Arabic database is missing. Download it under Dictionaries";

/// The engine panics when one of its index files is damaged. The page shows that like any other error, and
/// the program goes on.
fn guarded<T>(work: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    panic::catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|panic| {
        let text = panic
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| panic.downcast_ref::<&str>().copied());
        Err(format!(
            "something went wrong: {}",
            text.unwrap_or("there is no message")
        ))
    })
}

fn morph(state: &State) -> Result<Arc<Morph>, String> {
    state.morph().ok_or_else(|| NO_DATABASE.to_string())
}

#[derive(Serialize)]
pub struct Status {
    has_database: bool,
    /// How many dictionaries are switched on.
    dictionaries: usize,
    /// What is wrong in the settings file.
    settings_error: Option<String>,
}

#[tauri::command(async)]
pub fn status(state: App) -> Status {
    let library = &state.library;
    Status {
        has_database: state.morph().is_some(),
        dictionaries: library.list().iter().filter(|d| d.enabled).count(),
        settings_error: state.settings().err(),
    }
}

/// The sentence that came from the command line or from mpv since the last call.
#[tauri::command(async)]
pub fn arrived_sentence(state: App) -> Option<String> {
    state.take_arrived()
}

#[derive(Serialize)]
pub struct SentenceView {
    text: String,
    pieces: Vec<view::PieceView>,
}

#[tauri::command(async)]
pub fn read_sentence(state: App, text: &str) -> Result<SentenceView, String> {
    guarded(|| {
        let text = view::one_line(text);
        let morph = morph(&state)?;
        let headwords = state.library.headwords();
        let pieces = view::pieces(&morph, &headwords, &text);
        let pieces = pieces.iter().map(view::piece).collect();
        Ok(SentenceView { text, pieces })
    })
}

#[derive(Serialize)]
pub struct EntryView {
    dictionary: String,
    headword: String,
    html: String,
    matches: bool,
}

#[derive(Serialize)]
pub struct Found {
    /// `None` when the text is no single Arabic word.
    word: Option<view::WordView>,
    entries: Vec<EntryView>,
}

fn entries(found: Vec<Entry>) -> Vec<EntryView> {
    let views = found.into_iter().map(|entry| EntryView {
        html: resources::for_page(&entry.html),
        dictionary: entry.dictionary,
        headword: entry.headword,
        matches: entry.matches,
    });
    views.collect()
}

/// Where a word is: at a place of the sentence, or alone. A word in an entry is alone.
#[derive(Debug, Deserialize)]
pub struct Target {
    /// The sentence as `read_sentence` has returned it, or the word.
    text: String,
    /// The place among the pieces of the sentence.
    place: Option<usize>,
    reading: Option<usize>,
}

impl Target {
    /// Analyses the word and hands it on, with its sentence as HTML for a card.
    fn with_word<T>(
        &self,
        state: &State,
        work: impl FnOnce(&Word, String) -> Result<T, String>,
    ) -> Result<T, String> {
        let morph = morph(state)?;
        let headwords = state.library.headwords();
        let Some(place) = self.place else {
            let word = view::only_word(&self.text).ok_or("choose a single word")?;
            return work(&Word::new(&morph, &headwords, word), String::new());
        };
        let pieces = view::pieces(&morph, &headwords, &self.text);
        let word = pieces.get(place).and_then(|piece| piece.word.as_ref());
        let word = word.ok_or("there is no word at this place")?;
        let texts = pieces.iter().map(|piece| piece.token.text);
        work(word, anki::marked_sentence(texts, place))
    }
}

/// A clicked word of the sentence, with the entries for one of its readings.
#[tauri::command(async)]
pub fn look_up_word(state: App, target: Target) -> Result<Found, String> {
    guarded(|| {
        target.with_word(&state, |word, _| {
            let library = &state.library;
            let found = match view::active(word, target.reading) {
                Some(reading) => library.lookup(word, reading),
                None => library.search(word.target.as_deref().unwrap_or(word.analyzed.token)),
            };
            Ok(Found {
                word: Some(view::word(word, target.reading)),
                entries: entries(found),
            })
        })
    })
}

/// A text as it is: a root, a word that was clicked in an entry, or one in another language.
#[tauri::command(async)]
pub fn search(state: App, text: &str) -> Result<Found, String> {
    guarded(|| {
        let text = view::one_line(text);
        let library = &state.library;
        let word = match (state.morph(), view::only_word(&text)) {
            (Some(morph), Some(word)) => {
                let word = Word::new(&morph, &library.headwords(), word);
                Some(view::word(&word, None))
            }
            _ => None,
        };
        Ok(Found {
            word,
            entries: entries(library.search(&text)),
        })
    })
}

/// Headwords for the list under the field.
#[tauri::command(async)]
pub fn suggest(state: App, start: &str) -> Vec<String> {
    state.library.suggest(start, 8)
}

#[tauri::command(async)]
pub fn settings(state: App) -> Result<Settings, String> {
    state.settings()
}

#[tauri::command(async)]
pub fn save_settings(state: App, settings: Settings) -> Result<(), String> {
    settings.anki.check()?;
    state.save_settings(settings)
}

/// Checks the open Anki profile, and creates the deck and the note type when `create` is set.
#[tauri::command(async)]
pub fn prepare_anki(state: App, create: bool) -> Result<anki::Prepared, String> {
    anki::prepare(&state.settings()?.anki, !create).map_err(|e| e.to_string())
}

#[derive(Debug, Deserialize)]
pub struct CardRequest {
    target: Target,
    /// The text that the reader has selected, or that of the entries of a dictionary.
    definition: String,
    /// The address of a pronunciation in the dictionary.
    sound: Option<String>,
}

fn recording(state: &State, address: &str) -> Option<anki::Recording> {
    let (id, file) = resources::place(resources::path_of(address)?)?;
    let extension = file.rsplit_once('.')?.1.to_string();
    let bytes = state.library.resource(&id, &file)?.0;
    Some(anki::Recording { extension, bytes })
}

/// Saves the card and returns the id of its note.
#[tauri::command(async)]
pub fn save_card(state: App, card: CardRequest) -> Result<u64, String> {
    guarded(|| {
        let settings = state.settings()?.anki;
        let mut made = card.target.with_word(&state, |word, marked| {
            view::card(word, card.target.reading, marked, &card.definition)
        })?;
        let sound = card.sound.as_deref();
        made.recording = sound.and_then(|address| recording(&state, address));
        anki::save(&settings, &made).map_err(|e| e.to_string())
    })
}

#[tauri::command(async)]
pub fn show_card(state: App, note: u64) -> Result<(), String> {
    anki::show(&state.settings()?.anki, note).map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn check_video(state: App) -> Result<Vec<mpv::Check>, String> {
    mpv::check(&video::options(&state, &state.settings()?, false)?)
}

#[tauri::command(async)]
pub fn set_up_video(state: App, activate: bool, preview: bool) -> Result<Vec<String>, String> {
    let settings = state.settings()?;
    let options = video::options(&state, &settings, activate)?;
    mpv::set_up(&options, &settings.anki, preview)
}

#[tauri::command(async)]
pub fn undo_video(state: App, preview: bool) -> Result<Vec<String>, String> {
    let options = video::options(&state, &state.settings()?, false)?;
    mpv::undo(&options.record, preview)
}

#[derive(Serialize)]
pub struct Listing {
    dictionaries: Vec<Info>,
    folders: Vec<PathBuf>,
    /// The stylesheet for the entries of dictionaries that have none.
    style: &'static str,
}

#[tauri::command(async)]
pub fn dictionaries(state: App) -> Listing {
    Listing {
        dictionaries: state.library.list(),
        folders: state.library.folders(),
        style: dictionaries::STYLE,
    }
}

#[tauri::command(async)]
pub fn set_enabled(state: App, id: &str, enabled: bool) -> Result<(), String> {
    state.library.set_enabled(id, enabled)
}

#[tauri::command(async)]
pub fn set_order(state: App, ids: Vec<String>) -> Result<(), String> {
    state.library.set_order(&ids)
}

/// Reads the folders and says what was found.
fn read_folders(app: &AppHandle, folders: &[PathBuf]) -> Result<String, String> {
    let library = &app.state::<State>().library;
    library.scan(folders, &|progress| {
        // The list is drawn again at the end in any case.
        let _ = app.emit("scan-progress", progress);
    })?;
    let list = library.list();
    let bad = list.iter().filter(|one| one.error.is_some()).count();
    let good = match list.len() - bad {
        0 => "No dictionary was found.".to_string(),
        1 => "1 dictionary is ready.".to_string(),
        many => format!("{many} dictionaries are ready."),
    };
    Ok(match bad {
        0 => good,
        1 => format!("{good} 1 cannot be read."),
        many => format!("{good} {many} cannot be read."),
    })
}

/// Looks for changed dictionaries while the window is open already.
pub fn scan_at_start(app: AppHandle) {
    std::thread::spawn(move || {
        let library = &app.state::<State>().library;
        let before = library.list();
        let folders = library.folders();
        // An error shows again when the reader looks for changes.
        if library.scan(&folders, &|_| ()).is_ok() && library.list() != before {
            let _ = app.emit("dictionaries-changed", ());
        }
    });
}

#[tauri::command(async)]
pub fn scan(app: AppHandle) -> Result<String, String> {
    let folders = app.state::<State>().library.folders();
    read_folders(&app, &folders)
}

/// Asks for a folder and reads it. `None` when the reader has chosen none.
#[tauri::command(async)]
pub fn add_folder(app: AppHandle) -> Result<Option<String>, String> {
    let dialog = app.dialog().file().set_title("Folder with dictionaries");
    let Some(folder) = dialog.blocking_pick_folder() else {
        return Ok(None);
    };
    let folder = folder.into_path().map_err(|e| e.to_string())?;
    let mut folders = app.state::<State>().library.folders();
    if !folders.contains(&folder) {
        folders.push(folder);
    }
    read_folders(&app, &folders).map(Some)
}

/// Takes a folder off the list. The files in it stay as they are.
#[tauri::command(async)]
pub fn remove_folder(app: AppHandle, path: PathBuf) -> Result<String, String> {
    let mut folders = app.state::<State>().library.folders();
    folders.retain(|folder| *folder != path);
    read_folders(&app, &folders)
}

/// Downloads and compiles the Arabic database.
#[tauri::command(async)]
pub fn download_database(app: AppHandle) -> Result<(), String> {
    let state = app.state::<State>();
    database::install(&state.data_dir, &|progress| {
        let _ = app.emit("download-progress", progress);
    })?;
    state.open_database()
}
