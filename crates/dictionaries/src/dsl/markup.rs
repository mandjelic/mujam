// SPDX-License-Identifier: AGPL-3.0-only

//! The markup of DSL articles, turned into HTML.
//!
//! Every line becomes a block of its own, so that a line in Arabic and the next one in English each get
//! their direction. Tags of DSL need not be nested well. What is still open at the end of a line is closed
//! there and opened again in the next one.

use std::collections::HashMap;

use arabic::text::html_escape;

use super::{letters, Comments, Letter};
use crate::data::MAX_HTML;
use crate::reader::encoded;

/// A tag is not longer than this. A bracket without an end is a letter, and nobody looks for its end in
/// the whole rest of the line.
const MAX_TAG: usize = 200;

/// More tags than this are not open at the same time. All of them are written again for every line.
const MAX_OPEN: usize = 50;

/// The HTML of a card: the headword under which it was found, and its lines.
///
/// It is an error when they become too long.
pub fn card(
    text: &str,
    headword: &str,
    abbreviations: &HashMap<String, String>,
) -> Result<String, String> {
    let heading = html_escape(headword);
    let mut writer = Writer {
        headword,
        abbreviations,
        html: format!("<h3 class=\"headword\" dir=\"auto\">{heading}</h3>"),
        line: String::new(),
        is_empty: true,
        margin: 0,
        open: Vec::new(),
    };
    for line in body(text) {
        let line = line.trim();
        match line.strip_prefix('@') {
            Some(inner) => {
                writer.end_line();
                writer.open.clear();
                writer.margin = 0;
                let inner = html_escape(&plain_letters(&letters(inner.trim())));
                if !inner.is_empty() {
                    let heading = format!("<h4 class=\"headword\" dir=\"auto\">{inner}</h4>");
                    writer.html.push_str(&heading);
                }
            }
            None => {
                writer.write(line);
                writer.end_line();
            }
        }
        if writer.is_too_long() {
            return Err("an article is too long".to_string());
        }
    }
    Ok(writer.html)
}

/// The text of a card without its headwords and without tags.
pub fn plain(text: &str) -> String {
    let lines = body(text);
    let lines = lines.iter().map(|line| without_tags(&letters(line.trim())));
    lines.collect::<Vec<_>>().join(" ").trim().to_string()
}

/// The lines behind the headwords.
fn body(text: &str) -> Vec<String> {
    let mut comments = Comments::default();
    let lines = text.lines().map(|line| comments.removed(line));
    let lines = lines.skip_while(|line| !line.starts_with(char::is_whitespace));
    lines.collect()
}

fn plain_letters(letters: &[Letter]) -> String {
    letters.iter().map(|(c, _)| c).collect()
}

fn without_tags(letters: &[Letter]) -> String {
    let mut text = String::new();
    let mut at = 0;
    while let Some((c, _)) = letters.get(at) {
        if let Some((_, behind)) = tag_at(letters, at) {
            at = behind;
        } else {
            text.push(*c);
            at += 1;
        }
    }
    text
}

/// A tag that is open: its name, and what it is in HTML.
#[derive(Clone)]
struct Open {
    name: &'static str,
    start: String,
    end: &'static str,
}

struct Writer<'a> {
    headword: &'a str,
    abbreviations: &'a HashMap<String, String>,
    html: String,
    /// The line so far, without the tags that were open before it.
    line: String,
    is_empty: bool,
    margin: u8,
    open: Vec<Open>,
}

