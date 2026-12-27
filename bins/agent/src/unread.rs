//! A routing table this agent cannot read: one with a value it does not know, from a control plane newer than it is, or
//! larger than it reads. Its apps run on by the last table, and it does no work, as before;
//! but it asks for word of a release, as the release that reads the table is told of only in a claim's answer: an agent
//! that claimed nothing until it had read its table would never be told, and only installing it again by hand would
//! end it.

use std::sync::PoisonError;
use std::time::{Duration, Instant};

use weft_contracts::{ApiError, ErrorCode, HostRoute, MAX_HOLD_SECONDS, RouteEnvironment, RoutingTable};

use crate::{Agent, Turn, client};

/// How often it asks, while the table is read again every few seconds: as often as a claim held to its end.
const ASK_EVERY: Duration = Duration::from_secs(MAX_HOLD_SECONDS);

/// `error` from reading the routing table, saying so where only the parser's own words would be read.
pub(crate) fn said(error: ApiError) -> ApiError {
    match error.code {
        ErrorCode::Internal => {
            ApiError::new(ErrorCode::Internal, format!("cannot read its routing table: {}", error.message))
        }
        _ => error,
    }
}

/// `table` with each route of an environment this release does not know as its host had it in the `last` table, or
/// without it: an app is not stopped for a word added to its route, nor is anything run or served by a guess at one.
pub(crate) fn known(mut table: RoutingTable, last: impl FnOnce() -> Option<RoutingTable>) -> RoutingTable {
    let unknown = |route: &HostRoute| route.environment == RouteEnvironment::Unknown;
    if !table.every_route().any(unknown) {
        return table;
    }
    let last = last().unwrap_or_default();
    let kept = |routes: Vec<HostRoute>, last: &[HostRoute]| {
        let as_before = |route: HostRoute| {
            if !unknown(&route) {
                return Some(route);
            }
            let before = last.iter().find(|before| before.host == route.host).cloned();
            let host = route.host;
            if before.is_some() {
                tracing::warn!(
                    host,
                    "this agent does not know a host's environment, so it goes on as it was: update the agent"
                );
            } else {
                tracing::warn!(
                    host,
                    "this agent does not know a host's environment, so it is not served: update the agent"
                );
            }
            before
        };
        routes.into_iter().filter_map(as_before).collect()
    };
    table.routes = kept(std::mem::take(&mut table.routes), &last.routes);
    table.private = kept(std::mem::take(&mut table.private), &last.private);
    table
}

impl Agent {
    /// The turn after the routing table could not be taken, for `error`: asks for word of a release, now and then, and
    /// for nothing else.
    ///
    /// Never while the control plane is what fails, as the claim would meet the same; nor where the table could not be
    /// written, as no release mends a full disk, and one that could not be taken there would stop every other server's.
    /// Only a table it cannot read is `Internal`. Nor by a release on trial: it
    /// goes back by itself once it has gone five minutes with no claim answered, and one that cannot read its table is
    /// what a trial is there to find.
    pub(crate) fn ask_for_a_release(&self, error: ApiError) -> Result<Turn, ApiError> {
        if error.code != ErrorCode::Internal || self.releases.on_trial().is_some() || !self.due() {
            return Err(error);
        }
        let claimed = self.client.claim_unread(&error.message, self.releases.went_back())?;
        self.told_of_lines(claimed.lines_from);
        if let Some(update) = claimed.update {
            return Ok(Turn::Update(update));
        }
        // A control plane from before `routes_unread` hands it a job all the same: failed at once, saying why, where it
        // would otherwise wait out its lease.
        if let Some(job) = claimed.job {
            let why = format!("this server's agent {}", error.message);
            self.client.report(&job.id, &Err(why), client::Ending::default())?;
        }
        Err(error)
    }

    fn due(&self) -> bool {
        let mut asked = self.asked_unread.lock().unwrap_or_else(PoisonError::into_inner);
        let due = asked.is_none_or(|at| at.elapsed() >= ASK_EVERY);
        if due {
            *asked = Some(Instant::now());
        }
        due
    }
}

#[cfg(test)]
#[path = "unread_tests.rs"]
mod tests;
