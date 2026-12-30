//! A claimed job done in its span (decision 0172), against a control plane that answers every call alike.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use weft_adapter_fakes::{FixtureSource, MemoryRuntime, ScriptedRunner};
use weft_contracts::{AssignedJob, Work};
use weft_domain::{ConfigKind, DeploySpec};
use weft_ports::{CommandError, CommandOutcome, CommandRunner, CommandSpec, Runtime};
use weft_testkit::time_that_ran::Limit;
use weft_testkit::{TempDir, TracedEvent, traced};

use crate::Agent;
use crate::config::{Config, RuntimeChoice};

/// A control plane on a port of its own that answers every request with `status` and `body`.
fn control_plane(status: u16, body: &'static str) -> String {
    answering(move |_, _| (status, body.to_owned()))
}

/// A control plane on a port of its own that answers each request what `answer` says of its first line and its body,
/// one a thread, so an answer may wait for the test.
pub(crate) fn answering(answer: impl Fn(&str, &str) -> (u16, String) + Send + Sync + 'static) -> String {
    answering_tagged(answer, |_| None)
}

/// The same, each answer with what `tag` makes of its body as its `ETag`, if anything.
pub(crate) fn answering_tagged(
    answer: impl Fn(&str, &str) -> (u16, String) + Send + Sync + 'static,
    tag: impl Fn(&str) -> Option<String> + Send + Sync + 'static,
) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let answer = Arc::new((answer, tag));
    std::thread::spawn(move || {
        for stream in listener.incoming().filter_map(Result::ok) {
            let answer = Arc::clone(&answer);
            std::thread::spawn(move || {
                let mut reader = BufReader::new(&stream);
                let (mut first, mut length) = (String::new(), 0);
                reader.read_line(&mut first).unwrap();
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if line.trim_end().is_empty() {
                        break;
                    }
                    if let Some((name, value)) = line.split_once(':')
                        && name.eq_ignore_ascii_case("content-length")
                    {
                        length = value.trim().parse().unwrap();
                    }
                }
                let mut sent = vec![0; length];
                reader.read_exact(&mut sent).unwrap();
                let (status, body) = (answer.0)(&first, &String::from_utf8_lossy(&sent));
                let tag = (answer.1)(&body).map(|tag| format!("etag: {tag}\r\n")).unwrap_or_default();
                let reply = format!(
                    "HTTP/1.1 {status} X\r\n{tag}content-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = (&stream).write_all(reply.as_bytes());
            });
        }
    });
    url
}

fn agent(data: &TempDir, control_plane: &str) -> Agent {
    agent_of(data, control_plane, ScriptedRunner::default(), Arc::default())
}

/// An agent whose control plane is at `control_plane`, for acme/shop, a repository with a release command and a worker.
pub(crate) fn agent_of(
    data: &TempDir,
    control_plane: &str,
    runner: impl CommandRunner + Send + Sync + 'static,
    runtime: Arc<MemoryRuntime>,
) -> Agent {
    agent_on(data, control_plane, runner, runtime)
}

/// The same with its apps on any `runtime`.
pub(crate) fn agent_on(
    data: &TempDir,
    control_plane: &str,
    runner: impl CommandRunner + Send + Sync + 'static,
    runtime: impl Runtime + Send + Sync + 'static,
) -> Agent {
    agent_waiting(data, control_plane, runner, runtime, Duration::from_secs(5))
}

/// The same, which waits `start_timeout` for an app to listen.
pub(crate) fn agent_waiting(
    data: &TempDir,
    control_plane: &str,
    runner: impl CommandRunner + Send + Sync + 'static,
    runtime: impl Runtime + Send + Sync + 'static,
    start_timeout: Duration,
) -> Agent {
    let config = Config { start_timeout, ..config(data, control_plane) };
    let procfile = "release: ./migrate\nworker: node jobs.js\n";
    let source = FixtureSource::new("acme/shop", &[("Procfile", procfile)]);
    Agent::new(config, Box::new(source), Box::new(runner), Box::new(runtime)).unwrap().with_disk(|_| None)
}

/// The settings of an agent whose server is `srv_1`, with its data in `data` and its control plane at `control_plane`.
pub(crate) fn config(data: &TempDir, control_plane: &str) -> Config {
    Config {
        control_plane: control_plane.to_owned(),
        token: "t".to_owned(),
        server: weft_domain::ServerId::parse("srv_1").unwrap(),
        data_dir: data.path().to_path_buf(),
        poll: Duration::from_millis(10),
        build_timeout: Duration::from_secs(5),
        start_timeout: Duration::from_secs(5),
        git_base: "unused".to_owned(),
        router: "http://127.0.0.1:1".to_owned(),
        memory_mb: None,
        cpus: None,
        runtime: RuntimeChoice::Processes,
        gvisor_platform: None,
        public_address: None,
        screenshot_image: None,
        ruby_image: None,
        node_dist: None,
        npm_registry: String::new(),
        github_releases: String::new(),
        github_api: String::new(),
        cert_file: None,
        runtime_socket: None,
        disk_floor: weft_domain::DiskFloor::DEFAULT,
    }
}

/// A run of a revision this server has no build of: it fails at once, saying so.
fn run() -> AssignedJob {
    let work =
        Work::Run { project: "prj_1".to_owned(), revision: "rev_1".to_owned(), command: "ls".to_owned() };
    AssignedJob { id: "job_7".to_owned(), work, lease_seconds: 30 }
}

