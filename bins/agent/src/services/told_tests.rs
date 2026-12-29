use std::collections::VecDeque;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde_json::{Value, json};
use weft_adapter_fakes::{MemoryRuntime, ScriptedRunner};
use weft_testkit::TempDir;

use super::*;
use crate::Agent;
use crate::claimed::beside_a_job::{assigned, build, routed, routing, running, soon};
use crate::claimed::tests::{agent_of, answering};

pub(crate) const PASSWORD: &str = "made-up-password";

/// The control plane: its table, what it answers a server that asks what to run, and what it was called with.
pub(crate) struct Plane {
    /// What its routing table says of services (`to_run`).
    pub(crate) to_run: Mutex<Option<&'static str>>,
    pub(crate) services: Mutex<(u16, Value)>,
    /// How it answers what is said of them.
    pub(crate) takes: Mutex<u16>,
    /// While set, neither call on services is answered.
    silent: AtomicBool,
    pub(crate) jobs: Mutex<VecDeque<&'static str>>,
    routed: Mutex<&'static str>,
    calls: Mutex<Vec<(String, Value)>>,
}

impl Plane {
    fn answer(&self, first: &str, sent: &str) -> (u16, String) {
        let call = first.rsplit_once(' ').unwrap().0.to_owned();
        self.calls.lock().unwrap().push((call.clone(), serde_json::from_str(sent).unwrap_or_default()));
        while call.contains("/v1/agent/services") && self.silent.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(2));
        }
        let (status, said) = match call.as_str() {
            ASKS => self.services.lock().unwrap().clone(),
            SAYS => (*self.takes.lock().unwrap(), json!({})),
            "GET /v1/agent/routes?server=srv_1" => (200, self.table()),
            "POST /v1/agent/claim" => match self.jobs.lock().unwrap().pop_front() {
                Some(revision) => (200, json!({ "job": assigned(revision) })),
                None => (200, json!({})),
            },
            "POST /v1/agent/jobs/job_7/report" => {
                *self.routed.lock().unwrap() = "rev_2";
                (200, json!({}))
            }
            _ => (200, json!({})),
        };
        (status, said.to_string())
    }

    fn table(&self) -> Value {
        let mut table = routing(*self.routed.lock().unwrap(), None);
        if let Some(to_run) = *self.to_run.lock().unwrap() {
            table["services"] = json!({ "to_run": to_run });
        }
        table
    }

    /// What it was called with at `call`.
    pub(crate) fn sent(&self, call: &str) -> Vec<Value> {
        let calls = self.calls.lock().unwrap();
        calls.iter().filter(|(made, _)| made == call).map(|(_, sent)| sent.clone()).collect()
    }

    fn asked(&self) -> usize {
        self.sent(ASKS).len()
    }
}

const ASKS: &str = "GET /v1/agent/services?server=srv_1";
pub(crate) const SAYS: &str = "POST /v1/agent/services";

/// A database of this name, as a server is told to run it.
pub(crate) fn database(id: &str) -> Value {
    json!({
        "id": id, "name": id, "image": "postgres@sha256:0f", "variables": { "POSTGRES_PASSWORD": PASSWORD },
        "data": "/var/lib/postgresql/data", "port": 5432, "check": { "by": "tcp", "port": 5432 },
        "limits": { "memory_mb": 512, "cpu_millis": 1000, "pids": 256 },
    })
}

/// A control plane whose table says `to_run` and which has `svc_1` to run, and where it answers.
pub(crate) fn plane(to_run: Option<&'static str>) -> (Arc<Plane>, String) {
    let plane = Arc::new(Plane {
        to_run: Mutex::new(to_run),
        services: Mutex::new((200, json!({ "services": [database("svc_1")] }))),
        takes: Mutex::new(200),
        silent: AtomicBool::default(),
        jobs: Mutex::default(),
        routed: Mutex::new("rev_1"),
        calls: Mutex::default(),
    });
    let answers = Arc::clone(&plane);
    let url = answering(move |first, sent| answers.answer(first, sent));
    (plane, url)
}

