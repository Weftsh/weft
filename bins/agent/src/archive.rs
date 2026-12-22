//! A build as one file (decision 0046): `weft.json`, which says what was built (the commit, what it says of itself,
//! and the deploy spec it followed), then the build's checkout under `build/`, without `.git`, gzipped tar. Modes and symbolic links are
//! kept as they are (a package manager's links and executables work after unpacking), and nothing in an archive
//! is written outside the folder it is unpacked into. A project's build cache (decision 0079) is packed the same way,
//! with no `weft.json`. What the team's bucket gives back is unpacked only once it is `Checked` (decision 0227).

use std::fs::File;
use std::io::{BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};

use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use serde::{Deserialize, Serialize};
use weft_domain::{CommitNote, DeploySpec};

use crate::sealed::Checked;

const MANIFEST: &str = "weft.json";
const BUILD: &str = "build";
/// The most a manifest may be: a build output's spec holds every route and function of it.
const LARGEST_MANIFEST: u64 = 32 << 20;

/// What a build was made from: its commit, none for a folder, and what that commit says of itself (decision 0141),
/// which its running app is told wherever it runs.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Made {
    pub(crate) commit: Option<String>,
    /// None from an agent from before decision 0141.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) note: Option<CommitNote>,
}

/// What an archive says was built.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Built {
    pub(crate) commit: Option<String>,
    /// None from an agent from before decision 0141.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) note: Option<CommitNote>,
    pub(crate) spec: DeploySpec,
}

impl Built {
    pub(crate) fn made(&self) -> Made {
        Made { commit: self.commit.clone(), note: self.note.clone() }
    }
}

/// Packs `workdir`, all but `.git`, and `built` into a new file at `archive`.
pub(crate) fn pack(workdir: &Path, built: &Built, archive: &Path) -> std::io::Result<()> {
    pack_with(workdir, Some(built), archive)
}

/// Packs everything in `folder` but `.git`, with nothing to say what was built: a build cache.
pub(crate) fn pack_folder(folder: &Path, archive: &Path) -> std::io::Result<()> {
    pack_with(folder, None, archive)
}

/// The manifest of `built`, refused where it is more than the `most` it would be read back at: a build kept with one
/// could never be taken.
fn manifest_of(built: &Built, most: u64) -> std::io::Result<Vec<u8>> {
    let manifest = serde_json::to_vec(built).map_err(std::io::Error::other)?;
    if manifest.len() as u64 > most {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("its deploy configuration is more than {most} bytes"),
        ));
    }
    Ok(manifest)
}

fn pack_with(workdir: &Path, built: Option<&Built>, archive: &Path) -> std::io::Result<()> {
    let gzip = GzEncoder::new(BufWriter::new(File::create(archive)?), Compression::fast());
    let mut tar = tar::Builder::new(gzip);
    tar.follow_symlinks(false);
    if let Some(built) = built {
        let manifest = manifest_of(built, LARGEST_MANIFEST)?;
        let mut header = tar::Header::new_gnu();
        header.set_size(manifest.len() as u64);
        header.set_mode(0o600);
        header.set_cksum();
        tar.append_data(&mut header, MANIFEST, manifest.as_slice())?;
    }
    let mut entries: Vec<_> = std::fs::read_dir(workdir)?.collect::<Result<_, _>>()?;
    entries.sort_by_key(std::fs::DirEntry::file_name);
    for entry in entries.into_iter().filter(|entry| entry.file_name() != ".git") {
        let inside = Path::new(BUILD).join(entry.file_name());
        if entry.file_type()?.is_dir() {
            tar.append_dir_all(&inside, entry.path())?;
        } else {
            tar.append_path_with_name(entry.path(), &inside)?;
        }
    }
    let mut file = tar.into_inner()?.finish()?;
    file.flush()?;
    file.into_inner().map_err(std::io::IntoInnerError::into_error)?.sync_all()
}

impl Checked {
    /// Unpacks a build packed by `pack` into `workdir`, which it replaces whole, and says what was built. An archive
    /// that is not one of Weft's leaves `workdir` as it was.
    pub(crate) fn unpack_build(self, workdir: &Path) -> std::io::Result<Built> {
        unpack(self.path(), workdir)
    }

    /// Unpacks a folder packed by `pack_folder` into `folder`, which it replaces whole.
    pub(crate) fn unpack_folder(self, folder: &Path) -> std::io::Result<()> {
        unpack_folder(self.path(), folder)
    }
}

