use weft_domain::{ApiToken, GitHubLogin, GitHubUser, Member, SignedIn, TeamId, Timestamp};
use weft_ports::{AccountStore, AccountStoreError};

use crate::{PgStores, api_tokens, corrupt, millis, timestamp};

fn unavailable(error: impl std::fmt::Display) -> AccountStoreError {
    AccountStoreError::Unavailable(error.to_string())
}

fn login(table: &str, text: &str) -> Result<GitHubLogin, AccountStoreError> {
    GitHubLogin::parse(text).map_err(|e| unavailable(corrupt(table, e)))
}

type SessionRow = (i64, String, Option<String>, Vec<String>, Vec<String>, i64, Option<i64>);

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

    async fn teams_of(&self, member: &GitHubLogin) -> Result<Vec<TeamId>, AccountStoreError> {
        let rows: Vec<(String,)> =
            sqlx::query_as("SELECT team FROM members WHERE login = $1 ORDER BY added_at, team COLLATE \"C\"")
                .bind(member.as_str())
                .fetch_all(&self.pool)
                .await
                .map_err(unavailable)?;
        rows.into_iter()
            .map(|(team,)| TeamId::parse(&team).map_err(|e| unavailable(corrupt("members", e))))
            .collect()
    }

    async fn start_session(&self, digest: &str, signed_in: SignedIn) -> Result<(), AccountStoreError> {
        let user = &signed_in.user;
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
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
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
        let Some((id, name_login, name, orgs, teams, until, created_at)) = row else { return Ok(None) };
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
        Ok(Some(SignedIn { user, until: timestamp(until) }))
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

    async fn add_token(&self, token: ApiToken) -> Result<(), AccountStoreError> {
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
