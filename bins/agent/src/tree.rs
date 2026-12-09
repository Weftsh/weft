//! A folder the agent made, whatever modes what it holds were given (an archive's entries, a build's commands):
//! removed whole, its folders opened to their owner where they would stop that.

use std::os::unix::fs::PermissionsExt;
use std::path::Path;

/// Removes `path` and everything in it, as `remove_dir_all` does, and as well where a folder in it may not be listed
/// or changed by its owner (an archive's own mode, or the read-only folders of Go's module cache), by opening each
/// folder to its owner first. Root lists and changes any folder, so only an agent that is not root needs the second
/// try.
pub(crate) fn remove(path: &Path) -> std::io::Result<()> {
    match std::fs::remove_dir_all(path) {
        Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => {
            set_folders(path, 0o700);
            std::fs::remove_dir_all(path)
        }
        done => done,
    }
}

/// Gives `root` and every folder in it `mode`, each before it is read, never through a link.
/// A list, not recursion: a tree as deep as paths go would not fit a thread's stack.
pub(crate) fn set_folders(root: &Path, mode: u32) {
    let mut left = vec![root.to_path_buf()];
    while let Some(folder) = left.pop() {
        // A link is never followed: `set_permissions` would change what it leads to.
        if !std::fs::symlink_metadata(&folder).is_ok_and(|found| found.is_dir()) {
            continue;
        }
        let _ = std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(mode));
        let Ok(entries) = std::fs::read_dir(&folder) else { continue };
        let folders = entries.flatten().filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()));
        left.extend(folders.map(|entry| entry.path()));
    }
}

#[cfg(test)]
#[path = "tree_tests.rs"]
mod tests;
