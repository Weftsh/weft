//! A folder of its own for each test of xtask, as `weft_testkit::TempDir` is for the crates' tests: xtask builds without
//! the crates, so that planning a run in CI stays quick.

use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// A fresh, empty folder under the system's temporary one, removed with all it holds when dropped.
#[derive(Debug)]
pub(crate) struct TempFolder(PathBuf);

impl TempFolder {
    /// `label` says whose it is to a person who finds it. It need not differ between two calls: each has a number.
    pub(crate) fn new(label: &str) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Self::numbered(&std::env::temp_dir(), label, &NEXT)
    }

    /// The first in `base` that is made afresh. One that is there was left by a killed run that had the same process id.
    fn numbered(base: &Path, label: &str, next: &AtomicU64) -> Self {
        loop {
            let at = next.fetch_add(1, Ordering::Relaxed);
            let path = base.join(format!("weft-xtask-{label}-{}-{at}", std::process::id()));
            match std::fs::create_dir(&path) {
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                made => {
                    made.unwrap();
                    return Self(path);
                }
            }
        }
    }
}

impl Deref for TempFolder {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.0
    }
}

impl AsRef<Path> for TempFolder {
    fn as_ref(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempFolder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn two_with_one_label_are_two_folders_and_each_goes_with_its_test() {
    let (one, other) = (TempFolder::new("twice"), TempFolder::new("twice"));
    assert_ne!(*one, *other);
    std::fs::write(one.join("file"), "text").unwrap();
    assert_eq!(std::fs::read_dir(&*other).unwrap().count(), 0);
    let paths = [one.to_path_buf(), other.to_path_buf()];
    drop((one, other));
    assert!(paths.iter().all(|path| !path.exists()), "{paths:?}");
}

#[test]
fn passes_over_what_a_killed_run_left_at_its_name() {
    let base = TempFolder::new("base");
    let left = base.join(format!("weft-xtask-x-{}-0", std::process::id()));
    std::fs::create_dir(&left).unwrap();
    let fresh = TempFolder::numbered(&base, "x", &AtomicU64::new(0));
    assert_eq!(*fresh, base.join(format!("weft-xtask-x-{}-1", std::process::id())));
    assert!(left.exists(), "what another left is not ours to take");
}