/// Each line the job said, by its level and words, every one of them in the job's span.
fn said(events: &[TracedEvent]) -> Vec<(String, String)> {
    events
        .iter()
        .map(|event| {
            let span = event.span("job").unwrap_or_else(|| panic!("{event:?} is in no job's span"));
            let fields: Vec<(&str, &str)> =
                span.fields.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
            assert_eq!(
                fields,
                [("id", "job_7"), ("kind", "run"), ("project", "prj_1"), ("revision", "rev_1")]
            );
            (event.level.clone(), event.message().to_owned())
        })
        .collect()
}

#[test]
fn says_what_it_did_with_a_job_inside_the_jobs_span_from_its_claim_to_its_report() {
    let data = TempDir::new("agent-claimed");
    let agent = agent(&data, &control_plane(200, "{}"));
    let (_, events) = traced(|| agent.do_claimed(&run()));
    let said = said(&events);
    let words: Vec<(&str, &str)> = said.iter().map(|(level, text)| (level.as_str(), text.as_str())).collect();
    assert_eq!(words, [("INFO", "taken"), ("WARN", "failed")], "{events:?}");
    let failed = events.last().unwrap();
    assert!(failed.fields.get("reason").is_some_and(|why| why.contains("rev_1")), "{failed:?}");
}

#[test]
fn says_a_job_whose_lease_was_lost_was_not_reported() {
    let data = TempDir::new("agent-claimed-lost");
    let refused = r#"{"code":"conflict","message":"job_7 is leased to another server"}"#;
    let agent = agent(&data, &control_plane(409, refused));
    let (_, events) = traced(|| agent.do_claimed(&run()));
    let said = said(&events);
    assert_eq!(
        said.last().map(|(level, text)| (level.as_str(), text.as_str())),
        Some(("WARN", "failed (not reported: the lease was lost)")),
        "{events:?}"
    );
}

/// Counts renew calls; every one is refused so the lease is lost from the first renew.
fn counting_conflict() -> (String, Arc<AtomicU32>) {
    let renews = Arc::new(AtomicU32::new(0));
    let counted = Arc::clone(&renews);
    let url = answering(move |first, _| {
        if !first.contains("/renew") {
            return (200, "{}".to_owned());
        }
        counted.fetch_add(1, Ordering::SeqCst);
        (409, r#"{"code":"conflict","message":"the job ran out of time"}"#.to_owned())
    });
    (url, renews)
}

/// The renewal that is told the lease was lost, and two after it.
const RENEWED: u32 = 3;

/// A command that ends once the lease was renewed `RENEWED` times, or after a minute, so that it cannot hang.
struct SlowRunner(Arc<AtomicU32>);

impl CommandRunner for SlowRunner {
    fn run(&self, _spec: &CommandSpec<'_>) -> Result<CommandOutcome, CommandError> {
        let limit = Limit::of(Duration::from_secs(60));
        while self.0.load(Ordering::SeqCst) < RENEWED && !limit.is_over() {
            std::thread::sleep(Duration::from_millis(2));
        }
        Ok(CommandOutcome {
            succeeded: true,
            exit_code: Some(0),
            timed_out: false,
            output_tail: String::new(),
        })
    }
}

#[test]
fn keeps_renewing_after_the_lease_is_lost_so_the_server_stays_seen() {
    let data = TempDir::new("agent-claimed-keepalive");
    let builds = data.path().join("builds/prj_1");
    std::fs::create_dir_all(builds.join("rev_1")).unwrap();
    std::fs::write(builds.join("rev_1/ok"), b"1").unwrap();
    let spec = DeploySpec::empty(ConfigKind::Procfile);
    std::fs::write(builds.join("rev_1.deploy.json"), serde_json::to_vec(&spec).unwrap()).unwrap();
    std::fs::write(builds.join("rev_1.env.json"), b"{}").unwrap();
    let (url, renews) = counting_conflict();
    let agent = agent_of(&data, &url, SlowRunner(Arc::clone(&renews)), Arc::default());
    let work =
        Work::Run { project: "prj_1".to_owned(), revision: "rev_1".to_owned(), command: "true".to_owned() };
    // lease_seconds 0 → renew every 100 ms.
    let job = AssignedJob { id: "job_7".to_owned(), work, lease_seconds: 0 };
    let (_, events) = traced(|| agent.do_claimed(&job));
    let count = renews.load(Ordering::SeqCst);
    assert!(
        count >= RENEWED,
        "kept renewing after Conflict so the server stays seen: {count} renews; {events:?}"
    );
    let said = said(&events);
    assert!(
        said.last().is_some_and(|(_, text)| text.contains("not reported: the lease was lost")),
        "{said:?}"
    );
}

/// House-keeping took the lock a job is worked on under, then sent the server's hygiene with it held: a control plane
/// slow to answer kept a job claimed meanwhile waiting, its lease (30 s) not yet renewed and running out.
#[test]
fn sends_hygiene_with_no_job_lock_held() {
    let data = TempDir::new("agent-hygiene-unlocked");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let agent = agent(&data, &format!("http://{}", listener.local_addr().unwrap()));
    let (asked, free) = std::thread::scope(|scope| {
        scope.spawn(|| agent.keep_house());
        // The report has reached the control plane, which has not answered.
        let (stream, _) = listener.accept().unwrap();
        let mut asked = String::new();
        BufReader::new(&stream).read_line(&mut asked).unwrap();
        let free = agent.working.try_lock().is_ok();
        // It is let go unanswered, and nothing after it is taken.
        drop((stream, listener));
        (asked, free)
    });
    assert!(asked.starts_with("POST /v1/agent/hygiene"), "{asked}");
    assert!(free, "a job could not be taken up while the report waited for its answer");
}
