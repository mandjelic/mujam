// SPDX-License-Identifier: AGPL-3.0-only

//! The HTML of an article as the window can show it: without scripts, and with addresses that the program
//! answers.
//!
//! | In a dictionary | For the window |
//! |---|---|
//! | `entry://WORD`, `bword://WORD` | `mujam://lookup/WORD` |
//! | `sound://FILE` | `mujam://sound/ID/FILE` |
//! | the name of a picture or stylesheet | `mujam://res/ID/FILE` |
//!
//! The window does not let an article run scripts anyway. They are taken out here as well, so that a card
//! made out of the article has none either.

use dom_query::{Document, NodeRef};

use crate::reader::{decoded, encoded};

/// Elements that are no text. They would run something, load something or change the whole page. What is in
/// a `template` is no part of the document, so it would not be cleaned, and `animate` and `set` give a link
/// in a drawing another address later.
const REMOVED: [&str; 16] = [
    "animate", "applet", "base", "button", "embed", "form", "frame", "frameset", "iframe", "input",
    "meta", "noscript", "object", "script", "set", "template",
];

/// The attributes that name a file.
const SOURCES: [&str; 4] = ["src", "poster", "background", "data"];

const SOUNDS: [&str; 9] = [
    ".aac", ".flac", ".m4a", ".mp3", ".oga", ".ogg", ".opus", ".spx", ".wav",
];

/// Reads an article of the dictionary with this id.
pub fn clean(html: &str, id: &str) -> Document {
    let document = Document::fragment(html);
    for node in document.root().descendants() {
        if !node.is_element() {
            continue;
        }
        let name = node.node_name().unwrap_or_default().to_string();
        let name = name.as_str();
        if REMOVED.contains(&name) {
            node.remove_from_parent();
            continue;
        }
        if name == "style" {
            let css = node.text();
            let new = css_addresses(&css, id);
            if *new != *css {
                node.set_text(new);
            }
        }
        for attribute in node.attrs() {
            let key: &str = attribute.name.local.as_ref();
            let value: &str = &attribute.value;
            let new = if key.starts_with("on") || ["ping", "srcdoc", "srcset"].contains(&key) {
                None
            } else if key == "href" && ["a", "area"].contains(&name) {
                link_address(value, id)
            } else if key == "href" && value.starts_with('#') {
                // A part of the same drawing.
                continue;
            } else if key == "href" || SOURCES.contains(&key) {
                file_address(value, id)
            } else if key == "style" {
                Some(css_addresses(value, id))
            } else {
                continue;
            };
            match new {
                Some(new) => node.set_attr(key, &new),
                None => node.remove_attr(key),
            }
        }
        mark_sound(&node);
    }
    document
}

/// The HTML of a whole article. The parser puts it into an element of its own, which is left out.
pub fn inner(document: &Document) -> String {
    document.html_root().inner_html().to_string()
}

/// The class by which the stylesheet gives an empty link to a sound its sign.
fn mark_sound(node: &NodeRef) {
    let address = node.attr("href");
    if address.is_some_and(|address| address.starts_with("mujam://sound/")) {
        node.add_class("sound");
    }
}

/// What stands in front of `:` in an address, in small letters, and the rest without slashes in front.
/// A word before a colon in an Arabic text is none.
fn scheme(address: &str) -> Option<(String, &str)> {
    let (scheme, rest) = address.split_once(':')?;
    let is_scheme = scheme.len() > 1
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c));
    is_scheme.then(|| (scheme.to_ascii_lowercase(), rest.trim_start_matches('/')))
}

fn is_sound(file: &str) -> bool {
    let file = file.to_ascii_lowercase();
    SOUNDS.iter().any(|ending| file.ends_with(ending))
}

fn lookup(word: &str) -> Option<String> {
    let word = decoded(word);
    // The place inside the other article is not kept.
    let word = word.split('#').next().unwrap_or_default().trim();
    let word = word.trim_end_matches('/');
    (!word.is_empty()).then(|| format!("mujam://lookup/{}", encoded(word)))
}

fn in_dictionary(what: &str, file: &str, id: &str) -> Option<String> {
    let file = decoded(file).replace('\\', "/");
    let file = file.trim_start_matches(['/', '.']);
    (!file.is_empty()).then(|| format!("mujam://{what}/{id}/{}", encoded(file)))
}

/// The address of a link that a reader can click. `None` when it leads nowhere.
fn link_address(address: &str, id: &str) -> Option<String> {
    let address = address.trim();
    if address.starts_with('#') {
        return Some(address.to_string());
    }
    let Some((scheme, rest)) = scheme(address) else {
        return if is_sound(address) {
            in_dictionary("sound", address, id)
        } else {
            lookup(address)
        };
    };
    match scheme.as_str() {
        "entry" | "bword" | "dict" | "d" if rest.starts_with('#') => Some(rest.to_string()),
        "entry" | "bword" | "dict" | "d" => lookup(rest),
        "sound" => in_dictionary("sound", rest, id),
        "file" if is_sound(rest) => in_dictionary("sound", rest, id),
        "http" | "https" | "mailto" => Some(address.to_string()),
        _ => None,
    }
}

/// The address of a file that the article shows. Files from the internet are left out: the program works
/// without it, and nobody should learn which word was looked up.
fn file_address(address: &str, id: &str) -> Option<String> {
    let address = address.trim();
    match scheme(address) {
        None => in_dictionary("res", address, id),
        Some((scheme, rest)) => match scheme.as_str() {
            "file" | "sound" => in_dictionary("res", rest, id),
            "data" => Some(address.to_string()),
            _ => None,
        },
    }
}