fn unpack(archive: &Path, workdir: &Path) -> std::io::Result<Built> {
    unpack_with(archive, workdir, Modes::AsPacked, read_manifest)
}

fn unpack_folder(archive: &Path, folder: &Path) -> std::io::Result<()> {
    unpack_with(archive, folder, Modes::AsPacked, |_| Ok(()))
}

/// Unpacks a folder someone uploaded to deploy (decision 0096) into `folder`, which it replaces whole: as
/// `unpack_folder`, but keeping only each file's read, write and execute bits, never a setuid, setgid or sticky one,
/// and every folder 0755, as git would check it out.
pub fn unpack_upload(archive: &Path, folder: &Path) -> std::io::Result<()> {
    unpack_with(archive, folder, Modes::Plain, |_| Ok(()))
}

/// Which of an entry's mode bits are kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Modes {
    AsPacked,
    Plain,
}

fn unpack_with<T>(
    archive: &Path,
    workdir: &Path,
    modes: Modes,
    read: impl FnOnce(&Path) -> std::io::Result<T>,
) -> std::io::Result<T> {
    let staging = beside(workdir, "unpacking");
    let _ = crate::tree::remove(&staging);
    std::fs::create_dir_all(&staging)?;
    let unpacked = unpack_into(archive, &staging, modes).and_then(|()| read(&staging)).and_then(|built| {
        // A real folder, never a link: `build` renamed into place as a link to `/etc` would serve `/etc`.
        let build = staging.join(BUILD);
        match std::fs::symlink_metadata(&build) {
            Ok(found) if found.is_dir() => {}
            Ok(_) => return Err(not_weft(&format!("its {BUILD} is not a folder"))),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => std::fs::create_dir_all(&build)?,
            Err(error) => return Err(error),
        }
        match crate::tree::remove(workdir) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        std::fs::rename(&build, workdir)?;
        Ok(built)
    });
    let _ = crate::tree::remove(&staging);
    unpacked
}

fn unpack_into(archive: &Path, staging: &Path, modes: Modes) -> std::io::Result<()> {
    let mut tar = tar::Archive::new(GzDecoder::new(BufReader::new(File::open(archive)?)));
    // Not kept, the mode is masked to its lowest nine bits.
    tar.set_preserve_permissions(modes == Modes::AsPacked);
    // Entries that would land outside `staging` (`../`, an absolute path, through a link) are not written.
    let unpacked = tar.unpack(staging);
    if modes == Modes::Plain {
        // Git keeps no folder's mode: an upload's folders are a checkout's, the agent's to list, change and remove
        // and its build's to read, whatever their entries said (one its owner could not list was left behind).
        crate::tree::set_folders(staging, 0o755);
    }
    unpacked
}

fn read_manifest(staging: &Path) -> std::io::Result<Built> {
    let manifest = staging.join(MANIFEST);
    if !std::fs::symlink_metadata(&manifest).is_ok_and(|found| found.is_file()) {
        return Err(not_weft(&format!("it has no {MANIFEST}")));
    }
    serde_json::from_slice(&std::fs::read(manifest)?).map_err(|e| not_weft(&format!("its {MANIFEST}: {e}")))
}

fn not_weft(why: &str) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidData, format!("not a build Weft kept: {why}"))
}

/// A hidden path beside `path`, for `what`.
pub(crate) fn beside(path: &Path, what: &str) -> PathBuf {
    let name = path.file_name().map(|name| name.to_string_lossy()).unwrap_or_default();
    path.with_file_name(format!(".{name}.{what}"))
}

/// Removes what an agent stopped mid-way left beside the builds here and their caches: archives half fetched, packed or
/// unpacked, each at a hidden path as `beside` names it. Nothing else removes them, and once they fill the disk no work
/// starts that would.
pub(crate) fn clear_unfinished(data_dir: &Path) {
    let projects = ["builds", "cache"].map(|kept| std::fs::read_dir(data_dir.join(kept)));
    for project in projects.into_iter().flatten().flatten().flatten() {
        for left in std::fs::read_dir(project.path()).into_iter().flatten().flatten() {
            if left.file_name().to_string_lossy().starts_with('.') {
                let folder = left.file_type().is_ok_and(|kind| kind.is_dir());
                let path = left.path();
                drop(if folder { crate::tree::remove(&path) } else { std::fs::remove_file(&path) });
            }
        }
    }
}

#[cfg(test)]
#[path = "archive_tests.rs"]
mod tests;
