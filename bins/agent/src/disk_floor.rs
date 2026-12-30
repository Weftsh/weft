//! The floor of free disk the agent keeps (decision 0185): the filesystem its data folder is on, where every app's
//! folder, build, snapshot and log is, looked at every second. Under twice the floor it measures what each running app
//! has written, so that at its first look under the floor it knows which app grew most since. Under the floor it removes
//! the builds Weft can make again, oldest first, and then stops the app whose folder grew most in what is short since
//! the look before. The app stays stopped, with its files, until a deploy (`Apps::stop_for_disk`,
//! `specs/tla/DiskFloor.tla`), and nothing new (a build, a one-off command, a command cron) starts meanwhile.
//! Where no app grew it stops the service that grew most (decision 2078, `services::filling`), once a backup in hand is
//! gone with its dump.
//!
//! A stop is written down before the app's processes stop, so the next agent does not start it again; on a disk an app
//! has filled, that needs room. The agent keeps a reserve for it, a file whose space is taken, let go of just before it
//! writes a stop down and taken again once the disk stays above its floor with it: taken sooner, it would put the disk
//! back under, and the next look would stop another app for the little it wrote.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use weft_contracts::Upstreams;
use weft_domain::{DiskFloor, DiskUse, FreeDisk, Short, Written, grew_most};
use weft_folders::Folder;

use crate::Agent;
use crate::builds_here::remove_build;
use crate::disk::{is_the_apps_doing, unless_gone, walk};

/// How long a build no routing table here names is kept at least: one just made is reported before any table names it.
const KEPT_AT_LEAST: Duration = Duration::from_secs(60 * 60);
/// The most entries one measure of an app's folder looks at.
pub(crate) const MOST_ENTRIES: usize = 200_000;
/// How often what the apps wrote is measured while the disk is under twice its floor and above it: under the floor,
/// at every look.
const NEAR_EVERY: Duration = Duration::from_secs(10);
/// How many looks under the floor wait for a service's dump to go before an app or a service is stopped beside it: what
/// is to stop that work may not answer.
const WAITS_FOR_DUMPS: u32 = 10;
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

