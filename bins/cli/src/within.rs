//! Reading what is sent only until a time that is known once it has begun: how long a download may take follows from its
//! size, which its answer says, and the client's own deadline is set before it asks.

use std::io::{Cursor, Error, ErrorKind, Read};
use std::sync::mpsc::{Receiver, RecvTimeoutError, sync_channel};
use std::time::Instant;

/// How much is read at once, and how many of those may wait to be written.
const PIECE: usize = 64 * 1024;
const WAITING: usize = 4;

/// `from`, read on a thread of its own, so that a read of what this gives fails as `TimedOut` at `until` however silent
/// `from` is. The thread is left to end with the process, or as soon as `from` says anything more.
pub(crate) fn within(mut from: impl Read + Send + 'static, until: Instant) -> impl Read {
    let (pieces, read) = sync_channel(WAITING);
    std::thread::spawn(move || {
        loop {
            let mut piece = vec![0; PIECE];
            let read = match from.read(&mut piece) {
                Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                read => read.map(|size| {
                    piece.truncate(size);
                    piece
                }),
            };
            // An empty piece is the end of it: a thread that ended without one broke off.
            let last = read.as_ref().map_or(true, Vec::is_empty);
            if pieces.send(read).is_err() || last {
                return;
            }
        }
    });
    Within { read, until, piece: Cursor::default(), ended: false }
}

struct Within {
    read: Receiver<Result<Vec<u8>, Error>>,
    until: Instant,
    piece: Cursor<Vec<u8>>,
    ended: bool,
}

impl Read for Within {
    fn read(&mut self, into: &mut [u8]) -> Result<usize, Error> {
        let read = self.piece.read(into)?;
        if read > 0 || into.is_empty() || self.ended {
            return Ok(read);
        }
        let left = self.until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(ErrorKind::TimedOut.into());
        }
        let piece = self.read.recv_timeout(left).map_err(|error| match error {
            RecvTimeoutError::Timeout => Error::from(ErrorKind::TimedOut),
            RecvTimeoutError::Disconnected => Error::from(ErrorKind::BrokenPipe),
        })??;
        self.ended = piece.is_empty();
        self.piece = Cursor::new(piece);
        self.piece.read(into)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{Sender, channel};
    use std::time::Duration;

    use super::*;

    /// Says "half", and then nothing for as long as the test holds the other end.
    struct Silent(bool, Receiver<()>);

    impl Read for Silent {
        fn read(&mut self, into: &mut [u8]) -> Result<usize, Error> {
            if std::mem::replace(&mut self.0, true) {
                let _ = self.1.recv();
                return Ok(0);
            }
            (&b"half"[..]).read(into)
        }
    }

    fn silent() -> (Silent, Sender<()>) {
        let (held, waits) = channel();
        (Silent(false, waits), held)
    }

    #[test]
    fn gives_all_there_is_and_then_ends() {
        let sent: Vec<u8> = (0..300_000_u32).map(|at| (at % 251) as u8).collect();
        let mut read = Vec::new();
        let until = Instant::now() + Duration::from_secs(60);
        within(Cursor::new(sent.clone()), until).read_to_end(&mut read).unwrap();
        assert!(read == sent, "{} of {} bytes", read.len(), sent.len());
    }

    #[test]
    fn stops_waiting_for_one_that_has_gone_silent() {
        let (from, _held) = silent();
        let mut read = Vec::new();
        let until = Instant::now() + Duration::from_millis(200);
        let cut = within(from, until).read_to_end(&mut read).unwrap_err();
        assert_eq!((cut.kind(), read.as_slice()), (ErrorKind::TimedOut, &b"half"[..]));
    }

    #[test]
    fn stops_at_the_time_also_while_more_keeps_coming() {
        let cut = within(std::io::repeat(1), Instant::now()).read(&mut [0; 8]).unwrap_err();
        assert_eq!(cut.kind(), ErrorKind::TimedOut);
    }

    /// Never the end: a download cut off would read as whole.
    #[test]
    fn passes_on_why_it_broke_off() {
        struct Broken;
        impl Read for Broken {
            fn read(&mut self, _: &mut [u8]) -> Result<usize, Error> {
                Err(ErrorKind::ConnectionReset.into())
            }
        }
        let until = Instant::now() + Duration::from_secs(60);
        let cut = within(Broken, until).read(&mut [0; 8]).unwrap_err();
        assert_eq!(cut.kind(), ErrorKind::ConnectionReset);
    }
}
