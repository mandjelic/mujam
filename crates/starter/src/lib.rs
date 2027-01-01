// SPDX-License-Identifier: AGPL-3.0-only

//! Free dictionaries for readers who have none yet. They are not part of the program: each reader downloads
//! them from the people who made them, with the program curl.
//!
//! In the data folder, `starter/ID` has a folder for each file of a set, `SOURCE.txt`, which names its makers and its
//! licence, and `FILES.txt`, which lists the unpacked files. A set gets this folder only when it is complete.
//!
//! Only dictionaries with a licence that lets everybody copy them belong here. The address of a file must
//! always lead to the same version, because the file is checked.

use std::cell::Cell;
use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::{self, BufReader, Read as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use ruzstd::decoding::StreamingDecoder;
use serde::Serialize;
use sha2::{Digest, Sha256};

/// Some dictionaries that are downloaded together.
#[derive(Debug, PartialEq, Serialize)]
pub struct Set {
    pub id: &'static str,
    pub name: &'static str,
    /// What it is good for.
    pub about: &'static str,
    pub files: &'static [Source],
}

/// A file to download, with one or more dictionaries.
#[derive(Debug, PartialEq, Serialize)]
pub struct Source {
    pub name: &'static str,
    /// Who made it, as the licence asks.
    pub makers: &'static str,
    pub licence: &'static str,
    pub size: u64,
    /// The page of the makers.
    page: &'static str,
    #[serde(skip)]
    url: &'static str,
    #[serde(skip)]
    sha256: &'static str,
    #[serde(skip)]
    archive: Archive,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Archive {
    TarZstd,
    Zip,
    SevenZip,
}

impl Set {
    /// How much there is to download.
    pub fn size(&self) -> u64 {
        self.files.iter().map(|file| file.size).sum()
    }
}

/// The first one is the one for beginners.
pub const SETS: &[Set] = &[
    Set {
        id: "beginners",
        name: "For beginners",
        about: "Two dictionaries from Arabic to English with short entries.",
        files: &[
            Source {
                name: "Wiktionary",
                makers: "the authors of Wiktionary, converted by xxyzz",
                licence: "CC BY-SA 4.0",
                size: 5_069_049,
                page: "https://github.com/xxyzz/wiktionary_stardict",
                url: "https://github.com/xxyzz/wiktionary_stardict/releases/download/20260329/ar-en.tar.zst",
                sha256: "0888bd12278b8f6e818cca6850f9119ec7c1f2cedb6dabc5f09a128b12f88b10",
                archive: Archive::TarZstd,
            },
            Source {
                name: "Salmoné’s dictionary for learners (1889)",
                makers: "the Perseus Digital Library, converted by abu-dju",
                licence: "CC BY-SA 3.0 US",
                size: 3_332_881,
                page: "https://www.perseus.tufts.edu/hopper/opensource/download",
                url: "https://raw.githubusercontent.com/abu-dju/abu-dju.github.io/266f6bbda910db73c1bda9c633345e2bb099ca28/dist/mdict/Salmone-Arabic-English-Lexicon.mdx.7z",
                sha256: "6d290075ddba8396f69846dbb16ba7afba17dde384972ec9f528b86d7cacdad3",
                archive: Archive::SevenZip,
            },
        ],
    },
    Set {
        id: "lane",
        name: "Classical Arabic to English",
        about: "Lane’s great lexicon. Its entries are long and explain the old language.",
        files: &[Source {
            name: "Lane’s Arabic-English Lexicon (1863)",
            makers: "the Perseus Digital Library and the Alpheios Project, converted by abu-dju",
            licence: "CC BY-SA 3.0 US",
            size: 25_409_130,
            page: "https://github.com/alpheios-project/lan",
            url: "https://raw.githubusercontent.com/abu-dju/abu-dju.github.io/266f6bbda910db73c1bda9c633345e2bb099ca28/dist/mdict/Lane-Arabic-English-Lexicon.mdx.7z",
            sha256: "f99ea9279088066fb0bfcec6f97a65ddee5bc53883f10e3ca98e83761e6bc36d",
            archive: Archive::SevenZip,
        }],
    },
    Set {
        id: "classical",
        name: "Classical Arabic in Arabic",
        about: "Eight old dictionaries, among them Lisan al-Arab, Taj al-Arus and al-Qamus al-Muhit.",
        files: &[Source {
            name: "The dataset “Ten dictionaries for Arabic language”",
            makers: "Nisrean Thalji and Zeyad Thalji, converted by redabakr",
            licence: "CC BY 4.0",
            size: 33_399_976,
            page: "https://github.com/redabakr/Arabic-StarDict",
            url: "https://github.com/redabakr/Arabic-StarDict/releases/download/v1.0/Arabic_StarDict.zip",
            sha256: "d678342d1c53f5b5d6dd99e802aa2d6c4e71f9b76400b332fc24da488d0f0542",
            archive: Archive::Zip,
        }],
    },
];

/// How far a download is, in bytes.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Progress {
    pub done: u64,
    pub total: u64,
}

/// The progress is told each time when so many bytes have come.
const PART: u64 = 1 << 17;
/// The seconds to wait before a download that has failed is tried again, from its start.
const PAUSES: [u64; 3] = [1, 2, 4];

const CHANGED: &str = "the downloaded file is damaged or has changed. Try again";

/// The list of the unpacked files: the size of each, a space and its path in the folder of the set.
const LIST: &str = "FILES.txt";
/// The name of a folder for a download begins with this.
const WORK: &str = ".download-";
/// Held during a download. Another one waits, and the same set is there then.
static DOWNLOADING: Mutex<()> = Mutex::new(());

pub fn find(id: &str) -> Option<&'static Set> {
    SETS.iter().find(|set| set.id == id)
}

