//! A stand-in program for a test to start. What a process has open to write, a program that another of its threads starts
//! holds open too, from its fork to its exec, and the kernel runs no file that somebody has open to write ("Text file
//! busy", #993, #2222). So a child writes it, and this process never has it open. The rule pack's
//! `program-written-by-its-own-test` refuses a test that writes one itself.

use std::ffi::OsStr;
use std::path::Path;
use std::process::Command;

/// Writes `text` at `path` as a program anybody may run, whatever the umask, over what is there.
pub fn write_program(path: &Path, text: &str) {
    made(path, r#"printf %s "$1" > "$2.new""#, text.as_ref());
}

/// Copies the program `from` to `to`, for anybody to run, whatever the umask, over what is there.
pub fn copy_program(from: &Path, to: &Path) {
    made(to, r#"cp "$1" "$2.new""#, from.as_os_str());
}

/// Has a shell make `<path>.new` by `how`, of `what`, and puts it at `path` whole: one that still runs there goes on.
fn made(path: &Path, how: &str, what: &OsStr) {
    let script = format!(r#"{how} && chmod 755 "$2.new" && mv -f "$2.new" "$2""#);
    let ran = Command::new("sh").env("LC_ALL", "C").args(["-c", &script, "sh"]).arg(what).arg(path).output();
    let ran = ran.unwrap_or_else(|error| panic!("cannot make the program {}: {error}", path.display()));
    let said = String::from_utf8_lossy(&ran.stderr);
    assert!(ran.status.success(), "cannot make the program {}: {}: {said}", path.display(), ran.status);
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::*;
    use crate::TempDir;

    /// Says that it is over when it is let go, also by a panic: the threads that wait for it would go on for ever.
    struct Ends<'a>(&'a AtomicBool);

    impl Drop for Ends<'_> {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Relaxed);
        }
    }

    /// As in one process with other tests, each of which starts programs all the time.
    #[test]
    fn a_program_can_be_run_as_soon_as_it_is_made_whatever_else_is_started() {
        let dir = TempDir::new("programs");
        let [written, copied] = ["written", "copied"].map(|name| dir.path().join(name));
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
                let ran = Command::new(&written).status();
                copy_program(&written, &copied);
                [ran, Command::new(&copied).status()]
            };
            (0..300).flat_map(run).filter_map(Result::err).collect()
        });
        assert!(refused.is_empty(), "{} of 600: {}", refused.len(), refused[0]);
    }

    #[test]
    fn a_program_is_made_over_what_is_there_word_for_word_and_for_anybody_to_run() {
        let dir = TempDir::new("programs");
        let [written, copied] = ["written", "copied"].map(|name| dir.path().join(name));
        let text = "#!/bin/sh\necho '%s \\n' \"$1\"\n\n";
        for there in [&written, &copied] {
            std::fs::write(there, "another, and longer than what is put in its place").unwrap();
            std::fs::set_permissions(there, std::fs::Permissions::from_mode(0o400)).unwrap();
        }
        write_program(&written, text);
        copy_program(&written, &copied);
        for made in [&written, &copied] {
            assert_eq!(std::fs::read_to_string(made).unwrap(), text);
            let mode = std::fs::metadata(made).unwrap().permissions().mode();
            assert_eq!(format!("{:o}", mode & 0o7777), "755");
        }
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2, "nothing else is left there");
    }

    #[test]
    #[should_panic(expected = "/nowhere/written: exit status: ")]
    fn a_program_that_cannot_be_written_fails_the_test_by_its_path() {
        write_program(&TempDir::new("programs").path().join("nowhere/written"), "#!/bin/sh\n");
    }

    #[test]
    #[should_panic(expected = "/copied: exit status: ")]
    fn a_program_that_cannot_be_copied_fails_the_test_by_its_path() {
        let dir = TempDir::new("programs");
        copy_program(&dir.path().join("nowhere"), &dir.path().join("copied"));
    }
}
