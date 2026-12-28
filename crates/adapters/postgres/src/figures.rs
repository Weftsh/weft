//! Which deploy has the say over each app's memory, on Postgres (decision 0257, `specs/tla/AppMemory.tla`): four
//! columns of its placement, written with what is set aside, there and for its spreads (decision 1028), in the
//! transaction that holds the pool's lock (`crate::pool`) and read the room there.

use weft_domain::{
    AppMemory, AppSay, EnvTarget, Handed, MoveCause, NotHanded, Placement, ProjectId, RevisionId, Say,
    ServerId, Timestamp, Wants, hand,
};
use weft_ports::{FigureStore, ServerStoreError, WordOfSpread};

use crate::moves::holds_room;
use crate::pool::{locked_for, megabytes};
use crate::room::taken;
use crate::servers::unavailable;
use crate::spreads::{counting, counts, take};
use crate::{PgStores, corrupt, millis, readable, timestamp};

type Tx = sqlx::Transaction<'static, sqlx::Postgres>;

/// The deploy with the say, when it was made, its figure and whether that is its own.
type SayColumns = (Option<String>, Option<i64>, Option<i64>, bool);

fn bad(e: &dyn std::fmt::Display) -> ServerStoreError {
    unavailable(corrupt("placements", e))
}

fn say((deploy, made_at, memory_mb, own): SayColumns) -> Result<Option<Say>, ServerStoreError> {
    match (deploy, made_at, memory_mb) {
        (None, None, None) => Ok(None),
        (Some(deploy), Some(made_at), Some(memory_mb)) => Ok(Some(Say {
            deploy: RevisionId::parse(&deploy).map_err(|e| bad(&e))?,
            made_at: timestamp(made_at),
            memory_mb: u64::try_from(memory_mb).map_err(|e| bad(&e))?,
            own,
        })),
        _ => Err(bad(&"half of who has the say")),
    }
}

/// The columns who has the say over an app is read from, in `SayRow`'s order.
macro_rules! say_columns {
    () => {
        "project, environment, say_deploy, say_made_at, say_memory_mb::bigint, say_own"
    };
}
pub(crate) use say_columns;

/// The memory that the deploys of some projects say.
pub(crate) const SAYS_OF: &str = concat!(
    "SELECT ",
    say_columns!(),
    " FROM placements WHERE project = ANY($1) AND say_deploy IS NOT NULL ORDER BY project, environment"
);

pub(crate) type SayRow = (String, String, Option<String>, Option<i64>, Option<i64>, bool);

pub(crate) fn says(rows: Vec<SayRow>) -> Vec<AppSay> {
    let all = readable(rows, |(project, environment, deploy, made_at, figure, own)| {
        let project = ProjectId::parse(&project).map_err(|e| bad(&e))?;
        let environment = EnvTarget::parse(&environment).map_err(|e| bad(&e))?;
        let say = say((deploy, made_at, figure, own))?;
        Ok::<_, ServerStoreError>(say.map(|say| AppSay { project, environment, say }))
    });
    all.into_iter().flatten().collect()
}

/// Where an app is and what is set aside, where a move of it goes and what that booked, the columns of its say, and the
/// asking server's: whether it takes figures, and what it has free.
type AppRow = (
    String,
    i64,
    Option<String>,
    Option<i64>,
    Option<String>,
    Option<i64>,
    Option<i64>,
    bool,
    bool,
    Option<i64>,
);

/// An app and the server that asks for a deploy of it, if one does, as they are under the pool's lock.
async fn read(
    tx: &mut Tx,
    project: &ProjectId,
    environment: EnvTarget,
    asks: Option<&ServerId>,
) -> Result<Option<AppMemory>, ServerStoreError> {
    row(tx, project, environment, asks).await?.map(app).transpose()
}

/// Where an app is, the memory it has there, who has the say over it, and the room of the server `$3` that asks.
pub(crate) const PLACE: &str = concat!(
    "SELECT p.server, p.memory_mb, \
     (SELECT to_server FROM moves WHERE project = $1 AND environment = $2 AND ",
    holds_room!(),
    "), (SELECT memory_mb FROM moves WHERE project = $1 AND environment = $2 AND cause = $4 AND ",
    holds_room!(),
    "), p.say_deploy, p.say_made_at, p.say_memory_mb::bigint, p.say_own, \
     COALESCE(t.takes_memory, false), \
     (t.memory_mb - ",
    taken!("$3"),
    ")::bigint FROM placements p LEFT JOIN servers t ON t.id = $3 \
     WHERE p.project = $1 AND p.environment = $2"
);

/// One statement, since an agent's call takes no such lock.
async fn row(
    tx: &mut Tx,
    project: &ProjectId,
    environment: EnvTarget,
    asks: Option<&ServerId>,
) -> Result<Option<AppRow>, ServerStoreError> {
    sqlx::query_as(PLACE)
        .bind(project.as_str())
        .bind(environment.as_str())
        .bind(asks.map(ServerId::as_str))
        .bind(MoveCause::Memory.as_str())
        .fetch_optional(&mut **tx)
        .await
        .map_err(unavailable)
}

fn app(
    (on, aside, to, booked, deploy, made_at, figure, own, takes_memory, free): AppRow,
) -> Result<AppMemory, ServerStoreError> {
    Ok(AppMemory {
        placed_on: ServerId::parse(&on).map_err(|e| bad(&e))?,
        aside_mb: u64::try_from(aside).map_err(|e| bad(&e))?,
        moving_to: to
            .map(|to| ServerId::parse(&to))
            .transpose()
            .map_err(|e| unavailable(corrupt("moves", e)))?,
        booked_mb: booked.map(u64::try_from).transpose().map_err(|e| unavailable(corrupt("moves", e)))?,
        say: say((deploy, made_at, figure, own))?,
        takes_memory,
        // Below nothing where an agent that takes no figures was given more than there is room for.
        free_mb: free.map(|mb| u64::try_from(mb).unwrap_or(0)),
    })
}

