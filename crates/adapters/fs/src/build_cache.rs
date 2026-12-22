//! `BuildCache` on local disk (decision 0079): one folder per project and kind of build, holding `home`, every
//! command's home, and `kept`, the framework caches kept as they were left, at the paths they have in a checkout.
//!
//! Nothing is followed through a link: each folder is opened from the one above it (`weft_folders`), and a link inside
//! a cache is copied as the link. What is put back is owned as the checkout is, so a build run as another user
//! (`nobody`, where the agent is root) can write to it. Files other than plain files, folders and links (a pipe, a
//! socket) are left out.

use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use weft_folders::{Folder, Kind, Next, Owner, remove};
use weft_ports::{BuildCache, BuildCacheError};

#[derive(Debug, Clone)]
pub struct FsBuildCache {
    root: PathBuf,
}

impl FsBuildCache {
    /// The cache in `root`, made if it is not there.
    pub fn new(root: impl Into<PathBuf>) -> std::io::Result<Self> {
        let cache = Self { root: root.into() };
        std::fs::create_dir_all(cache.root.join("home"))?;
        std::fs::create_dir_all(cache.root.join("kept"))?;
        Ok(cache)
    }

    /// The folder it keeps everything in.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Whether any build has kept anything here: in its home or a framework's cache.
    pub fn holds_anything(&self) -> bool {
        ["home", "kept"].iter().any(|part| {
            std::fs::read_dir(self.root.join(part)).is_ok_and(|mut entries| entries.next().is_some())
        })
    }

    /// Drops everything kept, for the next build to start from nothing.
    pub fn clear(&self) -> std::io::Result<()> {
        remove(&self.root)?;
        std::fs::create_dir_all(self.root.join("home"))?;
        std::fs::create_dir_all(self.root.join("kept"))
    }

    /// What it holds, in bytes: its files' sizes, links counted as themselves.
    pub fn size(&self) -> std::io::Result<u64> {
        let mut size = 0u64;
        Folder::open(&self.root)?.walk(|entry| {
            if entry.kind() != Kind::Folder {
                size = size.saturating_add(entry.meta()?.size);
            }
            Ok(Next::In)
        })?;
        Ok(size)
    }

    /// Holds a copy of what `other` holds, in place of its own: a preview's cache started from production's.
    pub fn copy_from(&self, other: &Self) -> std::io::Result<()> {
        remove(&self.root)?;
        weft_folders::copy(&other.root, &self.root, Owner::Caller)
    }

    fn kept(&self) -> std::io::Result<Folder> {
        Folder::open(&self.root.join("kept"))
    }
}

impl BuildCache for FsBuildCache {
    fn home(&self) -> PathBuf {
        self.root.join("home")
    }

    fn restore(&self, checkout: &Path, path: &str) -> Result<bool, BuildCacheError> {
        let into = unlinked(checkout, path)?;
        let Ok(kept) = self.kept().and_then(|kept| kept.folder(path)) else { return Ok(false) };
        let owner = std::fs::metadata(checkout).map(|meta| (meta.uid(), meta.gid())).map_err(|e| io(&e))?;
        let (above, name) = beside(path);
        let put_back = into.make(above, Some(owner)).and_then(|into| {
            into.remove(name)?;
            kept.copy_to(&into, name, Owner::Given(owner.0, owner.1))
        });
        put_back.map(|()| true).map_err(|e| io(&e))
    }

    fn keep(&self, checkout: &Path, path: &str) -> Result<(), BuildCacheError> {
        let Ok(left) = unlinked(checkout, path)?.folder(path) else { return Ok(()) };
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let incoming = format!(".incoming-{}", NEXT.fetch_add(1, Ordering::Relaxed));
        let (above, name) = beside(path);
        let kept = self.kept().and_then(|kept| kept.make(above, None)).map_err(|e| io(&e))?;
        let copied = kept
            .remove(&incoming)
            .and_then(|()| left.copy_to(&kept, &incoming, Owner::Caller))
            .and_then(|()| kept.remove(name))
            .and_then(|()| kept.rename(&incoming, name));
        if copied.is_err() {
            let _ = kept.remove(&incoming);
        }
        copied.map_err(|e| io(&e))
    }
}

/// The checkout, once nothing on the way to `path` in it is found to be a link: which it is, where one is.
fn unlinked(checkout: &Path, path: &str) -> Result<Folder, BuildCacheError> {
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
    Folder::open(checkout).map_err(|e| io(&e))
}

/// The folder `path` is in, empty for the top, and its name there.
fn beside(path: &str) -> (&str, &str) {
    path.rsplit_once('/').unwrap_or(("", path))
}

