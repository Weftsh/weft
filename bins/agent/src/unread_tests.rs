use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::{Ipv4Addr, TcpListener};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use weft_adapter_fakes::MemoryRuntime;
use weft_contracts::Update;
use weft_ports::Runtime as _;
use weft_testkit::TempDir;

use super::*;
use crate::tests::calling;

/// A control plane that answers the routing table with `routes` and every other call with `rest`; and each call it
/// took: its path and its body.
#[derive(Clone, Default)]
struct Took(Arc<Mutex<Vec<(String, Value)>>>);

impl Took {
    fn to(&self, path: &str) -> Vec<Value> {
        let took = self.0.lock().unwrap();
        took.iter().filter(|(at, _)| at.starts_with(path)).map(|(_, body)| body.clone()).collect()
    }
}

fn control_plane(routes: String, rest: Value) -> (String, Took) {
    answering("200 OK", routes, rest)
}

/// As `control_plane`, its answer about the routing table with this status.
fn answering(status: &'static str, routes: String, rest: Value) -> (String, Took) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, weft_testkit::free_port())).unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let took = Took::default();
    let calls = took.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().filter_map(Result::ok) {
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
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            let path = first.split(' ').nth(1).unwrap_or_default().to_owned();
            let table = path.starts_with("/v1/agent/routes");
            let answer = if table { routes.clone() } else { rest.to_string() };
            let status = if table { status } else { "200 OK" };
            calls.0.lock().unwrap().push((path, serde_json::from_slice(&body).unwrap_or_default()));
            let head = "content-type: application/json\r\nconnection: close\r\ncontent-length:";
            let answer = format!("HTTP/1.1 {status}\r\n{head} {}\r\n\r\n{answer}", answer.len());
            let _ = (&stream).write_all(answer.as_bytes());
        }
    });
    (url, took)
}

/// A table with a value of a shape this release does not read, as a later one may send.
fn unreadable() -> String {
    json!({ "routes": [], "access": [{ "project": "prj_1", "allowed": { "groups": ["finance"] } }] })
        .to_string()
}

fn take() -> Value {
    json!({ "update": { "action": "take", "version": "9.9.9", "releases": "https://example.com/releases" } })
}

#[test]
fn an_agent_that_cannot_read_its_table_is_still_told_of_the_release_that_reads_it() {
    let data = TempDir::new("agent-unread");
    let runtime = Arc::new(MemoryRuntime::default());
    let (url, took) = control_plane(unreadable(), take());
    let agent = calling(&data, Arc::clone(&runtime), &url);
    let turn = agent.turn(None, &mut || {});
    let Ok(Turn::Update(Update::Take { version, .. })) = turn else { panic!("told of no release") };
    assert_eq!(version, "9.9.9");
    let [claim] = took.to("/v1/agent/claim").try_into().unwrap();
    let why = claim["routes_unread"].as_str().unwrap();
    assert!(why.starts_with("cannot read its routing table: "), "{claim}");
    assert_eq!(claim.get("wait_seconds"), None, "it is not held: {claim}");
    assert_eq!(runtime.processes().unwrap().len(), 1, "its apps run on by the last table");
    // The table is read again every few seconds; a release is asked for as often as a claim held to its end.
    assert!(agent.turn(None, &mut || {}).is_err());
    assert_eq!((took.to("/v1/agent/routes").len(), took.to("/v1/agent/claim").len()), (2, 1));
}

/// A release that cannot be taken on a full disk is one that failed, and stops every other server's: none is asked for.
#[test]
fn an_agent_that_cannot_write_its_table_down_asks_for_no_release() {
    let data = TempDir::new("agent-unwritten");
    let (url, took) = control_plane(json!({ "routes": [] }).to_string(), take());
    let agent = calling(&data, Arc::new(MemoryRuntime::default()), &url);
    std::fs::create_dir_all(data.path().join(".routes.json.tmp")).unwrap();
    let Err(error) = agent.turn(None, &mut || {}) else { panic!("it was written") };
    assert!(error.message.starts_with("cannot write routes.json: "), "{error:?}");
    assert!(took.to("/v1/agent/claim").is_empty());
}

/// What each claim to `took` said of the edge address.
fn said_of_the_edge(took: &Took) -> Vec<Value> {
    took.to("/v1/agent/claim").iter().map(|claim| claim["edge_address"].clone()).collect()
}

/// The control plane gives the address to a server that says it before one that does not (decision 0086).
#[test]
fn an_agent_says_the_edge_address_of_the_table_it_wrote_for_its_router_and_no_other() {
    let part =
        |address: &str| json!({ "routes": [], "edge": { "address": address, "passes": [] } }).to_string();
    let data = TempDir::new("agent-edge-address");
    let claims = |routes: String| {
        let (url, took) = control_plane(routes, json!({}));
        let agent = calling(&data, Arc::new(MemoryRuntime::default()), &url);
        (agent, took)
    };
    let (agent, took) = claims(part("95.217.0.50"));
    let before = agent.client.hello();
    agent.turn(None, &mut || {}).unwrap();
    assert_eq!(before.edge_address, None, "the table before had no part in the edge");
    assert_eq!(said_of_the_edge(&took), ["95.217.0.50"], "the one it fetched just before it called");
    let written = std::fs::read(data.path().join("routes.json")).unwrap();

    let (agent, took) = claims(part("95.217.0.51"));
    std::fs::write(data.path().join("routes.json"), written).unwrap();
    assert_eq!(agent.client.hello().edge_address, Some([95, 217, 0, 50].into()), "after a restart");
    let blocked = data.path().join(".routes.json.tmp");
    std::fs::create_dir_all(&blocked).unwrap();
    assert!(agent.turn(None, &mut || {}).is_err(), "it cannot write the table");
    assert_eq!(
        agent.client.hello().edge_address,
        Some([95, 217, 0, 50].into()),
        "its router serves by the last"
    );
    assert_eq!(said_of_the_edge(&took), Vec::<Value>::new());
    std::fs::remove_dir(&blocked).unwrap();
    agent.turn(None, &mut || {}).unwrap();
    assert_eq!(said_of_the_edge(&took), ["95.217.0.51"]);

    let (agent, took) = claims(json!({ "routes": [] }).to_string());
    agent.turn(None, &mut || {}).unwrap();
    assert_eq!(said_of_the_edge(&took), [Value::Null], "a table with no part in the edge");
}

