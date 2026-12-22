//! An archive someone else may have made (a folder uploaded to deploy, a build from the team's bucket), read with what
//! it can cost bounded. Before an entry, an archive may hold records that say its name, where its link leads or where
//! a file's holes are, and `tar` reads each into memory whole, at the size the archive gives it. Here no entry comes
//! after more than `MOST_RECORDS` of them. Nothing else in the agent opens an archive.

use std::cell::Cell;
use std::fs::File;
use std::io::{BufReader, Error, ErrorKind, Read, Result};
use std::path::Path;
use std::rc::Rc;

use flate2::read::GzDecoder;
use tar::EntryType;

/// The most bytes read to find an entry: its header, and the records before it. A path is 4 KB at most; where the
/// holes of a file in many pieces are takes the most (`archive_pack::MOST_STRETCHES` of them, 24 bytes each).
pub(crate) const MOST_RECORDS: u64 = 8 << 20;

pub(crate) type Entry<'a> = tar::Entry<'a, Metered>;

pub(crate) struct Archive {
    tar: tar::Archive<Metered>,
    meter: Meter,
}

impl Archive {
    pub(crate) fn open(path: &Path) -> Result<Self> {
        let meter = Meter { left: Rc::new(Cell::new(u64::MAX)), read: Rc::new(Cell::new(0)) };
        let archive = GzDecoder::new(BufReader::new(File::open(path)?));
        // The one place an archive is opened, metered.
        // ast-grep-ignore: folder-by-path
        Ok(Self { tar: tar::Archive::new(Metered { archive, meter: meter.clone() }), meter })
    }

    /// Its entries in order. One is read to its end before the next is asked for, where it holds more than
    /// `MOST_RECORDS`: what is left of it counts as read to find the next.
    pub(crate) fn entries(&mut self) -> Result<Entries<'_>> {
        Ok(Entries { entries: self.tar.entries()?, meter: self.meter.clone() })
    }

    /// Unpacks everything into `folder`, which is there, each file with its mode (`kept`) or its lowest nine bits.
    /// Entries that would land outside it (`../`, an absolute path, through a link) are not written.
    pub(crate) fn unpack(&mut self, folder: &Path, kept: bool) -> Result<()> {
        self.tar.set_preserve_permissions(kept);
        let folder = std::fs::canonicalize(folder)?;
        // Last, the deepest first: a folder may be given a mode that would stop what goes in it.
        let mut folders = Vec::new();
        for entry in self.entries()? {
            let mut entry = entry?;
            if entry.header().entry_type() == EntryType::Directory {
                folders.push(entry);
            } else {
                entry.unpack_in(&folder)?;
            }
        }
        folders.sort_by(|a, b| b.path_bytes().cmp(&a.path_bytes()));
        folders.iter_mut().try_for_each(|entry| entry.unpack_in(&folder).map(drop))
    }
}

pub(crate) struct Entries<'a> {
    entries: tar::Entries<'a, Metered>,
    meter: Meter,
}

impl Entries<'_> {
    /// How much the archive has unpacked to so far, records and all.
    pub(crate) fn read(&self) -> u64 {
        self.meter.read.get()
    }
}

impl<'a> Iterator for Entries<'a> {
    type Item = Result<Entry<'a>>;

    fn next(&mut self) -> Option<Self::Item> {
        self.meter.left.set(MOST_RECORDS);
        let entry = self.entries.next();
        self.meter.left.set(u64::MAX);
        entry
    }
}

#[derive(Clone)]
struct Meter {
    /// How much more may be read now.
    left: Rc<Cell<u64>>,
    read: Rc<Cell<u64>>,
}

pub(crate) struct Metered {
    archive: GzDecoder<BufReader<File>>,
    meter: Meter,
}

impl Read for Metered {
    fn read(&mut self, into: &mut [u8]) -> Result<usize> {
        let left = self.meter.left.get();
        if left == 0 {
            return Err(Error::new(ErrorKind::InvalidData, "what it says of one file takes more than 8 MB"));
        }
        let most = usize::try_from(left).unwrap_or(usize::MAX).min(into.len());
        let read = self.archive.read(into.get_mut(..most).unwrap_or_default())?;
        let counted = u64::try_from(read).unwrap_or(u64::MAX);
        self.meter.left.set(left.saturating_sub(counted));
        self.meter.read.set(self.meter.read.get().saturating_add(counted));
        Ok(read)
    }
}
