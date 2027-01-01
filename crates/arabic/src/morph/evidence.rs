// SPDX-License-Identifier: GPL-3.0-or-later

//! Root evidence read once, when the morphology index is compiled. Buckwalter identifies a lemma
//! and word class. The contemporary dictionary groups all readings of a bare headword together.
//! A bare spelling alone must never decide between two lexemes.

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::Path;

use super::{lemma_key, overrides::db_mark_order, plain_alef, rootinfo};
use crate::text::{is_arabic_letter, is_mark};

type Roots = BTreeSet<String>;

#[derive(Default)]
pub(super) struct Evidence {
    buckwalter: HashMap<(String, String), Roots>,
    contemporary: HashMap<String, Roots>,
}

#[derive(Default, Debug, PartialEq)]
pub struct Matches {
    pub both: usize,
    pub buckwalter_only: usize,
    pub conflicts: usize,
}

// Dictionary citation forms differ in their final short vowel or nunation. Keep every other mark,
// particularly shadda, even when its order with respect to the short vowel was normalised.
fn citation(word: &str) -> String {
    db_mark_order(&plain_alef(word))
        .trim_end_matches(|c| matches!(c, '\u{064b}'..='\u{0650}'))
        .to_owned()
}

impl Evidence {
    pub fn read(file: &Path) -> Result<Self, String> {
        let data =
            fs::read_to_string(file).map_err(|e| format!("cannot read {}: {e}", file.display()))?;
        Self::parse(&data).map_err(|e| format!("{}: {e}", file.display()))
    }

    fn parse(data: &str) -> Result<Self, String> {
        let mut evidence = Self::default();
        for (n, row) in data.lines().enumerate() {
            let invalid = || format!("bad dictionary root on line {}", n + 1);
            let mut columns = row.split('\t');
            let (Some(source), Some(word), Some(pos), Some(root), None) = (
                columns.next(),
                columns.next(),
                columns.next(),
                columns.next(),
                columns.next(),
            ) else {
                return Err(invalid());
            };
            if !word.chars().any(is_arabic_letter)
                || !word.chars().all(|c| is_arabic_letter(c) || is_mark(c))
                || !matches!(root.chars().count(), 3 | 4)
                || !root.chars().all(is_arabic_letter)
            {
                return Err(invalid());
            }
            let roots = match (source, pos) {
                ("buckwalter", "noun" | "noun_prop" | "adj" | "verb") => evidence
                    .buckwalter
                    .entry((citation(word), pos.to_owned()))
                    .or_default(),
                ("contemporary", "-") => evidence.contemporary.entry(lemma_key(word)).or_default(),
                _ => return Err(invalid()),
            };
            // Several written forms of a hamza represent the same radical.
            let value = rootinfo::known_root(root);
            if !value.is_empty() {
                roots.insert(value);
            }
        }
        if evidence.buckwalter.is_empty() {
            return Err("no Buckwalter headwords".to_owned());
        }
        Ok(evidence)
    }

    pub fn resolve(&self, lemma: &str, pos: &str, info: &mut String, counts: &mut Matches) {
        let Some((radicals, _)) = info.split_once('|') else {
            return;
        };
        let Some(bw) = self.buckwalter.get(&(citation(lemma), pos.to_owned())) else {
            return;
        };
        let compatible = |root: &&String| root.split('|').next() == Some(radicals);
        let mut roots = bw.iter().filter(compatible);
        let Some(root) = roots.next() else { return };
        if roots.next().is_some() {
            counts.conflicts += 1;
            return;
        }
        let mut others = self
            .contemporary
            .get(&lemma_key(lemma))
            .into_iter()
            .flatten()
            .filter(compatible);
        let mut agreed = false;
        if let Some(other) = others.next() {
            if other != root && !others.any(|candidate| candidate == root) {
                counts.conflicts += 1;
                return;
            }
            agreed = other == root && others.next().is_none();
        }
        if agreed {
            counts.both += 1;
        } else {
            // No second source, or multiple readings of the bare spelling. Only the exact
            // vowelled lemma and part of speech identify the Buckwalter record in that case.
            counts.buckwalter_only += 1;
        }
        info.clone_from(root);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DATA: &str = "buckwalter\tمُؤْمِنٌ\tnoun\tأمن\n\
        buckwalter\tمُؤَمِّن\tnoun\tأمن\n\
        contemporary\tمؤمن\t-\tءمن\n\
        buckwalter\tباعَ\tverb\tبيع\n\
        buckwalter\tباع\tnoun\tبوع\n\
        contemporary\tباع\t-\tبيع\n\
        contemporary\tباع\t-\tبوع\n";

    #[test]
    fn agreement_requires_the_same_vowels_class_and_radicals() {
        let evidence = Evidence::parse(DATA).unwrap();
        let mut counts = Matches::default();
        for (lemma, pos, before, after) in [
            ("مُؤْمِن", "noun", "#من|YHW", "#من|H"),
            ("مُؤَمِّن", "noun", "#من|YHW", "#من|H"),
            ("مُؤَمَّن", "noun", "#من|YHW", "#من|YHW"),
            ("مُؤْمِن", "noun_prop", "#من|YHW", "#من|YHW"),
            ("مُؤْمِن", "noun", "#مر|YHW", "#مر|YHW"),
            ("باع", "verb", "ب#ع|WYH", "ب#ع|Y"),
            ("باع", "noun", "ب#ع|YWH", "ب#ع|W"),
        ] {
            let mut value = before.to_owned();
            evidence.resolve(lemma, pos, &mut value, &mut counts);
            assert_eq!(value, after);
        }
        assert_eq!(
            counts,
            Matches {
                both: 2,
                buckwalter_only: 2,
                conflicts: 0
            }
        );
    }

    #[test]
    fn disagreements_and_multiple_exact_matches_do_not_become_certainties() {
        for more in ["contemporary\tقال\t-\tقيل", "buckwalter\tقال\tverb\tقيل"] {
            let data = format!("buckwalter\tقال\tverb\tقول\n{more}");
            let evidence = Evidence::parse(&data).unwrap();
            let mut info = "ق#ل|WYH".to_string();
            let mut counts = Matches::default();
            evidence.resolve("قال", "verb", &mut info, &mut counts);
            assert_eq!(info, "ق#ل|WYH");
            assert_eq!(counts.conflicts, 1);
        }
    }

    #[test]
    fn rejects_damaged_rows() {
        for row in [
            "",
            "buckwalter\tأمن\tnoun\t#من",
            "bad\tأمن\tnoun\tأمن",
            "buckwalter\tأمن\tأمن",
            "buckwalter\tأمن\tnoun\tأمن\tأمن",
        ] {
            assert!(Evidence::parse(row).is_err());
        }
    }
}
