// SPDX-License-Identifier: GPL-3.0-or-later

//! The text layer against the table `tests/data/text_cases.tsv`, whose expected values were typed
//! by hand, and against properties that hold for every text.

#![expect(clippy::unwrap_used, reason = "helpers of tests may fail")]

use arabic::text::{
    analyzer_input, fold_presentation, has_arabic, html_escape, is_arabic_letter, is_invisible,
    is_mark, is_tatweel, is_word_char, lookup_key, skeleton, tokenize, twin_key, TokenKind,
};
use unicode_normalization::UnicodeNormalization;

/// Joins the parts of a list in the table: the visible sign for "record separator".
const SEPARATOR: char = '\u{241E}';

struct Row {
    line: usize,
    function: String,
    input: String,
    expected: String,
}

/// Reads `\uXXXX` and `\UXXXXXXXX`, the only escapes of the table.
fn unescape(field: &str, line: usize) -> String {
    let mut pieces = field.split('\\');
    let mut text = pieces.next().unwrap().to_string();
    for piece in pieces {
        let digits = match piece.chars().next() {
            Some('u') => 4,
            Some('U') => 8,
            _ => panic!("line {line}: a backslash that does not start \\uXXXX or \\UXXXXXXXX"),
        };
        let code = u32::from_str_radix(&piece[1..=digits], 16).unwrap();
        text.push(char::from_u32(code).unwrap());
        text.push_str(&piece[1 + digits..]);
    }
    text
}

fn rows() -> Vec<Row> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/text_cases.tsv");
    let table = std::fs::read_to_string(path).unwrap();
    let mut rows = Vec::new();
    for (index, text) in table.lines().enumerate() {
        if text.is_empty() || text.starts_with('#') {
            continue;
        }
        let line = index + 1;
        let fields: Vec<&str> = text.split('\t').collect();
        assert_eq!(fields.len(), 4, "line {line}: not four fields");
        rows.push(Row {
            line,
            function: fields[0].to_string(),
            input: unescape(fields[1], line),
            expected: unescape(fields[2], line),
        });
    }
    rows
}

fn yes_or_no(answer: bool) -> String {
    if answer { "1" } else { "0" }.to_string()
}

fn one_char(input: &str) -> char {
    let mut chars = input.chars();
    let c = chars.next().unwrap();
    assert_eq!(chars.next(), None, "more than one character: {input:?}");
    c
}

fn result_of(function: &str, input: &str) -> String {
    match function {
        "is_arabic_letter" => yes_or_no(is_arabic_letter(one_char(input))),
        "is_mark" => yes_or_no(is_mark(one_char(input))),
        "is_tatweel" => yes_or_no(is_tatweel(one_char(input))),
        "is_invisible" => yes_or_no(is_invisible(one_char(input))),
        "has_arabic" => yes_or_no(has_arabic(input)),
        "fold_presentation" => fold_presentation(input),
        "tokenize" => tokenize(input)
            .iter()
            .map(|token| match token.kind {
                TokenKind::Word => format!("W:{}", token.text),
                TokenKind::Other => format!("O:{}", token.text),
            })
            .collect::<Vec<_>>()
            .join(&SEPARATOR.to_string()),
        "skeleton" => skeleton(input),
        "twin_key" => twin_key(input),
        "twin_same" => {
            let (one, other) = input.split_once(SEPARATOR).unwrap();
            yes_or_no(twin_key(one) == twin_key(other))
        }
        "analyzer_input" => analyzer_input(input).join(&SEPARATOR.to_string()),
        "html_escape" => html_escape(input),
        _ => panic!("the table names an unknown function: {function}"),
    }
}

/// A text with its code points, because many of the characters cannot be seen or told apart.
fn show(text: &str) -> String {
    let codes: Vec<String> = text
        .chars()
        .map(|c| format!("{:04X}", u32::from(c)))
        .collect();
    format!("{text} [{}]", codes.join(" "))
}

#[test]
fn all_504_rows_of_the_table() {
    let rows = rows();
    let wrong: Vec<String> = rows
        .iter()
        .filter_map(|row| {
            let result = result_of(&row.function, &row.input);
            (result != row.expected).then(|| {
                format!(
                    "line {}, {}\n  input    {}\n  expected {}\n  result   {}",
                    row.line,
                    row.function,
                    show(&row.input),
                    show(&row.expected),
                    show(&result)
                )
            })
        })
        .collect();
    println!("{} rows, {} wrong", rows.len(), wrong.len());
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert_eq!(rows.len(), 504);
}

