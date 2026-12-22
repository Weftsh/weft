//! The files an app's cache holds on this server, found as they are read, without following a link (decision 0106):
//! an app may change its own folder while it runs, so a file in its cache could be a link to anywhere on the server, or
//! a folder on the way to it could be swapped for one between a look and a read. Everything here and in `caches_keep`
//! goes by `weft_folders`, which opens each folder from the one above it and never a link.

use std::time::{SystemTime, UNIX_EPOCH};

use weft_folders::{Folder, Kind, Next};

/// A plain file found in a cache's folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Found {
    /// Its path in the folder, `/` between its parts.
    pub(crate) path: String,
    pub(crate) size: u64,
    /// When it last changed, in milliseconds since 1970.
    pub(crate) modified: u64,
}

/// The plain files in `folder`, sorted by path, following no link, looking at no more than `most` entries, and
/// whether that was all of them.
pub(crate) fn walk(folder: &Folder, most: usize) -> (Vec<Found>, bool) {
    let mut found = Vec::new();
    let (mut left, mut whole) = (most, true);
    let looked = folder.look(|entry| {
        let Some(rest) = left.checked_sub(1) else {
            whole = false;
            return Ok(Next::Stop);
        };
        left = rest;
        let Some(path) = entry.path().to_str() else { return Ok(Next::Past) };
        if entry.kind() == Kind::File
            && let Ok(meta) = entry.meta()
        {
            found.push(Found { path: path.to_owned(), size: meta.size, modified: meta.modified_ms() });
        }
        Ok(Next::In)
    });
    found.sort_by(|a, b| a.path.cmp(&b.path));
    (found, whole && looked.is_ok())
}

/// `at` in milliseconds since 1970, or 0 when it is unknown.
pub(crate) fn millis(at: Option<SystemTime>) -> u64 {
    let since = at.and_then(|at| at.duration_since(UNIX_EPOCH).ok()).unwrap_or_default();
    u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
}
