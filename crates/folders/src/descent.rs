//! A place in a tree: the folder it is at, held open, and the way back up. The folders right above are held open
//! too; the ones further up are let go of, remembered by what they are, and opened again as the parent of the one
//! below, so a tree of any depth is gone through with a bounded number of descriptors.

use std::ffi::CStr;
use std::io::{Error, ErrorKind, Result};
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};

use rustix::fs::{Mode, OFlags, openat};
use rustix::io::Errno;

use crate::entry::Meta;

/// How many folders above are held open at once.
const HELD: usize = 32;

/// What a folder is opened to go into it with: never what a link leads to.
pub(crate) const FOLDER: OFlags =
    OFlags::RDONLY.union(OFlags::DIRECTORY).union(OFlags::NOFOLLOW).union(OFlags::CLOEXEC);

pub(crate) struct Descent {
    at: OwnedFd,
    above: Vec<Above>,
}

enum Above {
    Held(OwnedFd),
    /// Let go of: its filesystem and its number there.
    Known((u64, u64)),
}

/// Whether going into a folder failed since something that is not one is there: a link, or a file.
pub(crate) fn not_a_folder(error: &Error) -> bool {
    let refused = [Errno::LOOP, Errno::NOTDIR].map(Errno::raw_os_error);
    error.raw_os_error().is_some_and(|code| refused.contains(&code))
}

impl Descent {
    pub(crate) fn new(top: OwnedFd) -> Self {
        Self { at: top, above: Vec::new() }
    }

    pub(crate) fn at(&self) -> BorrowedFd<'_> {
        self.at.as_fd()
    }

    /// The folder right above this one, while it is held; none at the top.
    pub(crate) fn parent(&self) -> Option<BorrowedFd<'_>> {
        match self.above.last() {
            Some(Above::Held(folder)) => Some(folder.as_fd()),
            _ => None,
        }
    }

    /// Goes into the folder `name` here; not when it is a link, or anything else.
    pub(crate) fn down(&mut self, name: &CStr) -> Result<()> {
        let into = openat(&self.at, name, FOLDER, Mode::empty())?;
        self.above.push(Above::Held(std::mem::replace(&mut self.at, into)));
        let furthest = self.above.len().checked_sub(HELD + 1).and_then(|n| self.above.get_mut(n));
        if let Some(furthest) = furthest
            && let Above::Held(folder) = furthest
        {
            *furthest = Above::Known(Meta::of(folder.as_fd())?.identity());
        }
        Ok(())
    }

    /// Goes back to the folder above: itself, or an error when this one was moved elsewhere since.
    pub(crate) fn up(&mut self) -> Result<()> {
        self.at = match self.above.pop() {
            Some(Above::Held(folder)) => folder,
            Some(Above::Known(identity)) => {
                let above = openat(&self.at, c"..", FOLDER, Mode::empty())?;
                if Meta::of(above.as_fd())?.identity() != identity {
                    return Err(Error::other("a folder was moved as it was gone through"));
                }
                above
            }
            None => return Err(Error::new(ErrorKind::InvalidInput, "nothing above the top folder")),
        };
        Ok(())
    }
}
