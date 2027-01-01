// SPDX-License-Identifier: AGPL-3.0-only

//! WebKitGTK runs the page in a process of its own. This keeps that process from a known crash, and brings the
//! page back when it ends all the same.

use std::cell::RefCell;
use std::io::Write;
use std::time::{Duration, Instant};

use tauri::WebviewWindow;
use webkit2gtk::WebViewExt;

/// WebKitGTK reads the address of the accessibility bus from this variable, before it asks the desktop.
const BUS: &str = "WEBKIT_A11Y_BUS_ADDRESS";

/// So often the page is loaded again within `PERIOD`. One that ends whenever it is loaded would go on for ever.
const MAX_RELOADS: usize = 3;
const PERIOD: Duration = Duration::from_secs(60);

/// Turns off the accessibility of the page, unless the user has set the variable.
///
/// With it, WebKitGTK 2.54.6 stops at some clicks and selections in Arabic text: `selectionChanged` of
/// `AccessibilityObjectAtspi.cpp` reads its table of offsets past the end. The price is that a screen reader
/// cannot read the page.
pub fn avoid_crash() {
    if std::env::var_os(BUS).is_none() {
        #[expect(
            unsafe_code,
            reason = "WebKitGTK reads this from the environment and has no other switch"
        )]
        // SAFETY: `main` calls this first, when no other thread runs that could read the environment.
        unsafe {
            std::env::set_var(BUS, "");
        }
    }
}

/// Loads the page again when its process has ended. Without this the window stays black.
pub fn reload_after_crash(window: &WebviewWindow) -> tauri::Result<()> {
    window.with_webview(|view| {
        let ends = RefCell::new(Vec::new());
        view.inner()
            .connect_web_process_terminated(move |view, reason| {
                let _ = writeln!(
                    std::io::stderr(),
                    "mujam: the process of the page has ended: {reason:?}"
                );
                let may_reload = may_reload(&mut ends.borrow_mut(), Instant::now());
                if may_reload {
                    view.reload();
                }
            });
    })
}

/// Whether the page that has ended now is loaded again. `ends` has the times when it ended before.
fn may_reload(ends: &mut Vec<Instant>, now: Instant) -> bool {
    ends.retain(|&end| now.duration_since(end) < PERIOD);
    ends.push(now);
    ends.len() <= MAX_RELOADS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_that_always_ends_is_not_loaded_for_ever() {
        let start = Instant::now();
        let mut ends = Vec::new();
        let mut after = |seconds| may_reload(&mut ends, start + Duration::from_secs(seconds));
        // Also when it takes a while until it ends.
        assert_eq!(
            [0, 5, 10, 15, 20].map(&mut after),
            [true, true, true, false, false]
        );
        assert!(after(100));
    }
}
