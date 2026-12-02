use weft_domain::{ApiToken, GitHubLogin, GitHubUser, Member, SignedIn, TeamId};
use weft_ports::{AccountStore, AccountStoreError};

use crate::{PgStores, corrupt, millis, timestamp};

fn unavailable(error: impl std::fmt::Display) -> AccountStoreError {
    AccountStoreError::Unavailable(error.to_string())
}

fn login(table: &str, text: &str) -> Result<GitHubLogin, AccountStoreError> {
    GitHubLogin::parse(text).map_err(|e| unavailable(corrupt(table, e)))
}

type SessionRow = (i64, String, Option<String>, Vec<String>, Vec<String>, i64);

impl AccountStore for PgStores {
    async fn add_member(&self, team: &TeamId, member: Member) -> Result<bool, AccountStoreError> {
        let added = sqlx::query(
            "INSERT INTO members (team, login, added_at) VALUES ($1, $2, $3) ON CONFLICT DO NOTHING",
        )
        .bind(team.as_str())
        .bind(member.login.as_str())
        .bind(millis(member.added_at))
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(added.rows_affected() > 0)
    }

    async fn remove_member(&self, team: &TeamId, login: &GitHubLogin) -> Result<bool, AccountStoreError> {
        let removed = sqlx::query("DELETE FROM members WHERE team = $1 AND login = $2")
            .bind(team.as_str())
            .bind(login.as_str())
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(removed.rows_affected() > 0)
    }

    async fn members(&self, team: &TeamId) -> Result<Vec<Member>, AccountStoreError> {
        let rows: Vec<(String, i64)> = sqlx::query_as(
            "SELECT login, added_at FROM members WHERE team = $1 ORDER BY login COLLATE \"C\"",
        )
        .bind(team.as_str())
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        rows.into_iter()
            .map(|(name, at)| Ok(Member { login: login("members", &name)?, added_at: timestamp(at) }))
            .collect()
    }

    async fn start_session(&self, digest: &str, signed_in: SignedIn) -> Result<(), AccountStoreError> {
        let user = &signed_in.user;
        sqlx::query(
            "INSERT INTO sessions (digest, github_id, login, name, orgs, teams, until) \
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(digest)
        .bind(i64::try_from(user.id).map_err(unavailable)?)
        .bind(user.login.as_str())
        .bind(user.name.as_deref())
        .bind(user.orgs.iter().cloned().collect::<Vec<_>>())
        .bind(user.teams.iter().cloned().collect::<Vec<_>>())
        .bind(millis(signed_in.until))
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(())
    }

    async fn session(&self, digest: &str) -> Result<Option<SignedIn>, AccountStoreError> {
        let row: Option<SessionRow> = sqlx::query_as(
            "SELECT github_id, login, name, orgs, teams, until FROM sessions WHERE digest = $1",
        )
        .bind(digest)
        .fetch_optional(&self.pool)
        .await
        .map_err(unavailable)?;
        let Some((id, name_login, name, orgs, teams, until)) = row else { return Ok(None) };
        let user = GitHubUser {
            id: u64::try_from(id).map_err(|e| unavailable(corrupt("sessions", e)))?,
            login: login("sessions", &name_login)?,
            name,
            orgs: orgs.into_iter().collect(),
            teams: teams.into_iter().collect(),
        };
        Ok(Some(SignedIn { user, until: timestamp(until) }))
    }

    async fn add_token(&self, token: ApiToken) -> Result<(), AccountStoreError> {
        sqlx::query("INSERT INTO api_tokens (id, digest, login, created_at) VALUES ($1, $2, $3, $4)")
            .bind(&token.id)
            .bind(&token.digest)
            .bind(token.login.as_str())
            .bind(millis(token.created_at))
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(())
    }

    async fn token(&self, digest: &str) -> Result<Option<ApiToken>, AccountStoreError> {
        let row: Option<(String, String, String, i64)> =
            sqlx::query_as("SELECT id, digest, login, created_at FROM api_tokens WHERE digest = $1")
                .bind(digest)
                .fetch_optional(&self.pool)
                .await
                .map_err(unavailable)?;
        row.map(|(id, digest, name, at)| {
            Ok(ApiToken { id, digest, login: login("api_tokens", &name)?, created_at: timestamp(at) })
        })
        .transpose()
    }
}
