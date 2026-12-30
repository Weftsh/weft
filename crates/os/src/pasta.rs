//! pasta asked again for a network it could not make because the server changed as it looked.
//!
//! pasta asks the kernel to tell it of each change to the server's neighbours (who is at which address of a link), and
//! then reads those there are over the same socket. A change between the two is the first answer it reads, and it takes
//! that for a fault and ends (`nl_neigh_notify_init` in its `netlink.c`; Ubuntu 26.04's, which Weft puts on 24.04 too).
//! Nothing Weft can ask of it leaves that out. It has run no command by then, so it is asked again (`PastaTries.tla`).

use std::fmt::Display;
use std::time::{Duration, Instant};

/// What pasta says as it ends for a change to the server's neighbours, and for nothing it meets once it runs a command.
const NEIGHBOURS_CHANGED: &str = "netlink: Unexpected sequence number";

/// How long it is asked again: a try takes some tens of milliseconds, and the moment a change must fall in far less.
const AGAIN_WITHIN: Duration = Duration::from_secs(5);

/// What `make`, which has pasta make a network, answers once no change to the server's neighbours was in its way. Its
/// error holds what pasta said, and it leaves nothing of a pasta that ended: the next one listens on the same port.
///
/// # Errors
/// What `make` failed with for any other reason, at once; or for that one still, after a few seconds of it.
pub fn made_by_pasta<T, E: Display>(make: impl FnMut() -> Result<T, E>) -> Result<T, E> {
    made_within(AGAIN_WITHIN, make)
}

fn made_within<T, E: Display>(limit: Duration, mut make: impl FnMut() -> Result<T, E>) -> Result<T, E> {
    let deadline = Instant::now() + limit;
    loop {
        match make() {
            Err(why) if why.to_string().contains(NEIGHBOURS_CHANGED) && Instant::now() < deadline => {}
            made => return made,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As the agent had it from pasta in #2289.
    const CHANGED: &str =
        "pasta could not make its network (exit status: 1): netlink: Unexpected sequence number (0 != 15)";

    /// What comes of tries that end as `ends` says, in turn, and how many there were.
    fn after(limit: Duration, ends: &[Result<u32, &'static str>]) -> (Result<u32, &'static str>, usize) {
        let mut tries = 0;
        let made = made_within(limit, || {
            tries += 1;
            ends[(tries - 1).min(ends.len() - 1)]
        });
        (made, tries)
    }

    #[test]
    fn pasta_is_asked_again_only_when_the_servers_neighbours_changed() {
        let long = Duration::from_secs(600);
        assert_eq!(after(long, &[Ok(7)]), (Ok(7), 1));
        assert_eq!(after(long, &[Err(CHANGED), Err(CHANGED), Ok(7)]), (Ok(7), 3));
        let other = "Failed to bind port 3000 (Address already in use)";
        assert_eq!(after(long, &[Err(other), Ok(7)]), (Err(other), 1));
        assert_eq!(after(long, &[Err(CHANGED), Err(other), Ok(7)]), (Err(other), 2));
    }

    #[test]
    fn what_pasta_said_is_told_where_the_neighbours_never_stand_still() {
        assert_eq!(after(Duration::ZERO, &[Err(CHANGED)]), (Err(CHANGED), 1));
        let (made, tries) = after(Duration::from_millis(20), &[Err(CHANGED)]);
        assert!(made == Err(CHANGED) && tries > 1, "{made:?} after {tries}");
    }
}
