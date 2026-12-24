//! The `Runtime` contract: `weft_testkit::runtime_contract!(make())`, where `make()` returns
//! `(runtime, guard)`. Commands are plain `sh`, which every runtime can run. Each case's build is a folder of the
//! system temp dir, or of the folder `runtime_contract!(make(), builds = |guard| ...)` names for a runtime that
//! takes builds only from there.

use std::path::Path;

use weft_domain::{AppLimits, EnvTarget};
use weft_ports::{ProcessSpec, ProcessStatus, Runtime};

use crate::TempDir;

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
            keeps_processes_apart_and_lists_them_by_id
        );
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