/// The folder of a set, also before it is there.
pub fn folder(data: &Path, set: &Set) -> PathBuf {
    data.join("starter").join(set.id)
}

/// Whether all files of a set are there. Some can be lost after a power cut, or the reader has deleted them.
pub fn is_there(data: &Path, set: &Set) -> bool {
    let folder = folder(data, set);
    let has = |line: &str| {
        line.split_once(' ').is_some_and(|(size, path)| {
            fs::metadata(folder.join(path)).is_ok_and(|file| file.len().to_string() == size)
        })
    };
    fs::read_to_string(folder.join(LIST))
        .is_ok_and(|list| !list.is_empty() && list.lines().all(has))
}

/// Puts a set into its folder, unless it is there already. After an error nothing is left of the download.
pub fn install(data: &Path, set: &Set, progress: &dyn Fn(Progress)) -> Result<(), String> {
    let total = set.size();
    let before = Cell::new(0);
    install_with(data, set, |source, file| {
        let tell = |done| {
            let done = before.get() + done;
            progress(Progress { done, total });
        };
        download(source, file, &tell)?;
        before.set(before.get() + source.size);
        progress(Progress {
            done: before.get(),
            total,
        });
        Ok(())
    })
}

/// The same with a function that downloads an archive into a file.
fn install_with(
    data: &Path,
    set: &Set,
    fetch: impl Fn(&Source, &Path) -> Result<(), String>,
) -> Result<(), String> {
    // The lock protects no value that a panic could leave half changed.
    let _one_at_a_time = DOWNLOADING.lock().unwrap_or_else(PoisonError::into_inner);
    let target = folder(data, set);
    let parent = target.parent().unwrap_or(data);
    delete_old_downloads(parent);
    if is_there(data, set) {
        return Ok(());
    }
    let cannot_write = |error: io::Error| format!("cannot write {}: {error}", target.display());
    fs::create_dir_all(parent).map_err(cannot_write)?;
    // On the same disk, so that the finished folder only has to be renamed. It is deleted at the end.
    let work = tempfile::Builder::new()
        .prefix(WORK)
        .tempdir_in(parent)
        .map_err(cannot_write)?;
    let files = work.path().join("files");
    fs::create_dir(&files).map_err(cannot_write)?;
    for (at, source) in set.files.iter().enumerate() {
        let archive = work.path().join("archive");
        fetch(source, &archive)?;
        check(&archive, source).map_err(|error| format!("cannot use {}: {error}", source.name))?;
        // The list of dictionaries begins in the order of the paths, which is that of the set then.
        let folder = files.join((at + 1).to_string());
        fs::create_dir(&folder)
            .and_then(|()| unpack(&archive, source.archive, &folder))
            .map_err(cannot_write)?;
        fs::remove_file(&archive).map_err(cannot_write)?;
    }
    let finish = || {
        fs::write(files.join("SOURCE.txt"), credits(set))?;
        let mut list = String::new();
        save(&files, &files, &mut list)?;
        let path = files.join(LIST);
        fs::write(&path, list)?;
        sync(&path)?;
        replace(&target, &files, &work.path().join("old"))
    };
    finish().map_err(cannot_write)
}

