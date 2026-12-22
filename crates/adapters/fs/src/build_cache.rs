//! `BuildCache` on local disk (decision 0079): one folder per project and kind of build, holding `home`, every
//! command's home, and `kept`, the framework caches kept as they were left, at the paths they have in a checkout.
//!
//! Nothing is followed through a link: each folder is opened from the one above it (`weft_folders`), and a link inside
//! a cache is copied as the link. What is put back is owned as the checkout is, so a build run as another user
//! (`nobody`, where the agent is root) can write to it. Files other than plain files, folders and links (a pipe, a
//! socket) are left out.
//!
//! What is put in the place of something kept is made whole beside the cache's folder first, and what goes is taken out
//! of the way before it is removed: an agent stopped at any moment leaves a cache as it was, a whole new one or none,
//! never half of one that the next build would start from. What it left beside starts with a dot, and goes as the next
//! agent starts.

use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use weft_folders::{Folder, Kind, Next, Owner, remove};
use weft_ports::{BuildCache, BuildCacheError};

#[derive(Debug, Clone)]
pub struct FsBuildCache {
    root: PathBuf,
    disk: Disk,
}

/// What copies and removes a folder: `weft_folders`, but where a test has either cut short.
#[derive(Debug, Clone, Copy)]
struct Disk {
    copies: fn(&Path, &Path, Owner) -> std::io::Result<()>,
    removes: fn(&Path) -> std::io::Result<()>,
}

const DISK: Disk = Disk { copies: weft_folders::copy, removes: remove };

impl FsBuildCache {
    /// The cache in `root`, made if it is not there.
    pub fn new(root: impl Into<PathBuf>) -> std::io::Result<Self> {
        let cache = Self { root: root.into(), disk: DISK };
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
        self.replace("", |above, incoming| {
            ["home", "kept"]
                .iter()
                .try_for_each(|part| above.make(&format!("{incoming}/{part}"), None).map(drop))
        })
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
        let beside = self.root.parent().unwrap_or(&self.root);
        self.replace("", |_, incoming| (self.disk.copies)(&other.root, &beside.join(incoming), Owner::Caller))
    }

