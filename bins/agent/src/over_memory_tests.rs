use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use weft_adapter_fakes::{ManualClock, MemoryRuntime};
use weft_domain::{ConfigKind, DeploySpec, Service, ServiceKind};
use weft_ports::Runtime;
use weft_testkit::TempDir;

use super::super::Apps;

#[path = "over_memory_counted_tests.rs"]
mod counting;

use counting::counted;

const EMAILS: &str = "prj_1.rev_1.emails";
const RESTARTED: &str = "shop's emails process went over its 512 MB of memory and was stopped. It is started again. \
                         To give it more: `weft projects update shop --memory-production <MB>`, or Settings on the \
                         dashboard, and then deploy.";
const CHILD: &str = "something shop's emails process started went over the 512 MB of memory the two share, and was \
                     stopped. To give it more: `weft projects update shop --memory-production <MB>`, or Settings on \
                     the dashboard, and then deploy.";

/// A server that runs the production of one app, `shop`, of a worker called `emails` alone.
struct Server {
    data: TempDir,
    apps: Apps,
    runtime: Arc<MemoryRuntime>,
    clock: Arc<ManualClock>,
}

fn apps(data: &TempDir, runtime: &Arc<MemoryRuntime>, clock: &Arc<ManualClock>) -> Apps {
    let (runtime, now) = (Box::new(Arc::clone(runtime)), Box::new(Arc::clone(clock)));
    Apps::new(data.path().to_path_buf(), runtime, Duration::from_millis(300), now)
}

fn keep_build(data: &TempDir, name: &str, kind: ServiceKind) -> DeploySpec {
    let build = data.path().join("builds/prj_1/rev_1");
    std::fs::create_dir_all(&build).unwrap();
    let mut spec = DeploySpec::empty(ConfigKind::Procfile);
    spec.services.push(Service { name: name.to_owned(), command: "work".to_owned(), kind });
    std::fs::write(build.with_extension("deploy.json"), serde_json::to_vec(&spec).unwrap()).unwrap();
    spec
}

impl Server {
    fn new() -> Self {
        let data = TempDir::new("agent-over-memory");
        keep_build(&data, "emails", ServiceKind::Worker);
        let (runtime, clock) = (Arc::new(MemoryRuntime::default()), Arc::new(ManualClock::at(1_000)));
        let server = Self { apps: apps(&data, &runtime, &clock), data, runtime, clock };
        server.routed("production");
        server.turn();
        server
    }

    /// The table the control plane last sent has the revision as `environment`'s.
    fn routed(&self, environment: &str) {
        let route = json!({"host": "shop.weft.test", "project": "prj_1", "revision": "rev_1", "environment": environment});
        self.table(&json!({"routes": [route], "names": {"prj_1": "shop"}}));
    }

    fn table(&self, table: &serde_json::Value) {
        std::fs::write(self.data.path().join("routes.json"), table.to_string()).unwrap();
    }

    fn turn(&self) {
        assert_eq!(self.apps.keep_routed(false), Vec::<String>::new());
    }

    /// The next lines, the control plane taking them.
    fn sends(&self) -> Vec<String> {
        let collected = self.apps.collect_logs(2_000);
        let lines = collected.lines.iter().map(|line| line.text.clone()).collect();
        self.apps.sent(collected);
        lines
    }

    fn goes_over_its_memory(&self) {
        self.runtime.stop_for_memory(EMAILS, true);
        self.runtime.exit(EMAILS, None, "sending\n");
    }
}

#[test]
fn an_app_stopped_for_its_memory_says_so_once_after_the_last_thing_it_printed() {
    let server = Server::new();
    server.goes_over_its_memory();
    server.turn();
    let collected = server.apps.collect_logs(2_000);
    let last = collected.lines.last().expect("a line of Weft's");
    assert_eq!((last.revision.as_str(), last.process.as_str(), last.at), ("rev_1", "memory", 1_000));
    assert_eq!(server.sends(), ["sending", RESTARTED]);
    server.turn();
    assert_eq!(server.sends(), Vec::<String>::new(), "once is enough");
}