impl Writer<'_> {
    fn is_too_long(&self) -> bool {
        self.html.len() + self.line.len() > MAX_HTML
    }

    fn write(&mut self, line: &str) {
        let letters = letters(line);
        let mut at = 0;
        while let Some(&letter) = letters.get(at).filter(|_| !self.is_too_long()) {
            if let Some((tag, behind)) = tag_at(&letters, at) {
                at = self.tag(&tag, &letters, behind);
            } else if letters[at..].starts_with(&[('<', false), ('<', false)]) {
                let (word, behind) = until(&letters, at + 2, &[('>', false), ('>', false)]);
                self.reference(&without_tags(word));
                at = behind;
            } else if let Some((text, behind)) = tilde(&letters, at, self.headword) {
                self.text(&text);
                at = behind;
            } else {
                self.text(letter.0.encode_utf8(&mut [0; 4]));
                at += 1;
            }
        }
    }

    /// Handles the tag that ends before `behind`, and returns where to go on.
    fn tag(&mut self, tag: &str, letters: &[Letter], behind: usize) -> usize {
        let (name, rest) = tag.split_once([' ', '\t']).unwrap_or((tag, ""));
        if let Some(name) = name.strip_prefix('/') {
            if name == "m" {
                self.end_line();
                self.margin = 0;
            } else {
                self.close(name);
            }
            return behind;
        }
        let end_tag = format!("[/{name}]");
        let end_tag: Vec<Letter> = end_tag.chars().map(|c| (c, false)).collect();
        match name {
            "s" | "video" | "ref" | "url" | "p" => {
                let (inner, behind) = until(letters, behind, &end_tag);
                let inner = without_tags(inner);
                match name {
                    "ref" => self.reference(&inner),
                    "url" => self.url(&inner),
                    "p" => self.abbreviation(&inner),
                    _ => self.media(&inner),
                }
                return behind;
            }
            "br" => self.end_line(),
            _ if name.starts_with('m') => {
                self.end_line();
                self.margin = name[1..].parse().unwrap_or(0);
            }
            _ => {
                let open = opened(name, rest).filter(|_| self.open.len() < MAX_OPEN);
                if let Some(open) = open {
                    self.line.push_str(&open.start);
                    self.open.push(open);
                }
            }
        }
        behind
    }

    /// Closes the innermost tag with this name. Those that were opened after it go on.
    fn close(&mut self, name: &str) {
        let Some(at) = self.open.iter().rposition(|open| open.name == name) else {
            return;
        };
        for open in self.open[at..].iter().rev() {
            self.line.push_str(open.end);
        }
        self.open.remove(at);
        for open in &self.open[at..] {
            self.line.push_str(&open.start);
        }
    }

    fn end_line(&mut self) {
        let mut line = std::mem::take(&mut self.line);
        for open in self.open.iter().rev() {
            line.push_str(open.end);
        }
        if !self.is_empty {
            let margin = self.margin;
            self.html.push_str(&format!(
                "<div class=\"dsl-m{margin}\" dir=\"auto\">{line}</div>"
            ));
        }
        self.is_empty = true;
        for open in &self.open {
            self.line.push_str(&open.start);
        }
    }

    fn text(&mut self, text: &str) {
        self.is_empty &= text.trim().is_empty();
        self.line.push_str(&html_escape(text));
    }

    fn element(&mut self, tag: &str, text: &str) {
        let name = tag.split(' ').next().unwrap_or(tag);
        self.line.push_str(&format!("<{tag}>"));
        self.text(text);
        self.line.push_str(&format!("</{name}>"));
    }

    fn reference(&mut self, word: &str) {
        let word = word.trim();
        self.element(&format!("a href=\"entry://{}\"", encoded(word)), word);
    }

    fn url(&mut self, url: &str) {
        let url = url.trim();
        let address = if url.contains("://") {
            url.to_string()
        } else {
            format!("http://{url}")
        };
        self.element(&format!("a href=\"{}\"", html_escape(&address)), url);
    }

    fn abbreviation(&mut self, short: &str) {
        match self.abbreviations.get(short.trim()) {
            Some(long) => {
                let title = html_escape(long);
                self.element(&format!("abbr class=\"dsl-p\" title=\"{title}\""), short);
            }
            None => self.element("span class=\"dsl-p\"", short),
        }
    }

    /// A picture is shown, every other file is a link. Nearly all of them are sounds.
    fn media(&mut self, name: &str) {
        let name = name.trim();
        let address = encoded(name);
        let ending = name.rsplit('.').next().unwrap_or_default();
        let is_picture = [
            "bmp", "gif", "jpeg", "jpg", "pcx", "png", "svg", "tif", "webp",
        ]
        .iter()
        .any(|picture| ending.eq_ignore_ascii_case(picture));
        self.is_empty = false;
        if is_picture {
            self.line
                .push_str(&format!("<img src=\"{address}\" alt=\"\">"));
        } else {
            self.line.push_str(&format!(
                "<a class=\"sound\" href=\"sound://{address}\"></a>"
            ));
        }
    }
}

