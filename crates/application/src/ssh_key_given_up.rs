//! Weft giving its own SSH key to a server up by itself, once the server's agent has called in after the install
//! (decision 0251; `specs/tla/SshKeyGivenUp.tla`). The store says which keys are due and forgets one in a single step,
//! which hands over the key as it was; only then does Weft sign in with it, once, to take its own line off the server.
//! Nothing is tried again: a line it could not take off opens nothing, since nobody holds the key's private half, and
//! the team's activity log names it.

use std::time::Duration;

use weft_domain::{Activity, ServerConnection, ServerId};
use weft_ports::{
    ActivityStore, Clock, Credential, KeyEdit, Remote, RemoteShell, Sealer, ServerStoreError, SshInstallStore,
};

use crate::connect::ssh_key_context;
use crate::ssh_key::KeyError;
use crate::ssh_sessions::Audited;

/// Who gives the key up, as the activity log names them.
const BY: &str = "weft";

/// How long taking the line off may take once signed in: a server that hangs is not waited for longer, since nobody
/// asked and other servers' keys wait their turn.
const TAKE_OFF_LIMIT: Duration = Duration::from_secs(20);

#[derive(Debug)]
pub struct KeysGivenUp<'a, S, X: ?Sized, R: ?Sized, A: ?Sized, C: ?Sized> {
    pub installs: &'a S,
    pub sealer: &'a X,
    pub shell: &'a R,
    pub activity: &'a A,
    pub clock: &'a C,
}

impl<S, X, R, A, C> KeysGivenUp<'_, S, X, R, A, C>
where
    S: SshInstallStore,
    X: Sealer + ?Sized,
    R: RemoteShell + ?Sized,
    A: ActivityStore + ?Sized,
    C: Clock + ?Sized,
{
    /// The servers, every team's, whose key is due to go now.
    pub async fn due(&self) -> Result<Vec<ServerId>, ServerStoreError> {
        self.installs.keys_due(self.clock.now()).await
    }

    /// Gives `server`'s key up if it is still due, takes its line off the server, and tells its team. Whether there was
    /// a key to give up: none, and nothing said, once somebody else's turn, a revocation or a removal came first.
    pub async fn give_up(&self, server: &ServerId) -> Result<bool, ServerStoreError> {
        let Some(connection) = self.installs.give_up_key(server, self.clock.now()).await? else {
            return Ok(false);
        };
        let left = self.take_off(&connection).await;
        self.tell(connection, left).await;
        Ok(true)
    }

    /// Signs in with the key `connection` held to take its line off, or says why it could not, and the line.
    async fn take_off(&self, connection: &ServerConnection) -> Option<(String, String)> {
        let ServerConnection { id, team, target, host_key, .. } = connection;
        let key = connection.key.as_ref()?;
        let Ok(private) = self.sealer.open(&key.sealed_key, &ssh_key_context(id)) else {
            return Some((KeyError::KeyDoesNotOpen.to_string(), key.public_key.clone()));
        };
        let Self { shell, activity, clock, .. } = *self;
        let asked = "giving up Weft's SSH key";
        let shell = Audited { shell, activity, clock, team, server: id.as_str(), by: BY, asked };
        let credential = Credential::Key(&private);
        let remote = Remote { target, credential, host_key: host_key.as_deref() };
        let took = shell.edit_keys(&remote, KeyEdit::Drop(&key.public_key), TAKE_OFF_LIMIT).await;
        took.err().map(|why| (why.to_string(), key.public_key.clone()))
    }

    /// Writes down for the team that its key is given up, and what was `left`: in the control plane's own log where the
    /// activity log does not take it, since nobody asked and nobody is told otherwise.
    async fn tell(&self, connection: ServerConnection, left: Option<(String, String)>) {
        let ServerConnection { id: server, team, .. } = connection;
        let mut why = format!(
            "its agent has called in since the install; `weft servers rotate-key {server}` makes a new one"
        );
        if let Some((error, line)) = left {
            why.push_str(&format!(
                ". Weft could not take the key off {server} ({error}): remove this line from ~/.ssh/authorized_keys \
                 there, if it is there: {line}"
            ));
        }
        let what = format!("gave up its SSH key to {server}");
        let entry = Activity { team, at: self.clock.now(), by: BY.to_owned(), what, why, done: true };
        // ast-grep-ignore: entry-written-apart -- a lost entry is in this log (#1393, "Out").
        if let Err(error) = self.activity.record(entry.clone()).await {
            tracing::error!(
                team = %entry.team, %error,
                "the activity log did not take this: weft {}: {}", entry.what, entry.why
            );
        }
    }
}

#[cfg(test)]
#[path = "ssh_key_given_up_tests.rs"]
mod tests;
