// SPDX-License-Identifier: GPL-3.0-or-later

//! Compiles a downloaded morphology database, for the tests with real words:
//! `cargo run -p arabic --example compile -- morphology.db ~/.local/share/mujam/morph.idx`

use std::path::Path;

use arabic::morph::build::build;
use arabic::morph::overrides::{LEMMA_PATCHES, ROOT_OVERRIDES};

fn main() -> Result<(), String> {
    let files: Vec<String> = std::env::args().skip(1).collect();
    let [db, index] = files.as_slice() else {
        return Err("give the database and the file to make".to_string());
    };
    let (db, index) = (Path::new(db), Path::new(index));
    build(db, index, LEMMA_PATCHES, ROOT_OVERRIDES).map(|_| ())
}
