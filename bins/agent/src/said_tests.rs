//! Each failure that lasts, met by the turns the agent takes every second.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use weft_adapter_fakes::{ManualClock, MemoryRuntime};
use weft_contracts::{ACCESS_LOG_DIR, WHOLE_LOG_DIR};
use weft_domain::FreeDisk;
use weft_ports::Runtime;
use weft_testkit::runtime::long_running;
use weft_testkit::{TempDir, traced};

use super::*;
use crate::Agent;

const WORKER: &str = "prj_1.rev_1.worker";

/// An agent out of the control plane's reach, which runs one worker, and what it goes by.
struct Failing {
    data: TempDir,
    runtime: Arc<MemoryRuntime>,
    clock: Arc<ManualClock>,
    agent: Agent,
}

impl Failing {
    fn on(name: &str) -> Self {
        let (data, runtime) = (TempDir::new(name), Arc::new(MemoryRuntime::default()));
        let clock = Arc::new(ManualClock::at(1_800_000_000_000));
        let agent = crate::tests::stranded(&data, Arc::clone(&runtime)).with_clock(Arc::clone(&clock));
        assert!(agent.run_once().is_err(), "the control plane is out of reach, and the worker runs");
        Self { data, runtime, clock, agent }
    }

    fn on_a_full_disk(self) -> Self {
        Self { agent: self.agent.with_disk(nearly_full), ..self }
    }

    /// `turn` says each of `messages` `lines` times at first, none of them again within the minute, and all of them
    /// after it.
    #[track_caller]
    fn says_once_a_minute(&self, messages: &[&str], lines: usize, turn: impl Fn(&Self)) {
        let said_after = |ms| {
            self.clock.advance(Duration::from_millis(ms));
            let events = traced(|| turn(self)).1;
            let of = |message: &&str| events.iter().filter(|event| event.message() == *message).count();
            messages.iter().map(of).collect::<Vec<_>>()
        };
        let (all, none) = (vec![lines; messages.len()], vec![0; messages.len()]);
        let said = [0, 1_000, 58_999, 1, 1_000].map(said_after);
        assert_eq!(said, [all.clone(), none.clone(), none.clone(), all, none], "{messages:?}");
    }
}

#[test]
fn the_same_line_is_due_once_a_minute_and_one_that_differs_at_once() {
    let said = Said::default();
    let due = |line: &[&str], now| said.is_due(line, || now);
    assert!(due(&["not sent", "refused"], 100_000));
    assert!(!due(&["not sent", "refused"], 159_999));
    assert!(due(&["not sent", "timed out"], 159_999), "another reason");
    assert!(due(&["not kept", "refused"], 159_999), "another message");
    assert!(due(&["not sent", "refused"], 160_000));
    // However little the clock is set back, a line waits no minute more for it.
    assert!(due(&["not sent", "refused"], 159_000));
    assert!(!due(&["not sent", "refused"], 218_999));
    assert!(due(&["not sent", "refused"], 219_000));
    assert_eq!(said.0.lock().unwrap().len(), 1, "what was said longer ago is forgotten");
}

#[test]
fn logs_the_control_plane_does_not_take() {
    let failing = Failing::on("said-not-sent");
    failing.runtime.print(WORKER, "one line\n");
    failing.says_once_a_minute(&["logs not sent, trying again next turn"], 1, |on| on.agent.ship_logs());
    assert_eq!(failing.agent.apps.collect_logs(0).lines.len(), 1, "it is still to be sent");
}

#[test]
fn a_minute_of_the_access_log_that_cannot_be_removed() {
    let failing = Failing::on("said-stays");
    let minute = failing.data.path().join(ACCESS_LOG_DIR).join("60000.json");
    std::fs::create_dir_all(minute.parent().unwrap()).unwrap();
    let messages = [
        "a file is not a minute of the access log: it is removed unsent",
        "a minute of the access log was sent but stays",
    ];
    failing.says_once_a_minute(&messages, 1, |on| {
        std::fs::write(&minute, "no minute").unwrap();
        let collected = on.agent.apps.collect_logs(on.agent.apps.now().as_millis());
        // A folder in its place, which is not removed as a file is, by root neither.
        std::fs::remove_file(&minute).unwrap();
        std::fs::create_dir(&minute).unwrap();
        on.agent.apps.sent(collected);
        std::fs::remove_dir(&minute).unwrap();
    });
}

