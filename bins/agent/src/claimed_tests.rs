//! A claimed job done in its span (decision 0172), against a control plane that answers every call alike.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::time::Duration;

use weft_adapter_fakes::{FixtureSource, MemoryRuntime, ScriptedRunner};
use weft_contracts::{AssignedJob, Work};
use weft_testkit::{TempDir, TracedEvent, traced};

use crate::Agent;
use crate::config::{Config, RuntimeChoice};

/// A control plane on a port of its own that answers every request with `status` and `body`.
fn control_plane(status: u16, body: &'static str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming().filter_map(Result::ok) {
            let mut reader = BufReader::new(&stream);
            let mut length = 0;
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
            reader.read_exact(&mut vec![0; length]).unwrap();
            let reply = format!(
                "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = (&stream).write_all(reply.as_bytes());
        }
    });
    url
}

fn agent(data: &TempDir, control_plane: &str) -> Agent {
    let config = Config {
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
    };
    Agent::new(
        config,
        Box::new(FixtureSource::new("acme/shop", &[])),
        Box::new(ScriptedRunner::default()),
        Box::new(Arc::new(MemoryRuntime::default())),
    )
    .with_disk(|_| None)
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
