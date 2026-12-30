//! What a server repeats beside its claims is in the claims' share of the connections (decision 1416): with all of it
//! taken by these calls a page is answered, none of them is refused for it, and none keeps a place while its body is on
//! its way.

use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;

use axum::body::{Body, Bytes, HttpBody};
use axum::http::{Method, Request, StatusCode, header};
use hyper::body::Frame;
use serde_json::json;
use tokio::sync::Notify;
use tokio::task::JoinSet;
use tower::ServiceExt as _;
use weft_adapter_postgres::Shares;
use weft_contracts::AGENT_ROUTES;
use weft_testkit::time_that_ran::Limit;

use super::super::session_tests::send;
use super::agents::{CLAIM, NOT_REPEATED, Route, SERVER, body};
use super::claim_places::{SOON, all_answered, claims_of, fewest, idle_teams, until, waiting_for};
use super::relay::{Client, Relay, new_database, rows};
use super::teams::{key_of, plane_sharing};
use crate::claim_places::tests::has_a_share;
use crate::http::router;
use crate::state::{AppState, Postgres};

/// Those of `routes` that are neither in a share nor excused from one.
fn in_no_share(routes: &[Route]) -> Vec<String> {
    let excused = |route: &Route| NOT_REPEATED.iter().any(|(of, _)| of == route);
    let without = routes.iter().filter(|route| !has_a_share(route.1) && !excused(route));
    without.map(|(method, path)| format!("{} {path}", method.as_str())).collect()
}

#[test]
fn every_route_of_an_agent_is_in_a_share_or_says_why_not() {
    let without = in_no_share(AGENT_ROUTES);
    assert!(without.is_empty(), "add each to REPORTS in claim_places.rs, or to NOT_REPEATED: {without:?}");
    let both: Vec<_> = NOT_REPEATED.iter().filter(|((_, path), _)| has_a_share(path)).collect();
    assert!(both.is_empty(), "in a share, and said to need none: {both:?}");
    let made_up = (weft_contracts::Method::Post, "/v1/agent/weather");
    assert_eq!(in_no_share(&[AGENT_ROUTES, &[made_up]].concat()), ["POST /v1/agent/weather"]);
}

/// Each call that `octocat`'s servers up to `servers` repeat, but for their claims: its path, and how it was answered.
async fn reports_of(
    state: &AppState<Postgres>,
    servers: usize,
) -> JoinSet<(&'static str, StatusCode, String)> {
    let mut reports = JoinSet::new();
    let repeated = |route: &&Route| has_a_share(route.1) && !route.1.ends_with("/claim");
    for &(method, path) in AGENT_ROUTES.iter().filter(repeated) {
        let said = body(state, "", path, "").await;
        for i in 0..servers {
            let server = format!("srv_octocat_{i}");
            let (app, key) = (router(state.clone()), key_of(state, &server));
            let mut said = said.clone();
            if let Some(said) = &mut said {
                said["server"] = json!(server);
            }
            reports.spawn(async move {
                let method = method.as_str().parse().unwrap();
                let sent = send(&app, method, path, &[(header::AUTHORIZATION, &key)], said).await;
                (path, sent.status, String::from_utf8_lossy(&sent.body).into_owned())
            });
        }
    }
    reports
}

async fn all_taken(reports: JoinSet<(&'static str, StatusCode, String)>) {
    for (path, status, answer) in
        Limit::of(SOON).wait_for(reports.join_all()).await.expect("a call was not answered")
    {
        assert_eq!(status, StatusCode::OK, "{path}: {answer}");
    }
}

/// Until 28 December 2026 these calls had every connection, and the page waited until one of them was done.
#[tokio::test]
async fn a_page_is_answered_while_reports_have_all_of_the_share() {
    let database = new_database("reports_full").await;
    let state = plane_sharing(&database, Shares::default()).await;
    let jar = idle_teams(&database, &state, 2).await;
    // An agent's key is looked up in a statement that may write there, which waits for this; a page never does.
    let mut holds = Client::connect(&database).await;
    holds.send(&[(b'Q', "BEGIN; LOCK TABLE install_keys IN SHARE MODE\0")]).await;
    let reports = reports_of(&state, 2).await;
    let waiting = waiting_for("l.relation = 'install_keys'::regclass");
    let share = Shares::default().claims() as usize + state.database.loop_places.most();
    // As many as there are places ask at once, the loops' among them, and each of the others waits holding no connection.
    until(&database, &waiting, share).await;
    let app = router(state.clone());
    for path in ["/v1/servers", "/v1/projects"] {
        let page = async { send(&app, Method::GET, path, &[(header::COOKIE, &jar)], None).await };
        assert_eq!(Limit::of(SOON).wait_for(page).await.expect(path).status, StatusCode::OK, "{path}");
    }
    assert_eq!(rows(&database, &waiting).await, [[share.to_string()]], "they went on: nothing was shown");
    assert_eq!(state.database.claim_places.free.available_permits(), 0);
    holds.send(&[(b'Q', "COMMIT\0")]).await;
    all_taken(reports).await;
}

/// Every one of them, of ten servers at once, with claims among them: well within what an agent gives a call.
#[tokio::test]
async fn each_report_is_taken_with_one_place_for_claims_and_the_loops_busy() {
    let database = new_database("reports_one_place").await;
    idle_teams(&database, &plane_sharing(&database, fewest()).await, 10).await;
    let relay = Relay::slow(&database, Duration::from_millis(1)).await;
    let state = plane_sharing(&relay.url, fewest()).await;
    let _loops = state.database.loop_places.place().await;
    let claims = claims_of(&state, 0..10);
    let reports = reports_of(&state, 10).await;
    tokio::join!(all_answered(claims), all_taken(reports));
}

/// A body that says it is waited for, and never comes.
struct NeverSent(Arc<Notify>);

impl HttpBody for NeverSent {
    type Data = Bytes;
    type Error = std::convert::Infallible;

    fn poll_frame(
        self: Pin<&mut Self>,
        _: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, Self::Error>>> {
        self.0.notify_one();
        Poll::Pending
    }
}

/// Its key is good, so it had the place there is. A claim's body is waited for in the same way.
#[tokio::test]
async fn a_server_whose_body_never_arrives_keeps_no_other_servers_call_waiting() {
    let database = new_database("reports_body").await;
    let state = plane_sharing(&database, fewest()).await;
    idle_teams(&database, &state, 2).await;
    let _loops = state.database.loop_places.place().await;
    let key = key_of(&state, SERVER);
    for path in ["/v1/agent/metrics", CLAIM.1] {
        let asked = Arc::new(Notify::new());
        let request = Request::post(path)
            .header(header::AUTHORIZATION, &key)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::new(NeverSent(Arc::clone(&asked))))
            .unwrap();
        let others = async {
            Limit::of(SOON).wait_for(asked.notified()).await.expect("its body is waited for");
            all_answered(claims_of(&state, 1..2)).await;
            all_taken(reports_of(&state, 1).await).await;
        };
        tokio::select! {
            answered = router(state.clone()).oneshot(request) => panic!("{path}: {:?}", answered.unwrap().status()),
            () = others => {}
        }
    }
}
