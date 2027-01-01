// SPDX-License-Identifier: AGPL-3.0-only

//! Which articles fit the reading that was clicked. Dictionaries file كِتَاب "book" and كُتَّاب "writers" under
//! the same letters, and a reader who clicked the first one wants to see that first.
//!
//! Many articles say what they are about only in their own way: with the vowel marks at their start, with a
//! word class in a certain colour, or with the root in brackets. The layouts of the dictionaries that are
//! known are described here. An article in an unknown layout counts by its headword alone.

use arabic::text::{
    is_arabic_letter, is_invisible, is_mark, is_tatweel, only_word, tokenize, TokenKind,
};
use dom_query::{Document, NodeRef};
use unicode_normalization::UnicodeNormalization;

use crate::html;

const SHADDA: char = '\u{0651}';

/// What a word can be for a dictionary.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Class {
    Verb,
    Noun,
    Name,
}

impl Class {
    /// The class for a word class of the morphology database. `None` for particles and pronouns: every
    /// dictionary has another opinion of them, so only the vowel marks count.
    pub fn of(pos: &str) -> Option<Class> {
        match pos {
            "verb" => Some(Class::Verb),
            "noun_prop" => Some(Class::Name),
            "noun" | "adj" | "noun_quant" => Some(Class::Noun),
            _ => None,
        }
    }

    /// The same for what a dictionary has written.
    fn named(label: &str) -> Option<Class> {
        match label.trim().to_ascii_lowercase().as_str() {
            "name" | "proper noun" | "proper name" => Some(Class::Name),
            "verb" | "v" | "v." => Some(Class::Verb),
            "noun" | "adjective" | "adj" | "adj." | "n" | "n." => Some(Class::Noun),
            _ => None,
        }
    }
}

/// The reading that was clicked.
#[derive(Clone, Debug)]
pub struct Wanted {
    /// The dictionary form with its vowel marks.
    pub lemma: String,
    /// `None` when it does not matter.
    pub class: Option<Class>,
    /// Whether the word in the text is a plural.
    pub is_plural: bool,
    /// The letters of the root, when only one is possible.
    pub root: Option<String>,
}

/// An article, or a part of one that is an article for a reader.
#[derive(Debug)]
pub struct Section {
    /// The `<style>` elements of the article when `html` is only a part of it.
    pub styles: String,
    pub html: String,
    /// The headword with the vowel marks that the article gives it.
    heading: String,
    class: Option<Class>,
    root: Option<String>,
    /// Whether the format has no place for vowel marks in a headword, so that nothing follows when they
    /// are missing there.
    is_dsl: bool,
}

/// Takes an article apart that was found under this headword. It stays whole when no reading was clicked:
/// who looks up a root wants to see all of it.
pub fn sections(
    document: &Document,
    headword: &str,
    is_dsl: bool,
    wanted: &Wanted,
) -> Vec<Section> {
    let mut sections = match wanted.class {
        Some(_) => modern(document),
        None => Vec::new(),
    };
    if sections.is_empty() {
        let heading = printed_heading(document, headword);
        let (class, root) = class(document);
        sections.push(Section {
            class,
            root,
            heading: heading.unwrap_or_else(|| headword.to_string()),
            styles: String::new(),
            html: html::inner(document),
            is_dsl,
        });
    }
    sections
}

/// The first word of the article that is the headword with vowel marks. Lane's lexicon begins with the
/// bare letters and then has `كِتَابٌ`, and DSL files often have marks only here.
fn printed_heading(document: &Document, headword: &str) -> Option<String> {
    // The heading that the program has put in front of the article says nothing new.
    let root = document.root();
    let mut text = String::new();
    for node in root.descendants_it().filter(NodeRef::is_text) {
        let parent = node.parent().and_then(|parent| parent.node_name());
        if parent.is_some_and(|name| matches!(&*name, "style" | "h3")) {
            continue;
        }
        text.push_str(&node.text());
        text.push(' ');
        if text.len() > 600 {
            break;
        }
    }
    let wanted = bare(only_word(headword)?);
    let words = tokenize(&text).into_iter();
    let words = words.filter(|token| token.kind == TokenKind::Word).take(6);
    let mut marked = words.filter(|word| word.text.contains(is_mark));
    marked.find_map(|word| {
        if bare(word.text) == wanted {
            return Some(word.text.to_string());
        }
        // Some print the word with its article: `الكِتَابُ` under كتاب.
        let word = without_article(word.text)?;
        (bare(&word) == wanted).then_some(word)
    })
}

