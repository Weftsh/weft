//! A server's row as the server store reads it.

use weft_domain::{Arch, BucketAway, Held, ServerId, ServerLabel, ServerRecord, Standing, TeamId};
use weft_ports::ServerStoreError;

use crate::connections::Connections;
use crate::servers::unavailable;
use crate::{corrupt, readable, timestamp};

/// The columns a server is read from, in `ServerRow`'s order, of `servers` by that name.
macro_rules! server_columns {
    () => {
        concat!(
            "id, team, ARRAY[agent_version, router_version, arch, edge_address], first_seen, last_seen, memory_mb, \
             standing, labels, address, \
             ARRAY[updates_itself, router_down, edge_ready, builds_ahead, plain_processes, takes_spreads, \
             takes_memory, runs_services], offline_since, cpus, router_key, bucket_away_since, bucket_away_why, \
             ARRAY[address_held, address_since::text, router_key_held, router_key_since::text, ",
            crate::room::services_hold!("servers.id"),
            "::text]"
        )
    };
}
pub(crate) use server_columns;

/// Writes a server's word: a known one is updated only if it is the same team's (`ServerStore::called`).
pub(crate) const CALLED: &str = "INSERT INTO servers (id, team, agent_version, first_seen, last_seen, memory_mb, address, updates_itself, \
     router_down, edge_ready, cpus, builds_ahead, router_key, plain_processes, takes_spreads, bucket_away_since, \
     bucket_away_why, address_held, address_since, router_key_held, router_key_since, router_version, arch, \
     edge_address, takes_memory, runs_services) \
     VALUES ($1, $2, $3, $4, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $15, \
     CASE WHEN $14::text IS NULL THEN NULL ELSE $4 END, $14, \
     $6, CASE WHEN $6::text IS NULL THEN NULL ELSE $4 END, \
     $12, CASE WHEN $12::text IS NULL THEN NULL ELSE $4 END, $16, $17, $18, $19, $20) \
     ON CONFLICT (id) DO UPDATE SET agent_version = EXCLUDED.agent_version, \
     last_seen = EXCLUDED.last_seen, memory_mb = EXCLUDED.memory_mb, cpus = EXCLUDED.cpus, \
     address = EXCLUDED.address, \
     updates_itself = EXCLUDED.updates_itself, router_down = EXCLUDED.router_down, \
     edge_ready = EXCLUDED.edge_ready, edge_address = EXCLUDED.edge_address, builds_ahead = EXCLUDED.builds_ahead, \
     router_key = EXCLUDED.router_key, plain_processes = EXCLUDED.plain_processes, \
     takes_spreads = EXCLUDED.takes_spreads, takes_memory = EXCLUDED.takes_memory, \
     runs_services = EXCLUDED.runs_services, \
     bucket_away_since = CASE WHEN EXCLUDED.bucket_away_why IS NULL THEN NULL \
     ELSE COALESCE(servers.bucket_away_since, EXCLUDED.bucket_away_since) END, \
     bucket_away_why = EXCLUDED.bucket_away_why, router_version = EXCLUDED.router_version, \
     arch = EXCLUDED.arch, \
     address_since = CASE \
     WHEN EXCLUDED.address IS NULL OR EXCLUDED.address = servers.address_held THEN servers.address_since \
     WHEN servers.address_held IS NULL AND EXCLUDED.address = servers.address THEN servers.last_seen \
     ELSE EXCLUDED.last_seen END, \
     address_held = COALESCE(EXCLUDED.address, servers.address_held), \
     router_key_since = CASE \
     WHEN EXCLUDED.router_key IS NULL OR EXCLUDED.router_key = servers.router_key_held \
     THEN servers.router_key_since \
     WHEN servers.router_key_held IS NULL AND EXCLUDED.router_key = servers.router_key \
     THEN servers.last_seen \
     ELSE EXCLUDED.last_seen END, \
     router_key_held = COALESCE(EXCLUDED.router_key, servers.router_key_held) \
     WHERE servers.team = EXCLUDED.team RETURNING xmax = 0";

/// The servers seen since `$1`, but for those of the standing `$2`.
pub(crate) const SEEN_SINCE: &str = concat!(
    "SELECT ",
    server_columns!(),
    " FROM servers WHERE last_seen >= $1 AND standing <> $2 ORDER BY id"
);

/// A server as `list` reads it: id, team, its agent's version, its router's, its processor's kind and the edge address
/// its router passes for (one array), first and last call, memory,
/// standing, labels, address, what its agent said yes or no to (`Said`'s order, one array: a row of sqlx's holds at most
/// sixteen columns), when its team was told it went offline, its processors, its router's key (decision 0167), when its
/// bucket stopped answering it and why (decision 0169), and the address and key it holds, each with since when, and the
/// megabytes its services hold, as text (one array, for the same reason).
pub(crate) type ServerRow = (
    String,
    String,
    Vec<Option<String>>,
    i64,
    i64,
    Option<i64>,
    String,
    Option<String>,
    Option<String>,
    Vec<bool>,
    Option<i64>,
    Option<i32>,
    Option<String>,
    Option<i64>,
    Option<String>,
    Vec<Option<String>>,
);

