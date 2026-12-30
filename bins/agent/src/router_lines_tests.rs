//! What the router beside the agent hands in, from its socket to the control plane.

use std::io::ErrorKind;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixDatagram;
use std::path::PathBuf;

use weft_contracts::LINES_SOCKET;
use weft_testkit::time_that_ran::Limit;

use super::*;
use crate::router_lines::take_in;

/// A socket's place in `data`, and the switch that lines from there are kept behind.
fn taking(data: &TempDir) -> (LinesLeaving, PathBuf) {
    let (lines, path) = (LinesLeaving::default(), data.path().join(LINES_SOCKET));
    let (takes, at) = (lines.clone(), path.clone());
    std::thread::spawn(move || take_in(&takes, &at));
    (lines, path)
}

/// A line of the release `release` of the router's, as it hands it over.
fn said(release: &str, message: &str) -> String {
    let fields =
        json!([{"name": "project", "value": "prj_1"}, {"name": "error", "value": "no route to 10.0.0.7"}]);
    json!({"release": release, "at": 1_800_000_000_000_u64, "level": "info", "module": "weft_router::proxy",
        "message": message, "fields": fields})
    .to_string()
}

/// Hands `datagram` over once there is a socket with room for it.
fn hands(path: &std::path::Path, datagram: &str) {
    let router = UnixDatagram::unbound().unwrap();
    soon("the socket never took a line", || router.send_to(datagram.as_bytes(), path).is_ok());
}

fn messages(lines: &LinesLeaving) -> Vec<String> {
    lines.held().waiting.iter().map(|line| line.message.clone()).collect()
}

/// `RouterLines.tla`, `NothingFromBefore`, `GoneInTheEnd` and `ThereInTheEnd`.
#[test]
fn the_socket_is_there_while_it_is_on_and_a_new_one_each_time() {
    let data = TempDir::new("agent-lines-in");
    let path = data.path().join(LINES_SOCKET);
    // What an agent that was killed leaves: a file with nobody behind it.
    drop(UnixDatagram::bind(&path).unwrap());
    let (lines, path) = taking(&data);
    soon("the last agent's socket stayed", || !path.exists());
    lines.told_by_a_claim(Some(LinesFrom::Info));
    hands(&path, &said("0.1.2", "one"));
    soon("the line was not kept", || messages(&lines) == ["one"]);
    assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o600);

    // Off and on again before the thread looks: what the old socket holds was written while nobody asked for it.
    let router = UnixDatagram::unbound().unwrap();
    router.connect(&path).unwrap();
    lines.told_by_a_claim(None);
    // Refused, should the thread have looked just now.
    let _taken = router.send(said("0.1.2", "while it was off").as_bytes());
    lines.told_by_a_claim(Some(LinesFrom::Info));
    soon("the old socket is still held", || {
        router
            .send(said("0.1.2", "to the old socket").as_bytes())
            .is_err_and(|e| e.kind() == ErrorKind::ConnectionRefused)
    });
    hands(&path, &said("0.1.2", "two"));
    soon("the new socket's line was not kept", || messages(&lines) == ["two"]);
    assert_eq!(dropped(&lines), [], "nobody is told of lines nobody asked for");

    lines.told_by_a_claim(None);
    soon("the socket stayed", || !path.exists());
}

#[test]
fn what_is_no_line_of_the_routers_is_dropped_and_counted_and_the_next_one_is_read() {
    let data = TempDir::new("agent-lines-in-others");
    let (lines, path) = taking(&data);
    lines.told_by_a_claim(Some(LinesFrom::Info));
    let line = said("0.1.2", "after them all");
    let others = [
        String::new(),
        "{".to_owned(),
        "[]".repeat(9),
        line.replace("weft_router", "an_app"),
        line.replace("info", "loud"),
    ];
    others.iter().for_each(|other| hands(&path, other));
    hands(&path, &said("0.1.2", &"x".repeat(LARGEST_LINE)));
    hands(&path, &line);
    soon("the line after them was not kept", || messages(&lines) == ["after them all"]);
    assert_eq!(
        dropped(&lines),
        [("they were longer than 16 KB", 1), ("they were no lines of the router's", 5)]
    );
    // Below the level the control plane asks for: left out, and nobody is told.
    lines.told_by_a_claim(Some(LinesFrom::Warn));
    hands(&path, &line);
    hands(&path, &line.replace("info", "warn").replace("after them all", "a warning"));
    soon("the warning was not kept", || messages(&lines) == ["after them all", "a warning"]);
    assert_eq!(dropped(&lines).len(), 2);
}

