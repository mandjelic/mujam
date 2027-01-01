// SPDX-License-Identifier: GPL-3.0-or-later

//! The reading side of `morph.idx`. The file is mapped and used in place: opening it decodes its two
//! headers and tests the checksums of the three maps, and nothing is parsed or copied for an entry.

use std::io;
use std::path::Path;

use memmap2::Mmap;

use super::format::{
    HEADER_SIZE, H_DASH_ID, H_MAX_PREFIX, H_MAX_SUFFIX, H_N_ENTRIES, H_N_STRINGS, H_N_TCAT,
    H_N_XCAT, H_REC_SIZE, H_SECTIONS, H_VERSION, MAGIC, MAGIC_ALL, OFF_BIG, OFF_LOGP, OFF_SMALL,
    REC_SIZE, SEC_AB, SEC_AC, SEC_BC, SEC_RECORDS, SEC_STR_BYTES, SEC_STR_OFF, SEC_TCAT, VERSION,
};
use crate::container::{self, u64_at};

const OTHER_VERSION: &str =
    "the Arabic database was prepared by another version of Mujam and has to be set up again";
const DAMAGED: &str = "the Arabic database is damaged and has to be set up again";

/// The mapped file.
pub struct Blob(Mmap);

impl Blob {
    pub fn open(path: &Path) -> io::Result<Blob> {
        container::map(path).map(Blob)
    }

    /// Decodes the headers and opens the three maps.
    pub fn index(&self) -> Result<Index<'_>, String> {
        let parts = container::parts(&self.0, MAGIC_ALL, OTHER_VERSION, DAMAGED)?;
        Index::new(parts)
    }
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().expect("four bytes"))
}

/// One line of the prefixes, suffixes or stems.
#[derive(Clone, Copy)]
pub struct Rec<'a>(&'a [u8; REC_SIZE]);

impl Rec<'_> {
    pub fn cat(self) -> u16 {
        u16::from_le_bytes([self.0[0], self.0[1]])
    }

    pub fn small(self, i: usize) -> u8 {
        self.0[OFF_SMALL + i]
    }

    pub fn big(self, i: usize) -> u32 {
        u32_at(self.0, OFF_BIG + 4 * i)
    }

    pub fn logp(self, i: usize) -> f64 {
        let at = OFF_LOGP + 8 * i;
        f64::from_le_bytes(self.0[at..at + 8].try_into().expect("eight bytes"))
    }
}

/// The opened file. Everything in it borrows from the map.
pub struct Index<'a> {
    pub prefix: fst::Map<&'a [u8]>,
    pub suffix: fst::Map<&'a [u8]>,
    pub stem: fst::Map<&'a [u8]>,
    tables: [&'a [u8]; 3],
    /// The bytes per row of the three tables.
    strides: [usize; 3],
    stem_cat_names: &'a [u8],
    records: &'a [u8],
    str_off: &'a [u8],
    str_bytes: &'a [u8],
    /// The number of characters of the longest prefix key and of the longest suffix key.
    pub max_prefix: usize,
    pub max_suffix: usize,
    /// The string id of `-`, the value that says nothing. A prefix or suffix with it leaves the value
    /// of the stem as it is. A `gen` or `num` that is still `-` after that gets the value of `form_gen`
    /// or `form_num` (CAMeL Tools 1.6.0, camel_tools/morphology/utils.py, `merge_features`). The value
    /// for "does not apply" is `na`.
    pub dash: u8,
}

