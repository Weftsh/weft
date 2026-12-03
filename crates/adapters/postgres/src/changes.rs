//! The change feed on Postgres (decision 0043): an announcement is `NOTIFY weft_changes` with the team as its
//! payload (`*` for everyone), and each control plane `LISTEN`s on a connection of its own. Postgres delivers a
//! notification once its transaction commits, to every listener on the database, the sender's own included.

use std::sync::Arc;
use std::time::Duration;

use sqlx::PgPool;
use sqlx::postgres::PgListener;
use weft_domain::TeamId;
use weft_ports::{ChangeFeed, ChangeFeedError, Heard};

use crate::PgStores;

const CHANNEL: &str = "weft_changes";
const EVERYONE: &str = "*";

/// How long to wait before asking again when Postgres cannot be reached.
const RETRY: Duration = Duration::from_secs(1);

/// Announcements over the stores' database.
#[derive(Debug, Clone)]
pub struct PgChangeFeed {
    pool: PgPool,
}

impl PgStores {
    /// The change feed over the same database.
    pub fn change_feed(&self) -> PgChangeFeed {
        PgChangeFeed { pool: self.pool.clone() }
    }
}

fn unavailable(error: &sqlx::Error) -> ChangeFeedError {
    ChangeFeedError::Unavailable(error.to_string())
}

/// What a payload says: a team, or everyone (also for one that does not read as a team, which wakes more
/// claims than needed and loses none).
fn heard(payload: &str) -> Heard {
    match TeamId::parse(payload) {
        Ok(team) if payload != EVERYONE => Heard::Team(team),
        _ => Heard::Everyone,
    }
}

impl ChangeFeed for PgChangeFeed {
    async fn announce(&self, team: Option<&TeamId>) -> Result<(), ChangeFeedError> {
        let payload = team.map_or(EVERYONE, TeamId::as_str);
        sqlx::query("SELECT pg_notify($1, $2)")
            .bind(CHANNEL)
            .bind(payload)
            .execute(&self.pool)
            .await
            .map_err(|e| unavailable(&e))?;
        Ok(())
    }

    /// Listens on a task of its own for the life of the process. A dropped connection is made again on the
    /// next receive; what was said while it was down is unknown, so the listener hears `Everyone` then.
    async fn listen(&self, deliver: Arc<dyn Fn(Heard) + Send + Sync>) -> Result<(), ChangeFeedError> {
        let mut listener = PgListener::connect_with(&self.pool).await.map_err(|e| unavailable(&e))?;
        listener.listen(CHANNEL).await.map_err(|e| unavailable(&e))?;
        tokio::spawn(async move {
            loop {
                match listener.try_recv().await {
                    Ok(Some(notification)) => deliver(heard(notification.payload())),
                    Ok(None) => deliver(Heard::Everyone),
                    Err(error) => {
                        eprintln!("listening for changes: {error}; trying again");
                        deliver(Heard::Everyone);
                        tokio::time::sleep(RETRY).await;
                    }
                }
            }
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_team_or_everyone_from_a_payload() {
        assert_eq!(heard("team_shop"), Heard::Team(TeamId::parse("team_shop").unwrap()));
        assert_eq!(heard("*"), Heard::Everyone);
        assert_eq!(heard("not a team!"), Heard::Everyone);
    }
}
