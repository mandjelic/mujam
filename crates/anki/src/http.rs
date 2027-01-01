// SPDX-License-Identifier: GPL-3.0-or-later

//! One JSON message for each connection to AnkiConnect on this computer. It always answers with a fixed
//! Content-Length. Don't follow redirects and don't use proxies.

use std::fmt;
use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::time::{Duration, Instant};

use httparse::{Header, Response, EMPTY_HEADER};
use serde_json::{json, Value};

const MAX_HEADERS: usize = 16 * 1024;
const MAX_BODY: usize = 16 * 1024 * 1024;
/// AnkiConnect reads a request in small pieces and goes through all of it after each one, while Anki stands
/// still. That takes a second for a megabyte and very long for some more.
const MAX_REQUEST: usize = 2 * 1024 * 1024;
/// Anki answers only between two of its own steps, and a sync or a large import can take a while.
const TIMEOUT: Duration = Duration::from_secs(10);

/// Why a request to Anki failed. The reader has to know whether a card can have been saved all the same.
#[derive(Clone, Debug, PartialEq)]
pub enum Failure {
    /// The request never reached Anki.
    NotSent(String),
    /// Anki has answered that it did not do it.
    Refused(String),
    /// The request was sent, but there was no usable answer. Anki may have carried it out.
    NoAnswer(String),
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Failure::NotSent(message) | Failure::Refused(message) => f.write_str(message),
            Failure::NoAnswer(message) => write!(
                f,
                "{message}. The request may have arrived: look in Anki before you try again"
            ),
        }
    }
}

impl std::error::Error for Failure {}

fn address(port: u16) -> SocketAddr {
    (Ipv4Addr::LOCALHOST, port).into()
}

fn io_error(error: std::io::Error) -> String {
    match error.kind() {
        ErrorKind::WouldBlock | ErrorKind::TimedOut => "Anki did not answer in time".into(),
        _ => error.to_string(),
    }
}

fn header<'a>(headers: &[Header<'a>], name: &str) -> Result<Option<&'a str>, String> {
    let mut matches = headers.iter().filter(|h| h.name.eq_ignore_ascii_case(name));
    let Some(first) = matches.next() else {
        return Ok(None);
    };
    if matches.next().is_some() {
        return Err(format!("duplicate HTTP {name}"));
    }
    std::str::from_utf8(first.value)
        .map(Some)
        .map_err(|_| "invalid HTTP header".into())
}

