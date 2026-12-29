use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use weft_adapter_fakes::MemoryRuntime;
use weft_domain::{AppLimits, EnvTarget, ImageConfig};
use weft_ports::{CommandOutcome, HeldTo, ImageProcess, ProcessSpec, ProcessStatus, Runtime, Usage};

use super::SplitRuntime;

struct Split {
    runtime: SplitRuntime,
    service: Arc<MemoryRuntime>,
    own: Arc<MemoryRuntime>,
}

fn split() -> Split {
    let (service, own) = (Arc::new(MemoryRuntime::default()), Arc::new(MemoryRuntime::default()));
    let runtime = SplitRuntime::new(Box::new(Arc::clone(&service)), Box::new(Arc::clone(&own)));
    Split { runtime, service, own }
}

fn app(id: &str) -> ProcessSpec {
    ProcessSpec {
        id: id.to_owned(),
        command: "serve".to_owned(),
        build: "/builds/prj_1/rev_1".into(),
        dir: "/builds/prj_1/rev_1".into(),
        env: Vec::new(),
        limits: AppLimits::for_environment(EnvTarget::Preview),
        image: None,
        toolchain: Vec::new(),
        calls: None,
        service: None,
    }
}

fn image(id: &str) -> ProcessSpec {
    let rootfs = "/builds/prj_1/rev_1/rootfs".into();
    ProcessSpec {
        image: Some(ImageProcess { rootfs, config: ImageConfig::default(), port: 20_001 }),
        ..app(id)
    }
}

fn ids(runtime: &MemoryRuntime) -> Vec<String> {
    runtime.processes().unwrap().into_iter().map(|(id, _)| id).collect()
}

#[test]
fn starts_an_app_in_the_service_and_an_image_app_in_the_agents_own_runtime() {
    let split = split();
    split.runtime.start(&app("prj_1.rev_1.web")).unwrap();
    split.runtime.start(&image("prj_2.rev_1.web")).unwrap();
    assert_eq!(ids(&split.service), ["prj_1.rev_1.web"]);
    assert_eq!(ids(&split.own), ["prj_2.rev_1.web"]);
    let all: Vec<String> = split.runtime.processes().unwrap().into_iter().map(|(id, _)| id).collect();
    assert_eq!(all, ["prj_1.rev_1.web", "prj_2.rev_1.web"], "both, sorted by id");
}

#[test]
fn leaves_an_app_the_agent_ran_before_where_it_runs_and_starts_it_again_in_the_service() {
    let (service, own) = (Arc::new(MemoryRuntime::default()), Arc::new(MemoryRuntime::default()));
    own.start(&app("prj_1.rev_1.web")).unwrap();
    let runtime = SplitRuntime::new(Box::new(Arc::clone(&service)), Box::new(Arc::clone(&own)));
    runtime.start(&app("prj_1.rev_1.web")).unwrap();
    assert_eq!(ids(&own), ["prj_1.rev_1.web"], "still running where it ran, and nowhere else");
    assert!(ids(&service).is_empty());
    own.exit("prj_1.rev_1.web", Some(1), "it fell over");
    runtime.start(&app("prj_1.rev_1.web")).unwrap();
    assert!(ids(&own).is_empty(), "the one that exited is gone");
    assert_eq!(ids(&service), ["prj_1.rev_1.web"]);
}

#[test]
fn stops_a_process_on_both_runtimes() {
    let split = split();
    split.runtime.start(&app("prj_1.rev_1.web")).unwrap();
    split.own.start(&app("prj_1.rev_1.web")).unwrap();
    split.runtime.stop("prj_1.rev_1.web").unwrap();
    assert!(ids(&split.service).is_empty());
    assert!(ids(&split.own).is_empty());
}

#[test]
fn reads_each_process_from_the_runtime_that_runs_it() {
    let split = split();
    split.runtime.start(&app("prj_1.rev_1.web")).unwrap();
    split.runtime.start(&image("prj_2.rev_1.web")).unwrap();
    split.service.print("prj_1.rev_1.web", "listening on 3000\n");
    split.own.print("prj_2.rev_1.web", "image up\n");
    split.own.set_usage("prj_2.rev_1.web", Usage { cpu_ms: 40, memory_mb: 12 });
    split.own.set_pids("prj_2.rev_1.web", vec![41, 42]);
    split.own.stop_for_memory("prj_2.rev_1.web", true);
    assert_eq!(split.runtime.output_tail("prj_1.rev_1.web"), "listening on 3000\n");
    assert_eq!(split.runtime.read_output("prj_2.rev_1.web", 0).0, "image up\n");
    assert_eq!(split.runtime.usage("prj_2.rev_1.web"), Some(Usage { cpu_ms: 40, memory_mb: 12 }));
    assert_eq!(split.runtime.pids("prj_2.rev_1.web"), Some(vec![41, 42]));
    let stopped = |id: &str| split.runtime.memory_stops(id).map(|told| told.stopped);
    assert_eq!((stopped("prj_1.rev_1.web"), stopped("prj_2.rev_1.web")), (Some(0), Some(1)));
    split.runtime.limit("prj_2.rev_1.web", AppLimits::for_environment(EnvTarget::Production)).unwrap();
    let limits = split.own.spec("prj_2.rev_1.web").map(|spec| spec.limits);
    assert_eq!(limits, Some(AppLimits::for_environment(EnvTarget::Production)));
}

