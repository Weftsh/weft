//! Removing what a repository, a build or an app wrote: whole, whatever modes its folders were given, however deep
//! it goes, and never what a link in it leads to.

use std::ffi::{CStr, CString};
use std::io::{ErrorKind, Result};
use std::os::fd::BorrowedFd;
use std::path::Path;

use rustix::fs::{AtFlags, Mode, fchmod, openat, unlinkat};
use rustix::io::Errno;

use crate::descent::{Descent, FOLDER, not_a_folder};
use crate::entry::{Kind, Meta};
use crate::folder::{Folder, beside};
use crate::walk::list;

/// How many folders are taken from one listing: the rest are listed again once those are gone, so what is held of a
/// folder is bounded however many are in it.
const AT_ONCE: usize = 4096;

/// Removes what is at `path`: a folder with everything in it, or a file or a link as itself. Nothing there is not an
/// error. The folders above it are the caller's own, not one of those this crate goes into.
pub fn remove(path: &Path) -> Result<()> {
    let (above, name) = beside(path)?;
    match Folder::open(above) {
        Ok(above) => remove_in(above.at(), &name),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

/// Removes `name` in `folder`, whatever it is.
pub(crate) fn remove_in(folder: BorrowedFd<'_>, name: &CStr) -> Result<()> {
    match Meta::at(folder, name) {
        Ok(meta) if meta.kind == Kind::Folder => {}
        Ok(_) => return unlink(folder, name, AtFlags::empty()),
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    }
    let Some(top) = open(folder, name)? else { return unlink(folder, name, AtFlags::empty()) };
    let mut place = Descent::new(top);
    let mut levels = vec![Level { name: name.to_owned(), left: Vec::new(), listed: false }];
    while let Some(level) = levels.last_mut() {
        if let Some(name) = level.left.pop() {
            if down(&mut place, &name)? {
                levels.push(Level { name, left: Vec::new(), listed: false });
            }
            continue;
        }
        if !level.listed {
            level.listed = empty(place.at(), &mut level.left)?;
            continue;
        }
        let Some(done) = levels.pop() else { break };
        if levels.is_empty() {
            unlink(folder, &done.name, AtFlags::REMOVEDIR)?;
        } else {
            place.up()?;
            unlink(place.at(), &done.name, AtFlags::REMOVEDIR)?;
        }
    }
    Ok(())
}

struct Level {
    name: CString,
    /// Folders in it, to go into.
    left: Vec<CString>,
    /// Whether those are the last of them.
    listed: bool,
}

/// Removes everything in `folder` that is not a folder, and names the folders; whether it named all of them.
fn empty(folder: BorrowedFd<'_>, folders: &mut Vec<CString>) -> Result<bool> {
    let mut each = |name: &CStr, kind: Kind| {
        if kind != Kind::Folder {
            unlink(folder, name, AtFlags::empty())?;
            return Ok(true);
        }
        folders.push(name.to_owned());
        Ok(folders.len() < AT_ONCE)
    };
    match list(folder, &mut each) {
        // Its owner may list it and not pass through it.
        Err(error) if error.kind() == ErrorKind::PermissionDenied => {
            fchmod(folder, Mode::RWXU)?;
            list(folder, each)
        }
        listed => listed,
    }
}

/// Unlinks `name` in `folder`, opening the folder to its owner where its mode would stop that (an archive's own mode,
/// or Go's read-only module cache). Root changes any folder, so only an agent that is not root needs the second try.
fn unlink(folder: BorrowedFd<'_>, name: &CStr, flags: AtFlags) -> Result<()> {
    let removed = match unlinkat(folder, name, flags) {
        Err(Errno::ACCESS) => {
            fchmod(folder, Mode::RWXU)?;
            unlinkat(folder, name, flags)
        }
        removed => removed,
    };
    match removed {
        // Gone already, whoever removed it.
        Ok(()) | Err(Errno::NOENT) => Ok(()),
        Err(error) => Err(error.into()),
    }
}

/// Goes into the folder `name`; not into what turned into something else, which is removed as that.
fn down(place: &mut Descent, name: &CStr) -> Result<bool> {
    match place.down(name) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(error) if not_a_folder(&error) => unlink(place.at(), name, AtFlags::empty()).map(|()| false),
        Err(error) if error.kind() == ErrorKind::PermissionDenied => {
            open_to_owner(place.at(), name)?;
            place.down(name).map(|()| true)
        }
        Err(error) => Err(error),
    }
}

/// The folder `name`, opened; none when it turned into something else.
fn open(folder: BorrowedFd<'_>, name: &CStr) -> Result<Option<std::os::fd::OwnedFd>> {
    let opened = match openat(folder, name, FOLDER, Mode::empty()) {
        Err(Errno::ACCESS) => {
            open_to_owner(folder, name)?;
            openat(folder, name, FOLDER, Mode::empty())
        }
        opened => opened,
    };
    match opened {
        Ok(folder) => Ok(Some(folder)),
        Err(Errno::NOTDIR | Errno::LOOP) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

/// Lets its owner list, change and pass through the folder `name`, which it may not even open: by a descriptor that
/// only names it, so the folder changed is the one looked at, and never what a link leads to.
#[cfg(target_os = "linux")]
pub(crate) fn open_to_owner(folder: BorrowedFd<'_>, name: &CStr) -> Result<()> {
    use std::os::fd::{AsFd, AsRawFd};

    use rustix::fs::OFlags;

    let flags = OFlags::PATH | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let named = openat(folder, name, flags, Mode::empty())?;
    let by_descriptor = format!("/proc/self/fd/{}", named.as_fd().as_raw_fd());
    Ok(rustix::fs::chmod(by_descriptor.as_str(), Mode::RWXU)?)
}

#[cfg(not(target_os = "linux"))]
pub(crate) fn open_to_owner(folder: BorrowedFd<'_>, name: &CStr) -> Result<()> {
    if Meta::at(folder, name)?.kind != Kind::Folder {
        return Err(ErrorKind::NotADirectory.into());
    }
    Ok(rustix::fs::chmodat(folder, name, Mode::RWXU, AtFlags::SYMLINK_NOFOLLOW)?)
}

#[cfg(test)]
#[path = "remove_tests.rs"]
mod tests;
