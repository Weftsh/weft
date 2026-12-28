//! Each project's firewall at the edge (decision 0056): whose request it is, and whether the project lets them
//! in, decided before anything but the authority's challenges looks at the request; and, for a custom domain
//! Cloudflare is in front of, that only Cloudflare reaches it, believed about who the visitor is (decision 0102).

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::ops::Deref;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::{ConnectInfo, Request};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::Response;
use serde::Deserialize;
use weft_contracts::{LOCAL_KEY_FILE, LOCAL_KEY_HEADER, RoutingTable};
use weft_domain::cloudflare::{CONNECTING_IP, is_cloudflare, visitor_named_by_cloudflare};
use weft_domain::{Firewall, IpNet, canonical, client_address};

use crate::names::FORWARDED_FOR;
use crate::proxy::plain as text;
use crate::smoke::Smoke;
use crate::state::RouterState;

/// Whose request it is: the connection's address, or the one a proxy the server trusts forwarded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Visitor(pub(crate) IpAddr);

/// Notes whose request it is, from its connection and, when that is a proxy in `trusted`, from the proxy's
/// `X-Forwarded-For`. A request with no connection (a test's) has no visitor.
pub(crate) fn note_visitor(request: &mut Request, trusted: &[IpNet]) {
    let Some(peer) = request.extensions().get::<ConnectInfo<SocketAddr>>().map(|info| info.0.ip()) else {
        return;
    };
    let forwarded: Vec<&str> =
        request.headers().get_all(FORWARDED_FOR).iter().filter_map(|v| v.to_str().ok()).collect();
    let visitor = client_address(peer, &forwarded, trusted);
    request.extensions_mut().insert(Visitor(visitor));
}

/// A project's firewall as this router read it.
#[derive(Debug)]
pub(crate) enum Guard {
    /// The firewall, and the custom domains Cloudflare is in front of.
    Enforced(Firewall, Vec<String>),
    /// A rule this router cannot read (a newer control plane's): it refuses everyone rather than guess.
    Unreadable,
}

/// The routing table with each project's firewall read once, when the table is.
#[derive(Debug, Default, Deserialize)]
#[serde(from = "RoutingTable")]
pub(crate) struct Loaded {
    table: RoutingTable,
    firewalls: HashMap<String, Arc<Guard>>,
}

impl From<RoutingTable> for Loaded {
    fn from(table: RoutingTable) -> Self {
        let firewalls = table
            .firewalls
            .iter()
            .map(|wall| {
                let enforced = |firewall| Guard::Enforced(firewall, wall.cloudflare.clone());
                let guard = wall.firewall().map_or(Guard::Unreadable, enforced);
                (wall.project.clone(), Arc::new(guard))
            })
            .collect();
        Self { table, firewalls }
    }
}

impl Deref for Loaded {
    type Target = RoutingTable;

    fn deref(&self) -> &RoutingTable {
        &self.table
    }
}

impl Loaded {
    pub(crate) fn guard(&self, project: &str) -> Option<Arc<Guard>> {
        self.firewalls.get(project).cloned()
    }
}

/// Marks a request as this server's own: its crons and background jobs, which carry the key the agent keeps from
/// this server itself. They pass the project's firewall, and its sign-in (`preview::gate`).
#[derive(Debug, Clone, Copy)]
pub(crate) struct ThisServer;

/// Whether `request`, once let in, may be for a private project, which no visitor's matches: this server's own, and an
/// app's call its team's network let in (decision 0167). Whoever looks for its route again asks this, or the request
/// loses the app it was first matched to.
pub(crate) fn may_be_private(request: &Request) -> bool {
    let extensions = request.extensions();
    extensions.get::<ThisServer>().is_some() || extensions.get::<crate::calls::Internal>().is_some()
}

