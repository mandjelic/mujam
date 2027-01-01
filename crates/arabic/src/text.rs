// SPDX-License-Identifier: GPL-3.0-or-later

//! The text layer: what an Arabic letter is, where a word ends, which characters are dropped for
//! comparing, what is handed to the analyzer, and how a link is written.
//!
//! Every function takes any string and never panics. The character classes are the tables below and
//! not the ones of `char`: `char::is_alphabetic` is true for vowel marks as well, and its answers
//! change with the Unicode version of the compiler. The only Unicode data used are NFC of a string
//! and NFKC of one character.

use unicode_normalization::UnicodeNormalization;

/// Letters of the Arabic script, and the presentation forms that stand for letters.
const LETTERS: [(u32, u32); 23] = [
    (0x0620, 0x063F),   // Kashmiri yeh, hamza to ghain, five extended letters
    (0x0641, 0x064A),   // feh to yeh; U+0640 before them is the tatweel
    (0x066E, 0x066F),   // dotless beh and qaf
    (0x0671, 0x06D3),   // alef wasla to yeh barree with hamza: Persian, Urdu and others
    (0x06D5, 0x06D5),   // ae
    (0x06EE, 0x06EF),   // dal and reh with inverted v
    (0x06FA, 0x06FC),   // sheen, dad and ghain with dot below
    (0x06FF, 0x06FF),   // heh with inverted v
    (0x0750, 0x077F),   // Arabic Supplement
    (0x0870, 0x0887),   // Arabic Extended-B
    (0x0889, 0x088F),   // Arabic Extended-B
    (0x08A0, 0x08C8),   // Arabic Extended-A
    (0xFB50, 0xFBB1),   // presentation forms A: letters
    (0xFBD3, 0xFC5D),   // letters and ligatures of letters
    (0xFC64, 0xFCF1),   // ligatures of letters
    (0xFCF5, 0xFD3D),   // ligatures of letters
    (0xFD50, 0xFD8F),   // ligatures of three letters
    (0xFD92, 0xFDC7),   // ligatures of three letters
    (0xFDF2, 0xFDF9),   // ligatures of one word, for example Allah
    (0xFE80, 0xFEFC),   // presentation forms B: letters and lam-alef
    (0x10EC2, 0x10EC4), // Arabic Extended-C
    (0x10EC6, 0x10EC7), // Arabic Extended-C
    (0x10ED9, 0x10EEE), // Arabic Extended-C
];

/// Vowel marks and the other signs that are written on a letter, the small letters of Quran print
/// (U+06E5, U+06E6, U+08C9, U+10EC5: letters by their Unicode category), and the free-standing
/// presentation forms of marks.
const MARKS: [(u32, u32); 17] = [
    (0x0610, 0x061A),   // honorific signs, small high letters, small vowels
    (0x064B, 0x065F),   // tanwin, short vowels, shadda, sukun, combining maddah and hamza, others
    (0x0670, 0x0670),   // dagger alef
    (0x06D6, 0x06DC),   // pause signs
    (0x06DF, 0x06E8),   // small high signs, small waw, small yeh
    (0x06EA, 0x06ED),   // low and high stops, small low meem
    (0x0897, 0x089F),   // Arabic Extended-B
    (0x08C9, 0x08E1),   // Arabic Extended-A; U+08E2 after them is a sign between verses
    (0x08E3, 0x08FF),   // Arabic Extended-A
    (0xFC5E, 0xFC63),   // shadda with a vowel, alone
    (0xFCF2, 0xFCF4),   // shadda with a vowel, on a tatweel
    (0xFE70, 0xFE72),   // fathatan alone and on a tatweel, dammatan alone
    (0xFE74, 0xFE74),   // kasratan, alone
    (0xFE76, 0xFE7F),   // short vowels, shadda and sukun, alone or on a tatweel
    (0x10EC5, 0x10EC5), // small yeh barree with two dots below
    (0x10ECB, 0x10ECF), // Arabic Extended-C
    (0x10EF0, 0x10EFF), // Arabic Extended-C
];

