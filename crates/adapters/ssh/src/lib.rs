//! `RemoteShell` over SSH with russh (decision 0016). It signs in with the Ed25519 key Weft made for the
//! server (its seed, as `Ed25519SshKeys` keeps it) or, once, a password its owner gave (decision 0070), trusts
//! the server's own key the first time and holds to it after that, and feeds a command its standard input while
//! reading what it says, so neither side waits on the other.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use russh::client::{self, Handle, Msg};
use russh::keys::ssh_key::private::Ed25519Keypair;
use russh::keys::{PrivateKey, PrivateKeyWithHashAlg, PublicKey, PublicKeyOrCertificate};
use russh::{ChannelMsg, ChannelReadHalf, ChannelWriteHalf, Disconnect};
use weft_ports::{Credential, Ran, Remote, RemoteError, RemoteShell};

/// How long a server has to answer at all.
const CONNECT_LIMIT: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, Copy, Default)]
pub struct SshShell;

/// The key from its 32-byte seed in hex.
fn private_key(seed_hex: &str) -> Result<PrivateKey, RemoteError> {
    let unreadable = || RemoteError::Failed("the server's private key is not an Ed25519 seed".to_owned());
    if seed_hex.len() != 64 {
        return Err(unreadable());
    }
    let mut seed = [0u8; 32];
    for (i, byte) in seed.iter_mut().enumerate() {
        let pair = seed_hex.get(i * 2..i * 2 + 2).ok_or_else(unreadable)?;
        *byte = u8::from_str_radix(pair, 16).map_err(|_| unreadable())?;
    }
    Ok(PrivateKey::from(Ed25519Keypair::from_seed(&seed)))
}

/// Whether the OpenSSH line `line` is `key`, whatever its comment.
fn same_key(line: &str, key: &PublicKey) -> bool {
    PublicKey::from_openssh(line.trim()).is_ok_and(|known| known.key_data() == key.key_data())
}

/// Checks the server's key against the one first seen, and keeps what it was shown.
struct Trust {
    expected: Option<String>,
    seen: Arc<Mutex<Option<String>>>,
}

impl client::Handler for Trust {
    type Error = russh::Error;

    async fn check_server_key(&mut self, presented: &PublicKeyOrCertificate) -> Result<bool, Self::Error> {
        // Weft holds to one key per server; a certificate is not that key.
        let PublicKeyOrCertificate::PublicKey { key, .. } = presented else {
            return Ok(false);
        };
        let line = key.to_openssh().ok();
        *self.seen.lock().unwrap_or_else(PoisonError::into_inner) = line.clone();
        Ok(line.is_some() && self.expected.as_deref().is_none_or(|expected| same_key(expected, key)))
    }
}

fn failed(error: impl std::fmt::Display) -> RemoteError {
    RemoteError::Failed(error.to_string())
}

/// Feeds `stdin` and closes it.
async fn write(writer: &ChannelWriteHalf<Msg>, stdin: &[u8]) -> Result<(), RemoteError> {
    writer.data(stdin).await.map_err(failed)?;
    writer.eof().await.map_err(failed)
}

/// Everything the command says, until the server closes the channel.
async fn read(mut reader: ChannelReadHalf) -> (Option<u32>, Vec<u8>, Vec<u8>) {
    let (mut status, mut stdout, mut stderr) = (None, Vec::new(), Vec::new());
    while let Some(message) = reader.wait().await {
        match message {
            ChannelMsg::Data { data } => stdout.extend_from_slice(&data),
            ChannelMsg::ExtendedData { data, ext: 1 } => stderr.extend_from_slice(&data),
            ChannelMsg::ExitStatus { exit_status } => status = Some(exit_status),
            _ => {}
        }
    }
    (status, stdout, stderr)
}

async fn exec(
    session: &Handle<Trust>,
    command: &str,
    stdin: &[u8],
) -> Result<(Option<u32>, Vec<u8>, Vec<u8>), RemoteError> {
    let channel = session.channel_open_session().await.map_err(failed)?;
    let (reader, writer) = channel.split();
    writer.exec(true, command).await.map_err(failed)?;
    let (written, said) = tokio::join!(write(&writer, stdin), read(reader));
    // A command that exits without reading all of its input has still run: what it said is the answer.
    if said.0.is_none() {
        written?;
    }
    Ok(said)
}

async fn connect(remote: &Remote<'_>, limit: Duration) -> Result<(Handle<Trust>, String), RemoteError> {
    let target = remote.target;
    let seen = Arc::new(Mutex::new(None));
    let trust = Trust { expected: remote.host_key.map(str::to_owned), seen: Arc::clone(&seen) };
    let config = Arc::new(client::Config { inactivity_timeout: Some(limit), ..client::Config::default() });
    let address = (target.host.as_str(), target.port);
    let connected = tokio::time::timeout(CONNECT_LIMIT, client::connect(config, address, trust)).await;
    let found = seen.lock().unwrap_or_else(PoisonError::into_inner).clone();
    match connected {
        Err(_) => Err(RemoteError::Unreachable(format!(
            "{}:{} did not answer within {} seconds",
            target.host,
            target.port,
            CONNECT_LIMIT.as_secs()
        ))),
        Ok(Err(error)) => match (remote.host_key, found) {
            (Some(expected), Some(found)) => {
                Err(RemoteError::HostKeyChanged { expected: expected.to_owned(), found })
            }
            _ => Err(RemoteError::Unreachable(format!("{}:{}: {error}", target.host, target.port))),
        },
        Ok(Ok(session)) => Ok((session, found.unwrap_or_default())),
    }
}

impl RemoteShell for SshShell {
    async fn run(
        &self,
        remote: &Remote<'_>,
        command: &str,
        stdin: &[u8],
        limit: Duration,
    ) -> Result<Ran, RemoteError> {
        let (mut session, host_key) = connect(remote, limit).await?;
        let target = remote.target;
        let (user, whom) = (target.user.as_str(), format!("{}@{}", target.user, target.host));
        let refused = match remote.credential {
            Credential::Key(seed) => {
                let key = PrivateKeyWithHashAlg::new(Arc::new(private_key(seed)?), None);
                let signed_in = session.authenticate_publickey(user, key).await.map_err(failed)?;
                (!signed_in.success()).then_some(RemoteError::KeyRefused(whom))
            }
            Credential::Password(password) => {
                let signed_in = session.authenticate_password(user, password).await.map_err(failed)?;
                (!signed_in.success()).then_some(RemoteError::PasswordRefused(whom))
            }
        };
        if let Some(refused) = refused {
            return Err(refused);
        }
        let ran = tokio::time::timeout(limit, exec(&session, command, stdin)).await;
        // The answer is already in hand; a server that drops the connection first loses nothing.
        let _closed = session.disconnect(Disconnect::ByApplication, "", "en").await;
        let (status, stdout, stderr) = ran.map_err(|_| RemoteError::TimedOut(limit.as_secs()))??;
        Ok(Ran { host_key, status, stdout, stderr })
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
