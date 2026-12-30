//! Calls from another server to an app that moves (decisions 0167 and 0071; `specs/tla/CallsAcross.tla`, whose names
//! these tests keep): three real routers, api moving from A to B, and web, which calls it, on C and on B. Each router
//! has its own table and its own key, and the tables change as the agents change them, one server at a time.

use std::net::{IpAddr, Ipv4Addr};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::Body;
use axum::extract::Request;
use axum::http::StatusCode;
use axum::response::Response;
use http_body_util::BodyExt;
use hyper::body::Incoming;
use hyper_util::rt::TokioIo;
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;
use tokio_rustls::TlsAcceptor;
use tower::ServiceExt;
use weft_adapter_crypto::{RouterKey, ed25519_spki};
use weft_adapter_fakes::{ManualClock, TestCa};
use weft_testkit::TempDir;

use super::Caller;
use super::moves_tests::{
    Answer, CROSSED, LONG, MOVING, edit, forwarding, forwarding_to, part, route, soon, still_held, stopped,
};
use super::tests::{NOW, held_for};
use crate::crossing::tests::{API, THERE, calls, key, server};
use crate::hop::HopKey;
use crate::names::HOP_MOVED;
use crate::{Certificates, Forwarder, RouterState, router};

const A: IpAddr = IpAddr::V4(Ipv4Addr::new(127, 0, 0, 3));
const B: IpAddr = THERE;
const C: IpAddr = IpAddr::V4(Ipv4Addr::new(127, 0, 0, 4));
/// A server that is no router of ours: a test says what it answers.
const D: IpAddr = IpAddr::V4(Ipv4Addr::new(127, 0, 0, 5));

/// The body of each call an app got.
type Got = Arc<Mutex<Vec<Vec<u8>>>>;

struct Server {
    dir: TempDir,
    state: Arc<RouterState>,
    /// What api's app on this server got.
    got: Got,
}

struct Three {
    a: Server,
    b: Server,
    c: Server,
    /// Each server's id, address and router key, D's too.
    servers: Vec<(&'static str, IpAddr, String)>,
    d_key: RouterKey,
    private: bool,
    /// What each call sends: a `GET` when it is empty, else a `POST` of it.
    body: Vec<u8>,
    accept: &'static str,
}

/// An answer with the word of a router that the app moved to B.
fn says_moved(status: StatusCode, told: &'static str) -> Response {
    Response::builder().status(status).header(HOP_MOVED, "srv_b").body(Body::from(told)).unwrap()
}

/// api's app on a server: it keeps the body of each call and answers 200, or, asked for `/moved`, says itself that it
/// moved to B, as only a router may.
async fn app() -> (String, Got) {
    let got = Got::default();
    let kept = Arc::clone(&got);
    let answers = move |request: Request| async move {
        let moved = request.uri().path() == "/moved";
        let body = request.into_body().collect().await.unwrap().to_bytes().to_vec();
        kept.lock().unwrap().push(body);
        let status = if moved { StatusCode::SERVICE_UNAVAILABLE } else { StatusCode::OK };
        says_moved(status, "api's own")
    };
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let app = axum::Router::new().fallback(answers);
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (address, got)
}

/// A listener for each of A, B, C and D, on one port, as the routers of a team listen on one.
async fn on_one_port() -> (u16, [TcpListener; 4]) {
    loop {
        let a = TcpListener::bind((A, 0)).await.unwrap();
        let port = a.local_addr().unwrap().port();
        let at = |address: IpAddr| TcpListener::bind((address, port));
        if let (Ok(b), Ok(c), Ok(d)) = tokio::join!(at(B), at(C), at(D)) {
            return (port, [a, b, c, d]);
        }
    }
}

impl Three {
    /// api runs on A, booked to move to B. A held call waits `a` on A and `b` on B, a browser's first and any other's
    /// second. D's listener comes beside.
    async fn servers(private: bool, body: Vec<u8>, [a, b]: [[Duration; 2]; 2]) -> (Self, TcpListener) {
        let (port, [at_a, at_b, at_c, at_d]) = on_one_port().await;
        let mut servers = Vec::new();
        let mut each = Vec::new();
        let listeners = [("srv_a", A, at_a, a), ("srv_b", B, at_b, b), ("srv_c", C, at_c, [LONG; 2])];
        for (id, address, listener, waits) in listeners {
            let dir = server(&[], &[(API, "prj_api", "rev_api_1")], &Value::Null).await;
            let (runs_at, got) = app().await;
            edit(&dir, "upstreams.json", |known| known["upstreams"]["prj_api/rev_api_1"] = runs_at.into());
            let (key, public) = key(&dir);
            servers.push((id, address, public));
            let forwarder = Forwarder::tls(1, port, rustls::RootCertStore::empty());
            let state = RouterState::new(dir.path()).with_clock(ManualClock::at(NOW));
            let state = state.with_forwarder(forwarder.with_hop(HopKey::of(&key).unwrap()));
            let state = Arc::new(state.with_wake_waits(waits[0], waits[1]));
            let certificates = Certificates::load(dir.path().join("certs"), TestCa::new().unwrap());
            tokio::spawn(crate::https::serve(listener, Arc::clone(&state), Arc::new(certificates)));
            each.push(Server { dir, state, got });
        }
        let (d_key, public) = key(&TempDir::new("router-across-stand-in"));
        servers.push(("srv_d", D, public));
        let [a, b, c]: [Server; 3] = each.try_into().ok().unwrap();
        let three = Self { a, b, c, servers, d_key, private, body, accept: "*/*" };
        three.says(&three.a, "srv_a", Some(Value::Null));
        three.says(&three.b, "srv_a", part("arriving"));
        three.says(&three.c, "srv_a", None);
        (three, at_d)
    }