/// It is started again ever later, and each of its containers counts from nothing.
#[test]
fn an_app_that_keeps_going_over_its_memory_says_so_once_for_each_time_it_was_started() {
    let server = Server::new();
    for _ in 0..4 {
        server.goes_over_its_memory();
        for _ in 0..5 {
            server.turn();
        }
        assert_eq!(server.sends(), ["sending", RESTARTED]);
        server.clock.advance(Duration::from_secs(50));
        server.turn();
        assert_eq!(server.sends(), Vec::<String>::new(), "started again");
    }
}

#[test]
fn a_process_whose_child_was_stopped_says_so_at_most_once_a_minute() {
    let server = Server::new();
    server.runtime.print(EMAILS, "a big one\n");
    let mut said = Vec::new();
    for _ in 0..150 {
        server.runtime.stop_for_memory(EMAILS, true);
        server.turn();
        said.extend(server.sends());
        server.clock.advance(Duration::from_secs(1));
    }
    assert_eq!(said, ["a big one", CHILD, CHILD, CHILD], "at 1, 61 and 121 seconds");
    assert_eq!(counted(&server.apps), None, "it ran on");
}

/// `npm start` ends a moment after the server it started was stopped: that is the app's end, told of as such.
#[test]
fn a_process_that_ends_right_after_its_child_was_stopped_went_over_its_memory() {
    let server = Server::new();
    server.runtime.stop_for_memory(EMAILS, true);
    server.turn();
    assert_eq!(server.sends(), Vec::<String>::new(), "not told of yet");
    server.runtime.exit(EMAILS, Some(1), "npm error signal SIGKILL\n");
    server.turn();
    assert_eq!(server.sends(), ["npm error signal SIGKILL", RESTARTED]);
    assert_eq!(counted(&server.apps), Some((1_000, 512, 1)));
}

#[test]
fn a_process_that_ends_for_any_other_reason_says_nothing_of_memory() {
    let server = Server::new();
    server.runtime.exit(EMAILS, Some(137), "killed\n");
    server.turn();
    assert_eq!(server.sends(), ["killed"], "exit code 137 or not");
    server.clock.advance(Duration::from_secs(3_600));
    server.turn();
    server.runtime.stop_for_memory(EMAILS, false);
    server.runtime.exit(EMAILS, None, "the server ran out\n");
    server.turn();
    assert_eq!(server.sends(), ["the server ran out"], "its own limit was not reached");
    assert_eq!(counted(&server.apps), None);
}

#[test]
fn an_app_frozen_or_stopped_for_the_disk_says_nothing_of_memory() {
    let server = Server::new();
    server.apps.freeze("prj_1/rev_1").unwrap();
    server.turn();
    assert_eq!(server.sends(), Vec::<String>::new());
    server.apps.wake("prj_1/rev_1").unwrap();
    server.apps.stop_for_disk("prj_1/rev_1", "this server's disk is nearly full").unwrap();
    server.turn();
    let said = server.sends();
    assert!(said.len() == 1 && said[0].starts_with("stopped this app: it was writing"), "{said:?}");
}

/// The agent looks once more before the container and its counts go, and the app is not started again.
#[test]
fn an_app_stopped_for_its_memory_right_before_it_is_routed_no_more_says_so_too() {
    let server = Server::new();
    server.goes_over_its_memory();
    server.apps.stop(EMAILS);
    let over = RESTARTED.replace(" It is started again.", "");
    assert_eq!(server.sends(), ["sending", over.as_str()]);
    assert_eq!(counted(&server.apps), None);
}

#[test]
fn a_preview_is_given_more_as_previews_are_and_what_production_serves_too_as_production() {
    let server = Server::new();
    server.routed("preview");
    server.turn();
    server.goes_over_its_memory();
    server.turn();
    let preview = RESTARTED.replace("512", "256").replace("--memory-production", "--memory-previews");
    assert_eq!(server.sends(), ["sending", preview.as_str()]);

    let route = |host, environment| json!({"host": host, "project": "prj_1", "revision": "rev_1", "environment": environment});
    let routes = [route("shop-main.weft.test", "preview"), route("shop.weft.test", "production")];
    server.table(&json!({"routes": routes, "names": {"prj_1": "shop"}}));
    server.turn();
    server.goes_over_its_memory();
    server.turn();
    assert_eq!(server.sends(), ["sending", RESTARTED]);
}

