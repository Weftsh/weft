//! The folder uploads' sweep (decision 0096): every half minute, each upload due to go whatever its build is doing
//! (nobody deployed it within the hour, or its build never said it ended within a day) is removed, the bucket's
//! object first, then its record, so one the bucket would not let go of is found again at the next pass. Every
//! control plane runs it; two at once remove each upload once, since removing what is gone changes nothing.

use std::time::Duration;

use crate::state::{AppState, Stores};

/// How often stale uploads are looked for.
pub const SWEEP_EVERY: Duration = Duration::from_secs(30);

pub async fn run<S: Stores>(state: AppState<S>) {
    loop {
        tokio::time::sleep(SWEEP_EVERY).await;
        sweep(&state).await;
    }
}

/// One pass: how many uploads went.
pub async fn sweep<S: Stores>(state: &AppState<S>) -> usize {
    let stale = match state.uploads().stale().await {
        Ok(stale) => stale,
        Err(error) => {
            eprintln!("uploads: could not look for stale ones: {error}");
            return 0;
        }
    };
    let mut removed = 0;
    for upload in stale {
        let bucket = match state.storage(&upload.team).open(&state.buckets).await {
            Ok(bucket) => bucket,
            Err(error) => {
                eprintln!("uploads: {} is left for the next pass: {error}", upload.id);
                continue;
            }
        };
        match state.uploads().remove(&upload, bucket.as_ref()).await {
            Ok(()) => removed += 1,
            Err(error) => eprintln!("uploads: {} is left for the next pass: {error}", upload.id),
        }
    }
    removed
}
