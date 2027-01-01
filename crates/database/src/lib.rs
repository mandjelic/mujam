// SPDX-License-Identifier: AGPL-3.0-only

//! Puts the Arabic morphology database into the data folder of the program. It is GPL-2.0-only and may not
//! be distributed together with the program, so each user downloads it from its makers, CAMeL Lab.
//!
//! In the data folder:
//!
//! - `morph.idx` is what the program works with (`arabic::morph`).
//! - `src/morphology.db` is the database, and `src/LICENSE` its licence. It stays there because a later
//!   version of the program can need to compile it again.

use std::fmt::Display;
use std::fs::File;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use arabic::container::replace_file;
use arabic::morph::build::build;
use arabic::morph::overrides::{LEMMA_PATCHES, ROOT_OVERRIDES};
use arabic::morph::{Morph, FILE_NAME};
use serde::Serialize;
use sha2::{Digest, Sha256};
use ureq::tls::{RootCerts, TlsConfig};
use ureq::Agent;
use zip::ZipArchive;

/// A file to download.
struct Source<'a> {
    url: &'a str,
    size: usize,
    sha256: &'a str,
}

const DATABASE: Source = Source {
    url: "https://github.com/CAMeL-Lab/camel-tools-data/releases/download/2022.03.21/morphology_db_calima-msa-r13-0.4.0.zip",
    size: 40_488_532,
    sha256: "fe6531250c5529307627cc63ed56447cbb9968020d6ea3ab867e6ad9af94c738",
};

/// The file is fetched in parts of this size. Each has to arrive in `PART_TIME`, so that a lost connection
/// is noticed, and only the part is fetched again then.
const PART: usize = 2 << 20;
const PART_TIME: Duration = Duration::from_secs(120);
/// The seconds to wait before a part is fetched again. A computer that changes its network has none for some
/// seconds.
const PAUSES: [u32; 5] = [1, 2, 5, 10, 20];
/// Nobody should wait so long for the message that there is no connection at all.
const PAUSES_AT_START: usize = 2;

/// What `install` is doing.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(tag = "step", rename_all = "lowercase")]
pub enum Progress {
    /// The numbers are bytes.
    Download { done: usize, total: usize },
    /// This takes some seconds.
    Compile,
}

/// Opens the compiled database. The error says what is wrong; `install` is the answer to every one.
pub fn open(data: &Path) -> Result<Morph, String> {
    Morph::open(&data.join(FILE_NAME))
}

/// Makes what `open` needs. The database is downloaded only when it is not in the folder yet or is damaged
/// there. After an error everything is as it was, and the next try begins again.
pub fn install(data: &Path, progress: &dyn Fn(Progress)) -> Result<(), String> {
    install_with(data, progress, || fetch(progress))
}

/// The same with a function that downloads the archive.
fn install_with(
    data: &Path,
    progress: &dyn Fn(Progress),
    fetch: impl FnOnce() -> Result<Vec<u8>, String>,
) -> Result<(), String> {
    let mut before = None;
    if database(data).is_file() {
        progress(Progress::Compile);
        match compile(data) {
            Ok(()) => return Ok(()),
            Err(error) => before = Some(error),
        }
    }
    let archive = fetch().map_err(|error| match before {
        // Perhaps nothing was wrong with the database, and the disk is full.
        Some(before) => format!("{error}. The one that is there cannot be used: {before}"),
        None => error,
    })?;
    unpack(data, &archive)?;
    progress(Progress::Compile);
    compile(data)
}

fn fetch(progress: &dyn Fn(Progress)) -> Result<Vec<u8>, String> {
    let tls = TlsConfig::builder().root_certs(RootCerts::PlatformVerifier);
    let config = Agent::config_builder()
        .tls_config(tls.build())
        .timeout_global(Some(PART_TIME))
        .user_agent("mujam");
    let second = Duration::from_secs(1);
    download(&config.build().into(), &DATABASE, second, progress)
}

