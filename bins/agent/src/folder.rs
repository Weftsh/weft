//! A deploy from a folder (decision 0096): its archive fetched in place of a clone, from the team's bucket by the URL
//! the control plane signed for it or from the control plane itself, checked against its size and SHA-256 before it
//! is opened, and unpacked into the checkout: nothing outside it, no setuid bits, at most 1 GB and 100,000 entries,
//! so a small archive cannot fill the server. A folder that does not hold the project's root directory is taken as
//! that directory (someone deploying `apps/web` from inside it). The build then goes on as from a clone, with no
//! commit.

use std::io::Read;
use std::path::Path;
use std::time::Duration;

use weft_contracts::FolderArchive;
use weft_domain::{RepoRef, RepoToken, RootDirectory};
use weft_ports::{Fetched, Source, SourceError, Unread};
use weft_reach::Trust;

use crate::archive_open::Archive;
use crate::client::Client;

/// The most a folder's archive unpacks to.
const MOST_UNPACKED: u64 = 1 << 30;
/// The most entries it may hold.
const MOST_ENTRIES: usize = 100_000;
/// What the archive itself takes for one entry, at most, on average: its header, a long name's records and padding.
const ENTRY_TAKES: u64 = 4 << 10;
/// How long its fetch may take: 100 MB at a slow link's pace.
pub(crate) const FETCH_WITHIN: Duration = Duration::from_secs(600);

/// The folder a deploy was made from, taken in place of its repository.
pub(crate) struct FolderSource<'a> {
    pub(crate) client: &'a Client,
    pub(crate) archive: &'a FolderArchive,
    /// The project's root directory, where the folder goes when it does not hold it.
    pub(crate) root: Option<&'a RootDirectory>,
    /// Adds a line to the build's log.
    pub(crate) say: &'a dyn Fn(&str),
}

impl std::fmt::Debug for FolderSource<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FolderSource").field("archive", self.archive).finish_non_exhaustive()
    }
}

impl Source for FolderSource<'_> {
    fn fetch(
        &self,
        _repo: &RepoRef,
        _branch: &str,
        _commit: Option<&str>,
        _token: Option<&RepoToken>,
        into: &Path,
    ) -> Result<Fetched, SourceError> {
        let kept = crate::archive::beside(into, "upload.tar.gz");
        let fetched = if self.archive.url.starts_with('/') {
            self.client.folder(&self.archive.url, self.archive.bytes)
        } else {
            from_bucket(self.client.bucket_trust(), &self.archive.url, self.archive.bytes)
        };
        let unpacked = fetched.and_then(|archive| keep(&archive, self.archive, &kept)).and_then(|()| {
            let files = unpack(&kept, into)?;
            let nested = self.root.map(|root| nest(into, root)).transpose()?.flatten();
            Ok((files, nested))
        });
        let _ = std::fs::remove_file(&kept);
        let (files, nested) = unpacked.map_err(SourceError::Failed)?;
        let files = if files == 1 { "1 file".to_owned() } else { format!("{files} files") };
        (self.say)(&format!("unpacked the folder uploaded for this deploy: {files}"));
        if let Some(root) = nested {
            (self.say)(&format!(
                "the folder holds no {root}, so it is taken as the project's root directory, {root}"
            ));
        }
        // What a folder has in place of a commit (`Source`).
        Ok(Fetched::commit(""))
    }
}

/// What a person reads where the archive that arrived is not the one packed.
const NOT_IT: &str =
    "the folder's archive is not what was uploaded (its size or SHA-256 differs): deploy the folder again";

/// Writes `archive` to `path` once it is exactly what was packed.
fn keep(archive: &[u8], packed: &FolderArchive, path: &Path) -> Result<(), String> {
    let length = u64::try_from(archive.len()).unwrap_or(u64::MAX);
    if length != packed.bytes || weft_adapter_crypto::sha256_hex(archive) != packed.sha256 {
        return Err(NOT_IT.to_owned());
    }
    std::fs::write(path, archive).map_err(|e| format!("could not keep the folder's archive: {e}"))
}