#[test]
fn lookup_key_finds_the_hamza_of_quran_print() {
    for (word, key) in [
        ("شَيْـًٔا", "شيئا"),
        ("مَسْـُٔولًا", "مسؤولا"),
        ("ٱلْـَٔاخِرَةِ", "ٱلآخرة"),
        ("کتاب", "كتاب"),
        ("علی", "علي"),
        ("كِتَابٌ", "كتاب"),
        ("الـكتاب", "الكتاب"),
        // The first form counts, not the second one, which is `ٱلْكِتَابُ`.
        ("ٱلْكِتَٰبُ", "ٱلكتب"),
        // The analyzer does not know the letter, so there is no form to take the skeleton of.
        ("ډال", "ډال"),
    ] {
        assert_eq!(lookup_key(word), key, "{}", show(word));
    }
}

/// Rules of `analyzer_input` that no row of the table reaches. The expected values are those of the
/// implementation in Python that this one was ported from.
#[test]
fn more_words_for_the_analyzer() {
    let words: &[(&str, &[&str])] = &[
        // Four letters that Arabic itself does not have.
        ("پچڤگ", &["پچڤگ"]),
        // The open tanwin of Quran print.
        ("ب\u{08F0}ب\u{08F1}ب\u{08F2}", &["بًبٌبٍ"]),
        // A small waw and a small high yeh on a letter are letters in modern spelling.
        ("دَاوُ\u{06E5}دَ", &["دَاوُدَ", "دَاوُودَ"]),
        ("نَبِيِّ\u{06E7}نَ", &["نَبِيِّنَ", "نَبِيِّينَ"]),
        // A hamza on a tatweel: after the three letters for yeh, after a yeh with a damma, and with
        // an alef after it that makes no madda.
        ("شَىْـًٔا", &["شَىْئًا"]),
        ("شَ\u{06CC}ْـًٔا", &["شَيْئًا"]),
        ("يُـَٔلِّفُ", &["يُؤَلِّفُ"]),
        ("سَيِّـَٔاتِ", &["سَيِّئَاتِ"]),
        ("مَلْجَـًٔا", &["مَلْجَأًا"]),
        // A hamza on the line that gets a seat.
        ("سِي\u{0653}ءَت\u{06E1}", &["سِيءَتْ", "سِيئَتْ"]),
        ("بَرِيءًا", &["بَرِيءًا", "بَرِيئًا"]),
        // A hamza on the line, on a yeh or on an alef is one letter together with an alef after it,
        // also without marks ...
        ("ءامن", &["ءامن", "آمن"]),
        ("ءَٰامَنَ", &["ءَٰامَنَ", "آمَنَ"]),
        ("مِئَاتٍ", &["مِئَاتٍ", "مِآتٍ"]),
        ("قُرْأَان", &["قُرْأَان", "قُرْآن"]),
        // ... but not a hamza on a waw, and not after a yeh or an alef.
        ("سُؤَال", &["سُؤَال"]),
        ("شَىْءَانِ", &["شَىْءَانِ"]),
        ("آءَا", &["آءَا"]),
        // A dagger alef on an alef adds nothing.
        ("آٰاٰٱٰ", &["آٰاٰٱٰ"]),
        // A waw that carries a dagger alef, and what follows it.
        ("رِبَوٰ", &["رِبَوٰ", "رِبَوا"]),
        ("رِبَوٰا", &["رِبَوٰا", "رِبَا"]),
        ("رِبَوٰاً", &["رِبَوٰاً", "رِبَااً"]),
        ("حَيَوٰان", &["حَيَوٰان", "حَيَاان"]),
        // An alef wasla with a vowel is no article.
        ("ٱَلَّيْلِ", &["ٱَلَّيْلِ"]),
        // A pause sign in front of a word is not a part of it: the hamza still comes after one
        // letter.
        ("\u{06D6}لِءَلَّا", &["لِءَلَّا"]),
    ];
    for (word, forms) in words {
        assert_eq!(analyzer_input(word), *forms, "{}", show(word));
    }
}

/// The alphabet of the analyzer, written down here once more so that the test does not ask the code
/// that it checks.
fn is_known_to_the_analyzer(c: char) -> bool {
    matches!(
        u32::from(c),
        0x0621..=0x063A | 0x0641..=0x0652 | 0x0670 | 0x0671 | 0x067E | 0x0686 | 0x06A4 | 0x06AF
    )
}

fn check_tokens(s: &str) {
    let tokens = tokenize(s);
    let joined: String = tokens.iter().map(|token| token.text).collect();
    assert_eq!(joined, s, "{}", show(s));
    for pair in tokens.windows(2) {
        assert_ne!(pair[0].kind, pair[1].kind, "{}", show(s));
    }
    for token in &tokens {
        assert!(!token.text.is_empty(), "{}", show(s));
        let is_word = token.kind == TokenKind::Word;
        assert_eq!(has_arabic(token.text), is_word, "{}", show(s));
        assert!(
            !is_word || token.text.chars().all(is_word_char),
            "{}",
            show(s)
        );
    }
}

