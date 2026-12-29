//! Calls inside a team's private networks (decision 0167): an app calls `http://<project>.internal`, which its hosts
//! file names at its own loopback, and pasta brings the call to the router on the caller port the agent gave that app
//! (`callers`), so the port, not anything the app sends, says which app called. The router finds the deployment the
//! call reaches by `weft_domain::network::reach` (production to production, a preview to its branch's preview), or
//! answers why not; and the call goes to that app as a visitor's request would, past the project's firewall, rate
//! limit and sign-in, which are for visitors, with a header the server signs naming the deployment that called. A call
//! to an app that moves between servers is held, as a visitor's request is, until one of them serves it; the server it
//! left tells the router that brought a call where it moved. A call refused is counted in the access log of the project
//! it called, as a call let in is.

use std::collections::BTreeSet;
use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;

use axum::extract::Request;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::Response;
use weft_contracts::{
    CallerClaims, Calls, HostRoute, InternalApp, RouteEnvironment, RouteMove, RoutingTable, Upstreams,
};
use weft_domain::network::{Network, NetworkName, Side, Target, internal_target, reach};
use weft_domain::{ProjectId, ProjectSlug, TeamId};

use crate::access::{At, Seen};
use crate::crossing::{Hopped, RunsOn, Sent};
use crate::entry;
use crate::firewall::{Loaded, Visitor};
use crate::load::Matched;
use crate::meter::ForApp;
use crate::names::HOP_MOVED;
use crate::proxy::plain as text;
use crate::state::RouterState;

/// Where every call comes from: the server's own loopback, which pasta brings an app's calls to.
const LOOPBACK: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

/// Marks a call: the revision whose processes made it, by the caller port it came in on, or by the router of another
/// of the team's servers, over the channel between them (`crossing`).
#[derive(Debug, Clone)]
pub(crate) struct Caller {
    pub(crate) revision: String,
    /// The server whose router brought the call here, when it crossed from another.
    pub(crate) from: Option<Hopped>,
}

/// Marks a call a network let in, on its way to the app that answers it: who called, for the access log, and the
/// header that tells the app.
#[derive(Debug, Clone)]
pub(crate) struct Internal {
    pub(crate) label: String,
    /// The caller header the server signed; none while it cannot sign one.
    pub(crate) header: Option<HeaderValue>,
}

/// Where a call goes: the deployment that called, which side of the target it reaches, and the host it is served at.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Decided {
    pub(crate) caller: ProjectSlug,
    pub(crate) side: Side,
    pub(crate) host: String,
}

/// Why a call goes nowhere: the status and what the calling app is told.
pub(crate) type Refusal = (StatusCode, String);

