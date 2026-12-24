//! Rows written for a project after it was deleted (decision 0193): a push's deploy, a variable set or a domain added
//! that read the project just before it went. Every ten minutes they are deleted, for each project deleted within the
//! last day. A placement, a move or a spread is never among them: the store refuses it. Every control plane runs this,
//! and two at once delete each row once.

use std::time::Duration;

use crate::project_deletion::DeleteProject;
use crate::state::{AppState, Stores};

/// How often they are looked for: they harm nobody meanwhile, a name held or a job no server claims.
pub const LOOK_EVERY: Duration = Duration::from_secs(600);

pub async fn run<S: Stores>(state: AppState<S>) {
    loop {
        tokio::time::sleep(LOOK_EVERY).await;
        if let Err(error) = <S as DeleteProject>::clear_left_behind(&state).await {
            eprintln!("deleted projects: what was written for them since is left for the next pass: {error}");
        }
    }
}
