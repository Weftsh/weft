use weft_domain::{
    ApiToken, GitHubAccount, GitHubLogin, GitHubUser, Member, Membership, ProjectId, SignedIn, TeamId,
    Timestamp,
};
use weft_ports::{AccountStore, AccountStoreError, Removal};

use crate::{PgStores, api_tokens, corrupt, members, millis, timestamp};

pub(crate) fn unavailable(error: impl std::fmt::Display) -> AccountStoreError {
    AccountStoreError::Unavailable(error.to_string())
}

pub(crate) fn login(table: &str, text: &str) -> Result<GitHubLogin, AccountStoreError> {
    GitHubLogin::parse(text).map_err(|e| unavailable(corrupt(table, e)))
}

type SessionRow = (i64, String, Option<String>, Vec<String>, Vec<String>, i64, Option<i64>);
/// A session beside one of the teams its person is on, with the login they are listed there by; beside none, once, where
/// they are on none.
type SessionOnTeam =
    (i64, String, Option<String>, Vec<String>, Vec<String>, i64, Option<i64>, Option<String>, Option<String>);

fn signed_in(row: SessionRow) -> Result<SignedIn, AccountStoreError> {
    let (id, name_login, name, orgs, teams, until, created_at) = row;
    let user = GitHubUser {
        id: u64::try_from(id).map_err(|e| unavailable(corrupt("sessions", e)))?,
        login: login("sessions", &name_login)?,
        name,
        orgs: orgs.into_iter().collect(),
        teams: teams.into_iter().collect(),
        // Admin roles decide the one sign-in that links an installation, and are not kept (decision 0045).
        admin_of: std::collections::BTreeSet::new(),
        created_at: created_at.map(timestamp),
    };
    Ok(SignedIn { user, until: timestamp(until) })
}

impl PgStores {
    async fn connection(&self) -> Result<sqlx::pool::PoolConnection<sqlx::Postgres>, AccountStoreError> {
        self.pool.acquire().await.map_err(unavailable)
    }
}

