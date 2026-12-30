//! Calls to an app that moves between the team's servers (decisions 0071 and 0167; `specs/tla/CallMoves.tla`): two real
//! routers, each with its own routing table and its own key, the tables changed as the agents change them.

use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::http::StatusCode;
use serde_json::{Value, json};
use tokio::task::JoinHandle;
use weft_adapter_fakes::ManualClock;
use weft_testkit::TempDir;
use weft_testkit::time_that_ran::Limit;

use super::tests::{NOW, held_for};
use crate::crossing::tests::{API, HERE, THERE, WEB, called, calls, key, serve_there, server};
use crate::hop::HopKey;
use crate::{Forwarder, RouterState};

pub(super) const MOVING: &str = "api is moving between the team's servers. Try again in a moment.";
pub(super) const CROSSED: &str = "api does not run on this server, and a call crosses between servers once.";
/// No call in these tests is to wait this long.
pub(super) const LONG: Duration = Duration::from_secs(60);

pub(super) type Answer = (StatusCode, String);

/// web on srv_a, whose router is `here`, calling api, which moves between srv_a and srv_b, whose router is `there`.
struct Two {
    here: Arc<RouterState>,
    here_dir: TempDir,
    there_dir: TempDir,
    private: bool,
}

impl Two {
    /// Neither server's app runs yet, nor does either table have it. A held call waits `waits` here, a browser's and
    /// any other's, and `there` there.
    async fn servers(private: bool, waits: (Duration, Duration), there: Duration) -> Self {
        let public = [(WEB, "prj_web", "rev_web_1")];
        let api = [(API, "prj_api", "rev_api_1")];
        let (here_dir, there_dir) =
            (server(&public, &api, &Value::Null).await, server(&[], &api, &Value::Null).await);
        let ((here_key, here_public), (there_key, there_public)) = (key(&here_dir), key(&there_dir));
        let servers = [("srv_a", HERE, here_public.as_str()), ("srv_b", THERE, there_public.as_str())];
        for dir in [&here_dir, &there_dir] {
            edit(dir, "routes.json", |table| {
                table["calls"] = calls("srv_a", "srv_a", &servers);
                table["calls"]["apps"][1]["also_on"] = json!(["srv_a", "srv_b"]);
            });
        }
        let state = |dir: &TempDir, port, key, (page, other)| {
            let roots = rustls::RootCertStore::empty();
            let forwarder = Forwarder::tls(1, port, roots).with_hop(HopKey::of(key).unwrap());
            let state = RouterState::new(dir.path()).with_clock(ManualClock::at(NOW));
            Arc::new(state.with_forwarder(forwarder).with_wake_waits(page, other))
        };
        let port = serve_there(&there_dir, state(&there_dir, 1, &there_key, (there, there))).await;
        let here = state(&here_dir, port, &here_key, waits);
        let two = Self { here, here_dir, there_dir, private };
        two.says(&two.here_dir, "srv_a", None);
        two.says(&two.there_dir, "srv_a", None);
        two
    }

    /// The agent at `dir` writes a table: api is placed on `home`, and is routed here with `part` in its move.
    fn says(&self, dir: &TempDir, home: &str, part: Option<Value>) {
        let route = part.map(|part| route(&part));
        edit(dir, "routes.json", |table| {
            table["calls"]["apps"][1]["server"] = home.into();
            table["private"] = json!([]);
            let web = table["routes"].as_array().unwrap().iter().filter(|route| route["host"] == WEB);
            table["routes"] = web.cloned().collect();
            let list = if self.private { "private" } else { "routes" };
            table[list].as_array_mut().unwrap().extend(route);
        });
    }

    fn here(&self, home: &str, part: Option<Value>) {
        self.says(&self.here_dir, home, part);
    }

    fn there(&self, home: &str, part: Option<Value>) {
        self.says(&self.there_dir, home, part);
    }

    /// web calls api, meanwhile.
    fn calls(&self) -> JoinHandle<Answer> {
        let here = Arc::clone(&self.here);
        tokio::spawn(async move { called(&here, &[]).await })
    }
}

pub(super) fn edit(dir: &TempDir, file: &str, change: impl FnOnce(&mut Value)) {
    let path = dir.path().join(file);
    let mut held = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    change(&mut held);
    std::fs::write(&path, held.to_string()).unwrap();
}

/// The agent at `dir` has stopped api, or never started it.
pub(super) fn stopped(dir: &TempDir) {
    edit(dir, "upstreams.json", |known| known["upstreams"] = json!({}));
}

/// api's route on a server, with `part` in its move.
pub(super) fn route(part: &Value) -> Value {
    json!({"host": API, "project": "prj_api", "revision": "rev_api_1", "environment": "production", "moving": part})
}

pub(super) fn part(name: &str) -> Option<Value> {
    Some(json!({"part": name, "id": "mov_1"}))
}

pub(super) fn forwarding() -> Option<Value> {
    forwarding_to(THERE)
}

pub(super) fn forwarding_to(server: IpAddr) -> Option<Value> {
    Some(json!({"part": "forwarding", "id": "mov_1", "to": server}))
}

pub(super) async fn still_held(call: &JoinHandle<Answer>, why: &str) {
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!call.is_finished(), "{why}");
}

pub(super) async fn soon<T>(answer: impl Future<Output = T>) -> T {
    Limit::of(LONG / 2).wait_for(answer).await.expect("no call waits for the longer wait")
}

/// Answered by api itself: it says the host it was asked at first.
fn answered((status, told): &Answer, when: &str) {
    assert_eq!((*status, told.split(' ').next()), (StatusCode::OK, Some(API)), "{when}: {told}");
}