/// The HTML for a tag that has an end. `None` for those that say nothing to a reader.
fn opened(name: &str, rest: &str) -> Option<Open> {
    let span = |class: &str| format!("<span class=\"dsl-{class}\">");
    let (name, start, end) = match name {
        "b" => ("b", "<b>".to_string(), "</b>"),
        "i" => ("i", "<i>".to_string(), "</i>"),
        "u" => ("u", "<u>".to_string(), "</u>"),
        "sub" => ("sub", "<sub>".to_string(), "</sub>"),
        "sup" => ("sup", "<sup>".to_string(), "</sup>"),
        "c" => {
            let color = rest.trim();
            let is_color = !color.is_empty() && color.chars().all(|c| c.is_ascii_alphanumeric());
            let start = if is_color {
                format!("<span class=\"dsl-c\" style=\"color:{color}\">")
            } else {
                span("c")
            };
            ("c", start, "</span>")
        }
        "'" => ("'", span("stress"), "</span>"),
        "*" => ("*", span("more"), "</span>"),
        "ex" => ("ex", span("ex"), "</span>"),
        "com" => ("com", span("com"), "</span>"),
        "trn" => ("trn", span("trn"), "</span>"),
        "t" => ("t", span("t"), "</span>"),
        "lang" => {
            let start = match language(rest) {
                Some(language) => format!("<span class=\"dsl-lang\" lang=\"{language}\">"),
                None => span("lang"),
            };
            ("lang", start, "</span>")
        }
        _ => return None,
    };
    Some(Open { name, start, end })
}

/// The two languages that matter here, by their names or numbers in DSL.
fn language(attributes: &str) -> Option<&'static str> {
    let (key, value) = attributes.split_once('=')?;
    let value = value.trim().trim_matches('"').to_ascii_lowercase();
    match (key.trim(), value.as_str()) {
        ("name", "arabic") | ("id", "1025") => Some("ar"),
        ("name", "english") | ("id", "1" | "1033" | "2057") => Some("en"),
        _ => None,
    }
}

/// The tag that begins here, and the place behind it. Brackets around anything else are text.
fn tag_at(letters: &[Letter], at: usize) -> Option<(String, usize)> {
    if letters.get(at) != Some(&('[', false)) {
        return None;
    }
    let length = letters[at..]
        .iter()
        .take(MAX_TAG)
        .position(|&letter| letter == (']', false))?;
    let tag = plain_letters(&letters[at + 1..at + length]);
    let name = tag.split([' ', '\t']).next().unwrap_or_default();
    let is_tag = matches!(
        name.strip_prefix('/').unwrap_or(name),
        "b" | "i"
            | "u"
            | "c"
            | "'"
            | "*"
            | "ex"
            | "com"
            | "trn"
            | "!trs"
            | "t"
            | "lang"
            | "sub"
            | "sup"
            | "s"
            | "video"
            | "ref"
            | "url"
            | "p"
            | "br"
            | "m"
            | "preview"
            | "trn1"
            | "trs"
    ) || matches!(name.as_bytes(), [b'm', digit] if digit.is_ascii_digit());
    is_tag.then_some((tag, at + length + 1))
}

/// What stands before `end`, and the place behind that. Without an end it is the whole rest.
fn until<'a>(letters: &'a [Letter], start: usize, end: &[Letter]) -> (&'a [Letter], usize) {
    let mut places = letters[start..].windows(end.len());
    match places.position(|window| window == end) {
        Some(length) => (&letters[start..start + length], start + length + end.len()),
        None => (&letters[start..], letters.len()),
    }
}

