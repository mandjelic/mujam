// SPDX-License-Identifier: GPL-3.0-or-later

//! Sends subtitles from the video player mpv to mujam, with the add-on mpvacious. mpvacious also puts the
//! voice and a still image of the video on the newest card.
//!
//! The set-up writes one profile and a small script that picks the Arabic subtitles, adds the profile to the
//! list of profiles, and downloads mpvacious when it is missing. What it has changed is written down first, so `undo` can put everything back.

mod player;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

const LIST: &str = "script-opts/subs2srs_profiles.conf";
const PROFILE: &str = "script-opts/mujam.conf";
const SCRIPT: &str = "scripts/mujam.lua";
const PLUGIN: &str = "scripts/mpvacious";
const NAME: &str = "mujam";

/// What a set-up needs to know.
#[derive(Clone, Debug)]
pub struct Options {
    /// The mpv program, when it is not where programs usually are.
    pub mpv: Option<PathBuf>,
    /// The folder of mpv's settings, when it is another one than usual.
    pub config_dir: Option<PathBuf>,
    /// The program that mpvacious starts with a subtitle. It gets `--detach --sentence TEXT`.
    pub program: PathBuf,
    /// The file that says what was changed.
    pub record: PathBuf,
    /// Whether mpvacious starts with this profile. Otherwise it is one more to choose from.
    pub activate: bool,
}

/// One thing that subtitles need.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Check {
    pub name: String,
    pub ok: bool,
    /// What to do about it. Empty when it is all right.
    pub advice: String,
}

/// What this program has changed. `undo` goes by it.
#[derive(Default, Deserialize, Serialize)]
struct Record {
    root: PathBuf,
    /// The profile as it was written.
    profile: Option<String>,
    /// The script as it was written.
    #[serde(default)]
    script: Option<String>,
    /// The list of profiles before the first change, and after the last one.
    original: Option<String>,
    registered: Option<String>,
    plugin: Option<player::Files>,
    /// Earlier texts of this program. One of them is still in its file when a set-up was broken off.
    #[serde(default)]
    replaced: Vec<String>,
}

impl Record {
    fn has_replaced(&self, text: Option<&str>) -> bool {
        text.is_some_and(|text| self.replaced.iter().any(|old| old == text))
    }

    /// What was written to one of the two files of this program.
    fn written(&mut self, name: &str) -> &mut Option<String> {
        if name == SCRIPT {
            &mut self.script
        } else {
            &mut self.profile
        }
    }
}

/// A file that belongs to this program, unless the reader has edited it.
struct OwnFile {
    name: &'static str,
    path: PathBuf,
    old: Option<String>,
    new: String,
    is_own: bool,
    changes: bool,
}

impl OwnFile {
    fn read(
        root: &Path,
        name: &'static str,
        new: String,
        record: &mut Record,
    ) -> Result<Self, String> {
        let path = root.join(name);
        let old = read(&path)?;
        let is_own =
            old.is_none() || old == *record.written(name) || record.has_replaced(old.as_deref());
        let changes = is_own && old.as_ref() != Some(&new);
        Ok(OwnFile {
            name,
            path,
            old,
            new,
            is_own,
            changes,
        })
    }
}

fn message(path: &Path) -> impl Fn(io::Error) -> String + '_ {
    move |error| format!("{}: {error}", path.display())
}

/// The text of a file, `None` when there is no such file. A link that leads nowhere is an error.
fn read(path: &Path) -> Result<Option<String>, String> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == io::ErrorKind::NotFound && !path.is_symlink() => Ok(None),
        Err(e) => Err(message(path)(e)),
    }
}

fn read_record(path: &Path) -> Result<Option<Record>, String> {
    let text = read(path)?;
    let record = text.map(|text| serde_json::from_str(&text));
    record
        .transpose()
        .map_err(|e| format!("{} is damaged: {e}", path.display()))
}

/// Changes a file from one text to another, and only when it still has the first one.
fn write(path: &Path, before: Option<&str>, after: Option<&str>) -> Result<(), String> {
    if before == after {
        return Ok(());
    }
    let folder = path.parent().expect("a file has a folder");
    fs::create_dir_all(folder).map_err(message(folder))?;
    if path.is_symlink() || read(path)?.as_deref() != before {
        return Err(format!("{} has changed or is a link", path.display()));
    }
    let Some(text) = after else {
        return fs::remove_file(path).map_err(message(path));
    };
    let mut file = tempfile::NamedTempFile::new_in(folder).map_err(message(folder))?;
    io::Write::write_all(&mut file, text.as_bytes()).map_err(message(path))?;
    if before.is_some() {
        // A temporary file is for its owner alone, and the one of the reader may be for others as well.
        let permissions = fs::metadata(path).map_err(message(path))?.permissions();
        fs::set_permissions(file.path(), permissions).map_err(message(path))?;
    }
    file.as_file().sync_all().map_err(message(path))?;
    let saved = if before.is_some() {
        file.persist(path)
    } else {
        file.persist_noclobber(path)
    };
    saved.map(|_| ()).map_err(|e| message(path)(e.error))
}

