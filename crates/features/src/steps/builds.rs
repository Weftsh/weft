//! `builds.feature`: a real agent (in-process, real `sh`) against the scenario's control plane, with a fixture
//! repository standing in for GitHub.

use std::sync::Arc;
use std::time::Duration;

use super::projects::weft;
use super::server_data::ServerData;
use crate::world::{AGENT_TOKEN, TOKEN, Weft};
use cucumber::{given, then, when};
use weft_adapter_fakes::{FixtureSource, ManualClock};
use weft_adapter_process::ProcessRuntime;
use weft_agent::{Agent, Config};
use weft_domain::ServerId;

#[given("a server is connected")]
pub(super) async fn a_server_is_connected(world: &mut Weft) {
    connect_a_server(world, None).await;
}

pub(super) async fn connect(world: &mut Weft) {
    connect_a_server(world, None).await;
}

/// A server whose router serves HTTPS too, with certificates from a test authority (decision 0018).
#[given("a server that serves HTTPS is connected")]
async fn a_server_that_serves_https(world: &mut Weft) {
    let authority = Arc::new(weft_adapter_fakes::TestCa::new().unwrap());
    world.authority = Some(Arc::clone(&authority));
    connect_a_server(world, Some(authority)).await;
}

pub(super) async fn connect_a_server(world: &mut Weft, authority: Option<Arc<weft_adapter_fakes::TestCa>>) {
    let source: Box<dyn weft_ports::Source + Send + Sync> = match world.repositories.clone() {
        Some(repositories) => Box::new(repositories),
        None => Box::new(repository(world)),
    };
    let takes_the_channel = authority.is_some() && world.apps_have_networks;
    let channel = takes_the_channel.then(|| super::places::channel_at(world, [127, 0, 0, 1].into()));
    let kit = Kit {
        id: "srv_1".to_owned(),
        memory_mb: world.server_memory_mb,
        cpus: None,
        address: world.server_address,
        listener: None,
        forwarder: None,
        authority,
        source,
        calls: world.apps_have_networks,
        channel,
    };
    let started = start(world, kit).await;
    world.router = Some(started.router);
    world.router_state = Some(started.router_state);
    world.https = started.https;
    world.server_clock = Some(started.clock);
    world.agent = Some(Arc::new(started.agent));
    world.agent_data = Some(started.data);
}

/// The repository the scenario's servers fetch from, made from what the scenario gave the first time one asks. A
/// server that starts again fetches from it as it is now, commits and all.
pub(super) fn repository(world: &mut Weft) -> FixtureSource {
    let source = world.source.clone().unwrap_or_else(|| {
        let (repo, files) = world.repository.clone().unwrap_or_else(|| ("acme/shop".to_owned(), Vec::new()));
        let files: Vec<(&str, &str)> = files.iter().map(|(p, t)| (p.as_str(), t.as_str())).collect();
        FixtureSource::new(&repo, &files)
    });
    world.source = Some(source.clone());
    source
}

/// What a server starts with beyond what every server in a scenario has.
pub(super) struct Kit {
    pub(super) id: String,
    pub(super) memory_mb: Option<u64>,
    /// The processors its agent says it has, for the autoscaler (decision 0093): the agent's own count unless given.
    pub(super) cpus: Option<u32>,
    /// The public address its agent is told it has.
    pub(super) address: Option<std::net::IpAddr>,
    /// Where its router listens: on a port of its own unless given.
    pub(super) listener: Option<tokio::net::TcpListener>,
    /// How its router reaches the router an app moved to: port 80 unless given.
    pub(super) forwarder: Option<weft_router::Forwarder>,
    /// The test authority its router's certificates come from, when it serves HTTPS.
    pub(super) authority: Option<Arc<weft_adapter_fakes::TestCa>>,
    pub(super) source: Box<dyn weft_ports::Source + Send + Sync>,
    /// Whether its apps have networks of their own, which carry their calls to the team's others (decision 0167).
    pub(super) calls: bool,
    /// Where its router serves HTTPS and takes the channel from the team's other routers, with its key (decision 0167).
    /// A listener, never an address to bind once the router starts: another scenario may have taken it by then.
    pub(super) channel: Option<tokio::net::TcpListener>,
}

/// A server started: its agent (not yet taking turns), its router listening, and where both keep their files.
pub(super) struct Started {
    pub(super) agent: Agent,
    pub(super) data: ServerData,
    /// `<address>:<port>`, where its router listens.
    pub(super) router: String,
    pub(super) router_state: Arc<weft_router::RouterState>,
    pub(super) https: Option<std::net::SocketAddr>,
    /// The server's own clock, which the scenario moves.
    pub(super) clock: Arc<ManualClock>,
}

