//! The real servers a scenario runs side by side, for apps moving between them (decision 0071): each the real agent
//! on its own loop, with the real router beside it at an address of its own on the loopback (127.0.0.1, 127.0.0.2,
//! ...), every router on the same port as on servers, so the one an app leaves forwards to the one it moved to for
//! real. What each server's agent fetched is written down, and which servers run shop's processes is sampled.

use std::collections::BTreeSet;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use weft_adapter_fakes::{ManualClock, TestCa};
use weft_control_plane::{AppState, InMemory};
use weft_domain::{RepoRef, RepoToken, TeamId};
use weft_ports::{Clock, Fetched, ServerStore, Source, SourceError};

use super::builds::{Kit, repository, start};
use super::comes_to::{EachComes, all_come, missing};
use super::held::{Running, answered_words, running};
use super::places::Places;
use super::time_that_ran::Limit;
use super::under_way::{UnderWay, waiting};
use crate::world::Weft;

/// How long a scenario waits for servers to do their part, as they take turns on their own.
pub(super) const WITHIN: Duration = super::https::ANSWERED_WITHIN;

/// The real servers of a scenario, and the servers shop's processes were seen on, sampled until it ends.
#[derive(Debug, Default)]
pub(crate) struct Pool {
    /// The port every router listens on, each at its own server's address.
    pub(super) port: Option<u16>,
    /// The pool's port at each server's address, held from the first server on.
    places: Option<Places>,
    pub(super) servers: Vec<Server>,
    /// Where each server keeps its processes' records, by id, for the sampling.
    runs: Arc<Mutex<Vec<(String, PathBuf)>>>,
    /// The servers shop ran on, each time that changed.
    pub(super) seen: Arc<Mutex<Vec<Vec<String>>>>,
    /// Stops the sampling as the scenario ends.
    done: Arc<AtomicBool>,
    /// Requests arriving at a server until a step stops them, and what each was answered.
    pub(super) traffic: Option<(Arc<AtomicBool>, tokio::task::JoinHandle<()>)>,
    pub(super) answered: Arc<Mutex<Vec<(u16, String)>>>,
    /// The same over HTTPS, all through a move.
    pub(super) visitors: Option<super::visitors::Visitors>,
    /// The ports of the routers of servers a scenario failed, each held by a socket bound beside its router before
    /// it stopped and never listening: a connection there is refused, as at a failed server, and no other scenario's
    /// listener is given the port, as one binding port 0 was once the router let go of it.
    pub(super) held: Vec<tokio::net::TcpSocket>,
}

impl Pool {
    /// How long the request that waits has waited, and at which servers.
    pub(super) fn waiting(&self) -> String {
        waiting(self.servers.iter().map(|server| (server.id.as_str(), &server.under_way)))
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        self.done.store(true, Ordering::SeqCst);
    }
}

#[derive(Debug)]
pub(super) struct Server {
    pub(super) id: String,
    /// Its address on the loopback, where its router listens on the pool's port.
    pub(super) address: IpAddr,
    /// Its agent's own loop, stopped as the scenario ends, or when a scenario cuts the server off.
    pub(super) running: Option<Running>,
    /// The agent the loop runs, held here too: cut off, its loop stopped, it still runs its apps.
    _agent: Arc<weft_agent::Agent>,
    pub(super) router: Arc<weft_router::RouterState>,
    /// Where its router serves HTTPS, when it does.
    pub(super) https: Option<SocketAddr>,
    /// The requests its router has over plain HTTP and has not answered yet.
    pub(super) under_way: UnderWay,
    /// Its agent's clock, which passes with the scenario's in `time_passes`.
    clock: Arc<ManualClock>,
    pub(super) fetched: Fetches,
    /// Whether the scenario's repositories are in its reach: a scenario takes them out of one server's alone.
    pub(super) reach: Arc<AtomicBool>,
    pub(super) data: super::server_data::ServerData,
}

/// One fetch: the commit it asked for (none for its branch's newest) and the one it got.
pub(super) type Fetch = (Option<String>, String);

/// Every fetch a server's agent made.
#[derive(Debug, Clone, Default)]
pub(super) struct Fetches(Arc<Mutex<Vec<Fetch>>>);

impl Fetches {
    pub(super) fn all(&self) -> Vec<Fetch> {
        self.0.lock().unwrap().clone()
    }
}

/// The scenario's repositories as one server reads them, each fetch written down, none while out of its reach.
struct Recorded {
    source: Box<dyn Source + Send + Sync>,
    fetched: Fetches,
    reach: Arc<AtomicBool>,
}

impl Source for Recorded {
    fn fetch(
        &self,
        repo: &RepoRef,
        branch: &str,
        commit: Option<&str>,
        token: Option<&RepoToken>,
        into: &Path,
    ) -> Result<Fetched, SourceError> {
        if !self.reach.load(Ordering::SeqCst) {
            return Err(SourceError::Failed(format!("{repo} is out of this server's reach")));
        }
        let got = self.source.fetch(repo, branch, commit, token, into)?;
        self.fetched.0.lock().unwrap().push((commit.map(str::to_owned), got.commit.clone()));
        Ok(got)
    }
}

