//! The demo's projects, deployments and build logs: what one names the others know, at whatever time they are asked.

use std::collections::BTreeSet;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use axum::Router;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use weft_adapter_fakes::ManualClock;
use weft_contracts::{
    DeploymentStatus, DeploymentView, LogView, ProjectView, openapi, operations::operation_for,
};

use super::tests::{COOKIE, ask};
use crate::http::router;
use crate::http::tests::{TOKEN, state};

const MINUTE: u64 = 60 * 1_000;
const DAY: u64 = 24 * 60 * MINUTE;
/// 2026-12-30, seven minutes into a build.
const NOW: u64 = 1_798_632_000_000 + 7 * MINUTE;

static DOCUMENT: LazyLock<Value> = LazyLock::new(openapi::document);

/// The demo at `now`, with the clock that says so.
fn demo_at(now: u64) -> (Router, Arc<ManualClock>) {
    let (mut state, clock) = (state(), Arc::new(ManualClock::at(now)));
    state.demo.on = true;
    state.clock = clock.clone();
    (router(state), clock)
}

/// What the demo answers to `path`, which the contract knows.
async fn get(app: &Router, path: &str) -> (StatusCode, Value) {
    let sent = ask(app, "203.0.113.1", Method::GET, path, &[COOKIE]).await;
    let op = operation_for("GET", path.split('?').next().unwrap()).unwrap();
    if op.id != "deployments.logs" || sent.status != StatusCode::BAD_REQUEST {
        openapi::answer_fits(&DOCUMENT, op.id, sent.status.as_u16(), &sent.body).unwrap();
    }
    (sent.status, sent.body)
}

async fn read<T: serde::de::DeserializeOwned>(app: &Router, path: &str) -> T {
    let (status, body) = get(app, path).await;
    assert_eq!(status, StatusCode::OK, "{path}: {body}");
    assert_eq!(get(app, path).await, (status, body.clone()), "{path} asked twice at one moment");
    serde_json::from_value(body).unwrap()
}

/// Every address in `value` is one nobody can have.
fn leads_nowhere(value: &Value) {
    for after in value.to_string().split("://").skip(1) {
        let host = after.split(['/', '"', ':', '\\', ' ']).next().unwrap();
        assert!(host.ends_with(".example"), "{host} in {value}");
    }
}

#[tokio::test]
async fn leads_from_each_project_to_its_deployments_and_their_logs_whenever_it_is_asked() {
    for now in [NOW, NOW + DAY, NOW + 100 * DAY + 13 * MINUTE] {
        let (app, _) = demo_at(now);
        let projects: Vec<ProjectView> = read(&app, "/v1/projects").await;
        assert_eq!(projects.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["shop", "api", "blog"]);
        leads_nowhere(&json!(projects));
        let (mut made, mut stands, mut ids) = (Vec::new(), BTreeSet::new(), BTreeSet::new());
        for project in projects {
            assert!(project.repo.starts_with("weft-demo/sample-"), "{}", project.repo);
            assert_eq!(read::<ProjectView>(&app, &format!("/v1/projects/{}", project.name)).await, project);
            let its = format!("/v1/projects/{}/deployments", project.name);
            let deployments: Vec<DeploymentView> = read(&app, &its).await;
            leads_nowhere(&json!(deployments));
            assert!(deployments.iter().all(|d| d.created_at > project.created_at), "{}", project.name);
            assert!(deployments.is_sorted_by_key(|d| std::cmp::Reverse(d.created_at)), "{}", project.name);
            assert_eq!(project.production.as_ref(), deployments.iter().find(|d| d.production));
            assert_eq!(project.newest.as_ref(), deployments.first().filter(|d| !d.production));
            for deployment in deployments {
                let log: LogView = read(&app, &format!("{its}/{}/logs", deployment.id)).await;
                let first = log.lines.first().unwrap();
                assert_eq!((first.at, &first.revision), (deployment.created_at, &deployment.id));
                let last = log.lines.last().unwrap();
                assert!(last.at <= now, "{} printed a line that is still to come", deployment.id);
                let failed = deployment.status == DeploymentStatus::Failed;
                assert_eq!(last.text.contains("POSTS_API_URL is not set"), failed, "{}", last.text);
                assert_eq!(deployment.error.is_some_and(|error| error.ends_with(&last.text)), failed);
                made.push(deployment.created_at);
                stands.insert((format!("{:?}", deployment.status), deployment.production));
                assert!(ids.insert(deployment.id), "two deployments share an id");
            }
        }
        let expected = [("Building", false), ("Failed", false), ("Ready", false), ("Ready", true)];
        assert_eq!(stands, expected.map(|(status, live)| (status.to_owned(), live)).into());
        let (newest, oldest) = (now - made.iter().max().unwrap(), now - made.iter().min().unwrap());
        assert!(newest < 60 * MINUTE, "the newest is {} minutes old", newest / MINUTE);
        assert!((14 * DAY..35 * DAY).contains(&oldest), "the oldest is {} days old", oldest / DAY);
    }
}

