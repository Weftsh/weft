//! The real servers a scenario runs side by side, for apps moving between them (decision 0071): each the real agent
//! on its own loop, with the real router beside it at an address of its own on the loopback (127.0.0.1, 127.0.0.2,
//! ...), every router on the same port as on servers, so the one an app leaves forwards to the one it moved to for
//! real. What each server's agent fetched is written down, and which servers run shop's processes is sampled.

use std::net::{IpAddr, Ipv4Addr};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use weft_domain::{RepoRef, RepoToken, TeamId};
use weft_ports::{Clock, Fetched, ServerStore, Source, SourceError};

use super::builds::{Kit, repository, start};
use super::held::{Running, running};
use crate::world::Weft;

/// How long a scenario waits for servers to do their part, as they take turns on their own.
pub(super) const WITHIN: Duration = Duration::from_secs(30);

/// The real servers of a scenario, and the servers shop's processes were seen on, sampled until it ends.
#[derive(Debug, Default)]
pub(crate) struct Pool {
    /// The port every router listens on, each at its own server's address.
    pub(super) port: Option<u16>,
    /// The pool's port at each server's address, held from the first server on.
    places: Vec<(IpAddr, tokio::net::TcpSocket)>,
    /// The port every router serves HTTPS and takes the channel from the team's others on, where they do.
    pub(super) https_port: Option<u16>,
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
    /// The ports of the routers of servers a scenario failed, each held by a socket bound beside its router before
    /// it stopped and never listening: a connection there is refused, as at a failed server, and no other scenario's
    /// listener is given the port, as one binding port 0 was once the router let go of it.
    pub(super) held: Vec<tokio::net::TcpSocket>,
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

/// The addresses a pool holds its port at: as many as any scenario has servers.
const PLACES: u8 = 4;

/// One port at every address the pool's servers may have, each held by a socket that does not listen until its server
/// joins. Free at srv_1's address, it may be taken at srv_2's, or be by the time srv_2 joins ("Address already in
/// use"), so a port taken at any of them is passed over, and none is let go of in between. Never one the kernel hands
/// out. Shared, so a scenario that fails the server holds its port as its router stops (`failover.rs`).
fn places() -> Vec<(IpAddr, tokio::net::TcpSocket)> {
    let at = |port: u16| -> std::io::Result<Vec<_>> {
        let addresses = (1..=PLACES).map(|n| IpAddr::V4(Ipv4Addr::new(127, 0, 0, n)));
        addresses.map(|ip| Ok((ip, super::down::bound(std::net::SocketAddr::new(ip, port))?))).collect()
    };
    let free = (0..200).find_map(|_| at(weft_testkit::free_port()).ok());
    free.expect("no port is free at every address of a pool's servers")
}

/// Has the place at `address` listen, for the router of the server that joins there.
fn listen(places: &mut Vec<(IpAddr, tokio::net::TcpSocket)>, address: IpAddr) -> tokio::net::TcpListener {
    let at = places.iter().position(|(ip, _)| *ip == address);
    let at = at.unwrap_or_else(|| panic!("no place is held for a server's router at {address}"));
    places.remove(at).1.listen(1024).unwrap()
}

/// A server of `memory_mb` joins the pool, at the next address on the loopback, and has called in once it returns.
pub(super) async fn join(world: &mut Weft, id: &str, memory_mb: u64) {
    let count = world.pool.as_ref().map_or(0, |p| p.servers.len());
    let address = IpAddr::V4(Ipv4Addr::new(127, 0, 0, u8::try_from(count + 1).unwrap()));
    join_at(world, id, memory_mb, address, None).await;
}

/// A server of `memory_mb` joins the pool at `address`, its router serving HTTPS and taking the channel from the
/// team's other routers at `channel` when given (decision 0167), and has called in once it returns.
pub(super) async fn join_at(
    world: &mut Weft,
    id: &str,
    memory_mb: u64,
    address: IpAddr,
    channel: Option<std::net::SocketAddr>,
) {
    let mut places = world.pool.as_mut().map_or_else(places, |pool| std::mem::take(&mut pool.places));
    let listener = listen(&mut places, address);
    let port = listener.local_addr().unwrap().port();
    let (fetched, reach) = (Fetches::default(), Arc::new(AtomicBool::new(true)));
    let source: Box<dyn Source + Send + Sync> = match world.repositories.clone() {
        Some(repositories) => Box::new(repositories),
        None => Box::new(repository(world)),
    };
    let kit = Kit {
        id: id.to_owned(),
        memory_mb: Some(memory_mb),
        cpus: world.processors.iter().find(|(server, _)| server == id).map(|(_, cpus)| *cpus),
        address: Some(address),
        listener: Some(listener),
        forwarder: Some(weft_router::Forwarder::plain(port)),
        authority: channel.map(|_| Arc::new(weft_adapter_fakes::TestCa::new().unwrap())),
        source: Box::new(Recorded { source, fetched: fetched.clone(), reach: Arc::clone(&reach) }),
        calls: world.apps_have_networks,
        channel,
    };
    let started = start(world, kit).await;
    let started_https = started.https;
    let agent = Arc::new(started.agent);
    let loop_ = running(world, Arc::clone(&agent), &started.data);
    let run = started.data.path().join("run");
    let pool = world.pool.get_or_insert_with(Pool::default);
    (pool.port, pool.places) = (Some(port), places);
    pool.runs.lock().unwrap().push((id.to_owned(), run));
    pool.servers.push(Server {
        id: id.to_owned(),
        address,
        running: Some(loop_),
        _agent: agent,
        router: started.router_state,
        fetched,
        reach,
        data: started.data,
    });
    if let Some(https) = started_https {
        pool.https_port.get_or_insert(https.port());
    }
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let deadline = Instant::now() + WITHIN;
    loop {
        let records = state.servers.list(&TeamId::first()).await.unwrap();
        if records.iter().any(|r| r.id.as_str() == id && r.memory_mb == Some(memory_mb)) {
            return;
        }
        assert!(Instant::now() < deadline, "{id} never called in");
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
    let now = state.clock.now();
    state.changes.announce(None).await;
    let deadline = Instant::now() + WITHIN;
    for server in pool.servers.iter().filter(|server| server.running.is_some()) {
        loop {
            let records = state.servers.list(&TeamId::first()).await.unwrap();
            if records.iter().any(|r| r.id.as_str() == server.id && r.last_seen >= now) {
                break;
            }
            assert!(Instant::now() < deadline, "{} did not call in again", server.id);
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
}
