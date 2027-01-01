// SPDX-License-Identifier: GPL-3.0-or-later

use arabic::text::{self, html_escape};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

use crate::Settings;

/// Has no glyph. A line that begins with it runs from left to right.
const LEFT_TO_RIGHT_MARK: char = '\u{200E}';

/// An English line has at least one Latin letter for this many Arabic ones. A line with fewer is an Arabic
/// one in which a Latin word stands, such as `(DNA)`.
const ARABIC_FOR_ONE_LATIN: usize = 10;

/// What makes `[` the start of a command for Anki: it plays a sound, reads the text aloud, or gives it to
/// LaTeX.
const COMMANDS: [&str; 7] = ["sound:", "anki:", "/anki:", "latex]", "/latex]", "$", "/$"];

/// A recording may not be larger than this. Anki takes very long for a large one (`http.rs`).
const MAX_RECORDING: usize = 1024 * 1024;

/// A pronunciation out of a dictionary.
#[derive(Clone, Debug, PartialEq)]
pub struct Recording {
    /// The ending of the file name, such as `mp3`.
    pub extension: String,
    pub bytes: Vec<u8>,
}

/// A card. `sentence` and `definition` are HTML, as `marked_sentence` and `definition` make it. The
/// others are plain text.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Card {
    /// The dictionary form, or the word itself when nothing is known about it.
    pub word: String,
    pub sentence: String,
    pub gloss: String,
    pub definition: String,
    pub root: String,
    pub info: String,
    pub recording: Option<Recording>,
}

impl Card {
    /// The note as AnkiConnect takes it.
    pub(crate) fn note(&self, settings: &Settings) -> Value {
        // A note type without a field for the gloss shows it in place of a missing definition.
        let definition = if self.definition.is_empty() && settings.gloss.is_empty() {
            field(&self.gloss)
        } else {
            self.definition.clone()
        };
        let fields: Map<String, Value> = [
            (&settings.word, field(&self.word)),
            (&settings.sentence, self.sentence.clone()),
            (&settings.gloss, field(&self.gloss)),
            (&settings.definition, definition),
            (&settings.root, field(&self.root)),
            (&settings.info, field(&self.info)),
        ]
        .into_iter()
        .filter(|(name, _)| !name.is_empty())
        .map(|(name, text)| (name.clone(), Value::String(text)))
        .collect();
        let mut note = json!({
            "deckName": settings.deck,
            "modelName": settings.model,
            "fields": fields,
            "options": { "allowDuplicate": settings.allow_duplicate },
            "tags": settings.tags,
        });
        let recording = self.recording.as_ref();
        if let Some(recording) = recording.filter(|_| !settings.audio.is_empty()) {
            note["audio"] = json!([{
                "filename": recording.file_name(),
                "data": STANDARD.encode(&recording.bytes),
                "fields": [settings.audio],
            }]);
        }
        note
    }
}

/// A text as the HTML of a field.
fn field(text: &str) -> String {
    without_commands(&html_escape(text))
}

/// The same HTML without commands for Anki. A dictionary or a subtitle can have one, and nobody sees it in a
/// long entry. Other brackets stay as they are, because mpvacious compares the sentence with the subtitle.
fn without_commands(html: &str) -> String {
    let mut new = String::new();
    let mut rest = html;
    while let Some((before, behind)) = rest.split_once('[') {
        new.push_str(before);
        let begins_with = |command: &&str| {
            let start = behind.as_bytes().get(..command.len());
            start.is_some_and(|start| start.eq_ignore_ascii_case(command.as_bytes()))
        };
        let is_command = COMMANDS.iter().any(begins_with);
        new.push_str(if is_command { "&#91;" } else { "[" });
        rest = behind;
    }
    new + rest
}

fn hex(digest: &[u8]) -> String {
    let mut text = String::new();
    for byte in digest {
        text.push_str(&format!("{byte:02x}"));
    }
    text
}

