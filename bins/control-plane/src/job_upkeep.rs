//! Background jobs' upkeep (decision 0057): every ten minutes, the done jobs kept a week and the dead ones kept
//! thirty days are dropped, and so are the answers kept under idempotency keys for a day (decision 0031). Every control
//! plane runs it; two at once drop each once, since a drop of what is already gone changes nothing.

use std::time::Duration;

use weft_ports::BackgroundJobStore;

use crate::state::{AppState, Stores};

/// How often settled jobs past their keeping are dropped.
pub const PRUNE_EVERY: Duration = Duration::from_secs(600);

pub async fn run<S: Stores>(state: AppState<S>) {
    loop {
        tokio::time::sleep(PRUNE_EVERY).await;
        match state.background_jobs.prune(state.clock.now()).await {
            Ok(0) => {}
            Ok(dropped) => eprintln!("background jobs: dropped {dropped} settled past their keeping"),
            Err(error) => eprintln!("background jobs: could not drop settled ones: {error}"),
        }
        if let Err(error) = state.idempotency().forget_expired().await {
            eprintln!("idempotency: could not drop answers past their day: {error}");
        }
    }
}