/// The real agent and the router beside it, as a server runs them, against the scenario's control plane.
pub(super) async fn start(world: &Weft, kit: Kit) -> Started {
    let mut data = ServerData::new("features-agent");
    let (router_address, router_state, https) =
        router_beside(world, &mut data, kit.listener, kit.forwarder, kit.authority, kit.channel).await;
    let config = Config {
        control_plane: world.api.clone().expect("the control plane is not running"),
        token: AGENT_TOKEN.to_owned(),
        server: ServerId::parse(&kit.id).unwrap(),
        data_dir: data.path().to_path_buf(),
        poll: world.server_poll.unwrap_or(Duration::from_millis(10)),
        build_timeout: Duration::from_secs(30),
        start_timeout: Duration::from_secs(10),
        git_base: "unused".to_owned(),
        router: format!("http://{router_address}"),
        memory_mb: kit.memory_mb,
        cpus: kit.cpus,
        runtime: weft_agent::config::RuntimeChoice::Processes,
        gvisor_platform: None,
        public_address: kit.address,
        screenshot_image: Some(super::smoke::IMAGE.to_owned()),
        ruby_image: Some(weft_domain::BuildSystem::Ruby.image().to_owned()),
        node_dist: None,
        npm_registry: String::new(),
        github_releases: String::new(),
        github_api: String::new(),
        cert_file: None,
        runtime_socket: None,
        disk_floor: weft_domain::DiskFloor::DEFAULT,
    };
    let runtime = super::networked::runtime(ProcessRuntime::new(data.path().join("run")).unwrap(), kit.calls);
    if kit.calls {
        let (state, stop) = (Arc::clone(&router_state), weft_router::stopping::Stop::never());
        data.hold(tokio::spawn(weft_router::callers::keep(state, stop)).abort_handle());
    }
    let clock = Arc::new(ManualClock::at(0));
    let agent = Agent::new(config, kit.source, Box::new(super::smoke::Chrome), runtime)
        .with_clock(Arc::clone(&clock));
    let agent = super::equipped::equipped(world, agent, data.path());
    agent.listen().unwrap();
    // It reports how busy each app is, as the router's own loop does every second (decision 0035), and as that loop
    // does, off the threads that answer requests: written on one of them, a write stalled on a busy disk held one of the
    // four threads every scenario runs on, and each control plane went unanswered past its agents' time limit.
    let (reporting, writes) = (Arc::clone(&router_state), data.writes());
    let report = tokio::spawn(async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
            let at = u64::try_from(now.as_millis()).unwrap_or(u64::MAX);
            let (reporting, writes) = (Arc::clone(&reporting), writes.clone());
            let written = tokio::task::spawn_blocking(move || writes.run(|| reporting.report_load(at)));
            if written.await.ok().flatten().is_none() {
                return;
            }
        }
    });
    data.hold(report.abort_handle());
    let hello = Arc::clone(&router_state);
    data.hold(tokio::spawn(async move { hello.say_hello().await }).abort_handle());
    Started { agent, data, router: router_address, router_state, https, clock }
}

#[given("the server takes its next job")]
#[given("the server took its next job")]
#[when("the server takes its next job")]
async fn the_server_takes_its_next_job(world: &mut Weft) {
    let agent = Arc::clone(world.agent.as_ref().expect("no server is connected"));
    let done = tokio::task::spawn_blocking(move || agent.run_once()).await.unwrap().unwrap();
    world.done = Some(done);
}

#[then("the server built it and reported back")]
fn it_built_and_reported(world: &mut Weft) {
    let done = world.done.clone().flatten().expect("the server had no job");
    assert_eq!((done.outcome, done.reported), (Ok(()), true));
}

#[then(expr = "the build on the server has {string}")]
async fn the_build_has(world: &mut Weft, file: String) {
    let state = world.control_plane.as_ref().unwrap();
    let project = state.projects().get(&weft_domain::TeamId::first(), "shop").await.unwrap();
    let latest = state.deployments().list(&project.id).await.unwrap().revisions.remove(0);
    let data = world.agent_data.as_ref().unwrap().path();
    let path = data.join("builds").join(project.id.as_str()).join(latest.id.as_str()).join(&file);
    assert!(path.is_file(), "{} is missing", path.display());
    let spec = data.join("builds").join(project.id.as_str()).join(format!("{}.deploy.json", latest.id));
    assert!(spec.is_file(), "the deploy spec the router reads is missing: {}", spec.display());
}

