// SPDX-License-Identifier: GPL-3.0-or-later

//! What the index files have in common: one file made of several parts, written in one go, and used in
//! place by a reader that maps it. Also the numbers and texts that such a part can consist of.
//!
//! ```text
//! file = magic: 8 bytes | the lengths of the parts: a little-endian u64 for each
//!      | the parts, each filled up to a multiple of 8 bytes
//! ```

use std::fs::{self, File};
use std::io::{self, Write};
use std::ops::Range;
use std::panic::{RefUnwindSafe, UnwindSafe};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use memmap2::Mmap;

pub fn join(magic: &[u8; 8], parts: &[Vec<u8>]) -> Vec<u8> {
    let mut file = magic.to_vec();
    for part in parts {
        file.extend((part.len() as u64).to_le_bytes());
    }
    for part in parts {
        file.extend(part);
        file.resize(file.len().next_multiple_of(8), 0);
    }
    file
}

/// The parts of a file. The error is `other_version` when the file begins with another magic, and
/// `damaged` when something of it is missing or something else follows it.
pub fn parts<'a, const N: usize>(
    file: &'a [u8],
    magic: &[u8; 8],
    other_version: &'static str,
    damaged: &'static str,
) -> Result<[&'a [u8]; N], &'static str> {
    match file.get(..8) {
        Some(start) if start == magic => {}
        Some(_) => return Err(other_version),
        None => return Err(damaged),
    }
    let mut parts = [&file[..0]; N];
    let mut start = 8 + 8 * N;
    if file.len() < start {
        return Err(damaged);
    }
    for (i, part) in parts.iter_mut().enumerate() {
        let end = start.checked_add(u64_at(file, 8 + 8 * i));
        *part = end.and_then(|end| file.get(start..end)).ok_or(damaged)?;
        start = (start + part.len()).next_multiple_of(8);
    }
    if start != file.len() {
        return Err(damaged);
    }
    Ok(parts)
}

pub fn u64_at(bytes: &[u8], at: usize) -> usize {
    u64::from_le_bytes(bytes[at..at + 8].try_into().expect("eight bytes")) as usize
}

/// Maps a file that was written with `replace_file`.
pub fn map(path: &Path) -> io::Result<Mmap> {
    let file = File::open(path)?;
    #[expect(
        unsafe_code,
        reason = "there is no safe way to map a file, and an index is too large to be read"
    )]
    // SAFETY: the map is only read, and the file does not change under it, because `replace_file`
    // renames a new file over the old one and never writes into it.
    unsafe {
        Mmap::map(&file)
    }
}

/// The content of a file that several readers can hold: a map, or bytes in the memory.
pub type Content = Arc<dyn AsRef<[u8]> + Send + Sync + UnwindSafe + RefUnwindSafe>;

/// A part of it.
#[derive(Clone)]
pub struct Part {
    file: Content,
    range: Range<usize>,
}

impl AsRef<[u8]> for Part {
    fn as_ref(&self) -> &[u8] {
        &(*self.file).as_ref()[self.range.clone()]
    }
}

/// The same as `parts`, for a reader that keeps the file.
pub fn owned_parts<const N: usize>(
    file: Content,
    magic: &[u8; 8],
    other_version: &'static str,
    damaged: &'static str,
) -> Result<[Part; N], &'static str> {
    let bytes = (*file).as_ref();
    let start = bytes.as_ptr() as usize;
    let ranges = parts::<N>(bytes, magic, other_version, damaged)?.map(|part| {
        let begin = part.as_ptr() as usize - start;
        begin..begin + part.len()
    });
    Ok(ranges.map(|range| Part {
        file: Arc::clone(&file),
        range,
    }))
}

