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

use arabic::text::html_escape;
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

/// The attributes of a drawing that can hold `url(…)`, as a stylesheet can.
const STYLES: [&str; 11] = [
    "clip-path",
    "cursor",
    "fill",
    "filter",
    "marker",
    "marker-end",
    "marker-mid",
    "marker-start",
    "mask",
    "stroke",
    "style",
];

/// Reads an article of the dictionary with this id. One that the parser cannot read in a reasonable time is
/// shown as plain text, with its tags.
pub fn clean(html: &str, id: &str) -> Document {
    let document = if is_too_nested(html) {
        Document::fragment(format!("<p>{}</p>", html_escape(html)))
    } else {
        Document::fragment(html)
    };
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
            let new = if key.starts_with("on")
                || ["imagesrcset", "ping", "srcdoc", "srcset"].contains(&key)
            {
                None
            } else if key == "href" && ["a", "area"].contains(&name) {
                link_address(value, id)
            } else if key == "href" && value.starts_with('#') {
                // A part of the same drawing.
                continue;
            } else if key == "href" || SOURCES.contains(&key) {
                file_address(value, id)
            } else if STYLES.contains(&key) {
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

/// The same for every `url(…)` and `@import "…"` in a stylesheet.
pub fn css_addresses(css: &str, id: &str) -> String {
    let mut new = String::new();
    // What is before `start` is in `new`.
    let (mut start, mut at) = (0, 0);
    while let Some(byte) = css.as_bytes().get(at) {
        // Everything that is looked for begins with one of these, and no other character has them in it.
        let found = match byte {
            b'u' | b'U' | b'@' | b'\\' => address_in_css(&css[at..]),
            _ => None,
        };
        let Some((before, address, behind)) = found else {
            at += 1;
            continue;
        };
        let address = match address.trim().strip_prefix('#') {
            // A part of the same drawing.
            Some(part) => format!("#{}", encoded(&decoded(part))),
            None => file_address(&address, id).unwrap_or_default(),
        };
        // Every sign that could end the string is encoded, or it is a `data:` address with none.
        let address = address.replace('"', "%22").replace('\\', "%5C");
        let address = address.replace(['\n', '\r', '\u{C}'], "");
        new.push_str(&css[start..at]);
        new.push_str(&format!("{before}url(\"{address}\")"));
        at = css.len() - behind.len();
        start = at;
    }
    new + &css[start..]
}

/// The address in the `url(…)` or `@import "…"` that begins here. In front of it is what the new address
/// needs before it, and behind it the rest of the stylesheet.
fn address_in_css(css: &str) -> Option<(&'static str, String, &str)> {
    if let Some(mut behind) = keyword(css, "@import") {
        behind = behind.trim_start();
        while let Some(comment) = behind.strip_prefix("/*") {
            // Without an end, the whole rest is a comment.
            behind = comment.split_once("*/").map_or("", |(_, rest)| rest);
            behind = behind.trim_start();
            if behind.is_empty() {
                return Some(("", String::new(), ""));
            }
        }
        // One with `url(…)` is found when that is reached.
        let (address, behind) = string(behind)?;
        return Some(("@import ", address, behind));
    }
    let behind = keyword(css, "url")?.strip_prefix('(')?.trim_start();
    let (address, behind) = match string(behind) {
        // A bracket between quotation marks belongs to the address.
        Some((address, behind)) => (address, behind.split_once(')').map_or("", |(_, rest)| rest)),
        None => {
            let (address, behind) = behind.split_once(')').unwrap_or((behind, ""));
            (address.to_string(), behind)
        }
    };
    Some(("", address, behind))
}

/// What stands behind this word when the stylesheet begins with it. Every letter of a word can also be
/// written as `\` with its number, and capitals do not count.
fn keyword<'a>(css: &'a str, word: &str) -> Option<&'a str> {
    let mut rest = css;
    for wanted in word.chars() {
        let (letter, behind) = match rest.strip_prefix('\\') {
            Some(behind) => {
                let digits = behind.bytes().take(6);
                let digits = digits.take_while(u8::is_ascii_hexdigit).count();
                let (number, behind) = behind.split_at(digits);
                match u32::from_str_radix(number, 16) {
                    Ok(number) => {
                        // One space ends the number.
                        let end = ["\r\n", " ", "\t", "\n", "\r", "\u{C}"];
                        let end = end.iter().find_map(|end| behind.strip_prefix(end));
                        (char::from_u32(number)?, end.unwrap_or(behind))
                    }
                    Err(_) => first(behind)?,
                }
            }
            None => first(rest)?,
        };
        if !letter.eq_ignore_ascii_case(&wanted) {
            return None;
        }
        rest = behind;
    }
    Some(rest)
}

fn first(text: &str) -> Option<(char, &str)> {
    let mut chars = text.chars();
    Some((chars.next()?, chars.as_str()))
}

