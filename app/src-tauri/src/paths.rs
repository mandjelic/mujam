// SPDX-License-Identifier: AGPL-3.0-only

//! Where the files of this program are.

use std::path::PathBuf;

/// The folder of the indexes and the Arabic database.
pub fn data() -> Result<PathBuf, String> {
    folder("MUJAM_DATA_DIR", dirs::data_local_dir())
}

/// The folder of the settings.
pub fn config() -> Result<PathBuf, String> {
    folder("MUJAM_CONFIG_DIR", dirs::config_dir())
}

/// The variable names the folder itself, for tests and for a portable copy.
fn folder(variable: &str, usual: Option<PathBuf>) -> Result<PathBuf, String> {
    if let Some(path) = std::env::var_os(variable).map(PathBuf::from) {
        if path.is_absolute() {
            return Ok(path);
        }
    }
    let usual = usual.ok_or("cannot find your home folder")?;
    Ok(usual.join("mujam"))
}

/// The program as others have to start it. An AppImage is unpacked into another folder at every start, so
/// there it is the image itself. The variables can also come from another AppImage that has started this one.
pub fn program() -> Result<PathBuf, String> {
    let program = std::env::current_exe().map_err(|e| format!("cannot find this program: {e}"))?;
    let variable = |name| std::env::var_os(name).map(PathBuf::from);
    match (variable("APPIMAGE"), variable("APPDIR")) {
        (Some(image), Some(folder)) if program.starts_with(&folder) && image.is_file() => Ok(image),
        _ => Ok(program),
    }
}
