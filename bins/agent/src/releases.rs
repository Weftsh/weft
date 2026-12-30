//! The releases folder (decision 0069): each release this server took, unpacked in `<data>/releases/<version>/`,
//! beside `current` (what systemd starts) and `previous` (what it goes back to); `trial`, while the release just
//! taken has not called in (its version, then how many times it was started, which the script systemd runs before
//! each start counts); and `went-back`, the release this server last went back from and why, said in every claim
//! until one is answered.

use std::io::Write;
use std::path::{Path, PathBuf};

use weft_contracts::{Update, WentBack};
use weft_domain::ServerReach;

use crate::kept_file::read_if_there;
use crate::release_check;

pub(crate) const CURRENT: &str = "current";
pub(crate) const PREVIOUS: &str = "previous";
pub(crate) const TRIAL: &str = "trial";
pub(crate) const WENT_BACK: &str = "went-back";

/// What puts another release here where this agent cannot: it does not know how Weft reaches its server.
fn newest() -> String {
    format!("{}.", ServerReach::newest_agent_either_way("<server>"))
}

/// Weft's release key, compiled in by the release workflow: the raw Ed25519 public key, in hexadecimal.
const RELEASE_KEY: Option<&str> = option_env!("WEFT_RELEASE_PUBLIC_KEY");

/// What the agent did with an update it was told of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Moved {
    /// It took the release: the next agent systemd starts runs it.
    Took(String),
    /// It went back to the release before.
    WentBack,
}

#[derive(Debug, Clone)]
pub struct Releases {
    dir: PathBuf,
    /// Weft's key, as `ed25519:<hex>`.
    key: Option<String>,
    /// Whether the running agent was started from this folder, and so can be moved by its links.
    runs_from_here: bool,
    /// Root certificates a download may be trusted by besides Mozilla's (`SSL_CERT_FILE`).
    roots: Option<PathBuf>,
}

impl Releases {
    /// The releases under `data_dir`, checked against the key the agent was built with, for the agent running now.
    pub fn standard(data_dir: &Path) -> Self {
        let exe = std::env::current_exe().ok();
        Self::new(data_dir, release_key(), exe.as_deref())
    }

    /// The releases under `data_dir`, checked against `key` (`ed25519:<hex>`), for an agent started from `exe`.
    pub fn new(data_dir: &Path, key: Option<String>, exe: Option<&Path>) -> Self {
        let dir = data_dir.join("releases");
        let exe = exe.and_then(|exe| exe.canonicalize().ok());
        let runs_from_here = exe.zip(dir.canonicalize().ok()).is_some_and(|(exe, dir)| exe.starts_with(dir));
        Self { dir, key, runs_from_here, roots: None }
    }

    /// The same, trusting the root certificates in the PEM file `roots` too when a release is fetched.
    #[must_use]
    pub fn with_roots(self, roots: Option<PathBuf>) -> Self {
        Self { roots, ..self }
    }

    /// Whether this agent can take a release itself: built with Weft's key and started from the releases folder.
    pub fn updates_itself(&self) -> bool {
        self.key.is_some() && self.runs_from_here
    }

    /// Why it cannot, for the agent's first line.
    pub fn why_not(&self) -> Option<String> {
        if self.key.is_none() {
            Some(format!(
                "it was built without Weft's release key, so it cannot move to a new one. {}",
                newest()
            ))
        } else if !self.runs_from_here {
            Some(format!("it was not started from {}. {}", self.dir.display(), newest()))
        } else {
            None
        }
    }

    /// What it last went back from and why, until a claim has said so. One that cannot be read is said in the log.
    pub fn went_back(&self) -> Option<WentBack> {
        self.went_back_noted().unwrap_or_default()
    }

    /// As `went_back`, or why it cannot be read: it may have gone back from one.
    fn went_back_noted(&self) -> std::io::Result<Option<WentBack>> {
        let path = self.dir.join(WENT_BACK);
        let held = read_if_there(&path).inspect_err(|error| {
            tracing::error!(path = %path.display(), %error, "cannot read which release this server went back from");
        })?;
        Ok(held.and_then(|held| String::from_utf8(held).ok()).and_then(|text| {
            let (version, why) = text.split_once('\n')?;
            let why = why.trim_end();
            let unanswered = why == crate::moving::UNANSWERED;
            (!version.is_empty()).then(|| WentBack { version: version.into(), why: why.into(), unanswered })
        }))
    }

