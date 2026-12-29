//! What a line sshd wrote says of a sign-in. Whoever tries to sign in picks the user name in it, so a name is never
//! searched for an address: a failure's address is read from the line's end, which sshd wrote after the name.
//!
//! sshd says less of a real user's failures through PAM than of the rest: it writes `Failed keyboard-interactive/pam`
//! only from half of `MaxAuthTries` on. Those before are not counted yet: #2101, which comes before anything blocks by
//! these answers.

use core::net::IpAddr;

use crate::ip_net::canonical;

/// What one line says. `line` is sshd's message alone, without the journal's own fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SshLine<'a> {
    /// Somebody at this address guessed: a wrong password, or a user the server does not have.
    Failed { from: IpAddr },
    /// `user` signed in. `key` is the key's fingerprint (`SHA256:...`), and `None` for a password or a certificate.
    SignedIn { from: IpAddr, user: &'a str, key: Option<&'a str> },
    /// Neither: anything else sshd writes, or an address that is not one.
    Neither,
}

/// A user the server does not have fails twice over: `Invalid user`, then this for each password. The first counts.
/// One that `AllowUsers` or `DenyUsers` shuts out gets only this, and cannot succeed.
const ALREADY_SAID: &str = "invalid user ";

const FAILED: [&str; 2] = ["Failed password for ", "Failed keyboard-interactive/pam for "];

const ACCEPTED: [&str; 3] =
    ["Accepted publickey for ", "Accepted password for ", "Accepted keyboard-interactive/pam for "];

impl<'a> SshLine<'a> {
    #[must_use]
    pub fn read(line: &'a str) -> Self {
        if let Some(rest) = after_any(line, &ACCEPTED) {
            return signed_in(rest).unwrap_or(Self::Neither);
        }
        let tried = line
            .strip_prefix("Invalid user ")
            .or_else(|| after_any(line, &FAILED).filter(|rest| !rest.starts_with(ALREADY_SAID)));
        tried.and_then(address_at_the_end).map_or(Self::Neither, |from| Self::Failed { from })
    }
}

fn after_any<'a>(line: &'a str, starts: &[&str]) -> Option<&'a str> {
    starts.iter().find_map(|start| line.strip_prefix(start))
}

/// The address in `<name> from <address> port <number>`, with or without ` ssh2`, read from the end.
fn address_at_the_end(rest: &str) -> Option<IpAddr> {
    let rest = rest.strip_suffix(" ssh2").unwrap_or(rest);
    let (rest, port) = rest.rsplit_once(" port ")?;
    let (_name, address) = rest.rsplit_once(" from ")?;
    address_of(address, port)
}

/// `<user> from <address> port <number> ssh2`, then nothing or `: ` and the key. Read from the front: this user is
/// an account of the server's, whose name holds no colon, while a certificate's own name, after the key, holds
/// whatever its maker wrote.
fn signed_in(rest: &str) -> Option<SshLine<'_>> {
    let (user, rest) = rest.split_once(" from ")?;
    let (address, rest) = rest.split_once(" port ")?;
    let (port, rest) = rest.split_once(" ssh2")?;
    let from = address_of(address, port)?;
    let key = if rest.is_empty() { None } else { fingerprint(rest.strip_prefix(": ")?) };
    Some(SshLine::SignedIn { from, user, key })
}

/// The fingerprint in `ED25519 SHA256:<43 letters>`. A certificate's (`ED25519-CERT SHA256:... ID ...`) is left out,
/// as is one sshd was told to write as MD5.
fn fingerprint(key: &str) -> Option<&str> {
    let (kind, print) = key.split_once(' ')?;
    // What a method adds of its own comes after a comma.
    let print = print.split_once(", ").map_or(print, |(print, _)| print);
    let letters = print.strip_prefix("SHA256:")?;
    let whole =
        letters.len() == 43 && letters.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/'));
    (whole && !kind.ends_with("-CERT")).then_some(print)
}

fn address_of(address: &str, port: &str) -> Option<IpAddr> {
    let port_is_one = port.bytes().all(|b| b.is_ascii_digit()) && port.parse::<u16>().is_ok();
    address.parse().ok().filter(|_| port_is_one).map(canonical)
}

#[cfg(test)]
#[path = "lines_tests.rs"]
mod tests;
