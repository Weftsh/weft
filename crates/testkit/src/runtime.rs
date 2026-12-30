//! The `Runtime` contract: `weft_testkit::runtime_contract!(make())`, where `make()` returns
//! `(runtime, guard)`. Commands are plain `sh`, which every runtime can run. Each case's build is a folder of the
//! system temp dir, or of the folder `runtime_contract!(make(), builds = |guard| ...)` names for a runtime that
//! takes builds only from there.
//!
//! What it asks of a runtime that runs services is a macro of its own, `weft_testkit::runtime_services_contract!`.

use std::path::{Path, PathBuf};
use std::time::Duration;

use weft_domain::{AppLimits, EnvTarget, ImageConfig};
use weft_ports::{
    CommandOutcome, ProcessSpec, ProcessStatus, Runtime, RuntimeError, ServiceFolder, ServiceProcess,
};

use crate::TempDir;
use crate::time_that_ran::Limit;

/// A process that keeps running until it is stopped.
pub fn long_running(id: &str, dir: &TempDir) -> ProcessSpec {
    ProcessSpec {
        id: id.to_owned(),
        command: "sleep 60".to_owned(),
        build: dir.path().to_path_buf(),
        dir: dir.path().to_path_buf(),
        env: vec![("GREETING".to_owned(), "hello".to_owned())],
        limits: AppLimits::for_environment(EnvTarget::Preview),
        image: None,
        toolchain: Vec::new(),
        calls: None,
        service: None,
    }
}

/// A service that keeps running until it is stopped, with its image and its folders in `folder`, none of which is made.
pub fn service(id: &str, folder: &Path) -> ProcessSpec {
    let within = |name: &str, inside: &str| ServiceFolder {
        on_server: folder.join(name),
        inside: PathBuf::from(inside),
    };
    let words = |words: &[&str]| words.iter().map(|word| (*word).to_owned()).collect();
    ProcessSpec {
        id: id.to_owned(),
        command: String::new(),
        build: folder.to_path_buf(),
        dir: folder.to_path_buf(),
        env: vec![("GREETING".to_owned(), "hello".to_owned())],
        limits: AppLimits::for_environment(EnvTarget::Production),
        image: None,
        toolchain: Vec::new(),
        calls: None,
        service: Some(ServiceProcess {
            rootfs: folder.join("rootfs"),
            config: ImageConfig { entrypoint: words(&["sleep", "60"]), ..ImageConfig::default() },
            data: within("data", "/var/lib/service"),
            dumps: within("dumps", "/var/lib/dumps"),
            port: 20_432,
            listens: 5432,
        }),
    }
}

fn ids(runtime: &impl Runtime) -> Vec<String> {
    runtime.processes().unwrap().into_iter().map(|(id, _)| id).collect()
}

pub fn runs_a_process_it_starts(runtime: &impl Runtime, builds: &Path) {
    let dir = TempDir::within(builds, "runtime-contract");
    runtime.start(&long_running("prj_1.rev_1.web", &dir)).unwrap();
    assert_eq!(runtime.processes().unwrap(), [("prj_1.rev_1.web".to_owned(), ProcessStatus::Running)]);
    runtime.stop("prj_1.rev_1.web").unwrap();
}

pub fn leaves_a_running_process_alone_when_started_again(runtime: &impl Runtime, builds: &Path) {
    let dir = TempDir::within(builds, "runtime-contract");
    runtime.start(&long_running("prj_1.rev_1.web", &dir)).unwrap();
    runtime.start(&long_running("prj_1.rev_1.web", &dir)).unwrap();
    assert_eq!(runtime.processes().unwrap(), [("prj_1.rev_1.web".to_owned(), ProcessStatus::Running)]);
    runtime.stop("prj_1.rev_1.web").unwrap();
}

/// What it printed goes with it: an output kept after its process fills the disk of a server that runs hundreds of
/// revisions, and is nobody's to remove.
pub fn stops_a_process_and_forgets_it(runtime: &impl Runtime, builds: &Path) {
    let dir = TempDir::within(builds, "runtime-contract");
    runtime.start(&long_running("prj_1.rev_1.web", &dir)).unwrap();
    assert!(runtime.output_bytes("prj_1.rev_1.web").is_some());
    runtime.stop("prj_1.rev_1.web").unwrap();
    assert!(runtime.processes().unwrap().is_empty());
    assert_eq!(runtime.output_bytes("prj_1.rev_1.web"), None);
    assert_eq!(runtime.read_output("prj_1.rev_1.web", 0), (String::new(), 0));
    runtime.stop("prj_1.rev_1.web").unwrap();
    runtime.stop("prj_9.rev_9.web").unwrap();
}

