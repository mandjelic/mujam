// SPDX-License-Identifier: AGPL-3.0-only

//! The file format of MDict, which is not documented by its makers. This follows
//! <https://github.com/zhansliu/writemdict/blob/master/fileformat.md>.
//!
//! ```text
//! file          = length of the head: u32 | head: XML in UTF-16LE | its checksum
//!               | head of the keys | list of the key blocks | key blocks
//!               | head of the records | list of the record blocks | record blocks
//! key block     = for each key: where its record begins: number | key | zero
//! block         = kind of compression: u32, little-endian | checksum: u32 | content
//! ```
//!
//! A number is big-endian and has 32 bits in version 1 and 64 bits in version 2. The records follow each
//! other without a gap, so a record ends where the next one begins.

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use encoding_rs::{Encoding, UTF_16LE, UTF_8};
use flate2::read::ZlibDecoder;
use ripemd::{Digest, Ripemd128};

use crate::data::{cannot_read, read_range, MAX_PIECE, MAX_UNPACKED};
use crate::encoding::decode;
use crate::index::MAX_NAMES;
use crate::reader::Place;

/// A block may not be larger than this when it is unpacked. Real ones have less than a megabyte.
const MAX_BLOCK: usize = 1 << 28;

/// The head of the keys is not longer than this, and neither is that of the records.
const MAX_HEAD: usize = 44;

/// How often the end of the list of key blocks is looked for in vain. By chance its sign stands about once in
/// a thousand megabytes.
const MAX_SIGNS: usize = 16;

pub struct Container {
    path: PathBuf,
    /// What the head says about the dictionary.
    pub attributes: HashMap<String, String>,
    /// The encoding of the keys.
    pub encoding: &'static Encoding,
    is_version_2: bool,
    keys: Vec<Block>,
    records: Vec<Block>,
}

/// A compressed piece of the file.
#[derive(Clone, Copy, Debug)]
struct Block {
    /// Where it is in the file.
    at: u64,
    packed: usize,
    /// Where its content begins when all blocks are unpacked and joined.
    start: u64,
    unpacked: usize,
}

/// Reads one piece of the file after the other.
struct Cursor<'a> {
    path: &'a Path,
    at: u64,
}

impl Cursor<'_> {
    fn bytes(&mut self, length: usize) -> Result<Vec<u8>, String> {
        let bytes = read_range(self.path, self.at, length)
            .map_err(|error| cannot_read(self.path, &error))?;
        self.at += length as u64;
        Ok(bytes)
    }
}

/// Reads numbers out of bytes.
struct Numbers<'a> {
    rest: &'a [u8],
    width: usize,
}

impl<'a> Numbers<'a> {
    fn bytes(&mut self, length: usize) -> Option<&'a [u8]> {
        let (bytes, rest) = self.rest.split_at_checked(length)?;
        self.rest = rest;
        Some(bytes)
    }

    fn of_width(&mut self, width: usize) -> Option<u64> {
        let bytes = self.bytes(width)?;
        Some(
            bytes
                .iter()
                .fold(0, |sum, &byte| sum << 8 | u64::from(byte)),
        )
    }

    fn next(&mut self) -> Option<u64> {
        self.of_width(self.width)
    }
}

impl Container {
    /// Opens an MDX or MDD file. Only its lists of blocks are read.
    pub fn open(path: &Path) -> Result<Container, String> {
        let damaged = || format!("{} is damaged or no MDict file", path.display());
        let mut file = Cursor { path, at: 0 };
        let length = file.bytes(4)?;
        let length = u32::from_be_bytes([length[0], length[1], length[2], length[3]]);
        // The head of a real file has some kilobytes.
        if length > 1 << 24 {
            return Err(damaged());
        }
        let head = decode(&file.bytes(length as usize)?, UTF_16LE);
        let attributes = attributes(&head);
        file.at += 4;
        let version = attributes.get("GeneratedByEngineVersion");
        let version = version.and_then(|version| version.trim().parse::<f32>().ok());
        let version = version.filter(|version| version.is_finite());
        let version = version.ok_or_else(damaged)?;
        if version >= 3.0 {
            let path = path.display();
            return Err(format!(
                "{path} is in version {version} of MDict, which is not supported"
            ));
        }
        let mut container = Container {
            path: path.to_path_buf(),
            encoding: encoding(&attributes),
            attributes,
            is_version_2: version >= 2.0,
            keys: Vec::new(),
            records: Vec::new(),
        };
        container.keys = container.read_keys(&mut file)?.ok_or_else(damaged)?;
        container.records = container.read_records(&mut file)?.ok_or_else(damaged)?;
        Ok(container)
    }

