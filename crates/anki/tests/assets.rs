// SPDX-License-Identifier: GPL-3.0-or-later

//! The files of the Anki note type fit together, and they fit the default settings.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use anki::Settings;

fn asset(name: &str) -> String {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
    fs::read_to_string(folder.join(name)).expect("the file is there")
}

/// Everything that stands between `start` and `end`.
fn between<'a>(text: &'a str, start: &str, end: &str) -> Vec<&'a str> {
    let rest = text.split(start).skip(1);
    rest.map(|rest| rest.split_once(end).expect("it has an end").0)
        .collect()
}

/// The default names of the fields, in the order of the note type.
fn fields() -> [String; 9] {
    let anki = Settings::default();
    [
        anki.word,
        anki.sentence,
        anki.gloss,
        anki.definition,
        anki.root,
        anki.info,
        anki.audio,
        "SentenceAudio".into(),
        "Thumbnail".into(),
    ]
}

#[test]
fn arabic_text_uses_noto_naskh_on_both_sides_and_inside_definitions() {
    let css = asset("arabic-sentence.css");
    assert!(css.contains(r#".ar { font-family: "Noto Naskh Arabic","#));
    assert!(css.contains(r#"src: local("Noto Naskh Arabic"),"#));
    assert!(css.contains(
        r#".card {
  font-family: "GDA Arabic","#
    ));
}

#[test]
fn the_back_shows_every_field() {
    let back = asset("arabic-sentence.back.html");
    for field in fields() {
        assert!(back.contains(&format!("{{{{{field}}}}}")), "{field}");
    }
}

/// `{{#Word}}` and `{{^Word}}` begin a part that is shown only when the field has a text, or only when it
/// is empty. `{{/Word}}` ends it.
#[test]
fn the_front_gives_nothing_away() {
    let front = asset("arabic-sentence.front.html");
    let names = between(&front, "{{", "}}").into_iter();
    let names: BTreeSet<&str> = names
        .map(|name| name.trim_start_matches(['#', '^', '/']))
        .collect();
    let anki = Settings::default();
    assert_eq!(names, BTreeSet::from([&*anki.sentence, &*anki.word]));
}

#[test]
fn every_class_of_the_templates_has_a_style() {
    let css = asset("arabic-sentence.css");
    let selectors = css.split('}').filter_map(|rule| rule.split_once('{'));
    let selectors: Vec<&str> = selectors
        .flat_map(|(selector, _)| selector.split([' ', ',', '\n']))
        .collect();
    let mut classes = BTreeSet::new();
    let templates = ["arabic-sentence.front.html", "arabic-sentence.back.html"].map(asset);
    for template in &templates {
        for class in between(template, "class=\"", "\"") {
            classes.extend(class.split(' '));
        }
    }
    assert!(classes.len() > 1, "{classes:?}");
    for class in classes {
        assert!(selectors.contains(&&*format!(".{class}")), "{class}");
    }
}

/// The card has to work on a phone and without a network. Bold letters smear their vowel marks, and
/// `inline-block` can break the joining of letters.
#[test]
fn what_the_card_must_not_have() {
    let parts = [
        "arabic-sentence.front.html",
        "arabic-sentence.back.html",
        "arabic-sentence.css",
    ];
    let card = parts.map(asset).concat();
    for text in ["<script", "url(", "@import", "http", "bold", "inline-block"] {
        assert!(!card.contains(text), "{text}");
    }
}
