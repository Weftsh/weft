//! The routing table this server has, and when it is read (decision 0043): at the start of every turn, unless the claim
//! before said that it is still the one, and beside a job (`claimed`). Whenever no claim is held with it, whatever the
//! agent does and however long that takes, a loop of its own reads it every two seconds where nobody else has
//! (`specs/tla/HeldClaim.tla`, `SyncWhileGoingOver`): how long an app takes to start, to listen or to stop never
//! decides when the router learns of a change.

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use weft_contracts::{ApiError, ErrorCode, HostRoute, RouteMove, RoutingTable};

use crate::claimed::FOLLOWED_EVERY;
use crate::{Agent, edge, unread};

/// How often the loop that reads the table beside everything else looks whether to.
pub(crate) const LOOKED_AT_EVERY: Duration = Duration::from_millis(100);

/// How much longer that loop waits where another is about to read: beside a job, and before the claim loop tries again
/// after a read that failed.
const OTHERS_FIRST: Duration = Duration::from_millis(300);

/// What is known of the routing table on this server's disk.
#[derive(Debug, Default)]
pub(crate) struct Known {
    /// Held while a table is fetched and written, so an older one never lands over a newer.
    pub(crate) taking: Mutex<()>,
    seen: Mutex<Seen>,
}

#[derive(Debug, Default)]
struct Seen {
    /// The `ETag` of the table last written.
    tag: Option<String>,
    /// That of the one the claim loop last wrote and went over the apps with, which its claims carry.
    gone_over: Option<String>,
    /// That of the one a claim is held with now.
    claimed: Option<String>,
    /// When a read last ended, or a claim held with the table on disk. None until the claim loop has tried.
    at: Option<Instant>,
    /// The last read failed.
    failed: bool,
    /// A job runs, or did, and the claim loop has read no table since: what it makes is not to be routed yet.
    working: bool,
}

/// Who reads the table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reader {
    /// The claim loop, which then goes over the apps with it.
    Turn,
    /// The thread beside a job.
    Job,
    /// The loop beside all else.
    Beside,
}

impl Seen {
    /// Whether a claim is held with the table on disk: a newer one is then an answer to it. One that carries another
    /// table, as when this one was read since, says nothing of this one.
    fn held(&self) -> bool {
        self.claimed.is_some() && self.claimed == self.tag
    }
}

impl Known {
    fn seen(&self) -> MutexGuard<'_, Seen> {
        self.seen.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn take(&self) -> MutexGuard<'_, ()> {
        self.taking.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A job begins.
    pub(crate) fn job_begins(&self) {
        self.seen().working = true;
    }

    /// The `ETag` a claim made now carries.
    pub(crate) fn gone_over(&self) -> Option<String> {
        self.seen().gone_over.clone()
    }

    /// Makes `claim`, held with a table where it `holds` one.
    pub(crate) fn claimed_with<T>(&self, holds: Option<&(u64, String)>, claim: impl FnOnce() -> T) -> T {
        self.seen().claimed = holds.map(|(_, tag)| tag.clone());
        let claimed = claim();
        let mut seen = self.seen();
        // The control plane compared the two until now.
        if seen.held() {
            seen.at = Some(Instant::now());
        }
        seen.claimed = None;
        claimed
    }

    /// `reader`'s read ended, with the table of this `ETag` written, or failed: the first too, or none would be due for as
    /// long as the claim loop then waits for an app.
    fn read(&self, reader: Reader, written: Option<Option<String>>) {
        let mut seen = self.seen();
        seen.failed = written.is_none();
        seen.at = Some(Instant::now());
        if let Some(tag) = written {
            seen.tag = tag;
            if reader == Reader::Turn {
                (seen.gone_over, seen.working) = (seen.tag.clone(), false);
            }
        }
    }

    /// Whether the loop beside all else is to read now, on an agent that polls every `poll`.
    fn due(&self, poll: Duration) -> bool {
        let seen = self.seen();
        let every = if seen.failed { poll.max(FOLLOWED_EVERY) } else { FOLLOWED_EVERY };
        let every = if seen.failed || seen.working { every + OTHERS_FIRST } else { every };
        !seen.held() && seen.at.is_some_and(|at| at.elapsed() >= every)
    }
}

impl Agent {
    /// `sync` with the table this server has: the one its last claim was held with until the hold ran out, which the
    /// control plane compared, or one read since the apps were gone over. The next claim says which one it has
    /// (decision 0043).
    pub(crate) fn sync_as_it_stands(&self) -> Result<(), ApiError> {
        let written = {
            let _taking = self.table.take();
            self.asked_routes().map(|asked| {
                self.write_routes(&asked, Reader::Turn).map(|()| {
                    let mut seen = self.table.seen();
                    seen.gone_over = seen.tag.clone();
                    asked
                })
            })
        };
        self.keep_to(written.unwrap_or_else(|| self.refresh_routes(false)))
    }

