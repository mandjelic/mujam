// SPDX-License-Identifier: GPL-3.0-or-later

//! The character classes of the text layer against the Unicode data of Rust and of the crate
//! `unicode-normalization`. Both have to know Unicode 18.0, as Rust 1.101 does: older data do not
//! know the newest letters and marks.

use arabic::text::{is_arabic_letter, is_invisible, is_mark, is_tatweel};
use unicode_normalization::char::is_combining_mark;

fn every_char() -> impl Iterator<Item = char> {
    '\0'..=char::MAX
}

#[test]
fn the_classes_have_their_sizes_and_do_not_overlap() {
    let count = |class: fn(char) -> bool| every_char().filter(|&c| class(c)).count();
    assert_eq!(count(is_arabic_letter), 1000);
    assert_eq!(count(is_mark), 162);
    assert_eq!(count(is_invisible), 29);
    assert_eq!(count(is_tatweel), 2);

    for c in every_char() {
        let classes = [
            is_arabic_letter(c),
            is_mark(c),
            is_tatweel(c),
            is_invisible(c),
        ];
        let hits = classes.iter().filter(|&&hit| hit).count();
        assert!(hits <= 1, "U+{:04X} is in {hits} classes", u32::from(c));
    }
}

#[test]
fn every_letter_is_a_letter_in_unicode() {
    for c in every_char().filter(|&c| is_arabic_letter(c)) {
        assert!(c.is_alphabetic(), "U+{:04X}", u32::from(c));
        assert!(!is_combining_mark(c), "U+{:04X}", u32::from(c));
    }
}

#[test]
fn every_mark_is_a_combining_mark_except_the_named_ones() {
    // The small letters of Quran print, and the free-standing presentation forms of marks.
    let named = |c| {
        matches!(
            u32::from(c),
            0x06E5 | 0x06E6 | 0x08C9 | 0x10EC5
                | 0xFC5E..=0xFC63 | 0xFCF2..=0xFCF4 | 0xFE70..=0xFE72 | 0xFE74 | 0xFE76..=0xFE7F
        )
    };
    assert_eq!(every_char().filter(|&c| named(c)).count(), 4 + 23);
    for c in every_char().filter(|&c| is_mark(c)) {
        assert_ne!(is_combining_mark(c), named(c), "U+{:04X}", u32::from(c));
    }
}