/// The answer to a call `caller` made, whatever it asked for.
pub(crate) async fn answer(state: &Arc<RouterState>, caller: &Caller, mut request: Request) -> Response {
    let asked = entry::asked_host(request.headers()).map(|host| host.name().to_owned()).unwrap_or_default();
    let Some(target) = internal_target(&asked) else {
        let why = format!("An app calls another as http://<project>.internal; {asked} is not such a name.");
        return text(StatusCode::NOT_FOUND, &why);
    };
    if let Some(from) = &caller.from {
        let runs = |table: &Loaded| {
            let calls = table.calls.as_ref();
            calls.is_some_and(|calls| crate::crossing::runs_on(calls, &caller.revision, &from.server))
        };
        // A change another caller is reading may place the app there (`specs/tla/TableLooks.tla`).
        if !(state.table(runs) || state.fresh_table(runs)) {
            return text(
                StatusCode::FORBIDDEN,
                "The server that sent this call does not run the app it names.",
            );
        }
    }
    // Where the call came from: the server's own loopback, or the server whose router sent it on.
    let came_from = caller.from.as_ref().map_or(LOOPBACK, |from| from.address);
    let mut deadline = crate::moving::held_until(state, &request);
    let mut came = if caller.from.is_some() { Came::Crossed } else { Came::Called };
    // Decided again at each look: a call held for a move is refused once no network lets it in any more.
    let (decided, team, route, matched) = loop {
        let looked = match look(state, caller, &target, (came_from, &came)) {
            Ok(looked) => looked,
            Err((status, why)) => return text(status, &why),
        };
        match looked.found {
            Found::Here(route, matched) => break (looked.decided, looked.team, route, matched),
            // Each server sends on only a call made on it, so a call crosses once each time it is sent.
            Found::Gone(moved_to) => return crate::crossing::no_further(&target, moved_to.as_deref()),
            Found::Elsewhere(server) => {
                match crate::crossing::send(state, caller, target.as_str(), server, request).await {
                    Sent::Answered(answer) => return answer,
                    // Sent again once: told of a move twice, it is refused.
                    Sent::Moved(..) if matches!(came, Came::Told(_)) => {
                        return crate::crossing::no_further(&target, None);
                    }
                    Sent::Moved(server, call) => {
                        request = call;
                        came = Came::Told(server);
                        // Held anew where the app moved to this server, as any other would hold it.
                        deadline = crate::moving::held_until(state, &request);
                    }
                }
            }
            Found::Held if tokio::time::Instant::now() < deadline => {
                tokio::time::sleep(crate::moving::LOOK_AGAIN).await;
            }
            Found::Held => {
                let why = format!("{target} is moving between the team's servers. Try again in a moment.");
                return text(StatusCode::SERVICE_UNAVAILABLE, &why);
            }
        }
    };
    let claims = TeamId::parse(&team).ok().map(|team| {
        CallerClaims::new(&team, &decided.caller, &decided.side, &decided.host, state.clock.now().as_millis())
    });
    let header = claims.and_then(|claims| crate::identity::caller(state, &claims));
    if let Ok(host) = HeaderValue::from_str(&decided.host) {
        request.headers_mut().insert(header::HOST, host);
    }
    request.extensions_mut().insert(Internal { label: label(&decided.caller, &decided.side), header });
    // From where it came, as the access log and the app's `X-Forwarded-For` say.
    request.extensions_mut().insert(Visitor(came_from));
    let app = Upstreams::key(&route.project, &route.revision);
    let mut response = crate::replaced::for_route(state, &decided.host, route, matched, request).await;
    response.extensions_mut().insert(ForApp(app));
    // The app, or its build's headers: only a router says that an app moved.
    response.headers_mut().remove(HOP_MOVED);
    response
}

/// Which app answers a call from the app running `revision` to `target`, or why none does.
pub(crate) fn decide(calls: &Calls, revision: &str, target: &ProjectSlug) -> Result<Decided, Refusal> {
    let caller = calls.apps.iter().find(|app| app.revision == revision).ok_or_else(no_network)?;
    let Some(project) = calls.projects.iter().find(|project| project.name == target.as_str()) else {
        return Err((StatusCode::NOT_FOUND, format!("{target} is no project of this team.")));
    };
    let (Ok(name), Ok(caller_id), Ok(target_id)) =
        (ProjectSlug::parse(&caller.name), ProjectId::parse(&caller.project), ProjectId::parse(&project.id))
    else {
        return Err(no_network());
    };
    let side = side_of(caller).ok_or_else(no_network)?;
    let answering: Vec<&InternalApp> =
        calls.apps.iter().filter(|app| app.project == project.id && app.host.is_some()).collect();
    let production = answering.iter().any(|app| side_of(app) == Some(Side::Production));
    let previews: BTreeSet<String> =
        answering.iter().filter_map(|app| side_of(app)?.branch().map(ToOwned::to_owned)).collect();
    let networks = networks(calls);
    let reached =
        reach(&networks, &caller_id, &side, Target { project: &target_id, production, previews: &previews })
            .map_err(|refused| (status(refused.status()), refused.why(&name, target, &side)))?;
    let host =
        answering.iter().find(|app| side_of(app) == Some(reached.clone())).and_then(|app| app.host.clone());
    let host =
        host.ok_or_else(|| (StatusCode::SERVICE_UNAVAILABLE, format!("{target} is not deployed yet.")))?;
    Ok(Decided { caller: name, side, host })
}

