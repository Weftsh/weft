//! The SSH shell as the control plane holds it: whichever adapter it was given, behind one object-safe
//! trait. What a call borrows is copied, so the boxed future borrows the shell alone.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use weft_domain::SshTarget;
use weft_ports::{Ran, Remote, RemoteError, RemoteShell};

type Running<'a> = Pin<Box<dyn Future<Output = Result<Ran, RemoteError>> + Send + 'a>>;

/// One command on one server, everything it needs owned.
pub struct Call {
    pub target: SshTarget,
    pub private_key: String,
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
                private_key: &call.private_key,
                host_key: call.host_key.as_deref(),
            };
            self.run(&remote, &call.command, &call.stdin, call.limit).await
        })
    }
}

/// Whichever shell the control plane was given, shared by every request.
#[derive(Clone)]
pub struct Shell(pub Arc<dyn RunRemote>);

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
            private_key: remote.private_key.to_owned(),
            host_key: remote.host_key.map(str::to_owned),
            command: command.to_owned(),
            stdin: stdin.to_vec(),
            limit,
        })
    }
}
