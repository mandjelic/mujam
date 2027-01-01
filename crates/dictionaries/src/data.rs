// SPDX-License-Identifier: AGPL-3.0-only

//! Files that hold the articles of a dictionary, and reading a piece out of their middle.
//!
//! StarDict and DSL files are often compressed with dictzip. Such a file is an ordinary gzip file, but it
//! was compressed in chunks that can be read one by one, and its header says how long each chunk is. So no
//! unpacked copy has to lie anywhere (`man 1 dictzip`, "DICTZIP FORMAT").

use std::borrow::Cow;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use flate2::read::{DeflateDecoder, MultiGzDecoder};

/// More than this is not unpacked into memory. A small file can hold so much of the same letter that the
/// whole program would end.
pub const MAX_UNPACKED: u64 = 1 << 30;
/// An article or a file of a dictionary may not be longer than this.
pub const MAX_PIECE: u64 = 1 << 28;

/// The HTML of all articles that a dictionary has for a word may not be longer than this. A short article can
/// become long when its markup stands for more than itself, and the window could not show so much anyway. The
/// longest known article has about 100 kilobytes.
pub const MAX_HTML: usize = 1 << 23;

/// The articles of a dictionary.
pub struct Data {
    path: PathBuf,
    kind: Kind,
}

enum Kind {
    Plain {
        length: u64,
    },
    Dictzip(Chunks),
    /// Compressed, but without chunks. It can only be read from its start, so it is kept unpacked.
    Unpacked(Vec<u8>),
}

struct Chunks {
    /// The number of bytes that each chunk has when it is unpacked. Only the last one has fewer.
    unpacked: u64,
    /// Where the chunks begin in the file, and behind them where the last one ends.
    starts: Vec<u64>,
}

impl Data {
    /// Opens a file. Whether it is compressed is seen from its first bytes, not from its name.
    pub fn open(path: &Path) -> Result<Data, String> {
        let kind = Data::kind(path).map_err(|error| cannot_read(path, &error))?;
        Ok(Data {
            path: path.to_path_buf(),
            kind,
        })
    }

    fn kind(path: &Path) -> io::Result<Kind> {
        let mut file = File::open(path)?;
        let mut start = [0; 2];
        let is_gzip = file.read_exact(&mut start).is_ok() && start == [0x1F, 0x8B];
        if !is_gzip {
            let length = file.metadata()?.len();
            return Ok(Kind::Plain { length });
        }
        file.seek(SeekFrom::Start(0))?;
        if let Some(chunks) = Chunks::read(&mut io::BufReader::new(&file))? {
            return Ok(Kind::Dictzip(chunks));
        }
        Ok(Kind::Unpacked(read_all(path)?))
    }

    /// The bytes that begin at this place of the unpacked file.
    pub fn read(&self, start: u64, length: usize) -> Result<Vec<u8>, String> {
        let bytes = match &self.kind {
            _ if length as u64 > MAX_PIECE => Err(too_long()),
            Kind::Plain { length: whole } => {
                let end = start.checked_add(length as u64);
                if end.is_some_and(|end| end <= *whole) {
                    read_range(&self.path, start, length)
                } else {
                    Err(outside())
                }
            }
            Kind::Dictzip(chunks) => chunks.range(&self.path, start, length),
            Kind::Unpacked(bytes) => {
                let bytes = bytes.get(start as usize..);
                let bytes = bytes.and_then(|bytes| bytes.get(..length));
                bytes.map(<[u8]>::to_vec).ok_or_else(outside)
            }
        };
        bytes.map_err(|error| cannot_read(&self.path, &error))
    }

    /// The first bytes of the unpacked file, `length` at most.
    pub fn start(&self, length: usize) -> Result<Vec<u8>, String> {
        let bytes = match &self.kind {
            Kind::Unpacked(bytes) => Ok(bytes[..length.min(bytes.len())].to_vec()),
            _ => File::open(&self.path).and_then(|mut file| {
                let mut bytes = Vec::new();
                if matches!(self.kind, Kind::Plain { .. }) {
                    file.take(length as u64).read_to_end(&mut bytes)?;
                } else {
                    let unpacked = MultiGzDecoder::new(&mut file);
                    unpacked.take(length as u64).read_to_end(&mut bytes)?;
                }
                Ok(bytes)
            }),
        };
        bytes.map_err(|error| cannot_read(&self.path, &error))
    }

