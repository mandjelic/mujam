// SPDX-License-Identifier: GPL-3.0-or-later

//! The note type and the deck. The program carries its own templates. It never changes a note type that
//! is there already, because the reader can have a design of their own.

use serde::Serialize;
use serde_json::{json, Value};
use unicode_normalization::UnicodeNormalization;

use crate::{http, Ask, Failure, Settings};

pub(crate) const FIELDS: [&str; 9] = [
    "Word",
    "Sentence",
    "Gloss",
    "Definition",
    "Root",
    "Info",
    "Audio",
    "SentenceAudio",
    "Thumbnail",
];
/// The first seven fields are those that a card fills in. mpvacious fills in the other two.
const OWN_FIELDS: usize = 7;
pub(crate) const FRONT: &str = include_str!("../assets/arabic-sentence.front.html");
pub(crate) const BACK: &str = include_str!("../assets/arabic-sentence.back.html");
const CSS: &str = include_str!("../assets/arabic-sentence.css");

/// Whether something is in the collection.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Ready,
    Missing,
    Created,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Prepared {
    pub model: State,
    pub deck: State,
}

fn refused(message: impl Into<String>) -> Failure {
    Failure::Refused(message.into())
}

fn model(name: &str) -> Value {
    json!({
        "modelName": name,
        "inOrderFields": FIELDS,
        "cardTemplates": [{"Name": "Sentence", "Front": FRONT, "Back": BACK}],
        "css": CSS
    })
}

/// Whether a name is in the list. One that Anki takes for the same is an error, because Anki would store
/// another name than the one in the settings, and that would never be found.
fn exists(names: Value, name: &str) -> Result<bool, Failure> {
    let same = |name: &str| name.nfc().collect::<String>().to_lowercase();
    let names: Vec<String> = serde_json::from_value(names)
        .map_err(|_| refused("AnkiConnect did not answer with a list of names"))?;
    if names.iter().any(|n| n == name) {
        return Ok(true);
    }
    if let Some(other) = names.iter().find(|n| same(n) == same(name)) {
        return Err(refused(format!(
            "Anki already has \"{other}\", which differs from \"{name}\" only in capital letters or in how its letters are put together. Use that name in the settings"
        )));
    }
    Ok(false)
}

/// Whether a field is on the front both with and without a sentence. A `Word` inside `{{#Sentence}}`
/// disappears from the card of a single word, and every other field can be empty too.
fn shows_on_front(front: &str, field: &str) -> bool {
    let mut sections = Vec::new();
    let mut shown = false;
    for part in front.split("{{").skip(1) {
        let Some((tag, _)) = part.split_once("}}") else {
            return false;
        };
        let tag = tag.trim();
        if let Some(name) = tag.strip_prefix(['#', '^']) {
            let active = match name {
                "Word" => tag.starts_with('#'),
                "Sentence" => tag.starts_with('#') == (field == "Sentence"),
                _ => false, // Neither branch is guaranteed for an optional field.
            };
            sections.push((name, active));
        } else if let Some(name) = tag.strip_prefix('/') {
            if sections.pop().map(|(open, _)| open) != Some(name) {
                return false;
            }
        } else if tag.strip_prefix("text:").unwrap_or(tag) == field
            && sections.iter().all(|(_, active)| *active)
        {
            shown = true;
        }
    }
    shown && sections.is_empty()
}

