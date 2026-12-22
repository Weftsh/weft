//! The floor of free disk the agent keeps (decision 0185): the filesystem its data folder is on, where every app's
//! folder, build, snapshot and log is, looked at every second. Under twice the floor it measures what each running app
//! has written, so that at its first look under the floor it knows which app grew most since. Under the floor it removes
//! what Weft can make again (what the router kept for revisions gone, `disk_caches`, builds, oldest first, then what
//! Dockerfile builds start from, `image_prune`), and then stops the app whose folder grew most in what is short since
//! the look before. The app stays stopped, with its files, until a deploy (`Apps::stop_for_disk`,
//! `specs/tla/DiskFloor.tla`), and nothing new (a build, a one-off command, a command cron) starts meanwhile.
//!
//! A stop is written down before the app's processes stop, so the next agent does not start it again; on a disk an app
//! has filled, that needs room. The agent keeps a reserve for it, a file whose space is taken, let go of just before it
//! writes a stop down and taken again once the disk stays above its floor with it: taken sooner, it would put the disk
//! back under, and the next look would stop another app for the little it wrote.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use weft_contracts::Upstreams;
use weft_domain::{DiskFloor, FreeDisk, Short, Written, grew_most};
use weft_folders::Folder;

use crate::Agent;

/// How long a build no routing table here names is kept at least: one just made is reported before any table names it.
const KEPT_AT_LEAST: Duration = Duration::from_secs(60 * 60);
/// The most entries one measure of an app's folder looks at.
const MOST_ENTRIES: usize = 200_000;
/// How often what the apps wrote is measured while the disk is under twice its floor and above it: under the floor,
/// at every look.
const NEAR_EVERY: Duration = Duration::from_secs(10);
/// The reserve in the data folder, and its size: room for the files a stop writes (its record, the router's
/// upstreams, a line of the project's log).
const RESERVE: &str = "disk-reserve";
const RESERVE_BYTES: u64 = 1 << 20;

/// What says how full the disk a path is on is: `statvfs` on a server, a stand-in in tests.
pub(crate) type DiskGauge = Arc<dyn Fn(&Path) -> Option<FreeDisk> + Send + Sync>;

/// The floor this agent keeps, how it reads the disk, and what each running app had written when it was last measured
/// (nothing while the disk is above twice the floor).
pub(crate) struct FloorWatch {
    data_dir: PathBuf,
    floor: DiskFloor,
    gauge: DiskGauge,
    before: Mutex<Measured>,
}

/// What each running app had written, and when that was measured.
#[derive(Debug, Default)]
struct Measured {
    at: Option<Instant>,
    written: BTreeMap<String, Written>,
}

/// Where the disk stands against the floor.
enum Standing {
    /// Above twice the floor, or not readable; and whether the reserve, taken now, leaves the disk above the floor.
    Clear { reserve_fits: bool },
    /// Under twice the floor, above it; and whether the reserve, taken now, leaves the disk above it.
    Near { reserve_fits: bool },
    /// Under it: what is short, and the refusal that says so.
    Short(Short, String),
}

impl std::fmt::Debug for FloorWatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FloorWatch").field("data_dir", &self.data_dir).field("floor", &self.floor).finish()
    }
}

impl FloorWatch {
    pub(crate) fn new(data_dir: PathBuf, floor: DiskFloor, gauge: DiskGauge) -> Self {
        Self { data_dir, floor, gauge, before: Mutex::default() }
    }

    /// The floor kept on the disk `data_dir` is on, read by `statvfs`.
    pub(crate) fn of_this_server(data_dir: PathBuf, floor: DiskFloor) -> Self {
        Self::new(data_dir, floor, Arc::new(free_disk))
    }

    fn standing(&self) -> Standing {
        let Some(free) = (self.gauge)(&self.data_dir) else { return Standing::Clear { reserve_fits: false } };
        if let Some(short) = self.floor.short(&free) {
            return Standing::Short(short, self.floor.refusal(&free, short));
        }
        let with_reserve = FreeDisk {
            bytes_free: free.bytes_free.saturating_sub(RESERVE_BYTES),
            files_free: free.files_free.saturating_sub(1),
            ..free
        };
        let reserve_fits = self.floor.short(&with_reserve).is_none();
        // Under twice the floor is half of what is free under it.
        let half = FreeDisk { bytes_free: free.bytes_free / 2, files_free: free.files_free / 2, ..free };
        if self.floor.short(&half).is_some() {
            Standing::Near { reserve_fits }
        } else {
            Standing::Clear { reserve_fits }
        }
    }

