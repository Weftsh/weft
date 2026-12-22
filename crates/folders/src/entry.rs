//! What is in a folder, as it is itself: a link is a link, never what it leads to.

use std::ffi::{CStr, OsStr, OsString};
use std::fs::File;
use std::io::{ErrorKind, Result};
use std::os::fd::{AsFd, BorrowedFd};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use rustix::fs::{AtFlags, FileType, Mode, OFlags, Stat, fstat, openat, readlinkat, statat};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Folder,
    File,
    Link,
    /// A pipe, a socket or a device.
    Other,
}

impl From<FileType> for Kind {
    fn from(kind: FileType) -> Self {
        match kind {
            FileType::Directory => Self::Folder,
            FileType::RegularFile => Self::File,
            FileType::Symlink => Self::Link,
            _ => Self::Other,
        }
    }
}

/// What the system says of a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Meta {
    pub kind: Kind,
    /// Its permission bits, a setuid, setgid or sticky one among them.
    pub mode: u32,
    pub owner: (u32, u32),
    pub size: u64,
    /// What it takes on the disk, in bytes: less than its size when it has holes.
    pub stored: u64,
    /// When it last changed: seconds since 1970, and nanoseconds past them.
    pub modified: (i64, u32),
    pub(crate) links: u64,
    identity: (u64, u64),
}

impl Meta {
    pub(crate) fn of(file: BorrowedFd<'_>) -> Result<Self> {
        Ok(Self::from(fstat(file)?))
    }

    /// Of `name` in `folder`: a link itself.
    pub(crate) fn at(folder: BorrowedFd<'_>, name: &CStr) -> Result<Self> {
        Ok(Self::from(statat(folder, name, AtFlags::SYMLINK_NOFOLLOW)?))
    }

    /// Its filesystem, and its number there: the same for two names of one file, and for no other file.
    pub(crate) fn identity(&self) -> (u64, u64) {
        self.identity
    }

    /// When it last changed, in milliseconds since 1970; 0 before then.
    pub fn modified_ms(&self) -> u64 {
        let ms = self.modified.0.saturating_mul(1000).saturating_add(i64::from(self.modified.1 / 1_000_000));
        u64::try_from(ms).unwrap_or_default()
    }
}

impl From<Stat> for Meta {
    fn from(stat: Stat) -> Self {
        Self {
            kind: FileType::from_raw_mode(stat.st_mode).into(),
            mode: number(Mode::from_raw_mode(stat.st_mode).bits()),
            owner: (stat.st_uid, stat.st_gid),
            size: number(stat.st_size),
            stored: number::<_, u64>(stat.st_blocks).saturating_mul(512),
            modified: (number(stat.st_mtime), number(stat.st_mtime_nsec)),
            links: number(stat.st_nlink),
            identity: (number(stat.st_dev), number(stat.st_ino)),
        }
    }
}

/// `value` in the width kept of it: each system has its own for what `stat` answers.
fn number<T: TryInto<U>, U: Default>(value: T) -> U {
    value.try_into().unwrap_or_default()
}

/// One thing found in a folder gone through (`Folder::walk`): its names from the top folder, and what it is.
#[derive(Debug)]
pub struct Entry<'a> {
    /// The folder it is in.
    pub(crate) folder: BorrowedFd<'a>,
    /// It, opened, when it is a folder that was gone into.
    pub(crate) opened: Option<BorrowedFd<'a>>,
    pub(crate) name: &'a CStr,
    pub(crate) path: &'a [u8],
    pub(crate) kind: Kind,
}

impl Entry<'_> {
    /// Its path from the top folder.
    pub fn path(&self) -> &Path {
        Path::new(OsStr::from_bytes(self.path))
    }

    pub fn kind(&self) -> Kind {
        self.kind
    }

    pub fn meta(&self) -> Result<Meta> {
        self.opened.map_or_else(|| Meta::at(self.folder, self.name), Meta::of)
    }

    /// The plain file, opened, and what the system says of the one opened; none when no plain file is there any more.
    pub fn file(&self) -> Result<Option<(File, Meta)>> {
        file_in(self.folder, self.name).or_else(gone)
    }

    /// Where the link leads, as it is written; none when no link is there any more.
    pub fn link(&self) -> Result<Option<PathBuf>> {
        match readlinkat(self.folder, self.name, Vec::new()) {
            Ok(to) => Ok(Some(PathBuf::from(OsString::from_vec(to.into_bytes())))),
            Err(rustix::io::Errno::INVAL) => Ok(None),
            Err(error) => gone(error.into()),
        }
    }
}

/// The plain file `name` in `folder`, none for anything else there: never through a link, and never waiting on a pipe.
pub(crate) fn file_in(folder: BorrowedFd<'_>, name: &CStr) -> Result<Option<(File, Meta)>> {
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::NOCTTY | OFlags::CLOEXEC;
    let file = match openat(folder, name, flags, Mode::empty()) {
        Ok(file) => file,
        // A link, or a socket.
        Err(rustix::io::Errno::LOOP | rustix::io::Errno::NXIO) => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let meta = Meta::of(file.as_fd())?;
    Ok((meta.kind == Kind::File).then(|| (File::from(file), meta)))
}

/// None for what is not there: an app may remove a file as its folder is gone through.
fn gone<T>(error: std::io::Error) -> Result<Option<T>> {
    if error.kind() == ErrorKind::NotFound { Ok(None) } else { Err(error) }
}
