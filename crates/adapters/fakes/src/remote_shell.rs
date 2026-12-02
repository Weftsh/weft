//! Servers reachable over SSH, in memory: each has a host key, the public keys it accepts, and a function
//! that answers the commands run on it. What was run is kept, so a test can say nothing else was.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use weft_ports::{Ran, Remote, RemoteError, RemoteShell};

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
    /// The base64 blobs of the public keys in `authorized_keys`, with the user each is for.
    authorized: Vec<(String, String)>,
    answer: Answer,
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
        let server = Host { host_key: host_key.clone(), authorized: Vec::new(), answer: Arc::new(answer) };
        inner.hosts.insert(host.to_owned(), server);
        host_key
    }

    /// Adds `public_key` (OpenSSH's line) to `user`'s `authorized_keys` on `host`.
    pub fn authorize(&self, host: &str, user: &str, public_key: &str) {
        let blob = public_key.split_whitespace().nth(1).unwrap_or_default().to_owned();
        if let Some(server) = lock(&self.inner).hosts.get_mut(host) {
            server.authorized.push((user.to_owned(), blob));
        }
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
        _limit: Duration,
    ) -> Result<Ran, RemoteError> {
        let target = remote.target;
        let (answer, host_key) = {
            let mut inner = lock(&self.inner);
            let server = inner.hosts.get(&target.host).ok_or_else(|| {
                RemoteError::Unreachable(format!("no server answers at {}:{}", target.host, target.port))
            })?;
            let host_key = server.host_key.clone();
            if let Some(expected) = remote.host_key.filter(|expected| *expected != host_key) {
                return Err(RemoteError::HostKeyChanged { expected: expected.to_owned(), found: host_key });
            }
            let ours = public_of(remote.private_key);
            let accepted = server
                .authorized
                .iter()
                .any(|(user, blob)| *user == target.user && ours.as_deref() == Some(blob.as_str()));
            if !accepted {
                return Err(RemoteError::KeyRefused(format!("{}@{}", target.user, target.host)));
            }
            let answer = Arc::clone(&server.answer);
            inner.ran.push(RanCommand {
                host: target.host.clone(),
                user: target.user.clone(),
                command: command.to_owned(),
                stdin: stdin.to_vec(),
            });
            (answer, host_key)
        };
        let (status, stdout, stderr) = answer(command, stdin);
        Ok(Ran { host_key, status: Some(status), stdout, stderr })
    }
}

#[cfg(test)]
mod tests {
    use weft_domain::SshTarget;
    use weft_ports::SshKeys;
    use weft_testkit::remote_shell::{TestServer, answer};

    use super::*;
    use crate::TestSshKeys;

    async fn make() -> (FakeServers, TestServer) {
        let servers = FakeServers::default();
        let keys = TestSshKeys::default();
        let (ours, theirs) = (keys.generate("weft@srv_1"), keys.generate("someone"));
        servers.add("203.0.113.10", answer);
        servers.authorize("203.0.113.10", "deploy", &ours.public);
        let server = TestServer {
            target: SshTarget::parse("203.0.113.10", Some("deploy"), None).unwrap(),
            key: ours.private,
            stranger: theirs.private,
            other_host_key: "ssh-ed25519 AAAAsomethingElse".to_owned(),
        };
        (servers, server)
    }

    weft_testkit::remote_shell_contract!(async make(), weft_testkit::block_on);

    #[test]
    fn keeps_what_was_run_and_nothing_a_refused_connection_asked_for() {
        weft_testkit::block_on(async {
            let (servers, server) = make().await;
            let remote = Remote { target: &server.target, private_key: &server.key, host_key: None };
            servers.run(&remote, "echo hello", b"", Duration::from_secs(5)).await.unwrap();
            let stranger = Remote { private_key: &server.stranger, ..remote };
            assert!(servers.run(&stranger, "fail", b"", Duration::from_secs(5)).await.is_err());
            let ran: Vec<String> = servers.ran().into_iter().map(|r| r.command).collect();
            assert_eq!(ran, ["echo hello"]);
        });
    }
}
