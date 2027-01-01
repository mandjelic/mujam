// SPDX-License-Identifier: GPL-3.0-or-later

//! The builder of `morph.idx`. It reads the morphology database, a text file.
//!
//! The order of the sections and the syntax of the lines are those that the reader of the database
//! in CAMeL Tools 1.6.0 enforces (camel_tools/morphology/database.py, `_parse_dbfile`).

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use super::evidence::Evidence;
pub use super::evidence::Matches;
use super::format::{
    BIG, B_BW, B_D3TOK, B_DIAC, B_GLOSS, B_LEX, B_ROOT, HEADER_SIZE, H_DASH_ID, H_MAX_PREFIX,
    H_MAX_SUFFIX, H_N_ENTRIES, H_N_PCAT, H_N_STRINGS, H_N_TCAT, H_N_XCAT, H_REC_SIZE, H_SECTIONS,
    H_VERSION, LOGP, MAGIC, MAGIC_ALL, REC_SIZE, SEC_AB, SEC_AC, SEC_BC, SEC_PCAT, SEC_RECORDS,
    SEC_STR_BYTES, SEC_STR_OFF, SEC_TCAT, SEC_XCAT, SMALL, S_ASP, S_NUM, S_POS, S_VOX, VERSION,
};
use super::overrides::db_mark_order;
use super::{lexgloss, plain_alef, rootinfo};
use crate::container::{join, replace_file};

/// What a build has done.
#[derive(Debug)]
pub struct Report {
    pub counts: Counts,
    /// One line for each correction that fits nothing in the database.
    pub warnings: Vec<String>,
}

#[derive(Debug, PartialEq)]
pub struct Counts {
    pub prefixes: Table,
    pub suffixes: Table,
    pub stems: Table,
    /// The categories of prefixes and stems, of stems and suffixes, and of prefixes and suffixes
    /// that can stand together.
    pub pairs_ab: usize,
    pub pairs_bc: usize,
    pub pairs_ac: usize,
    pub lexemes: usize,
    /// The lexemes that have one or two masked letters in their root.
    pub masked_lexemes: usize,
    /// The number of stem lines that each of the name corrections has changed.
    pub patched_lines: Vec<usize>,
    /// The number of lexemes that got each of the known roots.
    pub overridden_lexemes: Vec<usize>,
}

/// The size of the prefixes, the suffixes or the stems.
#[derive(Debug, PartialEq)]
pub struct Table {
    pub entries: usize,
    /// The number of different match keys.
    pub keys: usize,
}

/// Compiles the database `db` into the file `index`, whose folder is made when it is missing. After
/// an error an older `index` is still there, unchanged.
///
/// The two tables of corrections are parameters, so that a test can give its own. The program gives
/// `LEMMA_PATCHES` and `ROOT_OVERRIDES`.
pub fn build(
    db: &Path,
    index: &Path,
    lemma_patches: &[(&str, &str, &str)],
    root_overrides: &[(&str, &str, &str)],
) -> Result<Report, String> {
    build_with_evidence(db, index, lemma_patches, root_overrides, None).map(|(report, _)| report)
}

