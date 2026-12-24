//! The folder uploads' sweep (decision 0096): every half minute, each upload due to go whatever its build is doing
//! (nobody deployed it within the hour, or its build never said it ended within a day) is removed, the bucket's
//! object first, then its record, so one the bucket would not let go of is found again at the next pass. Every
//! control plane runs it; two at once remove each upload once, since removing what is gone changes nothing. Each team's
//! go apart from every other's, and one whose bucket fails or keeps the sweep waiting is left for the next pass.

use std::collections::BTreeMap;
use std::time::Duration;

use weft_domain::{TeamId, Upload, UploadPlace};

use crate::side_by_side::each_team;
use crate::state::{AppState, Stores};

/// How often stale uploads are looked for.
pub const SWEEP_EVERY: Duration = Duration::from_secs(30);

/// The longest one pass waits on one team's bucket, for all it asks of it.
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
    let stale = state.uploads().stale().await.unwrap_or_else(|error| {
        tracing::error!(%error, "could not look for stale uploads");
        Vec::new()
    });
    let mut removed = 0;
    let mut in_buckets: BTreeMap<TeamId, Vec<Upload>> = BTreeMap::new();
    for upload in stale {
        // The control plane's own copy waits on no bucket.
        if upload.place == UploadPlace::Bucket {
            in_buckets.entry(upload.team.clone()).or_default().push(upload);
        } else if let Err(error) = state.uploads().remove(&upload, None::<&crate::buckets::Opened>).await {
            tracing::warn!(id = %upload.id, %error, "a stale upload is left for the next pass");
        } else {
            removed += 1;
        }
    }
    let swept = each_team(in_buckets.keys().cloned().collect(), |team| {
        let (state, uploads) = (state.clone(), in_buckets.get(&team).cloned().unwrap_or_default());
        async move {
            let mut went = 0;
            let swept = tokio::time::timeout(each, of_a_bucket(&state, &team, &uploads, &mut went)).await;
            let left = match swept {
                Ok(Ok(())) => None,
                Ok(Err(error)) => Some(error),
                Err(_) => Some(format!("its bucket took longer than {} s", each.as_secs())),
            };
            Ok((went, left))
        }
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

/// Removes `team`'s `uploads` from its bucket, counting in `went` as each goes. One its bucket does not let go of holds
/// up none after it, and is what this says at the end.
async fn of_a_bucket<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    uploads: &[Upload],
    went: &mut usize,
) -> Result<(), String> {
    let bucket = state.storage(team).open(&state.buckets).await.map_err(|e| e.to_string())?;
    let mut kept = Ok(());
    for upload in uploads {
        match state.uploads().remove(upload, bucket.as_ref()).await {
            Ok(()) => *went += 1,
            Err(error) => kept = Err(format!("{}: {error}", upload.id)),
        }
    }
    kept
}

#[cfg(test)]
#[path = "upload_sweep_tests.rs"]
mod tests;
