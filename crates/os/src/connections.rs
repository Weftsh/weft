//! A unix socket's connections, each answered on a thread of its own, by a listener nothing ends while its process
//! runs: a server short of threads or open files (one busy app is enough) refuses this connection, or the next, and the
//! listener goes on. One that ended there left its process running with nobody to answer (no app frozen or woken again
//! until a person restarted the agent), and nothing said so.

use std::io::Result;
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::Arc;
use std::time::Duration;

/// How long a listener that could not take a connection waits before it asks again: the reason (no open file left) lasts
/// a while, and asking without a pause would take a whole processor.
const AFTER_A_REFUSAL: Duration = Duration::from_millis(50);

/// What answers a connection.
pub type Answer = Arc<dyn Fn(&UnixStream) + Send + Sync>;
/// What runs a connection's answer: a thread of its own.
type Start<'a> = dyn Fn(Box<dyn FnOnce() + Send>) -> Result<()> + 'a;

/// Has `answer` answer each connection `listener` takes, on a thread of its own, for as long as `wanted` says so as one
/// arrives. Where no thread can be started, `refuse` answers with why, on this one, and must not wait on the asker.
pub fn answer_each(
    listener: &UnixListener,
    wanted: &dyn Fn() -> bool,
    answer: &Answer,
    refuse: &dyn Fn(&UnixStream, String),
) {
    let thread = |work: Box<dyn FnOnce() + Send>| std::thread::Builder::new().spawn(work).map(drop);
    each(listener, wanted, answer, refuse, &thread);
}

fn each(
    listener: &UnixListener,
    wanted: &dyn Fn() -> bool,
    answer: &Answer,
    refuse: &dyn Fn(&UnixStream, String),
    start: &Start<'_>,
) {
    loop {
        let stream = match listener.accept() {
            Ok((stream, _)) => Arc::new(stream),
            Err(_) => {
                std::thread::sleep(AFTER_A_REFUSAL);
                continue;
            }
        };
        if !wanted() {
            return;
        }
        let (answer, asker) = (Arc::clone(answer), Arc::clone(&stream));
        if let Err(error) = start(Box::new(move || answer(&asker))) {
            refuse(&stream, format!("this server cannot start another thread now: {error}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Error, Read, Write};
    use std::sync::atomic::{AtomicUsize, Ordering};

    use weft_testkit::TempDir;

    use super::*;

    #[test]
    fn a_server_out_of_threads_refuses_one_connection_and_answers_the_next() {
        let dir = TempDir::new("os-connections");
        let path = dir.path().join("socket");
        let listener = UnixListener::bind(&path).unwrap();
        let asked = Arc::new(AtomicUsize::new(0));
        let starts = Arc::clone(&asked);
        let listening = std::thread::spawn(move || {
            let answer: Answer = Arc::new(|mut stream| stream.write_all(b"answered").unwrap());
            let refuse = |mut stream: &UnixStream, why: String| stream.write_all(why.as_bytes()).unwrap();
            // The second thread asked for is the one the server has no room for.
            let start = |work: Box<dyn FnOnce() + Send>| match starts.fetch_add(1, Ordering::SeqCst) {
                1 => Err(Error::from_raw_os_error(11)),
                _ => std::thread::Builder::new().spawn(work).map(drop),
            };
            let wanted = || starts.load(Ordering::SeqCst) < 3;
            each(&listener, &wanted, &answer, &refuse, &start);
        });
        let ask = || {
            let mut said = String::new();
            UnixStream::connect(&path).unwrap().read_to_string(&mut said).unwrap();
            said
        };
        assert_eq!(ask(), "answered");
        let refused = ask();
        assert!(refused.starts_with("this server cannot start another thread now: "), "{refused}");
        assert_eq!(ask(), "answered", "the listener goes on");
        // No longer wanted: it ends as the next one arrives, unanswered.
        assert_eq!(ask(), "");
        listening.join().unwrap();
    }
}