/// Puts the new folder in the place of the old one, if there is one, and the old one aside. After an error the old
/// one is where it was: its set is not complete, but the dictionaries that it still has can be read.
fn replace(target: &Path, new: &Path, aside: &Path) -> io::Result<()> {
    let has_old = target.exists();
    if has_old {
        fs::rename(target, aside)?;
    }
    let replaced = fs::rename(new, target);
    if replaced.is_err() && has_old {
        fs::rename(aside, target)?;
    }
    replaced
}

/// Deletes what is left of downloads during which the program ended. What cannot be deleted now is deleted
/// before another download.
fn delete_old_downloads(folder: &Path) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        if entry.file_name().to_string_lossy().starts_with(WORK) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

/// Waits until all files in the folder are on the disk, and adds them to the list. Otherwise a power cut could
/// leave empty files in a folder that already has its final name.
fn save(folder: &Path, top: &Path, list: &mut String) -> io::Result<()> {
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            save(&path, top, list)?;
        } else {
            let size = sync(&path)?;
            let name = path.strip_prefix(top).map_err(io::Error::other)?;
            let _ = writeln!(list, "{size} {}", name.display());
        }
    }
    Ok(())
}

/// Gives the size of the file. Windows does this only for a file that is open for writing.
fn sync(file: &Path) -> io::Result<u64> {
    let file = File::options().write(true).open(file)?;
    file.sync_all()?;
    Ok(file.metadata()?.len())
}

fn credits(set: &Set) -> String {
    let parts = set.files.iter().map(|source| {
        let Source {
            name,
            makers,
            licence,
            page,
            url,
            ..
        } = source;
        format!("{name}\nBy {makers}\nLicence: {licence}\n{page}\nDownloaded by Mujam from {url}\n")
    });
    parts.collect::<Vec<_>>().join("\n")
}

/// Why there is no file.
#[derive(Debug, PartialEq)]
enum Failure {
    /// Another try can help.
    Connection(String),
    Other(String),
}

/// Downloads a file, from its start again when the connection was lost.
fn download(source: &Source, file: &Path, progress: &dyn Fn(u64)) -> Result<(), String> {
    let mut pauses = PAUSES.iter();
    loop {
        let error = match receive(curl(source), source.size, file, progress) {
            Ok(()) => return Ok(()),
            Err(Failure::Other(error)) => return Err(error),
            Err(Failure::Connection(error)) => error,
        };
        let Some(&pause) = pauses.next() else {
            return Err(format!("cannot download {}: {error}", source.name));
        };
        thread::sleep(Duration::from_secs(pause));
    }
}

