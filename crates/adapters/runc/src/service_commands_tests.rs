//! Commands in a real service: see `services_tests.rs`. What each leaves is looked for on the server, by the processes
//! that were in its cgroup and by what they go on writing.

use weft_ports::{ProcessSpec, ProcessStatus, Runtime, RuntimeError};
use weft_testkit::time_that_ran::Limit;

use super::*;
use crate::procs::child_named;
use crate::runtime::tests::{Fixture, eventually, fixture};
use crate::services::tests::{AGENT, ID, kept, service_in, started};

/// A service that goes on until it is told to end.
const SERVES: &str = "trap 'exit 0' INT; echo up; while :; do sleep 0.1; done";

/// A command with a child, and that one's own, in a session of its own: each ignores every signal it can, and writes to
/// `/data/beats` for as long as it runs.
const GOES_ON: &str = "trap '' INT TERM HUP; echo dumping
beats() { while :; do echo beat >>/data/beats; sleep 0.05; done; }; (beats & beats) & beats";

const LONG: Duration = Duration::from_secs(60);

fn sh(script: &str) -> Vec<String> {
    ["/bin/sh", "-c", script].map(str::to_owned).into()
}

fn serving(runtime: &RuncRuntime, dir: &Path) -> ProcessSpec {
    started(runtime, &service_in(dir, "image", SERVES, AGENT))
}

/// What runs in the service beside its own processes, once `GOES_ON` has all of its own. Some of it, each `sleep`, ends
/// by itself.
pub(crate) fn going_on(runtime: &RuncRuntime) -> Vec<Proc> {
    let found = || -> Vec<Proc> {
        let (within, _) = cgroup(runtime, ID).unwrap();
        let commands = std::fs::read_dir(within).unwrap().flatten();
        let commands = commands.filter(|entry| entry.file_name().to_string_lossy().starts_with(NAMED));
        let pids = commands.flat_map(|entry| std::fs::read_to_string(entry.path().join("cgroup.procs")));
        pids.flat_map(|pids| pids.lines().map(|pid| pid.parse().unwrap()).collect::<Vec<u32>>())
            .filter_map(Proc::now)
            .collect()
    };
    // One about to become a `sleep` is named as its shell is, and has none itself. So a shell is known by its `sleep`, and
    // counts from then on: on a busy machine the three seldom have theirs at one and the same look.
    let mut shells = Vec::new();
    eventually(|| {
        for process in found() {
            if !shells.contains(&process) && child_named(process.pid, "sleep").is_some() {
                shells.push(process);
            }
        }
        shells.len() >= 3
    });
    found()
}

/// Runs `GOES_ON` until its limit, which passes once `meanwhile` is done with what runs of it, and never before, however
/// slow the machine is. It passes too when one of them fails: the scope waits for the command, which never ends.
fn past_its_limit(runtime: &RuncRuntime, meanwhile: impl FnOnce(&[Proc])) -> (Vec<Proc>, CommandOutcome) {
    std::thread::scope(|scope| {
        let (limit, passed) = mpsc::channel::<()>();
        let left = move |_| match passed.try_recv() {
            Err(mpsc::TryRecvError::Disconnected) => Duration::ZERO,
            _ => LONG,
        };
        let ended = scope.spawn(move || run_while(runtime, ID, &sh(GOES_ON), left));
        let command = going_on(runtime);
        meanwhile(&command);
        drop(limit);
        (command, ended.join().unwrap().unwrap())
    })
}

/// That none of `command` runs, that nothing beats on, and that the service runs as it did, its first process `first`.
pub(crate) fn nothing_left(runtime: &RuncRuntime, spec: &ProcessSpec, command: &[Proc], first: Option<u32>) {
    assert!(!command.iter().any(Proc::runs), "{command:?}");
    let beats = kept(spec, "beats");
    std::thread::sleep(Duration::from_millis(300));
    assert!(!beats.is_empty() && kept(spec, "beats") == beats);
    assert_eq!(network::first_pid(runtime, ID), first, "the service was touched");
    assert_eq!(runtime.processes().unwrap(), [(ID.to_owned(), ProcessStatus::Running)]);
}

fn refused(ran: Result<CommandOutcome, RuntimeError>, saying: &str) {
    let said = ran.unwrap_err().to_string();
    assert!(said.contains(ID) && said.contains(saying), "{said}");
}

fn contract() -> (RuncRuntime, Fixture) {
    let mut fixture = fixture();
    (fixture.runtime.take().unwrap(), fixture)
}

weft_testkit::runtime_services_contract!(
    contract(),
    service = |fixture: &Fixture| { service_in(fixture.dir.path(), "image", SERVES, AGENT) }
);

