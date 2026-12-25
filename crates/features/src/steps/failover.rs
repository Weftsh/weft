//! `failover.feature` (decision 0177): a server of the pool failing for real, its agent's loop, its apps and its
//! router stopped, or only cut off, its loop stopped while its apps and router run on; and the control plane's
//! failover pass run once, asking each quiet server's router at its own address with the real probe.

use std::collections::BTreeSet;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::Duration;

use cucumber::{given, when};
use weft_adapter_fetch::HttpProbe;
use weft_domain::{CHECK_TIMEOUT, EnvTarget, Found, Placement, ServerId, TeamId, Timestamp};
use weft_ports::{Clock, ServerStore, UptimeProbe};

use super::https::ANSWERED_WITHIN;
use super::pool::{everyone_calls_in, join, pool};
use crate::world::Weft;

/// When the scenario's control plane started, by its clock (`ManualClock::at(1_000)`): a pass a minute after it
/// judges servers, where one in its first minute leaves them be.
pub(super) const STARTED: Timestamp = Timestamp::from_millis(1_000);

/// The scenario's routers, asked as the control plane asks a server's router: at the address its agent gave, which
/// here is on the loopback, on the one port the scenario's routers share where a server's router takes port 80. A
/// server played through the agent API, at an address no router of the scenario's has, answers nothing, but for those
/// `edge.feature` plays, whose routers answer until it says that they do not.
pub(super) struct ScenarioRouters {
    probe: HttpProbe,
    port: Option<u16>,
    played: BTreeSet<IpAddr>,
}

impl UptimeProbe for ScenarioRouters {
    async fn check(&self, url: &str) -> Found {
        let Some(at) = url.strip_suffix('/') else { panic!("the control plane asked a router at {url}") };
        if self.played.iter().any(|address| at == format!("http://{address}")) {
            return Found::Answered { status: 404, took_ms: 0 };
        }
        match self.port {
            Some(port) if at.starts_with("http://127.") => {
                let found = self.probe.check(&format!("{at}:{port}/")).await;
                let (Found::Answered { took_ms, .. } | Found::Failed { took_ms, .. }) = &found;
                if *took_ms > 2_000 {
                    eprintln!("the control plane's look at the router at {at}:{port} took {took_ms} ms");
                }
                found
            }
            _ => Found::Failed { why: "no router of the scenario's listens there".to_owned(), took_ms: 0 },
        }
    }
}

/// The routers of the scenario's servers: the pool's, or the one server's that `a server is connected` starts.
pub(super) fn scenario_routers(world: &Weft) -> ScenarioRouters {
    let pool = world.pool.as_ref().and_then(|pool| pool.port);
    let one =
        world.router.as_ref().and_then(|at| at.rsplit_once(':')).and_then(|(_, port)| port.parse().ok());
    ScenarioRouters { played: world.routers_answering.clone(), ..ScenarioRouters::on(pool.or(one)) }
}

impl ScenarioRouters {
    /// Routers that share `port`, on every loopback address.
    fn on(port: Option<u16>) -> Self {
        let routers: Vec<IpAddr> = (1..=u8::MAX).map(|n| IpAddr::V4(Ipv4Addr::new(127, 0, 0, n))).collect();
        // The control plane's own limit: every scenario's router shares one runtime, and a full run beside another at
        // a load of 67 had one answer later than half of it.
        Self { probe: HttpProbe::trusting(routers, CHECK_TIMEOUT).unwrap(), port, played: BTreeSet::new() }
    }
}

/// Said by its project and placed there, both through the store, before its deploy, which then keeps to that server and
/// figure: nobody can set an app's memory yet. Set aside alone, it would be less once the deploy is live (decision 0257).
#[given(regex = r"^(srv_\d+) with (\d+) MB runs shop's production, with (\d+) MB set aside for it$")]
async fn runs_shop_with(world: &mut Weft, id: String, has_mb: u64, memory_mb: u64) {
    join(world, &id, has_mb).await;
    super::placement::shops_production_is_set_to(world, memory_mb.to_string()).await;
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let project = state.projects().get(&TeamId::first(), "shop").await.unwrap().id;
    let (environment, server) = (EnvTarget::Production, ServerId::parse(&id).unwrap());
    let shop = Placement { project, environment, server, memory_mb, placed_at: state.clock.now() };
    assert_eq!(state.servers.place(shop.clone()).await.unwrap(), Some(shop));
    super::moves::deploy_shop(world, &id).await;
}

/// Every server of the pool fails at once: its agent's loop stops, and with the agent its apps, and its router stops
/// listening, so a connection to it is refused.
#[when(regex = r"^(srv_\d+) fails$")]
async fn fails(world: &mut Weft, id: String) {
    let pool = world.pool.as_mut().expect("no servers of this scenario's are running");
    let at = pool.servers.iter().position(|s| s.id == id).unwrap_or_else(|| panic!("{id} is not running"));
    let server = pool.servers.remove(at);
    let address = SocketAddr::new(server.address, pool.port.expect("no router of the pool's listens"));
    // Held before its router stops, so the port is never free for another scenario's listener to be given and
    // answer the control plane's look in its place.
    pool.held.push(super::down::hold(address));
    // Its loop's thread may take a moment to end, which the runtime's own threads must not wait on.
    tokio::task::spawn_blocking(move || drop(server)).await.unwrap();
    // Its router's tasks were aborted, and its listener closes once the runtime drops them.
    let deadline = std::time::Instant::now() + ANSWERED_WITHIN;
    while tokio::net::TcpStream::connect(address).await.is_ok() {
        assert!(
            std::time::Instant::now() < deadline,
            "{id}'s router still answers at {address} {ANSWERED_WITHIN:?} after it failed"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// Its agent stops calling, as one whose network to the control plane is cut does, while its apps run on and its
/// router answers.
#[when(regex = r"^(srv_\d+) can no longer reach the control plane$")]
async fn cut_off(world: &mut Weft, id: String) {
    let pool = world.pool.as_mut().expect("no servers of this scenario's are running");
    let server =
        pool.servers.iter_mut().find(|s| s.id == id).unwrap_or_else(|| panic!("{id} is not running"));
    let running = server.running.take().unwrap_or_else(|| panic!("{id} was already cut off"));
    tokio::task::spawn_blocking(move || drop(running)).await.unwrap();
}

#[when("a minute passes")]
async fn a_minute_passes(world: &mut Weft) {
    world.clock.as_ref().expect("the control plane is not running").advance(Duration::from_secs(60));
    everyone_calls_in(world).await;
}

/// Less than the minute that makes a server offline, the servers still running calling in as their agents do.
#[when(regex = r"^(\d+) seconds pass, the other servers calling in$")]
async fn seconds_pass_calling(world: &mut Weft, seconds: u64) {
    world.clock.as_ref().expect("the control plane is not running").advance(Duration::from_secs(seconds));
    everyone_calls_in(world).await;
}

/// One pass of the control plane's failover loop, as it runs every ten seconds.
#[when("Weft looks for failed servers")]
async fn weft_looks_for_failed_servers(world: &mut Weft) {
    pool(world).port.expect("no router of the pool's listens");
    let probe = scenario_routers(world);
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let passed =
        weft_control_plane::failover::fail_over_every_failed_server(state, &probe, STARTED).await.unwrap();
    assert!(passed.iter().all(|failed| failed.unfinished.is_none()), "{passed:?}");
}

#[cfg(test)]
#[path = "failover_tests.rs"]
mod tests;