/// `شَمْسُ` for `الشَّمْسُ`. The doubled letter is the work of the article.
fn without_article(word: &str) -> Option<String> {
    let letters = letters(word);
    let [('ا', _), ('ل', _), (first, marks), rest @ ..] = letters.as_slice() else {
        return None;
    };
    let mut word: String = [*first].into_iter().chain(marks.chars()).collect();
    word.retain(|c| c != SHADDA);
    for (letter, marks) in rest {
        word.push(*letter);
        word.push_str(marks);
    }
    Some(word)
}

/// The word class and the root where the layout of a dictionary has them.
fn class(document: &Document) -> (Option<Class>, Option<String>) {
    // Buckwalter's dictionary prints it in black at the end.
    let label = document.select_single("font[color=\"#000000\"]");
    if let Some(class) = Class::named(&label.text()) {
        return (Some(class), None);
    }
    // Dictionaries made from Wiktionary.
    let tag = ".entry-body > .definition-tag-list > [data-category=\"partOfSpeech\"]";
    let label = document.select_single(tag).attr("data-details");
    if let Some(class) = label.and_then(|label| Class::named(&label)) {
        return (Some(class), None);
    }
    // Arramooz begins with `فعل [كتب]` or `مصدر [كتب], مذكر`.
    let text = document.select_single("h3.headword + div").text();
    let Some((label, rest)) = text.split_once('[') else {
        return (None, None);
    };
    let class = match label.trim() {
        "فعل" => Class::Verb,
        label
            if ["اسم", "مصدر", "جامد", "صفة"]
                .contains(&label.split(' ').next().unwrap_or_default()) =>
        {
            Class::Noun
        }
        _ => return (None, None),
    };
    let root = rest.split(']').next().unwrap_or_default();
    let is_root = !root.is_empty() && root.chars().all(is_arabic_letter);
    (Some(class), is_root.then(|| root.to_string()))
}

/// The entries of the dictionary of contemporary Arabic (معجم اللغة العربية المعاصرة). There a whole root is one
/// article, and in some editions each entry lies inside the one before it.
fn modern(document: &Document) -> Vec<Section> {
    let headings = document.select("font#md");
    let styles: String = document
        .select("style")
        .iter()
        .map(|style| style.html().to_string())
        .collect();
    let mut sections = Vec::new();
    // From the last to the first, so that an inner entry is out before the one around it is read.
    for heading in headings.nodes().iter().rev() {
        let Some(entry) = heading.parent().filter(|parent| parent.has_name("div")) else {
            continue;
        };
        let text = entry.text();
        let root = text
            .trim_start()
            .strip_prefix('[')
            .and_then(|text| text.split_once(']'));
        let root = root.map(|(letters, _)| letters.split_whitespace().collect::<String>());
        // Before its first comma or colon a noun or adjective has its number in brackets, and a function
        // word `[كلمة وظيفيَّة]`. Only a verb has neither: `رجَعَ١/ رجَعَ عن يَرجِع، رُجوعًا`.
        let start = text.split(['،', ':', '●']).next().unwrap_or_default();
        let has = |label: &str| start.contains(&format!("[{label}"));
        let class = if has("كلمة") {
            None
        } else if ["مفرد", "جمع", "مثنى", "مُثنّى"].into_iter().any(has) {
            Some(Class::Noun)
        } else {
            Some(Class::Verb)
        };
        entry.remove_from_parent();
        let heading = heading.text();
        let word = tokenize(&heading)
            .into_iter()
            .find(|token| token.kind == TokenKind::Word);
        sections.push(Section {
            styles: styles.clone(),
            html: entry.html().to_string(),
            heading: word.map(|word| word.text.to_string()).unwrap_or_default(),
            class,
            root: root.filter(|root| root.chars().all(is_arabic_letter)),
            is_dsl: false,
        });
    }
    sections.reverse();
    // What is left of the article, such as its list of entries.
    if !sections.is_empty() {
        document.select("style").remove();
        if !document.text().trim().is_empty() {
            let rest = Section {
                styles,
                html: html::inner(document),
                heading: String::new(),
                class: None,
                root: None,
                is_dsl: false,
            };
            sections.insert(0, rest);
        }
    }
    sections
}