    async fn patient(private: bool, body: Vec<u8>) -> Self {
        Self::servers(private, body, [[LONG; 2]; 2]).await.0
    }

    /// The agent `on` a server writes a table from while api moves: api is placed on `home`, and is routed there with
    /// `part` in its move.
    fn says(&self, on: &Server, home: &str, part: Option<Value>) {
        let servers: Vec<_> = self.servers.iter().map(|(id, at, key)| (*id, *at, key.as_str())).collect();
        let route = part.map(|part| route(&part));
        edit(&on.dir, "routes.json", |table| {
            table["calls"] = calls("srv_c", home, &servers);
            table["calls"]["apps"][0]["also_on"] = json!(["srv_b"]);
            table["calls"]["apps"][1]["also_on"] = json!(["srv_a", "srv_b"]);
            let (routes, private): (Vec<_>, Vec<_>) = route.into_iter().partition(|_| !self.private);
            table["routes"] = routes.into();
            table["private"] = private.into();
        });
    }

    /// web on `from` calls api, meanwhile. Whatever it is answered, no router's word to another is in it.
    fn asks(&self, from: &Server, path: &str) -> JoinHandle<Answer> {
        let method = if self.body.is_empty() { "GET" } else { "POST" };
        let request = Request::builder().method(method).uri(path).header("host", "api.internal");
        let mut request = request.header("accept", self.accept).body(Body::from(self.body.clone())).unwrap();
        request.extensions_mut().insert(Caller { revision: "rev_web_1".to_owned(), from: None });
        let state = Arc::clone(&from.state);
        tokio::spawn(async move {
            let answer = router(state).oneshot(request).await.unwrap();
            assert!(!answer.headers().contains_key(HOP_MOVED), "{:?}", answer.headers());
            let status = answer.status();
            let told = answer.into_body().collect().await.unwrap().to_bytes();
            (status, String::from_utf8_lossy(&told).trim_end().to_owned())
        })
    }

    async fn asked(&self, from: &Server) -> Answer {
        soon(self.asks(from, "/orders")).await.unwrap()
    }

    fn both(&self) -> [JoinHandle<Answer>; 2] {
        [&self.c, &self.b].map(|from| self.asks(from, "/orders"))
    }

    /// Both, once they are seen to be held.
    async fn held(&self, why: &str) -> [JoinHandle<Answer>; 2] {
        let calls = self.both();
        for call in &calls {
            still_held(call, why).await;
        }
        calls
    }