/// Characters that have no glyph of their own. None of them ends a word, not even the zero width
/// space: the letters on both sides of it still join.
const INVISIBLE: [(u32, u32); 8] = [
    (0x00AD, 0x00AD), // soft hyphen
    (0x034F, 0x034F), // combining grapheme joiner
    (0x061C, 0x061C), // Arabic letter mark
    (0x200B, 0x200F), // zero width space, non-joiner and joiner, direction marks
    (0x202A, 0x202E), // direction embeddings and overrides
    (0x2060, 0x2064), // word joiner, invisible operators
    (0x2066, 0x206F), // direction isolates, deprecated format characters
    (0xFEFF, 0xFEFF), // byte order mark
];

const HAMZA: char = '\u{0621}';
const ALEF_MADDA: char = '\u{0622}';
const ALEF_HAMZA: char = '\u{0623}';
const WAW_HAMZA: char = '\u{0624}';
const YEH_HAMZA: char = '\u{0626}';
const ALEF: char = '\u{0627}';
const TEH: char = '\u{062A}';
const DHAL: char = '\u{0630}';
const KAF: char = '\u{0643}';
const LAM: char = '\u{0644}';
const HEH: char = '\u{0647}';
const WAW: char = '\u{0648}';
const ALEF_MAKSURA: char = '\u{0649}';
const YEH: char = '\u{064A}';
const ALEF_WASLA: char = '\u{0671}';
// The kaf, heh and yeh of a Persian or Urdu keyboard. They look like the Arabic letters but are
// other characters.
const KEHEH: char = '\u{06A9}';
const HEH_DOACHASHMEE: char = '\u{06BE}';
const FARSI_YEH: char = '\u{06CC}';

const FATHATAN: char = '\u{064B}';
const DAMMATAN: char = '\u{064C}';
const KASRATAN: char = '\u{064D}';
const FATHA: char = '\u{064E}';
const DAMMA: char = '\u{064F}';
const KASRA: char = '\u{0650}';
const SHADDA: char = '\u{0651}';
const SUKUN: char = '\u{0652}';
const HAMZA_ABOVE: char = '\u{0654}';
// The small alef above a letter. Quran print has it where modern spelling has an alef or nothing.
const DAGGER_ALEF: char = '\u{0670}';
// Signs of Quran print: its sukun, its small letters, and the tanwin whose two strokes stand apart.
const QURAN_SUKUN: char = '\u{06E1}';
const SMALL_WAW: char = '\u{06E5}';
const SMALL_YEH: char = '\u{06E6}';
const SMALL_HIGH_YEH: char = '\u{06E7}';
const OPEN_FATHATAN: char = '\u{08F0}';
const OPEN_DAMMATAN: char = '\u{08F1}';
const OPEN_KASRATAN: char = '\u{08F2}';

fn in_table(c: char, table: &[(u32, u32)]) -> bool {
    let code = u32::from(c);
    table
        .iter()
        .any(|&(first, last)| (first..=last).contains(&code))
}

pub fn is_arabic_letter(c: char) -> bool {
    in_table(c, &LETTERS)
}

pub fn is_mark(c: char) -> bool {
    in_table(c, &MARKS)
}

/// The tatweel, which only makes a word longer, and U+FE73, a piece of a letter that old terminals
/// used like it. They are neither letters nor marks.
pub fn is_tatweel(c: char) -> bool {
    matches!(c, '\u{0640}' | '\u{FE73}')
}

pub fn is_invisible(c: char) -> bool {
    in_table(c, &INVISIBLE)
}

/// The characters that a word can consist of.
pub fn is_word_char(c: char) -> bool {
    is_arabic_letter(c) || is_mark(c) || is_tatweel(c) || is_invisible(c)
}

/// The one test for "is this Arabic text". It is made for text as it arrived, before anything is
/// folded.
pub fn has_arabic(s: &str) -> bool {
    s.chars().any(is_arabic_letter)
}

/// Writes the presentation forms of letters and marks as the ordinary characters that they stand
/// for.
///
/// Each one becomes its NFKC, without the space that NFKC puts before a free-standing mark. NFKC is
/// never used on a whole string: it would also rewrite `ﬁ`, `²` and the no-break space, and turn
/// U+FDFA into four words.
pub fn fold_presentation(s: &str) -> String {
    let mut folded = String::with_capacity(s.len());
    for c in s.chars() {
        let in_blocks = matches!(c, '\u{FB50}'..='\u{FDFF}' | '\u{FE70}'..='\u{FEFC}');
        if in_blocks && (is_arabic_letter(c) || is_mark(c)) {
            folded.extend(c.nfkc().filter(|&part| part != ' '));
        } else {
            folded.push(c);
        }
    }
    folded
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenKind {
    /// Word characters in a row with at least one Arabic letter among them.
    Word,
    /// Everything between two words, as one piece.
    Other,
}

/// A piece of a text, exactly as it stands there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Token<'a> {
    pub kind: TokenKind,
    pub text: &'a str,
}

