//! The files of an app's caches, read and written without following a link (decision 0106). An app may change its
//! own folder while it runs, so a file in its cache could be a link to anywhere on the server, or a folder on the way
//! to it could be swapped for one between a look and a read. So a file is opened first, never through a link at its
//! end and never waiting on a pipe, and read only when `/proc/self/fd` names the very path it was looked for at
//! (whatever a path goes through, that names the file opened). What is put back goes through folders each looked at
//! first, none of them a link, into a new file that is then renamed into place.

use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// A plain file found in a cache's folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Found {
    /// Its path in the folder, `/` between its parts.
    pub(crate) path: String,
    pub(crate) size: u64,
    /// When it last changed, in milliseconds since 1970.
    pub(crate) modified: u64,
}

/// The plain files in `folder`, sorted by path, following no link, looking at no more than `most` entries, and
/// whether that was all of them.
pub(crate) fn walk(folder: &Path, most: usize) -> (Vec<Found>, bool) {
    let mut found = Vec::new();
    let mut left = most;
    let mut folders = vec![(folder.to_path_buf(), String::new())];
    while let Some((at, prefix)) = folders.pop() {
        let Ok(entries) = std::fs::read_dir(&at) else { continue };
        for entry in entries.flatten() {
            let Some(rest) = left.checked_sub(1) else {
                found.sort_by(|a: &Found, b| a.path.cmp(&b.path));
                return (found, false);
            };
            left = rest;
            // Neither the kind nor the metadata of a directory entry follows a link.
            let Ok(kind) = entry.file_type() else { continue };
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else { continue };
            let path = if prefix.is_empty() { name } else { format!("{prefix}/{name}") };
            if kind.is_dir() {
                folders.push((entry.path(), path));
            } else if kind.is_file() {
                let Ok(meta) = entry.metadata() else { continue };
                found.push(Found { path, size: meta.len(), modified: millis(meta.modified().ok()) });
            }
        }
    }
    found.sort_by(|a, b| a.path.cmp(&b.path));
    (found, true)
}

/// The bytes of the plain file at `path`, an absolute path with no link in it, when it is one and holds no more than
/// `largest` bytes. `None` for anything else: a link anywhere on the way, a pipe, a folder, a file that grew.
pub(crate) fn read_exactly(path: &Path, largest: u64) -> Option<Vec<u8>> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC)
        .open(path)
        .ok()?;
    if !opened_at(&file, path) {
        return None;
    }
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > largest {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(largest.saturating_add(1)).read_to_end(&mut bytes).ok()?;
    (u64::try_from(bytes.len()).unwrap_or(u64::MAX) <= largest).then_some(bytes)
}

/// Writes `bytes` to `base/path` as a file last changed at `modified` (milliseconds since 1970), making the folders
/// on the way: `base` is a folder with no link in it, and `path` is relative, each part a name (never `.` or `..`).
/// Refused when a part on the way is a link or not a folder; what was there is replaced only once the new file is whole.
pub(crate) fn write_within(base: &Path, path: &str, bytes: &[u8], modified: u64) -> std::io::Result<()> {
    let (at, name) = folder_within(base, path)?;
    let target = at.join(name);
    let staging = at.join(format!(".{name}.weft-restoring"));
    let _ = std::fs::remove_file(&staging);
    let written = write_new(&staging, bytes, modified).and_then(|()| std::fs::rename(&staging, &target));
    if written.is_err() {
        let _ = std::fs::remove_file(&staging);
    }
    written
}

/// Moves what is at `base/from` (a file, or a link as itself, never what it leads to) to `base/to`, in the same folder,
/// reached as `write_within` reaches it: `to` is replaced.
pub(crate) fn rename_within(base: &Path, from: &str, to: &str) -> std::io::Result<()> {
    let ((at, name), (to_at, to_name)) = (folder_within(base, from)?, folder_within(base, to)?);
    if at != to_at {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("{from}: not beside {to}"),
        ));
    }
    std::fs::rename(at.join(name), at.join(to_name))
}

/// The folder `path` is in, within `base`, made where it is missing, and its name: refused when `path` is not relative,
/// each part a name (never `.` or `..`), or a part on the way is a link or not a folder.
fn folder_within<'a>(base: &Path, path: &'a str) -> std::io::Result<(std::path::PathBuf, &'a str)> {
    let refused = |why: &str| std::io::Error::new(std::io::ErrorKind::InvalidInput, format!("{path}: {why}"));
    let parts: Vec<&str> = path.split('/').collect();
    let Some((name, folders)) = parts.split_last() else { return Err(refused("empty")) };
    let plain = |part: &str| {
        let mut components = Path::new(part).components();
        matches!(components.next(), Some(Component::Normal(_))) && components.next().is_none()
    };
    if !parts.iter().all(|part| plain(part)) {
        return Err(refused("not a plain path"));
    }
    let mut at = base.to_path_buf();
    for folder in folders {
        at.push(folder);
        match std::fs::create_dir(&at) {
            Ok(()) => continue,
            // It was there, or another file's writer has just made it.
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
        if !std::fs::symlink_metadata(&at)?.is_dir() {
            return Err(refused("a part of it is a link or a file"));
        }
    }
    Ok((at, name))
}

fn write_new(staging: &Path, bytes: &[u8], modified: u64) -> std::io::Result<()> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o644)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(staging)?;
    if !opened_at(&file, staging) {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "it is not where it was made"));
    }
    file.write_all(bytes)?;
    file.set_modified(UNIX_EPOCH + Duration::from_millis(modified))?;
    file.sync_all()
}

/// Whether `file` is the file at `path` itself, reached through no link: the path the system gives for it is `path`.
fn opened_at(file: &File, path: &Path) -> bool {
    let named: PathBuf =
        std::fs::read_link(format!("/proc/self/fd/{}", file.as_raw_fd())).unwrap_or_default();
    named == path
}

/// `at` in milliseconds since 1970, or 0 when it is unknown.
pub(crate) fn millis(at: Option<SystemTime>) -> u64 {
    let since = at.and_then(|at| at.duration_since(UNIX_EPOCH).ok()).unwrap_or_default();
    u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
}
