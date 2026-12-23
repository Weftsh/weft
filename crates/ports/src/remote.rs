//! Running a command on a connected server over SSH, with the key Weft made for it (decision 0016) or, once, a
//! password its owner gave (decision 0070). The server's own key is trusted the first time it is seen and held to
//! after that.

use std::future::Future;
use std::time::Duration;

use weft_domain::SshTarget;

use crate::authorized_keys::{KEY_EDIT_COMMAND, KeyEdit};

/// What Weft signs in with.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Credential<'a> {
    /// The private key as `SshKeys` made it.
    Key(&'a str),
    /// A password the server's owner gave for one install: used once, never kept.
    Password(&'a str),
}

impl std::fmt::Debug for Credential<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Key(_) => "Key(<hidden>)",
            Self::Password(_) => "Password(<hidden>)",
        })
    }
}

/// Where to run, as whom and with what.
#[derive(Clone, Copy)]
pub struct Remote<'a> {
    pub target: &'a SshTarget,
    pub credential: Credential<'a>,
    /// The server's own key as first seen (`ssh-ed25519 AAAA…`), or `None` before the first connection.
    pub host_key: Option<&'a str>,
}

impl std::fmt::Debug for Remote<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Remote")
            .field("target", self.target)
            .field("host_key", &self.host_key)
            .finish_non_exhaustive()
    }
}

/// What a command did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ran {
    /// The server's own key, as it presented it: kept after the first connection.
    pub host_key: String,
    /// `None` when the command ended without one (killed by a signal).
    pub status: Option<u32>,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RemoteError {
    #[error("could not reach the server over SSH: {0}")]
    Unreachable(String),
    /// Something else answered at that address, or the server was reinstalled: nothing was sent to it.
    #[error(
        "the server's host key is not the one it had when Weft first connected ({expected}); it presented \
         {found}. If the server was reinstalled, connect it again"
    )]
    HostKeyChanged { expected: String, found: String },
    #[error(
        "the server did not accept Weft's key for {0}: add the public key to that user's authorized_keys"
    )]
    KeyRefused(String),
    #[error("the server refused the password for {0}")]
    PasswordRefused(String),
    /// Weft stopped waiting for the command: `said` is what it had written by then, its output and then its
    /// errors.
    #[error("the command was still running after {seconds} seconds")]
    TimedOut { seconds: u64, said: Vec<u8> },
    /// Weft stopped listening to the command: it had written more than [`MOST_SAID`]. `said` is the start of what it
    /// wrote, up to that many bytes, its output and then its errors.
    #[error("the command said more than {MOST_SAID} bytes, so Weft stopped listening to it")]
    SaidTooMuch { said: Vec<u8> },
    #[error("the SSH connection failed: {0}")]
    Failed(String),
}

/// The most a command may write, over both of its outputs: many times what an install says. Whoever connected the server
/// decides what answers there, so what it says is never held without end.
pub const MOST_SAID: usize = 1024 * 1024;

/// Runs commands on servers over SSH.
///
/// - `run` connects as the target's user with its credential, runs `command` with `stdin` on its standard input
///   (then closed), and waits for it to exit, up to `limit`. It returns the exit status, both outputs, and
///   the key the server presented.
/// - A command still running at `limit` is `TimedOut`, with what it had said by then.
/// - One that writes more than [`MOST_SAID`] is `SaidTooMuch`, as soon as it has, with what it had said: nothing past
///   that is held.
/// - A server that takes the connection and never finishes the sign-in is `Unreachable`, well before `limit`'s end.
/// - With `host_key` given, a server presenting any other key is `HostKeyChanged`, and nothing is run.
/// - A server that does not accept the key is `KeyRefused`; one that does not accept the password,
///   `PasswordRefused`.
/// - `edit_keys` changes the signed-in user's `authorized_keys` by one key, through `run`, and returns the key the
///   server presented: every adapter runs the same script, so none provides its own.
pub trait RemoteShell: Send + Sync {
    fn run(
        &self,
        remote: &Remote<'_>,
        command: &str,
        stdin: &[u8],
        limit: Duration,
    ) -> impl Future<Output = Result<Ran, RemoteError>> + Send;

    fn edit_keys(
        &self,
        remote: &Remote<'_>,
        edit: KeyEdit<'_>,
        limit: Duration,
    ) -> impl Future<Output = Result<String, RemoteError>> + Send {
        async move {
            let user = &remote.target.user;
            let script = edit.script().ok_or_else(|| {
                RemoteError::Failed("Weft writes only its own keys' lines into authorized_keys".to_owned())
            })?;
            let ran = self.run(remote, KEY_EDIT_COMMAND, script.as_bytes(), limit).await?;
            if ran.status == Some(0) {
                return Ok(ran.host_key);
            }
            let said = String::from_utf8_lossy(&ran.stderr);
            Err(RemoteError::Failed(format!("could not change {user}'s authorized_keys: {}", said.trim())))
        }
    }
}

/// A shared shell: what the control plane and a test can both hold.
impl<T: RemoteShell + ?Sized> RemoteShell for std::sync::Arc<T> {
    fn run(
        &self,
        remote: &Remote<'_>,
        command: &str,
        stdin: &[u8],
        limit: Duration,
    ) -> impl Future<Output = Result<Ran, RemoteError>> + Send {
        (**self).run(remote, command, stdin, limit)
    }
}