/// The profile for these settings.
fn profile(anki: &anki::Settings, program: &Path) -> Result<String, String> {
    let program = program
        .to_str()
        .filter(|path| !path.contains(['"', '\n', '\r']))
        .ok_or("mpvacious cannot start mujam from a folder with this name. Move mujam first")?;
    // mpvacious before 26.2.23 splits the command at spaces only and takes quotes as part of the name. Such a
    // one is in the AUR. So there are quotes only around a path that is of no use without them.
    let quote = if program.contains(char::is_whitespace) {
        "\""
    } else {
        ""
    };
    let command = format!("{quote}{program}{quote} --detach --sentence %MPV_PRIMARY%");
    let mut text = String::new();
    for line in include_str!("../assets/mujam.conf").lines() {
        let key = line.split_once('=').map_or("", |(key, _)| key);
        let value = match key {
            "autoclip_custom_args" => &command,
            "deck_name" => &anki.deck,
            "model_name" => &anki.model,
            "sentence_field" => &anki.sentence,
            _ => {
                text.push_str(line);
                text.push('\n');
                continue;
            }
        };
        if value.contains(['\n', '\r', '\0']) {
            return Err("the Anki settings have a line break in a name".into());
        }
        text.push_str(&format!("{key}={value}\n"));
    }
    text.push_str(&format!(
        "ankiconnect_url=127.0.0.1:{}\n",
        anki.connect_port
    ));
    Ok(text)
}

/// The list of profiles with this one in it. Everything else in the file stays as it is.
///
/// `has_base` says whether the reader has settings for mpvacious from before it had profiles.
fn register(old: Option<&str>, has_base: bool, activate: bool) -> Result<String, String> {
    let fresh = !has_base && old.is_none();
    let text = old.unwrap_or_default();
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut out = String::new();
    let (mut profiles, mut active) = (false, false);
    for line in text.split_inclusive('\n') {
        let content = line.trim_end_matches(['\r', '\n']);
        let end = &line[content.len()..];
        let Some((key, names)) = content
            .split_once('=')
            .filter(|(key, _)| matches!(key.trim(), "profiles" | "active"))
        else {
            out.push_str(line);
            continue;
        };
        let is_list = key.trim() == "profiles";
        let seen = if is_list { &mut profiles } else { &mut active };
        let is_clear = key == key.trim()
            && names
                .split(',')
                .all(|name| !name.is_empty() && name.trim() == name && !name.contains(['#', ';']));
        if *seen || !is_clear {
            return Err(format!(
                "look at the line \"{content}\" in {LIST} first. It can be read in two ways"
            ));
        }
        *seen = true;
        if is_list && !names.split(',').any(|name| name == NAME) {
            out.push_str(&format!("{content},{NAME}{end}"));
        } else if !is_list && activate {
            out.push_str(&format!("active={NAME}{end}"));
        } else {
            out.push_str(line);
        }
    }
    if (!profiles || !active) && !out.is_empty() && !out.ends_with('\n') {
        out.push_str(eol);
    }
    if !profiles {
        let others = if fresh {
            "subs2srs"
        } else {
            "subs2srs,subs2srs_english"
        };
        out.push_str(&format!("profiles={others},{NAME}{eol}"));
    }
    if !active {
        let name = if activate || fresh { NAME } else { "subs2srs" };
        out.push_str(&format!("active={name}{eol}"));
    }
    Ok(out)
}

fn has_base(root: &Path) -> bool {
    ["subs2srs.conf", "subs2srs_english.conf"]
        .iter()
        .any(|name| root.join("script-opts").join(name).exists())
}

