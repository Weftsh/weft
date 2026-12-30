//! A service that people open in a browser, at its address: a request for its host goes through the door
//! (`service_door`) and then to the port the service listens on. The routing table alone says which host is whose, so a
//! service it gives no address is reached at none.
//!
//! Each request has a connection of its own, joined as an app's to a service is (`services::Door`): where it leads is
//! looked up once more when it is there, as the service may have gone and left its port to another program
//! (`specs/tla/ServicePorts.tla`). One that outlives its request is closed once the table has another password for the
//! service, or no such service (`preview::let_in`).

use std::collections::BTreeMap;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex, PoisonError};

use axum::extract::Request;
use axum::http::{StatusCode, header};
use axum::response::Response;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use weft_contracts::{RoutedService, RoutingTable, SERVICE_PORTS_FILE, ServiceAddress, ServicePorts};

use crate::admitted::{Admitted, Who};
use crate::forward::{Sender, handshake};
use crate::https::Secure;
use crate::preview::let_in::LetIn;
use crate::proxy::{self, plain as text};
use crate::service_door::{Answer, Lock, judge};
use crate::services::MOST;
use crate::serving::connect;
use crate::state::RouterState;
use crate::stopped::Unrouted;
use crate::watched::Watched;

const FULL: &str = "This service has as many connections open as one may. Try again in a moment.";
/// What whoever the door lets in is told of a service that does not answer.
pub(crate) const NOT_ANSWERING: &str = "This service does not answer: it is starting, or has stopped. Try again in a moment, or see `weft marketplace show`.";

/// Where the services here listen, and how many connections each has open from its visitors.
#[derive(Debug, Default)]
pub(crate) struct ServiceHosts {
    ports: Watched<ServicePorts>,
    places: Mutex<BTreeMap<String, Arc<Semaphore>>>,
}

impl ServiceHosts {
    /// A place among the connections `service` may have open, for as long as it is kept.
    fn place(&self, service: &str) -> Option<OwnedSemaphorePermit> {
        let mut places = self.places.lock().unwrap_or_else(PoisonError::into_inner);
        places.retain(|_, of| of.available_permits() < MOST);
        let of = places.entry(service.to_owned()).or_insert_with(|| Arc::new(Semaphore::new(MOST)));
        Arc::clone(of).try_acquire_owned().ok()
    }
}

/// Kept until the answer has gone back, or the WebSocket has closed.
impl proxy::Held for OwnedSemaphorePermit {}

/// A service with an address on this server, as one table has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ServiceHost {
    id: String,
    name: String,
    address: ServiceAddress,
}

impl ServiceHost {
    fn of(table: &RoutingTable, host: &str) -> Option<Self> {
        let (service, address) =
            with_an_address(table).find(|(_, address)| address.host.eq_ignore_ascii_case(host))?;
        // Where its name is published opens nothing: a change of that closes no connection.
        let address = ServiceAddress { published: Vec::new(), ..address.clone() };
        Some(Self { id: service.id.clone(), name: service.name.clone(), address })
    }

    /// The service at `host` by the newest table, waiting for a change another caller is reading, which may add it or
    /// change its password (`specs/tla/TableLooks.tla`).
    pub(crate) fn newest(state: &RouterState, host: &str) -> Option<Self> {
        state.fresh_table(|table| Self::of(table, host))
    }

    /// Whether `table` has the same service at its host, opened by the same password.
    pub(crate) fn stands(&self, table: &RoutingTable) -> bool {
        Self::of(table, &self.address.host).as_ref() == Some(self)
    }

    pub(crate) fn id(&self) -> &str {
        &self.id
    }