/// Which articles of a dictionary fit best. They are the answer, and the others are other words with the
/// same letters. When none fits at all, all are the answer: the dictionary has the word only under its root,
/// or in a way that is not understood here.
pub fn best(sections: &[Section], wanted: &Wanted) -> Vec<bool> {
    let scores: Vec<u8> = sections
        .iter()
        .map(|section| score(section, wanted))
        .collect();
    let top = scores.iter().copied().max().unwrap_or(0);
    scores.into_iter().map(|score| score == top).collect()
}

fn score(section: &Section, wanted: &Wanted) -> u8 {
    if !is_compatible(&wanted.lemma, &section.heading) {
        return 0;
    }
    if let (Some(root), Some(other)) = (&wanted.root, &section.root) {
        if root != other {
            return 0;
        }
    }
    let Some(wanted_class) = wanted.class else {
        return 1;
    };
    let class = section.class;
    if class == Some(Class::Name) && wanted.is_plural && wanted_class != Class::Name {
        return 0;
    }
    // Some dictionaries call names nouns. Such an entry is still useful when the marks fit, as with مُحَمَّد,
    // but one that is called a name comes before it.
    if wanted_class == Class::Name && class == Some(Class::Noun) {
        return 1;
    }
    if class.is_some_and(|class| class != wanted_class) {
        return 0;
    }
    let has_marks = section.heading.contains(is_mark);
    if section.is_dsl && (wanted_class == Class::Verb || wanted.lemma.contains(is_mark)) {
        return if has_marks { 2 } else { 1 };
    }
    // The morphology database calls many prepositions, numbers and pronouns nouns, such as عند, بين and
    // واحد. So an entry without a class supports the reading as much as a noun does.
    if class.is_some() || wanted_class == Class::Noun {
        2
    } else {
        1
    }
}

/// The letters of a word without marks.
fn bare(word: &str) -> String {
    let letters = letters(word).into_iter();
    letters.map(|(letter, _)| letter).collect()
}

/// Each letter with its marks. The vowel of the last letter is left out, because it is only the case.
fn letters(word: &str) -> Vec<(char, String)> {
    let mut letters: Vec<(char, String)> = Vec::new();
    for c in word.nfc() {
        if is_tatweel(c) || is_invisible(c) || c.is_whitespace() {
            continue;
        }
        match letters.last_mut() {
            Some((_, marks)) if is_mark(c) => marks.push(c),
            _ if is_mark(c) => {}
            _ => letters.push((if c == 'ٱ' { 'ا' } else { c }, String::new())),
        }
    }
    if let Some((_, marks)) = letters.last_mut() {
        marks.retain(|mark| !('\u{064B}'..='\u{0650}').contains(&mark));
    }
    letters
}