/// What an agent said yes or no to, in the order `server_columns!` reads them: whether it updates itself, whether
/// its router is down, whether it can add an edge address, whether it builds for other servers, whether it runs
/// apps as plain processes, whether it takes spreads, whether it takes memory figures, and whether it runs services.
struct Said {
    updates_itself: bool,
    router_down: bool,
    edge_ready: bool,
    builds_ahead: bool,
    plain_processes: bool,
    takes_spreads: bool,
    takes_memory: bool,
    runs_services: bool,
}

impl Said {
    fn read(flags: &[bool]) -> Result<Self, ServerStoreError> {
        match *flags {
            [
                updates_itself,
                router_down,
                edge_ready,
                builds_ahead,
                plain_processes,
                takes_spreads,
                takes_memory,
                runs_services,
            ] => Ok(Self {
                updates_itself,
                router_down,
                edge_ready,
                builds_ahead,
                plain_processes,
                takes_spreads,
                takes_memory,
                runs_services,
            }),
            _ => Err(unavailable(corrupt("servers", format!("{} of its agent's flags", flags.len())))),
        }
    }
}

/// The megabytes a server's services hold, from `server_columns!`'s last array.
fn services_mb_of(columns: &[Option<String>]) -> Result<u64, ServerStoreError> {
    let said = columns.get(4).and_then(Option::as_deref).unwrap_or_default();
    said.parse().map_err(|e| unavailable(corrupt("servers", format!("services hold `{said}`: {e}"))))
}

/// What a server holds, from `server_columns!`'s last array: nothing it holds no time for.
fn held_of(columns: &[Option<String>]) -> Held {
    let text = |at: usize| columns.get(at).cloned().flatten();
    let since = |at: usize| Some(timestamp(text(at)?.parse().ok()?));
    Held {
        address: text(0).and_then(|address| address.parse().ok()).zip(since(1)),
        router_key: text(2).zip(since(3)),
    }
}

pub(crate) fn record(
    (
        id,
        team,
        texts,
        first_seen,
        last_seen,
        memory_mb,
        standing,
        labels,
        address,
        flags,
        offline,
        cpus,
        router_key,
        away_since,
        away_why,
        held,
    ): ServerRow,
) -> Result<ServerRecord, ServerStoreError> {
    let said = Said::read(&flags)?;
    let labels = match labels {
        None => ServerLabel::every(),
        Some(text) => ServerLabel::parse_set(&text)
            .map_err(|e| unavailable(corrupt("servers", format!("labels: {e}"))))?,
    };
    let standing = Standing::parse(&standing)
        .ok_or_else(|| unavailable(corrupt("servers", format!("standing {standing}"))))?;
    Ok(ServerRecord {
        id: ServerId::parse(&id).map_err(|e| unavailable(corrupt("servers", e)))?,
        team: TeamId::parse(&team).map_err(|e| unavailable(corrupt("servers", e)))?,
        agent_version: texts.first().cloned().flatten().unwrap_or_default(),
        router_version: texts.get(1).cloned().flatten(),
        first_seen: timestamp(first_seen),
        last_seen: timestamp(last_seen),
        memory_mb: memory_mb.and_then(|mb| u64::try_from(mb).ok()),
        arch: texts.get(2).and_then(Option::as_deref).and_then(Arch::parse),
        cpus: cpus.and_then(|cpus| u32::try_from(cpus).ok()),
        address: address.and_then(|a| a.parse().ok()),
        standing,
        labels,
        updates_itself: said.updates_itself,
        router_down: said.router_down,
        edge_ready: said.edge_ready,
        edge_address: texts.get(3).cloned().flatten().and_then(|a| a.parse().ok()),
        builds_ahead: said.builds_ahead,
        plain_processes: said.plain_processes,
        takes_spreads: said.takes_spreads,
        takes_memory: said.takes_memory,
        runs_services: said.runs_services,
        services_mb: services_mb_of(&held)?,
        router_key,
        held: held_of(&held),
        offline_since: offline.map(timestamp),
        bucket_away: away_since.zip(away_why).map(|(since, why)| BucketAway { since: timestamp(since), why }),
    })
}

/// Whose each server connected over SSH is, of `teams`, and its id: what `ServerStore::connection_ids_of` answers.
pub(crate) async fn connection_ids_of(
    pool: &Connections,
    teams: &[TeamId],
) -> Result<Vec<(TeamId, ServerId)>, ServerStoreError> {
    let ids: Vec<&str> = teams.iter().map(TeamId::as_str).collect();
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT id, team FROM server_connections WHERE team = ANY($1) ORDER BY team COLLATE \"C\", id",
    )
    .bind(&ids)
    .fetch_all(pool)
    .await
    .map_err(unavailable)?;
    Ok(readable(rows, |(id, team)| {
        let bad = |e: &dyn std::fmt::Display| corrupt("server_connections", e);
        let team = TeamId::parse(&team).map_err(|e| bad(&e))?;
        Ok::<_, String>((team, ServerId::parse(&id).map_err(|e| bad(&e))?))
    }))
}
