//! Scratch directories that clean up after themselves, even after a program a test ran mounted something inside one.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// A fresh directory under the system temp dir, removed when dropped.
#[derive(Debug)]
pub struct TempDir(PathBuf);

impl TempDir {
    pub fn new(label: &str) -> Self {
        Self::within(&std::env::temp_dir(), label)
    }

    /// A fresh directory in `base`, removed when dropped.
    pub fn within(base: &Path, label: &str) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Self::numbered(base, label, &NEXT)
    }

    /// The first of `base`'s `weft-<label>-<pid>-<n>` that is made afresh, `n` taken from `next`. A process gone long ago
    /// had the same id when its leftover is found at a name; it is taken away, and a name still held by what cannot be
    /// (a mount nobody took down, say) is passed over: a test never starts in what another left.
    fn numbered(base: &Path, label: &str, next: &AtomicU64) -> Self {
        std::fs::create_dir_all(base).expect("create a temp dir's parent");
        loop {
            let path = base.join(format!(
                "weft-{label}-{}-{}",
                std::process::id(),
                next.fetch_add(1, Ordering::Relaxed)
            ));
            gone(&path);
            match std::fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => panic!("cannot create a temp dir at {}: {error}", path.display()),
            }
        }
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        gone(&self.0);
    }
}

/// Takes `path` away with all it holds: first, lazily and deepest first, whatever is mounted inside it (runsc mounts a
/// network namespace in its state folder), which would otherwise keep it and everything in it for good.
fn gone(path: &Path) {
    if let Ok(mounts) = std::fs::read_to_string("/proc/self/mountinfo") {
        let mut inside: Vec<&str> = mounts
            .lines()
            .filter_map(|line| line.split(' ').nth(4))
            .filter(|at| Path::new(at).starts_with(path))
            .collect();
        inside.sort_by_key(|at| std::cmp::Reverse(at.len()));
        for at in inside {
            let _ = std::process::Command::new("umount").arg("-l").arg(at).status();
        }
    }
    let _ = std::fs::remove_dir_all(path);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passes_over_a_name_whose_leftover_cannot_be_taken_away() {
        let base = TempDir::new("temp-dir-base");
        let next = AtomicU64::new(0);
        // A file where the directory would be: removing a directory never takes it away.
        let left = base.path().join(format!("weft-x-{}-0", std::process::id()));
        std::fs::write(&left, "left").unwrap();
        let fresh = TempDir::numbered(base.path(), "x", &next);
        assert_eq!(fresh.path(), base.path().join(format!("weft-x-{}-1", std::process::id())));
        assert_eq!(std::fs::read_dir(fresh.path()).unwrap().count(), 0);
        assert_eq!(std::fs::read_to_string(&left).unwrap(), "left", "what another left is not ours to take");
    }

    #[test]
    fn takes_away_a_leftover_directory_at_its_name() {
        let base = TempDir::new("temp-dir-base");
        let left = base.path().join(format!("weft-x-{}-0", std::process::id()));
        std::fs::create_dir_all(left.join("inside")).unwrap();
        let fresh = TempDir::numbered(base.path(), "x", &AtomicU64::new(0));
        assert_eq!(fresh.path(), left);
        assert_eq!(std::fs::read_dir(fresh.path()).unwrap().count(), 0);
        drop(fresh);
        assert!(!left.exists());
    }
}
