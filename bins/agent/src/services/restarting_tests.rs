//! A service that ends, is silent or never comes up, on a clock that only the test moves.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::json;
use weft_adapter_fakes::{MemoryRuntime, ScriptedRunner};
use weft_contracts::ServiceState;
use weft_domain::{DiskFloor, FreeDisk};
use weft_ports::ImageBuildError;
use weft_testkit::TempDir;
use weft_testkit::traced::traced;

use super::*;
use crate::Agent;
use crate::claimed::tests::agent_of;
use crate::disk_floor::FloorWatch;
use crate::services::running::tests::{DB, Images, Server, said, tell, told};
use crate::services::told::tests::PASSWORD;

#[path = "unread_tests.rs"]
mod unread;

/// A service on a server, `at` seconds after its agent began.
struct Service {
    server: Server,
    agent: Agent,
    running: Running,
    began: Instant,
    at: u64,
}

impl Service {
    fn new(name: &str) -> Self {
        let server = Server::new(name);
        let (agent, running) = server.agent();
        tell(&agent, &json!([told(DB, &json!({}))]));
        Self { server, agent, running, began: Instant::now(), at: 0 }
    }

    /// One that listens.
    fn up(name: &str) -> Self {
        let mut service = Self::new(name);
        service.looks(3);
        assert!(matches!(service.says(), ServiceState::Running { .. }));
        service
    }

    /// The agent stops, and the next one is told the same.
    fn next_agent(&mut self) {
        let (agent, running) = self.server.agent();
        tell(&agent, &json!([told(DB, &json!({}))]));
        (self.agent, self.running, self.began, self.at) = (agent, running, Instant::now(), 0);
    }

    /// A look now, without a second going by.
    fn look(&mut self) {
        let now = self.began + Duration::from_secs(self.at);
        assert!(self.running.step(|| now));
    }

    fn looks(&mut self, seconds: u64) {
        for _ in 0..seconds {
            self.at += 1;
            self.look();
        }
    }

    fn ends(&mut self, printed: &str) {
        self.server.runtime.exit(DB, Some(1), printed);
        self.look();
    }

    /// How many looks, a second apart, until it was started again.
    fn down_for(&mut self) -> u64 {
        let made = self.server.made();
        (1..=400)
            .find(|_| {
                self.looks(1);
                self.server.made() > made
            })
            .expect("it is started again")
    }

    fn says(&self) -> ServiceState {
        said(&self.agent).expect("something is said of it")
    }

    #[track_caller]
    fn failed(&self) -> String {
        match self.says() {
            ServiceState::Failed { why } => why.as_str().to_owned(),
            other => panic!("it is said to be {other:?}"),
        }
    }
}

#[test]
fn one_that_ends_is_started_again_after_1_2_4_seconds_on_its_port_and_its_data() {
    let mut service = Service::up("service-again");
    let before = service.server.runtime.spec(DB).unwrap();
    std::fs::write(before.service.as_ref().unwrap().data.on_server.join("table"), "rows").unwrap();
    for wait in [1, 2, 4, 8] {
        service.ends("out of memory");
        assert_eq!(service.server.named(), None, "the router is sent there no more");
        assert_eq!(service.down_for(), wait);
        let again = service.server.runtime.spec(DB).unwrap();
        assert_eq!(again, before, "the same port, data and all else");
        service.looks(1);
        assert!(service.server.named().is_some());
    }
    assert!(service.server.has("data/table"));
}

/// `OneOnAFolder`, with `Dies` and `Restarts` at each step of a start again.
#[test]
fn an_end_or_another_agent_at_any_step_of_a_start_again_leaves_one_container_on_the_same_data() {
    for goes_wrong in ["it ends", "the agent restarts", "both"] {
        for step in ["ended", "told", "waited", "started", "listens", "said"].iter().enumerate() {
            let mut service = Service::up("service-again-steps");
            let before = service.server.runtime.spec(DB).unwrap();
            service.server.runtime.exit(DB, Some(1), "boom");
            // A look tells the end, the next is a second later and starts it, and the one after finds that it listens.
            match step.0 {
                0 => {}
                1 => service.look(),
                2 => {
                    service.look();
                    service.at += 1;
                }
                more => {
                    service.look();
                    service.looks(more as u64 - 2);
                }
            }
            let made = service.server.made();
            let ran = step.0 >= 3;
            assert_eq!(made, 1 + usize::from(ran), "{step:?}");
            let ends = goes_wrong != "the agent restarts";
            if ends {
                service.server.runtime.exit(DB, Some(1), "boom");
            }
            if goes_wrong != "it ends" {
                service.next_agent();
            }
            service.looks(8);
            let case = format!("{goes_wrong} at {step:?}");
            assert!(matches!(service.says(), ServiceState::Running { .. }), "{case}: {:?}", service.says());
            assert_eq!(service.server.made(), if ran && !ends { made } else { made + 1 }, "{case}");
            assert_eq!(service.server.runtime.processes().unwrap().len(), 1, "{case}");
            assert_eq!(service.server.runtime.spec(DB).unwrap(), before, "{case}");
        }
    }
}

