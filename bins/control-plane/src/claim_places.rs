//! How many of the database's connections agents' claims may have at once, for work and for deliveries together
//! (decision 1412, `specs/tla/ClaimPlaces.tla`). A hundred servers ask for work all day, and each claim asks the database
//! some ten things: with every connection theirs to take, whoever opened a page waited in one line with them. A claim
//! past the share waits in memory, in the order they asked. **What a claim waits for that is not the database** it waits
//! for in `without_a_place`: a change, its team's lock, GitHub, a bucket.

use std::sync::Arc;

use axum::extract::{Request, State};
use axum::middleware::Next;
use axum::response::Response;
use tokio::sync::Semaphore;
use weft_adapter_postgres::{Places, Shares, in_places};

use crate::state::{AppState, Stores};

/// The calls that are claims.
const CLAIMS: [&str; 2] = ["/v1/agent/claim", "/v1/agent/deliveries/claim"];

/// The places of agents' claims at the database, each one connection. Clones share them.
#[derive(Debug, Clone)]
pub(crate) struct ClaimPlaces {
    pub(crate) places: Places,
    /// Their count, for a test to look at or to take some.
    #[cfg(test)]
    pub(crate) free: Arc<Semaphore>,
}

impl ClaimPlaces {
    pub(crate) fn among(shares: Shares) -> Self {
        let most = usize::try_from(shares.claims()).unwrap_or(Semaphore::MAX_PERMITS);
        let free = Arc::new(Semaphore::new(most));
        Self {
            places: Places::of(Arc::clone(&free)),
            #[cfg(test)]
            free,
        }
    }
}

impl Default for ClaimPlaces {
    /// What a control plane has that is told nothing of its database.
    fn default() -> Self {
        Self::among(Shares::default())
    }
}

/// Has a claim ask everything in the claims' places, its key's check too, and leaves every other call as it is.
pub(crate) async fn in_their_share<S: Stores>(
    State(state): State<AppState<S>>,
    request: Request,
    next: Next,
) -> Response {
    if !CLAIMS.contains(&request.uri().path()) {
        return next.run(request).await;
    }
    in_places(&state.database.claim_places.places, next.run(request)).await
}

impl<S: Stores> AppState<S> {
    /// The control plane is stopping: every claim is answered now, those that wait for a place as those that wait for a
    /// change, and none is held again. They look once more for that, and wait for no place to do it.
    pub fn answer_claims(&self) {
        self.changes.close();
        self.database.claim_places.places.close();
    }
}

#[cfg(test)]
mod tests {
    use weft_contracts::AGENT_ROUTES;

    use super::*;
    use crate::loop_places::Places as OfLoops;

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
