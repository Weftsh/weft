//! A team's members on Postgres (decisions 0013 and 0219): a person is their GitHub
//! account's id, kept in `github_id` from their first sign-in, and the login is what the row is listed by. What reads
//! which teams a person is on and then writes takes a lock of that person's own, so their requests take turns.

use sqlx::PgConnection;
use weft_domain::{GitHubAccount, GitHubLogin, Member, Membership, TeamId, Timestamp};
use weft_ports::AccountStoreError;

use crate::accounts::{login, unavailable};
use crate::{corrupt, millis, timestamp};

type Result<T> = std::result::Result<T, AccountStoreError>;

fn id(account: &GitHubAccount) -> Result<i64> {
    i64::try_from(account.id()).map_err(unavailable)
}

fn team(text: &str) -> Result<TeamId> {
    TeamId::parse(text).map_err(|e| unavailable(corrupt("members", e)))
}

/// Holds `account`'s other requests here until this transaction ends.
async fn one_at_a_time(tx: &mut PgConnection, account: &GitHubAccount) -> Result<()> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('github_account:' || $1::text, 0))")
        .bind(id(account)?)
        .execute(tx)
        .await
        .map_err(unavailable)?;
    Ok(())
}

/// Adds a member under their login: as the account whose session under it still works, if one does, which may be on
/// the team already under a login it had before.
pub(crate) async fn add(tx: &mut PgConnection, to: &TeamId, member: &Member) -> Result<bool> {
    let known: Option<(i64,)> = sqlx::query_as(
        "SELECT github_id FROM sessions WHERE login = $1 AND until > $2 ORDER BY until DESC LIMIT 1",
    )
    .bind(member.login.as_str())
    .bind(millis(member.added_at))
    .fetch_optional(&mut *tx)
    .await
    .map_err(unavailable)?;
    let added = sqlx::query(
        "INSERT INTO members (team, login, github_id, added_at) SELECT $1, $2, $3, $4 \
         WHERE NOT EXISTS (SELECT 1 FROM members WHERE team = $1 AND github_id = $3) ON CONFLICT DO NOTHING",
    )
    .bind(to.as_str())
    .bind(member.login.as_str())
    .bind(known.map(|(id,)| id))
    .bind(millis(member.added_at))
    .execute(tx)
    .await
    .map_err(unavailable)?;
    Ok(added.rows_affected() > 0)
}

/// Takes `name` off the team, and then every token kept under it for that team: a token on its way meanwhile holds the
/// member's row (`api_tokens::add`), so it is here to be deleted, or finds the row gone.
pub(crate) async fn remove(tx: &mut PgConnection, from: &TeamId, name: &GitHubLogin) -> Result<bool> {
    let removed = sqlx::query("DELETE FROM members WHERE team = $1 AND login = $2")
        .bind(from.as_str())
        .bind(name.as_str())
        .execute(&mut *tx)
        .await
        .map_err(unavailable)?;
    sqlx::query("DELETE FROM api_tokens WHERE team = $1 AND login = $2")
        .bind(from.as_str())
        .bind(name.as_str())
        .execute(tx)
        .await
        .map_err(unavailable)?;
    Ok(removed.rows_affected() > 0)
}

pub(crate) async fn of(tx: &mut PgConnection, of: &TeamId) -> Result<Vec<Member>> {
    let rows: Vec<(String, Option<i64>, i64)> = sqlx::query_as(
        "SELECT login, github_id, added_at FROM members WHERE team = $1 ORDER BY login COLLATE \"C\"",
    )
    .bind(of.as_str())
    .fetch_all(tx)
    .await
    .map_err(unavailable)?;
    rows.into_iter()
        .map(|(name, id, at)| {
            let github_id =
                id.map(u64::try_from).transpose().map_err(|e| unavailable(corrupt("members", e)))?;
            Ok(Member { login: login("members", &name)?, github_id, added_at: timestamp(at) })
        })
        .collect()
}

/// The teams `account` is on, the one it joined first first: by its id, or by login where nobody has signed in under
/// it since it was added (`GitHubAccount::is`).
pub(crate) async fn teams(tx: &mut PgConnection, account: &GitHubAccount) -> Result<Vec<Membership>> {
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT team, login FROM members WHERE github_id = $1 OR (github_id IS NULL AND login = $2) \
         ORDER BY added_at, team COLLATE \"C\"",
    )
    .bind(id(account)?)
    .bind(account.login().as_str())
    .fetch_all(tx)
    .await
    .map_err(unavailable)?;
    rows.into_iter()
        .map(|(of, name)| Ok(Membership { team: team(&of)?, login: login("members", &name)? }))
        .collect()
}

