use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use weft_adapter_fakes::{FixtureSource, ManualClock, MemoryRuntime, ScriptedRunner};
use weft_domain::ImageConfig;
use weft_ports::{
    CommandError, CommandOutcome, CommandRunner, CommandSpec, ImageBuild, ImageBuildError, ImageBuilder,
};
use weft_testkit::TempDir;

use super::*;
use crate::Config;
use crate::config::RuntimeChoice;

const HOST: &str = "x--shop.preview.test";
const NOW_MS: u64 = 1_000_000_000;

/// One request a stand-in was sent: its first line, its headers (names lowercased) and its body.
#[derive(Debug, Clone)]
struct Seen {
    line: String,
    headers: Vec<(String, String)>,
    body: String,
}

impl Seen {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }
}

/// An HTTP server on a port of its own that answers every request with `answer` (a status and a body), as long as
/// the test runs, and keeps what it was sent.
struct StandIn {
    url: String,
    answer: Arc<Mutex<(u16, String)>>,
    seen: Arc<Mutex<Vec<Seen>>>,
}

impl StandIn {
    fn answering(status: u16, body: &str) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let answer = Arc::new(Mutex::new((status, body.to_owned())));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (answering, seeing) = (Arc::clone(&answer), Arc::clone(&seen));
        std::thread::spawn(move || {
            for stream in listener.incoming().filter_map(Result::ok) {
                let mut reader = BufReader::new(&stream);
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let mut headers = Vec::new();
                loop {
                    let mut header = String::new();
                    reader.read_line(&mut header).unwrap();
                    let Some((name, value)) = header.trim_end().split_once(':') else { break };
                    headers.push((name.to_ascii_lowercase(), value.trim().to_owned()));
                }
                let length = headers
                    .iter()
                    .find(|(n, _)| n == "content-length")
                    .map_or(0, |(_, v)| v.parse().unwrap());
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                let body = String::from_utf8(body).unwrap();
                seeing.lock().unwrap().push(Seen { line: line.trim_end().to_owned(), headers, body });
                let (mut status, text) = answering.lock().unwrap().clone();
                // Of what a running agent asks, only its reports are answered.
                if line.contains(" /v1/agent/") && !line.contains("/smoke-tests ") {
                    status = 503;
                }
                let reply = format!(
                    "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{text}",
                    text.len()
                );
                let _ = (&stream).write_all(reply.as_bytes());
            }
        });
        Self { url, answer, seen }
    }

    fn seen(&self) -> Vec<Seen> {
        self.seen.lock().unwrap().clone()
    }

    fn answer(&self, status: u16, body: &str) {
        *self.answer.lock().unwrap() = (status, body.to_owned());
    }

    /// The reports this control plane was sent.
    fn reports(&self) -> Vec<Value> {
        let told = self.seen().into_iter().filter(|seen| seen.line.contains("/smoke-tests "));
        told.map(|seen| serde_json::from_str(&seen.body).unwrap()).collect()
    }
}

/// Chrome's image, there at once.
struct ChromeImage;

impl ImageBuilder for ChromeImage {
    fn build(&self, _: &ImageBuild<'_>) -> Result<ImageConfig, ImageBuildError> {
        Ok(ImageConfig { entrypoint: vec!["chrome".to_owned()], ..ImageConfig::default() })
    }
}

/// Chrome, which draws a page once `held` is let go, and counts the times it was started.
#[derive(Clone, Default)]
struct Chrome {
    held: Arc<Mutex<()>>,
    started: Arc<Mutex<Vec<String>>>,
}

impl CommandRunner for Chrome {
    fn run(&self, spec: &CommandSpec<'_>) -> Result<CommandOutcome, CommandError> {
        self.started.lock().unwrap().push(spec.command.to_owned());
        let _drawing = self.held.lock().unwrap();
        std::fs::write(spec.image_root.unwrap().join("weft-shot.png"), b"\x89PNG\r\n\x1a\n").unwrap();
        Ok(CommandOutcome {
            succeeded: true,
            exit_code: Some(0),
            timed_out: false,
            output_tail: String::new(),
        })
    }
}

/// An agent beside `router`, telling `control_plane`, taking no screenshots.
fn agent(data: &TempDir, router: &str, control_plane: &str, clock: &Arc<ManualClock>) -> Agent {
    agent_with(data, router, control_plane, clock, None)
}

