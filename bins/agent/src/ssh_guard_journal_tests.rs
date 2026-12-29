//! Reading the journal, from a stand-in for `journalctl` that prints a file of lines.

use std::net::IpAddr;
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use serde_json::{Value, json};
use weft_testkit::TempDir;

use super::*;

/// Prints the file `journal` from after the cursor it is given, and writes down how it was called. It leaves out no
/// line for who wrote it, as the real one does, so that only the reader's own look at that is left.
pub(crate) const JOURNALCTL: &str = r#"echo "$*" >> "$at/reads"
[ -f "$at/journal" ] || exit 0
after=
for word; do case $word in
  --lines=1) echo a line; exit ;;
  --after-cursor=*) after=${word#*=} ;;
esac; done
awk -v after="$after" '!after || on; index($0, "\"" after "\"") { on = 1 }' "$at/journal""#;

/// Second `second` of these tests, a day in 2026.
pub(crate) fn at(second: u64) -> Timestamp {
    Timestamp::from_millis(1_796_220_000_000).plus(Duration::from_secs(second))
}

/// Writes `program` in `folder`, a shell script that knows the folder as `$at`. A shell writes it, and anew: what this
/// process has open to write, a program that another test starts just then holds open too, and until that one runs the
/// kernel refuses to run the file ("Text file busy").
pub(crate) fn script(folder: &Path, program: &str, body: &str) {
    let text = format!("#!/bin/sh\nat='{}'\n{body}\n", folder.display());
    let write = r#"printf %s "$1" > "$2.new" && chmod 755 "$2.new" && mv "$2.new" "$2""#;
    let wrote =
        Command::new("sh").args(["-c", write, "sh", &text]).arg(folder.join(program)).status().unwrap();
    assert!(wrote.success(), "{program}: {wrote}");
}

/// Adds a line to the journal in `folder`, written at `when` by `program` of the user `user_id`.
pub(crate) fn log(folder: &Path, when: Timestamp, [program, user_id]: [&str; 2], message: &Value) {
    let file = folder.join("journal");
    let mut journal = std::fs::read_to_string(&file).unwrap_or_default();
    let line = json!({
        "__CURSOR": format!("c{}", journal.lines().count()),
        "__REALTIME_TIMESTAMP": (when.as_millis() * 1000).to_string(),
        "_COMM": program,
        "_UID": user_id,
        "MESSAGE": message,
    });
    journal.push_str(&format!("{line}\n"));
    std::fs::write(file, journal).unwrap();
}

pub(crate) const SSHD: [&str; 2] = ["sshd", "0"];
const GUESSER: &str = "203.0.113.7";

pub(crate) fn failure(from: &str) -> Value {
    json!(format!("Failed password for root from {from} port 50022 ssh2"))
}

pub(crate) fn sign_in(from: &str) -> Value {
    json!(format!("Accepted password for root from {from} port 50022 ssh2"))
}

pub(crate) fn reader(folder: &Path, limit: Duration) -> Programs {
    Programs { setpriv: PathBuf::from("setpriv"), journalctl: folder.join("journalctl"), limit }
}

const LONG: Duration = Duration::from_secs(60);

/// As in one process with the other tests here, each of which starts programs all the time.
#[test]
fn a_stand_in_can_be_run_as_soon_as_it_is_written_whatever_else_is_started() {
    let dir = TempDir::new("ssh-guard-journal");
    let over = AtomicBool::new(false);
    std::thread::scope(|threads| {
        for _ in 0..4 {
            threads.spawn(|| {
                while !over.load(Ordering::Relaxed) {
                    let _ = Command::new("true").status();
                }
            });
        }
        let run = |_| {
            script(dir.path(), "stand-in", "exit 0");
            Command::new(dir.path().join("stand-in")).status()
        };
        let refused: Vec<_> = (0..100).map(run).filter_map(Result::err).collect();
        over.store(true, Ordering::Relaxed);
        assert!(refused.is_empty(), "{} of 100: {}", refused.len(), refused[0]);
    });
}

/// A journal with `failures` of the guesser's in it, a second apart, and a count of it that began before them.
fn counted(failures: u64) -> (TempDir, Count) {
    let dir = TempDir::new("ssh-guard-journal");
    script(dir.path(), "journalctl", JOURNALCTL);
    for second in 0..failures {
        log(dir.path(), at(second), SSHD, &failure(GUESSER));
    }
    let count = Count::new(reader(dir.path(), LONG), Timestamp::from_millis(0));
    (dir, count)
}

/// The addresses that are blocked a minute in.
fn blocked(count: &mut Count) -> Option<Vec<IpAddr>> {
    let blocks = count.blocks(at(60)).unwrap()?;
    Some(blocks.iter().map(|block| block.address.network()).collect())
}

fn guesser() -> Option<Vec<IpAddr>> {
    Some(vec![GUESSER.parse().unwrap()])
}

#[test]
fn asks_for_sshds_lines_alone_of_seven_days_and_then_for_what_is_new() {
    let (dir, mut count) = counted(4);
    assert_eq!(blocked(&mut count), Some(vec![]), "four");
    assert_eq!(blocked(&mut count), Some(vec![]), "the same four again");
    log(dir.path(), at(9), SSHD, &failure(GUESSER));
    assert_eq!(blocked(&mut count), guesser());
    let reads = std::fs::read_to_string(dir.path().join("reads")).unwrap();
    let sshds =
        "--quiet --output=json --output-fields=MESSAGE,_COMM,_UID _UID=0 _COMM=sshd _COMM=sshd-session";
    let starts = ["--since=-606000s", "--after-cursor=c3", "--after-cursor=c3"];
    let asked = starts.map(|start| format!("--no-pager {start} {sshds}"));
    assert_eq!(reads.lines().collect::<Vec<_>>(), asked);
}

#[test]
fn counts_no_line_that_another_user_or_another_program_wrote() {
    let (dir, mut count) = counted(4);
    for writer in [["sshd", "1000"], ["sshd-session", "65534"], ["logger", "0"]] {
        log(dir.path(), at(5), writer, &failure(GUESSER));
    }
    assert_eq!(blocked(&mut count), Some(vec![]));
    log(dir.path(), at(6), ["sshd-session", "0"], &failure(GUESSER));
    assert_eq!(blocked(&mut count), guesser());
    log(dir.path(), at(7), ["sshd", "1000"], &sign_in(GUESSER));
    assert_eq!(blocked(&mut count), guesser(), "nor does another user's line end a block");
}

#[test]
fn reads_on_past_a_line_that_is_not_text_or_was_too_long_or_is_no_line_of_the_journals() {
    let (dir, mut count) = counted(4);
    for message in [json!([98, 97, 100, 32, 255, 254]), Value::Null, json!(["two", "messages"]), json!("")] {
        log(dir.path(), at(5), SSHD, &message);
    }
    let file = dir.path().join("journal");
    let mut journal = std::fs::read(&file).unwrap();
    journal.extend_from_slice(b"\xff\xfe no JSON\n[]\n{}\n");
    std::fs::write(&file, journal).unwrap();
    assert_eq!(blocked(&mut count), Some(vec![]));
    std::fs::write(&file, "").unwrap();
    let mut started = Count::new(reader(dir.path(), LONG), at(0));
    assert_eq!(blocked(&mut started), Some(vec![]), "a journal without a line of sshd's");
}

#[test]
fn counts_each_line_once_where_journalctl_is_killed_in_the_middle_of_one() {
    let (dir, mut count) = counted(5);
    log(dir.path(), at(6), SSHD, &failure("198.51.100.1"));
    // It prints four lines and half of the fifth.
    let half = r#"head -n 4 "$at/journal"; sed -n 5p "$at/journal" | head -c 60; kill -KILL $$"#;
    script(dir.path(), "journalctl", half);
    let why = count.blocks(at(60)).unwrap_err();
    assert!(why.starts_with("journalctl failed (signal: 9"), "{why}");
    script(dir.path(), "journalctl", JOURNALCTL);
    assert_eq!(count.journal.last.as_deref(), Some("c3"));
    assert_eq!(blocked(&mut count), guesser(), "the fifth is read once more, and whole");
    assert_eq!(count.journal.last.as_deref(), Some("c5"));

    let (dir, mut count) = counted(4);
    let four = r#"cat "$at/journal"; kill -KILL $$"#;
    script(dir.path(), "journalctl", four);
    count.blocks(at(60)).unwrap_err();
    script(dir.path(), "journalctl", JOURNALCTL);
    assert_eq!(blocked(&mut count), Some(vec![]), "four are not counted twice");
}

#[test]
fn blocks_nobody_before_it_has_read_everything_and_goes_on_where_it_was_stopped() {
    let (dir, mut count) = counted(5);
    log(dir.path(), at(6), SSHD, &sign_in(GUESSER));
    script(dir.path(), "journalctl", r#"head -n 5 "$at/journal"; exec sleep 600"#);
    count.journal.programs.limit = Duration::from_millis(500);
    let nothing = "journalctl said nothing for 500ms, and was stopped";
    // On a busy machine a run may be stopped before it printed: that one read nothing, and the next begins anew.
    until("journalctl printed no line within its limit", || match count.blocks(at(60)) {
        Ok(blocks) => {
            assert!(blocks.is_none(), "the sign-in is still to be read");
            true
        }
        Err(why) => {
            assert_eq!(why, nothing);
            false
        }
    });
    script(dir.path(), "journalctl", "exec sleep 600");
    assert_eq!(count.blocks(at(60)).unwrap_err(), nothing);
    count.journal.programs.limit = LONG;
    script(dir.path(), "journalctl", JOURNALCTL);
    assert_eq!(blocked(&mut count), Some(vec![]));
}

#[test]
fn leaves_out_failures_from_before_it_began_and_no_sign_in() {
    let (dir, _) = counted(5);
    log(dir.path(), at(0), SSHD, &sign_in("198.51.100.1"));
    for second in 10..15 {
        log(dir.path(), at(second), SSHD, &failure("198.51.100.1"));
        log(dir.path(), at(second), SSHD, &failure("198.51.100.2"));
    }
    let mut count = Count::new(reader(dir.path(), LONG), at(10));
    assert_eq!(blocked(&mut count), Some(vec!["198.51.100.2".parse().unwrap()]));
}

#[test]
fn says_what_is_missing() {
    let (dir, mut count) = counted(0);
    let mut why = || count.blocks(at(60)).unwrap_err();
    assert_eq!(why(), "this server keeps no journal");
    script(dir.path(), "journalctl", "echo 'Failed to open files: Input/output error' >&2; exit 1");
    assert_eq!(why(), "journalctl failed (exit status: 1): Failed to open files: Input/output error");
    std::fs::remove_file(dir.path().join("journalctl")).unwrap();
    assert_eq!(why(), "journalctl is not installed");
    count.journal.programs.setpriv = dir.path().join("setpriv");
    assert_eq!(count.blocks(at(60)).unwrap_err(), "setpriv is not installed");
}

/// Whether the process `pid` runs; one that ended and that nobody has asked about does not.
fn runs(pid: &str) -> bool {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
    stat.rsplit_once(") ").is_some_and(|(_, state)| !state.starts_with('Z'))
}

/// Waits for `what`, at most 30 seconds.
fn until(what: &str, mut is: impl FnMut() -> bool) {
    let start = Instant::now();
    while !is() {
        assert!(start.elapsed() < Duration::from_secs(30), "{what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Runs itself again as the service, which reads the journal with a `journalctl` that never writes and never ends, so
/// that nothing but the service's end can end it. systemd leaves the service's children alone (`KillMode=process`).
#[test]
fn leaves_no_journalctl_running_when_the_service_is_killed_or_a_run_is_stopped() {
    const FOLDER: &str = "WEFT_TEST_SSH_GUARD_JOURNAL";
    if let Some(folder) = std::env::var_os(FOLDER) {
        let service = Count::new(reader(Path::new(&folder), Duration::from_secs(600)), at(0)).blocks(at(60));
        panic!("journalctl ended before the service: {service:?}");
    }
    let (dir, mut count) = counted(5);
    script(
        dir.path(),
        "journalctl",
        r#"echo $$ > "$at/pid.new"; mv "$at/pid.new" "$at/pid"; exec sleep 600"#,
    );
    let started = || {
        let pid = std::fs::read_to_string(dir.path().join("pid")).ok()?;
        Some(pid.trim().to_owned())
    };
    let name = "ssh_guard::journal::tests::leaves_no_journalctl_running_when_the_service_is_killed_or_a_run_is_stopped";
    let mut service = Command::new(std::env::current_exe().unwrap())
        .args([name, "--exact"])
        .env(FOLDER, dir.path())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    until("journalctl did not start", || started().is_some());
    let pid = started().unwrap();
    assert!(runs(&pid));
    service.kill().unwrap();
    service.wait().unwrap();
    until("journalctl outlived the service", || !runs(&pid));

    std::fs::remove_file(dir.path().join("pid")).unwrap();
    count.journal.programs.limit = Duration::from_secs(1);
    // On a busy machine a run may be stopped before it wrote its pid.
    until("journalctl wrote no pid within its limit", || {
        count.blocks(at(60)).unwrap_err();
        started().is_some()
    });
    assert!(!runs(&started().unwrap()), "one that was stopped at its limit");
}
