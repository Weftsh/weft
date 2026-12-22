//! A container's output, as the agent reads it: the end for a person, and from an offset for the logs. The
//! same as the process runtime's, which another adapter may not share.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// How much of the end of a process's output is kept for a report.
const TAIL_BYTES: u64 = 4096;
/// The most read in one go, cut at the last whole line.
const CHUNK: u64 = 1 << 20;

/// The end of a log, for a person to read.
pub(crate) fn tail(path: &Path) -> String {
    let Ok(mut file) = File::open(path) else { return String::new() };
    let length = file.metadata().map_or(0, |m| m.len());
    let mut bytes = Vec::new();
    if file
        .seek(SeekFrom::Start(length.saturating_sub(TAIL_BYTES)))
        .and_then(|_| file.take(TAIL_BYTES).read_to_end(&mut bytes))
        .is_err()
    {
        return String::new();
    }
    String::from_utf8_lossy(&bytes).trim().to_owned()
}

/// What was written from `from` on, in whole lines, and where the next read starts.
pub(crate) fn read(path: &Path, from: u64) -> (String, u64) {
    let Ok(mut file) = File::open(path) else { return (String::new(), from) };
    let end = file.metadata().map_or(0, |m| m.len());
    let start = if from > end { 0 } else { from };
    let mut bytes = Vec::new();
    let read =
        file.seek(SeekFrom::Start(start)).and_then(|_| (&mut file).take(CHUNK).read_to_end(&mut bytes));
    if read.is_err() {
        return (String::new(), start);
    }
    let whole = bytes.iter().rposition(|b| *b == b'\n').map_or(0, |last| last + 1);
    let whole = if whole == 0 && bytes.len() as u64 == CHUNK { bytes.len() } else { whole };
    bytes.truncate(whole);
    (String::from_utf8_lossy(&bytes).into_owned(), start + bytes.len() as u64)
}