/// Writes in `tx` what is set aside for the app where it is placed, and who has the say over it.
async fn write(
    tx: &mut Tx,
    project: &ProjectId,
    environment: EnvTarget,
    aside_mb: u64,
    say: Option<&Say>,
) -> Result<(), ServerStoreError> {
    sqlx::query(
        "UPDATE placements SET memory_mb = $3, say_deploy = $4, say_made_at = $5, say_memory_mb = $6, \
         say_own = $7 WHERE project = $1 AND environment = $2",
    )
    .bind(project.as_str())
    .bind(environment.as_str())
    .bind(megabytes(aside_mb))
    .bind(say.map(|say| say.deploy.as_str()))
    .bind(say.map(|say| millis(say.made_at)))
    .bind(say.map(|say| megabytes(say.memory_mb)))
    .bind(say.is_none_or(|say| say.own))
    .execute(&mut **tx)
    .await
    .map_err(unavailable)?;
    Ok(())
}

/// Places `app` on `to` with `memory_mb` set aside, only while it is still placed on the server it names. What the deploy
/// with the say has then, if one has it, is `Say::landed`'s to say.
pub(crate) async fn land(
    tx: &mut Tx,
    app: &Placement,
    to: &ServerId,
    memory_mb: u64,
    now: Timestamp,
) -> Result<bool, ServerStoreError> {
    let (project, environment) = (&app.project, app.environment);
    let Some(before) = read(tx, project, environment, Some(to)).await? else { return Ok(false) };
    if before.placed_on != app.server {
        return Ok(false);
    }
    sqlx::query("UPDATE placements SET server = $3, placed_at = $4 WHERE project = $1 AND environment = $2")
        .bind(project.as_str())
        .bind(environment.as_str())
        .bind(to.as_str())
        .bind(millis(now))
        .execute(&mut **tx)
        .await
        .map_err(unavailable)?;
    let say = before.say.map(|say| say.landed(before.aside_mb, memory_mb, before.takes_memory));
    write(tx, project, environment, memory_mb, say.as_ref()).await?;
    Ok(true)
}

impl FigureStore for PgStores {
    async fn hand_memory(
        &self,
        wants: &Wants,
        word: WordOfSpread<'_>,
    ) -> Result<Result<Handed, NotHanded>, ServerStoreError> {
        let (project, environment) = (&wants.project, wants.environment);
        let Some(mut tx) = locked_for(self, project).await? else {
            return Ok(Err(NotHanded::NotThere));
        };
        let row = row(&mut tx, project, environment, Some(&wants.server)).await?;
        let named = row.map(|row| (format!("{project} {}", environment.as_str()), row));
        let is_there = named.is_some();
        // One row nobody can read costs its app's deploys, not every claim of the server.
        let app = readable(named, |(_, row)| app(row)).pop();
        if is_there && app.is_none() {
            tx.rollback().await.map_err(unavailable)?;
            return Ok(Err(NotHanded::Unread));
        }
        let handed = hand(wants, app.as_ref(), &counting(&mut tx, project, environment).await?);
        if let Ok(Handed { write: Some((aside_mb, say)), spreads, .. }) = &handed {
            write(&mut tx, project, environment, *aside_mb, Some(say)).await?;
            take(&mut tx, project, spreads).await?;
            for word in spreads.iter().filter_map(word) {
                crate::tells::say(&mut tx, &word).await.map_err(unavailable)?;
            }
        }
        tx.commit().await.map_err(unavailable)?;
        Ok(handed)
    }

    async fn settle_memory(
        &self,
        project: &ProjectId,
        environment: EnvTarget,
        live: &RevisionId,
    ) -> Result<bool, ServerStoreError> {
        let Some(mut tx) = locked_for(self, project).await? else { return Ok(false) };
        let Some(app) = read(&mut tx, project, environment, None).await? else { return Ok(false) };
        let settled = app.settled(live, &counting(&mut tx, project, environment).await?);
        if let Some((aside_mb, spreads)) = &settled {
            write(&mut tx, project, environment, *aside_mb, app.say.as_ref()).await?;
            take(&mut tx, project, spreads).await?;
        }
        tx.commit().await.map_err(unavailable)?;
        Ok(settled.is_some())
    }

    async fn figures_owed(&self) -> Result<Vec<AppSay>, ServerStoreError> {
        // 512 is what an agent from before the figures holds production to (`Need::memory_by_agent`).
        let rows: Vec<SayRow> = sqlx::query_as(concat!(
            "SELECT ",
            say_columns!(),
            " FROM placements p WHERE say_own AND (say_memory_mb < memory_mb \
             OR (environment = 'production' AND say_deploy IS NOT NULL AND EXISTS (SELECT 1 FROM spreads s \
             LEFT JOIN servers t ON t.id = s.server WHERE s.project = p.project AND s.",
            counts!(),
            " AND s.memory_mb > CASE WHEN t.takes_memory THEN p.say_memory_mb ELSE 512 END))) \
             AND NOT EXISTS (SELECT 1 FROM moves m \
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
        let rows: Vec<SayRow> =
            sqlx::query_as(SAYS_OF).bind(&ids).fetch_all(&self.pool).await.map_err(unavailable)?;
        Ok(says(rows))
    }
}

#[cfg(test)]
#[path = "figures_tests.rs"]
mod tests;
