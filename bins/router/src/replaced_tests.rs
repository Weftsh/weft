//! `MatchAgain` in `specs/tla/Replicas.tla`: an app that moved here, or whose server restarted, has yet to start when its
//! next deploy goes live.

use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::extract::Request;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::any;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use weft_domain::{BuildOutput, ConfigKind, DeploySpec, OutputRoute, RouteEntry, Service, ServiceKind};
use weft_testkit::TempDir;
use weft_testkit::time_that_ran::Limit;

use crate::calls::Caller;
use crate::waits::OUTLASTS_A_HALT;
use crate::{RouterState, router};

const HOST: &str = "shop.example.com";

/// Who waits: a visitor of a public project, or an app calling a private one in its network, which no visitor matches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Waits {
    Visitor,
    AppsCall,
}

const EACH: [Waits; 2] = [Waits::Visitor, Waits::AppsCall];

/// The app of `rev_2`: it says what it was asked, and lets everything past as its middleware.
async fn app() -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let app = axum::Router::new().fallback(any(|request: Request| async move {
        if request.headers().get("x-weft-function").is_some_and(|name| name == "_middleware") {
            return ([("x-middleware-next", "1")], "").into_response();
        }
        let (asked, cookie) = (request.uri().clone(), request.headers().contains_key("cookie"));
        let body = request.into_body().collect().await.unwrap().to_bytes();
        format!("rev_2 | {asked} | {cookie} | {}", String::from_utf8_lossy(&body)).into_response()
    }));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    address
}

/// What every request passes first when the build has middleware, and where it goes then.
fn middleware() -> BuildOutput {
    let first = RouteEntry {
        src: "/.*".to_owned(),
        middleware: Some("_middleware".to_owned()),
        continue_after: true,
        ..RouteEntry::default()
    };
    let rest = RouteEntry { src: "/.*".to_owned(), dest: Some("/fn".to_owned()), ..RouteEntry::default() };
    BuildOutput {
        routes: vec![OutputRoute::Route(first), OutputRoute::Route(rest)],
        functions: vec!["fn".to_owned()],
        ..BuildOutput::default()
    }
}

fn built(dir: &TempDir, revision: &str, output: Option<BuildOutput>) {
    let builds = dir.path().join("builds/prj_1");
    std::fs::create_dir_all(builds.join(revision)).unwrap();
    let mut spec = DeploySpec::empty(ConfigKind::Procfile);
    let command = "python3 server.py".to_owned();
    spec.services.push(Service { name: "web".to_owned(), command, kind: ServiceKind::Web });
    spec.output = output;
    std::fs::write(builds.join(format!("{revision}.deploy.json")), serde_json::to_vec(&spec).unwrap())
        .unwrap();
}

fn serves(dir: &TempDir, who: Waits, revision: &str, moving: &Value) {
    let route = json!({"host": HOST, "project": "prj_1", "revision": revision, "environment": "production",
                       "moving": moving});
    let (public, private) = if who == Waits::Visitor { (vec![route], vec![]) } else { (vec![], vec![route]) };
    let app = |project: &str, name: &str, revision: &str, host: &str| {
        json!({"project": project, "name": name, "revision": revision, "environment": "production",
               "server": "srv_a", "host": host})
    };
    let calls = json!({
        "team": "team_acme",
        "projects": [{"id": "prj_1", "name": "shop"}, {"id": "prj_web", "name": "web"}],
        "networks": [{"name": "shop", "projects": ["prj_1", "prj_web"], "previews_reach_production": false}],
        "apps": [app("prj_1", "shop", revision, HOST), app("prj_web", "web", "rev_web", "web.example.com")]
    });
    let table = json!({"routes": public, "private": private, "forwarders": [], "calls": calls}).to_string();
    crate::whole::write(&dir.path().join("routes.json"), table.as_bytes()).unwrap();
}

/// What a request of `who` gets that waits here for `rev_1`, just moved here, when `rev_2` goes live before that has
/// started.
async fn answered(who: Waits, output: Option<BuildOutput>, mut request: Request) -> (StatusCode, String) {
    if who == Waits::AppsCall {
        request.headers_mut().insert("host", "shop.internal".parse().unwrap());
        request.extensions_mut().insert(Caller { revision: "rev_web".to_owned(), from: None });
    }
    let dir = TempDir::new("router-replaced");
    built(&dir, "rev_1", output.clone());
    built(&dir, "rev_2", output);
    serves(&dir, who, "rev_1", &json!({"part": "arrived", "id": "mov_1"}));
    let state = RouterState::new(dir.path()).with_wake_waits(OUTLASTS_A_HALT, OUTLASTS_A_HALT);
    let state = Arc::new(state);
    let waits = tokio::spawn(router(Arc::clone(&state)).oneshot(request));
    tokio::time::sleep(Duration::from_millis(300)).await;
    if waits.is_finished() {
        let early = waits.await.unwrap().unwrap();
        panic!(
            "it did not wait for rev_1 to start: {:?}",
            early.into_body().collect().await.unwrap().to_bytes()
        );
    }
    let upstreams = json!({"upstreams": {"prj_1/rev_2": app().await}, "generation": 1}).to_string();
    crate::whole::write(&dir.path().join("upstreams.json"), upstreams.as_bytes()).unwrap();
    serves(&dir, who, "rev_2", &Value::Null);
    let answer = Limit::of(Duration::from_secs(3)).wait_for(waits).await.expect("held on").unwrap().unwrap();
    let status = answer.status();
    let body = answer.into_body().collect().await.unwrap().to_bytes();
    (status, String::from_utf8_lossy(&body).into_owned())
}

fn asks(method: &str, body: &'static str) -> Request {
    let request = Request::builder().method(method).uri("/cart?a=1").header("host", HOST);
    request.header("cookie", "theme=dark").body(Body::from(body)).unwrap()
}

#[tokio::test]
async fn a_request_that_waits_for_a_revision_a_deploy_replaces_is_answered_by_the_next() {
    for who in EACH {
        let got = answered(who, None, asks("GET", "")).await;
        assert_eq!(got, (StatusCode::OK, "rev_2 | /cart?a=1 | true | ".to_owned()), "{who:?}");
    }
}

#[tokio::test]
async fn its_body_goes_with_it_whole() {
    for who in EACH {
        let got = answered(who, None, asks("POST", "two shirts")).await;
        assert_eq!(got, (StatusCode::OK, "rev_2 | /cart?a=1 | true | two shirts".to_owned()), "{who:?}");
    }
}

/// The middleware is asked first, in a request of the router's own with no body: the visitor's still goes whole.
#[tokio::test]
async fn so_is_one_whose_middleware_waits() {
    for who in EACH {
        let got = answered(who, Some(middleware()), asks("POST", "two shirts")).await;
        assert_eq!(got.0, StatusCode::OK, "{who:?}: {got:?}");
        assert!(got.1.ends_with("| two shirts"), "{who:?}: {got:?}");
    }
}