/// Splits a text into words and what stands between them. The pieces joined give the text back, no
/// piece is empty, and the two kinds alternate.
pub fn tokenize(s: &str) -> Vec<Token<'_>> {
    let mut tokens = Vec::new();
    let mut other_start = 0;
    let mut at = 0;
    while let Some(skipped) = s[at..].find(is_word_char) {
        let start = at + skipped;
        let end = s[start..]
            .find(|c| !is_word_char(c))
            .map_or(s.len(), |length| start + length);
        // Word characters without a letter, for example a tatweel used as a dash, stay in the text
        // between the words.
        if has_arabic(&s[start..end]) {
            if other_start < start {
                tokens.push(Token {
                    kind: TokenKind::Other,
                    text: &s[other_start..start],
                });
            }
            tokens.push(Token {
                kind: TokenKind::Word,
                text: &s[start..end],
            });
            other_start = end;
        }
        at = end;
    }
    if other_start < s.len() {
        tokens.push(Token {
            kind: TokenKind::Other,
            text: &s[other_start..],
        });
    }
    tokens
}

/// The word of a text that has exactly one.
pub fn only_word(s: &str) -> Option<&str> {
    let tokens = tokenize(s).into_iter();
    let mut words = tokens.filter(|token| token.kind == TokenKind::Word);
    let word = words.next()?.text;
    words.next().is_none().then_some(word)
}

fn without_invisible(s: &str) -> String {
    s.chars().filter(|&c| !is_invisible(c)).collect()
}

/// The word without vowel marks, tatweels and invisible characters, in NFC. No letter is changed.
pub fn skeleton(s: &str) -> String {
    // NFC comes before the marks are dropped, so that an alef and a combining hamza are the letter
    // U+0623 by then.
    fold_presentation(&without_invisible(s))
        .nfc()
        .filter(|&c| !is_mark(c) && !is_tatweel(c))
        .nfc()
        .collect()
}

/// A key that is the same for two spellings of one word. Four things do not count: the letters of a
/// Persian keyboard; whether a hamza stands on a waw, on a yeh or on the line; the sign on an alef
/// wasla; the dots of a final yeh.
///
/// It is for comparing only, never a spelling to show or to look up. It also joins some pairs of
/// different words (على and علي), so it is asked only where the skeleton finds nothing.
pub fn twin_key(s: &str) -> String {
    let mut key: Vec<char> = skeleton(s)
        .chars()
        .map(|c| match c {
            FARSI_YEH => YEH,
            KEHEH => KAF,
            HEH_DOACHASHMEE => HEH,
            WAW_HAMZA | YEH_HAMZA => HAMZA,
            ALEF_WASLA => ALEF,
            _ => c,
        })
        .collect();
    for i in 0..key.len() {
        let ends_word = !key
            .get(i + 1)
            .is_some_and(|&following| is_arabic_letter(following));
        if key[i] == ALEF_MAKSURA && ends_word {
            key[i] = YEH;
        }
    }
    key.into_iter().collect()
}

/// The nine marks that the analyzer knows.
fn is_analyzer_mark(c: char) -> bool {
    matches!(c, FATHATAN..=SUKUN | DAGGER_ALEF)
}

/// The whole alphabet of the analyzer. It sends every word with another character away as foreign.
fn analyzer_accepts(c: char) -> bool {
    let is_letter = matches!(
        c,
        '\u{0621}'..='\u{063A}'
            | '\u{0641}'..='\u{064A}'
            | ALEF_WASLA
            | '\u{067E}' // peh
            | '\u{0686}' // tcheh
            | '\u{06A4}' // veh
            | '\u{06AF}' // gaf
    );
    is_letter || is_analyzer_mark(c)
}

