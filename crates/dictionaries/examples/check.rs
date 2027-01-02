// SPDX-License-Identifier: AGPL-3.0-only

//! Scans a folder with dictionaries into a data folder that has `morph.idx`, and looks words up. Each
//! word can name the reading by its place: `كتاب:1`. Without one it is the reading that the window shows.
//! `cargo run --release -p dictionaries --example check -- DATA FOLDER WORD…`

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

use arabic::morph::Morph;
use arabic::resolve::Word;
use dictionaries::library::Library;

fn main() -> Result<(), String> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let [data, folder, words @ ..] = arguments.as_slice() else {
        return Err("give a data folder, a folder with dictionaries, and words".to_string());
    };
    check(Path::new(data), PathBuf::from(folder), words).map_err(|error| error.to_string())
}

fn check(data: &Path, folder: PathBuf, words: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let mut out = io::stdout().lock();
    let start = Instant::now();
    let library = Library::open(data)?;
    writeln!(out, "opened in {} ms", start.elapsed().as_millis())?;
    let start = Instant::now();
    library.scan(&[folder], &|_| {})?;
    writeln!(out, "scanned in {} ms", start.elapsed().as_millis())?;
    let list = library.list();
    for info in &list {
        let error = info.error.as_deref().unwrap_or_default();
        writeln!(out, "{} {} {} {error}", info.id, info.headwords, info.name)?;
    }
    let morph = Morph::open(&data.join(arabic::morph::FILE_NAME))?;
    let headwords = library.headwords();
    for word in words {
        let (word, reading) = match word.split_once(':') {
            Some((word, reading)) => (word, Some(reading.parse()?)),
            None => (word.as_str(), None),
        };
        let start = Instant::now();
        let word = Word::new(&morph, &headwords, word);
        for (at, reading) in word.analyzed.readings.iter().enumerate() {
            writeln!(
                out,
                "  {at} {} {} {}",
                reading.lemma, reading.pos, reading.gloss
            )?;
        }
        let entries = match reading.or(word.chosen) {
            Some(reading) => library.lookup(&word, reading, true),
            None => library.search(word.target.as_deref().unwrap_or(word.analyzed.token)),
        };
        writeln!(
            out,
            "{}: {} ms",
            word.analyzed.token,
            start.elapsed().as_millis()
        )?;
        for entry in entries {
            let name = list.iter().find(|info| info.id == entry.dictionary);
            let name: String = name
                .map_or("", |info| &info.name)
                .chars()
                .take(20)
                .collect();
            let sign = if entry.matches { '+' } else { '-' };
            let html: String = entry.html.chars().take(300).collect();
            writeln!(
                out,
                "{sign} {name} | {} | {}",
                entry.headword,
                html.replace('\n', " ")
            )?;
        }
    }
    Ok(())
}
