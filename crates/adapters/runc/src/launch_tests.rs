//! What is said of an engine that was stopped at its limit, with `sh` in the engine's place.

use std::path::Path;

use weft_testkit::TempDir;

use super::*;

/// Runs `script` as an engine is run, printing to `log`, for half a second at most.
fn stopped(script: &str, log: &Path, said: impl FnOnce() -> String) -> String {
    let log = File::options().create(true).append(true).open(log).unwrap();
    let mut command = Command::new("sh");
    command.args(["-c", script]).stdin(Stdio::null()).stdout(log.try_clone().unwrap()).stderr(log);
    made_within(&mut command, "runc", Duration::from_millis(500), said).unwrap_err()
}

const STOPPED: &str = "sh had not ended after 500 ms, and was stopped";

#[test]
fn a_start_stopped_at_its_limit_is_told_with_the_end_of_the_output() {
    let dir = TempDir::new("runc-launch-stopped");
    let log = dir.path().join("log");
    let why =
        stopped("echo mounting; echo waiting for the cgroup >&2; sleep 60", &log, || output::tail(&log));
    assert_eq!(why, format!("cannot run runc: {STOPPED}\nmounting\nwaiting for the cgroup\n{STOPPED}"));
}

#[test]
fn a_start_stopped_at_its_limit_that_printed_nothing_says_only_that() {
    let dir = TempDir::new("runc-launch-quiet");
    let log = dir.path().join("log");
    assert_eq!(stopped("sleep 60", &log, || output::tail(&log)), format!("cannot run runc: {STOPPED}"));
}

/// One that never ran printed nothing: what an earlier one left in the file is not its own.
#[test]
fn an_engine_that_cannot_be_run_is_not_told_with_an_earlier_ones_output() {
    let mut command = Command::new("/nowhere/runc");
    let said = || "an earlier restore's error".to_owned();
    let why = made_within(&mut command, "runc", Duration::from_secs(60), said).unwrap_err();
    assert!(why.starts_with("cannot run runc: ") && !why.contains("earlier"), "{why}");
}
