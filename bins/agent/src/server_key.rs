//! The server's key (decision 0041) through a change of the control plane's secret key (decision 0176). A switched
//! control plane hands the server its key under the new key in the answer to a call made with its old one. The agent
//! keeps it in its data folder before it uses it, and starts with it from then on in place of the install's
//! `WEFT_AGENT_TOKEN`, which it cannot write; a new install removes the kept one, so the install's key wins again.
//! An install's key is an install key (decision 0180), which works only until the server's own key is used: the
//! control plane answers it with that key, which the agent keeps and uses the same way.

use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::{PoisonError, RwLock};

use crate::kept_file::read_if_there;

/// The file in the data folder the server's newest key is kept in, readable by the agent alone.
pub(crate) const FILE: &str = "server-key";

/// The key the agent calls the control plane with.
pub(crate) struct ServerKey {
    held: RwLock<String>,
    file: PathBuf,
}

impl std::fmt::Debug for ServerKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ServerKey").field("file", &self.file).finish_non_exhaustive()
    }
}

impl ServerKey {
    /// The key the agent starts with: the one kept in its data folder, else the install's.
    pub(crate) fn at_start(data_dir: &Path, install: &str) -> Self {
        let file = data_dir.join(FILE);
        let kept = read_if_there(&file).unwrap_or_else(|error| {
            tracing::warn!(path = %file.display(), %error, "cannot read this server's kept key: the install's is used");
            None
        });
        let kept = kept.and_then(|kept| String::from_utf8(kept).ok()).map(|kept| kept.trim().to_owned());
        let held = kept.filter(|kept| !kept.is_empty()).unwrap_or_else(|| install.to_owned());
        Self { held: RwLock::new(held), file }
    }

    pub(crate) fn bearer(&self) -> String {
        format!("Bearer {}", self.held.read().unwrap_or_else(PoisonError::into_inner))
    }

    /// Takes the key an answer of the control plane hands over, if it carries one.
    pub(crate) fn heard(&self, headers: &ureq::http::HeaderMap) {
        let handed = headers.get(weft_contracts::SERVER_KEY_HEADER).and_then(|value| value.to_str().ok());
        if let Some(handed) = handed {
            self.handed(handed);
        }
    }

    /// Takes `new`, the key a control plane handed it, when it names the team and server the key it holds names. It
    /// is kept first, so a restart starts with it too; a key it cannot keep is not used, and the server goes on with
    /// the one it has, which the control plane counts as old and hands the new one for again on its next call.
    pub(crate) fn handed(&self, new: &str) {
        if let Err(error) = self.take(new) {
            tracing::warn!(path = %self.file.display(), %error, "a new key for this server cannot be kept");
        }
    }

    /// One at a time: the agent's loops call at once, each answer hands the key over, and two keeping it together would
    /// write one file each other's way (a call failing to keep it, or a half-written file moved into place).
    fn take(&self, new: &str) -> std::io::Result<()> {
        let new = new.trim();
        let mut held = self.held.write().unwrap_or_else(PoisonError::into_inner);
        if new == *held || !same_holder(&held, new) {
            return Ok(());
        }
        keep(&self.file, new)?;
        new.clone_into(&mut held);
        Ok(())
    }
}

/// Whether `new` is a server's own key for the team and server the key it holds names, the server's own key or its
/// install key: a key for anyone else is never this server's, and an install key never takes the place of its own.
fn same_holder(held: &str, new: &str) -> bool {
    let own = |key: &str| weft_domain::ServerKey::read(key).map(|(named, _)| named);
    let installs = |key: &str| weft_domain::InstallKey::read(key).map(|(install, _)| install.holder());
    let held = own(held).or_else(|| installs(held));
    held.is_some_and(|held| own(new).as_ref() == Some(&held))
}

/// Writes `key` whole to a file beside `file` that the agent alone can read, then moves it into place, so a stop at any
/// moment leaves the old key or the new one, never part of one.
fn keep(file: &Path, key: &str) -> std::io::Result<()> {
    let partial = file.with_extension("partial");
    // A part left by a stop mid-write goes first, so the file is made afresh, readable by the agent alone.
    match std::fs::remove_file(&partial) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    let mut opened = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&partial)?;
    opened.write_all(key.as_bytes())?;
    opened.sync_all()?;
    std::fs::rename(&partial, file)
}

#[cfg(test)]
#[path = "server_key_tests.rs"]
mod tests;
