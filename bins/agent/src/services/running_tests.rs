//! The agent beside `specs/tla/ServiceRuns.tla`: what it does for a service, and what one that goes wrong costs the rest.

use std::net::{Ipv4Addr, TcpListener};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use serde_json::{Value, json};
use weft_adapter_fakes::{MemoryRuntime, ScriptedRunner};
use weft_contracts::{ServiceState, StartStep};
use weft_ports::{ImageBuild, ImageBuildError, Runtime};
use weft_testkit::TempDir;
use weft_testkit::time_that_ran::Limit;
use weft_testkit::traced::traced;

use super::*;
use crate::claimed::beside_a_job::{build, routed, running};
use crate::claimed::tests::agent_of;
use crate::services::ports::Ports;
use crate::services::told::tests::{PASSWORD, SAYS, database, plane};

pub(crate) const DB: &str = "svc_1";
const OTHER: &str = "svc_2";

pub(crate) type Fetches = Box<dyn Fn(&str) -> Result<(), ImageBuildError> + Send + Sync>;

/// Fetches the image a Dockerfile names once `0` lets it, with a file of its own in it.
pub(crate) struct Images(pub(crate) Fetches);

impl ImageBuilder for Images {
    fn build(&self, build: &ImageBuild<'_>) -> Result<ImageConfig, ImageBuildError> {
        (self.0)(&std::fs::read_to_string(build.context.join(build.dockerfile)).unwrap())?;
        std::fs::create_dir_all(build.rootfs).unwrap();
        Ok(ImageConfig { entrypoint: vec!["entry".into()], cmd: vec!["serve".into()], ..Default::default() })
    }
}

/// `id` as a server is told to run it, by an image of its own, with `more` said of it.
pub(crate) fn told(id: &str, more: &Value) -> Value {
    let mut service = database(id);
    let digit = id.rsplit('_').next().unwrap();
    service["image"] = json!(format!("postgres@sha256:{}", digit.repeat(64)));
    service.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    service
}

/// A server whose agent comes and goes, and which counts how often a container was made.
pub(crate) struct Server {
    pub(crate) data: TempDir,
    pub(crate) runtime: Arc<MemoryRuntime>,
    made: Arc<AtomicUsize>,
}

impl Server {
    pub(crate) fn new(name: &str) -> Self {
        let (runtime, made) = (Arc::new(MemoryRuntime::default()), Arc::new(AtomicUsize::new(0)));
        let counts = Arc::clone(&made);
        runtime.as_started(move |_| {
            counts.fetch_add(1, Ordering::SeqCst);
        });
        runtime.all_listen_but(&[]);
        Self { data: TempDir::new(name), runtime, made }
    }

    /// An agent that starts, and its thread for the service: told nothing yet, and with no control plane.
    pub(crate) fn agent(&self) -> (Agent, Running) {
        let agent =
            agent_of(&self.data, "http://127.0.0.1:1", ScriptedRunner::default(), Arc::clone(&self.runtime));
        let agent = agent.with_images(Images(Box::new(|_| Ok(()))));
        let running = Running::of(&agent, DB).unwrap();
        (agent, running)
    }

    pub(crate) fn made(&self) -> usize {
        self.made.load(Ordering::SeqCst)
    }

    /// What the router reads.
    pub(crate) fn named(&self) -> Option<u16> {
        let file = std::fs::read(self.data.path().join("service-ports.json")).ok()?;
        serde_json::from_slice::<Value>(&file).unwrap()["ports"][DB].as_u64().map(|port| port as u16)
    }

    pub(crate) fn has(&self, path: &str) -> bool {
        self.data.path().join("services/svc_1").join(path).exists()
    }
}

pub(crate) fn tell(agent: &Agent, services: &Value) {
    let services = serde_json::from_value(json!({ "services": services })).unwrap();
    agent.services.told.heard("a".to_owned(), services);
}

pub(crate) fn steps(running: &mut Running, count: usize) {
    (0..count).for_each(|_| assert!(running.step(Instant::now)));
}

/// The newest word on the service.
pub(crate) fn said(agent: &Agent) -> Option<ServiceState> {
    newest(&agent.services)
}

fn newest(services: &Services) -> Option<ServiceState> {
    let (words, _) = services.saying.due(services.told.last().as_deref(), Instant::now());
    words.into_iter().find(|word| word.id.as_str() == DB).map(|word| word.state)
}

