//! `private-networks.feature`'s calls between the team's servers (decision 0167): a second server beside the first,
//! each router serving HTTPS on the one port they share, at an address of its own on the loopback, proving itself with
//! the key it keeps in its data folder, the one its agent reports; an app moved onto the second as the autoscaler moves
//! one; and a program that is not a router trying the channel.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use cucumber::{given, then, when};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};
use serde_json::Value;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use weft_adapter_crypto::RouterKey;
use weft_application::InBucket;
use weft_contracts::ROUTER_KEY_FILE;
use weft_domain::{EnvTarget, ServerId, SpreadEvent, SpreadPhase, TeamId};
use weft_ports::{Clock as _, MoveStore as _, SpreadStore as _};

use super::comes_to::{all_come, missing};
use super::https::ANSWERED_WITHIN;
use super::networks::{call_from, revision};
use super::places::channel_at;
use super::pool::{WITHIN, join_at, server};
use super::projects::weft;
use crate::world::{TOKEN, Weft};

const FIRST: &str = "srv_1";
const SECOND: &str = "srv_2";
const THIRD: &str = "srv_3";

/// What a router asks for, by SNI, to reach another router's channel rather than an app, and the header in it that
/// names the app that called (`weft_router::hop`).
const HOP_NAME: &str = "hop.weft.internal";
const HOP_CALLER: &str = "x-weft-hop-caller";

/// How a router reaches the team's others: plain HTTP on `plain`, and HTTPS and the channel on `https`, proving itself
/// with the key kept in `data`, as the router's own `main` makes it.
pub(super) fn forwarder(data: &Path, plain: u16, https: u16) -> weft_router::Forwarder {
    let key = RouterKey::kept_at(&data.join(ROUTER_KEY_FILE)).unwrap();
    let hop = weft_router::HopKey::of(&key).unwrap();
    weft_router::Forwarder::tls(plain, https, rustls::RootCertStore::empty()).with_hop(hop)
}

/// Where the scenario's server `id` keeps its files: the first, connected alone, or one that joined it.
fn data_of<'a>(world: &'a Weft, id: &str) -> &'a Path {
    if id == FIRST {
        return world.agent_data.as_ref().expect("no server is connected").path();
    }
    server(world, id).data.path()
}

/// Its router at 127.0.0.2, its HTTPS on the port the first server's router serves it on, as every router does.
#[given("a second server whose apps have networks of their own is connected")]
pub(super) async fn a_second_server(world: &mut Weft) {
    let address = IpAddr::V4(Ipv4Addr::new(127, 0, 0, 2));
    let channel = channel_at(world, address);
    join_at(world, SECOND, 4096, address, Some(channel)).await;
}

/// Its agent's runtime gives no app a network of its own, as an agent with no runc does (decision 0167).
#[given("a server whose apps run as plain processes is connected")]
async fn a_server_of_plain_processes(world: &mut Weft) {
    let networks = std::mem::replace(&mut world.apps_have_networks, false);
    join_at(world, SECOND, 4096, IpAddr::V4(Ipv4Addr::new(127, 0, 0, 2)), None).await;
    world.apps_have_networks = networks;
}

