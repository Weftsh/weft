use std::sync::Arc;

use serde_json::json;
use weft_adapter_fakes::{FixtureSource, ManualClock, MemoryRuntime, ScriptedRunner};
use weft_ports::{ProcessStatus, Runtime};
use weft_testkit::TempDir;

use super::*;

/// An agent whose control plane cannot be reached, on a server that has one routed revision with a worker.
fn stranded(data: &TempDir, runtime: Arc<MemoryRuntime>) -> Agent {
    let routes = json!({"routes": [
        {"host": "shop.weft.test", "project": "prj_1", "revision": "rev_1", "environment": "production"}
    ]});
    std::fs::write(data.path().join("routes.json"), routes.to_string()).unwrap();
    let builds = data.path().join("builds/prj_1");
    std::fs::create_dir_all(builds.join("rev_1")).unwrap();
    let mut spec = DeploySpec::empty(ConfigKind::Procfile);
    spec.services.push(weft_domain::Service {
        name: "worker".to_owned(),
        command: "node jobs.js".to_owned(),
        kind: weft_domain::ServiceKind::Worker,
    });
    std::fs::write(builds.join("rev_1.deploy.json"), serde_json::to_vec(&spec).unwrap()).unwrap();
    let config = Config {
        control_plane: "http://127.0.0.1:1".to_owned(),
        token: "t".to_owned(),
        server: weft_domain::ServerId::parse("srv_1").unwrap(),
        data_dir: data.path().to_path_buf(),
        poll: Duration::from_millis(10),
        build_timeout: Duration::from_secs(5),
        start_timeout: Duration::from_secs(5),
        git_base: "unused".to_owned(),
        router: "http://127.0.0.1:1".to_owned(),
    };
    Agent::new(
        config,
        Box::new(FixtureSource::new("acme/shop", &[])),
        Box::new(ScriptedRunner::default()),
        Box::new(runtime),
    )
}

#[test]
fn keeps_the_apps_running_while_the_control_plane_is_out_of_reach() {
    let data = TempDir::new("agent-stranded");
    let runtime = Arc::new(MemoryRuntime::default());
    let agent = stranded(&data, Arc::clone(&runtime));
    assert!(agent.run_once().is_err(), "the control plane is out of reach");
    assert_eq!(runtime.processes(), [("prj_1.rev_1.worker".to_owned(), ProcessStatus::Running)]);
    // It crashes; the next turn, still without the control plane, starts it again.
    runtime.exit("prj_1.rev_1.worker", Some(1), "boom");
    assert!(agent.run_once().is_err());
    assert_eq!(runtime.processes(), [("prj_1.rev_1.worker".to_owned(), ProcessStatus::Running)]);
}

fn running(runtime: &MemoryRuntime) -> bool {
    runtime.processes() == [("prj_1.rev_1.worker".to_owned(), ProcessStatus::Running)]
}

#[test]
fn restarts_a_crashing_process_at_once_then_backs_off() {
    let data = TempDir::new("agent-backoff");
    let runtime = Arc::new(MemoryRuntime::default());
    let clock = Arc::new(ManualClock::at(1_000_000));
    let agent = stranded(&data, Arc::clone(&runtime)).with_clock(Arc::clone(&clock));
    let _ = agent.run_once();
    assert!(running(&runtime));
    // First crash: back at once.
    runtime.exit("prj_1.rev_1.worker", Some(1), "boom");
    let _ = agent.run_once();
    assert!(running(&runtime));
    // Second crash soon after: it waits ten seconds.
    runtime.exit("prj_1.rev_1.worker", Some(1), "boom");
    let _ = agent.run_once();
    assert!(!running(&runtime), "restarted without waiting");
    clock.advance(Duration::from_secs(10));
    let _ = agent.run_once();
    assert!(running(&runtime));
    // Third: twenty seconds, from when the agent sees it.
    runtime.exit("prj_1.rev_1.worker", Some(1), "boom");
    let _ = agent.run_once();
    clock.advance(Duration::from_secs(19));
    let _ = agent.run_once();
    assert!(!running(&runtime));
    clock.advance(Duration::from_secs(1));
    let _ = agent.run_once();
    assert!(running(&runtime));
    // After a minute up, a crash is forgiven: back at once.
    clock.advance(Duration::from_secs(61));
    runtime.exit("prj_1.rev_1.worker", Some(1), "boom");
    let _ = agent.run_once();
    assert!(running(&runtime));
}
