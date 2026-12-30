use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use weft_adapter_fakes::{ManualClock, MemoryRuntime};
use weft_contracts::{RoutingTable, Upstreams};
use weft_domain::{ConfigKind, DeploySpec, Service, ServiceKind};
use weft_ports::Runtime;
use weft_testkit::TempDir;
use weft_testkit::runtime::long_running;

use super::super::Apps;

/// Keeps a build of `project`'s `revision` here that runs one worker (which needs no port to count as started).
fn build(data: &TempDir, project: &str, revision: &str) {
    let builds = data.path().join("builds").join(project);
    std::fs::create_dir_all(builds.join(revision)).unwrap();
    let mut spec = DeploySpec::empty(ConfigKind::Procfile);
    spec.services.push(Service {
        name: "worker".to_owned(),
        command: "python3 work.py".to_owned(),
        kind: ServiceKind::Worker,
    });
    std::fs::write(builds.join(format!("{revision}.deploy.json")), serde_json::to_vec(&spec).unwrap())
        .unwrap();
}

/// The agent's apps on `data`, as an agent started there finds them.
fn apps(data: &TempDir, runtime: &Arc<MemoryRuntime>) -> Apps {
    let runtime = Box::new(Arc::clone(runtime));
    Apps::new(data.path().to_path_buf(), runtime, Duration::from_secs(1), Box::new(ManualClock::at(1_000)))
}

fn routing(revision: &str) -> RoutingTable {
    serde_json::from_value(json!({ "routes": [
        {"host": "shop.weft.test", "project": "prj_1", "revision": revision, "environment": "production"},
    ]}))
    .unwrap()
}

/// What `upstreams.json` tells the router the disk floor stopped.
fn told_the_router(data: &TempDir) -> Vec<String> {
    let bytes = std::fs::read(data.path().join("upstreams.json")).unwrap();
    let upstreams: Upstreams = serde_json::from_slice(&bytes).unwrap();
    upstreams.filled_disk.into_iter().collect()
}

#[test]
fn stops_an_app_with_its_files_and_nothing_starts_it_again_not_even_the_next_agent() {
    let data = TempDir::new("agent-filled");
    build(&data, "prj_1", "rev_1");
    let runtime = Arc::new(MemoryRuntime::default());
    let first = apps(&data, &runtime);
    assert!(first.reconcile(&routing("rev_1")).is_empty());
    assert!(first.running_apps().unwrap().contains("prj_1/rev_1"));

    first.stop_for_disk("prj_1/rev_1", "this server's disk is nearly full").unwrap();
    assert!(first.running_apps().unwrap().is_empty(), "its processes are stopped");
    assert!(data.path().join("builds/prj_1/rev_1").is_dir(), "its files are kept");
    assert_eq!(told_the_router(&data), ["prj_1/rev_1"]);
    let written = std::fs::read_to_string(data.path().join("filled-disk.json")).unwrap();
    assert!(written.contains("prj_1/rev_1"), "written down for the next agent: {written}");

    // The next agent, its turn, a freeze and a wake leave it stopped.
    let next = apps(&data, &runtime);
    assert!(next.is_stopped("prj_1", "rev_1"));
    assert!(next.reconcile(&routing("rev_1")).is_empty());
    assert!(next.running_apps().unwrap().is_empty(), "its turn starts nothing");
    assert_eq!(next.freeze("prj_1/rev_1"), Ok(()));
    let woken = next.wake("prj_1/rev_1").unwrap_err();
    assert!(woken.contains("filling its server's disk"), "{woken}");
    assert!(next.running_apps().unwrap().is_empty(), "nothing woke it");
    let spec = next.spec("prj_1", "rev_1").unwrap();
    assert!(
        next.launch(("prj_1", "rev_1"), &spec, 1, crate::tests::LIVE, false, None).is_err(),
        "nor a launch"
    );
    assert_eq!(told_the_router(&data), ["prj_1/rev_1"]);
}

#[test]
fn a_deploy_runs_the_new_revision_and_forgets_the_stopped_one_once_nothing_routes_it() {
    let data = TempDir::new("agent-filled-deploy");
    build(&data, "prj_1", "rev_1");
    build(&data, "prj_1", "rev_2");
    let runtime = Arc::new(MemoryRuntime::default());
    let apps = apps(&data, &runtime);
    assert!(apps.reconcile(&routing("rev_1")).is_empty());
    apps.stop_for_disk("prj_1/rev_1", "this server's disk is nearly full").unwrap();

    assert!(apps.reconcile(&routing("rev_2")).is_empty());
    assert_eq!(apps.running_apps().unwrap().into_iter().collect::<Vec<_>>(), ["prj_1/rev_2"]);
    assert!(!apps.is_stopped("prj_1", "rev_1"), "forgotten once no table routes it");
    assert!(told_the_router(&data).is_empty());
}

#[test]
fn an_app_has_no_measure_while_the_output_of_a_running_process_cannot_be_sized_and_has_one_once_it_ended() {
    let data = TempDir::new("agent-filled-unsized");
    let runtime = Arc::new(MemoryRuntime::default());
    let apps = apps(&data, &runtime);
    let (web, worker) = ("prj_1.rev_1.web", "prj_1.rev_1.worker");
    for id in [web, worker, "prj_2.rev_2.web"] {
        runtime.start(&long_running(id, &data)).unwrap();
    }
    runtime.print(web, "four");
    let counted = || apps.running_outputs().unwrap().into_iter().collect::<Vec<_>>();
    let app = |outputs| ("prj_1/rev_1".to_owned(), outputs);
    let other = ("prj_2/rev_2".to_owned(), Some(vec![0]));
    for unsized_one in [web, worker] {
        runtime.cannot_size_output(Some(unsized_one));
        assert_eq!(counted(), [app(None), other.clone()], "{unsized_one}");
    }
    runtime.exit(worker, Some(0), "");
    assert_eq!(counted(), [app(Some(vec![4])), other], "it ended, and its output is gone");
}

#[test]
fn refuses_to_stop_what_is_not_an_app() {
    let data = TempDir::new("agent-filled-not");
    let runtime = Arc::new(MemoryRuntime::default());
    assert!(apps(&data, &runtime).stop_for_disk("shop", "full").is_err());
}
