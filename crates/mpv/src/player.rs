// SPDX-License-Identifier: GPL-3.0-or-later

//! Finds mpv, its settings and mpvacious.

use std::collections::BTreeMap;
use std::env;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use sha2::{Digest, Sha256};

use crate::Check;

pub(crate) const REVISION: &str = "4ee90b30bc7e30a179f3e27a4a7d188436d06c39";
const ARCHIVE_SHA256: &str = "41140e8854798141ec7daba0f2d12c6acb3652e122c57b36120dc52bc5916ccd";

/// The oldest version 0.x of mpv that the profile was made for.
const OLDEST_MINOR: u32 = 41;

fn find(name: &str) -> Option<PathBuf> {
    let path = env::var_os("PATH").unwrap_or_default();
    let on_path: Vec<PathBuf> = env::split_paths(&path)
        .filter(|d| d.is_absolute())
        .collect();
    let usual = [
        "ProgramFiles",
        "ProgramFiles(x86)",
        "LOCALAPPDATA",
        "USERPROFILE",
    ]
    .into_iter()
    .filter(|_| cfg!(windows) && name == "mpv")
    .filter_map(env::var_os)
    .flat_map(|root| {
        [
            "MPV Player",
            "mpv",
            "Programs/mpv",
            "scoop/apps/mpv/current",
        ]
        .map(|folder| PathBuf::from(&root).join(folder))
    });
    let file = format!("{name}{}", env::consts::EXE_SUFFIX);
    on_path
        .into_iter()
        .chain(usual)
        .map(|folder| folder.join(&file))
        .find(|path| path.is_file())
}

