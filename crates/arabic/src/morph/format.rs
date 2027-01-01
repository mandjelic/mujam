// SPDX-License-Identifier: GPL-3.0-or-later

//! The layout of `morph.idx`, shared by the builder and the reader. All integers are little-endian,
//! and they can stand at any offset.
//!
//! ```text
//! morph.idx = MAGIC_ALL | 4 * u64: the lengths of the four parts
//!           | prefix.fst | suffix.fst | stem.fst | records part
//!             (each part is filled up to a multiple of 8 bytes)
//! records part = header (HEADER_SIZE bytes) | AB bits | BC bits | AC bits
//!              | category names: 3 arrays of u32 string ids | records
//!              | string offsets: (number of strings + 1) * u32 | string bytes
//! record = category: u16 | SMALL.len() * u8 string id | (BIG.len() + 3) * u32 string id
//!        | LOGP.len() * f64
//! ```
//!
//! The three maps lead from a match key (a spelling without vowel marks, with `ا` for every kind of
//! alef, `ي` for `ى` and `ه` for `ة`) to `(first record << 8) | number of records`: the records of
//! one key stand next to each other, in the order of the database. String id 0 is the empty string,
//! which also means that the line does not have the feature.

/// The start of the whole file.
pub const MAGIC_ALL: &[u8; 8] = b"MUJMALL1";
/// The start of the records part.
pub const MAGIC: &[u8; 8] = b"MUJMREC1";
/// To be raised whenever the builder writes something else for the same database: with another
/// layout, another rule for the root or the gloss, or another table of corrections. The reader
/// refuses a file with any other number.
pub const VERSION: u32 = 4;
pub const HEADER_SIZE: usize = 128;

/// Features with few different values. A record holds them as one byte each, so their string ids
/// have to be below 256.
pub const SMALL: [&str; 18] = [
    "pos", "prc3", "prc2", "prc1", "prc0", "enc0", "per", "asp", "vox", "mod", "gen", "num", "stt",
    "cas", "form_gen", "form_num", "rat", "source",
];
/// Features with any number of values.
pub const BIG: [&str; 6] = ["diac", "lex", "root", "gloss", "bw", "d3tok"];
/// Logarithms (base 10) of the probabilities of a stem line; -99 when the line has none.
pub const LOGP: [&str; 3] = ["pos_logprob", "lex_logprob", "pos_lex_logprob"];

// The places of single features in the three lists above.
pub const S_POS: usize = 0;
// The parts that are put in front of a word, from the outside inwards: the question particle, a
// conjunction, a preposition or a particle of one letter, the article. Then the pronoun at its end.
pub const S_PRC3: usize = 1;
pub const S_PRC2: usize = 2;
pub const S_PRC1: usize = 3;
pub const S_PRC0: usize = 4;
pub const S_ENC0: usize = 5;
pub const S_PER: usize = 6;
pub const S_ASP: usize = 7;
pub const S_VOX: usize = 8;
pub const S_GEN: usize = 10;
pub const S_NUM: usize = 11;
pub const S_FORM_GEN: usize = 14;
pub const S_FORM_NUM: usize = 15;
pub const S_SOURCE: usize = 17;
pub const B_DIAC: usize = 0;
/// The `lex` without its ending: `قال` for `قال-u_1`.
pub const B_LEX: usize = 1;
pub const B_ROOT: usize = 2;
pub const B_GLOSS: usize = 3;
pub const B_BW: usize = 4;
pub const B_D3TOK: usize = 5;
pub const L_POS: usize = 0;
pub const L_LEX: usize = 1;
pub const L_POS_LEX: usize = 2;

// Three strings that the builder adds behind those of BIG. A prefix or suffix has none of them.
/// The `lex` with its ending, after the corrections. With the word class it names one lexeme.
pub const B_LEXFULL: usize = BIG.len();
/// From what the root of the lexeme is rebuilt (`rootinfo.rs`).
pub const B_ROOTINFO: usize = BIG.len() + 1;
/// The gloss of the dictionary form (`lexgloss.rs`).
pub const B_LEXGLOSS: usize = BIG.len() + 2;

// Where the parts of a record begin. With all of them a record has 80 bytes.
pub const OFF_SMALL: usize = 2;
pub const OFF_BIG: usize = OFF_SMALL + SMALL.len();
pub const OFF_LOGP: usize = OFF_BIG + 4 * (BIG.len() + 3);
pub const REC_SIZE: usize = OFF_LOGP + 8 * LOGP.len();

// Where the fields of the header begin. The magic comes first; the fields up to H_SECTIONS are u32.
pub const H_VERSION: usize = 8;
pub const H_REC_SIZE: usize = 12;
pub const H_N_ENTRIES: usize = 16;
pub const H_N_PCAT: usize = 20;
pub const H_N_TCAT: usize = 24;
pub const H_N_XCAT: usize = 28;
pub const H_MAX_PREFIX: usize = 32;
pub const H_MAX_SUFFIX: usize = 36;
pub const H_N_STRINGS: usize = 40;
pub const H_DASH_ID: usize = 44;
/// The offsets (u64) of the nine sections behind the header, in this order.
pub const H_SECTIONS: usize = 48;
pub const SEC_AB: usize = 0;
pub const SEC_BC: usize = 1;
pub const SEC_AC: usize = 2;
pub const SEC_PCAT: usize = 3;
pub const SEC_TCAT: usize = 4;
pub const SEC_XCAT: usize = 5;
pub const SEC_RECORDS: usize = 6;
pub const SEC_STR_OFF: usize = 7;
pub const SEC_STR_BYTES: usize = 8;
