//! A JSON file the agent rewrites (`routes.json`, `upstreams.json`), read again whenever it changes.
//!
//! Every request looks at it, on every thread of the runtime, so a look costs a `stat` and the clone of an `Arc`,
//! and never waits on a reload: a change is read and parsed by one caller at a time, outside the lock the others
//! read through, and they carry on with the contents before it until it is in. A caller those contents can mislead
//! waits for the change instead (`fresh`).

use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError, RwLock, TryLockError};
use std::time::SystemTime;

use serde::de::DeserializeOwned;

/// A file's last good contents, read again whenever its modification time, length or inode changes. A file that
/// cannot be read or parsed keeps the last good contents.
#[derive(Debug, Default)]
pub(crate) struct Watched<T> {
    held: RwLock<Held<T>>,
    /// Held by the one caller reading a change.
    reading: Mutex<()>,
    /// How many callers have come to wait for it.
    #[cfg(test)]
    waited: std::sync::atomic::AtomicUsize,
}

/// How a file looked when we last read it: its mtime, length, and inode. The agent puts
/// `upstreams.json` and `routes.json` in place by rename; on some filesystems a same-length
/// rewrite keeps the old mtime, so the inode alone says the file is new.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Stamp {
    modified: SystemTime,
    len: u64,
    inode: u64,
}

fn stamp(path: &Path) -> Option<Stamp> {
    let meta = std::fs::metadata(path).ok()?;
    Some(Stamp { modified: meta.modified().ok()?, len: meta.len(), inode: inode(&meta) })
}

#[cfg(unix)]
fn inode(meta: &std::fs::Metadata) -> u64 {
    use std::os::unix::fs::MetadataExt;
    meta.ino()
}

#[cfg(not(unix))]
fn inode(_meta: &std::fs::Metadata) -> u64 {
    0
}

#[derive(Debug, Default)]
struct Held<T> {
    seen: Option<Stamp>,
    value: Arc<T>,
}

impl<T: DeserializeOwned> Watched<T> {
    /// The newest contents: read again first if the file changed, unless another caller is reading it right now,
    /// when this one has the contents before the change.
    pub(crate) fn current(&self, path: &Path) -> Arc<T> {
        self.look(path, false)
    }

    /// The newest contents, as `current`, but waiting for another caller reading a change to finish: for a caller
    /// the contents before the change can mislead (a request choosing a replica, which may have stopped since).
    pub(crate) fn fresh(&self, path: &Path) -> Arc<T> {
        self.look(path, true)
    }

    fn look(&self, path: &Path, wait: bool) -> Arc<T> {
        let seen = stamp(path);
        let (held_seen, held) = self.held_with_stamp();
        if seen.is_none() || seen == held_seen {
            return held;
        }
        let _reading = match self.reading.try_lock() {
            Ok(reading) => reading,
            Err(TryLockError::Poisoned(reading)) => reading.into_inner(),
            Err(TryLockError::WouldBlock) if wait => {
                #[cfg(test)]
                self.waited.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                self.reading.lock().unwrap_or_else(PoisonError::into_inner)
            }
            Err(TryLockError::WouldBlock) => return held,
        };
        // Another caller may have read this change while this one looked.
        let (held_seen, held) = self.held_with_stamp();
        if seen == held_seen {
            return held;
        }
        let Ok(bytes) = std::fs::read(path) else { return held };
        // A file that does not parse will not until it changes, so it is parsed, and said, once: every request looks
        // here. One that could not be read may be the next time.
        let value = serde_json::from_slice(&bytes).map(Arc::new).unwrap_or_else(|error| {
            tracing::warn!(path = %path.display(), %error, "a file cannot be read, so what it said before stands");
            held
        });
        let mut kept = self.held.write().unwrap_or_else(PoisonError::into_inner);
        *kept = Held { seen, value: Arc::clone(&value) };
        value
    }

    /// Holds the lock a caller reading a change holds, as if it were reading one.
    #[cfg(test)]
    pub(crate) fn hold_reading(&self) -> std::sync::MutexGuard<'_, ()> {
        self.reading.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// How many callers have waited, or are about to, for one reading a change.
    #[cfg(test)]
    pub(crate) fn waited(&self) -> usize {
        self.waited.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// The contents as last read, without looking at the file.
    pub(crate) fn held(&self) -> Arc<T> {
        self.held_with_stamp().1
    }

    fn held_with_stamp(&self) -> (Option<Stamp>, Arc<T>) {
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

    /// Something this release cannot read, which counts how often it was tried.
    #[derive(Debug, Default)]
    struct Unreadable;

    static TRIED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

    impl<'de> serde::Deserialize<'de> for Unreadable {
        fn deserialize<D: serde::Deserializer<'de>>(_: D) -> Result<Self, D::Error> {
            TRIED.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Err(serde::de::Error::custom("a word of a later release's"))
        }
    }

    #[test]
    fn a_file_it_cannot_read_is_parsed_once_for_each_change_and_not_for_each_request() {
        let dir = weft_testkit::TempDir::new("router-watched-unreadable");
        let path = dir.path().join("routes.json");
        let watched = Watched::<Unreadable>::default();
        for (written, change) in [(1, "[1]"), (2, "[1, 2]")] {
            crate::whole::write(&path, change.as_bytes()).unwrap();
            for _request in 0..5 {
                let _before = watched.fresh(&path);
            }
            assert_eq!(TRIED.load(std::sync::atomic::Ordering::SeqCst), written);
        }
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

    #[test]
    fn a_caller_that_must_have_the_change_waits_for_the_one_reading_it() {
        let dir = weft_testkit::TempDir::new("router-watched");
        let path = dir.path().join("upstreams.json");
        let watched = Watched::<Vec<u32>>::default();
        std::fs::write(&path, "[1]").unwrap();
        assert_eq!(*watched.current(&path), [1]);
        std::fs::write(&path, "[1, 2, 3]").unwrap();
        let reading = watched.hold_reading();
        let (sent, answer) = std::sync::mpsc::channel();
        std::thread::scope(|scope| {
            scope.spawn(|| sent.send(watched.fresh(&path)).unwrap());
            let early = answer.recv_timeout(std::time::Duration::from_millis(200));
            assert!(
                early.is_err(),
                "it waits while the change is being read, where `current` answered at once"
            );
            drop(reading);
            assert_eq!(*answer.recv().unwrap(), [1, 2, 3], "then it has the change");
        });
    }

    #[test]
    fn a_same_length_rename_is_seen_even_when_mtime_does_not_move() {
        let dir = weft_testkit::TempDir::new("router-watched-inode");
        let path = dir.path().join("upstreams.json");
        let watched = Watched::<Vec<u32>>::default();
        // Same digit count so length stays put; the agent renames the new file in.
        crate::whole::write(&path, b"[1]").unwrap();
        assert_eq!(*watched.current(&path), [1]);
        crate::whole::write(&path, b"[2]").unwrap();
        assert_eq!(*watched.current(&path), [2], "rename gives a new inode even if mtime matches");
    }
}
