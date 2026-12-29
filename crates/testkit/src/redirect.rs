//! A vendor that answers every request with a redirect to another address (302, which a client follows for any
//! method), and the address it points at, which keeps what reached it: what a test of an outbound client needs to
//! show it follows no redirect off its own host (decision 0111). Plain threads and `std::net`, so a test needs no
//! runtime of its own.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;

/// A vendor at [`Redirecting::url`] whose every answer is `302` to [`Redirecting::elsewhere`].
#[derive(Debug)]
pub struct Redirecting {
    /// `http://127.0.0.1:<port>`: what a client is told its vendor's API is.
    pub url: String,
    elsewhere: Arc<Mutex<Vec<String>>>,
    elsewhere_url: String,
}

impl Redirecting {
    /// Starts both: the vendor, and the address its redirects name, on ports of their own.
    pub fn start() -> Self {
        let elsewhere = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&elsewhere);
        let elsewhere_url = serve(move |head, stream| {
            kept.lock().unwrap_or_else(PoisonError::into_inner).push(head);
            answer(stream, "200 OK", "", "{}");
        });
        let location = format!("{elsewhere_url}/elsewhere");
        let url = serve(move |_, stream| {
            answer(stream, "302 Found", &format!("location: {location}\r\n"), "");
        });
        Self { url, elsewhere, elsewhere_url }
    }

    /// Where the redirects lead.
    pub fn elsewhere(&self) -> &str {
        &self.elsewhere_url
    }

    /// Each request that reached the address the redirects name: its request line and headers, as sent.
    pub fn reached_elsewhere(&self) -> Vec<String> {
        self.elsewhere.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Fails, saying what was sent, when anything reached the address the redirects name.
    pub fn assert_nothing_followed(&self) {
        let reached = self.reached_elsewhere();
        assert!(
            reached.is_empty(),
            "the client followed a redirect off its vendor's host and sent:\n{}",
            reached.join("\n")
        );
    }
}

/// Listens on a port of its own and hands each request's head to `each`, one connection at a time.
pub(crate) fn serve(each: impl Fn(String, &mut TcpStream) + Send + 'static) -> String {
    listen(move |mut stream| {
        let head = read_head(&mut BufReader::new(&stream));
        each(head, &mut stream);
    })
}

/// Listens on a port of its own and hands each connection to `each`, one at a time; the address it listens at.
pub(crate) fn listen(each: impl Fn(TcpStream) + Send + 'static) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port for the stand-in");
    let url = format!("http://{}", listener.local_addr().expect("its address"));
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { continue };
            each(stream);
        }
    });
    url
}

/// The request line and headers, up to the blank line that ends them; a body is left unread.
pub(crate) fn read_head(reader: &mut impl BufRead) -> String {
    let mut head = String::new();
    loop {
        let mut line = String::new();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) if line == "\r\n" || line == "\n" => break,
            Ok(_) => head.push_str(&line),
        }
    }
    head
}

fn answer(stream: &mut TcpStream, status: &str, headers: &str, body: &str) {
    let answer = format!(
        "HTTP/1.1 {status}\r\n{headers}content-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    );
    // A client that hung up has nothing more to learn.
    let _ = stream.write_all(answer.as_bytes());
}