/// Connects mpv with mujam, and says what it did. With `preview` it only says what it would do.
pub fn set_up(
    options: &Options,
    anki: &anki::Settings,
    preview: bool,
) -> Result<Vec<String>, String> {
    // After an update, Linux gives the running program a path that does not exist.
    if !options.program.is_file() {
        return Err("Mujam was updated or moved while it was open. Start it again first".into());
    }
    let mpv = player::locate(options.mpv.as_deref())?;
    if mpv.is_none() {
        return Err(format!("mpv was not found. {}", player::how_to_install()));
    }
    let root = match &options.config_dir {
        Some(folder) => folder.clone(),
        None => player::config(mpv.as_deref())?,
    };
    let root = std::path::absolute(&root).map_err(message(&root))?;
    let previous = read(&options.record)?;
    let mut record = read_record(&options.record)?.unwrap_or_else(|| Record {
        root: root.clone(),
        ..Record::default()
    });
    if record.root != root {
        return Err(format!(
            "the subtitles are already set up in {}. Undo that first",
            record.root.display()
        ));
    }

    let list = root.join(LIST);
    let old_list = read(&list)?;
    let new_list = register(old_list.as_deref(), has_base(&root), options.activate)?;
    let list_changes = old_list.as_deref() != Some(&new_list);
    // A set-up that was broken off leaves the texts that were there before it.
    let was_edited = record.registered.is_some()
        && record.registered != old_list
        && record.original != old_list
        && !record.has_replaced(old_list.as_deref());
    if list_changes && (list.is_symlink() || was_edited) {
        return Err(format!(
            "{} is a link or was changed after the last set-up. Add the profile {NAME} there yourself",
            list.display()
        ));
    }

    // The profile names the program and the deck, so it is written anew when these have changed. A file that
    // the reader has edited stays.
    let own = [
        OwnFile::read(
            &root,
            PROFILE,
            profile(anki, &options.program)?,
            &mut record,
        )?,
        OwnFile::read(
            &root,
            SCRIPT,
            include_str!("../assets/mujam.lua").into(),
            &mut record,
        )?,
    ];
    let own_changes = own.iter().any(|file| file.changes);

    let plugin = root.join(PLUGIN);
    let needs_plugin = !player::has_plugin(&root);
    if needs_plugin && (plugin.exists() || plugin.is_symlink()) {
        return Err(format!("{} is there but has no main.lua", plugin.display()));
    }

    let mut report = vec![format!("Settings of mpv: {}", root.display())];
    report.push(if needs_plugin {
        format!("Download mpvacious {} from GitHub", &player::REVISION[..7])
    } else {
        "Keep the mpvacious that is there".into()
    });
    for file in &own {
        report.push(match (file.changes, file.is_own) {
            (true, _) => format!("Write {}", file.path.display()),
            (false, true) => format!("{} is up to date", file.path.display()),
            (false, false) => format!("Keep {}, which you have edited", file.path.display()),
        });
    }
    if list_changes {
        report.push(format!("Add {NAME} to {}", list.display()));
    }
    if preview || !(needs_plugin || own_changes || list_changes) {
        return Ok(report);
    }

    let staged = if needs_plugin {
        fs::create_dir_all(&root).map_err(message(&root))?;
        let folder = tempfile::tempdir_in(&root).map_err(message(&root))?;
        let source = player::download(folder.path())?;
        record.plugin = Some(player::files(&source).map_err(message(&source))?);
        Some((folder, source))
    } else {
        None
    };
    for file in own.iter().filter(|file| file.changes) {
        let replaced = record.written(file.name).replace(file.new.clone());
        record.replaced.extend(replaced);
    }
    if list_changes {
        if record.registered.is_none() {
            record.original.clone_from(&old_list);
        }
        record.replaced.extend(record.registered.take());
        record.registered = Some(new_list.clone());
    }
    // This comes before the changes. `undo` also accepts a step that was not done.
    let text = serde_json::to_string_pretty(&record).map_err(|e| e.to_string())?;
    write(&options.record, previous.as_deref(), Some(&text))?;
    if let Some((_folder, source)) = staged {
        let scripts = plugin.parent().expect("a file has a folder");
        fs::create_dir_all(scripts).map_err(message(scripts))?;
        fs::rename(source, &plugin).map_err(message(&plugin))?;
    }
    for file in own.iter().filter(|file| file.changes) {
        write(&file.path, file.old.as_deref(), Some(&file.new))?;
    }
    write(&list, old_list.as_deref(), Some(&new_list))?;
    Ok(report)
}

