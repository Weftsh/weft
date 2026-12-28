//! What the deploys that wait for memory say: whether their app moves first, or why it stays. Asked of what the moves
//! loop asks (`weft_application::MemoryAnswers`), with what it reads.

use std::collections::BTreeMap;

use weft_application::{App, MemoryAnswers, Pinned, ShortApp, WhereTo};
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
    let builds = state.builds_kept(state.has_bucket(team).await);
    let answers = MemoryAnswers { team, to, servers: &*state.servers, builds: &builds, pinned, down, now };
    for app in short {
        said.insert(app.app(), answers.said(app, new).await?);
    }
    Ok(said)
}
