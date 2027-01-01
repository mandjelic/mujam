// SPDX-License-Identifier: AGPL-3.0-only

//! Mujam: paste an Arabic sentence, click a word, read your own dictionaries and save a card to Anki.

// Without this, Windows opens a console beside the window.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod arguments;
mod commands;
mod paths;
mod resources;
mod settings;
mod state;
mod video;
mod view;
#[cfg(target_os = "linux")]
mod web_process;

use std::process::ExitCode;

use tauri::{Emitter, Manager};

use arguments::Arguments;
use state::State;

fn main() -> ExitCode {
    #[cfg(target_os = "linux")]
    web_process::avoid_crash();
    let arguments = match Arguments::parse(std::env::args_os()) {
        Ok(arguments) => arguments,
        Err(message) => return arguments::say(&format!("{message}\n"), ExitCode::FAILURE),
    };
    if let Some(text) = arguments.print {
        return arguments::say(&text, ExitCode::SUCCESS);
    }
    if arguments.detach {
        return match arguments::start_again(arguments.sentence.as_deref()) {
            Ok(()) => ExitCode::SUCCESS,
            Err(message) => arguments::say(&format!("{message}\n"), ExitCode::FAILURE),
        };
    }
    match run(arguments.sentence) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            // Nobody sees what a program for Windows prints.
            #[cfg(windows)]
            rfd::MessageDialog::new()
                .set_level(rfd::MessageLevel::Error)
                .set_title("Mujam")
                .set_description(&message)
                .show();
            arguments::say(&format!("{message}\n"), ExitCode::FAILURE)
        }
    }
}

fn run(sentence: Option<String>) -> Result<(), String> {
    let state = State::open(sentence)?;
    tauri::Builder::default()
        // This comes first, so that a second start ends before it opens anything.
        .plugin(tauri_plugin_single_instance::init(|app, words, _folder| {
            let sentence = Arguments::parse(words).ok().and_then(|a| a.sentence);
            if let Some(sentence) = sentence {
                app.state::<State>().set_arrived(sentence);
                // When nobody listens yet, the page asks for the sentence once it is ready.
                let _ = app.emit("sentence", ());
            }
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.show();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .manage(state)
        .setup(|app| {
            // `status` tells the reader about a file with an error.
            let settings = app.state::<State>().settings().unwrap_or_default();
            app.set_theme(settings.window.theme.fixed());
            #[cfg(target_os = "linux")]
            if let Some(window) = app.get_webview_window("main") {
                web_process::reload_after_crash(&window)?;
            }
            commands::scan_at_start(app.handle().clone());
            Ok(())
        })
        .register_asynchronous_uri_scheme_protocol("mujam", |context, request, responder| {
            let app = context.app_handle().clone();
            // Not a thread for each: an entry can have thousands of pictures. This has a largest number of
            // threads, and the rest waits.
            tauri::async_runtime::spawn_blocking(move || {
                responder.respond(resources::answer(
                    &app.state::<State>(),
                    request.uri().path(),
                ));
            });
        })
        .invoke_handler(tauri::generate_handler![
            commands::status,
            commands::arrived_sentence,
            commands::read_sentence,
            commands::look_up_word,
            commands::search,
            commands::belongs,
            commands::suggest,
            commands::dictionaries,
            commands::add_folder,
            commands::remove_folder,
            commands::scan,
            commands::set_enabled,
            commands::set_order,
            commands::download_database,
            commands::settings,
            commands::save_settings,
            commands::set_theme,
            commands::set_include_root,
            commands::prepare_anki,
            commands::save_card,
            commands::show_card,
            commands::check_video,
            commands::set_up_video,
            commands::undo_video,
        ])
        .run(tauri::generate_context!())
        .map_err(|e| format!("cannot open the window: {e}"))
}
