// SPDX-License-Identifier: AGPL-3.0-only

//! The command line: `mujam [--detach] [--sentence TEXT | TEXT…]`.

use std::ffi::OsString;
use std::io::Write;
use std::process::{Command, ExitCode, Stdio};

const HELP: &str = "\
Mujam, an Arabic dictionary for whole sentences.

mujam [TEXT…]            open the window, with this sentence
mujam --sentence TEXT    the same, for a text that can begin with a dash
mujam --detach …         do not wait until the window is closed
mujam --version

When Mujam is open already, the sentence goes to its window.
";

#[derive(Debug, Default, PartialEq)]
pub struct Arguments {
    pub sentence: Option<String>,
    pub detach: bool,
    /// What to print instead of opening the window.
    pub print: Option<String>,
}

impl Arguments {
    /// The first of the words is the program itself.
    pub fn parse<W: Into<OsString>>(words: impl IntoIterator<Item = W>) -> Result<Self, String> {
        let words: Vec<OsString> = words.into_iter().map(Into::into).collect();
        let mut parser = lexopt::Parser::from_iter(words);
        let mut arguments = Arguments::default();
        let mut text: Vec<String> = Vec::new();
        while let Some(argument) = parser.next().map_err(|e| e.to_string())? {
            match argument {
                lexopt::Arg::Long("sentence") => {
                    let value = parser.value().map_err(|e| e.to_string())?;
                    text.push(value.to_string_lossy().into_owned());
                }
                lexopt::Arg::Value(value) => text.push(value.to_string_lossy().into_owned()),
                lexopt::Arg::Long("detach") => arguments.detach = true,
                lexopt::Arg::Short('h') | lexopt::Arg::Long("help") => {
                    arguments.print = Some(HELP.into());
                }
                lexopt::Arg::Short('V') | lexopt::Arg::Long("version") => {
                    arguments.print =
                        Some(concat!("mujam ", env!("CARGO_PKG_VERSION"), "\n").into());
                }
                other => return Err(other.unexpected().to_string()),
            }
        }
        let text = text.join(" ");
        arguments.sentence = (!text.trim().is_empty()).then_some(text);
        Ok(arguments)
    }
}

/// Prints a text, also when nobody reads it.
pub fn say(text: &str, code: ExitCode) -> ExitCode {
    let _ = std::io::stdout().write_all(text.as_bytes());
    code
}

/// Starts this program once more, on its own. mpvacious waits for the command that it starts and ends it
/// together with mpv, and that must not close the dictionary.
pub fn start_again(sentence: Option<&str>) -> Result<(), String> {
    let program = crate::paths::program()?;
    let mut command = Command::new(&program);
    if let Some(sentence) = sentence {
        command.arg("--sentence").arg(sentence);
    }
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        #[expect(
            unsafe_code,
            reason = "there is no safe way to start a program in a session of its own"
        )]
        // SAFETY: between fork and exec only `setsid` is called, which is safe there.
        unsafe {
            command.pre_exec(|| {
                rustix::process::setsid()?;
                Ok(())
            });
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        command.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
    }
    let started = command.spawn();
    started
        .map(|_| ())
        .map_err(|e| format!("{}: {e}", program.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sentence(words: &[&str]) -> Option<String> {
        let words = ["mujam"].iter().chain(words);
        Arguments::parse(words).unwrap().sentence
    }

    #[test]
    fn a_sentence_comes_as_one_word_or_as_several() {
        assert_eq!(sentence(&[]), None);
        assert_eq!(sentence(&["--sentence", " "]), None);
        assert_eq!(sentence(&["ذهب", "الطلاب"]).as_deref(), Some("ذهب الطلاب"));
        // A subtitle often begins with a dash, once for each speaker.
        let subtitle = "- ذهب؟\n- نعم";
        assert_eq!(
            sentence(&["--detach", "--sentence", subtitle]).as_deref(),
            Some(subtitle)
        );
        assert!(Arguments::parse(["mujam", "--wrong"]).is_err());
    }
}