impl<'a> Index<'a> {
    /// The parts are those of `format.rs`: the three maps and the records part.
    fn new([prefix, suffix, stem, dat]: [&'a [u8]; 4]) -> Result<Index<'a>, String> {
        if dat.len() < HEADER_SIZE {
            return Err(DAMAGED.to_string());
        }
        let field = |at: usize| u32_at(dat, at) as usize;
        if &dat[..8] != MAGIC
            || field(H_VERSION) != VERSION as usize
            || field(H_REC_SIZE) != REC_SIZE
        {
            return Err(OTHER_VERSION.to_string());
        }
        let map = |bytes: &'a [u8]| fst::Map::new(bytes).map_err(|_| DAMAGED);
        // A section goes on to the start of the next one, the last one to the end.
        let section = |i: usize| {
            let start = u64_at(dat, H_SECTIONS + 8 * i);
            let end = match i {
                SEC_STR_BYTES => dat.len(),
                _ => u64_at(dat, H_SECTIONS + 8 * (i + 1)),
            };
            dat.get(start..end).ok_or(DAMAGED)
        };
        let index = Index {
            prefix: map(prefix)?,
            suffix: map(suffix)?,
            stem: map(stem)?,
            tables: [section(SEC_AB)?, section(SEC_BC)?, section(SEC_AC)?],
            strides: [H_N_TCAT, H_N_XCAT, H_N_XCAT].map(|columns| field(columns).div_ceil(8)),
            stem_cat_names: section(SEC_TCAT)?,
            records: section(SEC_RECORDS)?,
            str_off: section(SEC_STR_OFF)?,
            str_bytes: section(SEC_STR_BYTES)?,
            max_prefix: field(H_MAX_PREFIX),
            max_suffix: field(H_MAX_SUFFIX),
            dash: field(H_DASH_ID) as u8,
        };
        if index.records.len() != field(H_N_ENTRIES) * REC_SIZE
            || index.str_off.len() != (field(H_N_STRINGS) + 1) * 4
        {
            return Err(DAMAGED.to_string());
        }
        Ok(index)
    }

    /// Tests the checksum that each of the three maps carries. `fst::Map::new` leaves that to its
    /// caller, and reading a map with a wrong byte in it can panic. The rest of the file has no
    /// checksum: a wrong byte there can make an entry wrong, but it causes no panic, and reading all
    /// 10 MB would make every start of the program slower.
    pub fn verify(&self) -> Result<(), String> {
        for map in [&self.prefix, &self.suffix, &self.stem] {
            map.as_fst().verify().map_err(|_| DAMAGED)?;
        }
        Ok(())
    }

    /// The records behind a value of one of the three maps, in the order of the database.
    pub fn entries(&self, value: u64) -> impl Iterator<Item = Rec<'a>> + Clone {
        let (first, count) = ((value >> 8) as usize, (value & 0xff) as usize);
        let records = &self.records[first * REC_SIZE..(first + count) * REC_SIZE];
        records.as_chunks().0.iter().map(Rec)
    }

    pub fn string(&self, id: u32) -> &'a str {
        let at = id as usize * 4;
        if at + 8 > self.str_off.len() {
            return "";
        }
        let start = u32_at(self.str_off, at) as usize;
        let end = u32_at(self.str_off, at + 4) as usize;
        let bytes = self.str_bytes.get(start..end).unwrap_or_default();
        std::str::from_utf8(bytes).unwrap_or_default()
    }

    fn bit(&self, table: usize, row: u16, column: u16) -> bool {
        let (row, column) = (row as usize, column as usize);
        if column / 8 >= self.strides[table] {
            return false;
        }
        let byte = self.tables[table].get(row * self.strides[table] + column / 8);
        byte.is_some_and(|byte| byte >> (column % 8) & 1 == 1)
    }

    /// Whether a prefix of this category can stand before a stem of that one (TABLE AB).
    pub fn ab(&self, prefix_cat: u16, stem_cat: u16) -> bool {
        self.bit(SEC_AB, prefix_cat, stem_cat)
    }

    /// Whether a suffix of this category can follow a stem of that one (TABLE BC).
    pub fn bc(&self, stem_cat: u16, suffix_cat: u16) -> bool {
        self.bit(SEC_BC, stem_cat, suffix_cat)
    }

    /// Whether this prefix and this suffix can stand on one stem (TABLE AC).
    pub fn ac(&self, prefix_cat: u16, suffix_cat: u16) -> bool {
        self.bit(SEC_AC, prefix_cat, suffix_cat)
    }

    pub fn stem_cat_name(&self, cat: u16) -> &'a str {
        let at = cat as usize * 4;
        if at + 4 > self.stem_cat_names.len() {
            return "";
        }
        self.string(u32_at(self.stem_cat_names, at))
    }
}
