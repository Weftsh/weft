use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use weft_adapter_fakes::{ManualClock, MemoryRuntime, ScriptedRunner};
use weft_contracts::{SeenApp, TlsHostStatus};
use weft_domain::{ConfigKind, DeploySpec, Service, ServiceKind};
use weft_testkit::TempDir;
use weft_testkit::time_that_ran::Limit;

use super::*;
use crate::claimed::tests::{agent_of, answering};

const NOW: u64 = 1_796_580_000_000;
const MINUTE: u64 = 60_000;

/// Keeps a build of `project`'s `revision` here, running `kinds` of process (none: a static site).
fn build(data: &TempDir, project: &str, revision: &str, kinds: &[ServiceKind]) {
    let builds = data.path().join("builds").join(project);
    std::fs::create_dir_all(builds.join(revision)).unwrap();
    let mut spec = DeploySpec::empty(ConfigKind::Procfile);
    for (n, kind) in kinds.iter().enumerate() {
        spec.services.push(Service {
            name: format!("p{n}"),
            command: "python3 server.py".to_owned(),
            kind: *kind,
        });
    }
    std::fs::write(builds.join(format!("{revision}.deploy.json")), serde_json::to_vec(&spec).unwrap())
        .unwrap();
}

fn apps(data: &TempDir) -> Apps {
    Apps::new(
        data.path().to_path_buf(),
        Box::new(MemoryRuntime::default()),
        Duration::from_secs(1),
        Box::new(ManualClock::at(NOW)),
    )
}

fn table(routes: &serde_json::Value) -> RoutingTable {
    serde_json::from_value(json!({ "routes": routes })).unwrap()
}

fn route(host: &str, project: &str, revision: &str, freeze_after_seconds: Option<u64>) -> serde_json::Value {
    let environment = if freeze_after_seconds.is_some() { "preview" } else { "production" };
    let mut route =
        json!({"host": host, "project": project, "revision": revision, "environment": environment});
    if let Some(seconds) = freeze_after_seconds {
        route["freeze_after_seconds"] = json!(seconds);
    }
    route
}

fn load(seen: &[(&str, &str, u64)]) -> RouterLoad {
    let mut load = RouterLoad::default();
    for (key, mode, last_visit) in seen {
        load.apps.insert((*key).to_owned(), SeenApp { mode: (*mode).to_owned(), last_visit: *last_visit });
    }
    load
}

fn states(serving: &[ReportedApp]) -> Vec<(String, String, Option<u64>)> {
    serving.iter().map(|a| (a.revision.to_string(), a.state.to_string(), a.freeze_after_seconds)).collect()
}

#[test]
fn says_each_app_it_serves_and_only_a_web_app_freezes() {
    let data = TempDir::new("agent-states-serving");
    build(&data, "prj_1", "rev_1", &[ServiceKind::Web]);
    build(&data, "prj_1", "rev_2", &[ServiceKind::Worker]);
    build(&data, "prj_2", "rev_3", &[]);
    let table = table(&json!([
        route("a--shop.preview.test", "prj_1", "rev_1", Some(900)),
        route("b--shop.preview.test", "prj_1", "rev_2", Some(900)),
        route("blog.weft.test", "prj_2", "rev_3", None),
        route("c--shop.preview.test", "prj_1", "rev_9", Some(900)),
    ]));
    let seen = load(&[("prj_1/rev_1", "open", NOW - 10 * MINUTE)]);
    let serving = serving(&apps(&data), &table, Some(&seen), Timestamp::from_millis(NOW));
    assert_eq!(
        states(&serving),
        [
            ("rev_1".into(), "idle".into(), Some(900)),
            ("rev_2".into(), "running".into(), None),
            ("rev_3".into(), "running".into(), None),
        ],
        "rev_9 has no build here"
    );
    assert_eq!(serving[0].last_visit, Some(NOW - 10 * MINUTE));
}

#[test]
fn says_of_each_app_that_it_went_over_its_memory_in_the_last_24_hours_and_nothing_of_any_other() {
    let data = TempDir::new("agent-states-over-memory");
    for revision in ["rev_1", "rev_2", "rev_3"] {
        build(&data, "prj_1", revision, &[ServiceKind::Worker]);
    }
    let hour = 60 * MINUTE;
    let stops = |ago: u64| {
        let last = NOW - ago;
        json!({"last": last, "limit_mb": 256, "by_hour": {((last - hour) / hour).to_string(): 2, (last / hour).to_string(): 1}})
    };
    let kept = json!({"listening": {}, "sent": {},
        "over_memory": {"prj_1/rev_1": stops(4 * MINUTE), "prj_1/rev_2": stops(24 * hour)}});
    std::fs::write(data.path().join("apps.json"), kept.to_string()).unwrap();
    let routes = ["rev_1", "rev_2", "rev_3"].map(|r| route(&format!("{r}.weft.test"), "prj_1", r, None));
    let serving = serving(&apps(&data), &table(&json!(routes)), None, Timestamp::from_millis(NOW));
    let said: Vec<_> = serving.iter().map(|app| app.over_memory).collect();
    let over = OverMemoryView { last: NOW - 4 * MINUTE, limit_mb: 256, times: 3 };
    assert_eq!(said, [Some(over), None, None]);
}

