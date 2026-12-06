//! What `weft deploy --folder` sends (decision 0096): the folder's files as a gzipped tar under `build/`. In a git
//! checkout they are what `git add -A` would commit (the tracked files as they are on disk and the untracked ones git
//! does not ignore); anywhere else, or where git would take nothing (a build's output it ignores), every file but
//! `.git`, `node_modules`, `.weft` and `.env` files. Links are packed as links; anything that is not a file or a link
//! is left out. A folder that packs to more than 100 MB is refused before anything is sent.

use std::ffi::OsStr;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use flate2::Compression;
use flate2::write::GzEncoder;
use weft_contracts::{ApiError, ErrorCode};
use weft_domain::upload::MOST_PACKED;

/// Where the files are in the archive, as Weft packs a build (decision 0079).
const BUILD: &str = "build";

/// Left out of a folder git does not choose for, at any depth, with `.env` and `.env.*` files.
const LEFT_OUT: [&str; 3] = [".git", "node_modules", ".weft"];

/// A folder, packed.
#[derive(Debug)]
pub(crate) struct Packed {
    pub archive: Vec<u8>,
    pub files: usize,
}

/// Packs `folder`, refusing one that packs to more than 100 MB.
pub(crate) fn pack(folder: &Path) -> Result<Packed, ApiError> {
    pack_within(folder, MOST_PACKED)
}

fn pack_within(folder: &Path, most: u64) -> Result<Packed, ApiError> {
    let found = std::fs::metadata(folder).map_err(|error| unreadable(folder, &error))?;
    if !found.is_dir() {
        return Err(invalid(format!("{} is not a folder", folder.display())));
    }
    let files = match git_files(folder) {
        Some(files) if !files.is_empty() => files,
        _ => walk(folder).map_err(|error| unreadable(folder, &error))?,
    };
    if files.is_empty() {
        return Err(invalid(format!("there is nothing to deploy in {}", folder.display())));
    }
    let mut tar =
        tar::Builder::new(GzEncoder::new(Capped { bytes: Vec::new(), most }, Compression::default()));
    tar.follow_symlinks(false);
    for file in &files {
        tar.append_path_with_name(folder.join(file), Path::new(BUILD).join(file))
            .map_err(|error| failed(folder, &folder.join(file), &error))?;
    }
    let capped =
        tar.into_inner().and_then(GzEncoder::finish).map_err(|error| failed(folder, folder, &error))?;
    Ok(Packed { archive: capped.bytes, files: files.len() })
}

/// What `git add -A` would commit in `folder`, by paths under it; none when it is not in a git checkout or git
/// cannot be run.
fn git_files(folder: &Path) -> Option<Vec<PathBuf>> {
    let listed = Command::new("git")
        .arg("-C")
        .arg(folder)
        .args(["ls-files", "-z", "--cached", "--others", "--exclude-standard"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|listed| listed.status.success())?;
    let mut files: Vec<PathBuf> =
        listed.stdout.split(|byte| *byte == 0).filter(|path| !path.is_empty()).map(path_of).collect();
    files.sort();
    files.dedup();
    // A tracked file deleted on disk is listed still, and a submodule as its folder: neither is packed.
    files.retain(|file| packable(&folder.join(file)));
    Some(files)
}

#[cfg(unix)]
fn path_of(bytes: &[u8]) -> PathBuf {
    PathBuf::from(<OsStr as std::os::unix::ffi::OsStrExt>::from_bytes(bytes))
}

#[cfg(not(unix))]
fn path_of(bytes: &[u8]) -> PathBuf {
    PathBuf::from(String::from_utf8_lossy(bytes).into_owned())
}

/// A file or a link, never followed.
fn packable(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|found| found.is_file() || found.is_symlink())
}

/// Every file and link under `folder` but what `LEFT_OUT` and `.env` files name, by paths under it, in order.
fn walk(folder: &Path) -> io::Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    let mut pending = vec![PathBuf::new()];
    while let Some(inside) = pending.pop() {
        for entry in std::fs::read_dir(folder.join(&inside))? {
            let entry = entry?;
            if left_out(&entry.file_name()) {
                continue;
            }
            let path = inside.join(entry.file_name());
            // Not followed: a link to a folder is packed as the link.
            let kind = entry.file_type()?;
            if kind.is_dir() {
                pending.push(path);
            } else if kind.is_file() || kind.is_symlink() {
                found.push(path);
            }
        }
    }
    found.sort();
    Ok(found)
}

fn left_out(name: &OsStr) -> bool {
    let name = name.to_string_lossy();
    LEFT_OUT.contains(&name.as_ref()) || name == ".env" || name.starts_with(".env.")
}

/// An archive held in memory that refuses to grow past `most` bytes.
struct Capped {
    bytes: Vec<u8>,
    most: u64,
}

impl Write for Capped {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let after = self.bytes.len().saturating_add(buf.len());
        if u64::try_from(after).unwrap_or(u64::MAX) > self.most {
            return Err(io::Error::new(io::ErrorKind::FileTooLarge, "the archive is too large"));
        }
        self.bytes.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn failed(folder: &Path, path: &Path, error: &io::Error) -> ApiError {
    if error.kind() == io::ErrorKind::FileTooLarge {
        return invalid(format!(
            "{} packs to more than 100 MB, the most a deploy from a folder sends: leave out what need not ship (in a \
             git checkout, with .gitignore), or deploy from the repository",
            folder.display()
        ));
    }
    unreadable(path, error)
}

fn unreadable(path: &Path, error: &io::Error) -> ApiError {
    invalid(format!("cannot pack {}: {error}", path.display()))
}

fn invalid(message: String) -> ApiError {
    ApiError::new(ErrorCode::InvalidInput, message)
}

#[cfg(test)]
#[path = "folder_tests.rs"]
mod tests;
