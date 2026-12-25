//! The first few make real containers: see `runtime_tests.rs`. `specs/tla/StartChecks.tla` is what they hold the code to.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use weft_ports::Runtime;
use weft_testkit::TempDir;

use super::{CHECK, unheard};
use crate::builds::tests::Sh;
use crate::runtime::tests::{Fixture, build, eventually, fixture, spec};
use crate::{BuildContainers, Engine, RuncRuntime};

/// Another runtime of the same server: a folder of its own, and its containers' cgroups under the same parent.
fn beside(fixture: &Fixture, folder: &str) -> RuncRuntime {
    RuncRuntime::new(fixture.dir.path().join(folder), &fixture.cgroups).unwrap()
}

/// Stops the fixture's runtime as a kill does, leaving what it made, and starts it again in its folder.
fn started_again(fixture: &mut Fixture) -> &RuncRuntime {
    fixture.runtime().hand_over();
    drop(fixture.runtime.take());
    fixture.runtime = Some(beside(fixture, "run"));
    fixture.runtime()
}

/// The cgroup the fixture's containers' own are made in, in every hierarchy.
fn cgroups(fixture: &Fixture) -> Vec<PathBuf> {
    let root = Path::new("/sys/fs/cgroup");
    let hierarchies = std::fs::read_dir(root).unwrap().flatten().map(|entry| entry.path());
    let parent = fixture.cgroups.trim_start_matches('/');
    hierarchies.chain([root.to_path_buf()]).map(|at| at.join(parent)).collect()
}

/// What there is named after a check: in the runtime's folder, in its bundles and state, and among the cgroups.
fn left(fixture: &Fixture) -> Vec<String> {
    let run = fixture.dir.path().join("run");
    let folders = [vec![run.join("bundles"), run.join("state"), run], cgroups(fixture)].concat();
    let entries = folders.iter().filter_map(|folder| std::fs::read_dir(folder).ok()).flatten().flatten();
    let paths = entries.map(|entry| entry.path().display().to_string());
    paths.filter(|path| path.rsplit('/').next().is_some_and(|name| name.starts_with("weft-check"))).collect()
}

#[test]
fn a_check_is_not_stopped_by_the_check_of_another_runtime_of_the_server() {
    let fixture = fixture();
    let other = beside(&fixture, "other");
    other.start(&spec("weft-check", "sleep 60", &build(&fixture, "rev_1"))).unwrap();
    assert_eq!(fixture.runtime().check(), Ok(()));
    let running = other.processes().unwrap();
    assert!(matches!(&running[..], [(_, weft_ports::ProcessStatus::Running)]), "left alone: {running:?}");
}

#[test]
fn runtimes_of_one_server_check_at_the_same_time() {
    let fixture = fixture();
    let runtimes = ["a", "b", "c"].map(|folder| beside(&fixture, folder));
    let builds = ["d", "e", "f"].map(|folder| {
        BuildContainers::new(fixture.dir.path().join(folder), &fixture.cgroups, Box::new(Sh)).unwrap()
    });
    std::thread::scope(|scope| {
        let apps = runtimes.iter().map(|runtime| scope.spawn(|| runtime.check()));
        let builds = builds.iter().map(|runner| scope.spawn(|| runner.check()));
        let all: Vec<_> = apps.chain(builds).collect();
        for check in all {
            assert_eq!(check.join().unwrap(), Ok(()));
        }
    });
    for group in cgroups(&fixture) {
        drop(std::fs::remove_dir(group.join("builds")));
    }
}