/// The same for every `url(…)` in a stylesheet.
pub fn css_addresses(css: &str, id: &str) -> String {
    let mut new = String::new();
    let mut rest = css;
    let next = |css: &str| {
        let mut windows = css.as_bytes().windows(4);
        windows.position(|start| start.eq_ignore_ascii_case(b"url("))
    };
    while let Some(at) = next(rest) {
        let behind = rest[at + 4..].trim_start();
        let (address, after) = match behind.chars().next() {
            // A bracket between quotation marks belongs to the address.
            Some(quote @ ('"' | '\'')) => {
                let (address, after) = behind[1..].split_once(quote).unwrap_or((&behind[1..], ""));
                (
                    address,
                    after.split_once(')').map_or("", |(_, after)| after),
                )
            }
            _ => behind.split_once(')').unwrap_or((behind, "")),
        };
        let address = file_address(address, id).unwrap_or_default();
        new.push_str(&rest[..at]);
        // Every sign that could end the string is encoded, or it is a `data:` address with none.
        new.push_str(&format!("url(\"{}\")", address.replace('"', "%22")));
        rest = after;
    }
    new + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cleaned(html: &str) -> String {
        inner(&clean(html, "id"))
    }

    #[test]
    fn links_lead_to_the_program() {
        for (address, expected) in [
            ("entry://كتب", Some("mujam://lookup/%D9%83%D8%AA%D8%A8")),
            ("bword://a%20b", Some("mujam://lookup/a%20b")),
            ("entry://a/b#c", Some("mujam://lookup/a/b")),
            ("a b", Some("mujam://lookup/a%20b")),
            ("entry://#part", Some("#part")),
            ("#part", Some("#part")),
            ("sound://x\\y.mp3", Some("mujam://sound/id/x/y.mp3")),
            ("x/y.MP3", Some("mujam://sound/id/x/y.MP3")),
            ("https://example.org/?a=b", Some("https://example.org/?a=b")),
            ("javascript:alert(1)", None),
            (" JavaScript:alert(1)", None),
            ("entry://", None),
        ] {
            assert_eq!(
                link_address(address, "id").as_deref(),
                expected,
                "{address}"
            );
        }
    }

    #[test]
    fn files_come_out_of_the_dictionary() {
        for (address, expected) in [
            ("a b.png", Some("mujam://res/id/a%20b.png")),
            ("/img/a%20b.png", Some("mujam://res/id/img/a%20b.png")),
            ("./a.css", Some("mujam://res/id/a.css")),
            ("file://a.png", Some("mujam://res/id/a.png")),
            (
                "data:image/png;base64,AA==",
                Some("data:image/png;base64,AA=="),
            ),
            ("http://example.org/a.png", None),
        ] {
            assert_eq!(
                file_address(address, "id").as_deref(),
                expected,
                "{address}"
            );
        }
    }

    #[test]
    fn nothing_in_an_article_runs() {
        let html = "<p onclick=\"x()\" class=\"a\">text<script>x()</script></p>\
                    <iframe src=\"a.html\">b</iframe><SCRIPT src=x></SCRIPT><meta charset=\"x\">\
                    <svg onload=\"x()\"><script>y()</script><a xlink:href=\"javascript:x()\">c</a></svg>";
        let found = cleaned(html);
        assert_eq!(found, "<p class=\"a\">text</p><svg><a>c</a></svg>");
        let html = "a<template shadowrootmode=\"open\"><script>x()</script></template>\
                    <style onload=\"x()\">b{}</style>\
                    <svg><a><set attributeName=\"href\" to=\"javascript:x()\"></set>c</a></svg>";
        let found = cleaned(html);
        assert_eq!(found, "a<style>b{}</style><svg><a>c</a></svg>");
    }

    #[test]
    fn a_drawing_keeps_its_pictures_and_parts() {
        assert_eq!(
            cleaned("<svg><image xlink:href=\"p.png\"/><use href=\"#a\"/></svg>"),
            "<svg><image xlink:href=\"mujam://res/id/p.png\"></image><use href=\"#a\"></use></svg>"
        );
    }

    #[test]
    fn every_address_in_a_stylesheet_is_found() {
        for (css, expected) in [
            ("a{b:url(c.png)}", "a{b:url(\"mujam://res/id/c.png\")}"),
            (
                "a{b:URL( \"c (1).png\" ) d}",
                "a{b:url(\"mujam://res/id/c%20%281%29.png\") d}",
            ),
            (
                "url('data:x,f(1)') url(d)",
                "url(\"data:x,f(1)\") url(\"mujam://res/id/d\")",
            ),
            ("url(https://example.org/a)", "url(\"\")"),
            ("url('a", "url(\"mujam://res/id/a\")"),
            ("كتاب url(", "كتاب url(\"\")"),
        ] {
            assert_eq!(css_addresses(css, "id"), expected, "{css}");
        }
    }

    #[test]
    fn an_article_keeps_its_looks() {
        assert_eq!(
            cleaned(
                "<link rel=\"stylesheet\" href=\"a.css\"><style>.a{background:url('b.png')}</style>\
                 <a href=\"sound://c.mp3\"></a><b style=\"color:red\">d"
            ),
            "<link rel=\"stylesheet\" href=\"mujam://res/id/a.css\">\
             <style>.a{background:url(\"mujam://res/id/b.png\")}</style>\
             <a href=\"mujam://sound/id/c.mp3\" class=\"sound\"></a><b style=\"color:red\">d</b>"
        );
    }
}