/// The same, taking its screenshots with `chrome`, if any.
fn agent_with(
    data: &TempDir,
    router: &str,
    control_plane: &str,
    clock: &Arc<ManualClock>,
    chrome: Option<&Chrome>,
) -> Agent {
    let config = Config {
        control_plane: control_plane.to_owned(),
        token: "t".to_owned(),
        server: weft_domain::ServerId::parse("srv_1").unwrap(),
        data_dir: data.path().to_path_buf(),
        poll: Duration::from_millis(10),
        build_timeout: Duration::from_secs(5),
        start_timeout: Duration::from_secs(5),
        git_base: "unused".to_owned(),
        router: router.to_owned(),
        memory_mb: None,
        cpus: None,
        runtime: RuntimeChoice::Processes,
        gvisor_platform: None,
        public_address: None,
        screenshot_image: chrome.map(|_| "chrome:1".to_owned()),
        ruby_image: None,
        node_dist: None,
        npm_registry: String::new(),
        github_releases: String::new(),
        github_api: String::new(),
        cert_file: None,
        runtime_socket: None,
        disk_floor: weft_domain::DiskFloor::DEFAULT,
    };
    Agent::new(
        config,
        Box::new(FixtureSource::new("acme/shop", &[])),
        chrome.map_or_else(
            || Box::new(ScriptedRunner::default()) as Box<dyn CommandRunner + Send + Sync>,
            |chrome| Box::new(chrome.clone()),
        ),
        Box::new(Arc::new(MemoryRuntime::default())),
    )
    .unwrap()
    .with_images(ChromeImage)
    .with_disk(|_| None)
    .with_clock(Arc::clone(clock))
}

/// The routing table: `rev_1` of `prj_1` at `HOST`, in `environment`.
fn route(data: &TempDir, environment: &str) {
    route_all(data, &[("rev_0", "production"), ("rev_1", environment)]);
}

/// The routing table: each of `prj_1`'s deployments in its environment, `rev_1` at `HOST`.
fn route_all(data: &TempDir, revisions: &[(&str, &str)]) {
    let route = |(revision, environment): &(&str, &str)| {
        let host = if *revision == "rev_1" {
            HOST.to_owned()
        } else {
            format!("{}.weft.test", revision.replace('_', "-"))
        };
        json!({"host": host, "project": "prj_1", "revision": revision, "environment": environment})
    };
    let routes = json!({"routes": revisions.iter().map(route).collect::<Vec<_>>()});
    let (table, temp) = (data.path().join("routes.json"), data.path().join("routes.next"));
    std::fs::write(&temp, routes.to_string()).unwrap();
    std::fs::rename(temp, table).unwrap();
}

fn noted(data: &TempDir) -> bool {
    data.path().join("smoke/rev_1.json").exists()
}

#[test]
fn tests_a_new_preview_once_it_is_routed_here_and_tells_the_control_plane() {
    let data = TempDir::new("agent-smoke");
    let (router, control_plane) = (StandIn::answering(200, "<h1>Shop</h1>"), StandIn::answering(200, "{}"));
    let clock = Arc::new(ManualClock::at(NOW_MS));
    let agent = agent(&data, &router.url, &control_plane.url, &clock);
    later(data.path(), "prj_1", "rev_1", Timestamp::from_millis(NOW_MS)).unwrap();
    // Not routed here yet (the control plane has not taken the build), and production is not it.
    route(&data, "production");
    assert_eq!(agent.smoke_test_previews(), 0);
    assert!(router.seen().is_empty() && noted(&data));
    route(&data, "preview");
    assert_eq!(agent.smoke_test_previews(), 1);
    let [asked] = router.seen().try_into().unwrap();
    assert_eq!(asked.line, "GET / HTTP/1.1");
    assert_eq!(asked.header("host"), Some(HOST));
    let key = std::fs::read_to_string(data.path().join("local-key")).unwrap();
    assert_eq!(asked.header("x-weft-local-key"), Some(key.trim()), "as the server's own request");
    let [told] = control_plane.seen().try_into().unwrap();
    assert_eq!(told.line, "POST /v1/agent/smoke-tests HTTP/1.1");
    assert_eq!(told.header("authorization"), Some("Bearer t"));
    let report: Value = serde_json::from_str(&told.body).unwrap();
    assert_eq!(
        (&report["server"], &report["project"], &report["revision"]),
        (&json!("srv_1"), &json!("prj_1"), &json!("rev_1"))
    );
    assert_eq!(report["smoke"]["status"], 200);
    assert_eq!(report["smoke"]["note"], "no screenshot: this server takes none");
    assert!(!noted(&data), "once told, it is done");
    assert_eq!(agent.smoke_test_previews(), 0);
    assert_eq!(router.seen().len(), 1, "tested once");
}

