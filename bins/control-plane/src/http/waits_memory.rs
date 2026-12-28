//! What the deploys that wait for memory say: whether their app moves first, or why it stays. Asked of what the moves
//! loop asks (`weft_application::MemoryAnswers`), with what it reads, but for whether the bucket holds a build.

use std::collections::BTreeMap;

use weft_application::{App, InBucket, MemoryAnswers, Pinned, ShortApp, WhereTo};
use weft_domain::abuse::Takedown;
use weft_domain::{TeamId, Timestamp};

use super::failure::Failure;
use crate::state::{AppState, Stores};

/// What a deploy of each of `short`, apps of `team`, says, where a server that Weft would add has what `new` says. For
/// none, nothing is read.
pub(super) async fn said<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    (to, short, new): (&WhereTo, &[ShortApp], Option<weft_domain::memory_moves::NewServerMemory>),
    (pinned, down): (&Pinned, &[Takedown]),
    now: Timestamp,
) -> Result<BTreeMap<App, String>, Failure> {
    let mut said = BTreeMap::new();
    if short.is_empty() {
        return Ok(said);
    }
    // By whether there is a bucket alone: a list of deploys, read again and again, asks none. The move itself does.
    let bucket = match state.has_bucket(team).await {
        Some(true) => InBucket::Held,
        Some(false) => InBucket::NoBucket,
        None => InBucket::Unknown,
    };
    let builds = state.builds_kept(&bucket);
    let answers = MemoryAnswers { team, to, servers: &*state.servers, builds: &builds, pinned, down, now };
    for app in short {
        said.insert(app.app(), answers.said(app, new).await?);
    }
    Ok(said)
}