/// `~` stands for the headword, and `^~` for the headword with the first letter in the other case.
fn tilde(letters: &[Letter], at: usize, headword: &str) -> Option<(String, usize)> {
    match letters[at..] {
        [('~', false), ..] => Some((headword.to_string(), at + 1)),
        [('^', false), ('~', false), ..] => {
            let mut chars = headword.chars();
            let first = chars.next()?;
            let first: String = if first.is_uppercase() {
                first.to_lowercase().collect()
            } else {
                first.to_uppercase().collect()
            };
            Some((first + chars.as_str(), at + 2))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The HTML of these lines behind the heading.
    fn html(lines: &str) -> String {
        let abbreviations = HashMap::from([("n".to_string(), "noun \"ism\"".to_string())]);
        let html = card(&format!("word\n{lines}"), "word", &abbreviations).unwrap();
        let heading = "<h3 class=\"headword\" dir=\"auto\">word</h3>";
        html.strip_prefix(heading).unwrap().to_string()
    }

    #[test]
    fn every_line_is_a_block() {
        let line = |margin, text| format!("<div class=\"dsl-m{margin}\" dir=\"auto\">{text}</div>");
        for (lines, expected) in [
            (
                "\t[m1]one[/m]\n\n\t[m2]two[/m]\n\tthree",
                vec![line(1, "one"), line(2, "two"), line(0, "three")],
            ),
            (
                "\t[m1]one\n\ttwo[/m]three",
                vec![line(1, "one"), line(1, "two"), line(0, "three")],
            ),
            ("\tone[br]two", vec![line(0, "one"), line(0, "two")]),
            (
                "\t[b]one\n\ttwo[/b] three",
                vec![line(0, "<b>one</b>"), line(0, "<b>two</b> three")],
            ),
            ("\t[b][/b]", vec![]),
        ] {
            assert_eq!(html(lines), expected.concat(), "{lines}");
        }
    }

    #[test]
    fn the_tags_of_a_line() {
        for (line, expected) in [
            ("[b]a[i]b[/b]c[/i]", "<b>a<i>b</i></b><i>c</i>"),
            ("[c darkblue]a[/c][c]b[/c]", "<span class=\"dsl-c\" style=\"color:darkblue\">a</span><span class=\"dsl-c\">b</span>"),
            ("[c a;b]x[/c]", "<span class=\"dsl-c\">x</span>"),
            ("[p]n[/p] [p]?[/p]", "<abbr class=\"dsl-p\" title=\"noun &quot;ism&quot;\">n</abbr> <span class=\"dsl-p\">?</span>"),
            ("[lang name=\"Arabic\"]a[/lang]", "<span class=\"dsl-lang\" lang=\"ar\">a</span>"),
            ("[lang id=1049]a[/lang]", "<span class=\"dsl-lang\">a</span>"),
            ("[ref]a b[/ref] <<[i]c[/i]>>", "<a href=\"entry://a%20b\">a b</a> <a href=\"entry://c\">c</a>"),
            ("[s]a b.MP3[/s]", "<a class=\"sound\" href=\"sound://a%20b.MP3\"></a>"),
            ("[s]a.BMP[/s]", "<img src=\"a.BMP\" alt=\"\">"),
            ("[url]example.org[/url]", "<a href=\"http://example.org\">example.org</a>"),
            ("~ ^~ \\~ \\[b\\] a < b", "word Word ~ [b] a &lt; b"),
            ("[!trs]a[/!trs] [x] [/b]", "a [x]"),
            ("[ref]open", "<a href=\"entry://open\">open</a>"),
        ] {
            let found = html(&format!("\t{line}"));
            let found = found.strip_prefix("<div class=\"dsl-m0\" dir=\"auto\">");
            let found = found.and_then(|html| html.strip_suffix("</div>"));
            assert_eq!(found.map(str::trim_end), Some(expected), "{line}");
        }
    }

    #[test]
    fn a_short_article_does_not_become_endless() {
        // Each of these would take minutes or gigabytes if the work grew with the square of the length.
        assert!(html(&format!("\t{}", "[".repeat(200_000))).contains("[["));
        let tags = format!("\t{}{}", "[b]".repeat(1000), "a[br]".repeat(1000));
        assert_eq!(html(&tags).matches("<b>").count(), 1000 * MAX_OPEN);
        let long = "ك".repeat(1000);
        let text = format!("{long}\n\t{}", "~".repeat(MAX_HTML / 1000));
        assert!(card(&text, &long, &HashMap::new()).is_err());
    }

    #[test]
    fn an_entry_inside_another_has_a_heading() {
        let expected = "<h4 class=\"headword\" dir=\"auto\">inner</h4><div class=\"dsl-m0\" dir=\"auto\">a</div>";
        assert_eq!(html("\t@ inner\n\ta\n\t@"), expected);
    }

    #[test]
    fn the_plain_text_of_a_card() {
        assert_eq!(plain("a\nb\n\t[i]one[/i] \\[x\\]\n\ttwo"), "one [x] two");
    }
}