    /// The whole unpacked file.
    pub fn all(&self) -> Result<Cow<'_, [u8]>, String> {
        match &self.kind {
            Kind::Unpacked(bytes) => Ok(Cow::Borrowed(bytes)),
            _ => read_all(&self.path)
                .map(Cow::Owned)
                .map_err(|error| cannot_read(&self.path, &error)),
        }
    }
}

pub fn cannot_read(path: &Path, error: &io::Error) -> String {
    format!("cannot read {}: {error}", path.display())
}

fn outside() -> io::Error {
    io::Error::new(
        io::ErrorKind::UnexpectedEof,
        "an article lies behind its end",
    )
}

fn too_long() -> io::Error {
    io::Error::new(io::ErrorKind::FileTooLarge, "it is too long")
}

/// Reads to the end, which must not be further than `limit` bytes away.
pub fn read_up_to(limit: u64, file: impl Read) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(too_long());
    }
    Ok(bytes)
}

/// A piece of a file as it is.
pub fn read_range(path: &Path, start: u64, length: usize) -> io::Result<Vec<u8>> {
    let mut file = File::open(path)?;
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = Vec::new();
    // No memory is reserved for a length that a damaged file can have wrong.
    file.take(length as u64).read_to_end(&mut bytes)?;
    if bytes.len() < length {
        return Err(outside());
    }
    Ok(bytes)
}

/// A whole file, unpacked when it is compressed with gzip.
pub fn read_all(path: &Path) -> io::Result<Vec<u8>> {
    let bytes = read_up_to(MAX_UNPACKED, File::open(path)?)?;
    if !bytes.starts_with(&[0x1F, 0x8B]) {
        return Ok(bytes);
    }
    read_up_to(MAX_UNPACKED, MultiGzDecoder::new(&bytes[..]))
}

impl Chunks {
    /// Reads the header of a gzip file. `None` when it has no table of chunks.
    fn read(file: &mut impl Read) -> io::Result<Option<Chunks>> {
        let mut header = [0; 10];
        file.read_exact(&mut header)?;
        let flags = header[3];
        // FEXTRA: a field with the table stands behind the header.
        if flags & 4 == 0 {
            return Ok(None);
        }
        let extra_length = u64::from(u16(file)?);
        let mut extra = Vec::new();
        file.take(extra_length).read_to_end(&mut extra)?;
        let Some((unpacked, sizes)) = table(&extra) else {
            return Ok(None);
        };
        let mut start = 12 + extra_length;
        // FNAME and FCOMMENT: two texts that end with a zero.
        for flag in [8, 16] {
            if flags & flag != 0 {
                let mut byte = [1];
                while byte != [0] {
                    file.read_exact(&mut byte)?;
                    start += 1;
                }
            }
        }
        // FHCRC: a checksum of the header.
        if flags & 2 != 0 {
            start += 2;
        }
        let mut starts = vec![start];
        for size in sizes {
            start += u64::from(size);
            starts.push(start);
        }
        Ok(Some(Chunks { unpacked, starts }))
    }

    fn range(&self, path: &Path, start: u64, length: usize) -> io::Result<Vec<u8>> {
        if length == 0 {
            return Ok(Vec::new());
        }
        let first = start / self.unpacked;
        let last = start.checked_add(length as u64 - 1).ok_or_else(outside)? / self.unpacked;
        if last >= self.starts.len() as u64 - 1 {
            return Err(outside());
        }
        let mut file = File::open(path)?;
        file.seek(SeekFrom::Start(self.starts[first as usize]))?;
        let mut unpacked = Vec::new();
        for chunk in first as usize..=last as usize {
            let size = self.starts[chunk + 1] - self.starts[chunk];
            let mut packed = Vec::new();
            (&mut file).take(size).read_to_end(&mut packed)?;
            // A chunk does not end the compressed data, so the end of the input is no error here.
            let mut decoder = DeflateDecoder::new(&packed[..]).take(self.unpacked);
            let before = unpacked.len();
            let result = decoder.read_to_end(&mut unpacked);
            let is_full = (unpacked.len() - before) as u64 == self.unpacked;
            let is_last = chunk + 2 == self.starts.len();
            if !is_full && !is_last {
                return Err(result.err().unwrap_or_else(outside));
            }
        }
        let skipped = (start - first * self.unpacked) as usize;
        let piece = unpacked.get(skipped..skipped + length);
        piece.map(<[u8]>::to_vec).ok_or_else(outside)
    }
}

