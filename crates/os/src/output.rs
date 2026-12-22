//! The file a process's output goes to, written by the process for as long as it runs and read by the agent: its end
//! for a person, and its new lines for the logs. It is held to a size on the disk as it is read. What was already
//! taken (sent to the control plane) is let go of from the file's start, as is the oldest of what waits past
//! [`WAITING`], so an app that prints without end, or one that prints while nothing takes its lines, never fills its
//! server's disk (decision 0185).
//!
//! Letting go is a hole in the file, not a shorter file: its blocks are freed, and every offset in it stays what it was,
//! for the process that is writing to it, for the reader that says how far it has got, and for CRIU, which refuses to
//! restore an app whose open file has another size. Where a filesystem has no holes (`fallocate` refuses) the file
//! grows, and the disk's floor counts it as its app's ([`size`]).

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::os::unix::fs::MetadataExt;
use std::path::Path;

use rustix::fs::{FallocateFlags, fallocate};

/// How much of the end of an output is kept for a report, in bytes.
pub const TAIL: usize = 4096;
/// The most read in one go, cut at the last whole line.
const CHUNK: u64 = 1 << 20;
/// What of an output waits to be taken at most: past it, the oldest goes. As much as a server keeps of a project's whole
/// log, which is held to this same constant (`bins/agent/src/whole_log.rs`, decision 0085): no line goes unsent that
/// would have been kept once it was sent.
pub const WAITING: u64 = 256 * 1024 * 1024;
/// How much more than its end (`KEPT`) an output holds of what was taken before that is let go of.
const TAKEN: u64 = 1 << 20;
/// The end of an output always kept, whatever was taken, for [`tail`].
const KEPT: u64 = 64 << 10;
/// Holes are made in whole blocks: what a filesystem allocates is a multiple of this.
const BLOCK: u64 = 4096;

/// What was written to the output at `path` from byte `from` on, in whole lines, and where the next read starts: at
/// most a megabyte a read, so a flood is read over several. A file shorter than `from` was started again, and is read
/// from its start. The caller has taken everything before `from`, which is let go of. Where the oldest of what waited
/// had to go too, a line says how much.
#[must_use]
pub fn read(path: &Path, from: u64) -> (String, u64) {
    read_holding(path, from, WAITING)
}

fn read_holding(path: &Path, from: u64, waiting: u64) -> (String, u64) {
    let opened = File::options().read(true).write(true).open(path).or_else(|_| File::open(path));
    let Ok(mut file) = opened else { return (String::new(), from) };
    let end = file.metadata().map_or(0, |m| m.len());
    let start = if from > end { 0 } else { from };
    let at = start.max(end.saturating_sub(waiting));
    let mut bytes = Vec::new();
    if file.seek(SeekFrom::Start(at)).and_then(|_| (&mut file).take(CHUNK).read_to_end(&mut bytes)).is_err() {
        return (String::new(), start);
    }
    let_go(&file, at.min(end.saturating_sub(KEPT)));
    let whole = bytes.iter().rposition(|b| *b == b'\n').map_or(0, |last| last + 1);
    let whole = if whole == 0 && bytes.len() as u64 == CHUNK { bytes.len() } else { whole };
    bytes.truncate(whole);
    let next = at + bytes.len() as u64;
    // A hole made before this read reads as zeros, which no line begins with; and what is left of a line whose
    // beginning went is no line.
    let zeros = bytes.iter().take_while(|b| **b == 0).count();
    let mut lines = bytes.get(zeros..).unwrap_or_default();
    if at > start || zeros > 0 {
        lines =
            lines.iter().position(|b| *b == b'\n').and_then(|cut| lines.get(cut + 1..)).unwrap_or_default();
    }
    let text = String::from_utf8_lossy(lines);
    if at > start {
        return (missing(next - lines.len() as u64 - start) + &text, next);
    }
    (text.into_owned(), next)
}

/// The line that stands for `bytes` of an output that were let go of unread.
fn missing(bytes: u64) -> String {
    format!(
        "weft: {} KB of this output is missing here: more was printed than could be sent in time\n",
        bytes.div_ceil(1024)
    )
}

/// Frees the file's blocks before `boundary`, once that is worth doing.
fn let_go(file: &File, boundary: u64) {
    let boundary = boundary / BLOCK * BLOCK;
    // How much of it is still there: the first byte of data, or none where the filesystem cannot say.
    let first = rustix::fs::seek(file, rustix::fs::SeekFrom::Data(0)).unwrap_or(0);
    if boundary >= first.saturating_add(TAKEN) {
        // A filesystem without holes, or a file only read here, keeps it all: `size` counts it.
        let _ = fallocate(file, FallocateFlags::PUNCH_HOLE | FallocateFlags::KEEP_SIZE, 0, boundary);
    }
}

/// What the output at `path` takes of the disk now, in bytes: none when it is not there.
#[must_use]
pub fn size(path: &Path) -> Option<u64> {
    std::fs::symlink_metadata(path).ok().map(|meta| meta.blocks() * 512)
}

/// The end of the output at `path`, for a person to read, beginning at a line.
#[must_use]
pub fn tail(path: &Path) -> String {
    let Ok(mut file) = File::open(path) else { return String::new() };
    let length = file.metadata().map_or(0, |m| m.len());
    let mut bytes = Vec::new();
    // No more than this one read holds, whatever a program printing without end adds meanwhile.
    let most = TAIL as u64 + 1;
    let from = length.saturating_sub(most);
    if file.seek(SeekFrom::Start(from)).and_then(|_| file.take(most).read_to_end(&mut bytes)).is_err() {
        return String::new();
    }
    ending(&bytes)
}

/// The end of an output for a person to read, trimmed, from `bytes`: all of it, or its last [`TAIL`] bytes and more
/// when it is longer. A longer one begins at a line, never inside one: what is left of a line whose beginning is cut may
/// be the rest of a secret, which nothing after it knows to take out (`weft_application::redact`).
#[must_use]
pub fn ending(bytes: &[u8]) -> String {
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).trim().to_owned();
    if bytes.len() <= TAIL {
        return text(bytes);
    }
    // One byte more than the tail says whether the tail itself begins at a line.
    let kept = bytes.get(bytes.len() - TAIL - 1..).unwrap_or_default();
    let whole = kept.iter().position(|b| *b == b'\n').and_then(|cut| kept.get(cut + 1..));
    let whole = whole.map(text).unwrap_or_default();
    if whole.is_empty() { format!("(its last line is longer than {TAIL} bytes)") } else { whole }
}

#[cfg(test)]
#[path = "output_tests.rs"]
mod tests;