    fn width(&self) -> usize {
        if self.is_version_2 {
            8
        } else {
            4
        }
    }

    /// Whether a part of the file is encrypted: 1 is the head of the keys, 2 the list of their blocks.
    fn is_encrypted(&self, part: u8) -> bool {
        let value = self.attributes.get("Encrypted").map(|value| value.trim());
        match value {
            Some("Yes") => part == 1,
            Some(number) => number.parse::<u8>().unwrap_or(0) & part != 0,
            None => false,
        }
    }

    /// The list of the key blocks. The cursor is behind the keys then.
    fn read_keys(&self, file: &mut Cursor) -> Result<Option<Vec<Block>>, String> {
        let list = if self.is_version_2 {
            let head = file.bytes(MAX_HEAD)?;
            let length = if self.is_encrypted(1) {
                // Only the makers of the dictionary know the key to this head. But its numbers can be
                // found without it: both the list and the blocks begin with the sign of a compressed block.
                self.length_of_list(file.at)?
            } else {
                let mut head = Numbers {
                    rest: &head,
                    width: 8,
                };
                head.bytes(24).and_then(|_| head.next())
            };
            let Some(length) = length.filter(|&length| length < MAX_BLOCK as u64) else {
                return Ok(None);
            };
            let mut list = file.bytes(length as usize)?;
            if self.is_encrypted(2) {
                decrypt(&mut list);
            }
            unpacked(&list, MAX_BLOCK).map_err(|error| cannot_unpack(&self.path, &error))?
        } else {
            let head = file.bytes(16)?;
            let mut head = Numbers {
                rest: &head,
                width: 4,
            };
            let Some([_, _, list_length, _]) = four(&mut head) else {
                return Ok(None);
            };
            if list_length > MAX_BLOCK as u64 {
                return Ok(None);
            }
            file.bytes(list_length as usize)?
        };
        let Some(blocks) = self.key_blocks(&list, file.at) else {
            return Ok(None);
        };
        file.at = blocks
            .last()
            .map_or(file.at, |block| block.at + block.packed as u64);
        Ok(Some(blocks))
    }

    /// The length of the list of key blocks that begins at this place, up to the sign of the first block.
    fn length_of_list(&self, start: u64) -> Result<Option<u64>, String> {
        let size =
            std::fs::metadata(&self.path).map_err(|error| cannot_read(&self.path, &error))?;
        let rest = size.len().saturating_sub(start).min(1 << 22);
        let bytes = read_range(&self.path, start, rest as usize)
            .map_err(|error| cannot_read(&self.path, &error))?;
        let windows = bytes.windows(4).enumerate().skip(8);
        let signs = windows.filter(|(_, window)| window[1..] == [0, 0, 0] && window[0] <= 2);
        // By chance the sign can stand inside the list. Then what is before it cannot be unpacked.
        let mut ends = signs.take(MAX_SIGNS).map(|(at, _)| at);
        let end = ends.find(|&at| {
            let mut list = bytes[..at].to_vec();
            if self.is_encrypted(2) {
                decrypt(&mut list);
            }
            unpacked(&list, MAX_BLOCK).is_ok()
        });
        Ok(end.map(|at| at as u64))
    }

    fn key_blocks(&self, list: &[u8], mut at: u64) -> Option<Vec<Block>> {
        let mut list = Numbers {
            rest: list,
            width: self.width(),
        };
        let mut blocks = Vec::new();
        let mut start = 0;
        while !list.rest.is_empty() {
            let _number_of_keys = list.next()?;
            for _ in ["first key", "last key"] {
                let (width, end) = if self.is_version_2 { (2, 1) } else { (1, 0) };
                let characters = list.of_width(width)? as usize + end;
                let width = if self.encoding == UTF_16LE { 2 } else { 1 };
                list.bytes(characters * width)?;
            }
            let (packed, unpacked) = (list.next()? as usize, list.next()? as usize);
            blocks.push(Block {
                at,
                packed,
                start,
                unpacked,
            });
            at = at.checked_add(packed as u64)?;
            start = start.checked_add(unpacked as u64)?;
        }
        // All keys are in memory at the same time when the index is made.
        (start <= MAX_UNPACKED).then_some(blocks)
    }

