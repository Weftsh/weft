//! A folder nobody else may open, for files a program hands another (build arguments, a package to install, a log read
//! once): `/tmp` is every user's on the server, and a name there that can be guessed may be taken before it is used, by
//! a link to somewhere else or a file whose owner reads and changes what is written to it. So the name holds 128 bits
//! from the system's randomness, the folder is made whole and closed in one step that fails when anything has its name
//! (`mkdir`, never `mkdir -p`), and it goes, with what is in it, on every way out.
//!
//! The Rust rule pack's `shared-temp-folder` keeps `std::env::temp_dir` to this file.

use std::io::Read;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};

/// A folder of this process's own (`0700`), removed with all it holds when dropped.
#[derive(Debug)]
pub struct PrivateDir(PathBuf);

impl PrivateDir {
    /// In the system's temporary folder, its name starting with `what`.
    pub fn new(what: &str) -> std::io::Result<Self> {
        Self::in_folder(&std::env::temp_dir(), what)
    }

    /// In `parent`, which is there already.
    pub fn in_folder(parent: &Path, what: &str) -> std::io::Result<Self> {
        let path = parent.join(format!("{what}-{}", unguessable()?));
        std::fs::DirBuilder::new().mode(0o700).create(&path)?;
        Ok(Self(path))
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.0
    }

    /// The path of `name` in it.
    #[must_use]
    pub fn join(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for PrivateDir {
    fn drop(&mut self) {
        // What cannot be removed stays closed to everyone else.
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// 128 bits of the system's randomness, in hexadecimal.
fn unguessable() -> std::io::Result<String> {
    let mut bytes = [0_u8; 16];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    #[test]
    fn makes_a_folder_nobody_else_can_open_or_foresee_and_removes_it() {
        let dir = PrivateDir::new("weft-private").unwrap();
        let mode = std::fs::metadata(dir.path()).unwrap().permissions().mode();
        assert_eq!(mode & 0o7777, 0o700);
        let another = PrivateDir::new("weft-private").unwrap();
        assert_ne!(dir.path(), another.path(), "no name is used twice, or follows from another");
        let name = dir.path().file_name().unwrap().to_str().unwrap();
        assert_eq!(name.strip_prefix("weft-private-").map(str::len), Some(32), "{name}");
        let path = dir.path().to_path_buf();
        std::fs::write(dir.join("held"), "x").unwrap();
        drop(dir);
        assert!(!path.exists());
    }

    /// Never a folder that was there, nor one made on the way: whoever made it may read what is put in it.
    #[test]
    fn makes_no_folder_above_it() {
        let dir = PrivateDir::new("weft-private").unwrap();
        assert!(PrivateDir::in_folder(&dir.join("missing"), "x").is_err());
        assert!(!dir.join("missing").exists());
    }
}
