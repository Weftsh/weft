use serde_json::json;

use super::*;
use crate::{AgentLogLine, Report};

#[test]
fn what_an_agent_says_of_itself_is_cut_as_it_is_read() {
    let long = "é".repeat(100_000);
    let hello: AgentHello = serde_json::from_value(json!({
        "server": "srv_a", "version": long, "folder": long, "router_key": long, "bucket_away": long,
        "went_back": { "version": long, "why": long }, "routes_unread": long, "router_version": long,
    }))
    .unwrap();
    let went_back = hello.went_back.as_ref().unwrap();
    for (said, most) in [
        (hello.version.as_deref(), 64),
        (hello.folder.as_deref(), 64),
        (hello.router_key.as_deref(), 128),
        (hello.bucket_away.as_deref(), 300),
        (hello.routes_unread.as_deref(), 300),
        (hello.router_version.as_deref(), 64),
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

/// What a newer control plane may say to an agent a release behind it: one new word costs what it is about, and never
/// the message it came in.
#[test]
fn a_word_of_a_later_release_costs_what_it_is_about_and_not_the_whole_message() {
    let table: RoutingTable = serde_json::from_value(json!({ "routes": [
        { "host": "shop.weft.app", "project": "prj_1", "revision": "rev_1", "environment": "canary" },
        { "host": "blog.weft.app", "project": "prj_2", "revision": "rev_2", "environment": "production",
          "moving": { "part": "mirrored", "id": "mov_1", "from": "203.0.113.7" } },
        { "host": "wiki.weft.app", "project": "prj_3", "revision": "rev_3", "environment": "production" },
    ] }))
    .unwrap();
    let read: Vec<_> = table.routes.iter().map(|r| (r.environment, r.moving.as_ref())).collect();
    let (live, unknown) = (RouteEnvironment::Production, crate::RouteMove::Unknown);
    assert_eq!(read, [(RouteEnvironment::Unknown, None), (live, Some(&unknown)), (live, None)]);
    assert!(!unknown.runs_here() && !unknown.serves_here(), "it may run on another server by now");
    let written = serde_json::to_value(&table).unwrap();
    assert_eq!(
        serde_json::from_value::<RoutingTable>(written).unwrap(),
        table,
        "and reads back from routes.json"
    );

    let claimed: Claimed = serde_json::from_value(json!({
        "job": { "id": "job_1", "work": { "kind": "export", "bucket": "acme" }, "lease_seconds": 60 },
        "update": { "action": "restart", "after": 5 },
    }))
    .unwrap();
    assert_eq!(claimed.job.map(|job| (job.id, job.work)), Some(("job_1".to_owned(), Work::Unknown)));
    assert_eq!(claimed.update, Some(crate::Update::Unknown));
}

/// An agent says which edge address its router passes for (decision 0086). One from before says nothing, which is read as
/// none, and a control plane from before reads past it.
#[test]
fn an_agent_and_a_control_plane_a_release_apart_understand_each_other_about_the_edge_address() {
    let before = json!({ "server": "srv_a", "version": "0.1.9", "edge_ready": true });
    let hello: AgentHello = serde_json::from_value(before.clone()).unwrap();
    assert_eq!(hello.edge_address, None);
    assert_eq!(
        serde_json::to_value(&hello).unwrap(),
        before,
        "one with nothing to say sends what it sent before"
    );

    let says = AgentHello { edge_address: Some("95.217.0.50".parse().unwrap()), ..hello };
    let mut sent = serde_json::to_value(&says).unwrap();
    assert_eq!(sent["edge_address"], "95.217.0.50");
    assert_eq!(serde_json::from_value::<AgentHello>(sent.clone()).unwrap(), says);

    // Read as a control plane that has never heard of a word reads it: past it, with all that came beside it.
    let word = sent.as_object_mut().unwrap().remove("edge_address").unwrap();
    sent["edge_address_of_a_later_release"] = word;
    assert_eq!(
        serde_json::from_value::<AgentHello>(sent).unwrap(),
        AgentHello { edge_address: None, ..says }
    );
}

/// Where Weft has published a route's host (decision 0210) is read past by an agent and a router from before the field:
/// a name none of them knows is put in its place here. A table without it is read, and written, as it was before.
#[test]
fn where_a_name_is_published_is_read_by_who_knows_it_and_past_by_who_does_not() {
    const BEFORE: &str = r#"{"routes":[{"host":"shop.weft.app","project":"prj_1","revision":"rev_1","environment":"production"}]}"#;
    let before: RoutingTable = serde_json::from_str(BEFORE).unwrap();
    assert!(before.routes[0].published.is_empty());
    assert_eq!(serde_json::to_string(&before).unwrap(), BEFORE, "byte for byte");

    let at = json!(["95.217.0.1", "2001:db8::1"]);
    let mut said: serde_json::Value = serde_json::from_str(BEFORE).unwrap();
    said["routes"][0]["published"] = at.clone();
    let read: RoutingTable = serde_json::from_value(said.clone()).unwrap();
    let addresses = ["95.217.0.1", "2001:db8::1"].map(|a| a.parse::<core::net::IpAddr>().unwrap());
    assert_eq!(read.routes[0].published, addresses);
    assert_eq!(serde_json::to_value(&read).unwrap(), said);

    let mut later: serde_json::Value = serde_json::from_str(BEFORE).unwrap();
    later["routes"][0]["published_of_a_later_release"] = at;
    assert_eq!(serde_json::from_value::<RoutingTable>(later).unwrap(), before);
}
