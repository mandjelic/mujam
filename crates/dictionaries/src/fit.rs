// SPDX-License-Identifier: AGPL-3.0-only

//! Which articles fit the reading that was clicked. Dictionaries file كِتَاب "book" and كُتَّاب "writers" under
//! the same letters, and a reader who clicked the first one wants to see that first.
//!
//! Many articles say what they are about only in their own way: with the vowel marks at their start, with a
//! word class in a certain colour, or with the root in brackets. The layouts of the dictionaries that are
//! known are described here. An article in an unknown layout counts by its headword alone.

use std::collections::HashSet;
use std::sync::Arc;

use arabic::text::{
    is_arabic_letter, is_invisible, is_mark, is_tatweel, only_word, tokenize, twin_key, TokenKind,
};
use dom_query::{Document, NodeRef};
use unicode_normalization::UnicodeNormalization;

use crate::html;

const SHADDA: char = '\u{0651}';

/// Both kinds of stylesheets: in the article, and in a file of the dictionary.
const STYLES: &str = "style, link";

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
    /// The stylesheets of the article when `html` is only a part of it.
    pub styles: Arc<str>,
    pub html: String,
    /// The headword with the vowel marks that the article gives it.
    heading: String,
    class: Option<Class>,
    root: Option<String>,
    /// Whether the format has no place for vowel marks in a headword, so that nothing follows when they
    /// are missing there.
    is_dsl: bool,
}

