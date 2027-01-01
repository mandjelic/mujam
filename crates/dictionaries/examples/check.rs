// SPDX-License-Identifier: AGPL-3.0-only

//! Reads every dictionary in a folder and says what is in it:
//! `cargo run --release -p dictionaries --example check -- FOLDER`

use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Instant;

use dictionaries::dsl::Dsl;
use dictionaries::mdict::Mdict;
use dictionaries::reader::{Article, Reader};
use dictionaries::stardict::StarDict;

fn files(folder: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            files(&path, found);
        } else {
            found.push(path);
        }
    }
}

fn open(path: &Path) -> Option<Result<Box<dyn Reader>, String>> {
    let name = path.to_string_lossy();
    if name.ends_with(".ifo") {
        Some(StarDict::open(path).map(|reader| Box::new(reader) as Box<dyn Reader>))
    } else if name.ends_with(".dsl") || name.ends_with(".dsl.dz") {
        Some(Dsl::open(path).map(|reader| Box::new(reader) as Box<dyn Reader>))
    } else if name.ends_with(".mdx") {
        Some(Mdict::open(path).map(|reader| Box::new(reader) as Box<dyn Reader>))
    } else {
        None
    }
}

fn main() {
    let mut paths = Vec::new();
    let mut out = std::io::stdout();
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    files(Path::new(&arguments[0]), &mut paths);
    paths.sort();
    for path in paths {
        let Some(reader) = open(&path) else { continue };
        let start = Instant::now();
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let line = reader.and_then(|reader| {
            let mut keys = Vec::new();
            reader.headwords(&mut |word, place| keys.push((word.to_string(), place)))?;
            let different: HashSet<&str> = keys.iter().map(|(word, _)| word.as_str()).collect();
            let time = start.elapsed().as_millis();
            let mut line = format!(
                "{} / {} different, {time} ms, {}",
                keys.len(),
                different.len(),
                reader.name()
            );
            let (mut links, mut errors) = (0, 0);
            for (word, place) in keys.iter().step_by(1 + keys.len() / 300) {
                match reader.article(*place, word) {
                    Ok(Article::Link(_)) => links += 1,
                    Ok(Article::Html(_)) => {}
                    Err(_) => errors += 1,
                }
            }
            line += &format!("; of 300: {links} links, {errors} errors");
            for wanted in &arguments[1..] {
                for (word, place) in keys.iter().filter(|(word, _)| word == wanted) {
                    line += &format!("\n    {:?}", reader.article(*place, word));
                }
            }
            Ok(line)
        });
        let _ = writeln!(
            out,
            "{name}: {}",
            line.unwrap_or_else(|error| format!("ERROR {error}"))
        );
    }
}
