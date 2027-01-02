// SPDX-License-Identifier: GPL-3.0-or-later

//! Where the link of a word leads. It has to be a string that a dictionary can answer: the dictionary
//! form of a reading, its root, or a headword that is spelled like the word itself.

use std::cmp::Reverse;
use std::ops::Range;

use crate::headwords::Headwords;
use crate::morph::Morph;
use crate::nisba;
use crate::readings::{analyze_token, AnalyzedToken};
use crate::roots::{self, Root};
use crate::text;

/// Short words that are written together with the next one: `و` "and", `ب` "with", `ال` "the", also
/// several in a row, as `وبال` "and with the".
const PROCLITICS: [&str; 24] = [
    "و", "ف", "ب", "ل", "ك", "س", "ال", "لل", "وال", "فال", "بال", "كال", "ولل", "فلل", "وب", "ول",
    "فب", "فل", "وس", "فس", "وبال", "فبال", "وكال", "فكال",
];

/// The pronouns that are written at the end of a word: `ه` "him, his", `ها` "her".
pub(crate) const ENCLITICS: [&str; 12] = [
    "ه", "ها", "هم", "هن", "هما", "ك", "كم", "كن", "كما", "ي", "ني", "نا",
];

/// How many readings are shown behind the chosen one.
const MORE_READINGS: usize = 6;

/// A word of a text with what the user's dictionaries have for it.
#[derive(Debug)]
pub struct Word<'a> {
    pub analyzed: AnalyzedToken<'a>,
    /// For each reading whether a dictionary can answer a link to its key.
    pub content: Vec<bool>,
    /// For each reading the roots that it can have.
    pub roots: Vec<Vec<Root>>,
    /// The place of the reading that the page takes for the right one: the first one that a dictionary
    /// can answer, else the first. `None` when the word has no reading.
    pub chosen: Option<usize>,
    /// What the link of the word looks up. `None` when no dictionary has anything for it.
    pub target: Option<String>,
}

impl<'a> Word<'a> {
    pub fn new(morph: &'a Morph, headwords: &Headwords, token: &'a str) -> Word<'a> {
        Self::from_analysis(analyze_token(morph, token), headwords)
    }

    pub(crate) fn from_analysis(analyzed: AnalyzedToken<'a>, headwords: &Headwords) -> Word<'a> {
        let token = analyzed.token;
        let readings = &analyzed.readings;
        let content: Vec<bool> = readings
            .iter()
            .map(|reading| headwords.has_content(&reading.key))
            .collect();
        let roots: Vec<Vec<Root>> = readings
            .iter()
            .map(|reading| roots::candidates(&reading.rootinfo, &reading.pos, headwords))
            .collect();
        let with_content = content.iter().position(|&content| content);
        let target = match with_content {
            Some(at) => Some(readings[at].key.clone()),
            None => {
                let root = roots.first().and_then(|roots| roots.first());
                root.map(|root| root[0].clone())
                    .or_else(|| headword_in(token, headwords))
            }
        };
        Word {
            chosen: with_content.or((!readings.is_empty()).then_some(0)),
            analyzed,
            content,
            roots,
            target,
        }
    }

    /// How the roots of a reading are shown: each by its first spelling. Two roots can begin with the same
    /// one: `دعا` stands for دعو and for دعي.
    pub fn root_spellings(&self, reading: usize) -> Vec<&str> {
        let mut spellings: Vec<&str> = Vec::new();
        for root in &self.roots[reading] {
            if !spellings.contains(&&*root[0]) {
                spellings.push(&root[0]);
            }
        }
        spellings
    }

    /// The places of the readings that the reader can choose from: the chosen one and the next six. No
    /// link leads to a reading before the chosen one, because no dictionary has its dictionary form.
    pub fn shown(&self) -> Range<usize> {
        let first = self.chosen.unwrap_or(0);
        let readings = self.analyzed.readings.len();
        first..readings.min(first + 1 + MORE_READINGS)
    }
}

/// The headword to link to when no dictionary has a dictionary form or the root of a word: the word as
/// it is spelled, else what is left of it without the short words that are written together with it. Of a
/// word such as `التحفيزية` also تحفيزي and تحفيز are tried.
fn headword_in(token: &str, headwords: &Headwords) -> Option<String> {
    let key = text::lookup_key(token);
    if let Some(headword) = headwords.stored_key(&key) {
        return Some(headword.to_string());
    }
    let mut cuts = Vec::new();
    for proclitic in [""].into_iter().chain(PROCLITICS) {
        let word = key.strip_prefix(proclitic).unwrap_or_default();
        for (stem, _, _) in nisba::endings(word) {
            let letters = stem.chars().count();
            if letters >= nisba::SHORTEST {
                let front = proclitic.chars().count();
                cuts.push((Reverse(letters + 1), front, format!("{stem}ي")));
                cuts.push((Reverse(letters), front, stem.to_string()));
                cuts.push((Reverse(letters), front, format!("{stem}ة")));
            }
        }
        for enclitic in [""].into_iter().chain(ENCLITICS) {
            let rest = key.strip_prefix(proclitic);
            let Some(rest) = rest.and_then(|rest| rest.strip_suffix(enclitic)) else {
                continue;
            };
            let letters = rest.chars().count();
            // One letter is no word. Without a cut it is the key itself, which no dictionary has.
            if letters >= 2 && rest != key {
                cuts.push((
                    Reverse(letters),
                    proclitic.chars().count(),
                    rest.to_string(),
                ));
            }
        }
    }
    // As little as possible is cut off, and rather at the end than in front.
    cuts.sort_unstable();
    let mut cuts = cuts.into_iter();
    cuts.find_map(|(_, _, rest)| headwords.stored_key(&rest).map(String::from))
}