/// Takes this server's own key off the request, so no app ever sees it; then, if the project has a firewall,
/// the answer when it refuses the visitor. The server's own requests (its crons and jobs) carry the key and pass,
/// marked as `ThisServer`.
/// Its smoke test of a preview (decision 0084) carries a grant instead, made with the same key (`smoke`).
/// `guard` is of the table the request was matched by. Whom it refuses is judged again by the newest, waiting for a
/// change another caller is reading, if that still has the project here (`specs/tla/TableLooks.tla`).
pub(crate) fn screen(
    state: &RouterState,
    host: &str,
    route: (&str, Option<&Guard>),
    request: &mut Request,
) -> Option<Response> {
    let (project, guard) = route;
    let key = request.headers_mut().remove(LOCAL_KEY_HEADER);
    let here = on_this_server(request);
    let smoke = crate::smoke::admit(state, host, here, request);
    if matches!(smoke, Smoke::Ours) || key.is_some_and(|key| here && carries_local_key(state, &key)) {
        request.extensions_mut().insert(ThisServer);
        return None;
    }
    if let Smoke::Keep(redirect) = smoke {
        return Some(redirect);
    }
    let by =
        |guard: Option<&Guard>| guard.map_or(Ok(None), |guard| admit(state, (host, project), guard, request));
    let judged = by(guard).or_else(|refused| {
        let now = state.fresh_table(|table| table.has(host, project).then(|| table.guard(project)));
        now.map_or(Err(refused), |guard| by(guard.as_deref()))
    });
    match judged {
        Ok(Some(named)) => {
            // The visitor from here on: the rate limit, the access log and the app all see them.
            request.extensions_mut().insert(Visitor(named));
            None
        }
        Ok(None) => None,
        Err(refused) => Some(refused),
    }
}

/// Lets `request` in by `guard`, with the visitor Cloudflare names where it is in front of `host`, or answers it. Only a
/// request let in takes from the project's rate limit.
fn admit(
    state: &RouterState,
    (host, project): (&str, &str),
    guard: &Guard,
    request: &Request,
) -> Result<Option<IpAddr>, Response> {
    let Guard::Enforced(firewall, cloudflare) = guard else { return Err(refused()) };
    // A request whose address is unknown is nobody's this firewall could let in.
    let Some(Visitor(reached)) = request.extensions().get::<Visitor>().copied() else {
        return Err(refused());
    };
    let mut named = None;
    if cloudflare.iter().any(|domain| domain.eq_ignore_ascii_case(host)) {
        if !is_cloudflare(reached) {
            return Err(through_cloudflare(host));
        }
        let says = request.headers().get(CONNECTING_IP).and_then(|value| value.to_str().ok());
        named = visitor_named_by_cloudflare(reached, says);
    }
    let visitor = named.unwrap_or(reached);
    if !firewall.admits(visitor) {
        return Err(refused());
    }
    if let Some(limit) = &firewall.rate_limit {
        state.limiter.take(project, visitor, limit, state.clock.now()).map_err(too_many)?;
    }
    Ok(named)
}

/// Whether the request is this server's own, from this server itself with its key or its smoke grant: plain HTTP
/// stays plain for it (`challenges::first`), since its crons, jobs and smoke tests follow no redirect to HTTPS.
pub(crate) fn from_ourselves(state: &RouterState, host: &str, request: &Request) -> bool {
    on_this_server(request)
        && (request.headers().get(LOCAL_KEY_HEADER).is_some_and(|key| carries_local_key(state, key))
            || crate::smoke::brought(state, host, request))
}

/// Whether the request's connection is from this server itself.
fn on_this_server(request: &Request) -> bool {
    request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .is_some_and(|info| canonical(info.0.ip()).is_loopback())
}

/// Whether `key` is the one the agent keeps in the data directory.
fn carries_local_key(state: &RouterState, key: &HeaderValue) -> bool {
    std::fs::read(state.data_dir().join(LOCAL_KEY_FILE)).is_ok_and(|ours| {
        let ours = ours.trim_ascii();
        !ours.is_empty() && same(ours, key.as_bytes())
    })
}

/// Compares in time that depends only on the length, so the key cannot be guessed byte by byte.
pub(crate) fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |diff, (x, y)| diff | (x ^ y)) == 0
}

fn refused() -> Response {
    text(StatusCode::FORBIDDEN, "This site does not take requests from your address.")
}

fn through_cloudflare(host: &str) -> Response {
    text(StatusCode::FORBIDDEN, &format!("{host} is served through Cloudflare."))
}

fn too_many(wait: Duration) -> Response {
    let seconds = (wait.as_secs() + u64::from(wait.subsec_nanos() > 0)).max(1);
    let mut response =
        text(StatusCode::TOO_MANY_REQUESTS, "Too many requests from your address: try again in a moment.");
    response.headers_mut().insert(header::RETRY_AFTER, HeaderValue::from(seconds));
    response
}