    /// How many calls api got on A and on B, each with the whole body.
    fn got(&self) -> (usize, usize) {
        let count = |on: &Server| {
            let got = on.got.lock().unwrap();
            assert!(got.iter().all(|body| *body == self.body), "every byte of each call");
            got.len()
        };
        (count(&self.a), count(&self.b))
    }
}

fn is((status, told): &Answer, expected: StatusCode, says: &str, when: &str) {
    assert_eq!((*status, told.as_str()), (expected, says), "{when}");
}
fn answered(answer: &Answer, when: &str) {
    is(answer, StatusCode::OK, "api's own", when);
}

fn refused(answer: &Answer, why: &str, when: &str) {
    is(answer, StatusCode::SERVICE_UNAVAILABLE, why, when);
}

/// Answered by api when the call was whole to be sent again, else refused.
fn answered_if(whole: bool, answer: &Answer) {
    let (status, told) = if whole { (200, "api's own") } else { (503, CROSSED) };
    is(answer, StatusCode::from_u16(status).unwrap(), told, "sent again only whole");
}

/// `NoneRefused`, `NoneLost` and `AtMostOnce`: a call made at each moment of the move is answered, and the app got it
/// once, where it runs.
async fn all_through_the_move(private: bool, body: Vec<u8>) {
    let three = Three::patient(private, body).await;
    three.says(&three.a, "srv_a", part("leaving"));
    let leaving = three.held("held on A while it lets go of the app").await;
    stopped(&three.a.dir);
    three.says(&three.a, "srv_b", forwarding());
    // C's table is still the one from before the switch: it places api on A, and names B beside it.
    let forwarded = three.held("held on B until the app has arrived").await;
    assert!(leaving.iter().all(|call| !call.is_finished()), "those are held there too by now");
    three.says(&three.b, "srv_b", part("arrived"));
    let arrived = three.both();
    for (calls, when) in [(leaving, "leaving"), (forwarded, "forwarding"), (arrived, "arrived")] {
        for call in calls {
            answered(&soon(call).await.unwrap(), when);
        }
    }
    three.says(&three.c, "srv_b", None);
    answered(&three.asked(&three.c).await, "C has read of the switch");
    assert_eq!(three.got(), (0, 7), "each call once");
}

/// A body no socket's buffer holds, no two pieces of it alike.
fn large() -> Vec<u8> {
    (0..1_000_000_u32).flat_map(u32::to_be_bytes).collect()
}

#[tokio::test]
async fn a_call_from_another_server_is_answered_all_through_a_move_and_the_app_gets_every_byte_of_it() {
    tokio::join!(all_through_the_move(false, Vec::new()), all_through_the_move(false, large()));
}

#[tokio::test]
async fn a_call_from_another_server_to_a_private_project_is_answered_all_through_its_move() {
    tokio::join!(all_through_the_move(true, Vec::new()), all_through_the_move(true, large()));
}

#[tokio::test]
async fn a_call_held_on_the_server_an_app_leaves_is_answered_there_when_the_move_is_cancelled() {
    for body in [&b""[..], b"order 7"] {
        let three = Three::patient(false, body.to_vec()).await;
        three.says(&three.a, "srv_a", part("leaving"));
        let held = three.held("held while the app leaves").await;
        three.says(&three.a, "srv_a", Some(Value::Null));
        for call in held {
            answered(&soon(call).await.unwrap(), "cancelled");
        }
        assert_eq!(three.got(), (2, 0));
    }
}

/// `OnlyWhereNamed`, and sent again once at the most.
#[tokio::test]
async fn a_call_told_of_a_server_its_routers_table_does_not_name_or_told_twice_goes_no_further() {
    for body in [&b""[..], b"order 7"] {
        let three = Three::patient(false, body.to_vec()).await;
        three.says(&three.a, "srv_b", forwarding());
        three.says(&three.b, "srv_b", part("arrived"));
        for named in [json!([]), json!(["srv_a", "srv_d"])] {
            three.says(&three.c, "srv_a", None);
            edit(&three.c.dir, "routes.json", |table| table["calls"]["apps"][1]["also_on"] = named);
            refused(&three.asked(&three.c).await, CROSSED, "C's table does not name B");
        }
        three.says(&three.c, "srv_a", None);
        three.says(&three.b, "srv_a", forwarding_to(A));
        refused(&three.asked(&three.c).await, CROSSED, "told by A, then by B");
        assert_eq!(three.got(), (0, 0));
    }
}

/// C reads of the move only while A holds its call. What it sent of a body then is with A, and cannot be sent again.
#[tokio::test]
async fn a_call_sent_before_its_router_read_of_the_move_follows_it_when_it_has_no_body() {
    for (body, follows) in [(&b""[..], true), (b"order 7", false)] {
        let three = Three::patient(false, body.to_vec()).await;
        three.says(&three.a, "srv_a", part("leaving"));
        edit(&three.c.dir, "routes.json", |table| table["calls"]["apps"][1]["also_on"] = json!([]));
        let call = three.asks(&three.c, "/orders");
        still_held(&call, "held on A").await;
        three.says(&three.c, "srv_a", None);
        three.says(&three.b, "srv_b", part("arrived"));
        three.says(&three.a, "srv_b", forwarding());
        let answer = soon(call).await.unwrap();
        answered_if(follows, &answer);
        assert_eq!(three.got(), (0, usize::from(follows)));
    }
}

/// D in A's place: a router that says the app moved, having read the call's body or not.
#[tokio::test]
async fn a_call_whose_body_was_read_is_not_sent_again_though_the_router_says_the_app_moved() {
    for reads in [false, true] {
        let (three, at_d) = Three::servers(false, large(), [[LONG; 2]; 2]).await;
        three.says(&three.b, "srv_b", part("arrived"));
        three.says(&three.c, "srv_d", None);
        let c_key = ed25519_spki(&three.servers[2].2).unwrap();
        let channel =
            TlsAcceptor::from(Arc::new(HopKey::of(&three.d_key).unwrap().server(vec![c_key]).unwrap()));
        tokio::spawn(async move {
            let stream = channel.accept(at_d.accept().await.unwrap().0).await.unwrap();
            let service = hyper::service::service_fn(async |request: hyper::Request<Incoming>| {
                if reads {
                    let _body = request.into_body().collect().await?;
                }
                Ok::<_, hyper::Error>(says_moved(StatusCode::SERVICE_UNAVAILABLE, CROSSED))
            });
            let http = hyper::server::conn::http1::Builder::new();
            let _ended = http.serve_connection(TokioIo::new(stream), service).await;
        });
        let answer = three.asked(&three.c).await;
        answered_if(!reads, &answer);
        assert_eq!(three.got(), (0, usize::from(!reads)));
    }
}

#[tokio::test]
async fn an_app_cannot_say_that_it_moved() {
    let three = Three::patient(false, Vec::new()).await;
    three.says(&three.b, "srv_b", part("arrived"));
    let answer = soon(three.asks(&three.c, "/moved")).await.unwrap();
    refused(&answer, "api's own", "the app's answer stands");
    assert_eq!(three.got(), (1, 0), "it crossed to A, and was sent nowhere else");
    let answer = soon(three.asks(&three.b, "/moved")).await.unwrap();
    refused(&answer, "api's own", "nor on the caller's own server");
    assert_eq!(three.got(), (1, 1));
}

#[tokio::test]
async fn a_call_no_network_lets_in_is_refused_at_once_on_either_server_of_a_move() {
    let three = Three::patient(false, Vec::new()).await;
    let apart = |on: &Server| {
        edit(&on.dir, "routes.json", |table| table["calls"]["networks"][0]["projects"] = json!([]));
    };
    let shut_out = |answer: &Answer, when: &str| {
        is(answer, StatusCode::FORBIDDEN, "web shares no network with api.", when);
    };
    for says in [Some(Value::Null), part("leaving"), forwarding()] {
        three.says(&three.a, "srv_a", says);
        apart(&three.a);
        shut_out(&three.asked(&three.c).await, "on A");
    }
    three.says(&three.a, "srv_b", forwarding());
    for says in [part("arriving"), part("arrived"), Some(Value::Null)] {
        three.says(&three.b, "srv_b", says);
        apart(&three.b);
        shut_out(&three.asked(&three.c).await, "on B");
    }
    assert_eq!(three.got(), (0, 0));
}

/// `FromItsOwnRouter`: web runs on C and B, and A's router says that it called.
#[tokio::test]
async fn the_new_server_believes_the_old_ones_router_about_no_app_that_server_does_not_run() {
    let three = Three::patient(false, Vec::new()).await;
    three.says(&three.a, "srv_b", forwarding());
    for says in [part("arriving"), part("arrived")] {
        three.says(&three.b, "srv_b", says);
        let why = "The server that sent this call does not run the app it names.";
        is(&three.asked(&three.a).await, StatusCode::FORBIDDEN, why, "from A's router");
    }
    assert_eq!(three.got(), (0, 0));
}

/// `EveryCallEnds`, though the app never arrives.
#[tokio::test]
async fn each_server_of_a_move_holds_a_call_as_long_as_a_visitor_and_then_says_that_the_app_moves() {
    let short = Duration::from_millis(300);
    for (waits, accept) in [([LONG, short], "*/*"), ([short, LONG], "text/html")] {
        let (mut three, _) = Three::servers(false, Vec::new(), [waits, [LONG; 2]]).await;
        three.accept = accept;
        three.says(&three.a, "srv_a", part("leaving"));
        for from in [&three.c, &three.b] {
            let began = tokio::time::Instant::now();
            refused(&three.asked(from).await, MOVING, "held on A");
            assert!(held_for(short, began));
        }
        let (mut three, _) = Three::servers(false, Vec::new(), [[LONG; 2], waits]).await;
        three.accept = accept;
        three.says(&three.a, "srv_a", part("leaving"));
        let held = three.held("A holds it for longer than B would").await;
        let began = tokio::time::Instant::now();
        three.says(&three.a, "srv_b", forwarding());
        for call in held {
            refused(&soon(call).await.unwrap(), MOVING, "held on B");
            assert!(held_for(short, began), "B holds it for its own wait, whatever A did");
        }
    }
}
