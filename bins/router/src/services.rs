//! An app's connections to the services its project is linked to (decision 2051): the agent lists a port on the server's
//! loopback for each app and service (`callers`), and what comes in on one is that app's, for that service. The routing
//! table alone says whether the two are linked, never anything the app sends, which is passed on unread.
//!
//! A connection is joined to the port the service listens on while the table links them, however long either side says
//! nothing: apps keep pools of idle ones. It is closed when the table no longer does. One that leads nowhere is closed
//! at once, and the router's log says why. One for a service on another of the team's servers goes by that server's
//! router (`services_across`), which judges it again as this one does.

use std::collections::BTreeMap;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Semaphore;
use weft_contracts::{
    CallServer, RouteEnvironment, RoutedService, RoutingTable, SERVICE_PORTS_FILE, ServiceCallerPort,
    ServicePorts,
};

use crate::connections::Said;
use crate::services_across;
use crate::serving::{connect, taken};
use crate::state::RouterState;
use crate::watched::Watched;

/// How many connections one app may have open to one service at once: more than a pool holds, and few enough that no app
/// takes the files the router may have open from the others.
pub(crate) const MOST: usize = 500;

/// How often each open connection is judged again: one whose link is gone ends within this.
const JUDGED_EVERY: Duration = Duration::from_secs(1);

/// How long a service has to take a connection. One that listens does at once, unless more wait than it has room for.
const TAKEN_WITHIN: Duration = Duration::from_secs(2);

const FULL: &str = "the app has as many open as one may";
const NOT_LINKED: &str = "the app's project is not linked to it";
const UNLINKED: &str = "the app's project is no longer linked to it";
const NOT_FROM: &str = "the app's project may not call it from that server";
const ELSEWHERE: &str = "it runs on another server, and a connection crosses between servers once";
const NOT_LISTENING: &str = "it does not listen on this server";
/// Of one the agent names no port for: it may run on a server whose router has said no key, which no table lists.
const NOT_HERE: &str =
    "it does not listen on this server, and no other that runs it has said its router's key";

/// Takes the connections that come in on `listener` as those of the app and for the service `listed` names, until the
/// task is let go. Those it took carry on to their end, as an app's WebSockets do.
pub(crate) async fn accept(listener: TcpListener, state: Arc<RouterState>, listed: ServiceCallerPort) {
    let door = Arc::new(Door::new(state, listed, None));
    let places = Arc::new(Semaphore::new(MOST));
    loop {
        let Some((from_app, _)) = taken(listener.accept().await).await else { continue };
        let Ok(place) = Arc::clone(&places).try_acquire_owned() else {
            door.say(&FULL.into());
            continue;
        };
        let door = Arc::clone(&door);
        tokio::spawn(async move {
            door.join(from_app).await;
            drop(place);
        });
    }
}

/// Where a connection leads.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum LeadsTo {
    /// To this port, on this server.
    Here(u16),
    /// To the router of another of the team's servers.
    There(CallServer),
}

/// Why a connection was closed: one of the reasons here or in `services_across`, and what more there is to say of it.
#[derive(Debug)]
pub(crate) struct Closed {
    pub(crate) why: &'static str,
    pub(crate) detail: Option<String>,
}

impl From<&'static str> for Closed {
    fn from(why: &'static str) -> Self {
        Self { why, detail: None }
    }
}

/// The way from one app to one service.
pub(crate) struct Door {
    state: Arc<RouterState>,
    listed: ServiceCallerPort,
    /// The server whose router brought the connection here, by the key it proved itself with: none for an app of this one.
    from: Option<String>,
    ports: Watched<ServicePorts>,
    /// When each reason was last written to the router's log.
    said: Mutex<BTreeMap<&'static str, Said>>, // ast-grep-ignore: shared-map-only-grows -- the reasons a `Closed` has
}

impl Door {
    pub(crate) fn new(state: Arc<RouterState>, listed: ServiceCallerPort, from: Option<String>) -> Self {
        Self { state, listed, from, ports: Watched::default(), said: Mutex::default() }
    }

    /// Joins the app's connection to its service, wherever that runs.
    async fn join(&self, from_app: TcpStream) {
        let closed = match self.leads_to() {
            Ok(LeadsTo::Here(port)) => match self.open(port).await {
                Ok(service) => return self.pass_on(from_app, service).await,
                Err(why) => why.into(),
            },
            Ok(LeadsTo::There(server)) => {
                match services_across::reach(&self.state, &self.listed, &server).await {
                    Ok(service) => return self.pass_on(from_app, service).await,
                    Err(closed) => closed,
                }
            }
            Err(why) => why.into(),
        };
        // Said before the app's connection is let go.
        self.say(&closed);
        drop(from_app);
    }