impl Recording {
    /// `None` when Anki would not take it.
    pub fn new(extension: &str, bytes: Vec<u8>) -> Option<Recording> {
        let is_usable = !bytes.is_empty() && bytes.len() <= MAX_RECORDING;
        is_usable.then(|| Recording {
            extension: extension.to_string(),
            bytes,
        })
    }

    /// The name comes from the contents. So the same recording is stored once, and two dictionaries that
    /// both have a `1.mp3` do not overwrite each other's.
    fn file_name(&self) -> String {
        let name = hex(&Sha256::digest(&self.bytes)[..12]);
        let extension: String = self
            .extension
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .take(5)
            .collect();
        format!("mujam-{name}.{}", extension.to_ascii_lowercase())
    }
}

/// The sentence as HTML, with `<b>` around the clicked word. The tag is never inside a word, because that
/// can break the joining of its letters.
///
/// `pieces` are the words and what stands between them. The result is empty when nothing else with a
/// letter or a digit is there, because a word alone is no sentence. The card then shows the word itself.
pub fn marked_sentence<'a>(pieces: impl IntoIterator<Item = &'a str>, clicked: usize) -> String {
    let mut marked = String::new();
    let mut has_context = false;
    for (place, piece) in pieces.into_iter().enumerate() {
        // A text from a file or a subtitle can have line breaks, and the card shows them as spaces.
        let text = html_escape(piece);
        if place == clicked {
            marked.push_str(&format!("<b>{text}</b>"));
        } else {
            has_context |= piece.chars().any(char::is_alphanumeric);
            marked.push_str(&text);
        }
    }
    if has_context {
        without_commands(&marked.split_whitespace().collect::<Vec<_>>().join(" "))
    } else {
        String::new()
    }
}

/// The text of an entry as the reader sees it, as HTML for the card. Only its line breaks become tags.
///
/// On the card every line takes the direction of its first letter, and in Lane's and Salmoné's lexicon this
/// is a letter of the Arabic headword. So an English line that begins with an Arabic word gets a
/// left-to-right mark in front. Without it the English words would run from right to left.
pub fn definition(text: &str) -> String {
    let text = text.replace("\r\n", "\n").replace('\u{FFFC}', "");
    let mut lines: Vec<&str> = Vec::new();
    for line in text.trim().lines().map(str::trim) {
        // The elements of an entry leave several empty lines in a row behind.
        if line.is_empty() && lines.last().is_none_or(|last| last.is_empty()) {
            continue;
        }
        lines.push(line);
    }
    let lines = lines.into_iter().map(|line| {
        let mark = if is_english_behind_arabic(line) {
            LEFT_TO_RIGHT_MARK.to_string()
        } else {
            String::new()
        };
        mark + &field(line)
    });
    lines.collect::<Vec<_>>().join("<br>")
}

