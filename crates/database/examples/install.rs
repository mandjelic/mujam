// SPDX-License-Identifier: AGPL-3.0-only

//! Downloads and compiles the Arabic database, also for the tests with real words:
//! `cargo run --release -p database --example install -- ~/.local/share/mujam`

use std::io::{self, Write};
use std::path::Path;

fn main() -> Result<(), String> {
    let folder = std::env::args().nth(1).ok_or("give a folder")?;
    database::install(Path::new(&folder), &|progress| {
        let _ = writeln!(io::stdout(), "{progress:?}");
    })
}