/// Takes the changes of `set_up` back. It changes nothing when one of the files was edited since.
pub fn undo(record_file: &Path, preview: bool) -> Result<Vec<String>, String> {
    let text = read(record_file)?;
    let Some(record) = read_record(record_file)? else {
        return Ok(vec!["Nothing was set up, so nothing has changed".into()]);
    };
    let mut report = Vec::new();
    let mut changes = Vec::new();
    for (name, written, original) in [
        (LIST, &record.registered, &record.original),
        (PROFILE, &record.profile, &None),
        (SCRIPT, &record.script, &None),
    ] {
        let path = record.root.join(name);
        let current = read(&path)?;
        if written.is_none() || current == *original {
            continue;
        }
        let is_own = current == *written || record.has_replaced(current.as_deref());
        if path.is_symlink() || !is_own {
            return Err(format!(
                "{} was changed after the set-up, so nothing was undone",
                path.display()
            ));
        }
        report.push(format!("Undo the changes to {}", path.display()));
        changes.push((path, current, original));
    }
    let plugin = record.root.join(PLUGIN);
    let removes_plugin =
        record.plugin.is_some() && plugin.try_exists().map_err(message(&plugin))?;
    if removes_plugin {
        let current = player::files(&plugin).map_err(message(&plugin))?;
        if plugin.is_symlink() || Some(current) != record.plugin {
            return Err("mpvacious was changed after the set-up, so nothing was undone".into());
        }
        report.push(format!("Remove {}", plugin.display()));
    }
    if preview {
        return Ok(report);
    }
    for (path, current, original) in changes {
        write(&path, current.as_deref(), original.as_deref())?;
    }
    // It is moved away as a whole first. If some of its files were deleted and others not, the next try would
    // take it for one that the reader has changed.
    let removed = if removes_plugin {
        let folder = tempfile::tempdir_in(&record.root).map_err(message(&record.root))?;
        fs::rename(&plugin, folder.path().join("mpvacious")).map_err(message(&plugin))?;
        Some(folder)
    } else {
        None
    };
    write(record_file, text.as_deref(), None)?;
    if let Some(folder) = removed {
        let path = folder.path().to_path_buf();
        folder.close().map_err(|error| {
            let path = path.display();
            format!("all is undone, but {path} cannot be deleted: {error}. Delete it yourself")
        })?;
    }
    Ok(report)
}

