// SPDX-License-Identifier: AGPL-3.0-only

//! The user's dictionaries: `library::Library` finds them in folders and keeps their indexes, and
//! `lookup` has its functions that look words up.

pub mod data;
pub mod dsl;
pub mod encoding;
mod files;
pub mod fit;
pub mod format;
pub mod html;
pub mod index;
pub mod library;
pub mod lookup;
pub mod mdict;
pub mod reader;
pub mod stardict;

/// The stylesheet for articles that the program has made into HTML itself. It also has the signs for
/// sounds.
pub const STYLE: &str = include_str!("style.css");
