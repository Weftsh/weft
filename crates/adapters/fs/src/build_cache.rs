//! `BuildCache` on local disk (decision 0079): one folder per project and kind of build, holding `home`, every
//! command's home, and `kept`, the framework caches kept as they were left, at the paths they have in a checkout.
//!
//! Nothing is followed through a link: each folder on the way from the checkout down is looked at first, and a
//! link inside a cache is copied as the link. What is put back is owned as the checkout is, so a build run as
//! another user (`nobody`, where the agent is root) can write to it. Files other than plain files, folders and
//! links (a pipe, a socket) are left out.

use std::io::ErrorKind;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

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
        size(&self.root)
    }

    /// Holds a copy of what `other` holds, in place of its own: a preview's cache started from production's.
    pub fn copy_from(&self, other: &Self) -> std::io::Result<()> {
        remove(&self.root)?;
        copy(&other.root, &self.root, None)
    }
}

fn size(path: &Path) -> std::io::Result<u64> {
    let meta = std::fs::symlink_metadata(path)?;
    if !meta.is_dir() {
        return Ok(meta.len());
    }
    std::fs::read_dir(path)?.try_fold(0, |total, item| Ok(total + size(&item?.path())?))
}

impl BuildCache for FsBuildCache {
    fn home(&self) -> PathBuf {
        self.root.join("home")
    }

    fn restore(&self, checkout: &Path, path: &str) -> Result<bool, BuildCacheError> {
        let target = walk(checkout, path)?;
        let kept = self.root.join("kept").join(path);
        if !std::fs::symlink_metadata(&kept).is_ok_and(|meta| meta.is_dir()) {
            return Ok(false);
        }
        let owner = std::fs::metadata(checkout).map(|meta| (meta.uid(), meta.gid())).map_err(|e| io(&e))?;
        remove(&target).map_err(|e| io(&e))?;
        make_folders(checkout, path, owner).map_err(|e| io(&e))?;
        copy(&kept, &target, Some(owner)).map_err(|e| io(&e))?;
        Ok(true)
    }

    fn keep(&self, checkout: &Path, path: &str) -> Result<(), BuildCacheError> {
        let target = walk(checkout, path)?;
        if !std::fs::symlink_metadata(&target).is_ok_and(|meta| meta.is_dir()) {
            return Ok(());
        }
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let kept = self.root.join("kept").join(path);
        let parent = kept.parent().ok_or_else(|| BuildCacheError::Path(path.to_owned()))?;
        std::fs::create_dir_all(parent).map_err(|e| io(&e))?;
        let incoming = parent.join(format!(".incoming-{}", NEXT.fetch_add(1, Ordering::Relaxed)));
        remove(&incoming).map_err(|e| io(&e))?;
        let copied = copy(&target, &incoming, None)
            .and_then(|()| remove(&kept))
            .and_then(|()| std::fs::rename(&incoming, &kept));
        if let Err(error) = copied {
            let _ = remove(&incoming);
            return Err(io(&error));
        }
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

/// Makes the folders on the way to `path`'s parent that are missing, owned as the checkout is. `walk` found none
/// of them to be a link.
fn make_folders(checkout: &Path, path: &str, owner: (u32, u32)) -> std::io::Result<()> {
    let mut at = checkout.to_path_buf();
    let parts: Vec<&str> = path.split('/').collect();
    for part in parts.iter().take(parts.len().saturating_sub(1)) {
        at.push(part);
        match std::fs::create_dir(&at) {
            Ok(()) => std::os::unix::fs::lchown(&at, Some(owner.0), Some(owner.1))?,
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

/// Copies the folder `from` to `to`, which must not exist: links as links, plain files and folders as they are,
/// nothing else. Each entry made is given to `owner` when there is one.
fn copy(from: &Path, to: &Path, owner: Option<(u32, u32)>) -> std::io::Result<()> {
    std::fs::create_dir(to)?;
    give(to, owner)?;
    for item in std::fs::read_dir(from)? {
        let item = item?;
        let (source, made) = (item.path(), to.join(item.file_name()));
        let kind = item.file_type()?;
        if kind.is_symlink() {
            std::os::unix::fs::symlink(std::fs::read_link(&source)?, &made)?;
        } else if kind.is_dir() {
            copy(&source, &made, owner)?;
            continue;
        } else if kind.is_file() {
            std::fs::copy(&source, &made)?;
        } else {
            continue;
        }
        give(&made, owner)?;
    }
    Ok(())
}

fn give(path: &Path, owner: Option<(u32, u32)>) -> std::io::Result<()> {
    owner.map_or(Ok(()), |(uid, gid)| std::os::unix::fs::lchown(path, Some(uid), Some(gid)))
}

/// Removes what is at `path`, a folder with all it holds or anything else; nothing when nothing is there.
fn remove(path: &Path) -> std::io::Result<()> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => std::fs::remove_dir_all(path),
        Ok(_) => std::fs::remove_file(path),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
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