/// The length of a chunk and the packed sizes of all, out of the extra field of a gzip header. The field
/// can have several parts; that of dictzip is named `RA`.
fn table(mut extra: &[u8]) -> Option<(u64, Vec<u16>)> {
    while let [name_1, name_2, low, high, rest @ ..] = extra {
        let length = usize::from(u16::from_le_bytes([*low, *high]));
        let (part, behind) = rest.split_at_checked(length)?;
        if [*name_1, *name_2] == *b"RA" {
            let mut numbers = part
                .as_chunks()
                .0
                .iter()
                .map(|pair| u16::from_le_bytes(*pair));
            let (version, unpacked, count) = (numbers.next()?, numbers.next()?, numbers.next()?);
            let sizes: Vec<u16> = numbers.take(usize::from(count)).collect();
            let is_known = version == 1 && unpacked > 0 && sizes.len() == usize::from(count);
            return is_known.then_some((u64::from(unpacked), sizes));
        }
        extra = behind;
    }
    None
}

fn u16(file: &mut impl Read) -> io::Result<u16> {
    let mut bytes = [0; 2];
    file.read_exact(&mut bytes)?;
    Ok(u16::from_le_bytes(bytes))
}

#[cfg(test)]
pub(crate) mod tests {
    use std::io::Write;

    use flate2::write::GzEncoder;
    use flate2::{Compress, Compression, FlushCompress};

    use super::*;

    /// Compresses a text as dictzip does, in chunks of `unpacked` bytes.
    pub fn dictzip(content: &[u8], unpacked: u16) -> Vec<u8> {
        let mut packer = Compress::new(Compression::best(), false);
        let mut body = Vec::new();
        let mut sizes = Vec::new();
        for chunk in content.chunks(usize::from(unpacked)) {
            let mut packed = Vec::with_capacity(2 * chunk.len() + 100);
            packer
                .compress_vec(chunk, &mut packed, FlushCompress::Full)
                .unwrap();
            sizes.push(packed.len() as u16);
            body.extend(packed);
        }
        let mut table = Vec::new();
        for number in [1, unpacked, sizes.len() as u16].iter().chain(&sizes) {
            table.extend(number.to_le_bytes());
        }
        let mut file = vec![0x1F, 0x8B, 8, 4 | 8, 0, 0, 0, 0, 2, 3];
        file.extend((table.len() as u16 + 4).to_le_bytes());
        file.extend(b"RA");
        file.extend((table.len() as u16).to_le_bytes());
        file.extend(table);
        file.extend(b"name\0");
        file.extend(body);
        // The end of the compressed data, its checksum and its length.
        file.extend([3, 0, 0, 0, 0, 0]);
        file.extend((content.len() as u32).to_le_bytes());
        file
    }

    fn written(content: &[u8]) -> tempfile::NamedTempFile {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        file.write_all(content).unwrap();
        file
    }

    #[test]
    fn every_piece_is_the_same_however_the_file_is_packed() {
        let content: Vec<u8> = (0..1000_u32).flat_map(|n| (n * n).to_le_bytes()).collect();
        let mut gzip = GzEncoder::new(Vec::new(), Compression::fast());
        gzip.write_all(&content).unwrap();
        for file in [
            content.clone(),
            dictzip(&content, 300),
            gzip.finish().unwrap(),
        ] {
            let file = written(&file);
            let data = Data::open(file.path()).unwrap();
            for (start, length) in [
                (0, 10),
                (299, 2),
                (150, 1000),
                (3990, 10),
                (600, 300),
                (7, 0),
            ] {
                let expected = &content[start..start + length];
                assert_eq!(data.read(start as u64, length).unwrap(), expected);
            }
            for (start, length) in [(3990, 11), (4001, 1), (u64::MAX, 2), (0, usize::MAX)] {
                assert!(data.read(start, length).is_err(), "{start} {length}");
            }
        }
    }

    #[test]
    fn what_is_too_long_is_an_error() {
        assert_eq!(read_up_to(3, &b"abc"[..]).unwrap(), b"abc");
        assert!(read_up_to(2, &b"abc"[..]).is_err());
    }

    #[test]
    fn a_damaged_chunk_is_an_error() {
        let content = b"some text ".repeat(100);
        let mut file = dictzip(&content, 300);
        let middle = file.len() - 40;
        file.truncate(middle);
        let file = written(&file);
        let data = Data::open(file.path()).unwrap();
        assert_eq!(data.read(0, 300).unwrap(), &content[..300]);
        assert!(data.read(900, 100).is_err());
    }

    #[test]
    fn a_place_behind_the_last_number_is_an_error() {
        let file = written(&dictzip(b"abc", 1));
        let data = Data::open(file.path()).unwrap();
        assert_eq!(data.read(2, 1).unwrap(), b"c");
        assert!(data.read(u64::MAX, 1).is_err());
    }
}
