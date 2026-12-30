//! The control plane stops gracefully when systemd stops it, with SIGTERM, as it does for a terminal's SIGINT: what is
//! in flight is answered, and it leaves with status 0. The real binary, started as systemd starts it.
#![cfg(test)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use weft_testkit::time_that_ran::Limit;

const TOKEN: &str = "the-operator-token-of-this-test-and-no-other";

/// The control plane's process, killed if the test ends before it does.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _killed = self.0.kill();
        let _reaped = self.0.wait();
    }
}

impl Running {
    /// Waits up to 30 s for the process to leave.
    fn left(&mut self) -> ExitStatus {
        let limit = Limit::of(Duration::from_secs(30));
        loop {
            if let Some(status) = self.0.try_wait().unwrap() {
                return status;
            }
            assert!(!limit.is_over(), "the control plane was still running 30 s after it was stopped");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

/// The control plane with its data in memory, on a port of its own; what it says, line by line; and where it serves.
fn started() -> (Running, Receiver<String>, String) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_weft-control-plane"))
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("WEFT_TOKEN", TOKEN)
        .env("WEFT_LISTEN", "127.0.0.1:0")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let stderr = child.stderr.take().unwrap();
    let running = Running(child);
    let (send, lines) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            eprintln!("control plane: {line}");
            if send.send(line).is_err() {
                return;
            }
        }
    });
    let address = said(&lines, "weft control plane on http://");
    (running, lines, address)
}

/// What follows `start` on the first line that begins with it, within 30 s.
fn said(lines: &Receiver<String>, start: &str) -> String {
    loop {
        match Limit::of(Duration::from_secs(30)).recv(lines) {
            Ok(line) => {
                if let Some(rest) = line.strip_prefix(start) {
                    return rest.to_owned();
                }
            }
            Err(error) => panic!("the control plane never said {start:?}: {error}"),
        }
    }
}

#[test]
fn sigterm_answers_the_request_in_flight_and_leaves_with_status_0() {
    let (mut running, lines, address) = started();
    let body = r#"{"name":"shop","repo":"acme/shop"}"#;
    let mut call = TcpStream::connect(&address).unwrap();
    call.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
    write!(
        call,
        "POST /v1/projects HTTP/1.1\r\nHost: {address}\r\nAuthorization: Bearer {TOKEN}\r\n\
         Content-Type: application/json\r\nContent-Length: {}\r\nExpect: 100-continue\r\nConnection: close\r\n\r\n",
        body.len()
    )
    .unwrap();
    // The server says 100 Continue once the handler reads the body: from here the request is in flight.
    let mut answer = BufReader::new(call.try_clone().unwrap());
    let mut first = String::new();
    answer.read_line(&mut first).unwrap();
    assert!(first.starts_with("HTTP/1.1 100"), "{first:?}");
    let mut blank = String::new();
    answer.read_line(&mut blank).unwrap();

    let pid = running.0.id().to_string();
    assert!(Command::new("kill").args(["-TERM", &pid]).status().unwrap().success());
    said(&lines, "weft control plane stopping");
    call.write_all(body.as_bytes()).unwrap();
    let mut rest = String::new();
    answer.read_to_string(&mut rest).unwrap();
    assert!(rest.starts_with("HTTP/1.1 201"), "the request in flight was not answered: {rest:?}");
    let status = running.left();
    assert!(status.success(), "{status:?}");
}
