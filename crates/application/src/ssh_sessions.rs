//! Every SSH session the control plane opens on a team's server, in the team's audit trail (PRD: "every SSH session
//! is logged in the audit trail"; decision 0016). An entry is written as the session begins, before anything is sent,
//! so a session the trail cannot take is never opened; and another as it ends, saying how it went. Each names the
//! server, who asked, the user and address Weft signs in as, with its key or a one-time password, and what the
//! session is for: never what it hands the server on its standard input (an install's token goes there).

use std::time::Duration;

use weft_domain::{Activity, SshTarget, TeamId};
use weft_ports::{
    ActivityStore, Clock, Credential, KEY_EDIT_COMMAND, KeyEdit, Ran, Remote, RemoteError, RemoteShell,
};

use crate::server_install::{FACTS_COMMAND, INSTALL_COMMAND, INSTALL_WITH_SUDO};
use crate::server_removal::UNINSTALL_COMMAND;
use crate::ssh_key::SIGN_IN_CHECK;

/// A shell whose every session is in `team`'s audit trail, under who asked, for one of its servers.
#[derive(Debug)]
pub struct Audited<'a, R: ?Sized, A: ?Sized, C: ?Sized> {
    pub shell: &'a R,
    pub activity: &'a A,
    pub clock: &'a C,
    pub team: &'a TeamId,
    /// The server, as the team names it: `srv_…`.
    pub server: &'a str,
    /// Who asked: a member's GitHub login, or the operator's token.
    pub by: &'a str,
    /// What they asked for, in words: `installing Weft`.
    pub asked: &'a str,
}

impl<R: ?Sized, A: ActivityStore + ?Sized, C: Clock + ?Sized> Audited<'_, R, A, C> {
    fn entry(&self, what: String, why: String, done: bool) -> Activity {
        Activity { team: self.team.clone(), at: self.clock.now(), by: self.by.to_owned(), what, why, done }
    }
}

impl<R, A, C> RemoteShell for Audited<'_, R, A, C>
where
    R: RemoteShell + ?Sized,
    A: ActivityStore + ?Sized,
    C: Clock + ?Sized,
{
    async fn run(
        &self,
        remote: &Remote<'_>,
        command: &str,
        stdin: &[u8],
        limit: Duration,
    ) -> Result<Ran, RemoteError> {
        let target = remote.target;
        let with = match remote.credential {
            Credential::Key(_) => "Weft's key",
            Credential::Password(_) => "a one-time password",
        };
        let session = format!("an SSH session on {} {}", self.server, purpose(command, stdin, &target.user));
        let begun = format!("began {session}, as {} with {with}", signed_in_as(target));
        let why = format!("while {}", self.asked);
        // ast-grep-ignore: entry-written-apart (written before the session, which is not begun without it)
        self.activity.record(self.entry(begun, why, true)).await.map_err(|error| {
            RemoteError::Failed(format!(
                "nothing was run on {}: the audit trail could not take the session ({error})",
                self.server
            ))
        })?;
        let result = self.shell.run(remote, command, stdin, limit).await;
        let (how, done) = ended(&result);
        // The session is in the trail from its beginning; how it went, should the trail refuse it now, is still in
        // what the caller is told.
        let over = self.entry(format!("ended {session}: {how}"), String::new(), done);
        // ast-grep-ignore: entry-written-apart (the session was on another machine, and is over)
        let _ = self.activity.record(over).await;
        result
    }
}

/// `deploy@203.0.113.10:22`, an IPv6 address in brackets.
fn signed_in_as(target: &SshTarget) -> String {
    let SshTarget { host, user, port } = target;
    if host.contains(':') { format!("{user}@[{host}]:{port}") } else { format!("{user}@{host}:{port}") }
}

/// What a session is for, from the command it runs (each one Weft runs is a constant) and, for a key edit, the
/// public key it adds or takes away, which is no secret.
fn purpose(command: &str, stdin: &[u8], user: &str) -> String {
    match command {
        FACTS_COMMAND => "to read what the server runs".to_owned(),
        INSTALL_COMMAND => "to run Weft's install script".to_owned(),
        INSTALL_WITH_SUDO => "to run Weft's install script through sudo".to_owned(),
        SIGN_IN_CHECK => "to check that Weft's new key signs in".to_owned(),
        UNINSTALL_COMMAND => "to take Weft off the server".to_owned(),
        KEY_EDIT_COMMAND => match KeyEdit::read(stdin) {
            Some(KeyEdit::Add(line)) => format!("to add the key {} to {user}'s authorized_keys", short(line)),
            Some(KeyEdit::Drop(line)) => {
                format!("to take the key {} out of {user}'s authorized_keys", short(line))
            }
            None => format!("to change {user}'s authorized_keys"),
        },
        other => {
            let first = other.lines().next().unwrap_or_default();
            let cut: String = first.chars().take(80).collect();
            let more = if cut.len() < other.len() { "…" } else { "" };
            format!("to run `{cut}{more}`")
        }
    }
}

/// A public key as a person tells it from another: its type, the end of the key, and its comment
/// (`ssh-ed25519 …k3J9xQ2wE7 weft@srv_1`).
fn short(line: &str) -> String {
    let mut fields = line.split(' ');
    let kind = fields.next().unwrap_or_default();
    let key = fields.next().unwrap_or_default();
    let tail: String = key.chars().rev().take(10).collect::<Vec<_>>().into_iter().rev().collect();
    match fields.next() {
        Some(comment) => format!("{kind} …{tail} {comment}"),
        None => format!("{kind} …{tail}"),
    }
}

/// How a session ended, and whether it did what it was for.
fn ended(result: &Result<Ran, RemoteError>) -> (String, bool) {
    match result {
        Ok(Ran { status: Some(0), .. }) => ("it exited 0".to_owned(), true),
        Ok(Ran { status: Some(status), .. }) => (format!("it exited {status}"), false),
        Ok(Ran { status: None, .. }) => {
            ("it ended with no exit status, killed by a signal".to_owned(), false)
        }
        Err(RemoteError::TimedOut { seconds, .. }) => {
            (format!("it was still running after {seconds} seconds, and Weft stopped waiting"), false)
        }
        Err(error) => (error.to_string(), false),
    }
}

#[cfg(test)]
#[path = "ssh_sessions_tests.rs"]
mod tests;
