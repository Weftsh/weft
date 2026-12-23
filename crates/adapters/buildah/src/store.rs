//! Where buildah keeps what Weft's builds make: a store for each project's production and one for its previews, in the
//! agent's data folder, so a build reads and changes only what builds like it left. Its layers are there, the
//! images it may name, and the folders its steps mount as caches (`RUN --mount=type=cache`), which buildah keeps in
//! `TMPDIR` by their target alone: with one store for the server, any branch's Dockerfile wrote the `npm` cache the
//! next production build of every project read.
//!
//! And a store for each image builds start from, by the name a Dockerfile gives it (`bases`), which they read and never
//! write. A store reads only those its own builds named, as buildah takes a short name (`node:22`) for whichever image it
//! has whose name ends in it, before it asks a registry. Which they are is kept with the store, and passed to buildah
//! whatever the next Dockerfile says: the layers made on an image are of no use to buildah without it, and it stops at
//! them.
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

/// The folder of the stores of images builds start from: no project's, whose names all hold a dot.
const BASES: &str = "base";

/// What a folder set aside to be removed is called, with a number: no store's name, as a project's all hold a dot.
const ASIDE: &str = "removed-";

/// How long a project's store, or a base image's, is kept with no build on it: as long as a Node release nothing uses.
pub(crate) const UNUSED_FOR: Duration = Duration::from_secs(30 * 86_400);

/// Every store of this agent's.
#[derive(Debug, Clone)]
pub(crate) struct Stores(PathBuf);

/// One store.
#[derive(Debug, Clone)]
pub(crate) struct Store {
    dir: PathBuf,
    /// Where the stores of the images builds start from are.
    bases: PathBuf,
}

/// A store's lock, held until this is dropped.
#[derive(Debug)]
pub(crate) struct Held(File);

impl Stores {
    /// In the agent's data folder.
    pub(crate) fn new(data: &Path) -> Self {
        Self(data.join("image-builds"))
    }

    /// The store of the image a Dockerfile calls `image`, a name as `bases` finds them, made when there is none.
    pub(crate) fn base(&self, image: &str) -> std::io::Result<Store> {
        let store = self.at(self.0.join(BASES).join(folder_of(image)));
        store.make()?;
        Ok(store)
    }

    /// The store of every image builds started from.
    pub(crate) fn bases(&self) -> Vec<Store> {
        folders(&self.0.join(BASES)).into_iter().map(|dir| self.at(dir)).collect()
    }

    /// The store named `folder` (`ImageCache::folder`), made when there is none.
    pub(crate) fn of(&self, folder: &str) -> std::io::Result<Store> {
        let store = self.at(self.0.join(folder));
        store.make()?;
        Ok(store)
    }

    /// Every store builds have made but the base images'.
    pub(crate) fn all(&self) -> Vec<Store> {
        let mut stores = folders(&self.0);
        stores.retain(|dir| !dir.ends_with(BASES) && !is_aside(dir));
        stores.into_iter().map(|dir| self.at(dir)).collect()
    }

    /// Whether any project's store reads the images in `base`, which is had `_alone`: looked at sooner, a build could note
    /// that it does between the look and what is done on its word (`specs/tla/ImageStores.tla`).
    pub(crate) fn read(&self, base: &Store, _alone: &Held) -> bool {
        self.all().iter().any(|store| store.reads(base))
    }

    /// Takes the store folder `dir` to where no build looks for it, and says where: what is removed goes from there.
    /// Removed in its place and cut short (the agent stopped, the server restarted), what was left would pass for a
    /// whole one.
    pub(crate) fn set_aside(&self, dir: &Path) -> std::io::Result<PathBuf> {
        let mut names = (0_u32..).map(|number| self.0.join(format!("{ASIDE}{number}")));
        let moved = names.find_map(|aside| match std::fs::rename(dir, &aside) {
            Ok(()) => Some(Ok(aside)),
            // Another is still there by that name.
            Err(_) if aside.symlink_metadata().is_ok() => None,
            Err(error) => Some(Err(error)),
        });
        moved.unwrap_or_else(|| Err(std::io::ErrorKind::AlreadyExists.into()))
    }

    /// What was set aside and is still there: its removal was cut short.
    pub(crate) fn left_aside(&self) -> Vec<PathBuf> {
        folders(&self.0).into_iter().filter(|dir| is_aside(dir)).collect()
    }

    fn at(&self, dir: PathBuf) -> Store {
        Store { dir, bases: self.0.join(BASES) }
    }
}

/// What the store of the base image `image` is called: its name, with what is more than a letter to a path, or to the
/// lists of paths buildah and the kernel are handed, in characters no image's name holds, so that no two images share
/// one. The dots too: `<folder>.lock` is no image's.
fn folder_of(image: &str) -> String {
    let plain = |c: char| match c {
        '/' => '+',
        ':' => '=',
        '.' => '~',
        c => c,
    };
    image.chars().map(plain).collect()
}

fn is_aside(dir: &Path) -> bool {
    dir.file_name().is_some_and(|name| name.to_string_lossy().starts_with(ASIDE))
}

/// The folders in `dir`, in the order of their names.
fn folders(dir: &Path) -> Vec<PathBuf> {
    let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
    let mut folders: Vec<PathBuf> = entries
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .map(|entry| entry.path())
        .collect();
    folders.sort();
    folders
}

