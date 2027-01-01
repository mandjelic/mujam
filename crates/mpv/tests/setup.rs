// SPDX-License-Identifier: GPL-3.0-or-later

//! The set-up on a folder that stands for the one of mpv.

#![expect(
    clippy::unwrap_used,
    reason = "these are tests, and so are their helpers"
)]

use std::fs;
use std::path::PathBuf;

use mpv::{check, set_up, undo, Options};
use tempfile::TempDir;

struct Home {
    folder: TempDir,
    options: Options,
}

impl Home {
    fn new() -> Home {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().join("mpv");
        for name in ["scripts/mpvacious", "script-opts"] {
            fs::create_dir_all(root.join(name)).unwrap();
        }
        fs::write(root.join("scripts/mpvacious/main.lua"), "existing").unwrap();
        let player = folder.path().join("mpv.exe");
        fs::write(&player, "").unwrap();
        fs::write(folder.path().join("mujam"), "").unwrap();
        let options = Options {
            mpv: Some(player),
            config_dir: Some(root),
            program: folder.path().join("mujam"),
            record: folder.path().join("data/video.json"),
            activate: false,
        };
        Home { folder, options }
    }

    fn file(&self, name: &str) -> PathBuf {
        self.folder.path().join("mpv/script-opts").join(name)
    }

    /// Puts the program into another folder.
    fn move_program(&mut self, name: &str) {
        let program = self.folder.path().join(name).join("mujam");
        fs::create_dir_all(program.parent().unwrap()).unwrap();
        fs::write(&program, "").unwrap();
        self.options.program = program;
    }

    fn script(&self) -> PathBuf {
        self.folder.path().join("mpv/scripts/mujam.lua")
    }

    fn set_up(&self, preview: bool) -> Result<Vec<String>, String> {
        set_up(&self.options, &anki::Settings::default(), preview)
    }
}

#[test]
fn other_profiles_survive_the_set_up_and_its_undo() {
    let mut home = Home::new();
    let list = home.file("subs2srs_profiles.conf");
    let original = "# Languages\r\nprofiles=subs2srs,Japanese\r\nactive=Japanese";
    fs::write(&list, original).unwrap();

    home.set_up(true).unwrap();
    assert_eq!(fs::read_to_string(&list).unwrap(), original);
    assert!(!home.file("mujam.conf").exists() && !home.options.record.exists());

    for _ in 0..2 {
        home.set_up(false).unwrap();
        let text = fs::read_to_string(&list).unwrap();
        assert_eq!(text, original.replace("Japanese\r", "Japanese,mujam\r"));
    }
    home.options.activate = true;
    home.set_up(false).unwrap();
    assert!(fs::read_to_string(&list).unwrap().ends_with("active=mujam"));

    undo(&home.options.record, true).unwrap();
    assert!(home.file("mujam.conf").exists() && home.script().exists());
    undo(&home.options.record, false).unwrap();
    assert!(!home.file("mujam.conf").exists() && !home.options.record.exists());
    assert!(!home.script().exists());
    assert_eq!(fs::read_to_string(&list).unwrap(), original);
    let plugin = home.folder.path().join("mpv/scripts/mpvacious/main.lua");
    assert!(plugin.exists());
}

/// The disk can be full or the program can end between the record and the files.
#[test]
fn a_set_up_that_was_broken_off_can_be_repeated_and_undone() {
    let mut home = Home::new();
    let list = "profiles=subs2srs,Japanese\nactive=Japanese\n";
    fs::write(home.file("subs2srs_profiles.conf"), list).unwrap();
    home.set_up(false).unwrap();
    let files = ["mujam.conf", "subs2srs_profiles.conf"].map(|name| home.file(name));
    let before = files.each_ref().map(|file| fs::read(file).unwrap());
    home.move_program("moved");
    home.options.activate = true;
    let change_and_break_off = || {
        home.set_up(false).unwrap();
        for (file, text) in files.iter().zip(&before) {
            assert_ne!(&fs::read(file).unwrap(), text);
            fs::write(file, text).unwrap();
        }
    };
    change_and_break_off();
    change_and_break_off();
    undo(&home.options.record, false).unwrap();
    assert!(!files[0].exists());
    assert_eq!(fs::read_to_string(&files[1]).unwrap(), list);
}