/// Where a refused call is counted, and as what: the access log of the project it called, at its production where this
/// table routes one, else at any route it has; nowhere for a project the team does not have.
fn heard(
    table: &RoutingTable,
    calls: &Calls,
    revision: &str,
    target: &ProjectSlug,
    why: &str,
) -> Option<(HostRoute, Seen)> {
    let called = &calls.projects.iter().find(|project| project.name == target.as_str())?.id;
    let routes: Vec<&HostRoute> = table.every_route().filter(|route| &route.project == called).collect();
    let production = routes.iter().find(|route| route.environment == RouteEnvironment::Production);
    let route = (*production.or_else(|| routes.first())?).clone();
    let named = calls
        .apps
        .iter()
        .find(|app| app.revision == revision)
        .and_then(|app| Some(label(&ProjectSlug::parse(&app.name).ok()?, &side_of(app)?)));
    let (caller, why) = match named {
        Some(caller) => (caller, why.trim_end_matches('.').to_owned()),
        None => match served_as(table, calls, revision) {
            Some((name, side)) => (format!("{name}'s {side}"), why.trim_end_matches('.').to_owned()),
            None => (
                "an app this router does not know".to_owned(),
                "it is in none of the team's networks".to_owned(),
            ),
        },
    };
    Some((route, Seen::RefusedCall { caller, why }))
}

/// The project and side (`production` or `preview`) the app running `revision` runs as, by the routes it serves, for an
/// app no network holds, which the table's networks do not list.
fn served_as(table: &RoutingTable, calls: &Calls, revision: &str) -> Option<(String, &'static str)> {
    let route = table.every_route().find(|route| route.revision == revision)?;
    let project = calls.projects.iter().find(|project| project.id == route.project)?;
    let production = table.runs_as_production(&route.project, revision).unwrap_or(false);
    let side = if production { "production" } else { "preview" };
    Some((project.name.clone(), side))
}

/// A call from an app no network holds, to a project of the team's, refused as one between two networks is: naming
/// both, where the router can name the caller by the route it serves.
fn named(
    table: &RoutingTable,
    calls: &Calls,
    revision: &str,
    target: &ProjectSlug,
    refused: Refusal,
) -> Refusal {
    let listed = calls.apps.iter().any(|app| app.revision == revision);
    let team_has = calls.projects.iter().any(|project| project.name == target.as_str());
    match served_as(table, calls, revision) {
        Some((name, _)) if !listed && team_has => {
            (refused.0, format!("{name} shares no network with {target}."))
        }
        _ => refused,
    }
}

/// What one look at the routing table says of a call a network lets in.
struct Looked {
    decided: Decided,
    team: String,
    found: Found,
}

/// How a call came to be looked for on this server (`specs/tla/CallsAcross.tla`).
enum Came {
    /// An app here made it.
    Called,
    /// Another server's router brought it.
    Crossed,
    /// An app here made it, and the router it was sent to said that the app it calls moved, to the server with this id.
    Told(String),
}

/// Where the app a call is for is, by one table: a call held for a move looks again (`specs/tla/CallMoves.tla`).
enum Found {
    /// Served here, and the call counted as matched to it (`RouterState::match_route`).
    Here(HostRoute, Matched),
    /// On another server, with the key its router proves itself with, where the table says both.
    Elsewhere(Option<RunsOn>),
    /// Moving through this server, which is about to serve it or to know where it went.
    Held,
    /// Nowhere this router sends the call; with the server the app moved to from here, for the router that brought it.
    Gone(Option<String>),
}

impl Found {
    /// Whether the call goes nowhere by this table, not even to a server the app moved to.
    const fn nowhere(&self) -> bool {
        matches!(self, Self::Elsewhere(None) | Self::Gone(None))
    }
}

/// Decides a call, and finds its app in the same table. One that table turns away is decided again by a change another
/// caller is reading, which may add its app or the one it calls (`specs/tla/TableLooks.tla`); one that is refused then
/// is counted in the access log.
fn look(
    state: &RouterState,
    caller: &Caller,
    target: &ProjectSlug,
    (came_from, came): (IpAddr, &Came),
) -> Result<Looked, Refusal> {
    let by = |table: &Loaded| {
        let calls = table.calls.as_ref().ok_or_else(no_network)?;
        let decided = decide(calls, &caller.revision, target)
            .map_err(|refused| named(table, calls, &caller.revision, target, refused))?;
        let found = find(state, table, calls, &decided.host, came);
        Ok(Looked { decided, team: calls.team.clone(), found })
    };
    let looked = state.table(by);
    if looked.as_ref().is_ok_and(|looked| !looked.found.nowhere()) {
        return looked;
    }
    state.fresh_table(|table| {
        by(table).inspect_err(|(_, why)| {
            let calls = table.calls.as_ref();
            let heard = calls.and_then(|calls| heard(table, calls, &caller.revision, target, why));
            if let Some((route, seen)) = heard {
                let at = At { project: &route.project, revision: &route.revision, host: &route.host };
                state.access.saw(state.clock.now().as_millis(), at, &seen, Some(came_from));
            }
        })
    })
}

