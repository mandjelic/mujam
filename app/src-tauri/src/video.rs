// SPDX-License-Identifier: AGPL-3.0-only

use mpv::Options;

use crate::paths;
use crate::settings::Settings;
use crate::state::State;

pub fn options(state: &State, settings: &Settings, activate: bool) -> Result<Options, String> {
    Ok(Options {
        mpv: settings.video.mpv.clone(),
        config_dir: settings.video.config_dir.clone(),
        program: paths::program()?,
        record: state.data_dir.join("video-setup.json"),
        activate,
    })
}
