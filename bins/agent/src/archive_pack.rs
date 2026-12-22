//! A folder's files put in an archive. An app may be running in the folder, or a build's own files still be written:
//! nothing in it is reached by a path (`weft_folders`), so a folder swapped for a link packs nothing of where that
//! leads, and each file is packed at exactly the size its header says, however it grows or shrinks meanwhile, so what
//! comes after it is still where it is looked for.

use std::fs::File;
use std::io::{Error, ErrorKind, Read, Result, Write, empty};
use std::os::unix::fs::FileExt;
use std::path::Path;

use tar::{EntryType, GnuExtSparseHeader, GnuSparseHeader, Header};
use weft_folders::{Entry, Folder, Kind, Meta, Next, data_after};

/// The longest path packed: Linux takes no path over 4,096 bytes, and an archive is unpacked in a folder of its own.
/// Longer ones are only made a folder at a time, which no tool a build uses does.
const MOST_PATH: usize = 3_840;
/// The most stretches a file with holes is packed as: past them, the rest of it is packed whole. What says where they
/// are fits what is read of an archive before an entry (`archive_open::MOST_RECORDS`).
const MOST_STRETCHES: usize = 200_000;
/// What an archive counts in: each stretch of a file with holes is a whole number of these, or no more follow it.
const BLOCK: u64 = 512;

/// Puts everything in `folder` but its `.git` under `inside` in `tar`: files, folders and links, with their modes. A
/// pipe or a socket is left out: a program makes its own when it starts.
pub(crate) fn append(tar: &mut tar::Builder<impl Write>, folder: &Path, inside: &str) -> Result<()> {
    Folder::open(folder)?.walk(|entry| {
        if entry.path() == Path::new(".git") {
            return Ok(Next::Past);
        }
        let at = Path::new(inside).join(entry.path());
        if at.as_os_str().len() > MOST_PATH {
            let start: String = at.to_string_lossy().chars().take(80).collect();
            let why = format!("{start}...: a path longer than {MOST_PATH} bytes, more than an archive keeps");
            return Err(Error::new(ErrorKind::InvalidInput, why));
        }
        match entry.kind() {
            Kind::Folder => {
                let mut header = header(&entry.meta()?, EntryType::Directory);
                tar.append_data(&mut header, &at, empty())?;
            }
            Kind::File => {
                if let Some((file, meta)) = entry.file()? {
                    append_file(tar, &at, &file, &meta)?;
                }
            }
            Kind::Link => append_link(tar, &at, entry)?,
            Kind::Other => {}
        }
        Ok(Next::In)
    })
}

fn append_link(tar: &mut tar::Builder<impl Write>, at: &Path, entry: &Entry<'_>) -> Result<()> {
    let (Some(to), Ok(meta)) = (entry.link()?, entry.meta()) else { return Ok(()) };
    tar.append_link(&mut header(&meta, EntryType::Symlink), at, to)
}

/// `file` as it was when `meta` was read of it.
fn append_file(tar: &mut tar::Builder<impl Write>, at: &Path, file: &File, meta: &Meta) -> Result<()> {
    if meta.stored >= meta.size {
        let mut header = header(meta, EntryType::Regular);
        header.set_size(meta.size);
        return tar.append_data(&mut header, at, Stored::new(file, &[(0, meta.size)]));
    }
    append_with_holes(tar, at, file, meta)
}

/// A file with holes: where what it stores is, then that alone, as GNU tar keeps one. A file an app made with
/// `truncate -s 200G` is a few bytes.
fn append_with_holes(tar: &mut tar::Builder<impl Write>, at: &Path, file: &File, meta: &Meta) -> Result<()> {
    let stretches = stretches(file, meta.size, MOST_STRETCHES)?;
    let mut header = header(meta, EntryType::GNUSparse);
    header.set_size(stretches.iter().map(|(start, end)| end - start).sum());
    let mut said = stretches.as_slice();
    if let Some(gnu) = header.as_gnu_mut() {
        gnu.set_real_size(meta.size);
        said = say(&mut gnu.sparse, said);
        gnu.set_is_extended(!said.is_empty());
    }
    let mut more = Vec::new();
    while !said.is_empty() {
        let mut next = GnuExtSparseHeader::new();
        said = say(&mut next.sparse, said);
        next.set_is_extended(!said.is_empty());
        more.extend_from_slice(next.as_bytes());
    }
    tar.append_data(&mut header, at, more.as_slice().chain(Stored::new(file, &stretches)))
}

/// Where what `file` stores of its first `size` bytes starts and ends, each stretch after the one before; the last is
/// empty, at its end, as a file that ends in a hole needs. The `most`th that stores anything is the rest of the file.
/// Each is a whole number of blocks but the last: a file cut short and written on meanwhile stores one that is not, and
/// whoever unpacks refuses an archive with one, and all that comes after it.
fn stretches(file: &File, size: u64, most: usize) -> Result<Vec<(u64, u64)>> {
    let (mut found, mut at) = (Vec::new(), 0);
    while let Some((start, end)) = data_after(file, at, size)? {
        let last = found.len() + 1 == most;
        let blocks = end.saturating_sub(start).next_multiple_of(BLOCK);
        let end = if last { size } else { start.saturating_add(blocks).min(size) };
        found.push((start, end));
        at = end;
        if last {
            break;
        }
    }
    found.push((size, size));
    Ok(found)
}

/// Says as many of `stretches` as fit in `headers`, and answers the rest.
fn say<'a>(headers: &mut [GnuSparseHeader], stretches: &'a [(u64, u64)]) -> &'a [(u64, u64)] {
    let (now, rest) = stretches.split_at(stretches.len().min(headers.len()));
    for (header, (start, end)) in headers.iter_mut().zip(now) {
        header.set_offset(*start);
        header.set_length(end - start);
    }
    rest
}

/// What an entry's header says of the file `meta` was read of; its size is said apart.
fn header(meta: &Meta, kind: EntryType) -> Header {
    let mut header = Header::new_gnu();
    header.set_entry_type(kind);
    header.set_mode(meta.mode);
    header.set_uid(meta.owner.0.into());
    header.set_gid(meta.owner.1.into());
    header.set_mtime(u64::try_from(meta.modified.0).unwrap_or_default());
    header.set_size(0);
    header
}

/// The bytes of a file in `stretches`, one after another, and exactly as many as they say: what grew past them is left
/// out, and what is no longer there reads as zeros.
struct Stored<'a> {
    file: &'a File,
    stretches: std::slice::Iter<'a, (u64, u64)>,
    now: (u64, u64),
}

impl<'a> Stored<'a> {
    fn new(file: &'a File, stretches: &'a [(u64, u64)]) -> Self {
        Self { file, stretches: stretches.iter(), now: (0, 0) }
    }
}

impl Read for Stored<'_> {
    fn read(&mut self, into: &mut [u8]) -> Result<usize> {
        while self.now.0 >= self.now.1 {
            let Some(next) = self.stretches.next() else { return Ok(0) };
            self.now = *next;
        }
        let (at, end) = self.now;
        let most = usize::try_from(end.saturating_sub(at)).unwrap_or(usize::MAX).min(into.len());
        let into = into.get_mut(..most).unwrap_or_default();
        let read = match self.file.read_at(into, at)? {
            0 => {
                into.fill(0);
                most
            }
            read => read,
        };
        self.now.0 = at.saturating_add(u64::try_from(read).unwrap_or(u64::MAX));
        Ok(read)
    }
}

#[cfg(test)]
#[path = "archive_pack_tests.rs"]
pub(crate) mod tests;