/// The same with an archive that the user has downloaded, for a computer without internet.
pub fn install_archive(
    data: &Path,
    archive: &Path,
    progress: &dyn Fn(Progress),
) -> Result<(), String> {
    let cannot_read = |error| format!("cannot read {}: {error}", archive.display());
    let mut content = Vec::new();
    // One byte more shows that a file is too long, without reading all of it.
    let limit = DATABASE.size as u64 + 1;
    let file = File::open(archive).map_err(cannot_read)?;
    file.take(limit)
        .read_to_end(&mut content)
        .map_err(cannot_read)?;
    check(&content, &DATABASE).map_err(|_| {
        format!(
            "{} is not the file from {}",
            archive.display(),
            DATABASE.url
        )
    })?;
    unpack(data, &content)?;
    progress(Progress::Compile);
    compile(data)
}

fn database(data: &Path) -> PathBuf {
    data.join("src").join("morphology.db")
}

/// Fetches all parts. `second` is the unit of the pauses.
fn download(
    agent: &Agent,
    source: &Source,
    second: Duration,
    progress: &dyn Fn(Progress),
) -> Result<Vec<u8>, String> {
    let mut content = Vec::with_capacity(source.size);
    let mut failed = 0;
    while content.len() < source.size {
        let total = source.size;
        let start = content.len();
        progress(Progress::Download { done: start, total });
        if let Err(error) = part(agent, source, &mut content) {
            content.truncate(start);
            let allowed = if start == 0 {
                PAUSES_AT_START
            } else {
                PAUSES.len()
            };
            let Some(pause) = PAUSES[..allowed].get(failed) else {
                return Err(format!("cannot download the Arabic database: {error}"));
            };
            thread::sleep(second * *pause);
            failed += 1;
        } else {
            failed = 0;
        }
    }
    check(&content, source)?;
    Ok(content)
}

/// Appends the next part.
fn part(
    agent: &Agent,
    source: &Source,
    content: &mut Vec<u8>,
) -> Result<(), Box<dyn std::error::Error>> {
    let start = content.len();
    let end = (start + PART).min(source.size);
    let request = agent.get(source.url);
    let range = format!("bytes={start}-{}", end - 1);
    let response = request.header("Range", range).call()?;
    // A server that does not know parts sends the file from its start.
    if response.status() != 206 && start > 0 {
        return Err("the server sends only whole files".into());
    }
    let expected = end - start;
    let body = response.into_body().into_reader();
    let read = body.take(expected as u64).read_to_end(content)?;
    if read < expected {
        return Err("the connection was closed".into());
    }
    Ok(())
}

fn check(content: &[u8], source: &Source) -> Result<(), String> {
    let digest = Sha256::digest(content);
    let digest: Vec<String> = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    if digest.concat() == source.sha256 {
        Ok(())
    } else {
        Err("the downloaded Arabic database is damaged. Try again.".to_string())
    }
}

fn unpack(data: &Path, archive: &[u8]) -> Result<(), String> {
    let cannot_unpack = |error: &dyn Display| format!("cannot unpack the Arabic database: {error}");
    let mut archive =
        ZipArchive::new(Cursor::new(archive)).map_err(|error| cannot_unpack(&error))?;
    // The database comes last: when it is there, all is there.
    for name in ["LICENSE", "morphology.db"] {
        let mut file = archive
            .by_name(name)
            .map_err(|error| cannot_unpack(&error))?;
        let mut content = Vec::new();
        file.read_to_end(&mut content)
            .map_err(|error| cannot_unpack(&error))?;
        let path = database(data).with_file_name(name);
        replace_file(&path, &content)
            .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
    }
    Ok(())
}