#[tokio::test]
async fn the_build_under_way_goes_on_for_whoever_follows_it_also_as_it_starts_over() {
    let (app, clock) = demo_at(NOW);
    let (mut next, mut began, mut seen) = (0, BTreeSet::new(), Vec::new());
    for _ in 0..90 {
        let deployments: Vec<DeploymentView> = read(&app, "/v1/projects/shop/deployments").await;
        let building = deployments.iter().find(|d| d.id == "rev_demoshop4").unwrap();
        assert_eq!(building.status, DeploymentStatus::Building);
        began.insert(building.created_at);
        let path = format!("/v1/projects/shop/deployments/rev_demoshop4/logs?after={next}");
        let log: LogView = read(&app, &path).await;
        assert!(!log.lines.is_empty(), "nothing new half a minute later");
        seen.extend(log.lines.iter().map(|line| (line.seq, line.at)));
        next = log.next;
        clock.advance(Duration::from_secs(30));
    }
    assert!(began.len() >= 2, "it never started over: {began:?}");
    assert!(seen.is_sorted_by(|one, then| one.0 < then.0 && one.1 < then.1), "a line came twice: {seen:?}");
}

#[tokio::test]
async fn reads_as_much_of_a_build_log_as_it_is_asked_for() {
    let (app, _) = demo_at(NOW);
    for log in ["shop/deployments/rev_demoshop4/logs", "blog/deployments/rev_demoblog2/logs"] {
        let path = format!("/v1/projects/{log}");
        let all: LogView = read(&app, &path).await;
        let newest: LogView = read(&app, &format!("{path}?lines=2")).await;
        assert_eq!(newest.lines, all.lines[all.lines.len() - 2..]);
        let (first, after) = (all.lines[0].seq, &all.lines[1..4]);
        let following: LogView = read(&app, &format!("{path}?after={first}&lines=3")).await;
        assert_eq!((&following.lines[..], following.next), (after, after[2].seq));
        let ended: LogView = read(&app, &format!("{path}?after={}", all.next)).await;
        assert_eq!((ended.lines.len(), ended.next), (0, all.next));
    }
}

/// Asked of the operator's own team, which has a `shop` too, each mistake is answered the same.
#[tokio::test]
async fn refuses_a_mistake_in_the_words_a_real_team_gets() {
    let (app, _) = demo_at(NOW);
    let bearer = format!("Bearer {TOKEN}");
    let made = json!({"name": "shop", "repo": "acme/shop"});
    let (status, _) = crate::http::tests::authed(&app, Method::POST, "/v1/projects", Some(made)).await;
    assert_eq!(status, StatusCode::CREATED);
    let missing = "no deployment rev_demoblog2 in this project";
    for (path, status, said) in [
        ("nope", 404, "nope"),
        ("No%20pe+", 404, "No pe+"),
        ("nope/deployments", 404, "nope"),
        ("nope/deployments/rev_demoshop4/logs", 404, "nope"),
        ("shop/deployments/rev_demoblog2/logs", 404, missing),
        ("shop/deployments/Not%20one/logs", 404, "no deployment Not one in this project"),
        ("shop?lines=2", 400, "projects.get does not take `lines`"),
        ("shop/deployments/rev_demoblog2/logs?tail=2", 400, "deployments.logs does not take `tail`"),
        ("shop/deployments/rev_demoblog2/logs?after=first", 400, "after"),
        ("shop/deployments/rev_demoblog2/logs?lines=-1", 400, "lines"),
    ] {
        let path = format!("/v1/projects/{path}");
        let demo = ask(&app, "203.0.113.1", Method::GET, &path, &[COOKIE]).await;
        let real = ask(&app, "203.0.113.1", Method::GET, &path, &[("authorization", &bearer)]).await;
        assert_eq!((demo.status.as_u16(), demo.text.contains(said)), (status, true), "{path}: {}", demo.text);
        assert_eq!((demo.status, demo.text), (real.status, real.text), "{path}");
    }
}
