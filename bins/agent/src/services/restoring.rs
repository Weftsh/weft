//! One restore of a service: the dump comes from the team's own bucket, and its template's command puts it in the place of
//! what is there. Whoever may write to that bucket may have changed it, so nothing of it runs before it was found to be
//! what the control plane said, byte for byte, and until then it is out of the container's reach.
//!
//! The command takes that place in one step, so a restore stopped at any point leaves the service's data whole. What it
//! had made until then is still there, and a command that was killed cannot tidy. So its words are written down before it
//! begins, and the agent there after a restore that did not end well runs them once more with no dump, which removes that
//! (`weft_domain::marketplace::RestoreBy`).

use std::fs::File;
use std::io::ErrorKind;
use std::time::{Duration, Instant};

use weft_adapter_crypto::sha256_of;
use weft_contracts::AgentService;
use weft_domain::marketplace::NOTHING_TO_RESTORE;
use weft_folders::Folder;

use super::Again;
use super::backing_up;
use super::doing::Doing;
use super::filling::all_in;
use super::folders::ServiceFolder;
use super::restarting::{quoted, said_with};
use super::running::Running;
use super::saying::{Stands, WorkEnd};
use super::work::END_CAME;
use crate::disk_floor::FloorWatch;
use crate::shelf::Held;

/// Holds the words of a restore that has not ended well, for as long as something of it may be in the service.
const RESTORING: &str = "restoring";
const TIDIED_WITHIN: Duration = Duration::from_secs(60);

/// The dump, as the control plane says it is.
pub(super) struct Expected {
    pub(super) bytes: u64,
    pub(super) sha256: String,
}

/// Fetches the dump to where nothing of the service reads it, and answers how long the work may still take once it is what
/// the control plane said.
pub(super) fn fetched(
    doing: &Doing,
    expected: &Expected,
    folder: &ServiceFolder,
    floor: &FloorWatch,
) -> Result<Duration, String> {
    let began = Instant::now();
    has_room(expected.bytes, folder, floor)?;
    let dump = doing.dump.coming()?;
    let fetched = (doing.buckets)(&doing.bucket)
        .and_then(|bucket| bucket.get_file(&doing.object, dump, expected.bytes))
        .map_err(|e| format!("the dump did not come from the bucket: {e}"))?;
    match fetched {
        Held::Whole(()) => {}
        Held::Larger => {
            return Err(not_it(&format!("it is larger than the dump's {} bytes", expected.bytes)));
        }
        Held::Nothing => return Err("the bucket does not hold the dump any more".to_owned()),
    }
    let (sha256, bytes) =
        File::open(dump).and_then(sha256_of).map_err(|e| format!("cannot read the dump: {e}"))?;
    if (bytes, &sha256) != (expected.bytes, &expected.sha256) {
        return Err(not_it(&format!(
            "it has {bytes} bytes and the SHA-256 {sha256}, and the dump had {} bytes and {}",
            expected.bytes, expected.sha256
        )));
    }
    Ok(doing.limit.saturating_sub(began.elapsed()))
}

#[expect(clippy::needless_pass_by_value, reason = "its dump is off the disk before there is an end to tell")]
pub(super) fn restored(
    doing: Doing,
    expected: &Expected,
    folder: &ServiceFolder,
    floor: &FloorWatch,
) -> Result<WorkEnd, String> {
    let left = fetched(&doing, expected, folder, floor)?;
    doing.dump.handed_over()?;
    if left.is_zero() || !doing.begins() {
        return Err(END_CAME.to_owned());
    }
    note(folder, &doing.words)?;
    doing.ran(left)?;
    Ok(WorkEnd::Restored)
}

fn not_it(found: &str) -> String {
    format!("what the bucket holds is not the dump that was made, so nothing of it was run: {found}")
}

