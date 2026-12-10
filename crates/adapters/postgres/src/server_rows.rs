//! A server's row as the server store reads it.

use weft_domain::{BucketAway, ServerId, ServerLabel, ServerRecord, Standing, TeamId};
use weft_ports::ServerStoreError;

use crate::servers::unavailable;
use crate::{corrupt, timestamp};

/// The columns a server is read from, in `ServerRow`'s order.
macro_rules! server_columns {
    () => {
        "id, team, agent_version, first_seen, last_seen, memory_mb, standing, labels, address, \
         ARRAY[updates_itself, router_down, edge_ready, builds_ahead, plain_processes], offline_since, cpus, \
         router_key, bucket_away_since, bucket_away_why"
    };
}
pub(crate) use server_columns;

/// A server as `list` reads it: id, team, agent version, first and last call, memory, standing, labels,
/// address, what its agent said yes or no to (`Said`'s order, one array: a row of sqlx's holds at most sixteen
/// columns), when its team was told it went offline, its processors, its router's key (decision 0167), and when its
/// bucket stopped answering it and why (decision 0169).
pub(crate) type ServerRow = (
    String,
    String,
    String,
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
);

/// What an agent said yes or no to, in the order `server_columns!` reads them: whether it updates itself, whether
/// its router is down, whether it can add an edge address, whether it builds for other servers, and whether it runs
/// apps as plain processes.
struct Said {
    updates_itself: bool,
    router_down: bool,
    edge_ready: bool,
    builds_ahead: bool,
    plain_processes: bool,
}

impl Said {
    fn read(flags: &[bool]) -> Result<Self, ServerStoreError> {
        match *flags {
            [updates_itself, router_down, edge_ready, builds_ahead, plain_processes] => {
                Ok(Self { updates_itself, router_down, edge_ready, builds_ahead, plain_processes })
            }
            _ => Err(unavailable(corrupt("servers", format!("{} of its agent's flags", flags.len())))),
        }
    }
}

pub(crate) fn record(
    (
        id,
        team,
        agent_version,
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
        agent_version,
        first_seen: timestamp(first_seen),
        last_seen: timestamp(last_seen),
        memory_mb: memory_mb.and_then(|mb| u64::try_from(mb).ok()),
        cpus: cpus.and_then(|cpus| u32::try_from(cpus).ok()),
        address: address.and_then(|a| a.parse().ok()),
        standing,
        labels,
        updates_itself: said.updates_itself,
        router_down: said.router_down,
        edge_ready: said.edge_ready,
        builds_ahead: said.builds_ahead,
        plain_processes: said.plain_processes,
        router_key,
        offline_since: offline.map(timestamp),
        bucket_away: away_since.zip(away_why).map(|(since, why)| BucketAway { since: timestamp(since), why }),
    })
}