/// The text between quotation marks that begins here, and what stands behind it.
fn string(css: &str) -> Option<(String, &str)> {
    let (quote, rest) = first(css).filter(|(quote, _)| ['"', '\''].contains(quote))?;
    let mut text = String::new();
    let mut chars = rest.chars();
    while let Some(c) = chars.next() {
        if c == quote {
            break;
        }
        if c != '\\' {
            text.push(c);
            continue;
        }
        match first(chars.as_str()) {
            Some((next @ ('"' | '\''), behind)) => {
                text.push(next);
                chars = behind.chars();
            }
            // Some write the paths of Windows here, so it stays in front of everything else.
            _ => text.push(c),
        }
    }
    Some((text, chars.as_str()))
}

/// How much work the nesting of an article may make: the sum, over all tags, of the elements that are open
/// there. The parser goes through the open elements again and again, and it opens some of them anew in every
/// paragraph. A dictionary with half a megabyte of `<div>` without an end would take a minute, and one with
/// the right mixture all memory. A real article of a megabyte stays far below this.
const MAX_NESTING: usize = 5_000_000;

/// Elements without an end, or with one that is often left out. They do not lie in each other.
const FLAT: [&str; 27] = [
    "area", "base", "br", "col", "dd", "dt", "embed", "hr", "img", "input", "li", "link", "meta",
    "optgroup", "option", "p", "param", "rp", "rt", "source", "tbody", "td", "tfoot", "th",
    "thead", "tr", "wbr",
];

/// Elements that stay open until their own end, also when the one around them has ended.
const FORMATTING: [&str; 14] = [
    "a", "b", "big", "code", "em", "font", "i", "nobr", "s", "small", "strike", "strong", "tt", "u",
];

/// Whether the parser would take too long for an article. This only estimates what it will do.
fn is_too_nested(html: &str) -> bool {
    let mut open: Vec<&str> = Vec::new();
    let mut formatting: Vec<&str> = Vec::new();
    let mut work = 0;
    for tag in html.split('<').skip(1) {
        let (is_end, tag) = match tag.strip_prefix('/') {
            Some(tag) => (true, tag),
            None => (false, tag),
        };
        if !tag.starts_with(|c: char| c.is_ascii_alphabetic()) {
            continue;
        }
        work += open.len() + formatting.len();
        if work > MAX_NESTING {
            return true;
        }
        let end = tag.find(|c: char| c.is_ascii_whitespace() || "/>".contains(c));
        let name = &tag[..end.unwrap_or(tag.len())];
        let is = |other: &&str| other.eq_ignore_ascii_case(name);
        if FLAT.iter().any(is) {
            continue;
        }
        let is_formatting = FORMATTING.iter().any(is);
        let list = if is_formatting {
            &mut formatting
        } else {
            &mut open
        };
        if !is_end {
            list.push(name);
        } else if let Some(at) = list.iter().rposition(|other| is(other)) {
            if is_formatting {
                list.remove(at);
            } else {
                list.truncate(at);
            }
        }
    }
    false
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
    fn a_drawing_loads_nothing_from_the_internet() {
        assert_eq!(
            cleaned("<svg><path fill=\"url(http://a.b/c#d)\" stroke=\"url(#e)\" mask=\"none\"/></svg>"),
            "<svg><path fill=\"url(&quot;&quot;)\" stroke=\"url(&quot;#e&quot;)\" mask=\"none\"></path></svg>"
        );
        let html = "<link rel=\"preload\" as=\"image\" imagesrcset=\"http://a.b/c 1x\">";
        assert!(!cleaned(html).contains("a.b"));
    }

    #[test]
    fn an_article_with_endless_nesting_is_shown_as_text() {
        // Without the limit, this takes minutes.
        for html in [
            "<div>".repeat(100_000),
            "<p><font>".repeat(50_000),
            "<DIV></p>".repeat(50_000),
        ] {
            assert!(cleaned(&html).starts_with("<p>&lt;"));
        }
        // Many tags are no problem, and neither is a sloppy article.
        for html in [
            "<div><b>a</b><br></div>".repeat(50_000),
            "<p>a<li>b".repeat(50_000),
            "<div><span>a</div>".repeat(50_000),
            "<div>".repeat(1000),
        ] {
            assert!(!is_too_nested(&html));
        }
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
            // A letter can be written as a number.
            ("u\\72 l(http://a.b/c)", "url(\"\")"),
            ("\\000075\\R\\6c(c.png)", "url(\"mujam://res/id/c.png\")"),
            ("a{content:\"\\201C\"}", "a{content:\"\\201C\"}"),
            (
                "@import 'a.css' print;",
                "@import url(\"mujam://res/id/a.css\") print;",
            ),
            ("@IMPORT/**/\"http://a.b/c\";", "@import url(\"\");"),
            (
                "@import url(a.css);",
                "@import url(\"mujam://res/id/a.css\");",
            ),
            ("@import/*", "url(\"\")"),
            ("fill:url(#a)", "fill:url(\"#a\")"),
            (
                "url(\"data:a\\\"b\\\") c\") d",
                "url(\"data:a%22b%22) c\") d",
            ),
            ("url(data:a\\)", "url(\"data:a%5C\")"),
            ("url('img\\a.png')", "url(\"mujam://res/id/img/a.png\")"),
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
