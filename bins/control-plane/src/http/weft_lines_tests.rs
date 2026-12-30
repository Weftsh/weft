//! Weft's own lines as a server hands them in (decision 0939): passed on only while it is switched on, under its own
//! name and team, cleaned, and never waited for. A switch that cannot be read is beside the database's trips
//! (`database_trips_claims_tests.rs`).

use std::time::Duration;

use axum::Router;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use tracing::Level;
use weft_adapter_fakes::RecordingControlPlaneLog;
use weft_adapter_posthog::PostHog;
use weft_application::ServerKeys;
use weft_domain::log_line::{FieldValue, LeavingLine, Program};
use weft_domain::{ServerId, Standing, TeamId};
use weft_ports::ServerStore as _;
use weft_reach::Trust;
use weft_testkit::{TracedEvent, time_that_ran::Limit, traced_through};

use super::posthog_logs_tests::{MARKER, posthog_that};
use super::router;
use super::tests::{AGENT_TOKEN, State, TOKEN, call, state};
use crate::errors::tests::posthog_here;
use crate::posthog_logs::{Kept, Switch, send_on};
use crate::server_lines::beside;

const ROUTE: &str = "/v1/agent/weft-lines";
/// What the clock of `state()` says.
const NOW: u64 = 1_000;

/// A control plane that sends its own lines from `warn`, with srv_1 called in and switched on, and the lines of servers
/// on their way out of it.
async fn sending() -> (State, Router, Kept) {
    let own = Switch::default().on(Level::WARN).unwrap();
    let (state, mut loops) = beside(state(), Some((Level::WARN, own)));
    let app = router(state.clone());
    assert_eq!(post(&app, "/v1/agent/claim", json!({"server": "srv_1"})).await, json!({}));
    switch(&state, "srv_1", true).await;
    (state, app, loops.pop().unwrap().1)
}

async fn switch(state: &State, id: &str, on: bool) {
    let server = ServerId::parse(id).unwrap();
    assert!(state.servers.send_lines(&TeamId::first(), &server, on).await.unwrap());
}

async fn post(app: &Router, path: &str, body: Value) -> Value {
    let (status, answer) = call(app, Method::POST, path, Some(body), Some(AGENT_TOKEN)).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    answer
}

fn line(message: &str) -> Value {
    json!({"at": 900, "level": "warn", "module": "weft_agent::freeze", "message": message})
}

fn batch(server: &str, lines: impl Into<Value>) -> Value {
    json!({"server": server, "program": "agent", "release": "0.1.14", "lines": lines.into()})
}

/// All that leaves of what was passed on, and what standard error is told of the rest: how many lines, and why.
async fn sent(kept: Kept) -> (Vec<LeavingLine>, Vec<(String, String)>) {
    let log = RecordingControlPlaneLog::default();
    let ((), events) = traced_through(async {
        // The control plane still runs, so its loop never ends: two rounds of five seconds see to all that waits.
        // ast-grep-ignore: test-limit-counts-a-halt (it is to run out, on its callers' paused clock)
        let _ = tokio::time::timeout(Duration::from_secs(11), send_on(kept, log.clone())).await;
    })
    .await;
    let told = |event: &TracedEvent| (event.fields["lines"].clone(), event.fields["why"].clone());
    (log.sent(), events.iter().map(told).collect())
}

fn messages(lines: &[LeavingLine]) -> Vec<&str> {
    lines.iter().map(LeavingLine::message).collect()
}

/// What `line` says in each field called `name`.
fn field<'a>(line: &'a LeavingLine, name: &str) -> Vec<&'a FieldValue> {
    line.fields().iter().filter(|(named, _)| *named == name).map(|(_, value)| value).collect()
}

