//! What a run leaves running, ended. An app a scenario deployed is in a process group of its own, so what stops the
//! scenario's program does not reach it, and nothing is left that would stop it.

use std::path::Path;
use std::process::Command;
use std::time::Duration;

use crate::Result;

/// The variable that tells a run's processes from all others: each run has a folder of its own there, and
/// `weft-adapter-process` passes it on to what it starts, as it does hardly any other.
pub(super) const MARK: &str = "TMPDIR";

/// Ends every process that was started with `dir`, or a folder in it, as its temporary folder.
pub(super) fn end(dir: &Path) -> Result {
    let mut left = running(dir);
    // More than once: one may have started another meanwhile.
    // ast-grep-ignore: test-wait-counted-in-looks -- no test: how often it kills what is left.
    for _ in 0..100 {
        if left.is_empty() {
            return Ok(());
        }
        // One that ended by itself since makes `kill` fail, and is no longer there to be found.
        Command::new("kill").arg("-KILL").args(&left).stderr(std::process::Stdio::null()).status()?;
        std::thread::sleep(Duration::from_millis(100));
        left = running(dir);
    }
    Err(format!("the run left processes that do not end: {}", left.join(" ")).into())
}

/// The ids of those processes, as Linux tells them. One that has ended and waits for its parent has no environment.
/// `tools/lib/linked-tmp.sh` gives some crates' tests a folder in the run's own.
fn running(dir: &Path) -> Vec<String> {
    let mark = format!("{MARK}={}", dir.display());
    let is_ours = |entry: &[u8]| {
        entry.strip_prefix(mark.as_bytes()).is_some_and(|below| below.is_empty() || below.starts_with(b"/"))
    };
    let Ok(processes) = std::fs::read_dir("/proc") else { return Vec::new() };
    let ids = processes.flatten().filter_map(|entry| entry.file_name().into_string().ok());
    ids.filter(|id| id.bytes().all(|byte| byte.is_ascii_digit()))
        .filter(|id| {
            std::fs::read(format!("/proc/{id}/environ"))
                .is_ok_and(|all| all.split(|byte| *byte == 0).any(is_ours))
        })
        .collect()
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use std::io::Read;
    use std::os::unix::process::{CommandExt, ExitStatusExt};
    use std::process::{Child, Stdio};

    use super::*;

    /// A program with `tmp` as its temporary folder, in a group of its own, once it has said that it runs: `spawn`
    /// returns before `/proc` has its environment. It runs until it is killed, or its stdin is closed.
    fn runs_with(tmp: &Path) -> std::io::Result<Child> {
        let mut command = Command::new("sh");
        command.args(["-c", "echo; read _"]).env_clear().env(MARK, tmp).process_group(0);
        let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
        child.stdout.as_mut().ok_or(std::io::ErrorKind::BrokenPipe)?.read_exact(&mut [0])?;
        Ok(child)
    }

    #[test]
    fn finds_what_was_given_a_folder_inside_the_runs_own() {
        let dir = std::env::temp_dir().join(format!("weft-xtask-left-in-{}", std::process::id()));
        let mut left = runs_with(&dir.join("weft-a1b2c3/link")).unwrap();
        let found = running(&dir);
        left.kill().unwrap();
        left.wait().unwrap();
        assert_eq!(found, [left.id().to_string()]);
    }

    #[test]
    fn ends_what_a_run_left_in_a_group_of_its_own_and_nothing_else() {
        let dir = std::env::temp_dir().join(format!("weft-xtask-left-{}", std::process::id()));
        let (mut left, mut other) = (runs_with(&dir).unwrap(), runs_with(&dir.with_extension("2")).unwrap());
        end(&dir).unwrap();
        // It is this test's child, so it is there to be asked how it ended; the other one still runs. By the signal, as
        // `wait` closes its stdin, which ends it too.
        assert_eq!(left.wait().unwrap().signal(), Some(9));
        assert!(other.try_wait().unwrap().is_none());
        other.kill().unwrap();
        other.wait().unwrap();
        assert_eq!(running(&dir), Vec::<String>::new());
    }
}