pub fn keeps_processes_apart_and_lists_them_by_id(runtime: &impl Runtime, builds: &Path) {
    let dir = TempDir::within(builds, "runtime-contract");
    for id in ["prj_1.rev_2.web", "prj_1.rev_1.worker", "prj_1.rev_1.web"] {
        runtime.start(&long_running(id, &dir)).unwrap();
    }
    assert_eq!(ids(runtime), ["prj_1.rev_1.web", "prj_1.rev_1.worker", "prj_1.rev_2.web"]);
    runtime.stop("prj_1.rev_1.web").unwrap();
    assert_eq!(ids(runtime), ["prj_1.rev_1.worker", "prj_1.rev_2.web"]);
    for id in ids(runtime) {
        runtime.stop(&id).unwrap();
    }
}

pub fn holds_a_running_process_to_new_limits_without_stopping_it(runtime: &impl Runtime, builds: &Path) {
    let dir = TempDir::within(builds, "runtime-contract");
    runtime.start(&long_running("prj_1.rev_1.web", &dir)).unwrap();
    runtime.limit("prj_1.rev_1.web", AppLimits::for_environment(EnvTarget::Production)).unwrap();
    assert_eq!(runtime.processes().unwrap(), [("prj_1.rev_1.web".to_owned(), ProcessStatus::Running)]);
    runtime.limit("prj_9.rev_9.web", AppLimits::for_environment(EnvTarget::Production)).unwrap();
    runtime.stop("prj_1.rev_1.web").unwrap();
}

/// A runtime that snapshots takes a running process away and brings it back as it was, and only as the same
/// process; one that cannot says why and leaves the process running.
pub fn snapshots_a_process_or_says_why_not(runtime: &impl Runtime, builds: &Path) {
    let dir = TempDir::within(builds, "runtime-contract");
    let images = TempDir::new("runtime-contract-images");
    let image = images.path().join("prj_1.rev_1.web");
    let spec = long_running("prj_1.rev_1.web", &dir);
    let running = [("prj_1.rev_1.web".to_owned(), ProcessStatus::Running)];
    runtime.start(&spec).unwrap();
    match runtime.snapshots() {
        Err(why) => {
            assert!(!why.is_empty(), "says why not");
            assert!(runtime.checkpoint(&spec.id, &image).is_err());
            assert_eq!(runtime.processes().unwrap(), running, "left as it was");
            assert!(runtime.restore(&spec, &image).is_err());
        }
        Ok(()) => {
            std::fs::create_dir_all(&image).unwrap();
            runtime.checkpoint(&spec.id, &image).unwrap();
            assert!(runtime.processes().unwrap().is_empty(), "a snapshotted process is not running");
            let mut changed = spec.clone();
            changed.env.push(("GREETING".to_owned(), "changed".to_owned()));
            assert!(runtime.restore(&changed, &image).is_err(), "restored into another process");
            assert!(runtime.processes().unwrap().is_empty());
            runtime.restore(&spec, &image).unwrap();
            assert_eq!(runtime.processes().unwrap(), running);
        }
    }
    runtime.stop("prj_1.rev_1.web").unwrap();
}

pub fn has_no_output_for_a_process_it_does_not_know(runtime: &impl Runtime, _builds: &Path) {
    assert_eq!(runtime.output_tail("prj_9.rev_9.web"), "");
    assert_eq!(runtime.read_output("prj_9.rev_9.web", 0), (String::new(), 0));
    assert_eq!(runtime.output_bytes("prj_9.rev_9.web"), None);
}

/// What a process used is only told of one the runtime runs.
pub fn says_nothing_of_what_a_process_it_does_not_run_used(runtime: &impl Runtime, builds: &Path) {
    let dir = TempDir::within(builds, "runtime-contract");
    assert_eq!(runtime.usage("prj_9.rev_9.web"), None);
    runtime.start(&long_running("prj_1.rev_1.web", &dir)).unwrap();
    runtime.stop("prj_1.rev_1.web").unwrap();
    assert_eq!(runtime.usage("prj_1.rev_1.web"), None, "a stopped process uses nothing");
}

