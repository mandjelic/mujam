// SPDX-License-Identifier: GPL-3.0-or-later

//! One gloss for every lexeme.
//!
//! The database has a gloss for every stem line: the broken plural `طُلّاب` of `طالِب` says `students`,
//! the passive stem of `كَتَب` says `be_written`, the perfect stem of `قال` says `said`. Beside the
//! dictionary form these would be wrong. So a lexeme gets the gloss of that stem line which comes
//! nearest to its dictionary form.
//!
//! Several stem lines can be spelled like the dictionary form. The database files `والِدَة` "mother"
//! under `والِد` "father", and its line has the stem `والِد` too, without the ending. Such a stem is no
//! word until an ending follows, so a line whose stem can stand alone comes before it.

use std::cmp::Reverse;

use super::plain_alef;

/// The features of a stem line that the choice needs.
#[derive(Clone, Copy)]
pub struct Line<'a> {
    pub diac: &'a str,
    pub asp: &'a str,
    pub vox: &'a str,
    pub gloss: &'a str,
    /// Whether the stem is a word without a written ending.
    pub stands_alone: bool,
}

/// The gloss of a lexeme. `lemma` is its `lex` without the ending, and `lines` are its stem lines in
/// the order of the file, which decides when several lines fit equally well.
pub fn lexgloss<'a>(lemma: &str, pos: &str, lines: &[Line<'a>]) -> &'a str {
    let lemma = plain_alef(lemma);
    let length = |line: &Line| line.diac.chars().count();
    let not_passive = || lines.iter().filter(|line| line.vox != "p");
    // The active imperfect stem of a verb has the base form: `say`.
    let imperfect = lines
        .iter()
        .find(|line| pos == "verb" && line.asp == "i" && line.vox == "a");
    let like_lemma = || not_passive().filter(|line| plain_alef(line.diac) == lemma);
    let chosen = imperfect
        .or_else(|| like_lemma().find(|line| line.stands_alone))
        .or_else(|| like_lemma().next())
        // A stem usually has no ة: `مَكْتَب` is the stem of `مَكْتَبَة`. The longest beginning of the
        // lemma counts, and `min_by_key` takes the first of several lines that have it.
        .or_else(|| {
            not_passive()
                .filter(|line| length(line) >= 2 && lemma.starts_with(&plain_alef(line.diac)))
                .min_by_key(|line| Reverse(length(line)))
        })
        .or_else(|| not_passive().next())
        .or_else(|| lines.first());
    chosen.map_or("", |line| line.gloss)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The gloss for stem lines that are given by `diac`, `asp`, `vox` and `gloss`.
    fn chosen<'a>(lemma: &str, pos: &str, lines: &[[&'a str; 4]]) -> &'a str {
        let lines: Vec<Line> = lines
            .iter()
            .map(|&[diac, asp, vox, gloss]| Line {
                diac,
                asp,
                vox,
                gloss,
                stands_alone: true,
            })
            .collect();
        lexgloss(lemma, pos, &lines)
    }

    #[test]
    fn a_stem_that_needs_an_ending_comes_after_one_that_stands_alone() {
        let line = |diac, gloss, stands_alone| Line {
            diac,
            asp: "na",
            vox: "na",
            gloss,
            stands_alone,
        };
        let lines = [
            line("والِد", "mother", false),
            line("والِد", "father", true),
            line("والِد", "parents", false),
        ];
        assert_eq!(lexgloss("والِد", "noun", &lines), "father");
        // It is still nearer to the lemma than a stem with another spelling.
        let lines = [
            line("أَوْلاد", "children", true),
            line("والِد", "mother", false),
        ];
        assert_eq!(lexgloss("والِد", "noun", &lines), "mother");
    }

    #[test]
    fn a_verb_has_the_gloss_of_its_active_imperfect_stem() {
        let lines = [
            ["كَتَب", "p", "a", "wrote"],
            ["كُتِب", "p", "p", "be_written"],
            ["كْتَب", "i", "p", "be_written"],
            ["كْتُب", "i", "a", "write"],
            ["كْتُب", "i", "a", "write;compose"],
        ];
        assert_eq!(chosen("كَتَب", "verb", &lines), "write");
        // Only verbs have this rule.
        assert_eq!(chosen("كَتَب", "noun", &lines), "wrote");
        // Without such a stem the rules of the other words hold.
        assert_eq!(chosen("كَتَب", "verb", &lines[..3]), "wrote");
    }

    #[test]
    fn the_stem_that_equals_the_lemma_comes_before_a_plural() {
        let lines = [
            ["طُلّاب", "na", "na", "students"],
            ["طالِب", "na", "na", "student"],
            ["طالِب", "na", "na", "applicant"],
        ];
        assert_eq!(chosen("طالِب", "noun", &lines), "student");
        // A passive stem can have the form of the lemma too.
        let lines = [
            ["حَمَّر", "p", "p", "be_reddened"],
            ["حَمَّر", "p", "a", "reddened"],
        ];
        assert_eq!(chosen("حَمَّر", "verb", &lines), "reddened");
    }

    #[test]
    fn the_longest_beginning_of_the_lemma_stands_for_a_feminine_noun() {
        let lines = [
            ["مَكاتِب", "na", "na", "libraries"],
            ["مَكْ", "na", "na", "beginning"],
            ["مَكْتَب", "na", "na", "library"],
            ["مَكْتَب", "na", "na", "bookstore"],
        ];
        assert_eq!(chosen("مَكْتَبَة", "noun", &lines), "library");
        // Two characters are enough.
        let lines = [
            ["شِياه", "na", "na", "several_sheep"],
            ["شا", "na", "na", "sheep"],
        ];
        assert_eq!(chosen("شاة", "noun", &lines), "sheep");
        // One character is not, and a passive stem does not count.
        let lines = [
            ["مَكاتِب", "na", "na", "libraries"],
            ["م", "na", "na", "letter"],
            ["مَكْتَب", "na", "p", "passive"],
        ];
        assert_eq!(chosen("مَكْتَبَة", "noun", &lines), "libraries");
    }

    #[test]
    fn the_first_stem_that_is_not_passive_is_next() {
        let lines = [
            ["نُسِي", "na", "p", "passive"],
            ["نِساء", "na", "na", "women"],
            ["نِسْوَة", "na", "na", "group_of_women"],
        ];
        assert_eq!(chosen("اِمْرَأَة", "noun", &lines), "women");
    }

    #[test]
    fn a_lexeme_with_passive_stems_only_has_the_first_gloss() {
        let lines = [["غْمَى", "i", "p", "faint"], ["أُغْمِي", "p", "p", "fainted"]];
        assert_eq!(chosen("أُغْمِي", "verb", &lines), "faint");
        assert_eq!(chosen("أُغْمِي", "verb", &[]), "");
    }

    #[test]
    fn an_alef_wasla_is_an_alef() {
        for (lemma, diac) in [
            ("ٱِسْم", "ٱِسْم"),
            ("ٱِسْم", "اِسْم"),
            ("اِسْم", "ٱِسْم"),
            // As the beginning of the lemma.
            ("ٱِمْرَأَة", "اِمْرَأ"),
            ("اِمْرَأَة", "ٱِمْرَأ"),
        ] {
            let lines = [["أَسْماء", "na", "na", "plural"], [diac, "na", "na", "name"]];
            assert_eq!(chosen(lemma, "noun", &lines), "name", "{lemma} {diac}");
        }
    }
}
