// SPDX-License-Identifier: AGPL-3.0-only

//! WebKitGTK runs the page in a process of its own. This keeps that process from a known crash, and brings the
//! page back when it ends all the same.

use std::cell::Cell;
use std::io::Write;
use std::time::{Duration, Instant};

use tauri::WebviewWindow;
use webkit2gtk::WebViewExt;

/// WebKitGTK reads the address of the accessibility bus from this variable, before it asks the desktop.
const BUS: &str = "WEBKIT_A11Y_BUS_ADDRESS";

/// Turns off the accessibility of the page, unless the user has set the variable.
///
/// With it, WebKitGTK 2.54.6 stops at some clicks and selections in Arabic text: `selectionChanged` of
/// `AccessibilityObjectAtspi.cpp` reads its table of offsets past the end. The price is that a screen reader
/// cannot read the page.
pub fn avoid_crash() {
    if std::env::var_os(BUS).is_none() {
        // SAFETY: `main` calls this first, when no other thread runs that could read the environment.
        unsafe { std::env::set_var(BUS, "") };
    }
}

/// Loads the page again when its process has ended. Without this the window stays black.
pub fn reload_after_crash(window: &WebviewWindow) -> tauri::Result<()> {
    window.with_webview(|view| {
        let last = Cell::new(None::<Instant>);
        view.inner()
            .connect_web_process_terminated(move |view, reason| {
                let _ = writeln!(
                    std::io::stderr(),
                    "mujam: the process of the page has ended: {reason:?}"
                );
                // A page that ends as soon as it is loaded would go on for ever.
                let is_again = last
                    .replace(Some(Instant::now()))
                    .is_some_and(|last| last.elapsed() < Duration::from_secs(3));
                if !is_again {
                    view.reload();
                }
            });
    })
}
