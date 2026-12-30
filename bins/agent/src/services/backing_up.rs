//! One backup of a service: its template's command writes a dump in the running service, and that goes to the team's own
//! bucket. It is said to be there only once the bucket has taken the whole file whose size and SHA-256 are said.
//!
//! The container may write in the folder its dumps are in, so what it left there is moved out of its reach before it is
//! looked at: a link in the dump's place would send a file of the agent's own.

use std::fs::{DirBuilder, File};
use std::io::ErrorKind;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use rustix::fs::OFlags;
use weft_adapter_crypto::{sha256_hex, sha256_of};

use super::doing::Doing;
use super::folders::ServiceFolder;
use super::running::DUMPS;
use super::saying::WorkEnd;

/// The most S3 takes as one object, as `weft-adapter-s3` sends each.
const LARGEST: u64 = 5 << 30;

/// Where one work's dump is. It goes with this, however the work ended.
pub(super) struct Dump {
    written: PathBuf,
    sending: PathBuf,
}

impl Dump {
    pub(super) fn of(folder: &ServiceFolder, work: &str) -> Self {
        // An id is whatever the control plane says: its digest names a file, and nothing else.
        let name = sha256_hex(work.as_bytes());
        Self { written: folder.dumps().join(&name), sending: folder.sending().join(name) }
    }

    /// The dump of a restore that the service reads at `path` as it starts.
    pub(super) fn read_at(folder: &ServiceFolder, work: &str, path: PathBuf) -> Self {
        Self { written: path, sending: folder.sending().join(sha256_hex(work.as_bytes())) }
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

    /// Where one that comes from the bucket is until it was looked at, in a folder that is there.
    pub(super) fn coming(&self) -> Result<&Path, String> {
        self.readied().map_err(|e| format!("cannot make a folder for the dump: {e}"))?;
        Ok(&self.sending)
    }

    /// Puts what came where the command reads it, in place of whatever the container left there.
    pub(super) fn handed_over(&self) -> Result<(), String> {
        std::fs::rename(&self.sending, &self.written)
            .map_err(|e| format!("cannot hand the dump to the service: {e}"))
    }

    /// Makes the folder it is sent from, and never the service's own: that one is gone once the service was deleted.
    fn readied(&self) -> std::io::Result<()> {
        let Some(folder) = self.sending.parent() else { return Ok(()) };
        match DirBuilder::new().mode(0o700).create(folder) {
            Err(error) if error.kind() == ErrorKind::AlreadyExists => Ok(()),
            made => made,
        }
    }

    /// Takes what the command wrote out of the container's reach, for the agent's user alone.
    fn taken(&self) -> Result<&Path, String> {
        let cannot = |e: std::io::Error| format!("cannot take the dump to send it: {e}");
        self.readied().map_err(cannot)?;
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
/// sent. One that is still being sent takes no room any more either.
pub(super) fn remove_dumps(folder: &ServiceFolder) -> Result<(), String> {
    let sent = being_sent(folder);
    let written = match std::fs::read_dir(folder.dumps()) {
        Err(error) if error.kind() == ErrorKind::NotFound => None,
        found => Some(found.map_err(|e| format!("cannot look for dumps: {e}"))?),
    };
    let written = written.into_iter().flatten().map(|entry| entry.map(|entry| entry.path()));
    let sending = std::iter::once(Ok(folder.sending()));
    written
        .chain(sending)
        .try_for_each(|path| weft_folders::remove(&path?))
        // Emptied once it is gone, or what is sent next could be the empty file.
        .and_then(|()| sent.iter().try_for_each(|dump| dump.set_len(0)))
        .map_err(|e| format!("cannot remove a dump: {e}"))
}

/// The dumps on their way, open: whoever sends one holds its room until it is through, also once its name is gone.
fn being_sent(folder: &ServiceFolder) -> Vec<File> {
    let paths = std::fs::read_dir(folder.sending()).into_iter().flatten().flatten().map(|entry| entry.path());
    // What the container left in a dump's place may be a link, which leads to a file that is not its own, or a pipe,
    // whose opening waits.
    let flags = (OFlags::NOFOLLOW | OFlags::NONBLOCK).bits().cast_signed();
    let open = |path: PathBuf| File::options().write(true).custom_flags(flags).open(path).ok();
    paths.filter_map(open).filter(|dump| dump.metadata().is_ok_and(|is| is.is_file())).collect()
}

/// Why the dump at `path` cannot go to the bucket, once it is too large for that.
pub(super) fn too_large(path: &Path) -> Option<String> {
    let is = std::fs::symlink_metadata(path).is_ok_and(|dump| dump.len() > LARGEST);
    is.then(|| format!("the dump is larger than {} GB, the most one object may be", LARGEST >> 30))
}

#[expect(clippy::needless_pass_by_value, reason = "its dump is off the disk before there is an end to tell")]
pub(super) fn backed_up(doing: Doing) -> Result<WorkEnd, String> {
    doing.ran(doing.limit)?;
    let dump = doing.dump.taken()?;
    if let Some(why) = too_large(dump) {
        return Err(why);
    }
    let (sha256, bytes) =
        File::open(dump).and_then(sha256_of).map_err(|e| format!("cannot read the dump: {e}"))?;
    (doing.buckets)(&doing.bucket)
        .and_then(|bucket| bucket.put_file(&doing.object, dump))
        .map_err(|e| format!("the dump is not in the bucket: {e}"))?;
    Ok(WorkEnd::BackedUp { bytes, sha256 })
}

#[cfg(test)]
#[path = "backing_up_tests.rs"]
mod tests;