/// A server with that control plane.
pub(crate) fn server(name: &str, to_run: Option<&'static str>) -> (TempDir, Arc<Plane>, Agent) {
    let (data, (plane, url)) = (TempDir::new(name), plane(to_run));
    let agent = agent_of(&data, &url, ScriptedRunner::default(), Arc::default());
    (data, plane, agent)
}

pub(crate) fn seconds(seconds: u64) -> Duration {
    Duration::from_secs(seconds)
}

/// The ids of what `agent` was told to run last.
fn told(agent: &Agent) -> Option<Vec<String>> {
    agent.services.told.last().map(|told| told.services.iter().map(|service| service.id.clone()).collect())
}

#[test]
fn a_table_that_says_nothing_of_services_has_it_ask_and_say_nothing() {
    let (_data, plane, agent) = server("agent-services-none", None);
    let start = Instant::now();
    for after in 0..200 {
        agent.refresh_routes(false).unwrap();
        agent.tend_services(|| start + seconds(after));
    }
    assert_eq!((plane.asked(), plane.sent(SAYS).len()), (0, 0));
    assert_eq!(told(&agent), None);
}

#[test]
fn it_asks_when_it_starts_and_once_each_time_the_table_says_that_this_changed() {
    let (data, plane, agent) = server("agent-services-asks", Some("a"));
    // The table the agent before it left, and none read yet.
    std::fs::write(data.path().join("routes.json"), plane.table().to_string()).unwrap();
    let start = Instant::now();
    agent.tend_services(|| start);
    assert_eq!((plane.asked(), told(&agent)), (1, Some(vec!["svc_1".to_owned()])));
    for after in 1..200 {
        agent.refresh_routes(false).unwrap();
        agent.tend_services(|| start + seconds(after));
    }
    assert_eq!(plane.asked(), 1, "nothing changed");

    *plane.to_run.lock().unwrap() = Some("b");
    *plane.services.lock().unwrap() = (200, json!({ "deleted": ["svc_1"] }));
    agent.refresh_routes(false).unwrap();
    agent.tend_services(|| start + seconds(200));
    agent.tend_services(|| start + seconds(300));
    assert_eq!((plane.asked(), told(&agent)), (2, Some(Vec::new())));
    assert_eq!(agent.services.told.last().unwrap().deleted, ["svc_1"]);
}

#[test]
fn an_answer_it_cannot_use_leaves_what_it_was_told_and_it_asks_again_later_and_later() {
    let (_data, plane, agent) = server("agent-services-fails", Some("a"));
    agent.refresh_routes(false).unwrap();
    let start = Instant::now();
    agent.tend_services(|| start);
    // A password where a list belongs, which the parser would quote.
    let unreadable = json!({ "services": PASSWORD });
    let away = json!({ "code": "unavailable", "message": "away" });
    for (to_run, (status, said)) in [("b", (503, away)), ("c", (200, unreadable))] {
        *plane.services.lock().unwrap() = (status, said);
        *plane.to_run.lock().unwrap() = Some(to_run);
        agent.refresh_routes(false).unwrap();
        let (before, mut asked_at) = (plane.asked(), Vec::new());
        for after in 0..130 {
            let asked = plane.asked();
            agent.tend_services(|| start + seconds(after));
            if plane.asked() > asked {
                asked_at.push(after);
            }
        }
        assert_eq!(asked_at[..5], [0, 1, 3, 7, 15], "after {status}");
        assert_eq!(plane.asked() - before, asked_at.len());
        assert_eq!(told(&agent), Some(vec!["svc_1".to_owned()]), "after {status}");
    }
    let error = agent.client.services().unwrap_err();
    assert!(!format!("{error:?}").contains(PASSWORD), "a line may say it: {error:?}");

    *plane.services.lock().unwrap() = (200, json!({ "services": [database("svc_2")] }));
    agent.tend_services(|| start + seconds(1_000));
    assert_eq!(told(&agent), Some(vec!["svc_2".to_owned()]));
}

