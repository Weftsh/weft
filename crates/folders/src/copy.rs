//! A copy of a folder: files with their modes and when they last changed, links as links, and one file under two names
//! as one file still. A pipe, a socket or a device is left out. The folder copied may be an app's that is running in
//! it, so nothing in it is reached by a path, and no more of a file is copied than it held when it was opened; what
//! is made is the caller's alone until it is done.

use std::collections::HashMap;
use std::ffi::{CStr, CString};
use std::fs::File;
use std::io::{Error, ErrorKind, Read, Result, Seek, SeekFrom, copy as copy_bytes};
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::path::Path;

use rustix::fs::{
    AtFlags, Mode, RawMode, Timespec, Timestamps, UTIME_OMIT, fchmod, futimens, linkat, mkdirat, seek,
    symlinkat, utimensat,
};
use rustix::process::{getegid, geteuid};

use crate::descent::Descent;
use crate::entry::{Entry, Kind, Meta};
use crate::folder::{Folder, beside, give, give_named, new_file};
use crate::walk::{Next, Visit, walk};

/// How many files with more than one name are remembered: past it, one more is copied under each of its names.
const MOST_LINKED: usize = 100_000;

/// Who a copy is given to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Owner {
    /// Whoever has the original, where the caller may give it to them (root may), with its setuid and setgid bits.
    Kept,
    /// The caller, who may list and change every folder in it.
    Caller,
    /// This user and group, the same way.
    Given(u32, u32),
}

/// Copies the folder at `from` to `to`, which must not be there, sharing its files' blocks where the filesystem can.
/// What is above either is the caller's own (`Folder::copy_to` for a folder in one that is not).
pub fn copy(from: &Path, to: &Path, owner: Owner) -> Result<()> {
    let (above, name) = beside(to)?;
    copy_in(&Folder::open(from)?, &Folder::open(above)?, &name, owner)
}

impl Folder {
    /// Copies this folder to a new one, `name` in `into`.
    pub fn copy_to(&self, into: &Self, name: &str, owner: Owner) -> Result<()> {
        let (_, name) = beside(Path::new(name))?;
        copy_in(self, into, &name, owner)
    }
}

fn copy_in(from: &Folder, into: &Folder, name: &CStr, owner: Owner) -> Result<()> {
    mkdirat(into, name, Mode::RWXU)?;
    let made = Folder::from(rustix::fs::openat(into, name, crate::descent::FOLDER, Mode::empty())?);
    let mut copying = Copying {
        owner,
        caller: (geteuid().as_raw(), getegid().as_raw()),
        top: made.as_fd().try_clone_to_owned()?,
        place: Descent::new(made.as_fd().try_clone_to_owned()?),
        folders: Vec::new(),
        shares: true,
        linked: HashMap::new(),
    };
    walk(from.as_fd().try_clone_to_owned()?, &mut copying)?;
    copying.finish(made.as_fd(), &Meta::of(from.as_fd())?)
}

struct Copying {
    owner: Owner,
    caller: (u32, u32),
    top: OwnedFd,
    /// Where in the copy what is visited goes.
    place: Descent,
    /// What the folders gone into are to be, once everything in them is made.
    folders: Vec<Meta>,
    /// Whether the filesystem shares a file's blocks between two files: until it first refuses.
    shares: bool,
    /// Where the copy has each file that has other names.
    linked: HashMap<(u64, u64), CString>,
}

impl Visit for Copying {
    fn folder(&mut self, entry: &Entry<'_>) -> Result<Next> {
        let meta = entry.meta()?;
        if !made(mkdirat(self.place.at(), entry.name, Mode::RWXU).map_err(Error::from))? {
            return Ok(Next::Past);
        }
        self.place.down(entry.name)?;
        self.folders.push(meta);
        Ok(Next::In)
    }

    fn other(&mut self, entry: &Entry<'_>) -> Result<Next> {
        match entry.kind() {
            Kind::File => self.file(entry)?,
            Kind::Link => self.link(entry)?,
            Kind::Folder | Kind::Other => {}
        }
        Ok(Next::In)
    }

    fn leave(&mut self) -> Result<()> {
        if let Some(meta) = self.folders.pop() {
            self.finish(self.place.at(), &meta)?;
        }
        self.place.up()
    }
}

impl Copying {
    fn file(&mut self, entry: &Entry<'_>) -> Result<()> {
        let Some((from, meta)) = entry.file()? else { return Ok(()) };
        if meta.links > 1
            && let Some(first) = self.linked.get(&meta.identity())
            && linkat(&self.top, first, self.place.at(), entry.name, AtFlags::empty()).is_ok()
        {
            return Ok(());
        }
        let to = match new_file(self.place.at(), entry.name, 0o600) {
            Ok(to) => to,
            Err(error) => return made(Err(error)).map(drop),
        };
        self.fill(&from, &to, &meta)?;
        self.finish(to.as_fd(), &meta)?;
        if meta.links > 1 && self.linked.len() < MOST_LINKED {
            self.linked.insert(meta.identity(), CString::new(entry.path)?);
        }
        Ok(())
    }

