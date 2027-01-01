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

use std::time::{Duration, Instant};

use arabic::text::html_escape;
use dom_query::{Document, NodeRef};
use html5ever::tendril::TendrilSink;
use html5ever::tree_builder::TreeBuilderOpts;
use html5ever::{local_name, ns, ParseOpts, QualName};

use crate::reader::{decoded, encoded};

/// Elements that are no text. They would run something, load something or change the whole page. What is in
/// a `template` is no part of the document, so it would not be cleaned, and `animate` and `set` give a link
/// in a drawing another address later. The text of the last four is written out as it is, so that the browser
/// could find elements in it.
const REMOVED: [&str; 20] = [
    "animate",
    "applet",
    "base",
    "button",
    "embed",
    "form",
    "frame",
    "frameset",
    "iframe",
    "input",
    "meta",
    "noscript",
    "object",
    "script",
    "set",
    "template",
    "noembed",
    "noframes",
    "plaintext",
    "xmp",
];

/// Elements that have only text in HTML. In a drawing they can have others.
const ONLY_TEXT: [&str; 3] = ["style", "textarea", "title"];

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
    let document = parsed(html, PARSE_TIME)
        .unwrap_or_else(|| Document::fragment(format!("<p>{}</p>", html_escape(html))));
    for node in document.root().descendants() {
        if node.is_comment() {
            node.remove_from_parent();
            continue;
        }
        if !node.is_element() {
            continue;
        }
        let name = node.node_name().unwrap_or_default().to_string();
        let name = name.as_str();
        if REMOVED.contains(&name) {
            node.remove_from_parent();
            continue;
        }
        if ONLY_TEXT.contains(&name) {
            // The browser reads the article once more and can take such an element for one of the other
            // kind, as in `<math><mtext><table><mglyph><style>`. So nothing in it may look like a tag.
            let text = node.text();
            let new = if name == "style" {
                without_tags(&css_addresses(&text, id))
            } else {
                text.to_string()
            };
            if *new != *text || !node.element_children().is_empty() {
                node.set_text(new);
            }
        }
        for attribute in node.attrs() {
            let key: &str = attribute.name.local.as_ref();
            let value: &str = &attribute.value;
            // `<img name="body">` would stand for `document.body` in the page.
            let is_bad_name = key == "name" && !["a", "map"].contains(&name);
            let new = if key.starts_with("on")
                || ["imagesrcset", "ping", "srcdoc", "srcset"].contains(&key)
                || is_bad_name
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

/// A stylesheet with the same meaning in which nothing looks like a tag or a comment of HTML.
fn without_tags(css: &str) -> String {
    let css = css.replace("<!--", "").replace("-->", "");
    let mut new = String::new();
    let mut rest = css.as_str();
    while let Some((before, behind)) = rest.split_once('<') {
        new.push_str(before);
        let is_tag = behind.starts_with(|c: char| c.is_ascii_alphabetic() || "/!?".contains(c));
        new.push_str(if is_tag { "\\3C " } else { "<" });
        rest = behind;
    }
    new + rest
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

/// The parser may take this long for an article. It goes through the open elements again and again, and it
/// opens some of them anew in every paragraph. So half a megabyte of `<div>` without an end would take minutes,
/// and the right mixture all memory. A real article takes some milliseconds.
const PARSE_TIME: Duration = Duration::from_secs(3);

/// An article may not have more elements and pieces of text than this.
const MAX_NODES: usize = 1_000_000;

/// The parser gets so many bytes at a time, and the limits are looked at in between.
const PIECE: usize = 512;

/// Reads the HTML as `Document::fragment` does. `None` when it goes beyond one of the limits.
fn parsed(html: &str, time: Duration) -> Option<Document> {
    let options = ParseOpts {
        tree_builder: TreeBuilderOpts {
            scripting_enabled: false,
            drop_doctype: true,
            ..TreeBuilderOpts::default()
        },
        ..ParseOpts::default()
    };
    let body = QualName::new(None, ns!(html), local_name!("body"));
    let sink = Document::fragment_sink();
    let mut parser = html5ever::parse_fragment(sink, options, body, Vec::new(), false);
    let start = Instant::now();
    let mut rest = html;
    while !rest.is_empty() {
        let (piece, behind) = rest.split_at(rest.floor_char_boundary(PIECE));
        parser.process(piece.into());
        rest = behind;
        let nodes = parser.tokenizer.sink.sink.tree.len();
        if nodes > MAX_NODES || start.elapsed() > time {
            return None;
        }
    }
    Some(parser.finish())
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
    fn an_article_with_endless_nesting_is_not_read() {
        // Without the limits, each of these takes minutes or all memory.
        let fonts: Vec<String> = (0..2000)
            .map(|n| format!("<font a{n} title=\"</font>\">"))
            .collect();
        for html in [
            "<div>".repeat(200_000),
            "<DIV></p>".repeat(200_000),
            "<div><!--</div>-->".repeat(200_000),
            "<div title=\"</div>\">".repeat(200_000),
            "<optgroup>".repeat(200_000),
            // Each paragraph opens all of them anew.
            "<p>".to_owned() + &fonts.concat() + &"<p>x".repeat(50_000),
            "a<br>".repeat(MAX_NODES),
        ] {
            let start = html.get(..30).unwrap_or_default();
            assert!(
                parsed(&html, Duration::from_millis(500)).is_none(),
                "{start}"
            );
        }
        // Many tags are no problem, and neither is a sloppy article or a large drawing.
        for html in [
            "<div><b>a</b><br></div>".repeat(50_000),
            "<p>a<li>b".repeat(50_000),
            "<div>".repeat(1000),
            format!("<svg>{}</svg>", "<path d=\"M0 0\"/>".repeat(4000)),
        ] {
            assert!(parsed(&html, Duration::from_secs(60)).is_some());
        }
    }

    #[test]
    fn an_article_in_pieces_is_the_same() {
        let text = "<p>كِتَاب &amp; a\r\nb<b title='x y'>c</b></p><!--d-->";
        for start in 0..PIECE {
            let html = "a".repeat(start) + &text.repeat(20);
            let pieces = parsed(&html, Duration::from_secs(60)).unwrap();
            assert_eq!(pieces.html(), Document::fragment(html).html());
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

    #[test]
    fn a_stylesheet_cannot_hide_elements() {
        // The browser reads what the parser has written once more, and can see other elements in it. The
        // content policy does not stop `preconnect`.
        let link = "<link rel=preconnect href=https://word.example>";
        for html in [
            format!("<math><mtext><table><mglyph><style><p>{link}</style>"),
            format!("<math><mtext><table><mglyph><style><!--</style>{link}-->"),
            format!("<svg><style><a title=\"</style>{link}\">b</a></style></svg>"),
            format!("<svg><title><a title=\"</title>{link}\">b</a></title></svg>"),
            format!("<xmp>{link}</xmp><noembed>{link}</noembed><noframes>{link}</noframes>"),
            format!("<!--{link}-->a"),
            format!("<plaintext>{link}"),
        ] {
            let found = cleaned(&html);
            // What the parser has read as a link is written with quotation marks, and has lost its address.
            assert!(!found.contains("<link rel=preconnect"), "{html}: {found}");
            assert!(
                !found.contains("<link rel=\"preconnect\" href"),
                "{html}: {found}"
            );
        }
        for (css, expected) in [
            ("<!-- a>b{c:'<'} -->", " a>b{c:'<'} "),
            ("a{b:'</c>'}", "a{b:'\\3C /c>'}"),
        ] {
            let found = cleaned(&format!("<style>{css}"));
            assert_eq!(found, format!("<style>{expected}</style>"));
        }
    }

    #[test]
    fn a_picture_does_not_take_the_place_of_the_page() {
        let html = "<img name=\"body\" src=\"a.png\"><a name=\"b\"></a>";
        let expected = "<img src=\"mujam://res/id/a.png\"><a name=\"b\"></a>";
        assert_eq!(cleaned(html), expected);
    }
}