#[test]
fn five_ends_in_ten_minutes_are_said_with_what_it_printed_and_it_is_still_tried() {
    let mut service = Service::up("service-again-often");
    for end in 1..=5 {
        service.ends(&format!("starting\npassword {PASSWORD}\nno space left {end}\n"));
        if end < 5 {
            assert!(!matches!(service.says(), ServiceState::Stopped { .. }), "after {end}");
            service.down_for();
        }
    }
    let ServiceState::Stopped { why } = service.says() else { panic!("{:?}", service.says()) };
    let words = "it ended 5 times, the last time: it exited with code 1. It printed:\nstarting\n";
    assert!(why.contains(words) && why.ends_with("no space left 5"), "{why}");
    assert!(!why.contains(PASSWORD), "{why}");
    assert_eq!(service.down_for(), 16);
    service.looks(1);
    assert!(matches!(service.says(), ServiceState::Running { .. }));
}

#[test]
fn one_that_listens_no_more_is_stopped_after_a_minute_and_the_router_is_told() {
    let mut service = Service::up("service-again-silent");
    service.server.runtime.all_listen_but(&[DB]);
    service.server.runtime.print(DB, "waiting for a lock\n");
    service.looks(60);
    assert!(service.server.named().is_some(), "one look without an answer is no end");
    service.looks(1);
    let stopped = service.says();
    let ServiceState::Stopped { why } = &stopped else { panic!("{stopped:?}") };
    assert!(why.starts_with("nothing listens on its port; ") && why.ends_with("waiting for a lock"), "{why}");
    assert_eq!((service.server.named(), service.server.made()), (None, 1), "it is left to run");
    service.server.runtime.print(DB, "still waiting\n");
    service.looks(5);
    assert_eq!(service.says(), stopped, "a line it prints is no news");
    service.server.runtime.all_listen_but(&[]);
    service.looks(1);
    assert!(matches!(service.says(), ServiceState::Running { .. }) && service.server.named().is_some());
}

/// `SaidAsWritten` and the end of `RunsOrHasFailed`.
#[test]
fn one_that_never_listens_fails_after_ten_minutes_for_this_agent_and_the_next() {
    for ends in [false, true] {
        let mut service = Service::new("service-again-never");
        service.server.runtime.all_listen_but(&[DB]);
        service.looks(2);
        service.server.runtime.print(DB, &format!("no config for {PASSWORD}\n"));
        while service.at < 590 {
            if ends && service.server.runtime.output_bytes(DB).is_some() {
                service.ends(&format!("no config for {PASSWORD}\n"));
            }
            service.looks(1);
        }
        assert!(
            matches!(service.says(), ServiceState::Starting { why: Some(_), .. }),
            "{:?}",
            service.says()
        );
        service.looks(30);
        let why = service.failed();
        assert!(why.contains("it did not listen within 10 minutes"), "{why}");
        assert!(why.ends_with("no config for [redacted]\nDelete it and provision it again."), "{why}");
        assert!(service.server.runtime.processes().unwrap().is_empty(), "its container is stopped");
        let written = service.server.data.path().join("services/svc_1/given-up");
        assert_eq!(std::fs::read_to_string(written).unwrap(), why);

        let made = service.server.made();
        service.server.runtime.all_listen_but(&[]);
        service.looks(700);
        service.next_agent();
        service.looks(700);
        assert_eq!((service.failed(), service.server.made()), (why, made));
        assert!(!service.server.has("listened"));
    }
}

/// The agent stops between writing that it gave a service up and stopping its container, or an earlier start comes late.
#[test]
fn the_next_agent_stops_what_still_runs_of_one_that_was_given_up() {
    let mut service = Service::new("service-again-late");
    service.looks(2);
    service.running.folder.note_given_up("it never listened").unwrap();
    let late = service.server.runtime.spec(DB).unwrap();
    service.next_agent();
    service.look();
    assert_eq!(service.failed(), "it never listened");
    let runs = || !service.server.runtime.processes().unwrap().is_empty();
    assert!(!runs());
    service.server.runtime.start(&late).unwrap();
    assert!(runs());
    let now = service.began;
    assert!(service.running.step(|| now));
    assert!(!runs() && !service.server.has("listened"));
}

#[test]
fn one_is_not_said_to_have_failed_before_that_is_written_down() {
    let mut service = Service::new("service-again-unwritten");
    service.server.runtime.all_listen_but(&[DB]);
    service.looks(3);
    let folder = service.server.data.path().join("services/svc_1");
    std::fs::create_dir(folder.join("given-up")).unwrap();
    service.looks(700);
    let ServiceState::Starting { why: Some(why), .. } = service.says() else {
        panic!("{:?}", service.says())
    };
    assert!(why.starts_with("cannot write down that the service was given up"), "{why}");
    assert_eq!(service.server.runtime.processes().unwrap().len(), 1);
    std::fs::remove_dir(folder.join("given-up")).unwrap();
    service.looks(1);
    assert!(service.failed().contains("10 minutes"));
}