    /// What is short now, and the refusal that says so; none above the floor, or where the disk cannot be read.
    fn short(&self) -> Option<(Short, String)> {
        match self.standing() {
            Standing::Short(short, refusal) => Some((short, refusal)),
            Standing::Clear { .. } | Standing::Near { .. } => None,
        }
    }

    /// Why nothing new may start now: the disk is under the floor. None above it.
    pub(crate) fn refusal(&self) -> Option<String> {
        self.short().map(|(_, refusal)| refusal)
    }
}

/// The filesystem `path` is on, as `statvfs` says it to a user that is not root; none where it cannot be read.
fn free_disk(path: &Path) -> Option<FreeDisk> {
    let found = rustix::fs::statvfs(path).ok()?;
    Some(FreeDisk {
        bytes_free: found.f_bavail.saturating_mul(found.f_frsize),
        bytes_total: found.f_blocks.saturating_mul(found.f_frsize),
        files_free: found.f_favail,
        files_total: found.f_files,
    })
}

impl Agent {
    /// One look at the disk, as the agent takes every second (decision 0185): above twice the floor, nothing but the
    /// reserve, where it leaves the disk above the floor; under it, what the apps wrote; under the floor, what Weft can
    /// make again goes first, and if that is not enough, the running app whose folder grew most in what is short since
    /// it was last measured is stopped, with its files kept.
    pub fn look_at_disk(&self) {
        let watch = &self.floor;
        let data = &self.config.data_dir;
        let mut before = watch.before.lock().unwrap_or_else(PoisonError::into_inner);
        let (mut what, mut refusal) = match watch.standing() {
            Standing::Clear { reserve_fits } => {
                *before = Measured::default();
                if reserve_fits {
                    keep_reserve(data);
                }
                return;
            }
            Standing::Near { reserve_fits } => {
                if reserve_fits {
                    keep_reserve(data);
                }
                if before.at.is_none_or(|at| at.elapsed() >= NEAR_EVERY) {
                    *before = self.measured();
                }
                return;
            }
            Standing::Short(what, refusal) => (what, refusal),
        };
        // What is least missed goes first: what buildah's store holds that no build uses (decision 0192), what the
        // router keeps for revisions gone, their builds, then what the next Dockerfile build would start from.
        let frees: [fn(&Self) -> bool; 4] =
            [Self::prune_images, Self::free_caches, Self::free_builds, Self::free_images];
        for frees in frees {
            if frees(self) {
                let Some(still) = watch.short() else { return };
                (what, refusal) = still;
            }
        }
        let now = self.measured();
        if let Some(app) = grew_most(&before.written, &now.written, what) {
            // Its record has room even on a disk the app filled.
            let _ = std::fs::remove_file(data.join(RESERVE));
            match self.apps.stop_for_disk(app, &refusal) {
                Ok(()) => eprintln!("{refusal}: stopped {app}, which was writing files or output"),
                Err(reason) => {
                    eprintln!("{refusal}: could not stop {app}, which was writing files or output: {reason}");
                }
            }
        }
        *before = now;
    }

    /// What each app running here has written in its folder, and what its output takes of the disk, measured now.
    fn measured(&self) -> Measured {
        let builds = self.config.data_dir.join("builds");
        let written = self
            .apps
            .running_apps()
            .into_iter()
            .flatten()
            .filter_map(|key| {
                let (project, revision) = key.split_once('/')?;
                let mut written = written(&builds.join(project), revision)?;
                self.apps.outputs(&key).into_iter().for_each(|bytes| written.count(bytes));
                Some((key, written))
            })
            .collect();
        Measured { at: Some(Instant::now()), written }
    }

    /// Removes builds of revisions the last routing table does not name, made more than an hour ago, run by no
    /// process and not waiting to be kept in the team's bucket, oldest first, until the disk is above the floor.
    /// Whether it removed any. Nothing without a routing table, which says what may go.
    fn free_builds(&self) -> bool {
        let Some(in_use) = self.in_use() else { return false };
        let data = &self.config.data_dir;
        let mut removed = false;
        for (_, key) in removable_builds(data, SystemTime::now()) {
            if in_use.contains(&key) {
                continue;
            }
            if self.floor.short().is_none() {
                break;
            }
            let Some((project, revision)) = key.split_once('/') else { continue };
            match remove_build(data, project, revision) {
                Ok(()) => {
                    removed = true;
                    eprintln!("the disk is nearly full: removed the build of {key}, which nothing here runs");
                }
                Err(error) => eprintln!("could not remove the build of {key} to free the disk: {error}"),
            }
        }
        removed
    }

