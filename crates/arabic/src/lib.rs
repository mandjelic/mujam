// SPDX-License-Identifier: GPL-3.0-or-later

//! What Mujam knows about Arabic: it splits a text into words, takes each word apart, and says which of
//! its dictionary forms and roots the user's dictionaries have. Copied from gd-arabic 0.2.2.

pub mod container;
pub mod forms;
pub mod headwords;
mod marks;
pub mod morph;
mod nisba;
pub mod order;
mod order_tables;
pub mod readings;
pub mod resolve;
pub mod roots;
pub mod sentence;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
pub mod text;
