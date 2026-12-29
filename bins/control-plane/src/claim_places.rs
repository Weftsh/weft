//! How many of the database's connections agents' claims may have at once, for work and for deliveries together
//! (decision 1412, `specs/tla/ClaimPlaces.tla`). A hundred servers ask for work all day, and each claim asks the database
//! some ten things: with every connection theirs to take, whoever opened a page waited in one line with them. A claim
//! past the share waits in memory, in the order they asked, but for one whose team changed meanwhile (decision 1532).
//! **What a claim waits for that is not the database** it waits
//! for in `without_a_place`: a change, its team's lock, GitHub, a bucket, and the rest of its own body.
//!
//! What else a server repeats is in the same share (decision 1416), and takes one of the loops' two places where that is
//! free sooner: they stand idle most of the time, and four connections do not carry the reports of a hundred servers
//! beside their claims. One new report is in line beside one new claim, so neither waits for all of the other: an agent
//! has its claim and one report of each kind there at once (#1842).

use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

use axum::body::{Body, Bytes, HttpBody};
use axum::extract::{Request, State};
use axum::middleware::Next;
use axum::response::Response;
use hyper::body::{Frame, SizeHint};
use tokio::sync::Semaphore;
use weft_adapter_postgres::{Places, Shares, go_first_once, in_places, let_go};
use weft_domain::TeamId;

use crate::loop_places::Places as OfLoops;
use crate::state::{AppState, Stores};

/// The calls that are claims.
const CLAIMS: [&str; 2] = ["/v1/agent/claim", "/v1/agent/deliveries/claim"];

/// What else a server calls by its own clock, whoever is looking.
const REPORTS: [&str; 10] = [
    "/v1/agent/routes",
    weft_contracts::APPS_ROUTE.1,
    "/v1/agent/metrics",
    "/v1/agent/disk",
    "/v1/agent/logs",
    weft_contracts::HYGIENE_ROUTE.1,
    weft_contracts::gone_builds::GONE_BUILDS_ROUTE.1,
    "/v1/agent/storage",
    "/v1/agent/services",
    weft_contracts::weft_lines::WEFT_LINES_ROUTE.1,
];

/// The places of agents' claims and reports at the database, each one connection. Clones share them.
#[derive(Debug, Clone)]
pub(crate) struct ClaimPlaces {
    pub(crate) places: Places,
    /// The same ones and the loops', for what else a server repeats.
    reports: Places,
    /// Their count, for a test to look at or to take some.
    #[cfg(test)]
    pub(crate) free: Arc<Semaphore>,
}

impl ClaimPlaces {
    /// The share of claims, and for reports the places of `loops` too.
    pub(crate) fn among(shares: Shares, loops: &OfLoops) -> Self {
        let most = usize::try_from(shares.claims()).unwrap_or(Semaphore::MAX_PERMITS);
        let free = Arc::new(Semaphore::new(most));
        let places = Places::of(Arc::clone(&free));
        Self {
            reports: places.for_another_kind(loops.themselves()),
            places,
            #[cfg(test)]
            free,
        }
    }
}

impl Default for ClaimPlaces {
    /// What a control plane has that is told nothing of its database.
    fn default() -> Self {
        Self::among(Shares::default(), &OfLoops::default())
    }
}

/// Has a claim, and what else a server repeats, ask everything in the claims' places, its key's check too, and leaves
/// every other call as it is.
pub(crate) async fn in_their_share<S: Stores>(
    State(state): State<AppState<S>>,
    request: Request,
    next: Next,
) -> Response {
    let share = &state.database.claim_places;
    let places = match request.uri().path() {
        path if CLAIMS.contains(&path) => &share.places,
        path if REPORTS.contains(&path) => &share.reports,
        _ => return next.run(request).await,
    };
    in_places(places, next.run(request.map(|body| Body::new(Arriving(body))))).await
}

/// Has the call to `path`, whose key says that it is `team`'s, go before the claims of teams where nothing changed, once
/// something of its own does while it waits for its first place. Only a claim: reports keep their order, also the routing
/// table a server reads after a claim answered `changed`, for which a promote can wait a second time (decision 1532).
pub(crate) fn goes_first_with_news<S: Stores>(state: &AppState<S>, path: &str, team: &TeamId) {
    if CLAIMS.contains(&path) {
        go_first_once(state.changes.any_since_now(team));
    }
}

/// The body of a call in the share. Where its next part is not here yet the call has no place while it waits: a server may
/// be slow to send it, or never send it all, after its key was checked.
struct Arriving(Body);

impl HttpBody for Arriving {
    type Data = Bytes;
    type Error = axum::Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, axum::Error>>> {
        let next = Pin::new(&mut self.0).poll_frame(cx);
        if next.is_pending() {
            let_go();
        }
        next
    }

    fn is_end_stream(&self) -> bool {
        self.0.is_end_stream()
    }

    fn size_hint(&self) -> SizeHint {
        self.0.size_hint()
    }
}

impl<S: Stores> AppState<S> {
    /// The control plane is stopping: every claim is answered now, those that wait for a place as those that wait for a
    /// change, and none is held again. They look once more for that, and wait for no place to do it.
    pub fn answer_claims(&self) {
        self.changes.close();
        self.database.claim_places.places.close();
        self.database.claim_places.reports.close();
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use weft_contracts::AGENT_ROUTES;

    use super::*;

    /// Whether what is called at `path` is in the share.
    pub(crate) fn has_a_share(path: &str) -> bool {
        CLAIMS.contains(&path) || REPORTS.contains(&path)
    }

    #[test]
    fn each_claim_an_agent_makes_is_in_the_share() {
        let claims: Vec<_> =
            AGENT_ROUTES.iter().map(|(_, path)| *path).filter(|path| path.ends_with("/claim")).collect();
        assert_eq!(claims, CLAIMS);
    }

    /// One listens, the uptime checks and the loops have a set of places each, and the claims theirs.
    #[test]
    fn one_connection_at_least_is_left_that_neither_claims_nor_loops_may_take() {
        for all in Shares::FEWEST..200 {
            let shares = Shares::of(all).unwrap();
            let (claims, loops) = (shares.claims() as usize, 2 * OfLoops::among(all).most());
            assert!(claims >= 1, "{shares:?}");
            assert!(1 + loops + claims < all as usize, "{shares:?}");
        }
    }
}