/// An update can move the program, and the reader can choose another deck.
#[test]
fn a_new_set_up_renews_its_own_profile_but_not_an_edited_one() {
    let mut home = Home::new();
    home.set_up(false).unwrap();
    home.move_program("newer");
    home.set_up(false).unwrap();
    let profile = home.file("mujam.conf");
    let text = fs::read_to_string(&profile).unwrap();
    assert!(text.contains("newer"), "{text}");

    fs::write(&profile, "edited").unwrap();
    home.move_program("newest");
    home.set_up(false).unwrap();
    assert_eq!(fs::read_to_string(&profile).unwrap(), "edited");

    assert!(undo(&home.options.record, false).is_err());
    assert_eq!(fs::read_to_string(&profile).unwrap(), "edited");
    assert!(home.file("subs2srs_profiles.conf").exists());
}

#[test]
fn an_unclear_list_or_a_missing_player_changes_nothing() {
    let home = Home::new();
    let list = home.file("subs2srs_profiles.conf");
    fs::write(&list, "profiles=a\nprofiles=b").unwrap();
    assert!(home.set_up(false).is_err());
    fs::remove_file(&list).unwrap();
    fs::remove_file(home.options.mpv.as_ref().unwrap()).unwrap();
    assert!(home.set_up(false).is_err());
    assert!(!list.exists() && !home.file("mujam.conf").exists());
    assert!(!home.options.record.exists());
}

/// On Linux the path of a running program has ` (deleted)` at its end after an update.
#[test]
fn a_program_that_is_gone_is_not_written_into_the_profile() {
    let mut home = Home::new();
    home.options.program = home.folder.path().join("mujam (deleted)");
    assert!(home.set_up(false).is_err());
    assert!(!home.file("mujam.conf").exists() && !home.options.record.exists());
}

#[cfg(unix)]
#[test]
fn the_list_stays_readable_for_others() {
    use std::os::unix::fs::PermissionsExt;
    let home = Home::new();
    let list = home.file("subs2srs_profiles.conf");
    fs::write(&list, "profiles=Japanese\nactive=Japanese\n").unwrap();
    fs::set_permissions(&list, fs::Permissions::from_mode(0o644)).unwrap();
    home.set_up(false).unwrap();
    assert!(fs::read_to_string(&list).unwrap().contains("mujam"));
    assert_eq!(
        fs::metadata(&list).unwrap().permissions().mode() & 0o777,
        0o644
    );
}

#[cfg(unix)]
#[test]
fn a_linked_list_is_not_replaced() {
    let home = Home::new();
    let target = home.folder.path().join("shared.conf");
    fs::write(&target, "profiles=Japanese\nactive=Japanese\n").unwrap();
    std::os::unix::fs::symlink(&target, home.file("subs2srs_profiles.conf")).unwrap();
    assert!(home.set_up(false).is_err());
    assert!(!home.file("mujam.conf").exists());
}

#[test]
fn the_check_says_what_is_missing() {
    let home = Home::new();
    let ok = |name: &str| {
        let checks = check(&home.options).unwrap();
        let found = checks.iter().find(|check| check.name.contains(name));
        let found = found.unwrap_or_else(|| panic!("{name}: {checks:?}"));
        assert_eq!(found.ok, found.advice.is_empty());
        found.ok
    };
    assert!(ok("mpvacious") && !ok("Profile for mujam") && !ok("list"));
    home.set_up(false).unwrap();
    assert!(ok("Profile for mujam") && ok("list") && ok("this mujam") && ok("active"));
}

/// A set-up from before there was the script left a record without it.
#[test]
fn an_older_set_up_gets_the_script() {
    let home = Home::new();
    home.set_up(false).unwrap();
    fs::remove_file(home.script()).unwrap();
    let text = fs::read_to_string(&home.options.record).unwrap();
    let mut record: serde_json::Value = serde_json::from_str(&text).unwrap();
    record.as_object_mut().unwrap().remove("script").unwrap();
    fs::write(&home.options.record, record.to_string()).unwrap();

    home.set_up(false).unwrap();
    assert!(home.script().exists());
    undo(&home.options.record, false).unwrap();
    assert!(!home.script().exists());
}