/// After a rollback the production branch's newest build answers at its preview address alone, and is held to production's
/// figure: raising the previews' would give it nothing.
#[test]
fn a_build_of_production_that_only_a_preview_address_serves_is_given_more_as_production_is() {
    let server = Server::new();
    let route = |host, revision, environment| json!({"host": host, "project": "prj_1", "revision": revision, "environment": environment});
    let mut newest = route("shop-main.weft.test", "rev_1", "preview");
    newest["memory_mb"] = json!(512);
    newest["runs_as_production"] = json!(true);
    let routes = [route("shop.weft.test", "rev_0", "production"), newest];
    server.table(&json!({"routes": routes, "names": {"prj_1": "shop"}}));
    server.goes_over_its_memory();
    server.turn();
    assert_eq!(server.sends(), ["sending", RESTARTED]);
}

#[test]
fn an_app_with_the_most_memory_there_is_is_not_told_how_to_get_more() {
    for (mb, told) in [(65_535, true), (65_536, false)] {
        let server = Server::new();
        let route = json!({"host": "shop.weft.test", "project": "prj_1", "revision": "rev_1",
            "environment": "production", "memory_mb": mb});
        server.table(&json!({"routes": [route], "names": {"prj_1": "shop"}}));
        server.turn();
        server.runtime.stop_for_memory(EMAILS, true);
        server.turn();
        server.turn();
        server.goes_over_its_memory();
        server.turn();
        let ending = |line: &str| {
            let line = line.replace("512", &mb.to_string());
            if told { line } else { line.split(" To give it more").next().unwrap().to_owned() }
        };
        assert_eq!(server.sends(), [ending(CHILD), "sending".to_owned(), ending(RESTARTED)]);
    }
}

/// Production's, it may use 512 MB; as a preview it keeps them while it uses too much for the 256 the table says.
#[test]
fn names_the_limit_the_process_was_held_to_not_the_one_it_starts_with_next() {
    let server = Server::new();
    server.runtime.set_used_mb(EMAILS, 500);
    server.routed("preview");
    server.turn();
    server.goes_over_its_memory();
    server.turn();
    let kept = RESTARTED.replace("--memory-production", "--memory-previews");
    assert_eq!(server.sends(), ["sending", kept.as_str()]);
    server.goes_over_its_memory();
    server.apps.stop(EMAILS);
    let said = server.sends();
    assert!(said[1].contains("went over its 256 MB"), "{said:?}");
}

#[test]
fn an_agent_started_anew_tells_of_what_was_stopped_meanwhile_and_of_nothing_told_before() {
    let server = Server::new();
    server.runtime.stop_for_memory(EMAILS, true);
    server.turn();
    server.turn();
    assert_eq!(server.sends(), [CHILD]);
    server.apps.hand_over();

    let next = Server { apps: apps(&server.data, &server.runtime, &server.clock), ..server };
    next.turn();
    next.turn();
    assert_eq!(next.sends(), Vec::<String>::new());
    next.apps.hand_over();
    next.goes_over_its_memory();
    let last = Server { apps: apps(&next.data, &next.runtime, &next.clock), ..next };
    last.turn();
    assert_eq!(last.sends(), ["sending", RESTARTED]);

    // One from before an agent kept count: what was counted then is not told of now.
    last.runtime.stop_for_memory(EMAILS, true);
    std::fs::remove_file(last.data.path().join("apps.json")).unwrap();
    let after = Server { apps: apps(&last.data, &last.runtime, &last.clock), ..last };
    after.turn();
    after.turn();
    assert_eq!(after.sends(), Vec::<String>::new());
}

