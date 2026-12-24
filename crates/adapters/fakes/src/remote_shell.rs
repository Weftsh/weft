//! Servers reachable over SSH, in memory: each has a host key, each user's `authorized_keys` and password, and a
//! function that answers the commands run on it. A key edit's script is applied to the lines as the real one
//! would (`KeyEdit::apply`). A command can be made to outlast any wait, having said what its answer gives. What was run
//! is kept, so a test can say nothing else was.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use weft_ports::{Credential, KEY_EDIT_COMMAND, KeyEdit, MOST_SAID, Ran, Remote, RemoteError, RemoteShell};

use crate::lock;
use crate::ssh_keys::public_of;

/// How a server answers a command: its exit status, standard output and standard error.
pub type Answer = Arc<dyn Fn(&str, &[u8]) -> (u32, Vec<u8>, Vec<u8>) + Send + Sync>;

/// One command a server was asked to run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RanCommand {
    pub host: String,
    pub user: String,
    pub command: String,
    pub stdin: Vec<u8>,
}

struct Host {
    host_key: String,
    /// Each user's `authorized_keys`, as text.
    authorized: HashMap<String, String>,
    /// Each user's password, for those that have one.
    passwords: HashMap<String, String>,
    answer: Answer,
    /// Commands that run on past any wait.
    outlasting: Vec<String>,
}

impl Host {
    /// Whether `user` may sign in with `credential`, or the refusal.
    fn admits(&self, target: &str, user: &str, credential: Credential<'_>) -> Result<(), RemoteError> {
        match credential {
            Credential::Key(private) => {
                let ours = public_of(private);
                let lines = self.authorized.get(user).map(String::as_str).unwrap_or_default();
                let accepted = lines.lines().any(|line| {
                    ours.as_deref().is_some_and(|blob| line.split([' ', '\t']).any(|field| field == blob))
                });
                accepted.then_some(()).ok_or_else(|| RemoteError::KeyRefused(target.to_owned()))
            }
            Credential::Password(given) => {
                let accepted = self.passwords.get(user).is_some_and(|password| password == given);
                accepted.then_some(()).ok_or_else(|| RemoteError::PasswordRefused(target.to_owned()))
            }
        }
    }
}

#[derive(Default)]
struct Inner {
    hosts: HashMap<String, Host>,
    ran: Vec<RanCommand>,
    keys_made: u64,
}

#[derive(Clone, Default)]
pub struct FakeServers {
    inner: Arc<Mutex<Inner>>,
}

impl std::fmt::Debug for FakeServers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FakeServers").finish_non_exhaustive()
    }
}

impl FakeServers {
    /// A server at `host`, answering as `answer`, accepting no key yet. Returns its host key.
    pub fn add(
        &self,
        host: &str,
        answer: impl Fn(&str, &[u8]) -> (u32, Vec<u8>, Vec<u8>) + Send + Sync + 'static,
    ) -> String {
        let mut inner = lock(&self.inner);
        inner.keys_made += 1;
        let host_key = format!("ssh-ed25519 AAAAFakeHostKey{} {host}", inner.keys_made);
        let server = Host {
            host_key: host_key.clone(),
            authorized: HashMap::new(),
            passwords: HashMap::new(),
            answer: Arc::new(answer),
            outlasting: Vec::new(),
        };
        inner.hosts.insert(host.to_owned(), server);
        host_key
    }

    /// Adds `public_key` (OpenSSH's line) to `user`'s `authorized_keys` on `host`.
    pub fn authorize(&self, host: &str, user: &str, public_key: &str) {
        if let Some(server) = lock(&self.inner).hosts.get_mut(host) {
            let lines = server.authorized.entry(user.to_owned()).or_default();
            lines.push_str(public_key.trim());
            lines.push('\n');
        }
    }

    /// Takes every line holding `public_key`'s key out of `user`'s `authorized_keys` on `host`, as a person
    /// might by hand.
    pub fn unauthorize(&self, host: &str, user: &str, public_key: &str) {
        let key = public_key.split_whitespace().nth(1).unwrap_or_default();
        if let Some(lines) = lock(&self.inner).hosts.get_mut(host).and_then(|s| s.authorized.get_mut(user)) {
            let kept: Vec<&str> =
                lines.lines().filter(|line| !line.split([' ', '\t']).any(|f| f == key)).collect();
            *lines = kept.iter().map(|line| format!("{line}\n")).collect();
        }
    }

    /// Has `command` run on `host` past any wait, having said what `host`'s answer gives for it.
    pub fn outlasting(&self, host: &str, command: &str) {
        if let Some(server) = lock(&self.inner).hosts.get_mut(host) {
            server.outlasting.push(command.to_owned());
        }
    }

    /// Has every command on `host` end within its wait again.
    pub fn in_time(&self, host: &str) {
        if let Some(server) = lock(&self.inner).hosts.get_mut(host) {
            server.outlasting.clear();
        }
    }

    /// Lets `user` sign in to `host` with `password`.
    pub fn set_password(&self, host: &str, user: &str, password: &str) {
        if let Some(server) = lock(&self.inner).hosts.get_mut(host) {
            server.passwords.insert(user.to_owned(), password.to_owned());
        }
    }

