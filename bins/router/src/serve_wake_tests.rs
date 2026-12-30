//! Freezing idle apps and waking them (decision 0017), against an agent in memory that does what the real
//! one does to `upstreams.json`.

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::Body;
use axum::extract::Request;
use axum::http::StatusCode;
use axum::response::Response;
use http_body_util::BodyExt;
use serde_json::json;
use tokio::sync::Notify;
use tower::ServiceExt;
use weft_adapter_fakes::ManualClock;
use weft_contracts::{AgentAnswer, AgentCommand};
use weft_testkit::TempDir;
use weft_testkit::time_that_ran::Limit;

use crate::lifecycle::AgentLink;
use crate::waits::OUTLASTS_A_HALT;
use crate::{RouterState, router};

/// The agent beside the router: says what is frozen, and on a wake writes where the app listens.
#[derive(Clone)]
struct Agent {
    data: PathBuf,
    upstream: String,
    frozen: Vec<String>,
    said: Arc<Mutex<Vec<String>>>,
    /// Tells it the app it wakes is up; without one, the app is up at once.
    up: Option<Arc<Notify>>,
    wake_fails: bool,
    /// It restarted: no router has said hello to it since, so it does nothing a router asks until one does.
    unheard: Arc<Mutex<bool>>,
}

impl Agent {
    fn upstreams(&self, apps: &[&str]) {
        let upstreams: serde_json::Map<String, serde_json::Value> =
            apps.iter().map(|app| ((*app).to_owned(), json!(self.upstream))).collect();
        let text = json!({ "upstreams": upstreams }).to_string();
        std::fs::write(self.data.join("upstreams.json"), text).unwrap();
    }

    fn said(&self) -> Vec<String> {
        self.said.lock().unwrap().clone()
    }

    /// From now on an app it wakes is up only once the test says so, by the signal this gives.
    fn wakes_when_told(&mut self) -> Arc<Notify> {
        Arc::clone(self.up.insert(Arc::default()))
    }

    /// Restarts, as an upgrade does: the apps keep running, and it has heard no hello.
    fn restart(&self) {
        *self.unheard.lock().unwrap() = true;
    }
}

impl AgentLink for Agent {
    fn send(
        &self,
        command: AgentCommand,
    ) -> Pin<Box<dyn Future<Output = Result<AgentAnswer, String>> + Send + '_>> {
        Box::pin(async move {
            let line = match &command {
                AgentCommand::Hello { .. } => "hello".to_owned(),
                AgentCommand::Freeze { app, .. } => format!("freeze {app}"),
                AgentCommand::Wake { app, .. } => format!("wake {app}"),
                AgentCommand::Publish { name, .. } => format!("publish {name}"),
                AgentCommand::TakeBack { name, .. } => format!("take back {name}"),
            };
            self.said.lock().unwrap().push(line);
            let unheard = std::mem::replace(&mut *self.unheard.lock().unwrap(), false);
            match command {
                AgentCommand::Hello { .. } => Ok(AgentAnswer::Hello { frozen: self.frozen.clone() }),
                _ if unheard => {
                    *self.unheard.lock().unwrap() = true;
                    Ok(AgentAnswer::Unheard)
                }
                AgentCommand::Freeze { .. } => {
                    self.upstreams(&["prj_1/rev_0"]);
                    Ok(AgentAnswer::Done)
                }
                AgentCommand::Publish { .. } | AgentCommand::TakeBack { .. } => Ok(AgentAnswer::Done),
                AgentCommand::Wake { .. } => {
                    if let Some(up) = &self.up {
                        up.notified().await;
                    }
                    if self.wake_fails {
                        return Ok(AgentAnswer::Failed { reason: "the web process exited".to_owned() });
                    }
                    self.upstreams(&["prj_1/rev_0", "prj_1/rev_1"]);
                    Ok(AgentAnswer::Done)
                }
            }
        })
    }
}

async fn app() -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let app = axum::Router::new().fallback(|| async { "hello from the app" });
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    address
}