    /// Puts the folder that `make` makes, by the name it is given in the folder this cache's is in, where `path` is in
    /// this cache, or in the whole one's place for an empty path.
    fn replace(
        &self,
        path: &str,
        make: impl FnOnce(&Folder, &str) -> std::io::Result<()>,
    ) -> std::io::Result<()> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let (Some(beside), Some(name)) = (self.root.parent(), self.root.file_name().and_then(|n| n.to_str()))
        else {
            return Err(std::io::ErrorKind::InvalidInput.into());
        };
        let above = Folder::open(beside)?;
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let [incoming, outgoing] = ["incoming", "outgoing"].map(|what| format!(".{name}.{what}-{n}"));
        [&incoming, &outgoing].iter().try_for_each(|left| above.remove(left))?;
        let place = if path.is_empty() { name.to_owned() } else { format!("{name}/{path}") };
        let put = make(&above, &incoming).and_then(|()| above.make(over(&place), None)).and_then(|_| {
            match above.rename(&place, &outgoing) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
                _ => above.rename(&incoming, &place),
            }
        });
        if put.is_err() {
            let _ = above.remove(&incoming);
        }
        put.and((self.disk.removes)(&beside.join(outgoing)))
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
        let name = path.rsplit('/').next().unwrap_or(path);
        let put_back = into.make(over(path), Some(owner)).and_then(|into| {
            into.remove(name)?;
            kept.copy_to(&into, name, Owner::Given(owner.0, owner.1))
        });
        put_back.map(|()| true).map_err(|e| io(&e))
    }

    fn keep(&self, checkout: &Path, path: &str) -> Result<(), BuildCacheError> {
        let Ok(left) = unlinked(checkout, path)?.folder(path) else { return Ok(()) };
        self.replace(&format!("kept/{path}"), |above, incoming| left.copy_to(above, incoming, Owner::Caller))
            .map_err(|e| io(&e))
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

/// The folder `path` is in, empty for the top.
fn over(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(above, _)| above)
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

    /// The agent killed as it removes the folder `path`, its first half gone.
    fn killed_as_it_removes(path: &Path) -> std::io::Result<()> {
        let Ok(there) = std::fs::read_dir(path) else { return Ok(()) };
        let mut there: Vec<PathBuf> = there.map(|entry| entry.unwrap().path()).collect();
        there.sort();
        there.iter().take(there.len().div_ceil(2)).for_each(|half| remove(half).unwrap());
        if there.is_empty() { Ok(()) } else { panic!("killed") }
    }

    /// The agent killed as it copies: the first of what is in `from` is in `to`.
    fn killed_as_it_copies(from: &Path, to: &Path, owner: Owner) -> std::io::Result<()> {
        std::fs::create_dir(to)?;
        weft_folders::copy(&from.join("home"), &to.join("home"), owner)?;
        panic!("killed")
    }

    /// `cache` as the next agent opens it, this one killed as it makes `change`. What is left beside it is hidden, as
    /// what that agent removes first is (`archive::clear_unfinished`).
    fn after(cache: &FsBuildCache, disk: Disk, change: impl FnOnce(&FsBuildCache)) -> FsBuildCache {
        let killed = FsBuildCache { disk, ..cache.clone() };
        let cut = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| change(&killed)));
        assert!(cut.is_err(), "it ran to its end");
        let beside = std::fs::read_dir(cache.root().parent().unwrap()).unwrap();
        let left =
            beside.filter(|left| left.as_ref().unwrap().file_name().to_string_lossy().starts_with('.'));
        assert_eq!(left.count(), 1, "half of something, and nowhere else");
        FsBuildCache::new(cache.root()).unwrap()
    }

    /// A cache in `dir` with `text` as what its last build kept of either part.
    fn holding(dir: &Path, text: &str) -> FsBuildCache {
        let cache = FsBuildCache::new(dir.join("cache")).unwrap();
        std::fs::write(cache.home().join("packages"), text).unwrap();
        let checkout = dir.join(format!("checkout-{text}"));
        std::fs::create_dir_all(checkout.join(".next/cache")).unwrap();
        for part in ["a", "b"] {
            std::fs::write(checkout.join(".next/cache").join(part), text).unwrap();
        }
        cache.keep(&checkout, ".next/cache").unwrap();
        cache
    }

    /// What of `cache` a build starts from: its home's, and both halves of its framework's.
    fn starts_from(cache: &FsBuildCache) -> [Option<String>; 3] {
        ["home/packages", "kept/.next/cache/a", "kept/.next/cache/b"]
            .map(|path| std::fs::read_to_string(cache.root().join(path)).ok())
    }

    const REMOVING: Disk = Disk { removes: killed_as_it_removes, ..DISK };
    const COPYING: Disk = Disk { copies: killed_as_it_copies, ..DISK };

    /// Half a cache holds something, so the next build would start from it and say that it is what the last one kept.
    #[test]
    fn an_agent_killed_as_it_drops_a_cache_leaves_none_of_it() {
        let dir = weft_testkit::TempDir::new("fs-build-cache-drop-cut");
        let cache = after(&holding(dir.path(), "kept"), REMOVING, |cache| cache.clear().unwrap());
        assert!(!cache.holds_anything(), "{:?}", starts_from(&cache));
    }

    #[test]
    fn an_agent_killed_as_it_copies_a_cache_leaves_none_of_the_copy() {
        let dir = weft_testkit::TempDir::new("fs-build-cache-copy-cut");
        let production = holding(dir.path(), "productions");
        let previews = FsBuildCache::new(dir.path().join("previews")).unwrap();
        let previews = after(&previews, COPYING, |previews| previews.copy_from(&production).unwrap());
        assert!(!previews.holds_anything(), "{:?}", starts_from(&previews));
        previews.copy_from(&production).unwrap();
        assert_eq!(starts_from(&previews), starts_from(&production), "the next one is whole");
    }

    #[test]
    fn an_agent_killed_as_it_keeps_a_frameworks_cache_leaves_a_whole_one() {
        let dir = weft_testkit::TempDir::new("fs-build-cache-keep-cut");
        let cache = holding(dir.path(), "old");
        let checkout = dir.path().join("checkout-new");
        std::fs::create_dir_all(checkout.join(".next/cache")).unwrap();
        for part in ["a", "b"] {
            std::fs::write(checkout.join(".next/cache").join(part), "new").unwrap();
        }
        let cache = after(&cache, REMOVING, |cache| cache.keep(&checkout, ".next/cache").unwrap());
        assert_eq!(starts_from(&cache), ["old", "new", "new"].map(|text| Some(text.to_owned())));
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