impl Store {
    fn make(&self) -> std::io::Result<()> {
        folder(&self.dir)?;
        self.folders().iter().try_for_each(|dir| folder(dir))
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

    /// The folders of it that buildah works in; what Weft notes of it, beside them, is none of buildah's.
    pub(crate) fn folders(&self) -> [PathBuf; 3] {
        [self.root(), self.run(), self.tmp()]
    }

    /// The `TMPDIR` of the programs that use it, with the cache mounts in it.
    pub(crate) fn tmp(&self) -> PathBuf {
        self.dir.join("tmp")
    }

    /// The file a base image's store has once its image was pulled into it.
    pub(crate) fn pulled(&self) -> PathBuf {
        self.dir.join("pulled")
    }

    /// Has it read the images in `base`, one of the base images' stores, from now on. The build that notes it is `_building`
    /// on that one still: let go of first, a prune could find nobody who reads it, and remove it
    /// (`specs/tla/ImageStores.tla`).
    pub(crate) fn starts_from(&self, base: &Store, _building: &Held) -> std::io::Result<()> {
        folder(&self.dir.join("bases"))?;
        std::fs::write(self.named(base), "")
    }

    /// The base images' stores its builds have started from, and may have made what it holds from. Not one that is gone:
    /// buildah does nothing at all where a store it is told of is not there.
    pub(crate) fn bases(&self) -> Vec<Store> {
        let names = std::fs::read_dir(self.dir.join("bases")).into_iter().flatten().flatten();
        let mut dirs: Vec<PathBuf> = names.map(|name| self.bases.join(name.file_name())).collect();
        dirs.retain(|dir| dir.is_dir());
        dirs.sort();
        dirs.into_iter().map(|dir| Self { dir, bases: self.bases.clone() }).collect()
    }

    /// Whether it reads the images in `base`; so too where that cannot be told.
    fn reads(&self, base: &Store) -> bool {
        self.named(base).try_exists().unwrap_or(true)
    }

    /// Has it no longer read the images in `base`: nothing it holds is made from them.
    pub(crate) fn leaves(&self, base: &Store, _alone: &Held) {
        let _ = std::fs::remove_file(self.named(base));
    }

    /// The file that says it reads the images in `base`.
    fn named(&self, base: &Store) -> PathBuf {
        self.dir.join("bases").join(base.dir.file_name().unwrap_or_default())
    }

    /// What tells buildah to use it, before its command.
    pub(crate) fn args(&self) -> Vec<OsString> {
        let mut args: Vec<OsString> =
            vec!["--root".into(), self.root().into(), "--runroot".into(), self.run().into()];
        for base in self.bases() {
            let mut option = OsString::from("additionalimagestore=");
            option.push(base.root());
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
        let entries = std::fs::read_dir(self.tmp()).into_iter().flatten().flatten();
        entries
            .filter(|entry| !entry.file_name().to_string_lossy().starts_with("buildah-cache"))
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
        let base = stores.base("node:22").unwrap();
        drop(stores.of("prj_a.production").unwrap().building().unwrap());
        let all: Vec<PathBuf> = stores.all().into_iter().map(|store| store.dir).collect();
        assert_eq!(all, [data.path().join("image-builds/prj_a.production")]);
        let bases: Vec<PathBuf> = stores.bases().into_iter().map(|store| store.dir).collect();
        assert_eq!(bases, [base.dir]);
    }

    /// Nor is any the lock of another, which would hold up every build from that one.
    #[test]
    fn keeps_every_base_image_apart_from_the_others() {
        let data = TempDir::new("buildah-stores");
        let stores = Stores::new(data.path());
        let names =
            ["node:22", "node/22", "node.22", "node_22", "node:22.lock", "a.b/node:22", "a/b/node@sha256:22"];
        for name in names {
            let base = stores.base(name).unwrap();
            assert!(!base.pulled().exists(), "{name} is another's");
            std::fs::write(base.pulled(), "").unwrap();
            drop(base.building().unwrap());
        }
        assert_eq!(stores.bases().len(), names.len());
    }

    #[test]
    fn reads_the_base_images_its_own_builds_started_from_alone() {
        let data = TempDir::new("buildah-stores");
        let stores = Stores::new(data.path());
        let (shop, other) = (stores.of("prj_a.production").unwrap(), stores.of("prj_a.previews").unwrap());
        let node = stores.base("node:22").unwrap();
        let another = stores.base("x.example/node:22").unwrap();
        shop.starts_from(&node, &node.building().unwrap()).unwrap();
        other.starts_from(&another, &another.building().unwrap()).unwrap();
        let alone = node.alone().unwrap();
        assert!(stores.read(&node, &alone));
        let option = format!("additionalimagestore={}", node.root().display());
        assert_eq!(shop.args().get(4..), Some(&["--storage-opt".into(), option.into()][..]));
        shop.leaves(&node, &shop.alone().unwrap());
        assert!(!stores.read(&node, &alone), "the other reads another");
        assert_eq!((shop.args().len(), other.args().len()), (4, 6));
        std::fs::remove_dir_all(data.path().join("image-builds/base")).unwrap();
        assert_eq!(other.args().len(), 4, "gone, and builds that need none go on");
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
    }
}