#[test]
fn the_routers_lines_go_cleaned_in_batches_of_their_own_one_for_each_release() {
    let data = TempDir::new("agent-lines-in-batches");
    let (agent, took) = agent_told(&data, 200, r#"{"lines_from":"info"}"#);
    let (lines, path) = taking(&data);
    lines.told_by_a_claim(Some(LinesFrom::Info));
    // One router takes over from another, and both speak.
    for (release, message) in [("0.1.2", "old one"), ("0.1.3", "new one"), ("0.1.2", "old, at shop.acme.com")]
    {
        hands(&path, &said(release, message));
    }
    soon("not every line came", || lines.held().waiting.len() == 3);
    let mut lost = Lost::default();
    (0..3).for_each(|_| lines.send_next(&agent.client, LinesOf::Router, &mut lost, Duration::ZERO));
    let took = took.lock().unwrap().clone();
    let batches: Vec<_> = took
        .iter()
        .map(|batch| {
            let lines =
                batch["lines"].as_array().unwrap().iter().map(|line| line["message"].clone()).collect();
            (batch["program"].clone(), batch["release"].clone(), Value::Array(lines))
        })
        .collect();
    let router = |release: &str, lines: Value| (json!("router"), json!(release), lines);
    assert_eq!(
        batches,
        [router("0.1.2", json!(["old one", "old, at [host]"])), router("0.1.3", json!(["new one"]))]
    );
    let line = &took[0]["lines"][0];
    assert_eq!(line["fields"][1], json!({"name": "error", "value": "no route to [address]"}));
}

/// Visitors can make the router talk as much as they like.
#[test]
fn however_much_the_router_says_the_agents_own_lines_go_out() {
    let data = TempDir::new("agent-lines-in-flood");
    let (sent, batches) = channel();
    let url = answering(move |first, body| {
        if first.contains("/weft-lines ") {
            let batch: Value = serde_json::from_str(body).unwrap();
            sent.send((batch["program"] == "router", batch["lines"].as_array().unwrap().len())).unwrap();
        }
        (200, json!({"job": null, "routes": [], "lines_from": "info"}).to_string())
    });
    let agent = agent_of(&data, &url, weft_adapter_fakes::ScriptedRunner::default(), Arc::default());
    let own = LinesLeaving::default();
    agent.sends_lines(&own);
    let began = Instant::now();
    agent.run_once().unwrap();
    let path = data.path().join(LINES_SOCKET);
    let routers = agent.router_lines.get().unwrap();
    (0..WAITING + MOST_LINES * 2).for_each(|n| hands(&path, &said("0.1.2", &format!("line {n}"))));
    soon("the router's buffer never filled", || routers.held().waiting.len() == WAITING);
    waiting_after(&own, || (0..MOST_LINES * 2).for_each(|n| tracing::info!(n, "the agent's own")));
    // The agent's batches go as soon as each is full, the router's one in each five seconds.
    let (mut agents, mut of_the_router) = (0, 0);
    while agents < MOST_LINES * 2 {
        match Limit::of(SOON).recv(&batches).expect("the agent's own lines did not go out") {
            (true, _) => of_the_router += 1,
            (false, lines) => agents += lines,
        }
    }
    let most = 1 + began.elapsed().as_secs() / GATHERED_FOR.as_secs();
    assert!((1..=most).contains(&of_the_router), "{of_the_router} batches of the router's, at most {most}");
    assert!(dropped(&own).is_empty());
}
