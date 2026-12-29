//! Nothing an agent says is unbounded: every text in the body of every agent route, and every list, is offered far too
//! long, and what is read of it is held or refused. Each body is written out whole, so a field added to one is not
//! compiled here until it is said, and is then held as the others are: a bare `String` or `Vec` in one fails.

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use weft_domain::{
    Cron, DiskWrites, MinuteTotals, Percent, Running, SaidTls, ScreenshotToken, ServerTls, Site, SmokeTest,
    Worker,
};

use super::*;
use crate::*;

/// More than any text in a body is kept to, a NUL in it, which Postgres would refuse and all sent with it.
const LONGEST_KEPT: usize = 8_192;
const MOST_KEPT: usize = 5_000;

/// A body of a route, every field of it said, and how the control plane reads one.
struct Body {
    route: (Method, &'static str),
    said: Value,
    read: fn(Value) -> Option<Value>,
}

fn body<T: Serialize + DeserializeOwned>(route: (Method, &'static str), said: &T) -> Body {
    let read = |body: Value| serde_json::from_value::<T>(body).ok().map(|read| json!(read));
    Body { route, said: json!(said), read }
}

fn hello() -> AgentHello {
    AgentHello {
        server: "srv_a".into(),
        version: Some("1.4.0".into()),
        memory_mb: Some(4096),
        cpus: Some(2),
        arch: Some("x86_64".into()),
        address: Some("203.0.113.7".parse().unwrap()),
        folder: Some("fld_1".into()),
        missing: vec![MissingBuild { project: "prj_1".into(), revision: "rev_1".into() }].into(),
        wait_seconds: Some(20),
        routes: Some("\"etag\"".into()),
        updates_itself: true,
        router_down: true,
        router_version: Some("1.4.0".into()),
        routes_unread: Some("an unknown variant".into()),
        edge_ready: true,
        edge_address: Some("95.217.0.50".parse().unwrap()),
        went_back: Some(agent::WentBack {
            version: "1.4.1".into(),
            why: "it did not start".into(),
            unanswered: true,
        }),
        apps_silent: Some(agent::AppsSilent {
            version: "1.4.0".into(),
            projects: vec!["prj_1".into()].into(),
        }),
        moves: vec![MoveReport { id: "mov_1".into(), reached: MoveReached::Staged }].into(),
        runs: true,
        builds_ahead: true,
        takes_folders: true,
        takes_memory: true,
        runs_services: true,
        spreads: true,
        plain_processes: true,
        router_key: Some("ed25519:0f".into()),
        bucket_away: Some("refused".into()),
    }
}

fn report() -> Report {
    let running = Running {
        site: Site::Server { command: "node .".into(), framework: Some("next".into()) },
        toolchain: None,
        functions: vec!["api/hello".into()],
        workers: vec![Worker { name: "mail".into(), command: "node mail.js".into() }],
        crons: vec![Cron::path("/api/daily", "0 3 * * *")],
        no_site: true,
    };
    Report {
        server: "srv_a".into(),
        succeeded: true,
        detail: Some("exited with 1".into()),
        warnings: vec!["regions: ignored".into()].into(),
        commit: Some("0f".into()),
        commit_message: Some("Fix".into()),
        skipped: Some("skipped".into()),
        running: Some(running),
        exit_code: Some(0),
    }
}

fn hygiene() -> HygieneReport {
    let hygiene = HygienePayload {
        security_updates_pending: Some(1),
        updates_pending: Some(2),
        reboot_required: true,
        unattended_upgrades: "active".into(),
        ssh_password_auth: Some(false),
        ssh_guard: Some(SshGuardView { on: true, blocked: 3 }),
        firewall_active: Some(true),
        tls_cert_expires_in_days: Some(60),
        disk: Some(DiskUseView {
            space_used_percent: Percent::new(43),
            files_used_percent: Some(Percent::new(7)),
            keeps_free_percent: Percent::new(10),
        }),
        agent_version: Some("1.4.0".into()),
        runtime_version: Some("1.4.0".into()),
        cve_summary: Some(CveSummaryView { source: "osv".into(), findings: 1, note: Some("one".into()) }),
    };
    HygieneReport { server: "srv_a".into(), hygiene }
}

fn weft_lines() -> weft_lines::WeftLines {
    let field = |value| weft_lines::WeftField { name: "error".into(), value };
    let line = weft_lines::WeftLine {
        at: 1,
        level: "warn".into(),
        module: "weft_agent".into(),
        message: "no".into(),
        fields: vec![
            field(weft_lines::WeftValue::Text("no".into())),
            field(weft_lines::WeftValue::Whole(1)),
            field(weft_lines::WeftValue::Fraction(0.5)),
            field(weft_lines::WeftValue::Flag(true)),
        ]
        .into(),
    };
    weft_lines::WeftLines {
        server: "srv_a".into(),
        program: weft_lines::LinesOf::Agent,
        release: "1.4.0".into(),
        lines: vec![line].into(),
    }
}

/// A host in each state, each with all that state says.
fn certificates() -> ServerTls {
    let host = |host: &str, state: &str| SaidTls {
        host: host.into(),
        state: state.into(),
        detail: Some("no".into()),
        retry_at: Some(1),
        ..SaidTls::default()
    };
    ServerTls::held([
        SaidTls { not_after: Some(1), detail: None, retry_at: None, ..host("a.example.com", "active") },
        SaidTls { failures: Some(1), ..host("b.example.com", "refused") },
        SaidTls {
            observed: vec!["203.0.113.7".into()],
            expected: vec!["203.0.113.8".into()],
            ..host("c.example.com", "waiting_dns")
        },
    ])
}

fn bodies() -> Vec<Body> {
    let id = || ("prj_1".into(), "rev_1".into());
    let (project, revision) = id();
    let line = SentLine { project, revision, process: "web".into(), at: 1, text: "ready".into() };
    let (project, revision) = id();
    let minute = AgentMinute { project, revision, minute: 1, totals: MinuteTotals::default() };
    let (project, revision) = id();
    let writes = DiskWrites { files: 1, bytes: 1, places: vec!["data/".into()] };
    let wrote = AppDiskWrites { project, revision, writes };
    let (project, revision) = id();
    let app = ReportedApp {
        project,
        revision,
        state: "running".into(),
        last_visit: Some(1),
        freeze_after_seconds: Some(1),
        stands_in_for: Some(ReportedStandIn { revision: "rev_2".into(), failed: Some("no".into()) }),
        over_memory: Some(OverMemoryView { last: 1, limit_mb: 128, times: 1 }),
    };
    let (project, revision) = id();
    let screenshot = ScreenshotToken::parse(&"0f".repeat(16)).ok();
    let smoke = SmokeTest { status: Some(200), millis: 1, note: Some("no browser".into()), screenshot };
    let smoke = SmokeReport { server: "srv_a".into(), project, revision, smoke };
    let challenge = || challenges::ChallengeValue {
        server: "srv_a".into(),
        name: "_acme-challenge.x".into(),
        value: "v".into(),
    };
    let seal = seals::SealRequest {
        server: "srv_a".into(),
        job: Some("job_1".into()),
        object: "images/prj_1/rev_1.tar.gz".into(),
        sha256: "0f".repeat(32).into(),
        bytes: 1,
    };
    let (project, revision) = id();
    let held = gone_builds::HeldBuilds {
        server: "srv_a".into(),
        builds: vec![gone_builds::HeldBuild { project, revision }].into(),
    };
    let one = |line| Batch::split([line]).remove(0);
    let post = |path| (Method::Post, path);
    vec![
        body(post("/v1/agent/claim"), &hello()),
        body(post("/v1/agent/jobs/{id}/renew"), &hello()),
        body(post("/v1/agent/jobs/{id}/report"), &report()),
        body(
            post("/v1/agent/deliveries/claim"),
            &DeliveryClaim { server: "srv_a".into(), most: 8, wait_seconds: Some(1) },
        ),
        body(
            post("/v1/agent/deliveries/{id}/report"),
            &DeliveryReport { server: "srv_a".into(), attempt: 1, status: Some(500), why: Some("no".into()) },
        ),
        body(post("/v1/agent/logs"), &LogBatch { server: "srv_a".into(), lines: one(line) }),
        body(
            post("/v1/agent/metrics"),
            &MetricBatch { server: "srv_a".into(), minutes: Batch::split([minute]).remove(0) },
        ),
        body(
            post("/v1/agent/disk"),
            &DiskReport { server: "srv_a".into(), apps: Batch::split([wrote]).remove(0) },
        ),
        body(HYGIENE_ROUTE, &hygiene()),
        body(weft_lines::WEFT_LINES_ROUTE, &weft_lines()),
        body(gone_builds::GONE_BUILDS_ROUTE, &held),
        body(
            app_states::APPS_ROUTE,
            &AppsReport {
                server: "srv_a".into(),
                apps: vec![app].into(),
                tls: certificates(),
                answers_sent_on_challenges: true,
                stopped: vec![EndedProject { project: "prj_1".into(), number: 1 }].into(),
            },
        ),
        body(post("/v1/agent/smoke-tests"), &smoke),
        body(seals::SEAL_ROUTE, &seal),
        body(challenges::KEEP_ROUTE, &challenge()),
        body(challenges::TAKE_BACK_ROUTE, &challenge()),
    ]
}

/// What an agent will say by a route that is not there yet, held as what it says by one that is.
fn to_come() -> Vec<Body> {
    let why = || agent_services::ServiceWhy::from("no");
    let states = vec![
        ServiceState::Starting { step: StartStep::FetchingImage, why: Some(why()) },
        ServiceState::Running { port: 20_001 },
        ServiceState::Stopped { why: why() },
        ServiceState::Failed { why: why() },
        ServiceState::Removed,
    ];
    let ends = vec![
        ServiceWorkEnd::BackedUp { bytes: 1, sha256: "0f".repeat(32).into() },
        ServiceWorkEnd::Failed { why: why() },
        ServiceWorkEnd::Restored,
    ];
    let ended = ends.into_iter().map(|end| Some(EndedServiceWork { id: "wrk_1".into(), end }));
    let services: Vec<_> = states
        .into_iter()
        .zip(ended.chain([None, None]))
        .map(|(state, ended)| ReportedService { id: "svc_1".into(), state, ended })
        .collect();
    let report = ServicesReport { server: "srv_a".into(), services: services.into() };
    vec![body((Method::Post, "/v1/agent/services"), &report)]
}

/// The pointers of the values in `of` that `wanted` picks.
fn places(of: &Value, wanted: fn(&Value) -> bool) -> Vec<String> {
    let mut found = Vec::new();
    let mut left = vec![(String::new(), of)];
    while let Some((at, value)) = left.pop() {
        if wanted(value) {
            found.push(at.clone());
        }
        match value {
            Value::Object(fields) => left.extend(fields.iter().map(|(name, v)| (format!("{at}/{name}"), v))),
            Value::Array(items) => {
                left.extend(items.iter().enumerate().map(|(n, v)| (format!("{at}/{n}"), v)));
            }
            _ => {}
        }
    }
    found
}

/// Whether `read` holds no text and no list beyond what one may be.
fn held(read: &Value) -> bool {
    match read {
        Value::String(text) => text.len() <= LONGEST_KEPT && !text.contains('\0'),
        Value::Array(items) => items.len() <= MOST_KEPT && items.iter().all(held),
        Value::Object(fields) => fields.values().all(held),
        _ => true,
    }
}

#[test]
fn every_route_an_agent_sends_a_body_to_is_tried_here() {
    let tried: Vec<_> = bodies().iter().map(|body| body.route).collect();
    let sent: Vec<_> = AGENT_ROUTES.iter().filter(|(method, _)| *method != Method::Get).copied().collect();
    assert_eq!(tried, sent);
}

#[test]
fn no_text_an_agent_sends_is_kept_whole_however_long_it_is() {
    let long = json!(format!("\0{}", "a ".repeat(LONGEST_KEPT)));
    for Body { route, said, read } in bodies().into_iter().chain(to_come()) {
        assert_eq!(read(said.clone()).as_ref(), Some(&said), "{route:?} is read as it was said");
        for at in places(&said, Value::is_string) {
            let mut said = said.clone();
            *said.pointer_mut(&at).unwrap() = long.clone();
            assert!(read(said).is_none_or(|read| held(&read)), "{route:?} keeps all of {at}");
        }
    }
}

#[test]
fn no_list_an_agent_sends_is_kept_whole_however_long_it_is() {
    for Body { route, said, read } in bodies().into_iter().chain(to_come()) {
        for at in places(&said, Value::is_array) {
            let mut said = said.clone();
            let items = said.pointer_mut(&at).and_then(Value::as_array_mut).unwrap();
            let item = items[0].clone();
            items.resize(MOST_KEPT + 1, item);
            assert!(read(said).is_none_or(|read| held(&read)), "{route:?} keeps all of {at}");
        }
    }
}

/// What an old agent says in more words than are kept is read, cut, with all that came beside it.
#[test]
fn a_report_that_says_too_much_is_cut_and_not_refused() {
    let mut said = json!(report());
    said["detail"] = json!("x".repeat(100_000));
    said["warnings"] = json!(vec!["regions: ignored"; 10_000]);
    let read: Report = serde_json::from_value(said).unwrap();
    assert_eq!(read.detail.map(|why| why.len()), Some(8_192));
    assert_eq!(read.warnings.len(), agent::MOST_NAMED);
    assert_eq!(read.server.as_str(), "srv_a");
}

/// The router, the agent and the control plane move to a release at different times: a word without the field reads as
/// "does not say", one that is false is not written, and a field a reader does not know costs nothing beside it.
#[test]
fn a_word_without_whether_it_answers_challenges_sent_on_reads_as_one_that_does_not_say() {
    let old_router = json!({"generation": 1, "at": 2});
    let load: RouterLoad = serde_json::from_value(old_router).unwrap();
    assert!(!load.answers_sent_on_challenges, "a new agent beside an old router");
    assert_eq!(json!(load).get("answers_sent_on_challenges"), None);
    let old_agent = json!({"server": "srv_a", "apps": []});
    let report: AppsReport = serde_json::from_value(old_agent.clone()).unwrap();
    assert!(!report.answers_sent_on_challenges, "a new control plane and an old agent");
    assert_eq!(json!(report), old_agent);
    // What an old agent does with a new router's field is what this one does with a field from after it.
    let newer =
        json!({"generation": 1, "at": 2, "answers_sent_on_challenges": true, "from_a_later_release": true});
    let load: RouterLoad = serde_json::from_value(newer).unwrap();
    assert!(load.answers_sent_on_challenges);
    assert_eq!((load.generation, load.at), (1, 2), "an old agent beside a new router reads the rest");
}
