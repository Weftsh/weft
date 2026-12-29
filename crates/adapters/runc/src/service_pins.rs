//! What the runtime service gives a container of the agent's folders (decision 0132): only a build,
//! `<data>/builds/<project>/<revision>`, folders of `<data>/toolchains`, and the file `<data>/calls-hosts` an app that
//! calls its team's others is shown as `/etc/hosts` (decision 0167), each reached with no link on the way (`openat2`
//! with `RESOLVE_NO_SYMLINKS`) and the agent's user's own; and each bind-mounted, as it was found, into the service's
//! own folder before runc is told of it. The agent may change its own files as it likes after the check (it rewrites
//! the hosts file in place, which a container then sees): it cannot change which file a container is given, since
//! that is a mount only root can move.
//!
//! A service of a team's (decision 2051) is given the same way three folders of its own, `<data>/services/<id>`: its
//! image's filesystem, its data and its dumps.
//!
//! A process id names files and folders of the service's (bundles, records, images), so it is checked first, always.

use std::os::fd::OwnedFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Component, Path, PathBuf};

use rustix::fs::{CWD, FileType, Mode, OFlags, ResolveFlags};
use rustix::mount::{MoveMountFlags, OpenTreeFlags, UnmountFlags};
use weft_domain::APP_PORTS;

use crate::service_wire::{Calls, ServiceSpec, Spec};
use crate::sources::{ServiceSources, Sources};

/// The longest process id the service takes.
const LONGEST_ID: usize = 200;

/// The lowest port a service listens on, and an app reaches one on, in its own network: those below are root's, and 80
/// is an app's calls'.
const LOWEST_INSIDE: u16 = 1024;

/// What runc makes in every container, and writes to and reads as root while it does: no folder of the agent's is shown
/// there.
const RUNCS_OWN: [&str; 3] = ["/proc", "/sys", "/dev"];

/// The file in the agent's data folder its apps that call the team's others are shown as `/etc/hosts`.
pub const CALLS_HOSTS: &str = "calls-hosts";

/// What `Allowed::open` found of the agent's: a build, its toolchain's folders, and the hosts file its calls name.
#[derive(Debug)]
pub(crate) struct Opened {
    build: OwnedFd,
    toolchain: Vec<OwnedFd>,
    hosts: Option<OwnedFd>,
}

/// What `Allowed::open_service` found of a service's.
#[derive(Debug)]
pub(crate) struct OpenedService {
    rootfs: OwnedFd,
    data: OwnedFd,
    dumps: OwnedFd,
}

/// Whom the service answers, and the folders of theirs it may give a container.
#[derive(Debug, Clone)]
pub(crate) struct Allowed {
    /// The agent's data folder (`/var/lib/weft`).
    pub(crate) data: PathBuf,
    /// The agent's user: the only one who may ask, and the owner of every folder a container is given.
    pub(crate) uid: u32,
}

