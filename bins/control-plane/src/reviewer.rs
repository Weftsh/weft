//! The demo's reviewer (decision 2432): whether an email and a password are the ones the operator set, and the command
//! that makes the password's digest.

use std::io::{BufRead, BufReader, Read};
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::Semaphore;
use weft_adapter_crypto::{Argon2id, sha256_hex};
use weft_ports::{NoDigest, PasswordDigest, Passwords};

use crate::config::Config;
use crate::reviewer_settings::ReviewerSettings;

/// The shortest password a digest is made of, in characters.
const LEAST_PASSWORD: usize = 16;
/// The longest password that is looked at, in bytes.
const MOST_PASSWORD: usize = 256;
/// How many passwords are checked at once, each for the memory its digest says.
const CHECKED_AT_ONCE: usize = 2;
/// How long one waits for its turn.
const PATIENCE: Duration = Duration::from_secs(2);

/// Tells the reviewer from everybody else.
pub struct Reviewer {
    email: String,
    digest: PasswordDigest,
    passwords: Arc<dyn Passwords>,
    turns: Arc<Semaphore>,
}

impl std::fmt::Debug for Reviewer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Reviewer(<hidden>)")
    }
}

/// Not a "no": nothing was checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("too many passwords are being checked at once: try again in a few seconds")]
pub struct TryAgain;

impl Reviewer {
    /// The one the operator set, if any.
    pub(crate) fn set_by(config: &Config) -> Option<Arc<Self>> {
        config.reviewer.as_ref().map(|settings| Arc::new(Self::of(settings, Arc::new(Argon2id))))
    }

    pub fn of(settings: &ReviewerSettings, passwords: Arc<dyn Passwords>) -> Self {
        Self {
            email: settings.email.to_lowercase(),
            digest: settings.digest.clone(),
            passwords,
            turns: Arc::new(Semaphore::new(CHECKED_AT_ONCE)),
        }
    }

    /// Whether `email` and `password` are the reviewer's. The password is checked whatever the email is, so how long the
    /// answer takes does not say which of the two was wrong.
    pub async fn is(&self, email: &str, password: &str) -> Result<bool, TryAgain> {
        if password.len() > MOST_PASSWORD {
            return Ok(false);
        }
        let turn = tokio::time::timeout(PATIENCE, Arc::clone(&self.turns).acquire_owned()).await;
        let turn = turn.map_err(|_| TryAgain)?.map_err(|_| TryAgain)?;
        let (passwords, digest) = (Arc::clone(&self.passwords), self.digest.clone());
        let password = password.to_owned();
        let right = tokio::task::spawn_blocking(move || {
            // Kept until the check ends: it goes on, and holds its memory, when whoever asked is gone.
            let _turn = turn;
            passwords.is(&password, &digest)
        });
        let right = right.await.map_err(|_| TryAgain)?;
        Ok(right && email.to_lowercase() == self.email)
    }

    /// A short name for the digest it holds, made from it one way: another once the setting changes.
    pub fn digest_id(&self) -> String {
        sha256_hex(format!("weft demo reviewer\n{}", self.digest.as_str()).as_bytes())
            .chars()
            .take(16)
            .collect()
    }
}

/// Why `digest-password` printed no digest. None of them says anything of what it read.
#[derive(Debug, thiserror::Error)]
pub enum DigestRefused {
    #[error("the password has fewer than {LEAST_PASSWORD} characters: choose a longer one")]
    Short,
    #[error(
        "the password has more than {MOST_PASSWORD} bytes, which no sign-in accepts: choose a shorter one"
    )]
    Long,
    #[error("the password is not UTF-8 text")]
    NotText,
    #[error("reading the password from standard input: {0}")]
    Unread(#[from] std::io::Error),
    #[error(transparent)]
    NotMade(#[from] NoDigest),
}

/// `weft-control-plane digest-password`: the digest of the password on the first line of `input`, without the line's end.
pub fn digest_password(
    input: impl Read,
    passwords: &impl Passwords,
) -> Result<PasswordDigest, DigestRefused> {
    let mut line = Vec::new();
    // Room for the longest password and its line's end; one byte more is too long already.
    BufReader::new(input).take(MOST_PASSWORD as u64 + 2).read_until(b'\n', &mut line)?;
    let password = line.strip_suffix(b"\n").map_or(&*line, |line| line.strip_suffix(b"\r").unwrap_or(line));
    if password.len() > MOST_PASSWORD {
        return Err(DigestRefused::Long);
    }
    let password = std::str::from_utf8(password).map_err(|_| DigestRefused::NotText)?;
    if password.chars().count() < LEAST_PASSWORD {
        return Err(DigestRefused::Short);
    }
    Ok(passwords.digest(password)?)
}

#[cfg(test)]
#[path = "reviewer_tests.rs"]
mod tests;
