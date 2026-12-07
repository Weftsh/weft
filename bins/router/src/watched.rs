//! A JSON file the agent rewrites (`routes.json`, `upstreams.json`), read again whenever it changes.
//!
//! Every request looks at it, on every thread of the runtime, so a look costs a `stat` and the clone of an `Arc`,
//! and never waits on a reload: a change is read and parsed by one caller at a time, outside the lock the others
//! read through, and they carry on with the contents before it until it is in.

use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError, RwLock, TryLockError};
use std::time::SystemTime;

use serde::de::DeserializeOwned;

/// A file's last good contents, read again whenever its modification time or length changes. A file that cannot be
/// read or parsed keeps the last good contents.
#[derive(Debug, Default)]
pub(crate) struct Watched<T> {
    held: RwLock<Held<T>>,
    /// Held by the one caller reading a change.
    reading: Mutex<()>,
}

#[derive(Debug, Default)]
struct Held<T> {
    seen: Option<(SystemTime, u64)>,
    value: Arc<T>,
}

impl<T: DeserializeOwned> Watched<T> {
    /// The newest contents: read again first if the file changed, unless another caller is reading it right now,
    /// when this one has the contents before the change.
    pub(crate) fn current(&self, path: &Path) -> Arc<T> {
        let seen = std::fs::metadata(path).ok().and_then(|m| Some((m.modified().ok()?, m.len())));
        let (held_seen, held) = self.held_with_stamp();
        if seen.is_none() || seen == held_seen {
            return held;
        }
        let _reading = match self.reading.try_lock() {
            Ok(reading) => reading,
            Err(TryLockError::Poisoned(reading)) => reading.into_inner(),
            Err(TryLockError::WouldBlock) => return held,
        };
        // Another caller may have read this change while this one looked.
        let (held_seen, held) = self.held_with_stamp();
        if seen == held_seen {
            return held;
        }
        let Some(value) = std::fs::read(path).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok())
        else {
            return held;
        };
        let value = Arc::new(value);
        let mut kept = self.held.write().unwrap_or_else(PoisonError::into_inner);
        *kept = Held { seen, value: Arc::clone(&value) };
        value
    }

    /// The contents as last read, without looking at the file.
    pub(crate) fn held(&self) -> Arc<T> {
        self.held_with_stamp().1
    }

    fn held_with_stamp(&self) -> (Option<(SystemTime, u64)>, Arc<T>) {
        let held = self.held.read().unwrap_or_else(PoisonError::into_inner);
        (held.seen, Arc::clone(&held.value))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_file_again_when_it_changes_and_keeps_the_last_good_contents() {
        let dir = weft_testkit::TempDir::new("router-watched");
        let path = dir.path().join("routes.json");
        let watched = Watched::<Vec<u32>>::default();
        assert!(watched.current(&path).is_empty(), "no file yet");
        std::fs::write(&path, "[1]").unwrap();
        assert_eq!(*watched.current(&path), [1]);
        std::fs::write(&path, "[1, 2]").unwrap();
        assert_eq!(*watched.current(&path), [1, 2]);
        std::fs::write(&path, "[1, 2, not json").unwrap();
        assert_eq!(*watched.current(&path), [1, 2], "a file half written keeps what was good");
        assert_eq!(*watched.held(), [1, 2]);
    }

    #[test]
    fn a_caller_never_waits_on_another_reading_a_change() {
        let dir = weft_testkit::TempDir::new("router-watched");
        let path = dir.path().join("routes.json");
        let watched = Watched::<Vec<u32>>::default();
        std::fs::write(&path, "[1]").unwrap();
        assert_eq!(*watched.current(&path), [1]);
        std::fs::write(&path, "[1, 2, 3]").unwrap();
        let reading = watched.reading.lock().unwrap();
        assert_eq!(*watched.current(&path), [1], "the contents before the change, at once");
        drop(reading);
        assert_eq!(*watched.current(&path), [1, 2, 3], "then the change, once nobody is reading it");
    }
}