/// Use the local dictionaries before the corrections of individual lexemes. Those corrections
/// still take precedence, including where the database itself supplied a wrong radical.
pub fn build_with_evidence(
    db: &Path,
    index: &Path,
    lemma_patches: &[(&str, &str, &str)],
    root_overrides: &[(&str, &str, &str)],
    evidence: Option<&Path>,
) -> Result<(Report, Matches), String> {
    let evidence = evidence.map(Evidence::read).transpose()?;
    let text =
        fs::read_to_string(db).map_err(|error| format!("cannot read {}: {error}", db.display()))?;
    let new_names: Vec<String> = lemma_patches
        .iter()
        .map(|(_, _, corrected)| db_mark_order(corrected))
        .collect();

    let mut database = parse(db, &text)?;
    let patched_lines = correct_names(&mut database.stems, lemma_patches, &new_names);
    let standing_alone = standing_alone(&database.suffixes, &database.bc);
    let mut lexemes = lexemes(&database.stems, &standing_alone);
    let mut matches = Matches::default();
    if let Some(evidence) = evidence {
        for ((name, pos), common) in &mut lexemes {
            evidence.resolve(lemma(name), pos, &mut common.rootinfo, &mut matches);
        }
    }
    let overridden_lexemes = correct_roots(&mut lexemes, root_overrides);
    // An extra plural shares the gloss and root of its lexeme. It must not
    // cast another vote when the compiler chooses them.
    add_khawadim(&mut database.stems);
    let (file, [prefix_keys, suffix_keys, stem_keys]) =
        compile(&database, &lexemes).map_err(|error| format!("{}: {error}", db.display()))?;
    replace_file(index, &file)
        .map_err(|error| format!("cannot write {}: {error}", index.display()))?;

    let mut warnings = Vec::new();
    for ((lex, pos, _), &lines) in lemma_patches.iter().zip(&patched_lines) {
        if lines == 0 {
            warnings.push(format!(
                "a corrected name is not used: no stem line is named {lex} ({pos})"
            ));
        }
    }
    for ((lemma, pos, _), &found) in root_overrides.iter().zip(&overridden_lexemes) {
        if found == 0 {
            warnings.push(format!(
                "a corrected root is not used: no lexeme has the dictionary form {lemma} ({pos})"
            ));
        }
    }
    let table = |entries: &[Entry], keys| Table {
        entries: entries.len(),
        keys,
    };
    let is_masked = |lexeme: &&Common| lexeme.rootinfo.contains('|');
    let counts = Counts {
        prefixes: table(&database.prefixes, prefix_keys),
        suffixes: table(&database.suffixes, suffix_keys),
        stems: table(&database.stems, stem_keys),
        pairs_ab: database.ab.len(),
        pairs_bc: database.bc.len(),
        pairs_ac: database.ac.len(),
        lexemes: lexemes.len(),
        masked_lexemes: lexemes.values().filter(is_masked).count(),
        patched_lines,
        overridden_lexemes,
    };
    Ok((Report { counts, warnings }, matches))
}