#[test]
fn a_whole_log_that_cannot_be_written() {
    let failing = Failing::on("said-whole-log");
    let logs = failing.data.path().join(WHOLE_LOG_DIR);
    std::fs::create_dir_all(&logs).unwrap();
    std::fs::write(logs.join("prj_1"), "no folder").unwrap();
    let message = "a project's whole log on this server lacks lines the control plane took";
    failing.says_once_a_minute(&[message], 1, |on| {
        on.runtime.print(WORKER, "one more line\n");
        let collected = on.agent.apps.collect_logs(on.agent.apps.now().as_millis());
        assert!(!collected.lines.is_empty());
        on.agent.apps.sent(collected);
    });
}

#[test]
fn an_app_that_is_not_run_as_its_route_says_whichever_loop_finds_it() {
    let failing = Failing::on("said-not-run");
    let upstreams = failing.data.path().join("upstreams.json");
    let _ = std::fs::remove_file(&upstreams);
    std::fs::create_dir(&upstreams).unwrap();
    failing.says_once_a_minute(&["an app here is not run as its route says"], 1, |on| {
        on.agent.keep_house();
        assert!(on.agent.sync().is_err(), "the control plane is out of reach");
    });
}

#[test]
fn builds_that_cannot_be_removed_to_free_the_disk() {
    let failing = Failing::on("said-builds");
    // Its settings are a folder, which is not removed as a file is.
    let settings = |revision| failing.data.path().join(format!("builds/prj_2/{revision}.deploy.json"));
    for revision in ["rev_a", "rev_b"] {
        std::fs::create_dir_all(settings(revision)).unwrap();
        let folder = std::fs::File::open(settings(revision)).unwrap();
        folder.set_modified(SystemTime::now() - Duration::from_secs(2 * 60 * 60)).unwrap();
    }
    let failing = failing.on_a_full_disk();
    let message = "could not remove a build to free the disk";
    failing.says_once_a_minute(&[message], 2, |on| on.agent.look_at_disk());
}

#[test]
fn a_service_whose_disk_use_cannot_be_told() {
    let failing = Failing::on("said-service");
    failing.runtime.start(&long_running("svc_1", &failing.data)).unwrap();
    failing.runtime.cannot_size_output(Some("svc_1"));
    let message = "cannot tell what a service takes of the disk";
    failing.says_once_a_minute(&[message], 1, |on| {
        assert_eq!(on.agent.services_written(&BTreeMap::new()), Some(BTreeMap::new()));
    });
}

#[test]
fn an_app_whose_disk_use_cannot_be_told() {
    let failing = Failing::on("said-app").on_a_full_disk();
    let folder = failing.data.path().join("builds/prj_1/rev_1");
    std::fs::remove_dir_all(&folder).unwrap();
    std::fs::write(&folder, "no folder").unwrap();
    failing.runtime.cannot_size_output(Some(WORKER));
    let messages = [
        "cannot tell what an app wrote in its folder",
        "cannot tell what the output of an app takes of the disk",
    ];
    failing.says_once_a_minute(&messages, 1, |on| on.agent.look_at_disk());
}

#[test]
fn an_app_that_fills_the_disk_and_cannot_be_stopped() {
    let failing = Failing::on("said-app-stays").on_a_full_disk();
    // Where it is written down as stopped is a folder, which no file takes the place of.
    std::fs::create_dir(failing.data.path().join("filled-disk.json")).unwrap();
    failing.agent.look_at_disk();
    let message = "could not stop an app, which was writing files or output";
    failing.says_once_a_minute(&[message], 1, |on| {
        on.runtime.print(WORKER, "one more line\n");
        on.agent.look_at_disk();
    });
    assert!(!failing.agent.apps.is_stopped("prj_1", "rev_1"), "it is still to be stopped");
}

#[test]
fn a_service_that_fills_the_disk_and_cannot_be_stopped() {
    let failing = Failing::on("said-service-stays");
    let message = "could not stop a service, which was writing";
    // It has no folder to be written down as stopped in.
    failing
        .says_once_a_minute(&[message], 1, |on| on.agent.stop_service_for_disk("svc_1", "the disk is full"));
}

fn nearly_full(_: &Path) -> Option<FreeDisk> {
    Some(FreeDisk { bytes_free: 5 << 20, bytes_total: 100 << 20, files_free: 50, files_total: 100 })
}