/// curl writes the file to its output.
fn curl(source: &Source) -> Command {
    let mut command = Command::new("curl");
    command
        // Without the user's own settings for curl.
        .arg("--disable")
        .args(["--fail", "--location", "--silent", "--show-error"])
        .args(["--proto", "=https", "--proto-redir", "=https"])
        .args(["--connect-timeout", "20"])
        // A connection that has stopped is given up.
        .args(["--speed-limit", "500", "--speed-time", "30"])
        .args(["--max-filesize", &source.size.to_string()])
        .arg(source.url);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

/// Runs curl and writes what it sends into the file. When this program ends, nobody reads any more, and so curl
/// ends too.
fn receive(
    mut curl: Command,
    size: u64,
    file: &Path,
    progress: &dyn Fn(u64),
) -> Result<(), Failure> {
    let cannot_write =
        |error: io::Error| Failure::Other(format!("cannot write {}: {error}", file.display()));
    let mut output = File::create(file).map_err(cannot_write)?;
    curl.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut curl = curl.spawn().map_err(|error| {
        Failure::Other(match error.kind() {
            io::ErrorKind::NotFound => "the program curl is missing. Install it first".to_string(),
            _ => format!("cannot start curl: {error}"),
        })
    })?;
    let mut content = curl.stdout.take();
    let mut copy = || {
        let mut done = 0;
        while let Some(content) = &mut content {
            match io::copy(&mut content.take(PART), &mut output).map_err(cannot_write)? {
                0 => break,
                more => done += more,
            }
            if done > size {
                return Err(Failure::Other(CHANGED.to_string()));
            }
            progress(done);
        }
        Ok(())
    };
    let copied = copy();
    if copied.is_err() {
        // It may have ended already.
        let _ = curl.kill();
    }
    let ended = curl
        .wait_with_output()
        .map_err(|error| Failure::Other(format!("cannot run curl: {error}")))?;
    copied?;
    if ended.status.success() {
        return Ok(());
    }
    let error = String::from_utf8_lossy(&ended.stderr);
    let error = error.lines().last().unwrap_or("curl has failed");
    Err(Failure::Connection(error.to_string()))
}

fn check(archive: &Path, source: &Source) -> Result<(), String> {
    let content = fs::read(archive).map_err(|error| error.to_string())?;
    let digest = Sha256::digest(&content);
    let found = digest.iter().fold(String::new(), |mut all, byte| {
        let _ = write!(all, "{byte:02x}");
        all
    });
    if found == source.sha256 {
        Ok(())
    } else {
        Err(CHANGED.to_string())
    }
}

/// The readers refuse names that lead out of the folder.
fn unpack(archive: &Path, kind: Archive, folder: &Path) -> io::Result<()> {
    let file = File::open(archive)?;
    match kind {
        Archive::TarZstd => {
            let content = StreamingDecoder::new(BufReader::new(file)).map_err(io::Error::other)?;
            let mut archive = tar::Archive::new(content);
            archive.set_preserve_permissions(false);
            archive.unpack(folder)
        }
        Archive::Zip => zip::ZipArchive::new(file)?
            .extract(folder)
            .map_err(Into::into),
        Archive::SevenZip => sevenz_rust2::decompress(file, folder).map_err(io::Error::other),
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Cursor, Write as _};

    use ruzstd::encoding::{compress_to_vec, CompressionLevel};
    use zip::write::SimpleFileOptions;

    use super::*;

    const FILE: &str = "كتاب.ifo";

    fn tar_zstd(folder: &str) -> Vec<u8> {
        let mut archive = tar::Builder::new(Vec::new());
        let mut header = tar::Header::new_gnu();
        header.set_size(4);
        header.set_mode(0o644);
        archive
            .append_data(&mut header, format!("{folder}/{FILE}"), &b"text"[..])
            .unwrap();
        let archive = archive.into_inner().unwrap();
        compress_to_vec(archive.as_slice(), CompressionLevel::Fastest)
    }

    fn zip(folder: &str) -> Vec<u8> {
        let mut archive = zip::ZipWriter::new(Cursor::new(Vec::new()));
        archive
            .start_file(format!("{folder}/{FILE}"), SimpleFileOptions::default())
            .unwrap();
        archive.write_all(b"text").unwrap();
        archive.finish().unwrap().into_inner()
    }

    fn source(archive: Archive, content: &[u8]) -> Source {
        let digest = Sha256::digest(content);
        let mut sha256 = String::new();
        for byte in &digest {
            write!(sha256, "{byte:02x}").unwrap();
        }
        Source {
            name: "Test",
            makers: "somebody",
            licence: "CC BY 4.0",
            size: content.len() as u64,
            page: "https://example.org",
            url: "https://example.org/file",
            sha256: sha256.leak(),
            archive,
        }
    }

    fn set(files: Vec<Source>) -> Set {
        Set {
            id: "test",
            name: "Test",
            about: "",
            files: files.leak(),
        }
    }

    #[test]
    fn a_set_is_unpacked_once_with_its_licences() {
        let data = tempfile::tempdir().unwrap();
        let (one, two) = (tar_zstd("one"), zip("two"));
        let set = set(vec![
            source(Archive::TarZstd, &one),
            source(Archive::Zip, &two),
        ]);
        let fetched = Cell::new(0);
        for _ in 0..2 {
            install_with(data.path(), &set, |source, file| {
                fetched.set(fetched.get() + 1);
                let is_first = source.archive == Archive::TarZstd;
                let content = if is_first { &one } else { &two };
                fs::write(file, content).map_err(|error| error.to_string())
            })
            .unwrap();
        }
        assert_eq!(fetched.get(), 2);
        let folder = folder(data.path(), &set);
        for name in ["1/one", "2/two"] {
            let file = folder.join(name).join(FILE);
            assert_eq!(fs::read_to_string(file).unwrap(), "text");
        }
        let credits = fs::read_to_string(folder.join("SOURCE.txt")).unwrap();
        assert_eq!(credits.matches("somebody\nLicence: CC BY 4.0").count(), 2);
        assert!(is_there(data.path(), &set));
        // Nothing else is left.
        let parent = folder.parent().unwrap();
        assert_eq!(fs::read_dir(parent).unwrap().count(), 1);
    }

    #[test]
    fn nothing_is_left_when_one_file_is_wrong_or_missing() {
        let data = tempfile::tempdir().unwrap();
        let good = zip("one");
        let set = set(vec![
            source(Archive::Zip, &good),
            source(Archive::TarZstd, b"expected"),
        ]);
        let answers = [
            (Ok(b"other"), "damaged"),
            (Err("no network".to_string()), "no network"),
        ];
        for (second, expected) in answers {
            let error = install_with(data.path(), &set, |source, file| {
                let content = match source.archive {
                    Archive::Zip => &good[..],
                    _ => &second.clone()?[..],
                };
                fs::write(file, content).map_err(|error| error.to_string())
            })
            .unwrap_err();
            assert!(error.contains(expected), "{error}");
            let left = fs::read_dir(data.path().join("starter")).unwrap();
            assert_eq!(left.count(), 0);
        }
    }

    #[test]
    fn an_incomplete_set_is_downloaded_again() {
        let data = tempfile::tempdir().unwrap();
        let content = zip("one");
        let set = set(vec![source(Archive::Zip, &content)]);
        let install = || {
            install_with(data.path(), &set, |_, file| {
                fs::write(file, &content).map_err(|error| error.to_string())
            })
        };
        let folder = folder(data.path(), &set);
        let file = folder.join("1/one").join(FILE);
        let damages: [&dyn Fn() -> io::Result<()>; 5] = [
            &|| fs::create_dir_all(&folder),
            &|| fs::write(&file, ""),
            &|| fs::remove_file(&file),
            &|| fs::write(folder.join(LIST), ""),
            &|| fs::remove_file(folder.join(LIST)),
        ];
        for (at, damage) in damages.iter().enumerate() {
            damage().unwrap();
            assert!(!is_there(data.path(), &set), "{at}");
            install().unwrap();
            assert!(is_there(data.path(), &set), "{at}");
            assert_eq!(fs::read_to_string(&file).unwrap(), "text", "{at}");
        }
    }

    #[test]
    fn the_old_folder_stays_when_the_new_one_cannot_take_its_place() {
        let data = tempfile::tempdir().unwrap();
        let [target, new, aside] = ["set", "new", "old"].map(|name| data.path().join(name));
        fs::create_dir(&target).unwrap();
        fs::write(target.join(FILE), "still works").unwrap();
        // There is no new folder.
        replace(&target, &new, &aside).unwrap_err();
        assert_eq!(
            fs::read_to_string(target.join(FILE)).unwrap(),
            "still works"
        );
        assert!(!aside.exists());

        fs::create_dir(&new).unwrap();
        fs::write(new.join(FILE), "new").unwrap();
        replace(&target, &new, &aside).unwrap();
        assert_eq!(fs::read_to_string(target.join(FILE)).unwrap(), "new");
        assert!(!new.exists());
    }

    #[test]
    fn what_an_interrupted_download_has_left_is_deleted() {
        let data = tempfile::tempdir().unwrap();
        let parent = data.path().join("starter");
        fs::create_dir_all(parent.join(".download-old/files/1")).unwrap();
        fs::write(parent.join(".download-old/archive"), "half").unwrap();
        fs::create_dir(parent.join("other")).unwrap();
        let set = set(vec![source(Archive::Zip, b"expected")]);
        install_with(data.path(), &set, |_, _| Err("no network".to_string())).unwrap_err();
        let left = fs::read_dir(&parent).unwrap();
        let left: Vec<_> = left.map(|entry| entry.unwrap().file_name()).collect();
        assert_eq!(left, ["other"]);
    }

    #[test]
    fn a_second_download_waits_for_the_first() {
        let data = tempfile::tempdir().unwrap();
        let content = zip("one");
        let set = set(vec![source(Archive::Zip, &content)]);
        let fetched = Mutex::new(0);
        let install = || {
            install_with(data.path(), &set, |_, file| {
                *fetched.lock().unwrap() += 1;
                // The other one begins meanwhile.
                thread::sleep(Duration::from_millis(100));
                fs::write(file, &content).map_err(|error| error.to_string())
            })
        };
        thread::scope(|scope| {
            let both = [scope.spawn(install), scope.spawn(install)];
            for one in both {
                one.join().unwrap().unwrap();
            }
        });
        assert_eq!(*fetched.lock().unwrap(), 1);
    }

    /// With a shell in the place of curl.
    #[cfg(unix)]
    #[test]
    fn the_output_of_curl_becomes_the_file() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("archive");
        let run = |script: &str| {
            let mut shell = Command::new("sh");
            shell.args(["-c", script]);
            let last = Cell::new(0);
            let result = receive(shell, 4, &file, &|done| last.set(done));
            (result, last.get())
        };
        assert_eq!(run("printf text"), (Ok(()), 4));
        assert_eq!(fs::read_to_string(&file).unwrap(), "text");
        let lost = Failure::Connection("curl: (56) lost".to_string());
        let script = "printf te; echo first >&2; echo 'curl: (56) lost' >&2; exit 56";
        assert_eq!(run(script), (Err(lost), 2));
        // Nothing of the first try is left in the file.
        assert_eq!(run("printf new"), (Ok(()), 3));
        assert_eq!(fs::read_to_string(&file).unwrap(), "new");
        // One that does not end by itself is stopped.
        let long = Failure::Other(CHANGED.to_string());
        assert_eq!(run("while printf text; do :; done").0, Err(long));
    }

    #[test]
    fn the_sets_have_what_curl_and_the_list_need() {
        for set in SETS {
            assert_eq!(find(set.id), Some(set));
            for file in set.files {
                assert!(file.url.starts_with("https://"), "{}", file.name);
                assert_eq!(file.sha256.len(), 64, "{}", file.name);
            }
        }
    }

    /// `cargo test -p starter -- --ignored` downloads all sets from their makers.
    #[test]
    #[ignore = "it downloads the real files"]
    fn the_real_files_are_the_expected_ones() {
        let data = tempfile::tempdir().unwrap();
        for set in SETS {
            let last = Cell::new(0);
            install(data.path(), set, &|progress| last.set(progress.done)).unwrap();
            assert!(last.get() <= set.size());
            assert!(is_there(data.path(), set));
        }
    }
}