#[test]
fn runs_the_words_as_they_are_as_the_services_user_with_its_variables_and_its_limits() {
    let fixture = fixture();
    let runtime = fixture.runtime();
    serving(runtime, fixture.dir.path());
    let ran = |words: &[String]| runtime.run_in(ID, words, LONG).unwrap();
    let said = ran(&sh("id; echo \"$KEPT $GREETING\"; cat /proc/self/status")).output_tail;
    assert!(said.starts_with("uid=4711(weft) gid=4712(weft) groups=4712(weft)\nimage hello\n"), "{said}");
    for line in ["CapEff:\t0000000000000000", "CapBnd:\t0000000000000000", "NoNewPrivs:\t1", "Seccomp:\t2"] {
        assert!(said.contains(line), "{line}: {said}");
    }
    let unread = ran(&["/bin/cat", "$HOME; id"].map(str::to_owned));
    assert!(unread.output_tail.contains("$HOME; id") && !unread.output_tail.contains("uid="), "{unread:?}");
    // In its service's cgroup, or in one below it, whichever limits that has.
    let services = format!(":{}/{ID}", fixture.cgroups);
    let held = |process: &Proc| {
        let groups = std::fs::read_to_string(format!("/proc/{}/cgroup", process.pid));
        groups.is_ok_and(|groups| groups.lines().all(|line| line.contains(&services)))
    };
    let (_, ended) = past_its_limit(runtime, |command| {
        for process in command {
            // A `sleep` that ends leaves its cgroups before it is gone.
            eventually(|| held(process) || !process.runs());
        }
        let shells = command.iter().filter(|process| process.runs_as(&["sh"])).count();
        assert!(shells >= 3, "{shells} of its shells run: {command:?}");
    });
    assert!(ended.timed_out, "{ended:?}");
    refused(runtime.run_in(ID, &["/bin/none".to_owned()], LONG), "/bin/none");
}

/// `Outlives` in `specs/tla/ServiceOps.tla`: a restore that went on past its end would write beside the next.
#[test]
fn leaves_nothing_of_a_command_past_its_limit_that_made_children_and_ignores_every_signal() {
    let fixture = fixture();
    let runtime = fixture.runtime();
    let spec = serving(runtime, fixture.dir.path());
    let first = network::first_pid(runtime, ID);
    let (command, ended) = past_its_limit(runtime, |_| ());
    // Killed one by one, on cgroup v1, a shell may live to say that its `sleep` was.
    let mut said = ended.output_tail.lines();
    assert!(said.next() == Some("dumping") && said.all(|line| line == "Killed"), "{ended:?}");
    assert!(ended.timed_out, "{ended:?}");
    nothing_left(runtime, &spec, &command, first);
}

#[test]
fn ends_with_its_first_process_and_takes_along_what_that_left_running() {
    let fixture = fixture();
    let runtime = fixture.runtime();
    let spec = serving(runtime, fixture.dir.path());
    let first = network::first_pid(runtime, ID);
    let limit = Limit::of(LONG / 2);
    let left = GOES_ON.replace("& beats)", "& sleep 1; exit 3)").replace(") & beats", ")");
    let ended = runtime.run_in(ID, &sh(&left), LONG).unwrap();
    assert_eq!((ended.exit_code, ended.timed_out), (Some(3), false), "{ended:?}");
    assert!(!limit.is_over(), "waited for what it left: {:?}", limit.ran());
    nothing_left(runtime, &spec, &[], first);
}

/// The agent as root, or the runtime service: it dies in the middle, and all it ran runs on.
#[test]
fn what_an_earlier_runtime_left_is_stopped_before_the_next_runs_anything() {
    let mut fixture = fixture();
    let spec = serving(fixture.runtime(), fixture.dir.path());
    let first = network::first_pid(fixture.runtime(), ID);
    let earlier = std::sync::Arc::new(fixture.runtime.take().unwrap());
    earlier.hand_over();
    let running = std::sync::Arc::clone(&earlier);
    let ended = std::thread::spawn(move || running.run_in(ID, &sh(GOES_ON), LONG));
    let command = going_on(&earlier);
    fixture.runtime = Some(RuncRuntime::new(fixture.dir.path().join("run"), &fixture.cgroups).unwrap());
    nothing_left(fixture.runtime(), &spec, &command, first);
    // A dead one takes nothing away any more. This one does as it ends, under the name the next command has too.
    assert!(!ended.join().unwrap().unwrap().succeeded);
    assert!(fixture.runtime().run_in(ID, &sh("exit 0"), LONG).unwrap().succeeded);
}

#[test]
fn says_that_the_service_stopped_meanwhile_or_does_not_run() {
    let fixture = fixture();
    let runtime = fixture.runtime();
    let spec = serving(runtime, fixture.dir.path());
    let stopped = |stop: &dyn Fn()| {
        std::thread::scope(|scope| {
            let ended = scope.spawn(|| runtime.run_in(ID, &sh(GOES_ON), LONG));
            let command = going_on(runtime);
            stop();
            refused(ended.join().unwrap(), STOPPED);
            assert!(!command.iter().any(Proc::runs), "{command:?}");
        });
        refused(runtime.run_in(ID, &sh("exit 0"), LONG), NO_SERVICE);
    };
    stopped(&|| drop(runtime.call(["kill", ID, "KILL"]).unwrap()));
    started(runtime, &spec);
    stopped(&|| runtime.stop(ID).unwrap());
}
