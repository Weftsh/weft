//! The runtime service moves to each release the agent moves to, never on the agent's word (decision 0132). The agent
//! is the `weft` user, and what it says could be anyone's who holds that user; so the service reads only which release
//! the agent runs (`<data>/releases/current`), and when that is newer than its own, fetches it itself from Weft's
//! releases, checks Weft's signature on its sums and the archive against them (decision 0069), lays its agent program
//! beside its own as root's, and starts again from it. It never goes back to an older release.

use std::path::{Path, PathBuf};

use crate::release_check;
use crate::releases::{self, CURRENT};

/// The runtime service's own copies of the agent's program (`<version>/weft-agent`, and `current`), as the install
/// lays them out.
pub(crate) const PROGRAMS: &str = "/usr/local/lib/weft/runtime";

/// How a runtime service follows the agent's releases.
#[derive(Debug)]
pub(crate) struct RuntimeUpdate {
    /// The agent's releases: only which one is current is read.
    agent: PathBuf,
    /// Where the service's own copies are.
    programs: PathBuf,
    /// Weft's releases, as the install named them.
    releases: String,
    /// Weft's key, which every release's sums are signed with.
    key: String,
    /// The release this service runs.
    own: String,
    /// Root certificates a download may be trusted by besides Mozilla's, as this service's own `SSL_CERT_FILE` names
    /// them.
    own_roots: Option<PathBuf>,
    /// The agent's settings, whose `SSL_CERT_FILE` counts where this service has none of its own.
    agent_settings: Option<PathBuf>,
}

impl RuntimeUpdate {
    /// How the service started from `exe`, of release `own`, follows the agent of `data`, taking releases from
    /// `releases` checked against `key`; or why it does not.
    pub(crate) fn new(
        data: &Path,
        programs: &Path,
        releases: Option<String>,
        key: Option<String>,
        exe: Option<&Path>,
        own: &str,
    ) -> Result<Self, String> {
        let key = key.ok_or("it was built without Weft's release key")?;
        let releases = releases.filter(|r| !r.is_empty()).ok_or("WEFT_RELEASES names no releases to take")?;
        let exe = exe.and_then(|exe| exe.canonicalize().ok());
        let from_here = exe.zip(programs.canonicalize().ok()).is_some_and(|(exe, dir)| exe.starts_with(dir));
        if !from_here {
            return Err(format!("it was not started from {}", programs.display()));
        }
        Ok(Self {
            agent: data.join("releases"),
            programs: programs.to_path_buf(),
            releases,
            key,
            own: own.to_owned(),
            own_roots: None,
            agent_settings: None,
        })
    }

    /// The same, trusting the root certificates in the PEM file `own` too when a release is fetched, or else those that
    /// the agent's settings in `agent_settings` name.
    pub(crate) fn with_roots(self, own: Option<PathBuf>, agent_settings: &Path) -> Self {
        Self { own_roots: own, agent_settings: Some(agent_settings.to_path_buf()), ..self }
    }

    /// The root certificates to trust besides Mozilla's. The agent's settings are read at each release: the unit of this
    /// service names no such file, no release rewrites a unit, and nothing starts this service again when they change.
    /// They are root's to write, never the weft user's.
    pub(crate) fn roots(&self) -> Option<PathBuf> {
        self.own_roots.clone().or_else(|| {
            let settings = std::fs::read_to_string(self.agent_settings.as_ref()?).ok()?;
            let named =
                settings.lines().filter_map(|line| line.strip_prefix("SSL_CERT_FILE=")).next_back()?;
            let named = named.trim();
            // Quoted, as systemd lets a value be in the same file.
            let bare = ['"', '\'']
                .iter()
                .find_map(|quote| named.strip_prefix(*quote)?.strip_suffix(*quote))
                .unwrap_or(named);
            (!bare.is_empty()).then(|| PathBuf::from(bare))
        })
    }

    /// The release the agent runs, when it is newer than this service's own.
    pub(crate) fn wanted(&self) -> Option<String> {
        let current = std::fs::read_link(self.agent.join(CURRENT)).ok()?;
        let version = current.to_str()?.to_owned();
        (releases::plain(&version) && newer(&version, &self.own)).then_some(version)
    }

    /// Fetches `version` itself, checked against Weft's key, and makes its agent program the one the service starts
    /// next, keeping no copy of a release before it. Nothing changes unless all of that succeeds.
    pub(crate) fn take(&self, version: &str) -> Result<(), String> {
        if !releases::plain(version) || !newer(version, &self.own) {
            return Err(format!("`{version}` is not a release after {}", self.own));
        }
        let roots = self.roots();
        let archive = release_check::fetch_checked(&self.releases, version, &self.key, roots.as_deref())?;
        let partial = self.programs.join(format!(".{version}.partial"));
        release_check::unpack(&archive, &partial)?;
        let failed = |e: std::io::Error| format!("cannot take {version}: {e}");
        // Its own copy is of the agent's program alone.
        std::fs::remove_file(partial.join("weft-router")).map_err(failed)?;
        let unpacked = self.programs.join(version);
        if unpacked.exists() {
            std::fs::remove_dir_all(&unpacked).map_err(failed)?;
        }
        std::fs::rename(&partial, &unpacked).map_err(failed)?;
        let fresh = self.programs.join(".current.new");
        drop(std::fs::remove_file(&fresh));
        std::os::unix::fs::symlink(version, &fresh).map_err(failed)?;
        std::fs::rename(&fresh, self.programs.join(CURRENT)).map_err(failed)?;
        self.prune(version);
        Ok(())
    }

    /// Removes every copy but `version`'s: the service only ever moves forward.
    fn prune(&self, version: &str) {
        let Ok(entries) = std::fs::read_dir(&self.programs) else { return };
        for entry in entries.flatten() {
            let folder = entry.file_type().is_ok_and(|t| t.is_dir());
            if folder
                && entry.file_name() != version
                && let Err(error) = std::fs::remove_dir_all(entry.path())
            {
                tracing::warn!(path = %entry.path().display(), %error, "cannot remove a copy of a release");
            }
        }
    }
}

/// Whether release `version` comes after `than`: their numbers compared in turn (`0.10.0` after `0.9.1`), and a
/// release that is not numbers alone after nothing.
pub(crate) fn newer(version: &str, than: &str) -> bool {
    let numbers = |v: &str| v.split('.').map(|part| part.parse::<u64>().ok()).collect::<Option<Vec<_>>>();
    match (numbers(version), numbers(than)) {
        (Some(version), Some(than)) => version > than,
        _ => false,
    }
}

#[cfg(test)]
#[path = "runtime_update_tests.rs"]
mod tests;