/// The letters of a Persian keyboard and the signs of Quran print, as characters that the analyzer
/// knows.
fn analyzer_char(c: char) -> char {
    match c {
        FARSI_YEH => YEH,
        KEHEH => KAF,
        HEH_DOACHASHMEE => HEH,
        QURAN_SUKUN => SUKUN,
        OPEN_FATHATAN => FATHATAN,
        OPEN_DAMMATAN => DAMMATAN,
        OPEN_KASRATAN => KASRATAN,
        _ => c,
    }
}

/// The marks that the analyzer knows, in its own characters.
fn analyzer_marks(marks: &str) -> String {
    marks
        .chars()
        .map(analyzer_char)
        .filter(|&c| is_analyzer_mark(c))
        .collect()
}

/// A letter with the marks that follow it. Marks at the very start of a word have no letter.
#[derive(Clone, Debug, PartialEq)]
struct Cluster {
    letter: Option<char>,
    marks: String,
}

impl Cluster {
    fn new(letter: char, marks: impl Into<String>) -> Cluster {
        Cluster {
            letter: Some(letter),
            marks: marks.into(),
        }
    }

    fn is_bare(&self, letter: char) -> bool {
        self.letter == Some(letter) && self.marks.is_empty()
    }
}

fn clusters(s: &str) -> Vec<Cluster> {
    let mut word: Vec<Cluster> = Vec::new();
    for c in s.chars() {
        if !is_mark(c) {
            word.push(Cluster::new(c, ""));
        } else if let Some(last) = word.last_mut() {
            last.marks.push(c);
        } else {
            word.push(Cluster {
                letter: None,
                marks: c.to_string(),
            });
        }
    }
    word
}

/// True when the marks of a hamza are one fatha or none at all: such a hamza and an alef after it
/// are written `آ`. A dagger alef among the marks does not count.
fn has_fatha_or_none(marks: &str) -> bool {
    let vowels = marks.replace(DAGGER_ALEF, "");
    vowels.is_empty() || vowels.chars().eq([FATHA])
}

/// The letter that a hamza inside a word is written on by the modern rule: kasra beats damma, damma
/// beats fatha. `before` is the word up to the hamza, `own` the marks of the hamza itself.
fn hamza_seat(before: &[Cluster], own: &str) -> char {
    let own = analyzer_marks(own);
    let previous = before.last();
    let previous_marks = previous.map_or(String::new(), |cluster| analyzer_marks(&cluster.marks));
    if own.contains(KASRA) {
        return YEH_HAMZA;
    }
    // After a yeh that is a long vowel or has a sukun.
    if previous.is_some_and(|p| matches!(p.letter, Some(YEH | ALEF_MAKSURA | FARSI_YEH)))
        && !previous_marks.contains([FATHA, DAMMA])
    {
        return YEH_HAMZA;
    }
    // The kasra of a one-letter word in front (`بِ`, `لِ`) does not count: the hamza then begins
    // the word proper.
    if previous_marks.contains(KASRA) && before.len() > 1 {
        return YEH_HAMZA;
    }
    if own.contains(DAMMA) || previous_marks.contains(DAMMA) {
        return WAW_HAMZA;
    }
    ALEF_HAMZA
}

/// Drops the tatweels. The marks on a tatweel move to the letter before it, with two exceptions of
/// Quran print: a tatweel with a hamza above is a hamza without a seat, which gets the letter that
/// modern spelling uses, and a tatweel with a small high yeh is a yeh.
fn drop_tatweels(word: &[Cluster]) -> Vec<Cluster> {
    let mut out: Vec<Cluster> = Vec::with_capacity(word.len());
    let mut rest = word.iter().peekable();
    while let Some(cluster) = rest.next() {
        let marks = &cluster.marks;
        if !cluster.letter.is_some_and(is_tatweel) {
            out.push(cluster.clone());
        } else if marks.contains(HAMZA_ABOVE) {
            let own = marks.replace(HAMZA_ABOVE, "");
            if own.contains(DAGGER_ALEF) {
                out.push(Cluster::new(ALEF_MADDA, own.replace(DAGGER_ALEF, "")));
                continue;
            }
            let seat = hamza_seat(&out, &own);
            let joins_alef = seat == ALEF_HAMZA && has_fatha_or_none(&analyzer_marks(&own));
            match rest.next_if(|next| joins_alef && next.letter == Some(ALEF)) {
                Some(alef) => out.push(Cluster::new(ALEF_MADDA, alef.marks.as_str())),
                None => out.push(Cluster::new(seat, own)),
            }
        } else if marks.contains(SMALL_HIGH_YEH) {
            out.push(Cluster::new(YEH, marks.replace(SMALL_HIGH_YEH, "")));
        } else if let Some(last) = out.last_mut() {
            last.marks.push_str(marks);
        }
        // A tatweel at the very start is dropped together with its marks.
    }
    out
}

