//! What `weft deploy --folder` sends (decision 0096): the folder's files as a gzipped tar under `build/`. In a git
//! checkout they are what `git add -A` would commit (the tracked files as they are on disk and the untracked ones git
//! does not ignore); anywhere else, or where git would take nothing (a build's output it ignores), every file but
//! `.git`, `node_modules`, `.weft` and `.env` files. A checkout git cannot read is refused, as nothing else knows what
//! it ignores. Links are packed as links, and nothing is packed from behind one; anything that is not a file or a link
//! is left out. A folder that packs to more than 100 MB is refused before anything is sent.

use std::collections::HashMap;
use std::ffi::OsStr;
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;

use flate2::Compression;
use flate2::write::GzEncoder;
use weft_contracts::{ApiError, ErrorCode};
use weft_domain::upload::MOST_PACKED;

use crate::git::git;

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
    let listed = git_files(folder)?.map(|listed| packable(folder, listed));
    let files = match listed {
        Some(files) if !files.is_empty() => files,
        _ => packable(folder, walk(folder).map_err(|error| unreadable(folder, &error))?),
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

/// What `git add -A` would commit in `folder`, by paths under it, those gone from the disk among them; none outside a
/// git checkout. In one, git has to answer: packing by another rule would send what `.gitignore` leaves out.
fn git_files(folder: &Path) -> Result<Option<Vec<PathBuf>>, ApiError> {
    let listed = git(folder)
        .args(["ls-files", "-z", "--cached", "--others", "--exclude-standard"])
        .stdin(Stdio::null())
        .output();
    let why = match listed {
        Ok(listed) if listed.status.success() => {
            let paths = listed.stdout.split(|byte| *byte == 0).filter(|path| !path.is_empty());
            let mut files: Vec<PathBuf> = paths.map(path_of).collect();
            files.sort();
            files.dedup();
            return Ok(Some(files));
        }
        Ok(refused) => String::from_utf8_lossy(&refused.stderr).trim().to_owned(),
        Err(error) => format!("git did not run: {error}"),
    };
    if !in_a_checkout(folder) {
        return Ok(None);
    }
    Err(invalid(format!(
        "cannot pack {}: it is in a git checkout, and git could not say which files it ignores, which are not to be \
         sent: {why}",
        folder.display()
    )))
}

/// Whether `folder`, or a folder above it, holds a `.git`: a repository, or the file that names a worktree's.
fn in_a_checkout(folder: &Path) -> bool {
    let whole = folder.canonicalize().unwrap_or_else(|_| folder.to_path_buf());
    whole.ancestors().any(|above| std::fs::symlink_metadata(above.join(".git")).is_ok())
}

#[cfg(unix)]
fn path_of(bytes: &[u8]) -> PathBuf {
    PathBuf::from(<OsStr as std::os::unix::ffi::OsStrExt>::from_bytes(bytes))
}

#[cfg(not(unix))]
fn path_of(bytes: &[u8]) -> PathBuf {
    PathBuf::from(String::from_utf8_lossy(bytes).into_owned())
}

/// Of `files`, each a path under `folder`, the files and links that are there, none of them behind a link: a folder on
/// the way that is one may lead anywhere on this machine, whatever git's index says was in it. A tracked file deleted on
/// disk is not there, and a submodule is a folder: neither is packed.
fn packable(folder: &Path, files: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut folders = HashMap::new();
    let mut there = |file: &Path| {
        file.components().all(|part| matches!(part, Component::Normal(_)))
            && file.parent().is_some_and(|within| real_folder(folder, within, &mut folders))
            && std::fs::symlink_metadata(folder.join(file)).is_ok_and(|it| it.is_file() || it.is_symlink())
    };
    files.into_iter().filter(|file| there(file)).collect()
}

/// Whether `inside` is a folder under `folder` with no link on the way; `known` holds those asked for before.
fn real_folder(folder: &Path, inside: &Path, known: &mut HashMap<PathBuf, bool>) -> bool {
    let Some(above) = inside.parent() else { return true };
    if let Some(known) = known.get(inside) {
        return *known;
    }
    let real = real_folder(folder, above, known)
        && std::fs::symlink_metadata(folder.join(inside)).is_ok_and(|it| it.is_dir());
    known.insert(inside.to_path_buf(), real);
    real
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
