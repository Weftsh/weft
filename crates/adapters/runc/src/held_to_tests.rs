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

/// From 512 MB to 128 and back, as the agent does it (decision 0257): the kernel holds the same process to each.
#[test]
fn a_running_app_gets_less_memory_and_more_again_in_place() {
    let fixture = fixture();
    let mut web = spec("prj_1.rev_1.web", ": > up; exec sleep 60", &build(&fixture, "rev_1"));
    web.limits = AppLimits::for_environment(EnvTarget::Production);
    let runtime = fixture.runtime();
    runtime.start(&web).unwrap();
    let group = format!("{}/{}", fixture.cgroups.trim_start_matches('/'), web.id);
    let kernel = || {
        let (v2, v1) = (format!("{group}/memory.max"), format!("memory/{group}/memory.limit_in_bytes"));
        let root = Path::new("/sys/fs/cgroup");
        let said = std::fs::read_to_string(root.join(v2)).or_else(|_| std::fs::read_to_string(root.join(v1)));
        said.unwrap().trim().parse::<u64>().unwrap()
    };
    // `start` returns before the container's first process has made the app's: until then there is one pid, not two.
    eventually(|| fixture.dir.path().join("builds/prj_1/rev_1/up").exists());
    let pids = runtime.pids(&web.id).unwrap();
    assert_eq!(pids.len(), 2, "the container's first process and the app: {pids:?}");
    for (memory_mb, bytes) in [(512, 536_870_912), (128, 134_217_728), (512, 536_870_912)] {
        runtime.limit(&web.id, AppLimits { memory_mb, ..web.limits }).unwrap();
        assert_eq!(kernel(), bytes);
        let held = runtime.held_to(&web.id).unwrap();
        assert_eq!(held.limits.memory_mb, memory_mb);
        assert!(held.used_mb * 10 < 128 * 9, "little enough for the agent to lower it: {held:?}");
        assert_eq!(runtime.pids(&web.id).unwrap(), pids, "the same process");
        eprintln!("{memory_mb} MB: the kernel holds pids {pids:?} to {bytes} bytes");
    }
}
