//! The SSH shell as the control plane holds it: whichever adapter it was given, behind one object-safe
//! trait. What a call borrows is copied, so the boxed future borrows the shell alone.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use weft_adapter_ssh::SshShell;
use weft_domain::SshTarget;
use weft_ports::{Credential, Ran, Remote, RemoteError, RemoteShell};

type Running<'a> = Pin<Box<dyn Future<Output = Result<Ran, RemoteError>> + Send + 'a>>;

/// What a call signs in with, owned.
pub enum SignIn {
    Key(String),
    Password(String),
}

impl std::fmt::Debug for SignIn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.credential().fmt(f)
    }
}

impl SignIn {
    fn of(credential: Credential<'_>) -> Self {
        match credential {
            Credential::Key(key) => Self::Key(key.to_owned()),
            Credential::Password(password) => Self::Password(password.to_owned()),
        }
    }

    fn credential(&self) -> Credential<'_> {
        match self {
            Self::Key(key) => Credential::Key(key),
            Self::Password(password) => Credential::Password(password),
        }
    }
}

/// One command on one server, everything it needs owned.
pub struct Call {
    pub target: SshTarget,
    pub sign_in: SignIn,
    pub host_key: Option<String>,
    pub command: String,
    pub stdin: Vec<u8>,
    pub limit: Duration,
}

impl std::fmt::Debug for Call {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Call")
            .field("target", &self.target)
            .field("command", &self.command)
            .finish_non_exhaustive()
    }
}

pub trait RunRemote: Send + Sync {
    fn run_owned(&self, call: Call) -> Running<'_>;
}

impl<T: RemoteShell> RunRemote for T {
    fn run_owned(&self, call: Call) -> Running<'_> {
        Box::pin(async move {
            let remote = Remote {
                target: &call.target,
                credential: call.sign_in.credential(),
                host_key: call.host_key.as_deref(),
            };
            self.run(&remote, &call.command, &call.stdin, call.limit).await
        })
    }
}

/// Whichever shell the control plane was given, shared by every request.
#[derive(Clone)]
pub struct Shell(pub Arc<dyn RunRemote>);

impl Shell {
    /// SSH to servers at public addresses alone, or to any where the operator lets private ones in.
    pub(crate) fn over_ssh(private: bool) -> Self {
        let ssh = SshShell::default();
        Self(Arc::new(if private { ssh } else { ssh.only_to(weft_domain::is_public) }))
    }
}

impl std::fmt::Debug for Shell {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Shell").finish_non_exhaustive()
    }
}

impl RemoteShell for Shell {
    fn run(
        &self,
        remote: &Remote<'_>,
        command: &str,
        stdin: &[u8],
        limit: Duration,
    ) -> impl Future<Output = Result<Ran, RemoteError>> + Send {
        self.0.run_owned(Call {
            target: remote.target.clone(),
            sign_in: SignIn::of(remote.credential),
            host_key: remote.host_key.map(str::to_owned),
            command: command.to_owned(),
            stdin: stdin.to_vec(),
            limit,
        })
    }
}
