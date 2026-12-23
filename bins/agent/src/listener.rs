//! Whose socket listens on a port: the app's own, or another program's. A web process counts as serving only once
//! its own socket listens on its `PORT`. Taking any answer on the port for the app's once published another app:
//! two agents sharing a machine picked the same free port at once, the second app could not listen, and the second
//! agent's check was answered by the first app, so its router sent its requests there. The listening sockets are
//! read from `/proc/net/tcp` (and `tcp6`), and each of the app's processes' open files from `/proc/<pid>/fd`.

use std::collections::BTreeSet;
use std::io::ErrorKind;

/// Whose socket listens on a port.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Owner {
    /// One of the app's processes holds a socket listening on it.
    Ours,
    /// Something listens on it, and none of the app's processes holds it.
    Stranger,
    /// Nothing listens on it: what answered a moment ago has let go of it.
    Nobody,
    /// No telling here: no `/proc`, the runtime cannot say which processes the app runs as, or their open files
    /// are not the agent's to read.
    Unknown,
}

/// Whose socket listens on `port`, the app running as `pids`.
pub(crate) fn owner(port: u16, pids: Option<&[u32]>) -> Owner {
    let Some(sockets) = listening(port) else { return Owner::Unknown };
    // The server's loopback is answered only by what these tables list, so whatever answered has gone since.
    if sockets.is_empty() {
        return Owner::Nobody;
    }
    let Some(pids) = pids else { return Owner::Unknown };
    let mut unreadable = false;
    for pid in pids {
        match holds(*pid, &sockets) {
            Some(true) => return Owner::Ours,
            Some(false) => {}
            None => unreadable = true,
        }
    }
    if unreadable { Owner::Unknown } else { Owner::Stranger }
}

/// The inodes of the sockets listening on `port`, over IPv4 and IPv6; `None` where neither table can be read.
fn listening(port: u16) -> Option<BTreeSet<u64>> {
    let tables: Vec<String> = ["/proc/net/tcp", "/proc/net/tcp6"]
        .iter()
        .filter_map(|path| std::fs::read_to_string(path).ok())
        .collect();
    if tables.is_empty() {
        return None;
    }
    let lines = tables.iter().flat_map(|table| table.lines().skip(1));
    Some(lines.filter_map(|line| listening_on(line, port)).collect())
}

/// The inode of the socket on a `/proc/net/tcp` line when it listens (state `0A`) on `port`.
fn listening_on(line: &str, port: u16) -> Option<u64> {
    let fields: Vec<&str> = line.split_whitespace().collect();
    let (_, local_port) = fields.get(1)?.rsplit_once(':')?;
    let listens = u16::from_str_radix(local_port, 16).ok()? == port && *fields.get(3)? == "0A";
    if listens { fields.get(9)?.parse().ok() } else { None }
}

/// Whether process `pid` holds one of `sockets`: no when it has ended, unknown when its open files are not ours to
/// read.
fn holds(pid: u32, sockets: &BTreeSet<u64>) -> Option<bool> {
    let open = match std::fs::read_dir(format!("/proc/{pid}/fd")) {
        Ok(open) => open,
        Err(error) if error.kind() == ErrorKind::PermissionDenied => return ended(pid).then_some(false),
        Err(_) => return Some(false),
    };
    Some(open.flatten().any(|fd| {
        let target = std::fs::read_link(fd.path()).ok();
        target.and_then(|t| socket_inode(&t.to_string_lossy())).is_some_and(|inode| sockets.contains(&inode))
    }))
}

/// Whether process `pid` has ended and is still to be waited for (state `Z`): it holds nothing any more, but what it
/// had open is root's to read, so any other user is refused as for a stranger's process.
fn ended(pid: u32) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/stat"))
        .is_ok_and(|stat| stat.rsplit_once(')').is_some_and(|(_, after)| after.trim_start().starts_with('Z')))
}

/// `socket:[123]` as 123.
fn socket_inode(target: &str) -> Option<u64> {
    target.strip_prefix("socket:[")?.strip_suffix(']')?.parse().ok()
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;
    use std::process::Command;

    use super::*;

    #[test]
    fn tells_the_apps_own_listening_socket_from_another_programs() {
        let held = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = held.local_addr().unwrap().port();
        // This test's process holds the socket: as an app does that listens.
        assert_eq!(owner(port, Some(&[std::process::id()])), Owner::Ours);
        // An app whose only process is another one, which holds no socket, is not who listens.
        let mut other = Command::new("sleep").arg("10").spawn().unwrap();
        assert_eq!(owner(port, Some(&[other.id()])), Owner::Stranger);
        assert_eq!(owner(port, Some(&[])), Owner::Stranger, "an app running as nothing listens nowhere");
        assert_eq!(owner(port, None), Owner::Unknown, "a runtime that cannot say");
        other.kill().unwrap();
        other.wait().unwrap();
        assert_eq!(owner(port, Some(&[other.id()])), Owner::Stranger, "an app that has ended holds nothing");
    }

    /// Until it is waited for, an ended process's open files are root's: to an agent that is not root, an app that had
    /// stopped was one it could not tell of, and so served on the port another program answered on (CI of #575).
    /// Run as root, this passes either way.
    #[test]
    fn an_app_that_ended_and_was_not_waited_for_yet_listens_nowhere() {
        let held = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = held.local_addr().unwrap().port();
        let mut app = Command::new("true").spawn().unwrap();
        let stat = format!("/proc/{}/stat", app.id());
        while !std::fs::read_to_string(&stat).unwrap().contains(") Z ") {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(owner(port, Some(&[app.id()])), Owner::Stranger);
        app.wait().unwrap();
    }

    #[test]
    fn says_so_when_nothing_listens_on_a_port_any_more() {
        let held = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = held.local_addr().unwrap().port();
        drop(held);
        assert_eq!(owner(port, Some(&[std::process::id()])), Owner::Nobody);
        assert_eq!(owner(port, None), Owner::Nobody, "whatever the app runs as");
    }

    #[test]
    fn reads_a_listening_socket_on_its_port_from_the_kernels_table() {
        let line = "   3: 0100007F:3AAB 00000000:0000 0A 00000000:00000000 00:00000000 00000000     0        0 917341 1 \
                    0000000000000000 100 0 0 10 0";
        assert_eq!(listening_on(line, 0x3AAB), Some(917_341));
        assert_eq!(listening_on(line, 0x3AAC), None, "another port");
        let connected = line.replace(" 0A ", " 01 ");
        assert_eq!(listening_on(&connected, 0x3AAB), None, "a connection, not a listener");
        assert_eq!(socket_inode("socket:[42]"), Some(42));
        assert_eq!(socket_inode("/dev/null"), None);
    }
}