pub(super) fn pool(world: &Weft) -> &Pool {
    world.pool.as_ref().expect("no servers of this scenario's are running")
}

pub(super) fn server<'a>(world: &'a Weft, id: &str) -> &'a Server {
    pool(world).servers.iter().find(|s| s.id == id).unwrap_or_else(|| panic!("{id} is not running"))
}

/// A server of `memory_mb` joins the pool, at the next address on the loopback, and has called in once it returns. Its
/// router serves HTTPS where the scenario has an authority.
pub(super) async fn join(world: &mut Weft, id: &str, memory_mb: u64) {
    let count = world.pool.as_ref().map_or(0, |p| p.servers.len());
    let address = IpAddr::V4(Ipv4Addr::new(127, 0, 0, u8::try_from(count + 1).unwrap()));
    let channel = world.authority.is_some().then(|| super::places::channel_at(world, address));
    join_at(world, id, memory_mb, address, channel).await;
}

/// A server of `memory_mb` joins the pool at `address`, its router serving HTTPS and taking the channel from the
/// team's other routers on `channel` when given (`places::channel_at`, decision 0167), and has called in once it
/// returns.
pub(super) async fn join_at(
    world: &mut Weft,
    id: &str,
    memory_mb: u64,
    address: IpAddr,
    channel: Option<tokio::net::TcpListener>,
) {
    let taken = world.pool.as_ref().is_some_and(|pool| pool.servers.iter().any(|server| server.id == id));
    assert!(
        !taken,
        "{id} is another server of this scenario's: one Weft makes takes the next number of all ids"
    );
    let places = world.pool.as_mut().and_then(|pool| pool.places.take());
    let mut places = places.unwrap_or_else(Places::held);
    let listener = places.listen(address);
    let port = listener.local_addr().unwrap().port();
    let (fetched, reach) = (Fetches::default(), Arc::new(AtomicBool::new(true)));
    let source: Box<dyn Source + Send + Sync> = match world.repositories.clone() {
        Some(repositories) => Box::new(repositories),
        None => Box::new(repository(world)),
    };
    // The scenario's, one for all of them, so a visitor who trusts it may arrive at any; without one, servers that only
    // take the channel have each its own, which nobody asks.
    let shared = world.authority.clone();
    let own = || Arc::new(TestCa::new().unwrap());
    let authority = channel.is_some().then(|| shared.clone().unwrap_or_else(own));
    let kit = Kit {
        id: id.to_owned(),
        memory_mb: Some(memory_mb),
        cpus: world.processors.iter().find(|(server, _)| server == id).map(|(_, cpus)| *cpus),
        address: Some(address),
        listener: Some(listener),
        forwarder: Some(weft_router::Forwarder::plain(port)),
        authority,
        source: Box::new(Recorded { source, fetched: fetched.clone(), reach: Arc::clone(&reach) }),
        calls: world.apps_have_networks,
        channel,
    };
    let mut started = start(world, kit).await;
    if started.https.is_some() && shared.is_some() {
        // As the router's own loop asks for certificates, but more often than its ten seconds.
        let router = Arc::clone(&started.router_state);
        let asks = tokio::spawn(async move {
            loop {
                router.issue_certificates().await;
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        });
        started.data.hold(asks.abort_handle());
    }
    let agent = Arc::new(started.agent);
    let loop_ = running(world, Arc::clone(&agent), &started.data);
    let run = started.data.path().join("run");
    let pool = world.pool.get_or_insert_with(Pool::default);
    (pool.port, pool.places) = (Some(port), Some(places));
    pool.runs.lock().unwrap().push((id.to_owned(), run));
    pool.servers.push(Server {
        id: id.to_owned(),
        address,
        running: Some(loop_),
        _agent: agent,
        router: started.router_state,
        https: started.https,
        under_way: started.under_way,
        clock: started.clock,
        fetched,
        reach,
        data: started.data,
    });
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let limit = Limit::of(WITHIN);
    loop {
        let records = state.servers.list(&TeamId::first()).await.unwrap();
        if records.iter().any(|r| r.id.as_str() == id && r.memory_mb == Some(memory_mb)) {
            return;
        }
        assert!(!limit.is_over(), "{id} never called in");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// Samples, every few milliseconds until the scenario ends, which servers keep a record of a process of shop's.
pub(super) async fn watch(world: &mut Weft) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let project = state.projects().get(&TeamId::first(), "shop").await.unwrap();
    let pool = world.pool.as_mut().expect("no servers of this scenario's are running");
    let (runs, seen, done) = (Arc::clone(&pool.runs), Arc::clone(&pool.seen), Arc::clone(&pool.done));
    let prefix = format!("{}.", project.id);
    // On a thread of its own: reading folders blocks, and the scenario's runtime has servers to run.
    std::thread::spawn(move || {
        while !done.load(Ordering::SeqCst) {
            let runs = runs.lock().unwrap().clone();
            let on: Vec<String> =
                runs.into_iter().filter(|(_, run)| runs_one(run, &prefix)).map(|(id, _)| id).collect();
            let mut seen = seen.lock().unwrap();
            if seen.last() != Some(&on) {
                seen.push(on);
            }
            drop(seen);
            std::thread::sleep(Duration::from_millis(2));
        }
    });
}

/// Whether the server `id` runs a process of the project `project` (its id) now.
pub(super) fn runs_a_process_of(world: &Weft, id: &str, project: &str) -> bool {
    runs_one(&server(world, id).data.path().join("run"), &format!("{project}."))
}

/// Whether the process runtime keeps a record in `run` of a process whose id starts with `prefix`: written as it
/// starts one, removed once it has stopped.
fn runs_one(run: &Path, prefix: &str) -> bool {
    std::fs::read_dir(run).is_ok_and(|entries| {
        entries
            .flatten()
            .filter_map(|entry| entry.file_name().into_string().ok())
            .any(|name| name.starts_with(prefix) && name.ends_with(".pid"))
    })
}

/// Time passed for the pool's servers too: as they would have in that time, each calls in again, its held claim
/// answered, so the control plane has heard from it since; each but one a scenario cut off.
pub(crate) async fn everyone_calls_in(world: &Weft) {
    let Some(pool) = &world.pool else { return };
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    call_in(state, &calling(&pool.servers)).await.unwrap_or_else(|why| panic!("{why}"));
}

/// The servers that call in: each but one a scenario cut off.
fn calling(servers: &[Server]) -> Vec<&str> {
    servers.iter().filter(|server| server.running.is_some()).map(|server| server.id.as_str()).collect()
}

/// Waits until each of `servers` has called in from now on.
async fn call_in(state: &AppState<InMemory>, servers: &[&str]) -> Result<(), String> {
    let now = state.clock.now();
    let look = async || {
        // Each look anew: a claim that was counted before the time passed, and began to listen after it was made
        // known, would hear of it no more and be held for twenty seconds of the machine's own time.
        state.changes.announce(None).await;
        let records = state.servers.list(&TeamId::first()).await.unwrap();
        let called = |id: &str| records.iter().any(|r| r.id.as_str() == id && r.last_seen >= now);
        let quiet = servers.iter().filter(|id| !called(id));
        missing(quiet.map(|id| ((*id).to_owned(), format!("{id} did not call in again"))).collect())
    };
    all_come(WITHIN, look).await
}

/// `by` passes for the pool's servers and the control plane alike, and a minute more for as long as one has not said again
/// what it says every minute of its apps and their certificates: a turn that was under way as the time passed may have
/// been too early to.
pub(super) async fn time_passes(world: &Weft, by: Duration) {
    let clock = world.clock.as_ref().expect("the control plane is not running");
    let servers = &pool(world).servers;
    let every: Vec<&str> = servers.iter().map(|server| server.id.as_str()).collect();
    let passes = |by| {
        // The servers' first: a claim ends by the control plane's, and its agent then has something to say.
        servers.iter().for_each(|server| server.clock.advance(by));
        clock.advance(by);
    };
    say_again(world, (&calling(servers), &every), by, passes).await.unwrap_or_else(|why| panic!("{why}"));
}

/// Has `by` pass, then a minute at a time, until each of `calling` has called in and each of `every` has said what it
/// serves since the time last passed, and was answered.
async fn say_again(
    world: &Weft,
    (calling, every): (&[&str], &[&str]),
    by: Duration,
    passes: impl Fn(Duration),
) -> Result<(), String> {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    passes(by);
    let mut now = state.clock.now();
    // Before the minute begins: each server may take one of its own to call in, and is in time.
    call_in(state, calling).await?;
    let mut each = EachComes::within(WITHIN);
    loop {
        // ast-grep-ignore: test-wait-counted-in-looks -- `each` ends it: these looks are one round.
        for _ in 0..25 {
            let over = each.is_over();
            let words = answered_words(world, now).await;
            let said = |id: &str| words.iter().any(|word| word.server.as_str() == id);
            let quiet =
                every.iter().filter(|id| !said(id)).map(|id| (*id).to_owned()).collect::<BTreeSet<_>>();
            if quiet.is_empty() {
                return Ok(());
            }
            each.sees(&quiet);
            if over && each.is_over() {
                return Err(format!("{quiet:?} did not say again what it serves, or had no answer"));
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        passes(Duration::from_secs(60));
        now = state.clock.now();
        each.apart(call_in(state, calling)).await?;
    }
}

#[cfg(test)]
#[path = "pool_tests.rs"]
mod tests;