/// A note type with the standard fields has to show them. One with other field names is the reader's own
/// design, so it only has to have the fields that the settings name.
fn check_model(settings: &Settings, ask: Ask<'_>) -> Result<(), Failure> {
    let name = &settings.model;
    let params = json!({ "modelName": name });
    let fields: Vec<String> = serde_json::from_value(ask("modelFieldNames", params.clone())?)
        .map_err(|_| refused("AnkiConnect did not answer with a list of fields"))?;
    let wanted = settings.field_names();
    let wanted = wanted.iter().filter(|field| !field.is_empty());
    let missing: Vec<&str> = wanted
        .filter(|wanted| !fields.iter().any(|field| field == *wanted))
        .copied()
        .collect();
    if !missing.is_empty() {
        return Err(refused(format!(
            "the note type \"{name}\" has no field {}. Change the field names or the note type in the settings",
            missing.join(", ")
        )));
    }
    // Anki refuses a note whose first field is empty, and only the word is never empty.
    if fields.first() != Some(&settings.word) {
        return Err(refused(format!(
            "the first field of the note type \"{name}\" has to be {}",
            settings.word
        )));
    }
    if !uses_standard_fields(settings) {
        return Ok(());
    }
    let templates = ask("modelTemplates", params)?;
    let compatible = templates.as_object().is_some_and(|cards| {
        cards.values().any(|card| {
            let front = card["Front"].as_str().unwrap_or_default();
            let back = card["Back"].as_str().unwrap_or_default();
            shows_on_front(front, "Sentence")
                && shows_on_front(front, "Word")
                && ["{{Word}}", "{{Root}}", "{{Definition}}"]
                    .iter()
                    .all(|field| back.contains(field))
        })
    });
    if !compatible {
        return Err(refused(format!("the cards of \"{name}\" need the sentence on the front, the word there when the sentence is empty, and the word, root and definition on the back. Choose another note type name in the settings to get a new one")));
    }
    Ok(())
}

fn uses_standard_fields(settings: &Settings) -> bool {
    settings.field_names() == FIELDS[..OWN_FIELDS]
}

/// Looks for the note type and the deck in the open profile, and creates what is missing unless this is
/// only a check.
pub fn prepare(settings: &Settings, only_check: bool) -> Result<Prepared, Failure> {
    prepare_with(settings, only_check, &mut |action, params| {
        http::ask(settings.connect_port, action, params)
    })
}

