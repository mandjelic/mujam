// SPDX-License-Identifier: AGPL-3.0-only

//! The encodings of text files, and their lines.

use encoding_rs::{Encoding, UTF_16BE, UTF_16LE, UTF_8};

/// How a text file is written, and the length of the mark in front of it. `fallback` is for a file that
/// begins with no mark and is not in UTF-8. `start` is the file or its first part.
pub fn sniff(start: &[u8], fallback: &'static Encoding) -> (&'static Encoding, usize) {
    if let Some(found) = Encoding::for_bom(start) {
        return found;
    }
    // Every format begins with an ASCII character, `#` or `<`.
    match start {
        [0, 1..=127, ..] => (UTF_16BE, 0),
        [1..=127, 0, ..] => (UTF_16LE, 0),
        _ => {
            // The first part of a file can end inside a character.
            let is_utf_8 = match str::from_utf8(start) {
                Ok(_) => true,
                Err(error) => error.error_len().is_none(),
            };
            (if is_utf_8 { UTF_8 } else { fallback }, 0)
        }
    }
}

pub fn decode(bytes: &[u8], encoding: &'static Encoding) -> String {
    encoding.decode_without_bom_handling(bytes).0.into_owned()
}

/// A line of a text file without its end, and the place where it begins.
pub struct Line {
    pub start: usize,
    pub text: String,
}

/// The lines of a file from this place on.
pub fn lines<'a>(
    bytes: &'a [u8],
    mut start: usize,
    encoding: &'static Encoding,
) -> impl Iterator<Item = Line> + 'a {
    std::iter::from_fn(move || {
        let rest = bytes.get(start..).filter(|rest| !rest.is_empty())?;
        let length = end_of_line(rest, encoding);
        let mut text = decode(&rest[..length], encoding);
        text.truncate(text.trim_end_matches(['\n', '\r']).len());
        let line = Line { start, text };
        start += length;
        Some(line)
    })
}

/// The number of bytes up to the next line feed, which is included.
fn end_of_line(bytes: &[u8], encoding: &'static Encoding) -> usize {
    let wide = |line_feed: [u8; 2]| {
        let mut pairs = bytes.as_chunks().0.iter();
        pairs
            .position(|pair| *pair == line_feed)
            .map(|at| 2 * at + 2)
    };
    let end = if encoding == UTF_16LE {
        wide([b'\n', 0])
    } else if encoding == UTF_16BE {
        wide([0, b'\n'])
    } else {
        bytes
            .iter()
            .position(|&byte| byte == b'\n')
            .map(|at| at + 1)
    };
    end.unwrap_or(bytes.len())
}

#[cfg(test)]
mod tests {
    use encoding_rs::WINDOWS_1252;

    use super::*;

    fn utf_16(text: &str, to_bytes: fn(u16) -> [u8; 2]) -> Vec<u8> {
        text.encode_utf16().flat_map(to_bytes).collect()
    }

    #[test]
    fn the_encoding_is_seen_from_the_first_bytes() {
        let text = "#NAME \"كتاب\"";
        let little = utf_16(text, u16::to_le_bytes);
        let big = utf_16(text, u16::to_be_bytes);
        for (file, expected) in [
            (text.as_bytes().to_vec(), (UTF_8, 0)),
            ([b"\xEF\xBB\xBF", text.as_bytes()].concat(), (UTF_8, 3)),
            (text.as_bytes()[..8].to_vec(), (UTF_8, 0)),
            (little.clone(), (UTF_16LE, 0)),
            ([b"\xFF\xFE", &little[..]].concat(), (UTF_16LE, 2)),
            (big.clone(), (UTF_16BE, 0)),
            ([b"\xFE\xFF", &big[..]].concat(), (UTF_16BE, 2)),
            (b"#caf\xE9 au lait".to_vec(), (WINDOWS_1252, 0)),
        ] {
            assert_eq!(sniff(&file, WINDOWS_1252), expected, "{file:?}");
        }
    }

    #[test]
    fn the_lines_of_every_encoding() {
        // U+0A0A has the byte of a line feed twice, and is none.
        let text = "ab\r\n\n\u{0A0A}ج\nد";
        let expected = ["ab", "", "\u{0A0A}ج", "د"];
        for (encoding, bytes, places) in [
            (UTF_8, text.as_bytes().to_vec(), [0, 4, 5, 11]),
            (UTF_16LE, utf_16(text, u16::to_le_bytes), [0, 8, 10, 16]),
            (UTF_16BE, utf_16(text, u16::to_be_bytes), [0, 8, 10, 16]),
        ] {
            let lines: Vec<Line> = lines(&bytes, 0, encoding).collect();
            let texts: Vec<&str> = lines.iter().map(|line| line.text.as_str()).collect();
            let starts: Vec<usize> = lines.iter().map(|line| line.start).collect();
            assert_eq!(texts, expected);
            assert_eq!(starts, places);
        }
    }
}
