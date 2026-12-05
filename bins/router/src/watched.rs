//! A JSON file the agent rewrites (`routes.json`, `upstreams.json`), read again whenever it changes.

use std::path::Path;
use std::time::SystemTime;

use serde::de::DeserializeOwned;

/// A file's last good contents, read again whenever its modification time or length changes. A file that cannot be
/// read or parsed keeps the last good contents.
#[derive(Debug, Default)]
pub(crate) struct Watched<T> {
    seen: Option<(SystemTime, u64)>,
    value: T,
}

impl<T: DeserializeOwned> Watched<T> {
    pub(crate) fn current(&mut self, path: &Path) -> &T {
        let seen = std::fs::metadata(path).ok().and_then(|m| Some((m.modified().ok()?, m.len())));
        if seen.is_some()
            && seen != self.seen
            && let Some(value) =
                std::fs::read(path).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok())
        {
            self.value = value;
            self.seen = seen;
        }
        &self.value
    }
}
