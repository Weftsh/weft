use std::path::Path;

use weft_testkit::{TempDir, told_when_stopped};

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
    let script = format!("sleep 60 & echo $! > {0}.half; mv {0}.half {0}; wait", pid.display());
    // On a busy machine the first limit may end it before it started anything, which tries nothing.
    let stopped = |run: &dyn Fn(Duration) -> std::io::Error| {
        for (limit, named) in [(100, "100 ms"), (1000, "1 s"), (9000, "9 s")] {
            let limit = Duration::from_millis(limit);
            let started = Instant::now();
            let error = run(limit);
            assert_eq!(error.kind(), ErrorKind::TimedOut);
            assert_eq!(error.to_string(), format!("sh had not ended after {named}, and was stopped"));
            let took = started.elapsed();
            assert!(took < limit + Duration::from_secs(10), "it waited {took:?}");
            if pid.exists() {
                eventually(|| gone(&pid));
                std::fs::remove_file(&pid).unwrap();
                return;
            }
        }
        panic!("it started nothing in 9 seconds");
    };
    stopped(&|limit| output_within(&mut sh(&script), limit).unwrap_err());
    stopped(&|limit| status_within(&mut sh(&script), limit).unwrap_err());
}

/// That it was stopped is the first line, all that a pull request's comment shows of a failure, and the last, all that
/// `weft deployments list` shows of one.
#[test]
fn says_how_what_a_program_said_ended_when_it_is_stopped_at_its_limit() {
    told_when_stopped(
        |limit| {
            let script = "echo out; echo one >&2; echo two >&2; sleep 60";
            let error = output_within(&mut sh(script), limit).unwrap_err();
            (error.kind(), error.to_string())
        },
        |limit| {
            let stopped = format!("sh had not ended after {limit}, and was stopped");
            (ErrorKind::TimedOut, format!("{stopped}\nsh said:\none\ntwo\n{stopped}"))
        },
    );
}

/// The end is what says where it stood, and it is there however much came before it: more than the most is let go of
/// from the start.
#[test]
fn says_the_end_of_an_output_longer_than_its_most() {
    let script = "yes early | head -c 300000 >&2; echo the end >&2; sleep 60";
    told_when_stopped(
        |limit| {
            let error = output_at_most(&mut sh(script), limit, 10_000).unwrap_err();
            let why = error.to_string();
            assert!(why.len() < 5000, "{} bytes", why.len());
            let end: Vec<&str> = why.lines().rev().take(3).collect();
            (error.kind(), end.join(" < "))
        },
        |limit| {
            let stopped = format!("sh had not ended after {limit}, and was stopped");
            (ErrorKind::TimedOut, format!("{stopped} < the end < early"))
        },
    );
    let said = output_at_most(&mut sh("yes | head -c 300000; echo end"), LONG, 10_000).unwrap();
    assert_eq!(said.stdout.len(), 10_001);
    assert!(said.stdout.ends_with(b"y\nend\n"));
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
    told_when_stopped(
        |limit| {
            let mut printed: Vec<u8> = Vec::new();
            let ended = printing_within(&mut sh("echo one; echo two; sleep 60"), limit, &mut |bytes| {
                printed.extend_from_slice(bytes);
            });
            (ended.unwrap(), printed)
        },
        |_| (None, b"one\ntwo\n".to_vec()),
    );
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
