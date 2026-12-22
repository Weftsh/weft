use std::path::Path;

use weft_testkit::TempDir;

use super::*;

const LONG: Duration = Duration::from_secs(20);

fn sh(script: &str) -> Command {
    let mut command = Command::new("sh");
    command.args(["-c", script]);
    command
}

/// Whether the process whose pid a script wrote to `path` has gone.
fn gone(path: &Path) -> bool {
    let pid = std::fs::read_to_string(path).unwrap();
    let stat = std::fs::read_to_string(format!("/proc/{}/stat", pid.trim()));
    stat.map_or(true, |stat| stat.rsplit_once(") ").is_some_and(|(_, rest)| rest.starts_with('Z')))
}

fn eventually(what: impl Fn() -> bool) {
    let started = Instant::now();
    while !what() {
        assert!(started.elapsed() < LONG, "it never happened");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn answers_what_a_program_printed_and_how_it_ended() {
    let said = output_within(&mut sh("echo out; echo err >&2; exit 3"), LONG).unwrap();
    assert_eq!((said.stdout.as_slice(), said.stderr.as_slice()), (&b"out\n"[..], &b"err\n"[..]));
    assert_eq!(said.status.code(), Some(3));
    assert_eq!(status_within(&mut sh("exit 4"), LONG).unwrap().code(), Some(4));
}

#[test]
fn reads_more_than_a_pipe_holds_on_both_of_its_outputs() {
    let said = output_within(&mut sh("yes | head -c 300000; yes | head -c 300000 >&2"), LONG).unwrap();
    assert_eq!((said.stdout.len(), said.stderr.len()), (300_000, 300_000));
}

#[test]
fn holds_little_more_of_what_a_program_prints_than_its_most_and_lets_it_end() {
    let said = output_at_most(&mut sh("yes | head -c 300000; echo end >&2"), LONG, 1000).unwrap();
    assert!((1001..=10_000).contains(&said.stdout.len()), "{}", said.stdout.len());
    assert_eq!((said.status.code(), said.stderr.as_slice()), (Some(0), &b"end\n"[..]));
}

#[test]
fn stops_a_program_at_its_limit_with_everything_it_started() {
    let dir = TempDir::new("os-child-limit");
    let pid = dir.path().join("pid");
    let script = format!("sleep 60 & echo $! > {}; wait", pid.display());
    let started = Instant::now();
    let error = output_within(&mut sh(&script), Duration::from_millis(100)).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::TimedOut);
    assert_eq!(error.to_string(), "sh had not ended after 100 ms, and was stopped");
    assert!(started.elapsed() < Duration::from_secs(10), "it waited {:?}", started.elapsed());
    eventually(|| gone(&pid));
    let error = status_within(&mut sh(&script), Duration::from_millis(100)).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::TimedOut);
    eventually(|| gone(&pid));
}

#[test]
fn does_not_wait_for_what_a_program_left_running_with_its_output() {
    let started = Instant::now();
    // In a session of its own, as a daemon makes itself: killing the group would not reach it, and it keeps the pipe.
    let said = output_within(&mut sh("setsid sleep 5 & echo started"), LONG).unwrap();
    assert_eq!(said.stdout, b"started\n");
    assert!(started.elapsed() < Duration::from_secs(4), "it waited for the daemon: {:?}", started.elapsed());
}

#[test]
fn does_not_wait_for_a_daemon_that_prints_without_end() {
    let started = Instant::now();
    let said = output_within(&mut sh("setsid timeout 5 yes & echo started"), LONG).unwrap();
    assert!(said.status.success());
    assert!(started.elapsed() < Duration::from_secs(4), "it waited for the daemon: {:?}", started.elapsed());
}

#[test]
fn hands_over_what_a_program_prints_as_it_comes_and_what_came_before_its_limit() {
    let mut printed: Vec<u8> = Vec::new();
    let limit = Duration::from_millis(500);
    let ended = printing_within(&mut sh("echo one; echo two; sleep 60"), limit, &mut |bytes| {
        printed.extend_from_slice(bytes);
    });
    assert_eq!(ended.unwrap(), None);
    assert_eq!(printed, b"one\ntwo\n");
    let ended = printing_within(&mut sh("exit 3"), LONG, &mut |_| ()).unwrap();
    assert_eq!(ended.and_then(|status| status.code()), Some(3));
}

#[test]
fn never_signals_every_process_for_a_group_no_program_of_ours_has() {
    signal_group(0, Signal::URG);
    signal_group(1, Signal::URG);
    signal_group(u32::MAX, Signal::URG);
}

#[test]
fn says_a_program_that_is_not_there_could_not_start() {
    let error = output_within(&mut Command::new("weft-no-such-program"), LONG).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::NotFound);
}
