use weft_domain::EnvTarget;

use super::*;

/// A runtime that says it snapshots and runs services, and leaves how to the port: what one is while it is built in parts.
struct SaysItCan;

impl Runtime for SaysItCan {
    fn start(&self, _: &ProcessSpec) -> Result<(), RuntimeError> {
        Ok(())
    }

    fn stop(&self, _: &str) -> Result<(), RuntimeError> {
        Ok(())
    }

    fn limit(&self, _: &str, _: AppLimits) -> Result<(), RuntimeError> {
        Ok(())
    }

    fn processes(&self) -> Result<Vec<(String, ProcessStatus)>, RuntimeError> {
        Ok(Vec::new())
    }

    fn output_tail(&self, _: &str) -> String {
        String::new()
    }

    fn read_output(&self, _: &str, from: u64) -> (String, u64) {
        (String::new(), from)
    }

    fn output_bytes(&self, _: &str) -> Option<u64> {
        None
    }

    fn hand_over(&self) {}

    fn usage(&self, _: &str) -> Option<Usage> {
        None
    }

    fn snapshots(&self) -> Result<(), String> {
        Ok(())
    }

    fn runs_services(&self) -> Result<(), String> {
        Ok(())
    }
}

#[test]
fn a_runtime_that_says_it_snapshots_and_saves_nothing_says_why() {
    let refused = SaysItCan.checkpoint("prj_1.rev_1.web", Path::new("/snapshots/1")).unwrap_err();
    let said = "could not snapshot `prj_1.rev_1.web`: this runtime saves no process in a snapshot";
    assert_eq!(refused.to_string(), said);
}

#[test]
fn a_runtime_that_says_it_snapshots_and_restores_nothing_says_why() {
    let spec = ProcessSpec {
        id: "prj_1.rev_1.web".to_owned(),
        command: "serve".to_owned(),
        build: "/builds/1".into(),
        dir: "/builds/1".into(),
        env: Vec::new(),
        limits: AppLimits::for_environment(EnvTarget::Preview),
        image: None,
        toolchain: Vec::new(),
        calls: None,
        service: None,
    };
    let refused = SaysItCan.restore(&spec, Path::new("/snapshots/1")).unwrap_err();
    let said = "could not restore `prj_1.rev_1.web`: this runtime restores no process from a snapshot";
    assert_eq!(refused.to_string(), said);
}

#[test]
fn a_runtime_that_says_it_runs_services_and_runs_no_command_in_one_says_why() {
    let refused = SaysItCan.run_in("svc_1", &["true".to_owned()], Duration::from_secs(1)).unwrap_err();
    let said = "could not run a command in `svc_1`: this runtime runs no command in a service";
    assert_eq!(refused.to_string(), said);
}

fn counted(stopped: u64, at_limit: u64) -> MemoryStops {
    MemoryStops { stopped, at_limit, limit_mb: 256 }
}

#[test]
fn is_over_its_memory_only_when_its_own_limit_was_reached_as_something_was_stopped() {
    assert!(counted(1, 1).over_since(&MemoryStops::default()));
    assert!(!counted(1, 1).over_since(&counted(1, 1)), "told of already");
    assert!(!counted(2, 1).over_since(&counted(1, 1)), "the server ran out, not the app");
    assert!(!counted(1, 9).over_since(&counted(1, 1)), "at its limit, and nothing was stopped");
}

#[test]
fn counts_a_container_with_fewer_stops_from_its_start() {
    assert!(counted(1, 1).over_since(&counted(3, 40)));
    assert!(!counted(0, 0).over_since(&counted(3, 40)));
}