    /// The revisions the last routing table names and those a process here runs, as `<project>/<revision>`. None
    /// without a table, or not told what runs: then nothing may go, as it may be what an app is running from.
    pub(crate) fn in_use(&self) -> Option<BTreeSet<String>> {
        let table = self.last_routes()?;
        let mut in_use = self.apps.running_apps()?;
        in_use.extend(table.every_route().map(|route| Upstreams::key(&route.project, &route.revision)));
        Some(in_use)
    }
}

/// Every build here made before `now` less an hour and not waiting to be kept, oldest first, by when its
/// `<revision>.deploy.json` was written, as `(when, <project>/<revision>)`.
fn removable_builds(data_dir: &Path, now: SystemTime) -> Vec<(SystemTime, String)> {
    let Some(made_before) = now.checked_sub(KEPT_AT_LEAST) else { return Vec::new() };
    let mut found = Vec::new();
    let Ok(projects) = std::fs::read_dir(data_dir.join("builds")) else { return found };
    for project in projects.flatten() {
        let name = project.file_name().to_string_lossy().into_owned();
        let Ok(files) = std::fs::read_dir(project.path()) else { continue };
        for file in files.flatten() {
            let file_name = file.file_name().to_string_lossy().into_owned();
            let Some(revision) = file_name.strip_suffix(".deploy.json") else { continue };
            let Ok(made) = file.metadata().and_then(|meta| meta.modified()) else { continue };
            if made < made_before && !crate::keeping::waits(data_dir, &name, revision) {
                found.push((made, Upstreams::key(&name, revision)));
            }
        }
    }
    found.sort();
    found
}

/// Removes a build: its `<revision>.deploy.json` first, so the agent reads the build as missing from then on, then
/// its folder, then what was kept beside it (`<revision>.env.json`, its variables, its log and the rest) and what the
/// router keeps for it.
fn remove_build(data_dir: &Path, project: &str, revision: &str) -> std::io::Result<()> {
    let builds = data_dir.join("builds").join(project);
    std::fs::remove_file(builds.join(format!("{revision}.deploy.json")))?;
    weft_folders::remove(&builds.join(revision))?;
    for file in std::fs::read_dir(&builds)?.flatten() {
        let name = file.file_name();
        let beside = name
            .to_str()
            .and_then(|name| name.strip_prefix(revision))
            .is_some_and(|rest| rest.starts_with('.'));
        if beside && file.file_type().is_ok_and(|kind| kind.is_file()) {
            std::fs::remove_file(file.path())?;
        }
    }
    crate::disk_caches::remove(data_dir, project, revision)
}

/// Keeps the reserve: a file of `RESERVE_BYTES` whose blocks are allocated, not one with holes in it. Where the
/// filesystem cannot allocate them (`fallocate`), there is none, and the next look tries again.
fn keep_reserve(data_dir: &Path) {
    let path = data_dir.join(RESERVE);
    if std::fs::metadata(&path).is_ok_and(|file| file.len() >= RESERVE_BYTES) {
        return;
    }
    let made = std::fs::File::create(&path).and_then(|file| {
        rustix::fs::fallocate(&file, rustix::fs::FallocateFlags::empty(), 0, RESERVE_BYTES)
            .map_err(std::io::Error::from)
    });
    if made.is_err() {
        let _ = std::fs::remove_file(&path);
    }
}

/// What the app built in `<builds>/<revision>` wrote in its folder since its build was kept there (its
/// `<revision>.deploy.json`): every file changed since, no folder left out. None when it has no build here.
fn written(builds: &Path, revision: &str) -> Option<Written> {
    let kept = builds.join(format!("{revision}.deploy.json"));
    let since = std::fs::metadata(kept).and_then(|file| file.modified()).ok()?;
    let mut written = Written::default();
    if let Ok(build) = Folder::open(&builds.join(revision)) {
        crate::disk::walk(&build, since, MOST_ENTRIES, |_| true, |_, bytes| written.count(bytes));
    }
    Some(written)
}

#[cfg(test)]
#[path = "disk_floor_tests.rs"]
mod tests;