/// Makes `founder` the first member of a team of their own, unless they are on one. `own` is theirs only where nobody
/// ever founded it: of two accounts under one login at once, one writes the row and has it, and the other gets `fresh`.
pub(crate) async fn found(
    tx: &mut PgConnection,
    founder: &GitHubAccount,
    fresh: TeamId,
    at: Timestamp,
) -> Result<Membership> {
    one_at_a_time(tx, founder).await?;
    if let Some(first) = teams(tx, founder).await?.into_iter().next() {
        return Ok(first);
    }
    let own = TeamId::own(founder.login());
    let new =
        sqlx::query("INSERT INTO teams_founded (team, founded_at) VALUES ($1, $2) ON CONFLICT DO NOTHING")
            .bind(own.as_str())
            .bind(millis(at))
            .execute(&mut *tx)
            .await
            .map_err(unavailable)?;
    // The release before founds a team without the row, so one with somebody on it was founded too.
    let empty = new.rows_affected() > 0 && of(tx, &own).await?.is_empty();
    let team = if empty { own } else { fresh };
    sqlx::query("INSERT INTO members (team, login, github_id, added_at) VALUES ($1, $2, $3, $4)")
        .bind(team.as_str())
        .bind(founder.login().as_str())
        .bind(id(founder)?)
        .bind(millis(at))
        .execute(tx)
        .await
        .map_err(unavailable)?;
    Ok(Membership { team, login: founder.login().clone() })
}

/// Lists `account` under the login GitHub just said it has, wherever it is listed under one it had, with the tokens
/// it made there, and makes it the member of any team that added its login and has not seen it yet.
pub(crate) async fn recognise(tx: &mut PgConnection, account: &GitHubAccount) -> Result<()> {
    one_at_a_time(tx, account).await?;
    let (id, now) = (id(account)?, account.login().as_str());
    let before: Vec<(String, String)> =
        sqlx::query_as("SELECT team, login FROM members WHERE github_id = $1 AND login <> $2 FOR UPDATE")
            .bind(id)
            .bind(now)
            .fetch_all(&mut *tx)
            .await
            .map_err(unavailable)?;
    for (team, old) in before {
        rename(tx, &team, (&old, now)).await?;
    }
    let added: Vec<String> =
        sqlx::query_scalar("SELECT team FROM members WHERE login = $1 AND github_id IS NULL")
            .bind(now)
            .fetch_all(&mut *tx)
            .await
            .map_err(unavailable)?;
    sqlx::query(
        "UPDATE members SET github_id = $1 WHERE team = ANY($2) AND login = $3 AND github_id IS NULL \
         AND NOT EXISTS (SELECT 1 FROM members seen WHERE seen.team = members.team AND seen.github_id = $1)",
    )
    .bind(id)
    .bind(&added)
    .bind(now)
    .execute(tx)
    .await
    .map_err(unavailable)?;
    Ok(())
}

/// Lists a member of `team` under a new login, with their tokens. A place the team made for the new login and nobody
/// has come to is the same person's, so it goes; one that is somebody else's, who has not signed in since they lost
/// the login, stays, and so does this member's old one, which their id still finds.
async fn rename(tx: &mut PgConnection, team: &str, (old, new): (&str, &str)) -> Result<()> {
    sqlx::query("DELETE FROM members WHERE team = $1 AND login = $2 AND github_id IS NULL")
        .bind(team)
        .bind(new)
        .execute(&mut *tx)
        .await
        .map_err(unavailable)?;
    let renamed = sqlx::query(
        "UPDATE members SET login = $3 WHERE team = $1 AND login = $2 \
         AND NOT EXISTS (SELECT 1 FROM members other WHERE other.team = $1 AND other.login = $3)",
    )
    .bind(team)
    .bind(old)
    .bind(new)
    .execute(&mut *tx)
    .await
    .map_err(unavailable)?;
    if renamed.rows_affected() > 0 {
        sqlx::query("UPDATE api_tokens SET login = $3 WHERE team = $1 AND login = $2")
            .bind(team)
            .bind(old)
            .bind(new)
            .execute(tx)
            .await
            .map_err(unavailable)?;
    }
    Ok(())
}
