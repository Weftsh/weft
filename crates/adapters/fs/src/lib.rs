//! `ObjectStore` on local disk, and a project's build cache (`FsBuildCache`, decision 0079).
//!
//! Each object is a file named after its last key segment plus `~`, a character keys cannot contain, so the
//! key `blobs/a` (file `blobs/a~`) and the key `blobs/a/b` (directory `blobs/a/`) never collide. Writes go
//! to a hidden temporary file, are fsynced, then renamed into place, so a reader sees the old object or the
//! new one and a crash never leaves half an object behind. Calls block the calling thread; the agent runs
//! them on its blocking pool.

mod build_cache;
mod repo;

pub use build_cache::FsBuildCache;
pub use repo::FsRepo;

use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use weft_domain::ObjectKey;
use weft_ports::{ObjectStore, StoreError, StoreOperation};

const SUFFIX: char = '~';

#[derive(Debug, Clone)]
pub struct FsStore {
    root: PathBuf,
}

impl FsStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    fn path_for(&self, key: &ObjectKey) -> PathBuf {
        let mut path = self.root.clone();
        let mut segments = key.segments().peekable();
        while let Some(segment) = segments.next() {
            if segments.peek().is_some() {
                path.push(segment);
            } else {
                path.push(format!("{segment}{SUFFIX}"));
            }
        }
        path
    }

    fn write(&self, key: &ObjectKey, bytes: &[u8]) -> std::io::Result<()> {
        let path = self.path_for(key);
        let dir = path.parent().unwrap_or(&self.root);
        std::fs::create_dir_all(dir)?;
        replace(&path, |file| file.write_all(bytes))?;
        sync_dir(dir)
    }

    fn write_file(&self, key: &ObjectKey, from: &Path) -> std::io::Result<()> {
        let mut source = std::fs::File::open(from)?;
        let path = self.path_for(key);
        let dir = path.parent().unwrap_or(&self.root);
        std::fs::create_dir_all(dir)?;
        replace(&path, |file| std::io::copy(&mut source, file).map(drop))?;
        sync_dir(dir)
    }

    fn read_file(&self, key: &ObjectKey, to: &Path) -> std::io::Result<bool> {
        let mut source = match std::fs::File::open(self.path_for(key)) {
            Ok(source) => source,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(error),
        };
        replace(to, |file| std::io::copy(&mut source, file).map(drop))?;
        Ok(true)
    }

    fn keys_under(&self, prefix: &str) -> std::io::Result<Vec<ObjectKey>> {
        let start = match prefix.split_once('/') {
            Some((area, _)) => self.root.join(area),
            None => self.root.clone(),
        };
        let mut keys = Vec::new();
        let mut dirs = vec![start];
        while let Some(dir) = dirs.pop() {
            let entries = match std::fs::read_dir(&dir) {
                Ok(entries) => entries,
                Err(error) if error.kind() == ErrorKind::NotFound => continue,
                Err(error) => return Err(error),
            };
            for entry in entries {
                let path = entry?.path();
                if path.is_dir() {
                    dirs.push(path);
                } else if let Some(key) = self.key_of(&path).filter(|k| k.as_str().starts_with(prefix)) {
                    keys.push(key);
                }
            }
        }
        keys.sort();
        Ok(keys)
    }

    /// The key a file holds, or `None` for anything that is not an object (temporary files, strays).
    fn key_of(&self, path: &Path) -> Option<ObjectKey> {
        let relative = path.strip_prefix(&self.root).ok()?.to_str()?.replace('\\', "/");
        ObjectKey::parse(relative.strip_suffix(SUFFIX)?).ok()
    }
}

/// Writes `path` whole through `fill`: into a hidden file beside it, fsynced, then renamed over it, so a reader
/// sees the old file or the new one, and a failure leaves no part of the new one behind.
fn replace(path: &Path, fill: impl FnOnce(&mut std::fs::File) -> std::io::Result<()>) -> std::io::Result<()> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let temp = dir.join(format!(".tmp-{}-{n}", std::process::id()));
    let filled = std::fs::File::create(&temp).and_then(|mut file| {
        fill(&mut file)?;
        file.sync_all()
    });
    match filled.and_then(|()| std::fs::rename(&temp, path)) {
        Ok(()) => Ok(()),
        Err(error) => {
            let _ = std::fs::remove_file(&temp);
            Err(error)
        }
    }
}

#[cfg(unix)]
fn sync_dir(dir: &Path) -> std::io::Result<()> {
    std::fs::File::open(dir)?.sync_all()
}

#[cfg(not(unix))]
fn sync_dir(_dir: &Path) -> std::io::Result<()> {
    Ok(())
}

fn store_error(operation: StoreOperation, error: &std::io::Error) -> StoreError {
    if error.kind() == ErrorKind::PermissionDenied {
        StoreError::PermissionDenied { operation }
    } else {
        StoreError::Unavailable { operation, detail: error.to_string() }
    }
}

impl ObjectStore for FsStore {
    async fn put(&self, key: &ObjectKey, bytes: Vec<u8>) -> Result<(), StoreError> {
        self.write(key, &bytes).map_err(|e| store_error(StoreOperation::Put, &e))
    }

    async fn get(&self, key: &ObjectKey) -> Result<Option<Vec<u8>>, StoreError> {
        match std::fs::read(self.path_for(key)) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(store_error(StoreOperation::Get, &error)),
        }
    }

    async fn delete(&self, key: &ObjectKey) -> Result<(), StoreError> {
        match std::fs::remove_file(self.path_for(key)) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
            Err(error) => Err(store_error(StoreOperation::Delete, &error)),
        }
    }

    async fn list(&self, prefix: &str) -> Result<Vec<ObjectKey>, StoreError> {
        self.keys_under(prefix).map_err(|e| store_error(StoreOperation::List, &e))
    }

    async fn put_file(&self, key: &ObjectKey, from: &Path) -> Result<(), StoreError> {
        self.write_file(key, from).map_err(|e| store_error(StoreOperation::Put, &e))
    }

    async fn get_file(&self, key: &ObjectKey, to: &Path) -> Result<bool, StoreError> {
        self.read_file(key, to).map_err(|e| store_error(StoreOperation::Get, &e))
    }
}

#[cfg(test)]
mod tests {
    use weft_domain::BucketArea;
    use weft_testkit::{TempDir, block_on};

    use super::*;

    fn store() -> (FsStore, TempDir) {
        let dir = TempDir::new("fs-store");
        (FsStore::new(dir.path()), dir)
    }

    weft_testkit::object_store_contract!(store());

    #[test]
    fn ignores_stray_and_temporary_files() {
        let (store, dir) = store();
        let key = ObjectKey::new(BucketArea::Blobs, "kept").unwrap();
        block_on(store.put(&key, b"x".to_vec())).unwrap();
        std::fs::write(dir.path().join("blobs/.tmp-1-1"), b"partial").unwrap();
        std::fs::write(dir.path().join("blobs/README"), b"not an object").unwrap();
        assert_eq!(block_on(store.list("blobs/")).unwrap(), vec![key]);
    }

    #[test]
    fn keeps_every_object_inside_its_root() {
        let (store, dir) = store();
        let key = ObjectKey::new(BucketArea::Snapshots, "proj/rev.ckpt").unwrap();
        assert!(store.path_for(&key).starts_with(dir.path()));
        assert_eq!(store.path_for(&key), dir.path().join("snapshots/proj/rev.ckpt~"));
    }
}
