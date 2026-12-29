//! What sshd wrote in a server's journal, where whoever tries to sign in picks the user name.

use std::net::IpAddr;

use weft_domain::ssh::lines::SshLine;

/// Each line of the bytes as sshd's own line, and as the user name in one: a line reads or is neither; the address of
/// a failure is the one at the line's end; and no name makes a line name another address than the one after it.
pub fn ssh_log_lines(data: &[u8]) {
    for line in String::from_utf8_lossy(data).split('\n') {
        match SshLine::read(line) {
            SshLine::Failed { from } => assert_eq!(Some(from), last_address(line), "{line:?}"),
            SshLine::SignedIn { user, key, .. } => {
                assert!(
                    line.starts_with("Accepted ") && line.contains(&format!(" for {user} from ")),
                    "{line:?}"
                );
                assert!(key.is_none_or(|key| key.len() == 50 && line.contains(key)), "{line:?}");
            }
            SshLine::Neither => {}
        }
        let sshd_wrote = SshLine::Failed { from: IpAddr::from([203, 0, 113, 7]) };
        assert_eq!(SshLine::read(&format!("Invalid user {line} from 203.0.113.7 port 22")), sshd_wrote);
        let tried = format!("Failed password for {line} from 203.0.113.7 port 22 ssh2");
        // What sshd writes of a user it does not have, whose `Invalid user` line was the failure.
        let twice = tried.starts_with("Failed password for invalid user ");
        let counted = if twice { SshLine::Neither } else { sshd_wrote };
        assert_eq!(SshLine::read(&tried), counted, "{tried:?}");
        let tried = format!("error: PAM: Authentication failure for {line} from 203.0.113.7");
        let twice = tried.starts_with("error: PAM: Authentication failure for illegal user ");
        let counted = if twice { SshLine::Neither } else { sshd_wrote };
        assert_eq!(SshLine::read(&tried), counted, "{tried:?}");
        // The same wrong password once more, which PAM's line counted.
        let again = format!("Failed keyboard-interactive/pam for {line} from 203.0.113.7 port 22 ssh2");
        assert_eq!(SshLine::read(&again), SshLine::Neither, "{again:?}");
    }
}

/// The line's last words, taken apart without the reader's own code: `from <address>` in PAM's line, and in the others
/// `from <address> port <number>`, maybe `ssh2`.
fn last_address(line: &str) -> Option<IpAddr> {
    let mut words: Vec<&str> = line.split(' ').collect();
    let address = if line.starts_with("error: PAM: ") {
        let [.., "from", address] = words[..] else { return None };
        address
    } else {
        if words.last() == Some(&"ssh2") {
            words.pop();
        }
        let [.., "from", address, "port", _] = words[..] else { return None };
        address
    };
    match address.parse().ok()? {
        IpAddr::V6(v6) => Some(v6.to_ipv4_mapped().map_or(IpAddr::V6(v6), IpAddr::V4)),
        v4 => Some(v4),
    }
}