/// What each running app and service had written, and when that was measured.
#[derive(Debug, Default)]
struct Measured {
    at: Option<Instant>,
    written: BTreeMap<String, Written>,
    services: BTreeMap<String, Written>,
    /// How many looks under the floor have waited for a dump to go.
    waited: u32,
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
        if self.is_above_twice(&free) {
            Standing::Clear { reserve_fits }
        } else {
            Standing::Near { reserve_fits }
        }
    }

    /// Under twice the floor is half of what is free under it.
    fn is_above_twice(&self, free: &FreeDisk) -> bool {
        let half = FreeDisk { bytes_free: free.bytes_free / 2, files_free: free.files_free / 2, ..*free };
        self.floor.short(&half).is_none()
    }

    /// Whether a service the floor stopped may start again. Not where the disk cannot be read.
    pub(crate) fn has_room_again(&self) -> bool {
        (self.gauge)(&self.data_dir).is_some_and(|free| self.is_above_twice(&free))
    }

    /// What is short now, and the refusal that says so; none above the floor, or where the disk cannot be read.
    fn short(&self) -> Option<(Short, String)> {
        match self.standing() {
            Standing::Short(short, refusal) => Some((short, refusal)),
            Standing::Clear { .. } | Standing::Near { .. } => None,
        }
    }

    /// How full the disk is, for the hygiene report (decision 0212); none where it cannot be read.
    pub(crate) fn used(&self) -> Option<DiskUse> {
        self.floor.used(&(self.gauge)(&self.data_dir)?)
    }

    /// The bytes free above the floor; none where the disk cannot be read.
    pub(crate) fn room(&self) -> Option<u64> {
        (self.gauge)(&self.data_dir).map(|free| self.floor.room(&free))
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
    /// reserve, where it leaves the disk above the floor; under it, what the apps wrote; under the floor, the builds Weft can make again go first, and if that is
    /// not enough, the running app whose folder grew most in what is short since it was last measured is stopped, with
    /// its files kept; or the service, where no app grew.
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
                if before.at.is_none_or(|at| at.elapsed() >= NEAR_EVERY)
                    && let Some(now) = self.measured(&before)
                {
                    *before = now;
                }
                return;
            }
            Standing::Short(what, refusal) => (what, refusal),
        };
        // What buildah's stores hold that no build uses goes before any build kept here (decision 0192), and before that
        // the base images nothing there is made from any more (0220).
        let pruned = self.prune_images() | self.free_images();
        let freed = self.free_builds();
        if pruned || freed {
            let Some(still) = watch.short() else { return };
            (what, refusal) = still;
        }
        // The service's own thread stops that work, and then the dump goes: what is left is judged by the last measure.
        if before.waited < WAITS_FOR_DUMPS && self.has_dumps() {
            before.waited += 1;
            return;
        }
        // Not told what runs, it judges nobody, and the next look judges by what the last measure found.
        let Some(now) = self.measured(&before) else { return };
        self.stop_who_grew(&before, &now, what, &refusal);
        *before = Measured { waited: before.waited, ..now };
    }

    /// Stops the app that grew most in what is short, or where none grew the service that did, its files kept.
    fn stop_who_grew(&self, before: &Measured, now: &Measured, what: Short, refusal: &str) {
        // Its record has room even on a disk it filled.
        let let_go = || drop(std::fs::remove_file(self.config.data_dir.join(RESERVE)));
        if let Some(app) = grew_most(&before.written, &now.written, what) {
            let_go();
            let (project, revision) = app.split_once('/').unwrap_or_default();
            match self.apps.stop_for_disk(app, refusal) {
                Ok(()) => tracing::warn!(
                    project,
                    revision,
                    error = %refusal,
                    "stopped an app, which was writing files or output"
                ),
                Err(reason) => {
                    if self.apps.is_to_say(&["app not stopped", app, refusal, &reason]) {
                        tracing::error!(
                            project,
                            revision,
                            error = %refusal,
                            %reason,
                            "could not stop an app, which was writing files or output"
                        );
                    }
                }
            }
        } else if let Some(service) = grew_most(&before.services, &now.services, what) {
            let_go();
            self.stop_service_for_disk(service, refusal);
        }
    }

    /// What each app running here has written in its folder, what its output takes of the disk, and the same of each
    /// service, measured now; `None` when the runtime cannot tell what runs. One that cannot be measured keeps what it had
    /// in `before`, its last good look, and is left out where it had none: no growth now, and what it wrote meanwhile
    /// counts at the next look that works.
    fn measured(&self, before: &Measured) -> Option<Measured> {
        let builds = self.config.data_dir.join("builds");
        let written = self
            .apps
            .running_outputs()?
            .into_iter()
            .filter_map(|(key, outputs)| {
                let (project, revision) = key.split_once('/')?;
                let folder = written(&builds.join(project), revision).inspect_err(|error| {
                    if self.apps.is_to_say(&["app not measured", &key, &error.to_string()]) {
                        tracing::warn!(project, revision, %error, "cannot tell what an app wrote in its folder");
                    }
                });
                let written = match (folder, outputs) {
                    (Ok(folder), Some(outputs)) => {
                        let mut written = folder?;
                        outputs.into_iter().for_each(|bytes| written.count(bytes));
                        written
                    }
                    _ => *before.written.get(&key)?,
                };
                Some((key, written))
            })
            .collect();
        let services = self.services_written(&before.services)?;
        Some(Measured { at: Some(Instant::now()), written, services, waited: 0 })
    }

    /// Removes builds of revisions the last routing table does not name, made more than an hour ago, run by no
    /// process, copied for no command and not waiting to be kept in the team's bucket, oldest first, until the disk is above the floor.
    /// Whether it removed any. Nothing without a routing table, which says what may go.
    fn free_builds(&self) -> bool {
        // Not told what this server uses, it removes nothing: a build may be the one an app is running from.
        let Some(used) = self.used_builds() else { return false };
        let data = &self.config.data_dir;
        let mut removed = false;
        for (_, key) in removable_builds(data, SystemTime::now()) {
            if used.contains(&key) {
                continue;
            }
            if self.floor.short().is_none() {
                break;
            }
            let Some((project, revision)) = key.split_once('/') else { continue };
            let _turn = self.deletion_turn();
            // A job may have begun to make it again since, or a command to run in a copy of it.
            if self.apps.builds(&key) || self.apps.build_logs.printing(project, revision) {
                continue;
            }
            removed |= self.removed_to_free(&key, project, revision);
        }
        removed
    }

    /// Removes the build `key`, of `project`'s `revision`. Whether it is gone; one that is not is tried again each look.
    fn removed_to_free(&self, key: &str, project: &str, revision: &str) -> bool {
        let gone = remove_build(&self.config.data_dir, project, revision);
        match &gone {
            Ok(()) => tracing::info!(
                project,
                revision,
                "the disk is nearly full: removed a build, which nothing here runs"
            ),
            Err(error) => {
                if self.apps.is_to_say(&["build not removed", key, &error.to_string()]) {
                    tracing::error!(project, revision, %error, "could not remove a build to free the disk");
                }
            }
        }
        gone.is_ok()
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
/// `<revision>.deploy.json`): every file changed since, no folder left out. None when it has no build here. An error where
/// the system could not look at all of it: what it did not see would read as growth at the next look. Where the app itself
/// kept it from looking, what was counted stands, or an app could take itself out of the floor.
fn written(builds: &Path, revision: &str) -> std::io::Result<Option<Written>> {
    let kept = builds.join(format!("{revision}.deploy.json"));
    let Some(since) = unless_gone(std::fs::metadata(kept).and_then(|file| file.modified()))? else {
        return Ok(None);
    };
    let mut written = Written::default();
    let looked = Folder::open(&builds.join(revision))
        .and_then(|build| walk(&build, since, MOST_ENTRIES, |_| true, |_, bytes| written.count(bytes)));
    match looked {
        Err(error) if !is_the_apps_doing(&error) => Err(error),
        _ => Ok(Some(written)),
    }
}

#[cfg(test)]
#[path = "disk_floor_tests.rs"]
mod tests;
