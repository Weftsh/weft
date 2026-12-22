//! Where buildah keeps what Weft's builds make: a store for each project's production and one for its previews, in the
//! agent's data folder, so a build reads and changes only what builds like it left. Its layers are there, the
//! images it may name, and the folders its steps mount as caches (`RUN --mount=type=cache`), which buildah keeps in
//! `TMPDIR` by their target alone: with one store for the server, any branch's Dockerfile wrote the `npm` cache the
//! next production build of every project read. One more store holds the images builds start from, which every one of
//! them reads and none writes (`bases`).
//!
//! Each has a lock beside it: shared by the builds under way on it, and had alone by what prunes or removes it, which
//! never waits. In the data folder, where only the agent's user may open anything: in `/tmp`, any user of the server
//! could hold it.

use std::ffi::OsString;
use std::fs::{DirBuilder, File};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use rustix::fs::{FlockOperation, flock};

/// The folder of the store of images builds start from: no project's, whose names all hold a dot.
const BASE: &str = "base";

/// What a folder set aside to be removed is called, with a number: no store's name, as a project's all hold a dot.
const ASIDE: &str = "removed-";

/// How long a project's store is kept with no build on it: as long as a Node release nothing uses.
pub(crate) const UNUSED_FOR: Duration = Duration::from_secs(30 * 86_400);

/// Every store of this agent's.
#[derive(Debug, Clone)]
pub(crate) struct Stores(PathBuf);

/// One store.
#[derive(Debug, Clone)]
pub(crate) struct Store {
    dir: PathBuf,
    /// The store of images it may start from beside its own.
    base: Option<PathBuf>,
}

/// A store's lock, held until this is dropped.
#[derive(Debug)]
pub(crate) struct Held(File);

impl Stores {
    /// In the agent's data folder.
    pub(crate) fn new(data: &Path) -> Self {
        Self(data.join("image-builds"))
    }

    /// The store of images builds start from, whether or not there is one yet.
    pub(crate) fn base_images(&self) -> Store {
        Store { dir: self.0.join(BASE), base: None }
    }

    /// The store of images builds start from, made when there is none.
    pub(crate) fn base(&self) -> std::io::Result<Store> {
        let store = self.base_images();
        store.make()?;
        Ok(store)
    }

    /// The store named `folder` (`ImageCache::folder`), made when there is none.
    pub(crate) fn of(&self, folder: &str) -> std::io::Result<Store> {
        let store = self.named(folder);
        store.make()?;
        Ok(store)
    }

    /// Every store builds have made but the base images'.
    pub(crate) fn all(&self) -> Vec<Store> {
        let stores = self.folders().filter(|name| name != BASE && !name.starts_with(ASIDE));
        stores.map(|name| self.named(&name)).collect()
    }

    fn folders(&self) -> impl Iterator<Item = String> {
        let entries = std::fs::read_dir(&self.0).into_iter().flatten().flatten();
        entries
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
            .filter_map(|entry| entry.file_name().into_string().ok())
    }

    /// Takes `path`, a store or a folder in one, to where no build looks for it, and says where: what is removed goes
    /// from there. Removed in its place and cut short (the agent stopped, the server restarted), what was left would
    /// pass for a whole one, and no build works in a store that says it has layers it lacks.
    pub(crate) fn set_aside(&self, path: &Path) -> std::io::Result<PathBuf> {
        let mut names = (0_u32..).map(|number| self.0.join(format!("{ASIDE}{number}")));
        let moved = names.find_map(|aside| match std::fs::rename(path, &aside) {
            Ok(()) => Some(Ok(aside)),
            // Another is still there by that name.
            Err(_) if aside.symlink_metadata().is_ok() => None,
            Err(error) => Some(Err(error)),
        });
        moved.unwrap_or_else(|| Err(std::io::ErrorKind::AlreadyExists.into()))
    }

    /// What was set aside and is still there: its removal was cut short.
    pub(crate) fn left_aside(&self) -> Vec<PathBuf> {
        self.folders().filter(|name| name.starts_with(ASIDE)).map(|name| self.0.join(name)).collect()
    }

    fn named(&self, folder: &str) -> Store {
        Store { dir: self.0.join(folder), base: Some(self.0.join(BASE)) }
    }
}

impl Store {
    fn make(&self) -> std::io::Result<()> {
        folder(&self.dir)?;
        let pulled = self.base.is_none().then(|| self.pulled());
        [self.root(), self.run(), self.tmp()].iter().chain(&pulled).try_for_each(|dir| folder(dir))
    }

    pub(crate) fn dir(&self) -> &Path {
        &self.dir
    }

    /// Where buildah keeps its images and layers.
    pub(crate) fn root(&self) -> PathBuf {
        self.dir.join("store")
    }

    fn run(&self) -> PathBuf {
        self.dir.join("run")
    }

    /// The `TMPDIR` of the programs that use it, with the cache mounts in it.
    pub(crate) fn tmp(&self) -> PathBuf {
        self.dir.join("tmp")
    }

    /// A file for each image that was pulled into it (`base_images::Mark`).
    pub(crate) fn pulled(&self) -> PathBuf {
        self.dir.join("pulled")
    }

