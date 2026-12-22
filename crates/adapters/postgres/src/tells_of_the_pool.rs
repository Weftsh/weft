//! The pool's steps on Postgres, each with the words that tell of it (`TellsOfThePool`): the step runs in a transaction
//! that holds the pool's lock (`crate::pool`), and the activity log and the alerts' outbox are tables of the same
//! database, so a word that cannot be written, or a control plane that stops, leaves neither the change nor the word.

use weft_ports::{PoolStep, ServerStoreError, Stepped, TellsOfThePool, WordsOf};

use weft_domain::{MoveEvent, Standing};

use crate::PgStores;
use crate::moves::steps;
use crate::pool::{Tx, bury, locked, retire, stand};
use crate::servers::unavailable;
use crate::spreads;

/// What `done` came to, if it was done.
fn when(done: bool, stepped: Stepped) -> Option<Stepped> {
    done.then_some(stepped)
}

/// Judges `step` and makes it, in `tx`: what it came to, or `None` when it may not be.
async fn made(tx: &mut Tx, step: PoolStep<'_>) -> Result<Option<Stepped>, ServerStoreError> {
    Ok(match step {
        PoolStep::Stand { server, from, to, keep_one_active } => {
            when(stand(tx, server, from, to, keep_one_active).await?, Stepped::default())
        }
        PoolStep::Retire { server, drain } => {
            if drain {
                stand(tx, server, Standing::Active, Standing::Draining, false).await?;
            }
            when(retire(tx, server).await?, Stepped::default())
        }
        PoolStep::Bury { server, team, now } => when(bury(tx, server, team, now).await?, Stepped::default()),
        PoolStep::Drain { server, keep_one_active, first } => {
            if !stand(tx, server, Standing::Active, Standing::Draining, keep_one_active).await? {
                return Ok(None);
            }
            let booked = match first {
                Some(first) => steps::book(tx, first).await?,
                None => false,
            };
            Some(Stepped { booked, ..Stepped::default() })
        }
        PoolStep::Book(booking) => {
            when(steps::book(tx, booking).await?, Stepped { booked: true, ..Stepped::default() })
        }
        PoolStep::Advance { id, event, now } => {
            when(steps::advance(tx, id, event, now, None).await?, Stepped::default())
        }
        PoolStep::Cancel { id, now, why, undrain } => {
            if !steps::advance(tx, id, MoveEvent::Cancel, now, why).await? {
                return Ok(None);
            }
            let takes_apps_again = match undrain {
                Some(server) => stand(tx, server, Standing::Draining, Standing::Active, false).await?,
                None => false,
            };
            Some(Stepped { takes_apps_again, ..Stepped::default() })
        }
        PoolStep::FailOver { app, to, cutoff, now, why } => steps::fail_over(tx, app, to, cutoff, now, why)
            .await?
            .map(|caught| Stepped { caught, ..Stepped::default() }),
        PoolStep::Spread { spread, cutoff } => {
            when(spreads::spread(tx, spread, cutoff).await?, Stepped::default())
        }
        PoolStep::AdvanceSpread { project, server, event } => spreads::advance(tx, project, server, event)
            .await?
            .map(|still_spread| Stepped { still_spread, ..Stepped::default() }),
        PoolStep::DropOn { server, cutoff } => {
            let dropped = spreads::drop_on(tx, server, cutoff).await?;
            when(!dropped.is_empty(), Stepped { dropped, ..Stepped::default() })
        }
    })
}

async fn made_and_told(
    tx: &mut Tx,
    step: PoolStep<'_>,
    words: WordsOf<'_>,
) -> Result<Option<Stepped>, ServerStoreError> {
    let Some(stepped) = made(tx, step).await? else { return Ok(None) };
    for word in words(&stepped) {
        crate::tells::say(tx, &word).await.map_err(unavailable)?;
    }
    Ok(Some(stepped))
}

async fn taken(
    stores: &PgStores,
    step: PoolStep<'_>,
    words: WordsOf<'_>,
) -> Result<Option<Stepped>, ServerStoreError> {
    let mut tx = locked(stores).await?;
    let came_to = made_and_told(&mut tx, step, words).await;
    match &came_to {
        Ok(Some(_)) => tx.commit().await.map_err(unavailable)?,
        // Asked for, not left to the drop: every other step waits for the pool's lock until it is done.
        Ok(None) => tx.rollback().await.map_err(unavailable)?,
        Err(_) => drop(tx.rollback().await),
    }
    came_to
}

/// Takes a step that nobody is told of: what it came to, if it was taken.
pub(crate) async fn untold(
    stores: &PgStores,
    step: PoolStep<'_>,
) -> Result<Option<Stepped>, ServerStoreError> {
    taken(stores, step, &|_| Vec::new()).await
}

impl TellsOfThePool<PgStores> for PgStores {
    async fn step(
        &self,
        _: &PgStores,
        step: PoolStep<'_>,
        words: WordsOf<'_>,
    ) -> Result<Option<Stepped>, ServerStoreError> {
        taken(self, step, words).await
    }
}
