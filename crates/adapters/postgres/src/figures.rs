//! Which deploy has the say over each app's memory, on Postgres (decision 0257, `specs/tla/AppMemory.tla`): three
//! columns of its placement, written with what is set aside in the transaction that holds the pool's lock
//! (`crate::pool`) and read the room there.

use weft_domain::{
    AppMemory, AppSay, EnvTarget, Handed, NotHanded, ProjectId, RevisionId, Say, ServerId, Wants, hand,
};
use weft_ports::{FigureStore, ServerStoreError};

use crate::moves::holds_room;
use crate::pool::{locked_for, megabytes};
use crate::room::taken;
use crate::servers::unavailable;
use crate::{PgStores, corrupt, millis, readable, timestamp};

type Tx = sqlx::Transaction<'static, sqlx::Postgres>;

/// The deploy with the say, when it was made and its figure.
type SayColumns = (Option<String>, Option<i64>, Option<i64>);

fn bad(e: &dyn std::fmt::Display) -> ServerStoreError {
    unavailable(corrupt("placements", e))
}

fn say((deploy, made_at, memory_mb): SayColumns) -> Result<Option<Say>, ServerStoreError> {
    match (deploy, made_at, memory_mb) {
        (None, None, None) => Ok(None),
        (Some(deploy), Some(made_at), Some(memory_mb)) => Ok(Some(Say {
            deploy: RevisionId::parse(&deploy).map_err(|e| bad(&e))?,
            made_at: timestamp(made_at),
            memory_mb: u64::try_from(memory_mb).map_err(|e| bad(&e))?,
        })),
        _ => Err(bad(&"half of who has the say")),
    }
}

/// The columns who has the say over an app is read from, in `SayRow`'s order.
macro_rules! say_columns {
    () => {
        "project, environment, say_deploy, say_made_at, say_memory_mb::bigint"
    };
}
pub(crate) use say_columns;

pub(crate) type SayRow = (String, String, Option<String>, Option<i64>, Option<i64>);

pub(crate) fn says(rows: Vec<SayRow>) -> Vec<AppSay> {
    let all = readable(rows, |(project, environment, deploy, made_at, figure)| {
        let project = ProjectId::parse(&project).map_err(|e| bad(&e))?;
        let environment = EnvTarget::parse(&environment).map_err(|e| bad(&e))?;
        let say = say((deploy, made_at, figure))?;
        Ok::<_, ServerStoreError>(say.map(|say| AppSay { project, environment, say }))
    });
    all.into_iter().flatten().collect()
}

/// An app and the server that asks for a deploy of it, if one does, as they are under the pool's lock: one statement,
/// since an agent's call takes no such lock.
async fn read(
    tx: &mut Tx,
    project: &ProjectId,
    environment: EnvTarget,
    asks: Option<&ServerId>,
) -> Result<Option<AppMemory>, ServerStoreError> {
    type Row = (String, i64, Option<String>, Option<String>, Option<i64>, Option<i64>, bool, Option<i64>);
    let row: Option<Row> = sqlx::query_as(concat!(
        "SELECT p.server, p.memory_mb, \
         (SELECT to_server FROM moves WHERE project = $1 AND environment = $2 AND ",
        holds_room!(),
        "), p.say_deploy, p.say_made_at, p.say_memory_mb::bigint, COALESCE(t.takes_memory, false), \
         (t.memory_mb - ",
        taken!("$3"),
        ")::bigint FROM placements p LEFT JOIN servers t ON t.id = $3 \
         WHERE p.project = $1 AND p.environment = $2"
    ))
    .bind(project.as_str())
    .bind(environment.as_str())
    .bind(asks.map(ServerId::as_str))
    .fetch_optional(&mut **tx)
    .await
    .map_err(unavailable)?;
    let Some((on, aside, to, deploy, made_at, figure, takes_memory, free)) = row else { return Ok(None) };
    Ok(Some(AppMemory {
        placed_on: ServerId::parse(&on).map_err(|e| bad(&e))?,
        aside_mb: u64::try_from(aside).map_err(|e| bad(&e))?,
        moving_to: to
            .map(|to| ServerId::parse(&to))
            .transpose()
            .map_err(|e| unavailable(corrupt("moves", e)))?,
        say: say((deploy, made_at, figure))?,
        takes_memory,
        // Below nothing where an agent that takes no figures was given more than there is room for.
        free_mb: free.map(|mb| u64::try_from(mb).unwrap_or(0)),
    }))
}

impl FigureStore for PgStores {
    async fn hand_memory(&self, wants: &Wants) -> Result<Result<u64, NotHanded>, ServerStoreError> {
        let Some(mut tx) = locked_for(self, &wants.project).await? else {
            return Ok(Err(NotHanded::NotThere));
        };
        let app = read(&mut tx, &wants.project, wants.environment, Some(&wants.server)).await?;
        let handed = hand(wants, app.as_ref());
        if let Ok(Handed { write: Some((aside_mb, say)), .. }) = &handed {
            sqlx::query(
                "UPDATE placements SET memory_mb = $3, say_deploy = $4, say_made_at = $5, say_memory_mb = $6 \
                 WHERE project = $1 AND environment = $2",
            )
            .bind(wants.project.as_str())
            .bind(wants.environment.as_str())
            .bind(megabytes(*aside_mb))
            .bind(say.deploy.as_str())
            .bind(millis(say.made_at))
            .bind(megabytes(say.memory_mb))
            .execute(&mut *tx)
            .await
            .map_err(unavailable)?;
        }
        tx.commit().await.map_err(unavailable)?;
        Ok(handed.map(|handed| handed.memory_mb))
    }

    async fn settle_memory(
        &self,
        project: &ProjectId,
        environment: EnvTarget,
        live: &RevisionId,
    ) -> Result<bool, ServerStoreError> {
        let Some(mut tx) = locked_for(self, project).await? else { return Ok(false) };
        let less_mb = read(&mut tx, project, environment, None).await?.and_then(|app| app.settled(live));
        if let Some(less_mb) = less_mb {
            sqlx::query("UPDATE placements SET memory_mb = $3 WHERE project = $1 AND environment = $2")
                .bind(project.as_str())
                .bind(environment.as_str())
                .bind(megabytes(less_mb))
                .execute(&mut *tx)
                .await
                .map_err(unavailable)?;
        }
        tx.commit().await.map_err(unavailable)?;
        Ok(less_mb.is_some())
    }

    async fn figures_owed(&self) -> Result<Vec<AppSay>, ServerStoreError> {
        let rows: Vec<SayRow> = sqlx::query_as(concat!(
            "SELECT ",
            say_columns!(),
            " FROM placements p \
             WHERE say_memory_mb < memory_mb AND NOT EXISTS (SELECT 1 FROM moves m \
             WHERE m.project = p.project AND m.environment = p.environment AND m.",
            holds_room!(),
            ") ORDER BY project, environment"
        ))
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(says(rows))
    }

    async fn says_of(&self, projects: &[ProjectId]) -> Result<Vec<AppSay>, ServerStoreError> {
        let ids: Vec<&str> = projects.iter().map(ProjectId::as_str).collect();
        let rows: Vec<SayRow> = sqlx::query_as(concat!(
            "SELECT ",
            say_columns!(),
            " FROM placements WHERE project = ANY($1) AND say_deploy IS NOT NULL ORDER BY project, environment"
        ))
        .bind(&ids)
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(says(rows))
    }
}