    fn read_records(&self, file: &mut Cursor) -> Result<Option<Vec<Block>>, String> {
        let width = self.width();
        let head = file.bytes(4 * width)?;
        let mut head = Numbers { rest: &head, width };
        let Some([number, _, length, _]) = four(&mut head) else {
            return Ok(None);
        };
        if number.checked_mul(2 * width as u64) != Some(length) || length > MAX_BLOCK as u64 {
            return Ok(None);
        }
        let list = file.bytes(length as usize)?;
        let mut list = Numbers { rest: &list, width };
        let mut blocks = Vec::new();
        let (mut at, mut start) = (file.at, 0);
        while let (Some(packed), Some(unpacked)) = (list.next(), list.next()) {
            blocks.push(Block {
                at,
                packed: packed as usize,
                start,
                unpacked: unpacked as usize,
            });
            let next = (at.checked_add(packed), u64::checked_add(start, unpacked));
            let (Some(next_at), Some(next_start)) = next else {
                return Ok(None);
            };
            (at, start) = (next_at, next_start);
        }
        Ok(Some(blocks))
    }

    fn unpacked(&self, block: &Block) -> Result<Vec<u8>, String> {
        if block.packed > MAX_BLOCK {
            return Err(cannot_unpack(&self.path, "a block is too long"));
        }
        let packed = read_range(&self.path, block.at, block.packed)
            .map_err(|error| cannot_read(&self.path, &error))?;
        let content = unpacked(&packed, block.unpacked.min(MAX_BLOCK))
            .map_err(|error| cannot_unpack(&self.path, &error))?;
        if content.len() != block.unpacked {
            return Err(cannot_unpack(&self.path, "a block has another length"));
        }
        Ok(content)
    }

    /// Every key with the place of its record.
    pub fn keys(&self) -> Result<Vec<(String, Place)>, String> {
        let mut keys = Vec::new();
        let zero = if self.encoding == UTF_16LE { 2 } else { 1 };
        for block in &self.keys {
            let content = self.unpacked(block)?;
            let mut rest = Numbers {
                rest: &content,
                width: self.width(),
            };
            while let Some(start) = rest.next() {
                let length = rest
                    .rest
                    .chunks(zero)
                    .position(|unit| unit.iter().all(|&byte| byte == 0))
                    .map_or(rest.rest.len(), |units| units * zero);
                let key = rest.bytes(length).unwrap_or_default();
                rest.bytes(zero);
                if keys.len() == MAX_NAMES {
                    return Err(cannot_unpack(&self.path, "it has too many keys"));
                }
                keys.push((decode(key, self.encoding), start));
            }
        }
        let mut starts: Vec<u64> = keys.iter().map(|(_, start)| *start).collect();
        let last = self.records.last();
        starts.push(last.map_or(0, |block| block.start + block.unpacked as u64));
        starts.sort_unstable();
        starts.dedup();
        let with_place = keys.into_iter().map(|(key, start)| {
            let next = starts.partition_point(|&other| other <= start);
            let end = starts.get(next).copied().unwrap_or(start);
            // A length that does not fit is too long in any case, and `record` says so.
            let length = u32::try_from(end - start).unwrap_or(u32::MAX);
            (key, Place { start, length })
        });
        Ok(with_place.collect())
    }

    pub fn record(&self, place: Place) -> Result<Vec<u8>, String> {
        if u64::from(place.length) > MAX_PIECE {
            return Err(cannot_unpack(&self.path, "an article is too long"));
        }
        let end = place.start + u64::from(place.length);
        let first = self
            .records
            .partition_point(|block| block.start + block.unpacked as u64 <= place.start);
        let mut record = Vec::new();
        for block in &self.records[first..] {
            if block.start >= end {
                break;
            }
            let content = self.unpacked(block)?;
            let from = place.start.saturating_sub(block.start) as usize;
            let to = ((end - block.start) as usize).min(content.len());
            record.extend(content.get(from..to).unwrap_or_default());
        }
        if record.len() != place.length as usize {
            return Err(cannot_unpack(&self.path, "an article lies behind its end"));
        }
        Ok(record)
    }
}