/// A prefix, a suffix or a stem: one line of the database with the features that are used. The
/// value of a feature that the line does not have is empty.
#[derive(Clone)]
struct Entry<'a> {
    /// The match key: the spelling that is looked up.
    key: &'a str,
    cat: &'a str,
    small: [&'a str; SMALL.len()],
    big: [&'a str; BIG.len()],
    logp: [f64; LOGP.len()],
    // Only for a stem. `lexfull` is the `lex` as the line has it; the one in `big` has no ending.
    lexfull: &'a str,
    pattern: &'a str,
}

/// CALIMA lists خُدّام as a plural of خادِم but omits خَوادِم. The latter
/// inflects like جَوانِب. Add the stem so ordinary affix and vowel checks
/// also apply to forms such as بالخوادم and خوادمنا.
fn add_khawadim(stems: &mut Vec<Entry<'_>>) {
    if stems.iter().any(|s| s.key == "خوادم") || !stems.iter().any(|s| s.cat == "Ndip") {
        return;
    }
    let Some(mut plural) = stems
        .iter()
        .find(|s| {
            s.key == "خدام" && s.lexfull == "خادِم_1" && s.pos() == "noun" && s.small[S_NUM] == "p"
        })
        .cloned()
    else {
        return;
    };
    plural.key = "خوادم";
    plural.cat = "Ndip";
    plural.big[B_DIAC] = "خَوادِم";
    plural.big[B_D3TOK] = "خَوادِم";
    plural.big[B_BW] = "خَوادِم/NOUN";
    plural.pattern = "1َوا2ِ3";
    stems.push(plural);
}

impl<'a> Entry<'a> {
    /// `features` is `name:value name:value …`. A value can have more colons in it.
    fn new(key: &'a str, cat: &'a str, features: &'a str) -> Result<Entry<'a>, String> {
        let mut entry = Entry {
            key,
            cat,
            small: [""; SMALL.len()],
            big: [""; BIG.len()],
            logp: [-99.0; LOGP.len()],
            lexfull: "",
            pattern: "",
        };
        for feature in features.split(' ').filter(|feature| !feature.is_empty()) {
            let (name, value) = feature
                .split_once(':')
                .ok_or_else(|| format!("the feature \"{feature}\" has no value"))?;
            let place = |names: &[&str]| names.iter().position(|&known| known == name);
            if let Some(i) = place(&SMALL) {
                entry.small[i] = value;
            } else if let Some(i) = place(&BIG) {
                entry.big[i] = value;
            } else if let Some(i) = place(&LOGP) {
                entry.logp[i] = value
                    .parse()
                    .map_err(|_| format!("the value of {name} is no number: \"{value}\""))?;
            } else if name == "pattern" {
                entry.pattern = value;
            }
        }
        Ok(entry)
    }

    /// The line of a prefix or suffix. It must not be trimmed: the key of the empty prefix is empty,
    /// so its line starts with a TAB.
    fn affix(line: &'a str) -> Result<Entry<'a>, String> {
        let [key, cat, features] = fields(line)?;
        Entry::new(key.trim(), cat, features.trim())
    }

    fn stem(line: &'a str) -> Result<Entry<'a>, String> {
        let [key, cat, features] = fields(line.trim())?;
        let mut stem = Entry::new(key, cat, features)?;
        if stem.big[B_LEX].is_empty() {
            return Err("the stem has no lex".to_string());
        }
        stem.set_name(stem.big[B_LEX]);
        Ok(stem)
    }

    fn set_name(&mut self, lexfull: &'a str) {
        self.lexfull = lexfull;
        self.big[B_LEX] = lemma(lexfull);
    }

    fn pos(&self) -> &'a str {
        self.small[S_POS]
    }
}

fn fields(line: &str) -> Result<[&str; 3], String> {
    let fields: Vec<&str> = line.split('\t').collect();
    fields
        .try_into()
        .map_err(|_| "a line of this section has three fields with a TAB between them".to_string())
}

/// The dictionary form in the name of a lexeme: `قال` in `قال-u_1`. CAMeL Tools cuts it off in the same
/// way (camel_tools/morphology/utils.py, `strip_lex`).
pub(super) fn lemma(lexfull: &str) -> &str {
    lexfull.split(['_', '-']).next().unwrap_or_default()
}

/// Two categories that can stand together.
type Pair<'a> = (&'a str, &'a str);

fn pair(line: &str) -> Result<Pair<'_>, String> {
    let names: Vec<&str> = line.split_whitespace().collect();
    match names[..] {
        [left, right] => Ok((left, right)),
        _ => Err("a line of this section has two categories".to_string()),
    }
}

struct Database<'a> {
    prefixes: Vec<Entry<'a>>,
    suffixes: Vec<Entry<'a>>,
    stems: Vec<Entry<'a>>,
    /// Prefix and stem.
    ab: Vec<Pair<'a>>,
    /// Stem and suffix.
    bc: Vec<Pair<'a>>,
    /// Prefix and suffix.
    ac: Vec<Pair<'a>>,
}

/// The lines that begin the sections. All of them have to be there, in this order.
const MARKERS: [&str; 11] = [
    "###DEFINES###",
    "###DEFAULTS###",
    "###ORDER###",
    "###TOKENIZATIONS###",
    "###STEMBACKOFF###",
    "###PREFIXES###",
    "###SUFFIXES###",
    "###STEMS###",
    "###TABLE AB###",
    "###TABLE BC###",
    "###TABLE AC###",
];

struct Section<'a> {
    marker: &'a str,
    /// The lines after the marker with their numbers in the file.
    lines: Vec<(usize, &'a str)>,
}

impl<'a> Section<'a> {
    fn read<T>(
        self,
        db: &Path,
        read_line: impl Fn(&'a str) -> Result<T, String>,
    ) -> Result<Vec<T>, String> {
        let db = db.display();
        if self.lines.is_empty() {
            return Err(format!("{db}: the section {} is empty", self.marker));
        }
        let lines = self.lines.into_iter().map(|(number, line)| {
            read_line(line).map_err(|error| format!("{db}, line {number}: {error}"))
        });
        lines.collect()
    }
}

/// Reads the text of the database. `db` is its file, for the error messages.
fn parse<'a>(db: &Path, text: &'a str) -> Result<Database<'a>, String> {
    let mut sections: Vec<Section> = Vec::new();
    for (line, number) in text.lines().zip(1..) {
        let marker = line.trim();
        // A line with a TAB is an entry, whatever its match key looks like.
        if !marker.starts_with("###") || marker.contains('\t') {
            if let Some(section) = sections.last_mut() {
                section.lines.push((number, line));
            }
            continue;
        }
        let error = match MARKERS.get(sections.len()) {
            Some(&expected) if marker == expected => {
                let lines = Vec::new();
                sections.push(Section { marker, lines });
                continue;
            }
            Some(missing) => format!("{missing} is missing before {marker}"),
            None => format!("there is no section {marker}"),
        };
        return Err(format!("{}, line {number}: {error}", db.display()));
    }
    // The five sections before the prefixes describe the features. Nothing here needs them.
    let [_, _, _, _, _, prefixes, suffixes, stems, ab, bc, ac] =
        sections.try_into().map_err(|found: Vec<Section>| {
            format!("{}: {} is missing", db.display(), MARKERS[found.len()])
        })?;
    Ok(Database {
        prefixes: prefixes.read(db, Entry::affix)?,
        suffixes: suffixes.read(db, Entry::affix)?,
        stems: stems.read(db, Entry::stem)?,
        ab: ab.read(db, pair)?,
        bc: bc.read(db, pair)?,
        ac: ac.read(db, pair)?,
    })
}

