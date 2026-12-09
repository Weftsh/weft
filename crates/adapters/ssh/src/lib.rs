//! `RemoteShell` over SSH with russh (decision 0016). It signs in with the Ed25519 key Weft made for the
//! server (its seed, as `Ed25519SshKeys` keeps it) or, once, a password its owner gave (decision 0070), trusts
//! the server's own key the first time and holds to it after that, and feeds a command its standard input while
//! reading what it says, so neither side waits on the other. A shell can be held to the addresses a rule accepts
//! (`only_to`): the control plane holds it to public ones, so a server's address can never point it at its own
//! network (decision 0111).

use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use russh::client::{self, Handle, Msg};
use russh::keys::ssh_key::private::Ed25519Keypair;
use russh::keys::{PrivateKey, PrivateKeyWithHashAlg, PublicKey, PublicKeyOrCertificate};
use russh::{ChannelMsg, ChannelReadHalf, ChannelWriteHalf, Disconnect};
use weft_ports::{Credential, Ran, Remote, RemoteError, RemoteShell};

/// How long a server has to answer at all.
const CONNECT_LIMIT: Duration = Duration::from_secs(20);

/// Runs commands on servers over SSH, at any address a server's name resolves to unless held to fewer.
#[derive(Debug, Clone, Copy, Default)]
pub struct SshShell {
    allowed: Option<fn(IpAddr) -> bool>,
}

impl SshShell {
    /// The same shell, connecting only to the addresses `allowed` accepts, as a server's name resolves at each
    /// connection: the address it connects to is the one that was judged.
    #[must_use]
    pub fn only_to(self, allowed: fn(IpAddr) -> bool) -> Self {
        Self { allowed: Some(allowed) }
    }
}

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

/// What a command has said so far: kept outside the wait for it, so a wait cut short keeps what came before.
#[derive(Default)]
struct Said {
    status: Option<u32>,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}

/// Everything the command says, until the server closes the channel.
async fn read(mut reader: ChannelReadHalf, said: &mut Said) {
    while let Some(message) = reader.wait().await {
        match message {
            ChannelMsg::Data { data } => said.stdout.extend_from_slice(&data),
            ChannelMsg::ExtendedData { data, ext: 1 } => said.stderr.extend_from_slice(&data),
            ChannelMsg::ExitStatus { exit_status } => said.status = Some(exit_status),
            _ => {}
        }
    }
}

async fn exec(
    session: &Handle<Trust>,
    command: &str,
    stdin: &[u8],
    said: &mut Said,
) -> Result<(), RemoteError> {
    let channel = session.channel_open_session().await.map_err(failed)?;
    let (reader, writer) = channel.split();
    writer.exec(true, command).await.map_err(failed)?;
    let (written, ()) = tokio::join!(write(&writer, stdin), read(reader, said));
    // A command that exits without reading all of its input has still run: what it said is the answer.
    if said.status.is_none() {
        written?;
    }
    Ok(())
}

/// The addresses `remote`'s name resolves to, keeping only those `allowed` accepts when there is a rule.
async fn addresses(
    remote: &Remote<'_>,
    allowed: Option<fn(IpAddr) -> bool>,
) -> Result<Vec<SocketAddr>, RemoteError> {
    let target = remote.target;
    let unreachable =
        |why: String| RemoteError::Unreachable(format!("{}:{}: {why}", target.host, target.port));
    let resolved = tokio::net::lookup_host((target.host.as_str(), target.port)).await;
    let resolved: Vec<SocketAddr> = resolved.map_err(|error| unreachable(error.to_string()))?.collect();
    let Some(allowed) = allowed else {
        return Ok(resolved);
    };
    let kept: Vec<SocketAddr> = resolved.into_iter().filter(|address| allowed(address.ip())).collect();
    if kept.is_empty() {
        return Err(unreachable("not at a public address".to_owned()));
    }
    Ok(kept)
}

async fn connect(
    remote: &Remote<'_>,
    limit: Duration,
    allowed: Option<fn(IpAddr) -> bool>,
) -> Result<(Handle<Trust>, String), RemoteError> {
    let target = remote.target;
    let seen = Arc::new(Mutex::new(None));
    let trust = Trust { expected: remote.host_key.map(str::to_owned), seen: Arc::clone(&seen) };
    // A connection quiet for longer than the command may run is dead; the wait for the command itself ends first, at
    // `limit`, so a command that said something and then ran out of time is told as that, with what it said.
    let quiet = limit.saturating_add(CONNECT_LIMIT);
    let config = Arc::new(client::Config { inactivity_timeout: Some(quiet), ..client::Config::default() });
    let reached = tokio::time::timeout(CONNECT_LIMIT, async {
        let addresses = addresses(remote, allowed).await?;
        Ok(client::connect(config, addresses.as_slice(), trust).await)
    })
    .await;
    let found = seen.lock().unwrap_or_else(PoisonError::into_inner).clone();
    match reached {
        Err(_) => Err(RemoteError::Unreachable(format!(
            "{}:{} did not answer within {} seconds",
            target.host,
            target.port,
            CONNECT_LIMIT.as_secs()
        ))),
        Ok(Err(refused)) => Err(refused),
        Ok(Ok(Err(error))) => match (remote.host_key, found) {
            (Some(expected), Some(found)) => {
                Err(RemoteError::HostKeyChanged { expected: expected.to_owned(), found })
            }
            _ => Err(RemoteError::Unreachable(format!("{}:{}: {error}", target.host, target.port))),
        },
        Ok(Ok(Ok(session))) => Ok((session, found.unwrap_or_default())),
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
        let (mut session, host_key) = connect(remote, limit, self.allowed).await?;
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
        let mut said = Said::default();
        let ran = tokio::time::timeout(limit, exec(&session, command, stdin, &mut said)).await;
        // The answer is already in hand; a server that drops the connection first loses nothing.
        let _closed = session.disconnect(Disconnect::ByApplication, "", "en").await;
        let Said { status, stdout, stderr } = said;
        let Ok(ran) = ran else {
            return Err(RemoteError::TimedOut { seconds: limit.as_secs(), said: [stdout, stderr].concat() });
        };
        ran?;
        Ok(Ran { host_key, status, stdout, stderr })
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;

#[cfg(test)]
#[cfg(feature = "openssh")]
#[path = "openssh_tests.rs"]
mod openssh_tests;