#[test]
fn one_whose_image_could_not_be_fetched_at_the_last_try_fails_and_one_fetched_late_does_not() {
    for comes in [false, true] {
        let mut service = Service::new("service-again-image");
        let there = Arc::new(AtomicBool::new(false));
        let is_there = Arc::clone(&there);
        service.running.images =
            Some(Arc::new(Images(Box::new(move |_| match is_there.load(Ordering::SeqCst) {
                true => Ok(()),
                false => Err(ImageBuildError::Failed("the registry does not answer".to_owned())),
            }))));
        service.looks(500);
        let ServiceState::Starting { step: StartStep::FetchingImage, why: Some(why) } = service.says() else {
            panic!("{:?}", service.says())
        };
        assert!(why.contains("the registry does not answer"), "{why}");
        there.store(comes, Ordering::SeqCst);
        service.looks(200);
        if comes {
            assert!(matches!(service.says(), ServiceState::Running { .. }));
        } else {
            let why = service.failed();
            assert!(why.contains("the registry does not answer") && why.ends_with(WHAT_TO_DO), "{why}");
        }
    }
}

#[test]
fn one_that_was_never_started_and_cannot_be_has_failed_for_good() {
    let mut service = Service::new("service-again-barred");
    tell(&service.agent, &json!([told(DB, &json!({ "cannot_start": "its password no longer opens" }))]));
    service.looks(1);
    let why = service.failed();
    assert_eq!(why, format!("its password no longer opens\n{WHAT_TO_DO}"));
    service.next_agent();
    service.looks(5);
    assert_eq!((service.failed(), service.server.made()), (why, 0));
}

#[test]
fn under_the_floor_of_free_disk_one_waits_with_how_full_it_is_and_does_not_fail() {
    let mut service = Service::new("service-again-full");
    let free = Arc::new(Mutex::new(1));
    let gauge = Arc::clone(&free);
    service.running.floor = Arc::new(FloorWatch::new(
        service.server.data.path().to_owned(),
        DiskFloor::DEFAULT,
        Arc::new(move |_| {
            let bytes_free = *gauge.lock().unwrap() << 30;
            Some(FreeDisk { bytes_free, bytes_total: 100 << 30, files_free: 1 << 20, files_total: 1 << 21 })
        }),
    ));
    let full = service.running.floor.refusal().unwrap();
    service.looks(1_300);
    let ServiceState::Starting { why: Some(why), .. } = service.says() else {
        panic!("{:?}", service.says())
    };
    assert_eq!((why.as_str(), service.server.made()), (full.as_str(), 0));
    *free.lock().unwrap() = 90;
    service.looks(3);
    assert!(matches!(service.says(), ServiceState::Running { .. }), "{:?}", service.says());
}

#[test]
fn what_it_prints_is_read_on_and_only_its_end_is_kept() {
    let mut service = Service::up("service-again-prints");
    for _ in 0..20 {
        service.server.runtime.print(DB, &"a line of its output\n".repeat(1_000));
        service.looks(1);
    }
    let printed = &service.running.printed;
    assert_eq!(
        Some(printed.next),
        service.server.runtime.output_bytes(DB),
        "the runtime may let go of it all"
    );
    assert!(printed.kept.len() <= KEPT && printed.kept.starts_with("a line"), "{}", printed.kept.len());
}

#[test]
fn a_long_line_is_cut_after_its_password_is_out_and_the_runtimes_own_word_is_kept() {
    let data = serde_json::from_value(told(DB, &json!({}))).unwrap();
    let kept = format!("{PASSWORD}{}", "x".repeat(QUOTED - 3));
    let printed = Printed { next: kept.len() as u64, kept };
    let why = printed.why_ended(&data, None, "xxx\nits network ended\n");
    assert!(why.starts_with("it exited, its network ended. It printed:\n"), "{why}");
    assert!(!why.contains(&PASSWORD[PASSWORD.len() - 3..]), "{why}");
    let why = Printed::default().why_ended(&data, Some(137), "its network ended");
    assert_eq!(why, "it exited with code 137, its network ended");
}

#[test]
fn each_call_says_whether_the_runtime_can_run_services_then_and_the_log_each_change_once() {
    let (data, runtime) = (TempDir::new("service-again-can"), Arc::new(MemoryRuntime::default()));
    runtime.cannot_run_services("its containers run under gVisor");
    let agent = agent_of(&data, "http://127.0.0.1:1", ScriptedRunner::default(), Arc::clone(&runtime));
    let calls = || [(); 3].map(|()| agent.client.hello().runs_services);
    let (said, lines) = traced(|| {
        let before = calls();
        runtime.can_run_services();
        let updated = calls();
        runtime.cannot_run_services("the runtime service is of an older release");
        [before, updated, calls()]
    });
    assert_eq!(said, [[false; 3], [true; 3], [false; 3]]);
    let reasons: Vec<_> = lines.iter().map(|line| line.fields.get("reason").map(String::as_str)).collect();
    let (gvisor, older) = ("its containers run under gVisor", "the runtime service is of an older release");
    assert_eq!(reasons, [Some(gvisor), None, Some(older)]);
}
