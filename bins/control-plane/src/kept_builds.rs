//! A team's bucket, asked whether it holds the builds of apps that would move (decision 0071, `BooksWhatCanGo` in
//! `specs/tla/UnroutedMoves.tla`). It is opened with the first builds asked for, and only then: a turn in which no app from
//! a folder would move reads no connection, opens no secret and asks the bucket nothing.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use futures_util::{StreamExt, stream};
use tokio::sync::OnceCell;
use weft_adapter_postgres::without_a_place;
use weft_application::{InBucket, KeptBuilds, Says};
use weft_domain::kept::KeptObject;
use weft_domain::{ObjectKey, TeamId};
use weft_ports::{ObjectStore, StoreError};

use crate::buckets::Opened;
use crate::outside_time::OutsideTime;
use crate::state::{AppState, Stores};

/// The longest one turn, or one request, waits on a team's bucket for all it asks of it: the moves of every other team wait
/// behind it. Waiting for the database is not the bucket's.
const A_TURNS_TIME: Duration = Duration::from_secs(10);

/// How many builds a bucket is asked for at once. One after another, fifty at 200 ms each were more than a turn's time,
/// however often it was tried again; so are some three hundred now. Fewer than one team's turns at its bucket
/// (`EACH_TEAM`), so that what else it asks of it still gets one.
const AT_ONCE: usize = 6;

/// `team`'s bucket for one turn of a loop, or one request.
pub struct TeamsBuilds<'a, S: Stores> {
    state: &'a AppState<S>,
    team: &'a TeamId,
    /// `Err` holds what is said in place of asking it.
    opened: OnceCell<Result<Opened, InBucket>>,
    /// The builds it was seen to hold, which it is not asked for again: a move asks as it is booked for what was asked
    /// before, and a slow bucket has no time for it twice.
    // It is dropped with the turn or the request, and holds one team's builds.
    // ast-grep-ignore: map-that-only-grows
    held: Mutex<BTreeSet<ObjectKey>>,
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

    async fn ask(&self, builds: &[KeptObject]) -> Vec<InBucket> {
        let bucket = match self.opened.get_or_init(|| self.open()).await {
            Ok(bucket) => bucket,
            Err(instead) => return vec![*instead; builds.len()],
        };
        let keys: Vec<ObjectKey> = builds.iter().map(KeptObject::key).collect();
        let held = self.held.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let unasked: BTreeSet<ObjectKey> = keys.iter().filter(|key| !held.contains(*key)).cloned().collect();
        let mut said: BTreeMap<ObjectKey, InBucket> =
            held.into_iter().map(|key| (key, InBucket::Held)).collect();
        if !unasked.is_empty() {
            self.look_for(bucket, unasked, &mut said).await;
        }
        keys.iter().map(|key| said.get(key).copied().unwrap_or(InBucket::Unknown)).collect()
    }

    /// Asks `bucket` for `builds`, and adds what it says of each to `said`: nothing of one it did not answer for.
    async fn look_for(
        &self,
        bucket: &Opened,
        builds: BTreeSet<ObjectKey>,
        said: &mut BTreeMap<ObjectKey, InBucket>,
    ) {
        let mut why = None;
        let asked = async {
            // Read, as the server it moves to will, by the one permission every connected key was seen to have; and no
            // further than its first byte.
            let look = |key: ObjectKey| async move { (bucket.get_at_most(&key, 0).await, key) };
            let mut answers = stream::iter(builds).map(look).buffer_unordered(AT_ONCE);
            while let Some((answer, key)) = answers.next().await {
                match holds(answer) {
                    Ok(holds) => {
                        said.insert(key, holds);
                    }
                    Err(error) => why = Some(error.to_string()),
                }
            }
        };
        if let Err(late) = without_a_place(self.time.spend(asked)).await {
            why = Some(format!("the bucket {late}"));
        }
        let held = said.iter().filter(|(_, says)| **says == InBucket::Held).map(|(key, _)| key.clone());
        self.held.lock().unwrap_or_else(PoisonError::into_inner).extend(held);
        if let Some(why) = why {
            tracing::warn!(team = %self.team, why, "a team's bucket cannot be asked for every build that would move");
        }
    }
}

fn holds(answer: Result<Option<Vec<u8>>, StoreError>) -> Result<InBucket, StoreError> {
    match answer {
        Ok(None) => Ok(InBucket::NotYet),
        Ok(Some(_)) => Ok(InBucket::Held),
        Err(larger) if larger.is_too_long(0) => Ok(InBucket::Held),
        Err(error) => Err(error),
    }
}

impl<S: Stores> KeptBuilds for TeamsBuilds<'_, S> {
    fn hold<'a>(&'a self, builds: &'a [KeptObject]) -> Says<'a> {
        Box::pin(self.ask(builds))
    }
}

impl<S: Stores> AppState<S> {
    /// What every move of `team`'s apps asks before it is booked. One for each turn or request: it has only so long in all.
    pub fn kept_builds<'a>(&'a self, team: &'a TeamId) -> TeamsBuilds<'a, S> {
        let (opened, held) = (OnceCell::new(), Mutex::default());
        TeamsBuilds { state: self, team, opened, held, time: OutsideTime::of(A_TURNS_TIME) }
    }
}

#[cfg(test)]
#[path = "kept_builds_tests.rs"]
mod tests;
