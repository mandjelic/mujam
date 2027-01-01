// SPDX-License-Identifier: AGPL-3.0-only

//! What the page can ask for. No command runs on the thread of the window. The few threads that Tauri has for
//! commands are for short ones, so all that waits for a disk, the network or the reader uses `waiting`.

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

use crate::settings::{Settings, Theme};
use crate::state::State;
use crate::{resources, video, view, window};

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

/// Runs work that can take long on a thread that nothing else waits for.
async fn waiting<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let done = tauri::async_runtime::spawn_blocking(move || guarded(work));
    done.await.unwrap_or_else(|e| Err(e.to_string()))
}

/// A file with an error is reported by `status`, and a lookup goes on without it.
fn includes_root(state: &State) -> bool {
    state.settings().unwrap_or_default().lookup.include_root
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
    of_root: bool,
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
        of_root: entry.of_root,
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
#[tauri::command]
pub async fn look_up_word(app: AppHandle, target: Target) -> Result<Found, String> {
    waiting(move || {
        let state = app.state::<State>();
        target.with_word(&state, |word, _| {
            let library = &state.library;
            let found = match view::active(word, target.reading) {
                Some(reading) => library.lookup(word, reading, includes_root(&state)),
                None => library.search(word.target.as_deref().unwrap_or(word.analyzed.token)),
            };
            Ok(Found {
                word: Some(view::word(word, target.reading)),
                entries: entries(found),
            })
        })
    })
    .await
}

/// A text as it is: a root, a word that was clicked in an entry, or one in another language.
#[tauri::command]
pub async fn search(app: AppHandle, text: String) -> Result<Found, String> {
    waiting(move || {
        let state = app.state::<State>();
        let text = view::one_line(&text);
        let library = &state.library;
        let mut found = library.search(&text);
        let word = match (state.morph(), view::only_word(&text)) {
            (Some(morph), Some(word)) => {
                let word = Word::new(&morph, &library.headwords(), word);
                // An inflected word is no headword, but its dictionary form is.
                if let (true, Some(reading)) = (found.is_empty(), word.chosen) {
                    found = library.lookup(&word, reading, includes_root(&state));
                }
                Some(view::word(&word, None))
            }
            _ => None,
        };
        Ok(Found {
            word,
            entries: entries(found),
        })
    })
    .await
}

/// Whether a text is only another spelling of a word: its dictionary form or its root.
#[tauri::command(async)]
pub fn belongs(state: App, target: Target, text: &str) -> Result<bool, String> {
    guarded(|| {
        target.with_word(&state, |word, _| {
            Ok(view::belongs(word, target.reading, text))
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
    state.change_settings(|saved| saved.anki = settings.anki)
}

/// Chooses the colours of the window, now and for the next start.
#[tauri::command(async)]
pub fn set_theme(app: AppHandle, state: App, theme: Theme) -> Result<(), String> {
    state.change_settings(|saved| saved.window.theme = theme)?;
    window::set_theme(&app, theme).map_err(|e| e.to_string())
}

/// Whether a word also brings the entries of its root.
#[tauri::command(async)]
pub fn set_include_root(state: App, include: bool) -> Result<(), String> {
    state.change_settings(|saved| saved.lookup.include_root = include)
}

/// Checks the open Anki profile, and creates the deck and the note type when `create` is set.
#[tauri::command]
pub async fn prepare_anki(app: AppHandle, create: bool) -> Result<anki::Prepared, String> {
    waiting(move || {
        let settings = app.state::<State>().settings()?.anki;
        anki::prepare(&settings, !create).map_err(|e| e.to_string())
    })
    .await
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
    let extension = file.rsplit_once('.')?.1;
    anki::Recording::new(extension, state.library.resource(&id, &file)?.0)
}

#[derive(Debug, Serialize)]
pub struct Saved {
    /// The id of the note.
    note: u64,
    /// The entry has a pronunciation, but the card does not: the file is missing, empty or too large.
    is_sound_missing: bool,
}

/// Saves the card.
#[tauri::command]
pub async fn save_card(app: AppHandle, card: CardRequest) -> Result<Saved, String> {
    waiting(move || {
        let state = app.state::<State>();
        let settings = state.settings()?.anki;
        let mut made = card.target.with_word(&state, |word, marked| {
            let is_in_text = card.target.place.is_some();
            view::card(
                word,
                card.target.reading,
                marked,
                is_in_text,
                &card.definition,
            )
        })?;
        let sound = card.sound.as_deref();
        made.recording = sound.and_then(|address| recording(&state, address));
        Ok(Saved {
            note: anki::save(&settings, &made).map_err(|e| e.to_string())?,
            is_sound_missing: sound.is_some() && made.recording.is_none(),
        })
    })
    .await
}

#[tauri::command]
pub async fn show_card(app: AppHandle, note: u64) -> Result<(), String> {
    waiting(move || {
        let settings = app.state::<State>().settings()?.anki;
        anki::show(&settings, note).map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn check_video(app: AppHandle) -> Result<Vec<mpv::Check>, String> {
    waiting(move || {
        let state = app.state::<State>();
        mpv::check(&video::options(&state, &state.settings()?, false)?)
    })
    .await
}

#[tauri::command]
pub async fn set_up_video(
    app: AppHandle,
    activate: bool,
    preview: bool,
) -> Result<Vec<String>, String> {
    waiting(move || {
        let state = app.state::<State>();
        let settings = state.settings()?;
        let options = video::options(&state, &settings, activate)?;
        mpv::set_up(&options, &settings.anki, preview)
    })
    .await
}

#[tauri::command]
pub async fn undo_video(app: AppHandle, preview: bool) -> Result<Vec<String>, String> {
    waiting(move || {
        let state = app.state::<State>();
        let options = video::options(&state, &state.settings()?, false)?;
        mpv::undo(&options.record, preview)
    })
    .await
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

// These two write a file, and can wait for the end of a scan.
#[tauri::command]
pub async fn set_enabled(app: AppHandle, id: String, enabled: bool) -> Result<(), String> {
    waiting(move || app.state::<State>().library.set_enabled(&id, enabled)).await
}

#[tauri::command]
pub async fn set_order(app: AppHandle, ids: Vec<String>) -> Result<(), String> {
    waiting(move || app.state::<State>().library.set_order(&ids)).await
}

/// Changes the list of folders, reads them and says what was found.
fn read_folders(app: &AppHandle, change: impl FnOnce(&mut Vec<PathBuf>)) -> Result<String, String> {
    let state = app.state::<State>();
    let library = &state.library;
    let _one_at_a_time = state.lock_folders();
    let mut folders = library.folders();
    change(&mut folders);
    library.scan(&folders, &|progress| {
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
        let state = app.state::<State>();
        let library = &state.library;
        let _one_at_a_time = state.lock_folders();
        let before = library.list();
        // An error shows again when the reader looks for changes.
        if library.scan(&library.folders(), &|_| ()).is_ok() && library.list() != before {
            let _ = app.emit("dictionaries-changed", ());
        }
    });
}

#[tauri::command]
pub async fn scan(app: AppHandle) -> Result<String, String> {
    waiting(move || read_folders(&app, |_| ())).await
}

/// Asks for a folder and reads it. `None` when the reader has chosen none.
#[tauri::command]
pub async fn add_folder(app: AppHandle) -> Result<Option<String>, String> {
    waiting(move || {
        let mut dialog = app.dialog().file().set_title("Folder with dictionaries");
        if let Some(window) = app.get_webview_window("main") {
            dialog = dialog.set_parent(&window);
        }
        let Some(folder) = dialog.blocking_pick_folder() else {
            return Ok(None);
        };
        let folder = folder.into_path().map_err(|e| e.to_string())?;
        let add = |folders: &mut Vec<PathBuf>| {
            if !folders.contains(&folder) {
                folders.push(folder);
            }
        };
        read_folders(&app, add).map(Some)
    })
    .await
}

/// Takes a folder off the list. The files in it stay as they are.
#[tauri::command]
pub async fn remove_folder(app: AppHandle, path: PathBuf) -> Result<String, String> {
    waiting(move || read_folders(&app, |folders| folders.retain(|folder| *folder != path))).await
}

/// Downloads and compiles the Arabic database.
#[tauri::command]
pub async fn download_database(app: AppHandle) -> Result<(), String> {
    waiting(move || {
        let state = app.state::<State>();
        database::install(&state.data_dir, &|progress| {
            let _ = app.emit("download-progress", progress);
        })?;
        state.open_database()
    })
    .await
}

#[derive(Serialize)]
pub struct StarterSet {
    #[serde(flatten)]
    set: &'static starter::Set,
    /// How much there is to download.
    size: u64,
    /// Whether its dictionaries are in the list.
    is_there: bool,
}

/// The free dictionaries that can be downloaded.
#[tauri::command(async)]
pub fn starter_sets(state: App) -> Vec<StarterSet> {
    let folders = state.library.folders();
    let sets = starter::SETS.iter().map(|set| {
        let folder = starter::folder(&state.data_dir, set);
        StarterSet {
            set,
            size: set.size(),
            is_there: folders.contains(&folder) && starter::is_there(&state.data_dir, set),
        }
    });
    sets.collect()
}

/// Downloads one of them and adds it to the list.
#[tauri::command]
pub async fn download_starter_set(app: AppHandle, id: String) -> Result<String, String> {
    waiting(move || {
        let set = starter::find(&id).ok_or("there is no such set of dictionaries")?;
        let data = &app.state::<State>().data_dir;
        starter::install(data, set, &|progress| {
            let _ = app.emit("starter-progress", progress);
        })?;
        let folder = starter::folder(data, set);
        read_folders(&app, |folders| {
            if !folders.contains(&folder) {
                folders.push(folder);
            }
        })
    })
    .await
}
