//! What the runtime service gives a container of the agent's folders (decision 0132): only a build,
//! `<data>/builds/<project>/<revision>`, and folders of `<data>/toolchains`, each reached with no link on the way
//! (`openat2` with `RESOLVE_NO_SYMLINKS`) and the agent's user's own; and each bind-mounted, as it was found, into the
//! service's own folder before runc is told of it. The agent may change its own folders as it likes after the check:
//! it cannot change which folder a container is given, since that is a mount only root can move.
//!
//! A process id names files and folders of the service's (bundles, records, images), so it is checked first, always.

use std::os::fd::OwnedFd;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Component, Path, PathBuf};

use rustix::fs::{CWD, Mode, OFlags, ResolveFlags};
use rustix::mount::{MoveMountFlags, OpenTreeFlags, UnmountFlags};

use crate::service_wire::Spec;
use crate::sources::Sources;

/// The longest process id the service takes.
const LONGEST_ID: usize = 200;

/// Whom the service answers, and the folders of theirs it may give a container.
#[derive(Debug, Clone)]
pub(crate) struct Allowed {
    /// The agent's data folder (`/var/lib/weft`).
    pub(crate) data: PathBuf,
    /// The agent's user: the only one who may ask, and the owner of every folder a container is given.
    pub(crate) uid: u32,
}

/// Where the folders the service checked are mounted, one folder per process: `<pins>/<id>/build` and
/// `<pins>/<id>/toolchain-<n>`.
#[derive(Debug)]
pub(crate) struct Pins {
    pub(crate) dir: PathBuf,
}

/// That `id` is a process id as the agent makes them (`<project>.<revision>.<service>`): letters, digits, `.`, `_`
/// and `-`, starting with a letter or a digit, and never `..`, so that it names nothing outside the service's folders.
pub(crate) fn process_id(id: &str) -> Result<(), String> {
    let fits = !id.is_empty()
        && id.len() <= LONGEST_ID
        && id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        && id.starts_with(|c: char| c.is_ascii_alphanumeric())
        && !id.contains("..");
    if fits { Ok(()) } else { Err(format!("`{}` is not a process id", id.escape_debug())) }
}

impl Allowed {
    /// Checks what `spec` names of the agent's folders, and opens each as it is now.
    pub(crate) fn open(&self, spec: &Spec) -> Result<(OwnedFd, Vec<OwnedFd>), String> {
        process_id(&spec.id)?;
        let build = self.folder(&spec.build, "builds", Some(2))?;
        if !spec.dir.starts_with(&spec.build) || !plain(&spec.dir) {
            return Err(format!("{} is not a folder of its build", spec.dir.display()));
        }
        let toolchain = spec
            .toolchain
            .iter()
            .map(|folder| self.folder(folder, "toolchains", None))
            .collect::<Result<_, _>>()?;
        Ok((build, toolchain))
    }

    /// `path`, a folder of `<data>/<under>` (exactly `depth` below it when given), opened with no link on the way,
    /// once it is the agent's user's.
    fn folder(&self, path: &Path, under: &str, depth: Option<usize>) -> Result<OwnedFd, String> {
        let shown = path.display();
        let root = self.data.join(under);
        let fits = path.strip_prefix(&root).is_ok_and(|below| {
            let parts = below.components().count();
            plain(below) && parts > 0 && depth.is_none_or(|depth| parts == depth)
        });
        if !fits {
            return Err(format!("{shown} is not a folder of {}", root.display()));
        }
        let resolve = ResolveFlags::NO_SYMLINKS | ResolveFlags::NO_MAGICLINKS;
        let flags = OFlags::PATH | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        let opened = rustix::fs::openat2(CWD, path, flags, Mode::empty(), resolve)
            .map_err(|e| format!("cannot open {shown} with no link on the way: {e}"))?;
        let owner = rustix::fs::fstat(&opened).map_err(|e| format!("cannot read {shown}: {e}"))?.st_uid;
        if owner != self.uid {
            return Err(format!("{shown} is not the agent's user's"));
        }
        Ok(opened)
    }
}

/// Whether every part of `path` is a name: no `.` or `..` to lead it elsewhere.
fn plain(path: &Path) -> bool {
    path.components().all(|part| matches!(part, Component::Normal(_) | Component::RootDir))
}

impl Pins {
    /// Mounts the folders `opened` holds (a build, then its toolchain) under `id`'s own folder, in place of any it
    /// had, and answers where they now are.
    pub(crate) fn mount(&self, id: &str, opened: (OwnedFd, Vec<OwnedFd>)) -> Result<Sources, String> {
        process_id(id)?;
        self.unmount(id);
        let own = self.dir.join(id);
        let mut folders = std::fs::DirBuilder::new();
        folders.recursive(true).mode(0o700);
        folders.create(&own).map_err(|e| format!("cannot make {}: {e}", own.display()))?;
        let (build, toolchain) = opened;
        let placed = place(&own.join("build"), &build).and_then(|build| {
            let toolchain = toolchain
                .iter()
                .enumerate()
                .map(|(n, folder)| place(&own.join(format!("toolchain-{n}")), folder))
                .collect::<Result<_, _>>()?;
            Ok(Sources { build, toolchain })
        });
        if placed.is_err() {
            self.unmount(id);
        }
        placed
    }

    /// Takes away whatever is mounted for `id`, and its folder.
    pub(crate) fn unmount(&self, id: &str) {
        if process_id(id).is_err() {
            return;
        }
        let own = self.dir.join(id);
        for entry in std::fs::read_dir(&own).into_iter().flatten().flatten() {
            let _ = rustix::mount::unmount(entry.path(), UnmountFlags::DETACH);
            drop(std::fs::remove_dir(entry.path()));
        }
        drop(std::fs::remove_dir(&own));
    }

    /// The processes something is mounted for.
    pub(crate) fn held(&self) -> Vec<String> {
        let entries = std::fs::read_dir(&self.dir).into_iter().flatten().flatten();
        entries
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter(|id| process_id(id).is_ok())
            .collect()
    }
}

/// Mounts the folder `opened` holds, as it is, at `at`.
fn place(at: &Path, opened: &OwnedFd) -> Result<PathBuf, String> {
    let shown = at.display();
    std::fs::DirBuilder::new().mode(0o700).create(at).map_err(|e| format!("cannot make {shown}: {e}"))?;
    let flags =
        OpenTreeFlags::OPEN_TREE_CLONE | OpenTreeFlags::OPEN_TREE_CLOEXEC | OpenTreeFlags::AT_EMPTY_PATH;
    let tree = rustix::mount::open_tree(opened, "", flags)
        .map_err(|e| format!("cannot copy a folder to mount: {e}"))?;
    rustix::mount::move_mount(&tree, "", CWD, at, MoveMountFlags::MOVE_MOUNT_F_EMPTY_PATH)
        .map_err(|e| format!("cannot mount a folder at {shown}: {e}"))?;
    Ok(at.to_path_buf())
}