/// Two apps of one project: `rev_1` on `feature--shop.weft.test` freezes after a minute, `rev_0` on
/// `shop.weft.test` never does.
async fn server(frozen: &[&str]) -> (TempDir, Agent) {
    let dir = TempDir::new("router-wake");
    let routes = json!({"routes": [
        {"host": "feature--shop.weft.test", "project": "prj_1", "revision": "rev_1", "environment": "production",
         "freeze_after_seconds": 60},
        {"host": "shop.weft.test", "project": "prj_1", "revision": "rev_0", "environment": "production"}
    ]});
    std::fs::write(dir.path().join("routes.json"), routes.to_string()).unwrap();
    let spec = json!({
        "source": "Procfile", "build": {"output_directory": null, "env": {}},
        "services": [{"name": "web", "command": "node server.js", "kind": "Web"}],
        "redirects": [], "rewrites": [], "headers": [],
        "url_style": {"clean_urls": false, "trailing_slash": null},
        "crons": [], "functions": [], "images": null,
        "branches": {"ignore_command": null, "deployments_enabled": true, "per_branch": {}},
        "warnings": []
    });
    for revision in ["rev_0", "rev_1"] {
        std::fs::create_dir_all(dir.path().join("builds/prj_1").join(revision)).unwrap();
        std::fs::write(dir.path().join(format!("builds/prj_1/{revision}.deploy.json")), spec.to_string())
            .unwrap();
    }
    let agent = Agent {
        data: dir.path().to_path_buf(),
        upstream: app().await,
        frozen: frozen.iter().map(|app| (*app).to_owned()).collect(),
        said: Arc::default(),
        up: None,
        wake_fails: false,
        unheard: Arc::default(),
    };
    let running: Vec<&str> =
        ["prj_1/rev_0", "prj_1/rev_1"].into_iter().filter(|app| !frozen.contains(app)).collect();
    agent.upstreams(&running);
    (dir, agent)
}

fn state(dir: &TempDir, agent: &Agent, clock: &Arc<ManualClock>) -> Arc<RouterState> {
    Arc::new(
        RouterState::new(dir.path())
            .with_clock(Arc::clone(clock))
            .with_agent(agent.clone())
            .with_wake_waits(Duration::from_millis(100), OUTLASTS_A_HALT),
    )
}

fn get(host: &str, browser: bool) -> Request {
    let accept = if browser { "text/html" } else { "*/*" };
    Request::builder().uri("/").header("host", host).header("accept", accept).body(Body::empty()).unwrap()
}

async fn text(response: Response) -> (StatusCode, String) {
    let status = response.status();
    let body = response.into_body().collect().await.unwrap().to_bytes();
    (status, String::from_utf8_lossy(&body).into_owned())
}

#[tokio::test]
async fn holds_a_request_for_a_frozen_app_until_the_agent_has_woken_it() {
    let (dir, agent) = server(&["prj_1/rev_1"]).await;
    let state = state(&dir, &agent, &Arc::new(ManualClock::at(0)));
    state.say_hello().await;
    let answer = router(Arc::clone(&state)).oneshot(get("feature--shop.weft.test", false)).await.unwrap();
    assert_eq!(text(answer).await, (StatusCode::OK, "hello from the app".to_owned()));
    assert_eq!(agent.said(), ["hello", "wake prj_1/rev_1"]);
}

#[tokio::test]
async fn freezes_an_app_idle_past_its_limit_and_never_one_without_a_limit() {
    let (dir, agent) = server(&[]).await;
    let clock = Arc::new(ManualClock::at(0));
    let state = state(&dir, &agent, &clock);
    state.say_hello().await;
    state.freeze_idle_apps().await;
    clock.advance(Duration::from_secs(59));
    state.freeze_idle_apps().await;
    assert_eq!(agent.said(), ["hello"], "frozen before its minute was up");
    clock.advance(Duration::from_secs(1));
    state.freeze_idle_apps().await;
    clock.advance(Duration::from_secs(3600));
    state.freeze_idle_apps().await;
    assert_eq!(agent.said(), ["hello", "freeze prj_1/rev_1"]);
    // The next request wakes it.
    let answer = router(Arc::clone(&state)).oneshot(get("feature--shop.weft.test", false)).await.unwrap();
    assert_eq!(text(answer).await.0, StatusCode::OK);
    assert_eq!(agent.said(), ["hello", "freeze prj_1/rev_1", "wake prj_1/rev_1"]);
}

#[tokio::test]
async fn says_hello_again_to_an_agent_that_restarted_and_then_its_freeze_and_wake_are_done() {
    let (dir, agent) = server(&[]).await;
    let clock = Arc::new(ManualClock::at(0));
    let state = state(&dir, &agent, &clock);
    state.say_hello().await;
    state.freeze_idle_apps().await;
    agent.restart();
    clock.advance(Duration::from_secs(60));
    state.freeze_idle_apps().await;
    assert_eq!(agent.said(), ["hello", "freeze prj_1/rev_1", "hello", "freeze prj_1/rev_1"]);
    // Frozen at the agent, so its check finds it asleep; and a visitor wakes it through an agent restarted again.
    agent.restart();
    let answer = router(Arc::clone(&state)).oneshot(get("feature--shop.weft.test", false)).await.unwrap();
    assert_eq!(text(answer).await, (StatusCode::OK, "hello from the app".to_owned()));
    assert_eq!(agent.said()[4..], ["wake prj_1/rev_1", "hello", "wake prj_1/rev_1"]);
}

