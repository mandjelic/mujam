// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

/// How the Arabic cards are made. The defaults are those of gd-arabic, so both programs fill one deck.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub deck: String,
    /// The note type.
    pub model: String,
    // The names of its fields. An empty name means that the note type has no such field.
    pub word: String,
    pub sentence: String,
    pub gloss: String,
    pub definition: String,
    pub root: String,
    pub info: String,
    pub audio: String,
    pub allow_duplicate: bool,
    pub tags: Vec<String>,
    /// The port of AnkiConnect on this computer.
    pub connect_port: u16,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            deck: "Arabic Mining".to_string(),
            model: "Arabic Sentence".to_string(),
            word: "Word".to_string(),
            sentence: "Sentence".to_string(),
            gloss: "Gloss".to_string(),
            definition: "Definition".to_string(),
            root: "Root".to_string(),
            info: "Info".to_string(),
            audio: "Audio".to_string(),
            allow_duplicate: true,
            tags: vec!["mujam".to_string()],
            connect_port: 8765,
        }
    }
}

impl Settings {
    /// The names of the fields in the order of the note type. Some can be empty.
    pub(crate) fn field_names(&self) -> [&str; 7] {
        [
            &self.word,
            &self.sentence,
            &self.gloss,
            &self.definition,
            &self.root,
            &self.info,
            &self.audio,
        ]
    }

    /// Says what is wrong with the settings before anything is sent to Anki.
    pub fn check(&self) -> Result<(), String> {
        if self.connect_port == 0 {
            return Err("the AnkiConnect port must not be 0".into());
        }
        for (what, name) in [("deck", &self.deck), ("note type", &self.model)] {
            if name.trim().is_empty() || name.contains(char::is_control) {
                return Err(format!("give the {what} a name"));
            }
            if name.trim() != name {
                return Err(format!("remove the spaces around the name of the {what}"));
            }
        }
        // Anki leaves the quotation marks out and would make a new note type for every card.
        if self.model.contains('"') {
            return Err("remove the quotation marks from the name of the note type".into());
        }
        if self.word.trim().is_empty() {
            return Err("name the field for the word".into());
        }
        let keys = [
            "word",
            "sentence",
            "gloss",
            "definition",
            "root",
            "info",
            "audio",
        ];
        let mut seen = HashMap::new();
        for (key, name) in keys.into_iter().zip(self.field_names()) {
            if name.is_empty() {
                continue;
            }
            if name.trim() != name {
                return Err(format!("remove the spaces around the field for the {key}"));
            }
            if let Some(other) = seen.insert(name, key) {
                return Err(format!(
                    "the {other} and the {key} both use the field \"{name}\""
                ));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mistakes_are_found_before_anki_is_asked() {
        assert_eq!(Settings::default().check(), Ok(()));
        let wrong: [fn(&mut Settings); 7] = [
            |s| s.connect_port = 0,
            |s| s.deck = " ".into(),
            |s| s.model = "Arabic ".into(),
            |s| s.model = "Arabic \"2\"".into(),
            |s| s.word = String::new(),
            |s| s.gloss = "Word".into(),
            |s| s.root = " Root".into(),
        ];
        for change in wrong {
            let mut settings = Settings::default();
            change(&mut settings);
            assert!(settings.check().is_err(), "{settings:?}");
        }
        let without_optional = Settings {
            gloss: String::new(),
            root: String::new(),
            ..Settings::default()
        };
        assert_eq!(without_optional.check(), Ok(()));
    }
}
