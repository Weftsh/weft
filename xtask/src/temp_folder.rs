//! A folder of its own for each test of xtask, as `weft_testkit::TempDir` is for the crates' tests, and for a check that
//! writes files: xtask builds without the crates, so that planning a run in CI stays quick.

use std::io;
use std::ops::Deref;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// A fresh, empty folder under the system's temporary one, removed with all it holds when dropped.
#[derive(Debug)]
pub(crate) struct TempFolder(PathBuf);

impl TempFolder {
    /// `made`, for a test.
    #[cfg(test)]
    pub(crate) fn new(label: &str) -> Self {
        Self::made(label).unwrap()
    }

    /// `label` says whose it is to a person who finds it. It need not differ between two calls: each has a number.
    pub(crate) fn made(label: &str) -> io::Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Self::numbered(&std::env::temp_dir(), label, &NEXT)
    }

    /// The first in `base` that is made afresh, for this user alone. One that is there was left by a killed run that had
    /// the same process id, or is somebody else's.
    fn numbered(base: &Path, label: &str, next: &AtomicU64) -> io::Result<Self> {
        loop {
            let at = next.fetch_add(1, Ordering::Relaxed);
            let path = base.join(format!("weft-xtask-{label}-{}-{at}", std::process::id()));
            match std::fs::DirBuilder::new().mode(0o700).create(&path) {
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                made => return made.map(|()| Self(path)),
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

/// Writes `text` at `path` as a program anybody may run, whatever the umask, over what is there, for a test to start.
/// A child writes it, as in `weft_testkit::write_program`: what this process has open to write, a program that another
/// thread starts holds open too, from its fork to its exec, and the kernel runs no such file ("Text file busy", #2222).
#[cfg(test)]
pub(crate) fn write_program(path: &Path, text: &str) {
    let script = r#"printf %s "$1" > "$2.new" && chmod 755 "$2.new" && mv -f "$2.new" "$2""#;
    let ran = crate::test_programs::program("sh").args(["-c", script, "sh", text]).arg(path).output();
    let ran = ran.unwrap_or_else(|error| panic!("cannot make the program {}: {error}", path.display()));
    let said = String::from_utf8_lossy(&ran.stderr);
    assert!(ran.status.success(), "cannot make the program {}: {}: {said}", path.display(), ran.status);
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
fn passes_over_what_a_killed_run_left_at_its_name_and_lets_nobody_else_in() {
    use std::os::unix::fs::PermissionsExt;

    let base = TempFolder::new("base");
    let left = base.join(format!("weft-xtask-x-{}-0", std::process::id()));
    std::fs::create_dir(&left).unwrap();
    let fresh = TempFolder::numbered(&base, "x", &AtomicU64::new(0)).unwrap();
    assert_eq!(*fresh, base.join(format!("weft-xtask-x-{}-1", std::process::id())));
    assert_eq!(std::fs::metadata(&*fresh).unwrap().permissions().mode() & 0o777, 0o700);
    assert!(left.exists(), "what another left is not ours to take");
}

/// As in one process with other tests, each of which starts programs all the time.
#[test]
fn a_program_can_be_run_as_soon_as_it_is_written_whatever_else_is_started() {
    use std::process::Command;
    use std::sync::atomic::AtomicBool;

    /// Says that it is over also when a panic ends the test: the threads that wait for it would go on for ever.
    struct Ends<'a>(&'a AtomicBool);
    impl Drop for Ends<'_> {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Relaxed);
        }
    }

    let dir = TempFolder::new("programs");
    let written = dir.join("written");
    let over = AtomicBool::new(false);
    let refused: Vec<_> = std::thread::scope(|threads| {
        let _ends = Ends(&over);
        for _ in 0..4 {
            threads.spawn(|| {
                while !over.load(Ordering::Relaxed) {
                    let _ = Command::new("true").status();
                }
            });
        }
        let run = |_| {
            write_program(&written, "#!/bin/sh\nexit 0\n");
            Command::new(&written).status().err()
        };
        (0..300).filter_map(run).collect()
    });
    assert!(refused.is_empty(), "{} of 300: {}", refused.len(), refused[0]);
}

#[test]
fn a_program_is_written_over_what_is_there_word_for_word_and_for_anybody_to_run() {
    use std::os::unix::fs::PermissionsExt;

    let dir = TempFolder::new("programs");
    let written = dir.join("written");
    std::fs::write(&written, "another, and longer than what is put in its place").unwrap();
    std::fs::set_permissions(&written, std::fs::Permissions::from_mode(0o400)).unwrap();
    let text = "#!/bin/sh\necho '%s \\n' \"$1\"\n\n";
    write_program(&written, text);
    assert_eq!(std::fs::read_to_string(&written).unwrap(), text);
    assert_eq!(std::fs::metadata(&written).unwrap().permissions().mode() & 0o7777, 0o755);
    assert_eq!(std::fs::read_dir(&*dir).unwrap().count(), 1, "nothing else is left there");
}

#[test]
#[should_panic(expected = "/nowhere/written: exit status: ")]
fn a_program_that_cannot_be_written_fails_the_test_by_its_path() {
    write_program(&TempFolder::new("programs").join("nowhere/written"), "#!/bin/sh\n");
}
