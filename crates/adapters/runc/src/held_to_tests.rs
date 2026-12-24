//! What a running container is said to be held to, after everything that sets it. Real containers: see
//! `runtime_tests.rs`; a restore's is in `snapshot_tests.rs`.

use weft_domain::EnvTarget;

use super::tests::{build, eventually, fixture, spec};
use super::*;

#[test]
fn says_the_limits_last_set_after_the_agent_was_started_again_and_none_once_the_app_ended() {
    let mut fixture = fixture();
    let command = "until [ -e go ]; do sleep 0.05; done";
    let web = spec("prj_1.rev_1.web", command, &build(&fixture, "rev_1"));
    let production = AppLimits::for_environment(EnvTarget::Production);
    fixture.runtime().start(&web).unwrap();
    let held = fixture.runtime().held_to(&web.id).expect("its limits and its cgroup can be read");
    assert_eq!(held.limits, web.limits);
    assert!(held.used_mb <= web.limits.memory_mb, "{held:?}");
    fixture.runtime().limit(&web.id, production).unwrap();
    fixture.runtime().hand_over();
    drop(fixture.runtime.take());
    fixture.runtime = Some(RuncRuntime::new(fixture.dir.path().join("run"), &fixture.cgroups).unwrap());
    let next = fixture.runtime();
    assert_eq!(next.held_to(&web.id).map(|held| held.limits), Some(production));
    std::fs::write(fixture.dir.path().join("builds/prj_1/rev_1/go"), "").unwrap();
    eventually(|| matches!(next.processes().unwrap().first(), Some((_, ProcessStatus::Exited { .. }))));
    assert_eq!(next.held_to(&web.id), None);
}
