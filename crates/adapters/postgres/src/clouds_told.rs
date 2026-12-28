//! A server made in a cloud account recorded, freed or forgotten on Postgres, with the word that tells of it, in one
//! transaction (`specs/tla/StepTold.tla`): a write that fails, or a control plane that stops, leaves neither the change
//! nor the word. Each step is one conditional write, which its row's own lock judges.

use sqlx::{PgExecutor, Postgres, Transaction};
use weft_domain::{CloudServer, MachineId, ServerId, TeamId};
use weft_ports::{CloudStoreError, TellsOfClouds, Word};

use crate::PgStores;
use crate::clouds::unavailable;

/// `CloudStore::forget`, by `on`; `unmade`, only while the server's row has no machine.
pub(crate) async fn forgotten<'c>(
    on: impl PgExecutor<'c>,
    team: &TeamId,
    server: &ServerId,
    unmade: bool,
) -> Result<bool, CloudStoreError> {
    let gone =
        sqlx::query("DELETE FROM cloud_servers WHERE id = $1 AND team = $2 AND (NOT $3 OR machine = '')")
            .bind(server.as_str())
            .bind(team.as_str())
            .bind(unmade)
            .execute(on)
            .await
            .map_err(unavailable)?;
    Ok(gone.rows_affected() > 0)
}

/// Keeps what `tx` holds with `word`, or neither: nothing where the step changed nothing.
async fn told(
    mut tx: Transaction<'static, Postgres>,
    changed: Result<bool, CloudStoreError>,
    word: &Word,
) -> Result<bool, CloudStoreError> {
    let changed = match changed {
        Ok(true) => crate::tells::say(&mut tx, word).await.map(|()| true).map_err(unavailable),
        not => not,
    };
    match changed {
        Ok(true) => tx.commit().await.map(|()| true).map_err(unavailable),
        // Asked for, not left to the drop: the server's row is locked until it is done.
        not => {
            let undone = tx.rollback().await.map_err(unavailable);
            not.and_then(|unchanged| undone.map(|()| unchanged))
        }
    }
}

impl TellsOfClouds<PgStores> for PgStores {
    async fn created_telling(
        &self,
        _: &PgStores,
        server: CloudServer,
        word: &Word,
    ) -> Result<bool, CloudStoreError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        let filled =
            sqlx::query("UPDATE cloud_servers SET machine = $3 WHERE id = $1 AND team = $2 AND machine = ''")
                .bind(server.id.as_str())
                .bind(server.team.as_str())
                .bind(server.machine.as_ref().map_or("", MachineId::as_str))
                .execute(&mut *tx)
                .await
                .map_err(unavailable);
        told(tx, filled.map(|done| done.rows_affected() > 0), word).await
    }

    async fn freed_telling(
        &self,
        _: &PgStores,
        team: &TeamId,
        server: &ServerId,
        word: &Word,
    ) -> Result<bool, CloudStoreError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        let gone = forgotten(&mut *tx, team, server, true).await;
        told(tx, gone, word).await
    }

    async fn forget_telling(
        &self,
        _: &PgStores,
        team: &TeamId,
        server: &ServerId,
        word: &Word,
    ) -> Result<bool, CloudStoreError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        let gone = forgotten(&mut *tx, team, server, false).await;
        told(tx, gone, word).await
    }
}
