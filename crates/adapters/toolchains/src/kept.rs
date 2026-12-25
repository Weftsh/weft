//! What the server keeps: each part in `<root>/<tool>/<version>` (`node/22.11.0`, `pnpm/9.15.0`), put there whole by
//! one rename once it is fetched, checked and unpacked beside it, so a part that is there is whole; `.used` in it is
//! written each time something is provided with it, and pruning goes by when that was.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

use weft_domain::Version;
use weft_ports::ToolchainError;

/// A folder left half unpacked (the agent stopped) goes once it is this old.
const STALE: Duration = Duration::from_secs(3600);
const USED: &str = ".used";
const LTS: &str = ".lts";

static STAGED: AtomicU64 = AtomicU64::new(0);

fn io(what: &str, e: &std::io::Error) -> ToolchainError {
    ToolchainError::Io(format!("{what}: {e}"))
}

#[derive(Debug)]
pub(crate) struct Kept {
    root: PathBuf,
}

impl Kept {
    pub(crate) const fn new(root: PathBuf) -> Self {
        Self { root }
    }

    pub(crate) fn folder(&self, tool: &str, version: Version) -> PathBuf {
        self.root.join(tool).join(version.to_string())
    }

    pub(crate) fn has(&self, tool: &str, version: Version) -> bool {
        self.folder(tool, version).is_dir()
    }

    /// The folder of `tool` at `version` when the server keeps it, marked as used now.
    pub(crate) fn take(&self, tool: &str, version: Version) -> Result<Option<PathBuf>, ToolchainError> {
        let folder = self.folder(tool, version);
        if !folder.is_dir() {
            return Ok(None);
        }
        std::fs::write(folder.join(USED), b"").map_err(|e| io("could not mark a toolchain used", &e))?;
        Ok(Some(folder))
    }

    /// The versions of `tool` the server keeps, with the LTS codename kept beside each.
    pub(crate) fn versions(&self, tool: &str) -> Vec<(Version, Option<String>)> {
        let Ok(entries) = std::fs::read_dir(self.root.join(tool)) else { return Vec::new() };
        entries
            .filter_map(Result::ok)
            .filter_map(|entry| {
                let version = Version::parse(entry.file_name().to_str()?)?;
                let lts =
                    std::fs::read_to_string(entry.path().join(LTS)).ok().filter(|name| !name.is_empty());
                Some((version, lts))
            })
            .collect()
    }

    /// An empty folder beside where `tool` at `version` goes, to unpack into: made afresh, past any that an agent killed
    /// while it unpacked left under the same process id.
    pub(crate) fn staging(&self, tool: &str, version: Version) -> Result<PathBuf, ToolchainError> {
        let parent = self.root.join(tool);
        std::fs::create_dir_all(&parent).map_err(|e| io("could not make the toolchains folder", &e))?;
        std::fs::set_permissions(&parent, std::fs::Permissions::from_mode(0o755))
            .map_err(|e| io("could not open the toolchains folder", &e))?;
        loop {
            let n = STAGED.fetch_add(1, Ordering::Relaxed);
            let staged = parent.join(format!(".staging-{version}-{}-{n}", std::process::id()));
            match std::fs::create_dir(&staged) {
                Ok(()) => return Ok(staged),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(io("could not make a folder to unpack into", &e)),
            }
        }
    }

    /// Puts `staged` in place, marked as used, with its LTS codename beside it; when another build put the same part
    /// there first, keeps that one.
    pub(crate) fn place(
        &self,
        staged: &Path,
        tool: &str,
        version: Version,
        lts: Option<&str>,
    ) -> Result<PathBuf, ToolchainError> {
        std::fs::write(staged.join(USED), b"").map_err(|e| io("could not mark a toolchain used", &e))?;
        if let Some(lts) = lts {
            std::fs::write(staged.join(LTS), lts)
                .map_err(|e| io("could not keep a release's codename", &e))?;
        }
        let folder = self.folder(tool, version);
        if std::fs::rename(staged, &folder).is_err() && folder.is_dir() {
            discard(staged);
        } else if !folder.is_dir() {
            return Err(ToolchainError::Io(format!("could not keep {}", folder.display())));
        }
        Ok(folder)
    }

    /// Removes each part used longer ago than `unused_for` for which `keep` says no, and any folder left half
    /// unpacked an hour ago: the parts removed, as `(tool, version)`.
    pub(crate) fn prune(
        &self,
        keep: impl Fn(&str, Version) -> bool,
        unused_for: Duration,
    ) -> Result<Vec<(String, Version)>, ToolchainError> {
        let Ok(tools) = std::fs::read_dir(&self.root) else { return Ok(Vec::new()) };
        let mut removed = Vec::new();
        for tool in tools.filter_map(Result::ok) {
            let Some(name) = tool.file_name().to_str().map(str::to_owned) else { continue };
            let entries =
                std::fs::read_dir(tool.path()).map_err(|e| io("could not read the toolchains", &e))?;
            for entry in entries.filter_map(Result::ok) {
                let path = entry.path();
                let file = entry.file_name();
                let file = file.to_str().unwrap_or_default();
                if file.starts_with(".staging-") {
                    if older_than(&path, STALE) {
                        discard(&path);
                    }
                    continue;
                }
                let Some(version) = Version::parse(file) else { continue };
                if !keep(&name, version) && older_than(&path.join(USED), unused_for) {
                    discard(&path);
                    removed.push((name.clone(), version));
                }
            }
        }
        removed.sort();
        Ok(removed)
    }
}

/// Whether `path` was last written at least `age` ago (a part with no `.used` counts as unused for ever).
fn older_than(path: &Path, age: Duration) -> bool {
    let modified = std::fs::metadata(path).and_then(|meta| meta.modified());
    modified.map_or(true, |at| SystemTime::now().duration_since(at).unwrap_or_default() >= age)
}

/// Removes `path`, renamed out of the way first so that nothing finds it half removed.
pub(crate) fn discard(path: &Path) {
    // What cannot be removed now is a stale folder the next prune removes.
    let _ = std::fs::remove_dir_all(out_of_the_way(path));
}

/// Where `path` is once it is renamed to a name nothing is at; `path` when it cannot be.
fn out_of_the_way(path: &Path) -> PathBuf {
    loop {
        let n = STAGED.fetch_add(1, Ordering::Relaxed);
        let gone = path.with_file_name(format!(".staging-gone-{}-{n}", std::process::id()));
        // An agent killed while it removed one had the same process id.
        if std::fs::symlink_metadata(&gone).is_ok() {
            continue;
        }
        return if std::fs::rename(path, &gone).is_ok() { gone } else { path.to_path_buf() };
    }
}

#[cfg(test)]
#[path = "kept_tests.rs"]
mod tests;
