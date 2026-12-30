//! A vendor whose every answer never ends: a success, then spaces (which no JSON or XML reader stops at) for as long as
//! the client takes them. What a test of an outbound client needs to show it reads an answer up to a most
//! (`weft_ports::read_at_most`), whoever sends it.

use std::io::Write;
use std::net::TcpStream;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use crate::redirect::serve;
use crate::time_that_ran::Limit;

/// The most a client may take of an answer without end, over the most it reads: what the two sockets hold between them.
const IN_FLIGHT: u64 = 16 * 1024 * 1024;
/// Where the vendor itself stops, so a client with no most fails its test rather than eat the machine's memory.
const ENOUGH: u64 = 256 * 1024 * 1024;

/// A vendor at [`Endless::url`] that never finishes an answer.
#[derive(Debug)]
pub struct Endless {
    /// `http://127.0.0.1:<port>`: what a client is told its vendor's API is.
    pub url: String,
    longest: Arc<AtomicU64>,
}

impl Endless {
    pub fn start() -> Self {
        let longest = Arc::new(AtomicU64::new(0));
        let most = Arc::clone(&longest);
        let url = serve(move |_, stream| {
            most.fetch_max(send(stream), Ordering::SeqCst);
        });
        Self { url, longest }
    }

    /// Fails when nothing was asked, or when the client took more of an answer than `most` bytes and what was in flight.
    pub fn assert_cut_off_at(&self, most: u64) {
        // The vendor notices the client has gone as its next write fails, which is just after the client's own call ends.
        let limit = Limit::of_real_time(Duration::from_secs(10));
        while self.longest.load(Ordering::SeqCst) == 0 && !limit.is_over() {
            std::thread::sleep(Duration::from_millis(5));
        }
        let taken = self.longest.load(Ordering::SeqCst);
        assert!(taken > 0, "the client asked nothing, or is still reading");
        assert!(
            taken <= most + IN_FLIGHT,
            "the client took {taken} bytes of an answer it may read {most} of"
        );
    }
}

/// Sends until the client hangs up, and says how much went.
fn send(stream: &mut TcpStream) -> u64 {
    let head = "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\nconnection: close\r\n\r\n";
    let mut sent = 0;
    if stream.write_all(head.as_bytes()).is_err() {
        return sent;
    }
    let spaces = [b' '; 64 * 1024];
    while sent < ENOUGH && stream.write_all(&spaces).is_ok() {
        sent += spaces.len() as u64;
    }
    sent
}
