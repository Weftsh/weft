//! An app that moves, at the edge address (decisions 0071 and 0086, `specs/tla/MovedCertificates.tla`), as real routers
//! take part in it: the one it leaves (srv_old), on 127.0.0.1, which has the app's certificate, and the one it moves to
//! (srv_new), on 127.0.0.2, which has none and runs the app. The holder of the address is srv_new, or a third server.
//! Every connection a router here makes comes from 127.0.0.1, so srv_old's table has the holder there; the visitor is
//! handed to the holder as one the internet brought, since a loopback address would be taken for the server's own.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use axum::extract::{ConnectInfo, Request};
use axum::http::StatusCode;
use axum::routing::any;
use serde_json::{Value, json};
use tokio::net::{TcpListener, TcpStream};
use tower::ServiceExt;
use weft_adapter_crypto::RouterKey;
use weft_adapter_fakes::TestCa;
use weft_ports::Http01;
use weft_testkit::TempDir;
use weft_testkit::time_that_ran::Limit;

use super::tests::{HOST, app, get, server, shop, visit};
use crate::crossing::tests::{HERE as OLD, THERE as NEW, key as kept};
use crate::hop::HopKey;
use crate::{Certificates, Forwarder, RouterState, router};

const VISITOR: [u8; 4] = [198, 51, 100, 7];

/// The team's routers in a move that has switched and is not led.
struct Team {
    /// The router that holds the edge address, with no certificate for shop.
    holder: Arc<RouterState>,
    /// srv_new's certificates.
    certificates: Arc<Certificates>,
    authority: Arc<TestCa>,
    /// How many plain requests srv_new was sent by another router.
    asked: Arc<AtomicUsize>,
    _kept: Vec<TempDir>,
}

fn own(listener: std::net::TcpListener) -> TcpListener {
    listener.set_nonblocking(true).unwrap();
    TcpListener::from_std(listener).unwrap()
}

/// `id` as a table names it, with its router's key when it said one.
fn named(id: &str, address: IpAddr, key: Option<&RouterKey>) -> Value {
    json!({"id": id, "address": address, "router_key": key.map(RouterKey::public_key)})
}

/// A server's table: shop's route with its `part` in the move, or no route, and the edge's when it leads shop to
/// srv_old; what forwards to it, and the routers it knows the key of.
fn table(part: Option<Value>, leads: bool, forwarding: &Value, routers: &[Value]) -> Value {
    let route = part.map(|part| {
        let mut route = shop();
        route["moving"] = part;
        route
    });
    let edge = json!({"address": "203.0.113.10", "passes": [{"host": HOST, "to": OLD}]});
    json!({
        "routes": route.into_iter().collect::<Vec<_>>(), "forwarders": [forwarding["address"]],
        "forwarding": [forwarding], "edge": if leads { edge } else { Value::Null },
        "routers": routers.iter().filter(|router| !router["router_key"].is_null()).collect::<Vec<_>>()
    })
}

impl Team {
    /// srv_new holds the address, or a `third` server does, and srv_new's table says it is `part` in the move. Between
    /// the routers there is the channel, or none where srv_old is of a release from before keys, which reads nobody's.
    async fn of(third: bool, part: &str, channel: bool) -> Self {
        let [old_key, new_key, third_key] =
            [channel, true, true].map(|has| has.then(|| kept(&TempDir::new("router-edge-moves-keys")).0));
        let [old_key, new_key, third_key] = [&old_key, &new_key, &third_key];
        let (tls, plain) = (weft_testkit::listeners([OLD, NEW]), weft_testkit::listeners([NEW]));
        let ports = (plain[0].local_addr().unwrap().port(), tls[0].local_addr().unwrap().port());
        let authority = Arc::new(TestCa::new().unwrap());
        let state = |dir: &TempDir, key: &Option<RouterKey>, certificates: &Arc<Certificates>| {
            let mut roots = rustls::RootCertStore::empty();
            let pem = authority.root_pem();
            let certs = rustls::pki_types::pem::PemObject::pem_slice_iter(pem.as_bytes()).map(Result::unwrap);
            roots.add_parsable_certificates(
                certs.collect::<Vec<rustls::pki_types::CertificateDer<'static>>>(),
            );
            let mut forwarder = Forwarder::tls(ports.0, ports.1, roots);
            if let Some(key) = key {
                forwarder = forwarder.with_hop(HopKey::of(key).unwrap());
            }
            let wait = Duration::from_millis(300);
            let state = RouterState::new(dir.path()).with_forwarder(forwarder).with_wake_waits(wait, wait);
            Arc::new(state.with_tls(Arc::clone(certificates)))
        };
        let certificates = |dir: &TempDir| {
            let kept = Certificates::load(dir.path().join("certs"), Arc::clone(&authority));
            Arc::new(kept.with_dns(crate::tls::AlwaysResolves))
        };
        let old = named("srv_old", OLD, old_key.as_ref());
        let read_by_old = |key: &Option<RouterKey>| key.clone().filter(|_| channel);
        let new = named("srv_new", NEW, read_by_old(new_key).as_ref());
        let holder = match third {
            true => named("srv_third", OLD, read_by_old(third_key).as_ref()),
            false => named("srv_new", OLD, read_by_old(new_key).as_ref()),
        };

        let forwards = json!({"part": "forwarding", "id": "mov_1", "to": NEW});
        let old_dir = server(&table(Some(forwards), false, &holder, std::slice::from_ref(&new)), None);
        let old_certificates = certificates(&old_dir);
        let old_state = state(&old_dir, old_key, &old_certificates);
        old_state.issue_certificates().await;
        assert!(old_certificates.has(HOST));

        let arrives = json!({"part": part, "id": "mov_1"});
        let runs = app("srv_new").await;
        let new_dir = server(&table(Some(arrives), true, &old, std::slice::from_ref(&old)), Some(&runs));
        let new_certificates = certificates(&new_dir);
        let new_state = state(&new_dir, new_key, &new_certificates);

        let [old_tls, new_tls] = tls.map(own);
        tokio::spawn(crate::https::serve(old_tls, old_state, old_certificates));
        tokio::spawn(crate::https::serve(new_tls, Arc::clone(&new_state), Arc::clone(&new_certificates)));
        let [new_plain] = plain.map(own);
        let asked = counting(new_plain, &new_state);

        let third_dir = server(&table(None, true, &old, std::slice::from_ref(&old)), None);
        let holder = match third {
            true => state(&third_dir, third_key, &certificates(&third_dir)),
            false => new_state,
        };
        let _kept = vec![old_dir, new_dir, third_dir];
        Self { holder, certificates: new_certificates, authority, asked, _kept }
    }

