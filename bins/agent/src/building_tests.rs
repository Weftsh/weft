use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use weft_adapter_fakes::{ManualClock, MemoryRuntime};
use weft_domain::{AppLimits, ConfigKind, DeploySpec, EnvTarget, Service, ServiceKind};
use weft_ports::Runtime;
use weft_testkit::TempDir;

use super::super::Apps;

/// A deploy with one worker, which needs no port to count as started.
fn spec() -> DeploySpec {
    let mut spec = DeploySpec::empty(ConfigKind::Procfile);
    let (name, command) = ("worker".to_owned(), "node jobs.js".to_owned());
    spec.services.push(Service { name, command, kind: ServiceKind::Worker });
    spec
}

#[test]
fn keeps_what_a_build_launched_as_it_was_until_a_table_read_after_its_job() {
    let data = TempDir::new("agent-building");
    std::fs::create_dir_all(data.path().join("builds/prj_1/rev_2")).unwrap();
    let routes = json!({ "routes": [
        {"host": "shop.weft.test", "project": "prj_1", "revision": "rev_1", "environment": "production"},
    ]});
    std::fs::write(data.path().join("routes.json"), routes.to_string()).unwrap();
    let runtime = Arc::new(MemoryRuntime::default());
    let (runs, clock) = (Box::new(Arc::clone(&runtime)), Box::new(ManualClock::at(1_000)));
    let apps = Apps::new(data.path().to_path_buf(), runs, Duration::from_secs(1), clock);

    apps.building("prj_1/rev_2".to_owned());
    apps.launch(("prj_1", "rev_2"), &spec(), 3, crate::tests::LIVE, false, None).unwrap();
    let limits = || apps.held.limits("prj_1/rev_2");
    for _ in 0..2 {
        assert!(apps.keep_routed(false).is_empty());
        assert_eq!(runtime.processes().unwrap().len(), 1, "stopped for a table that does not name it yet");
        assert_eq!(apps.replicas_of("prj_1", "rev_2"), 3, "as many as what it replaces runs");
        assert_eq!(limits(), AppLimits::for_environment(EnvTarget::Production));
    }

    // Its job ended, and the table read since routes it nowhere: another deploy won, or its report was refused.
    assert!(apps.keep_routed(true).is_empty());
    assert!(runtime.processes().unwrap().is_empty(), "nothing routes it, and nothing builds it");
    assert_eq!(limits(), AppLimits::for_environment(EnvTarget::Preview), "and nothing of it is remembered");
}
