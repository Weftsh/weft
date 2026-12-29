//! An app's connections to the services its project is linked to (decision 2051): the agent lists a port on the server's
//! loopback for each app and service (`callers`), and what comes in on one is that app's, for that service. The routing
//! table alone says whether the two are linked, never anything the app sends, which is passed on unread.
//!
//! A connection is joined to the port the service listens on while the table links them, however long either side says
//! nothing: apps keep pools of idle ones. It is closed when the table no longer does. One that leads nowhere is closed
//! at once, and the router's log says why.

use std::collections::BTreeMap;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Semaphore;
use weft_contracts::{
    RouteEnvironment, RoutedService, RoutingTable, SERVICE_PORTS_FILE, ServiceCallerPort, ServicePorts,
};

use crate::connections::Said;
use crate::serving::{connect, taken};
use crate::state::RouterState;
use crate::watched::Watched;

/// How many connections one app may have open to one service at once: more than a pool holds, and few enough that no app
/// takes the files the router may have open from the others.
const MOST: usize = 500;

/// How often each open connection is judged again: one whose link is gone ends within this.
const JUDGED_EVERY: Duration = Duration::from_secs(1);

/// How long a service has to take a connection. One that listens does at once, unless more wait than it has room for.
const TAKEN_WITHIN: Duration = Duration::from_secs(2);

const FULL: &str = "the app has as many open as one may";
const NOT_LINKED: &str = "the app's project is not linked to it";
const UNLINKED: &str = "the app's project is no longer linked to it";
const ELSEWHERE: &str = "it runs on another server, which this router cannot reach yet";
const NOT_LISTENING: &str = "it does not listen on this server";

/// Takes the connections that come in on `listener` as those of the app and for the service `listed` names, until the
/// task is let go. Those it took carry on to their end, as an app's WebSockets do.
pub(crate) async fn accept(listener: TcpListener, state: Arc<RouterState>, listed: ServiceCallerPort) {
    let door = Arc::new(Door::new(state, listed));
    let places = Arc::new(Semaphore::new(MOST));
    loop {
        let Some((from_app, _)) = taken(listener.accept().await).await else { continue };
        let Ok(place) = Arc::clone(&places).try_acquire_owned() else {
            door.say(FULL);
            continue;
        };
        let door = Arc::clone(&door);
        tokio::spawn(async move {
            door.join(from_app).await;
            drop(place);
        });
    }
}

/// The way from one app to one service.
struct Door {
    state: Arc<RouterState>,
    listed: ServiceCallerPort,
    ports: Watched<ServicePorts>,
    /// When each reason was last written to the router's log.
    said: Mutex<BTreeMap<&'static str, Said>>, // ast-grep-ignore: shared-map-only-grows -- the five reasons above
}

impl Door {
    fn new(state: Arc<RouterState>, listed: ServiceCallerPort) -> Self {
        Self { state, listed, ports: Watched::default(), said: Mutex::default() }
    }

    /// Passes on what each side sends until both are done or either is gone, or until the two are no longer linked.
    async fn join(&self, mut from_app: TcpStream) {
        let mut to_service = match self.open().await {
            Ok(stream) => stream,
            Err(why) => return self.say(why),
        };
        tokio::select! {
            // Either side going away is how a connection ends: there is nobody to tell.
            _ended = tokio::io::copy_bidirectional(&mut from_app, &mut to_service) => {}
            () = self.unlinked() => self.say(UNLINKED),
        }
    }

    /// A connection to the service, or why there is none. Where it leads is looked up once more when it is there: a
    /// service that went meanwhile may have left its port to something else, which is sent nothing.
    async fn open(&self) -> Result<TcpStream, &'static str> {
        let port = self.leads_to()?;
        let connecting = connect(SocketAddr::from((Ipv4Addr::LOCALHOST, port)));
        let Ok(Ok(stream)) = tokio::time::timeout(TAKEN_WITHIN, connecting).await else {
            return Err(NOT_LISTENING);
        };
        if self.leads_to()? == port { Ok(stream) } else { Err(NOT_LISTENING) }
    }

    /// The port the service listens on here, while the table links the app's project and environment to it.
    fn leads_to(&self) -> Result<u16, &'static str> {
        self.judged(|table, service| {
            let service = service.ok_or(NOT_LINKED)?;
            let others = table.services.iter().flat_map(|services| &services.servers);
            if others.into_iter().any(|other| other.id == service.server) {
                return Err(ELSEWHERE);
            }
            let ports = self.ports.fresh(&self.state.data_dir().join(SERVICE_PORTS_FILE));
            ports.ports.get(&service.id).copied().ok_or(NOT_LISTENING)
        })
    }

    /// Ends once the table no longer links the two.
    async fn unlinked(&self) {
        while self.judged(|_, service| service.is_some()) {
            tokio::time::sleep(JUDGED_EVERY).await;
        }
    }

    /// What `judge` says by the newest table and the service in it, if that links the two. This one look waits for a
    /// change another caller is reading, which may add the link or take it away (`specs/tla/TableLooks.tla`). An
    /// environment this release does not know is linked to nothing: two of them need not be the same.
    fn judged<R>(&self, judge: impl FnOnce(&RoutingTable, Option<&RoutedService>) -> R) -> R {
        let ServiceCallerPort { service, project, environment, .. } = &self.listed;
        self.state.fresh_table(|table| {
            let mut services = table.services.iter().flat_map(|services| &services.services);
            let linked = services.find(|listed| {
                listed.id == *service
                    && *environment != RouteEnvironment::Unknown
                    && listed.links.iter().any(|to| to.project == *project && to.environment == *environment)
            });
            judge(table, linked)
        })
    }

    /// Writes why a connection was closed to the router's log, each reason once a minute at most: an app that is turned
    /// away asks again at once.
    fn say(&self, why: &'static str) {
        let mut said = self.said.lock().unwrap_or_else(PoisonError::into_inner);
        if said.entry(why).or_default().due(self.state.clock.now()) {
            let ServiceCallerPort { service, project, environment, revision, .. } = &self.listed;
            tracing::warn!(
                project,
                ?environment,
                revision,
                service,
                error = why,
                "closed a connection to a service"
            );
        }
    }
}

#[cfg(test)]
#[path = "services_tests.rs"]
pub(crate) mod tests;