    /// What tells buildah to use it, before its command.
    pub(crate) fn args(&self) -> Vec<OsString> {
        let mut args: Vec<OsString> =
            vec!["--root".into(), self.root().into(), "--runroot".into(), self.run().into()];
        if let Some(base) = &self.base {
            let mut option = OsString::from("additionalimagestore=");
            option.push(base.join("store"));
            args.extend(["--storage-opt".into(), option]);
        }
        args
    }

    fn lock(&self, how: FlockOperation) -> std::io::Result<Held> {
        let file = File::options().create(true).truncate(false).write(true).open(self.beside("lock"))?;
        flock(&file, how)?;
        Ok(Held(file))
    }

    /// Kept from being pruned or removed while this is held, and marked as used now and not pruned since.
    pub(crate) fn building(&self) -> std::io::Result<Held> {
        let held = self.lock(FlockOperation::LockShared)?;
        held.0.set_modified(SystemTime::now())?;
        std::fs::write(self.beside("unpruned"), "")?;
        // A store removed as unused between being made and being locked.
        self.make()?;
        Ok(held)
    }

    /// Had alone; none while a build uses it, of this agent or another.
    pub(crate) fn alone(&self) -> Option<Held> {
        self.lock(FlockOperation::NonBlockingLockExclusive).ok()
    }

    /// Whether a build has used it since it was last pruned.
    pub(crate) fn unpruned(&self) -> bool {
        self.beside("unpruned").exists()
    }

    pub(crate) fn pruned(&self, _alone: &Held) {
        let _ = std::fs::remove_file(self.beside("unpruned"));
    }

    /// How long ago a build last used it.
    pub(crate) fn unused_for(&self) -> Option<Duration> {
        std::fs::metadata(self.beside("lock")).ok()?.modified().ok()?.elapsed().ok()
    }

    /// What builds stopped under way left in its `TMPDIR`: all but the cache mounts.
    pub(crate) fn left_in_tmp(&self) -> Vec<PathBuf> {
        self.in_tmp(false)
    }

    /// The folders its builds' steps mounted as caches (`RUN --mount=type=cache`).
    pub(crate) fn cache_mounts(&self) -> Vec<PathBuf> {
        self.in_tmp(true)
    }

    fn in_tmp(&self, cache_mounts: bool) -> Vec<PathBuf> {
        let entries = std::fs::read_dir(self.tmp()).into_iter().flatten().flatten();
        entries
            .filter(|entry| entry.file_name().to_string_lossy().starts_with("buildah-cache") == cache_mounts)
            .map(|entry| entry.path())
            .collect()
    }

    /// The file `what` of this store's beside its folder, where it outlives it.
    fn beside(&self, what: &str) -> PathBuf {
        let mut path = self.dir.clone().into_os_string();
        path.push(format!(".{what}"));
        path.into()
    }
}

/// Makes the folder `dir` and those above it, for the agent's user alone.
fn folder(dir: &Path) -> std::io::Result<()> {
    DirBuilder::new().recursive(true).mode(0o700).create(dir)
}

#[cfg(test)]
mod tests {
    use weft_testkit::TempDir;

    use super::*;

    #[test]
    fn keeps_the_agents_stores_from_everyone_elses_eyes() {
        use std::os::unix::fs::PermissionsExt;
        let data = TempDir::new("buildah-stores");
        let store = Stores::new(data.path()).of("prj_a.previews").unwrap();
        for dir in [data.path().join("image-builds"), store.dir.clone(), store.root(), store.tmp()] {
            let mode = std::fs::metadata(&dir).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o700, "{}", dir.display());
        }
        assert!(store.beside("lock").starts_with(data.path()), "where no other user can hold it");
    }

    #[test]
    fn is_had_alone_only_while_nothing_builds_on_it() {
        let data = TempDir::new("buildah-stores");
        let stores = Stores::new(data.path());
        let store = stores.of("prj_a.production").unwrap();
        let (one, another) = (store.building().unwrap(), store.building().unwrap());
        assert!(store.alone().is_none());
        assert!(stores.of("prj_b.production").unwrap().alone().is_some(), "another project's is not held up");
        drop(one);
        assert!(store.alone().is_none(), "the other build is still under way");
        drop(another);
        let alone = store.alone().unwrap();
        assert!(store.unpruned());
        store.pruned(&alone);
        assert!(!store.unpruned());
    }

    #[test]
    fn names_every_store_but_the_base_images() {
        let data = TempDir::new("buildah-stores");
        let stores = Stores::new(data.path());
        stores.base().unwrap();
        drop(stores.of("prj_a.production").unwrap().building().unwrap());
        let all: Vec<PathBuf> = stores.all().into_iter().map(|store| store.dir).collect();
        assert_eq!(all, [data.path().join("image-builds/prj_a.production")]);
    }

    #[test]
    fn keeps_the_cache_mounts_and_nothing_else_of_what_a_stopped_build_left() {
        let data = TempDir::new("buildah-stores");
        let store = Stores::new(data.path()).of("prj_a.production").unwrap();
        for name in ["buildah-cache-1000", "buildah1234", "container_images_storage99"] {
            std::fs::create_dir(store.tmp().join(name)).unwrap();
        }
        let mut left = store.left_in_tmp();
        left.sort();
        assert_eq!(left, [store.tmp().join("buildah1234"), store.tmp().join("container_images_storage99")]);
        assert_eq!(store.cache_mounts(), [store.tmp().join("buildah-cache-1000")]);
    }
}
