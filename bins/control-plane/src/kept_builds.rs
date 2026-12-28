//! A team's bucket, asked whether it holds the builds of apps that would move (decision 0071, `BooksWhatCanGo` in
//! `specs/tla/UnroutedMoves.tla`). It is opened with the first build asked for, and only then: a turn in which no app from
//! a folder would move reads no connection, opens no secret and asks the bucket nothing.

use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use tokio::sync::OnceCell;
use weft_application::{InBucket, KeptBuilds};
use weft_domain::TeamId;
use weft_domain::kept::KeptObject;
use weft_ports::ObjectStore;

use crate::buckets::Opened;
use crate::outside_time::OutsideTime;
use crate::state::{AppState, Stores};

/// The longest one turn, or one request, waits on a team's bucket for all it asks of it: the moves of every other team wait
/// behind it. Waiting for the database is not the bucket's.
const A_TURNS_TIME: Duration = Duration::from_secs(10);

/// `team`'s bucket for one turn of a loop, or one request.
pub struct TeamsBuilds<'a, S: Stores> {
    state: &'a AppState<S>,
    team: &'a TeamId,
    /// `Err` holds what is said in place of asking it.
    opened: OnceCell<Result<Opened, InBucket>>,
    time: OutsideTime,
}

impl<S: Stores> fmt::Debug for TeamsBuilds<'_, S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TeamsBuilds").field("team", self.team).finish_non_exhaustive()
    }
}

impl<S: Stores> TeamsBuilds<'_, S> {
    async fn open(&self) -> Result<Opened, InBucket> {
        match self.state.storage(self.team).open(&self.state.buckets).await {
            Ok(bucket) => bucket.ok_or(InBucket::NoBucket),
            Err(error) => {
                tracing::warn!(team = %self.team, %error, "a team's bucket cannot be opened to look for a build");
                Err(InBucket::Unknown)
            }
        }
    }

    async fn ask(&self, build: &KeptObject) -> InBucket {
        let bucket = match self.opened.get_or_init(|| self.open()).await {
            Ok(bucket) => bucket,
            Err(instead) => return *instead,
        };
        // Read, as the server it moves to will, by the one permission every connected key was seen to have; and no further
        // than its first byte.
        let key = build.key();
        let why = match self.time.spend(bucket.get_at_most(&key, 0)).await {
            Ok(Ok(None)) => return InBucket::NotYet,
            Ok(Ok(Some(_))) => return InBucket::Held,
            Ok(Err(larger)) if larger.is_too_long(0) => return InBucket::Held,
            Ok(Err(error)) => error.to_string(),
            Err(late) => format!("the bucket {late}"),
        };
        tracing::warn!(team = %self.team, %key, why, "a team's bucket cannot be asked for a build");
        InBucket::Unknown
    }
}

impl<S: Stores> KeptBuilds for TeamsBuilds<'_, S> {
    fn holds<'a>(&'a self, build: &'a KeptObject) -> Pin<Box<dyn Future<Output = InBucket> + Send + 'a>> {
        Box::pin(self.ask(build))
    }
}

impl<S: Stores> AppState<S> {
    /// What every move of `team`'s apps asks before it is booked. One for each turn or request: it has only so long in all.
    pub fn kept_builds<'a>(&'a self, team: &'a TeamId) -> TeamsBuilds<'a, S> {
        TeamsBuilds { state: self, team, opened: OnceCell::new(), time: OutsideTime::of(A_TURNS_TIME) }
    }
}

#[cfg(test)]
#[path = "kept_builds_tests.rs"]
mod tests;