/// Writes the file under another name in the same folder and then renames it. So a lookup sees the
/// old file or the new one, never a part of it, and after an error the old one is still there. The
/// folder is made when it is missing. Two threads can write the same file: one of the two contents stays.
pub fn replace_file(path: &Path, content: &[u8]) -> io::Result<()> {
    static NUMBER: AtomicU64 = AtomicU64::new(0);
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let mut temporary = path.as_os_str().to_owned();
    let number = NUMBER.fetch_add(1, Ordering::Relaxed);
    temporary.push(format!(".{}.{number}.tmp", std::process::id()));
    let written = File::create(&temporary)
        .and_then(|mut file| {
            file.write_all(content)?;
            file.sync_all()
        })
        .and_then(|()| fs::rename(&temporary, path));
    if written.is_err() {
        // When this fails too, there is nothing more to be done about it.
        let _ = fs::remove_file(&temporary);
    }
    written
}

/// Appends a number: seven bits in a byte, the lowest first. The highest bit of a byte says that one
/// more follows.
pub fn push_number(out: &mut Vec<u8>, mut number: u64) {
    while number >= 0x80 {
        out.push(number as u8 | 0x80);
        number >>= 7;
    }
    out.push(number as u8);
}

/// Appends a text: its length in bytes and its bytes.
pub fn push_text(out: &mut Vec<u8>, text: &str) {
    push_number(out, text.len() as u64);
    out.extend(text.as_bytes());
}

/// Reads what `push_number` and `push_text` have written. `None` means that they cannot have written
/// these bytes, so the file is damaged.
pub struct Reader<'a>(pub &'a [u8]);

impl<'a> Reader<'a> {
    fn bytes(&mut self, length: usize) -> Option<&'a [u8]> {
        let (bytes, rest) = self.0.split_at_checked(length)?;
        self.0 = rest;
        Some(bytes)
    }

    pub fn number(&mut self) -> Option<u64> {
        let mut number = 0;
        for shift in (0..u64::BITS).step_by(7) {
            let byte = self.bytes(1)?[0];
            number |= u64::from(byte & 0x7F) << shift;
            if byte < 0x80 {
                return Some(number);
            }
        }
        None
    }

    pub fn text(&mut self) -> Option<&'a str> {
        let length = self.number()? as usize;
        str::from_utf8(self.bytes(length)?).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_texts_are_read_as_they_were_written() {
        let numbers = [0, 1, 127, 128, 16_383, 16_384, u64::MAX - 1, u64::MAX];
        let texts = ["", "كتاب", &"ك".repeat(100)];
        let mut bytes = Vec::new();
        for number in numbers {
            push_number(&mut bytes, number);
        }
        for text in texts {
            push_text(&mut bytes, text);
        }
        let mut reader = Reader(&bytes);
        assert_eq!(numbers.map(|_| reader.number()), numbers.map(Some));
        assert_eq!(texts.map(|_| reader.text()), texts.map(Some));
        assert_eq!(reader.0, [0; 0]);

        let mut bytes = Vec::new();
        push_number(&mut bytes, 127);
        assert_eq!(bytes.len(), 1);
        push_number(&mut bytes, 128);
        assert_eq!(bytes.len(), 3);
    }

    #[test]
    fn two_threads_can_write_the_same_file() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("file");
        let contents = [vec![b'a'; 100_000], vec![b'b'; 200_000]];
        for _ in 0..20 {
            std::thread::scope(|scope| {
                for content in &contents {
                    scope.spawn(|| replace_file(&path, content).unwrap());
                }
            });
            assert!(contents.contains(&fs::read(&path).unwrap()));
        }
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
    }

    #[test]
    fn damaged_bytes_give_nothing() {
        assert_eq!(Reader(b"\x02ab").text(), Some("ab"));
        for bytes in [
            &b""[..],
            // Longer than what follows, no UTF-8, a number without an end, one with too many bytes.
            b"\x03ab",
            b"\x01\xFF",
            b"\x80",
            &[0xFF; 20],
        ] {
            assert_eq!(Reader(bytes).text(), None, "{bytes:?}");
        }
        assert_eq!(Reader(b"\x80").number(), None);
        assert_eq!(Reader(&[0xFF; 20]).number(), None);
    }
}