    /// Goes over the apps once more where the table was read since they were, so what it names runs and is reported
    /// before a claim is held. Once: a table that moves on and on keeps no claim from being made, and the claim says
    /// which table the apps were gone over with, so a newer one is its answer.
    pub(crate) fn go_over_what_moved(&self) -> Result<(), ApiError> {
        let moved = {
            let seen = self.table.seen();
            seen.gone_over != seen.tag
        };
        if moved { self.sync_as_it_stands() } else { Ok(()) }
    }

    /// Writes the control plane's routing table to `<data>/routes.json` for the router, as far as this server can
    /// serve it (`unbuilt`), atomically, so the router never reads half a file. If the control plane cannot be
    /// reached, the last table stays, and the router keeps serving it. `working` says a job runs meanwhile.
    pub(crate) fn refresh_routes(&self, working: bool) -> Result<RoutingTable, ApiError> {
        let _taking = self.table.take();
        self.fetch(if working { Reader::Job } else { Reader::Turn })
    }

    /// The same for the loop beside all else, where no claim is held with the table and nobody read it for two
    /// seconds. One that fails is said once until one works again, and left to the next.
    pub(crate) fn read_if_due(&self) {
        if !self.table.due(self.config.poll) {
            return;
        }
        let _taking = self.table.take();
        // Read by another while this waited for its turn.
        if !self.table.due(self.config.poll) {
            return;
        }
        let failing = self.table.seen().failed;
        if let Err(error) = self.fetch(Reader::Beside)
            && !failing
        {
            tracing::warn!(error = %error.message, "the routing table was not read, trying again");
        }
    }

    /// Its caller holds `taking`.
    fn fetch(&self, reader: Reader) -> Result<RoutingTable, ApiError> {
        let read = self.client.routes().map_err(unread::said).and_then(|(asked, tag)| {
            let asked = unread::known(asked, || self.asked_routes());
            self.write_routes(&asked, reader).map(|()| (asked, tag))
        });
        self.table.read(reader, read.as_ref().ok().map(|(_, tag)| tag.clone()));
        read.map(|(asked, _)| asked)
    }

    /// Writes `asked` for the router, as `refresh_routes` says. Its caller holds `taking`.
    fn write_routes(&self, asked: &RoutingTable, reader: Reader) -> Result<(), ApiError> {
        // Asked once the table is there: a job may have begun while it was fetched.
        let working = match reader {
            Reader::Turn => false,
            Reader::Job => true,
            Reader::Beside => self.table.seen().working,
        };
        let before = (reader == Reader::Beside).then(|| self.last_routes()).flatten();
        let mut table = self.take_routes(asked, working);
        if let Some(before) = before {
            serve_until_let_go(&mut table, &before);
        }
        let written = std::fs::create_dir_all(&self.config.data_dir).and_then(|()| {
            let json = serde_json::to_vec_pretty(&table).map_err(std::io::Error::other)?;
            let temp = self.config.data_dir.join(".routes.json.tmp");
            std::fs::write(&temp, json)?;
            std::fs::rename(&temp, self.config.data_dir.join("routes.json"))
        });
        // Not Internal: a full disk is no reason to ask for a release, which it could not hold either (`unread`).
        written
            .map_err(|e| ApiError::new(ErrorCode::Unavailable, format!("cannot write routes.json: {e}")))?;
        edge::write_addresses(&self.config.data_dir, asked.edge.as_ref());
        Ok(())
    }
}

/// Leaves each app of `table` that now is to leave this server served here as in `before`, until the claim loop comes to
/// it. The router holds a leaving app's visitors until it has stopped and the control plane was told (decision 0071),
/// which only the claim loop does: held from now on, they would wait for whatever that loop waits for.
fn serve_until_let_go(table: &mut RoutingTable, before: &RoutingTable) {
    let leaves = |route: &&mut HostRoute| matches!(route.moving, Some(RouteMove::Leaving { .. }));
    for route in table.routes.iter_mut().chain(&mut table.private).filter(leaves) {
        let same = |was: &&HostRoute| {
            (&was.host, &was.project, &was.revision) == (&route.host, &route.project, &route.revision)
                && was.moving.as_ref().is_none_or(RouteMove::serves_here)
        };
        if let Some(was) = before.every_route().find(same) {
            route.moving.clone_from(&was.moving);
        }
    }
}

#[cfg(test)]
#[path = "table_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "following_tests.rs"]
mod following;