fn starting(step: StartStep, why: Option<&str>) -> Option<ServiceState> {
    Some(ServiceState::Starting { step, why: why.map(Into::into) })
}

#[test]
fn a_service_is_fetched_started_as_it_was_told_and_said_to_run_once_it_listens() {
    let server = Server::new("service-runs");
    server.runtime.all_listen_but(&[DB]);
    let (agent, mut running) = server.agent();
    assert!(!running.step(Instant::now), "told nothing, it does nothing");
    let service = told(DB, &json!({ "command": ["sh", "start.sh"], "files": { "/etc/start.sh": "exec" } }));
    tell(&agent, &json!([service]));
    let (services, meanwhile) = (Arc::clone(&agent.services), Arc::new(Mutex::new(None)));
    let sees = Arc::clone(&meanwhile);
    running.images = Some(Arc::new(Images(Box::new(move |_| {
        *sees.lock().unwrap() = newest(&services);
        Ok(())
    }))));
    steps(&mut running, 1);
    assert_eq!(*meanwhile.lock().unwrap(), starting(StartStep::FetchingImage, None));
    assert!(server.has("rootfs/etc/start.sh") && server.has("data") && server.made() == 0);
    steps(&mut running, 1);
    assert_eq!(said(&agent), starting(StartStep::Starting, None));

    let spec = server.runtime.spec(DB).unwrap();
    let runs = spec.service.unwrap();
    assert_eq!(runs.config.args(), ["sh", "start.sh"], "in place of the image's entrypoint and command");
    assert_eq!(spec.env, [("POSTGRES_PASSWORD".to_owned(), PASSWORD.to_owned())]);
    assert_eq!(spec.limits, AppLimits { memory_mb: 512, cpu_millis: 1000, pids: 256 });
    assert_eq!(runs.data.on_server, server.data.path().join("services/svc_1/data"));
    assert_eq!((runs.data.inside.to_str(), runs.listens), (Some("/var/lib/postgresql/data"), 5432));

    steps(&mut running, 3);
    let deaf = "nothing listens on its port; it runs, but does not listen";
    assert_eq!(said(&agent), starting(StartStep::Starting, Some(deaf)));
    assert!(!server.has("listened") && server.named().is_none(), "it does not listen yet");
    server.runtime.all_listen_but(&[]);
    steps(&mut running, 1);
    assert_eq!(said(&agent), Some(ServiceState::Running { port: runs.port }));
    assert!(server.has("listened") && server.named() == Some(runs.port) && server.made() == 1);

    server.runtime.exit(DB, Some(1), "out of disk");
    steps(&mut running, 3);
    assert_eq!((server.named(), server.made()), (None, 1), "the router is sent there no more");
}

#[test]
fn one_that_listens_is_not_said_to_run_before_that_is_written_down() {
    let server = Server::new("service-runs-unwritten");
    let (agent, mut running) = server.agent();
    tell(&agent, &json!([told(DB, &json!({}))]));
    steps(&mut running, 2);
    let folder = server.data.path().join("services/svc_1");
    std::fs::rename(&folder, folder.with_extension("away")).unwrap();
    steps(&mut running, 1);
    let Some(ServiceState::Starting { why: Some(why), .. }) = said(&agent) else { panic!("it is said") };
    assert!(why.as_str().starts_with("cannot write down that the service has listened"), "{why}");
    assert_eq!(server.named(), None);
}

/// `OneOnAFolder`, `SaidAsWritten` and `ToldNothingItChangesNothing`, with `Restarts` after each step.
#[test]
fn an_agent_that_stopped_after_any_step_of_a_start_leaves_one_container_on_the_same_port_and_data() {
    for (cut, stopped_after) in
        ["told", "fetched", "port chosen", "started", "listening", "said"].iter().enumerate()
    {
        let server = Server::new("service-runs-restarts");
        let (before, mut running) = server.agent();
        tell(&before, &json!([told(DB, &json!({}))]));
        steps(&mut running, [0, 1, 1, 2, 2, 3][cut]);
        let port =
            if cut == 2 { before.apps.service_port(DB).ok() } else { before.apps.service_ports().of(DB) };
        if cut == 4 {
            running.folder.note_listened().unwrap();
        }
        let table = server.data.path().join("services/svc_1/data/table");
        if cut > 0 {
            std::fs::write(&table, "rows").unwrap();
        }
        let (made, named) = (server.made(), server.named());
        drop((before, running));

        let (agent, mut running) = server.agent();
        agent.run_services(&Arc::default());
        assert!(!running.step(Instant::now), "{stopped_after}: told nothing yet");
        assert_eq!((server.made(), server.named()), (made, named), "{stopped_after}: told nothing yet");
        tell(&agent, &json!([told(DB, &json!({}))]));
        steps(&mut running, 5);
        assert_eq!(server.made(), 1, "{stopped_after}");
        let runs = server.runtime.spec(DB).unwrap().service.unwrap();
        assert_eq!(port.unwrap_or(runs.port), runs.port, "{stopped_after}");
        assert_eq!(runs.data.on_server.join("table"), table, "{stopped_after}");
        assert_eq!(table.exists(), cut > 0, "{stopped_after}");
        assert_eq!(said(&agent), Some(ServiceState::Running { port: runs.port }), "{stopped_after}");
        assert!(server.has("listened") && server.named() == Some(runs.port), "{stopped_after}");
    }
}