/// Booked as the autoscaler books a move off a busy server, and made known to the team's held claims as it makes one
/// known (`autoscale_every_team`), then taken step by step as the agents report: the second server builds api's
/// production from the same commit and starts it once the first has handed it over.
#[given("api's production runs on the second server")]
async fn api_runs_on_the_second(world: &mut Weft) {
    let state = world.control_plane.clone().expect("the control plane is not running");
    let team = TeamId::first();
    let api = state.projects().get(&team, "api").await.unwrap().id;
    let (from, to) = (ServerId::parse(FIRST).unwrap(), ServerId::parse(SECOND).unwrap());
    let (moving, builds) = (state.moving(&team), state.builds_kept(&InBucket::NoBucket));
    let booked =
        moving.relieve(&from, &to, &api, EnvTarget::Production, &builds, "it is busy").await.unwrap();
    assert!(booked.is_some(), "the move of api's production to {SECOND} was not booked");
    state.changes.announce(Some(&team)).await;
    let deadline = Instant::now() + WITHIN;
    loop {
        let moving = state.servers.moving().await.unwrap();
        let moved = moving.iter().find(|m| m.project == api).map(|m| m.phase);
        if matches!(moved, Some(weft_domain::MovePhase::Started | weft_domain::MovePhase::Done)) {
            break;
        }
        if Instant::now() > deadline || moved == Some(weft_domain::MovePhase::Cancelled) {
            let activity = weft(world, "weft activity", TOKEN).await.stdout;
            panic!("api's move to {SECOND} is at {moved:?}; the activity log says:\n{activity}");
        }
        let agent = Arc::clone(world.agent.as_ref().expect("no server is connected"));
        tokio::task::spawn_blocking(move || agent.run_once()).await.unwrap().unwrap();
        weft_control_plane::moving::step_every_team(&state).await;
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// The first server takes a turn, as `the server refreshes its routes`; the second takes its own, until each table
/// says an app of the network runs on the other, by its address and its router's key.
#[when("both servers refresh their routes")]
async fn both_refresh(world: &mut Weft) {
    super::preview_sign_in::refreshes(world).await;
    let table = |id: &str| -> Value {
        let text = std::fs::read(data_of(world, id).join("routes.json")).ok();
        text.and_then(|text| serde_json::from_slice(&text).ok()).unwrap_or_default()
    };
    tables_name_calls(table).await.unwrap_or_else(|why| panic!("{why}"));
}

/// Waits until the table `table` gives of each of the two servers names a call to the other.
async fn tables_name_calls(table: impl Fn(&str) -> Value) -> Result<(), String> {
    let look = async || {
        let tables = [FIRST, SECOND].map(|id| (id, table(id)));
        let without = tables.iter().filter(|(_, table)| !names_a_call(table));
        let said =
            |(id, table): &(&str, Value)| format!("{id}'s table names no call across servers: {table}");
        missing(without.map(|of| (of.0.to_owned(), said(of))).collect())
    };
    all_come(WITHIN, look).await
}

/// Whether `table` lists both servers with their routers' keys, and an app that runs on the second.
fn names_a_call(table: &Value) -> bool {
    let listed = |server: &str| {
        let servers = table["calls"]["servers"].as_array().cloned().unwrap_or_default();
        servers.iter().any(|s| s["id"] == server && s["router_key"].is_string())
    };
    let apps = table["calls"]["apps"].as_array().cloned().unwrap_or_default();
    listed(FIRST) && listed(SECOND) && apps.iter().any(|app| app["server"] == SECOND)
}

/// web's id, and where it spreads to.
async fn web_on_the_third(world: &Weft) -> (weft_domain::ProjectId, ServerId) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let web = state.projects().get(&TeamId::first(), "web").await.unwrap().id;
    (web, ServerId::parse(THIRD).unwrap())
}

/// Spread by the store's compare-and-set, as the autoscaler spreads a busy server's production, until the third
/// server's agent has built it, runs it and says so.
#[given("web's production spreads to a third server")]
async fn web_spreads_to_a_third(world: &mut Weft) {
    let address = IpAddr::V4(Ipv4Addr::new(127, 0, 0, 3));
    let channel = channel_at(world, address);
    join_at(world, THIRD, 4096, address, Some(channel)).await;
    let state = world.control_plane.clone().expect("the control plane is not running");
    let (web, third) = web_on_the_third(world).await;
    super::spreads::spread(world, web.clone(), third).await;
    let deadline = Instant::now() + WITHIN;
    loop {
        let spreads = state.servers.spreads_of(std::slice::from_ref(&web)).await.unwrap();
        if spreads.iter().any(|spread| spread.phase == SpreadPhase::Serving) {
            break;
        }
        assert!(Instant::now() < deadline, "web never served from {THIRD}: {spreads:?}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// Asked again until the second server, which takes its own turns, has read of the spread.
#[then(regex = r#"^web's production on the third server gets "([^"]+)" from "http://([^/"]+)(/[^"]*)"$"#)]
async fn gets_on_the_third(world: &mut Weft, text: String, host: String, path: String) {
    let (data, deadline) = (data_of(world, THIRD), Instant::now() + WITHIN);
    loop {
        let answer = call_from(world, data, ("web", "production"), &host, &path).await;
        if answer == (200, text.clone()) {
            break;
        }
        assert!(Instant::now() < deadline, "it was answered {answer:?}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// It leaves, and is gone once its names are and nothing can still send to it, as the moves loop takes it.
#[when("web's spread on the third server is gone")]
async fn the_spread_is_gone(world: &mut Weft) {
    let state = world.control_plane.clone().expect("the control plane is not running");
    let (web, third) = web_on_the_third(world).await;
    assert!(state.servers.advance_spread(&web, &third, SpreadEvent::End).await.unwrap(), "it does not leave");
    let now = state.clock.now();
    assert!(state.servers.names_left(&web, &third, now).await.unwrap(), "its names do not leave it");
    assert!(state.servers.advance_spread(&web, &third, SpreadEvent::Gone).await.unwrap(), "it is not gone");
    state.changes.announce(Some(&TeamId::first())).await;
}

/// The third server's router's own key opens the channel no more, or opens it to a refusal, once the second server,
/// which takes its own turns, has read that the spread is gone.
#[then(
    "the second server's router takes no more calls from the third server, saying it is web's production calling"
)]
async fn takes_no_more_calls_from_the_third(world: &mut Weft) {
    let (_, web) = revision(world, "web", "production").await;
    let port = world.https.expect("the first server serves no HTTPS").port();
    let channel = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(127, 0, 0, 2)), port);
    let key = RouterKey::kept_at(&data_of(world, THIRD).join(ROUTER_KEY_FILE)).unwrap();
    let deadline = Instant::now() + WITHIN;
    loop {
        let answer = through_the_channel(channel, Some(key.certificate(HOP_NAME).unwrap()), &web).await;
        if answer.starts_with("refused") {
            break;
        }
        assert!(Instant::now() < deadline, "it was answered: {answer}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// Every `x-weft-caller` api's production was told on the second server, oldest first.
async fn told_on_the_second(world: &Weft) -> Vec<String> {
    let (id, revision) = revision(world, "api", "production").await;
    let build = data_of(world, SECOND).join("builds").join(id.as_str()).join(revision);
    let lines = std::fs::read_to_string(build.join(super::networked::TOLD)).unwrap_or_default();
    lines.lines().map(ToOwned::to_owned).collect()
}

/// A program on the first server tries the second's router three ways, each naming web's production as the app that
/// called: the channel with a key of its own, the channel with none, and the router's public port. None reaches api.
#[then(
    "a program on the first server that is not its router gets refused by the second server's router, saying it is web's production calling"
)]
async fn a_program_is_refused(world: &mut Weft) {
    let (_, web) = revision(world, "web", "production").await;
    let before = told_on_the_second(world).await;
    let port = world.https.expect("the first server serves no HTTPS").port();
    let channel = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(127, 0, 0, 2)), port);
    let own = std::env::temp_dir().join(format!("weft-features-not-a-router-{}", std::process::id()));
    let key = RouterKey::kept_at(&own).unwrap();
    let _ = std::fs::remove_file(&own);
    let certificate = key.certificate(HOP_NAME).unwrap();
    let with_its_key = through_the_channel(channel, Some(certificate), &web).await;
    assert!(with_its_key.starts_with("refused"), "with a key of its own, it was answered: {with_its_key}");
    let with_none = through_the_channel(channel, None, &web).await;
    assert!(with_none.starts_with("refused"), "with no key, it was answered: {with_none}");
    let public = server(world, SECOND).router.clone();
    let headers = [(HOP_CALLER, web.as_str())];
    let answer = super::builds::ask(public, "api.internal/", &headers).await;
    assert_eq!(answer.0, 404, "on the router's public port, it was answered {answer:?}");
    assert_eq!(told_on_the_second(world).await, before, "api was called");
}

/// What the router at `at` answers a program asking for its channel with `certificate` (none for none), saying the
/// app that runs `revision` calls api: the first line of the answer, or why there was none.
async fn through_the_channel(
    at: SocketAddr,
    certificate: Option<weft_adapter_crypto::ChannelCertificate>,
    revision: &str,
) -> String {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(Arc::clone(&provider))
        .with_protocol_versions(&[&rustls::version::TLS13])
        .unwrap()
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(Unchecked(provider)));
    let config = match certificate {
        Some(made) => {
            let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(made.private_key));
            config.with_client_auth_cert(vec![CertificateDer::from(made.certificate)], key).unwrap()
        }
        None => config.with_no_client_auth(),
    };
    let tcp = tokio::net::TcpStream::connect(at).await.unwrap();
    let connector = tokio_rustls::TlsConnector::from(Arc::new(config));
    let mut tls = match connector.connect(ServerName::try_from(HOP_NAME).unwrap(), tcp).await {
        Ok(tls) => tls,
        Err(error) => return format!("refused in the handshake: {error}"),
    };
    let request = format!(
        "GET / HTTP/1.1\r\nHost: api.internal\r\n{HOP_CALLER}: {revision}\r\nConnection: close\r\n\r\n"
    );
    if let Err(error) = tls.write_all(request.as_bytes()).await {
        return format!("refused as it wrote: {error}");
    }
    let mut answer = Vec::new();
    match tokio::time::timeout(ANSWERED_WITHIN, tls.read_to_end(&mut answer)).await {
        Ok(Ok(_)) => {
            String::from_utf8_lossy(&answer).lines().next().unwrap_or("closed with no answer").to_owned()
        }
        Ok(Err(error)) => format!("refused as it read: {error}"),
        Err(_) => format!("answered nothing in {ANSWERED_WITHIN:?}"),
    }
}

/// The program trying the channel takes whatever the router presents: what is tried is whether the router takes it.
#[derive(Debug)]
struct Unchecked(Arc<rustls::crypto::CryptoProvider>);

impl ServerCertVerifier for Unchecked {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn verify_tls13_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

#[cfg(test)]
#[path = "crossing_tests.rs"]
mod tests;
