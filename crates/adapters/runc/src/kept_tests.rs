//! What is kept on the disk of a container: its bundle, its records and its output, for as long as it runs or a frozen
//! app's snapshot may bring it back, and no longer (decision 0185). Real containers: see `runtime_tests.rs`.

use super::tests::{Fixture, build, eventually, fixture, spec};
use super::*;

/// What is kept in the runtime's folder that is named after an app.
pub(super) fn kept(fixture: &Fixture) -> Vec<String> {
    let mut names = Vec::new();
    let mut folders = vec![fixture.dir.path().join("run")];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap().flatten() {
            let name = entry.file_name().into_string().unwrap();
            if name.starts_with("prj_1.") {
                names.push(name);
            } else if entry.path().is_dir() {
                folders.push(entry.path());
            }
        }
    }
    names.sort();
    names
}

#[test]
fn forgets_a_frozen_apps_output_only_once_its_snapshot_is_and_never_a_running_apps() {
    let mut fixture = fixture();
    let web = spec("prj_1.rev_1.web", "echo up; exec sleep 60", &build(&fixture, "rev_1"));
    let runtime = fixture.runtime();
    runtime.start(&web).unwrap();
    eventually(|| runtime.output_tail(&web.id) == "up");
    // As a checkpoint leaves one: its container gone, what it is restored by kept. And one a release before left.
    let frozen = "prj_1.rev_2.web";
    for file in [runtime.log(frozen), runtime.record(frozen), runtime.log("prj_1.rev_3.web")] {
        std::fs::write(file, "kept").unwrap();
    }
    runtime.hand_over();
    drop(fixture.runtime.take());
    fixture.runtime = Some(RuncRuntime::new(fixture.dir.path().join("run"), &fixture.cgroups).unwrap());
    let next = fixture.runtime();
    assert!(!next.log("prj_1.rev_3.web").exists(), "left by a release that kept every output");
    assert!(
        next.log(frozen).exists() && next.record(frozen).exists(),
        "CRIU opens it again to restore the app"
    );
    for id in [frozen, web.id.as_str()] {
        next.forget_snapshot(id).unwrap();
    }
    assert!(kept(&fixture).iter().all(|name| !name.starts_with(frozen)), "{:?}", kept(&fixture));
    assert_eq!(next.output_tail(&web.id), "up", "one that runs keeps its output");
}