fn compile(data: &Path) -> Result<(), String> {
    let database = database(data);
    let compiled = build(
        &database,
        &data.join(FILE_NAME),
        LEMMA_PATCHES,
        ROOT_OVERRIDES,
    );
    compiled.map(|_| ())
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::fs;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    use arabic::testing::mini_db;
    use zip::write::SimpleFileOptions;
    use zip::ZipWriter;

    use super::*;

    fn archive() -> Vec<u8> {
        let mut archive = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, content) in [("LICENSE", "GPL"), ("morphology.db", &mini_db())] {
            let options = SimpleFileOptions::default();
            archive.start_file(name, options).unwrap();
            archive.write_all(content.as_bytes()).unwrap();
        }
        // So that it takes more than one part.
        let stored =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        archive.start_file("more", stored).unwrap();
        archive.write_all(&vec![7; PART]).unwrap();
        archive.finish().unwrap().into_inner()
    }

    /// Serves the parts of a file. The answers whose numbers are in `broken` end too early.
    fn serve(content: Vec<u8>, broken: &'static [usize]) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/file", listener.local_addr().unwrap());
        thread::spawn(move || {
            for (number, stream) in listener.incoming().enumerate() {
                let mut stream = stream.unwrap();
                let request = BufReader::new(stream.try_clone().unwrap()).lines();
                let lines: Vec<String> = request
                    .map(Result::unwrap)
                    .take_while(|line| !line.is_empty())
                    .collect();
                let range = lines.iter().find_map(|line| {
                    let line = line.to_lowercase();
                    let (start, end) = line.strip_prefix("range: bytes=")?.split_once('-')?;
                    Some(start.parse::<usize>().ok()?..=end.parse::<usize>().ok()?)
                });
                let part = &content[range.unwrap()];
                let sent = if broken.contains(&number) {
                    &part[..9]
                } else {
                    part
                };
                let length = part.len();
                let head = "HTTP/1.1 206 Partial Content\r\nConnection: close";
                let head = format!("{head}\r\nContent-Length: {length}\r\n\r\n");
                // The reader may have gone.
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(sent);
            }
        });
        address
    }

    fn fetch(
        content: &[u8],
        broken: &'static [usize],
        sha256: &str,
        progress: &dyn Fn(Progress),
    ) -> Result<Vec<u8>, String> {
        let url = serve(content.to_vec(), broken);
        let source = Source {
            url: &url,
            size: content.len(),
            sha256,
        };
        let agent = Agent::config_builder().proxy(None).build().into();
        download(&agent, &source, Duration::from_millis(1), progress)
    }

    fn hash(content: &[u8]) -> String {
        let digest = Sha256::digest(content);
        digest
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<Vec<_>>()
            .concat()
    }

    #[test]
    fn a_part_that_gets_lost_is_fetched_again() {
        let archive = archive();
        let sha256 = hash(&archive);
        let steps = RefCell::new(Vec::new());
        let progress = |step| steps.borrow_mut().push(step);
        let fetched = fetch(&archive, &[], &sha256, &progress).unwrap();
        assert_eq!(fetched, archive);
        let total = archive.len();
        let expected = [0, PART].map(|done| Progress::Download { done, total });
        assert_eq!(steps.take(), expected);
        let fetched = fetch(&archive, &[0, 1, 3, 4, 5, 6], &sha256, &progress).unwrap();
        assert_eq!(fetched, archive);
        for broken in [&[0, 1, 2][..], &[1, 2, 3, 4, 5, 6]] {
            let error = fetch(&archive, broken, &sha256, &progress).unwrap_err();
            assert!(error.starts_with("cannot download"), "{error}");
        }
        let error = fetch(&archive, &[], &hash(b"other"), &progress).unwrap_err();
        assert!(error.contains("damaged"), "{error}");
    }

    #[test]
    fn a_database_is_unpacked_and_compiled() {
        let folder = tempfile::tempdir().unwrap();
        let data = folder.path().join("new");
        assert!(open(&data).is_err());
        unpack(&data, &archive()).unwrap();
        let license = fs::read_to_string(data.join("src/LICENSE")).unwrap();
        assert_eq!(license, "GPL");
        // It is there now, so nothing is downloaded.
        let steps = RefCell::new(Vec::new());
        install(&data, &|step| steps.borrow_mut().push(step)).unwrap();
        assert_eq!(steps.into_inner(), [Progress::Compile]);
        let morph = open(&data).unwrap();
        assert!(!morph.analyze("كتاب").is_empty());
    }

    #[test]
    fn the_error_says_why_the_old_database_was_of_no_use() {
        let folder = tempfile::tempdir().unwrap();
        unpack(folder.path(), &archive()).unwrap();
        // No file can take the place of a folder that has something in it.
        fs::create_dir_all(folder.path().join(FILE_NAME).join("a")).unwrap();
        let fetch = || Err("no network".to_string());
        let error = install_with(folder.path(), &|_| {}, fetch).unwrap_err();
        assert!(error.starts_with("no network"), "{error}");
        assert!(error.contains(FILE_NAME), "{error}");
    }

    #[test]
    fn another_archive_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a.zip");
        fs::write(&path, archive()).unwrap();
        let error = install_archive(folder.path(), &path, &|_| {}).unwrap_err();
        assert!(error.contains("is not the file from"), "{error}");
        assert!(!database(folder.path()).exists());
    }
}