    /// Passes on what each side sends until both are done or either is gone, or until the two are no longer linked.
    pub(crate) async fn pass_on<A, S>(&self, mut app: A, mut service: S)
    where
        A: AsyncRead + AsyncWrite + Unpin,
        S: AsyncRead + AsyncWrite + Unpin,
    {
        tokio::select! {
            // Either side going away is how a connection ends: there is nobody to tell.
            _ended = tokio::io::copy_bidirectional(&mut app, &mut service) => {}
            // The router the app is behind says it: this one would once for each connection, as each has a door here.
            () = self.unlinked() => if self.from.is_none() { self.say(&UNLINKED.into()) },
        }
    }

    /// A connection another router brought, joined to the service here or refused: it goes to no other server.
    pub(crate) async fn open_here(&self) -> Result<TcpStream, &'static str> {
        match self.leads_to()? {
            LeadsTo::Here(port) => self.open(port).await,
            LeadsTo::There(_) => Err(ELSEWHERE),
        }
    }

    /// A connection to the service at `port`, or why there is none. Where it leads is looked up once more when it is
    /// there: a service that went meanwhile may have left its port to something else, which is sent nothing.
    async fn open(&self, port: u16) -> Result<TcpStream, &'static str> {
        let connecting = connect(SocketAddr::from((Ipv4Addr::LOCALHOST, port)));
        let Ok(Ok(stream)) = tokio::time::timeout(TAKEN_WITHIN, connecting).await else {
            return Err(NOT_LISTENING);
        };
        if self.leads_to()? == LeadsTo::Here(port) { Ok(stream) } else { Err(NOT_LISTENING) }
    }

    /// Where the service is reached, while the table links the app's project and environment to it.
    pub(crate) fn leads_to(&self) -> Result<LeadsTo, &'static str> {
        self.judged(|table, service| {
            let service = service?;
            let mut others = table.services.iter().flat_map(|services| &services.servers);
            if let Some(other) = others.find(|other| other.id == service.server) {
                return Ok(LeadsTo::There(other.clone()));
            }
            let ports = self.ports.fresh(&self.state.data_dir().join(SERVICE_PORTS_FILE));
            ports.ports.get(&service.id).copied().map(LeadsTo::Here).ok_or(NOT_HERE)
        })
    }

    /// Ends once the table no longer links the two.
    async fn unlinked(&self) {
        while self.judged(|_, service| service.is_ok()) {
            tokio::time::sleep(JUDGED_EVERY).await;
        }
    }

    /// What `judge` says by the newest table and the service in it, or why that does not let the app reach it: it links
    /// the two, and one that another server brought may come from there. This one look waits for a change another caller
    /// is reading, which may add the link or take it away (`specs/tla/TableLooks.tla`). An environment this release does
    /// not know is linked to nothing: two of them need not be the same.
    fn judged<R>(&self, judge: impl FnOnce(&RoutingTable, Result<&RoutedService, &'static str>) -> R) -> R {
        let ServiceCallerPort { service, project, environment, .. } = &self.listed;
        self.state.fresh_table(|table| {
            let mut services = table.services.iter().flat_map(|services| &services.services);
            let linked = services.find(|listed| {
                listed.id == *service
                    && *environment != RouteEnvironment::Unknown
                    && listed.links.iter().any(|to| to.project == *project && to.environment == *environment)
            });
            let mut callers = table.services.iter().flat_map(|services| &services.callers);
            let may_come = self.from.as_ref().is_none_or(|from| {
                callers.any(|caller| {
                    caller.project == *project
                        && caller.environment == *environment
                        && caller.servers.contains(from)
                })
            });
            judge(
                table,
                linked.ok_or(NOT_LINKED).and_then(|linked| may_come.then_some(linked).ok_or(NOT_FROM)),
            )
        })
    }

    /// Writes why a connection was closed to the router's log, each reason once a minute at most: an app that is turned
    /// away asks again at once.
    fn say(&self, Closed { why, detail }: &Closed) {
        let mut said = self.said.lock().unwrap_or_else(PoisonError::into_inner);
        if said.entry(*why).or_default().due(self.state.clock.now()) {
            let ServiceCallerPort { service, project, environment, revision, .. } = &self.listed;
            tracing::warn!(
                project,
                ?environment,
                revision,
                service,
                detail,
                error = *why,
                "closed a connection to a service"
            );
        }
    }
}

#[cfg(test)]
#[path = "services_tests.rs"]
pub(crate) mod tests;