    /// The release on trial: taken, and not yet called in on. A trial noted for a release that never became
    /// `current` (the power went between the two) is not the running one's. One that cannot be read may be: the current
    /// release counts as on trial, or nothing would take it back.
    pub fn on_trial(&self) -> Option<String> {
        let current = std::fs::read_link(self.dir.join(CURRENT)).ok()?.to_str()?.to_owned();
        let Ok(held) = read_if_there(&self.dir.join(TRIAL)) else { return Some(current) };
        let text = String::from_utf8(held?).ok()?;
        (text.lines().next() == Some(current.as_str())).then_some(current)
    }

    /// Makes `claim`, which says what this server last went back from. Once it is answered, the release running is
    /// healthy and that has been said. What could not be read was not, and is kept for the next claim.
    pub fn said_in<T, E>(&self, claim: impl FnOnce(Option<WentBack>) -> Result<T, E>) -> Result<T, E> {
        let noted = self.went_back_noted();
        let unread = noted.is_err();
        let claimed = claim(noted.unwrap_or_default())?;
        if unread {
            remove(&self.dir.join(TRIAL));
        } else {
            self.called_in();
        }
        Ok(claimed)
    }

    /// A claim was answered: the release running is healthy, and the control plane has heard what it went back from.
    pub fn called_in(&self) {
        for name in [TRIAL, WENT_BACK] {
            remove(&self.dir.join(name));
        }
    }

    /// Does what the control plane said: takes the release, or goes back to the one before.
    pub fn apply(&self, update: &Update) -> Result<Moved, String> {
        match update {
            Update::Take { version, releases } => {
                self.take(version, releases).map(|()| Moved::Took(version.clone()))
            }
            Update::GoBack => self.go_back(None).map(|()| Moved::WentBack),
            Update::Unknown => Err(format!(
                "the control plane told this agent, Weft {}, to do something it does not know. {}",
                weft_contracts::VERSION,
                newest()
            )),
        }
    }

    /// Takes `version` from `releases`: fetched, checked against Weft's key, unpacked beside the others and made
    /// current, on trial, with what was current kept as previous. Nothing changes unless all of that succeeds: the
    /// trial is noted before `current` moves, as a release made current with no trial is one nothing ever takes back.
    pub fn take(&self, version: &str, releases: &str) -> Result<(), String> {
        let key = self
            .key
            .as_deref()
            .filter(|_| self.runs_from_here)
            .ok_or_else(|| self.why_not().unwrap_or_default())?;
        if !plain(version) {
            return Err(format!("`{version}` is not a release version"));
        }
        let archive = release_check::fetch_checked(releases, version, key, self.roots.as_deref())?;
        let partial = self.dir.join(format!(".{version}.partial"));
        release_check::unpack(&archive, &partial)?;
        let failed = |e: std::io::Error| format!("cannot take {version}: {e}");
        let unpacked = self.dir.join(version);
        let was = std::fs::read_link(self.dir.join(CURRENT)).ok();
        if was.as_deref() == Some(Path::new(version)) {
            // Already current (told again before it restarted): the folder systemd starts is left as it is.
            std::fs::remove_dir_all(&partial).map_err(failed)?;
        } else {
            if unpacked.exists() {
                std::fs::remove_dir_all(&unpacked).map_err(failed)?;
            }
            std::fs::rename(&partial, &unpacked).map_err(failed)?;
        }
        self.note_trial(version).map_err(failed)?;
        let kept =
            was.filter(|was| was != Path::new(version)).map_or(Ok(()), |was| self.link(PREVIOUS, &was));
        if let Err(error) = kept.and_then(|()| self.link(CURRENT, Path::new(version))) {
            remove(&self.dir.join(TRIAL));
            return Err(failed(error));
        }
        self.prune();
        Ok(())
    }

