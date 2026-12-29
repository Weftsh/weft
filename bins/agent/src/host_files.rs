//! What an agent finds on its server's disk (decision 0212). It runs as `weft`, not root, so some files are shut to it:
//! each is said to be there, not there, or unreadable, and never the last as the second. Server hygiene reads the host
//! through these alone (the Rust rule pack holds it), since a file skipped in silence once read as a check passed.

use std::io::ErrorKind;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::time::SystemTime;

use weft_domain::glob::glob_matches;
use weft_domain::ssh::keys_only::Kept;
use weft_domain::{HostFile, Timestamp};

/// What the file at `path` says. Bytes that are not UTF-8 (a comment in an old encoding) are replaced, not refused.
pub(crate) fn file(path: &Path) -> HostFile {
    match std::fs::read(path) {
        Ok(bytes) => HostFile::Said(String::from_utf8_lossy(&bytes).into_owned()),
        // A folder of that name says nothing, to sshd and apt as to this.
        Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::IsADirectory) => {
            HostFile::Absent
        }
        Err(_) => HostFile::Unreadable,
    }
}

/// The names in the folder at `path`, in order; none when there is no such folder, and an error when it is shut.
pub(crate) fn names(path: &Path) -> std::io::Result<Vec<String>> {
    let entries = match std::fs::read_dir(path) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut names = Vec::new();
    for entry in entries {
        names.push(entry?.file_name().to_string_lossy().into_owned());
    }
    names.sort();
    Ok(names)
}

/// Each file a pattern such as `/etc/ssh/sshd_config.d/*.conf` finds under `root`, in name order, as `glob(7)` finds
/// it. `*` alone is understood, in the file's name alone: a pattern that asks for more is said to be unreadable, not
/// to match nothing.
pub(crate) fn matching(root: &Path, pattern: &str) -> Vec<HostFile> {
    let (folder, name) = pattern.rsplit_once('/').unwrap_or(("", pattern));
    if folder.contains('*') || pattern.contains(['?', '[', '\\', '{', '~']) {
        return vec![HostFile::Unreadable];
    }
    let folder = root.join(folder.trim_start_matches('/'));
    if !name.contains('*') {
        return vec![file(&folder.join(name))];
    }
    let Ok(names) = names(&folder) else { return vec![HostFile::Unreadable] };
    names
        .iter()
        .filter(|found| !found.starts_with('.') && glob_matches(name, found))
        .map(|found| file(&folder.join(found)))
        .collect()
}

/// Whether something of this name is there, a link that leads nowhere on this machine too; `None` when nobody can say.
pub(crate) fn is_there(path: &Path) -> Option<bool> {
    match std::fs::symlink_metadata(path) {
        Ok(_) => Some(true),
        Err(error) if error.kind() == ErrorKind::NotFound => Some(false),
        Err(_) => None,
    }
}

/// Where the link at `path` leads; `None` where there is no link to read.
pub(crate) fn link(path: &Path) -> Option<std::path::PathBuf> {
    std::fs::read_link(path).ok()
}

/// Where `path` really is, all links followed; `None` where it leads nowhere or nobody can say.
pub(crate) fn real(path: &Path) -> Option<std::path::PathBuf> {
    std::fs::canonicalize(path).ok()
}

/// Who may change the file or the folder at `path`; `None` where there is none to ask.
pub(crate) fn kept(path: &Path) -> Option<Kept> {
    let found = std::fs::metadata(path).ok()?;
    Some(Kept { owner: found.uid(), group: found.gid(), mode: found.mode() })
}

/// When the text, the owner or the mode of the file at `path` was last changed, or of the link there; `None` where there
/// is none to ask. Nobody can set this time back, as they can when it was written.
pub(crate) fn changed(path: &Path) -> Option<Timestamp> {
    let at = |found: std::fs::Metadata| {
        let millis = found.ctime().checked_mul(1000)?.checked_add(found.ctime_nsec() / 1_000_000)?;
        u64::try_from(millis).ok().map(Timestamp::from_millis)
    };
    let of = |found: std::io::Result<std::fs::Metadata>| found.ok().and_then(at);
    of(std::fs::symlink_metadata(path)).max(of(std::fs::metadata(path)))
}

/// When the file at `path` was last written; `None` where there is none to ask.
pub(crate) fn written(path: &Path) -> Option<Timestamp> {
    let at = std::fs::metadata(path).ok()?.modified().ok()?;
    let since = at.duration_since(SystemTime::UNIX_EPOCH).ok()?;
    Some(Timestamp::from_millis(u64::try_from(since.as_millis()).ok()?))
}
