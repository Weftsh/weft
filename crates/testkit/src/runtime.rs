//! The `Runtime` contract: `weft_testkit::runtime_contract!(make())`, where `make()` returns
//! `(runtime, guard)`. Commands are plain `sh`, which every runtime can run.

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
    }
}

fn ids(runtime: &impl Runtime) -> Vec<String> {
    runtime.processes().into_iter().map(|(id, _)| id).collect()
}

pub fn runs_a_process_it_starts(runtime: &impl Runtime) {
    let dir = TempDir::new("runtime-contract");
    runtime.start(&long_running("prj_1.rev_1.web", &dir)).unwrap();
    assert_eq!(runtime.processes(), [("prj_1.rev_1.web".to_owned(), ProcessStatus::Running)]);
    runtime.stop("prj_1.rev_1.web").unwrap();
}

pub fn leaves_a_running_process_alone_when_started_again(runtime: &impl Runtime) {
    let dir = TempDir::new("runtime-contract");
    runtime.start(&long_running("prj_1.rev_1.web", &dir)).unwrap();
    runtime.start(&long_running("prj_1.rev_1.web", &dir)).unwrap();
    assert_eq!(runtime.processes(), [("prj_1.rev_1.web".to_owned(), ProcessStatus::Running)]);
    runtime.stop("prj_1.rev_1.web").unwrap();
}

pub fn stops_a_process_and_forgets_it(runtime: &impl Runtime) {
    let dir = TempDir::new("runtime-contract");
    runtime.start(&long_running("prj_1.rev_1.web", &dir)).unwrap();
    runtime.stop("prj_1.rev_1.web").unwrap();
    assert!(runtime.processes().is_empty());
    runtime.stop("prj_1.rev_1.web").unwrap();
    runtime.stop("prj_9.rev_9.web").unwrap();
}

pub fn keeps_processes_apart_and_lists_them_by_id(runtime: &impl Runtime) {
    let dir = TempDir::new("runtime-contract");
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

pub fn holds_a_running_process_to_new_limits_without_stopping_it(runtime: &impl Runtime) {
    let dir = TempDir::new("runtime-contract");
    runtime.start(&long_running("prj_1.rev_1.web", &dir)).unwrap();
    runtime.limit("prj_1.rev_1.web", AppLimits::for_environment(EnvTarget::Production)).unwrap();
    assert_eq!(runtime.processes(), [("prj_1.rev_1.web".to_owned(), ProcessStatus::Running)]);
    runtime.limit("prj_9.rev_9.web", AppLimits::for_environment(EnvTarget::Production)).unwrap();
    runtime.stop("prj_1.rev_1.web").unwrap();
}

/// A runtime that snapshots takes a running process away and brings it back as it was, and only as the same
/// process; one that cannot says why and leaves the process running.
pub fn snapshots_a_process_or_says_why_not(runtime: &impl Runtime) {
    let dir = TempDir::new("runtime-contract");
    let images = TempDir::new("runtime-contract-images");
    let image = images.path().join("prj_1.rev_1.web");
    let spec = long_running("prj_1.rev_1.web", &dir);
    let running = [("prj_1.rev_1.web".to_owned(), ProcessStatus::Running)];
    runtime.start(&spec).unwrap();
    match runtime.snapshots() {
        Err(why) => {
            assert!(!why.is_empty(), "says why not");
            assert!(runtime.checkpoint(&spec.id, &image).is_err());
            assert_eq!(runtime.processes(), running, "left as it was");
            assert!(runtime.restore(&spec, &image).is_err());
        }
        Ok(()) => {
            std::fs::create_dir_all(&image).unwrap();
            runtime.checkpoint(&spec.id, &image).unwrap();
            assert!(runtime.processes().is_empty(), "a snapshotted process is not running");
            let mut changed = spec.clone();
            changed.env.push(("GREETING".to_owned(), "changed".to_owned()));
            assert!(runtime.restore(&changed, &image).is_err(), "restored into another process");
            assert!(runtime.processes().is_empty());
            runtime.restore(&spec, &image).unwrap();
            assert_eq!(runtime.processes(), running);
        }
    }
    runtime.stop("prj_1.rev_1.web").unwrap();
}

pub fn has_no_output_for_a_process_it_does_not_know(runtime: &impl Runtime) {
    assert_eq!(runtime.output_tail("prj_9.rev_9.web"), "");
    assert_eq!(runtime.read_output("prj_9.rev_9.web", 0), (String::new(), 0));
}

/// What a process used is only told of one the runtime runs.
pub fn says_nothing_of_what_a_process_it_does_not_run_used(runtime: &impl Runtime) {
    let dir = TempDir::new("runtime-contract");
    assert_eq!(runtime.usage("prj_9.rev_9.web"), None);
    runtime.start(&long_running("prj_1.rev_1.web", &dir)).unwrap();
    runtime.stop("prj_1.rev_1.web").unwrap();
    assert_eq!(runtime.usage("prj_1.rev_1.web"), None, "a stopped process uses nothing");
}

#[macro_export]
macro_rules! runtime_contract {
    ($make:expr) => {
        mod runtime_contract {
            #[allow(unused_imports)]
            use super::*;

            #[test]
            fn says_nothing_of_what_a_process_it_does_not_run_used() {
                let (runtime, _guard) = $make;
                $crate::runtime::says_nothing_of_what_a_process_it_does_not_run_used(&runtime);
            }

            #[test]
            fn runs_a_process_it_starts() {
                let (runtime, _guard) = $make;
                $crate::runtime::runs_a_process_it_starts(&runtime);
            }

            #[test]
            fn leaves_a_running_process_alone_when_started_again() {
                let (runtime, _guard) = $make;
                $crate::runtime::leaves_a_running_process_alone_when_started_again(&runtime);
            }

            #[test]
            fn stops_a_process_and_forgets_it() {
                let (runtime, _guard) = $make;
                $crate::runtime::stops_a_process_and_forgets_it(&runtime);
            }

            #[test]
            fn holds_a_running_process_to_new_limits_without_stopping_it() {
                let (runtime, _guard) = $make;
                $crate::runtime::holds_a_running_process_to_new_limits_without_stopping_it(&runtime);
            }

            #[test]
            fn has_no_output_for_a_process_it_does_not_know() {
                let (runtime, _guard) = $make;
                $crate::runtime::has_no_output_for_a_process_it_does_not_know(&runtime);
            }

            #[test]
            fn snapshots_a_process_or_says_why_not() {
                let (runtime, _guard) = $make;
                $crate::runtime::snapshots_a_process_or_says_why_not(&runtime);
            }

            #[test]
            fn keeps_processes_apart_and_lists_them_by_id() {
                let (runtime, _guard) = $make;
                $crate::runtime::keeps_processes_apart_and_lists_them_by_id(&runtime);
            }
        }
    };
}
