//! Which team each GitHub App installation belongs to (decision 0045): linked once, by an insert that does
//! nothing when the installation is held, so a second team never takes it.

use weft_domain::{AccountKind, Installation, TeamId};
use weft_ports::{InstallationStore, InstallationStoreError, Linked};

use crate::{PgStores, corrupt, readable};

/// A team's installations.
pub(crate) const OF_TEAM: &str =
    "SELECT id, account, kind, team FROM github_installations WHERE team = $1 ORDER BY id";

type Row = (i64, String, String, String);

/// How many times a link is tried when the installation is unlinked between its insert and its read.
const TRIES: usize = 3;

fn unavailable(error: impl std::fmt::Display) -> InstallationStoreError {
    InstallationStoreError::Unavailable(error.to_string())
}

fn number(id: u64) -> Result<i64, InstallationStoreError> {
    i64::try_from(id).map_err(|_| unavailable(format!("installation {id} is beyond what GitHub numbers")))
}

fn kind_name(kind: AccountKind) -> &'static str {
    match kind {
        AccountKind::User => "user",
        AccountKind::Organization => "organization",
    }
}

fn read((id, account, kind, team): Row) -> Result<Installation, InstallationStoreError> {
    let bad = |what: &dyn std::fmt::Display| unavailable(corrupt("github_installations", what));
    let kind = match kind.as_str() {
        "user" => AccountKind::User,
        "organization" => AccountKind::Organization,
        other => return Err(bad(&format!("kind `{other}`"))),
    };
    let id = u64::try_from(id).map_err(|_| bad(&format!("id {id}")))?;
    Ok(Installation { id, account, kind, team: TeamId::parse(&team).map_err(|e| bad(&e))? })
}

impl InstallationStore for PgStores {
    async fn link(&self, installation: &Installation) -> Result<Linked, InstallationStoreError> {
        let id = number(installation.id)?;
        for _ in 0..TRIES {
            let inserted = sqlx::query(
                "INSERT INTO github_installations (id, account, kind, team) VALUES ($1, $2, $3, $4) \
                 ON CONFLICT (id) DO NOTHING",
            )
            .bind(id)
            .bind(&installation.account)
            .bind(kind_name(installation.kind))
            .bind(installation.team.as_str())
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
            if inserted.rows_affected() == 1 {
                return Ok(Linked::Now);
            }
            match self.get(installation.id).await? {
                Some(held) if held.team == installation.team => return Ok(Linked::Already),
                Some(held) => return Ok(Linked::ToAnotherTeam(held.team)),
                // Unlinked since the insert found it: try again.
                None => {}
            }
        }
        Err(unavailable(format!("installation {} kept changing as it was linked", installation.id)))
    }

    async fn get(&self, id: u64) -> Result<Option<Installation>, InstallationStoreError> {
        let row: Option<Row> =
            sqlx::query_as("SELECT id, account, kind, team FROM github_installations WHERE id = $1")
                .bind(number(id)?)
                .fetch_optional(&self.pool)
                .await
                .map_err(unavailable)?;
        row.map(read).transpose()
    }

    async fn of_team(&self, team: &TeamId) -> Result<Vec<Installation>, InstallationStoreError> {
        let rows: Vec<Row> =
            sqlx::query_as(OF_TEAM).bind(team.as_str()).fetch_all(&self.pool).await.map_err(unavailable)?;
        Ok(readable(rows, read))
    }

    async fn unlink(&self, id: u64) -> Result<bool, InstallationStoreError> {
        let done = sqlx::query("DELETE FROM github_installations WHERE id = $1")
            .bind(number(id)?)
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(done.rows_affected() > 0)
    }
}