fn io(error: &std::io::Error) -> BuildCacheError {
    BuildCacheError::Io(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::build_cache_contract!({
        let dir = weft_testkit::TempDir::new("fs-build-cache");
        (FsBuildCache::new(dir.path().join("cache")).unwrap(), dir)
    });

    #[test]
    fn says_what_it_holds_and_drops_it_and_copies_another() {
        let dir = weft_testkit::TempDir::new("fs-build-cache-whole");
        let production = FsBuildCache::new(dir.path().join("production")).unwrap();
        assert!(!production.holds_anything());
        std::fs::write(production.home().join("builds"), "12345").unwrap();
        assert!(production.holds_anything());
        assert_eq!(production.size().unwrap(), 5);
        let previews = FsBuildCache::new(dir.path().join("previews")).unwrap();
        previews.copy_from(&production).unwrap();
        assert_eq!(std::fs::read_to_string(previews.home().join("builds")).unwrap(), "12345");
        production.clear().unwrap();
        assert!(!production.holds_anything());
        assert!(production.home().is_dir() && previews.holds_anything());
    }

    /// Where the agent is root, the build runs as `nobody` and must be able to write to what was put back.
    #[test]
    fn gives_what_it_puts_back_to_whoever_owns_the_checkout() {
        let dir = weft_testkit::TempDir::new("fs-build-cache-owner");
        let cache = FsBuildCache::new(dir.path().join("cache")).unwrap();
        let first = dir.path().join("first");
        std::fs::create_dir_all(first.join("app/.next/cache/deep")).unwrap();
        std::fs::write(first.join("app/.next/cache/deep/file"), "kept").unwrap();
        cache.keep(&first, "app/.next/cache").unwrap();
        let next = dir.path().join("next");
        std::fs::create_dir_all(&next).unwrap();
        let mine = std::fs::metadata(&next).unwrap().uid();
        let owner = if mine == 0 { (65534, 65534) } else { (mine, std::fs::metadata(&next).unwrap().gid()) };
        std::os::unix::fs::lchown(&next, Some(owner.0), Some(owner.1)).unwrap();
        assert_eq!(cache.restore(&next, "app/.next/cache"), Ok(true));
        for made in
            ["app", "app/.next", "app/.next/cache", "app/.next/cache/deep", "app/.next/cache/deep/file"]
        {
            let meta = std::fs::symlink_metadata(next.join(made)).unwrap();
            assert_eq!((meta.uid(), meta.gid()), owner, "{made}");
        }
    }

    /// A build can leave folders in folders until its disk is full.
    #[test]
    fn keeps_and_puts_back_and_drops_a_cache_however_deep_it_is() {
        let dir = weft_testkit::TempDir::new("fs-build-cache-deep");
        let cache = FsBuildCache::new(dir.path().join("cache")).unwrap();
        let checkout = dir.path().join("checkout");
        std::fs::create_dir(&checkout).unwrap();
        weft_testkit::deep_tree(&checkout.join("kept"), 2_200);
        let (work, next) = (checkout.clone(), dir.path().join("next"));
        let small = std::thread::Builder::new().stack_size(128 << 10);
        small
            .spawn(move || {
                cache.keep(&work, "kept").unwrap();
                std::fs::create_dir(&next).unwrap();
                assert_eq!(cache.restore(&next, "kept"), Ok(true));
                assert_eq!(cache.size().unwrap(), 0);
                cache.clear().unwrap();
                assert!(!cache.holds_anything());
                remove(&next).unwrap();
            })
            .unwrap()
            .join()
            .unwrap();
        remove(&checkout).unwrap();
    }

    #[test]
    fn leaves_out_what_is_neither_a_file_a_folder_nor_a_link() {
        let dir = weft_testkit::TempDir::new("fs-build-cache-pipe");
        let cache = FsBuildCache::new(dir.path().join("cache")).unwrap();
        let checkout = dir.path().join("checkout");
        std::fs::create_dir_all(checkout.join(".next/cache")).unwrap();
        std::fs::write(checkout.join(".next/cache/plain"), "plain").unwrap();
        let made =
            std::process::Command::new("mkfifo").arg(checkout.join(".next/cache/pipe")).status().unwrap();
        assert!(made.success());
        cache.keep(&checkout, ".next/cache").unwrap();
        assert!(dir.path().join("cache/kept/.next/cache/plain").is_file());
        assert!(std::fs::symlink_metadata(dir.path().join("cache/kept/.next/cache/pipe")).is_err());
    }
}