/// The player that the reader has chosen, else the one that is found.
pub(crate) fn locate(chosen: Option<&Path>) -> Result<Option<PathBuf>, String> {
    let Some(path) = chosen else {
        return Ok(find("mpv"));
    };
    let is_mpv = path
        .file_stem()
        .is_some_and(|name| name.to_string_lossy().eq_ignore_ascii_case("mpv"));
    if !is_mpv || !path.is_file() {
        return Err(format!("{} is not mpv", path.display()));
    }
    std::path::absolute(path)
        .map(Some)
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// The folder of mpv's settings.
pub(crate) fn config(mpv: Option<&Path>) -> Result<PathBuf, String> {
    let variable = |name: &str| env::var_os(name).filter(|value| !value.is_empty());
    if let Some(home) = variable("MPV_HOME") {
        return Ok(home.into());
    }
    if cfg!(windows) {
        let portable = mpv
            .and_then(Path::parent)
            .map(|folder| folder.join("portable_config"));
        if let Some(folder) = portable.filter(|folder| folder.is_dir()) {
            return Ok(folder);
        }
        let roaming = variable("APPDATA").ok_or("APPDATA is not set")?;
        return Ok(PathBuf::from(roaming).join("mpv"));
    }
    let root = variable("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| Some(PathBuf::from(variable("HOME")?).join(".config")))
        .ok_or("HOME is not set")?;
    Ok(root.join("mpv"))
}

pub(crate) fn how_to_install() -> String {
    let commands: &[&str] = if cfg!(windows) {
        &["winget install --exact --id shinchiro.mpv --source winget"]
    } else {
        &[
            "sudo apt-get install mpv",
            "sudo dnf install mpv",
            "sudo pacman -S --needed mpv",
            "sudo zypper install mpv",
            "sudo apk add mpv",
        ]
    };
    let command = commands.iter().find(|line| {
        let words = line.split_whitespace().filter(|word| *word != "sudo");
        words.take(1).any(|manager| find(manager).is_some())
    });
    match command {
        Some(command) => format!("Install it with: {command}"),
        None => "Install it from https://mpv.io/installation/".into(),
    }
}

pub(crate) fn has_plugin(root: &Path) -> bool {
    let is_in = |root: &Path| {
        [
            "mpvacious/main.lua",
            "mpvacious.lua",
            "subs2srs.lua",
            "subs2srs/main.lua",
        ]
        .iter()
        .any(|path| root.join("scripts").join(path).is_file())
    };
    is_in(root)
        || (!cfg!(windows) && env::var_os("MPV_HOME").is_none() && is_in(Path::new("/etc/mpv")))
}

/// The files of a folder, each with the digest of its contents.
pub(crate) type Files = BTreeMap<PathBuf, String>;

pub(crate) fn files(folder: &Path) -> io::Result<Files> {
    fn visit(base: &Path, folder: &Path, out: &mut Files) -> io::Result<()> {
        for entry in fs::read_dir(folder)? {
            let entry = entry?;
            let path = entry.path();
            let kind = entry.file_type()?;
            if kind.is_dir() {
                visit(base, &path, out)?;
            } else if kind.is_file() {
                let name = path
                    .strip_prefix(base)
                    .expect("it was found in this folder");
                out.insert(name.into(), digest(&fs::read(&path)?));
            } else {
                return Err(io::Error::other("there is a link in mpvacious"));
            }
        }
        Ok(())
    }
    let mut out = Files::new();
    visit(folder, folder, &mut out)?;
    Ok(out)
}

/// Downloads mpvacious into this folder and returns where its files are.
pub(crate) fn download(folder: &Path) -> Result<PathBuf, String> {
    let archive = folder.join("plugin.tar.gz");
    let url = format!("https://codeload.github.com/Ajatt-Tools/mpvacious/tar.gz/{REVISION}");
    let curl = [
        "-q",
        "-fsSL",
        "--proto",
        "=https",
        "--max-time",
        "120",
        "--max-filesize",
        "10000000",
        "-o",
    ];
    run(command("curl")?.args(curl).arg(&archive).arg(url))?;
    let contents = fs::read(&archive).map_err(|e| e.to_string())?;
    if digest(&contents) != ARCHIVE_SHA256 {
        return Err(
            "the download of mpvacious is not the expected file. Nothing was changed".into(),
        );
    }
    let name = format!("mpvacious-{REVISION}/mpvacious");
    run(command("tar")?
        .env_remove("TAR_OPTIONS")
        .arg("-xzf")
        .arg(&archive)
        .arg("-C")
        .arg(folder)
        .arg(&name))?;
    let source = folder.join(name);
    if !source.join("main.lua").is_file() {
        return Err("mpvacious has no main.lua".into());
    }
    Ok(source)
}

fn command(name: &str) -> Result<Command, String> {
    let program = find(name).ok_or_else(|| format!("install {name} first"))?;
    Ok(quiet(&program))
}

/// A command that opens no console window on Windows.
fn quiet(program: impl AsRef<OsStr>) -> Command {
    #[cfg_attr(
        not(windows),
        expect(unused_mut, reason = "only Windows needs the flag")
    )]
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

fn run(command: &mut Command) -> Result<(), String> {
    let name = command.get_program().to_string_lossy().into_owned();
    let output = command.output().map_err(|e| format!("{name}: {e}"))?;
    if output.status.success() {
        return Ok(());
    }
    let error = String::from_utf8_lossy(&output.stderr);
    Err(format!("{name} failed: {}", error.trim()))
}

/// Asks the player for its version and encoders.
pub(crate) fn check(mpv: Option<&Path>) -> Vec<Check> {
    let Some(mpv) = mpv else {
        return vec![Check {
            name: "mpv".into(),
            ok: false,
            advice: how_to_install(),
        }];
    };
    let probe = |flag: &str| {
        let output = quiet(mpv)
            .args(["--no-config", "--load-scripts=no", flag])
            .output();
        output.map_or_else(
            |_| String::new(),
            |o| {
                String::from_utf8_lossy(&o.stdout).into_owned()
                    + &String::from_utf8_lossy(&o.stderr)
            },
        )
    };
    let version = probe("--version");
    let version = version.lines().next().unwrap_or_default();
    let ok = is_new_enough(version);
    let mut checks = vec![Check {
        name: match version.split_whitespace().nth(1) {
            Some(number) => format!("mpv {number}"),
            None => "mpv".into(),
        },
        ok,
        advice: if ok {
            String::new()
        } else {
            format!("Update mpv. The profile is made for 0.{OLDEST_MINOR} or newer")
        },
    }];
    let encodes =
        probe("--ovc=help").contains("libwebp") && probe("--oac=help").contains("libopus");
    checks.push(Check {
        name: "Images and sound for cards".into(),
        ok: encodes,
        advice: if encodes {
            String::new()
        } else {
            "This mpv cannot write WebP or Opus. Install FFmpeg and set use_ffmpeg=yes in the profile"
                .into()
        },
    });
    checks
}

fn is_new_enough(version: &str) -> bool {
    let number = version.split_whitespace().nth(1).unwrap_or_default();
    let mut parts = number.trim_start_matches('v').split(['.', '-']);
    let mut part = || parts.next().and_then(|part| part.parse::<u32>().ok());
    match (part(), part()) {
        (Some(0), Some(minor)) => minor >= OLDEST_MINOR,
        (Some(_), _) => true,
        (None, _) => false,
    }
}

fn digest(data: &[u8]) -> String {
    let mut text = String::new();
    for byte in Sha256::digest(data) {
        text.push_str(&format!("{byte:02x}"));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_read() {
        for (line, ok) in [
            ("mpv 0.41.0 Copyright", true),
            ("mpv v0.42.0-12-gabc Copyright", true),
            ("mpv 1.0 Copyright", true),
            ("mpv 0.37.0 Copyright", false),
            ("", false),
        ] {
            assert_eq!(is_new_enough(line), ok, "{line}");
        }
    }
}