#[test]
fn an_app_on_several_hosts_freezes_after_the_longest_limit_or_never() {
    let data = TempDir::new("agent-states-hosts");
    build(&data, "prj_1", "rev_1", &[ServiceKind::Web]);
    let longest = table(&json!([
        route("a--shop.preview.test", "prj_1", "rev_1", Some(300)),
        route("b--shop.preview.test", "prj_1", "rev_1", Some(900)),
    ]));
    let now = Timestamp::from_millis(NOW);
    assert_eq!(serving(&apps(&data), &longest, None, now)[0].freeze_after_seconds, Some(900));
    let never = table(&json!([
        route("a--shop.preview.test", "prj_1", "rev_1", Some(300)),
        route("shop.weft.test", "prj_1", "rev_1", None),
    ]));
    assert_eq!(serving(&apps(&data), &never, None, now)[0].freeze_after_seconds, None);
}

#[test]
fn what_the_agent_froze_wins_over_the_routers_older_word() {
    let data = TempDir::new("agent-states-frozen");
    build(&data, "prj_1", "rev_1", &[ServiceKind::Web]);
    std::fs::write(data.path().join("frozen.json"), r#"["prj_1/rev_1"]"#).unwrap();
    let table = table(&json!([route("a--shop.preview.test", "prj_1", "rev_1", Some(900))]));
    let seen = load(&[("prj_1/rev_1", "open", NOW)]);
    let serving = serving(&apps(&data), &table, Some(&seen), Timestamp::from_millis(NOW));
    assert_eq!(serving[0].state.as_str(), "frozen");
}

#[test]
fn says_an_app_it_stopped_for_filling_its_disk_in_the_word_the_control_plane_reads() {
    let data = TempDir::new("agent-states-filled");
    build(&data, "prj_1", "rev_1", &[ServiceKind::Web]);
    std::fs::write(data.path().join("filled-disk.json"), r#"["prj_1/rev_1"]"#).unwrap();
    let table = table(&json!([route("shop.weft.test", "prj_1", "rev_1", None)]));
    let seen = load(&[("prj_1/rev_1", "open", NOW)]);
    let serving = serving(&apps(&data), &table, Some(&seen), Timestamp::from_millis(NOW));
    assert_eq!(serving[0].state.as_str(), "stopped");
    assert_eq!(weft_domain::Awake::parse(&serving[0].state), Some(weft_domain::Awake::Stopped));
}

#[test]
fn says_what_the_router_says_of_an_app_it_is_freezing_or_waking() {
    let data = TempDir::new("agent-states-router");
    build(&data, "prj_1", "rev_1", &[ServiceKind::Web]);
    let table = table(&json!([route("a--shop.preview.test", "prj_1", "rev_1", Some(900))]));
    let now = Timestamp::from_millis(NOW);
    for (mode, state) in [("frozen", "frozen"), ("waking", "waking"), ("starting", "running")] {
        let seen = load(&[("prj_1/rev_1", mode, NOW)]);
        assert_eq!(serving(&apps(&data), &table, Some(&seen), now)[0].state.as_str(), state, "{mode}");
    }
}

#[test]
fn sends_again_when_anything_it_says_changes_or_a_minute_has_passed() {
    let report = |state: &str| {
        vec![ReportedApp {
            project: "prj_1".into(),
            revision: "rev_1".into(),
            state: state.into(),
            last_visit: Some(NOW),
            freeze_after_seconds: Some(900),
            stands_in_for: None,
            over_memory: None,
        }]
    };
    let sent = StatesSent::default();
    let at = |millis: u64| Timestamp::from_millis(millis);
    let none: &[TlsHostStatus] = &[];
    assert!(sent.due(&report("running"), none, &[], at(NOW)), "nothing was sent yet");
    sent.took(&report("running"), none, Vec::new(), at(NOW));
    assert!(!sent.due(&report("running"), none, &[], at(NOW + MINUTE - 1)));
    assert!(sent.due(&report("idle"), none, &[], at(NOW + 1)), "it turned idle");
    let mut unseen = report("running");
    unseen[0].last_visit = None;
    assert!(sent.due(&unseen, none, &[], at(NOW + 1)), "its router has not seen it");
    let mut longer = report("running");
    longer[0].freeze_after_seconds = Some(3_600);
    assert!(sent.due(&longer, none, &[], at(NOW + 1)), "it may go unvisited longer");
    let mut held = report("running");
    held[0].stands_in_for = Some(ReportedStandIn { revision: "rev_2".into(), failed: None });
    assert!(sent.due(&held, none, &[], at(NOW + 1)), "it is served in place of another");
    let mut over = report("running");
    over[0].over_memory = Some(OverMemoryView { last: NOW, limit_mb: 512, times: 1 });
    assert!(sent.due(&over, none, &[], at(NOW + 1)), "it went over its memory");
    sent.took(&over, none, Vec::new(), at(NOW));
    assert!(!sent.due(&over, none, &[], at(NOW + 1)), "it was said already");
    over[0].over_memory = Some(OverMemoryView { last: NOW + 1, limit_mb: 512, times: 2 });
    assert!(sent.due(&over, none, &[], at(NOW + 1)), "it did once more");
    sent.took(&report("running"), none, Vec::new(), at(NOW));
    assert!(sent.due(&[], none, &[], at(NOW + 1)), "it is served here no more");
    assert!(sent.due(&report("running"), none, &[], at(NOW + MINUTE)), "a minute has passed");
    let waiting = vec![TlsHostStatus {
        host: "shop.example.com".to_owned(),
        state: "waiting_dns".to_owned(),
        detail: Some("pointing elsewhere".to_owned()),
        not_after: None,
        failures: None,
        retry_at: Some(NOW + 20_000),
        observed: vec!["192.0.2.1".to_owned()],
        expected: vec!["198.51.100.1".to_owned()],
    }];
    assert!(sent.due(&report("running"), &waiting, &[], at(NOW + 1)), "TLS standing changed");
}

/// A private project's app is run and said as any other (decision 0167): only visitors are kept from it.
#[test]
fn says_a_private_projects_app_as_it_says_any_other() {
    let data = TempDir::new("agent-states-private");
    build(&data, "prj_1", "rev_1", &[ServiceKind::Web]);
    let routes = json!({"routes": [], "private": [route("api.weft.test", "prj_1", "rev_1", None)]});
    let table: RoutingTable = serde_json::from_value(routes).unwrap();
    let serving = serving(&apps(&data), &table, None, Timestamp::from_millis(NOW));
    assert_eq!(states(&serving), [("rev_1".into(), "running".into(), None)]);
}

#[test]
fn says_a_spread_is_waking_until_a_replica_of_it_listens_while_its_home_says_it_runs() {
    let data = TempDir::new("agent-states-spread");
    build(&data, "prj_1", "rev_1", &[ServiceKind::Web]);
    build(&data, "prj_2", "rev_2", &[ServiceKind::Web]);
    let mut spread = route("shop.weft.test", "prj_1", "rev_1", None);
    spread["spread_from"] = json!("srv_home");
    let table = table(&json!([spread, route("blog.weft.test", "prj_2", "rev_2", None)]));
    let serving = serving(&apps(&data), &table, None, Timestamp::from_millis(NOW));
    assert_eq!(
        states(&serving),
        [("rev_1".into(), "waking".into(), None), ("rev_2".into(), "running".into(), None)],
        "until it listens, its home serves the spread's visitors, and the control plane makes it serving on no word"
    );
}

#[test]
fn sends_on_whether_its_router_answers_challenges_sent_on_and_nothing_of_it_without_a_load_report() {
    let said = |load: Option<serde_json::Value>| {
        let data = TempDir::new("agent-states-challenges");
        std::fs::write(data.path().join("routes.json"), r#"{"routes": []}"#).unwrap();
        if let Some(load) = load {
            std::fs::write(data.path().join("load.json"), load.to_string()).unwrap();
        }
        let (tell, told) = std::sync::mpsc::channel();
        let control_plane = answering(move |first, body| {
            if first.contains(weft_contracts::APPS_ROUTE.1) {
                tell.send(body.to_owned()).unwrap();
            }
            (200, "{}".to_owned())
        });
        let agent = agent_of(&data, &control_plane, ScriptedRunner::default(), Arc::default())
            .with_clock(Arc::new(ManualClock::at(NOW)));
        agent.ship_states();
        let body = Limit::of(Duration::from_secs(10)).recv(&told).unwrap();
        serde_json::from_str::<serde_json::Value>(&body).unwrap().get("answers_sent_on_challenges").cloned()
    };
    let says = json!({"generation": 1, "at": NOW, "answers_sent_on_challenges": true});
    assert_eq!(said(Some(says)), Some(json!(true)));
    assert_eq!(said(Some(json!({"generation": 1, "at": NOW}))), None, "a router from before it said so");
    assert_eq!(said(None), None, "no load report");
}
