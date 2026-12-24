//! Rotating and revoking the SSH key Weft holds for a server it reaches over SSH (decision 0070), step for step
//! as `specs/tla/SshKey.tla` models them. A rotation adds its new key signing in with the old one, signs in with
//! the new one, swaps old for new in the store by compare-and-set, and only then removes the old key, signing in
//! with the old key itself; one that loses the swap removes its own. A revocation forgets the key first and then
//! removes it from the server. Each change to `authorized_keys` is one key's line (`KeyEdit`).

use std::time::Duration;

use weft_domain::{ConnectionKey, ServerConnection, ServerId, TeamId};
use weft_ports::{
    Credential, KeyEdit, KeySeen, Remote, RemoteError, RemoteShell, Sealer, ServerStore, SshKeys,
};

use crate::connect::{ConnectError, ssh_key_context};

/// What a rotation runs with the new key, to see the server lets it in before the old one is taken off.
pub const SIGN_IN_CHECK: &str = "true";

/// How long one SSH step may take.
const STEP_LIMIT: Duration = Duration::from_secs(60);

/// How often a revocation reads the key again when a rotation moved it meanwhile.
const REVOKE_TRIES: usize = 3;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum KeyError {
    #[error(transparent)]
    Connect(#[from] ConnectError),
    #[error(
        "the key Weft holds for {server} no longer opens it ({why}): `weft servers revoke-key {server}` forgets it, \
         and `weft servers rotate-key {server}` then makes one to add by hand"
    )]
    OldKeyRefused { server: ServerId, why: RemoteError },
    #[error(
        "{server} did not let the new key in ({why}), so Weft keeps the one it has: its sshd may read another file \
         than ~/.ssh/authorized_keys"
    )]
    NewKeyRefused { server: ServerId, why: RemoteError },
    /// `why` says what went wrong on the way to the server; this names the server.
    #[error("{server}: {why}")]
    Remote { server: ServerId, why: RemoteError },
    #[error(
        "{0}'s key was rotated or revoked while this ran: Weft holds the newer one; try again if need be"
    )]
    Changed(ServerId),
    #[error("the server's key does not open: it was sealed under another WEFT_SECRET_KEY")]
    KeyDoesNotOpen,
}

/// What a rotation did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rotated {
    /// The new key is on the server, and the old one is off it.
    Done { public_key: String },
    /// The new key is on the server and held, but the old one could not be taken off: its line, and why.
    OldLeft { public_key: String, old: String, why: String },
    /// Weft held no key (it was revoked): a new one is held, for the server's owner to add.
    ToAdd { public_key: String },
}

/// What a revocation did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Revoked {
    /// Forgotten, and taken off the server.
    Done,
    /// Forgotten, but not taken off the server: its line, to remove by hand, and why.
    Left { line: String, why: String },
    /// Weft held no key for it already.
    NoneHeld,
}

#[derive(Debug)]
pub struct SshKey<'a, S, K: ?Sized, X: ?Sized, R: ?Sized, F> {
    pub store: &'a S,
    pub keys: &'a K,
    pub sealer: &'a X,
    pub shell: &'a R,
    /// Makes an install stamp, newer than every one before it (decision 0180).
    pub stamp: F,
}