    /// The lines of `user`'s `authorized_keys` on `host`.
    pub fn authorized(&self, host: &str, user: &str) -> Vec<String> {
        let inner = lock(&self.inner);
        let lines = inner.hosts.get(host).and_then(|server| server.authorized.get(user));
        lines.map(|lines| lines.lines().map(str::to_owned).collect()).unwrap_or_default()
    }

    /// Gives `host` a new host key, as a reinstalled server, or something else at its address, would have.
    pub fn rekey(&self, host: &str) -> Option<String> {
        let mut inner = lock(&self.inner);
        inner.keys_made += 1;
        let host_key = format!("ssh-ed25519 AAAAFakeHostKey{} {host}", inner.keys_made);
        let server = inner.hosts.get_mut(host)?;
        server.host_key.clone_from(&host_key);
        Some(host_key)
    }

    /// Every command run, in order.
    pub fn ran(&self) -> Vec<RanCommand> {
        lock(&self.inner).ran.clone()
    }
}

impl RemoteShell for FakeServers {
    async fn run(
        &self,
        remote: &Remote<'_>,
        command: &str,
        stdin: &[u8],
        limit: Duration,
    ) -> Result<Ran, RemoteError> {
        let target = remote.target;
        let (answer, host_key, outlasts) = {
            let mut inner = lock(&self.inner);
            let server = inner.hosts.get(&target.host).ok_or_else(|| {
                RemoteError::Unreachable(format!("no server answers at {}:{}", target.host, target.port))
            })?;
            let host_key = server.host_key.clone();
            if let Some(expected) = remote.host_key.filter(|expected| *expected != host_key) {
                return Err(RemoteError::HostKeyChanged { expected: expected.to_owned(), found: host_key });
            }
            server.admits(&format!("{}@{}", target.user, target.host), &target.user, remote.credential)?;
            let answer = Arc::clone(&server.answer);
            let outlasts = server.outlasting.iter().any(|outlasting| outlasting == command);
            let edited = (command == KEY_EDIT_COMMAND).then(|| KeyEdit::read(stdin)).flatten();
            if let Some(edit) = edited
                && let Some(server) = inner.hosts.get_mut(&target.host)
            {
                let lines = server.authorized.entry(target.user.clone()).or_default();
                *lines = edit.apply(lines).unwrap_or_else(|| lines.clone());
            }
            inner.ran.push(RanCommand {
                host: target.host.clone(),
                user: target.user.clone(),
                command: command.to_owned(),
                stdin: stdin.to_vec(),
            });
            if edited.is_some() {
                return Ok(Ran { host_key, status: Some(0), stdout: Vec::new(), stderr: Vec::new() });
            }
            (answer, host_key, outlasts)
        };
        let (status, stdout, stderr) = answer(command, stdin);
        if stdout.len() + stderr.len() > MOST_SAID {
            let mut said = [stdout, stderr].concat();
            said.truncate(MOST_SAID);
            return Err(RemoteError::SaidTooMuch { said });
        }
        if outlasts {
            return Err(RemoteError::TimedOut { seconds: limit.as_secs(), said: [stdout, stderr].concat() });
        }
        Ok(Ran { host_key, status: Some(status), stdout, stderr })
    }
}

#[cfg(test)]
mod tests {
    use weft_domain::SshTarget;
    use weft_ports::SshKeys;
    use weft_testkit::remote_shell::{OUTLASTS, TestServer, answer};

    use super::*;
    use crate::TestSshKeys;

    async fn make() -> (FakeServers, TestServer) {
        let servers = FakeServers::default();
        let keys = TestSshKeys::default();
        let (ours, theirs) = (keys.generate("weft@srv_1"), keys.generate("someone"));
        let (own, fresh) = (keys.generate("owner@laptop"), keys.generate("weft@srv_1"));
        servers.add("203.0.113.10", answer);
        servers.outlasting("203.0.113.10", OUTLASTS);
        servers.authorize("203.0.113.10", "deploy", &own.public);
        servers.authorize("203.0.113.10", "deploy", &ours.public);
        servers.set_password("203.0.113.10", "deploy", "correct horse");
        let server = TestServer {
            target: SshTarget::parse("203.0.113.10", Some("deploy"), None).unwrap(),
            key: ours.private,
            stranger: theirs.private,
            other_host_key: "ssh-ed25519 AAAAsomethingElse".to_owned(),
            own_key: own.private,
            password: "correct horse".to_owned(),
            fresh_key: fresh.private,
            fresh_line: fresh.public,
        };
        (servers, server)
    }

    weft_testkit::remote_shell_contract!(async make(), weft_testkit::block_on);

    #[test]
    fn keeps_what_was_run_and_nothing_a_refused_connection_asked_for() {
        weft_testkit::block_on(async {
            let (servers, server) = make().await;
            let remote =
                Remote { target: &server.target, credential: Credential::Key(&server.key), host_key: None };
            servers.run(&remote, "echo hello", b"", Duration::from_secs(5)).await.unwrap();
            let stranger = Remote { credential: Credential::Key(&server.stranger), ..remote };
            assert!(servers.run(&stranger, "fail", b"", Duration::from_secs(5)).await.is_err());
            let ran: Vec<String> = servers.ran().into_iter().map(|r| r.command).collect();
            assert_eq!(ran, ["echo hello"]);
        });
    }
}