#[then(expr = "the server reported {string}")]
fn the_server_reported(world: &mut Weft, text: String) {
    let done = world.done.clone().flatten().expect("the server had no job");
    let reason = done.outcome.expect_err("the build succeeded");
    assert!(reason.contains(&text) && done.reported, "{reason}");
}

#[then(expr = "`weft deployments list shop` shows the latest deployment as {string}")]
async fn the_list_shows(world: &mut Weft, status: String) {
    let outcome = weft(world, "weft deployments list shop", TOKEN).await;
    let latest = outcome.stdout.lines().nth(1).unwrap_or_default().to_owned();
    assert!(latest.contains(&status), "{}", outcome.stdout);
    world.last = Some(outcome);
}

#[then("nothing is in production")]
async fn nothing_in_production(world: &mut Weft) {
    let state = world.control_plane.as_ref().unwrap();
    let project = state.projects().get(&weft_domain::TeamId::first(), "shop").await.unwrap();
    assert_eq!(state.deployments().list(&project.id).await.unwrap().production, None);
}

#[then("it had nothing to do")]
#[then("the server had nothing to do")]
fn it_had_nothing_to_do(world: &mut Weft) {
    assert_eq!(world.done, Some(None));
}

/// One request through the router on the connected server, as a browser would send it.
pub(crate) async fn through_the_router(world: &Weft, host_and_path: &str) -> (u16, String) {
    through_the_router_with(world, host_and_path, &[]).await
}

/// The same, with extra headers.
pub(crate) async fn through_the_router_with(
    world: &Weft,
    host_and_path: &str,
    headers: &[(&str, &str)],
) -> (u16, String) {
    let state = world.router_state.clone().expect("no server is connected");
    let host_and_path = super::hosts::scoped_url(world, host_and_path).await;
    ask(state, &host_and_path, headers).await
}

/// One request through a router, from its state alone, so a scenario can send many at once.
pub(crate) async fn ask(
    state: Arc<weft_router::RouterState>,
    host_and_path: &str,
    headers: &[(&str, &str)],
) -> (u16, String) {
    let (status, _, body) = answer_from(state, None, ("GET", ""), host_and_path, headers).await;
    (status, body)
}

/// One request through the router on the connected server: its status, headers and body.
pub(crate) async fn answer(
    world: &Weft,
    host_and_path: &str,
    headers: &[(&str, &str)],
) -> (u16, axum::http::HeaderMap, String) {
    send(world, "GET", host_and_path, headers, "").await
}