/// Checks what the subtitles need. It starts mpv for a moment, to ask for its version and encoders.
pub fn check(options: &Options) -> Result<Vec<Check>, String> {
    let record = read_record(&options.record)?.unwrap_or_default();
    let mpv = player::locate(options.mpv.as_deref())?;
    let root = match &options.config_dir {
        Some(folder) => folder.clone(),
        None if record.profile.is_some() => record.root.clone(),
        None => player::config(mpv.as_deref())?,
    };
    let list = read(&root.join(LIST))?.unwrap_or_default();
    let names = |key: &str| -> Vec<String> {
        let line = list.lines().find_map(|line| line.strip_prefix(key));
        line.map(|names| names.split(',').map(String::from).collect())
            .unwrap_or_default()
    };
    let text = read(&root.join(PROFILE))?;
    let is_own = text == record.profile || record.has_replaced(text.as_deref());
    let program = options.program.display().to_string();
    let starts_this = text.as_ref().is_some_and(|text| {
        text.lines()
            .any(|line| line.starts_with("autoclip_custom_args=") && line.contains(&program))
    });
    let mut checks = player::check(mpv.as_deref());
    let mut add = |name: &str, ok: bool, advice: &str| {
        checks.push(Check {
            name: name.into(),
            ok,
            advice: if ok { String::new() } else { advice.into() },
        });
    };
    add(
        "mpvacious",
        player::has_plugin(&root),
        "Set up the subtitles to download it",
    );
    add(
        "Profile for mujam",
        text.is_some(),
        "Set up the subtitles to write it",
    );
    if text.is_some() {
        add(
            "Subtitles open in this mujam",
            starts_this,
            if is_own {
                "The profile starts another program. Set up the subtitles again"
            } else {
                "The profile starts another program. You have edited it, so the set-up keeps it. \
                 Change autoclip_custom_args in mujam.conf yourself"
            },
        );
    }
    add(
        "Arabic subtitles are picked first",
        root.join(SCRIPT).is_file(),
        "Set up the subtitles again",
    );
    add(
        "Profile in the list of mpvacious",
        names("profiles=").iter().any(|name| name == NAME),
        "Set up the subtitles to add it",
    );
    if names("profiles=").iter().any(|name| name == NAME) {
        add(
            "Profile is active at the start",
            names("active=") == [NAME],
            "In mpv, press a and then p to change the profile",
        );
    }
    Ok(checks)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_profile_names_the_program_and_the_note_type() {
        let anki = anki::Settings {
            deck: "لغتي".into(),
            connect_port: 9999,
            ..anki::Settings::default()
        };
        let text = profile(&anki, Path::new("/opt/my apps/mujam")).unwrap();
        for line in [
            "autoclip_method=custom_command",
            "autoclip_custom_args=\"/opt/my apps/mujam\" --detach --sentence %MPV_PRIMARY%",
            "deck_name=لغتي",
            "model_name=Arabic Sentence",
            "sentence_field=Sentence",
            "audio_field=SentenceAudio",
            "image_field=Thumbnail",
            "ankiconnect_url=127.0.0.1:9999",
        ] {
            assert!(text.lines().any(|l| l == line), "{line}");
        }
        assert!(profile(&anki, Path::new("/opt/\"x\"/mujam")).is_err());
        let text = profile(&anki, Path::new("/usr/bin/mujam")).unwrap();
        let line = "autoclip_custom_args=/usr/bin/mujam --detach --sentence %MPV_PRIMARY%";
        assert!(text.lines().any(|l| l == line), "{text}");
    }

    /// The record of a set-up that has downloaded mpvacious.
    fn with_plugin(folder: &Path) -> (PathBuf, PathBuf) {
        let plugin = folder.join(PLUGIN);
        fs::create_dir_all(plugin.join("inner")).unwrap();
        for name in ["main.lua", "inner/a.lua"] {
            fs::write(plugin.join(name), name).unwrap();
        }
        let record = Record {
            root: folder.to_path_buf(),
            plugin: Some(player::files(&plugin).unwrap()),
            ..Record::default()
        };
        let file = folder.join("record.json");
        fs::write(&file, serde_json::to_string(&record).unwrap()).unwrap();
        (plugin, file)
    }

    #[test]
    fn a_downloaded_mpvacious_is_removed_as_a_whole() {
        let folder = tempfile::tempdir().unwrap();
        let (plugin, record) = with_plugin(folder.path());
        undo(&record, false).unwrap();
        assert!(!plugin.exists() && !record.exists());
        let left = fs::read_dir(folder.path()).unwrap().count();
        assert_eq!(left, 1, "only the folder `scripts` is there");

        let (plugin, record) = with_plugin(folder.path());
        fs::write(plugin.join("main.lua"), "edited").unwrap();
        assert!(undo(&record, false).is_err());
        assert!(plugin.join("inner/a.lua").exists());
    }

    /// As on Windows, where a file that is in use cannot be deleted.
    #[cfg(unix)]
    #[test]
    fn a_file_that_cannot_be_deleted_does_not_stop_the_undo() {
        use std::os::unix::fs::PermissionsExt;
        let folder = tempfile::tempdir().unwrap();
        let (plugin, record) = with_plugin(folder.path());
        let set = |path: &Path, mode| {
            fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
        };
        set(&plugin.join("inner"), 0o555);
        let result = undo(&record, false);
        // So that the folder of the test can be deleted.
        for entry in fs::read_dir(folder.path()).unwrap().flatten() {
            let inner = entry.path().join("mpvacious/inner");
            if inner.exists() {
                set(&inner, 0o755);
            }
        }
        // The administrator may delete it all the same.
        if let Err(error) = result {
            assert!(error.contains("all is undone"), "{error}");
        }
        assert!(!plugin.exists() && !record.exists());
    }

    #[test]
    fn the_list_keeps_the_other_languages() {
        let old = "# Languages\r\nprofiles=subs2srs,Japanese\r\nactive=Japanese";
        let added = old.replace("se\r\n", "se,mujam\r\n");
        assert_eq!(register(Some(old), true, false).unwrap(), added);
        assert_eq!(register(Some(&added), true, false).unwrap(), added);
        assert_eq!(
            register(Some(old), true, true).unwrap(),
            added.replace("active=Japanese", "active=mujam")
        );
        assert_eq!(
            register(None, false, false).unwrap(),
            "profiles=subs2srs,mujam\nactive=mujam\n"
        );
        assert_eq!(
            register(None, true, false).unwrap(),
            "profiles=subs2srs,subs2srs_english,mujam\nactive=subs2srs\n"
        );
        for unclear in ["profiles=a\nprofiles=b", "profiles = a", "active=a,,b"] {
            assert!(register(Some(unclear), true, false).is_err(), "{unclear}");
        }
    }
}