impl Section {
    /// Takes the pronoun from the end of the heading: `كَتَبَ` for `كَتَبَهُ`. For an article that was found
    /// because Lane's lexicon files verbs so.
    #[must_use]
    pub fn without_object(mut self) -> Section {
        if let Some(at) = self.heading.rfind('ه') {
            self.heading.truncate(at);
        }
        self
    }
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
            styles: Arc::default(),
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
        .select(STYLES)
        .iter()
        .map(|style| style.html().to_string())
        .collect();
    let styles: Arc<str> = styles.into();
    // An entry has one heading. Another one in it would give the whole entry once more.
    let mut seen = HashSet::new();
    let entries = headings.nodes().iter().filter_map(|heading| {
        let entry = heading.parent().filter(|parent| parent.has_name("div"))?;
        seen.insert(entry.id).then_some((heading, entry))
    });
    let mut entries: Vec<_> = entries.collect();
    // An entry was made before those in it, also when its heading stands behind them.
    entries.sort_by_key(|(_, entry)| entry.id);
    let mut sections = Vec::new();
    // From the last to the first, so that an inner entry is out before the one around it is read.
    for (heading, entry) in entries.into_iter().rev() {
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
            styles: Arc::clone(&styles),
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
        document.select(STYLES).remove();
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
    // Another spelling counts only where the dictionary does not have this one. One that has both على and
    // علي has two words there.
    for letters in [Letters::Same, Letters::Twins] {
        let scores = sections
            .iter()
            .map(|section| score(section, wanted, letters));
        let scores: Vec<u8> = scores.collect();
        let top = scores.iter().copied().max().unwrap_or(0);
        if top > 0 {
            return scores.into_iter().map(|score| score == top).collect();
        }
    }
    vec![true; sections.len()]
}

/// How exactly the letters of a heading have to be those of the dictionary form.
#[derive(Clone, Copy)]
enum Letters {
    Same,
    /// As the engine compares them when it searches for another spelling (`text::twin_key`).
    Twins,
}

fn score(section: &Section, wanted: &Wanted, letters: Letters) -> u8 {
    if !is_compatible(&wanted.lemma, &section.heading, letters) {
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
    joined(&letters(word))
}

fn joined(letters: &[(char, String)]) -> String {
    letters.iter().map(|(letter, _)| letter).collect()
}

/// Each letter with its marks. The vowel of the last letter is left out, because it is only the case.
fn letters(word: &str) -> Vec<(char, String)> {
    let mut letters: Vec<(char, String)> = Vec::new();
    for c in word.nfc() {
        // Some dictionaries put a full stop behind their headwords.
        if is_tatweel(c) || is_invisible(c) || c.is_whitespace() || c.is_ascii_punctuation() {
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
fn is_compatible(lemma: &str, heading: &str, exactness: Letters) -> bool {
    let (lemma, heading) = (letters(lemma), letters(heading));
    let (bare, other_bare) = (joined(&lemma), joined(&heading));
    let has_same_letters = match exactness {
        Letters::Same => bare == other_bare,
        Letters::Twins => twin_key(&bare) == twin_key(&other_bare),
    };
    let vowel = |marks: &str| {
        marks
            .chars()
            .find(|mark| ('\u{064E}'..='\u{0650}').contains(mark) || *mark == '\u{0652}')
    };
    has_same_letters
        && lemma.len() == heading.len()
        && lemma.iter().zip(&heading).all(|((_, marks), (_, others))| {
            let has_shadda = marks.contains(SHADDA);
            let vowels = (vowel(marks), vowel(others));
            (vowels.0 == vowels.1 || vowels.0.is_none() || vowels.1.is_none())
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
            ("كِتاب", "كِتَاب."),
        ] {
            let is_same = is_compatible(lemma, heading, Letters::Same);
            assert!(is_same, "{lemma} {heading}");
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
            for letters in [Letters::Same, Letters::Twins] {
                let is_same = is_compatible(lemma, heading, letters);
                assert!(!is_same, "{lemma} {heading}");
            }
        }
    }

    #[test]
    fn another_spelling_counts_where_there_is_no_other() {
        let official = wanted("مَسْؤُول", Class::Noun);
        let articles = [("مسئول", "مَسْئُول"), ("مسئول", "مُسَئْوَل"), ("سأل", "to ask")];
        assert_eq!(best_of(&articles, false, &official), [true, false, false]);
        let on = wanted("عَلَى", Class::Noun);
        let both = [("على", "on"), ("علي", "a name")];
        assert_eq!(best_of(&both, false, &on), [true, false]);
        assert_eq!(best_of(&both[1..], false, &on), [true]);
    }

    #[test]
    fn a_verb_can_be_filed_with_its_object() {
        let document = html::clean("كتبه\r\nكَتَبَهُ , aor. يَكْتُبُ", "id");
        let wrote = wanted("كَتَب", Class::Verb);
        let found = sections(&document, "كتبه", false, &wrote);
        let found: Vec<Section> = found.into_iter().map(Section::without_object).collect();
        assert_eq!(found[0].heading, "كَتَبَ");
        assert_eq!(score(&found[0], &wrote, Letters::Same), 1);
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
        let linked = format!("<link rel=\"stylesheet\" href=\"m.css\">{html}");
        let linked = sections(&html::clean(&linked, "id"), "كتب", false, &book);
        assert_eq!(linked.len(), 2);
        for section in linked {
            assert!(section.styles.starts_with("<link") && section.styles.contains("<style>"));
        }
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
    fn an_entry_with_many_headings_comes_once() {
        let html = format!(
            "<div>{}</div>",
            "<font id=\"md\">كِتاب</font> [مفرد] ".repeat(100)
        );
        let book = wanted("كِتاب", Class::Noun);
        let found = sections(&html::clean(&html, "id"), "كتب", false, &book);
        assert_eq!(found.len(), 1);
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

    #[test]
    fn an_entry_is_not_in_the_one_around_it_as_well() {
        // Here the heading of each entry stands behind the entries inside it.
        let html = format!(
            "{}{}{}",
            "<div>".repeat(200),
            "a".repeat(100_000),
            "<font id=\"md\">ك</font></div>".repeat(200)
        );
        let document = html::clean(&html, "id");
        let length: usize = modern(&document).iter().map(|one| one.html.len()).sum();
        assert!(length < 1_000_000, "{length}");
    }
}