    fn lock(&self) -> Lock<'_> {
        Lock {
            service: &self.name,
            user: &self.address.sign_in_name,
            digest: Some(&self.address.digest),
            parameter: self.address.query_parameter.as_deref(),
        }
    }

    /// The port it listens on now, while the newest table has it as it was.
    fn port(&self, state: &RouterState) -> Option<u16> {
        let ports = state.service_hosts.ports.fresh(&state.data_dir().join(SERVICE_PORTS_FILE));
        let port = ports.ports.get(&self.id).copied()?;
        state.fresh_table(|table| self.stands(table)).then_some(port)
    }

    /// A connection to it, and its place, or what to say of there being none.
    async fn open(&self, state: &RouterState) -> Result<(Sender, OwnedSemaphorePermit), &'static str> {
        let place = state.service_hosts.place(&self.id).ok_or(FULL)?;
        let port = self.port(state).ok_or(NOT_ANSWERING)?;
        Ok((self.connected(state, port).await.ok_or(NOT_ANSWERING)?, place))
    }

    /// A connection to it at `port`, where it listened a moment ago. Another program that has the port of a service
    /// which went meanwhile is sent nothing.
    async fn connected(&self, state: &RouterState, port: u16) -> Option<Sender> {
        let connecting = connect(SocketAddr::from((Ipv4Addr::LOCALHOST, port)));
        let stream = tokio::time::timeout(state.waits.service, connecting).await.ok()?.ok()?;
        if self.port(state) != Some(port) {
            return None;
        }
        handshake(stream).await.ok()
    }
}

/// The services of `table` that this server runs and people reach at an address: a service runs where its table names
/// no other server for it.
fn with_an_address(table: &RoutingTable) -> impl Iterator<Item = (&RoutedService, &ServiceAddress)> {
    table.services.iter().flat_map(|routed| {
        let here = |service: &&RoutedService| !routed.servers.iter().any(|other| other.id == service.server);
        let services = routed.services.iter().filter(here);
        services.filter_map(|service| Some((service, service.address.as_ref()?)))
    })
}

/// The addresses of the services here, which this router has certificates for.
pub(crate) fn addresses(table: &RoutingTable) -> impl Iterator<Item = &ServiceAddress> {
    with_an_address(table).map(|(_, address)| address)
}

/// The answer to `request` for `host`, which is no app's here (`unrouted`): a service's, where the table gives one that
/// address.
pub(crate) async fn answer(
    state: &Arc<RouterState>,
    unrouted: Unrouted,
    host: &str,
    request: Request,
) -> Response {
    let Some(service) = ServiceHost::newest(state, host) else {
        return crate::edge::pass_late(state, unrouted, host, request).await;
    };
    let secure = request.extensions().get::<Secure>().is_some();
    // Before the door, and also while there is no certificate yet: no password is asked for in the clear.
    if state.certificates.is_some() && !secure {
        return crate::challenges::to_https(host, &request);
    }
    let (mut request, cookie) = match judge(state, &service.lock(), request) {
        Answer::LetIn(request, cookie) => (*request, cookie),
        Answer::SignIn(answer) | Answer::Refused(answer) => return answer,
    };
    // Before the table is looked at again, so that no change after it is missed.
    let let_in = LetIn::through_the_door(state, &service);
    let (sender, place) = match service.open(state).await {
        Ok(opened) => opened,
        Err(why) => return unopened(state, host, request, why),
    };
    let_in.stay_with(&mut request);
    let asked = request.uri().path_and_query().map_or("/", |asked| asked.as_str()).to_owned();
    let request = Admitted::of(state, Who { host, secure, person: None, call: None }, request);
    let mut response = proxy::to_service(sender, &asked, host, request, place).await;
    let_in.end_with(&mut response);
    if let Some(cookie) = cookie {
        response.headers_mut().append(header::SET_COOKIE, cookie);
    }
    response
}

/// The answer to `request`, which the door let in, where there is no connection to the service: `why`, but to whoever has
/// a password that was changed meanwhile what anybody without one is told.
fn unopened(state: &RouterState, host: &str, request: Request, why: &str) -> Response {
    let now = ServiceHost::newest(state, host);
    match now.map(|now| judge(state, &now.lock(), request)) {
        Some(Answer::SignIn(answer)) => answer,
        _ => text(StatusCode::SERVICE_UNAVAILABLE, why),
    }
}

#[cfg(test)]
#[path = "service_hosts_tests.rs"]
mod tests;