#[tokio::test]
async fn a_line_reaches_posthog_with_its_server_team_program_and_release() {
    let (state, app, kept) = sending().await;
    let (host, received) = posthog_here();
    let loops = tokio::spawn(send_on(kept, PostHog::new(&host, "phc_test", &Trust::default())));
    let mut said = batch("srv_1", [line("an app did not freeze")]);
    said["program"] = json!("router");
    said["lines"][0]["module"] = json!("weft_router::serve");
    said["lines"][0]["fields"] =
        json!([{"name": "attempt", "value": 3}, {"name": "outcome", "value": "late"}]);
    assert_eq!(post(&app, ROUTE, said).await, json!({"lines_from": "warn"}));

    let taken = tokio::task::spawn_blocking(move || Limit::of(Duration::from_secs(10)).recv(&received));
    let (path, body) = taken.await.unwrap().expect("it is sent");
    loops.abort();
    assert_eq!(path, "/i/v1/logs");
    let resource = &body["resourceLogs"][0];
    let record = &resource["scopeLogs"][0]["logRecords"][0];
    let of = |all: &Value, name: &str| {
        let all = all["attributes"].as_array().unwrap();
        all.iter().find(|a| a["key"] == name).map(|a| a["value"]["stringValue"].clone()).unwrap()
    };
    assert_eq!(record["body"]["stringValue"], "an app did not freeze");
    assert_eq!(record["timeUnixNano"], "900000000");
    assert_eq!(record["severityText"], "WARN");
    assert_eq!(of(&resource["resource"], "service.name"), "weft-router");
    assert_eq!(of(&resource["resource"], "service.version"), "0.1.14");
    assert_eq!(of(record, "server"), "srv_1");
    assert_eq!(of(record, "team"), json!(state.database.analytics_key.id_of(&TeamId::first()).to_string()));
    assert_eq!(of(record, "outcome"), "late");
}

#[tokio::test(start_paused = true)]
async fn the_switch_is_read_for_every_batch() {
    let (state, app, kept) = sending().await;
    assert_eq!(post(&app, ROUTE, batch("srv_1", [line("on")])).await, json!({"lines_from": "warn"}));
    switch(&state, "srv_1", false).await;
    assert_eq!(post(&app, ROUTE, batch("srv_1", [line("off")])).await, json!({}));
    let nobody = post(&app, ROUTE, batch("srv_nobody", [line("no record")])).await;
    assert_eq!(nobody, json!({}));
    let (lines, told) = sent(kept).await;
    assert_eq!((messages(&lines), told), (vec!["on"], vec![]), "what is not taken is not counted as lost");
}

#[tokio::test]
async fn a_control_plane_that_does_not_send_its_logs_asks_for_none() {
    let state = state();
    let app = router(state.clone());
    post(&app, "/v1/agent/claim", json!({"server": "srv_1"})).await;
    switch(&state, "srv_1", true).await;
    assert_eq!(post(&app, ROUTE, batch("srv_1", [line("a warning")])).await, json!({}));
}

#[tokio::test(start_paused = true)]
async fn whose_a_line_is_comes_from_the_key_and_not_from_the_line() {
    let (state, app, kept) = sending().await;
    let mut said = line("a warning");
    said["fields"] = json!([
        {"name": "server", "value": "srv_other"}, {"name": "team", "value": "team_other"},
        {"name": "server", "value": 7}, {"name": "project", "value": "prj_1"},
    ]);
    post(&app, ROUTE, batch("srv_1", [said])).await;
    let (lines, _) = sent(kept).await;
    let text = |text: &str| FieldValue::Text(text.to_owned());
    assert_eq!(field(&lines[0], "server"), [&text("srv_1")]);
    assert_eq!(
        field(&lines[0], "team"),
        [&text(&state.database.analytics_key.id_of(&TeamId::first()).to_string())]
    );
    assert_eq!(field(&lines[0], "project"), [&text("prj_1")]);
}