#[test]
fn tells_a_control_plane_out_of_reach_later_without_testing_again() {
    let data = TempDir::new("agent-smoke-later");
    let router = StandIn::answering(500, "oops");
    let control_plane = StandIn::answering(503, r#"{"code":"unavailable","message":"restarting"}"#);
    let clock = Arc::new(ManualClock::at(NOW_MS));
    let agent = agent(&data, &router.url, &control_plane.url, &clock);
    later(data.path(), "prj_1", "rev_1", Timestamp::from_millis(NOW_MS)).unwrap();
    route(&data, "preview");
    assert_eq!(agent.smoke_test_previews(), 0);
    assert!(noted(&data), "kept, with what it found");
    control_plane.answer(200, "{}");
    assert_eq!(agent.smoke_test_previews(), 1);
    assert_eq!(router.seen().len(), 1, "not tested again");
    let reports: Vec<Value> =
        control_plane.seen().iter().map(|seen| serde_json::from_str(&seen.body).unwrap()).collect();
    assert_eq!(reports.len(), 2);
    assert_eq!(reports[0]["smoke"], reports[1]["smoke"], "the same test, told twice");
    assert_eq!(reports[1]["smoke"]["status"], 500, "an error page is an answer too");
}

#[test]
fn lets_go_of_a_preview_refused_or_never_routed_here() {
    let data = TempDir::new("agent-smoke-refused");
    let router = StandIn::answering(200, "ok");
    let control_plane = StandIn::answering(409, r#"{"code":"conflict","message":"not a ready preview"}"#);
    let clock = Arc::new(ManualClock::at(NOW_MS));
    let agent = agent(&data, &router.url, &control_plane.url, &clock);
    later(data.path(), "prj_1", "rev_1", Timestamp::from_millis(NOW_MS)).unwrap();
    route(&data, "preview");
    assert_eq!(agent.smoke_test_previews(), 0);
    assert!(!noted(&data), "refused for good: not tried again");
    // A preview that is never routed here is forgotten an hour after its build.
    later(data.path(), "prj_1", "rev_1", Timestamp::from_millis(NOW_MS)).unwrap();
    route(&data, "production");
    clock.advance(Duration::from_secs(3_600));
    assert_eq!((agent.smoke_test_previews(), noted(&data)), (0, true));
    clock.advance(Duration::from_secs(1));
    assert_eq!((agent.smoke_test_previews(), noted(&data)), (0, false));
    assert!(later(data.path(), "prj_1", "../../etc", Timestamp::from_millis(NOW_MS)).is_err());
}

#[test]
fn says_when_nothing_answered() {
    let data = TempDir::new("agent-smoke-nothing");
    // A router that is not there.
    let gone = weft_testkit::closed_port();
    let control_plane = StandIn::answering(200, "{}");
    let clock = Arc::new(ManualClock::at(NOW_MS));
    let agent = agent(&data, &format!("http://{}", gone.address()), &control_plane.url, &clock);
    later(data.path(), "prj_1", "rev_1", Timestamp::from_millis(NOW_MS)).unwrap();
    route(&data, "preview");
    assert_eq!(agent.smoke_test_previews(), 1);
    let report: Value = serde_json::from_str(&control_plane.seen()[0].body).unwrap();
    assert_eq!(report["smoke"].get("status"), None);
    assert!(report["smoke"]["note"].as_str().is_some_and(|note| !note.is_empty()), "{report}");
}

#[test]
fn smoke_tests_a_preview_built_here_or_on_a_build_server_but_not_production_or_a_rebuild_taken_from_the_bucket()
 {
    assert!(due(false, true, false), "a preview built here");
    assert!(due(false, false, false), "a preview a build server built, taken from the bucket");
    assert!(due(false, true, true), "a rebuild of a preview made here from its commit");
    assert!(!due(false, false, true), "a rebuild taken from the bucket was tested where it was first built");
    assert!(!due(true, true, false), "production is not smoke-tested");
}

#[path = "smoke_pictures_tests.rs"]
mod pictures;