/// Where the folders the service checked are mounted, one folder per process: `<pins>/<id>/build` and
/// `<pins>/<id>/toolchain-<n>`, or a service's `rootfs`, `data` and `dumps`.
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
    /// Checks what `spec` names of the agent's folders and files, and opens each as it is now.
    pub(crate) fn open(&self, spec: &Spec) -> Result<Opened, String> {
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
        let hosts = spec.calls.as_ref().map(|calls| self.calls(calls)).transpose()?;
        Ok(Opened { build, toolchain, hosts })
    }

    /// Checks what `spec` names of the agent's folders, and opens each as it is now: each one folder of the service's
    /// own, `<data>/services/<id>`, for a port of Weft's range, which the install closes to all but the server itself.
    pub(crate) fn open_service(&self, spec: &ServiceSpec) -> Result<OpenedService, String> {
        process_id(&spec.id)?;
        given_by_weft(spec.port)?;
        if spec.listens < LOWEST_INSIDE {
            return Err(format!("{} is not a port a service listens on", spec.listens));
        }
        for inside in [&spec.data.inside, &spec.dumps.inside] {
            let runcs = RUNCS_OWN.iter().any(|own| inside.starts_with(own));
            if !inside.is_absolute() || inside == Path::new("/") || dotted(inside) || runcs {
                return Err(format!("{} is not where a service is shown a folder", inside.display()));
            }
        }
        let under = format!("services/{}", spec.id);
        let own = |path: &Path| match dotted(path) {
            true => Err(format!("{} is not named without `.` and `..`", path.display())),
            false => self.folder(path, &under, Some(1)),
        };
        Ok(OpenedService {
            rootfs: own(&spec.rootfs)?,
            data: own(&spec.data.on_server)?,
            dumps: own(&spec.dumps.on_server)?,
        })
    }

    /// An app's calls (decision 0167): a caller port, and one for each of its services (decision 2051), of the range
    /// Weft gives apps, which the install closes to all but the server itself, so that no container is led to anything
    /// else on the server's loopback; and `<data>/calls-hosts`, a file of the agent's user's reached with no link on
    /// the way.
    fn calls(&self, calls: &Calls) -> Result<OwnedFd, String> {
        let path = calls.hosts.as_path();
        let shown = path.display();
        let on_server = calls.services.iter().map(|service| service.on_server);
        for port in std::iter::once(calls.port).chain(on_server) {
            given_by_weft(port)?;
        }
        if let Some(low) = calls.services.iter().find(|service| service.inside < LOWEST_INSIDE) {
            return Err(format!("{} is not a port an app reaches a service on", low.inside));
        }
        if path != self.data.join(CALLS_HOSTS) {
            return Err(format!("{shown} is not {}", self.data.join(CALLS_HOSTS).display()));
        }
        let resolve = ResolveFlags::NO_SYMLINKS | ResolveFlags::NO_MAGICLINKS;
        let flags = OFlags::PATH | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        let opened = rustix::fs::openat2(CWD, path, flags, Mode::empty(), resolve)
            .map_err(|e| format!("cannot open {shown} with no link on the way: {e}"))?;
        let stat = rustix::fs::fstat(&opened).map_err(|e| format!("cannot read {shown}: {e}"))?;
        if FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile {
            return Err(format!("{shown} is not a file"));
        }
        if stat.st_uid != self.uid {
            return Err(format!("{shown} is not the agent's user's"));
        }
        Ok(opened)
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

/// That `port` is one of the range Weft gives apps and services on the server's loopback.
fn given_by_weft(port: u16) -> Result<(), String> {
    if (APP_PORTS.0..=APP_PORTS.1).contains(&port) {
        return Ok(());
    }
    Err(format!("{port} is not a port Weft gives an app"))
}

/// Whether `path` is written with a `.` or a `..`: `Path::components` passes over a `.`.
fn dotted(path: &Path) -> bool {
    path.as_os_str().as_bytes().split(|byte| *byte == b'/').any(|part| matches!(part, b"." | b".."))
}

/// Whether every part of `path` is a name: no `.` or `..` to lead it elsewhere.
fn plain(path: &Path) -> bool {
    path.components().all(|part| matches!(part, Component::Normal(_) | Component::RootDir))
}

impl Pins {
    /// Mounts what `opened` holds (a build, its toolchain, its hosts file) under `id`'s own folder, in place of any it
    /// had, and answers where they now are.
    pub(crate) fn mount(&self, id: &str, opened: Opened) -> Result<Sources, String> {
        let Opened { build, toolchain, hosts } = opened;
        self.afresh(id, |own| {
            let build = place(&own.join("build"), &build)?;
            let toolchain = toolchain
                .iter()
                .enumerate()
                .map(|(n, folder)| place(&own.join(format!("toolchain-{n}")), folder))
                .collect::<Result<_, _>>()?;
            let hosts = hosts.map(|file| place_file(&own.join("hosts"), &file)).transpose()?;
            Ok(Sources { build, toolchain, hosts })
        })
    }

    /// The same for a service's folders.
    pub(crate) fn mount_service(&self, id: &str, opened: &OpenedService) -> Result<ServiceSources, String> {
        self.afresh(id, |own| {
            Ok(ServiceSources {
                rootfs: place(&own.join("rootfs"), &opened.rootfs)?,
                data: place(&own.join("data"), &opened.data)?,
                dumps: place(&own.join("dumps"), &opened.dumps)?,
            })
        })
    }

    /// What `fill` mounts in `id`'s own folder, in place of any it had: all of it or nothing.
    fn afresh<T>(&self, id: &str, fill: impl FnOnce(&Path) -> Result<T, String>) -> Result<T, String> {
        process_id(id)?;
        self.unmount(id);
        let own = self.dir.join(id);
        let mut folders = std::fs::DirBuilder::new();
        folders.recursive(true).mode(0o700);
        folders.create(&own).map_err(|e| format!("cannot make {}: {e}", own.display()))?;
        let placed = fill(&own);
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
            drop(std::fs::remove_dir(entry.path()).or_else(|_| std::fs::remove_file(entry.path())));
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
    mount_at(at, opened)
}

/// Mounts the file `opened` holds, as it is, at `at`.
fn place_file(at: &Path, opened: &OwnedFd) -> Result<PathBuf, String> {
    use std::os::unix::fs::OpenOptionsExt;
    let made = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(at);
    made.map_err(|e| format!("cannot make {}: {e}", at.display()))?;
    mount_at(at, opened)
}

/// Mounts what `opened` holds at `at`, which is ready for it.
fn mount_at(at: &Path, opened: &OwnedFd) -> Result<PathBuf, String> {
    let shown = at.display();
    let flags =
        OpenTreeFlags::OPEN_TREE_CLONE | OpenTreeFlags::OPEN_TREE_CLOEXEC | OpenTreeFlags::AT_EMPTY_PATH;
    let tree = rustix::mount::open_tree(opened, "", flags)
        .map_err(|e| format!("cannot copy a folder to mount: {e}"))?;
    rustix::mount::move_mount(&tree, "", CWD, at, MoveMountFlags::MOVE_MOUNT_F_EMPTY_PATH)
        .map_err(|e| format!("cannot mount a folder at {shown}: {e}"))?;
    Ok(at.to_path_buf())
}
