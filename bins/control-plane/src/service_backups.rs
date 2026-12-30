//! The marketplace services whose schedule is due are backed up, looked for once a minute (decision 0214;
//! `specs/tla/ServiceOps.tla`), and a backup or a restore whose server never said how it ended is over at the next look.
//! Every control plane runs it; the store lets one of them begin a backup that is due.

use std::time::Duration;

use crate::state::{AppState, Stores};

/// How often they are looked for: as often as a schedule can name a time.
pub const LOOK_EVERY: Duration = Duration::from_secs(60);

pub async fn run<S: Stores>(state: AppState<S>) {
    loop {
        tokio::time::sleep(LOOK_EVERY).await;
        look(&state).await;
    }
}

/// One look. What fails is due still, and left for the next.
pub(crate) async fn look<S: Stores>(state: &AppState<S>) {
    let turns = state.marketplace().back_up_what_is_due().await.unwrap_or_else(|error| {
        tracing::error!(%error, "could not look for services whose backup is due");
        Vec::new()
    });
    for turn in turns {
        let (team, service) = (&turn.team, &turn.service);
        match turn.began {
            Ok(Some(backup)) => {
                tracing::info!(%team, %service, backup = %backup.id, "began a scheduled backup");
                // Its server makes it once its routing table says that there is something else to run.
                state.changes.announce(Some(team)).await;
            }
            Ok(None) => {}
            Err(error) => {
                tracing::error!(%team, %service, %error, "a service's scheduled backup did not begin");
            }
        }
    }
}
