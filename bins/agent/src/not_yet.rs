//! What of a routing table is not served yet, though its build is here (`specs/tla/HeldRevision.tla`). A table says two
//! kinds of thing. Who may ask, the router alone acts on, so every read writes it at once. What runs here, only a pass
//! over the apps acts on, which waits for each app it starts to listen: while one is under way, nothing starts what a
//! newer table names. So a read then leaves an app on the revision that answers, and an app that is to leave served
//! here, until the next pass, which writes the table whole before it begins (decision 0043).

use weft_contracts::{HostRoute, RouteMove, RoutingTable};

use crate::Agent;
use crate::unbuilt::same_app;

/// What nobody acts on now of a newer table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct NotYet {
    /// A revision that does not answer yet: a pass over the apps is under way, with an older table.
    pub(crate) starts: bool,
    /// An app that is to leave: the router holds its visitors until it has stopped and the control plane was told
    /// (decision 0071), so for as long as whoever does both waits for something else.
    pub(crate) leaves: bool,
}

/// Leaves each app of `table` as it was served in `before` as far as `not_yet` says. `answers` says whether a visitor
/// sent to a route is answered with nothing more started than the router asks for.
pub(crate) fn hold(
    table: &mut RoutingTable,
    before: &RoutingTable,
    not_yet: NotYet,
    answers: impl Fn(&HostRoute) -> bool,
) {
    for route in table.routes.iter_mut().chain(&mut table.private) {
        let leaves = matches!(route.moving, Some(RouteMove::Leaving { .. }));
        let waits = if leaves { not_yet.leaves } else { not_yet.starts && serves_here(route) };
        let served = |was: &&HostRoute| same_app(was, route) && serves_here(was);
        let Some(was) = before.every_route().filter(|_| waits).find(served) else { continue };
        if leaves {
            route.moving.clone_from(&was.moving);
        }
        if route.revision != was.revision && answers(was) && !answers(route) {
            route.revision.clone_from(&was.revision);
        }
    }
}

fn serves_here(route: &HostRoute) -> bool {
    route.moving.as_ref().is_none_or(RouteMove::serves_here)
}

impl Agent {
    /// Whether a visitor sent to `route` is answered as things are: by a process here or one the router has woken, by the
    /// router itself where the app has no web process, or by another of the app's servers.
    pub(crate) fn answers(&self, route: &HostRoute) -> bool {
        route.servers.iter().any(|server| server.runs(&route.revision))
            || self.apps.answers(&route.project, &route.revision)
    }
}
