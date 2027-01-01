// SPDX-License-Identifier: GPL-3.0-or-later

//! A text whose words are analysed.

use crate::headwords::Headwords;
use crate::morph::Morph;
use crate::readings::analyze_in_text;
use crate::resolve::Word;
use crate::text::{self, Token, TokenKind};

/// How many words of a text are analysed by default. What is longer was pasted by mistake, and the
/// window must not wait for it. The words behind them cannot be clicked.
pub const MAX_WORDS: usize = 400;

/// A piece of the sentence: a word, or what stands between two words.
#[derive(Debug)]
pub struct Piece<'a> {
    pub token: Token<'a>,
    /// `None` for what is no word, and for the text behind the limit.
    pub word: Option<Word<'a>>,
}

/// The pieces of a text, which make up the whole text again. The first words are analysed, `limit` at
/// most. What stands behind them is one piece, because a window cannot show a book word by word.
pub fn pieces<'a>(
    morph: &'a Morph,
    headwords: &Headwords,
    text: &'a str,
    limit: usize,
) -> Vec<Piece<'a>> {
    let tokens = text::tokenize(text);
    let mut pieces = Vec::new();
    let mut words = 0;
    let mut rest = text;
    for (i, &token) in tokens.iter().enumerate() {
        let is_word = token.kind == TokenKind::Word;
        if is_word && words == limit {
            let token = Token {
                kind: TokenKind::Other,
                text: rest,
            };
            pieces.push(Piece { token, word: None });
            break;
        }
        words += usize::from(is_word);
        rest = &rest[token.text.len()..];
        let word = is_word.then(|| {
            let analyzed = analyze_in_text(morph, token.text, &tokens[i + 1..]);
            Word::from_analysis(analyzed, headwords)
        });
        pieces.push(Piece { token, word });
    }
    pieces
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::mini_db;

    #[test]
    fn a_text_is_cut_into_its_words_and_what_stands_between_them() {
        let morph = Morph::compiled(&mini_db());
        let headwords = Headwords::of(&[&["كتاب", "طالب"]]);
        let text = "«الكتاب» for الطلاب!";
        let pieces = pieces(&morph, &headwords, text, MAX_WORDS);
        let texts: String = pieces.iter().map(|piece| piece.token.text).collect();
        assert_eq!(texts, text);
        let words = pieces.iter().filter_map(|piece| piece.word.as_ref());
        let targets: Vec<_> = words.map(|word| word.target.as_deref()).collect();
        assert_eq!(targets, [Some("كتاب"), Some("طالب")]);
    }

    #[test]
    fn the_words_behind_the_limit_are_one_piece() {
        let morph = Morph::compiled(&mini_db());
        let headwords = Headwords::default();
        let text = "كتاب ".repeat(100_000);
        let pieces = pieces(&morph, &headwords, &text, 2);
        let analysed: Vec<bool> = pieces.iter().map(|piece| piece.word.is_some()).collect();
        assert_eq!(analysed, [true, false, true, false, false]);
        let all: String = pieces.iter().map(|piece| piece.token.text).collect();
        assert_eq!(all, text);
    }
}
