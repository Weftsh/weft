//! A folder found in a filesystem as a process whose root it is would find it.

use std::io::{ErrorKind, Result};
use std::path::Path;

use rustix::fs::{Mode, OFlags, ResolveFlags, mkdirat, openat2};
use rustix::io::Errno;

use crate::folder::Folder;

/// The folder `name` in the filesystem at `root` (an image's), made where it is missing. A link there leads where it
/// leads for a process whose root `root` is, and never out of it. A kernel before 5.6 cannot say where that is: there,
/// a link is refused.
pub fn folder_in_root(root: &Path, name: &str) -> Result<Folder> {
    let root = Folder::open(root)?;
    match found(&root, name) {
        Err(error) if error.kind() == ErrorKind::NotFound => {
            mkdirat(&root, name, Mode::from_raw_mode(0o755))?;
            found(&root, name)
        }
        found => found,
    }
}

fn found(root: &Folder, name: &str) -> Result<Folder> {
    let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC;
    match openat2(root, name, flags, Mode::empty(), ResolveFlags::IN_ROOT | ResolveFlags::NO_MAGICLINKS) {
        Ok(folder) => Ok(Folder::from(folder)),
        Err(Errno::NOSYS) => root.folder(name),
        Err(error) => Err(error.into()),
    }
}
