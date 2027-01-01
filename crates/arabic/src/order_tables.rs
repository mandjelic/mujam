// SPDX-License-Identifier: GPL-3.0-or-later

//! Corrections of the order of readings, made by hand. They are for words whose number in the
//! database misleads, and for the few cases that no rule can decide.
//!
//! The marks of a letter may be typed in any order here, because `order.rs` compares these names with
//! those of the database after `db_mark_order` on both sides.

/// The name and the word class of a lexeme.
pub type Key = (&'static str, &'static str);

pub struct Tables {
    /// The value of the lexeme is not less than this.
    pub lower_limits: &'static [(Key, f64)],
    /// The value of the lexeme is not more than this.
    pub upper_limits: &'static [(Key, f64)],
    /// Function words that do not go before the other readings of a word.
    pub not_promoted: &'static [Key],
    /// The lexeme that goes first, for a word with these letters. It applies to this one spelling
    /// only, and only when the word has that reading.
    pub first_readings: &'static [(&'static str, Key)],
}

pub const TABLES: Tables = Tables {
    // Words that have no number in the database, or a lower one than a rarer word or a name with the
    // same letters. The numbers here are logarithms (base 10) like those of the database. They say
    // how frequent a word is in film subtitles (the list ar_50k.txt of FrequencyWords, made from
    // OpenSubtitles 2018); those of "half", "to worry" and "piece of information" are adjusted.
    lower_limits: &[
        (("كُلّ_1", "noun"), -2.4),     // every, all
        (("لَيْسَ_1", "verb"), -2.5),    // is not
        (("بَعْض_1", "adj"), -2.9),     // some
        (("أَكْثَر_1", "adj"), -3.0),    // more, most
        (("أَفْضَل_2", "adj"), -3.1),    // better, best
        (("آسِف_1", "noun"), -3.1),    // sorry
        (("ثُمَّ_1", "adv"), -3.2),      // then
        (("جَمِيل_1", "noun"), -3.6),   // beautiful
        (("سَعِيد_2", "adj"), -3.6),    // happy
        (("أَقَلّ_2", "noun"), -3.7),    // less, least
        (("نِصْف_1", "noun"), -3.6),    // half
        (("أَلْف_1", "noun"), -3.9),    // thousand
        (("مُشاهَدَة_1", "noun"), -4.2), // watching
        (("أَقْوَى_2", "noun"), -4.3),   // stronger
        (("لَعِين_1", "adj"), -4.3),    // damned
        (("أَطْوَل_1", "noun"), -4.3),   // longer, taller
        (("أَكْبَر_2", "adj"), -3.7),    // bigger
        (("لَطِيف_1", "adj"), -3.7),    // kind, nice
        (("قَلِق-a_1", "verb"), -4.5),  // to worry
        (("مَعْلُومَة_1", "noun"), -4.1), // piece of information
    ],
    // Rare words that have the number of a common word with the same letters. They get the lowest
    // number of the database instead.
    upper_limits: &[
        (("عُشْر_1", "noun"), -5.7), // a tenth; "ten" is the common word
        (("أَمَسّ_1", "noun"), -5.7), // more urgent; "yesterday" is the common word
    ],
    // The comment names the common word that is written with the same letters.
    not_promoted: &[
        ("ياتُرَى_1", "adv"),     // "you see", of the verb "to see"
        ("نِهايَة_1", "adv"),     // end
        ("بُعَيْدَ_1", "prep"),     // far
        ("بِناءً_1", "adv"),      // building
        ("لِقاءَ_1", "prep"),     // meeting
        ("حِذاءَ_1", "prep"),     // shoe
        ("عامَّة_1", "adv"),      // general, public
        ("رُبَّ_1", "part"),       // lord
        ("جُمْلَةً_1", "adv"),      // sentence
        ("جُمْلَةَ_1", "prep"),     // sentence
        ("نُصْبَ_1", "prep"),      // to set up; monument
        ("ذَوات_2", "pron_dem"), // selves
        ("وِلاء_2", "adv"),       // loyalty
        ("مُتَأَثِّر_1", "adv"),     // affected
    ],
    first_readings: &[
        ("أخر", ("آخَر_1", "adj")),     // other
        ("نفسي", ("نَفْس_1", "noun")),   // myself, not "psychological"
        ("بنفسي", ("نَفْس_1", "noun")),  // by myself
        ("لنفسي", ("نَفْس_1", "noun")),  // for myself
        ("اثنين", ("ٱِثْنانِ_1", "adj")), // two, not "Monday"
        ("حسن", ("حَسَن_2", "noun")),    // good, not the name Hassan
        ("لمن", ("مَن_1", "pron_rel")), // to whom
    ],
};