fn is_english_behind_arabic(line: &str) -> bool {
    if line.starts_with(LEFT_TO_RIGHT_MARK) {
        return false;
    }
    let is_letter = |c: &char| c.is_ascii_alphabetic() || text::is_arabic_letter(*c);
    let mut letters = line.chars().filter(is_letter);
    if !letters.next().is_some_and(text::is_arabic_letter) {
        return false;
    }
    let (mut arabic, mut latin) = (1, 0);
    for letter in letters {
        if letter.is_ascii() {
            latin += 1;
        } else {
            arabic += 1;
        }
    }
    latin * ARABIC_FOR_ONE_LATIN >= arabic
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_clicked_word_is_marked() {
        let pieces = ["كتاب", " و", "كتاب", "!"];
        assert_eq!(marked_sentence(pieces, 2), "كتاب و<b>كتاب</b>!");
        assert_eq!(marked_sentence(pieces, 0), "<b>كتاب</b> وكتاب!");
    }

    #[test]
    fn a_word_alone_is_no_sentence() {
        assert_eq!(marked_sentence(["«", "كتاب", "»."], 1), "");
        assert_eq!(marked_sentence(["كتاب", " 3"], 0), "<b>كتاب</b> 3");
        assert_eq!(marked_sentence(["DNA ", "كتاب"], 1), "DNA <b>كتاب</b>");
    }

    #[test]
    fn a_sentence_is_text_and_stays_on_one_line() {
        let marked = marked_sentence(["ذهب", "\n  ", "الطلاب", " <i>&"], 2);
        assert_eq!(marked, "ذهب <b>الطلاب</b> &lt;i&gt;&amp;");
    }

    #[test]
    fn a_text_gives_anki_no_commands() {
        let text =
            "[sound:a.mp3] [LaTeX]x[/latex] [$]y[/$] [$$]z[/$$] [anki:tts lang=ar]a[/anki:tts]";
        let escaped = text.replace('[', "&#91;");
        assert_eq!(definition(text), escaped);
        assert_eq!(marked_sentence([text, "كتاب"], 1), escaped + "<b>كتاب</b>");
        assert_eq!(definition("[موسيقى] [1] ["), "[موسيقى] [1] [");
        let card = Card {
            word: "[sound:a]".into(),
            ..Card::default()
        };
        let note = card.note(&Settings::default());
        assert_eq!(note["fields"]["Word"], "&#91;sound:a]");
    }

    #[test]
    fn a_recording_has_a_size() {
        assert!(Recording::new("mp3", vec![0]).is_some());
        assert!(Recording::new("mp3", Vec::new()).is_none());
        assert!(Recording::new("mp3", vec![0; MAX_RECORDING + 1]).is_none());
    }

    #[test]
    fn a_definition_keeps_its_lines_and_directions() {
        assert_eq!(
            definition("\n طالِب \n\n\n\n student <b> \n"),
            "طالِب<br><br>student &lt;b&gt;"
        );
        assert_eq!(definition("كِتَابٌ A book"), "\u{200E}كِتَابٌ A book");
        assert_eq!(definition("book كتاب"), "book كتاب");
        let arabic = "الحمض النووي هو المادة الوراثية في كل خلية (DNA)";
        assert_eq!(definition(arabic), arabic);
        assert_eq!(definition(" \n "), "");
    }

    #[test]
    fn a_note_has_only_the_fields_of_its_type() {
        let card = Card {
            word: "كِتاب".into(),
            gloss: "book & letter".into(),
            ..Card::default()
        };
        let settings = Settings {
            gloss: String::new(),
            info: String::new(),
            ..Settings::default()
        };
        let note = card.note(&settings);
        assert_eq!(note["fields"]["Definition"], "book &amp; letter");
        let fields: Vec<&String> = note["fields"].as_object().unwrap().keys().collect();
        assert_eq!(fields, ["Definition", "Root", "Sentence", "Word"]);
        assert_eq!(note["options"]["allowDuplicate"], true);
        assert!(note.get("audio").is_none());
    }

    #[test]
    fn a_recording_goes_into_its_own_field() {
        let mut card = Card {
            word: "كتاب".into(),
            recording: Some(Recording {
                extension: "MP3/../x".into(),
                bytes: b"sound".to_vec(),
            }),
            ..Card::default()
        };
        let note = card.note(&Settings::default());
        let sound = &note["audio"][0];
        assert_eq!(sound["fields"], json!(["Audio"]));
        assert_eq!(sound["data"], "c291bmQ=");
        let name = sound["filename"].as_str().unwrap().to_string();
        assert!(
            name.starts_with("mujam-") && name.contains(".mp3x"),
            "{name}"
        );

        card.recording.as_mut().unwrap().bytes = b"other".to_vec();
        let other = card.note(&Settings::default());
        assert_ne!(other["audio"][0]["filename"], name.as_str());

        let silent = Settings {
            audio: String::new(),
            ..Settings::default()
        };
        assert!(card.note(&silent).get("audio").is_none());
    }
}
