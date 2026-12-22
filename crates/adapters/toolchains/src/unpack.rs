//! Unpacking a checked `.tar.gz` into a folder, without the one folder every entry is in (`node-v22.11.0-linux-x64/`,
//! npm's `package/`), readable by every user: a build runs as another user from the agent (decision 0081).

use std::os::unix::fs::PermissionsExt;
use std::path::{Component, Path, PathBuf};

use flate2::read::GzDecoder;
use tar::{Archive, EntryType};
use weft_ports::{ToolchainError, read_at_most};

fn io(what: &str, e: &std::io::Error) -> ToolchainError {
    ToolchainError::Io(format!("could not unpack {what}: {e}"))
}

/// The entry's path inside the folder: without its first part, and never above the folder.
fn inside(path: &Path) -> Option<PathBuf> {
    let mut parts = path.components();
    parts.next()?;
    let rest: PathBuf = parts.collect();
    let plain = rest.components().all(|part| matches!(part, Component::Normal(_)));
    (plain && !rest.as_os_str().is_empty()).then_some(rest)
}

/// Whether a folder on the way to `path` in `into` is a link, which an entry would be written through.
pub(crate) fn through_a_link(into: &Path, path: &Path) -> bool {
    let mut at = into.to_path_buf();
    let parents = path.parent().map(Path::components).into_iter().flatten();
    parents.into_iter().any(|part| {
        at.push(part);
        std::fs::symlink_metadata(&at).is_ok_and(|meta| meta.file_type().is_symlink())
    })
}

/// Unpacks `archive` (`what` names it in an error) into `into`, which it makes.
pub(crate) fn unpack(archive: &[u8], into: &Path, what: &str) -> Result<(), ToolchainError> {
    std::fs::create_dir_all(into).map_err(|e| io(what, &e))?;
    let mut tar = Archive::new(GzDecoder::new(archive));
    let mut hard_links = Vec::new();
    for entry in tar.entries().map_err(|e| io(what, &e))? {
        let mut entry = entry.map_err(|e| io(what, &e))?;
        let Some(path) = inside(&entry.path().map_err(|e| io(what, &e))?) else { continue };
        let to = into.join(&path);
        let kind = entry.header().entry_type();
        if through_a_link(into, &path) {
            return Err(ToolchainError::Io(format!(
                "could not unpack {what}: {} is under a link",
                path.display()
            )));
        }
        if kind == EntryType::Directory {
            std::fs::create_dir_all(&to).map_err(|e| io(what, &e))?;
            continue;
        }
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent).map_err(|e| io(what, &e))?;
        }
        match kind {
            EntryType::Regular | EntryType::Continuous | EntryType::Symlink => {
                entry.unpack(&to).map_err(|e| io(what, &e))?;
            }
            EntryType::Link => {
                let target = entry.link_name().map_err(|e| io(what, &e))?.and_then(|link| inside(&link));
                hard_links.extend(target.map(|target| (into.join(target), to)));
            }
            _ => {}
        }
    }
    for (target, to) in hard_links {
        std::fs::copy(&target, &to).map_err(|e| io(what, &e))?;
    }
    open_to_all(into).map_err(|e| io(what, &e))
}

/// Folders 0755, files readable by all and runnable by all when their owner may run them; links as they are.
fn open_to_all(dir: &Path) -> std::io::Result<()> {
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o755))?;
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        if kind.is_dir() {
            open_to_all(&entry.path())?;
        } else if kind.is_file() {
            let mode = entry.metadata()?.permissions().mode() & 0o777;
            let mode = if mode & 0o100 != 0 { mode | 0o555 } else { mode | 0o444 };
            std::fs::set_permissions(entry.path(), std::fs::Permissions::from_mode(mode & !0o022))?;
        }
    }
    Ok(())
}

/// The most one file read out of an archive may be, however far it was packed down: Yarn's program is about 5 MB.
const LARGEST_FILE: u64 = 64 * 1024 * 1024;

/// The file at `path` inside `archive` (its first part left off), if it has one.
pub(crate) fn file_in(archive: &[u8], path: &str) -> Option<Vec<u8>> {
    let mut tar = Archive::new(GzDecoder::new(archive));
    for entry in tar.entries().ok()? {
        let entry = entry.ok()?;
        if entry.path().ok().and_then(|p| inside(&p)).is_some_and(|p| p == Path::new(path)) {
            return read_at_most(entry, LARGEST_FILE).ok();
        }
    }
    None
}

#[cfg(test)]
#[path = "unpack_tests.rs"]
mod tests;
