// SPDX-License-Identifier: AGPL-3.0-only

//! The pictures, styles and sounds of the dictionaries, as the web view asks for them.

use std::borrow::Cow;
use std::panic::{self, AssertUnwindSafe};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;

use percent_encoding::percent_decode_str;
use tauri::http::{header, Response, StatusCode};

use crate::state::State;

/// How the library begins the addresses of files. A sound has one of its own, so that a click on it can be
/// told from one on another file.
const KINDS: [&str; 2] = ["res", "sound"];

/// The beginning of an address that the web view can load. On Windows it knows no addresses of our own, so
/// Tauri answers for a host with the name of the scheme.
const IN_PAGE: &str = if cfg!(windows) {
    "http://mujam.localhost/"
} else {
    "mujam://localhost/"
};

/// So many files are read at the same time. An entry can ask for thousands, and each can be large.
const READERS: usize = 4;

type Job = Box<dyn FnOnce() + Send>;

/// The threads that read the files. What they have no time for yet waits.
pub struct Readers(Sender<Job>);

impl Readers {
    pub fn start() -> Readers {
        let (sender, jobs) = mpsc::channel::<Job>();
        let jobs = Arc::new(Mutex::new(jobs));
        for _ in 0..READERS {
            let jobs = Arc::clone(&jobs);
            thread::spawn(move || loop {
                let job = jobs.lock().unwrap_or_else(PoisonError::into_inner).recv();
                let Ok(job) = job else { break };
                // A panic may not end the thread, or nobody is left to read the other files.
                let _ = panic::catch_unwind(AssertUnwindSafe(job));
            });
        }
        Readers(sender)
    }

    /// Calls `respond` with what `answer` gives. The web view waits for ever without a response, so there is
    /// one after a panic too.
    pub fn read(
        &self,
        answer: impl FnOnce() -> Response<Vec<u8>> + Send + 'static,
        respond: impl FnOnce(Response<Vec<u8>>) + Send + 'static,
    ) {
        let job = move || {
            let answer = panic::catch_unwind(AssertUnwindSafe(answer));
            respond(answer.unwrap_or_else(|_| {
                let mut response = Response::new(Vec::new());
                *response.status_mut() = StatusCode::INTERNAL_SERVER_ERROR;
                response
            }));
        };
        // It fails only without the threads, and they run as long as the program.
        let _ = self.0.send(Box::new(job));
    }
}

/// The HTML of an entry, or a stylesheet, with addresses that the web view can load.
pub fn for_page(html: &str) -> String {
    KINDS.iter().fold(html.to_string(), |html, kind| {
        html.replace(&format!("mujam://{kind}/"), &format!("{IN_PAGE}{kind}/"))
    })
}

/// The dictionary and the file in it that the path of an address stands for: `/res/<id>/<path>`.
pub fn place(path: &str) -> Option<(String, String)> {
    let (kind, rest) = path.strip_prefix('/')?.split_once('/')?;
    let (id, file) = rest.split_once('/').filter(|_| KINDS.contains(&kind))?;
    let decode = |text| {
        percent_decode_str(text)
            .decode_utf8()
            .ok()
            .map(Cow::into_owned)
    };
    Some((decode(id)?, decode(file)?))
}

/// The path of an address in the page.
pub fn path_of(address: &str) -> Option<&str> {
    // It begins with the last character of `IN_PAGE`.
    address
        .starts_with(IN_PAGE)
        .then(|| &address[IN_PAGE.len() - 1..])
}

pub fn answer(state: &State, path: &str) -> Response<Vec<u8>> {
    let found = place(path).and_then(|(id, file)| state.library.resource(&id, &file));
    let (status, mime, bytes) = match found {
        Some((bytes, mime @ "text/css")) => {
            let css = for_page(&String::from_utf8_lossy(&bytes));
            (StatusCode::OK, mime, css.into_bytes())
        }
        Some((bytes, mime)) => (StatusCode::OK, mime, bytes),
        None => (StatusCode::NOT_FOUND, "text/plain", Vec::new()),
    };
    let response = Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, mime)
        // The page reads a sound with `fetch`, and a font from another origin needs this as well.
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
        .header("X-Content-Type-Options", "nosniff")
        .body(bytes);
    response.unwrap_or_else(|_| Response::new(Vec::new()))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn every_file_has_an_answer() {
        let readers = Readers::start();
        let (sender, answers) = mpsc::channel();
        for number in 0..40 {
            let sender = sender.clone();
            let answer = move || {
                assert!(number % 2 == 0, "a broken file");
                Response::new(Vec::new())
            };
            readers.read(answer, move |response| {
                sender.send(response.status()).unwrap();
            });
        }
        let wait = || answers.recv_timeout(Duration::from_secs(10)).unwrap();
        let found: Vec<StatusCode> = (0..40).map(|_| wait()).collect();
        let good = found.iter().filter(|status| status.is_success()).count();
        assert_eq!(good, 20);
    }

    #[test]
    fn an_address_leads_back_to_the_file() {
        let html = for_page("<img src=\"mujam://res/ab12/img/%D9%83%20x.png\">");
        let address = html.split('"').nth(1).unwrap();
        let path = path_of(address).unwrap();
        assert_eq!(place(path), Some(("ab12".into(), "img/ك x.png".into())));
        let sound = for_page("mujam://sound/ab12/a.mp3");
        let sound = place(path_of(&sound).unwrap());
        assert_eq!(sound, Some(("ab12".into(), "a.mp3".into())));
        for wrong in ["/res/ab12", "/other/a/b", "/res/a/%ff"] {
            assert_eq!(place(wrong), None, "{wrong}");
        }
        assert_eq!(path_of("https://site.example/res/a/b"), None);
    }
}