pub(crate) fn prepare_with(
    settings: &Settings,
    only_check: bool,
    ask: Ask<'_>,
) -> Result<Prepared, Failure> {
    settings.check().map_err(Failure::NotSent)?;
    if !matches!(ask("version", json!({}))?.as_u64(), Some(6..)) {
        return Err(refused(
            "update AnkiConnect: its version 6 or later is needed",
        ));
    }
    let has_model = exists(ask("modelNames", json!({}))?, &settings.model)?;
    let has_deck = exists(ask("deckNames", json!({}))?, &settings.deck)?;
    if !has_model && !uses_standard_fields(settings) {
        return Err(refused(format!(
            "Anki has no note type \"{}\". It can only be created with the standard field names",
            settings.model
        )));
    }
    if !has_model && !only_check {
        ask("createModel", model(&settings.model))?;
    }
    if has_model || !only_check {
        check_model(settings, ask)?;
    }
    if !has_deck && !only_check {
        ask("createDeck", json!({ "deck": settings.deck }))?;
    }
    let state = |exists| match (exists, only_check) {
        (true, _) => State::Ready,
        (false, true) => State::Missing,
        (false, false) => State::Created,
    };
    Ok(Prepared {
        model: state(has_model),
        deck: state(has_deck),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_that_anki_takes_for_the_same_is_an_error() {
        let names = || json!(["Ä", "أسماء"]);
        assert_eq!(exists(names(), "Ä"), Ok(true));
        assert_eq!(exists(names(), "B"), Ok(false));
        // The second one has a hamza of its own behind the alif.
        for near in ["ä", "\u{627}\u{654}سماء"] {
            assert!(exists(names(), near).is_err(), "{near}");
        }
    }

    #[test]
    fn creates_only_what_is_missing_in_the_open_profile() {
        let settings = Settings::default();
        let (mut has_deck, mut has_model) = (false, false);
        let mut changes = Vec::new();
        let mut anki = |action: &str, params: Value| {
            Ok(match action {
                "version" => json!(6),
                "modelNames" if has_model => json!(["Basic", settings.model]),
                "modelNames" => json!(["Basic"]),
                "deckNames" if has_deck => json!(["Default", settings.deck]),
                "deckNames" => json!(["Default"]),
                "modelFieldNames" if has_model => json!(FIELDS),
                "modelTemplates" if has_model => json!({"Sentence":{"Front":FRONT,"Back":BACK}}),
                "createModel" => {
                    assert_eq!(params["inOrderFields"], json!(FIELDS));
                    assert_eq!(params["cardTemplates"][0]["Front"], FRONT);
                    has_model = true;
                    changes.push("model");
                    json!({})
                }
                "createDeck" => {
                    assert_eq!(params["deck"], settings.deck);
                    has_deck = true;
                    changes.push("deck");
                    json!(42)
                }
                other => panic!("unexpected action {other}"),
            })
        };
        for (only_check, expected) in [
            (true, State::Missing),
            (false, State::Created),
            (false, State::Ready),
        ] {
            let prepared = prepare_with(&settings, only_check, &mut anki).unwrap();
            assert_eq!([prepared.model, prepared.deck], [expected; 2]);
        }
        assert_eq!(changes, ["model", "deck"]);
    }

    fn check(settings: &Settings, fields: &[&str], front: &str) -> Result<(), Failure> {
        check_model(settings, &mut |action, _| match action {
            "modelFieldNames" => Ok(json!(fields)),
            "modelTemplates" => Ok(json!({"Card": {"Front": front, "Back": BACK}})),
            other => Err(refused(format!("unexpected action {other}"))),
        })
    }

    #[test]
    fn the_same_template_must_work_with_and_without_a_sentence() {
        for (front, valid) in [
            (FRONT, true),
            ("{{Sentence}} {{Word}}", true),
            (
                "{{Sentence}}{{#Word}}{{^Sentence}}{{text:Word}}{{/Sentence}}{{/Word}}",
                true,
            ),
            ("{{Sentence}}", false),
            ("{{#Sentence}}{{Sentence}} {{Word}}{{/Sentence}}", false),
            ("{{Sentence}}{{#Audio}}{{Word}}{{/Audio}}", false),
            ("{{^Sentence}}{{Sentence}}{{Word}}{{/Sentence}}", false),
        ] {
            let result = check(&Settings::default(), &FIELDS, front);
            assert_eq!(result.is_ok(), valid, "{front}: {result:?}");
        }
    }

    /// Cards of gd-arabic from before the video fields, and a note type of the reader's own.
    #[test]
    fn other_note_types_work_when_they_have_the_fields() {
        check(&Settings::default(), &FIELDS[..OWN_FIELDS], FRONT).unwrap();
        let own = Settings {
            word: "Arabic".into(),
            sentence: "Example".into(),
            gloss: String::new(),
            definition: "Meaning".into(),
            root: String::new(),
            info: String::new(),
            audio: String::new(),
            ..Settings::default()
        };
        check(
            &own,
            &["Arabic", "Meaning", "Example", "Notes"],
            "{{Arabic}}",
        )
        .unwrap();
        // The word is not the first field, or a field is missing.
        assert!(check(&own, &["Meaning", "Arabic", "Example"], "").is_err());
        assert!(check(&own, &["Arabic", "Meaning"], "").is_err());
    }

    #[test]
    fn a_failed_check_never_changes_the_collection() {
        for problem in ["version", "modelNames", "modelFieldNames", "modelTemplates"] {
            let result = prepare_with(&Settings::default(), false, &mut |action, _| {
                if action == problem {
                    return match action {
                        "version" => Ok(json!(5)),
                        "modelNames" => Err(refused("closed")),
                        "modelFieldNames" => Ok(json!(["Front", "Back"])),
                        _ => Ok(json!({"Card 1":{"Front":"{{Word}}", "Back":"{{Definition}}"}})),
                    };
                }
                Ok(match action {
                    "version" => json!(6),
                    "modelNames" => json!(["Arabic Sentence"]),
                    "deckNames" => json!(["Default"]),
                    "modelFieldNames" => json!(FIELDS),
                    unexpected => panic!("unexpected {unexpected}"),
                })
            });
            assert!(result.is_err(), "{problem}");
        }
    }
}
