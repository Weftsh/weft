//! Who has been asked onto a team, on Postgres (decision 0219). An invitation is a row, and
//! whoever deletes it has it: the yes that adds a member, or the member who takes it back.

use weft_domain::{GitHubAccount, Invitation, Membership, TeamId, Timestamp};
use weft_ports::{AccountStoreError, InvitationStore};

use crate::accounts::{login, unavailable};
use crate::{PgStores, corrupt, members, millis, timestamp};

type Result<T> = std::result::Result<T, AccountStoreError>;
/// Its team, login, account, who asked and when.
type Row = (String, String, Option<i64>, String, i64);

fn invitation((team, name, id, by, at): Row) -> Result<Invitation> {
    let github_id = id.map(u64::try_from).transpose().map_err(|e| unavailable(corrupt("invitations", e)))?;
    let login = login("invitations", &name)?;
    Ok(Invitation { team: members::team(&team)?, login, github_id, by, at: timestamp(at) })
}

impl InvitationStore for PgStores {
    async fn invite(&self, invitation: Invitation) -> Result<bool> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        let known = members::signed_in_as(&mut tx, &invitation.login, invitation.at).await?;
        let new = sqlx::query(
            "INSERT INTO invitations (team, login, github_id, invited_by, at) SELECT $1, $2, $3, $4, $5 \
             WHERE NOT EXISTS (SELECT 1 FROM members WHERE team = $1 AND (login = $2 OR github_id = $3)) \
             ON CONFLICT DO NOTHING",
        )
        .bind(invitation.team.as_str())
        .bind(invitation.login.as_str())
        .bind(known)
        .bind(&invitation.by)
        .bind(millis(invitation.at))
        .execute(&mut *tx)
        .await
        .map_err(unavailable)?;
        tx.commit().await.map_err(unavailable)?;
        Ok(new.rows_affected() > 0)
    }

    async fn invitations(&self, team: &TeamId) -> Result<Vec<Invitation>> {
        let rows: Vec<Row> = sqlx::query_as(
            "SELECT team, login, github_id, invited_by, at FROM invitations WHERE team = $1 \
             ORDER BY login COLLATE \"C\"",
        )
        .bind(team.as_str())
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        rows.into_iter().map(invitation).collect()
    }

    async fn invited(&self, account: &GitHubAccount) -> Result<Vec<Invitation>> {
        // The release before adds a member and leaves the invitation, which has nothing more to say.
        let rows: Vec<Row> = sqlx::query_as(
            "SELECT team, login, github_id, invited_by, at FROM invitations \
             WHERE (github_id = $1 OR (github_id IS NULL AND login = $2)) \
             AND NOT EXISTS (SELECT 1 FROM members WHERE members.team = invitations.team \
                             AND (members.github_id = $1 OR members.login = invitations.login)) \
             ORDER BY at, team COLLATE \"C\"",
        )
        .bind(members::id(account)?)
        .bind(account.login().as_str())
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        rows.into_iter().map(invitation).collect()
    }

    async fn accept(
        &self,
        account: &GitHubAccount,
        team: &TeamId,
        at: Timestamp,
    ) -> Result<Option<Membership>> {
        let (id, name) = (members::id(account)?, account.login());
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        members::one_at_a_time(&mut tx, account).await?;
        let taken = sqlx::query(
            "DELETE FROM invitations WHERE team = $1 AND (github_id = $2 OR (github_id IS NULL AND login = $3))",
        )
        .bind(team.as_str())
        .bind(id)
        .bind(name.as_str())
        .execute(&mut *tx)
        .await
        .map_err(unavailable)?;
        if taken.rows_affected() == 0 {
            return Ok(None);
        }
        let joined = sqlx::query(
            "INSERT INTO members (team, login, github_id, added_at) SELECT $1, $2, $3, $4 \
             WHERE NOT EXISTS (SELECT 1 FROM members WHERE team = $1 AND github_id = $3) ON CONFLICT DO NOTHING",
        )
        .bind(team.as_str())
        .bind(name.as_str())
        .bind(id)
        .bind(millis(at))
        .execute(&mut *tx)
        .await
        .map_err(unavailable)?;
        tx.commit().await.map_err(unavailable)?;
        Ok((joined.rows_affected() > 0).then(|| Membership { team: team.clone(), login: name.clone() }))
    }
}
