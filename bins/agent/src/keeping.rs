//! Builds the team's bucket did not take when they were made (decision 0046): it was down, out of reach, or refused,
//! or the control plane could not say which bucket. Each is noted in `<data>/keeping/<project>/<revision>.json`, which
//! outlives a restart, and once a minute the agent sends again each whose build is still here, until the bucket takes
//! it. Without this, a build made while the bucket was away never reached it: a server that lacked it later built the
//! revision again from its commit, and could not at all once the repository or a folder deploy's upload was gone.
//!
//! A build kept before the control plane sealed builds, or under a key it no longer signs with, is one no other server
//! takes (decision 0227). Beside each build whose sealed copy is there, `<revision>.kept` holds the key it is sealed
//! under, as it does beside one no server could take back or this one may not keep; a routed app's build without it is sent again the same way, so
//! long as the app wrote nothing into it since.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError, TryLockError};

use weft_domain::DiskWrites;

use crate::Agent;
use crate::archive::Made;
use crate::kept_file::read_if_there;
use crate::sealed::{TeamBucket, Unkept};
use crate::shelf::{self, line};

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
    // Its note counts whether or not it can be read.
    let there = note(data_dir, project, revision).symlink_metadata();
    !there.is_err_and(|error| error.kind() == ErrorKind::NotFound)
}

/// Where a build waiting to be kept is noted.
fn note(data_dir: &Path, project: &str, revision: &str) -> PathBuf {
    data_dir.join("keeping").join(project).join(format!("{revision}.json"))
}

/// Notes the build of `project`'s `revision` as waiting to be kept.
/// The note holds what its pack says it was built from. It is made in `data_dir` as it is there: a folder taken away is
/// not made again to hold it.
fn wait(data_dir: &Path, project: &str, revision: &str, made: &Made) -> std::io::Result<()> {
    let note = note(data_dir, project, revision);
    let waiting = serde_json::to_vec(made).map_err(std::io::Error::other)?;
    let keeping = data_dir.join("keeping");
    for dir in [&keeping, &keeping.join(project)] {
        match std::fs::create_dir(dir) {
            Err(error) if error.kind() != ErrorKind::AlreadyExists => return Err(error),
            _ => {}
        }
    }
    std::fs::write(&note, waiting)
}

/// Forgets that the build of `project`'s `revision` waits to be kept, if it does.
pub(crate) fn forget(data_dir: &Path, project: &str, revision: &str) {
    // One left goes within a minute, as every note whose build is no longer here does (`again`).
    let _ = std::fs::remove_file(note(data_dir, project, revision));
}

/// Where the key the bucket's copy of a build is sealed under is kept.
fn mark(data_dir: &Path, project: &str, revision: &str) -> PathBuf {
    data_dir.join("builds").join(project).join(format!("{revision}.kept"))
}

/// Marks the build of `project`'s `revision` as one the bucket holds sealed under `key`, if it is sealed, or as one that is
/// not to be sent again for as long as that is the key.
pub(crate) fn kept(data_dir: &Path, project: &str, revision: &str, key: Option<&str>) {
    if let Some(key) = key {
        // Not written, it is sent once more: no worse than that.
        let _ = std::fs::write(mark(data_dir, project, revision), key);
    }
}

/// Notes the build of `project`'s `revision`, which is routed here, as waiting to be kept where the bucket's copy is not
/// sealed under the key `bucket`'s control plane signs with now: whether it did. A build its app wrote into since is
/// left out, for it is no longer the build that was deployed; another server builds that one from its commit.
pub(crate) fn seal_anew(bucket: &TeamBucket, data_dir: &Path, project: &str, revision: &str) -> bool {
    let Some(key) = bucket.key() else { return false };
    let marked = std::fs::read_to_string(mark(data_dir, project, revision));
    if marked.is_ok_and(|marked| marked == key) || waits(data_dir, project, revision) {
        return false;
    }
    let wrote = crate::disk::measure(&data_dir.join("builds").join(project), revision);
    wrote.as_ref().is_some_and(DiskWrites::is_empty)
        && wait(data_dir, project, revision, &crate::vercel_vars::made(data_dir, project, revision)).is_ok()
}