/// Writes the small waw and the small yeh of Quran print as letters. After a heh they only show
/// that its vowel is long, and modern spelling does not write them.
fn write_small_letters(word: &[Cluster]) -> Vec<Cluster> {
    let mut out = Vec::with_capacity(word.len());
    for cluster in word {
        out.push(cluster.clone());
        if cluster.letter == Some(HEH) {
            continue;
        }
        for mark in cluster.marks.chars() {
            match mark {
                SMALL_WAW => out.push(Cluster::new(WAW, "")),
                SMALL_YEH | SMALL_HIGH_YEH => out.push(Cluster::new(YEH, "")),
                _ => {}
            }
        }
    }
    out
}

/// Puts a hamza on the line on its seat when that is a yeh or a waw. The last letter of a word
/// stays as it is, and so does a hamza that is `آ` together with the alef after it.
fn seat_hamzas(word: &mut [Cluster]) {
    for i in 0..word.len().saturating_sub(1) {
        let joins_alef = word[i + 1].letter == Some(ALEF) && has_fatha_or_none(&word[i].marks);
        if word[i].letter == Some(HAMZA) && !joins_alef {
            let seat = hamza_seat(&word[..i], &word[i].marks);
            if seat != ALEF_HAMZA {
                word[i].letter = Some(seat);
            }
        }
    }
}

/// Writes a hamza and the alef after it as `آ`, unless the letter before is a yeh (modern spelling
/// keeps the hamza on its seat there) or an alef.
fn write_maddas(word: &[Cluster]) -> Vec<Cluster> {
    let mut out: Vec<Cluster> = Vec::with_capacity(word.len());
    let mut rest = word.iter().peekable();
    while let Some(cluster) = rest.next() {
        let after_yeh_or_alef = out.last().is_some_and(|before| {
            matches!(before.letter, Some(YEH | ALEF_MAKSURA | ALEF | ALEF_MADDA))
        });
        let joins_alef = matches!(cluster.letter, Some(HAMZA | YEH_HAMZA | ALEF_HAMZA))
            && has_fatha_or_none(&cluster.marks)
            && !after_yeh_or_alef;
        match rest.next_if(|next| joins_alef && next.letter == Some(ALEF)) {
            Some(alef) => out.push(Cluster::new(ALEF_MADDA, alef.marks.as_str())),
            None => out.push(cluster.clone()),
        }
    }
    out
}

/// Writes every dagger alef as an alef.
fn write_dagger_alefs(word: &[Cluster]) -> Vec<Cluster> {
    let mut out = Vec::with_capacity(word.len() + 1);
    let mut rest = word.iter().peekable();
    while let Some(cluster) = rest.next() {
        if !cluster.marks.contains(DAGGER_ALEF) {
            out.push(cluster.clone());
            continue;
        }
        let letter = cluster.letter;
        let marks = cluster.marks.replace(DAGGER_ALEF, "");
        let is_last = rest.len() == 0;
        match letter {
            // An alef with a dagger alef is one alef.
            None | Some(ALEF | ALEF_MADDA | ALEF_WASLA) => out.push(Cluster { letter, marks }),
            // The dagger alef on an alef maksura is that alef: at the end of a word modern spelling
            // keeps the ى, inside a word it writes ا.
            Some(ALEF_MAKSURA) if is_last => out.push(Cluster { letter, marks }),
            Some(ALEF_MAKSURA) => out.push(Cluster::new(ALEF, marks)),
            // A waw without a vowel of its own only carries the alef. A silent alef after it at the
            // end of the word is not written either.
            Some(WAW) if marks.is_empty() && !is_last => {
                out.push(Cluster::new(ALEF, ""));
                if rest.len() == 1 {
                    rest.next_if(|next| next.is_bare(ALEF));
                }
            }
            Some(_) => {
                out.push(Cluster { letter, marks });
                out.push(Cluster::new(ALEF, ""));
            }
        }
    }
    out
}

