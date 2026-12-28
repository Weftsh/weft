//! Agents, routers and the control plane move to a release at different times, so each word about a stopped project is
//! read here by who knows it, and past by who does not: a name none of them knows is put in its place, which is how a
//! release from before the word meets it.

use serde_json::{Value, json};
use weft_domain::{AgentReport, TeamId};

use super::*;
use crate::app_states::MOST_SERVED;
use crate::{AppsReport, RoutingTable};

/// A table as a control plane from before this writes it.
const TABLE: &str = concat!(
    r#"{"routes":[{"host":"shop.weft.app","project":"prj_1","revision":"rev_1","environment":"production"}],"#,
    r#""key":"ed25519:0f","addresses":["203.0.113.7"],"names":{"prj_1":"shop"}}"#
);
/// A server's word as an agent from before this writes it.
const REPORT: &str =
    r#"{"server":"srv_a","apps":[{"project":"prj_1","revision":"rev_1","state":"running"}]}"#;

/// `body` with `said` under `name`.
fn with(body: &str, name: &str, said: &Value) -> Value {
    let mut body: Value = serde_json::from_str(body).unwrap();
    body[name] = said.clone();
    body
}

/// The `ETag` of a table is made of its bytes: one changed here would have every server of every team read its table
/// again at the release.
#[test]
fn a_table_with_no_project_stopped_is_the_one_from_before_byte_for_byte() {
    let table: RoutingTable = serde_json::from_str(TABLE).unwrap();
    assert!(table.stopped.is_empty());
    assert_eq!(serde_json::to_string(&table).unwrap(), TABLE);
}

#[test]
fn a_table_names_the_stopped_projects_and_an_agent_and_a_router_from_before_read_past_them() {
    let stopped = json!([
        { "project": "prj_2", "number": 3, "hosts": ["blog.weft.app", "blog.example.com"], "starts_with": "rev_9" },
        { "project": "prj_3", "number": 1 },
    ]);
    let said = with(TABLE, "stopped", &stopped);
    let table: RoutingTable = serde_json::from_value(said.clone()).unwrap();
    let blog = StoppedProject {
        project: "prj_2".to_owned(),
        number: 3,
        hosts: vec!["blog.weft.app".to_owned(), "blog.example.com".to_owned()],
        challenges: Vec::new(),
        starts_with: Some("rev_9".to_owned()),
    };
    let private = StoppedProject {
        project: "prj_3".to_owned(),
        number: 1,
        hosts: Vec::new(),
        challenges: Vec::new(),
        starts_with: None,
    };
    assert_eq!(table.stopped, [blog, private]);
    assert_eq!(serde_json::to_value(&table).unwrap(), said, "and the agent writes it on for its router");

    let later = with(TABLE, "stopped_of_a_later_release", &stopped);
    let before: RoutingTable = serde_json::from_str(TABLE).unwrap();
    assert_eq!(serde_json::from_value::<RoutingTable>(later).unwrap(), before);
}

/// A router from before `challenges` reads past them, as one from now reads a table without them (above).
#[test]
fn a_stopped_host_says_where_its_challenges_go_and_a_router_from_before_reads_past_it() {
    let challenges = json!([
        { "hosts": [0], "servers": ["203.0.113.8", "2001:db8::8"] },
        { "hosts": [1, 7], "moving": { "part": "forwarding", "id": "mov_1", "to": "203.0.113.9" } },
    ]);
    let hosts = json!(["blog.weft.app", "blog.example.com"]);
    let mut blog = json!({ "project": "prj_2", "number": 3, "hosts": hosts, "challenges": challenges });
    let read: StoppedProject = serde_json::from_value(blog.clone()).unwrap();
    assert_eq!(serde_json::to_value(&read).unwrap(), blog);
    let to = Some(RouteMove::Forwarding { id: "mov_1".to_owned(), to: [203, 0, 113, 9].into() });
    let told: Vec<_> = read.challenged().map(|(host, of)| (host, &of.moving)).collect();
    assert_eq!(
        told,
        [("blog.weft.app", &None), ("blog.example.com", &to)],
        "a place with no host is passed over"
    );

    let said = blog.as_object_mut().unwrap().remove("challenges").unwrap();
    blog["challenges_of_a_later_release"] = said;
    let before: StoppedProject = serde_json::from_value(blog).unwrap();
    assert_eq!(before, StoppedProject { challenges: Vec::new(), ..read });
}

