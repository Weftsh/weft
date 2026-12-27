//! The folder uploads' sweep (decision 0096): every half minute, each upload due to go whatever its build is doing
//! (nobody deployed it within the hour, or its build never said it ended within a day) is removed, the bucket's
//! object first, then its record, so one the bucket would not let go of is found again at the next pass. Every
//! control plane runs it; two at once remove each upload once, since removing what is gone changes nothing. Each team's
//! go apart from every other's, and one whose bucket fails or keeps the sweep waiting is left for the next pass. All it
//! asks the database it asks in the places the loops share, and it holds none while a bucket is asked (decision 1288).

use std::collections::BTreeMap;
use std::time::Duration;

use tokio::time::{Instant, timeout};
use weft_domain::{TeamId, Upload, UploadPlace};

use crate::side_by_side::each_team;
use crate::state::{AppState, Stores};

/// How often stale uploads are looked for.
pub const SWEEP_EVERY: Duration = Duration::from_secs(30);

/// The longest one pass waits on one team's bucket, for all it asks of it. Waiting for the database is not the bucket's.
const A_TEAMS_TIME: Duration = Duration::from_secs(20);

pub async fn run<S: Stores>(state: AppState<S>) {
    loop {
        tokio::time::sleep(SWEEP_EVERY).await;
        sweep(&state).await;
    }
}

/// One pass: how many uploads went.
pub async fn sweep<S: Stores>(state: &AppState<S>) -> usize {
    sweep_within(state, A_TEAMS_TIME).await
}

/// One pass, waiting no longer than `each` on any one team's bucket.
async fn sweep_within<S: Stores>(state: &AppState<S>, each: Duration) -> usize {
    let places = &state.database.loop_places;
    let stale = places.ask(state.uploads().stale()).await.unwrap_or_else(|error| {
        tracing::error!(%error, "could not look for stale uploads");
        Vec::new()
    });
    let mut removed = 0;
    let mut in_buckets: BTreeMap<TeamId, Vec<Upload>> = BTreeMap::new();
    for upload in stale {
        // The control plane's own copy waits on no bucket.
        if upload.place == UploadPlace::Bucket {
            in_buckets.entry(upload.team.clone()).or_default().push(upload);
        } else if let Err(error) = places.ask(state.uploads().forget(&upload)).await {
            tracing::warn!(id = %upload.id, %error, "a stale upload is left for the next pass");
        } else {
            removed += 1;
        }
    }
    let swept = each_team(in_buckets.keys().cloned().collect(), |team| {
        let (state, uploads) = (state.clone(), in_buckets.get(&team).cloned().unwrap_or_default());
        async move { Ok(of_a_bucket(&state, &team, &uploads, each).await) }
    });
    for (team, swept) in swept.await {
        let (went, left) = swept.unwrap_or_else(|error| (0, Some(error)));
        removed += went;
        if let Some(error) = left {
            say_left(&team, &error);
        }
    }
    removed
}

fn say_left(team: &TeamId, error: &str) {
    tracing::warn!(%team, error, "a team's stale uploads are left for the next pass");
}

/// Removes `team`'s `uploads` from its bucket, waiting no longer than `each` on it in all: how many went, and why others
/// are left. One its bucket does not let go of holds up none after it.
async fn of_a_bucket<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    uploads: &[Upload],
    each: Duration,
) -> (usize, Option<String>) {
    let places = &state.database.loop_places;
    let bucket = match places.ask(state.storage(team).open(&state.buckets)).await {
        Ok(bucket) => bucket,
        Err(error) => return (0, Some(error.to_string())),
    };
    let (mut went, mut kept, mut time) = (0, None, each);
    for upload in uploads {
        let asked = Instant::now();
        let Ok(let_go) = timeout(time, state.uploads().let_go(upload, bucket.as_ref())).await else {
            return (went, Some(format!("its bucket took longer than {} s", each.as_secs())));
        };
        time = time.saturating_sub(asked.elapsed());
        let gone = match let_go {
            Ok(()) => places.ask(state.uploads().forget(upload)).await,
            Err(error) => Err(error),
        };
        match gone {
            Ok(()) => went += 1,
            Err(error) => kept = Some(format!("{}: {error}", upload.id)),
        }
    }
    (went, kept)
}

#[cfg(test)]
#[path = "upload_sweep_tests.rs"]
mod tests;
