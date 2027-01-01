// SPDX-License-Identifier: AGPL-3.0-only

//! What the page shows about a sentence and a word, and what a card says about it. Both are made here, so
//! they agree.

use arabic::headwords::Headwords;
use arabic::morph::Morph;
use arabic::resolve::Word;
use arabic::sentence::{self, Piece, MAX_WORDS};
use arabic::text::{self, TokenKind};
use serde::Serialize;

/// A piece of the sentence: a word, or what stands between two words.
#[derive(Debug, PartialEq, Serialize)]
pub struct PieceView {
    pub text: String,
    pub is_word: bool,
    /// Whether a dictionary has something for the word.
    pub has_entry: bool,
}

/// A word as the page describes it.
#[derive(Debug, PartialEq, Serialize)]
pub struct WordView {
    /// The word as it stands in the text.
    pub text: String,
    pub readings: Vec<ReadingView>,
    /// The place in `readings` of the one that is described. `None` when nothing is known of the word.
    pub active: Option<usize>,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct ReadingView {
    /// The place of the reading among all readings of the word. The page sends it back after a click.
    pub id: usize,
    pub lemma: String,
    /// The word class.
    pub label: String,
    pub gloss: String,
    /// The word taken apart. Empty when it has only one part.
    pub parts: String,
    pub roots: Vec<String>,
    pub has_entry: bool,
}

/// The sentence on one line. A subtitle has line breaks, and text out of a PDF has one in every line.
pub fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn pieces<'a>(morph: &'a Morph, headwords: &Headwords, text: &'a str) -> Vec<Piece<'a>> {
    sentence::pieces(morph, headwords, text, MAX_WORDS)
}

pub fn piece(piece: &Piece) -> PieceView {
    PieceView {
        text: piece.token.text.to_string(),
        // The words behind the limit are not analysed and cannot be clicked.
        is_word: piece.token.kind == TokenKind::Word && piece.word.is_some(),
        has_entry: piece
            .word
            .as_ref()
            .is_some_and(|word| word.target.is_some()),
    }
}

/// The reading to describe: the one that was asked for, else the one that the sentence suggests.
pub fn active(word: &Word, asked: Option<usize>) -> Option<usize> {
    asked
        .filter(|at| *at < word.analyzed.readings.len())
        .or(word.chosen)
}

/// Describes a word. Besides the active reading there are the more probable ones that no dictionary has,
/// three at most, and those that `Word::shown` names.
pub fn word(word: &Word, asked: Option<usize>) -> WordView {
    let active = active(word, asked);
    let before = (0..word.chosen.unwrap_or(0)).take(3);
    let mut readings: Vec<ReadingView> = Vec::new();
    // The active one comes first, so that none that looks the same takes its place.
    let places = active.into_iter().chain(before).chain(word.shown());
    for at in places {
        let Some(reading) = word.analyzed.readings.get(at) else {
            continue;
        };
        let roots: Vec<String> = word
            .root_spellings(at)
            .into_iter()
            .map(String::from)
            .collect();
        // Two readings can differ in a way that the page does not show.
        let looks_same = |other: &ReadingView| {
            other.id == at
                || (other.lemma == reading.lemma
                    && other.label == reading.label
                    && other.roots == roots)
        };
        if readings.iter().any(looks_same) {
            continue;
        }
        readings.push(ReadingView {
            id: at,
            lemma: reading.lemma.clone(),
            label: reading.label.clone(),
            gloss: reading.gloss.clone(),
            parts: if reading.parts > 1 {
                reading.seg.clone()
            } else {
                String::new()
            },
            roots,
            has_entry: word.content[at],
        });
    }
    readings.sort_by_key(|reading| reading.id);
    WordView {
        text: word.analyzed.token.to_string(),
        active: active.and_then(|at| readings.iter().position(|reading| reading.id == at)),
        readings,
    }
}

/// Whether a text is another spelling of this word: as it stands in the sentence, its dictionary form or one of
/// its roots.
pub fn belongs(word: &Word, asked: Option<usize>, text: &str) -> bool {
    let key = text::skeleton(text.trim());
    if key.is_empty() {
        return false;
    }
    let of_reading = |at: usize| {
        word.analyzed.readings[at].key == key
            || word.root_spellings(at).iter().any(|root| *root == key)
    };
    text::lookup_key(word.analyzed.token) == key || active(word, asked).is_some_and(of_reading)
}

/// The card for a word. `marked` is its sentence and `definition` the text that the reader has chosen.
/// `is_in_text` says that it is a word of the field and not one out of an entry.
pub fn card(
    word: &Word,
    asked: Option<usize>,
    marked: String,
    is_in_text: bool,
    definition: &str,
) -> Result<anki::Card, String> {
    let definition = anki::definition(definition);
    let Some(at) = active(word, asked) else {
        if definition.is_empty() {
            return Err("nothing is known about this word. Select a text in an entry first".into());
        }
        return Ok(anki::Card {
            word: word.analyzed.token.to_string(),
            sentence: marked,
            definition,
            ..anki::Card::default()
        });
    };
    let reading = &word.analyzed.readings[at];
    let mut info = reading.label.clone();
    // The parts explain the word that the reader has met.
    if reading.parts > 1 && is_in_text {
        info.push_str(&format!(" · {}", reading.seg));
    }
    Ok(anki::Card {
        word: reading.lemma.clone(),
        sentence: marked,
        gloss: reading.gloss.clone(),
        definition,
        root: word.root_spellings(at).join(" / "),
        info,
        recording: None,
    })
}

/// The text as one Arabic word, `None` when it is a phrase or in another language.
pub fn only_word(text: &str) -> Option<&str> {
    text::only_word(text.trim())
}

#[cfg(test)]
mod tests {
    use arabic::testing::mini_db;