/// Whether the dump and, beside the data that is there, as much again fit above the disk's floor, and why not.
fn has_room(dump: u64, folder: &ServiceFolder, floor: &FloorWatch) -> Result<(), String> {
    let Some(room) = floor.room() else { return Ok(()) };
    let data = all_in(&folder.data())
        .map_err(|e| format!("cannot tell how large the service's data is: {e}"))?
        .bytes;
    let needs = dump.saturating_add(data);
    if needs <= room {
        return Ok(());
    }
    let mb = |bytes: u64| bytes.div_ceil(1 << 20);
    Err(format!(
        "this server's disk has too little room for the old data and the restored at once: that takes {} MB ({} MB for \
         the dump and {} MB for the data), and {} MB is free above what the server keeps free",
        mb(needs),
        mb(dump),
        mb(data),
        room >> 20
    ))
}

fn note(folder: &ServiceFolder, words: &[String]) -> Result<(), String> {
    let words = serde_json::to_vec(words).map_err(|e| e.to_string())?;
    Folder::open(folder.path())
        .and_then(|own| own.write(RESTORING, &words, None))
        .map_err(|e| format!("cannot write down how it is restored: {e}"))
}

/// The words of a restore that may have left something, if there was one.
fn noted(folder: &ServiceFolder) -> Result<Option<Vec<String>>, String> {
    let words = match std::fs::read(folder.path().join(RESTORING)) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        read => read.map_err(|e| format!("cannot read how it was restored: {e}"))?,
    };
    serde_json::from_slice(&words).map(Some).map_err(|e| format!("cannot read how it was restored: {e}"))
}

fn forget(folder: &ServiceFolder) -> Result<(), String> {
    weft_folders::remove(&folder.path().join(RESTORING))
        .map_err(|e| format!("cannot forget how it was restored: {e}"))
}

impl Running {
    /// A work ended: one that restored the service left nothing, and what any other left is removed at once.
    pub(super) fn tidy_after(&mut self, service: &AgentService, end: &WorkEnd, runs: bool, now: Instant) {
        self.works.tidies = Again::default();
        // Where it cannot be forgotten, the next look runs the words, which then find nothing to remove.
        if !matches!(end, WorkEnd::Restored) || forget(&self.folder).is_err() {
            self.tidy_restore(service, runs, now);
        }
    }

    /// Removes what a restore that did not end well left in the service, once that listens: tried again until it is gone,
    /// or the next restore, which begins by doing the same, has begun. Only while no work is under way.
    pub(super) fn tidy_restore(&mut self, service: &AgentService, runs: bool, now: Instant) {
        if !self.works.tidies.is_due(now) {
            return;
        }
        let listens = runs && matches!(self.said, Some(Stands::Running { .. }));
        let gone = match noted(&self.folder) {
            Ok(Some(words)) if listens => self.tidied(service, &words),
            Ok(_) => return,
            Err(why) => Err(why),
        };
        match gone {
            Ok(()) => {
                self.works.tidies = Again::default();
                tracing::info!(service = self.id, "what a restore left in a service is gone");
            }
            Err(reason) => {
                self.works.tidies.failed(now);
                tracing::warn!(service = self.id, %reason, "what a restore left in a service is still there, trying again within a minute");
            }
        }
    }

    fn tidied(&self, service: &AgentService, words: &[String]) -> Result<(), String> {
        // With a dump there, these words would restore it.
        backing_up::remove_dumps(&self.folder)?;
        let ran = self.apps.runtime().run_in(&self.id, words, TIDIED_WITHIN).map_err(|e| e.to_string())?;
        if ran.exit_code == Some(NOTHING_TO_RESTORE) {
            return forget(&self.folder);
        }
        let how =
            ran.exit_code.map_or_else(|| "was stopped".to_owned(), |code| format!("exited with code {code}"));
        Err(said_with(format!("its command {how}"), &quoted(service, ran.output_tail)))
    }
}

#[cfg(test)]
#[path = "restoring_tests.rs"]
mod tests;