/// The same, with a method and a body.
pub(crate) async fn send(
    world: &Weft,
    method: &str,
    host_and_path: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> (u16, axum::http::HeaderMap, String) {
    let state = world.router_state.clone().expect("no server is connected");
    let host_and_path = super::hosts::scoped_url(world, host_and_path).await;
    answer_from(state, None, (method, body), &host_and_path, headers).await
}

/// The same, from a visitor whose connection comes from `peer`.
pub(crate) async fn answer_as(
    world: &Weft,
    peer: std::net::SocketAddr,
    host_and_path: &str,
    headers: &[(&str, &str)],
) -> (u16, axum::http::HeaderMap, String) {
    let state = world.router_state.clone().expect("no server is connected");
    let host_and_path = super::hosts::scoped_url(world, host_and_path).await;
    answer_from(state, Some(peer), ("GET", ""), &host_and_path, headers).await
}

pub(super) async fn answer_from(
    state: Arc<weft_router::RouterState>,
    peer: Option<std::net::SocketAddr>,
    (method, body): (&str, &str),
    host_and_path: &str,
    headers: &[(&str, &str)],
) -> (u16, axum::http::HeaderMap, String) {
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    let (host, path) =
        host_and_path.split_once('/').map_or((host_and_path, "/".to_owned()), |(h, p)| (h, format!("/{p}")));
    let app = weft_router::router(state);
    let mut request = axum::http::Request::builder().method(method).uri(path).header("host", host);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let mut request = request.body(axum::body::Body::from(body.to_owned())).unwrap();
    if let Some(peer) = peer {
        request.extensions_mut().insert(axum::extract::ConnectInfo(peer));
    }
    let response = app.oneshot(request).await.unwrap();
    let (status, headers) = (response.status().as_u16(), response.headers().clone());
    let body = response.into_body().collect().await.unwrap().to_bytes();
    (status, headers, String::from_utf8_lossy(&body).trim().to_owned())
}

#[then(expr = "the router on that server answers {string} with {string}")]
async fn the_router_answers(world: &mut Weft, url: String, body: String) {
    let body = super::hosts::scoped_text(world, &body).await;
    assert_eq!(through_the_router(world, &url).await, (200, body));
}

#[then(expr = "the router on that server asks for sign-in at {string}")]
async fn the_router_asks_for_sign_in(world: &mut Weft, url: String) {
    assert_eq!(through_the_router(world, &url).await.0, 401);
}

#[then(expr = "`weft deployments list shop` says {string}")]
async fn the_list_says(world: &mut Weft, text: String) {
    let outcome = weft(world, "weft deployments list shop", TOKEN).await;
    assert!(outcome.stdout.contains(&text), "{}", outcome.stdout);
}

#[when(regex = r"^(\d+) minutes pass$")]
async fn minutes_pass(world: &mut Weft, minutes: u64) {
    world
        .clock
        .as_ref()
        .expect("the control plane is not running")
        .advance(Duration::from_secs(minutes * 60));
    super::pool::everyone_calls_in(world).await;
}

#[when("two minutes pass")]
fn two_minutes_pass(world: &mut Weft) {
    world.clock.as_ref().expect("the control plane is not running").advance(Duration::from_secs(120));
}

/// The router beside a server's agent, listening for real (cron calls go through it): where it listens, its state,
/// and where it serves HTTPS when it has an authority to get certificates from: on `channel` when given, where it takes
/// the team's other routers' channel too, proving itself with the key its agent reports.
async fn router_beside(
    world: &Weft,
    data: &mut ServerData,
    listener: Option<tokio::net::TcpListener>,
    forwarder: Option<weft_router::Forwarder>,
    authority: Option<Arc<weft_adapter_fakes::TestCa>>,
    channel: Option<tokio::net::TcpListener>,
) -> (String, Arc<weft_router::RouterState>, Option<std::net::SocketAddr>) {
    let listener = match listener {
        Some(listener) => listener,
        None => tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap(),
    };
    let router_address = listener.local_addr().unwrap().to_string();
    // The router tells time by the control plane's clock, so what it signed is current here too. It
    // freezes and wakes apps through the agent's socket, as on a server.
    let socket = weft_router::UnixAgent::at(data.path().join(weft_contracts::AGENT_SOCKET));
    // Remote images come from one host in memory, which refuses private addresses as the real fetcher does.
    let remote = weft_adapter_fakes::FakeImageHost::default()
        .answering("/photos/remote.png", 200, &weft_testkit::image_optimizer::TINY_PNG)
        .answering("/photos/page.html", 200, b"<html><script>alert(1)</script></html>");
    let mut router_state = weft_router::RouterState::new(data.path()).with_agent(socket).with_fetcher(remote);
    if let Some(clock) = &world.clock {
        router_state = router_state.with_clock(Arc::clone(clock));
    }
    let certificates = authority.map(|authority| {
        let certificates = weft_router::Certificates::load(data.path().join("certs"), authority)
            .with_dns(weft_router::tls::AlwaysResolves);
        Arc::new(if world.any_name { certificates.asking_for_any_name() } else { certificates })
    });
    let hop = channel.as_ref().map(|bound| bound.local_addr().unwrap().port());
    let https = match channel {
        None if certificates.is_some() => Some(tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap()),
        channel => channel,
    };
    let plain = listener.local_addr().unwrap().port();
    let forwarder = hop.map(|https| super::crossing::forwarder(data.path(), plain, https)).or(forwarder);
    if let Some(forwarder) = forwarder {
        router_state = router_state.with_forwarder(forwarder);
    }
    if let Some(certificates) = &certificates {
        router_state = router_state.with_tls(Arc::clone(certificates));
    }
    let router_state = Arc::new(router_state);
    let https = https.zip(certificates).map(|(listener, certificates)| {
        let at = listener.local_addr().unwrap();
        let serving = weft_router::https::serve(listener, Arc::clone(&router_state), certificates);
        data.hold(tokio::spawn(serving).abort_handle());
        at
    });
    // With each connection's address, as on a server: a project's firewall reads it (decision 0056).
    let router = weft_router::router(Arc::clone(&router_state))
        .into_make_service_with_connect_info::<std::net::SocketAddr>();
    data.hold(tokio::spawn(async move { axum::serve(listener, router).await }).abort_handle());
    (router_address, router_state, https)
}