impl AccountStore for PgStores {
    async fn add_member(&self, team: &TeamId, member: Member) -> Result<bool, AccountStoreError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        let added = members::add(&mut tx, team, &member).await?;
        tx.commit().await.map_err(unavailable)?;
        Ok(added)
    }

    async fn remove_member(&self, team: &TeamId, login: &GitHubLogin) -> Result<bool, AccountStoreError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        let removed = members::remove(&mut tx, team, login).await?;
        tx.commit().await.map_err(unavailable)?;
        Ok(removed)
    }

    async fn remove_unless_last(
        &self,
        team: &TeamId,
        login: &GitHubLogin,
    ) -> Result<Removal, AccountStoreError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        let removal = members::remove_unless_last(&mut tx, team, login).await?;
        tx.commit().await.map_err(unavailable)?;
        Ok(removal)
    }

    async fn members(&self, team: &TeamId) -> Result<Vec<Member>, AccountStoreError> {
        members::of(&mut *self.connection().await?, team).await
    }

    async fn memberships(&self, account: &GitHubAccount) -> Result<Vec<Membership>, AccountStoreError> {
        members::teams(&mut *self.connection().await?, account).await
    }

    async fn found_team(
        &self,
        founder: &GitHubAccount,
        fresh: TeamId,
        at: Timestamp,
    ) -> Result<Membership, AccountStoreError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        let on = members::found(&mut tx, founder, fresh, at).await?;
        tx.commit().await.map_err(unavailable)?;
        Ok(on)
    }

    async fn is_named(
        &self,
        project: &ProjectId,
        account: &GitHubAccount,
    ) -> Result<bool, AccountStoreError> {
        let id = i64::try_from(account.id()).map_err(unavailable)?;
        // The row as it stands, whoever wrote it: an update that changes nothing, so it is answered.
        let (kept,): (i64,) = sqlx::query_as(
            "INSERT INTO named_accounts (project, login, github_id) VALUES ($1, $2, $3) \
             ON CONFLICT (project, login) DO UPDATE SET github_id = named_accounts.github_id RETURNING github_id",
        )
        .bind(project.as_str())
        .bind(account.login().as_str())
        .bind(id)
        .fetch_one(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(kept == id)
    }

    async fn forget_named(&self, project: &ProjectId, login: &GitHubLogin) -> Result<(), AccountStoreError> {
        sqlx::query("DELETE FROM named_accounts WHERE project = $1 AND login = $2")
            .bind(project.as_str())
            .bind(login.as_str())
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(())
    }

    async fn start_session(&self, digest: &str, signed_in: SignedIn) -> Result<(), AccountStoreError> {
        let user = &signed_in.user;
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        members::recognise(&mut tx, &user.account()).await?;
        sqlx::query(
            "INSERT INTO sessions (digest, github_id, login, name, orgs, teams, until, github_created_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
        )
        .bind(digest)
        .bind(i64::try_from(user.id).map_err(unavailable)?)
        .bind(user.login.as_str())
        .bind(user.name.as_deref())
        .bind(user.orgs.iter().cloned().collect::<Vec<_>>())
        .bind(user.teams.iter().cloned().collect::<Vec<_>>())
        .bind(millis(signed_in.until))
        .bind(user.created_at.map(millis))
        .execute(&mut *tx)
        .await
        .map_err(unavailable)?;
        tx.commit().await.map_err(unavailable)?;
        Ok(())
    }

    async fn session(&self, digest: &str) -> Result<Option<SignedIn>, AccountStoreError> {
        let row: Option<SessionRow> = sqlx::query_as(
            "SELECT github_id, login, name, orgs, teams, until, github_created_at FROM sessions WHERE digest = $1",
        )
        .bind(digest)
        .fetch_optional(&self.pool)
        .await
        .map_err(unavailable)?;
        row.map(signed_in).transpose()
    }

    async fn session_with_teams(
        &self,
        digest: &str,
    ) -> Result<Option<(SignedIn, Vec<Membership>)>, AccountStoreError> {
        // Whose a place on a team is, and which comes first, is said here as `members::teams` says it.
        let rows: Vec<SessionOnTeam> = sqlx::query_as(
            "SELECT s.github_id, s.login, s.name, s.orgs, s.teams, s.until, s.github_created_at, m.team, m.login \
             FROM sessions s LEFT JOIN members m \
               ON m.github_id = s.github_id OR (m.github_id IS NULL AND m.login = s.login) \
             WHERE s.digest = $1 ORDER BY m.added_at, m.team COLLATE \"C\"",
        )
        .bind(digest)
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        let (mut session, mut on) = (None, Vec::new());
        for (id, login, name, orgs, teams, until, created_at, team, listed_as) in rows {
            session = Some((id, login, name, orgs, teams, until, created_at));
            on.extend(team.zip(listed_as));
        }
        let Some(session) = session else { return Ok(None) };
        Ok(Some((signed_in(session)?, members::memberships(on))))
    }

    async fn end_session(&self, digest: &str) -> Result<(), AccountStoreError> {
        sqlx::query("DELETE FROM sessions WHERE digest = $1")
            .bind(digest)
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(())
    }

    async fn forget_ended_sessions(&self, now: Timestamp) -> Result<u64, AccountStoreError> {
        let ended = sqlx::query("DELETE FROM sessions WHERE until <= $1")
            .bind(millis(now))
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(ended.rows_affected())
    }

    async fn add_token(&self, token: ApiToken) -> Result<bool, AccountStoreError> {
        api_tokens::add(&self.pool, token).await
    }

    async fn token(&self, digest: &str) -> Result<Option<ApiToken>, AccountStoreError> {
        api_tokens::by_digest(&self.pool, digest).await
    }

    async fn tokens(&self, team: &TeamId) -> Result<Vec<ApiToken>, AccountStoreError> {
        api_tokens::all(&self.pool, team).await
    }

    async fn revoke_token(&self, team: &TeamId, id: &str) -> Result<bool, AccountStoreError> {
        api_tokens::revoke(&self.pool, team, id).await
    }
}
