//! A build cache that keeps what builds leave in memory: the folder it is given as the builds' home, and each
//! framework cache it keeps as a list of files, folders and links, written back into the next build's checkout.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use weft_ports::{BuildCache, BuildCacheError};

use crate::lock;

#[derive(Debug, Clone)]
enum Entry {
    Folder,
    File(Vec<u8>),
    Link(PathBuf),
}

#[derive(Debug, Default)]
pub struct MemoryBuildCache {
    home: PathBuf,
    kept: Mutex<BTreeMap<String, Vec<(PathBuf, Entry)>>>,
}

impl MemoryBuildCache {
    pub fn new(home: PathBuf) -> Self {
        Self { home, kept: Mutex::default() }
    }
}

impl BuildCache for MemoryBuildCache {
    fn home(&self) -> PathBuf {
        self.home.clone()
    }

    fn restore(&self, checkout: &Path, path: &str) -> Result<bool, BuildCacheError> {
        let target = walk(checkout, path)?;
        let Some(entries) = lock(&self.kept).get(path).cloned() else {
            return Ok(false);
        };
        if target.is_dir() {
            std::fs::remove_dir_all(&target).map_err(|e| io(&e))?;
        }
        std::fs::create_dir_all(&target).map_err(|e| io(&e))?;
        for (name, entry) in entries {
            let to = target.join(name);
            match entry {
                Entry::Folder => std::fs::create_dir_all(&to),
                Entry::File(bytes) => std::fs::write(&to, bytes),
                Entry::Link(points) => std::os::unix::fs::symlink(points, &to),
            }
            .map_err(|e| io(&e))?;
        }
        Ok(true)
    }

    fn keep(&self, checkout: &Path, path: &str) -> Result<(), BuildCacheError> {
        let target = walk(checkout, path)?;
        if !target.is_dir() {
            return Ok(());
        }
        let mut entries = Vec::new();
        read(&target, Path::new(""), &mut entries).map_err(|e| io(&e))?;
        lock(&self.kept).insert(path.to_owned(), entries);
        Ok(())
    }
}

/// `checkout/path`, once each folder on the way is found not to be a link.
fn walk(checkout: &Path, path: &str) -> Result<PathBuf, BuildCacheError> {
    let parts: Vec<&str> = path.split('/').collect();
    if path.is_empty() || parts.iter().any(|part| matches!(*part, "" | "." | "..")) {
        return Err(BuildCacheError::Path(path.to_owned()));
    }
    let mut at = checkout.to_path_buf();
    for (n, part) in parts.iter().enumerate() {
        at.push(part);
        if std::fs::symlink_metadata(&at).is_ok_and(|meta| meta.file_type().is_symlink()) {
            return Err(BuildCacheError::Link(parts.get(..=n).unwrap_or_default().join("/")));
        }
    }
    Ok(at)
}

/// Every entry under `dir`, folders before what they hold, links as links.
fn read(dir: &Path, under: &Path, entries: &mut Vec<(PathBuf, Entry)>) -> std::io::Result<()> {
    for item in std::fs::read_dir(dir)? {
        let item = item?;
        let name = under.join(item.file_name());
        let kind = item.file_type()?;
        if kind.is_symlink() {
            entries.push((name, Entry::Link(std::fs::read_link(item.path())?)));
        } else if kind.is_dir() {
            entries.push((name.clone(), Entry::Folder));
            read(&item.path(), &name, entries)?;
        } else {
            entries.push((name, Entry::File(std::fs::read(item.path())?)));
        }
    }
    Ok(())
}

fn io(error: &std::io::Error) -> BuildCacheError {
    BuildCacheError::Io(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::build_cache_contract!({
        let dir = weft_testkit::TempDir::new("memory-build-cache");
        (MemoryBuildCache::new(dir.path().join("home")), dir)
    });
}
