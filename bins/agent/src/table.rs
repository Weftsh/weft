//! The routing table this server has, and when it is read (decision 0043): at the start of every turn, unless the claim
//! before said that it is still the one, and beside a job (`claimed`). Whenever no claim is held with it, whatever the
//! agent does and however long that takes, a loop of its own reads it every two seconds where nobody else has
//! (`specs/tla/HeldClaim.tla`, `SyncWhileGoingOver`): how long an app takes to start, to listen or to stop never
//! decides when the router learns of a change.

use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use weft_contracts::{ApiError, ErrorCode, RoutingTable};

use crate::claimed::FOLLOWED_EVERY;
use crate::kept_file::read_if_there;
use crate::not_yet::{self, NotYet};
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
    /// Held while a table is written, fetched just now or the last one again, with what is known of it. Whoever holds
    /// this asks for no turn over the apps: such a turn holds it too.
    writing: Mutex<()>,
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
    /// The table on disk was written while a pass over the apps was under way, so not all of it may be served yet
    /// (`not_yet`): the next pass writes it again before it begins.
    in_part: bool,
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

    fn write(&self) -> MutexGuard<'_, ()> {
        self.writing.lock().unwrap_or_else(PoisonError::into_inner)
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
                seen.working = false;
            }
        }
    }

    /// Whether the last read worked.
    pub(crate) fn is_read(&self) -> bool {
        !self.seen().failed
    }

    /// Whether the loop beside all else is to read, it being `now`, on an agent that polls every `poll`.
    fn due(&self, poll: Duration, now: Instant) -> bool {
        let seen = self.seen();
        let every = if seen.failed { poll.max(FOLLOWED_EVERY) } else { FOLLOWED_EVERY };
        let every = if seen.failed || seen.working { every + OTHERS_FIRST } else { every };
        !seen.held() && seen.at.is_some_and(|at| now.saturating_duration_since(at) >= every)
    }
}

/// The routing table last written in `data_dir`, if there is one and it can be read.
pub(crate) fn last_routes(data_dir: &Path) -> Option<RoutingTable> {
    let path = data_dir.join("routes.json");
    let held = read_if_there(&path).unwrap_or_else(|error| {
        tracing::warn!(path = %path.display(), %error, "cannot read the routing table last written here");
        None
    });
    serde_json::from_slice(&held?).ok()
}

impl Agent {
    /// The routing table last written, if there is one.
    pub(crate) fn last_routes(&self) -> Option<RoutingTable> {
        crate::last_routes(&self.config.data_dir)
    }

    /// `sync` with the table this server has: the one its last claim was held with until the hold ran out, which the
    /// control plane compared, or one read since the apps were gone over. The next claim says which one it has
    /// (decision 0043).
    pub(crate) fn sync_as_it_stands(&self) -> Result<(), ApiError> {
        self.keep_to(self.asked_routes().map_or_else(|| self.refresh_routes(false), Ok))
    }

    /// Writes the table the claim loop is about to go over the apps with, all of it, once no other pass over them is
    /// under way. Its next claim carries that table's `ETag`. With none `fetched`, it goes over them as the house-keeping
    /// does.
    pub(crate) fn table_for_a_turn(&self, fetched: Result<RoutingTable, ApiError>) -> Result<(), ApiError> {
        if let Err(error) = fetched {
            self.table_for_the_house();
            return Err(error);
        }
        let between = self.apps.between_passes();
        let _writing = self.table.write();
        if let Some(asked) = self.asked_routes() {
            self.write_routes(&asked, Reader::Turn, Some(&between))?;
        }
        let mut seen = self.table.seen();
        seen.gone_over = seen.tag.clone();
        Ok(())
    }