    fn fill(&mut self, mut from: &File, mut to: &File, meta: &Meta) -> Result<()> {
        if meta.size == 0 {
            return Ok(());
        }
        self.shares = self.shares && share(from, to);
        if self.shares {
            return Ok(());
        }
        if meta.stored >= meta.size {
            return copy_bytes(&mut from.take(meta.size), &mut to).map(drop);
        }
        // It has holes: only what is stored is read and written.
        let mut at = 0;
        while let Some((start, end)) = data_after(from, at, meta.size)? {
            from.seek(SeekFrom::Start(start))?;
            to.seek(SeekFrom::Start(start))?;
            copy_bytes(&mut from.take(end.saturating_sub(start)), &mut to)?;
            at = end;
        }
        to.set_len(meta.size)
    }

    fn link(&self, entry: &Entry<'_>) -> Result<()> {
        let (Some(to), Ok(meta)) = (entry.link()?, entry.meta()) else { return Ok(()) };
        if !made(symlinkat(&to, self.place.at(), entry.name).map_err(Error::from))? {
            return Ok(());
        }
        if let Some(owner) = self.new_owner(&meta) {
            self.allowed(give_named(self.place.at(), entry.name, owner))?;
        }
        Ok(utimensat(self.place.at(), entry.name, &times(&meta), AtFlags::SYMLINK_NOFOLLOW)?)
    }

    /// Gives what was made its owner, then its mode (giving it away takes a setuid bit from it), then when it changed.
    fn finish(&self, made: BorrowedFd<'_>, meta: &Meta) -> Result<()> {
        let given = self.new_owner(meta).map_or(Ok(true), |owner| self.allowed(give(made, owner)))?;
        let kept = self.owner == Owner::Kept;
        let mode = if kept && given {
            meta.mode
        } else if !kept && meta.kind == Kind::Folder {
            (meta.mode & 0o777) | 0o700
        } else {
            meta.mode & 0o777
        };
        fchmod(made, Mode::from_raw_mode(RawMode::try_from(mode).map_err(Error::other)?))?;
        Ok(futimens(made, &times(meta))?)
    }

    /// Who to give a copy to; none when it is theirs as it is made.
    fn new_owner(&self, meta: &Meta) -> Option<(u32, u32)> {
        let owner = match self.owner {
            Owner::Kept => meta.owner,
            Owner::Caller => self.caller,
            Owner::Given(user, group) => (user, group),
        };
        (owner != self.caller).then_some(owner)
    }

    /// Whether what was made could be given away: only root may, and a copy that keeps its owners is the caller's own
    /// where it could not.
    fn allowed(&self, given: Result<()>) -> Result<bool> {
        match given {
            Ok(()) => Ok(true),
            Err(error) if error.kind() == ErrorKind::PermissionDenied && self.owner == Owner::Kept => {
                Ok(false)
            }
            Err(error) => Err(error),
        }
    }
}

/// Whether something was made: a folder an app writes as it is listed may name one thing twice (removed and made again
/// meanwhile), and the copy keeps the first.
fn made(result: Result<()>) -> Result<bool> {
    match result {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == ErrorKind::AlreadyExists => Ok(false),
        Err(error) => Err(error),
    }
}

fn times(meta: &Meta) -> Timestamps {
    let modified = Timespec { tv_sec: meta.modified.0, tv_nsec: meta.modified.1.into() };
    Timestamps { last_access: Timespec { tv_sec: 0, tv_nsec: UTIME_OMIT }, last_modification: modified }
}

/// The next stretch of `file` that is stored, from `at` on and before `size`: where it starts and ends. None once
/// only a hole is left.
pub fn data_after(file: &File, at: u64, size: u64) -> Result<Option<(u64, u64)>> {
    let start = match seek(file, rustix::fs::SeekFrom::Data(at)) {
        Ok(start) if start < size => start,
        Ok(_) | Err(rustix::io::Errno::NXIO) => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    match seek(file, rustix::fs::SeekFrom::Hole(start)) {
        Ok(end) => Ok(Some((start, end.min(size)))),
        // It was cut short since.
        Err(rustix::io::Errno::NXIO) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

/// Gives `to` the blocks of `from`, on a filesystem where two files may share them.
#[cfg(target_os = "linux")]
fn share(from: &File, to: &File) -> bool {
    rustix::fs::ioctl_ficlone(to, from).is_ok()
}

#[cfg(not(target_os = "linux"))]
fn share(_: &File, _: &File) -> bool {
    false
}

#[cfg(test)]
#[path = "copy_tests.rs"]
mod tests;
