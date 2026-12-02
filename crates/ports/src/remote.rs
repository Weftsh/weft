//! Running a command on a connected server over SSH, with the key Weft made for it (decision 0016). The
//! server's own key is trusted the first time it is seen and held to after that.

use std::future::Future;
use std::time::Duration;

use weft_domain::SshTarget;

/// Where to run, as whom and with what.
#[derive(Clone, Copy)]
pub struct Remote<'a> {
    pub target: &'a SshTarget,
    /// The private key as `SshKeys` made it.
    pub private_key: &'a str,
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
    #[error("the command was still running after {0} seconds")]
    TimedOut(u64),
    #[error("the SSH connection failed: {0}")]
    Failed(String),
}

/// Runs commands on servers over SSH.
///
/// - `run` connects as the target's user with `private_key`, runs `command` with `stdin` on its standard input
///   (then closed), and waits for it to exit, up to `limit`. It returns the exit status, both outputs, and
///   the key the server presented.
/// - With `host_key` given, a server presenting any other key is `HostKeyChanged`, and nothing is run.
/// - A server that does not accept the key is `KeyRefused`.
pub trait RemoteShell: Send + Sync {
    fn run(
        &self,
        remote: &Remote<'_>,
        command: &str,
        stdin: &[u8],
        limit: Duration,
    ) -> impl Future<Output = Result<Ran, RemoteError>> + Send;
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