fn four(numbers: &mut Numbers) -> Option<[u64; 4]> {
    Some([
        numbers.next()?,
        numbers.next()?,
        numbers.next()?,
        numbers.next()?,
    ])
}

fn cannot_unpack(path: &Path, error: &str) -> String {
    format!("cannot unpack {}: {error}", path.display())
}

/// The content of a block.
fn unpacked(block: &[u8], length: usize) -> Result<Vec<u8>, String> {
    let (Some(kind), Some(packed)) = (block.get(..4), block.get(8..)) else {
        return Err("a block is too short".to_string());
    };
    match kind {
        [0, 0, 0, 0] => Ok(packed.to_vec()),
        [1, 0, 0, 0] => {
            lzokay_native::decompress_all_bounded(packed, length).map_err(|error| error.to_string())
        }
        [2, 0, 0, 0] => {
            let mut content = Vec::new();
            // One byte more than there should be, so that the caller sees a wrong length.
            let mut decoder = ZlibDecoder::new(packed).take(length as u64 + 1);
            let result = decoder.read_to_end(&mut content);
            result.map_err(|error| error.to_string())?;
            Ok(content)
        }
        _ => Err("a block is compressed in an unknown way".to_string()),
    }
}

/// Undoes the encryption of the list of key blocks. Its key is the checksum of the list with four fixed
/// bytes, so this is no secret: every program that reads the format does it.
fn decrypt(block: &mut [u8]) {
    let Some((head, content)) = block.split_at_mut_checked(8) else {
        return;
    };
    let mut hash = Ripemd128::new();
    hash.update(&head[4..]);
    hash.update([0x95, 0x36, 0, 0]);
    let key = hash.finalize();
    let mut previous = 0x36;
    for (at, byte) in content.iter_mut().enumerate() {
        let encrypted = *byte;
        *byte = encrypted.rotate_left(4) ^ previous ^ at as u8 ^ key[at % key.len()];
        previous = encrypted;
    }
}

/// The encoding that the head names. Files of pictures and sounds name none and have keys in UTF-16.
fn encoding(attributes: &HashMap<String, String>) -> &'static Encoding {
    let name = attributes.get("Encoding").map(|name| name.trim());
    match name {
        None | Some("") => {
            let is_files = attributes
                .get("")
                .is_some_and(|name| name == "Library_Data");
            if is_files {
                UTF_16LE
            } else {
                UTF_8
            }
        }
        Some(name) if name.eq_ignore_ascii_case("UTF-16") => UTF_16LE,
        // GBK is a part of GB18030.
        Some("GBK" | "GB2312") => encoding_rs::GB18030,
        Some(name) => Encoding::for_label(name.as_bytes()).unwrap_or(UTF_8),
    }
}

/// The attributes of the one element in the head, and its name under an empty key. An attribute can hold
/// HTML with tags that are not escaped, so this is no XML for an ordinary parser.
fn attributes(head: &str) -> HashMap<String, String> {
    let mut attributes = HashMap::new();
    let head = head.trim_start_matches(['\u{FEFF}', '<', ' ']);
    let (name, mut rest) = head.split_once(char::is_whitespace).unwrap_or((head, ""));
    attributes.insert(String::new(), name.to_string());
    while let Some((key, behind)) = rest.split_once("=\"") {
        let Some((value, behind)) = behind.split_once('"') else {
            break;
        };
        let value = value
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&quot;", "\"")
            .replace("&apos;", "'")
            .replace("&amp;", "&");
        attributes.insert(key.trim().to_string(), value);
        rest = behind;
    }
    attributes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_attributes_of_the_head() {
        let head =
            "<Dictionary GeneratedByEngineVersion=\"2.0\" Title=\"a &quot;b&quot; &amp;lt;\" \
                    Description=\"<b>x = y</b>\" StyleSheet=\"1\n<i>\n</i>\n\"/>\r\n\0";
        let found = attributes(head);
        let expected = [
            ("", "Dictionary"),
            ("GeneratedByEngineVersion", "2.0"),
            ("Title", "a \"b\" &lt;"),
            ("Description", "<b>x = y</b>"),
            ("StyleSheet", "1\n<i>\n</i>\n"),
        ];
        let expected = expected.map(|(key, value)| (key.to_string(), value.to_string()));
        assert_eq!(found, HashMap::from(expected));
    }
}