/// A control plane of an earlier release does not send the projects' names.
#[test]
fn names_the_process_alone_where_the_projects_name_is_not_known() {
    let server = Server::new();
    let route = json!({"host": "shop.weft.test", "project": "prj_1", "revision": "rev_1", "environment": "production"});
    server.table(&json!({ "routes": [route] }));
    server.goes_over_its_memory();
    server.turn();
    let said = "the emails process went over its 512 MB of memory and was stopped. It is started again. To give it \
                more: Settings on the dashboard, and then deploy.";
    assert_eq!(server.sends(), ["sending", said]);
}

/// A runtime whose web process is stopped for memory as it starts, itself or something it started.
struct Hungry {
    inner: Arc<MemoryRuntime>,
    ends: bool,
}

impl Runtime for Hungry {
    fn start(&self, spec: &weft_ports::ProcessSpec) -> Result<(), weft_ports::RuntimeError> {
        self.inner.start(spec)?;
        self.inner.print(&spec.id, "loading the model\n");
        self.inner.stop_for_memory(&spec.id, true);
        if self.ends {
            self.inner.exit(&spec.id, None, "loading the model\n");
        }
        Ok(())
    }

    fn stop(&self, id: &str) -> Result<(), weft_ports::RuntimeError> {
        self.inner.stop(id)
    }

    fn limit(&self, id: &str, limits: weft_domain::AppLimits) -> Result<(), weft_ports::RuntimeError> {
        self.inner.limit(id, limits)
    }

    fn processes(&self) -> Result<Vec<(String, weft_ports::ProcessStatus)>, weft_ports::RuntimeError> {
        self.inner.processes()
    }

    fn output_tail(&self, id: &str) -> String {
        self.inner.output_tail(id)
    }

    fn read_output(&self, id: &str, from: u64) -> (String, u64) {
        self.inner.read_output(id, from)
    }

    fn output_bytes(&self, id: &str) -> Option<u64> {
        self.inner.output_bytes(id)
    }

    fn hand_over(&self) {}

    fn usage(&self, id: &str) -> Option<weft_ports::Usage> {
        self.inner.usage(id)
    }

    fn memory_stops(&self, id: &str) -> Option<weft_ports::MemoryStops> {
        self.inner.memory_stops(id)
    }

    fn listening(&self, _: &str) -> Option<bool> {
        Some(false)
    }
}

/// The table routes no such deployment yet, which says neither that it is production's nor that it is a preview.
#[test]
fn a_deploy_that_goes_over_its_memory_before_it_listens_fails_saying_so() {
    let earlier = json!({"host": "shop.weft.test", "project": "prj_1", "revision": "rev_0", "environment": "production"});
    let named = json!({"routes": [earlier], "names": {"prj_1": "shop"}}).to_string();
    for (table, whose) in [(None, "the"), (Some(named), "shop's")] {
        for ends in [true, false] {
            let data = TempDir::new("agent-over-memory-deploy");
            let spec = keep_build(&data, "web", ServiceKind::Web);
            if let Some(table) = &table {
                std::fs::write(data.path().join("routes.json"), table).unwrap();
            }
            let runtime = Box::new(Hungry { inner: Arc::default(), ends });
            let now = Box::new(ManualClock::at(1_000));
            let apps = Apps::new(data.path().to_path_buf(), runtime, Duration::from_millis(100), now);
            apps.building("prj_1/rev_1".to_owned());
            let refused =
                apps.launch(("prj_1", "rev_1"), &spec, 1, crate::tests::LIVE, false, None).unwrap_err();
            let why = "the web process went over its 512 MB of memory before listening on its PORT:\nloading the model";
            assert_eq!(refused.trim_end(), why, "it ended by itself: {ends}");
            assert_eq!(counted(&apps), None, "it is not started again");
            let logged = apps.collect_logs(2_000).lines.last().unwrap().text.clone();
            let over = if ends {
                format!("{whose} web process went over its 512 MB of memory and was stopped.")
            } else {
                format!(
                    "something {whose} web process started went over the 512 MB of memory the two share, and was stopped."
                )
            };
            assert_eq!(
                logged,
                format!("{over} To give it more: Settings on the dashboard, and then deploy.")
            );
        }
    }
}
