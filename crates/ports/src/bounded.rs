//! Reading what someone else sends, up to a most: what a team's bucket holds, which any server that has its key writes.
//! Whoever answers decides how long the answer is, so a read that names no most is memory, or disk, handed to them.

use std::io::{Error, Read, Write};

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

/// Moves everything `from` holds into `to` (a file) without holding it, refused once it is past `most` bytes, and says
/// how many there were.
pub fn copy_at_most(from: impl Read, to: &mut impl Write, most: u64) -> Result<u64, Unread> {
    let moved = std::io::copy(&mut from.take(most.saturating_add(1)), to)?;
    if moved > most { Err(Unread::TooLong(most)) } else { Ok(moved) }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Without end, as whoever answers may be.
    #[test]
    fn reads_what_is_within_the_most_and_no_more_than_one_past_it() {
        assert_eq!(read_at_most(&b"exactly"[..], 7).unwrap(), b"exactly");
        let mut moved = Vec::new();
        let refused = copy_at_most(std::io::repeat(b' '), &mut moved, 6).unwrap_err();
        assert_eq!((refused.to_string().as_str(), moved.len()), ("it sent more than the 6 bytes it may", 7));
        assert!(matches!(read_at_most(std::io::repeat(b' '), 6), Err(Unread::TooLong(6))));
    }
}
