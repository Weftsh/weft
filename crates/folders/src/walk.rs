//! Going through a folder, each folder in it opened from the one above: what the rest of the crate is made of.

use std::ffi::{CStr, CString};
use std::io::{Error, ErrorKind, Result};
use std::os::fd::{BorrowedFd, OwnedFd};

use rustix::fs::{Dir, FileType};

use crate::descent::{Descent, not_a_folder};
use crate::entry::{Entry, Kind, Meta};
use crate::remove::open_to_owner;

/// The most bytes of folders' names, met and not yet gone into, held at once. An app can make folders until its disk
/// has no room for one more, and what goes through them holds their names.
const MOST_NAMES: usize = 64 << 20;

/// Whether to go into a folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next {
    In,
    Past,
    /// Nothing more is wanted.
    Stop,
}

pub(crate) trait Visit {
    /// A folder, opened: whether to go into it.
    fn folder(&mut self, entry: &Entry<'_>) -> Result<Next>;
    /// Anything else, a link among them.
    fn other(&mut self, entry: &Entry<'_>) -> Result<Next>;
    /// The folder last gone into, once everything in it was visited.
    fn leave(&mut self) -> Result<()> {
        Ok(())
    }
    /// A folder that may not be gone into or listed: an error, unless it is passed over.
    fn closed(&mut self, error: Error) -> Result<()> {
        Err(error)
    }
    /// Whether to open to its owner a folder that is closed to them.
    fn opens(&self) -> bool {
        false
    }
}

/// Visits everything in `top`: what is in a folder that is not one, then each folder in it. What goes away as it is
/// gone through, or turns into something else, is passed over, as if it had gone before.
pub(crate) fn walk(top: OwnedFd, visit: &mut impl Visit) -> Result<()> {
    let mut place = Descent::new(top);
    let mut path = Vec::new();
    let Some(first) = level(&place, &mut path, visit, 0)? else { return Ok(()) };
    let mut held = first.size;
    let mut levels = vec![first];
    while let Some(level_here) = levels.last_mut() {
        let Some(name) = level_here.folders.pop() else {
            levels.pop();
            if levels.is_empty() {
                break;
            }
            place.up()?;
            visit.leave()?;
            let above = levels.last().map_or(0, |level| level.path);
            path.truncate(above);
            continue;
        };
        level_here.size = level_here.size.saturating_sub(cost(&name));
        held = held.saturating_sub(cost(&name));
        if !into(&mut place, &name, visit)? {
            continue;
        }
        let above = path.len();
        push(&mut path, &name);
        let next = {
            let folder = place.parent().ok_or_else(|| Error::other("a folder with none above it"))?;
            let opened = Some(place.at());
            visit.folder(&Entry { folder, opened, name: &name, path: &path, kind: Kind::Folder })?
        };
        match next {
            Next::Stop => return Ok(()),
            Next::Past => {
                place.up()?;
                path.truncate(above);
            }
            Next::In => {
                let Some(level) = level(&place, &mut path, visit, held)? else { return Ok(()) };
                held = held.saturating_add(level.size);
                levels.push(level);
            }
        }
    }
    Ok(())
}

/// A folder gone into: the folders in it still to go into, and how long the path to it is.
struct Level {
    folders: Vec<CString>,
    size: usize,
    path: usize,
}

/// Visits what is not a folder where `place` is, and keeps the folders for later; none once nothing more is wanted.
fn level(place: &Descent, path: &mut Vec<u8>, visit: &mut impl Visit, held: usize) -> Result<Option<Level>> {
    let mut level = Level { folders: Vec::new(), size: 0, path: path.len() };
    let here = path.len();
    let listed = list(place.at(), |name, kind| {
        if kind == Kind::Folder {
            level.size = level.size.saturating_add(cost(name));
            if held.saturating_add(level.size) > MOST_NAMES {
                return Err(Error::other("it holds more folders than Weft goes through"));
            }
            level.folders.push(name.to_owned());
            return Ok(true);
        }
        push(path, name);
        let next = visit.other(&Entry { folder: place.at(), opened: None, name, path, kind });
        path.truncate(here);
        next.map(|next| next != Next::Stop)
    });
    match listed {
        Ok(whole) => Ok(whole.then_some(level)),
        Err(error) if error.kind() == ErrorKind::PermissionDenied => {
            visit.closed(error).map(|()| Some(level))
        }
        Err(error) => Err(error),
    }
}

fn cost(name: &CStr) -> usize {
    name.count_bytes() + size_of::<CString>()
}

fn push(path: &mut Vec<u8>, name: &CStr) {
    if !path.is_empty() {
        path.push(b'/');
    }
    path.extend_from_slice(name.to_bytes());
}

/// Goes into the folder `name`; false when it is gone, is no folder any more, or is passed over as closed.
fn into(place: &mut Descent, name: &CStr, visit: &mut impl Visit) -> Result<bool> {
    let mut went = place.down(name);
    if visit.opens() && went.as_ref().is_err_and(|e| e.kind() == ErrorKind::PermissionDenied) {
        open_to_owner(place.at(), name)?;
        went = place.down(name);
    }
    match went {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == ErrorKind::NotFound || not_a_folder(&error) => Ok(false),
        Err(error) if error.kind() == ErrorKind::PermissionDenied => visit.closed(error).map(|()| false),
        Err(error) => Err(error),
    }
}

/// Says each name in `folder` and what it is, until `each` answers false; whether it was said all of them.
pub(crate) fn list(
    folder: BorrowedFd<'_>,
    mut each: impl FnMut(&CStr, Kind) -> Result<bool>,
) -> Result<bool> {
    for entry in Dir::read_from(folder)? {
        let entry = entry?;
        let name = entry.file_name();
        if matches!(name.to_bytes(), b"." | b"..") {
            continue;
        }
        let kind = match entry.file_type() {
            // Some filesystems leave it to be asked.
            FileType::Unknown => match Meta::at(folder, name) {
                Ok(meta) => meta.kind,
                Err(error) if error.kind() == ErrorKind::NotFound => continue,
                Err(error) => return Err(error),
            },
            kind => kind.into(),
        };
        if !each(name, kind)? {
            return Ok(false);
        }
    }
    Ok(true)
}