/// Gives the stem lines of the wrongly named lexemes their new names, which are already in the mark
/// order of the database. Returns for each patch the number of its lines.
fn correct_names<'a>(
    stems: &mut [Entry<'a>],
    patches: &[(&str, &str, &str)],
    new_names: &'a [String],
) -> Vec<usize> {
    let wrong: Vec<(String, &str)> = patches
        .iter()
        .map(|(lex, pos, _)| (db_mark_order(lex), *pos))
        .collect();
    let mut lines = vec![0; patches.len()];
    for stem in stems {
        let patch = wrong
            .iter()
            .position(|(lex, pos)| *pos == stem.pos() && *lex == db_mark_order(stem.lexfull));
        if let Some(i) = patch {
            stem.set_name(&new_names[i]);
            lines[i] += 1;
        }
    }
    lines
}

/// What all stems of a lexeme have in common beside its name.
struct Common<'a> {
    rootinfo: String,
    gloss: &'a str,
}

/// The lexemes by name and word class. (Over a thousand names stand for lexemes of several classes.)
type Lexemes<'a> = HashMap<(&'a str, &'a str), Common<'a>>;

/// The categories of the stems that can stand without a written ending: those that go together with an
/// empty suffix.
fn standing_alone<'a>(suffixes: &[Entry<'a>], bc: &[Pair<'a>]) -> HashSet<&'a str> {
    let empty: HashSet<&str> = suffixes
        .iter()
        .filter(|suffix| suffix.key.is_empty())
        .map(|suffix| suffix.cat)
        .collect();
    bc.iter()
        .filter(|(_, suffix)| empty.contains(suffix))
        .map(|&(stem, _)| stem)
        .collect()
}

fn lexemes<'a>(stems: &[Entry<'a>], standing_alone: &HashSet<&str>) -> Lexemes<'a> {
    let roots = rootinfo::root_infos(stems.iter().map(|stem| rootinfo::Line {
        lex: stem.lexfull,
        pos: stem.pos(),
        root: stem.big[B_ROOT],
        pattern: stem.pattern,
    }));
    let mut lines: HashMap<(&str, &str), Vec<lexgloss::Line>> = HashMap::new();
    for stem in stems {
        let lexeme = lines.entry((stem.lexfull, stem.pos())).or_default();
        lexeme.push(lexgloss::Line {
            diac: stem.big[B_DIAC],
            asp: stem.small[S_ASP],
            vox: stem.small[S_VOX],
            gloss: stem.big[B_GLOSS],
            stands_alone: standing_alone.contains(stem.cat),
        });
    }
    let common = |(name, pos): (&'a str, &'a str), lines: Vec<lexgloss::Line<'a>>| Common {
        rootinfo: roots.get(name).cloned().unwrap_or_default(),
        gloss: lexgloss::lexgloss(lemma(name), pos, &lines),
    };
    let lines = lines.into_iter();
    lines
        .map(|(key, lines)| (key, common(key, lines)))
        .collect()
}