    /// Writes what a read left out while a pass over the apps was under way, before the loop that keeps house begins the
    /// next, which waits for nobody. An app that is to leave goes on waiting for the claim loop, or for the job's thread
    /// while one runs.
    pub(crate) fn table_for_the_house(&self) {
        if !self.table.seen().in_part {
            return;
        }
        let Some(between) = self.apps.between_passes_if_free() else { return };
        let _writing = self.table.write();
        let reader = if self.table.seen().working { Reader::Job } else { Reader::Beside };
        let written =
            self.asked_routes().map_or(Ok(()), |asked| self.write_routes(&asked, reader, Some(&between)));
        if let Err(error) = written {
            tracing::warn!(error = %error.message, "the routing table was not written whole, trying again");
        }
    }

    /// Goes over the apps once more where the table was read since they were, so what it names runs, and is asked to be
    /// reported, before a claim is held. Once: a table that moves on and on keeps no claim from being made, and the claim says
    /// which table the apps were gone over with, so a newer one is its answer.
    pub(crate) fn go_over_what_moved(&self) -> Result<(), ApiError> {
        let moved = {
            // A table on disk is never taken for the one before it (`specs/tla/TableTag.tla`).
            let _writing = self.table.write();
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
        if !self.table.due(self.config.poll, Instant::now()) {
            return;
        }
        let _taking = self.table.take();
        // Read by another while this waited for its turn.
        if !self.table.due(self.config.poll, Instant::now()) {
            return;
        }
        let failing = self.table.seen().failed;
        if let Err(error) = self.fetch(Reader::Beside)
            && !failing
        {
            tracing::warn!(error = %error.message, "the routing table was not read, trying again");
        }
    }

    /// The same at once, for whoever is not to go by the last one (`stopped`).
    pub(crate) fn read_again(&self) -> Result<(), ApiError> {
        let _taking = self.table.take();
        self.fetch(Reader::Beside).map(drop)
    }

    /// Its caller holds `taking`.
    fn fetch(&self, reader: Reader) -> Result<RoutingTable, ApiError> {
        let read = self.client.routes().map_err(unread::said);
        let _writing = self.table.write();
        let read = read.and_then(|(asked, tag)| {
            let asked = unread::known(asked, || self.asked_routes());
            // Held until it is written: no pass over the apps begins with the table before.
            let between = self.apps.between_passes_if_free();
            self.write_routes(&asked, reader, between.as_ref()).map(|()| (asked, tag))
        });
        self.table.read(reader, read.as_ref().ok().map(|(_, tag)| tag.clone()));
        read.map(|(asked, _)| asked)
    }

    /// Writes `asked` for the router, as `refresh_routes` says: whole `between` two passes over the apps, and else what
    /// is served of it until the next (`not_yet`). Its caller holds `writing`.
    fn write_routes(
        &self,
        asked: &RoutingTable,
        reader: Reader,
        between: Option<&MutexGuard<'_, ()>>,
    ) -> Result<(), ApiError> {
        // Asked once the table is there: a job may have begun while it was fetched.
        let working = match reader {
            Reader::Turn => false,
            Reader::Job => true,
            Reader::Beside => self.table.seen().working,
        };
        let starts = between.is_none();
        let before = self.last_routes().unwrap_or_default();
        let mut table = self.take_routes(asked, working);
        let not_yet = NotYet { starts, leaves: starts || reader == Reader::Beside };
        not_yet::hold(&mut table, &before, not_yet, |route| self.answers(route));
        let written = std::fs::create_dir_all(&self.config.data_dir).and_then(|()| {
            let json = serde_json::to_vec_pretty(&table).map_err(std::io::Error::other)?;
            let temp = self.config.data_dir.join(".routes.json.tmp");
            std::fs::write(&temp, json)?;
            std::fs::rename(&temp, self.config.data_dir.join("routes.json"))
        });
        // Not Internal: a full disk is no reason to ask for a release, which it could not hold either (`unread`).
        written
            .map_err(|e| ApiError::new(ErrorCode::Unavailable, format!("cannot write routes.json: {e}")))?;
        self.table.seen().in_part = starts;
        edge::write_addresses(&self.config.data_dir, asked.edge.as_ref());
        Ok(())
    }
}

#[cfg(test)]
#[path = "table_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "following_tests.rs"]
mod following;

#[cfg(test)]
#[path = "not_yet_tests.rs"]
mod not_yet_tests;