#[test]
fn says_what_a_process_on_either_side_is_held_to() {
    let split = split();
    split.runtime.start(&app("prj_1.rev_1.web")).unwrap();
    split.runtime.start(&image("prj_2.rev_1.web")).unwrap();
    split.service.set_used_mb("prj_1.rev_1.web", 40);
    split.own.set_used_mb("prj_2.rev_1.web", 200);
    let [preview, production] = [EnvTarget::Preview, EnvTarget::Production].map(AppLimits::for_environment);
    split.runtime.limit("prj_2.rev_1.web", production).unwrap();
    let in_service = split.runtime.held_to("prj_1.rev_1.web");
    assert_eq!(in_service, Some(HeldTo { limits: preview, used_mb: 40 }));
    assert_eq!(split.runtime.held_to("prj_2.rev_1.web"), Some(HeldTo { limits: production, used_mb: 200 }));
}

#[test]
fn snapshots_in_the_service_and_restores_there() {
    let split = split();
    split.own.cannot_snapshot("runc does not snapshot a rootless container");
    assert_eq!(split.runtime.snapshots(), Ok(()), "the service's answer");
    split.runtime.start(&app("prj_1.rev_1.web")).unwrap();
    let image = Path::new("/data/snapshots/prj_1.rev_1.web");
    split.runtime.checkpoint("prj_1.rev_1.web", image).unwrap();
    assert!(split.runtime.processes().unwrap().is_empty());
    split.runtime.restore(&app("prj_1.rev_1.web"), image).unwrap();
    assert_eq!(split.service.restored(), ["prj_1.rev_1.web"]);
    assert_eq!(split.runtime.processes().unwrap(), [("prj_1.rev_1.web".to_owned(), ProcessStatus::Running)]);
}

#[test]
fn says_the_service_cannot_snapshot_when_it_cannot() {
    let split = split();
    split.service.cannot_snapshot("CRIU is not installed");
    assert_eq!(split.runtime.snapshots(), Err("CRIU is not installed".to_owned()));
}

/// The runtime service moves to another release while the agent runs on.
#[test]
fn runs_services_as_the_runtime_service_says_each_time_it_is_asked() {
    let split = split();
    let says = |why: &str| assert_eq!(split.runtime.runs_services(), Err(why.to_owned()));
    split.own.cannot_run_services("an ordinary user's runtime runs none");
    split.service.cannot_run_services("it is of an earlier release");
    says("it is of an earlier release");
    split.service.can_run_services();
    assert_eq!(split.runtime.runs_services(), Ok(()));
    let dir = weft_testkit::TempDir::new("split-runtime");
    split.runtime.start(&weft_testkit::runtime::service("svc_1", dir.path())).unwrap();
    assert_eq!((ids(&split.service), ids(&split.own)), (vec!["svc_1".to_owned()], Vec::new()));
}

#[test]
fn runs_a_command_in_a_service_where_that_runs() {
    let split = split();
    let dir = weft_testkit::TempDir::new("split-runtime");
    split.runtime.start(&weft_testkit::runtime::service("svc_1", dir.path())).unwrap();
    split.own.commands_end(|_, _| panic!("asked the agent's own runtime"));
    split.service.commands_end(|id, words| CommandOutcome {
        succeeded: true,
        exit_code: Some(0),
        timed_out: false,
        output_tail: format!("{id}: {}", words.join(" ")),
    });
    let ran = |id: &str| split.runtime.run_in(id, &["pg_dump".to_owned()], Duration::from_secs(1));
    assert_eq!(ran("svc_1").unwrap().output_tail, "svc_1: pg_dump");
    assert!(ran("svc_2").is_err());
}

/// Two runtimes behave as one: the port's contract, unchanged.
fn two() -> SplitRuntime {
    SplitRuntime::new(Box::new(MemoryRuntime::default()), Box::new(MemoryRuntime::default()))
}

weft_testkit::runtime_contract!((two(), ()));

/// Over a runtime service that runs no services, whatever the agent's own runtime could.
mod without_services {
    use super::*;

    fn without() -> SplitRuntime {
        let split = split();
        split.service.cannot_run_services("it is of an earlier release");
        split.runtime
    }

    weft_testkit::runtime_contract!((without(), ()));
}
