//! Reads a file the agent keeps to remember what already happened. One that is there and cannot be read is not one that
//! was never written: whoever asks says what it means then.

use std::io::ErrorKind;
use std::path::Path;

/// What the file at `path` holds, none if there is no such file, or why it cannot be read.
pub(crate) fn read_if_there(path: &Path) -> std::io::Result<Option<Vec<u8>>> {
    match std::fs::read(path) {
        Ok(held) => Ok(Some(held)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use weft_testkit::TempDir;

    use super::*;

    /// Puts a file at `path` that is there and cannot be read, by root neither: a link that points to itself.
    pub(crate) fn unreadable(path: &Path) {
        let _ = std::fs::remove_file(path);
        std::os::unix::fs::symlink(path, path).unwrap();
    }

    #[test]
    fn a_file_that_cannot_be_read_is_not_one_that_is_not_there() {
        let data = TempDir::new("agent-kept-file");
        let path = data.path().join("kept");
        assert_eq!(read_if_there(&path).unwrap(), None);
        std::fs::write(&path, "what happened").unwrap();
        assert_eq!(read_if_there(&path).unwrap().as_deref(), Some(b"what happened".as_slice()));
        unreadable(&path);
        assert!(read_if_there(&path).is_err());
    }
}
