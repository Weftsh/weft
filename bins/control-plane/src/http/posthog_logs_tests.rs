//! The control plane's own log lines as its operator's PostHog gets them, from real requests: a 5xx found by its id, what
//! is never in them, and requests answered though PostHog is not there (decision 0262).

use std::io::{Read, Write};
use std::net::TcpListener;
use std::time::Duration;

use axum::Router;
use axum::http::{Method, StatusCode, header};
use serde_json::{Value, json};
use tracing::Level;
use weft_adapter_fakes::{AccountRead, RecordingControlPlaneLog};
use weft_adapter_posthog::PostHog;
use weft_domain::TeamId;
use weft_reach::Trust;
use weft_testkit::time_that_ran::Limit;

use super::env_security_tests::{confirm_alert, mailing_shop};
use super::router;
use super::session_tests::{cookie, send};
use super::tests::{State, agent, authed, state};
use crate::errors::tests::posthog_here;
use crate::posthog_logs::{Kept, send_on};
use crate::telemetry::subscriber;

/// A plain word, which no rule for a key, an address or a name would take out by itself.
pub(super) const MARKER: &str = "zebrafinch";

/// Runs `work` with every line from level `from` kept, those of what it leaves on the side too, for the loop to send.
async fn kept_of(from: Level, work: impl Future<Output = ()>) -> Kept {
    let (subscriber, _events, switch) = subscriber();
    let kept = switch.on(from).unwrap();
    let here = weft_testkit::heard_while_kept(subscriber);
    work.await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    drop(here);
    kept
}

/// All that is sent of what `work` writes, at level `info`: it holds `expected`, so that it was looked at, and no marker.
async fn never_sends_the_marker(expected: &[(&str, usize)], work: impl Future<Output = ()>) {
    let log = RecordingControlPlaneLog::default();
    send_on(kept_of(Level::INFO, work).await, log.clone()).await;
    let sent = log.sent();
    for (message, times) in expected {
        let found = sent.iter().filter(|line| line.message() == *message).count();
        assert_eq!(found, *times, "`{message}`: {sent:#?}");
    }
    assert!(!format!("{sent:?}").to_lowercase().contains(MARKER), "{sent:#?}");
}

/// Asks `app` for `path` as the operator, which the store that fails answers 503.
async fn fails(app: &Router, method: Method, path: &str, body: Option<Value>) {
    let (status, answer) = authed(app, method.clone(), path, body).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{method} {path}: {answer}");
}

async fn shop(state: &State) -> Router {
    let app = router(state.clone());
    authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "shop", "repo": "acme/shop"}))).await;
    app
}

#[tokio::test]
async fn a_5xx_is_an_exception_and_a_line_that_says_why_under_one_request_id() {
    let (host, received) = posthog_here();
    let posthog = PostHog::new(&host, "phc_test", &Trust::default());
    let state = state().with_analytics(posthog.clone());
    let kept = kept_of(Level::WARN, async {
        let app = shop(&state).await;
        state.custom_domains.fail_saying("no answer from \"weft_db\" at 10.0.0.7:5432 in 30 s");
        fails(&app, Method::GET, "/v1/projects/shop/domains", None).await;
    })
    .await;
    send_on(kept, posthog).await;

    let (mut exception, mut record) = (None, None);
    while exception.is_none() || record.is_none() {
        let (path, body) = Limit::of(Duration::from_secs(10)).recv(&received).expect("both are sent");
        if path == "/i/v1/logs" {
            record = Some(body["resourceLogs"][0]["scopeLogs"][0]["logRecords"][0].clone());
        } else {
            let events = body["batch"].as_array().unwrap().clone();
            exception = exception.or(events.into_iter().find(|event| event["event"] == "$exception"));
        }
    }
    let (exception, record) = (exception.unwrap(), record.unwrap());
    let attribute = |name: &str| {
        let attributes = record["attributes"].as_array().unwrap();
        attributes.iter().find(|a| a["key"] == name).unwrap()["value"]["stringValue"].as_str().unwrap()
    };
    let id = exception["properties"]["request_id"].as_str().unwrap();
    assert!(id.starts_with("req_"), "{id}");
    assert_eq!(attribute("request_id"), id);
    assert_eq!(record["body"]["stringValue"], "a request failed");
    assert_eq!(attribute("route"), "/v1/projects/{name}/domains");
    let why = attribute("error");
    assert!(why.contains("no answer from [quoted] at [address] in 30 s"), "{why}");
}