/// Quran print writes one lam with a shadda after an alef wasla where modern spelling has two
/// (`الليل`). A lam is put in, except before a dhal or a teh without a fatha: those are `الذي` and
/// `التي`, which modern spelling writes with one lam as well.
fn write_double_lams(word: &[Cluster]) -> Vec<Cluster> {
    let mut out: Vec<Cluster> = Vec::with_capacity(word.len() + 1);
    let mut rest = word.iter().peekable();
    while let Some(cluster) = rest.next() {
        let after_wasla = out.last().is_some_and(|before| before.is_bare(ALEF_WASLA));
        let has_two_lams = rest.peek().is_some_and(|next| {
            !matches!(next.letter, Some(DHAL | TEH)) || next.marks.contains(FATHA)
        });
        if cluster.letter == Some(LAM)
            && cluster.marks.contains(SHADDA)
            && after_wasla
            && has_two_lams
        {
            out.push(Cluster::new(LAM, ""));
        }
        out.push(cluster.clone());
    }
    out
}

/// One word in the alphabet of the analyzer, or `None` when it has no letter or a character that
/// the analyzer does not know. With `written_out` it also rewrites what Quran print spells in its
/// own way.
fn analyzer_form(token: &str, written_out: bool) -> Option<String> {
    if !has_arabic(token) {
        return None;
    }
    let normal: String = fold_presentation(&without_invisible(token)).nfc().collect();
    let mut word = drop_tatweels(&clusters(&normal));
    for cluster in &mut word {
        cluster.letter = cluster.letter.map(analyzer_char);
    }
    // The small letters are among the marks that the next step drops.
    if written_out {
        word = write_small_letters(&word);
    }
    for cluster in &mut word {
        cluster.marks = analyzer_marks(&cluster.marks);
    }
    word.retain(|cluster| cluster.letter.is_some() || !cluster.marks.is_empty());
    if written_out {
        seat_hamzas(&mut word);
        word = write_maddas(&word);
        word = write_dagger_alefs(&word);
        word = write_double_lams(&word);
    }
    let mut spelling = String::new();
    for cluster in &word {
        spelling.extend(cluster.letter);
        spelling.push_str(&cluster.marks);
    }
    let form: String = spelling.nfc().collect();
    (has_arabic(&form) && form.chars().all(analyzer_accepts)).then_some(form)
}

/// What the analyzer is asked for a word of the text: no form, one form or two forms of it.
///
/// The first form is the word as it stands, in the characters that the analyzer knows. The second
/// one also rewrites what Quran print spells in its own way: `ٱلْكِتَٰبُ` becomes `ٱلْكِتَابُ`. It is left
/// out when that changes nothing or only drops the dagger alefs.
///
/// The second form can be a wrong spelling, because modern spelling leaves the alef out of some
/// frequent words as well: `هٰذَا` becomes `هاذَا`, which the analyzer does not know, and `ذٰلِكَ`
/// becomes `ذالِكَ`, which it takes for another word. So the second form is asked only when the
/// first one gives nothing usable.
///
/// There is no form when the word has a letter that the analyzer does not know, for example `ډال`.
pub fn analyzer_input(token: &str) -> Vec<String> {
    let Some(clean) = analyzer_form(token, false) else {
        return Vec::new();
    };
    let written_out = analyzer_form(token, true)
        .filter(|form| *form != clean && *form != clean.replace(DAGGER_ALEF, ""));
    let mut forms = vec![clean];
    forms.extend(written_out);
    forms
}

/// The skeleton to use when a word of the text is compared with headwords or with the looked-up
/// word.
///
/// `skeleton` alone loses a hamza that Quran print writes on a tatweel: for `شَيْـًٔا` it gives
/// `شيا`, this gives `شيئا`.
pub fn lookup_key(token: &str) -> String {
    match analyzer_input(token).first() {
        Some(form) => skeleton(form),
        None => skeleton(token),
    }
}

/// Text for the page, both between tags and inside a quoted attribute.
pub fn html_escape(s: &str) -> String {
    let mut escaped = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            _ => escaped.push(c),
        }
    }
    escaped
}