#[test]
fn a_start_removes_the_checks_that_earlier_ones_left_and_takes_none_for_an_app() {
    let mut fixture = fixture();
    let folder = build(&fixture, "rev_1");
    let web = spec("prj_1.rev_1.web", "sleep 60", &folder);
    fixture.runtime().start(&web).unwrap();
    // Killed while its check ran: as releases before named it, and as one is named now.
    for id in ["weft-check", "weft-check-0b5e"] {
        fixture.runtime().start(&spec(id, "sleep 60", &folder)).unwrap();
    }
    // Killed while it cleared another away, whose bundle was gone already and whose state runc had not written yet.
    std::fs::create_dir(fixture.dir.path().join("run/state/weft-check-77aa")).unwrap();
    assert!(left(&fixture).len() > 4, "{:?}", left(&fixture));

    let next = started_again(&mut fixture);

    let apps = next.processes().unwrap();
    assert_eq!(apps, [(web.id, weft_ports::ProcessStatus::Running)], "the app runs on, and is all there is");
    assert_eq!(next.check(), Ok(()));
    assert_eq!(left(&fixture), Vec::<String>::new());
}

/// The `runc run` a killed agent leaves goes on alone (its unit's `KillMode` is `process`), and makes its container
/// after the next agent looked, unless that takes away what it needs. Each round starts the next agent a little later
/// in it.
#[test]
fn a_start_leaves_nothing_of_a_check_that_was_still_being_made() {
    let mut fixture = fixture();
    let folder = build(&fixture, "rev_1");
    // ast-grep-ignore: test-wait-counted-in-looks -- rounds: the sleep is how late the next agent starts in each.
    for round in 0..8 {
        let runtime = fixture.runtime();
        let check = spec(&format!("weft-check-{round}"), CHECK, &folder);
        runtime.prepare(&check).unwrap();
        let joined = crate::isolation::for_app(runtime, &check).unwrap();
        runtime.write_config(&check, Some(&joined)).unwrap();
        let mut command = runtime.run_command(&check, Some(&joined));
        let mut alone = command.stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
        std::thread::sleep(Duration::from_millis(15 * round));

        let next = started_again(&mut fixture);

        assert_eq!(next.check(), Ok(()), "round {round}");
        assert_eq!(next.processes().unwrap(), [], "round {round}");
        alone.wait().unwrap();
        // The kernel lets go of a cgroup a moment after its last process.
        eventually(|| left(&fixture).is_empty());
    }
}

#[test]
fn a_check_where_no_container_can_be_made_says_why() {
    let fixture = fixture();
    // A file where runc keeps what it knows.
    let state = fixture.dir.path().join("run/state");
    std::fs::remove_dir(&state).unwrap();
    std::fs::write(&state, "").unwrap();
    let why = fixture.runtime().check().unwrap_err();
    assert!(why.contains("not a directory"), "{why}");
}

#[test]
fn a_check_starts_eight_commands_and_waits_for_each_before_its_word() {
    let dir = TempDir::new("check-children");
    let children = dir.path().join("children");
    let stand_in = dir.path().join("sh");
    std::fs::write(&stand_in, format!("#!/bin/sh\necho started >> '{}'\n", children.display())).unwrap();
    std::fs::set_permissions(&stand_in, std::fs::Permissions::from_mode(0o755)).unwrap();

    let ran = Command::new("/bin/sh").arg("-c").arg(CHECK).env("PATH", dir.path()).output().unwrap();

    assert!(ran.status.success(), "{ran:?}");
    assert_eq!(String::from_utf8_lossy(&ran.stdout), "weft-check\n");
    assert_eq!(std::fs::read_to_string(&children).unwrap().lines().count(), 8);
}

#[test]
fn under_gvisor_a_check_that_heard_nothing_says_where_a_runsc_that_works_comes_from() {
    let gvisor = Engine::Gvisor { platform: None };

    let said = unheard(&gvisor, "container", "");

    assert!(said.starts_with("a test container said \"\""), "{said}");
    assert!(said.contains("install runsc from gVisor's own repository"), "{said}");
}

#[test]
fn under_runc_a_check_that_heard_nothing_says_only_what_it_heard() {
    assert_eq!(unheard(&Engine::Runc, "build", "oops"), "a test build said \"oops\"");
}
