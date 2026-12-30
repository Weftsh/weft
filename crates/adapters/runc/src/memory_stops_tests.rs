//! What a container's real cgroup says once something in it is stopped for memory, and that it says no such thing of
//! one that ended any other way.

use std::time::Duration;

use weft_ports::MemoryStops;
use weft_testkit::time_that_ran::Limit;

use super::tests::{Fixture, build, eventually, fixture, spec};
use super::*;

const WEB: &str = "prj_1.rev_1.web";
/// Takes memory until it is stopped. Not `tail /dev/zero`: Ubuntu 26.04's `tail`, from uutils, did not take 256 MB in ten
/// seconds, and a newer one holds nothing of it.
const TAKES_ALL: &str = "exec node -e 'const held = []; for (;;) held.push(Buffer.alloc(16 << 20, 1));'";

/// How long an app may take to go over its memory. On a busy machine that is far more than the ten seconds `eventually`
/// gives what happens at once.
pub(crate) const FILLS_WITHIN: Duration = Duration::from_secs(240);

/// Waits for what follows from memory taken past its limit, failing after [`FILLS_WITHIN`].
fn once_filled(mut condition: impl FnMut() -> bool) {
    let limit = Limit::of(FILLS_WITHIN);
    while !condition() {
        assert!(!limit.is_over(), "never happened in {FILLS_WITHIN:?}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Runs `command`, which takes more memory than it may, until it exits, and answers what it printed.
pub(crate) fn output_once_filled(fixture: &Fixture, command: &str) -> String {
    start(fixture, command);
    once_filled(|| ended(fixture));
    fixture.runtime().read_output(WEB, 0).0
}

/// Starts `command` as the app's web process, held to a preview's 256 MB.
fn start(fixture: &Fixture, command: &str) {
    fixture.runtime().start(&spec(WEB, command, &build(fixture, "rev_1"))).unwrap();
}

fn started(command: &str) -> Fixture {
    let fixture = fixture();
    start(&fixture, command);
    fixture
}

fn stops(fixture: &Fixture) -> MemoryStops {
    fixture.runtime().memory_stops(WEB).expect("its cgroup can be read")
}

fn ended(fixture: &Fixture) -> bool {
    matches!(fixture.runtime().processes().unwrap().first(), Some((_, ProcessStatus::Exited { .. })))
}

#[test]
fn a_process_that_takes_more_memory_than_it_may_is_counted_after_it_ended_and_until_it_is_stopped() {
    let fixture = started(TAKES_ALL);
    once_filled(|| ended(&fixture));
    let told = stops(&fixture);
    assert!(told.over_since(&MemoryStops::default()), "{told:?}");
    assert_eq!(told.limit_mb, 256);
    fixture.runtime().stop(WEB).unwrap();
    assert_eq!(fixture.runtime().memory_stops(WEB), None);
}

#[test]
fn a_child_that_takes_more_memory_than_they_may_is_counted_while_the_process_runs_on() {
    // One line of 600 MB, which `tail` must hold whole.
    let fixture =
        started("head -c 600m /dev/zero | tail > /dev/null; echo \"it ended with $?\"; exec sleep 60");
    once_filled(|| fixture.runtime().read_output(WEB, 0).0.contains("it ended with 137"));
    let told = stops(&fixture);
    assert!(told.over_since(&MemoryStops::default()), "{told:?}");
    assert!(!ended(&fixture));
}

#[test]
fn a_process_killed_by_anything_else_is_not_counted() {
    let fixture = started("exec sleep 60");
    let pids = || fixture.runtime().pids(WEB).unwrap_or_default();
    eventually(|| !pids().is_empty());
    for pid in pids() {
        // One of them may be gone with the one before it.
        let _ = Command::new("kill").args(["-9", &pid.to_string()]).status().unwrap();
    }
    eventually(|| ended(&fixture));
    assert_eq!(stops(&fixture).stopped, 0);

    let fixture = started("exit 137");
    eventually(|| ended(&fixture));
    assert_eq!(stops(&fixture).stopped, 0);
}

/// The cgroup above the app's is held to less than the app may use, as a server with little memory left is.
#[test]
fn a_process_stopped_because_what_is_above_it_ran_out_did_not_go_over_its_own_memory() {
    let fixture = started(&format!("until [ -e go ]; do sleep 0.05; done; {TAKES_ALL}"));
    let above = fixture.cgroups.trim_start_matches('/');
    let (v1, v2) = (
        format!("/sys/fs/cgroup/memory/{above}/memory.limit_in_bytes"),
        format!("/sys/fs/cgroup/{above}/memory.max"),
    );
    std::fs::write(v1, "67108864").or_else(|_| std::fs::write(v2, "67108864")).unwrap();
    std::fs::write(fixture.dir.path().join("builds/prj_1/rev_1/go"), "").unwrap();
    eventually(|| ended(&fixture));
    let told = stops(&fixture);
    assert!(told.stopped > 0 && !told.over_since(&MemoryStops::default()), "{told:?}");
}