#[test]
fn a_report_from_before_says_that_nothing_has_ended_and_is_written_as_it_was() {
    let report: AppsReport = serde_json::from_str(REPORT).unwrap();
    assert!(report.stopped.is_empty());
    assert_eq!(serde_json::to_string(&report).unwrap(), REPORT);
}

#[test]
fn a_report_says_what_has_ended_and_a_control_plane_from_before_reads_past_it() {
    let ended = json!([{ "project": "prj_2", "number": 3 }]);
    let said = with(REPORT, "stopped", &ended);
    let report: AppsReport = serde_json::from_value(said.clone()).unwrap();
    assert_eq!(report.stopped.to_vec(), [EndedProject { project: "prj_2".into(), number: 3 }]);
    assert_eq!(serde_json::to_value(&report).unwrap(), said);

    let later = with(REPORT, "stopped_of_a_later_release", &ended);
    let before: AppsReport = serde_json::from_str(REPORT).unwrap();
    assert_eq!(serde_json::from_value::<AppsReport>(later).unwrap(), before);
}

/// A project cut from the list would be "stopping" for good, so as many are read as a server may serve apps.
#[test]
fn as_many_ended_projects_are_read_as_a_server_may_serve_apps() {
    let ended: Vec<Value> =
        (0..=MOST_SERVED).map(|n| json!({ "project": format!("prj_{n}"), "number": 1 })).collect();
    let report: AppsReport = serde_json::from_value(with(REPORT, "stopped", &json!(ended))).unwrap();
    assert_eq!(report.stopped.len(), MOST_SERVED);
    assert_eq!(report.apps.len(), 1, "with all that came beside it");
}

const NOW: Timestamp = Timestamp::from_millis(1_000_000_000);

/// What is said, at `NOW`, of a stop that waits for `servers`, each as long ago as its agent last called.
fn said(servers: &[(&str, u64)]) -> StoppedView {
    let id = |server: &str| ServerId::parse(server).unwrap();
    let record = |&(server, ago): &(&str, u64)| {
        let at = Timestamp::from_millis(NOW.as_millis() - ago);
        ServerRecord::new(id(server), TeamId::first(), &AgentReport::new("0.3.0", None), at)
    };
    let records: Vec<ServerRecord> = servers.iter().map(record).collect();
    let waits = servers.iter().map(|(server, _)| id(server)).collect();
    let stop = Stop { number: 1, by: "octocat".to_owned(), at: NOW, starts_with: None, waits };
    StoppedView::of("shop", &stop, &records, None, NOW)
}

#[test]
fn names_the_servers_it_waits_for_the_longest_silent_first_and_counts_the_rest() {
    let four = [("web-1", 0), ("web-2", 61_000), ("web-3", 10_800_000), ("web-4", 7_200_000)];
    let rest = "have not said yet that nothing of it runs";
    assert_eq!(
        said(&four).said,
        format!(
            "shop is being stopped by octocat: web-3 (last heard from 3 hours ago), web-4 (last heard from 2 hours ago), web-2 \
             (last heard from 1 minute ago) and 1 more {rest}"
        )
    );
    assert_eq!(said(&four).waits_for.len(), 4, "which are all there for a program");
    assert_eq!(
        said(&four[..3]).said,
        format!(
            "shop is being stopped by octocat: web-3 (last heard from 3 hours ago), web-2 (last heard from 1 minute ago) and web-1 \
             (last heard from just now) {rest}"
        )
    );
}

#[test]
fn says_how_long_ago_in_whole_units() {
    let days = 86_400_000;
    for (ms, words) in [
        (999, "just now"),
        (1_000, "1 second ago"),
        (59_999, "59 seconds ago"),
        (60_000, "1 minute ago"),
        (119 * 60_000, "119 minutes ago"),
        (120 * 60_000, "2 hours ago"),
        (2 * days - 1, "47 hours ago"),
        (2 * days, "2 days ago"),
    ] {
        assert_eq!(ago(ms), words);
    }
}
