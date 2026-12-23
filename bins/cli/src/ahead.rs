//! A server's answer, taken as fast as it comes and kept on this machine's disk until it is read. `weft logs --whole`
//! prints the oldest line of every server first, so one whose lines are all newer waits while another's are printed,
//! up to 256 MB of them, or while someone reads them in a pager; and a router lets go of a reader that takes nothing
//! for ten minutes (decision 0085). What waits is on disk, as it may be more than fits in memory.

use std::fs::File;
use std::io::{Error, ErrorKind, Read, Result, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

/// How much is taken from the server at a time.
const PIECE: usize = 64 * 1024;

/// `answer`, taken from now on whether or not it is read.
pub(crate) fn read_ahead(answer: Box<dyn Read + Send>) -> impl Read {
    // With nowhere to keep it, it is taken as it is read. Nobody can take the file's name first (`nameless`): 128 bits of
    // it are random, it is made exclusively and closed to others, and it has none once it is open.
    // ast-grep-ignore: shared-temp-folder
    kept_in(nameless(&std::env::temp_dir()).ok(), answer)
}

fn kept_in(file: Option<File>, answer: Box<dyn Read + Send>) -> Ahead {
    let kept = Kept { file, read: 0, written: 0, over: Vec::new(), ended: None, wanted: true };
    let shared = Arc::new(Shared { kept: Mutex::new(kept), changed: Condvar::new() });
    let taking = Arc::clone(&shared);
    std::thread::spawn(move || taking.take(answer));
    Ahead(shared)
}

/// A new file in `folder` only this process can reach, gone with it however it ends: a log is not for everyone on the
/// machine to read.
fn nameless(folder: &Path) -> Result<File> {
    let mut random = [0_u8; 16];
    getrandom::fill(&mut random).map_err(|e| Error::other(e.to_string()))?;
    let path = folder.join(format!("weft-log-{:032x}", u128::from_be_bytes(random)));
    let mut options = File::options();
    options.read(true).write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let file = options.open(&path)?;
    std::fs::remove_file(&path)?;
    Ok(file)
}

/// What has been taken and not read yet: what is in the file from `read` to `written`, then `over`.
struct Kept {
    file: Option<File>,
    read: u64,
    written: u64,
    /// The one piece the disk had no room for: no more is taken until it has been read.
    over: Vec<u8>,
    /// How the answer ended, once it has.
    ended: Option<Result<()>>,
    /// Whether anyone will still read it.
    wanted: bool,
}

impl Kept {
    fn append(&mut self, piece: &[u8]) -> Result<()> {
        let file = self.file.as_mut().ok_or(ErrorKind::NotFound)?;
        file.seek(SeekFrom::Start(self.written))?;
        file.write_all(piece)?;
        self.written = self.written.saturating_add(piece.len() as u64);
        Ok(())
    }

    /// Reads some of what is in the file into `into`, and gives the disk its room back once that is all read.
    fn next(&mut self, into: &mut [u8]) -> Result<usize> {
        let left = self.written.saturating_sub(self.read);
        let much = into.len().min(usize::try_from(left).unwrap_or(usize::MAX));
        let (Some(file), Some(into)) = (self.file.as_mut(), into.get_mut(..much)) else { return Ok(0) };
        file.seek(SeekFrom::Start(self.read))?;
        file.read_exact(into)?;
        self.read = self.read.saturating_add(much as u64);
        if self.read == self.written && file.set_len(0).is_ok() {
            (self.read, self.written) = (0, 0);
        }
        Ok(much)
    }
}

struct Shared {
    kept: Mutex<Kept>,
    /// Told whenever `kept` changes in a way the other side may be waiting for.
    changed: Condvar,
}

impl Shared {
    fn kept(&self) -> MutexGuard<'_, Kept> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn wait<'a>(&self, kept: MutexGuard<'a, Kept>) -> MutexGuard<'a, Kept> {
        self.changed.wait(kept).unwrap_or_else(PoisonError::into_inner)
    }

    /// Takes `answer` to its end, or until nobody will read it.
    fn take(&self, mut answer: Box<dyn Read + Send>) {
        let mut piece = vec![0; PIECE];
        let ended = loop {
            match answer.read(&mut piece) {
                Ok(0) => break Ok(()),
                Ok(taken) => {
                    if !self.keep(piece.get(..taken).unwrap_or_default()) {
                        return;
                    }
                }
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(error) => break Err(error),
            }
        };
        self.kept().ended = Some(ended);
        self.changed.notify_all();
    }

    /// Keeps `piece` after all that is kept; whether anyone will read it.
    fn keep(&self, piece: &[u8]) -> bool {
        let mut kept = self.kept();
        while kept.wanted && !kept.over.is_empty() {
            kept = self.wait(kept);
        }
        if kept.wanted && kept.append(piece).is_err() {
            kept.over = piece.to_vec();
        }
        self.changed.notify_all();
        kept.wanted
    }
}

/// The answer, as it is read.
struct Ahead(Arc<Shared>);

impl Read for Ahead {
    fn read(&mut self, into: &mut [u8]) -> Result<usize> {
        let mut kept = self.0.kept();
        loop {
            if kept.read < kept.written {
                return kept.next(into);
            }
            if !kept.over.is_empty() {
                let read = kept.over.as_slice().read(into)?;
                kept.over.drain(..read);
                self.0.changed.notify_all();
                return Ok(read);
            }
            if let Some(ended) = &mut kept.ended {
                return std::mem::replace(ended, Ok(())).map(|()| 0);
            }
            kept = self.0.wait(kept);
        }
    }
}

impl Drop for Ahead {
    fn drop(&mut self) {
        self.0.kept().wanted = false;
        self.0.changed.notify_all();
    }
}

#[cfg(test)]
#[path = "ahead_tests.rs"]
mod tests;