/// As a server whose agent was changed could send them: nothing on the server cleaned these.
#[tokio::test(start_paused = true)]
async fn nothing_of_what_a_changed_agent_says_leaves_uncleaned() {
    let (_state, app, kept) = sending().await;
    let private =
        [MARKER, "ops@zebrafinch.com", "203.0.113.77", "https://zebrafinch.com/a", "db.zebrafinch.com"];
    let mut lines = vec![line(&format!("could not open \"{MARKER}\""))];
    lines[0]["fields"] = json!([{"name": "reason", "value": MARKER}, {"name": MARKER, "value": "x"}]);
    for said in private {
        let (mut in_error, mut as_module) = (line("in a field"), line("as a module"));
        // The word by itself is only cleaned where it stands in quotes.
        let error = if said == MARKER { format!("no `{said}`") } else { format!("no answer from {said}") };
        in_error["fields"] = json!([{"name": "error", "value": error}]);
        as_module["module"] = json!(said);
        lines.extend([in_error, as_module]);
    }
    post(&app, ROUTE, batch("srv_1", lines)).await;
    for said in private {
        let mut of_release = batch("srv_1", [line("as a release")]);
        of_release["release"] = json!(said);
        post(&app, ROUTE, of_release).await;
    }
    let (lines, told) = sent(kept).await;
    let count = |message: &str| lines.iter().filter(|line| line.message() == message).count();
    assert_eq!(count("could not open [quoted]"), 1);
    assert_eq!((count("in a field"), count("as a release"), lines.len()), (5, 5, 11));
    let releases = lines.iter().filter(|line| line.release() == "unknown").count();
    assert_eq!(releases, 5, "one that is not shaped like a release");
    assert_eq!(told, [("5".to_owned(), "no module of Weft's wrote".to_owned())]);
    let all = format!("{lines:?}{told:?}").to_lowercase();
    assert!(!all.contains(MARKER) && !all.contains("203.0.113"), "{all}");
}

#[tokio::test(start_paused = true)]
async fn a_line_that_cannot_be_read_is_dropped_and_counted_and_one_from_the_future_came_now() {
    let (_state, app, kept) = sending().await;
    let with = |name: &str, value: Value| {
        let mut said = line(name);
        said[name] = value;
        said
    };
    let five_minutes = 5 * 60 * 1_000;
    let lines = [
        with("level", json!("notice")),
        with("level", json!("info")),
        // The router's, in a batch of the agent's.
        with("module", json!("weft_router::serve")),
        with("module", json!("weft_control_plane")),
        with("at", json!(NOW + five_minutes)),
        with("at", json!(NOW + five_minutes + 1)),
        with("at", json!(u64::MAX)),
    ];
    post(&app, ROUTE, batch("srv_1", lines)).await;
    let (lines, told) = sent(kept).await;
    let times: Vec<u64> = lines.iter().map(|line| line.at().as_millis()).collect();
    assert_eq!(times, [NOW + five_minutes, NOW, NOW]);
    assert!(lines.iter().all(|line| line.program() == Program::Agent));
    let why = "for 2 of them no module of Weft's wrote, and for 1 this release does not know the level";
    assert_eq!(
        told,
        [("3".to_owned(), why.to_owned())],
        "one below the level asked for is none that was lost"
    );
}

#[tokio::test(start_paused = true)]
async fn the_first_hundred_lines_are_read_and_text_as_far_as_it_is_whole() {
    let (_state, app, kept) = sending().await;
    let mut lines: Vec<Value> = (0..105).map(|n| line(&n.to_string())).collect();
    // Cut at 4,096 bytes, half a key would be left, and no longer read as one.
    lines[0]["message"] = json!(format!("\"{}\" {}", "x".repeat(4_070), "0f".repeat(20)));
    post(&app, ROUTE, batch("srv_1", lines)).await;
    let (lines, _) = sent(kept).await;
    assert_eq!((lines.len(), lines[0].message(), lines[99].message()), (100, "[quoted]", "99"));
}

