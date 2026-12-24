use std::io::{BufRead, BufReader};
use std::time::{Duration, Instant};

use super::*;

const AS_A_LOOP: [&str; 2] = ["--exact", "shake_loops::tests::is_a_loop_when_told_whose_it_is"];
const AS_ITS_OWNER: [&str; 3] = ["--exact", "shake_loops::tests::owns_two_loops_when_told_to", "--nocapture"];
const TOLD_TO: &str = "WEFT_TEST_OWNS_LOOPS";

/// Not a test of its own: what the others start as a loop, for they are not `xtask` and cannot be started as it.
#[test]
fn is_a_loop_when_told_whose_it_is() {
    let last = std::env::args().next_back().unwrap();
    if last.parse::<u32>().is_ok() {
        turn(Some(&last)).unwrap();
    }
}

/// Not a test of its own either: the process that is killed below.
#[test]
fn owns_two_loops_when_told_to() {
    if std::env::var_os(TOLD_TO).is_some() {
        let loops = Loops::start(2, &std::env::current_exe().unwrap(), &AS_A_LOOP).unwrap();
        println!("\nloops {:?}", loops.ids());
        // Until it is killed, or whoever would have killed it is gone and closes this.
        drop(std::io::stdin().read_line(&mut String::new()));
    }
}

/// The session of a process that has not ended, as `/proc/<id>/stat` has it after its name. Its state is its main
/// thread's, which here waits for the test's: only `Z`, ended and not waited for, says something.
fn session(id: u32) -> Option<u32> {
    let stat = std::fs::read_to_string(format!("/proc/{id}/stat")).ok()?;
    let mut fields = stat.rsplit_once(") ")?.1.split(' ');
    fields.next().filter(|state| *state != "Z")?;
    fields.nth(2)?.parse().ok()
}

fn wait_until(what: &str, holds: impl Fn() -> bool) {
    let started = Instant::now();
    while !holds() {
        assert!(started.elapsed() < Duration::from_secs(60), "{what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn no_loop_is_left_when_the_process_they_belong_to_is_killed() {
    let mut owner = Command::new(std::env::current_exe().unwrap())
        .args(AS_ITS_OWNER)
        .env(TOLD_TO, "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut said = BufReader::new(owner.stdout.take().unwrap()).lines().map_while(std::io::Result::ok);
    let ids = said.find_map(|line| line.strip_prefix("loops [").map(str::to_owned)).unwrap();
    let ids: Vec<u32> = ids.trim_end_matches(']').split(", ").map(|id| id.parse().unwrap()).collect();
    assert_eq!(ids.len(), 2);
    for id in &ids {
        wait_until("a loop runs in a session of its own", || session(*id) == Some(*id));
    }

    // What `kill -9` sends: nothing of the owner's runs after it.
    owner.kill().unwrap();
    owner.wait().unwrap();
    wait_until("a loop outlived the process it belongs to", || ids.iter().all(|id| session(*id).is_none()));
}

#[test]
fn no_loop_is_left_when_they_are_let_go() {
    let loops = Loops::start(2, &std::env::current_exe().unwrap(), &AS_A_LOOP).unwrap();
    let ids = loops.ids();
    assert!(ids.iter().all(|id| session(*id).is_some()));
    drop(loops);
    assert!(ids.iter().all(|id| session(*id).is_none()));
}
