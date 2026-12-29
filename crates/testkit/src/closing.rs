//! A vendor that closes its connection just as a call arrives on it: the call is in its socket and was never read, so
//! the client gets "Connection reset by peer" and cannot tell whether what it asked was done. A vendor that lets go of
//! an idle connection does this to a client that kept it. What a test of an outbound client needs to show that it
//! writes no call on such a connection, and sends none a second time.

use std::io::{BufReader, Read, Write};
use std::net::TcpStream;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;

use crate::redirect::{listen, read_head};

/// The most a test's request line has.
const FIRST_LINE: usize = 1024;

/// A vendor at [`Closing::url`] that answers so many calls on each connection, and closes it on the next one.
#[derive(Debug)]
pub struct Closing {
    /// `http://127.0.0.1:<port>`: what a client is told its vendor's API is.
    pub url: String,
    arrived: Arc<Mutex<Vec<String>>>,
}

impl Closing {
    /// Answers `answers` calls on each connection with `body`, keeping it open, and closes it on the call after them.
    /// None: every call is lost.
    pub fn after(answers: usize, body: &'static str) -> Self {
        let arrived = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&arrived);
        let url = listen(move |stream| {
            let kept = Arc::clone(&kept);
            // Each connection apart: a client may hold one open while it makes the next.
            thread::spawn(move || serve(stream, answers, body, &kept));
        });
        Self { url, arrived }
    }

    /// Each call that arrived, answered or lost, in order: its method and path.
    pub fn arrived(&self) -> Vec<String> {
        self.arrived.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

fn serve(mut stream: TcpStream, answers: usize, body: &str, arrived: &Mutex<Vec<String>>) {
    let mut left = answers;
    // Looked at, not read: a socket closed with something unread in it resets the connection.
    while let Some(call) = next_call(&stream) {
        arrived.lock().unwrap_or_else(PoisonError::into_inner).push(call);
        if left == 0 {
            return;
        }
        left -= 1;
        read_whole(&stream);
        let answer = format!(
            "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{body}",
            body.len()
        );
        // A client that hung up has nothing more to learn.
        let _ = stream.write_all(answer.as_bytes());
    }
}

/// The method and path of the call that waits in the socket, left there; none once the client has hung up.
fn next_call(stream: &TcpStream) -> Option<String> {
    let mut seen = [0; FIRST_LINE];
    let length = stream.peek(&mut seen).ok().filter(|length| *length > 0)?;
    let text = String::from_utf8_lossy(seen.get(..length)?).into_owned();
    Some(text.split(' ').take(2).collect::<Vec<_>>().join(" "))
}

/// Takes the call out of the socket, its body too: one left there would pass for the next call.
fn read_whole(stream: &TcpStream) {
    let mut reader = BufReader::new(stream);
    let head = read_head(&mut reader).to_ascii_lowercase();
    let length = head.lines().find_map(|line| line.strip_prefix("content-length:")?.trim().parse().ok());
    let _ = std::io::copy(&mut reader.take(length.unwrap_or(0)), &mut std::io::sink());
}