    /// What a visitor at `VISITOR` who asks for shop at the edge address gets over HTTPS, and never the holder's own
    /// answer: with a certificate shop's authority signed, or the visitor would have gone away.
    async fn visited(&self) -> Result<String, String> {
        self.visited_from(VISITOR.into()).await
    }

    async fn visited_from(&self, visitor: IpAddr) -> Result<String, String> {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let client = TcpStream::connect(listener.local_addr().unwrap()).await.unwrap();
        let (stream, _) = listener.accept().await.unwrap();
        let holder = Arc::clone(&self.holder);
        let opened = tokio::spawn(async move {
            let answered_here = super::open(&holder, stream, SocketAddr::new(visitor, 50_000)).await;
            assert!(answered_here.is_none(), "the holder ends the TLS itself, and has no certificate");
        });
        let answer = Limit::of(Duration::from_secs(10)).wait_for(get(client, &self.authority, b"")).await;
        let answer = answer.expect("the connection went round and round");
        opened.await.unwrap();
        answer
    }

    async fn challenged(&self, token: &str) -> (StatusCode, String) {
        let path = format!("/.well-known/acme-challenge/{token}");
        let answer = Limit::of(Duration::from_secs(10)).wait_for(visit(&self.holder, &path, VISITOR)).await;
        answer.expect("the challenge went round and round")
    }
}

/// Serves plain HTTP for `state` on `listener`: how many requests it was sent.
fn counting(listener: TcpListener, state: &Arc<RouterState>) -> Arc<AtomicUsize> {
    let asked = Arc::new(AtomicUsize::new(0));
    let (seen, service) = (Arc::clone(&asked), router(Arc::clone(state)));
    let counted = axum::Router::new().fallback(any(move |request: Request| {
        assert!(request.extensions().get::<ConnectInfo<SocketAddr>>().is_some());
        seen.fetch_add(1, Ordering::SeqCst);
        service.clone().oneshot(request)
    }));
    let counted = counted.into_make_service_with_connect_info::<SocketAddr>();
    tokio::spawn(async move { axum::serve(listener, counted).await.unwrap() });
    asked
}

#[tokio::test]
async fn a_visitor_sees_the_old_servers_certificate_and_gets_the_new_ones_answer() {
    for third in [false, true] {
        let team = Team::of(third, "arrived", true).await;
        let answer = team.visited().await;
        assert_eq!(answer.as_deref(), Ok("srv_new | / | 198.51.100.7"), "third: {third}");
        assert!(!team.certificates.has(HOST), "srv_new ended no visitor's TLS");
    }
}

/// With the channel, what srv_old's address opens over HTTPS is an app's there: a visitor's request comes by the channel.
#[tokio::test]
async fn an_app_on_the_old_server_is_led_as_any_visitor_is() {
    let team = Team::of(false, "arrived", true).await;
    let answer = team.visited_from(OLD).await;
    assert!(answer.as_deref().is_ok_and(|told| told.starts_with("srv_new | / | ")), "{answer:?}");
}

/// With no channel between them, srv_old sends a visitor's request on as any client would. What it opens for that comes
/// to a server that leads shop's visitors to srv_old.
#[tokio::test]
async fn with_no_channel_a_visitor_waits_as_for_a_wake_until_the_new_server_has_the_certificate() {
    let team = Team::of(false, "arrived", false).await;
    let answer = team.visited().await.expect("not refused at the TLS");
    assert!(answer.starts_with("This app is moving to another server"), "{answer}");
    team.holder.issue_certificates().await;
    assert!(team.certificates.has(HOST));
    let answer = team.visited().await;
    assert!(answer.as_deref().is_ok_and(|told| told.starts_with("srv_new | / | ")), "{answer:?}");
}

/// Also while srv_new's own table is from before the switch, which srv_old has read already.
#[tokio::test]
async fn the_authoritys_challenge_gets_the_new_servers_answer_or_a_404_and_goes_round_nowhere() {
    for (third, part) in [(false, "arrived"), (false, "arriving"), (true, "arrived"), (true, "arriving")] {
        let team = Team::of(third, part, true).await;
        team.certificates.put("ours", "ours.thumbprint");
        let answered = team.challenged("ours").await;
        assert_eq!(answered, (StatusCode::OK, "ours.thumbprint".to_owned()), "third: {third}, {part}");
        assert_eq!(team.asked.swap(0, Ordering::SeqCst), 1, "third: {third}, {part}");
        let (status, body) = team.challenged("nobodys").await;
        assert_eq!((status, body.trim_end()), (StatusCode::NOT_FOUND, "No such challenge."));
        assert_eq!(team.asked.load(Ordering::SeqCst), 1, "third: {third}, {part}: srv_old asked it once");
    }
}