impl<S, K, X, R, F> SshKey<'_, S, K, X, R, F>
where
    S: ServerStore,
    K: SshKeys + ?Sized,
    X: Sealer + ?Sized,
    R: RemoteShell + ?Sized,
    F: Fn() -> u64 + Send + Sync,
{
    async fn connection(&self, team: &TeamId, id: &str) -> Result<ServerConnection, ConnectError> {
        let server = ServerId::parse(id).map_err(|_| ConnectError::NotFound(id.to_owned()))?;
        self.store.connection(team, &server).await?.ok_or_else(|| ConnectError::NotFound(id.to_owned()))
    }

    /// A fresh key for `server`: its public half, its private half, and the two as the store keeps them.
    fn fresh(&self, server: &ServerId) -> (String, String, ConnectionKey) {
        let pair = self.keys.generate(&format!("weft@{server}"));
        let sealed_key = self.sealer.seal(&pair.private, &ssh_key_context(server));
        let key = ConnectionKey { public_key: pair.public.clone(), sealed_key };
        (pair.public, pair.private, key)
    }

    fn open(&self, server: &ServerId, key: &ConnectionKey) -> Result<String, KeyError> {
        self.sealer.open(&key.sealed_key, &ssh_key_context(server)).map_err(|_| KeyError::KeyDoesNotOpen)
    }

    /// Replaces the key Weft holds for one of `team`'s servers with a new one, never leaving it without a key the
    /// server lets in.
    pub async fn rotate(&self, team: &TeamId, id: &str) -> Result<Rotated, KeyError> {
        let connection = self.connection(team, id).await?;
        let server = connection.id.clone();
        let (public, private, new) = self.fresh(&server);
        let Some(old) = connection.key.clone() else {
            // Nothing to sign in with: the owner adds the new key, as when the server was connected. Stamped now that none
            // is seen held, it outranks every install made before (decision 0251).
            let seen = KeySeen::NoKey { stamp: (self.stamp)() };
            if !self.store.swap_key(team, &server, seen, Some(new)).await.map_err(ConnectError::from)? {
                return Err(KeyError::Changed(server));
            }
            return Ok(Rotated::ToAdd { public_key: public });
        };
        let old_private = self.open(&server, &old)?;
        let with_old = Remote {
            target: &connection.target,
            credential: Credential::Key(&old_private),
            host_key: connection.host_key.as_deref(),
        };
        let seen = self.shell.edit_keys(&with_old, KeyEdit::Add(&public), STEP_LIMIT).await.map_err(
            |why| match why {
                RemoteError::KeyRefused(_) => KeyError::OldKeyRefused { server: server.clone(), why },
                why => KeyError::Remote { server: server.clone(), why },
            },
        )?;
        if connection.host_key.is_none() {
            self.store.pin_host_key(&server, &seen).await.map_err(ConnectError::from)?;
        }
        let with_old = Remote { host_key: Some(&seen), ..with_old };
        let with_new = Remote { credential: Credential::Key(&private), ..with_old };
        let signed_in = match self.shell.run(&with_new, SIGN_IN_CHECK, b"", STEP_LIMIT).await {
            Ok(ran) if ran.status == Some(0) => Ok(()),
            Ok(ran) => Err(RemoteError::Failed(format!("`true` ended with {:?}", ran.status))),
            Err(why) => Err(why),
        };
        if let Err(why) = signed_in {
            // Best effort: the line the server would not honour is Weft's to take back.
            let _ = self.shell.edit_keys(&with_old, KeyEdit::Drop(&public), STEP_LIMIT).await;
            return Err(KeyError::NewKeyRefused { server, why });
        }
        let swapped = self.store.swap_key(team, &server, KeySeen::Key(&old.public_key), Some(new)).await;
        if !swapped.map_err(ConnectError::from)? {
            // Lost to another rotation or a revocation: only this rotation knows its key, so it takes it off.
            let _ = self.shell.edit_keys(&with_new, KeyEdit::Drop(&public), STEP_LIMIT).await;
            return Err(KeyError::Changed(server));
        }
        match self.shell.edit_keys(&with_old, KeyEdit::Drop(&old.public_key), STEP_LIMIT).await {
            Ok(_) => Ok(Rotated::Done { public_key: public }),
            Err(why) => {
                Ok(Rotated::OldLeft { public_key: public, old: old.public_key, why: why.to_string() })
            }
        }
    }

    /// Forgets the key Weft holds for one of `team`'s servers, then takes it off the server, signing in with it.
    /// A server it cannot reach has the key forgotten all the same.
    pub async fn revoke(&self, team: &TeamId, id: &str) -> Result<Revoked, KeyError> {
        for _ in 0..REVOKE_TRIES {
            let connection = self.connection(team, id).await?;
            let server = connection.id.clone();
            let Some(key) = connection.key else { return Ok(Revoked::NoneHeld) };
            let forgot = self.store.swap_key(team, &server, KeySeen::Key(&key.public_key), None).await;
            if !forgot.map_err(ConnectError::from)? {
                continue;
            }
            let Ok(private) = self.open(&server, &key) else {
                let why = KeyError::KeyDoesNotOpen.to_string();
                return Ok(Revoked::Left { line: key.public_key, why });
            };
            let remote = Remote {
                target: &connection.target,
                credential: Credential::Key(&private),
                host_key: connection.host_key.as_deref(),
            };
            return Ok(
                match self.shell.edit_keys(&remote, KeyEdit::Drop(&key.public_key), STEP_LIMIT).await {
                    Ok(_) => Revoked::Done,
                    Err(why) => Revoked::Left { line: key.public_key, why: why.to_string() },
                },
            );
        }
        let server = ServerId::parse(id).map_err(|_| ConnectError::NotFound(id.to_owned()))?;
        Err(KeyError::Changed(server))
    }
}

#[cfg(test)]
#[path = "ssh_key_tests.rs"]
mod tests;