    use super::*;

    fn with<T>(text: &str, check: impl FnOnce(Vec<Piece>) -> T) -> T {
        let morph = Morph::compiled(&mini_db());
        let headwords = Headwords::of(&[&["كتاب", "طالب", "علم", "طلب"]]);
        check(pieces(&morph, &headwords, text))
    }

    #[test]
    fn a_sentence_shows_which_words_have_an_entry() {
        with("قرأ الطلاب!", |pieces| {
            let views: Vec<PieceView> = pieces.iter().map(piece).collect();
            let words: Vec<(&str, bool)> = views
                .iter()
                .filter(|view| view.is_word)
                .map(|view| (view.text.as_str(), view.has_entry))
                .collect();
            assert_eq!(words, [("قرأ", false), ("الطلاب", true)]);
        });
    }

    #[test]
    fn another_reading_can_be_asked_for() {
        with("علم", |pieces| {
            let analysed = pieces[0].word.as_ref().unwrap();
            let first = word(analysed, None);
            assert!(first.readings.len() > 1, "{first:?}");
            let other = first
                .readings
                .iter()
                .find(|reading| Some(reading.id) != analysed.chosen)
                .unwrap();
            let next = word(analysed, Some(other.id));
            assert_eq!(next.readings[next.active.unwrap()].lemma, other.lemma);
            // A number that is no reading stands for the chosen one.
            assert_eq!(word(analysed, Some(99)).active, first.active);
        });
    }

    #[test]
    fn a_card_says_what_the_page_says() {
        with("كتاب الطلاب", |pieces| {
            let analysed = pieces[2].word.as_ref().unwrap();
            let marked = anki::marked_sentence(pieces.iter().map(|piece| piece.token.text), 2);
            let card = card(analysed, None, marked, true, "a student\n").unwrap();
            assert_eq!(card.word, "طالِب");
            assert_eq!(card.sentence, "كتاب <b>الطلاب</b>");
            assert_eq!(card.definition, "a student");
            assert_eq!(card.root, "طلب");
            assert!(card.info.contains(" · ال + "), "{}", card.info);
        });
    }

    #[test]
    fn a_root_belongs_to_its_word() {
        with("قرأ الطلاب", |pieces| {
            let word = pieces[2].word.as_ref().unwrap();
            for text in ["طالِب", "طلب", "الطلاب", "الطُّلَّاب"] {
                assert!(belongs(word, None, text), "{text}");
            }
            for text in ["كتاب", "", "student"] {
                assert!(!belongs(word, None, text), "{text}");
            }
        });
    }

    #[test]
    fn a_single_word_has_its_parts_on_the_card() {
        with("الطلاب", |pieces| {
            let word = pieces[0].word.as_ref().unwrap();
            let info = |is_in_text| {
                card(word, None, String::new(), is_in_text, "")
                    .unwrap()
                    .info
            };
            assert!(info(true).contains("ال + "));
            assert!(!info(false).contains("ال + "));
        });
    }

    #[test]
    fn an_unknown_word_needs_a_definition() {
        with("ژژژ كتاب", |pieces| {
            let analysed = pieces[0].word.as_ref().unwrap();
            assert!(card(analysed, None, String::new(), true, " ").is_err());
            let card = card(analysed, None, String::new(), true, "a noise").unwrap();
            assert_eq!((&*card.word, &*card.definition), ("ژژژ", "a noise"));
        });
    }

    #[test]
    fn subtitles_become_one_line() {
        assert_eq!(one_line(" ذهب\r\n  الطلاب\n"), "ذهب الطلاب");
    }
}