#[test]
fn the_wait_to_ask_again_begins_once_the_call_is_over() {
    let (_data, plane, agent) = server("agent-services-slow", Some("a"));
    *plane.services.lock().unwrap() = (503, json!({}));
    agent.refresh_routes(false).unwrap();
    let start = Instant::now();
    // The call takes 50 seconds.
    agent.tend_services(|| start + if plane.asked() == 0 { seconds(0) } else { seconds(50) });
    agent.tend_services(|| start + Duration::from_millis(50_999));
    assert_eq!(plane.asked(), 1, "within a second of its end");
    agent.tend_services(|| start + seconds(51));
    assert_eq!(plane.asked(), 2);
}

fn files(folder: &Path) -> Vec<std::path::PathBuf> {
    let inside = std::fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().path());
    inside.flat_map(|path| if path.is_dir() { files(&path) } else { vec![path] }).collect()
}

/// Neither call is answered, and the agent's own loops go on: it claims a build, makes it, reports it and runs it.
#[test]
fn a_control_plane_that_never_answers_the_two_holds_up_no_claim_no_app_and_no_job() {
    struct Ends<'a>(&'a AtomicBool, &'a Plane);
    impl Drop for Ends<'_> {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
            self.1.silent.store(false, Ordering::SeqCst);
        }
    }
    let data = TempDir::new("agent-services-silent");
    build(&data, "rev_1");
    build(&data, "rev_2");
    for silent_at in [ASKS, SAYS] {
        let ((plane, url), runtime) = (plane(Some("a")), Arc::new(MemoryRuntime::default()));
        let agent = &agent_of(&data, &url, ScriptedRunner::default(), Arc::clone(&runtime));
        if silent_at == SAYS {
            agent.refresh_routes(false).unwrap();
            agent.tend_services(Instant::now);
            let service = agent.services.told.last().unwrap().services[0].clone();
            agent.services.saying.say(&service, super::super::saying::Stands::Running { port: 20_001 }, None);
        }
        plane.silent.store(true, Ordering::SeqCst);
        let stop = &AtomicBool::new(false);
        std::thread::scope(|scope| {
            let _ends = Ends(stop, &plane);
            scope.spawn(|| agent.run_until(stop));
            soon("the call was never made", || !plane.sent(silent_at).is_empty());
            soon("the app does not run", || running(&*runtime).contains(&"rev_1".to_owned()));
            plane.jobs.lock().unwrap().push_back("rev_2");
            soon("the build is not live", || routed(agent, "rev_2"));
            soon("the new build does not run", || running(&*runtime).contains(&"rev_2".to_owned()));
            assert!(plane.silent.load(Ordering::SeqCst) && plane.sent(silent_at).len() == 1);
        });
    }
}

#[test]
fn no_file_of_the_agents_has_any_of_what_it_was_told() {
    let (data, plane, agent) = server("agent-services-memory", Some("a"));
    build(&data, "rev_1");
    agent.run_once().unwrap();
    agent.tend_services(Instant::now);
    agent.run_once().unwrap();
    assert_eq!((plane.asked(), told(&agent)), (1, Some(vec!["svc_1".to_owned()])));
    let files = files(data.path());
    assert!(files.iter().any(|file| file.ends_with("routes.json")), "{files:?}");
    for file in files {
        let held = String::from_utf8_lossy(&std::fs::read(&file).unwrap()).into_owned();
        for told in [PASSWORD, "svc_1", "POSTGRES_PASSWORD"] {
            assert!(!held.contains(told), "{} holds {told}", file.display());
        }
    }
    assert!(!format!("{:?}", agent.services).contains(PASSWORD));
}
