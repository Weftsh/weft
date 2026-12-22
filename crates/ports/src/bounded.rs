//! Reading what someone else sends, up to a most (decision 0111): a vendor's answer, a team's bucket's, an app's.
//! Whoever answers decides how long the answer is, so a read that names no most is memory, or disk, handed to them.
//! These are the only way a body is read: Semgrep's `body-read-without-a-most` refuses the client's own readers. The
//! deadline is the client's own, set as it is made (`timeout_global`), and a read past it fails here as broken off.

use std::io::{Error, Read, Write};

/// The most a vendor's JSON or XML answer may be: a page of a listing at its largest is a few megabytes.
pub const MOST_ANSWER: u64 = 10 * 1024 * 1024;

/// The most read of an answer that is wanted only for what it says went wrong.
pub const MOST_REFUSAL: u64 = 64 * 1024;

/// The most pages of one listing that are walked: who answers also says whether there is another, and may always say so.
pub const MOST_PAGES: u64 = 1_000;

/// Why something sent was not read whole.
#[derive(Debug, thiserror::Error)]
pub enum Unread {
    #[error("it sent more than the {0} bytes it may")]
    TooLong(u64),
    #[error("it broke off: {0}")]
    BrokenOff(#[from] Error),
}

/// Everything `from` holds, refused once it is past `most` bytes: nothing beyond the first of them is read.
pub fn read_at_most(from: impl Read, most: u64) -> Result<Vec<u8>, Unread> {
    let mut held = Vec::new();
    copy_at_most(from, &mut held, most)?;
    Ok(held)
}

/// `read_at_most` as text, with whatever is not UTF-8 replaced: a vendor's answer, to parse or to quote.
pub fn text_at_most(from: impl Read, most: u64) -> Result<String, Unread> {
    let held = read_at_most(from, most)?;
    Ok(String::from_utf8(held).unwrap_or_else(|odd| String::from_utf8_lossy(odd.as_bytes()).into_owned()))
}

/// Moves everything `from` holds into `to` (a file) without holding it, refused once it is past `most` bytes, and says
/// how many there were.
pub fn copy_at_most(from: impl Read, to: &mut impl Write, most: u64) -> Result<u64, Unread> {
    let moved = std::io::copy(&mut from.take(most.saturating_add(1)), to)?;
    if moved > most { Err(Unread::TooLong(most)) } else { Ok(moved) }
}

/// `from` for a reader that shows what it holds as it comes, and so cannot be handed it whole: past `most` bytes a read
/// fails, saying so. `Read::take` would end there instead, as if that were all there was.
pub fn at_most<R: Read>(from: R, most: u64) -> AtMost<R> {
    AtMost { from, most, left: most }
}

/// What [`at_most`] makes.
#[derive(Debug)]
pub struct AtMost<R> {
    from: R,
    most: u64,
    left: u64,
}

impl<R: Read> Read for AtMost<R> {
    fn read(&mut self, into: &mut [u8]) -> Result<usize, Error> {
        if into.is_empty() {
            return Ok(0);
        }
        if self.left == 0 {
            // Whether it ends here is known only by asking for one more.
            return match self.from.read(&mut [0])? {
                0 => Ok(0),
                _ => Err(Error::other(Unread::TooLong(self.most))),
            };
        }
        let room = usize::try_from(self.left).unwrap_or(usize::MAX).min(into.len());
        let read = self.from.read(into.get_mut(..room).unwrap_or_default())?;
        self.left = self.left.saturating_sub(read as u64);
        Ok(read)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sender that never ends, counting what was taken from it.
    struct Endless(u64);

    impl Read for Endless {
        fn read(&mut self, into: &mut [u8]) -> Result<usize, Error> {
            into.fill(b' ');
            self.0 += into.len() as u64;
            Ok(into.len())
        }
    }

    #[test]
    fn reads_what_fits_whole() {
        assert_eq!(read_at_most(&b"hello"[..], 5).unwrap(), b"hello");
        assert_eq!(text_at_most(&b"caf\xc3\xa9"[..], 5).unwrap(), "café");
        assert_eq!(text_at_most(&b"a\xffb"[..], 5).unwrap(), "a\u{fffd}b");
        let mut file = Vec::new();
        assert_eq!(copy_at_most(&b"hello"[..], &mut file, 5).unwrap(), 5);
        assert_eq!(file, b"hello");
    }

    #[test]
    fn refuses_one_byte_past_the_most_and_takes_no_more_than_that() {
        assert!(matches!(read_at_most(&b"hello!"[..], 5), Err(Unread::TooLong(5))));
        let mut endless = Endless(0);
        assert!(matches!(read_at_most(&mut endless, 1000), Err(Unread::TooLong(1000))));
        assert_eq!(endless.0, 1001);
    }

    #[test]
    fn a_reader_with_a_most_ends_where_its_sender_does_and_fails_past_it() {
        let mut all = String::new();
        at_most(&b"hello"[..], 5).read_to_string(&mut all).unwrap();
        assert_eq!(all, "hello");
        let mut said = Vec::new();
        let error = at_most(&b"hello!"[..], 5).read_to_end(&mut said).unwrap_err();
        assert_eq!(
            (said.as_slice(), error.to_string().as_str()),
            (&b"hello"[..], "it sent more than the 5 bytes it may")
        );
    }

    #[test]
    fn says_when_the_sender_broke_off() {
        struct Broken;
        impl Read for Broken {
            fn read(&mut self, _: &mut [u8]) -> Result<usize, Error> {
                Err(Error::other("reset"))
            }
        }
        assert_eq!(read_at_most(Broken, 5).unwrap_err().to_string(), "it broke off: reset");
    }
}
