//! A folder held open, and what is done in it by path: each part of a path is a plain name, gone into from the one
//! before it, and never a link.

use std::ffi::{CStr, CString};
use std::fs::File;
use std::io::{Error, ErrorKind, Read, Result, Write};
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, UNIX_EPOCH};

use rustix::fs::{
    AtFlags, CWD, Gid, Mode, OFlags, Uid, chownat, fchmod, fchown, mkdirat, openat, renameat, unlinkat,
};

use crate::descent::FOLDER;
use crate::entry::{Entry, Meta, file_in};
use crate::remove::remove_in;
use crate::walk::{Next, Visit, walk};

#[derive(Debug)]
pub struct Folder(OwnedFd);

impl From<OwnedFd> for Folder {
    fn from(folder: OwnedFd) -> Self {
        Self(folder)
    }
}

impl AsFd for Folder {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}

impl Folder {
    /// The folder at `path`, not a link there. What is above it is the caller's own: a path into a folder someone else
    /// wrote is opened from that folder (`folder`).
    pub fn open(path: &Path) -> Result<Self> {
        let path = if path.as_os_str().is_empty() { Path::new(".") } else { path };
        Ok(Self(openat(CWD, path, FOLDER, Mode::empty())?))
    }

    /// The folder at `path` in this one, `/` between its parts; this one for an empty path.
    pub fn folder(&self, path: &str) -> Result<Self> {
        self.reach(path, into)
    }

    /// The same, each part made where it is missing, for `owner` where there is one.
    pub fn make(&self, path: &str, owner: Option<(u32, u32)>) -> Result<Self> {
        self.reach(path, |at, part| {
            match mkdirat(at, part, Mode::from_raw_mode(0o755)) {
                Ok(()) => {
                    let made = into(at, part)?;
                    owner.map_or(Ok(()), |owner| give(made.as_fd(), owner))?;
                    return Ok(made);
                }
                Err(rustix::io::Errno::EXIST) => {}
                Err(error) => return Err(error.into()),
            }
            into(at, part)
        })
    }