/// Gives the lexemes with a known root that root. Returns for each override the number of its
/// lexemes.
fn correct_roots(lexemes: &mut Lexemes, overrides: &[(&str, &str, &str)]) -> Vec<usize> {
    let comparable = |lemma: &str| plain_alef(&db_mark_order(lemma));
    let known: Vec<(String, &str, String)> = overrides
        .iter()
        .map(|(lemma, pos, root)| (comparable(lemma), *pos, rootinfo::known_root(root)))
        .collect();
    let mut found = vec![0; overrides.len()];
    for ((name, class), lexeme) in lexemes {
        let form = comparable(lemma(name));
        let known_root = known
            .iter()
            .position(|(lemma, pos, _)| pos == class && *lemma == form);
        if let Some(i) = known_root {
            lexeme.rootinfo.clone_from(&known[i].2);
            found[i] += 1;
        }
    }
    found
}

/// Numbers for strings, in the order in which the strings come up.
#[derive(Default)]
struct Ids<'a> {
    ids: HashMap<&'a str, u32>,
    list: Vec<&'a str>,
}

impl<'a> Ids<'a> {
    fn id(&mut self, s: &'a str) -> u32 {
        *self.ids.entry(s).or_insert_with(|| {
            self.list.push(s);
            self.list.len() as u32 - 1
        })
    }
}

/// The map of one section with the sizes that belong to it.
struct Map {
    fst: Vec<u8>,
    keys: usize,
    /// The number of characters of the longest key.
    longest: usize,
}

/// Writes the records of one section behind `records` and makes the map that leads to them.
/// `lexeme_strings` gives the three strings that a record has beside the features of its line.
fn write_table<'a>(
    entries: &'a [Entry<'a>],
    lexeme_strings: impl Fn(&Entry<'a>) -> [&'a str; 3],
    cats: &mut Ids<'a>,
    strings: &mut Ids<'a>,
    records: &mut Vec<u8>,
) -> Result<Map, String> {
    // This sort is stable: the entries of one key stay in the order of the database, and the order
    // of the analyses depends on it.
    let mut entries: Vec<&Entry> = entries.iter().collect();
    entries.sort_by_key(|entry| entry.key);
    let mut fst = fst::MapBuilder::memory();
    let (mut keys, mut longest) = (0, 0);
    for same_key in entries.chunk_by(|one, other| one.key == other.key) {
        let (key, count) = (same_key[0].key, same_key.len());
        if count > 255 {
            return Err(format!(
                "the key {key} has {count} lines, but there is room for 255"
            ));
        }
        let first = records.len() / REC_SIZE;
        fst.insert(key, (first << 8 | count) as u64)
            .map_err(|error| error.to_string())?;
        keys += 1;
        longest = longest.max(key.chars().count());
        for entry in same_key {
            let cat = u16::try_from(cats.id(entry.cat));
            let cat = cat.map_err(|_| "there are more than 65536 categories")?;
            records.extend(cat.to_le_bytes());
            for value in entry.small {
                let id = u8::try_from(strings.id(value));
                records.push(id.map_err(|_| "the one-byte features have more than 256 values")?);
            }
            for value in entry.big.into_iter().chain(lexeme_strings(entry)) {
                records.extend(strings.id(value).to_le_bytes());
            }
            for value in entry.logp {
                records.extend(value.to_le_bytes());
            }
        }
    }
    let fst = fst.into_inner().map_err(|error| error.to_string())?;
    Ok(Map { fst, keys, longest })
}

/// The pairs of one table as category numbers.
fn numbered<'a>(pairs: &[Pair<'a>], left: &mut Ids<'a>, right: &mut Ids<'a>) -> Vec<(u32, u32)> {
    pairs
        .iter()
        .map(|(l, r)| (left.id(l), right.id(r)))
        .collect()
}

/// A table of bits: a row for each category on the left, a column for each one on the right.
fn bits(pairs: &[(u32, u32)], rows: usize, columns: usize) -> Vec<u8> {
    let stride = columns.div_ceil(8);
    let mut bits = vec![0; rows * stride];
    for &(row, column) in pairs {
        bits[row as usize * stride + column as usize / 8] |= 1 << (column % 8);
    }
    bits
}