/// The archive from the team's bucket, by its signed URL alone, at most `bytes`, its certificate taken as `trust` does.
pub(crate) fn from_bucket(trust: &Trust, url: &str, bytes: u64) -> Result<Vec<u8>, String> {
    let agent = trust.agent(|config| config.http_status_as_error(false).timeout_global(Some(FETCH_WITHIN)));
    // Never the URL in a log line: its query is the signature.
    let unreachable = |error: ureq::Error| match error {
        ureq::Error::BadUri(_) => {
            "could not reach the team's bucket: the URL it signed is not one".to_owned()
        }
        other => format!("could not reach the team's bucket: {other}"),
    };
    let mut answer = agent.get(url).call().map_err(unreachable)?;
    let status = answer.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(format!(
            "the team's bucket would not hand over the folder's archive ({status}): it goes once its build ends or \
             after an hour; deploy the folder again"
        ));
    }
    read_at_most(answer.body_mut().as_reader(), bytes)
}

/// What `reader` holds, refusing more than `bytes`: an archive is exactly its size.
pub(crate) fn read_at_most(reader: impl Read, bytes: u64) -> Result<Vec<u8>, String> {
    weft_ports::read_at_most(reader, bytes).map_err(|unread| match unread {
        Unread::TooLong(_) => NOT_IT.to_owned(),
        Unread::BrokenOff(e) => format!("the folder's archive was cut off: {e}"),
    })
}

/// Unpacks `archive` into `into` once it is within the limits, and says how many files and links it held.
fn unpack(archive: &Path, into: &Path) -> Result<usize, String> {
    let files = within_limits(archive)?;
    crate::archive::unpack_upload(archive, into).map_err(|e| format!("could not unpack the folder: {e}"))?;
    Ok(files)
}

/// Moves what `into` holds to `root` inside it when it holds no folder there, and says so with the root.
fn nest<'r>(into: &Path, root: &'r RootDirectory) -> Result<Option<&'r RootDirectory>, String> {
    let at = into.join(root.as_str());
    if std::fs::symlink_metadata(&at).is_ok_and(|found| found.is_dir()) {
        return Ok(None);
    }
    let staging = crate::archive::beside(into, "nesting");
    let moved = weft_folders::remove(&staging)
        .and_then(|()| std::fs::rename(into, &staging))
        .and_then(|()| at.parent().map_or(Ok(()), std::fs::create_dir_all))
        .and_then(|()| std::fs::rename(&staging, &at));
    moved.map_err(|e| format!("could not put the folder in the project's root directory, {root}: {e}"))?;
    Ok(Some(root))
}

/// How many files and links `archive` holds, read through once without writing anything; refused when it holds
/// more than `MOST_ENTRIES` entries or unpacks to more than `MOST_UNPACKED` bytes, or holds a sparse file, whose
/// size its header does not tell.
fn within_limits(archive: &Path) -> Result<usize, String> {
    within(archive, MOST_ENTRIES, MOST_UNPACKED)
}

fn within(archive: &Path, most_entries: usize, most_bytes: u64) -> Result<usize, String> {
    let unreadable = |e: std::io::Error| format!("the folder's archive cannot be read: {e}");
    let mut archive = Archive::open(archive).map_err(|e| e.to_string())?;
    let mut archived = archive.entries().map_err(unreadable)?;
    let (mut entries, mut bytes, mut files) = (0usize, 0u64, 0usize);
    // What it unpacks to with the names and records in it, which no file's size counts.
    let whole = u64::try_from(most_entries).unwrap_or(u64::MAX).saturating_mul(ENTRY_TAKES);
    let whole = whole.saturating_add(most_bytes);
    while let Some(entry) = archived.next() {
        let mut entry = entry.map_err(unreadable)?;
        entries += 1;
        let kind = entry.header().entry_type();
        if kind.is_gnu_sparse() {
            return Err("the folder's archive holds a sparse file, which Weft does not unpack".to_owned());
        }
        bytes = bytes.saturating_add(entry.size());
        if entries > most_entries || bytes > most_bytes || archived.read() > whole {
            return Err(
                "the folder unpacks to more than 1 GB or 100,000 files, more than a deploy from a folder may"
                    .to_owned(),
            );
        }
        if kind.is_file() || kind.is_symlink() {
            files += 1;
        }
        std::io::copy(&mut entry, &mut std::io::sink()).map_err(unreadable)?;
    }
    Ok(files)
}

#[cfg(test)]
#[path = "folder_tests.rs"]
mod tests;