#[tokio::test]
async fn never_freezes_an_app_whose_answer_is_still_going_back() {
    let (dir, agent) = server(&[]).await;
    let clock = Arc::new(ManualClock::at(0));
    let state = state(&dir, &agent, &clock);
    state.say_hello().await;
    let answer = router(Arc::clone(&state)).oneshot(get("feature--shop.weft.test", false)).await.unwrap();
    clock.advance(Duration::from_secs(120));
    state.freeze_idle_apps().await;
    assert_eq!(agent.said(), ["hello"], "frozen while its answer was being sent");
    drop(answer);
    clock.advance(Duration::from_secs(60));
    state.freeze_idle_apps().await;
    assert_eq!(agent.said(), ["hello", "freeze prj_1/rev_1"]);
}

/// Hyper drops a request where it waits once its visitor has gone (a tab closed while the app wakes): counted as held
/// from then on, it would keep the app awake for as long as the router runs.
#[tokio::test]
async fn freezes_an_app_again_after_a_visitor_left_while_it_was_waking() {
    let (dir, mut agent) = server(&["prj_1/rev_1"]).await;
    let up = agent.wakes_when_told();
    let clock = Arc::new(ManualClock::at(0));
    let state = state(&dir, &agent, &clock);
    state.say_hello().await;
    let ask = || router(Arc::clone(&state)).oneshot(get("feature--shop.weft.test", false));
    // ast-grep-ignore: test-limit-counts-a-halt -- the moment after which a visitor leaves, no limit.
    let leaves = || tokio::time::timeout(Duration::from_millis(5), ask());
    assert!(leaves().await.is_err(), "it left before the app was up");
    // One that stays is served all the same, and one that leaves beside it takes nothing of its with it.
    let leaves_and_then_it_is_up = async {
        let gone = leaves().await;
        up.notify_one();
        gone
    };
    let (gone, stayed) = tokio::join!(leaves_and_then_it_is_up, ask());
    assert!(gone.is_err());
    assert_eq!(text(stayed.unwrap()).await, (StatusCode::OK, "hello from the app".to_owned()));
    clock.advance(Duration::from_secs(60));
    state.freeze_idle_apps().await;
    assert_eq!(agent.said(), ["hello", "wake prj_1/rev_1", "freeze prj_1/rev_1"]);
}

#[tokio::test]
async fn shows_a_browser_the_waking_page_while_the_app_starts() {
    let (dir, mut agent) = server(&["prj_1/rev_1"]).await;
    let up = agent.wakes_when_told();
    let state = state(&dir, &agent, &Arc::new(ManualClock::at(0)));
    state.say_hello().await;
    let page = router(Arc::clone(&state)).oneshot(get("feature--shop.weft.test", true)).await.unwrap();
    assert_eq!(page.headers()["retry-after"], "2");
    let policy = page.headers()["content-security-policy"].to_str().unwrap().to_owned();
    let (status, body) = text(page).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert!(
        body.contains("Waking feature--shop.weft.test") && body.contains("http-equiv=\"refresh\""),
        "{body}"
    );
    // The page is Weft's: it runs nothing, applies only its own style, and no site frames it (decision 0120).
    let style = body.split("<style>").nth(1).and_then(|rest| rest.split("</style>").next()).unwrap();
    let hash = weft_adapter_crypto::csp_hash(style);
    assert_eq!(
        policy,
        format!(
            "default-src 'none'; style-src '{hash}'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'"
        )
    );
    // The wake goes on without the browser; its reload finds the app, and nothing woke it twice.
    let again = router(Arc::clone(&state)).oneshot(get("feature--shop.weft.test", true)).await.unwrap();
    assert_eq!(text(again).await.0, StatusCode::SERVICE_UNAVAILABLE, "still starting");
    up.notify_one();
    let waited = router(Arc::clone(&state)).oneshot(get("feature--shop.weft.test", false)).await.unwrap();
    assert_eq!(text(waited).await.0, StatusCode::OK, "one that shows no page waits for it");
    let later = router(Arc::clone(&state)).oneshot(get("feature--shop.weft.test", true)).await.unwrap();
    assert_eq!(text(later).await, (StatusCode::OK, "hello from the app".to_owned()));
    assert_eq!(agent.said(), ["hello", "wake prj_1/rev_1"]);
}

#[tokio::test]
async fn answers_a_retryable_error_when_the_app_cannot_be_started() {
    let (dir, mut agent) = server(&["prj_1/rev_1"]).await;
    agent.wake_fails = true;
    let state = state(&dir, &agent, &Arc::new(ManualClock::at(0)));
    state.say_hello().await;
    let answer = router(Arc::clone(&state)).oneshot(get("feature--shop.weft.test", false)).await.unwrap();
    assert!(answer.headers().contains_key("retry-after"));
    let (status, body) = text(answer).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert!(body.contains("could not be started") && !body.contains("exited"), "{body}");
}