/// Where the app served at `host` is, a private project's too, for a call that `came` so. One forwarded from here is
/// where its route says, whatever server the same table places it on: the two are read one after the other, and a move
/// may switch in between. One on its way here still runs where it is placed; a call that crossed for it, or was told
/// that it moved here, was sent by the server it has left, and waits for it to arrive. A call told of a move goes only
/// where this table too says the app may be.
fn find(state: &RouterState, table: &RoutingTable, calls: &Calls, host: &str, came: &Came) -> Found {
    let told = if let Came::Told(server) = came { crate::crossing::named(calls, host, server) } else { None };
    let told_here = told.as_ref().is_some_and(|on| on.is_this(state));
    let elsewhere = |moved_to: Option<IpAddr>| match came {
        Came::Called => Found::Elsewhere(crate::crossing::running(calls, host, moved_to)),
        Came::Crossed => Found::Gone(moved_to.and_then(|to| crate::crossing::server_at(calls, to))),
        Came::Told(_) if told.is_some() && !told_here => Found::Elsewhere(told.clone()),
        Came::Told(_) => Found::Gone(None),
    };
    let Some(route) = table.every_route().find(|route| route.host.eq_ignore_ascii_case(host)) else {
        return elsewhere(None);
    };
    match &route.moving {
        Some(RouteMove::Forwarding { to, .. }) => elsewhere(Some(*to)),
        Some(RouteMove::Arriving { .. }) if !told_here && !matches!(came, Came::Crossed) => elsewhere(None),
        _ if crate::moving::served_here(route) => {
            let app = Upstreams::key(&route.project, &route.revision);
            Found::Here(route.clone(), state.load.matching(&app))
        }
        _ => Found::Held,
    }
}

/// The team's networks as the domain holds them; one the router cannot read holds nothing, so reaches nothing.
fn networks(calls: &Calls) -> Vec<Network> {
    let team = TeamId::parse(&calls.team).ok();
    calls
        .networks
        .iter()
        .filter_map(|network| {
            let mut held = Network::new(team.clone()?, NetworkName::parse(&network.name).ok()?);
            held.projects = network.projects.iter().filter_map(|id| ProjectId::parse(id).ok()).collect();
            held.previews_reach_production = network.previews_reach_production;
            Some(held)
        })
        .collect()
}

/// The deployment an app runs as: production's, or its branch's preview; none for a preview the table gives no
/// branch, which calls as nothing and is called as nothing.
fn side_of(app: &InternalApp) -> Option<Side> {
    match (&app.environment, &app.branch) {
        (RouteEnvironment::Production, _) => Some(Side::Production),
        (RouteEnvironment::Preview, Some(branch)) => Some(Side::Preview(branch.clone())),
        (RouteEnvironment::Preview, None) | (RouteEnvironment::Unknown, _) => None,
    }
}

/// How the access log names a deployment that called.
fn label(caller: &ProjectSlug, side: &Side) -> String {
    match side {
        Side::Production => format!("{caller}'s production"),
        Side::Preview(branch) => format!("{caller}'s preview of {branch}"),
    }
}

/// A call from an app no network holds: the router gave it a caller port, but the table it now has says otherwise.
fn no_network() -> Refusal {
    (StatusCode::FORBIDDEN, "This app is in none of its team's networks.".to_owned())
}

fn status(code: u16) -> StatusCode {
    StatusCode::from_u16(code).unwrap_or(StatusCode::FORBIDDEN)
}

#[cfg(test)]
#[path = "calls_tests.rs"]
pub(crate) mod tests;

#[cfg(test)]
#[path = "calls_moves_tests.rs"]
mod moves_tests;

#[cfg(test)]
#[path = "calls_across_tests.rs"]
mod across_tests;

#[cfg(test)]
#[path = "calls_looks_tests.rs"]
mod looks_tests;