    /// Removes every release but `current` and `previous`, and whatever an earlier take left unfinished: a server
    /// keeps two releases, never one per update it ever took.
    fn prune(&self) {
        let keep: Vec<_> =
            [CURRENT, PREVIOUS].iter().filter_map(|l| std::fs::read_link(self.dir.join(l)).ok()).collect();
        let Ok(entries) = std::fs::read_dir(&self.dir) else { return };
        for entry in entries.flatten() {
            let name = PathBuf::from(entry.file_name());
            let folder = entry.file_type().is_ok_and(|t| t.is_dir());
            if folder
                && !keep.contains(&name)
                && let Err(error) = std::fs::remove_dir_all(entry.path())
            {
                tracing::warn!(path = %entry.path().display(), %error, "cannot remove a release");
            }
        }
    }

    /// Goes back to the release before: `current` points where `previous` did, and `previous` goes, so going back
    /// twice never comes forward again. With `why`, the next claim says which release it went back from and why.
    pub fn go_back(&self, why: Option<(&str, &str)>) -> Result<(), String> {
        let previous = std::fs::read_link(self.dir.join(PREVIOUS))
            .map_err(|_| "there is no release to go back to".to_owned())?;
        let failed = |e: std::io::Error| format!("cannot go back to {}: {e}", previous.display());
        self.link(CURRENT, &previous).map_err(failed)?;
        std::fs::remove_file(self.dir.join(PREVIOUS)).map_err(failed)?;
        remove(&self.dir.join(TRIAL));
        match why {
            Some((version, why)) => self.could_not_run(version, why),
            None => Ok(()),
        }
    }

    /// Notes that this server could not take or run `version`, and why: its next claim says so, and halts the
    /// rollout.
    pub fn could_not_run(&self, version: &str, why: &str) -> Result<(), String> {
        let why = why.replace('\n', " ");
        std::fs::create_dir_all(&self.dir)
            .and_then(|()| std::fs::write(self.dir.join(WENT_BACK), format!("{version}\n{why}\n")))
            .map_err(|e| format!("cannot note that {version} did not run: {e}"))
    }

    /// Notes that `version` is on trial, started no times yet, whole and on the disk before the next step.
    fn note_trial(&self, version: &str) -> std::io::Result<()> {
        let fresh = self.dir.join(format!(".{TRIAL}.new"));
        let mut file = std::fs::File::create(&fresh)?;
        file.write_all(format!("{version}\n0\n").as_bytes())?;
        file.sync_all()?;
        std::fs::rename(&fresh, self.dir.join(TRIAL))
    }

    /// Points `name` at `target` (a release's folder name) in one step: a new link renamed over the old.
    fn link(&self, name: &str, target: &Path) -> std::io::Result<()> {
        let fresh = self.dir.join(format!(".{name}.new"));
        remove(&fresh);
        std::os::unix::fs::symlink(target, &fresh)?;
        std::fs::rename(&fresh, self.dir.join(name))
    }
}

/// Weft's public key, as the agent was built with it, which every release's sums are signed with.
pub(crate) fn release_key() -> Option<String> {
    RELEASE_KEY.and_then(key_named)
}

/// `key`, Weft's public key in hexadecimal, as the signature check names it; a key that is not 32 bytes is none.
fn key_named(key: &str) -> Option<String> {
    let key = key.trim();
    (key.len() == 64 && key.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| format!("ed25519:{}", key.to_ascii_lowercase()))
}

/// A release version is a folder name and part of an address: letters, digits, `.`, `-` and `_`, never starting
/// with a dot.
pub(crate) fn plain(version: &str) -> bool {
    !version.is_empty()
        && version.len() <= 64
        && !version.starts_with('.')
        && version.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

/// Removes a file that may not be there; any other failure is said, and left.
fn remove(path: &Path) {
    if let Err(error) = std::fs::remove_file(path)
        && error.kind() != std::io::ErrorKind::NotFound
    {
        tracing::error!(path = %path.display(), %error, "cannot remove a note of a release");
    }
}

#[cfg(test)]
#[path = "releases_tests.rs"]
pub(crate) mod tests;