/// One that cannot tell says nothing, never that there were none, and nothing of a process it does not know.
pub fn says_what_was_stopped_for_memory_only_of_a_process_it_knows(runtime: &impl Runtime, builds: &Path) {
    let dir = TempDir::within(builds, "runtime-contract");
    let spec = long_running("prj_1.rev_1.web", &dir);
    assert_eq!(runtime.memory_stops("prj_9.rev_9.web"), None);
    runtime.start(&spec).unwrap();
    if let Some(told) = runtime.memory_stops(&spec.id) {
        assert_eq!((told.stopped, told.limit_mb), (0, spec.limits.memory_mb), "nothing was, under its limit");
        let raised = AppLimits::for_environment(EnvTarget::Production);
        runtime.limit(&spec.id, raised).unwrap();
        let told = runtime.memory_stops(&spec.id).map(|told| (told.stopped, told.limit_mb));
        assert_eq!(told, Some((0, raised.memory_mb)), "the limit it is held to now");
    }
    runtime.stop(&spec.id).unwrap();
    assert_eq!(runtime.memory_stops(&spec.id), None);
}

/// One that holds processes to limits, which is one that says what was stopped for reaching them, says which those are
/// now; one that holds nothing says nothing.
pub fn says_what_a_running_process_is_held_to_now(runtime: &impl Runtime, builds: &Path) {
    let dir = TempDir::within(builds, "runtime-contract");
    let spec = long_running("prj_1.rev_1.web", &dir);
    let limits = || runtime.held_to(&spec.id).map(|held| held.limits);
    assert_eq!(runtime.held_to("prj_9.rev_9.web"), None);
    runtime.start(&spec).unwrap();
    let holds = runtime.memory_stops(&spec.id).is_some();
    assert_eq!(limits(), holds.then_some(spec.limits), "those it was started with");
    let raised = AppLimits::for_environment(EnvTarget::Production);
    runtime.limit(&spec.id, raised).unwrap();
    assert_eq!(limits(), holds.then_some(raised), "those it was given since");
    runtime.stop(&spec.id).unwrap();
    assert_eq!(runtime.held_to(&spec.id), None, "a stopped process is held to nothing");
}

/// One that says it runs no services starts none and says why, never taking the spec for an app's; one that runs them is
/// held to `runtime_services_contract!` instead.
pub fn starts_no_service_where_it_says_it_runs_none(runtime: &impl Runtime, builds: &Path) {
    let Err(why) = runtime.runs_services() else {
        eprintln!("left out: it runs services");
        return;
    };
    assert!(!why.is_empty(), "says why not");
    let dir = TempDir::within(builds, "runtime-contract");
    let refused = runtime.start(&service("svc_1", dir.path())).unwrap_err().to_string();
    let reason = refused.strip_prefix("could not start `svc_1`: ");
    assert!(reason.is_some_and(|reason| !reason.is_empty()), "names it and says why: {refused}");
    assert_eq!(runtime.processes().unwrap(), []);
}

#[macro_export]
macro_rules! runtime_contract {
    ($make:expr) => {
        $crate::runtime_contract!($make, builds = |_| ::std::env::temp_dir());
    };
    ($make:expr, builds = $builds:expr) => {
        $crate::__runtime_cases!(
            $make,
            $builds;
            says_nothing_of_what_a_process_it_does_not_run_used,
            says_what_was_stopped_for_memory_only_of_a_process_it_knows,
            says_what_a_running_process_is_held_to_now,
            runs_a_process_it_starts,
            leaves_a_running_process_alone_when_started_again,
            stops_a_process_and_forgets_it,
            holds_a_running_process_to_new_limits_without_stopping_it,
            has_no_output_for_a_process_it_does_not_know,
            snapshots_a_process_or_says_why_not,
            starts_no_service_where_it_says_it_runs_none,
            keeps_processes_apart_and_lists_them_by_id
        );
    };
}

/// The command the services contract runs in a service: it says `dumping`, then ends with `code`.
pub fn ends_with(code: i32) -> Vec<String> {
    ["sh".to_owned(), "-c".to_owned(), format!("echo dumping; exit {code}")].into()
}

/// The command the services contract stops at its limit: it says `dumping`, then goes on for a minute.
pub fn goes_on() -> Vec<String> {
    ["sh", "-c", "echo dumping; sleep 60"].map(str::to_owned).into()
}

pub fn runs_a_service_it_starts_until_it_is_stopped(runtime: &impl Runtime, spec: &ProcessSpec, _: &Path) {
    let running = [(spec.id.clone(), ProcessStatus::Running)];
    runtime.start(spec).unwrap();
    assert_eq!(runtime.processes().unwrap(), running);
    runtime.start(spec).unwrap();
    assert_eq!(runtime.processes().unwrap(), running, "left alone when started again");
    runtime.stop(&spec.id).unwrap();
    assert_eq!(runtime.processes().unwrap(), []);
}