#[tokio::test(start_paused = true)]
async fn refuses_who_may_not_speak_for_a_server_and_what_is_no_batch() {
    let (state, app, kept) = sending().await;
    let key = |team: &TeamId, id: &str| {
        ServerKeys { auth: state.server_keys.as_ref() }.issue(team, &ServerId::parse(id).unwrap())
    };
    let (first, other) = (TeamId::first(), TeamId::parse("team_other").unwrap());
    let theirs = key(&other, "srv_9");
    let hello = json!({"server": "srv_9"});
    call(&app, Method::POST, "/v1/agent/claim", Some(hello), Some(&theirs)).await;
    let srv_9 = ServerId::parse("srv_9").unwrap();
    assert!(state.servers.send_lines(&other, &srv_9, true).await.unwrap());
    let of = |id: &str| batch(id, [line("a warning")]);
    let mut of_another_program = of("srv_1");
    of_another_program["program"] = json!("control_plane");
    let mut too_large = of("srv_1");
    too_large["lines"][0]["message"] = json!("x".repeat(512 * 1024));

    let (own, forbidden) = (key(&first, "srv_1"), StatusCode::FORBIDDEN);
    for (body, token, refused) in [
        (of("srv_9"), Some(own.as_str()), forbidden),
        (of("srv_1"), Some(theirs.as_str()), forbidden),
        (of("srv_9"), Some(AGENT_TOKEN), forbidden),
        (of("srv_1"), None, StatusCode::UNAUTHORIZED),
        (of("srv_1"), Some(TOKEN), StatusCode::UNAUTHORIZED),
        (of_another_program, Some(own.as_str()), StatusCode::BAD_REQUEST),
        (too_large, Some(own.as_str()), StatusCode::PAYLOAD_TOO_LARGE),
    ] {
        let (status, answer) = call(&app, Method::POST, ROUTE, Some(body), token).await;
        assert_eq!(status, refused, "{answer}");
        assert!(answer["message"].is_string() && answer.get("lines_from").is_none(), "{answer}");
    }

    let srv_1 = ServerId::parse("srv_1").unwrap();
    assert!(state.servers.stand(&srv_1, Standing::Active, Standing::Draining, false).await.unwrap());
    assert!(state.servers.retire(&srv_1).await.unwrap());
    let (status, answer) = call(&app, Method::POST, ROUTE, Some(of("srv_1")), Some(&own)).await;
    assert_eq!(status, forbidden, "it was removed: {answer}");
    assert_eq!(post(&app, ROUTE, of("srv_1")).await, json!({}), "nor for the operator's own agent");
    assert_eq!(sent(kept).await, (vec![], vec![]));
}

#[tokio::test]
async fn taking_a_batch_writes_no_line_of_its_own() {
    let (_state, app, _kept) = sending().await;
    let mut unread = line("a warning");
    unread["level"] = json!("notice");
    let said = batch("srv_1", [line("a warning"), unread]);
    let (answer, events) = traced_through(post(&app, ROUTE, said)).await;
    assert_eq!((answer, events.len()), (json!({"lines_from": "warn"}), 0), "{events:?}");
}

#[test]
fn a_posthog_that_never_answers_holds_up_no_batch_and_no_claim() {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    runtime.block_on(async {
        let (_state, app, kept) = sending().await;
        let loops =
            tokio::spawn(send_on(kept, PostHog::new(&posthog_that(None), "phc_test", &Trust::default())));
        let full: Vec<Value> = (0..100).map(|n| line(&n.to_string())).collect();
        // A full batch leaves at once: from here on the loop waits for an answer.
        post(&app, ROUTE, batch("srv_1", full.clone())).await;
        tokio::time::sleep(Duration::from_millis(100)).await;
        let asked = async {
            // More lines than the buffer holds, so that the last batches find it full.
            for _ in 0..20 {
                let taken = post(&app, ROUTE, batch("srv_1", full.clone())).await;
                assert_eq!(taken, json!({"lines_from": "warn"}));
                let claimed = post(&app, "/v1/agent/claim", json!({"server": "srv_1"})).await;
                assert_eq!(claimed, json!({"lines_from": "warn"}));
            }
        };
        // Less than the ten seconds one call to PostHog may take: waiting for a single one would be too long.
        let answered = Limit::of(Duration::from_secs(5)).wait_for(asked).await;
        assert!(answered.is_ok(), "a batch or a claim waited");
        assert!(!loops.is_finished(), "the loop goes on");
    });
    // The call that is never answered is left behind, not waited for.
    runtime.shutdown_background();
}
