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
use weft_ports::{Credential, MOST_SAID, Ran, Remote, RemoteError, RemoteShell};

/// How long a server has to answer at all, and then to finish the sign-in.
const CONNECT_LIMIT: Duration = Duration::from_secs(20);

/// Runs commands on servers over SSH, at any address a server's name resolves to unless held to fewer.
#[derive(Debug, Clone, Copy)]
pub struct SshShell {
    allowed: Option<fn(IpAddr) -> bool>,
    connect_limit: Duration,
    /// `CONNECT_LIMIT` too, or less in a test: of its own, so that reaching the server is not held to the test's.
    sign_in_limit: Duration,
}

impl Default for SshShell {
    fn default() -> Self {
        Self { allowed: None, connect_limit: CONNECT_LIMIT, sign_in_limit: CONNECT_LIMIT }
    }
}

impl SshShell {
    /// The same shell, connecting only to the addresses `allowed` accepts, as a server's name resolves at each
    /// connection: the address it connects to is the one that was judged.
    #[must_use]
    pub fn only_to(self, allowed: fn(IpAddr) -> bool) -> Self {
        Self { allowed: Some(allowed), ..self }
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

impl Said {
    /// Keeps `more` of one of the two outputs, or as much of it as there is room for under [`MOST_SAID`].
    fn hear(&mut self, more: &[u8], error: bool) -> Result<(), RemoteError> {
        let room = MOST_SAID.saturating_sub(self.stdout.len() + self.stderr.len());
        let kept = more.get(..room).unwrap_or(more);
        if error { &mut self.stderr } else { &mut self.stdout }.extend_from_slice(kept);
        if kept.len() < more.len() {
            return Err(RemoteError::SaidTooMuch { said: self.take() });
        }
        Ok(())
    }

    /// Its output and then its errors, moved out rather than copied: a megabyte is held once.
    fn take(&mut self) -> Vec<u8> {
        let mut said = std::mem::take(&mut self.stdout);
        said.append(&mut self.stderr);
        said
    }
}

/// Everything the command says, until the server closes the channel or it has said too much.
async fn read(mut reader: ChannelReadHalf, said: &mut Said) -> Result<(), RemoteError> {
    while let Some(message) = reader.wait().await {
        match message {
            ChannelMsg::Data { data } => said.hear(&data, false)?,
            ChannelMsg::ExtendedData { data, ext: 1 } => said.hear(&data, true)?,
            ChannelMsg::ExitStatus { exit_status } => said.status = Some(exit_status),
            _ => {}
        }
    }
    Ok(())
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
    let mut written = Ok(());
    let writing = async {
        written = write(&writer, stdin).await;
        Ok(())
    };
    // Whatever is still to be written, a command that has said too much is not waited for.
    tokio::try_join!(writing, read(reader, said))?;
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
    SshShell { allowed, connect_limit, .. }: SshShell,
) -> Result<(Handle<Trust>, String), RemoteError> {
    let target = remote.target;
    let seen = Arc::new(Mutex::new(None));
    let trust = Trust { expected: remote.host_key.map(str::to_owned), seen: Arc::clone(&seen) };
    // A connection quiet for longer than the command may run is dead; the wait for the command itself ends first, at
    // `limit`, so a command that said something and then ran out of time is told as that, with what it said.
    let quiet = limit.saturating_add(connect_limit);
    let config = Arc::new(client::Config { inactivity_timeout: Some(quiet), ..client::Config::default() });
    let reached = tokio::time::timeout(connect_limit, async {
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
            connect_limit.as_secs()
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

/// Signs in as `remote`'s user with its credential, or says the server refused it.
async fn sign_in(session: &mut Handle<Trust>, remote: &Remote<'_>) -> Result<(), RemoteError> {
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
    refused.map_or(Ok(()), Err)
}

impl RemoteShell for SshShell {
    async fn run(
        &self,
        remote: &Remote<'_>,
        command: &str,
        stdin: &[u8],
        limit: Duration,
    ) -> Result<Ran, RemoteError> {
        let (mut session, host_key) = connect(remote, limit, *self).await?;
        // The server decides how long the sign-in takes, and may say something all the while, so it is held to a limit
        // of its own: a quiet connection's would never come.
        tokio::time::timeout(self.sign_in_limit, sign_in(&mut session, remote)).await.map_err(|_| {
            let (target, within) = (remote.target, self.sign_in_limit.as_secs());
            RemoteError::Unreachable(format!(
                "{}:{} did not finish the sign-in within {within} seconds",
                target.host, target.port
            ))
        })??;
        let mut said = Said::default();
        let ran = tokio::time::timeout(limit, exec(&session, command, stdin, &mut said)).await;
        // The answer is already in hand; a server that drops the connection first loses nothing.
        let goodbye = session.disconnect(Disconnect::ByApplication, "", "en");
        let _closed = tokio::time::timeout(self.connect_limit, goodbye).await;
        let Ok(ran) = ran else {
            return Err(RemoteError::TimedOut { seconds: limit.as_secs(), said: said.take() });
        };
        ran?;
        let Said { status, stdout, stderr } = said;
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