/// The whole content of `morph.idx`, and the number of keys of prefixes, suffixes and stems.
fn compile<'a>(
    database: &'a Database<'a>,
    lexemes: &'a Lexemes<'a>,
) -> Result<(Vec<u8>, [usize; 3]), String> {
    let mut strings = Ids::default();
    strings.id("");
    let dash = strings.id("-");
    // The values of the one-byte features come first, because their ids have to be small.
    let affixes = database.prefixes.iter().chain(&database.suffixes);
    for entry in affixes.chain(&database.stems) {
        for value in entry.small {
            strings.id(value);
        }
    }

    let mut records = Vec::new();
    let mut table = |entries, lexeme_strings: &dyn Fn(&Entry<'a>) -> [&'a str; 3]| {
        let mut cats = Ids::default();
        let map = write_table(
            entries,
            lexeme_strings,
            &mut cats,
            &mut strings,
            &mut records,
        )?;
        Ok::<_, String>((map, cats))
    };
    let (prefixes, mut prefix_cats) = table(&database.prefixes, &|_| [""; 3])?;
    let (suffixes, mut suffix_cats) = table(&database.suffixes, &|_| [""; 3])?;
    let (stems, mut stem_cats) = table(&database.stems, &|stem| {
        let common = &lexemes[&(stem.lexfull, stem.pos())];
        [stem.lexfull, &common.rootinfo, common.gloss]
    })?;
    let entries = records.len() / REC_SIZE;

    let ab = numbered(&database.ab, &mut prefix_cats, &mut stem_cats);
    let bc = numbered(&database.bc, &mut stem_cats, &mut suffix_cats);
    let ac = numbered(&database.ac, &mut prefix_cats, &mut suffix_cats);
    // A pair can name a category that no line has, so only now all categories are known.
    let cats = [prefix_cats.list, stem_cats.list, suffix_cats.list];
    let [n_prefix, n_stem, n_suffix] = [cats[0].len(), cats[1].len(), cats[2].len()];
    let cat_names = cats.map(|names| {
        let ids = names
            .into_iter()
            .flat_map(|name| strings.id(name).to_le_bytes());
        ids.collect::<Vec<u8>>()
    });
    let (mut offsets, mut bytes) = (vec![0; 4], Vec::new());
    for string in &strings.list {
        bytes.extend(string.as_bytes());
        let end = u32::try_from(bytes.len()).map_err(|_| "the strings have more than 4 GB")?;
        offsets.extend(end.to_le_bytes());
    }

    let mut dat = vec![0; HEADER_SIZE];
    dat[..8].copy_from_slice(MAGIC);
    for (at, value) in [
        (H_VERSION, VERSION),
        (H_REC_SIZE, REC_SIZE as u32),
        (H_N_ENTRIES, entries as u32),
        (H_N_PCAT, n_prefix as u32),
        (H_N_TCAT, n_stem as u32),
        (H_N_XCAT, n_suffix as u32),
        (H_MAX_PREFIX, prefixes.longest as u32),
        (H_MAX_SUFFIX, suffixes.longest as u32),
        (H_N_STRINGS, strings.list.len() as u32),
        (H_DASH_ID, dash),
    ] {
        dat[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }
    let [prefix_names, stem_names, suffix_names] = cat_names;
    for (section, content) in [
        (SEC_AB, bits(&ab, n_prefix, n_stem)),
        (SEC_BC, bits(&bc, n_stem, n_suffix)),
        (SEC_AC, bits(&ac, n_prefix, n_suffix)),
        (SEC_PCAT, prefix_names),
        (SEC_TCAT, stem_names),
        (SEC_XCAT, suffix_names),
        (SEC_RECORDS, records),
        (SEC_STR_OFF, offsets),
        (SEC_STR_BYTES, bytes),
    ] {
        let at = H_SECTIONS + 8 * section;
        let offset = dat.len() as u64;
        dat[at..at + 8].copy_from_slice(&offset.to_le_bytes());
        dat.extend(content);
    }

    let keys = [prefixes.keys, suffixes.keys, stems.keys];
    let parts = [prefixes.fst, suffixes.fst, stems.fst, dat];
    Ok((join(MAGIC_ALL, &parts), keys))
}
