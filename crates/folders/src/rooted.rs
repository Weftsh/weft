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

/// How often the kernel is asked before its "try again" is taken for an answer: each try fails only where something was
/// renamed on the server within it, and a build that writes beside this renames all the time.
const TRIES: u32 = 1_000;

fn found(root: &Folder, name: &str) -> Result<Folder> {
    let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC;
    let resolve = ResolveFlags::IN_ROOT | ResolveFlags::NO_MAGICLINKS;
    let mut tries = 1;
    loop {
        match openat2(root, name, flags, Mode::empty(), resolve) {
            // Something was renamed, anywhere on the server, as the kernel followed a `..` of a link there: it cannot
            // say that the way stayed inside, and asks to be asked again.
            Err(Errno::AGAIN) if tries < TRIES => tries += 1,
            Err(Errno::NOSYS) => return root.folder(name),
            found => return found.map(Folder::from).map_err(Into::into),
        }
        std::thread::yield_now();
    }
}
