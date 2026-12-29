//! One backup of a service: its template's command writes a dump in the running service, and that goes to the team's own
//! bucket. It is said to be there only once the bucket has taken the whole file whose size and SHA-256 are said.
//!
//! The container may write in the folder its dumps are in, so what it left there is moved out of its reach before it is
//! looked at: a link in the dump's place would send a file of the agent's own.

use std::fs::{DirBuilder, File};
use std::io::ErrorKind;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use weft_adapter_crypto::{sha256_hex, sha256_of};
use weft_contracts::{AgentBucket, AgentService};
use weft_domain::ObjectKey;

use super::folders::ServiceFolder;
use super::restarting::{quoted, said_with};
use super::running::DUMPS;
use super::saying::WorkEnd;
use super::work::END_CAME;
use crate::apps::Apps;
use crate::shelf::Opener;

/// The most S3 takes as one object, as `weft-adapter-s3` sends each.
const LARGEST: u64 = 5 << 30;
/// Where a dump is on its way to the bucket, beside the folder it was written in and out of the container's reach.
const SENDING: &str = "sending";

/// Where one work's dump is. It goes with this, however the work ended.
pub(super) struct Dump {
    written: PathBuf,
    sending: PathBuf,
}

impl Dump {
    pub(super) fn of(folder: &ServiceFolder, work: &str) -> Self {
        // An id is whatever the control plane says: its digest names a file, and nothing else.
        let name = sha256_hex(work.as_bytes());
        Self { written: folder.dumps().join(&name), sending: folder.path().join(SENDING).join(name) }
    }

    /// Where the command writes it, on the server.
    pub(super) fn written(&self) -> &Path {
        &self.written
    }

    /// The same in the container.
    pub(super) fn inside(&self) -> String {
        let name = self.written.file_name().unwrap_or_default();
        Path::new(DUMPS).join(name).display().to_string()
    }

    /// Takes what the command wrote out of the container's reach, for the agent's user alone.
    fn taken(&self) -> Result<&Path, String> {
        let cannot = |e: std::io::Error| format!("cannot take the dump to send it: {e}");
        if let Some(folder) = self.sending.parent() {
            DirBuilder::new().recursive(true).mode(0o700).create(folder).map_err(cannot)?;
        }
        std::fs::rename(&self.written, &self.sending).map_err(|error| match error.kind() {
            ErrorKind::NotFound => "its command ended well and wrote no dump".to_owned(),
            _ => cannot(error),
        })?;
        match std::fs::symlink_metadata(&self.sending).map_err(cannot)?.is_file() {
            true => Ok(&self.sending),
            false => Err("what its command wrote is no file".to_owned()),
        }
    }
}

impl Drop for Dump {
    fn drop(&mut self) {
        for path in [&self.written, &self.sending] {
            if let Err(error) = weft_folders::remove(path) {
                tracing::warn!(path = %path.display(), %error, "a dump of a service is still on the disk");
            }
        }
    }
}

/// Removes every dump of the service from the disk: from where it is written first, as one goes from there to where it is
/// sent.
pub(super) fn remove_dumps(folder: &ServiceFolder) -> Result<(), String> {
    let written = match std::fs::read_dir(folder.dumps()) {
        Err(error) if error.kind() == ErrorKind::NotFound => None,
        found => Some(found.map_err(|e| format!("cannot look for dumps: {e}"))?),
    };
    let written = written.into_iter().flatten().map(|entry| entry.map(|entry| entry.path()));
    let sending = std::iter::once(Ok(folder.path().join(SENDING)));
    written
        .chain(sending)
        .try_for_each(|path| weft_folders::remove(&path?))
        .map_err(|e| format!("cannot remove a dump: {e}"))
}

/// Why the dump at `path` cannot go to the bucket, once it is too large for that.
pub(super) fn too_large(path: &Path) -> Option<String> {
    let is = std::fs::symlink_metadata(path).is_ok_and(|dump| dump.len() > LARGEST);
    is.then(|| format!("the dump is larger than {} GB, the most one object may be", LARGEST >> 30))
}

pub(super) struct BackingUp {
    pub(super) service: AgentService,
    pub(super) bucket: AgentBucket,
    pub(super) object: ObjectKey,
    pub(super) command: Vec<String>,
    /// How long the command may run.
    pub(super) limit: Duration,
    pub(super) dump: Dump,
    /// Set while the command runs.
    pub(super) writes: Arc<AtomicBool>,
    pub(super) apps: Arc<Apps>,
    pub(super) buckets: Opener,
}

impl BackingUp {
    pub(super) fn run(self) -> WorkEnd {
        self.backed_up().unwrap_or_else(|why| WorkEnd::Failed { why })
    }

    fn backed_up(&self) -> Result<WorkEnd, String> {
        let ran = self.apps.runtime().run_in(&self.service.id, &self.command, self.limit);
        self.writes.store(false, Ordering::SeqCst);
        let ran = ran.map_err(|e| e.to_string())?;
        if ran.timed_out {
            return Err(END_CAME.to_owned());
        }
        if !ran.succeeded {
            let how = ran
                .exit_code
                .map_or_else(|| "was killed".to_owned(), |code| format!("exited with code {code}"));
            return Err(said_with(format!("its command {how}"), &quoted(&self.service, ran.output_tail)));
        }
        let dump = self.dump.taken()?;
        if let Some(why) = too_large(dump) {
            return Err(why);
        }
        let (sha256, bytes) =
            File::open(dump).and_then(sha256_of).map_err(|e| format!("cannot read the dump: {e}"))?;
        (self.buckets)(&self.bucket)
            .and_then(|bucket| bucket.put_file(&self.object, dump))
            .map_err(|e| format!("the dump is not in the bucket: {e}"))?;
        Ok(WorkEnd::BackedUp { bytes, sha256 })
    }
}

#[cfg(test)]
#[path = "backing_up_tests.rs"]
mod tests;