/// Whether a heading can be this dictionary form. Marks are compared only where both have one.
fn is_compatible(lemma: &str, heading: &str) -> bool {
    let (lemma, heading) = (letters(lemma), letters(heading));
    let vowel = |marks: &str| {
        marks
            .chars()
            .find(|mark| ('\u{064E}'..='\u{0650}').contains(mark) || *mark == '\u{0652}')
    };
    lemma.len() == heading.len()
        && lemma
            .iter()
            .zip(&heading)
            .all(|((letter, marks), (other, others))| {
                let has_shadda = marks.contains(SHADDA);
                let vowels = (vowel(marks), vowel(others));
                letter == other
                && (vowels.0 == vowels.1 || vowels.0.is_none() || vowels.1.is_none())
                // A doubled letter is another word even without its vowel: أبّ and أَب. But a dictionary that
                // leaves the letter bare may only have left the sign out.
                && (has_shadda == others.contains(SHADDA) || (has_shadda && others.is_empty()))
            })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_are_compared_where_both_words_have_them() {
        for (lemma, heading) in [
            ("كِتاب", "كِتَابٌ"),
            ("كِتاب", "كتاب"),
            ("كَتَب", "كَتَبَ"),
            ("مُحَمَّد", "محمد"),
            ("مُحَمَّد", "مُحَمَّدٌ"),
            ("ٱِسْم", "اِسْمٌ"),
            ("كُتّاب", "كُتَّابٌ"),
            ("شَمْس", "شَمس"),
            ("كِتاب", "كـتاب"),
        ] {
            assert!(is_compatible(lemma, heading), "{lemma} {heading}");
        }
        for (lemma, heading) in [
            ("كِتاب", "كُتَّابٌ"),
            ("كَتَب", "كُتُبٌ"),
            ("كَتَب", "كَتَّبَ"),
            ("كَتَّب", "كَتَبَ"),
            ("أَب", "أبّ"),
            ("كِتاب", "كتب"),
            ("عَلَى", "عَلِيّ"),
        ] {
            assert!(!is_compatible(lemma, heading), "{lemma} {heading}");
        }
    }

    fn wanted(lemma: &str, class: Class) -> Wanted {
        Wanted {
            lemma: lemma.to_string(),
            class: Some(class),
            is_plural: false,
            root: None,
        }
    }

    /// Which of these articles are the best ones. Each has its headword and its HTML.
    fn best_of(articles: &[(&str, &str)], is_dsl: bool, wanted: &Wanted) -> Vec<bool> {
        let sections = articles.iter().flat_map(|(headword, html)| {
            sections(&html::clean(html, "id"), headword, is_dsl, wanted)
        });
        best(&sections.collect::<Vec<_>>(), wanted)
    }

    #[test]
    fn the_marks_at_the_start_of_an_article_count() {
        // As in Lane's lexicon.
        let lane = [
            ("كتاب", "كتاب\r\nكُتَّابٌ , see مَكْتَبٌ"),
            ("كتاب", "كتاب\r\nكِتَابٌ <b>a book</b>"),
        ];
        assert_eq!(
            best_of(&lane, false, &wanted("كِتاب", Class::Noun)),
            [false, true]
        );
        // As in al-Mawrid. The heading is that of the program.
        let heading = "<h3 class=\"headword\">كتاب</h3>";
        let mawrid = ["كُتّاب: مَدْرَسَة", "كِتَاب: سِفْر", "كِتَاب: رِسَالَة"];
        let mawrid = mawrid.map(|text| format!("{heading}<div>{text}</div>"));
        let mawrid: Vec<(&str, &str)> = mawrid.iter().map(|html| ("كتاب", html.as_str())).collect();
        assert_eq!(
            best_of(&mawrid, true, &wanted("كِتاب", Class::Noun)),
            [false, true, true]
        );
    }

    #[test]
    fn a_heading_can_have_the_article() {
        let articles = [("كتاب", "الكُتَّابُ: مدرسة"), ("كتاب", "الكِتَابُ: سفر")];
        let book = wanted("كِتاب", Class::Noun);
        assert_eq!(best_of(&articles, true, &book), [false, true]);
        assert_eq!(without_article("الشَّمْسُ").as_deref(), Some("شَمْس"));
        assert_eq!(without_article("كِتاب"), None);
    }

    #[test]
    fn the_word_class_counts() {
        // As in Buckwalter's dictionary.
        let article = |class| format!("<h3>كتب</h3> <font color=\"#000000\">{class}</font>");
        let [verb, noun] = ["verb", "noun"].map(article);
        let articles = [("كتب", verb.as_str()), ("كتب", noun.as_str())];
        assert_eq!(
            best_of(&articles, false, &wanted("كَتَب", Class::Verb)),
            [true, false]
        );
        assert_eq!(
            best_of(&articles, false, &wanted("كِتاب", Class::Noun)),
            [true, true]
        );
    }

    #[test]
    fn a_name_is_a_noun_for_some_dictionaries() {
        let article = |class| format!("<font color=\"#000000\">{class}</font>");
        let [noun, name] = ["noun", "proper noun"].map(article);
        let both = [("محمد", noun.as_str()), ("محمد", name.as_str())];
        let muhammad = wanted("مُحَمَّد", Class::Name);
        assert_eq!(best_of(&both, false, &muhammad), [false, true]);
        assert_eq!(best_of(&both[..1], false, &muhammad), [true]);
        let plural = Wanted {
            is_plural: true,
            ..wanted("مُحَمَّد", Class::Noun)
        };
        assert_eq!(best_of(&both, false, &plural), [true, false]);
    }

    #[test]
    fn a_root_article_is_cut_into_its_entries() {
        let html = "<style>.ex{color:navy}</style><div><div id=\"jz\">[ك ت ب]</div>\
                    <font id=\"md\">كتَبَ</font>/ كتَبَ إلى يَكتُب، كِتابةً: text\
                    <div><font id=\"md\">كِتاب</font> [مفرد]: ج كُتُب</div></div>";
        let book = wanted("كِتاب", Class::Noun);
        let found = sections(&html::clean(html, "id"), "كتب", false, &book);
        let found: Vec<_> = found
            .iter()
            .map(|s| (s.heading.as_str(), s.class, s.root.as_deref()))
            .collect();
        let expected = [
            ("كتَبَ", Some(Class::Verb), Some("كتب")),
            ("كِتاب", Some(Class::Noun), None),
        ];
        assert_eq!(found, expected);
        let articles = [("كتب", html)];
        assert_eq!(best_of(&articles, false, &book), [false, true]);
        let other_root = Wanted {
            root: Some("كتت".to_string()),
            ..wanted("كَتَب", Class::Verb)
        };
        assert_eq!(best_of(&articles, false, &other_root), [true, true]);
    }

    #[test]
    fn arramooz_names_the_class_and_the_root() {
        let article =
            |text| format!("<h3 class=\"headword\">كتب</h3><div class=\"sd-m\">{text}</div>");
        let articles = ["مصدر [كتب], مؤنث", "فعل [كتب]", "فعل [كتت]"].map(article);
        let articles: Vec<(&str, &str)> =
            articles.iter().map(|html| ("كتب", html.as_str())).collect();
        let wrote = Wanted {
            root: Some("كتب".to_string()),
            ..wanted("كَتَب", Class::Verb)
        };
        assert_eq!(best_of(&articles, false, &wrote), [false, true, false]);
    }

    #[test]
    fn a_word_without_a_class_is_compared_by_its_marks() {
        let typed = |lemma| Wanted {
            class: None,
            ..wanted(lemma, Class::Noun)
        };
        let articles = [("كُتُب", "books"), ("كَتَبَ", "wrote"), ("كتب", "both")];
        assert_eq!(
            best_of(&articles, false, &typed("كَتَبَ")),
            [false, true, true]
        );
        assert_eq!(best_of(&articles, false, &typed("كتب")), [true, true, true]);
        assert_eq!(best_of(&articles[..1], false, &typed("كَتَبَ")), [true]);
    }
}
