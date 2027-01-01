// SPDX-License-Identifier: GPL-3.0-or-later

//! The Arabic Anki card: what is on it, the note type that it needs, and how it gets into the collection
//! through the add-on AnkiConnect.
//!
//! The window knows which word was clicked. So a card is made from that word alone, and another word of
//! the sentence that is spelled the same stays unmarked.

mod card;
mod collection;
mod http;
mod settings;

pub use card::{definition, marked_sentence, Card, Recording};
pub use collection::{prepare, Prepared, State};
pub use http::Failure;
pub use settings::Settings;

use serde_json::{json, Value};

/// Adds the card to the open profile, and returns the id of the note.
///
/// The note type and the deck are checked first, because the reader can have switched to another profile
/// since the last card. Whatever is missing there is created.
pub fn save(settings: &Settings, card: &Card) -> Result<u64, Failure> {
    save_with(settings, card, &mut |action, params| {
        http::ask(settings.connect_port, action, params)
    })
}

type Ask<'a> = &'a mut dyn FnMut(&str, Value) -> Result<Value, Failure>;

fn save_with(settings: &Settings, card: &Card, ask: Ask<'_>) -> Result<u64, Failure> {
    if card.word.trim().is_empty() {
        return Err(Failure::NotSent(
            "click a word of the sentence first".into(),
        ));
    }
    // Whatever became of the checks, the card itself is not there yet.
    collection::prepare_with(settings, false, ask).map_err(|failure| match failure {
        Failure::NoAnswer(message) => Failure::NotSent(message),
        other => other,
    })?;
    let note = json!({ "note": card.note(settings) });
    match ask("addNote", note)?.as_u64() {
        Some(id) => Ok(id),
        None => Err(Failure::Refused("Anki did not add the note".into())),
    }
}

/// Shows a note in Anki's browser.
pub fn show(settings: &Settings, note: u64) -> Result<(), Failure> {
    let query = json!({ "query": format!("nid:{note}") });
    http::ask(settings.connect_port, "guiBrowse", query).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card() -> Card {
        Card {
            word: "طالِب".into(),
            sentence: "ذهب <b>الطلاب</b> إلى المكتبة".into(),
            gloss: "student".into(),
            definition: "a student".into(),
            root: "طلب".into(),
            info: "noun".into(),
            recording: None,
        }
    }

    /// Answers like a collection that has everything already.
    fn ready(action: &str) -> Value {
        match action {
            "version" => json!(6),
            "modelNames" => json!(["Arabic Sentence"]),
            "deckNames" => json!(["Arabic Mining"]),
            "modelFieldNames" => json!(collection::FIELDS),
            "modelTemplates" => {
                json!({"Sentence": {"Front": collection::FRONT, "Back": collection::BACK}})
            }
            other => panic!("unexpected action {other}"),
        }
    }

    #[test]
    fn a_card_is_added_once_the_collection_is_checked() {
        let mut actions = Vec::new();
        let id = save_with(&Settings::default(), &card(), &mut |action, params| {
            actions.push(action.to_string());
            if action == "addNote" {
                let note = &params["note"];
                assert_eq!(note["deckName"], "Arabic Mining");
                assert_eq!(note["modelName"], "Arabic Sentence");
                assert_eq!(note["fields"]["Sentence"], "ذهب <b>الطلاب</b> إلى المكتبة");
                assert_eq!(note["tags"], json!(["mujam"]));
                return Ok(json!(1_496_198_395_707_u64));
            }
            Ok(ready(action))
        });
        assert_eq!(id, Ok(1_496_198_395_707));
        assert_eq!(actions.last().map(String::as_str), Some("addNote"));
        assert_eq!(actions.iter().filter(|a| *a == "addNote").count(), 1);
    }

    #[test]
    fn nothing_is_sent_without_a_word() {
        let empty = Card {
            word: " ".into(),
            ..card()
        };
        let result = save_with(&Settings::default(), &empty, &mut |action, _| {
            panic!("unexpected action {action}")
        });
        assert!(matches!(result, Err(Failure::NotSent(_))));
    }

    /// A failed check must not be followed by the note, and a lost answer must not be repeated: the
    /// note can be in the collection already.
    #[test]
    fn a_failure_ends_the_attempt() {
        for failing in ["version", "modelNames", "addNote"] {
            let mut added = 0;
            let result = save_with(&Settings::default(), &card(), &mut |action, _| {
                added += usize::from(action == "addNote");
                if action == failing {
                    return Err(Failure::NoAnswer("timed out".into()));
                }
                Ok(ready(action))
            });
            let message = "timed out".to_string();
            // Only the note itself can be in the collection without an answer.
            let (expected, sent) = match failing {
                "addNote" => (Failure::NoAnswer(message), 1),
                _ => (Failure::NotSent(message), 0),
            };
            assert_eq!((result, added), (Err(expected), sent), "{failing}");
        }
    }
}