pub fn says_how_a_command_in_a_service_ended(runtime: &impl Runtime, spec: &ProcessSpec, _: &Path) {
    runtime.start(spec).unwrap();
    for code in [0, 3] {
        let ended = runtime.run_in(&spec.id, &ends_with(code), Duration::from_secs(30)).unwrap();
        assert_eq!((ended.succeeded, ended.exit_code, ended.timed_out), (code == 0, Some(code), false));
        assert!(ended.output_tail.contains("dumping"), "{ended:?}");
    }
    assert_eq!(runtime.processes().unwrap(), [(spec.id.clone(), ProcessStatus::Running)], "it runs on");
    runtime.stop(&spec.id).unwrap();
}

/// That nothing of it is left by then is for each runtime's own tests: one that runs nothing has nothing to look for.
/// Its limit leaves the command time to start and speak on a busy machine.
pub fn stops_a_command_in_a_service_at_its_limit(runtime: &impl Runtime, spec: &ProcessSpec, _: &Path) {
    runtime.start(spec).unwrap();
    let limit = Limit::of(Duration::from_secs(30));
    let ended = runtime.run_in(&spec.id, &goes_on(), Duration::from_secs(10)).unwrap();
    assert!(!limit.is_over(), "stopped long after: {:?}", limit.ran());
    assert!(ended.timed_out && !ended.succeeded, "{ended:?}");
    assert!(ended.output_tail.contains("dumping"), "what it said until then: {ended:?}");
    assert_eq!(runtime.processes().unwrap(), [(spec.id.clone(), ProcessStatus::Running)], "it runs on");
    runtime.stop(&spec.id).unwrap();
}

pub fn runs_a_command_only_in_a_running_service(runtime: &impl Runtime, spec: &ProcessSpec, builds: &Path) {
    let refused = |id: &str| {
        let ran: Result<CommandOutcome, RuntimeError> =
            runtime.run_in(id, &ends_with(0), Duration::from_secs(30));
        let said = ran.unwrap_err().to_string();
        assert!(said.contains(id), "names it: {said}");
    };
    refused("svc_unknown");
    let dir = TempDir::within(builds, "runtime-contract");
    runtime.start(&long_running("prj_1.rev_1.web", &dir)).unwrap();
    refused("prj_1.rev_1.web");
    runtime.stop("prj_1.rev_1.web").unwrap();
    runtime.start(spec).unwrap();
    runtime.stop(&spec.id).unwrap();
    refused(&spec.id);
}

/// The contract of a runtime that runs services (`Runtime::runs_services`); one that says why it does not is left out.
/// `service = |guard| ...` is the service to start, a `ProcessSpec` that keeps running until it is stopped (`service`
/// above, or one like it) in an image that has `sh` and `sleep`. `builds` is as in `runtime_contract!`.
#[macro_export]
macro_rules! runtime_services_contract {
    ($make:expr, service = $service:expr) => {
        $crate::runtime_services_contract!($make, service = $service, builds = |_| ::std::env::temp_dir());
    };
    ($make:expr, service = $service:expr, builds = $builds:expr) => {
        $crate::__runtime_services_cases!(
            $make,
            $service,
            $builds;
            runs_a_service_it_starts_until_it_is_stopped,
            says_how_a_command_in_a_service_ended,
            stops_a_command_in_a_service_at_its_limit,
            runs_a_command_only_in_a_running_service
        );
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __runtime_services_cases {
    ($make:expr, $service:expr, $builds:expr; $($case:ident),+) => {
        mod runtime_services_contract {
            #[allow(unused_imports)]
            use super::*;

            $(
                #[test]
                fn $case() {
                    let (runtime, guard) = $make;
                    if let Err(why) = ::weft_ports::Runtime::runs_services(&runtime) {
                        assert!(!why.is_empty(), "says why not");
                        eprintln!("left out: {why}");
                        return;
                    }
                    let spec: ::weft_ports::ProcessSpec = ($service)(&guard);
                    let builds: ::std::path::PathBuf = ($builds)(&guard);
                    $crate::runtime::$case(&runtime, &spec, &builds);
                }
            )+
        }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __runtime_cases {
    ($make:expr, $builds:expr; $($case:ident),+) => {
        mod runtime_contract {
            #[allow(unused_imports)]
            use super::*;

            $(
                #[test]
                fn $case() {
                    let (runtime, guard) = $make;
                    let builds: ::std::path::PathBuf = ($builds)(&guard);
                    $crate::runtime::$case(&runtime, &builds);
                }
            )+
        }
    };
}
