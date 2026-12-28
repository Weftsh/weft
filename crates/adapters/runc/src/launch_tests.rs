//! What is said of an engine that was stopped at its limit, with `sh` in the engine's place.

use weft_testkit::{TempDir, told_when_stopped};

use super::*;

/// Holds what is told of `script`, run as an engine is and stopped at its limit, to what `told` makes of the line that
/// says so.
fn stopped(script: &str, told: impl Fn(&str) -> String) {
    let dir = TempDir::new("runc-launch-stopped");
    let path = dir.path().join("log");
    told_when_stopped(
        |limit| {
            let log = File::create(&path).unwrap();
            let mut command = Command::new("sh");
            command.args(["-c", script]).stdin(Stdio::null()).stdout(log.try_clone().unwrap()).stderr(log);
            made_within(&mut command, "runc", limit, || output::tail(&path)).unwrap_err()
        },
        |limit| told(&format!("sh had not ended after {limit}, and was stopped")),
    );
}

#[test]
fn a_start_stopped_at_its_limit_is_told_with_the_end_of_the_output() {
    stopped("echo mounting; echo waiting for the cgroup >&2; sleep 60", |only| {
        format!("cannot run runc: {only}\nmounting\nwaiting for the cgroup\n{only}")
    });
}

#[test]
fn a_start_stopped_at_its_limit_that_printed_nothing_says_only_that() {
    stopped("sleep 60", |only| format!("cannot run runc: {only}"));
}

/// One that never ran printed nothing: what an earlier one left in the file is not its own.
#[test]
fn an_engine_that_cannot_be_run_is_not_told_with_an_earlier_ones_output() {
    let mut command = Command::new("/nowhere/runc");
    let said = || "an earlier restore's error".to_owned();
    let why = made_within(&mut command, "runc", Duration::from_secs(60), said).unwrap_err();
    assert!(why.starts_with("cannot run runc: ") && !why.contains("earlier"), "{why}");
}
