//! A project's full metrics (decision 0099), asked for the way its owner would and the ways anyone else might.

use std::sync::Arc;

use axum::extract::Request;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use serde_json::json;
use tower::ServiceExt;
use weft_adapter_crypto::Ed25519Signer;
use weft_adapter_fakes::ManualClock;
use weft_contracts::{FullMetrics, Kept, RouterGrant};
use weft_domain::Timestamp;
use weft_ports::{Clock, Signer};
use weft_testkit::TempDir;

use crate::meter::Asked;
use crate::{RouterState, router};

const MINUTE: u64 = 60_000;
const NOW: u64 = 29_413_440 * MINUTE + 30_000;

/// `prj_shop` routed on its production host, and `prj_blog` on its own.
fn data(signer: &Ed25519Signer) -> TempDir {
    let dir = TempDir::new("router-full-metrics");
    let routes = json!({
        "routes": [
            {"host": "shop.weft.test", "project": "prj_shop", "revision": "rev_1", "environment": "production"},
            {"host": "blog.weft.test", "project": "prj_blog", "revision": "rev_1", "environment": "production"}
        ],
        "key": signer.public_key()
    });
    std::fs::write(dir.path().join("routes.json"), routes.to_string()).unwrap();
    dir
}

fn grant(signer: &Ed25519Signer, kept: Kept, project: &str, host: &str, issued_at: u64) -> String {
    RouterGrant::new(kept, project, host, Timestamp::from_millis(issued_at)).encode(|json| signer.sign(json))
}

/// The router's state over `dir` at `NOW`, having answered `shop` three times two days ago (kept on disk since) and
/// twice this minute (not kept yet), and `blog` once.
fn state(dir: &TempDir) -> Arc<RouterState> {
    let clock = Arc::new(ManualClock::at(NOW - 2 * 24 * 60 * MINUTE));
    let state = Arc::new(RouterState::new(dir.path()).with_clock(Arc::clone(&clock)));
    for path in ["/orders/1", "/orders/2", "/"] {
        state.meter.answered("prj_shop/rev_1", &Asked::of("GET", path), clock.now().as_millis(), 200, 1_000);
    }
    clock.advance(std::time::Duration::from_secs(2 * 24 * 3_600));
    state.report_load(NOW).unwrap();
    for micros in [40_000, 2_000] {
        state.meter.answered("prj_shop/rev_1", &Asked::of("POST", "/orders/9"), NOW, 500, micros);
    }
    state.meter.answered("prj_blog/rev_1", &Asked::of("GET", "/"), NOW, 200, 1);
    state
}

async fn ask(state: &Arc<RouterState>, method: Method, host: &str, query: &str) -> Response {
    let request =
        Request::builder().method(method).uri(format!("/.weft/metrics?{query}")).header("host", host);
    router(Arc::clone(state)).oneshot(request.body(axum::body::Body::empty()).unwrap()).await.unwrap()
}

async fn read(response: Response) -> FullMetrics {
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

#[tokio::test]
async fn answers_what_it_kept_and_what_it_holds_to_a_grant_for_this_host_for_any_page_to_read() {
    let signer = Ed25519Signer::ephemeral();
    let dir = data(&signer);
    let state = state(&dir);
    let query =
        format!("grant={}&minutes=4320", grant(&signer, Kept::Metrics, "prj_shop", "shop.weft.test", NOW));
    let response = ask(&state, Method::GET, "Shop.Weft.Test", &query).await;
    assert_eq!(response.status(), StatusCode::OK);
    let headers = response.headers();
    assert_eq!(headers["content-type"], "application/json");
    assert_eq!(headers["cache-control"], "no-store");
    assert_eq!(headers["access-control-allow-origin"], "*");
    assert_eq!(headers["referrer-policy"], "no-referrer");
    let full = read(response).await;
    assert_eq!((full.to - full.from, full.step), (4_320 * MINUTE, 15 * MINUTE));
    let all = full.totals();
    assert_eq!((all.requests, all.ok, all.server_errors), (5, 3, 2), "two days ago and now, never blog's");
    let routes: Vec<(&str, u64)> =
        full.routes.iter().map(|r| (r.route.as_str(), r.totals.requests)).collect();
    assert_eq!(routes, [("/orders/:id", 4), ("/", 1)]);
    let slowest: Vec<(&str, &str, u16, u64)> =
        full.slowest.iter().map(|r| (r.method.as_str(), r.path.as_str(), r.status, r.micros)).collect();
    assert_eq!(slowest[0], ("POST", "/orders/9", 500, 40_000));
}

#[tokio::test]
async fn answers_a_day_unless_asked_and_never_more_than_two_weeks() {
    let signer = Ed25519Signer::ephemeral();
    let dir = data(&signer);
    let state = state(&dir);
    let token = grant(&signer, Kept::Metrics, "prj_shop", "shop.weft.test", NOW);
    let day = read(ask(&state, Method::GET, "shop.weft.test", &format!("grant={token}")).await).await;
    assert_eq!((day.to - day.from, day.totals().requests), (1_440 * MINUTE, 2), "two days ago is past a day");
    let most =
        read(ask(&state, Method::GET, "shop.weft.test", &format!("grant={token}&minutes=99999999")).await)
            .await;
    assert_eq!(most.to - most.from, 20_160 * MINUTE);
}

#[tokio::test]
async fn opens_nothing_with_a_log_grant_another_hosts_or_projects_grant_or_one_run_out() {
    let signer = Ed25519Signer::ephemeral();
    let dir = data(&signer);
    let state = state(&dir);
    for (host, token) in [
        ("shop.weft.test", grant(&signer, Kept::Logs, "prj_shop", "shop.weft.test", NOW)),
        ("blog.weft.test", grant(&signer, Kept::Metrics, "prj_shop", "shop.weft.test", NOW)),
        ("blog.weft.test", grant(&signer, Kept::Metrics, "prj_shop", "blog.weft.test", NOW)),
        ("shop.weft.test", grant(&signer, Kept::Metrics, "prj_shop", "shop.weft.test", NOW - 5 * MINUTE)),
        (
            "shop.weft.test",
            grant(&Ed25519Signer::ephemeral(), Kept::Metrics, "prj_shop", "shop.weft.test", NOW),
        ),
        ("shop.weft.test", String::new()),
    ] {
        let response = ask(&state, Method::GET, host, &format!("grant={token}")).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{host}");
    }
    let token = grant(&signer, Kept::Metrics, "prj_shop", "shop.weft.test", NOW);
    let posted = ask(&state, Method::POST, "shop.weft.test", &format!("grant={token}")).await;
    assert_eq!(posted.status(), StatusCode::METHOD_NOT_ALLOWED);
}

#[tokio::test]
async fn is_not_counted_as_a_request_of_the_apps() {
    let signer = Ed25519Signer::ephemeral();
    let dir = data(&signer);
    let state = state(&dir);
    let token = grant(&signer, Kept::Metrics, "prj_shop", "shop.weft.test", NOW);
    ask(&state, Method::GET, "shop.weft.test", &format!("grant={token}")).await;
    let shop = weft_domain::ProjectId::parse("prj_shop").unwrap();
    let this_minute = state.meter.read_kept(state.data_dir(), &shop, NOW - MINUTE);
    let now: u64 = this_minute.iter().map(|m| m.all.totals.requests).sum();
    assert_eq!(now, 2);
}