fn length(headers: &[Header<'_>]) -> Result<usize, String> {
    if header(headers, "Transfer-Encoding")?.is_some() {
        return Err("unsupported HTTP transfer encoding".into());
    }
    header(headers, "Content-Length")?
        .and_then(|s| s.parse().ok())
        .filter(|&n| n <= MAX_BODY)
        .ok_or_else(|| "missing, invalid or excessive Content-Length".into())
}

fn time_left(deadline: Instant) -> Result<Duration, String> {
    deadline
        .checked_duration_since(Instant::now())
        .filter(|left| !left.is_zero())
        .ok_or_else(|| "Anki did not answer in time".into())
}

/// The time limit of a stream is for each piece that it takes, so it is set again for every one.
fn send(stream: &mut TcpStream, mut rest: &[u8], deadline: Instant) -> Result<(), String> {
    while !rest.is_empty() {
        let left = time_left(deadline)?;
        stream.set_write_timeout(Some(left)).map_err(io_error)?;
        match stream.write(rest) {
            Ok(0) => return Err("the connection was closed".into()),
            Ok(sent) => rest = &rest[sent..],
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(error) => return Err(io_error(error)),
        }
    }
    Ok(())
}

fn read_message(
    stream: &mut TcpStream,
    deadline: Instant,
    headers: impl FnOnce(&[u8]) -> Result<usize, String>,
) -> Result<Value, String> {
    let mut data = Vec::new();
    let mut chunk = [0; 8192];
    let mut receive = |data: &mut Vec<u8>| -> Result<(), String> {
        let left = time_left(deadline)?;
        stream.set_read_timeout(Some(left)).map_err(io_error)?;
        let n = stream.read(&mut chunk).map_err(io_error)?;
        if n == 0 {
            return Err("incomplete HTTP message".into());
        }
        data.extend_from_slice(&chunk[..n]);
        Ok(())
    };
    let end = loop {
        let start = data.len().saturating_sub(3);
        receive(&mut data)?;
        if let Some(pos) = data[start..].windows(4).position(|s| s == b"\r\n\r\n") {
            break start + pos + 4;
        }
        if data.len() >= MAX_HEADERS {
            return Err("HTTP headers too large".into());
        }
    };
    if end > MAX_HEADERS {
        return Err("HTTP headers too large".into());
    }
    let size = headers(&data[..end])?;
    while data.len() < end + size {
        receive(&mut data)?;
    }
    serde_json::from_slice(&data[end..end + size]).map_err(|_| "invalid JSON".into())
}

/// Sends a request and waits for its answer.
pub(crate) fn ask(port: u16, action: &str, params: Value) -> Result<Value, Failure> {
    ask_within(port, action, params, TIMEOUT)
}

fn ask_within(port: u16, action: &str, params: Value, timeout: Duration) -> Result<Value, Failure> {
    let deadline = Instant::now() + timeout;
    let address = address(port);
    let body = json!({"action": action, "version": 6, "params": params}).to_string();
    if body.len() > MAX_REQUEST {
        return Err(Failure::NotSent("the card is too large for Anki".into()));
    }
    let mut stream = TcpStream::connect_timeout(&address, timeout).map_err(|_| {
        Failure::NotSent(format!(
            "cannot reach Anki on port {port}. Open Anki and check that the add-on AnkiConnect is installed"
        ))
    })?;
    let lost = |error: String| Failure::NoAnswer(format!("{error} ({action})"));
    let request = format!("POST / HTTP/1.1\r\nHost: {address}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
    send(&mut stream, request.as_bytes(), deadline).map_err(lost)?;
    let mut answer = read_message(&mut stream, deadline, |bytes| {
        let mut headers = [EMPTY_HEADER; 32];
        let mut response = Response::new(&mut headers);
        let complete = response
            .parse(bytes)
            .is_ok_and(|status| status.is_complete());
        if !complete || response.code != Some(200) {
            return Err("this is not the answer of AnkiConnect".into());
        }
        length(response.headers)
    })
    .map_err(lost)?;
    match answer.get("error") {
        Some(Value::Null) if answer.get("result").is_some() => Ok(answer["result"].take()),
        Some(Value::String(error)) => Err(Failure::Refused(format!("Anki: {error}"))),
        _ => Err(lost("this is not the answer of AnkiConnect".into())),
    }
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;
    use std::thread;

    use super::*;

    /// Answers one request with this text, and returns what `ask` made of it.
    #[expect(clippy::panic_in_result_fn, reason = "this is a part of a test")]
    fn answered(reply: &'static str) -> Result<Value, Failure> {
        let listener = TcpListener::bind(address(0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let request = read_message(&mut stream, Instant::now() + TIMEOUT, |bytes| {
                let mut headers = [EMPTY_HEADER; 32];
                let mut request = httparse::Request::new(&mut headers);
                assert!(request.parse(bytes).unwrap().is_complete());
                length(request.headers)
            });
            stream.write_all(reply.as_bytes()).unwrap();
            request.unwrap()
        });
        let result = ask_within(port, "version", json!({}), Duration::from_millis(500));
        let request = server.join().unwrap();
        assert_eq!(
            request,
            json!({"action": "version", "version": 6, "params": {}})
        );
        result
    }

    #[test]
    fn answers_and_errors_are_told_apart() {
        let ok = "HTTP/1.1 200 OK\r\nContent-Length: 26\r\n\r\n{\"result\": 6, \"error\":null}";
        // The stated length cuts the message off, so it is no JSON.
        assert!(matches!(answered(ok), Err(Failure::NoAnswer(_))));
        let ok = "HTTP/1.1 200 OK\r\ncontent-length: 27\r\n\r\n{\"result\": 6,\"error\": null}";
        assert_eq!(answered(ok), Ok(json!(6)));
        let refused =
            "HTTP/1.1 200 OK\r\nContent-Length: 30\r\n\r\n{\"result\":null,\"error\":\"busy\"}";
        assert_eq!(
            answered(refused),
            Err(Failure::Refused("Anki: busy".into()))
        );
        for lost in ["", "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n"] {
            assert!(
                matches!(answered(lost), Err(Failure::NoAnswer(_))),
                "{lost}"
            );
        }
    }

    #[test]
    fn a_request_that_is_too_large_is_not_sent() {
        let listener = TcpListener::bind(address(0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let result = ask(port, "addNote", json!("a".repeat(MAX_REQUEST)));
        assert!(matches!(result, Err(Failure::NotSent(_))), "{result:?}");
        assert!(listener.accept().is_err());
    }

    #[test]
    fn sending_ends_at_the_deadline() {
        let listener = TcpListener::bind(address(0)).unwrap();
        let mut stream = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (mut other, _) = listener.accept().unwrap();
        // It always takes a little, so no single piece waits for long.
        let reader = thread::spawn(move || {
            let mut piece = [0; 4096];
            while other.read(&mut piece).is_ok_and(|length| length > 0) {
                thread::sleep(Duration::from_millis(20));
            }
        });
        let start = Instant::now();
        let request = vec![0; 64 * 1024 * 1024];
        let sent = send(&mut stream, &request, start + Duration::from_millis(300));
        // Windows takes all of it at once. There the wait for the answer ends at the same deadline.
        assert!(sent.is_err() || cfg!(windows));
        assert!(start.elapsed() < Duration::from_secs(5));
        drop(stream);
        drop(reader);
    }

    #[test]
    fn a_closed_anki_has_not_got_the_request() {
        let port = {
            let listener = TcpListener::bind(address(0)).unwrap();
            listener.local_addr().unwrap().port()
        };
        let result = ask(port, "version", json!({}));
        assert!(matches!(result, Err(Failure::NotSent(_))), "{result:?}");
    }
}