/// What a customer's build and app print, and what an agent says of them, is the team's own (decision 0172).
#[tokio::test]
async fn never_sends_what_an_app_a_build_a_command_or_an_agent_said() {
    let state = state();
    let expected = [("failed", 2), ("succeeded", 1), ("an agent did not take its routing table", 1)];
    never_sends_the_marker(&expected, async {
        let app = shop(&state).await;
        let claim = || async {
            let hello = json!({"server": "srv_1", "runs": true});
            agent(&app, "/v1/agent/claim", hello).await.1["job"].clone()
        };
        let prints = |job: Value, process: String| {
            let line = json!({"project": job["work"]["project"], "revision": job["work"]["revision"],
                "process": process, "at": 1, "text": format!("password is {MARKER}")});
            let app = app.clone();
            async move {
                let (status, kept) =
                    agent(&app, "/v1/agent/logs", json!({"server": "srv_1", "lines": [line]})).await;
                assert_eq!(status, StatusCode::OK, "{kept}");
            }
        };
        let ends = |job: Value, report: Value| {
            let app = app.clone();
            async move {
                let path = format!("/v1/agent/jobs/{}/report", job["id"].as_str().unwrap());
                assert_eq!(agent(&app, &path, report).await.0, StatusCode::OK);
            }
        };
        authed(&app, Method::POST, "/v1/projects/shop/deployments", None).await;
        let built = claim().await;
        prints(built.clone(), "build".to_owned()).await;
        ends(built.clone(), json!({"server": "srv_1", "succeeded": true})).await;
        prints(built, "web".to_owned()).await;

        let command = json!({"command": format!("echo {MARKER}")});
        authed(&app, Method::POST, "/v1/projects/shop/runs", Some(command)).await;
        let run = claim().await;
        prints(run.clone(), format!("run:{}", run["id"].as_str().unwrap())).await;
        let why = format!("it ended with {MARKER}");
        let failed = json!({"server": "srv_1", "succeeded": false, "detail": why, "exit_code": 3});
        ends(run, failed.clone()).await;

        authed(&app, Method::POST, "/v1/projects/shop/deployments", None).await;
        ends(claim().await, failed).await;

        let unread = json!({"server": "srv_1", "version": MARKER,
            "routes_unread": format!("it cannot read {MARKER}")});
        assert_eq!(agent(&app, "/v1/agent/claim", unread).await.0, StatusCode::OK);
    })
    .await;
}

/// A database's own words can quote what it was given.
fn words() -> String {
    format!("invalid input for a column: \"{MARKER}\"")
}

#[tokio::test]
async fn never_sends_a_variables_value_though_the_store_fails_with_it() {
    never_sends_the_marker(&[("a request failed", 3)], async {
        let (app, state, mailer, clock) = mailing_shop().await;
        confirm_alert(&app, &state, &mailer, "ops@example.com").await;
        clock.advance(weft_domain::SESSION_LENGTH);
        let path = "/v1/projects/shop/env/API_KEY";
        let set = json!({"value": MARKER, "environments": "production", "no_redeploy": true});
        assert_eq!(authed(&app, Method::PUT, path, Some(set.clone())).await.0, StatusCode::OK);
        state.env.fail_saying(&words());
        fails(&app, Method::PUT, path, Some(set)).await;
        fails(&app, Method::GET, "/v1/projects/shop/env", None).await;
        let export = json!({"environment": "production"});
        fails(&app, Method::POST, "/v1/projects/shop/env/export", Some(export)).await;
    })
    .await;
}

#[tokio::test]
async fn never_sends_a_domain_an_address_for_alerts_or_a_session_though_the_store_fails_with_it() {
    let state = state().with_mailer(weft_adapter_fakes::MemoryMailer::default());
    never_sends_the_marker(&[("a request failed", 5)], async {
        let app = shop(&state).await;
        let (domain, domains) = (format!("www.{MARKER}.com"), "/v1/projects/shop/domains");
        state.custom_domains.fail_saying(&format!("no answer for {domain}, {}", words()));
        fails(&app, Method::POST, domains, Some(json!({"domain": domain}))).await;
        fails(&app, Method::GET, domains, None).await;

        let address = format!("{MARKER}@example.com");
        state.activity.fail_addresses(&format!("no answer for {address}, {}", words()));
        fails(&app, Method::POST, "/v1/alerts", Some(json!({"address": address}))).await;
        fails(&app, Method::GET, "/v1/alerts", None).await;

        state.accounts().add_member(&TeamId::first(), "octocat").await.unwrap();
        state.accounts.fail_read(AccountRead::Session);
        let jar = cookie(&format!("wbt_{MARKER}"));
        let sent = send(&app, Method::GET, "/v1/projects", &[(header::COOKIE, &jar)], None).await;
        assert_eq!(sent.status, StatusCode::SERVICE_UNAVAILABLE);
    })
    .await;
}

/// A PostHog on this machine that answers every call with `answer`, or, with none, never.
pub(super) fn posthog_that(answer: Option<&'static str>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let host = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        let mut held = Vec::new();
        for mut stream in listener.incoming().flatten() {
            if let Some(answer) = answer {
                let _ = stream.read(&mut [0; 65_536]);
                let _ = stream.write_all(answer.as_bytes());
            }
            held.push(stream);
        }
    });
    host
}

#[test]
fn answers_as_fast_with_a_posthog_that_never_answers_or_refuses_as_with_none() {
    let refuses = "HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
    for host in [None, Some(posthog_that(None)), Some(posthog_that(Some(refuses)))] {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        runtime.block_on(async {
            let (subscriber, _events, switch) = subscriber();
            let _here = weft_testkit::heard_while_kept(subscriber);
            let sending = host.as_ref().map(|host| {
                tokio::spawn(send_on(
                    switch.on(Level::WARN).unwrap(),
                    PostHog::new(host, "phc_test", &Trust::default()),
                ))
            });
            let state = state();
            let app = shop(&state).await;
            state.custom_domains.fail(true);
            // More lines than the buffer holds, so that the requests after them find it full.
            for _ in 0..2_000 {
                tracing::warn!("again");
            }
            let asked = async {
                for _ in 0..50 {
                    fails(&app, Method::GET, "/v1/projects/shop/domains", None).await;
                }
            };
            // Less than the ten seconds one batch may take: waiting for a single one would be too long.
            let answered = Limit::of(Duration::from_secs(5)).wait_for(asked).await;
            assert!(answered.is_ok(), "with {host:?} requests waited");
            assert_eq!(authed(&app, Method::GET, "/v1/projects", None).await.0, StatusCode::OK);
            assert!(sending.is_none_or(|sending| !sending.is_finished()), "the loop goes on");
        });
        // The call that is never answered is left behind, not waited for.
        runtime.shutdown_background();
    }
}
