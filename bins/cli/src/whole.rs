//! Files the CLI keeps on someone's machine, each written to a new file beside its place and renamed into it. A link
//! found in its place, which a repository may have committed there, is replaced and never written through; two runs at
//! once never write the same new file; and a run cut short leaves the file as it was.

use std::fs::{File, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::path::Path;

use serde::Serialize;
use serde::de::DeserializeOwned;

/// For its owner alone: a token, or what may run on their machine.
const PRIVATE: u32 = 0o600;
/// For whoever the person's own umask lets read it, as any file they make.
pub(crate) const SHARED: u32 = 0o666;

/// Holds `bytes` at `path`.
pub(crate) fn write(path: &Path, mode: u32, bytes: &[u8]) -> io::Result<()> {
    write_with(path, mode, |file| file.write_all(bytes))
}

/// Holds at `path` what `fill` writes; nothing changes there when `fill` fails.
pub(crate) fn write_with<T>(
    path: &Path,
    mode: u32,
    fill: impl FnOnce(&mut File) -> io::Result<T>,
) -> io::Result<T> {
    let mut name = path.file_name().ok_or_else(|| io::Error::other("it names no file"))?.to_owned();
    let mut random = [0u8; 8];
    getrandom::fill(&mut random).map_err(|error| io::Error::other(error.to_string()))?;
    name.push(format!(".{:016x}.weft-part", u64::from_ne_bytes(random)));
    let part = path.with_file_name(name);
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, mode);
    #[cfg(not(unix))]
    let _ = mode;
    let mut file = options.open(&part)?;
    let written = fill(&mut file).and_then(|filled| std::fs::rename(&part, path).map(|()| filled));
    if written.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    written
}

/// What the CLI keeps in its config folder at `path`, for its owner alone.
pub(crate) fn write_json(path: &Path, kept: &impl Serialize) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    write(path, PRIVATE, &serde_json::to_vec_pretty(kept).map_err(io::Error::other)?)
}

/// What [`write_json`] kept at `path`, and nothing where nothing was kept. A file that is there and cannot be read or
/// understood is an error that names it, never the same as none.
pub(crate) fn read_json<T: DeserializeOwned + Default>(path: &Path) -> io::Result<T> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        // Nothing there, or a folder on the way that is no folder (`HOME=/dev/null`).
        Err(gone) if matches!(gone.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
            return Ok(T::default());
        }
        Err(error) => return Err(io::Error::new(error.kind(), format!("{}: {error}", path.display()))),
    };
    // Where it is broken, and not the parser's own words, which may quote a token.
    serde_json::from_slice(&bytes).map_err(|error| {
        let (line, column) = (error.line(), error.column());
        io::Error::other(format!(
            "{} is not as `weft` wrote it (line {line}, column {column}): mend it or remove it",
            path.display()
        ))
    })
}

#[cfg(test)]
mod tests {
    use weft_testkit::TempDir;

    use super::*;

    fn names(dir: &TempDir) -> Vec<String> {
        std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect()
    }

    #[test]
    fn leaves_the_file_as_it_was_and_nothing_beside_it_when_writing_fails() {
        let dir = TempDir::new("whole");
        let path = dir.path().join("kept.json");
        write(&path, SHARED, b"first").unwrap();
        let cut = write_with(&path, SHARED, |file| {
            file.write_all(b"half")?;
            Err::<(), _>(io::Error::other("cut short"))
        });
        assert!(cut.is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"first");
        assert_eq!(names(&dir), ["kept.json"]);
    }

    #[cfg(unix)]
    #[test]
    fn replaces_a_link_and_never_writes_through_it() {
        use std::os::unix::fs::PermissionsExt;
        let dir = TempDir::new("whole-link");
        let (path, theirs) = (dir.path().join("kept.json"), dir.path().join("theirs"));
        std::fs::write(&theirs, "theirs").unwrap();
        std::os::unix::fs::symlink(&theirs, &path).unwrap();
        write(&path, PRIVATE, b"ours").unwrap();
        assert_eq!(std::fs::read(&theirs).unwrap(), b"theirs");
        let kept = std::fs::symlink_metadata(&path).unwrap();
        assert!(kept.is_file() && kept.permissions().mode() & 0o777 == 0o600);
    }
}
