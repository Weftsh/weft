//! What each routed app wrote to this server's disk (decision 0082): its own folder (its build, or its image's root)
//! walked at most once a minute, frozen ones included, counting the files changed since its build was kept there
//! (its `<revision>.deploy.json`, written before its processes start). What changed since the control plane last
//! took it is sent at once, and every five minutes all of it, so the control plane's word on it stays fresh.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Error, ErrorKind};
use std::path::Path;
use std::sync::{Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use weft_contracts::{AppDiskWrites, RoutingTable, Upstreams};
use weft_domain::{DeploySpec, DiskWrites, ImageConfig};
use weft_folders::{Folder, Kind, Next};

use crate::Agent;

const MINUTE_MS: u64 = 60_000;
/// How often all that was measured is sent, changed or not.
const ALL_EVERY_MS: u64 = 5 * MINUTE_MS;
/// The most entries one walk looks at: a large image's root is cut short there.
const MOST_ENTRIES: usize = 200_000;

#[derive(Debug, Default)]
pub(crate) struct DiskWatch(Mutex<Watched>);

#[derive(Debug, Default)]
struct Watched {
    /// Each routed app's last measure, by `<project>/<revision>`, and when it was taken.
    measured: BTreeMap<String, (u64, DiskWrites)>,
    /// What the control plane last took of each.
    sent: BTreeMap<String, DiskWrites>,
    /// When all of it was last sent.
    all_sent: Option<u64>,
}

/// What to send: the measures, and whether they are all of them.
pub(crate) struct ToSend {
    pub(crate) apps: Vec<AppDiskWrites>,
    all: bool,
}

impl DiskWatch {
    /// What to send at `now`: each routed app's measure that changed since the control plane took it (one that
    /// came to nothing too, in place of what was sent before), and every five minutes each one with files in it.
    /// An app measured within the last minute is not walked again; one with no build here is not measured.
    pub(crate) fn to_send(&self, data_dir: &Path, table: &RoutingTable, now: u64) -> ToSend {
        let routed: BTreeSet<(&str, &str)> =
            table.every_route().map(|r| (r.project.as_str(), r.revision.as_str())).collect();
        let keys: BTreeSet<String> = routed.iter().map(|(p, r)| Upstreams::key(p, r)).collect();
        let mut watched = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        watched.measured.retain(|key, _| keys.contains(key));
        watched.sent.retain(|key, _| keys.contains(key));
        for (project, revision) in routed {
            let key = Upstreams::key(project, revision);
            if watched.measured.get(&key).is_some_and(|(at, _)| now.saturating_sub(*at) < MINUTE_MS) {
                continue;
            }
            match measure(&data_dir.join("builds").join(project), revision) {
                Some(writes) => watched.measured.insert(key, (now, writes)),
                None => watched.measured.remove(&key),
            };
        }
        let all = watched.all_sent.is_none_or(|at| now.saturating_sub(at) >= ALL_EVERY_MS);
        let apps = watched.measured.iter().filter(|(key, (_, writes))| {
            watched.sent.get(*key) != Some(writes) || (all && !writes.is_empty())
        });
        let apps = apps.filter_map(|(key, (_, writes))| {
            let (project, revision) = key.split_once('/')?;
            Some(AppDiskWrites { project: project.into(), revision: revision.into(), writes: writes.clone() })
        });
        ToSend { apps: apps.collect(), all }
    }

    /// Remembers what the control plane took at `now`, so it is not sent again unless it changes.
    pub(crate) fn sent(&self, taken: &ToSend, now: u64) {
        let mut watched = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        for app in &taken.apps {
            watched.sent.insert(Upstreams::key(&app.project, &app.revision), app.writes.clone());
        }
        if taken.all {
            watched.all_sent = Some(now);
        }
    }
}

impl Agent {
    /// Sends what the routed apps wrote to this server's disk, as far as it changed (decision 0082). What the
    /// control plane does not take is sent again next turn.
    pub(crate) fn ship_disk(&self) {
        let Some(table) = self.last_routes() else { return };
        let now = self.apps.now().as_millis();
        let report = self.disk.to_send(&self.config.data_dir, &table, now);
        if report.apps.is_empty() {
            self.disk.sent(&report, now);
            return;
        }
        match self.client.disk(&report.apps) {
            Ok(()) => self.disk.sent(&report, now),
            Err(error) => {
                tracing::warn!(error = %error.message, "what apps wrote to disk not sent, trying again next turn");
            }
        }
    }
}

/// What the app built in `<builds>/<revision>` wrote there since its build was kept (its `<revision>.deploy.json`):
/// in its image's root for an app from a Dockerfile. `None` when it has no build here.
pub(crate) fn measure(builds: &Path, revision: &str) -> Option<DiskWrites> {
    let kept = builds.join(format!("{revision}.deploy.json"));
    let since = std::fs::metadata(&kept).and_then(|file| file.modified()).ok()?;
    let spec = std::fs::read(&kept).ok().and_then(|bytes| serde_json::from_slice::<DeploySpec>(&bytes).ok());
    let image = spec.is_some_and(|spec| spec.image.is_some());
    let root = Folder::open(&builds.join(revision))
        .and_then(|build| build.folder(if image { ImageConfig::ROOTFS } else { "" }));
    let mut writes = DiskWrites::default();
    let Ok(root) = root else { return Some(writes) };
    // What could not be looked at counts for nothing here: it stops nobody, and the next walk is a minute away.
    drop(walk(
        &root,
        since,
        MOST_ENTRIES,
        |parts| DiskWrites::looks_in(parts, image),
        |parts, bytes| {
            writes.count(parts, bytes);
        },
    ));
    Some(writes)
}

/// Counts each file under `root` changed after `since`, with its names under `root` and its size, in the folders
/// `looks_in` takes, following no link, looking at no more than `most` entries. An error says that not all of it could be
/// looked at, so that what was counted is no measure; a file whose size cannot be read does not keep it from the rest.
pub(crate) fn walk(
    root: &Folder,
    since: SystemTime,
    most: usize,
    looks_in: impl Fn(&[&str]) -> bool,
    mut count: impl FnMut(&[&str], u64),
) -> std::io::Result<()> {
    let since = since.duration_since(UNIX_EPOCH).unwrap_or_default();
    let since = (i64::try_from(since.as_secs()).unwrap_or(i64::MAX), since.subsec_nanos());
    let mut left = most;
    let mut unread = None;
    let looked = root.look(|entry| {
        let Some(rest) = left.checked_sub(1) else { return Ok(Next::Stop) };
        left = rest;
        let path = entry.path().to_string_lossy();
        let parts: Vec<&str> = path.split('/').collect();
        match entry.kind() {
            Kind::Folder if !looks_in(&parts) => return Ok(Next::Past),
            Kind::File => match unless_gone(entry.meta()) {
                Ok(meta) => {
                    if let Some(meta) = meta.filter(|meta| meta.modified > since) {
                        count(&parts, meta.size);
                    }
                }
                Err(error) => {
                    unread = Some(match unread.take() {
                        Some(kept) => graver(kept, error),
                        None => error,
                    });
                }
            },
            _ => {}
        }
        Ok(Next::In)
    });
    match (looked, unread) {
        (Err(ended), Some(unread)) => Err(graver(ended, unread)),
        (looked, unread) => looked.and(unread.map_or(Ok(()), Err)),
    }
}

/// Whether what an app did or put in its own folder can bring `error` about as that is opened or walked: a folder gone or
/// moved, one closed to the agent, which is not root, or more of them than Weft goes through (`weft_folders`' own errors
/// have no number of the system's). Any other is the system's: an I/O error, no file descriptor left.
pub(crate) fn is_the_apps_doing(error: &Error) -> bool {
    error.raw_os_error().is_none()
        || matches!(error.kind(), ErrorKind::NotFound | ErrorKind::PermissionDenied)
}

/// The system's one of two errors of a walk, so that no app hides it behind one of its own.
fn graver(one: Error, other: Error) -> Error {
    if is_the_apps_doing(&one) { other } else { one }
}

/// What was found, none where it is gone by now. That it cannot be told is an error, never none.
pub(crate) fn unless_gone<T>(found: std::io::Result<T>) -> std::io::Result<Option<T>> {
    match found {
        Ok(found) => Ok(Some(found)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
#[path = "disk_tests.rs"]
mod tests;
