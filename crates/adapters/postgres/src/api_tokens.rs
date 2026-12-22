//! API tokens on Postgres, personal and agents' (decisions 0013, 0030): kept by digest, listed by id, revoked by
//! deleting the row, so a revoked token is unknown on its next request. Each keeps the moment it stops (decision
//! 0066): an agent's in `expires_at`, beside the rest of its grant, and a person's in `personal_expires_at`, which a
//! control plane from before it never reads.

use sqlx::PgPool;
use weft_domain::{
    AgentGrant, AgentScope, ApiToken, GitHubLogin, ProjectSlug, Reach, TeamId, personal_token_expires,
};
use weft_ports::AccountStoreError;

use crate::{corrupt, millis, timestamp};

macro_rules! columns {
    () => {
        "id, digest, login, created_at, agent_name, agent_project, agent_reach, expires_at, team, personal_expires_at, \
         mcp_client"
    };
}

type Row = (
    String,
    String,
    Option<String>,
    i64,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<i64>,
    String,
    Option<i64>,
    Option<String>,
);

fn unavailable(error: impl std::fmt::Display) -> AccountStoreError {
    AccountStoreError::Unavailable(error.to_string())
}

fn broken(what: impl std::fmt::Display) -> AccountStoreError {
    unavailable(corrupt("api_tokens", what))
}

/// Keeps a token, a member's only while they are one: their row is held until the token is there, so removing them
/// comes before it, and it is not kept, or after, and takes it too (`members::remove`).
pub(crate) async fn add(pool: &PgPool, token: ApiToken) -> Result<bool, AccountStoreError> {
    let agent = token.agent.as_ref();
    let kept = sqlx::query(concat!(
        "INSERT INTO api_tokens (",
        columns!(),
        ") SELECT $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11 WHERE $3 IS NULL \
          OR EXISTS (SELECT 1 FROM members WHERE team = $9 AND login = $3 FOR KEY SHARE)"
    ))
    .bind(&token.id)
    .bind(&token.digest)
    .bind(token.login.as_ref().map(GitHubLogin::as_str))
    .bind(millis(token.created_at))
    .bind(agent.map(|a| a.name.as_str()))
    .bind(agent.map(|a| a.scope.project.as_str()))
    .bind(agent.map(|a| a.scope.reach.as_str()))
    .bind(agent.map(|_| millis(token.expires_at)))
    .bind(token.team.as_str())
    .bind(agent.is_none().then(|| millis(token.expires_at)))
    .bind(&token.client)
    .execute(pool)
    .await
    .map_err(unavailable)?;
    Ok(kept.rows_affected() > 0)
}

pub(crate) async fn by_digest(pool: &PgPool, digest: &str) -> Result<Option<ApiToken>, AccountStoreError> {
    let row: Option<Row> =
        sqlx::query_as(concat!("SELECT ", columns!(), " FROM api_tokens WHERE digest = $1"))
            .bind(digest)
            .fetch_optional(pool)
            .await
            .map_err(unavailable)?;
    row.map(token).transpose()
}

pub(crate) async fn all(pool: &PgPool, team: &TeamId) -> Result<Vec<ApiToken>, AccountStoreError> {
    let sql = concat!("SELECT ", columns!(), " FROM api_tokens WHERE team = $1 ORDER BY id COLLATE \"C\"");
    let rows: Vec<Row> =
        sqlx::query_as(sql).bind(team.as_str()).fetch_all(pool).await.map_err(unavailable)?;
    rows.into_iter().map(token).collect()
}

pub(crate) async fn revoke(pool: &PgPool, team: &TeamId, id: &str) -> Result<bool, AccountStoreError> {
    let done = sqlx::query("DELETE FROM api_tokens WHERE id = $1 AND team = $2")
        .bind(id)
        .bind(team.as_str())
        .execute(pool)
        .await
        .map_err(unavailable)?;
    Ok(done.rows_affected() > 0)
}

fn token(row: Row) -> Result<ApiToken, AccountStoreError> {
    let (id, digest, login, created_at, name, project, reach, expires_at, team, personal_expires_at, client) =
        row;
    let team = TeamId::parse(&team).map_err(broken)?;
    let login = login.map(|l| GitHubLogin::parse(&l).map_err(broken)).transpose()?;
    let created_at = timestamp(created_at);
    let (agent, expires_at) = match (name, project, reach, expires_at) {
        (Some(name), Some(project), Some(reach), Some(expires_at)) => {
            let scope = AgentScope {
                project: ProjectSlug::parse(&project).map_err(broken)?,
                reach: Reach::parse(&reach).map_err(broken)?,
            };
            (Some(AgentGrant { name, scope }), timestamp(expires_at))
        }
        // Written by a control plane from before decision 0066, as it is replaced: 90 days from when it was made.
        (None, None, None, None) => {
            (None, personal_expires_at.map_or_else(|| personal_token_expires(created_at), timestamp))
        }
        _ => return Err(broken(format!("token {id} is an agent's in part only"))),
    };
    Ok(ApiToken { id, team, digest, login, created_at, expires_at, agent, client })
}