#[tokio::test]
async fn opens_nothing_until_the_agent_has_said_what_is_frozen() {
    let (dir, agent) = server(&["prj_1/rev_1"]).await;
    let state = state(&dir, &agent, &Arc::new(ManualClock::at(0)));
    let waiting = tokio::spawn(router(Arc::clone(&state)).oneshot(get("feature--shop.weft.test", false)));
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(!waiting.is_finished(), "served before the hello");
    state.say_hello().await;
    let answer = Limit::of(Duration::from_secs(5)).wait_for(waiting).await.expect("served").unwrap().unwrap();
    assert_eq!(text(answer).await.0, StatusCode::OK);
    assert_eq!(agent.said(), ["hello", "wake prj_1/rev_1"], "it would have reached a stopped app");
}

fn check(host: &str) -> Request {
    let agent = weft_domain::UPTIME_USER_AGENT;
    Request::builder().uri("/").header("host", host).header("user-agent", agent).body(Body::empty()).unwrap()
}

/// Decision 0055: a visitor would wake it, so the check counts it as up, and leaves it asleep.
#[tokio::test]
async fn answers_an_uptime_check_of_a_frozen_app_itself_without_waking_it() {
    let (dir, agent) = server(&["prj_1/rev_1"]).await;
    let state = state(&dir, &agent, &Arc::new(ManualClock::at(0)));
    state.say_hello().await;
    let answer = router(Arc::clone(&state)).oneshot(check("feature--shop.weft.test")).await.unwrap();
    assert_eq!(answer.headers()["x-weft-frozen"], "1");
    assert_eq!(text(answer).await.0, StatusCode::OK);
    assert_eq!(agent.said(), ["hello"], "the check woke the app");
}

/// The bug it stops: a check every minute would keep production from ever being idle for its limit.
#[tokio::test]
async fn passes_an_uptime_check_to_an_open_app_without_keeping_it_from_freezing() {
    let (dir, agent) = server(&[]).await;
    let clock = Arc::new(ManualClock::at(0));
    let state = state(&dir, &agent, &clock);
    state.say_hello().await;
    state.freeze_idle_apps().await;
    for _ in 0..2 {
        clock.advance(Duration::from_secs(30));
        let answer = router(Arc::clone(&state)).oneshot(check("feature--shop.weft.test")).await.unwrap();
        assert!(!answer.headers().contains_key("x-weft-frozen"));
        assert_eq!(text(answer).await, (StatusCode::OK, "hello from the app".to_owned()));
        state.freeze_idle_apps().await;
    }
    assert_eq!(agent.said(), ["hello", "freeze prj_1/rev_1"], "a minute with only checks is idle");
}

#[tokio::test]
async fn answers_an_uptime_check_as_not_ready_until_the_agent_has_said_what_is_frozen() {
    let (dir, agent) = server(&[]).await;
    let state = Arc::new(
        RouterState::new(dir.path())
            .with_clock(Arc::new(ManualClock::at(0)))
            .with_agent(agent.clone())
            .with_wake_waits(Duration::from_millis(100), Duration::from_millis(100)),
    );
    let answer = router(Arc::clone(&state)).oneshot(check("feature--shop.weft.test")).await.unwrap();
    assert_eq!(text(answer).await.0, StatusCode::SERVICE_UNAVAILABLE);
    assert!(agent.said().is_empty());
}

#[tokio::test]
async fn tells_the_agent_each_apps_mode_and_last_visit_in_its_load_report() {
    let (dir, agent) = server(&[]).await;
    let clock = Arc::new(ManualClock::at(1_000));
    let state = state(&dir, &agent, &clock);
    state.say_hello().await;
    state.freeze_idle_apps().await;
    clock.advance(Duration::from_secs(30));
    router(Arc::clone(&state)).oneshot(get("shop.weft.test", false)).await.unwrap();
    clock.advance(Duration::from_secs(60));
    state.freeze_idle_apps().await;
    state.report_load(91_000).unwrap();
    let load: weft_contracts::RouterLoad =
        serde_json::from_slice(&std::fs::read(dir.path().join("load.json")).unwrap()).unwrap();
    let seen: Vec<_> =
        load.apps.iter().map(|(key, app)| (key.as_str(), app.mode.as_str(), app.last_visit)).collect();
    assert_eq!(seen, [("prj_1/rev_0", "open", 31_000), ("prj_1/rev_1", "frozen", 1_000)]);
}

#[path = "serve_wake_checks_tests.rs"]
mod checks;