    fn reach(
        &self,
        path: &str,
        mut next: impl FnMut(BorrowedFd<'_>, &CStr) -> Result<OwnedFd>,
    ) -> Result<Self> {
        let mut at = self.0.try_clone()?;
        for part in parts(path)? {
            at = next(at.as_fd(), &part)?;
        }
        Ok(Self(at))
    }

    /// The folder `path` is in, and its name there.
    fn above(&self, path: &str) -> Result<(Self, CString)> {
        let (above, name) = path.rsplit_once('/').unwrap_or(("", path));
        Ok((self.folder(above)?, plain(name)?))
    }

    /// The bytes of the plain file at `path`, when it holds no more than `largest`: an error for anything else there (a
    /// link anywhere on the way, a pipe, a folder), `NotFound` where nothing is, and for a file with more (`read_to`).
    pub fn read(&self, path: &str, largest: u64) -> Result<Vec<u8>> {
        let (above, name) = self.above(path)?;
        match file_in(above.at(), &name)? {
            Some((file, _)) => read_to(file, largest),
            None => Err(refused(path, "not a plain file")),
        }
    }

    /// Writes `bytes` to `path`, on the disk before it answers, making the folders on the way: a file last changed at
    /// `modified` (milliseconds since 1970), or now.
    pub fn write(&self, path: &str, bytes: &[u8], modified: Option<u64>) -> Result<()> {
        let (above, name) = path.rsplit_once('/').unwrap_or(("", path));
        self.make(above, None)?.put(name, |file| {
            file.write_all(bytes)?;
            if let Some(modified) = modified {
                file.set_modified(UNIX_EPOCH + Duration::from_millis(modified))?;
            }
            file.sync_all()
        })
    }

    /// Writes `bytes` to the file `name` here, for `owner` where there is one.
    pub fn write_for(&self, name: &str, bytes: &[u8], owner: Option<(u32, u32)>) -> Result<()> {
        self.put(name, |file| {
            file.write_all(bytes)?;
            owner.map_or(Ok(()), |owner| give(file.as_fd(), owner))
        })
    }

    /// A new file beside `name`, renamed over it once `fill` has made it whole: a link there is replaced, never
    /// followed, and whoever reads it meanwhile reads the one before.
    fn put(&self, name: &str, fill: impl FnOnce(&mut File) -> Result<()>) -> Result<()> {
        let target = plain(name)?;
        let (staging, mut file) = self.staging(name)?;
        let written = fill(&mut file).and_then(|()| Ok(renameat(self, &staging, self, &target)?));
        if written.is_err() {
            let _ = unlinkat(self, &staging, AtFlags::empty());
        }
        written
    }

    /// The first file beside `name` that is made afresh, and its name: one that is there is passed over, as a process
    /// killed while it wrote had the same id.
    fn staging(&self, name: &str) -> Result<(CString, File)> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        loop {
            let (id, n) = (std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
            let staging = plain(&format!(".{name}.weft-{id}-{n}"))?;
            match new_file(self.at(), &staging, 0o644) {
                Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
                made => return Ok((staging, made?)),
            }
        }
    }

    /// Moves what is at `from` (a file, or a link as itself) to `to`, which it replaces.
    pub fn rename(&self, from: &str, to: &str) -> Result<()> {
        let ((above, name), (to_above, to_name)) = (self.above(from)?, self.above(to)?);
        Ok(renameat(&above, &name, &to_above, &to_name)?)
    }

    /// Removes what is at `path`, a folder with everything in it. Nothing there is not an error.
    pub fn remove(&self, path: &str) -> Result<()> {
        let (above, name) = self.above(path)?;
        remove_in(above.at(), &name)
    }

    /// Whether anything is in it.
    pub fn is_empty(&self) -> Result<bool> {
        crate::walk::list(self.at(), |_, _| Ok(false))
    }

    /// Hands `each` everything in this folder: a folder before what is in it, which is gone through where it answers
    /// `Next::In`; a folder that may not be read is an error. What goes away meanwhile is passed over.
    pub fn walk(&self, each: impl FnMut(&Entry<'_>) -> Result<Next>) -> Result<()> {
        walk(self.0.try_clone()?, &mut Each { each, looks: false })
    }

    /// The same, passing over each folder in it that may not be read, or whose path is longer than the system takes: what
    /// an app buries that deep costs whoever looks more than it is worth.
    pub fn look(&self, each: impl FnMut(&Entry<'_>) -> Result<Next>) -> Result<()> {
        walk(self.0.try_clone()?, &mut Each { each, looks: true })
    }

    /// Gives everything in this folder to `owner`, then the folder itself, unless it is theirs already: the last thing
    /// changed says all of it was. A link is given itself, never what it leads to.
    pub fn give(&self, owner: (u32, u32)) -> Result<()> {
        if Meta::of(self.at())?.owner == owner {
            return Ok(());
        }
        self.walk(|entry| {
            if entry.meta().map(|meta| meta.owner == owner).or_else(unless_gone)? {
                return Ok(Next::In);
            }
            match entry.opened {
                Some(folder) => give(folder, owner)?,
                None => give_named(entry.folder, entry.name, owner).or_else(unless_gone)?,
            }
            Ok(Next::In)
        })?;
        give(self.at(), owner)
    }

    /// Gives this folder and every folder in it `mode`, each before it is read, whatever it was.
    pub fn set_folders(&self, mode: u32) -> Result<()> {
        let mode = Mode::from_raw_mode(rustix::fs::RawMode::try_from(mode).map_err(Error::other)?);
        fchmod(self, mode)?;
        walk(self.0.try_clone()?, &mut Modes(mode))
    }

    pub(crate) fn at(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}

/// What is left to read of `file`, when that is no more than `largest` bytes; an error of the kind `FileTooLarge` for
/// more, or for one that grows past it as it is read.
pub fn read_to(file: File, largest: u64) -> Result<Vec<u8>> {
    let too_large = || Error::new(ErrorKind::FileTooLarge, format!("larger than {largest} bytes"));
    if file.metadata()?.len() > largest {
        return Err(too_large());
    }
    let mut bytes = Vec::new();
    file.take(largest.saturating_add(1)).read_to_end(&mut bytes)?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > largest { Err(too_large()) } else { Ok(bytes) }
}

/// The longest path a system call takes (`PATH_MAX`).
const LONGEST_PATH: usize = 4096;

struct Each<F> {
    each: F,
    /// Passes over what cannot be read, or is too deep (`look`).
    looks: bool,
}

impl<F: FnMut(&Entry<'_>) -> Result<Next>> Visit for Each<F> {
    fn folder(&mut self, entry: &Entry<'_>) -> Result<Next> {
        if self.looks && entry.path.len() > LONGEST_PATH {
            return Ok(Next::Past);
        }
        (self.each)(entry)
    }

    fn other(&mut self, entry: &Entry<'_>) -> Result<Next> {
        (self.each)(entry)
    }

    fn closed(&mut self, error: Error) -> Result<()> {
        if self.looks { Ok(()) } else { Err(error) }
    }
}

struct Modes(Mode);

impl Visit for Modes {
    fn folder(&mut self, entry: &Entry<'_>) -> Result<Next> {
        entry.opened.map_or(Ok(()), |folder| fchmod(folder, self.0))?;
        Ok(Next::In)
    }

    fn other(&mut self, _: &Entry<'_>) -> Result<Next> {
        Ok(Next::Past)
    }

    fn opens(&self) -> bool {
        true
    }
}

fn into(folder: BorrowedFd<'_>, name: &CStr) -> Result<OwnedFd> {
    openat(folder, name, FOLDER, Mode::empty()).map_err(|error| match error {
        rustix::io::Errno::LOOP | rustix::io::Errno::NOTDIR => {
            refused(&name.to_string_lossy(), "a part of the path is a link or a file")
        }
        error => error.into(),
    })
}

/// A new file `name` in `folder`, which must not be there.
pub(crate) fn new_file(folder: BorrowedFd<'_>, name: &CStr, mode: rustix::fs::RawMode) -> Result<File> {
    let flags = OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    Ok(File::from(openat(folder, name, flags, Mode::from_raw_mode(mode))?))
}

pub(crate) fn give(file: BorrowedFd<'_>, owner: (u32, u32)) -> Result<()> {
    Ok(fchown(file, Some(Uid::from_raw(owner.0)), Some(Gid::from_raw(owner.1)))?)
}

pub(crate) fn give_named(folder: BorrowedFd<'_>, name: &CStr, owner: (u32, u32)) -> Result<()> {
    let (uid, gid) = (Uid::from_raw(owner.0), Gid::from_raw(owner.1));
    Ok(chownat(folder, name, Some(uid), Some(gid), AtFlags::SYMLINK_NOFOLLOW)?)
}

/// What an entry that went away meanwhile answers: nothing to do.
fn unless_gone<T: Default>(error: Error) -> Result<T> {
    if error.kind() == ErrorKind::NotFound { Ok(T::default()) } else { Err(error) }
}

/// Each part of `path`, a plain name; none for an empty path.
fn parts(path: &str) -> Result<Vec<CString>> {
    if path.is_empty() { Ok(Vec::new()) } else { path.split('/').map(plain).collect() }
}

/// `name` as one name in a folder: never empty, `.`, `..`, or a path.
fn plain(name: &str) -> Result<CString> {
    let mut components = Path::new(name).components();
    match (components.next(), components.next()) {
        (Some(Component::Normal(only)), None) if only.as_bytes() == name.as_bytes() => {
            CString::new(name).map_err(|_| refused(name, "not a plain path"))
        }
        _ => Err(refused(name, "not a plain path")),
    }
}

/// The folder `path` is in, and its name there.
pub(crate) fn beside(path: &Path) -> Result<(&Path, CString)> {
    let name = path.file_name().and_then(|name| CString::new(name.as_bytes()).ok());
    match (path.parent(), name) {
        (Some(above), Some(name)) => Ok((above, name)),
        _ => Err(refused(&path.to_string_lossy(), "it names nothing in a folder")),
    }
}

fn refused(path: &str, why: &str) -> Error {
    Error::new(ErrorKind::InvalidInput, format!("{path}: {why}"))
}

/// Where an open file or folder is, with no link in the path: what it was opened as, whatever that went through.
#[cfg(target_os = "linux")]
pub fn path_of(file: &impl AsFd) -> Result<PathBuf> {
    use std::os::fd::AsRawFd;

    std::fs::read_link(format!("/proc/self/fd/{}", file.as_fd().as_raw_fd()))
}

/// The same where there is no `/proc`: macOS, where `weft dev` reads a folder as a deploy would.
#[cfg(target_vendor = "apple")]
pub fn path_of(file: &impl AsFd) -> Result<PathBuf> {
    use std::os::unix::ffi::OsStringExt;

    let path = rustix::fs::getpath(file)?;
    Ok(PathBuf::from(std::ffi::OsString::from_vec(path.into_bytes())))
}

#[cfg(test)]
#[path = "folder_tests.rs"]
pub(crate) mod tests;
