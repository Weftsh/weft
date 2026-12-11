//! Builds the team's bucket did not take when they were made (decision 0046): it was down, out of reach, or refused,
//! or the control plane could not say which bucket. Each is noted in `<data>/keeping/<project>/<revision>.json`, which
//! outlives a restart, and once a minute the agent sends again each whose build is still here, until the bucket takes
//! it. Without this, a build made while the bucket was away never reached it: a server that lacked it later built the
//! revision again from its commit, and could not at all once the repository or a folder deploy's upload was gone.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError, TryLockError};

use crate::Agent;
use crate::archive::Made;
use crate::shelf::{self, Shelf, line};

const MINUTE_MS: u64 = 60_000;

/// The agent's sending of builds to the team's bucket.
#[derive(Debug, Default)]
pub(crate) struct Keeping {
    /// Held while a build is packed and sent, one at a time.
    pub(crate) one: Arc<Mutex<()>>,
    /// When builds waiting to be kept were last sent again, by the agent's clock.
    last: Mutex<Option<u64>>,
}

impl Keeping {
    /// Whether a minute has passed since builds waiting to be kept were last sent again, marking now as the last.
    fn due(&self, now: u64) -> bool {
        let mut last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
        if last.is_some_and(|at| now.saturating_sub(at) < MINUTE_MS) {
            return false;
        }
        *last = Some(now);
        true
    }
}

/// Whether the build of `project`'s `revision` waits to be kept in the team's bucket, which it must be before it goes.
pub(crate) fn waits(data_dir: &Path, project: &str, revision: &str) -> bool {
    note(data_dir, project, revision).is_file()
}

/// Where a build waiting to be kept is noted.
fn note(data_dir: &Path, project: &str, revision: &str) -> PathBuf {
    data_dir.join("keeping").join(project).join(format!("{revision}.json"))
}

/// Notes the build of `project`'s `revision` as waiting to be kept.
/// The note holds what its pack says it was built from.
fn wait(data_dir: &Path, project: &str, revision: &str, made: &Made) -> std::io::Result<()> {
    let note = note(data_dir, project, revision);
    let waiting = serde_json::to_vec(made).map_err(std::io::Error::other)?;
    note.parent().map_or(Ok(()), std::fs::create_dir_all)?;
    std::fs::write(&note, waiting)
}

/// Packs the build of `project`'s `revision` made here and sends it to `bucket`, or to no bucket where the control
/// plane could not say which: `Err` holds why. A build not sent is noted as waiting, for `again`; one sent is not.
pub(crate) fn keep(
    bucket: Result<&dyn Shelf, String>,
    data_dir: &Path,
    project: &str,
    revision: &str,
    made: &Made,
) -> Result<(), String> {
    let builds = data_dir.join("builds").join(project);
    let key = shelf::key(project, revision).ok_or("the revision makes no key in the bucket")?;
    let sent = bucket.and_then(|bucket| shelf::pack_and_put(bucket, &key, &builds, revision, made.clone()));
    let Err(reason) = sent else {
        let _ = std::fs::remove_file(note(data_dir, project, revision));
        return Ok(());
    };
    match wait(data_dir, project, revision, made) {
        Ok(()) => Err(format!("{reason}; it is sent again each minute until the bucket takes it")),
        Err(error) => Err(format!("{reason}, and it could not be noted to send again: {error}")),
    }
}

/// Sends `bucket` again each build waiting to be kept, and forgets those no longer here or already there. Returns
/// the project and revision of each the bucket took this time. Stops at the first the bucket cannot be asked about:
/// it is still away, and packing the rest would be for nothing.
pub(crate) fn again(bucket: &dyn Shelf, data_dir: &Path) -> Vec<(String, String)> {
    let mut kept = Vec::new();
    for (project, revision) in waiting(data_dir) {
        let note = note(data_dir, &project, &revision);
        let Some(key) = shelf::key(&project, &revision) else { continue };
        if !data_dir.join("builds").join(&project).join(&revision).is_dir() {
            let _ = std::fs::remove_file(&note);
            continue;
        }
        match bucket.list(key.as_str()) {
            Err(_) => break,
            Ok(there) if there.contains(&key) => {
                let _ = std::fs::remove_file(&note);
                continue;
            }
            Ok(_) => {}
        }
        let read = std::fs::read(&note).ok().and_then(|bytes| serde_json::from_slice::<Made>(&bytes).ok());
        if keep(Ok(bucket), data_dir, &project, &revision, &read.unwrap_or_default()).is_ok() {
            kept.push((project, revision));
        }
    }
    kept
}

/// Every build noted as waiting, by project and revision, in the order of their names.
fn waiting(data_dir: &Path) -> Vec<(String, String)> {
    let names = |dir: &Path| -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter(|name| !name.starts_with('.'))
            .collect();
        names.sort();
        names
    };
    let root = data_dir.join("keeping");
    names(&root)
        .into_iter()
        .flat_map(|project| {
            let revisions = names(&root.join(&project));
            revisions
                .into_iter()
                .filter_map(|file| file.strip_suffix(".json").map(str::to_owned))
                .map(move |revision| (project.clone(), revision))
        })
        .collect()
}

impl Agent {
    /// Once a minute, on a thread of its own, sends the team's bucket again each build made here that it did not
    /// take; forgets them all once the team has no bucket.
    pub(crate) fn keep_waiting(&self) {
        let data_dir = self.config.data_dir.clone();
        if waiting(&data_dir).is_empty() || !self.keeping.due(self.apps.now().as_millis()) {
            return;
        }
        let bucket = match self.bucket_now() {
            Ok(Some(bucket)) => bucket,
            Ok(None) => return drop(std::fs::remove_dir_all(data_dir.join("keeping"))),
            Err(_) => return,
        };
        let (one, notes) = (Arc::clone(&self.keeping.one), self.apps.notes());
        std::thread::spawn(move || {
            let _one_at_a_time = match one.try_lock() {
                Ok(held) => held,
                Err(TryLockError::Poisoned(held)) => held.into_inner(),
                Err(TryLockError::WouldBlock) => return,
            };
            for (project, revision) in again(&*bucket, &data_dir) {
                let text =
                    "kept this build in the team's bucket now that it takes it, for any server that lacks it";
                notes.lock().unwrap_or_else(PoisonError::into_inner).push(line(&project, &revision, text));
            }
        });
    }
}

#[cfg(test)]
#[path = "keeping_tests.rs"]
mod tests;
