//! Where the router beside the agent hands in its own lines, while the control plane asks for this server's (decision
//! 1336): a datagram socket in the data directory, one line a datagram, answered by nobody. It is there only while the
//! switch is on, which is how the router knows, and each time that is turned on it is a new one, so no line written
//! before is ever in it (`specs/tla/RouterLines.tla`). It stands apart from the socket for freezes and wakes
//! (`socket.rs`), which no number of lines may hold up. Where apps run as plain processes an app can write here too, so
//! what comes is read as anybody's: the list of modules and `LogLine::leaving` say what of it goes on.

use std::io::ErrorKind;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixDatagram;
use std::path::Path;
use std::time::Duration;

use weft_contracts::{LARGEST_LINE, RouterLine};

use crate::lines_leaving::{LinesLeaving, TOO_LONG};

/// How long a read waits for a line before it looks at the switch again.
const LOOKS_EVERY: Duration = Duration::from_secs(1);
/// How long after the socket could not be made it is tried again.
const TRIES_EVERY: Duration = Duration::from_secs(60);

/// Why what came is dropped, in the journal's words.
const NOT_A_LINE: &str = "they were no lines of the router's";

/// Puts the router's lines in `lines` for as long as the process runs, from a socket at `path` while that is on.
pub(crate) fn take_in(lines: &LinesLeaving, path: &Path) {
    // One an agent before this one left: the router would find nobody there.
    clear(path);
    loop {
        let stops = lines.until_on();
        match bind(path) {
            Ok(socket) => read_while_on(lines, stops, &socket),
            Err(error) => {
                tracing::warn!(%error, "cannot make the socket the router hands its own lines to");
                std::thread::sleep(TRIES_EVERY);
            }
        }
        clear(path);
    }
}

/// None there is as good as one taken away; one that stays is in the way of the next, which says so.
fn clear(path: &Path) {
    let _none = std::fs::remove_file(path);
}

fn bind(path: &Path) -> std::io::Result<UnixDatagram> {
    let socket = UnixDatagram::bind(path)?;
    std::fs::set_permissions(path, PermissionsExt::from_mode(0o600))?;
    socket.set_read_timeout(Some(LOOKS_EVERY))?;
    Ok(socket)
}

/// Reads `socket` until the switch, turned off `stops` times by the time it was made, is turned off once more.
fn read_while_on(lines: &LinesLeaving, stops: u64, socket: &UnixDatagram) {
    // A byte more than a line may have, by which one that is longer shows.
    let mut datagram = vec![0; LARGEST_LINE + 1];
    while lines.on_since(stops) {
        match socket.recv(&mut datagram) {
            Ok(length) if length > LARGEST_LINE => lines.drop_unread(TOO_LONG, stops),
            Ok(length) => match datagram.get(..length).and_then(RouterLine::read) {
                Some(line) => lines.put(line, stops),
                None => lines.drop_unread(NOT_A_LINE, stops),
            },
            Err(error) if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => {}
            // Not known to happen: a new socket, and not at once, or this would go round for ever.
            Err(_) => return std::thread::sleep(LOOKS_EVERY),
        }
    }
}