#[test]
fn while_the_runtime_cannot_say_what_runs_nothing_is_started_and_then_what_runs_is_taken_over() {
    let server = Server::new("service-runs-away");
    let (agent, mut running) = server.agent();
    tell(&agent, &json!([told(DB, &json!({}))]));
    server.runtime.cannot_list(Some("the runtime service is starting"));
    steps(&mut running, 3);
    assert_eq!((said(&agent), server.made()), (None, 0));
    server.runtime.cannot_list(None);
    steps(&mut running, 3);
    let runs = said(&agent);
    assert!(matches!(runs, Some(ServiceState::Running { .. })), "{runs:?}");
    server.runtime.cannot_list(Some("the runtime service is starting"));
    steps(&mut running, 3);
    assert!(server.named().is_some(), "it may run");
    server.runtime.cannot_list(None);
    steps(&mut running, 3);
    assert_eq!((said(&agent), server.made()), (runs, 1));
}

#[test]
fn one_that_cannot_be_started_is_not_and_one_that_runs_already_is_left_as_it_is() {
    let server = Server::new("service-runs-barred");
    let barred = json!([told(DB, &json!({ "cannot_start": "its password no longer opens" }))]);
    let (agent, mut running) = server.agent();
    tell(&agent, &json!([told(DB, &json!({}))]));
    steps(&mut running, 3);
    let port = server.named().unwrap();

    let (agent, mut running) = server.agent();
    tell(&agent, &barred);
    steps(&mut running, 3);
    assert_eq!(said(&agent), Some(ServiceState::Running { port }));
    assert_eq!((server.made(), server.named()), (1, Some(port)));
    server.runtime.stop(DB).unwrap();
    steps(&mut running, 3);
    let Some(ServiceState::Stopped { why }) = said(&agent) else { panic!("{:?}", said(&agent)) };
    assert!(why.as_str().starts_with("its password no longer opens"), "{why}");
    assert_eq!((server.made(), server.named()), (1, None));
    assert!(server.has("data"), "its data is kept");
}

#[test]
fn neither_its_password_nor_another_variable_is_in_the_agents_lines() {
    let server = Server::new("service-runs-lines");
    let (agent, mut running) = server.agent();
    tell(&agent, &json!([told(DB, &json!({}))]));
    let refuses = || ImageBuildError::Failed(format!("refused {PASSWORD}"));
    running.images = Some(Arc::new(Images(Box::new(move |_| Err(refuses())))));
    let ((), mut lines) = traced(|| steps(&mut running, 2));
    let (_, mut running) = (running, Running::of(&agent, DB).unwrap());
    server.runtime.cannot_run_services(&format!("no env POSTGRES_PASSWORD={PASSWORD}"));
    lines.extend(traced(|| steps(&mut running, 3)).1);
    assert_eq!(lines.len(), 2, "each trouble is said once: {lines:?}");
    assert!(lines.iter().all(|line| line.fields["service"] == DB));
    assert!(!format!("{lines:?}").contains(PASSWORD), "{lines:?}");
}

