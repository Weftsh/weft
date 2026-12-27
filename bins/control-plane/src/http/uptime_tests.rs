//! `uptime.get` and the loop that checks every production once a minute (decision 0055), with a probe that
//! answers as each test says.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use weft_adapter_fakes::{ManualClock, RecordingAnalytics};
use weft_domain::{Found, TeamId};
use weft_ports::UptimeProbe;

use super::super::router;
use super::team_tests::member_of;
use super::tests::{authed, call, state};
use crate::state::{AppState, InMemory};
use crate::uptime::{PRODUCTION_DOWN, PRODUCTION_UP, check_every_production};

/// 14:00 on 3 December 2026 and a second, in milliseconds.
const TWO: u64 = 29_413_440 * 60_000 + 1_000;

/// Answers each check with the next status it was given, and keeps what it was asked.
#[derive(Debug, Default)]
struct Scripted {
    answers: Mutex<VecDeque<u16>>,
    asked: Mutex<Vec<String>>,
}

impl UptimeProbe for Scripted {
    async fn check(&self, url: &str) -> Found {
        self.asked.lock().unwrap().push(url.to_owned());
        let status = self.answers.lock().unwrap().pop_front().expect("a check nobody scripted");
        Found::Answered { status, took_ms: 7 }
    }
}

struct Plane {
    state: AppState<InMemory>,
    app: Router,
    clock: Arc<ManualClock>,
    probe: Arc<Scripted>,
    analytics: RecordingAnalytics,
}

impl Plane {
    async fn check(&self, statuses: &[u16]) {
        self.probe.answers.lock().unwrap().extend(statuses);
        check_every_production(&self.state, &self.probe).await;
    }

    async fn uptime(&self, project: &str) -> Value {
        let (status, view) =
            authed(&self.app, Method::GET, &format!("/v1/projects/{project}/uptime"), None).await;
        assert_eq!(status, StatusCode::OK, "{view}");
        view
    }

    /// The activity log's entries from uptime checks, oldest first.
    async fn told(&self) -> Vec<String> {
        let (_, entries) = authed(&self.app, Method::GET, "/v1/activity", None).await;
        let entries = entries.as_array().unwrap().iter().filter(|e| e["by"] == "weft").rev();
        entries.map(|e| e["what"].as_str().unwrap().to_owned()).collect()
    }

    async fn events(&self) -> Vec<(String, Option<String>)> {
        for _ in 0..50 {
            tokio::task::yield_now().await;
        }
        let events = self.analytics.captured().into_iter();
        events
            .map(|e| (e.event, e.properties.get("reason").map(|reason| reason.as_str().to_owned())))
            .collect()
    }
}

/// A control plane at `TWO` with `shop`, whose production went live if `live`.
async fn plane(live: bool) -> Plane {
    let analytics = RecordingAnalytics::default();
    let mut state = state().with_analytics(analytics.clone());
    let clock = Arc::new(ManualClock::at(TWO));
    state.clock = clock.clone();
    let app = router(state.clone());
    authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "shop", "repo": "acme/shop"}))).await;
    if live {
        let (_, started) = authed(&app, Method::POST, "/v1/projects/shop/deployments", None).await;
        let project = state.projects().get(&TeamId::first(), "shop").await.unwrap();
        let id = weft_domain::RevisionId::parse(started["id"].as_str().unwrap()).unwrap();
        let deployments = state.deployments();
        deployments
            .finish(&project.id, &id, weft_domain::BuildEnd::Ready, Vec::new(), None, None)
            .await
            .unwrap();
    }
    Plane { state, app, clock, probe: Arc::default(), analytics }
}

#[tokio::test]
async fn checks_nothing_for_a_project_with_no_production() {
    let plane = plane(false).await;
    plane.check(&[]).await;
    assert!(plane.probe.asked.lock().unwrap().is_empty());
    let view = plane.uptime("shop").await;
    assert_eq!(view, json!({"answered": 0, "checked": 0, "checks": [], "outages": []}));
}

#[tokio::test]
async fn checks_production_once_a_minute_however_often_the_loop_runs() {
    let plane = plane(true).await;
    plane.check(&[200]).await;
    plane.check(&[]).await;
    assert_eq!(*plane.probe.asked.lock().unwrap(), ["https://shop-1757ems0.weft.test/"]);
    let view = plane.uptime("shop").await;
    assert_eq!((view["status"].as_str(), view["since"].as_u64()), (Some("up"), Some(TWO)), "{view}");
    assert_eq!((view["answered"].as_u64(), view["checked"].as_u64()), (Some(1), Some(1)));
    assert_eq!(view["checks"], json!([{"at": TWO, "up": true, "status": 200, "took_ms": 7}]));
}

#[tokio::test]
async fn tells_the_team_once_when_production_goes_down_and_once_when_it_comes_back() {
    let plane = plane(true).await;
    for status in [200, 502, 502, 502, 200] {
        plane.check(&[status]).await;
        plane.clock.advance(Duration::from_secs(60));
    }
    assert_eq!(
        plane.told().await,
        [
            "shop's production is down [prj_1]: 502 from https://shop-1757ems0.weft.test/",
            "shop's production is back up [prj_1] after 3 minutes"
        ]
    );
    let events = plane.events().await;
    let ours: Vec<_> = events.iter().filter(|(e, _)| e == PRODUCTION_DOWN || e == PRODUCTION_UP).collect();
    assert_eq!(
        ours,
        [&(PRODUCTION_DOWN.to_owned(), Some("502".to_owned())), &(PRODUCTION_UP.to_owned(), None)]
    );
    let view = plane.uptime("shop").await;
    let minute = 60_000;
    assert_eq!(view["status"], "up");
    assert_eq!(view["since"].as_u64(), Some(TWO + 4 * minute));
    assert_eq!(
        view["outages"],
        json!([{"started": TWO + minute, "ended": TWO + 4 * minute, "reason": "502"}])
    );
    assert_eq!((view["answered"].as_u64(), view["checked"].as_u64()), (Some(2), Some(5)));
}

#[tokio::test]
async fn shows_the_last_hours_checks_and_counts_the_whole_day() {
    let plane = plane(true).await;
    plane.check(&[200]).await;
    for _ in 1..90 {
        plane.clock.advance(Duration::from_secs(60));
        plane.check(&[200]).await;
    }
    let view = plane.uptime("shop").await;
    assert_eq!((view["answered"].as_u64(), view["checked"].as_u64()), (Some(90), Some(90)));
    assert_eq!(view["checks"].as_array().unwrap().len(), 60, "the checks of the last hour");
}

#[tokio::test]
async fn reads_no_uptime_of_another_teams_project() {
    let plane = plane(true).await;
    let ours = member_of(&plane.state, TeamId::first().as_str(), "octocat").await;
    let theirs = member_of(&plane.state, "team_other", "hubot").await;
    let blog = json!({"name": "blog", "repo": "other/blog"});
    let (status, made) = call(&plane.app, Method::POST, "/v1/projects", Some(blog), Some(&theirs)).await;
    assert_eq!(status, StatusCode::CREATED, "{made}");
    let path = "/v1/projects/blog/uptime";
    assert_eq!(call(&plane.app, Method::GET, path, None, Some(&theirs)).await.0, StatusCode::OK);
    let (status, answer) = call(&plane.app, Method::GET, path, None, Some(&ours)).await;
    assert_eq!((status, answer["code"].as_str()), (StatusCode::NOT_FOUND, Some("not_found")));
}
