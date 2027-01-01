// SPDX-License-Identifier: AGPL-3.0-only

//! `config.toml`: what the reader has chosen. The dictionaries have a list of their own.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use arabic::container::replace_file;
use serde::{Deserialize, Serialize};

pub const FILE_NAME: &str = "config.toml";

/// A key that is not in this list is an error, so that a misspelled key does not go unnoticed.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub window: Window,
    pub lookup: Lookup,
    pub anki: anki::Settings,
    pub video: Video,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Window {
    pub theme: Theme,
}

/// The colours of the window.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    /// Light or dark, as the system has it at the moment.
    #[default]
    System,
    Light,
    Dark,
}

impl Theme {
    /// What the window library is told. `None` lets it follow the system.
    pub fn fixed(self) -> Option<tauri::Theme> {
        match self {
            Theme::System => None,
            Theme::Light => Some(tauri::Theme::Light),
            Theme::Dark => Some(tauri::Theme::Dark),
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Lookup {
    /// Whether a word also brings the entries of its root.
    pub include_root: bool,
}

impl Default for Lookup {
    fn default() -> Lookup {
        Lookup { include_root: true }
    }
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Video {
    /// The mpv program and the folder of its settings, when they are in unusual places.
    pub mpv: Option<PathBuf>,
    pub config_dir: Option<PathBuf>,
}

impl Settings {
    /// Reads the file. A missing file means that every setting has its default.
    pub fn read(path: &Path) -> Result<Settings, String> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Settings::default()),
            Err(e) => return Err(format!("cannot read {}: {e}", path.display())),
        };
        toml::from_str(&text).map_err(|e| {
            let line = e.span().map_or(1, |span| {
                text.bytes()
                    .take(span.start)
                    .filter(|b| *b == b'\n')
                    .count()
                    + 1
            });
            format!("{}, line {line}: {}", path.display(), e.message())
        })
    }

    pub fn write(&self, path: &Path) -> Result<(), String> {
        let text = toml::to_string_pretty(self).map_err(|e| e.to_string())?;
        replace_file(path, text.as_bytes())
            .map_err(|e| format!("cannot save {}: {e}", path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_survive_the_file() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("new/config.toml");
        assert_eq!(Settings::read(&file), Ok(Settings::default()));
        let mut settings = Settings::default();
        settings.window.theme = Theme::Dark;
        settings.anki.deck = "لغتي \"1\"".into();
        settings.video.mpv = Some("/opt/mpv".into());
        settings.write(&file).unwrap();
        assert_eq!(Settings::read(&file), Ok(settings));

        std::fs::write(&file, "[anki]\ndeck = \"x\"\ndek = \"y\"\n").unwrap();
        let message = Settings::read(&file).unwrap_err();
        assert!(message.contains("line 3"), "{message}");
    }
}