/// Packs the build of `project`'s `revision` made here, by `job` where it is named, and sends it to `bucket`, or to no
/// bucket where the control plane could not say which: `Err` holds why. A build not sent is noted as waiting, for
/// `again`; one sent is not, nor one the control plane says is not this server's to keep, nor one deleted meanwhile.
pub(crate) fn keep(
    bucket: Result<&TeamBucket, String>,
    data_dir: &Path,
    (project, revision): (&str, &str),
    made: &Made,
    job: Option<&str>,
) -> Result<(), String> {
    let builds = data_dir.join("builds").join(project);
    let object = shelf::build_of(project, revision).ok_or("the revision makes no key in the bucket")?;
    let key = bucket.as_ref().ok().and_then(|bucket| bucket.key()).map(str::to_owned);
    let sent = bucket.map_err(Unkept::Away).and_then(|bucket| {
        shelf::pack_and_put(bucket, &object, &builds, made.clone(), job)?;
        kept(data_dir, project, revision, bucket.key());
        Ok(())
    });
    // Asked again in a minute, either would be the same answer.
    if matches!(sent, Err(Unkept::Refused(_) | Unkept::Unfit(_))) {
        kept(data_dir, project, revision, key.as_deref());
    }
    match sent {
        Ok(()) => {
            let _ = std::fs::remove_file(note(data_dir, project, revision));
            Ok(())
        }
        Err(Unkept::Refused(reason) | Unkept::Unfit(reason)) => {
            let _ = std::fs::remove_file(note(data_dir, project, revision));
            Err(reason)
        }
        Err(Unkept::Away(reason)) if !builds.join(revision).is_dir() => {
            Err(format!("{reason}; it is no longer on this server, so it is not sent again"))
        }
        Err(Unkept::Away(reason)) => match wait(data_dir, project, revision, made) {
            Ok(()) => Err(format!("{reason}; it is sent again each minute until the bucket takes it")),
            Err(error) => Err(format!("{reason}, and it could not be noted to send again: {error}")),
        },
    }
}

/// Sends `bucket` again each build waiting to be kept, and forgets those no longer here. Returns the project and
/// revision of each the bucket took this time. Stops at the first the bucket cannot be asked about: it is still away,
/// and packing the rest would be for nothing. One already there is sent all the same: what is there may not be sealed.
/// One whose note cannot be read waits on: the bucket's copy would not say what it was made from.
pub(crate) fn again(bucket: &TeamBucket, data_dir: &Path) -> Vec<(String, String)> {
    let mut kept = Vec::new();
    for (project, revision) in waiting(data_dir) {
        let note = note(data_dir, &project, &revision);
        let Some(object) = shelf::build_of(&project, &revision) else { continue };
        if !data_dir.join("builds").join(&project).join(&revision).is_dir() {
            let _ = std::fs::remove_file(&note);
            continue;
        }
        let held = match read_if_there(&note) {
            Ok(held) => held,
            Err(error) => {
                tracing::warn!(
                    path = %note.display(),
                    %error,
                    "cannot read what a build waiting for the team's bucket was made from: it waits on"
                );
                continue;
            }
        };
        if !bucket.answers(&object) {
            break;
        }
        let made = held.and_then(|held| serde_json::from_slice::<Made>(&held).ok()).unwrap_or_default();
        if keep(Ok(bucket), data_dir, (&project, &revision), &made, None).is_ok() {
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
            Ok(None) => return drop(weft_folders::remove(&data_dir.join("keeping"))),
            Err(_) => return,
        };
        let (one, notes) = (Arc::clone(&self.keeping.one), self.apps.notes());
        self.beside.start(move || {
            let _one_at_a_time = match one.try_lock() {
                Ok(held) => held,
                Err(TryLockError::Poisoned(held)) => held.into_inner(),
                Err(TryLockError::WouldBlock) => return,
            };
            for (project, revision) in again(&bucket, &data_dir) {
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