fn check_keys(s: &str) {
    let skeleton_of_s = skeleton(s);
    assert_eq!(skeleton(&skeleton_of_s), skeleton_of_s, "{}", show(s));
    assert!(skeleton_of_s.nfc().eq(skeleton_of_s.chars()), "{}", show(s));
    let dropped = |c| is_mark(c) || is_tatweel(c) || is_invisible(c);
    assert!(!skeleton_of_s.contains(dropped), "{}", show(s));

    let key = twin_key(s);
    assert_eq!(twin_key(&key), key, "{}", show(s));
    assert_eq!(skeleton(&key), key, "{}", show(s));
    assert_eq!(twin_key(&skeleton_of_s), key, "{}", show(s));
}

fn check_analyzer_input(s: &str) {
    let forms = analyzer_input(s);
    assert!(forms.len() <= 2, "{}", show(s));
    assert!(forms.is_empty() || has_arabic(s), "{}", show(s));
    for form in &forms {
        assert!(form.chars().all(is_known_to_the_analyzer), "{}", show(s));
        assert!(has_arabic(form), "{}", show(s));
        assert!(form.nfc().eq(form.chars()), "{}", show(s));
    }
}

fn check_page(s: &str) {
    let html = html_escape(s);
    assert!(!html.contains(['<', '>', '"', '\'']), "{}", show(s));
    for after in html.split('&').skip(1) {
        let entities = ["amp;", "lt;", "gt;", "quot;", "#39;"];
        assert!(
            entities.iter().any(|name| after.starts_with(name)),
            "{}",
            show(s)
        );
    }
}

fn check_properties(s: &str) {
    check_tokens(s);
    check_keys(s);
    check_analyzer_input(s);
    check_page(s);
}

#[test]
fn properties_of_every_input_of_the_table() {
    for row in rows() {
        for part in row.input.split(SEPARATOR) {
            check_properties(part);
        }
    }
}

/// Characters that the text layer treats in different ways, from every class it knows.
const POOL: &str = concat!(
    // Letters.
    "\u{0627}\u{0623}\u{0625}\u{0622}\u{0671}\u{0621}\u{0624}\u{0626}\u{0628}\u{062A}\u{0629}",
    "\u{0630}\u{0644}\u{0645}\u{0646}\u{0647}\u{0648}\u{0649}\u{064A}",
    // Letters of other languages and keyboards.
    "\u{06CC}\u{06A9}\u{06BE}\u{067E}\u{0689}\u{06C1}\u{06D2}\u{06D5}",
    // Marks, then the signs of Quran print.
    "\u{064B}\u{064C}\u{064D}\u{064E}\u{064F}\u{0650}\u{0651}\u{0652}\u{0653}\u{0654}\u{0655}",
    "\u{0670}\u{06E1}\u{06E5}\u{06E6}\u{06E7}\u{06D6}\u{06DF}\u{06ED}\u{08F0}\u{0618}",
    // The tatweel class and invisible characters.
    "\u{0640}\u{FE73}",
    "\u{200B}\u{200C}\u{200D}\u{200E}\u{200F}\u{00AD}\u{061C}\u{FEFF}\u{2060}\u{034F}",
    // Presentation forms, some of which are no letters.
    "\u{FEFB}\u{FEF7}\u{FEDB}\u{FE8E}\u{FE76}\u{FE77}\u{FE70}\u{FE71}\u{FC5E}\u{FCF2}\u{FDF2}",
    "\u{FDFA}\u{FDF0}\u{FDFC}",
    // Digits, punctuation, spaces, and characters of other scripts.
    "\u{0660}\u{0669}\u{06F1}\u{060C}\u{061B}\u{061F}\u{06DD}\u{06DE}\u{00A0}\u{2028}",
    " \t\n0aZ-_'.~/%\\?*[]<>&\"#|:+=\u{00E9}\u{FB01}\u{0301}",
);

/// The xorshift generator of George Marsaglia ("Xorshift RNGs", 2003) with 64 bits: small, and the
/// same numbers in every run.
struct Random(u64);

impl Random {
    /// A number from 0 up to, but not including, `limit`.
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % limit as u64) as usize
    }
}

#[test]
fn properties_of_20000_random_strings() {
    let pool: Vec<char> = POOL.chars().collect();
    let mut random = Random(14);
    for _ in 0..20_000 {
        let length = random.below(13);
        let s: String = (0..length)
            .map(|_| pool[random.below(pool.len())])
            .collect();
        check_properties(&s);
    }
}