async fn all_through_its_move(private: bool) {
    let two = Two::servers(private, (LONG, LONG), LONG).await;
    two.here("srv_a", part("leaving"));
    two.there("srv_a", part("arriving"));
    let leaving = two.calls();
    still_held(&leaving, "held while the server it leaves lets go of it").await;
    stopped(&two.here_dir);
    // A table whose two reads the switch fell between: it forwards an app it still places here.
    two.here("srv_a", forwarding());
    let between = two.calls();
    still_held(&between, "held on the new server until the app has arrived there").await;
    two.here("srv_b", forwarding());
    let forwarded = two.calls();
    still_held(&forwarded, "held there too").await;
    assert!(!leaving.is_finished(), "the first is held there as well by now");
    two.there("srv_b", part("arrived"));
    for (call, when) in [(leaving, "leaving"), (between, "between"), (forwarded, "forwarding")] {
        answered(&soon(call).await.unwrap(), when);
    }
    answered(&soon(called(&two.here, &[])).await, "arrived");
}

#[tokio::test]
async fn a_call_is_answered_all_through_the_move_of_the_app_it_calls() {
    all_through_its_move(false).await;
}

#[tokio::test]
async fn a_call_to_a_private_project_is_answered_all_through_its_move() {
    all_through_its_move(true).await;
}

#[tokio::test]
async fn a_call_held_for_a_move_that_is_cancelled_is_answered_where_the_app_stayed() {
    for private in [false, true] {
        let two = Two::servers(private, (LONG, LONG), LONG).await;
        stopped(&two.there_dir);
        two.here("srv_a", part("leaving"));
        two.there("srv_a", part("arriving"));
        let call = two.calls();
        still_held(&call, "held while the app leaves").await;
        two.here("srv_a", Some(Value::Null));
        answered(&soon(call).await.unwrap(), "cancelled");
    }
}

/// The caller is on the server the app moves to, whose table lists the app as arriving for as long as its build takes.
#[tokio::test]
async fn a_call_from_the_server_an_app_is_on_its_way_to_is_answered_where_it_still_runs() {
    for private in [false, true] {
        let two = Two::servers(private, (LONG, LONG), LONG).await;
        stopped(&two.here_dir);
        two.here("srv_b", part("arriving"));
        two.there("srv_b", Some(Value::Null));
        answered(&soon(called(&two.here, &[])).await, "arriving");
    }
}

#[tokio::test]
async fn a_held_call_waits_as_long_as_a_visitor_would_and_is_then_told_the_app_moves_never_shown_a_page() {
    let page = [("accept", "text/html")];
    let short = Duration::from_millis(300);
    for (waits, headers) in [((LONG, short), &[][..]), ((short, LONG), &page[..])] {
        let two = Two::servers(false, waits, LONG).await;
        two.here("srv_a", part("leaving"));
        let began = tokio::time::Instant::now();
        let (status, told) = soon(called(&two.here, headers)).await;
        assert!(held_for(short, began), "it was held first");
        assert_eq!((status, told.as_str()), (StatusCode::SERVICE_UNAVAILABLE, MOVING), "{headers:?}");
        // One that crossed waits on the other server for as long, and is told the same.
        let two = Two::servers(false, (LONG, LONG), short).await;
        two.here("srv_b", forwarding());
        two.there("srv_a", part("arriving"));
        let (status, told) = soon(called(&two.here, headers)).await;
        assert_eq!((status, told.as_str()), (StatusCode::SERVICE_UNAVAILABLE, MOVING), "{headers:?}");
        // As is one for an app that has arrived there and does not come up.
        two.there("srv_b", part("arrived"));
        stopped(&two.there_dir);
        let (status, told) = soon(called(&two.here, headers)).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{told}");
        assert!(told.starts_with("This app is ") && !told.contains('<'), "no page: {told}");
    }
}

/// A call that crossed is held while the app leaves, and never sent on by the router it crossed to
/// (`calls_across_tests.rs` has the server it moves to).
#[tokio::test]
async fn a_call_that_crossed_to_a_server_the_app_leaves_is_held_and_goes_no_further_from_there() {
    let two = Two::servers(false, (LONG, LONG), LONG).await;
    two.here("srv_b", None);
    two.there("srv_b", part("leaving"));
    let held = two.calls();
    still_held(&held, "held while the app leaves").await;
    // It names itself: the router that sent the call is told of the move a second time.
    two.there("srv_b", forwarding());
    for call in [held, two.calls()] {
        let (status, told) = soon(call).await.unwrap();
        assert_eq!((status, told.as_str()), (StatusCode::SERVICE_UNAVAILABLE, CROSSED));
    }
}

#[tokio::test]
async fn a_call_no_network_lets_in_is_refused_at_once_while_the_app_moves_and_when_its_network_ends_meanwhile()
 {
    let two = Two::servers(false, (LONG, LONG), LONG).await;
    let apart = |dir| edit(dir, "routes.json", |table| table["calls"]["networks"][0]["projects"] = json!([]));
    let refused = |(status, told): Answer| {
        let why = "web shares no network with api.";
        assert_eq!((status, told.as_str()), (StatusCode::FORBIDDEN, why));
    };
    two.here("srv_a", part("leaving"));
    let held = two.calls();
    still_held(&held, "let in, so held").await;
    apart(&two.here_dir);
    refused(soon(held).await.unwrap());
    for says in [part("leaving"), part("arriving"), forwarding(), Some(Value::Null)] {
        two.here("srv_a", says);
        refused(soon(called(&two.here, &[])).await);
    }
}