/// What goes on while `spoil` has the first service go wrong for as long as the agent runs: another service, an app and a
/// job. `more` is said of the first one.
fn holds_up_nothing(name: &str, more: &Value, spoil: impl FnOnce(&Server, Arc<AtomicBool>) -> Fetches) {
    let (server, over) = (Server::new(name), Arc::new(AtomicBool::new(false)));
    build(&server.data, "rev_1");
    build(&server.data, "rev_2");
    let (plane, url) = plane(Some("a"));
    *plane.services.lock().unwrap() = (200, json!({ "services": [told(DB, more), told(OTHER, &json!({}))] }));
    let fetches = spoil(&server, Arc::clone(&over));
    let agent = agent_of(&server.data, &url, ScriptedRunner::default(), Arc::clone(&server.runtime));
    let agent = &agent.with_images(Images(fetches));
    let stop = &AtomicBool::new(false);
    let is = |id: &str| {
        let words =
            plane.sent(SAYS).into_iter().flat_map(|sent| sent["services"].as_array().unwrap().clone());
        words.rev().find(|word| word["id"] == id).map(|word| word["state"]["is"].clone())
    };
    let ran = std::thread::scope(|scope| {
        scope.spawn(|| agent.run_until(stop));
        let soon = |seen: &dyn Fn() -> bool| {
            let limit = Limit::of(Duration::from_secs(20));
            while !seen() && !limit.is_over() {
                std::thread::sleep(Duration::from_millis(5));
            }
            seen()
        };
        let other = soon(&|| is(OTHER) == Some(json!("running")));
        let app = soon(&|| running_apps(&server).contains(&"rev_1".to_owned()));
        plane.jobs.lock().unwrap().push_back("rev_2");
        let job = soon(&|| routed(agent, "rev_2") && running_apps(&server).contains(&"rev_2".to_owned()));
        let spoilt = is(DB);
        stop.store(true, Ordering::SeqCst);
        over.store(true, Ordering::SeqCst);
        (other, app, job, spoilt)
    });
    assert_eq!(ran, (true, true, true, Some(json!("starting"))), "the other service, the app, the job");
    agent.threads_beside().under_way().into_iter().for_each(|thread| thread.join().unwrap());
    assert!(agent.services.threads.held().is_empty(), "each thread ends with the agent");
}

fn running_apps(server: &Server) -> Vec<String> {
    running(&*server.runtime)
}

#[test]
fn an_image_that_takes_minutes_holds_up_nothing_else() {
    holds_up_nothing("service-runs-slow", &json!({}), |_, over| {
        Box::new(move |dockerfile| {
            while dockerfile.contains(&"1".repeat(64)) && !over.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(5));
            }
            Ok(())
        })
    });
}

#[test]
fn a_check_that_hangs_holds_up_nothing_else() {
    let more = json!({ "check": { "by": "http", "port": 5432, "path": "/health" } });
    holds_up_nothing("service-runs-hangs", &more, |server, over| {
        // It takes each connection on the port it is given, and says nothing.
        let data = server.data.path().to_owned();
        std::thread::spawn(move || {
            let mut listens = None;
            while !over.load(Ordering::SeqCst) {
                let port = Ports::load(&data).unwrap().of(DB);
                listens = listens.or_else(|| TcpListener::bind((Ipv4Addr::LOCALHOST, port?)).ok());
                std::thread::sleep(Duration::from_millis(5));
            }
        });
        Box::new(|_| Ok(()))
    });
}

#[test]
fn a_start_that_fails_holds_up_nothing_else() {
    holds_up_nothing("service-runs-fails", &json!({}), |server, _| {
        let folder = server.data.path().join("services/svc_1");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("data"), "no folder").unwrap();
        Box::new(|_| Ok(()))
    });
}

#[test]
fn a_service_has_one_thread_until_it_is_no_longer_named_and_another_after_a_panic() {
    let server = Server::new("service-runs-threads");
    let (agent, _) = server.agent();
    let died = Arc::new(AtomicBool::new(false));
    let dies = Arc::clone(&died);
    let agent = agent.with_images(Images(Box::new(move |_| {
        if !dies.swap(true, Ordering::SeqCst) {
            std::panic::resume_unwind(Box::new("a thread that ran out of memory"));
        }
        Ok(())
    })));
    tell(&agent, &json!([told(DB, &json!({}))]));
    let on = Arc::new(());
    let until = |seen: &dyn Fn() -> bool| {
        let limit = Limit::of(Duration::from_secs(20));
        while !seen() {
            assert!(!limit.is_over());
            agent.run_services(&on);
            assert!(Arc::weak_count(&on) <= 1, "two threads for one service");
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    until(&|| server.named().is_some());
    assert!(died.load(Ordering::SeqCst));
    tell(&agent, &json!([]));
    until(&|| agent.services.threads.held().is_empty());
    assert_eq!((server.made(), server.runtime.processes().unwrap().len()), (1, 0), "it is stopped");
}