#[test]
fn an_agent_whose_control_plane_fails_asks_it_for_nothing_more() {
    let own = json!({ "code": "internal", "message": "the store is away" }).to_string();
    for (status, said) in [("500 Internal Server Error", own.as_str()), ("502 Bad Gateway", "<h1>Bad</h1>")] {
        let data = TempDir::new("agent-its-failure");
        let (url, took) = answering(status, said.to_owned(), take());
        let agent = calling(&data, Arc::new(MemoryRuntime::default()), &url);
        let Err(error) = agent.turn(None, &mut || {}) else { panic!("{status} was read") };
        assert!(!error.message.contains("cannot read its routing table"), "{error:?}");
        assert!(took.to("/v1/agent/claim").is_empty(), "{status}");
    }
}

/// What a trial is for: a release that cannot read its table must not count as healthy, which any claim would make it.
#[test]
fn a_release_on_trial_that_cannot_read_its_table_claims_nothing_and_so_goes_back_by_itself() {
    let data = TempDir::new("agent-unread-trial");
    let (url, took) = control_plane(unreadable(), take());
    let agent = calling(&data, Arc::new(MemoryRuntime::default()), &url);
    let releases = data.path().join("releases");
    std::fs::create_dir_all(&releases).unwrap();
    std::fs::write(releases.join(crate::releases::TRIAL), "0.2.0\n1").unwrap();
    // On trial is the release that runs, not one the power went before.
    std::os::unix::fs::symlink("0.2.0", releases.join(crate::releases::CURRENT)).unwrap();
    assert!(agent.turn(None, &mut || {}).is_err());
    assert!(took.to("/v1/agent/claim").is_empty());
    assert!(
        agent.releases.on_trial().is_some(),
        "and is still on trial, to go back once five minutes are up"
    );
}

#[test]
fn a_job_an_older_control_plane_hands_it_all_the_same_is_failed_at_once() {
    let data = TempDir::new("agent-unread-job");
    let run = json!({ "kind": "run", "project": "prj_1", "revision": "rev_1", "command": "ls" });
    let handed = json!({ "job": { "id": "job_1", "work": run, "lease_seconds": 60 } });
    let (url, took) = control_plane(unreadable(), handed);
    let agent = calling(&data, Arc::new(MemoryRuntime::default()), &url);
    assert!(agent.turn(None, &mut || {}).is_err());
    let [report] = took.to("/v1/agent/jobs/job_1/report").try_into().unwrap();
    assert_eq!(report["succeeded"], false);
    let why = report["detail"].as_str().unwrap();
    assert!(why.starts_with("this server's agent cannot read its routing table"), "{report}");
}

#[test]
fn work_of_a_kind_it_does_not_know_is_reported_failed_and_never_left_to_its_lease() {
    let data = TempDir::new("agent-unknown-work");
    let work = json!({ "kind": "export", "project": "prj_1", "bucket": "acme" });
    let handed = json!({ "job": { "id": "job_1", "work": work, "lease_seconds": 60 } });
    let (url, took) = control_plane(json!({ "routes": [] }).to_string(), handed);
    let agent = calling(&data, Arc::new(MemoryRuntime::default()), &url);
    let done = agent.run_once().unwrap().unwrap();
    assert!(done.outcome.unwrap_err().contains("does not know this kind of job"));
    assert_eq!(took.to("/v1/agent/jobs/job_1/report").len(), 1);
}

#[test]
fn a_route_of_an_environment_it_does_not_know_goes_on_as_it_was_and_a_new_one_is_not_served() {
    let route = |host: &str, revision: &str, environment: &str| json!({ "host": host, "project": "prj_1", "revision": revision, "environment": environment });
    let table = |routes: Value| serde_json::from_value::<RoutingTable>(json!({ "routes": routes })).unwrap();
    let last = table(json!([route("shop.weft.app", "rev_1", "production")]));
    let sent = table(json!([
        route("shop.weft.app", "rev_2", "canary"),
        route("canary.weft.app", "rev_2", "canary"),
        route("blog.weft.app", "rev_3", "production"),
    ]));
    let taken = known(sent, || Some(last));
    let routes: Vec<(&str, &str)> =
        taken.routes.iter().map(|r| (r.host.as_str(), r.revision.as_str())).collect();
    assert_eq!(routes, [("shop.weft.app", "rev_1"), ("blog.weft.app", "rev_3")]);
}

/// Larger than a client reads unasked (10 MB), as the table of a team with many projects may be.
#[test]
fn reads_a_table_of_eleven_megabytes() {
    let data = TempDir::new("agent-large-table");
    let bypass = json!({ "project": "prj_1", "digest": "d".repeat(11 << 20), "scope": "previews" });
    let (url, _) = control_plane(json!({ "routes": [], "bypass": [bypass] }).to_string(), json!({}));
    let agent = calling(&data, Arc::new(MemoryRuntime::default()), &url);
    assert_eq!(agent.run_once(), Ok(None));
    assert_eq!(agent.last_routes().unwrap().bypass.len(), 1);
}
