//! API tokens on Postgres, personal and agents' (decisions 0013, 0030): kept by digest, listed by id, revoked by
//! deleting the row, so a revoked token is unknown on its next request. Each keeps the moment it stops (decision
//! 0066): an agent's in `expires_at`, beside the rest of its grant, and a person's in `personal_expires_at`, which a
//! control plane from before it never reads. An MCP client's that only reads (decision 0241) says so where an agent's says
//! what it reaches, and has none of the rest of an agent's grant: a control plane that knows no such client refuses it.

use std::collections::BTreeSet;

use weft_domain::{
    AgentGrant, AgentScope, ApiToken, ClientAccess, ClientGrant, GitHubLogin, ProjectId, ProjectSlug, Reach,
    Readable, TeamId, personal_token_expires,
};
use weft_ports::AccountStoreError;

use crate::connections::Connections;
use crate::{corrupt, millis, readable, timestamp};

macro_rules! columns {
    () => {
        "id, digest, login, created_at, agent_name, agent_project, agent_reach, expires_at, team, personal_expires_at, \
         mcp_client, client_reads"
    };
}

/// What `agent_reach` says of a client's token that only reads.
const READS: &str = "read";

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
    Option<Vec<String>>,
);

fn unavailable(error: impl std::fmt::Display) -> AccountStoreError {
    AccountStoreError::Unavailable(error.to_string())
}

fn broken(what: impl std::fmt::Display) -> AccountStoreError {
    unavailable(corrupt("api_tokens", what))
}

/// Keeps a token, a member's only while they are one: their row is held until the token is there, so removing them
/// comes before it, and it is not kept, or after, and takes it too (`members::remove`).
pub(crate) async fn add(pool: &Connections, token: ApiToken) -> Result<bool, AccountStoreError> {
    let agent = token.agent.as_ref();
    let reads = match token.client.as_ref().map(|client| &client.access) {
        Some(ClientAccess::Read(reads)) => Some(reads),
        Some(ClientAccess::Full) | None => None,
    };
    let chosen: Option<Vec<&str>> = match reads {
        Some(Readable::These(chosen)) => Some(chosen.iter().map(ProjectId::as_str).collect()),
        Some(Readable::Every) | None => None,
    };
    let reach = agent.map(|a| a.scope.reach.as_str()).or(reads.map(|_| READS));
    let kept = sqlx::query(concat!(
        "INSERT INTO api_tokens (",
        columns!(),
        ") SELECT $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12 WHERE $3 IS NULL \
          OR EXISTS (SELECT 1 FROM members WHERE team = $9 AND login = $3 FOR KEY SHARE)"
    ))
    .bind(&token.id)
    .bind(&token.digest)
    .bind(token.login.as_ref().map(GitHubLogin::as_str))
    .bind(millis(token.created_at))
    .bind(agent.map(|a| a.name.as_str()))
    .bind(agent.map(|a| a.scope.project.as_str()))
    .bind(reach)
    .bind(agent.map(|_| millis(token.expires_at)))
    .bind(token.team.as_str())
    .bind(agent.is_none().then(|| millis(token.expires_at)))
    .bind(token.client.as_ref().map(|client| client.name.as_str()))
    .bind(chosen)
    .execute(pool)
    .await
    .map_err(unavailable)?;
    Ok(kept.rows_affected() > 0)
}

/// The token of a digest, as each call made with one runs it.
pub(crate) const BY_DIGEST: &str = concat!("SELECT ", columns!(), " FROM api_tokens WHERE digest = $1");

pub(crate) async fn by_digest(
    pool: &Connections,
    digest: &str,
) -> Result<Option<ApiToken>, AccountStoreError> {
    let row: Option<Row> =
        sqlx::query_as(BY_DIGEST).bind(digest).fetch_optional(pool).await.map_err(unavailable)?;
    row.map(token).transpose()
}

pub(crate) async fn all(pool: &Connections, team: &TeamId) -> Result<Vec<ApiToken>, AccountStoreError> {
    let sql = concat!("SELECT ", columns!(), " FROM api_tokens WHERE team = $1 ORDER BY id COLLATE \"C\"");
    let rows: Vec<Row> =
        sqlx::query_as(sql).bind(team.as_str()).fetch_all(pool).await.map_err(unavailable)?;
    Ok(readable(rows, token))
}

pub(crate) async fn revoke(pool: &Connections, team: &TeamId, id: &str) -> Result<bool, AccountStoreError> {
    let done = sqlx::query("DELETE FROM api_tokens WHERE id = $1 AND team = $2")
        .bind(id)
        .bind(team.as_str())
        .execute(pool)
        .await
        .map_err(unavailable)?;
    Ok(done.rows_affected() > 0)
}

fn token(row: Row) -> Result<ApiToken, AccountStoreError> {
    let (id, digest, login, created_at, name, project, reach, expires_at, team, personal, client, chosen) =
        row;
    let team = TeamId::parse(&team).map_err(broken)?;
    let login = login.map(|l| GitHubLogin::parse(&l).map_err(broken)).transpose()?;
    let created_at = timestamp(created_at);
    let own_until = personal.map_or_else(|| personal_token_expires(created_at), timestamp);
    let (agent, access, expires_at) = match (name, project, reach.as_deref(), expires_at) {
        (Some(name), Some(project), Some(reach), Some(expires_at)) => {
            let scope = AgentScope {
                project: ProjectSlug::parse(&project).map_err(broken)?,
                reach: Reach::parse(reach).map_err(broken)?,
            };
            (Some(AgentGrant { name, scope }), ClientAccess::Full, timestamp(expires_at))
        }
        // Written by a control plane from before decision 0066, as it is replaced: 90 days from when it was made.
        (None, None, None, None) => (None, ClientAccess::Full, own_until),
        (None, None, Some(READS), None) if client.is_some() => {
            (None, ClientAccess::Read(readable_by(&id, chosen)?), own_until)
        }
        _ => return Err(broken(format!("token {id} is an agent's in part only"))),
    };
    let client = client.map(|name| ClientGrant { name, access });
    Ok(ApiToken { id, team, digest, login, created_at, expires_at, agent, client })
}

/// The projects a client's row holds it to: every one where it names none, never where what it names cannot be read.
fn readable_by(id: &str, chosen: Option<Vec<String>>) -> Result<Readable, AccountStoreError> {
    let Some(chosen) = chosen else { return Ok(Readable::Every) };
    // One token's own hold: where a part of it cannot be read the token is refused, not let in by the rest of it.
    let ids: Result<BTreeSet<_>, _> = chosen.iter().map(|id| ProjectId::parse(id)).collect();
    let ids = ids.map_err(broken)?;
    Readable::these(ids).ok_or_else(|| broken(format!("token {id} names no projects it reads")))
}
