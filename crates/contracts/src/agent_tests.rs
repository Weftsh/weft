use serde_json::json;

use super::*;
use crate::AgentLogLine;

#[test]
fn what_an_agent_says_of_itself_is_cut_as_it_is_read() {
    let long = "é".repeat(100_000);
    let hello: AgentHello = serde_json::from_value(json!({
        "server": "srv_a", "version": long, "folder": long, "router_key": long, "bucket_away": long,
        "went_back": { "version": long, "why": long },
    }))
    .unwrap();
    let went_back = hello.went_back.as_ref().unwrap();
    for (said, most) in [
        (hello.version.as_deref(), 64),
        (hello.folder.as_deref(), 64),
        (hello.router_key.as_deref(), 128),
        (hello.bucket_away.as_deref(), 300),
        (Some(&*went_back.version), 64),
        (Some(&*went_back.why), 300),
    ] {
        assert_eq!(said.unwrap().chars().count(), most);
    }
}

#[test]
fn what_an_agent_honestly_says_is_read_as_it_said_it() {
    let key = format!("ed25519:{}", "0f".repeat(32));
    let said = json!({
        "server": "srv_a", "version": "0.1.9", "folder": "0f0e0d0c0b0a09080706050403020100", "router_key": key,
        "went_back": { "version": "v0.2.0-rc.1", "why": "it did not call in within 60 s" },
        "bucket_away": "the store refused to write: the credentials lack that permission",
    });
    let hello: AgentHello = serde_json::from_value(said.clone()).unwrap();
    assert_eq!(serde_json::to_value(&hello).unwrap(), said);
}

/// A failed build says the end of what its command printed, 4 KB at most, so its lines and its last word are kept.
#[test]
fn why_a_build_failed_keeps_its_lines_and_is_cut_past_any_agents_own() {
    let read = |detail: &str| {
        let report = json!({ "server": "srv_a", "succeeded": false, "detail": detail });
        serde_json::from_value::<Report>(report).unwrap().detail.unwrap()
    };
    let honest = format!("`npm run build` exited with code 1:\n{}\nError: no index.js", "line\n".repeat(800));
    assert_eq!(read(&honest), honest);
    assert_eq!(read(&"x".repeat(1_000_000)).len(), 8192);
}

#[test]
fn a_log_lines_process_and_revision_are_cut_as_they_are_read() {
    let long = "w".repeat(100_000);
    let line = json!({ "project": "prj_1", "revision": long, "process": long, "at": 1, "text": "ready" });
    let line: AgentLogLine = serde_json::from_value(line).unwrap();
    assert_eq!((line.revision.len(), line.process.len()), (200, 200));
}
